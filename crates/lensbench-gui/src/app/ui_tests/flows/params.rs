//! 見るパラメータ（システムのプロパティの「パラメータ」の節）で変えた値が文書に入り、保存・元に戻すに乗る

use super::*;
use egui::{Key, Modifiers};

const P6: &str = "examples/projects/P6_states_focus_group.json";

fn add(d: &mut Drive, name: &str) {
    d.h.state_mut().c.msgs.push(Msg::AddParam(name.into()));
    d.settle_rest();
}

fn set(d: &mut Drive, name: &str, x: f64) {
    d.h.state_mut().c.msgs.push(Msg::SetParam(name.into(), x));
    d.settle_rest();
}

fn value(d: &Drive, name: &str) -> f64 {
    let c = &d.app().c;
    let x = c.d.sys.param_vals.get(name).copied();
    x.unwrap_or_else(|| panic!("{name}: no value ({})", c.d.status.text))
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// 保存したファイルを開き直す
fn reopen(d: Drive, file: &std::path::Path, names: &[&str]) -> Drive {
    drop(d);
    let args = Args {
        open: Some(file.to_path_buf()),
        ..open(P6)
    };
    let mut d = Drive::quiet("params saved", args);
    for n in names {
        add(&mut d, n);
    }
    d
}

/// 要素・群の動き、id のある空気、面の値、面の偏心は、どの順に書いても文書に入り、保存して開き直しても残る
#[test]
fn flow_params_are_saved() {
    let mut d = Drive::quiet("params saved", open(P6));
    let rows = d.app().c.d.sys.ld_rows.len();
    let want = [
        ("L1.tx", 0.3),
        ("L1.ty", -0.2),
        ("front.dx", 0.05),
        ("L3.dy", 0.1),
        ("d.t", 1.4),
        ("L1_air.t", 6.0),
        ("L1:0.r", 24.0),
        ("L3:0.dx", 0.02),
    ];
    d.h.state_mut()
        .c
        .msgs
        .push(Msg::SystemSec(crate::sysset::Sec::Params));
    for (n, _) in want {
        add(&mut d, n);
    }
    d.type_into("L1.tx", 0, "0.3");
    d.settle_rest();
    // 傾けた玉の前後に座標変換の面が入る
    assert!(d.app().c.d.sys.ld_rows.len() > rows);
    for (n, x) in &want[1..] {
        set(&mut d, n, *x);
    }
    for (n, x) in want {
        assert!(close(value(&d, n), x), "{n}: {}", value(&d, n));
    }
    let file = std::env::temp_dir().join(format!("lb-gui-params-{}.json", std::process::id()));
    d.h.state_mut().c.save_to(file.clone(), true);
    d.settle();
    let names: Vec<&str> = want.iter().map(|x| x.0).collect();
    let d = reopen(d, &file, &names);
    let _ = std::fs::remove_file(&file);
    for (n, x) in want {
        assert!(
            close(value(&d, n), x),
            "{n} after reopening: {}",
            value(&d, n)
        );
    }
}

/// 変えた値は 1 つの段として元に戻り、ほかの編集の後も残る
#[test]
fn flow_params_undo_and_survive_other_edits() {
    let mut d = Drive::quiet("params undo", open(P6));
    add(&mut d, "L1.tx");
    let before = d.app().c.d.doc.truth_ref().to_json();
    set(&mut d, "L1.tx", 0.3);
    let steps: Vec<String> = (d.app().c.undo_list(true).into_iter())
        .map(|s| s.title)
        .collect();
    assert!(
        steps.len() == 1 && steps[0].starts_with("Parameters"),
        "{steps:?}"
    );
    let c = &mut d.h.state_mut().c;
    let ops = lensbench_docedit::doc_edit::air_ops(c.d.doc.truth_ref(), "L1", None, Some(6.0));
    c.apply_doc_ops(&ops.unwrap()).unwrap();
    d.settle_rest();
    assert!(close(value(&d, "L1.tx"), 0.3));
    for _ in 0..2 {
        d.h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        d.settle_rest();
    }
    assert!(close(value(&d, "L1.tx"), 0.0));
    assert_eq!(d.app().c.d.doc.truth_ref().to_json(), before);
}

/// 文書に書けない値は、当てずに理由を出す（当てたように見せて保存で落とさない）。後の値は書ける
#[test]
fn flow_params_say_why_a_value_is_refused() {
    let mut d = Drive::quiet("params refused", open(P6));
    for n in ["aper", "front.shift", "L1.dy"] {
        add(&mut d, n);
    }
    let before = d.app().c.d.doc.truth_ref().to_json();
    // 系全体の値と、状態が変えている群の移動
    for (n, was, why) in [
        ("aper", 10.0, "system properties"),
        ("front.shift", 0.0, "states change its shift"),
    ] {
        set(&mut d, n, 0.3);
        let st = &d.app().c.d.status;
        assert!(st.error && st.text.contains(why), "{n}: {}", st.text);
        assert!(close(value(&d, n), was), "{n}");
        assert_eq!(d.app().c.d.doc.truth_ref().to_json(), before, "{n}");
    }
    set(&mut d, "L1.dy", 0.1);
    assert!(close(value(&d, "L1.dy"), 0.1));
    assert_ne!(d.app().c.d.doc.truth_ref().to_json(), before);
}

/// 「自動で更新」を切っていても、値は文書に入り、系を作り直す
#[test]
fn flow_params_without_auto_update() {
    let mut d = Drive::quiet("params manual", open(P6));
    d.h.state_mut().c.s.auto_update = false;
    for (n, x) in [("L1.tx", 0.3), ("d.t", 1.4), ("L3:0.dx", 0.02)] {
        add(&mut d, n);
        set(&mut d, n, x);
        assert!(close(value(&d, n), x), "{n}: {}", value(&d, n));
    }
    let c = &mut d.h.state_mut().c;
    assert!(c.rows_current() && c.d.pending_set.is_empty());
    c.s.auto_update = true;
}

/// 空気の厚みは、その空気だけの値（折り返した後も正、間の要素を外していてもその分は入らない）で読み書きし、キューブ BS の
/// 中のように書く所の無い面の値は、変わったように見せずに断る
#[test]
fn flow_params_of_air_and_fixed_faces() {
    let sample = |f: &str| Args {
        open: Some(root().join("examples/projects").join(f)),
        ..open(P6)
    };
    for (f, air, t) in [
        ("P2_off_air.json", "L_air.t", 3.0),
        ("P3_fold.json", "M1_air.t", 20.0),
    ] {
        let mut d = Drive::quiet("params air", sample(f));
        add(&mut d, air);
        assert!(close(value(&d, air), t), "{f}: {}", value(&d, air));
        set(&mut d, air, t + 0.5);
        assert!(close(value(&d, air), t + 0.5), "{f}: {}", value(&d, air));
        let c = &d.app().c;
        let k =
            c.d.doc
                .view()
                .rows
                .iter()
                .position(|r| air.starts_with(&r.id));
        let gap = c.d.doc.view().gap_after(k.unwrap()).unwrap();
        assert!(close(gap, t + 0.5), "{f}: {gap}");
    }
    let mut d = Drive::quiet("params fixed", sample("P27_power_budget.json"));
    let before = d.app().c.d.doc.truth_ref().to_json();
    add(&mut d, "BS:0.t");
    set(&mut d, "BS:0.t", 6.0);
    assert!(d.app().c.d.status.error);
    assert!(close(value(&d, "BS:0.t"), 5.0));
    assert_eq!(d.app().c.d.doc.truth_ref().to_json(), before);
}

/// ソルブで決まる空気と、次の要素の位置で決まる空気は、書いても効かないので断る
#[test]
fn flow_params_of_air_without_effect() {
    for (f, n, why) in [
        ("tests/refs/A0/system.zmx", "L3_air.t", "Remove it first"),
        (
            "examples/projects/P20_mach_zehnder.json",
            "M1_air.t",
            "position of the next element",
        ),
    ] {
        let mut d = Drive::quiet("params held", open(f));
        let before = d.app().c.d.doc.truth_ref().to_json();
        add(&mut d, n);
        let was = value(&d, n);
        set(&mut d, n, was + 1.0);
        let st = &d.app().c.d.status;
        assert!(st.error && st.text.contains(why), "{f}: {}", st.text);
        assert_eq!(value(&d, n), was, "{f}");
        assert_eq!(d.app().c.d.doc.truth_ref().to_json(), before, "{f}");
    }
}

/// 欄を引くように、フレームごとに値を変える（1.1 から 0.1 ずつ 2.2 まで）
fn drag(d: &mut Drive, name: &str) {
    let at = egui::pos2(2.0, 500.0);
    d.h.event(egui::Event::PointerMoved(at));
    d.h.event(press(at, true));
    d.h.step();
    for i in 1..=12 {
        let x = 1.0 + 0.1 * f64::from(i);
        d.h.state_mut().c.msgs.push(Msg::SetParam(name.into(), x));
        d.h.step();
    }
    d.h.event(press(at, false));
}

fn press(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// 欄を引いて変えた値は、途中で何度書いても、組み直しを待って書いても、元に戻す 1 段になる
#[test]
fn flow_params_drag_is_one_step() {
    // 要素の動き・空気・面の厚み・面の偏心（serve の write_back で書く）
    for n in ["L1.tx", "d.t", "L1:0.t", "L3:0.dx"] {
        let mut d = Drive::quiet("params drag", open(P6));
        add(&mut d, n);
        let (was, before) = (value(&d, n), d.app().c.d.doc.truth_ref().to_json());
        drag(&mut d, n);
        d.settle_rest();
        assert!(close(value(&d, n), 2.2), "{n}: {}", value(&d, n));
        let steps: Vec<String> = (d.app().c.undo_list(true).into_iter())
            .map(|s| s.title)
            .collect();
        assert!(
            steps.len() == 1 && steps[0].starts_with("Parameters"),
            "{n}: {steps:?}"
        );
        d.h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        d.settle_rest();
        assert!(close(value(&d, n), was), "{n}: {}", value(&d, n));
        assert_eq!(d.app().c.d.doc.truth_ref().to_json(), before, "{n}");
    }
}

/// 組み直しの間に保存しても、画面に出ている値がファイルに入る（書き終えるまで保存を待たせる）
#[test]
fn flow_params_saved_while_rebuilding() {
    for (i, n) in ["L1.tx", "d.t", "L1:1.t", "L3:0.dx"].iter().enumerate() {
        let mut d = Drive::quiet("params save soon", open(P6));
        add(&mut d, n);
        drag(&mut d, n);
        let name = format!("lb-gui-params-soon-{}-{i}.json", std::process::id());
        let file = std::env::temp_dir().join(name);
        d.h.state_mut().c.save_to(file.clone(), true);
        // まだ書いていない値があるうちは、保存した・変更は無い、と言わない
        let c = &d.app().c;
        assert_eq!(c.saving(), !file.exists(), "{n}");
        assert_eq!(c.d.dirty(), c.saving(), "{n}");
        d.settle_rest();
        let c = &d.app().c;
        assert!(!c.saving() && !c.d.dirty(), "{n}: {}", c.d.status.text);
        assert!(close(value(&d, n), 2.2), "{n}: {}", value(&d, n));
        let d = reopen(d, &file, &[n]);
        let _ = std::fs::remove_file(&file);
        assert!(
            close(value(&d, n), 2.2),
            "{n} after reopening: {}",
            value(&d, n)
        );
    }
}

/// 保存を待たせた値が断られたら、保存もやめて理由を残す（もう一度保存すれば、断った後の文書を書く）
#[test]
fn flow_params_refused_while_saving() {
    let mut d = Drive::quiet(
        "params save refused",
        open("examples/projects/P20_mach_zehnder.json"),
    );
    add(&mut d, "M1_air.t");
    let was = value(&d, "M1_air.t");
    let file = std::env::temp_dir().join(format!("lb-gui-params-no-{}.json", std::process::id()));
    // 組み直しを頼み、返事はまだ受け取っていない
    d.h.state_mut().c.build_doc();
    d.h.step();
    d.h.state_mut()
        .update(Msg::SetParam("M1_air.t".into(), was + 1.0));
    d.h.state_mut().c.save_to(file.clone(), true);
    assert!(d.app().c.saving() && !file.exists());
    d.settle_rest();
    let c = &d.app().c;
    let why = "position of the next element";
    assert!(
        c.d.status.error && c.d.status.text.contains(why),
        "{}",
        c.d.status.text
    );
    assert!(!c.saving() && !file.exists());
    d.h.state_mut().c.save_to(file.clone(), true);
    assert!(file.exists());
    let _ = std::fs::remove_file(&file);
}

/// 組み直しの返事を待っているところで値を変える（組み直しの長い系で、欄を変えた直後と同じ）
fn set_while_busy(d: &mut Drive, name: &str, x: f64) {
    let c = &mut d.h.state_mut().c;
    c.build_doc();
    c.set_param(name.into(), x);
}

/// 値を書き終える前に同じタブの文書を替えても、値は前の文書と待たせた保存に入り、次の文書には入らない
#[test]
fn flow_params_leave_the_document() {
    let id = std::process::id();
    for (i, n) in ["d.t", "L1:1.t", "L3:0.dx"].iter().enumerate() {
        for new in [true, false] {
            let file =
                std::env::temp_dir().join(format!("lb-gui-params-leave-{id}-{i}-{new}.json"));
            let mut d = Drive::quiet("params leave", open(P6));
            add(&mut d, n);
            let was = d.app().c.d.doc.truth_ref().to_json();
            // 読んだファイルの答え（同じ id の要素がある別のファイル）
            let read = json!({ "doc": d.h.state_mut().c.d.doc.mark().file(), "gui": {} });
            set_while_busy(&mut d, n, 2.2);
            let c = &mut d.h.state_mut().c;
            c.save_to(file.clone(), true);
            assert!(c.saving(), "{n}");
            if new {
                c.new_system();
            } else {
                // 読んだ答えが、値を書き終えるより先に来た
                c.open_doc_peeked(&root().join("examples/projects/other.json"), Some(&read));
            }
            d.settle_rest();
            let c = &d.app().c;
            assert!(!c.saving() && c.d.pending_set.is_empty(), "{n}");
            if new {
                assert!(c.d.doc.view().is_empty(), "{n}");
            } else {
                assert_eq!(c.d.doc.truth_ref().to_json(), was, "{n}");
                let name = c.d.loc.doc_path.as_ref().and_then(|p| p.file_name());
                assert_eq!(name.unwrap(), "other.json", "{n}");
                assert!(!c.d.dirty(), "{n}");
            }
            // 替えた文書を戻すと、変えた値のまま
            d.h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
            d.settle_rest();
            assert_ne!(d.app().c.d.doc.truth_ref().to_json(), was, "{n}");
            let d = reopen(d, &file, &[n]);
            let _ = std::fs::remove_file(&file);
            assert!(close(value(&d, n), 2.2), "{n}: {}", value(&d, n));
        }
    }
}

/// 値を書き終える前に元に戻すと、その値が戻る（残りが後から当たらない）
#[test]
fn flow_params_undo_before_written() {
    for n in ["d.t", "L1:1.t", "L3:0.dx"] {
        let mut d = Drive::quiet("params undo soon", open(P6));
        add(&mut d, n);
        let (was, before) = (value(&d, n), d.app().c.d.doc.truth_ref().to_json());
        set_while_busy(&mut d, n, 2.2);
        d.h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        d.settle_rest();
        assert_eq!(d.app().c.d.doc.truth_ref().to_json(), before, "{n}");
        assert!(close(value(&d, n), was), "{n}: {}", value(&d, n));
    }
}

/// 元に戻すを頼んだ後にもう一度変えた値は戻さない（戻すのは、頼む前に変えた分だけ）
#[test]
fn flow_params_changed_after_the_undo() {
    for n in ["d.t", "L1:1.t"] {
        let mut d = Drive::quiet("params after undo", open(P6));
        add(&mut d, n);
        let was = value(&d, n);
        set_while_busy(&mut d, n, 2.2);
        let c = &mut d.h.state_mut().c;
        c.undo(true, 1);
        assert!(!c.d.put_off.is_empty(), "{n}: the undo did not wait");
        c.set_param(n.into(), 3.3);
        d.settle_rest();
        assert!(close(value(&d, n), 3.3), "{n}: {}", value(&d, n));
        d.h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        d.settle_rest();
        assert!(close(value(&d, n), was), "{n}: {}", value(&d, n));
    }
}

/// 元に戻すを待つ間に変えた値は、続けて頼んだ保存にも入る（直す前は、戻す前の値がファイルに入った）。その後に文書を
/// 替えても、保存は前の文書を書く
#[test]
fn flow_params_saved_after_the_undo() {
    for (i, n) in ["d.t", "L1:1.t", "L3:0.dx"].iter().enumerate() {
        // 保存だけ / 保存の後に新規 / 新規の後に保存（画面はまだ前の文書）
        for order in 0..3 {
            let mut d = Drive::quiet("params save after undo", open(P6));
            add(&mut d, n);
            let name = format!("lb-gui-params-undo-{}-{i}-{order}.json", std::process::id());
            let file = std::env::temp_dir().join(name);
            set_while_busy(&mut d, n, 2.2);
            let c = &mut d.h.state_mut().c;
            c.undo(true, 1);
            if order == 2 {
                c.new_system();
            }
            c.set_param(n.to_string(), 3.3);
            c.save_to(file.clone(), true);
            assert!(c.saving() && c.d.dirty() && !file.exists(), "{n} {order}");
            if order == 1 {
                c.new_system();
            }
            d.settle_rest();
            let c = &d.app().c;
            assert!(!c.saving() && c.d.put_off.is_empty(), "{n} {order}");
            if order == 0 {
                assert!(!c.d.dirty(), "{n}: {}", c.d.status.text);
                assert!(close(value(&d, n), 3.3), "{n}: {}", value(&d, n));
            } else {
                assert!(c.d.doc.view().is_empty(), "{n} {order}");
            }
            let d = reopen(d, &file, &[n]);
            let _ = std::fs::remove_file(&file);
            assert!(close(value(&d, n), 3.3), "{n} {order}: {}", value(&d, n));
        }
    }
}

/// 右の設定で値を変え、組み直しを待つ間に面の表へ値を打っても、その値は消えずに両方が入る。
#[test]
fn flow_typing_in_the_table_with_changes_not_updated() {
    use lensbench_gui_model::lens_data::{Act, Col};
    let mut d = Drive::quiet("typed manual", open(P6));
    d.h.state_mut().c.d.hold_build = true;
    let air = |d: &Drive, k: usize| d.app().c.d.doc.view().air(k).unwrap();
    // 要素の後の間隔を、面の表を通さずに変える（右の設定と同じ道）
    let gap = |d: &mut Drive, k: usize, t: f64| {
        let edits = vec![lensbench_docedit::fig_edit::FigEdit::Gap { k: Some(k), t }];
        let c = &mut d.h.state_mut().c;
        c.apply_cat(lensbench_gui_model::catalog::CatEdit::Fig {
            edits,
            refocus: false,
        });
        d.settle();
    };
    let n = d.app().c.d.doc.view().len();
    let (a, b) = (0, n - 2);
    let row = {
        let c = &d.app().c;
        let id = &c.d.doc.view().ids()[b];
        let at = c.d.sys.elem_blocks.iter().find(|x| x.0 == *id).unwrap();
        at.1[0][1]
    };
    let was = air(&d, b);
    let steps = d.app().c.undo_list(true).len();
    let t = air(&d, a) + 2.0;
    gap(&mut d, a, t);
    let first = air(&d, a);
    let waiting = |d: &Drive| !d.app().c.d.loc.built_combo.same(&d.app().c.d.doc);
    assert!(waiting(&d));
    // 組み直しを始め、終わったらまた止める
    let build = |d: &mut Drive| {
        d.h.state_mut().c.d.hold_build = false;
        d.settle();
        d.h.state_mut().c.d.hold_build = true;
    };
    // 続けて 2 つ打つ（2 つ目は同じ面の別の欄）
    for (col, value) in [(Col::T, json!(was + 1.0)), (Col::Comment, json!("typed"))] {
        let e = Act::Edit { j: row, col, value };
        d.h.state_mut().c.msgs.push(Msg::LensData(e));
    }
    build(&mut d);
    assert!(!waiting(&d) && d.app().c.d.sys.held_rows.is_empty());
    assert_eq!(air(&d, a), first);
    assert!(close(air(&d, b), was + 1.0), "{}", air(&d, b));
    let c = &d.app().c;
    assert!(!c.d.status.error, "{}", c.d.status.text);
    assert_eq!(c.d.sys.ld_rows[row].comment, "typed");
    assert!(close(c.d.sys.ld_rows[row].t, was + 1.0));
    assert!(c.undo_list(true).len() > steps + 1);
    // 前の要素を外した後でも、打った行の要素に当たる（面の番号はずれる）
    let id = d.app().c.d.doc.view().ids()[b].clone();
    d.h.state_mut().c.remove_elem(1);
    d.settle();
    let e = Act::Edit {
        j: row,
        col: Col::T,
        value: json!(was + 3.0),
    };
    d.h.state_mut().c.msgs.push(Msg::LensData(e));
    build(&mut d);
    let k = d
        .app()
        .c
        .d
        .doc
        .view()
        .ids()
        .iter()
        .position(|x| *x == id)
        .unwrap();
    assert!(close(air(&d, k), was + 3.0), "{}", d.app().test_state());
    // 打った行の要素を外していたら、ほかの面に入れずに理由を残す
    let row = d
        .app()
        .c
        .d
        .sys
        .elem_blocks
        .iter()
        .find(|x| x.0 == id)
        .unwrap()
        .1[0][1];
    let left = |d: &Drive| d.app().c.d.doc.truth_ref().to_json();
    d.h.state_mut().c.remove_elem(k);
    d.settle();
    let before = left(&d);
    let e = Act::Edit {
        j: row,
        col: Col::T,
        value: json!(1.25),
    };
    d.h.state_mut().c.msgs.push(Msg::LensData(e));
    build(&mut d);
    assert_eq!(left(&d), before);
    let st = &d.app().c.d.status;
    assert!(
        st.error && st.text.contains("removed or renumbered"),
        "{}",
        st.text
    );
    d.h.state_mut().c.d.hold_build = false;
}
