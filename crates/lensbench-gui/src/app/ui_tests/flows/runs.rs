//! 実行（最適化・レンズの差し替え・ズームカーブ・公差・温度の状態・解析で共通の枠）の操作: 上の帯のボタン・右の設定・表の
//! タブで回し、結果のカードで適用・取り消し、引き出しの履歴で比べる

use super::*;
use crate::run_data::Run;

const P6: &str = "examples/projects/P6_states_focus_group.json";

/// 上の帯の、種類 k を回すボタンの名前
fn run_name(k: RunKind) -> String {
    format!("▶ {} (F9)", k.label())
}

impl Drive {
    /// 上の帯のボタンで今の種類を回す
    fn press_run(&mut self) {
        let k = self.app().c.d.p.run_kind;
        self.press(&run_name(k));
    }

    /// 上の帯の引き出しを開いて name を押す
    fn in_drawer(&mut self, name: &str) {
        self.press("Runs");
        self.press(name);
        self.hit(egui::Key::Escape);
    }

    /// 種類 k の実行のカードの数
    fn run_cards(&self) -> usize {
        let a = &self.app().c.d.lay.areas;
        (a.cards.iter())
            .filter(|p| matches!(p.kind, Kind::Run(_)))
            .count()
    }

    /// 種類 k で見ている実行
    fn run(&self, k: RunKind) -> &Run {
        (self.app().c.d.p.runs.shown(k)).unwrap_or_else(|| panic!("[{}] no run", self.flow))
    }

    /// 最後の空気だけを変数にした最適化のパネルを出す
    fn optimize_panel(&mut self) {
        self.menu(&["Panels", "Run: Optimize"]);
        let c = &mut self.h.state_mut().c;
        let img = c.d.sys.ld_rows.len().saturating_sub(1);
        c.d.p.opt.vars = vec![crate::optim_panel::VarRow {
            name: format!("{}.t", img.saturating_sub(1)),
            ..Default::default()
        }];
        self.settle();
    }

    /// 文字だけの部品に text が出ているか（ラベルの字は要素の木の値に入る）
    fn says(&self, text: &str) -> bool {
        let text = text.to_owned();
        let p = by().predicate(move |n| n.value().is_some_and(|v| v == text));
        self.h.query_all(p).next().is_some()
    }

    fn hit(&mut self, k: egui::Key) {
        self.h.key_press(k);
        self.settle();
    }
}

/// 最適化: 回す → 結果 → 「適用」で文書が変わる → 「適用を取り消す」で元の文書 → もう一度反映できる →
/// Ctrl+Z でも印が外れる → 文書を変えた後は断る
#[test]
fn flow_run_apply_and_revert() {
    let mut d = Drive::new("run apply", open(P6));
    d.optimize_panel();
    let t0 = d.app().c.d.doc.truth_ref().clone();
    let truth = |d: &Drive| d.app().c.d.doc.truth_ref().clone();
    d.press_run();
    let k = RunKind::Optimize;
    let id = d.run(k).id;
    assert_eq!(d.run(k).error(), None);
    assert!(d.run(k).secs.is_some() && !d.run(k).summary.metrics.is_empty());
    d.expect("Optimize #1", "no result");
    d.press("Apply");
    let t1 = truth(&d);
    assert!(t1 != t0, "[run apply] the document didn't change");
    assert!(d.run(k).applied.is_some());
    assert!(d.says("Applied"), "no mark");
    d.press("Undo apply");
    assert!(truth(&d) == t0, "[run apply] not reverted");
    assert!(d.run(k).applied.is_none() && d.run(k).note.is_none());
    // 戻した後は同じ結果をまた反映できる。Ctrl+Z で戻しても印が外れる
    d.press("Apply");
    assert!(truth(&d) == t1 && d.run(k).applied.is_some());
    d.h.state_mut().c.msgs.push(Msg::Undo(true, 1));
    d.settle();
    assert!(truth(&d) == t0, "[run apply] not undone");
    assert!(
        d.run(k).applied.is_none(),
        "[run apply] the mark stays after Undo"
    );
    // 文書を変えた後の古い結果は当てず、理由を出す
    let mut t2 = t0.clone();
    t2.aperture.value *= 0.9;
    let ops = lensbench_project::doc_ops::diff(&t0, &t2).unwrap();
    d.h.state_mut().c.apply_doc_ops(&ops).unwrap();
    d.settle();
    d.press("Apply");
    assert!(truth(&d) == t2);
    let r = d.app().c.d.p.runs.get(id).unwrap();
    assert!(r.applied.is_none() && r.note.is_some());
}

/// 履歴: F9 で 2 回回す → 引き出しで前の実行と比べる → 前の実行を見て、その設定を戻す → 種類を公差に替えて回す（カードが
/// 並ぶ）→ 履歴の行で最適化に戻る → 消すとカードも外れる
#[test]
fn flow_run_history_and_comparison() {
    let mut d = Drive::new("run history", open(P6));
    d.optimize_panel();
    let k = RunKind::Optimize;
    d.type_into("Max iterations", 0, "3");
    d.hit(egui::Key::F9);
    let a = d.run(k).id;
    d.type_into("Max iterations", 0, "8");
    d.hit(egui::Key::F9);
    let b = d.run(k).id;
    assert!(b > a, "[run history] F9 didn't start a run");
    assert_eq!(d.app().c.d.p.runs.list().len(), 2);
    d.in_drawer("Compare");
    d.expect("Comparison", "no comparison");
    assert!(
        d.says("Settings that differ"),
        "no settings in the comparison"
    );
    assert!(d.says("iters"), "the changed setting is not listed");
    // 前の実行を見る
    d.in_drawer("#1 Optimize");
    assert_eq!(d.run(k).id, a);
    d.expect("Optimize #1", "the older result");
    d.press("Use its settings");
    assert_eq!(d.app().c.d.p.opt.val("iters"), json!(3));
    // 同じ枠で公差を回す
    d.in_drawer("Tolerance");
    assert_eq!(d.app().c.d.p.run_kind, RunKind::Tolerance);
    d.type_into("Trials", 0, "5");
    d.press_run();
    let t = d.run(RunKind::Tolerance);
    assert_eq!(t.error(), None);
    assert!(t.summary.metrics.iter().any(|m| m.0 == "Mean merit"));
    assert_eq!(d.run_cards(), 2);
    // 履歴の最適化の行で種類も戻る
    d.in_drawer("#2 Optimize");
    assert_eq!(d.app().c.d.p.run_kind, k);
    assert_eq!(d.run(k).id, b);
    assert_eq!(d.run_cards(), 2);
    d.in_drawer("Clear the history");
    assert!(d.app().c.d.p.runs.is_empty());
    assert_eq!(d.run_cards(), 0);
    d.expect(&run_name(k), "the button is gone");
}

/// 右の設定と表のタブ: 変数が無い間は回さずに理由を見せる → 変数のタブで足すと回せる → 表の頭で種類を替える → 公差の
/// 表・補償子 → 欄の誤りで回せない → 「…」から設定を保存 → 引き出しで種類を替えると表と設定も替わる
#[test]
fn flow_run_settings_and_tables() {
    let mut d = Drive::quiet("run settings", p22());
    let shown = |d: &Drive, t: &str| d.h.query_by_label(t).is_some();
    // 何も決めずに押すと、回さずに右の設定と変数の表を出す
    d.press_run();
    assert!(d.app().c.d.p.runs.is_empty());
    let why =
        "⚠ Add at least one variable (a name like 4.t in the Variables tab, or pick with […])";
    assert!(d.says(why), "[run settings] no reason");
    d.type_into("7.t, lens2.tx, …", 0, "3.t");
    assert_eq!(d.app().c.d.p.opt.vars.len(), 1);
    assert!(!d.says(why));
    // 差し替え: 玉を足して、数えるだけ
    d.in_drawer("Lens swap");
    assert_eq!(d.app().c.d.p.run_kind, RunKind::Swap);
    d.press("Add lens");
    assert_eq!(d.app().c.d.p.swap.slots.len(), 1);
    d.expect("Count sets", "no count button");
    // 公差: 公差・変数（補償子）・メリット関数の表。変数の表の頭で種類を替えると右の設定も替わる
    d.in_drawer("Tolerance");
    d.expect("Add a tolerance", "no tolerances table");
    d.press("Table: Variables");
    assert!(!shown(&d, "Add a tolerance"));
    d.choose("Run type", 1, "Optimize");
    assert_eq!(d.app().c.d.p.run_kind, RunKind::Optimize);
    d.expect("7.t, lens2.tx, …", "the table was changed");
    // 欄の誤り
    d.in_drawer("Tolerance");
    let set = |d: &mut Drive, v: &str| {
        let c = &mut d.h.state_mut().c;
        c.d.p.tol.set.insert("percentiles".into(), v.into());
        d.settle();
    };
    set(&mut d, "abc");
    let e = d.app().c.d.p.tol.spec().unwrap_err();
    assert!(d.says(&format!("⚠ {e}")));
    d.press_run();
    assert!(d.app().c.d.p.runs.is_empty());
    set(&mut d, "50");
    assert!(d.app().c.run_ready(RunKind::Tolerance).is_ok());
    // 設定の保存
    let dir = std::env::temp_dir().join(format!("lb-run-settings-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("tolerance.json");
    crate::files::answer_next(Some(out.clone()));
    d.press("More run commands");
    d.press("Save settings…");
    assert!(out.exists(), "[run settings] not saved");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回している間は上の帯のボタンが「止める」になり、押すと止まる。カードは閉じても履歴から戻せる
#[test]
fn flow_run_button_stops_and_card_returns() {
    let mut d = Drive::quiet("run button", open(P6));
    let k = RunKind::Nsc;
    d.menu(&["Panels", "Run: Non-sequential trace"]);
    let set = |d: &mut Drive, grid: &str| {
        let cfg = d.h.state_mut().c.d.p.ana.cfg_mut(k).unwrap();
        cfg.args.insert("grid".into(), grid.into());
    };
    set(&mut d, "1001");
    d.h.state_mut().c.msgs.push(Msg::Run(RunAct::Start(k)));
    d.h.run_steps(3);
    assert!(d.app().c.d.p.runs.running(k).is_some(), "ended too soon");
    d.press("■ Stop Non-sequential trace (F9)");
    assert_eq!(d.run(k).state, lensbench_docedit::runs::RunState::Stopped);
    set(&mut d, "5");
    d.press_run();
    assert_eq!(d.run_cards(), 1);
    d.press("Close Non-sequential trace #2");
    assert_eq!(d.run_cards(), 0);
    assert_eq!(d.app().c.d.p.runs.list().len(), 2);
    d.in_drawer("#1 Non-sequential trace");
    assert_eq!(d.run_cards(), 1);
    d.expect("Non-sequential trace #1", "the card didn't come back");
}

/// 別のファイルを開くと履歴はそのファイルのものになり、「元に戻す」で前のファイルに戻ると前の履歴も戻る
#[test]
fn flow_run_history_follows_the_document() {
    let mut d = Drive::quiet("run history document", open(P6));
    d.optimize_panel();
    d.press("Table: Merit function");
    d.press("Evaluate");
    assert!(d.run(RunKind::Optimize).check);
    d.h.state_mut().c.msgs.push(Msg::New);
    d.settle();
    assert!(d.app().c.d.p.runs.is_empty());
    d.h.state_mut().c.msgs.push(Msg::Undo(true, 1));
    d.settle();
    assert_eq!(d.app().c.d.p.runs.list().len(), 1);
}

const P22: &str = "examples/projects/P22_swap_ideal_pair.json";

/// P22 で差し替え探索を始め、then の操作を続けて送ってから終わりを待つ。返すのは実行の番号
fn swap_then(d: &mut Drive, then: Vec<Msg>) -> u64 {
    let f = std::fs::read_to_string(root().join(P22)).unwrap();
    let f: serde_json::Value = serde_json::from_str(&f).unwrap();
    let c = &mut d.h.state_mut().c;
    c.d.p.swap.set_spec(&f["design"]["swap"]).unwrap();
    c.msgs.push(Msg::Run(RunAct::Start(RunKind::Swap)));
    c.msgs.extend(then);
    d.h.run_steps(1);
    let t0 = Instant::now();
    while d.app().c.d.p.runs.running(RunKind::Swap).is_some() {
        assert!(t0.elapsed() < Duration::from_secs(90), "the search hangs");
        d.h.run_steps(2);
        std::thread::sleep(Duration::from_millis(10));
    }
    d.settle();
    d.run(RunKind::Swap).id
}

fn p22() -> Args {
    Args {
        lens_dirs: vec![root().join("examples/lenses").display().to_string()],
        ..open(P22)
    }
}

/// 差し替え探索: 組を入れ、続けて別の組に替え、元に戻す。文書を変えた後の組は入れずに理由を出す
#[test]
fn flow_run_swap_refuses_a_changed_system() {
    let mut d = Drive::quiet("run swap", p22());
    let id = swap_then(&mut d, Vec::new());
    let truth = |d: &Drive| d.app().c.d.doc.truth_ref().clone();
    let put = |d: &mut Drive, a: RunAct| {
        d.h.state_mut().c.msgs.push(Msg::Run(a));
        d.settle();
    };
    let t0 = truth(&d);
    put(&mut d, RunAct::Apply(id, Some(0)));
    let t1 = truth(&d);
    assert!(t1 != t0 && d.run(RunKind::Swap).applied.is_some());
    // 2 枚組は後ろに空気を足す。別の組は、前の組を戻した文書に入れたのと同じになる
    put(&mut d, RunAct::Apply(id, Some(1)));
    let t2 = truth(&d);
    assert!(t2 != t1, "[run swap] the second set isn't put in");
    put(&mut d, RunAct::Revert(id));
    assert!(truth(&d) == t0);
    put(&mut d, RunAct::Apply(id, Some(1)));
    assert!(truth(&d) == t2);
    put(&mut d, RunAct::Revert(id));
    let mut t2 = t0.clone();
    t2.aperture.value *= 0.5;
    let ops = lensbench_project::doc_ops::diff(&t0, &t2).unwrap();
    d.h.state_mut().c.apply_doc_ops(&ops).unwrap();
    d.settle();
    put(&mut d, RunAct::Apply(id, Some(0)));
    let r = d.run(RunKind::Swap);
    assert!(truth(&d) == t2 && r.applied.is_none() && r.note.is_some());
}

/// 差し替え探索を回している間に別の文書を開いた: 終わった実行の組は、同じ id のブロックがあっても入らない
#[test]
fn flow_run_swap_refuses_another_document() {
    let mut v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(root().join(P22)).unwrap()).unwrap();
    v["aperture"]["value"] = json!(v["aperture"]["value"].as_f64().unwrap() * 0.5);
    let dir = std::env::temp_dir().join(format!("lb_run_swap_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("other.json");
    std::fs::write(&p, v.to_string()).unwrap();
    let mut d = Drive::quiet("run swap document", p22());
    let id = swap_then(&mut d, vec![Msg::New, Msg::OpenFile(p)]);
    let t0 = d.app().c.d.doc.truth_ref().clone();
    assert!(!t0.blocks.is_empty(), "[run swap document] not opened");
    d.h.state_mut()
        .c
        .msgs
        .push(Msg::Run(RunAct::Apply(id, Some(0))));
    d.settle();
    let r = d.run(RunKind::Swap);
    assert!(*d.app().c.d.doc.truth_ref() == t0 && r.applied.is_none() && r.note.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 熱の構成: ファイルのメニューで実行のパネルが出る → 温度が無いと押せない → 回す → 結果の表 → .zmx に書き出す（文書は
/// 変わらない）→ 履歴に残る → 系を変えた後は書かずに理由を出す
#[test]
fn flow_run_thermal_and_export() {
    let mut d = Drive::new("run thermal", open(P6));
    let t0 = d.app().c.d.doc.truth_ref().clone();
    d.menu(&["File", "Make thermal configurations…"]);
    let k = RunKind::Thermal;
    assert_eq!(d.app().c.d.p.run_kind, k);
    assert!(d.app().c.run_ready(k).is_err());
    d.type_into("Temperatures [°C]", 0, "-20, 60");
    d.press_run();
    let id = d.run(k).id;
    assert_eq!(d.run(k).error(), None);
    let Some(crate::run_data::RunResult::Thermal(r)) = &d.run(k).result.result else {
        panic!("[run thermal] no result");
    };
    assert_eq!(r.configs.len(), 3);
    assert_eq!(d.run(k).summary.metrics[0].0, "Largest focus shift");
    d.expect("Thermal states #1", "no result");
    let dir = std::env::temp_dir().join(format!("lensbench-thermal-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("thermal.zmx");
    crate::files::answer_next(Some(out.clone()));
    d.press("Export to .zmx…");
    let text = std::fs::read(&out).unwrap_or_else(|e| panic!("[run thermal] {e}"));
    let text = String::from_utf8_lossy(&text).replace('\0', "");
    assert!(text.contains("TEMP"), "[run thermal] no temperature row");
    std::fs::remove_file(&out).unwrap();
    assert!(*d.app().c.d.doc.truth_ref() == t0, "the document changed");
    // 系を変えた後の古い結果は書かない
    let mut t1 = t0.clone();
    t1.aperture.value *= 0.9;
    let ops = lensbench_project::doc_ops::diff(&t0, &t1).unwrap();
    d.h.state_mut().c.apply_doc_ops(&ops).unwrap();
    d.settle();
    d.press("Export to .zmx…");
    assert!(!out.exists(), "[run thermal] an old result was exported");
    assert!(d.app().c.d.p.runs.get(id).unwrap().note.is_some());
    // 回し直せば書ける
    d.press_run();
    crate::files::answer_next(Some(out.clone()));
    d.press("Export to .zmx…");
    assert!(out.exists(), "[run thermal] not exported after a new run");
    let _ = std::fs::remove_dir_all(&dir);
}

impl Drive {
    /// 種類 k で見ている実行の、解析の結果
    fn run_json(&self, k: RunKind) -> serde_json::Value {
        assert_eq!(self.run(k).error(), None, "[{}]", self.flow);
        match &self.run(k).result.result {
            Some(crate::run_data::RunResult::Analysis(v)) => (**v).clone(),
            r => panic!("[{}] no analysis result: {r:?}", self.flow),
        }
    }

    /// レイアウト図に重ねた非順次の枝の数
    fn branches(&self) -> usize {
        crate::nsc_view::stray(&self.h.ctx).map_or(0, |s| s.lines.len())
    }
}

/// 非順次の追跡: 実行のパネルで回す → 照度と経路の表、枝がレイアウト図に重なる → 設定を変えても回すまで結果は前のまま →
/// 回し直して比べる → 重ねるのをやめると枝が消える → 系を変えると枝は出さずに理由を出し、元に戻すとまた重なる →
/// 同じ設定のカードをボードに足す
#[test]
fn flow_run_nsc_and_branches() {
    let mut d = Drive::new("run nsc", open(P6));
    let k = RunKind::Nsc;
    d.menu(&["Panels", "Run: Non-sequential trace"]);
    d.press_run();
    let a = d.run_json(k);
    assert!(a["detectors"][0]["power_w"].as_f64().unwrap() > 0.0);
    assert_eq!(d.run(k).summary.metrics[0].0, "Detected power");
    d.expect("Non-sequential trace #1", "no result");
    assert!(d.branches() > 0, "[run nsc] no branches on the layout");
    d.type_into("Pupil ray grid", 0, "9");
    assert_eq!(d.app().c.d.p.runs.list().len(), 1, "a field started a run");
    d.press_run();
    let b = d.run_json(k);
    assert_ne!(a["source_rays"], b["source_rays"]);
    d.in_drawer("Compare");
    assert!(d.says("grid"), "the changed setting is not listed");
    d.press("Show on the layout");
    assert_eq!(d.branches(), 0);
    d.press("Show on the layout");
    let n = d.branches();
    assert!(n > 0);
    // 系を変えた後の古い枝は重ねない
    let t0 = d.app().c.d.doc.truth_ref().clone();
    let mut t1 = t0.clone();
    t1.aperture.value *= 0.9;
    let ops = lensbench_project::doc_ops::diff(&t0, &t1).unwrap();
    d.h.state_mut().c.apply_doc_ops(&ops).unwrap();
    d.settle();
    assert_eq!(d.branches(), 0, "[run nsc] old branches on the new system");
    assert!(d.says(
        "The system changed after this run, so its branches are not drawn on the layout (run again)"
    ));
    d.h.state_mut().c.msgs.push(Msg::Undo(true, 1));
    d.settle();
    assert_eq!(d.branches(), n, "[run nsc] the branches don't come back");
    d.press("Add to the board");
    let card = d.expect_result("nsc");
    assert_eq!(card["grid"], json!(9), "{card}");
}

/// 迷光の PST とゴースト: 札で替えて回す。設定は種類ごとに別で、プロジェクトの `design.analyses` に入って戻る
#[test]
fn flow_run_pst_and_ghosts() {
    let mut d = Drive::new("run pst", open(P6));
    d.menu(&["Panels", "Run: Stray light PST"]);
    d.type_into("Source angles", 0, "0, 7");
    d.press_run();
    let v = d.run_json(RunKind::Pst);
    assert_eq!(v["angles"].as_array().unwrap().len(), 2);
    assert!(d
        .run(RunKind::Pst)
        .summary
        .values
        .iter()
        .any(|x| x.0 == "PST at 7.0°"));
    d.in_drawer("Ghosts");
    d.press_run();
    let v = d.run_json(RunKind::Ghost);
    let n = v["ghosts"].as_array().unwrap().len();
    assert!(n > 0);
    let m = &d.run(RunKind::Ghost).summary.metrics;
    assert!(m.iter().any(|m| m.0 == "Ghosts" && m.1 == n as f64));
    d.expect("Ghosts #2", "no table");
    let saved = d.app().c.panels_value();
    assert_eq!(saved["analyses"], json!({"pst": {"angles": [0, 7]}}));
    let c = &mut d.h.state_mut().c;
    c.d.p.ana = Default::default();
    c.set_panels(&saved);
    assert_eq!(c.panels_value()["analyses"], saved["analyses"]);
}

/// 長い非順次の追跡を途中で止める: 誤りにならず、結果なしの「停止」で履歴に残る。止めた後もまた回せる
#[test]
fn flow_run_nsc_stops() {
    let mut d = Drive::quiet("run nsc stop", open(P6));
    let k = RunKind::Nsc;
    d.menu(&["Panels", "Run: Non-sequential trace"]);
    let set = |d: &mut Drive, grid: &str| {
        let cfg = d.h.state_mut().c.d.p.ana.cfg_mut(k).unwrap();
        cfg.args.insert("grid".into(), grid.into());
    };
    set(&mut d, "1001");
    d.h.state_mut().c.msgs.push(Msg::Run(RunAct::Start(k)));
    // 進みが出てから止める
    let t0 = Instant::now();
    loop {
        d.h.run_steps(1);
        assert!(d.app().c.d.p.runs.running(k).is_some(), "ended too soon");
        if d.app().c.run_progress(k).is_some_and(|p| p.done > 0) {
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(60), "no progress");
        std::thread::sleep(Duration::from_millis(5));
    }
    d.h.state_mut().c.msgs.push(Msg::Run(RunAct::Stop(k)));
    d.settle();
    let r = d.run(k);
    assert_eq!(r.state, lensbench_docedit::runs::RunState::Stopped);
    assert!(r.result.result.is_none());
    assert!(d.says("Stopped before the end, so there is no result"));
    set(&mut d, "5");
    d.press_run();
    d.run_json(k);
}

/// 迷光の PST を回している間に待たせた非順次の追跡を止めると、非順次だけが始まらずに終わり、PST は最後まで回る
#[test]
fn flow_run_stop_a_waiting_run() {
    let mut d = Drive::quiet("run stop waiting", open(P6));
    let (pst, nsc) = (RunKind::Pst, RunKind::Nsc);
    d.menu(&["Panels", "Run: Non-sequential trace"]);
    for (k, grid) in [(pst, "101"), (nsc, "1001")] {
        let c = &mut d.h.state_mut().c;
        let cfg = c.d.p.ana.cfg_mut(k).unwrap();
        cfg.args.insert("grid".into(), grid.into());
        c.msgs.push(Msg::Run(RunAct::Start(k)));
        d.h.run_steps(2);
    }
    let running = |d: &Drive, k| d.app().c.d.p.runs.running(k).is_some();
    let t0 = Instant::now();
    while d.app().c.run_progress(pst).is_none() {
        assert!(running(&d, pst), "ended too soon");
        assert!(t0.elapsed() < Duration::from_secs(60), "no progress");
        d.h.run_steps(1);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(running(&d, nsc));
    let stop = Msg::Run(RunAct::Stop(nsc));
    d.h.state_mut().c.msgs.push(stop);
    d.h.run_steps(2);
    // 待っていた方はすぐ終わり、回っている方はそのまま
    assert!(running(&d, pst));
    let r = d.run(nsc);
    assert_eq!(r.state, lensbench_docedit::runs::RunState::Stopped);
    assert!(r.result.result.is_none());
    d.settle();
    let r = d.run(pst);
    assert_eq!(r.state, lensbench_docedit::runs::RunState::Done);
    assert!(r.result.result.is_some());
    assert_eq!(d.app().c.d.p.runs.list().len(), 2);
}
