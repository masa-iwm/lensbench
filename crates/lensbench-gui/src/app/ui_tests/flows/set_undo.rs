//! 実行の設定（公差などの表と欄）の変更も、系の変更と同じ Ctrl+Z・Ctrl+Y で、変えた順に戻る

use super::*;
use crate::combo::FigAct;
use egui::{Key, Modifiers};
use lensbench_docedit::fig_edit::FigEdit;
use lensbench_docedit::runs::{RunKind, RunTable};

const P5: &str = "examples/projects/P5_triplet_blocks.json";

fn tol(d: &Drive) -> Value {
    d.app().c.d.p.tol.spec().expect("tolerance spec")
}

fn steps(d: &Drive, back: bool) -> Vec<String> {
    let v = d.app().c.undo_list(back);
    v.into_iter().map(|s| s.title).collect()
}

fn command(d: &mut Drive, k: Key) {
    d.h.key_press_modifiers(Modifiers::COMMAND, k);
}

/// 最後の要素を消す（文書の段）
fn remove_last(d: &mut Drive) {
    let k = d.ids().len() - 1;
    let c = &mut d.h.state_mut().c;
    c.apply_fig(FigAct::Edit(FigEdit::Remove(k)));
}

/// 公差の表: 1 つのセル、範囲への同じ値、全部の面に追加が、それぞれ 1 段で戻り、やり直せる。系は組み直さない
#[test]
fn flow_undo_tolerance_settings() {
    let mut d = Drive::new("undo tolerances", open(P5));
    d.menu(&["Run", "Tolerance"]);
    d.settle_rest();
    let mut seen = vec![tol(&d)];
    d.press("Row 1 Decenter [mm]");
    d.type_cell("0.03");
    seen.push(tol(&d));
    let a = d.find("Row 2 Center thickness [mm]", None).center();
    let b = d.find("Row 4 Center thickness [mm]", None).center();
    d.drag(a, b);
    d.h.event(egui::Event::Text("0.02".into()));
    d.h.run_steps(2);
    command(&mut d, Key::Enter);
    d.settle();
    seen.push(tol(&d));
    d.press("Add for all surfaces");
    d.press_where("the radius item", |l| l.starts_with("Radius (ratio) ("));
    seen.push(tol(&d));
    assert!(seen.windows(2).all(|w| w[0] != w[1]), "{seen:?}");
    assert_eq!(steps(&d, true), vec!["Settings: Tolerance"; 3]);
    let built = d.app().c.d.sys_gen;
    for v in seen.iter().rev().skip(1) {
        command(&mut d, Key::Z);
        d.settle();
        assert_eq!(tol(&d), *v);
    }
    assert!(steps(&d, true).is_empty());
    for v in &seen[1..] {
        command(&mut d, Key::Y);
        d.settle();
        assert_eq!(tol(&d), *v);
    }
    assert_eq!(d.app().c.d.sys_gen, built, "the system was read again");
}

/// 設定と系を交互に変えて、待たずに続けて押しても、変えた順に戻る・進む
#[test]
fn flow_undo_settings_and_system_in_order() {
    let mut d = Drive::new("undo in order", open(P5));
    d.menu(&["Run", "Tolerance"]);
    d.settle_rest();
    let state = |d: &Drive| (tol(d), d.ids());
    let mut seen = vec![state(&d)];
    for (k, x) in ["0.03", "0.04", "0.05"].into_iter().enumerate() {
        d.press("Row 1 Decenter [mm]");
        d.type_cell(x);
        seen.push(state(&d));
        if k < 2 {
            remove_last(&mut d);
            d.settle();
            seen.push(state(&d));
        }
    }
    let n = seen.len() - 1;
    assert_eq!(steps(&d, true).len(), n, "{:?}", steps(&d, true));
    // 1 段ずつ、待って
    for v in seen.iter().rev().skip(1) {
        command(&mut d, Key::Z);
        d.settle();
        assert_eq!(state(&d), *v);
    }
    for v in &seen[1..] {
        command(&mut d, Key::Y);
        d.settle();
        assert_eq!(state(&d), *v);
    }
    // 待たずに続けて
    for m in 1..=n {
        for _ in 0..m {
            command(&mut d, Key::Z);
            d.h.step();
        }
        d.settle();
        assert_eq!(state(&d), seen[n - m], "{m} steps back");
        for _ in 0..m {
            command(&mut d, Key::Y);
            d.h.step();
        }
        d.settle();
        assert_eq!(state(&d), seen[n], "{m} steps forward");
    }
    // 戻してから変えると、どちらのやり直す段も無くなる
    for _ in 0..3 {
        command(&mut d, Key::Z);
        d.settle();
    }
    d.press("Row 1 Decenter [mm]");
    d.type_cell("0.09");
    assert!(steps(&d, false).is_empty(), "{:?}", steps(&d, false));
    let now = state(&d);
    command(&mut d, Key::Y);
    d.settle();
    assert_eq!(state(&d), now);
}

/// 新規を戻すと、そのときの設定も段も戻る
#[test]
fn flow_undo_new_brings_the_settings_back() {
    let mut d = Drive::new("undo new", open(P5));
    d.menu(&["Run", "Tolerance"]);
    d.press("Row 1 Decenter [mm]");
    d.type_cell("0.03");
    let was = tol(&d);
    d.h.state_mut().c.new_system();
    d.settle();
    d.h.state_mut().c.d.p.tol.tols.push(Default::default());
    d.settle();
    d.h.state_mut().c.undo(true, 1);
    d.settle();
    d.h.state_mut().c.undo(true, 1);
    d.settle();
    assert_eq!(tol(&d), was);
    assert!(!d.ids().is_empty());
    assert_eq!(steps(&d, true), ["Settings: Tolerance"]);
}

/// 実行の設定と表を出すだけでは、段は積まれない
#[test]
fn flow_showing_the_run_settings_adds_no_steps() {
    for file in [P5, "examples/projects/P17_zoom_three_groups.json"] {
        let mut d = Drive::quiet("show the run settings", open(file));
        for k in RunKind::ALL {
            d.h.state_mut().c.msgs.push(Msg::FocusKind(Kind::Run(k)));
            d.settle();
            for t in RunTable::ALL {
                d.h.state_mut()
                    .c
                    .msgs
                    .push(Msg::FocusKind(Kind::RunTable(t)));
                d.settle();
            }
        }
        assert!(steps(&d, true).is_empty(), "{file}: {:?}", steps(&d, true));
    }
}

/// 最適化の変数を欄に書いて足すと 1 段（書きかけの欄は段にしない）。空気の間隔で要素の側に id が付いたときも、
/// 元に戻すで始めまで戻り、やり直すと同じ名前に戻る
#[test]
fn flow_undo_adding_variables() {
    let mut d = Drive::new("undo variables", open(P5));
    d.menu(&["Run", "Optimize"]);
    d.settle_rest();
    d.go_to(crate::layout::Area::Table);
    let sys = d.app().c.param_sys();
    let face = sys.faces.iter().position(Option::is_some).expect("a face");
    let air = sys.airs.iter().position(Option::is_some).expect("an air");
    let state = |d: &mut Drive| {
        let c = &mut d.h.state_mut().c;
        let names: Vec<String> = c.d.p.opt.vars.iter().map(|v| v.name.clone()).collect();
        (names, c.d.doc.project())
    };
    let mut seen = vec![state(&mut d)];
    for (name, n) in [(format!("{face}.r"), 1), (format!("{air}.t"), 3)] {
        d.h.state_mut().c.d.p.opt.new_var = name;
        d.settle();
        assert_eq!(steps(&d, true).len(), seen.len() - 1, "a draft is a step");
        d.press_near("Add", "Variables");
        d.settle_rest();
        seen.push(state(&mut d));
        assert_eq!(steps(&d, true).len(), n, "{:?}", steps(&d, true));
    }
    let end = seen.last().cloned();
    for _ in 0..3 {
        command(&mut d, Key::Z);
        d.settle_rest();
    }
    assert_eq!(state(&mut d), seen[0]);
    assert!(steps(&d, true).is_empty(), "{:?}", steps(&d, true));
    for _ in 0..3 {
        command(&mut d, Key::Y);
        d.settle_rest();
    }
    assert_eq!(Some(state(&mut d)), end);
}

/// 要素の名前の変更と設定の変更を、返事を待たずに続けて・一覧から 2 段まとめて戻す・やり直しても、変数の名前が要素に
/// 付いてくる（設定の段が先に戻る）。名前を変えた後に書きかけの欄があっても同じ
#[test]
fn flow_undo_renames_with_settings() {
    use lensbench_project::doc_ops::DocOp;
    let state = |d: &mut Drive| {
        let c = &mut d.h.state_mut().c;
        let vars: Vec<String> = c.d.p.opt.vars.iter().map(|v| v.name.clone()).collect();
        (
            vars,
            c.d.p.tol.set.get("trials").cloned(),
            c.d.doc.project(),
        )
    };
    for rename_first in [false, true] {
        for at_once in [false, true] {
            let mut d = Drive::quiet("undo renames", open(P5));
            let id = d.ids()[0].clone();
            let vars = &mut d.h.state_mut().c.d.p.opt.vars;
            vars.push(lensbench_gui_model::run_set::opt::VarRow {
                name: format!("{id}:0.c"),
                ..Default::default()
            });
            d.settle_rest();
            let mut seen = vec![state(&mut d)];
            for k in 0..2 {
                let c = &mut d.h.state_mut().c;
                if (k == 0) == rename_first {
                    let (block, to) = (id.clone(), "B7".to_owned());
                    c.apply_doc_ops(&[DocOp::RenameBlock { block, to }])
                        .unwrap();
                } else {
                    c.d.p.tol.set.insert("trials".into(), "77".into());
                }
                d.settle_rest();
                seen.push(state(&mut d));
            }
            assert_eq!(seen[2].0, ["B7:0.c"]);
            d.h.state_mut().c.d.p.opt.new_var = "dra".into();
            d.settle_rest();
            for (back, want) in [(true, &seen[0]), (false, &seen[2])] {
                let c = &mut d.h.state_mut().c;
                if at_once {
                    c.undo(back, 2);
                } else {
                    c.undo(back, 1);
                    c.undo(back, 1);
                }
                d.settle_rest();
                let what = format!("rename first {rename_first}, at once {at_once}, back {back}");
                assert_eq!(state(&mut d), *want, "{what}");
            }
            assert_eq!(d.app().c.d.p.opt.new_var, "dra");
        }
    }
}

/// 別の窓から続けて届いた変更も、間に系の変更が入れば別の段
#[test]
fn flow_undo_window_settings_around_a_system_change() {
    let mut d = Drive::quiet("undo window settings", open(P5));
    d.settle_rest();
    let far = |d: &mut Drive, x: &str| {
        let c = &mut d.h.state_mut().c;
        let mut set = c.d.p.tol.clone();
        set.set.insert("trials".into(), x.into());
        c.commit_sets();
        c.d.p.tol = set;
        c.d.set_hist.remote = true;
        c.commit_sets();
    };
    let trials = |d: &Drive| d.app().c.d.p.tol.set.get("trials").cloned();
    far(&mut d, "11");
    let doc = &mut d.h.state_mut().c.d.doc;
    doc.edit_truth(|p| p.name = "mid".into());
    d.settle_rest();
    far(&mut d, "12");
    far(&mut d, "13");
    assert_eq!(steps(&d, true).len(), 3, "{:?}", steps(&d, true));
    for want in [Some("11"), Some("11"), None] {
        command(&mut d, Key::Z);
        d.settle_rest();
        assert_eq!(trials(&d).as_deref(), want);
    }
}

/// serve に送ったやり直しの返事を待つ間の元に戻すは、そのやり直しを戻す（「元に戻す変更がありません」で捨てない）
#[test]
fn flow_undo_while_a_redo_is_on_its_way() {
    let mut d = Drive::quiet("undo a sent redo", open(P5));
    let start = d.ids();
    remove_last(&mut d);
    d.settle_rest();
    command(&mut d, Key::Z);
    d.settle_rest();
    assert_eq!(d.ids(), start);
    let c = &mut d.h.state_mut().c;
    c.undo(false, 1);
    c.send_undo();
    assert_eq!(c.undo_sent(), Some((false, 1)), "the redo was not sent");
    c.undo(true, 1);
    d.settle_rest();
    assert_eq!(d.ids(), start);
    assert!(steps(&d, true).is_empty());
    assert_eq!(steps(&d, false).len(), 1);
}

/// 要素の名前の変更を戻している返事を待つ間に設定か文書を変えても、変数の名前は今ある要素を指す
#[test]
fn flow_undo_a_rename_and_edit_while_waiting() {
    use lensbench_project::doc_ops::DocOp;
    for edit_doc in [false, true] {
        let mut d = Drive::quiet("undo a rename", open(P5));
        let id = d.ids()[0].clone();
        let vars = &mut d.h.state_mut().c.d.p.opt.vars;
        vars.push(lensbench_gui_model::run_set::opt::VarRow {
            name: format!("{id}:0.c"),
            ..Default::default()
        });
        d.settle_rest();
        let (block, to) = (id.clone(), "B7".to_owned());
        let c = &mut d.h.state_mut().c;
        c.apply_doc_ops(&[DocOp::RenameBlock { block, to }])
            .unwrap();
        d.settle_rest();
        let vars = |d: &Drive| {
            let v = &d.app().c.d.p.opt.vars;
            v.iter().map(|v| v.name.clone()).collect::<Vec<_>>()
        };
        assert_eq!(vars(&d), ["B7:0.c"]);
        let c = &mut d.h.state_mut().c;
        c.undo(true, 1);
        c.send_undo();
        assert_eq!(c.undo_sent(), Some((true, 1)), "the undo was not sent");
        if edit_doc {
            c.d.doc.edit_truth(|p| p.name = "edited".into());
        } else {
            c.d.p.opt.set.insert("iterations".into(), "9".into());
        }
        d.settle_rest();
        assert_eq!(d.ids()[0], id);
        assert_eq!(vars(&d), [format!("{id}:0.c")], "edit doc: {edit_doc}");
        // その変更を戻しても、戻した設定は今ある要素を指す
        command(&mut d, Key::Z);
        d.settle_rest();
        assert_eq!(vars(&d), [format!("{id}:0.c")], "edit doc: {edit_doc}");
    }
}

/// セル a〜b を選び、a の欄を開いて候補 item を押す
fn choose_in_range(d: &mut Drive, a: &str, b: &str, item: &str) {
    let (from, to) = (d.find(a, None), d.find(b, None).center());
    d.drag(from.center(), to);
    // a の右端の ▼（範囲は残る）
    d.click_at(egui::pos2(from.right() - 6.0, from.center().y));
    d.press_where("the choice", {
        let item = item.to_owned();
        move |l| l.starts_with(&item)
    });
}

/// 範囲を選んで候補から選ぶと、公差の組・メリット関数の種類のどちらも範囲の全部に入り、1 段で戻る
#[test]
fn flow_choice_into_a_range_of_settings() {
    let mut d = Drive::new("choice into a range", open(P5));
    d.menu(&["Run", "Tolerance"]);
    d.settle_rest();
    let before = tol(&d);
    choose_in_range(&mut d, "Row 2 Set", "Row 4 Set", "precision");
    let after = tol(&d);
    let lenses = after["lenses"].as_object().expect("lens rows");
    assert_eq!(lenses.len(), 3, "{after}");
    assert!(lenses.values().all(|l| l == "precision"), "{after}");
    assert_eq!(steps(&d, true), ["Settings: Tolerance"]);
    command(&mut d, Key::Z);
    d.settle();
    assert_eq!(tol(&d), before);

    d.menu(&["Run", "Optimize"]);
    d.press("Table: Merit function");
    for _ in 0..3 {
        d.press("Add term");
    }
    let types = |d: &Drive| -> Vec<String> {
        let t = &d.app().c.d.p.opt.terms;
        t.iter().map(|t| t.ty.clone()).collect()
    };
    let (was, n) = (types(&d), steps(&d, true).len());
    let last = format!("Row {} Type", was.len());
    let first = format!("Row {} Type", was.len() - 2);
    choose_in_range(&mut d, &first, &last, "ray");
    assert_eq!(types(&d)[was.len() - 3..], ["ray"; 3]);
    assert_eq!(steps(&d, true).len(), n + 1);
    command(&mut d, Key::Z);
    d.settle();
    assert_eq!(types(&d), was);
}

/// レンズデータの表: 面を何行か選んで面の種類を 1 つ選ぶと、選んだ面の全部に入り（変えられない座標ブレークの行は
/// 飛ばして数を知らせる）、1 段で戻る
#[test]
fn flow_choice_into_lens_data_rows() {
    let mut d = Drive::new("choice into surfaces", open(P5));
    let types = |d: &Drive| -> Vec<String> {
        let r = &d.app().c.d.sys.ld_rows;
        r.iter().map(|r| r.typ.clone()).collect()
    };
    let was = types(&d);
    assert_eq!(was[2..5], ["STANDARD", "COORDBRK", "STANDARD"]);
    d.press("Surface 4 Type");
    for _ in 0..2 {
        d.h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowUp);
        d.h.run_steps(1);
    }
    d.h.event(egui::Event::Text("EVEN".into()));
    d.h.run_steps(2);
    d.h.key_press(Key::Enter);
    d.settle_rest();
    let now = types(&d);
    let mut want = was.clone();
    want[2] = "EVENASPH".into();
    want[4] = "EVENASPH".into();
    assert_eq!(now, want);
    let status = &d.app().c.d.status.text;
    assert!(status.starts_with("1 cells were not changed"), "{status}");
    assert_eq!(steps(&d, true).len(), 1, "{:?}", steps(&d, true));
    command(&mut d, Key::Z);
    d.settle_rest();
    assert_eq!(types(&d), was);
}

/// 玉を並べ替えた後に、面の番号で書いた設定 `file`（先頭の玉の始めの面と、後の空気の番号から）を
/// 種類 `k` で読む（`table` の表を出して、か閉じたまま）。2 段とも元に戻し、
/// 1 段ずつ・続けて・履歴の一覧からまとめてやり直した後の設定を、
/// 並べ替えた後の先頭の玉と返す
fn load_and_redo(
    k: RunKind,
    table: Option<&str>,
    file: &dyn Fn(usize, usize) -> Value,
) -> (String, [Value; 4]) {
    let got = |d: &Drive| {
        let p = &d.app().c.d.p;
        p.sets().to_sets().copy(k)
    };
    let mut d = Drive::quiet("load settings by number", open(P5));
    d.settle_rest();
    let c = &mut d.h.state_mut().c;
    let id = c.d.doc.view().ids()[0].clone();
    let ops = lensbench_docedit::doc_edit::swap_ops(c.d.doc.truth_ref(), &id, 1).unwrap();
    c.apply_doc_ops(&ops).unwrap();
    d.settle_rest();
    if let Some(t) = table {
        d.menu(&["Run", k.label()]);
        d.settle_rest();
        d.press(t);
        d.settle_rest();
    }
    let ids = d.ids();
    let sys = d.app().c.param_sys();
    let face = sys.faces.iter().position(Option::is_some).unwrap();
    let air = sys.airs.iter().position(Option::is_some).unwrap();
    let path = std::env::temp_dir().join(format!(
        "lb-load-{}-{}-{}.json",
        k.name(),
        table.is_some(),
        std::process::id()
    ));
    std::fs::write(&path, file(face, air).to_string()).unwrap();
    crate::files::answer_next(Some(path.clone()));
    let load = Msg::Run(crate::run_data::RunAct::Load(k));
    d.h.state_mut().c.msgs.push(load);
    d.settle_rest();
    std::fs::remove_file(&path).unwrap();
    let set = got(&d);
    let n = steps(&d, true).len();
    let redone = [0, 1, 2].map(|how| {
        while !steps(&d, true).is_empty() {
            command(&mut d, Key::Z);
            d.settle_rest();
        }
        assert_ne!(d.ids(), ids);
        assert_eq!(steps(&d, false).len(), n);
        match how {
            2 => d.h.state_mut().c.undo(false, n),
            _ => {
                for _ in 0..n {
                    command(&mut d, Key::Y);
                    if how == 0 {
                        d.settle_rest();
                    }
                }
            }
        }
        d.settle_rest();
        assert_eq!(d.ids(), ids, "{k:?} {table:?} {how}");
        got(&d)
    });
    let [a, b, c] = redone;
    (ids[0].clone(), [set, a, b, c])
}

/// 並べ替えの後に面の番号で書いた設定のファイルを読むと、変数はブロックの名前で段に入り、どうやり直しても同じ玉を指す
/// （空気の名前を付ける段が増えても、全部元に戻せる）
#[test]
fn flow_redo_settings_loaded_by_surface_number() {
    let shown = Some("Table: Variables");
    for (k, table, want) in [
        (RunKind::Optimize, shown, ":0.c"),
        (RunKind::Optimize, None, ":0.c"),
        (RunKind::Optimize, shown, "_air.t"),
        (RunKind::Optimize, None, "_air.t"),
        (RunKind::Zoom, None, ":0.c"),
    ] {
        let var = |face, air| match want {
            "_air.t" => format!("{air}.t"),
            _ => format!("{face}.c"),
        };
        let file = |face, air| match k {
            RunKind::Zoom => {
                json!({"vars": [{"name": var(face, air), "lo": "", "hi": ""}]})
            }
            _ => json!({"vars": [var(face, air)], "iters": 9}),
        };
        let (first, all) = load_and_redo(k, table, &file);
        for v in all {
            assert_eq!(
                v["vars"][0]["name"],
                format!("{first}{want}"),
                "{k:?} {table:?}"
            );
        }
    }
}

/// 差し替え・公差・熱の設定は書いた名前のまま持ち、どうやり直しても読んだ物に戻る
#[test]
fn flow_redo_other_settings_loaded_from_a_file() {
    for k in [RunKind::Swap, RunKind::Tolerance, RunKind::Thermal] {
        let file = |j: usize, _| match k {
            RunKind::Swap => json!({"variables": ["d1"], "slots": [], "top": 7}),
            RunKind::Tolerance => json!({"tolerances": [{"param": format!("{j}.r"), "pm": 0.1}],
                "compensators": [format!("{j}.t")]}),
            _ => json!({"temps": [10.0, 30.0]}),
        };
        let (_, [set, a, b, c]) = load_and_redo(k, None, &file);
        assert_eq!([&a, &b, &c], [&set; 3], "{k:?}");
    }
}

/// 先頭の玉 `id` を後ろへ動かす
fn swap_first(d: &mut Drive) {
    let c = &mut d.h.state_mut().c;
    let id = c.d.doc.view().ids()[0].clone();
    let ops = lensbench_docedit::doc_edit::swap_ops(c.d.doc.truth_ref(), &id, 1).unwrap();
    c.apply_doc_ops(&ops).unwrap();
}

/// 変数の表を閉じたまま、面の番号で書いた設定がどこから来ても（組み直しの途中・自動の組み直しを切ったときに読む、開いた
/// 文書、前の実行の設定、新規の前に戻した文書）、系ができたらブロックの名前に直り、その後の並べ替えで別の玉を指さない
#[test]
fn flow_numbered_variables_follow_the_lens_with_the_table_closed() {
    // 先頭の玉の始めの面の番号（並べ替えの前と後）
    let face = |d: &Drive| {
        let sys = d.app().c.param_sys();
        sys.faces.iter().position(Option::is_some).unwrap()
    };
    let faces = {
        let mut d = Drive::quiet("numbers", open(P5));
        d.settle_rest();
        let was = face(&d);
        swap_first(&mut d);
        d.settle_rest();
        [was, face(&d)]
    };
    for k in [RunKind::Optimize, RunKind::Zoom] {
        for from in ["file", "file, manual", "opened", "history", "new"] {
            let mut d = Drive::quiet("numbered variables", open(P5));
            d.settle_rest();
            let number = format!(
                "{}.c",
                faces[usize::from(!matches!(from, "opened" | "new"))]
            );
            let name = |d: &Drive| {
                let mut s = d.app().c.d.p.sets().to_sets();
                s.muts().block_vars(k)[0].clone()
            };
            let set = match k {
                RunKind::Zoom => {
                    json!({"vars": [{"name": &number, "lo": "", "hi": ""}]})
                }
                _ => json!({"vars": [&number]}),
            };
            let build = |d: &mut Drive| {
                if from == "file, manual" {
                    d.h.state_mut().c.build_doc();
                }
                d.settle_rest();
            };
            d.h.state_mut().c.s.auto_build = from != "file, manual";
            match from {
                // 組み直しを待つ間に読む
                "file" | "file, manual" => {
                    swap_first(&mut d);
                    let path = std::env::temp_dir().join(format!(
                        "lb-numbered-{}-{}.json",
                        k.name(),
                        std::process::id()
                    ));
                    std::fs::write(&path, set.to_string()).unwrap();
                    crate::files::answer_next(Some(path.clone()));
                    let load = Msg::Run(crate::run_data::RunAct::Load(k));
                    d.h.state_mut().c.msgs.push(load);
                    d.h.run_steps(3);
                    std::fs::remove_file(&path).unwrap();
                    if from == "file, manual" {
                        assert_eq!(name(&d), number, "{k:?}");
                    }
                }
                "history" => {
                    let c = &mut d.h.state_mut().c;
                    let id = c.d.p.runs.begin(k, json!({}), false, None);
                    c.d.p.load_set(k, &set).unwrap();
                    let was = c.d.p.tool_set(k).unwrap();
                    c.d.p.runs.get_mut(id).unwrap().result.settings = was;
                    c.d.p.sets_mut().put(Default::default());
                    c.d.set_hist.settle(c.d.p.sets());
                    swap_first(&mut d);
                    let back = Msg::Run(crate::run_data::RunAct::UseSettings(id));
                    d.h.state_mut().c.msgs.push(back);
                }
                _ => {
                    let c = &mut d.h.state_mut().c;
                    let mut design = serde_json::Map::new();
                    design.insert(k.name().into(), set.clone());
                    c.set_panels(&design.into());
                    if from == "new" {
                        c.new_system();
                        d.settle_rest();
                        command(&mut d, Key::Z);
                    }
                }
            }
            build(&mut d);
            let first = d.ids()[0].clone();
            assert_eq!(name(&d), format!("{first}:0.c"), "{k:?} {from}");
            swap_first(&mut d);
            build(&mut d);
            assert_ne!(d.ids()[0], first);
            assert_eq!(name(&d), format!("{first}:0.c"), "{k:?} {from}");
        }
    }
}

/// 組み直しの途中、要素の面の範囲だけが新しくなって面の行を待っている間に、並べ替えを元へ戻す: 前の並びの行と新しい並びの
/// 範囲を混ぜて番号を読まず、戻した並びの系で直す。面の表からの書き込みも、その間は断る
#[test]
fn flow_numbered_variables_wait_for_the_rows_after_a_move_taken_back() {
    let mut d = Drive::quiet("numbers of a move taken back", open(P5));
    d.settle_rest();
    let first = d.ids()[0].clone();
    // 並びで変わる面の番号（先頭の玉の後ろの面）
    let faces = d.app().c.param_sys().faces.clone();
    let at = (faces.iter()).rposition(|f| f.as_ref().is_some_and(|f| f.0 == first));
    let number = format!("{}.c", at.unwrap());
    let half = |d: &Drive| {
        !matches!(
            d.app().c.d.sys.loaded,
            crate::app::sys_copy::Loading::Unknown
        )
    };
    let mut seen = false;
    for _ in 0..50 {
        swap_first(&mut d);
        for _ in 0..2000 {
            d.h.run_steps(1);
            if half(&d) || !d.app().c.busy() {
                break;
            }
        }
        seen = half(&d);
        // 元の並びへ戻す
        swap_back(&mut d, &first);
        if seen {
            break;
        }
        d.settle_rest();
    }
    assert!(seen, "the rows never came after the blocks");
    let set = json!({"vars": [&number], "iters": 2});
    let c = &mut d.h.state_mut().c;
    c.d.p.load_set(RunKind::Optimize, &set).unwrap();
    c.settle_vars();
    assert_eq!(c.d.p.opt.vars[0].name, number);
    assert!(c.rows_ready().is_err());
    d.settle_rest();
    assert_eq!(d.ids()[0], first);
    let name = d.app().c.d.p.opt.vars[0].name.clone();
    assert!(name.starts_with(&format!("{first}:")), "{name}");
}

/// 要素 `first` を先頭へ戻す
fn swap_back(d: &mut Drive, first: &str) {
    let c = &mut d.h.state_mut().c;
    assert_ne!(c.d.doc.view().ids()[0], first);
    let ops = lensbench_docedit::doc_edit::swap_ops(c.d.doc.truth_ref(), first, -1).unwrap();
    c.apply_doc_ops(&ops).unwrap();
}

/// 開いた文書の、名前の無い空気を番号で指す変数: 開いただけでは文書は変わらない。保存したファイルでは空気に名前が付き、
/// 回すと文書の空気に名前を付けて回る。その段を元に戻しても付け直さない
#[test]
fn flow_run_a_numbered_air_of_an_opened_project() {
    let mut d = Drive::quiet("numbered air", open(P5));
    d.settle_rest();
    let sys = d.app().c.param_sys();
    let air = sys.airs.iter().position(Option::is_some).unwrap();
    let want = format!("{}_air", d.ids()[0]);
    let rev = d.app().c.d.doc.rev;
    let design = json!({"optimize": {"vars": [format!("{air}.t")], "terms": [{"type": "spot", "field": 1}], "iters": 2}});
    d.h.state_mut().c.set_panels(&design);
    d.settle_rest();
    let name = |d: &Drive| d.app().c.d.p.opt.vars[0].name.clone();
    let named = |d: &Drive| {
        let p = serde_json::to_value(d.app().c.d.doc.truth_ref()).unwrap();
        lensbench_project::refs::ids(&p).contains(&want)
    };
    assert_eq!(name(&d), format!("{want}.t"));
    assert_eq!((d.app().c.d.doc.rev, named(&d)), (rev, false));
    let c = &mut d.h.state_mut().c;
    let (doc, panels) = (c.d.doc.mark(), c.panels_value());
    let v = lensbench_docedit::doc_save::content(&doc, &panels, Default::default(), None);
    assert!(lensbench_project::refs::ids(&v).contains(&want));
    d.menu(&["Run", "Optimize"]);
    d.press_run();
    d.settle_rest();
    let run = d.run(RunKind::Optimize);
    assert_eq!(run.params["vars"][0]["name"], format!("{want}.t"));
    assert!(
        run.result.result.is_some(),
        "{:?} {:?} {}",
        run.state,
        run.note,
        d.app().c.d.status.text
    );
    assert!(named(&d));
    while !steps(&d, true).is_empty() {
        command(&mut d, Key::Z);
        d.settle_rest();
    }
    assert!(!named(&d));
}
