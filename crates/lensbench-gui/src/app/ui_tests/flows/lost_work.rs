//! 保存した変更と操作の記録が、知らせなしに消えない: 同じファイルを 2 度開く、開いた後に書き換わったファイルに保存する、
//! 記録の保存先を選ぶ窓を取り消す・書けない

use super::undo_keys::Kept;
use super::*;
use lensbench_docedit::board::{CardSize, Compare};
use lensbench_gui_model::record::Record;

/// 参照しているファイルの無い見本（写しをほかのフォルダで開ける）
const P11: &str = "examples/projects/P11_flat_double_pass.json";
/// 計算できる見本（ほかのファイルを使わない）
const P17: &str = "examples/projects/P17_zoom_three_groups.json";
const P6: &str = "examples/projects/P6_states_focus_group.json";
const CTRL: egui::Modifiers = egui::Modifiers::COMMAND;

/// 試験の間だけあるフォルダ
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("lb-lost-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    /// 見本 `from` の写し
    fn copy(&self, name: &str, from: &str) -> PathBuf {
        let p = self.0.join(name);
        std::fs::copy(root().join(from), &p).unwrap();
        p
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// ファイルに書いてある状態の数
fn states(p: &Path) -> usize {
    let v: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
    v["states"].as_array().map_or(0, Vec::len)
}

impl Drive {
    fn save_key(&mut self) {
        self.h.key_press_modifiers(CTRL, egui::Key::S);
        self.settle();
    }

    fn status_has(&self, t: &str) -> bool {
        self.app().c.d.status.text.contains(t)
    }
}

/// 同じファイルを 2 度開くと、新しいタブでなく、もう開いているタブへ移って知らせる（直す前は 2 つのタブになり、後の保存が
/// 先に保存した変更を消した）。上書きしない .zmx はいくつでも開ける
#[test]
fn flow_an_open_file_is_not_opened_twice() {
    let dir = Dir::new("twice");
    let (a, z) = (
        dir.copy("a.json", P11),
        dir.copy("z.zmx", "tests/refs/A0/system.zmx"),
    );
    let mut d = Drive::quiet("same file", open(&a.display().to_string()));
    let first = d.app().c.d.id;
    d.add_state();
    d.open_file(&root().join(P6));
    assert_eq!(d.app().c.doc_count(), 2);
    // 書き方の違うパスでも
    std::fs::create_dir_all(dir.0.join("sub")).unwrap();
    d.open_file(&dir.0.join("sub").join("..").join("a.json"));
    assert_eq!((d.app().c.doc_count(), d.app().c.d.id), (2, first));
    assert!(
        d.status_has("a.json is already open"),
        "{}",
        d.app().test_state()
    );
    assert!(!d.status_has("has changed"));
    // 変更は残っていて、保存できる
    assert!(d.app().c.dirty());
    d.save_key();
    assert_eq!(states(&a), 1);
    // ほかのアプリが書き換えた後なら、そのことも言う
    std::fs::copy(root().join(P11), &a).unwrap();
    d.open_file(&a);
    assert_eq!(d.app().c.doc_count(), 2);
    assert!(d.status_has("has changed since it was opened"));
    for n in [3, 4] {
        d.open_file(&z);
        assert_eq!(d.app().c.doc_count(), n);
    }
}

/// 開いた後にほかのアプリ（2 つ目の lensbench も）が書き換えたファイルに保存するときは聞く。閉じれば書かず、別の名前なら
/// 元は残り、上書きと答えれば書く。その後と、変わっていないファイルでは聞かない
#[test]
fn flow_a_file_changed_elsewhere_is_not_overwritten_silently() {
    let dir = Dir::new("changed");
    let (a, b) = (dir.copy("a.json", P11), dir.0.join("b.json"));
    let theirs = std::fs::read(root().join(P6)).unwrap();
    let mut d = Drive::quiet("changed file", open(&a.display().to_string()));
    d.add_state();
    d.save_key();
    assert!(!d.shown("Overwrite"), "asked about its own save");
    assert_eq!(states(&a), 1);
    d.add_state();
    std::fs::write(&a, &theirs).unwrap();
    d.save_key();
    d.expect("Overwrite", "the file has changed");
    assert_eq!(std::fs::read(&a).unwrap(), theirs);
    d.h.key_press(egui::Key::Escape);
    d.settle();
    assert!(d.status_has("Not saved") && d.app().c.dirty());
    assert_eq!(std::fs::read(&a).unwrap(), theirs);
    // 閉じるときの保存も聞き、やめれば閉じない
    d.h.key_press_modifiers(CTRL, egui::Key::W);
    d.settle();
    d.press("Save and close");
    d.expect("Overwrite", "the file has changed");
    d.h.key_press(egui::Key::Escape);
    d.settle();
    assert!(!d.app().c.d.doc.view().is_empty() && d.app().c.dirty());
    assert_eq!(std::fs::read(&a).unwrap(), theirs);
    // 別の名前で
    d.save_key();
    crate::files::answer_next(Some(b.clone()));
    d.press("Save As…");
    assert_eq!((states(&b), std::fs::read(&a).unwrap()), (2, theirs));
    assert!(!d.app().c.dirty());
    // 上書きする
    std::fs::copy(root().join(P11), &b).unwrap();
    d.add_state();
    d.save_key();
    d.press("Overwrite");
    assert_eq!(states(&b), 3);
    d.add_state();
    d.save_key();
    assert!(!d.shown("Overwrite"));
    assert_eq!(states(&b), 4);
}

/// 記録の保存先の窓を取り消しても、書けなくても、記録は残って続き、もう一度保存できる（直す前は消えた）。保存しないなら
/// 捨てられる
#[test]
fn flow_a_recording_outlives_a_cancelled_save() {
    let dir = Dir::new("record");
    let to = dir.0.join("ops.json");
    let stop = ["Edit", "Stop recording and save…"];
    let mut d = Drive::quiet("record", open(P11));
    d.menu(&["Edit", "Record operations"]);
    d.add_state();
    crate::files::answer_next(None);
    d.menu(&stop);
    assert!(d.app().c.rec.is_some(), "lost by cancelling");
    d.add_state();
    crate::files::answer_next(Some(dir.0.join("no-such-folder").join("ops.json")));
    d.menu(&stop);
    assert!(d.app().c.d.status.error, "{}", d.app().test_state());
    assert!(d.app().c.rec.is_some(), "lost by a failed write");
    crate::files::answer_next(Some(to.clone()));
    d.menu(&stop);
    assert!(d.app().c.rec.is_none());
    let r = Record::read(&std::fs::read_to_string(&to).unwrap()).unwrap();
    assert_eq!(r.ops.len(), 2, "{}", r.text());
    // 捨てる
    d.menu(&["Edit", "Record operations"]);
    d.add_state();
    d.menu(&["Edit", "Discard the recording"]);
    assert!(d.app().c.rec.is_none() && d.status_has("Discarded the recording"));
}

/// 部品の無い新しい文書でも、変えた設定は失われない: 瞳径を変えると印が付き、元に戻すと消え、閉じるときは聞き、保存して
/// 開き直せる。新規・開くでも黙って捨てない（直す前は、要素が無ければ変更なしと見ていた）
#[test]
fn flow_settings_of_a_document_without_parts_are_not_lost() {
    let dir = Dir::new("settings");
    let to = dir.0.join("settings.json");
    let mut d = Drive::quiet("settings only", Args::default());
    let dia = |d: &Drive| d.app().c.d.doc.truth_ref().aperture.value;
    let was = dia(&d);
    assert!(!d.app().c.dirty() && d.app().c.d.doc.is_new());
    // 言語を替える前に作った文書の名前は、変更に数えない
    let named = |n: &str| {
        let mut p = lensbench_docedit::doc_open::empty();
        p.name = n.into();
        lensbench_docedit::doc_open::is_new(&p)
    };
    assert!(named("Catalog lens system") && named("カタログレンズのシステム"));
    assert!(!named("mine"));
    d.press("Go to Aperture and stop");
    d.type_into("Entrance pupil diameter [mm]", 0, "8");
    d.settle_rest();
    assert_eq!(dia(&d), 8.0);
    assert!(d.app().c.dirty());
    d.h.key_press_modifiers(CTRL, egui::Key::Z);
    d.settle();
    assert_eq!((dia(&d), d.app().c.dirty()), (was, false));
    d.h.key_press_modifiers(CTRL, egui::Key::Y);
    d.settle();
    assert_eq!((dia(&d), d.app().c.dirty()), (8.0, true));
    // 閉じるときに聞く
    d.h.key_press_modifiers(CTRL, egui::Key::W);
    d.settle();
    assert!(d.asked());
    d.h.key_press(egui::Key::Escape);
    d.settle();
    assert_eq!(dia(&d), 8.0);
    // 別のファイルを開いても、このタブは残る
    let id = d.app().c.d.id;
    d.open_file(&root().join(P11));
    assert_eq!(d.app().c.doc_count(), 2);
    d.h.key_press_modifiers(CTRL, egui::Key::W);
    d.settle();
    assert_eq!((d.app().c.d.id, dia(&d)), (id, 8.0));
    // 保存して開き直す
    crate::files::answer_next(Some(to.clone()));
    d.save_key();
    assert!(to.is_file() && !d.app().c.dirty());
    let v: Value = serde_json::from_slice(&std::fs::read(&to).unwrap()).unwrap();
    assert_eq!(v["aperture"]["value"], 8.0);
    d.h.key_press_modifiers(CTRL, egui::Key::W);
    d.settle();
    assert!(!d.asked() && d.app().c.d.doc.is_new());
    d.open_file(&to);
    assert_eq!((dia(&d), d.app().c.dirty()), (8.0, false));
    // 開き直した後も書け、既定の値に戻しただけでも書ける。閉じるときの保存も
    let file = || -> Value { serde_json::from_slice(&std::fs::read(&to).unwrap()).unwrap() };
    for (v, close) in [(9.0, false), (5.0, false), (7.0, true)] {
        d.press("Go to Aperture and stop");
        d.type_into("Entrance pupil diameter [mm]", 0, &v.to_string());
        assert!(d.app().c.dirty(), "{v}");
        if close {
            d.h.key_press_modifiers(CTRL, egui::Key::W);
            d.settle();
            d.press("Save and close");
            assert!(d.app().c.d.loc.doc_path.is_none(), "still open");
        } else {
            d.save_key();
            assert!(!d.app().c.dirty(), "{v}");
        }
        assert_eq!(file()["aperture"]["value"], v);
    }
}

/// 欄に使えない値の入る設定・知らない解析の名前・読めない公差は、開いて保存するだけでは消えない。欄を直すと画面の値になる
#[test]
fn flow_settings_with_unusable_values_are_kept_by_saving() {
    let dir = Dir::new("unusable");
    let f = dir.0.join("p.json");
    let file: Value = serde_json::from_slice(&std::fs::read(root().join(P11)).unwrap()).unwrap();
    let design = || -> Value {
        let b = std::fs::read(&f).unwrap();
        serde_json::from_slice::<Value>(&b).unwrap()["design"].take()
    };
    let nsc = json!({"rays": "x", "zz": [1], "field": "a"});
    let was = json!({
        "optimize": {"vars": [{"name": "1.t", "lo": "x"}], "iters": 7},
        "tolerance": {"trials": 30, "groups": {"G": {"decenter": 0.1, "zz": 5}}},
        "analyses": {"foo": {"a": 1}, "nsc": nsc},
    });
    let mut v = file.clone();
    v["design"] = was.clone();
    std::fs::write(&f, v.to_string()).unwrap();
    let mut d = Drive::quiet("unusable settings", Args::default());
    d.h.state_mut().c.open_here = true;
    d.h.state_mut().c.open_doc(&f);
    d.settle_rest();
    assert_eq!(d.app().c.d.p.unread_texts.len(), 4);
    assert!(!d.app().c.dirty(), "opening is not a change");
    d.add_state();
    d.save_key();
    assert_eq!(design(), was);
    assert_eq!(d.app().c.d.p.unread_texts.len(), 4);
    // 欄を直した種類だけ画面の値になる
    d.h.state_mut().c.d.p.opt.vars[0].lo = "0.5".into();
    d.save_key();
    let now = design();
    assert_eq!(now["optimize"]["vars"][0]["lo"], 0.5);
    assert_eq!(now["analyses"], was["analyses"]);
    // 後から欄に使えない字を書いて保存しても、ファイルの設定は消えない
    d.h.state_mut().c.d.p.opt.vars[0].lo = "y".into();
    d.save_key();
    assert_eq!(design()["optimize"], now["optimize"]);
}

/// 読めない設計の設定は、開いたときに下の行と注意の一覧で知らせ、保存しても元の値のまま残る。設定し直すと画面の値になり、
/// 保存すると知らせも消える。前の文書の設定は、開いたファイルに持ち込まない
#[test]
fn flow_unread_settings_are_kept_by_saving() {
    let dir = Dir::new("unread");
    let f = dir.0.join("unread.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(root().join(P11)).unwrap()).unwrap();
    v["design"] = json!({
        "optimize": {"variables": ["1.t"]},
        "thermal": {"temps": "x"},
        "analyses": {"pst": 3},
        "report": {"items": 5},
    });
    let was = v["design"].clone();
    std::fs::write(&f, v.to_string()).unwrap();
    let design = || -> Value {
        let b = std::fs::read(&f).unwrap();
        serde_json::from_slice::<Value>(&b).unwrap()["design"].take()
    };
    let mut d = Drive::quiet("unread settings", Args::default());
    d.h.state_mut()
        .c
        .d
        .p
        .tol
        .set
        .insert("trials".into(), "7".into());
    // 未保存の変更にはしない（変更のある文書の上で開くと、部品の置き場が無くて組めないこの見本は、前の文書に戻る）
    d.h.state_mut().c.d.accept_sets();
    d.h.state_mut().c.open_here = true;
    d.h.state_mut().c.open_doc(&f);
    d.settle_rest();
    assert_eq!(d.app().c.d.p.unread_texts.len(), 4);
    assert!(!d.app().c.dirty(), "opening is not a change");
    d.add_state();
    d.save_key();
    assert_eq!(design(), was);
    d.press("Show the notices");
    let told = |t: String| t.contains("design.thermal can't be read");
    let row = by().predicate(move |n| n.value().is_some_and(told));
    assert!(d.h.query_all(row).next().is_some(), "not in the list");
    d.h.state_mut().c.d.p.thermal.temps = "60".into();
    d.save_key();
    let now = design();
    assert_eq!(now["thermal"]["temps"], json!([60.0]));
    assert_eq!(now["optimize"], was["optimize"]);
    assert_eq!(d.app().c.d.p.unread_texts.len(), 3);
}

/// 系に入らない設定（変数・項・公差・解析・レポートの並び・見るパラメータ・カード・比べる相手）だけを変えても未保存の印が付き、閉じるときに聞く。
/// 保存すると消え、起動し直しても印が残り、「保存しないで閉じる」なら捨てる。見て回っただけでは付かない
#[test]
fn flow_settings_beside_the_system_are_unsaved_changes() {
    type Change = fn(&mut Drive);
    let changes: [(&str, Change); 12] = [
        ("params", |d| {
            d.h.state_mut().c.msgs.push(Msg::AddParam("1.t".into()));
        }),
        ("terms", |d| {
            let row = lensbench_gui_model::run_set::opt::TermRow::new("spot");
            d.h.state_mut().c.d.p.opt.terms.push(row);
        }),
        ("vars", |d| {
            let vars = &mut d.h.state_mut().c.d.p.opt.vars;
            vars.push(Default::default());
            vars[0].name = "1.r".into();
        }),
        ("tolerance", |d| {
            let set = &mut d.h.state_mut().c.d.p.tol.set;
            set.insert("trials".into(), "7".into());
        }),
        ("zoom", |d| d.h.state_mut().c.d.p.zoom.steps = 9),
        ("focus curve", |d| {
            d.h.state_mut().c.d.p.focus.distances = "500, 1000".into();
        }),
        ("analyses", |d| {
            let cfg = d.h.state_mut().c.d.p.ana.cfg_mut(RunKind::Nsc).unwrap();
            cfg.args.insert("grid".into(), "11".into());
        }),
        ("report", |d| {
            let l = lensbench_gui_model::report_order::builtin();
            d.h.state_mut().c.d.p.report = Some(l);
        }),
        ("card settings", |d| {
            first_card(d).args.insert("rings".into(), "9".into());
        }),
        ("card added", |d| {
            let k = Kind::Analysis(AnaCfg::new("distortion"));
            d.h.state_mut().c.push_pane(k);
        }),
        ("card removed", |d| {
            drop(d.h.state_mut().c.d.lay.areas.cards.remove(0))
        }),
        ("compare", |d| {
            let b = &mut d.h.state_mut().c.d.p.board;
            b.set_compare(Compare::Off).unwrap();
        }),
    ];
    let dir = Dir::new("beside");
    for (name, change) in changes {
        let f = dir.copy(&format!("{name}.json"), P17);
        let at = || open(&f.display().to_string());
        let mut d = Drive::new("settings", at());
        d.settle_rest();
        d.menu(&["Run", "Optimize"]);
        assert!(!d.app().c.dirty(), "{name}: only looked");
        change(&mut d);
        d.settle_rest();
        assert!(d.app().c.dirty(), "{name}: {}", d.app().test_state());
        d.h.key_press_modifiers(CTRL, egui::Key::W);
        d.settle();
        assert!(d.asked(), "{name}: closed without asking");
        d.press("Cancel");
        let now = |d: &Drive| {
            let c = &d.app().c;
            let cards = serde_json::to_value(c.d.kept_cards()).unwrap();
            (c.panels_value(), c.d.ses.params.clone(), cards)
        };
        let was = now(&d);
        assert_ne!(was, (Value::Null, vec![], json!({})), "{name}");
        // 落ちたか、閉じて起こし直した
        let mut kept = Kept::default();
        eframe::App::save(d.h.state_mut(), &mut kept);
        d.close_window();
        assert!(d.asked(), "{name}: quit without asking");
        d.press("Close without saving");
        let mut thrown = Kept::default();
        eframe::App::save(d.h.state_mut(), &mut thrown);
        drop(d);
        let d = Drive::restored("settings, thrown away", thrown, Args::default());
        assert!(!d.app().c.dirty(), "{name}: thrown away");
        assert_eq!(now(&d), (Value::Null, vec![], json!({})), "{name}");
        drop(d);
        let mut d = Drive::restored("settings, kept", kept, Args::default());
        d.settle_rest();
        assert_eq!(now(&d), was, "{name}");
        assert!(d.app().c.dirty(), "{name}: the mark is lost at the start");
        d.save_key();
        assert!(!d.app().c.dirty(), "{name}: saved");
        drop(d);
        let mut d = Drive::new("settings, saved", at());
        d.settle_rest();
        assert_eq!(now(&d), was, "{name}");
        assert!(!d.app().c.dirty(), "{name}: opened");
    }
}

fn first_card(d: &mut Drive) -> &mut AnaCfg {
    let cards = &mut d.h.state_mut().c.d.lay.areas.cards;
    match cards.first_mut().map(|p| &mut p.kind) {
        Some(Kind::Analysis(a)) => a,
        _ => panic!("no analysis card first"),
    }
}

/// カードの並び・大きさ・見せ方を変え、場を見て回り、設定の欄を開いただけでは、未保存の印は付かない。設定を手で元に戻すと
/// 印も消える。部品の無い新しい文書のカードは数えない
#[test]
fn flow_looking_around_the_cards_is_not_a_change() {
    let dir = Dir::new("cards");
    let f = dir.copy("c.json", P17);
    let mut d = Drive::new("looking around", open(&f.display().to_string()));
    d.settle_rest();
    for s in Space::ALL.into_iter().chain([Space::Build]) {
        d.h.state_mut().c.set_space(s);
        d.settle_rest();
        assert!(!d.app().c.dirty(), "{s:?}");
    }
    d.h.state_mut().c.d.lay.areas.cards.swap(0, 1);
    let a = first_card(&mut d);
    a.size = CardSize::Large;
    a.view = View::Table;
    a.live = false;
    a.args_open = true;
    d.settle_rest();
    assert!(!d.app().c.dirty(), "{}", d.app().test_state());
    // 並べ替えた後の先頭は MTF
    let was = first_card(&mut d).args.clone();
    first_card(&mut d)
        .args
        .insert("freqs".into(), "10, 30".into());
    d.settle_rest();
    assert!(d.app().c.dirty());
    first_card(&mut d).args = was;
    d.settle_rest();
    assert!(!d.app().c.dirty());

    drop(d);
    let mut d = Drive::new("cards, new", Args::default());
    d.h.state_mut().c.d.lay.areas.cards.remove(0);
    d.settle();
    assert!(!d.app().c.dirty());
}

/// 面の番号の名前で書いた設定は、開くとブロックの名前に直る。利用者の変更ではないので印は付かない。足した物を外す・設定を
/// 元に戻すと印は消える。部品の無い新しい文書でも設定は失われない
#[test]
fn flow_names_fixed_by_the_app_are_not_changes() {
    let dir = Dir::new("numbered");
    let f = dir.copy("n.json", P17);
    let mut v: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    v["design"] = json!({"optimize": {"vars": ["1.r"], "terms": [{"type": "spot", "field": 1}]}});
    v["gui"]["board"] = json!({"params": ["1.r"]});
    std::fs::write(&f, v.to_string()).unwrap();
    let mut d = Drive::quiet("numbered settings", open(&f.display().to_string()));
    d.settle_rest();
    let c = &d.app().c;
    assert_eq!(c.d.ses.params.len(), 1, "{}", d.app().test_state());
    let names = [&c.d.p.opt.vars[0].name, &c.d.ses.params[0]];
    assert!(names.iter().all(|n| *n != "1.r"), "{names:?}");
    assert!(!c.dirty(), "{names:?}");
    d.h.state_mut().c.msgs.push(Msg::AddParam("2.r".into()));
    d.settle_rest();
    assert!(d.app().c.dirty());
    d.h.state_mut().c.msgs.push(Msg::RemoveParam(1));
    d.settle_rest();
    assert!(!d.app().c.dirty());
    d.h.state_mut().c.d.p.zoom.steps = 9;
    d.settle_rest();
    assert!(d.app().c.dirty());
    d.command(egui::Key::Z);
    assert!(!d.app().c.dirty());

    drop(d);
    let mut d = Drive::quiet("settings, new", Args::default());
    assert!(!d.app().c.dirty());
    d.h.state_mut().c.d.p.zoom.steps = 9;
    d.settle();
    assert!(d.app().c.dirty());
    d.open_file(&f);
    assert_eq!(d.app().c.doc_count(), 2, "replaced the changed document");
}

/// 状態を選んで見て回るだけでは印が付かない: 自分の系の値を持つ状態でも、全部 1 の視野の重みを書いたファイルでも、
/// マルチコンフィグの .zmx でも
#[test]
fn flow_choosing_states_is_not_a_change() {
    let dir = Dir::new("states");
    let own = dir.copy("own.json", P17);
    let mut v: Value = serde_json::from_slice(&std::fs::read(&own).unwrap()).unwrap();
    let n = v["fields"]["points"].as_array().unwrap().len();
    v["fields"]["weights"] = serde_json::json!(vec![1.0; n]);
    let half = serde_json::json!([[0.0, 0.0], [0.0, 0.75], [0.0, 1.5]]);
    v["states"][1]["system"] = serde_json::json!({"fields": {"points": half}});
    std::fs::write(&own, v.to_string()).unwrap();
    // .zmx のガラスのカタログ LBSCH は、試験の SCHOTT.AGF と同じ物
    let glass = root().join("tests/glass/SCHOTT.AGF");
    std::fs::copy(glass, dir.0.join("LBSCH.AGF")).unwrap();
    for file in [own, root().join("tests/bs_configs/states.zmx")] {
        let args = Args {
            open: Some(file),
            glass_dirs: vec![dir.0.to_string_lossy().into_owned()],
            ..open(P17)
        };
        let mut d = Drive::quiet("choose states", args);
        assert!(!d.app().c.d.dirty());
        let doc = d.app().c.d.doc.truth_ref().clone();
        let names: Vec<String> = doc.states.iter().map(|s| s.name.clone()).collect();
        assert!(names.len() > 2, "{names:?}");
        for n in names {
            d.choose("State", 0, &n);
            assert!(!d.app().c.d.dirty(), "{n}");
        }
        assert!(*d.app().c.d.doc.truth_ref() == doc);
    }
}

/// 自動保存の置き場（と、ファイルに書いた回数）
#[derive(Default)]
struct Store(HashMap<String, String>, usize);

impl eframe::Storage for Store {
    fn get_string(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }

    fn set_string(&mut self, key: &str, value: String) {
        self.0.insert(key.into(), value);
    }

    fn remove_string(&mut self, key: &str) {
        self.0.remove(key);
    }

    fn flush(&mut self) {
        self.1 += 1;
    }
}

/// 編集した後に手を止めても、自動保存の時刻に 1 回描く（eframe は描いたフレームでしか保存しない。直す前は予約が無く、
/// そのまま落ちると編集が戻らなかった）。保存した後は、次に何か描くまで頼まない
#[test]
fn flow_an_edit_is_saved_after_the_hands_stop() {
    use std::time::Duration;
    let dir = Dir::new("autosave");
    let a = dir.copy("a.json", P11);
    let mut d = Drive::quiet("autosave", open(&a.display().to_string()));
    let next = |d: &mut Drive| {
        d.h.step();
        d.h.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay
    };
    d.h.state_mut().autosave.set_age(Duration::from_secs(10));
    d.add_state();
    d.h.state_mut().autosave.set_age(Duration::from_secs(10));
    let wait = next(&mut d);
    assert!(wait <= Duration::from_secs(21), "no save planned: {wait:?}");
    // 時刻を過ぎたフレームでは頼まない（このフレームの終わりに eframe が保存する）
    d.h.state_mut().autosave.set_age(Duration::from_secs(31));
    let wait = next(&mut d);
    assert!(wait > Duration::from_secs(60), "keeps drawing: {wait:?}");
    let mut kept = Store::default();
    eframe::App::save(d.h.state_mut(), &mut kept);
    assert!(kept.0.contains_key(SESSION_KEY));
    let wait = next(&mut d);
    assert!(
        wait > Duration::from_secs(20) && wait < Duration::from_secs(31),
        "{wait:?}"
    );
}

/// 編集した後に最小化しても、保存の時刻に編集を控える（eframe は描かないフレームでは保存しない。直す前は、最小化したまま
/// 落ちると編集が戻らなかった）。描くフレームは eframe が保存するので、2 回は書かない
#[test]
fn flow_an_edit_is_saved_while_minimized() {
    use std::time::Duration;
    let dir = Dir::new("minimized");
    let a = dir.copy("a.json", P11);
    let mut d = Drive::quiet("minimized", open(&a.display().to_string()));
    d.add_state();
    let mut kept = Store::default();
    // eframe が、描かないフレームで呼ぶ形
    let hidden = |d: &mut Drive, kept: &mut Store, age: u64| {
        let mut raw = egui::RawInput::default();
        let root = raw.viewports.entry(egui::ViewportId::ROOT).or_default();
        root.minimized = Some(true);
        let ctx = d.h.ctx.clone();
        let app = d.h.state_mut();
        app.autosave.set_age(Duration::from_secs(age));
        let _ = ctx.run_logic(&raw, |ctx| app.tick_autosave(ctx, Some(kept)));
    };
    hidden(&mut d, &mut kept, 10);
    assert_eq!(kept.1, 0, "too early");
    hidden(&mut d, &mut kept, 31);
    assert_eq!(kept.1, 1, "not saved while minimized");
    assert!(kept.0.contains_key(SESSION_KEY));
    // 保存した時刻から数え直す
    let ctx = d.h.ctx.clone();
    let app = d.h.state_mut();
    let _ = ctx.run_logic(&Default::default(), |ctx| {
        app.tick_autosave(ctx, Some(&mut kept));
    });
    assert_eq!(kept.1, 1, "saved twice");
    // 描くフレームでは eframe に任せる
    let app = d.h.state_mut();
    app.autosave.set_age(Duration::from_secs(31));
    let _ = ctx.run_ui(Default::default(), |ui| {
        app.tick_autosave(ui.ctx(), Some(&mut kept));
    });
    assert_eq!(kept.1, 1, "saved in a drawn frame");
    // 起動し直すと、最小化の前の編集が戻る
    let ses = kept.0.remove(SESSION_KEY).unwrap();
    drop(d);
    let mut back = Kept::default();
    eframe::Storage::set_string(&mut back, SESSION_KEY, ses);
    let d = Drive::restored("minimized, restarted", back, Args::default());
    assert!(d.app().c.dirty(), "{}", d.app().test_state());
    assert_eq!(d.app().c.d.doc.truth_ref().states.len(), 1);
}
