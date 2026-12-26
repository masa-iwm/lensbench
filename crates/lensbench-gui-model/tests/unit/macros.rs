//! ZPL マクロの欄の決まり

use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::sys_doc::SysDoc;
use lensbench_docedit::sys_parts::{SysHead, SysParts};
use lensbench_gui_model::combo_doc::test_doc;
use lensbench_gui_model::macros::{add, problem, remove, rename, set_source, uses};
use lensbench_project::edit_spec::{BlockRef, MacroSolveOp, Ref, SolveOp, SurfaceOp};

#[test]
fn shows_the_line_that_does_not_parse() {
    assert!(problem("x = 1\nSOLVERETURN (x +").is_some());
    assert_eq!(problem("x = 1\nSOLVERETURN x"), None);
    assert_eq!(problem("! the value of the solve\nSOLVERETURN 0\n"), None);
}

/// マクロ 2 つと、2 つ目のマクロを名前と番号で指すソルブを持つ玉の文書の系の値
fn combo() -> SysDoc {
    let mut p = lensbench_docedit::elem::raw::empty_catalog();
    let at = BlockRef::Sys(Ref::Index(1));
    p.ops_mut().unwrap().push(SurfaceOp::AddSolve(SolveOp {
        surface: at.clone(),
        kind: Some("macro_thick".into()),
        value: None,
        other: None,
        param: None,
        macro_ref: Some(Ref::Name("macro2".into())),
    }));
    p.ops_mut()
        .unwrap()
        .push(SurfaceOp::AddMacroSolve(MacroSolveOp {
            surface: at,
            macro_ref: Ref::Index(1),
            what: "k".into(),
        }));
    let doc = test_doc(
        serde_json::json!({"type": "epd", "value": 5.0}),
        vec![p.block("L1"), serde_json::json!({"type": "air", "t": 5.0})],
    );
    let mut c = SysDoc::new(&doc, None, &Default::default());
    add(&mut c);
    add(&mut c);
    c
}

/// 要素の面の操作（文書の順）
fn ops(c: &SysDoc) -> Vec<SurfaceOp> {
    let mut v = Vec::new();
    c.each_op(&mut |o| v.push(o.clone()));
    v
}

/// 名前は MACRO1・MACRO2 と空いたものを付け、名前を変えるとソルブの指す名前も変わる。同じ名前は断る
#[test]
fn add_rename_and_refuse_a_used_name() {
    let mut c = combo();
    assert_eq!(c.sys().macros[1].name, "MACRO2");
    assert_eq!(uses(&c, 1), 2);
    assert_eq!(uses(&c, 0), 0);
    assert!(rename(&mut c, 1, "macro1").is_err());
    assert!(rename(&mut c, 1, "").is_err());
    rename(&mut c, 1, "FOCUS").unwrap();
    assert_eq!(c.sys().macros[1].name, "FOCUS");
    assert!(matches!(&ops(&c)[0], SurfaceOp::AddSolve(s)
        if s.macro_ref == Some(Ref::Name("FOCUS".into()))));
    assert_eq!(uses(&c, 1), 2);
}

/// 使っているマクロは消さない。前のマクロを消すと番号で指すソルブは詰める
#[test]
fn remove_keeps_used_macros_and_shifts_numbers() {
    let mut c = combo();
    assert!(!remove(&mut c, 1));
    assert!(remove(&mut c, 0));
    assert_eq!(c.sys().macros.len(), 1);
    assert!(matches!(&ops(&c)[1], SurfaceOp::AddMacroSolve(m)
        if m.macro_ref == Ref::Index(0)));
    assert_eq!(uses(&c, 0), 2);
}

/// 文を替えても名前は残る
#[test]
fn the_text_is_replaced_and_the_name_stays() {
    let mut c = combo();
    set_source(&mut c, 1, "SOLVERETURN 2");
    let m = &c.sys().macros[1];
    assert_eq!((m.name.as_str(), &*m.source), ("MACRO2", "SOLVERETURN 2"));
}
