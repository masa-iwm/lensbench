//! 実行（最適化・レンズの差し替え・ズームカーブ・公差・温度の状態・解析で共通の枠）の操作: 上の帯のボタン・右の設定・表の
//! タブで回し、結果のカードで適用・取り消し、引き出しの履歴で比べる

use super::*;
use crate::run_data::{Run, RunResult};

const P6: &str = "examples/projects/P6_states_focus_group.json";

/// 上の帯の、種類 k を回すボタンの名前
fn run_name(k: RunKind) -> String {
    format!("▶ {} (F9)", k.label())
}

impl Drive {
    /// 上の帯のボタンで今の種類を回す
    pub(super) fn press_run(&mut self) {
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
    pub(super) fn run(&self, k: RunKind) -> &Run {
        (self.app().c.d.p.runs.shown(k)).unwrap_or_else(|| panic!("[{}] no run", self.flow))
    }

    /// 最後の空気だけを変数にした最適化のパネルを出す
    pub(super) fn optimize_panel(&mut self) {
        self.menu(&["Run", "Optimize"]);
        let c = &mut self.h.state_mut().c;
        let img = c.d.sys.ld_rows.len().saturating_sub(1);
        c.d.p.opt.vars = vec![lensbench_gui_model::run_set::opt::VarRow {
            name: format!("{}.t", img.saturating_sub(1)),
            ..Default::default()
        }];
        self.settle();
    }

    /// 文字だけの部品に text が出ているか（ラベルの字は要素の木の値に入る）
    pub(super) fn says(&self, text: &str) -> bool {
        self.said(text) > 0
    }

    /// 字 text が画面にいくつあるか（設定の欄の名前と、比べる表の行は同じ字）
    fn said(&self, text: &str) -> usize {
        let text = text.to_owned();
        let p = by().predicate(move |n| n.value().is_some_and(|v| v == text));
        self.h.query_all(p).count()
    }

    /// カード title の道具 tools が、題と同じ 1 行にあるか
    fn one_line(&mut self, title: &str, tools: &[&str]) {
        let y = self.find(title, None).center().y;
        for t in tools {
            let v = self.rects(&named(t, None));
            assert!(
                v.iter().any(|r| (r.center().y - y).abs() < 4.0),
                "[{}] {t} is not on the line of {title}: {v:?}, y {y}",
                self.flow
            );
        }
    }

    /// 種類 k の実行のカードの「…」の項目を押す
    fn run_menu(&mut self, k: RunKind, item: &str) {
        let title = format!("{} #{}", k.label(), self.run(k).id);
        self.press_near("More actions", &title);
        self.press(item);
    }

    pub(super) fn hit(&mut self, k: egui::Key) {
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
    d.one_line("Optimize #1", &["More actions", "Apply"]);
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
    // やり直せば反映した文書なので、印も「適用を取り消す」も戻る
    d.h.state_mut().c.msgs.push(Msg::Undo(false, 1));
    d.settle();
    assert!(truth(&d) == t1 && d.run(k).applied.is_some());
    d.press("Undo apply");
    assert!(truth(&d) == t0 && d.run(k).applied.is_none());
    // ダブルクリックの 2 回目は、入れ替わったボタンを押さない
    d.wait(1.0);
    let at = d.find("Apply", None).center();
    d.double_click_at(at);
    assert!(truth(&d) == t1 && d.run(k).applied.is_some());
    d.wait(1.0);
    d.press("Undo apply");
    assert!(truth(&d) == t0 && d.run(k).applied.is_none());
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
    // 入れた値を後から変えたら取り消せない。理由は実行と下の行の両方に
    let back = lensbench_project::doc_ops::diff(&t2, &t0).unwrap();
    d.h.state_mut().c.apply_doc_ops(&back).unwrap();
    d.settle();
    d.press("Apply");
    assert!(truth(&d) == t1);
    let mut t3 = t1.clone();
    let k = (0..t1.blocks.len()).find(|&i| t0.blocks[i] != t1.blocks[i]);
    match &mut t3.blocks[k.unwrap()] {
        lensbench_project::Block::Air { t, .. } => *t += 1.0,
        b => panic!("{b:?}"),
    }
    let ops = lensbench_project::doc_ops::diff(&t1, &t3).unwrap();
    d.h.state_mut().c.apply_doc_ops(&ops).unwrap();
    d.settle();
    d.wait(1.0);
    d.press("Undo apply");
    assert!(truth(&d) == t3);
    let c = &d.app().c.d;
    let why = c.p.runs.get(id).unwrap().note.as_deref();
    assert!(why.is_some_and(|w| w.contains("cannot be reverted")));
    assert!(c.status.error && Some(c.status.text.as_str()) == why);
}

/// 結果の一番上の「まだ適用していません」の「適用」で入り、入れると行が消える。「終わったら自動で適用」を付ければ押さずに入り、
/// 取り消せる。計算中はタブに印が付く
#[test]
fn flow_run_unapplied_result_and_auto_apply() {
    let mut d = Drive::new("run auto apply", open(P6));
    d.optimize_panel();
    let k = RunKind::Optimize;
    let truth = |d: &Drive| d.app().c.d.doc.truth_ref().clone();
    let t0 = truth(&d);
    let said = lensbench_gui_model::run_result::unapplied_text();
    d.press_run();
    assert!(truth(&d) == t0 && d.says(said), "no line");
    d.press("Apply this result");
    let t1 = truth(&d);
    assert!(t1 != t0 && d.run(k).applied.is_some() && !d.says(said));
    d.press("Undo apply");
    assert!(truth(&d) == t0 && d.says(said));

    d.press("Apply when finished");
    assert!(d.app().c.s.auto_apply);
    d.press_run();
    assert!(truth(&d) == t1 && d.run(k).applied.is_some());
    d.wait(1.0);
    d.press("Undo apply");
    assert!(truth(&d) == t0, "applied again");
    d.press("Apply when finished");
}

/// 物体距離（`0.t`）を変数にした最適化: 「適用」で文書の物体距離がカードの「後」の値になり、取り消すと戻る。像面の曲率も同じ
/// （物体面・像面は要素の面でないので、直す前は「変えられません」と断っていた）
#[test]
fn flow_run_apply_object_distance() {
    let mut d = Drive::new("run object distance", open(P6));
    d.optimize_panel();
    let img = d.app().c.d.sys.ld_rows.len() - 1;
    let var = |name: String| lensbench_gui_model::run_set::opt::VarRow {
        name,
        ..Default::default()
    };
    d.h.state_mut().c.d.p.opt.vars = vec![var("0.t".into()), var(format!("{img}.c"))];
    d.settle();
    let t0 = d.app().c.d.doc.truth_ref().clone();
    let row0 = d.app().c.d.sys.ld_rows[0].t;
    let lead = row0 - t0.object_distance.unwrap();
    d.press_run();
    let id = d.run(RunKind::Optimize).id;
    let want = match &d.app().c.d.p.runs.get(id).unwrap().result.result {
        Some(RunResult::Optimize(r)) => r.own.clone(),
        _ => panic!("no result"),
    };
    assert!((want[0] - row0).abs() > 1e-6, "{want:?}");
    d.press("Apply");
    let t1 = d.app().c.d.doc.truth_ref().clone();
    let got = t1.object_distance.unwrap() + lead;
    assert!((got - want[0]).abs() < 1e-9 * got, "{got} {want:?}");
    assert!(t1.image.is_some(), "the image surface is still flat");
    assert!(d.run(RunKind::Optimize).applied.is_some());
    let rows = &d.app().c.d.sys.ld_rows;
    assert!((rows[0].t - want[0]).abs() < 1e-9 * got);
    d.press("Undo apply");
    assert!(*d.app().c.d.doc.truth_ref() == t0);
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
    let before = d.said("Max iterations");
    d.in_drawer("Compare");
    d.expect("Comparison", "no comparison");
    assert!(
        d.says("Settings that differ"),
        "no settings in the comparison"
    );
    assert!(
        d.said("Max iterations") > before,
        "the changed setting is not listed"
    );
    // 前の実行を見る
    d.in_drawer("#1 Optimize");
    assert_eq!(d.run(k).id, a);
    d.expect("Optimize #1", "the older result");
    d.run_menu(k, "Use its settings");
    assert_eq!(d.app().c.d.p.opt.val("iters"), json!(3));
    // 同じ枠で公差を回す
    d.in_drawer("Tolerance");
    assert_eq!(d.app().c.d.p.run_kind, RunKind::Tolerance);
    d.type_into("Trials", 0, "5");
    d.press_run();
    let t = d.run(RunKind::Tolerance);
    assert_eq!(t.error(), None);
    assert!(t.summary.metrics.iter().any(|m| m.0 == "Mean merit"));
    // 公差の実行は公差の場、最適化の実行は設計の場に
    assert_eq!(d.app().c.s.space, Space::Tolerance);
    assert_eq!(d.run_cards(), 1);
    // 履歴の最適化の行で種類も戻る
    d.in_drawer("#2 Optimize");
    assert_eq!(d.app().c.d.p.run_kind, k);
    assert_eq!(d.run(k).id, b);
    assert_eq!(d.app().c.s.space, Space::Design);
    assert_eq!(d.run_cards(), 1);
    d.in_drawer("Clear the history");
    assert!(d.app().c.d.p.runs.is_empty());
    assert_eq!(d.run_cards(), 0);
    d.expect(&run_name(k), "the button is gone");
}

/// 公差を回し、合格の線を入れると合格率が出る。系を変えるとカードと履歴に「前のシステムの結果」と出て、戻すと消える
#[test]
fn flow_run_tolerance_pass_rate_and_previous_system() {
    let mut d = Drive::new("run pass", open(P6));
    let k = RunKind::Tolerance;
    d.menu(&["Run", "Tolerance"]);
    d.type_into("Trials", 0, "20");
    d.press_run();
    assert_eq!(d.run(k).error(), None);
    d.press("Pass limit");
    assert!(
        d.texts().iter().any(|t| t.starts_with("Pass rate: 90.0 %")),
        "[run pass] {:?}",
        d.texts()
    );
    let old = "Results of the previous system: it changed after this run started (run again)";
    assert!(!d.says(old));
    let t0 = d.app().c.d.doc.truth_ref().clone();
    let mut t1 = t0.clone();
    t1.aperture.value *= 0.9;
    let ops = lensbench_project::doc_ops::diff(&t0, &t1).unwrap();
    d.h.state_mut().c.apply_doc_ops(&ops).unwrap();
    d.settle();
    assert!(d.says(old), "[run pass] no mark on the old result");
    d.h.state_mut().c.msgs.push(Msg::Undo(true, 1));
    d.settle();
    assert!(!d.says(old), "[run pass] the mark stays");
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
    d.type_into("L1:0.r, L1_air.t, …", 0, "3.t");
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
    // 公差で合わせ直す値の表は「コンペンセータ」と呼び、空の間は補正なしで評価することを言う
    let texts = d.texts();
    assert!(texts.iter().any(|t| t == "Compensators"));
    assert!(texts.iter().any(|t| t.starts_with("None yet: each trial")));
    // 1 区画ずつの画面では、種類の一覧は表の頭の 1 つだけが出ている
    d.go_to(crate::layout::Area::Table);
    let nth = d.rects(&named("Run type", None)).len() - 1;
    d.choose("Run type", nth, "Optimize");
    assert_eq!(d.app().c.d.p.run_kind, RunKind::Optimize);
    d.expect("L1:0.r, L1_air.t, …", "the table was changed");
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
    d.menu(&["Run", "Non-sequential trace"]);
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

/// 計算を 2 つ回している間、下の行の進み・止めるボタン・右の数値は重ならない（狭い窓では、入らない数値を出さない）
#[test]
fn flow_run_progress_leaves_the_status_line_readable() {
    const KINDS: [(RunKind, &str); 2] = [
        (RunKind::Nsc, "Non-sequential trace"),
        (RunKind::Pst, "Stray light PST"),
    ];
    for w in [1100.0, 1280.0, 1600.0] {
        let mut d = Drive::quiet("run status line", open(P6));
        for (k, name) in KINDS {
            d.menu(&["Run", name]);
            let cfg = d.h.state_mut().c.d.p.ana.cfg_mut(k).unwrap();
            cfg.args.insert("grid".into(), "1001".into());
        }
        let size = egui::vec2(w, 820.0);
        d.h.set_size(size);
        d.settle();
        for (k, _) in KINDS {
            d.h.state_mut().c.msgs.push(Msg::Run(RunAct::Start(k)));
        }
        d.h.run_steps(4);
        let runs = &d.app().c.d.p.runs;
        assert!(KINDS.iter().all(|(k, _)| runs.running(*k).is_some()));
        // 下の行に描いた字（見えている分）
        let mut v: Vec<(egui::Rect, String)> = Vec::new();
        for c in &d.h.output().shapes {
            each_text(&c.shape, &mut |t| {
                let r = t
                    .galley
                    .rect
                    .translate(t.pos.to_vec2())
                    .intersect(c.clip_rect);
                if r.is_positive()
                    && c.clip_rect.bottom() > size.y - 12.0
                    && r.top() > size.y - 26.0
                {
                    v.push((r, t.galley.text().into()));
                }
            });
        }
        assert_eq!(v.iter().filter(|x| x.1 == "Stop").count(), 2, "{w}: {v:?}");
        for (i, (a, t)) in v.iter().enumerate() {
            assert!(a.right() <= w + 0.5, "{w}: {t} is cut");
            for (b, u) in &v[..i] {
                assert!(
                    !a.shrink(1.0).intersects(b.shrink(1.0)),
                    "{w}: {t} / {u}: {v:?}"
                );
            }
        }
        for (k, _) in KINDS {
            d.h.state_mut().c.msgs.push(Msg::Run(RunAct::Stop(k)));
        }
        d.settle();
    }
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

/// 差し替え探索の組は、ロックした（カタログから足した）レンズにも入る
#[test]
fn flow_run_swap_goes_into_locked_lenses() {
    let mut d = Drive::quiet("run swap locked", p22());
    let doc = &mut d.h.state_mut().c.d.doc;
    let ids = doc.view().ids();
    doc.edit_view(|v| ids.iter().for_each(|i| v.set_lock(i, true, true)));
    let t0 = doc.truth_ref().clone();
    let id = swap_then(&mut d, Vec::new());
    let put = Msg::Run(RunAct::Apply(id, Some(0)));
    d.h.state_mut().c.msgs.push(put);
    d.settle();
    let r = d.run(RunKind::Swap);
    assert!(r.applied.is_some(), "{:?}", r.note);
    assert!(*d.app().c.d.doc.truth_ref() != t0);
}

/// ロックした要素の曲率を変数にした最適化は、回す前に断る。位置（群の移動）は「位置も」のロックのときだけ断る
#[test]
fn flow_run_optimize_leaves_locked_elements() {
    use lensbench_gui_model::run_set::opt::VarRow;
    let mut d = Drive::quiet("run locked", open(P6));
    d.optimize_panel();
    let mut start = |ids: &[&str], place: bool, var: &str| {
        let c = &mut d.h.state_mut().c;
        c.d.doc.edit_view(|v| {
            for id in ["L3", "front"] {
                v.set_lock(id, ids.contains(&id), place);
            }
        });
        c.d.p.opt.vars = vec![VarRow {
            name: var.into(),
            ..Default::default()
        }];
        d.settle();
        let n = d.app().c.d.p.runs.list().len();
        d.press_run();
        let ran = d.app().c.d.p.runs.list().len() > n;
        (ran, d.app().c.d.status.text.clone())
    };
    let (ran, said) = start(&["L3"], false, "L3:0.c");
    let why = "The contents of L3 are locked (surfaces and glass)";
    assert!(!ran && said.contains(why), "{said}");
    let (ran, said) = start(&["front"], true, "front.shift");
    assert!(
        !ran && said.contains("The position of front is locked"),
        "{said}"
    );
    let (ran, said) = start(&["front"], false, "front.shift");
    assert!(ran, "{said}");
    let (ran, said) = start(&[], false, "L3:0.c");
    assert!(ran, "{said}");
}

/// 差し替え探索の後に系を変えると、「組合せに入れる」は押せず理由が出る。元に戻すとまた押せる
#[test]
fn flow_run_swap_buttons_follow_the_system() {
    let mut d = Drive::quiet("run swap buttons", p22());
    d.menu(&["Run", "Lens swap"]);
    let id = swap_then(&mut d, Vec::new());
    let usable = |d: &Drive| {
        let use_it = tr("Use");
        let v: Vec<bool> =
            (d.h.query_all(by().predicate(move |n| n.label().as_deref() == Some(use_it))))
                .map(|n| !n.accesskit_node().is_disabled())
                .collect();
        assert!(!v.is_empty(), "no button");
        v[0]
    };
    const WHY: &str = "The system changed after this search started, so its sets cannot be put in. Undo the changes to put one in, or search again";
    let says = |d: &Drive| {
        let mut v =
            d.h.query_all(by().predicate(|n| n.value().as_deref() == Some(WHY)));
        v.next().is_some()
    };
    assert!(usable(&d) && !says(&d));
    let mut t2 = d.app().c.d.doc.truth_ref().clone();
    t2.aperture.value *= 0.5;
    let ops = lensbench_project::doc_ops::diff(d.app().c.d.doc.truth_ref(), &t2).unwrap();
    d.h.state_mut().c.apply_doc_ops(&ops).unwrap();
    d.settle();
    assert!(!usable(&d) && says(&d));
    d.h.state_mut().c.msgs.push(Msg::Undo(true, 1));
    d.settle();
    assert!(usable(&d) && !says(&d));
    // 組を入れた後も、別の組に替えられる
    d.h.state_mut()
        .c
        .msgs
        .push(Msg::Run(RunAct::Apply(id, Some(0))));
    d.settle();
    assert!(usable(&d) && !says(&d));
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
    d.menu(&["System", "Make thermal states…"]);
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
    d.run_menu(k, "Export to .zmx…");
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
    d.run_menu(k, "Export to .zmx…");
    assert!(!out.exists(), "[run thermal] an old result was exported");
    assert!(d.app().c.d.p.runs.get(id).unwrap().note.is_some());
    // 回し直せば書ける
    d.press_run();
    crate::files::answer_next(Some(out.clone()));
    d.run_menu(k, "Export to .zmx…");
    assert!(out.exists(), "[run thermal] not exported after a new run");
    // 鏡筒の線膨張を与えると、焦点のずれが変わる
    let shift = |d: &mut Drive| d.run(k).summary.metrics[0].1;
    let fixed = shift(&mut d);
    d.type_into("Housing expansion [1e-6/°C]", 0, "23.6");
    d.press_run();
    assert_eq!(d.run(k).error(), None);
    assert_ne!(shift(&mut d), fixed, "the housing didn't expand");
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
    d.menu(&["Run", "Non-sequential trace"]);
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
    let before = d.said("Pupil ray grid");
    d.in_drawer("Compare");
    assert!(
        d.said("Pupil ray grid") > before,
        "the changed setting is not listed"
    );
    d.press("Show on the layout");
    assert_eq!(d.branches(), 0);
    d.press("Show on the layout");
    let n = d.branches();
    assert!(n > 0);
    // 反射の回数の範囲（設定）と、見る経路（題の行の図の見方・経路の表の行）で枝を絞る
    d.type_into("Fewest reflections", 0, "99");
    assert_eq!(d.branches(), 0, "[run nsc] the reflections don't choose");
    d.type_into("Fewest reflections", 0, "0");
    assert_eq!(d.branches(), n);
    let title = format!("Non-sequential trace #{}", d.run(k).id);
    d.one_line(
        &title,
        &[
            "More actions",
            "Copy the result",
            "Show as a table",
            "Figure view",
        ],
    );
    d.figure_view(&title, "Path 1");
    let one = d.branches();
    assert!(one > 0 && one < n, "[run nsc] {one} of {n} branches");
    assert!(d.texts().iter().any(|t| t.starts_with("Path 1 on ")));
    d.figure_view(&title, "All paths");
    assert_eq!(d.branches(), n);
    // 表の行は、順位でなくても押せば選べ、もう一度で戻る
    for want in [one, n] {
        let rank = d.find("1", None);
        d.click_at(egui::pos2(rank.right() + 30.0, rank.center().y));
        d.settle();
        assert_eq!(d.branches(), want, "[run nsc] the row doesn't choose");
    }
    // 系を変えた後の古い枝は重ねない
    let t0 = d.app().c.d.doc.truth_ref().clone();
    let mut t1 = t0.clone();
    t1.aperture.value *= 0.9;
    let ops = lensbench_project::doc_ops::diff(&t0, &t1).unwrap();
    d.h.state_mut().c.apply_doc_ops(&ops).unwrap();
    d.settle();
    assert_eq!(d.branches(), 0, "[run nsc] old branches on the new system");
    assert!(d.says("Its branches are not drawn on the layout"));
    d.h.state_mut().c.msgs.push(Msg::Undo(true, 1));
    d.settle();
    assert_eq!(d.branches(), n, "[run nsc] the branches don't come back");
    d.run_menu(k, "Add to the board");
    let card = d.expect_result("nsc");
    assert_eq!(card["grid"], json!(9), "{card}");
    // カードの図の見せ方も、選んだカードの設定で変わる
    let id = d.card_id("nsc");
    d.h.state_mut()
        .c
        .d
        .p
        .sel
        .set_pick(lensbench_docedit::selection::Pick::Card(id));
    d.settle();
    assert!(d.card(id).fig.nsc.log);
    d.press("Log (log10)");
    assert!(!d.card(id).fig.nsc.log, "[run nsc] the card keeps the log");
}

/// 迷光の PST とゴースト: 札で替えて回す。設定は種類ごとに別で、プロジェクトの `design.analyses` に入って戻る
#[test]
fn flow_run_pst_and_ghosts() {
    let mut d = Drive::new("run pst", open(P6));
    d.menu(&["Run", "Stray light PST"]);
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
    // 経路の表の角度は題の行の図の見方で選ぶ
    let title = format!("Stray light PST #{}", d.run(RunKind::Pst).id);
    let at = |d: &Drive, a: &str| (d.texts().iter()).any(|t| t.starts_with(a));
    assert!(at(&d, "Source angle 0° · "));
    d.figure_view(&title, "7°");
    assert!(at(&d, "Source angle 7° · "), "[run pst] {:?}", d.texts());
    // 見せている実行の注意は、図の画像と印刷に渡る
    let no = d.run(RunKind::Pst).id;
    let r = d.h.state_mut().c.d.p.runs.get_mut(no).unwrap();
    let Some(crate::run_data::RunResult::Analysis(v)) = &mut r.result.result else {
        panic!("[run pst] no result");
    };
    std::sync::Arc::make_mut(v)["warnings"] = json!(["a notice"]);
    let c = &d.app().c;
    let (id, _) = c.fig_runs.iter().find(|x| *x.1 == no).expect("panel");
    let notes = c.figure_notes(&d.h.ctx, *id);
    assert_eq!(notes, ["a notice"]);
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
    d.menu(&["Run", "Non-sequential trace"]);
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

/// ズームカーブ・フォーカスカーブと熱の構成も途中で止められる: 結果なしの「停止」で履歴に残り、文書は変わらない。止めた後もまた回せる
#[test]
fn flow_run_zoom_and_thermal_stop() {
    use lensbench_docedit::runs::RunState;
    let mut d = Drive::quiet(
        "run zoom stop",
        open("examples/projects/P17_zoom_three_groups.json"),
    );
    let p = &mut d.h.state_mut().c.d.p;
    p.zoom.vars = ["G2.shift", "G3.shift"]
        .map(|n| lensbench_project::ZoomVarRow {
            name: n.into(),
            ..Default::default()
        })
        .to_vec();
    p.focus.vars = vec![lensbench_project::FocusVarRow {
        name: "G3.shift".into(),
        ..Default::default()
    }];
    p.focus.near = "1000".into();
    let many = |n: usize| -> String {
        let t: Vec<_> = (0..n)
            .map(|k| format!("{}", 20.0 + 0.01 * k as f64))
            .collect();
        t.join(", ")
    };
    let before = d.app().c.d.doc.truth_ref().clone();
    for (k, long) in [
        (RunKind::Zoom, true),
        (RunKind::FocusCurve, true),
        (RunKind::Thermal, true),
        (RunKind::Zoom, false),
        (RunKind::FocusCurve, false),
        (RunKind::Thermal, false),
    ] {
        let p = &mut d.h.state_mut().c.d.p;
        p.zoom.steps = if long { 5000 } else { 1 };
        p.focus.points = if long { 5000 } else { 3 };
        p.thermal.temps = many(if long { 2000 } else { 2 });
        d.h.state_mut().c.msgs.push(Msg::Run(RunAct::Start(k)));
        if long {
            d.h.run_steps(2);
            std::thread::sleep(Duration::from_millis(50));
            assert!(
                d.app().c.d.p.runs.running(k).is_some(),
                "{k:?} ended too soon"
            );
            let t0 = Instant::now();
            d.h.state_mut().c.msgs.push(Msg::Run(RunAct::Stop(k)));
            d.settle();
            assert!(t0.elapsed() < Duration::from_secs(5), "{k:?} did not stop");
            assert_eq!(d.run(k).state, RunState::Stopped, "{k:?}");
            assert!(d.run(k).result.result.is_none());
        } else {
            d.settle();
            assert_eq!(d.run(k).error(), None, "{k:?}");
            assert!(d.run(k).result.result.is_some(), "{k:?}");
        }
        assert!(
            *d.app().c.d.doc.truth_ref() == before,
            "{k:?}: the document changed"
        );
    }
}

/// 迷光の PST を回している間に待たせた非順次の追跡を止めると、非順次だけが始まらずに終わり、PST は最後まで回る
#[test]
fn flow_run_stop_a_waiting_run() {
    let mut d = Drive::quiet("run stop waiting", open(P6));
    let (pst, nsc) = (RunKind::Pst, RunKind::Nsc);
    d.menu(&["Run", "Non-sequential trace"]);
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

/// ズームカーブの結果を状態に適用する: 3 つの状態の焦点距離を 140・160・175 mm に合わせて解き、適用すると群の移動が状態に
/// 入り、状態を替えた系の焦点距離が目標になる → 取り消すと元の文書。系を変えた後は適用せずに理由を出す
#[test]
fn flow_run_zoom_applies_to_the_states() {
    let mut d = Drive::quiet(
        "run zoom",
        open("examples/projects/P17_zoom_three_groups.json"),
    );
    let k = RunKind::Zoom;
    d.in_drawer("Zoom curves");
    let targets = [("wide", 140.0), ("mid", 160.0), ("tele", 175.0)];
    let z = &mut d.h.state_mut().c.d.p.zoom;
    z.vars = ["G2.shift", "G3.shift"]
        .map(|n| lensbench_project::ZoomVarRow {
            name: n.into(),
            ..Default::default()
        })
        .to_vec();
    for (n, t) in targets {
        let row = z.states.entry(n.into()).or_default();
        (row.on, row.target) = (true, t.to_string());
    }
    d.settle();
    d.press_run();
    assert_eq!(d.run(k).error(), None);
    let t0 = d.app().c.d.doc.truth_ref().clone();
    d.press("Apply");
    assert!(d.run(k).applied.is_some(), "{:?}", d.run(k).note);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..4 {
        d.h.state_mut().c.msgs.push(Msg::CycleConfig(false));
        d.settle();
        let state = d.app().c.d.doc.gui_view().state.clone();
        let Some((n, t)) = targets.into_iter().find(|x| state.as_deref() == Some(x.0)) else {
            continue;
        };
        seen.insert(n);
        let f = d.app().c.info_num("effl").unwrap();
        assert!((f - t).abs() < 1e-4, "[run zoom] {n}: {f}");
    }
    assert_eq!(seen.len(), 3);
    // 適用した値から、ズームの動きを作れる
    let applied = d.app().c.d.doc.truth_ref().clone();
    d.press_near("More actions", "Zoom curves #1");
    d.press("Make a zoom motion");
    let m = d.app().c.d.doc.truth_ref().motions.clone();
    assert_eq!((m.len(), m[0].marks.len(), m[0].at.len()), (1, 3, 23));
    assert_eq!(d.run(k).outdated, None);
    for (at, (_, t)) in m[0].marks.iter().zip(targets) {
        assert!((at.at.unwrap() - t).abs() < 1e-4, "{:?}", m[0].marks);
    }
    d.h.state_mut().c.msgs.push(Msg::Undo(true, 1));
    d.settle();
    assert!(*d.app().c.d.doc.truth_ref() == applied);
    d.press("Undo apply");
    assert!(
        *d.app().c.d.doc.truth_ref() == t0,
        "[run zoom] not reverted"
    );
    let mut t1 = t0.clone();
    t1.aperture.value *= 0.9;
    let ops = lensbench_project::doc_ops::diff(&t0, &t1).unwrap();
    d.h.state_mut().c.apply_doc_ops(&ops).unwrap();
    d.settle();
    d.press("Apply");
    assert!(*d.app().c.d.doc.truth_ref() == t1);
    assert!(d.run(k).applied.is_none() && d.run(k).note.is_some());
}

/// フォーカスカーブ: 一覧から選ぶ → 動かす群と近い方の物体距離が無いと回せない → 回す → 表と図 → 「適用」でフォーカスの動きが
/// 文書に入る → 取り消す・もう一度適用 → システムを変えた後は入れずに理由を出す
#[test]
fn flow_run_focus_curve_becomes_a_motion() {
    let mut d = Drive::new("run focus curve", open(P6));
    let k = RunKind::FocusCurve;
    d.menu(&["Run", "Focus curve"]);
    assert_eq!(d.app().c.d.p.run_kind, k);
    assert!(d.app().c.run_ready(k).is_err());
    d.press("Add group shift");
    d.press("front.shift");
    assert!(d.app().c.run_ready(k).unwrap_err().contains("nearest"));
    d.type_into("Nearest object distance [mm]", 0, "500");
    // 間隔の下限は、別々に解く量が 1 つの間は効かないと書く
    d.type_into("Smallest gap [mm]", 0, "0.5");
    assert_eq!(d.app().c.d.p.focus.min_gap, 0.5);
    let note = "Used only when two or more values are solved separately (rows without a ratio)";
    assert!(d.says(note), "[run focus curve] no note");
    d.h.state_mut().c.d.p.focus.points = 4;
    d.settle();
    d.press_run();
    assert_eq!(d.run(k).error(), None);
    let Some(RunResult::FocusCurve(r)) = d.run(k).result.result.clone() else {
        panic!("[run focus curve] no result");
    };
    assert_eq!(
        (r.moved.as_slice(), r.curves.len()),
        (&["front.shift".to_string()][..], 1)
    );
    d.expect("Focus curve #1", "no result");
    assert!(d.says("∞"), "[run focus curve] no table");
    d.one_line("Focus curve #1", &["More actions", "Apply"]);
    let t0 = d.app().c.d.doc.truth_ref().clone();
    d.press("Apply");
    assert_eq!(
        d.app().c.d.doc.truth_ref().motions,
        std::slice::from_ref(&r.motion)
    );
    assert!(d.run(k).applied.is_some() && d.run(k).outdated.is_none());
    d.press("Undo apply");
    assert!(
        *d.app().c.d.doc.truth_ref() == t0,
        "[run focus curve] not reverted"
    );
    d.press("Apply");
    // 設定は文書と一緒に保存される
    let kept = d.app().c.d.p.sets().design();
    assert_eq!(kept["focus_curve"]["near"], "500");
    d.press("Undo apply");
    let mut t1 = t0.clone();
    t1.aperture.value *= 0.9;
    let ops = lensbench_project::doc_ops::diff(&t0, &t1).unwrap();
    d.h.state_mut().c.apply_doc_ops(&ops).unwrap();
    d.settle();
    d.press("Apply");
    assert!(d.app().c.d.doc.truth_ref().motions.is_empty());
    assert!(d.run(k).applied.is_none() && d.run(k).note.is_some());
}

/// 「状態から入れる」を押すだけで、状態・目標・解くパラメータが入り、そのまま回して状態に入れられる
#[test]
fn flow_run_zoom_is_filled_in_from_the_states() {
    let mut d = Drive::quiet(
        "run zoom fill",
        open("examples/projects/P17_zoom_three_groups.json"),
    );
    let k = RunKind::Zoom;
    d.in_drawer("Zoom curves");
    d.h.state_mut().c.msgs.push(Msg::FocusKind(Kind::RunTable(
        lensbench_docedit::runs::RunTable::Variables,
    )));
    d.settle();
    d.press("Fill in from the states");
    d.settle();
    let z = d.app().c.d.p.zoom.clone();
    let names: Vec<&str> = z.vars.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["G2.shift", "G3.shift"]);
    assert_eq!(z.states.len(), 3);
    assert!(z.states.values().all(|s| s.on && !s.target.is_empty()));
    d.press_run();
    assert_eq!(d.run(k).error(), None);
    d.press("Apply");
    assert!(d.run(k).applied.is_some(), "{:?}", d.run(k).note);
}

/// 最適化の「状態」の欄を打ち直すと、変数と項の状態の番号が同じ名前の状態に付いて行く
#[test]
fn flow_retyped_states_keep_the_states_of_the_rows() {
    use lensbench_gui_model::run_set::opt::{term_rows, VarRow};
    let mut d = Drive::quiet(
        "retyped states",
        open("examples/projects/P17_zoom_three_groups.json"),
    );
    d.optimize_panel();
    let p = &mut d.h.state_mut().c.d.p;
    p.opt.vars = vec![VarRow {
        name: "G3.shift".into(),
        configs: "2".into(),
        ..Default::default()
    }];
    p.opt.set.insert("configs".into(), "wide, tele".into());
    p.opt.terms = term_rows(&json!([{"type": "spot", "config": 1}])).unwrap();
    d.settle();
    d.type_into("State", 0, "tele, wide");
    let o = &d.app().c.d.p.opt;
    assert_eq!(o.states(), "tele, wide");
    assert_eq!((&*o.vars[0].configs, &*o.terms[0].config), ("1", "2"));
}

/// 項の「状態」は、設定の「状態」が空でも文書の状態から選べて、選んだ状態が設定にも入り、そのまま評価できる。見ていた
/// 状態は 1 番目に入るので、状態を書いていない項の値は変わらない
#[test]
fn flow_choosing_a_state_of_a_term() {
    use lensbench_gui_model::run_set::opt::term_rows;
    use lensbench_gui_model::state_table::McEdit;
    let mut d = Drive::quiet(
        "state of a term",
        open("examples/projects/P17_zoom_three_groups.json"),
    );
    let c = &mut d.h.state_mut().c;
    let mid = McEdit::Current(Some("mid".into()));
    c.d.p.states.pending.push(mid);
    assert!(c.apply_mc_edits());
    let efl = json!({"type": "paraxial", "q": "efl", "target": 160.0});
    c.d.p.opt.terms = term_rows(&json!([efl, efl])).unwrap();
    d.settle();
    d.optimize_panel();
    d.press("Table: Merit function");
    let values = |d: &mut Drive| -> Vec<f64> {
        d.press("Evaluate");
        let r = d.run(RunKind::Optimize);
        assert_eq!(r.error(), None);
        let Some(RunResult::Optimize(r)) = r.result.result.clone() else {
            panic!("no result")
        };
        let own = r.terms.iter().filter(|t| !t.default);
        own.map(|t| t.value).collect()
    };
    let was = values(&mut d);
    assert_eq!(was[0], was[1]);
    // 右の列が見えるように、パラメータの列を畳む
    d.press("◀ Fold the parameter columns");
    d.press("Row 2 State");
    d.type_cell("tele");
    let o = &d.app().c.d.p.opt;
    assert_eq!((o.states(), &*o.terms[1].config), ("mid, tele", "2"));
    let now = values(&mut d);
    assert_eq!(now[0], was[0]);
    assert!((now[1] - was[1]).abs() > 1.0, "{now:?} {was:?}");
}

/// 状態で違う群の移動を、状態ごとの焦点距離の目標と一緒に最適化すると、状態ごとの変数で解かれ、
/// 「適用」でそれぞれの状態に入る。共通に解いた間隔はどの状態にも入る。
/// 状態を消した後も、ズームカーブは残りの状態で回せる。回せない設定で実行を押すと、理由と直し方が出る
#[test]
fn flow_run_optimize_over_states_is_applied_to_each_state() {
    use lensbench_gui_model::run_set::opt::VarRow;
    let mut d = Drive::quiet(
        "run states",
        open("examples/projects/P17_zoom_three_groups.json"),
    );
    d.optimize_panel();
    let p = &mut d.h.state_mut().c.d.p;
    p.opt.vars = ["G3.shift", "d1.t"]
        .map(|n| VarRow {
            name: n.into(),
            ..Default::default()
        })
        .to_vec();
    p.opt.set.insert("configs".into(), "wide, mid, tele".into());
    let term = |k: usize, target: f64| json!({"type": "paraxial", "q": "efl", "target": target, "weight": 10, "config": k});
    let terms = json!([term(1, 140.0), term(2, 160.0), term(3, 175.0)]);
    p.opt.terms = lensbench_gui_model::run_set::opt::term_rows(&terms).unwrap();
    d.settle();
    let t0 = d.app().c.d.doc.truth_ref().clone();
    d.press_run();
    let k = RunKind::Optimize;
    assert_eq!(d.run(k).error(), None);
    let Some(RunResult::Optimize(r)) = d.run(k).result.result.clone() else {
        panic!("no result")
    };
    let of = |i: usize| r.configs[i].clone();
    assert_eq!(r.names.len(), 4, "{:?}", r.names);
    assert_eq!([of(0), of(1), of(3)], [Some(vec![1]), Some(vec![2]), None]);
    let named: Vec<String> = d
        .run(k)
        .summary
        .values
        .iter()
        .map(|v| v.0.clone())
        .collect();
    assert_eq!(named[1], "G3.shift (mid)");
    d.press("Apply");
    assert!(d.run(k).applied.is_some(), "{:?}", d.run(k).note);
    let t = d.app().c.d.doc.truth_ref().clone();
    for (i, n) in ["wide", "mid", "tele"].iter().enumerate() {
        let q = t.with_state(n).unwrap();
        let v = serde_json::to_value(&q).unwrap();
        let block = |id: &str, k: &str| {
            let b = v["blocks"].as_array().unwrap().iter();
            b.clone().find(|b| b["id"] == id).unwrap()[k]
                .as_f64()
                .unwrap_or(0.0)
        };
        assert_eq!(block("G3", "shift"), r.own[i], "{n}");
        assert_eq!(block("d1", "t"), r.own[3], "{n}");
    }
    d.press("Undo apply");
    assert!(*d.app().c.d.doc.truth_ref() == t0, "not reverted");
    // ズームカーブに状態を入れてから 1 つ消す
    d.in_drawer("Zoom curves");
    d.h.state_mut().c.msgs.push(Msg::FocusKind(Kind::RunTable(
        lensbench_docedit::runs::RunTable::Variables,
    )));
    d.settle();
    d.press("Fill in from the states");
    d.settle();
    let op = lensbench_project::doc_ops::DocOp::RemoveState {
        state: "mid".into(),
    };
    d.h.state_mut().c.apply_doc_ops(&[op]).unwrap();
    d.settle();
    d.press_run();
    let run = d.run(RunKind::Zoom);
    assert_eq!(run.error(), None);
    assert_eq!(run.params["configs"], json!(["wide", "tele"]));
    // 最適化は「状態」の欄に消した状態が残るので断る
    d.optimize_panel();
    let n = d.app().c.d.p.runs.list().len();
    d.press_run();
    assert_eq!(d.app().c.d.p.runs.list().len(), n);
    let said = d.app().c.d.status.text.clone();
    assert!(
        said.contains("mid?") && said.contains("marked with ?"),
        "{said}"
    );
}

/// 答えを待つ間に系が変わったら、前の系の値を入れずに知らせる
#[test]
fn flow_run_zoom_fill_is_refused_when_the_system_changed() {
    let mut d = Drive::quiet(
        "run zoom late",
        open("examples/projects/P17_zoom_three_groups.json"),
    );
    d.in_drawer("Zoom curves");
    d.h.state_mut().c.msgs.push(Msg::FocusKind(Kind::RunTable(
        lensbench_docedit::runs::RunTable::Variables,
    )));
    d.settle();
    let at = d.find("Fill in from the states", None).center();
    let _r = super::opening::Release;
    super::opening::hold(crate::worker::Hold::All);
    for pressed in [true, false] {
        d.h.event(egui::Event::PointerMoved(at));
        d.h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        d.h.run_steps(1);
    }
    d.h.run_steps(2);
    assert!(d.app().c.d.sys.asked_zoom.is_some(), "not asked");
    d.h.state_mut().c.d.doc.edit_truth(|p| {
        p.aperture.value *= 0.9;
    });
    d.h.run_steps(2);
    super::opening::hold(crate::worker::Hold::Nothing);
    d.settle();
    assert!(d.app().c.d.p.zoom.states.is_empty());
    assert!(d.app().c.d.p.zoom.vars.iter().all(|v| v.name.is_empty()));
    // 変わった後の系でもう一度押せば入る
    d.press("Fill in from the states");
    d.settle();
    assert_eq!(d.app().c.d.p.zoom.states.len(), 3);
}

/// 狭い窓: 幅 1024（メニューは「☰」の 1 つ）・1280 で長い名前の種類にしても、上の帯の元に戻す・やり直す・実行のボタンが左のメニューに重ならず、右の設定の
/// 値の欄は区画の中に収まる。「＋ カードを足す」には実行は並ばない（足しても空のカードなので）
#[test]
fn flow_run_controls_fit_a_narrow_window() {
    let mut d = Drive::quiet("run narrow", open(P6));
    for w in [1024.0, 1280.0] {
        d.h.set_size(egui::vec2(w, 800.0));
        for k in [RunKind::Optimize, RunKind::Swap] {
            d.h.state_mut().c.msgs.push(Msg::FocusKind(Kind::Run(k)));
            d.settle();
            let at = |d: &Drive, name: &str| {
                let l = d.h.query_all_by_label(name).last();
                l.and_then(|n| rect_of(&n))
            };
            let help = at(&d, if w < 1100.0 { "Menu" } else { "Help" }).unwrap();
            for name in ["Undo", "Redo", "History", "Runs", &run_name(k)] {
                if let Some(r) = at(&d, name) {
                    assert!(r.left() >= help.right(), "{w} {k:?} {name}: {r:?} {help:?}");
                }
            }
            assert!(at(&d, "Runs").is_some());
            assert!(at(&d, &run_name(k)).is_some());
        }
        d.h.state_mut()
            .c
            .msgs
            .push(Msg::FocusKind(Kind::Run(RunKind::Optimize)));
        d.settle();
        let at = |d: &Drive, name: &str| {
            let l = d.h.query_all_by_label(name).last();
            l.and_then(|n| rect_of(&n))
        };
        for name in ["Max iterations", "Derivatives", "Gradient stop"] {
            let r = (d.h.query_all_by_label(name))
                .filter_map(|n| rect_of(&n))
                .map(|r| r.right())
                .fold(0.0, f32::max);
            // 1 区画ずつの幅では、設定が窓いっぱい
            let end = (d.h.query_all_by_label("Collapse Properties"))
                .find_map(|n| rect_of(&n))
                .map_or(w, |r| r.right() + 8.0);
            assert!(r > 0.0 && r <= end, "{w} {name}: {r} {end}");
        }
        // 折り返した名前が次の行の名前に重ならない
        let row = |name: &str| at(&d, name).unwrap();
        let (hold, drop) = (
            row("Hold variables at their bounds"),
            row("Drop stopped rays"),
        );
        assert!(hold.bottom() <= drop.top() + 1.0, "{w}: {hold:?} {drop:?}");
    }
    d.press("＋ Add card");
    d.expect("Spot", "the list of analyses did not open");
    // 右の設定の題は「Run: Optimize」なので、出していない種類で見る
    let run = d.h.query_all_by_label("Run: Lens swap").count();
    assert_eq!(run, 0, "a run is in the list of cards");
}

/// 面の数が違う状態（先頭の玉を外した c）を見ている間に適用しても、解いた状態で動かした間隔に入る。中の厚さは状態に
/// 入れられないので、どの状態を見ていても文書を変えずに理由を出す
#[test]
fn flow_run_zoom_applies_from_a_state_with_other_surfaces() {
    let lens = |id: &str, r: f64, inner: serde_json::Value| {
        let mut s = vec![inner];
        s.push(serde_json::json!({"radius": -r}));
        serde_json::json!({"type": "lens", "id": id, "source": {"surfaces": s}})
    };
    let one = |r: f64, t: f64| serde_json::json!({"radius": r, "t": t, "medium": "N-BK7"});
    let mut l1 = lens("L1", 300.0, one(80.0, 3.0));
    let s = l1["source"]["surfaces"].as_array_mut().unwrap();
    s.insert(1, one(-80.0, 2.0));
    let air = |id: &str, t: f64| serde_json::json!({"type": "air", "id": id, "t": t});
    let doc = serde_json::json!({
        "format": "lensbench-project", "format_version": 2, "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 4}, "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [l1, air("d1", 10.0), lens("L2", -60.0, one(-60.0, 2.0)), air("d2", 12.0),
            lens("L3", 50.0, one(50.0, 3.0)), air("back", 60.0)],
        "states": [{"name": "a", "set": {"d1": {"t": 9.0}}}, {"name": "b", "set": {"d1": {"t": 11.0}}},
            {"name": "c", "set": {"L1": {"on": false, "off": "air"}}}],
    });
    let path = std::env::temp_dir().join(format!("lb-zoom-states-{}.json", std::process::id()));
    std::fs::write(&path, doc.to_string()).unwrap();
    let go = |d: &mut Drive, s: &str| {
        for _ in 0..5 {
            if d.app().c.d.doc.gui_view().state.as_deref() == Some(s) {
                return;
            }
            d.h.state_mut().c.msgs.push(Msg::CycleConfig(false));
            d.settle();
        }
        panic!("no state {s}");
    };
    let k = RunKind::Zoom;
    let targets = [("a", 77.0), ("b", 77.5)];
    for (var, ok) in [("4.t", true), ("6.t", true), ("3.t", false)] {
        let mut d = Drive::quiet("run zoom states", open(path.to_str().unwrap()));
        go(&mut d, "a");
        d.in_drawer("Zoom curves");
        let z = &mut d.h.state_mut().c.d.p.zoom;
        z.vars = vec![lensbench_project::ZoomVarRow {
            name: var.into(),
            ..Default::default()
        }];
        for (n, t) in targets {
            let row = z.states.entry(n.into()).or_default();
            (row.on, row.target) = (true, t.to_string());
        }
        z.states.entry("c".into()).or_default().on = false;
        d.settle();
        d.press_run();
        assert_eq!(d.run(k).error(), None, "{var}");
        go(&mut d, "c");
        let t0 = d.app().c.d.doc.truth_ref().clone();
        d.press("Apply");
        let note = d.run(k).note.clone();
        assert_eq!(d.run(k).applied.is_some(), ok, "{var}: {note:?}");
        if !ok {
            assert!(note.is_some());
            assert!(*d.app().c.d.doc.truth_ref() == t0, "{var}: changed");
            continue;
        }
        for (n, t) in targets {
            go(&mut d, n);
            let f = d.app().c.info_num("effl").unwrap();
            assert!((f - t).abs() < 1e-4, "{var} {n}: {f}");
        }
    }
    // 面の番号が状態で違う変数は、違う間隔を動かさずに断る
    let mut d = Drive::quiet("run zoom states", open(path.to_str().unwrap()));
    go(&mut d, "a");
    d.in_drawer("Zoom curves");
    let z = &mut d.h.state_mut().c.d.p.zoom;
    z.vars = vec![lensbench_project::ZoomVarRow {
        name: "d2.t".into(),
        ..Default::default()
    }];
    for n in ["a", "c"] {
        z.states.entry(n.into()).or_default().on = true;
    }
    z.states.entry("b".into()).or_default().on = false;
    d.settle();
    d.press_run();
    let e = d.run(k).error().map(str::to_string);
    assert!(e.is_some_and(|e| e.contains("different place")));
    let _ = std::fs::remove_file(&path);
}
