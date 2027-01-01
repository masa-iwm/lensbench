//! ワークスペース: 左端の列とキーで替え、カード・区画の大きさ・左の区画の一覧・右の設定の既定が場ごとに替わる。どの場のカードも
//! 文書に残る

use super::*;
use crate::app::settings_ui::Shown;
use crate::combo::FigAct;
use lensbench_docedit::board::Card;
use lensbench_docedit::fig_edit::FigEdit;
use lensbench_gui_base::frame::Area;

const P5: &str = "examples/projects/P5_triplet_blocks.json";

impl Drive {
    fn board_cards(&self) -> Vec<(u64, String)> {
        (self.app().c.d.lay.areas.cards.iter())
            .map(|p| match &p.kind {
                Kind::Analysis(a) => (p.id, a.cmd.clone()),
                k => (p.id, format!("{k:?}")),
            })
            .collect()
    }

    fn cmds(&self) -> Vec<String> {
        self.board_cards().into_iter().map(|c| c.1).collect()
    }

    /// Ctrl+k（1 始まりの場の番号）
    pub(super) fn space_key(&mut self, k: egui::Key) {
        self.h.key_press_modifiers(egui::Modifiers::COMMAND, k);
        self.settle();
    }

    /// 今の場の、系が変わると計算し直すカードの結果がどれも今の系のもの
    fn fresh(&self) -> bool {
        let c = &self.app().c;
        c.d.lay.areas.cards.iter().all(|p| {
            !matches!(p.kind, Kind::Analysis(_))
                || (c.d.results.get(&p.id)).is_some_and(|r| r.sys_gen == c.d.sys_gen)
        })
    }
}

/// 評価の場で一覧から解析を足す → 組むに戻ると前のカードのまま → 系を変えて評価に戻ると計算し直す → 設計の場の右の設定は
/// 実行、要素を選ぶとその要素 → 部品を開くと組むの場 → 表の高さは場ごと
#[test]
fn flow_workspaces_have_their_own_cards() {
    let mut d = Drive::new("workspaces", open(P5));
    let build = d.board_cards();
    assert_eq!(d.cmds(), ["spot", "mtf", "wavefront"]);
    d.press("Workspace: Evaluate");
    assert_eq!(d.app().c.s.space, Space::Evaluate);
    assert_eq!(d.cmds(), ["spot", "mtf", "wavefront"]);
    assert!(d.board_cards().iter().all(|c| !build.contains(c)));
    assert!(d.fresh(), "the new cards are computed");
    // 左の区画の一覧から足す
    d.press("+ Relative illumination");
    assert_eq!(
        d.cmds().last().map(String::as_str),
        Some("relative-illumination")
    );
    let h0 = d.app().c.s.frame.size.get(&Area::Table).copied();
    d.h.state_mut().c.s.frame.set(Area::Table, 400.0);
    d.space_key(egui::Key::Num1);
    assert_eq!(d.board_cards(), build);
    assert_eq!(d.app().c.s.frame.size.get(&Area::Table).copied(), h0);
    // しまっている間は計算しない。戻ると計算し直す
    let k = Some(0);
    let act = FigAct::Edit(FigEdit::Gap { k, t: 5.5 });
    d.h.state_mut().c.apply_fig(act);
    d.settle_rest();
    assert!(d.fresh());
    d.space_key(egui::Key::Num2);
    d.settle_rest();
    assert_eq!(d.cmds().len(), 4);
    assert!(d.fresh(), "the cards follow the change");
    assert_eq!(d.app().c.s.frame.size[&Area::Table], 400.0);
    // 設計: 右の設定は、選び直すまで実行
    d.space_key(egui::Key::Num3);
    assert_eq!(d.app().c.settings_shown(), Shown::Run);
    assert_eq!(d.cmds(), ["spot"]);
    d.press("Zoom curves");
    assert_eq!(d.app().c.d.p.run_kind, RunKind::Zoom);
    d.space_key(egui::Key::Num4);
    assert_eq!(d.app().c.d.p.run_kind, RunKind::Tolerance);
    assert_eq!(d.app().c.settings_shown(), Shown::Run);
    assert!(d.board_cards().is_empty());
    d.press("Back to the system properties");
    assert_eq!(d.app().c.settings_shown(), Shown::System);
    // 出力の一覧から、レポートの並びの表
    d.space_key(egui::Key::Num6);
    assert_eq!(d.cmds(), ["bom", "info"]);
    d.press("Report order…");
    let shown = d.app().c.d.lay.areas.shown(Area::Table);
    assert!(shown.is_some_and(|p| p.kind == Kind::ReportOrder));
    // スクリプトも出力の場にある
    d.press("Script");
    assert_eq!(d.app().c.d.p.run_kind, RunKind::Script);
    assert_eq!(d.app().c.s.space, Space::Output);
    // 部品は組むの場にある
    d.menu(&["Add", "Part from the catalog…"]);
    assert_eq!(d.app().c.s.space, Space::Build);
    assert_eq!(d.board_cards(), build);
}

/// どのワークスペースでも、左の区画をたたんだ帯の名前は、開いたときの見出しと同じ。表の帯は中のタブの名前
#[test]
fn flow_folded_names_follow_the_workspace() {
    let mut d = Drive::quiet("folded names", open(P5));
    d.wide();
    let shown = |d: &Drive| {
        let mut out = Vec::new();
        for c in &d.h.output().shapes {
            each_text(&c.shape, &mut |t| {
                if t.angle != 0.0 {
                    out.push(t.galley.text().to_string());
                }
            });
        }
        out
    };
    for (s, name) in Space::ALL.into_iter().zip([
        "Tree",
        "Evaluate",
        "Design",
        "Tolerance",
        "Measure",
        "Output",
    ]) {
        d.h.state_mut().update(Msg::Space(s));
        d.settle();
        d.press(&format!("Collapse {name}"));
        assert_eq!(shown(&d), [name], "[folded names] {s:?}");
        // 開くと、同じ名前の見出しと、その中身が出る
        d.press(&format!("Open {name}"));
        assert!(d.texts().iter().any(|t| t == name), "{s:?}");
        assert!(shown(&d).is_empty());
        // メニューの「エリア」も同じ名前
        d.menu(&["View", "Areas", name]);
        // 印の付く項目はメニューを開いたままにする: 閉じてから見る
        if egui::Popup::is_any_open(&d.h.ctx) {
            egui::Popup::close_all(&d.h.ctx);
        }
        d.settle();
        assert_eq!(shown(&d), [name], "[folded names] menu {s:?}");
        d.press(&format!("Open {name}"));
    }
    d.h.state_mut().update(Msg::Space(Space::Build));
    d.settle();
    d.press("Collapse Tables");
    let mut table = Vec::new();
    for c in &d.h.output().shapes {
        each_text(&c.shape, &mut |t| table.push(t.galley.text().to_string()));
    }
    let want = "Lens Data · States · Notices";
    assert!(table.iter().any(|t| t == want), "{table:?}");
}

/// F11 で図だけにして Esc で戻す。F6 で区画を順に回り、Shift+F6 で逆に
#[test]
fn flow_workspace_keys() {
    let mut d = Drive::new("workspace keys", open(P5));
    d.side_by_side();
    d.hit(egui::Key::F11);
    assert_eq!(d.app().areas_ui.zoomed, Some(Area::Figure));
    d.hit(egui::Key::Escape);
    assert_eq!(d.app().areas_ui.zoomed, None);
    for a in [Area::Structure, Area::Figure, Area::Table] {
        d.hit(egui::Key::F6);
        assert_eq!(d.app().areas_ui.keyed, Some(a));
        let id = egui::Id::unique(("area-key", a));
        assert_eq!(d.h.ctx.memory(|m| m.focused()), Some(id));
    }
    (d.h).key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F6);
    d.settle();
    assert_eq!(d.app().areas_ui.keyed, Some(Area::Figure));
    // 中の欄へ移ると印は消える
    d.hit(egui::Key::Tab);
    assert_eq!(d.app().areas_ui.keyed, None);
}

/// どの場のカードも `gui.board` に残り（最初のままの場は書かない）、開くと場ごとに戻る。別の文書を開いても同じ場のまま
#[test]
fn flow_workspace_cards_are_saved() {
    let mut d = Drive::new("workspace cards", open(P5));
    d.space_key(egui::Key::Num3);
    d.add_analysis("RMS");
    d.space_key(egui::Key::Num5);
    let (b, errs) = d.app().c.board_file();
    assert!(errs.is_empty(), "{errs:?}");
    let names = |v: &[Card]| -> Vec<String> { v.iter().map(|c| c.analysis.name.clone()).collect() };
    assert_eq!(names(&b.cards), ["spot", "mtf", "wavefront"]);
    assert_eq!(
        b.spaces.keys().copied().collect::<Vec<_>>(),
        [Space::Design]
    );
    assert_eq!(names(&b.spaces[&Space::Design]), ["spot", "rms"]);
    let v = b.to_value();
    d.space_key(egui::Key::Num2);
    d.add_analysis("Relative illumination");
    d.h.state_mut().c.open_board(Some(&v), None);
    d.settle();
    // カードの無い場は最初のカードに戻る
    assert_eq!(d.cmds(), ["spot", "mtf", "wavefront"]);
    d.space_key(egui::Key::Num3);
    assert_eq!(d.cmds(), ["spot", "rms"]);
    d.hit_doc_new();
    assert_eq!(d.app().c.s.space, Space::Design);
    assert_eq!(d.app().c.d.lay.areas.space, Space::Design);
    assert_eq!(d.cmds(), ["spot"]);
}

impl Drive {
    /// 新しいタブ
    fn hit_doc_new(&mut self) {
        self.space_key(egui::Key::T);
        assert_eq!(self.app().c.doc_count(), 2);
    }
}

/// パレットで物を探す: メニューの項目（場の切り替え）・ツリーの要素・パラメータの値を変える
#[test]
fn flow_palette_finds_things_and_parameters() {
    let mut d = Drive::new("palette things", open(P5));
    let find = |d: &mut Drive, q: &str| {
        d.space_key(egui::Key::K);
        assert!(d.app().palette.open);
        d.h.event(egui::Event::Text(q.into()));
        d.settle();
        d.hit(egui::Key::Enter);
        assert!(!d.app().palette.open, "{q}");
    };
    find(&mut d, "ctrl+4");
    assert_eq!(d.app().c.s.space, Space::Tolerance);
    let id = d.ids()[0].clone();
    find(&mut d, &format!("Element: {id}"));
    assert_eq!(d.app().c.settings_shown(), Shown::Element);
    // 選んだ物の名前でなく値: 2 面の厚み
    find(&mut d, "2.t = 6.25");
    let t = d.app().c.d.doc.view().gap_after(0).unwrap();
    assert!((t - 6.25).abs() < 1e-9, "{t}");
    // ブロックの名前でも引ける（id の無い空気も）。値も見られる
    let air = format!("{id}_air.t");
    find(&mut d, &format!("{air} = 6.5"));
    let t = d.app().c.d.doc.view().gap_after(0).unwrap();
    assert!((t - 6.5).abs() < 1e-9, "{t}");
    let face = format!("{id}:1.r");
    for n in [air.clone(), face.clone()] {
        d.h.state_mut().c.msgs.push(Msg::AddParam(n));
        d.settle();
    }
    let c = &d.app().c.d;
    assert_eq!(
        c.ses.params,
        [air.as_str(), face.as_str()],
        "{}",
        c.status.text
    );
    assert_eq!(c.sys.param_vals.get(&air), Some(&6.5));
}

/// 選んだまま設計・公差に入ると実行の設定で、同じ物を選び直すとその物に戻る。カードを選んだまま入っても実行
#[test]
fn flow_design_shows_the_run_until_picked_again() {
    let mut d = Drive::quiet("run settings", open(P5));
    let id = d.ids()[1].clone();
    d.press_row(&id);
    assert_eq!(d.app().c.settings_shown(), Shown::Element);
    d.space_key(egui::Key::Num3);
    assert_eq!(d.app().c.settings_shown(), Shown::Run);
    let what = lensbench_docedit::tree::What::Element(id);
    d.h.state_mut().c.msgs.push(Msg::Reveal(what));
    d.settle();
    assert_eq!(d.app().c.settings_shown(), Shown::Element);
    // 選んだカードは設計の場に無いので外れる
    d.space_key(egui::Key::Num2);
    let card = d.app().c.d.lay.areas.cards[0].id;
    let pick = lensbench_docedit::selection::Pick::Card(card);
    d.h.state_mut().c.msgs.push(Msg::Pick(pick.clone()));
    d.settle();
    assert_eq!(d.app().c.settings_shown(), Shown::Card);
    for k in [egui::Key::Num3, egui::Key::Num4] {
        d.h.state_mut().c.msgs.push(Msg::Pick(pick.clone()));
        d.space_key(k);
        assert_eq!(d.app().c.settings_shown(), Shown::Run, "{k:?}");
    }
}

/// 測定の場を開いてから光源を足す・元に戻すと、最初のままのカードは文書に従う。自分で閉じたカードは戻さない
#[test]
fn flow_measure_cards_follow_the_sources() {
    let mut d = Drive::quiet("measure sources", open(P5));
    let saved = |d: &Drive| {
        d.app()
            .c
            .board_file()
            .0
            .spaces
            .contains_key(&Space::Measure)
    };
    for away in [false, true] {
        d.space_key(egui::Key::Num5);
        assert!(d.cmds().is_empty(), "{away}: {:?}", d.cmds());
        if away {
            d.space_key(egui::Key::Num1);
        }
        d.h.state_mut().c.add_thing(crate::combo::add::Add::Source);
        d.settle_rest();
        d.space_key(egui::Key::Num5);
        assert_eq!(d.cmds(), ["power-budget"], "{away}");
        assert!(!saved(&d), "{away}");
        d.h.state_mut().c.msgs.push(Msg::Undo(true, 1));
        d.settle_rest();
    }
    d.h.state_mut().c.msgs.push(Msg::Undo(false, 1));
    d.settle_rest();
    d.h.state_mut().c.d.lay.areas.cards.clear();
    d.h.state_mut().c.add_thing(crate::combo::add::Add::Source);
    d.settle_rest();
    assert!(d.cmds().is_empty(), "{:?}", d.cmds());
    assert!(saved(&d));
}

/// 測定のワークスペースの左の一覧で、足した光束と光源を消す（Delete・右クリック・プロパティの「…」）。Ctrl+Z で 1 段ずつ戻る
#[test]
fn flow_measure_list_removes_beams_and_sources() {
    let mut d = Drive::quiet("measure remove", open(P5));
    d.wide();
    d.space_key(egui::Key::Num5);
    let count = |d: &Drive| {
        let p = d.app().c.d.doc.truth_ref();
        (p.beams.len(), p.sources.len())
    };
    let undo = |d: &mut Drive| {
        d.space_key(egui::Key::Z);
        d.settle_rest();
    };
    d.press("+ Beam");
    d.press("+ Light source");
    d.settle_rest();
    assert_eq!(count(&d), (1, 1));
    let p = d.app().c.d.doc.truth_ref();
    let (beam, source) = (p.beams[0].name.clone(), p.sources[0].id.clone());

    d.press(&beam);
    assert_eq!(d.app().c.settings_shown(), Shown::Beam);
    d.hit(egui::Key::Delete);
    d.settle_rest();
    assert_eq!(count(&d), (0, 1), "Delete on the row");
    undo(&mut d);
    assert_eq!(count(&d), (1, 1));

    d.right_click(&source);
    d.press_role("Remove", egui::accesskit::Role::Button);
    d.settle_rest();
    assert_eq!(count(&d), (1, 0), "the right-click menu");
    undo(&mut d);
    assert_eq!(count(&d), (1, 1));

    d.press(&source);
    d.press("More for the selected item");
    d.press_role("Remove", egui::accesskit::Role::Button);
    d.settle_rest();
    assert_eq!(count(&d), (1, 0), "the menu of the properties");
    undo(&mut d);
    assert_eq!(count(&d), (1, 1));

    // Shift+F10 の欄も同じ
    d.press(&beam);
    d.h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    d.settle();
    d.press_role("Remove", egui::accesskit::Role::Button);
    d.settle_rest();
    assert_eq!(count(&d), (0, 1), "Shift+F10");
}

/// 光束が選んでいる光源は、消す前に聞く。いいえなら残り、はいなら光束は光源を選ばない形に戻る
#[test]
fn flow_removing_a_used_source_asks() {
    let mut d = Drive::quiet("source of a beam", open(P5));
    d.wide();
    d.space_key(egui::Key::Num5);
    d.press("+ Beam");
    d.press("+ Light source");
    d.settle_rest();
    let p = d.app().c.d.doc.truth_ref();
    let (beam, source) = (p.beams[0].name.clone(), p.sources[0].id.clone());
    let mut v = p.beams.clone();
    v[0].source = Some(source.clone());
    let ops = lensbench_docedit::beam_doc::beam_ops(p, &v);
    d.h.state_mut().c.apply_fig(FigAct::Doc(ops));
    d.settle_rest();
    for (answer, left) in [("no", 1), ("yes", 0)] {
        d.press(&source);
        d.hit(egui::Key::Delete);
        d.settle_rest();
        assert_eq!(d.app().c.d.doc.truth_ref().sources.len(), 1, "not yet");
        let q = format!("Beam {beam} uses light source {source}.");
        let text = by().predicate(move |n| n.value().is_some_and(|t| t.starts_with(&q)));
        assert!(d.h.query_all(text).next().is_some());
        d.press(answer);
        d.settle_rest();
        let p = d.app().c.d.doc.truth_ref();
        assert_eq!(p.sources.len(), left, "{answer}");
        assert_eq!(p.beams[0].source.is_some(), left == 1, "{answer}");
    }
}

/// 測定のワークスペースの一覧で、光束と光源を Ctrl+D で写し、Alt+↑ で前へ動かす（右クリックでも）。写しを選び、1 回が 1 段で戻る
#[test]
fn flow_measure_list_copies_and_moves() {
    let mut d = Drive::quiet("measure copy", open(P5));
    d.wide();
    d.space_key(egui::Key::Num5);
    let names = |d: &Drive| -> [Vec<String>; 2] {
        let p = d.app().c.d.doc.truth_ref();
        [
            p.beams.iter().map(|b| b.name.clone()).collect(),
            p.sources.iter().map(|s| s.id.clone()).collect(),
        ]
    };
    d.press("+ Beam");
    d.press("+ Light source");
    d.settle_rest();
    let was = names(&d);
    assert_eq!(was, [vec!["beam1"], vec!["S1"]]);

    d.press("beam1");
    d.space_key(egui::Key::D);
    d.settle_rest();
    assert_eq!(names(&d)[0], ["beam1", "beam2"]);
    assert_eq!(
        *d.app().c.d.p.sel.pick(),
        lensbench_docedit::selection::Pick::Beam("beam2".into())
    );
    d.press("beam2");
    for want in [["beam2", "beam1"], ["beam2", "beam1"]] {
        // 端の先へは動かない
        d.h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowUp);
        d.settle_rest();
        assert_eq!(names(&d)[0], want);
    }
    d.h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowDown);
    d.settle_rest();
    assert_eq!(names(&d)[0], ["beam1", "beam2"], "the row keeps the keys");

    d.right_click("S1");
    d.press_role("Duplicate", egui::accesskit::Role::Button);
    d.settle_rest();
    assert_eq!(names(&d)[1], ["S1", "S2"]);
    d.right_click("S1");
    d.press_role("Later", egui::accesskit::Role::Button);
    d.settle_rest();
    assert_eq!(names(&d)[1], ["S2", "S1"]);
    for _ in 0..5 {
        d.space_key(egui::Key::Z);
        d.settle_rest();
    }
    assert_eq!(names(&d), was);
}

/// 参照光の光束を写しても（Ctrl+D・右クリック）、参照光は 1 つのまま。写しは役割の無い光束で、1 回が 1 段で戻る
#[test]
fn flow_copy_a_reference_beam() {
    use lensbench_project::BeamRole;
    let mut d = Drive::quiet(
        "reference copy",
        open("examples/projects/P20_mach_zehnder.json"),
    );
    d.space_key(egui::Key::Num5);
    let roles = |d: &Drive| -> Vec<Option<BeamRole>> {
        let p = d.app().c.d.doc.truth_ref();
        p.beams.iter().map(|b| b.role).collect()
    };
    let was = roles(&d);
    let at = was.iter().position(|r| *r == Some(BeamRole::Reference));
    let at = at.expect("a reference beam");
    let name = d.app().c.d.doc.truth_ref().beams[at].name.clone();
    let mut want = was.clone();
    want.insert(at + 1, None);
    for menu in [false, true] {
        match menu {
            true => {
                d.right_click(&name);
                d.press_role("Duplicate", egui::accesskit::Role::Button);
            }
            false => {
                d.press(&name);
                d.space_key(egui::Key::D);
            }
        }
        d.settle_rest();
        assert_eq!(roles(&d), want, "{menu}");
        let status = &d.app().c.d.status;
        assert!(!status.error, "{menu}: {}", status.text);
        d.space_key(egui::Key::Z);
        d.settle_rest();
        assert_eq!(roles(&d), was, "{menu}");
    }
}

/// 評価の場のカードを別のウィンドウに出し、組むに替えてから戻す → 評価のボードの元の位置に戻り、組むのカードは変わらない。
/// 出している間に保存するボードでも、評価の場のカードのまま
#[test]
fn flow_a_window_returns_to_its_own_workspace() {
    let mut d = Drive::new("window workspace", open(P5));
    let build = d.board_cards();
    d.press("Workspace: Evaluate");
    let evaluate = d.board_cards();
    d.h.state_mut().detach(evaluate[1].0, None);
    d.settle();
    assert_eq!(d.board_cards().len(), 2);
    d.press("Workspace: Build");
    assert_eq!(d.board_cards(), build);
    let (b, errs) = d.app().c.board_file();
    assert!(errs.is_empty(), "{errs:?}");
    // 出したカードも、出した場の 3 枚のうちに入る
    assert_eq!(b.cards.len(), 3);
    assert_eq!(b.spaces[&Space::Evaluate].len(), 3);
    d.h.state_mut().close_windows(None);
    d.settle();
    assert_eq!(d.board_cards(), build);
    d.press("Workspace: Evaluate");
    assert_eq!(d.board_cards(), evaluate);
}

/// 「自動で更新」が切なら、計算していないカードのあるワークスペースへ移っても計算しない。「更新」で計算する
#[test]
fn flow_a_workspace_waits_for_the_update() {
    let mut d = Drive::quiet("held workspace", open(P5));
    d.h.state_mut().c.s.auto_update = false;
    d.h.state_mut().update(Msg::Space(Space::Evaluate));
    d.settle();
    let held = "Not computed yet (press Compute or Update)";
    let (ids, none): (Vec<u64>, bool) = {
        let c = &d.app().c;
        let ids: Vec<u64> = c.d.lay.areas.cards.iter().map(|p| p.id).collect();
        let none = ids.iter().all(|i| c.d.results[i].value.is_none());
        (ids, none)
    };
    assert!(!ids.is_empty() && none);
    assert!(d.texts().iter().any(|t| t == held), "{:?}", d.texts());
    d.press("Update");
    d.settle();
    let c = &d.app().c;
    assert!(ids.iter().all(|i| c.d.results[i].value.is_some()));
    assert!(!d.texts().iter().any(|t| t == held));
}
