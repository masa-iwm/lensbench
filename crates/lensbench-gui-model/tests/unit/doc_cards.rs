//! 解析のカードをいつ計算し直すか（[`DocCore`] の `cards`・`card_res`）の試験: 画面も計算も無しで、返事を手で渡す

use lensbench_gui_model::combo_doc::lens_doc;
use lensbench_gui_model::doc_core::{Answer, Card, DocCore, Rerun, Round};
use lensbench_gui_model::pace::{Grid, Hold, HOLD, SETTLE};
use lensbench_gui_model::refocus::Refocus;
use serde_json::{json, Map, Value};
use std::path::Path;
use web_time::{Duration, Instant};

const SPOT: Card = Card {
    id: 1,
    cmd: "spot",
    live: true,
    auto_update: true,
};
const MTF: Card = Card {
    id: 2,
    cmd: "mtf",
    ..SPOT
};

type Args = fn() -> Option<Map<String, Value>>;

fn fine() -> Option<Map<String, Value>> {
    json!({ "n": 128 }).as_object().cloned()
}

fn never() -> Option<Map<String, Value>> {
    panic!("the arguments are only needed for a heavy analysis with a grid")
}

/// カード k の返事（値 v、計算に ms）が時刻 at に届く
fn answer(c: &mut DocCore, k: Card, v: u64, ms: f64, at: Instant) {
    c.card_back(k.id);
    let a = Answer {
        cmd: k.cmd.into(),
        params: json!({ "cmd": k.cmd }),
        value: json!(v),
        typed: None,
        ms,
    };
    c.put_card(k.id, a, v, at);
}

/// 開いた系と、結果の届いた 2 枚のカード（スポットは軽く、MTF は重い）
fn core(t: Instant) -> DocCore {
    let mut c = DocCore::default();
    c.loc.file = Some("/work/a.json".into());
    for (k, ms) in [(SPOT, 5.0), (MTF, 500.0)] {
        c.card_sent(k.id, false, t);
        answer(&mut c, k, 1, ms, t);
    }
    c
}

fn cards(args: Args) -> Vec<(Card<'static>, Args)> {
    vec![(SPOT, args), (MTF, args)]
}

/// 系が変わったら「自動」のカードだけ、「更新」なら前の系の結果のカードだけ、並べ直したら全部を計算し直す。計算し直さない
/// カードには古い印が付き、頼めば消える
#[test]
fn which_cards_are_computed_again() {
    let mut c = core(Instant::now());
    let manual = Card {
        live: false,
        ..SPOT
    };
    let off = Card {
        auto_update: false,
        ..SPOT
    };
    assert!(!c.reruns(Rerun::Update, SPOT) && !c.outdated(off));
    c.sys_gen += 1;
    assert!(c.reruns(Rerun::System, SPOT));
    assert!(!c.reruns(Rerun::System, manual) && !c.reruns(Rerun::System, off));
    assert!(c.reruns(Rerun::Update, off) && !c.reruns(Rerun::Update, manual));
    assert!(c.reruns(Rerun::All, manual));
    // 結果の無い解析（別の解析に替えた）はいつも
    assert!(c.reruns(
        Rerun::System,
        Card {
            cmd: "opd",
            ..manual
        }
    ));
    assert!(!c.outdated(SPOT) && c.outdated(manual) && c.outdated(off));
    c.ask_rerun(Rerun::Update);
    assert!(!c.outdated(off) && c.outdated(manual));
    // 広い方が残る
    c.ask_rerun(Rerun::All);
    c.ask_rerun(Rerun::System);
    assert!(!c.outdated(manual));
    assert_eq!(
        c.take_round(false, Instant::now()),
        Some(Round::Rest(Rerun::All))
    );
    assert!(!c.rerun_waits() && c.outdated(manual));
    c.run_when_built(manual.id);
    assert!(!c.outdated(manual));
}

/// 誤りで返ったカードも、自動で更新しない間は系を変えても回さず、古い印を付ける。「更新」で回す
#[test]
fn a_failed_card_waits_for_the_update_too() {
    let mut c = core(Instant::now());
    let off = Card {
        id: 3,
        auto_update: false,
        ..SPOT
    };
    // 一度も回していないカードは回す
    assert!(c.reruns(Rerun::System, off));
    c.results.entry(3).or_default().asked = "spot".into();
    c.card_failed(3, "unknown coating".into());
    assert!(!c.reruns(Rerun::System, off) && !c.outdated(off));
    assert!(c.reruns(Rerun::System, Card { cmd: "opd", ..off }));
    c.sys_gen += 1;
    assert!(!c.reruns(Rerun::System, off) && c.outdated(off));
    assert!(c.reruns(Rerun::Update, off));
    let auto = Card {
        auto_update: true,
        ..off
    };
    assert!(c.reruns(Rerun::System, auto) && !c.outdated(auto));
}

/// 要素を足した続きに像面を合わせる間は、途中の像面の解析を回さず、合わせ終えてから回す
#[test]
fn cards_wait_while_the_image_is_focused() {
    let t = Instant::now();
    let mut c = core(t);
    c.ask_rerun(Rerun::System);
    c.doc.focusing = Some(Refocus::Added);
    assert_eq!(c.take_round(false, t), None);
    assert!(c.rerun_waits());
    c.doc.focusing = None;
    assert_eq!(c.take_round(false, t), Some(Round::Rest(Rerun::System)));
}

/// 動かしている間は、軽い解析は本来の格子で・重い MTF は粗い格子で、系ごとに 1 回ずつ回し、止まってから残りを回す
#[test]
fn heavy_cards_draft_while_moving_and_finish_at_rest() {
    let t = Instant::now();
    let mut c = core(t);
    c.sys_gen += 1;
    c.system_changes(t + Duration::from_millis(1));
    c.moved(t);
    c.ask_rerun(Rerun::System);
    let light = Some(Round::Light(Rerun::System));
    assert_eq!(c.take_round(false, t), light);
    let go = c.light_round(Rerun::System, cards(fine), (false, false), t);
    assert_eq!(go, [(1, Grid::Full), (2, Grid::Coarse)]);
    c.card_sent(1, false, t);
    c.card_sent(2, true, t);
    // 返事を待つ間も、返事の後も、同じ系では 2 度回さない
    for _ in 0..2 {
        let go = c.light_round(Rerun::System, cards(fine), (false, false), t);
        assert!(go.is_empty(), "{go:?}");
        if c.results[&1].waits() {
            answer(&mut c, SPOT, 2, 6.0, t);
            answer(&mut c, MTF, 2, 40.0, t);
        }
    }
    // 下書きは、計算の時間と前の本来の結果を変えない
    let r = &c.results[&2];
    assert_eq!((r.coarse.shown, r.ms), (Some(40.0), 500.0));
    assert_eq!((&r.value, &r.prev), (&Some(json!(2)), &Some(json!(1))));
    assert!(r.latency.is_none() && c.reruns(Rerun::Update, MTF));
    // 止まった
    let now = t + SETTLE;
    assert_eq!(c.take_round(false, now), Some(Round::Rest(Rerun::System)));
    assert_eq!(c.rest_round(Rerun::System, [SPOT, MTF]), [2]);
    c.card_sent(2, false, now);
    answer(&mut c, MTF, 3, 480.0, now);
    let r = &c.results[&2];
    assert_eq!((r.coarse.shown, r.ms), (None, 480.0));
    assert_eq!((&r.value, &r.prev), (&Some(json!(3)), &Some(json!(1))));
    assert_eq!(r.latency, Some(SETTLE.as_secs_f64() * 1e3 - 1.0));
    assert_eq!(c.take_round(true, now), None);
}

/// 引数を作るのは、粗い格子の下書きを作れるかを見るときだけ。F 値から周波数が決まる解析は、F 値の返事を待つ
#[test]
fn only_what_is_needed_is_asked() {
    let t = Instant::now();
    let mut c = core(t);
    c.sys_gen += 1;
    let heavy = Card { id: 1, ..SPOT };
    c.results.get_mut(&1).unwrap().ms = 500.0;
    let never: Args = never;
    let go = c.light_round(Rerun::All, vec![(heavy, never)], (false, false), t);
    assert!(go.is_empty());
    assert!(c.awaits(heavy, false, false, never));
    assert!(!c.awaits(MTF, false, false, fine));
    assert!(c.awaits(MTF, false, false, || json!({ "n": 32 })
        .as_object()
        .cloned()));
    assert!(!c.awaits_cutoff("mtf-field", true));
    c.sys.summary = Some(json!({}));
    assert!(c.awaits_cutoff("mtf-field", true) && !c.awaits_cutoff("mtf", true));
    assert!(!c.awaits_cutoff("mtf-field", false));
}

/// 動かしている途中か: 作り直してから少しの間、次の位置か読み込みが待っている間。系の無い文書は待たない
#[test]
fn a_document_rests_only_when_nothing_is_on_its_way() {
    let t = Instant::now();
    let mut c = core(t);
    assert_eq!(c.take_round(true, t), None);
    let how = Rerun::System;
    c.ask_rerun(how);
    let late = t + 2 * SETTLE;
    c.moved(t);
    assert_eq!(c.take_round(false, t), Some(Round::Light(how)));
    assert_eq!(c.take_round(true, late), Some(Round::Light(how)));
    c.reads_now(true);
    assert_eq!(c.take_round(false, late), Some(Round::Light(how)));
    c.drop_waiting_load();
    assert_eq!(c.take_round(false, late), Some(Round::Rest(how)));
    c.ask_rerun(how);
    c.loc.file = None;
    assert_eq!(c.take_round(true, t), Some(Round::Rest(how)));
}

/// 「更新」は、押した後の変更も読み終えるまで残る
#[test]
fn an_update_lasts_until_the_newest_document_is_read() {
    let mut c = core(Instant::now());
    c.ask_renew();
    c.reads_now(true);
    assert!(c.rerun_built());
    c.drop_waiting_load();
    assert!(c.rerun_built() && !c.rerun_built());
}

/// 組み直しを待つ間に頼んだ計算は、組んだ後に、結果が前の系の物だけ回す。組めなければ回さない
#[test]
fn a_run_asked_during_a_build_runs_after_it() {
    let t = Instant::now();
    let mut c = core(t);
    c.run_when_built(1);
    c.run_when_built(2);
    c.sys_gen += 1;
    c.ask_rerun(Rerun::System);
    assert!(!c.waits_for_build());
    c.take_round(false, t + SETTLE);
    assert!(c.waits_for_build());
    c.card_sent(1, false, t);
    assert_eq!(Vec::from_iter(c.take_built()), [2]);
    assert!(!c.waits_for_build());

    // 組めなかった
    let view = c.doc.gui_view().clone();
    c.doc
        .put_doc(lens_doc(3.0, 2.0, &[5.0, 5.0]), &view)
        .unwrap();
    c.doc.sync();
    let path = c.build_path(Path::new("/work"));
    c.building();
    let p = c.doc.project();
    c.built_to(p, None, &path);
    c.begin_load(&path);
    c.end_load();
    c.sys.build_failed = Some("ray failure".into());
    assert!(c.behind());
    c.run_when_built(2);
    assert!(c.take_built().is_empty() && !c.waits_for_build());
}

/// 条件を続けて変えても、前の計算の返事が来てから 1 回だけ回す。閉じたカードは忘れる
#[test]
fn changed_conditions_wait_for_the_answer() {
    let t = Instant::now();
    let mut c = core(t);
    c.card_sent(1, false, t);
    for id in [1, 2, 1, 3] {
        c.conds_changed(id);
    }
    assert_eq!(Vec::from_iter(c.take_conds([1, 2])), [2]);
    assert!(c.conds_wait() && c.take_conds([1, 2]).is_empty());
    answer(&mut c, SPOT, 2, 5.0, t);
    assert_eq!(Vec::from_iter(c.take_conds([1, 2, 3])), [1]);
    assert!(!c.conds_wait());
}

/// スライダー: 結果の古いカードから回し、頼んだ解析が終わるまで次の位置を待つ。上限を過ぎたらやめる
#[test]
fn a_slider_waits_for_the_cards_of_its_position() {
    let t = Instant::now();
    let mut c = core(t);
    c.sys_gen += 1;
    c.results.get_mut(&1).unwrap().came = Some(t + Duration::from_millis(1));
    assert_eq!(c.cards_hold(t), Hold::Free);
    let go = c.light_round(Rerun::System, cards(fine), (true, false), t);
    assert_eq!(go, [(2, Grid::Coarse), (1, Grid::Full)]);
    c.card_sent(2, true, t);
    c.card_sent(1, false, t);
    assert_eq!(c.cards_hold(t), Hold::Wait);
    answer(&mut c, MTF, 2, 40.0, t);
    assert_eq!(c.cards_hold(t), Hold::Wait);
    assert_eq!(c.cards_hold(t + HOLD), Hold::Over);
    c.card_back(1);
    assert_eq!(c.cards_hold(t + HOLD), Hold::Free);
    assert!(!c.results[&1].waits());
}

/// 前の結果との差は、同じ解析・同じ設定のときだけ。別の系を開いたら忘れる
#[test]
fn the_previous_result_is_of_the_same_settings() {
    let t = Instant::now();
    let mut c = core(t);
    c.card_failed(1, "vignetted".into());
    c.card_sent(1, false, t);
    answer(&mut c, SPOT, 2, 5.0, t);
    let r = &c.results[&1];
    assert_eq!((&r.prev, r.prev_gen), (&Some(json!(1)), 1));
    assert!(r.error.is_none());
    c.results.get_mut(&1).unwrap().params = json!({ "cmd": "spot", "rings": 5 });
    c.card_sent(1, false, t);
    answer(&mut c, SPOT, 3, 5.0, t);
    let r = c.results.get_mut(&1).unwrap();
    assert!(r.prev.is_none() && r.value.is_some());
    r.forget_values();
    assert!(r.value.is_none());
}

/// 自動で更新しないとき、まだ計算していないカードは「更新」まで計算せず、「更新」を促す印が付く。頼めば印は消える
#[test]
fn a_held_card_waits_for_the_update() {
    let t = Instant::now();
    let mut c = core(t);
    let off = Card {
        id: 3,
        auto_update: false,
        ..SPOT
    };
    c.hold_card(3);
    assert!(!c.reruns(Rerun::System, off) && c.outdated(off));
    assert!(c.reruns(Rerun::Update, off) && c.reruns(Rerun::All, off));
    c.card_sent(3, false, t);
    assert!(!c.results[&3].held && !c.outdated(off));
}

/// 状態を切り替えただけの結果は、前に見ていた状態の結果と比べない。同じ状態で値を変えた結果は比べる
#[test]
fn a_state_switch_is_not_a_change() {
    let t = Instant::now();
    let mut c = core(t);
    answer(&mut c, SPOT, 2, 5.0, t);
    assert_eq!(c.results[&SPOT.id].prev, Some(json!(1)));
    (c.doc).edit_truth(|p| {
        p.states = serde_json::from_value(json!([{ "name": "b" }])).unwrap();
    });
    c.doc.edit_view(|v| v.state = Some("b".into()));
    answer(&mut c, SPOT, 3, 5.0, t);
    assert_eq!(c.results[&SPOT.id].prev, None);
    answer(&mut c, SPOT, 4, 5.0, t);
    assert_eq!(c.results[&SPOT.id].prev, Some(json!(3)));
}
