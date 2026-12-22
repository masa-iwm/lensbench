//! ZPL マクロ（プロジェクトの `macros`。.zmx を分けたときのソルブのマクロ）の欄: 文を編み、マクロを足す・消す・
//! 名前を変える。ソルブ（要素の面の操作）は名前か番号でマクロを指すので、名前を変えると指す名前も変え、消すときは
//! 後ろの番号を詰める。ソルブが指しているマクロは消さない

use egui::{RichText, Ui};
use lensbench_core::zpl_solve::Macro;
use lensbench_project::edit_spec::{Ref, SurfaceOp};

use lensbench_docedit::sys_parts::{SysHead, SysParts};
use lensbench_gui_base::i18n::{tr, trf};

/// 欄を描く。変えたら true
pub(crate) fn ui<C: SysParts + SysHead>(ui: &mut Ui, c: &mut C, weak: egui::Color32) -> bool {
    let mut changed = false;
    ui.label(
        RichText::new(tr(
            "The macros called by the macro solves (set a macro solve from the cell menu of the Lens Data table). Renaming also renames it in the solves",
        ))
        .small()
        .color(weak),
    );
    let mut drop = None;
    let mut rename = None;
    for i in 0..c.sys().macros.len() {
        let name = c.sys().macros[i].name.clone();
        let mut src = c.sys().macros[i].source.clone();
        ui.add_space(4.0);
        let used = uses(c, i, &name);
        let lbl = ui.label(RichText::new(format!("{}. {name}", i + 1)).strong());
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Macro name")).color(weak));
            if let Some(n) = name_field(ui, i, &name) {
                rename = Some((i, n));
            }
            let b = ui
                .add_enabled(used == 0, egui::Button::new("🗑").small())
                .on_hover_text(tr("Delete the macro"))
                .on_disabled_hover_text(trf(
                    "{} solves use this macro (remove them first)",
                    &[&used],
                ));
            if b.clicked() {
                drop = Some(i);
            }
        });
        let r = ui
            .add(
                egui::TextEdit::multiline(&mut src)
                    .code_editor()
                    .desired_rows(4)
                    .desired_width(f32::INFINITY),
            )
            .labelled_by(lbl.id);
        if let Some(e) = problem(&src) {
            ui.colored_label(
                lensbench_gui_kit::theme::error(ui.visuals()),
                lensbench_core::i18n::tr(&e),
            );
        }
        if r.changed() {
            // 解釈した文を捨てる（次に使うときに解釈し直す）
            c.sys_mut().macros[i] = Macro::unparsed(&name, &src);
            changed = true;
        }
    }
    if let Some((i, n)) = rename {
        match rename_macro(c, i, &n) {
            Ok(()) => changed = true,
            Err(e) => {
                ui.colored_label(lensbench_gui_kit::theme::error(ui.visuals()), e);
            }
        }
    }
    if let Some(i) = drop {
        changed |= remove_macro(c, i);
    }
    ui.add_space(4.0);
    if ui.button(tr("+ Add macro")).clicked() {
        add_macro(c);
        changed = true;
    }
    changed
}

/// 名前の欄（Enter・欄の外のクリックで決める）。決めた名前（変わったときだけ）
fn name_field(ui: &mut Ui, i: usize, name: &str) -> Option<String> {
    let id = ui.make_persistent_id(("macro_name", i));
    let mut buf = ui
        .data(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| name.to_string());
    let r = ui.add(
        egui::TextEdit::singleline(&mut buf)
            .desired_width(160.0)
            .hint_text(tr("Macro name")),
    );
    let r = r.on_hover_text(tr("Macro name"));
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, buf));
        return None;
    }
    ui.data_mut(|d| d.remove::<String>(id));
    let n = buf.trim();
    (r.lost_focus() && n != name).then(|| n.to_string())
}

/// マクロ i を指すソルブの数（名前か番号で指すもの。組合せの要素の面の操作）
fn uses(c: &impl SysHead, i: usize, name: &str) -> usize {
    let mut n = 0;
    c.each_op(&mut |o| n += usize::from(macro_ref_of(o).is_some_and(|r| refers(&r, i, name))));
    n
}

/// 操作の指すマクロ（マクロのソルブでなければ None）。番号を param で書いた macro_curv・macro_thick も
fn macro_ref_of(o: &SurfaceOp) -> Option<Ref> {
    match o {
        SurfaceOp::AddMacroSolve(m) => Some(m.macro_ref.clone()),
        SurfaceOp::AddSolve(s) if is_macro_kind(s.kind.as_deref()) => match &s.macro_ref {
            Some(r) => Some(r.clone()),
            None => Some(Ref::Index(s.param.map_or(0.0, |x| x.0) as usize)),
        },
        _ => None,
    }
}

fn is_macro_kind(k: Option<&str>) -> bool {
    matches!(k, Some("macro_curv" | "macro_thick"))
}

fn refers(r: &Ref, i: usize, name: &str) -> bool {
    match r {
        Ref::Index(k) => *k == i,
        Ref::Name(n) => n.trim().eq_ignore_ascii_case(name),
    }
}

/// マクロ i の名前を n に（空・「"」入り・ほかのマクロと同じ名前は断る）。ソルブの指す名前も変える
fn rename_macro<C: SysParts + SysHead>(c: &mut C, i: usize, n: &str) -> Result<(), String> {
    if n.is_empty() || n.contains('"') {
        return Err(tr("A macro name must not be empty or contain \"").into());
    }
    let taken = c
        .sys()
        .macros
        .iter()
        .enumerate()
        .any(|(k, m)| k != i && m.name.eq_ignore_ascii_case(n));
    if taken {
        return Err(trf("The macro name {} is used", &[&n]));
    }
    let old = c.sys().macros[i].name.clone();
    c.each_op_mut(&mut |o| {
        let r = match o {
            SurfaceOp::AddMacroSolve(m) => &mut m.macro_ref,
            SurfaceOp::AddSolve(s) => match &mut s.macro_ref {
                Some(r) => r,
                None => return,
            },
            _ => return,
        };
        if matches!(r, Ref::Name(x) if x.trim().eq_ignore_ascii_case(&old)) {
            *r = Ref::Name(n.to_string());
        }
    });
    c.sys_mut().macros[i].name = n.to_string();
    Ok(())
}

/// マクロ i を消す（指すソルブがあれば消さない）。後ろのマクロを番号で指すソルブは番号を詰める
fn remove_macro<C: SysParts + SysHead>(c: &mut C, i: usize) -> bool {
    let name = c.sys().macros[i].name.clone();
    if uses(c, i, &name) > 0 {
        return false;
    }
    c.each_op_mut(&mut |o| match o {
        SurfaceOp::AddMacroSolve(m) => shift(&mut m.macro_ref, i),
        SurfaceOp::AddSolve(s) if is_macro_kind(s.kind.as_deref()) => match &mut s.macro_ref {
            Some(r) => shift(r, i),
            None => {
                if let Some(p) = &mut s.param {
                    if p.0 as usize > i {
                        p.0 -= 1.0;
                    }
                }
            }
        },
        _ => {}
    });
    c.sys_mut().macros.remove(i);
    true
}

fn shift(r: &mut Ref, i: usize) {
    if let Ref::Index(k) = r {
        if *k > i {
            *k -= 1;
        }
    }
}

/// 新しいマクロ（名前は MACRO1 … のうち空いているもの、文は 0 を返すだけ）
fn add_macro(c: &mut impl SysParts) {
    let free = |n: &str| {
        !c.sys()
            .macros
            .iter()
            .any(|m| m.name.eq_ignore_ascii_case(n))
    };
    let name = (1..)
        .map(|k| format!("MACRO{k}"))
        .find(|n| free(n))
        .unwrap_or_default();
    c.sys_mut().macros.push(Macro::unparsed(
        &name,
        "! the value of the solve\nSOLVERETURN 0\n",
    ));
}

/// 文の誤り（解釈できない行の最初のもの。走らせるとそこで止まる）
fn problem(src: &str) -> Option<String> {
    match lensbench_core::zpl::Program::parse(src) {
        Ok(p) => p.first_problem(),
        Err(e) => Some(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lensbench_docedit::elem::prelude::*;
    use lensbench_docedit::sys_doc::SysDoc;
    use lensbench_project::edit_spec::{BlockRef, MacroSolveOp, SolveOp};

    #[test]
    fn shows_the_line_that_does_not_parse() {
        assert!(super::problem("x = 1\nSOLVERETURN (x +").is_some());
        assert_eq!(super::problem("x = 1\nSOLVERETURN x"), None);
        assert_eq!(
            super::problem("! the value of the solve\nSOLVERETURN 0\n"),
            None
        );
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
        let doc = crate::combo::test_doc(
            serde_json::json!({"type": "epd", "value": 5.0}),
            vec![p.block("L1"), serde_json::json!({"type": "air", "t": 5.0})],
        );
        let mut c = SysDoc::new(&doc, None, &Default::default());
        add_macro(&mut c);
        add_macro(&mut c);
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
        assert_eq!(uses(&c, 1, "MACRO2"), 2);
        assert_eq!(uses(&c, 0, "MACRO1"), 0);
        assert!(rename_macro(&mut c, 1, "macro1").is_err());
        assert!(rename_macro(&mut c, 1, "").is_err());
        rename_macro(&mut c, 1, "FOCUS").unwrap();
        assert_eq!(c.sys().macros[1].name, "FOCUS");
        assert!(matches!(&ops(&c)[0], SurfaceOp::AddSolve(s)
            if s.macro_ref == Some(Ref::Name("FOCUS".into()))));
        assert_eq!(uses(&c, 1, "FOCUS"), 2);
    }

    /// 使っているマクロは消さない。前のマクロを消すと番号で指すソルブは詰める
    #[test]
    fn remove_keeps_used_macros_and_shifts_numbers() {
        let mut c = combo();
        assert!(!remove_macro(&mut c, 1));
        assert!(remove_macro(&mut c, 0));
        assert_eq!(c.sys().macros.len(), 1);
        assert!(matches!(&ops(&c)[1], SurfaceOp::AddMacroSolve(m)
            if m.macro_ref == Ref::Index(0)));
        assert_eq!(uses(&c, 0, "MACRO2"), 2);
    }
}
