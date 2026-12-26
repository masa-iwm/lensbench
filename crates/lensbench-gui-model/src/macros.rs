//! ZPL マクロ（プロジェクトの `macros`。.zmx を分けたときのソルブのマクロ）の欄の決まり: マクロを足す・消す・名前を
//! 変える・文を替える。ソルブ（要素の面の操作）は名前か番号でマクロを指すので、名前を変えると指す名前も変え、消すときは
//! 後ろの番号を詰める。ソルブが指しているマクロは消さない

use lensbench_core::zpl_solve::Macro;
use lensbench_docedit::sys_parts::{SysHead, SysParts};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::edit_spec::{Ref, SurfaceOp};

/// 節の説明
pub fn about() -> &'static str {
    tr("The macros called by the macro solves (set a macro solve from the cell menu of the Lens Data table). Renaming also renames it in the solves")
}

/// 消せない理由（指すソルブが `n` 個。0 なら消せる）
pub fn in_use(n: usize) -> Option<String> {
    (n > 0).then(|| trf("{} solves use this macro (remove them first)", &[&n]))
}

/// マクロ i を指すソルブの数（名前か番号で指すもの。組合せの要素の面の操作）
pub fn uses(c: &(impl SysParts + SysHead), i: usize) -> usize {
    let name = &c.sys().macros[i].name;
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
pub fn rename<C: SysParts + SysHead>(c: &mut C, i: usize, n: &str) -> Result<(), String> {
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
pub fn remove<C: SysParts + SysHead>(c: &mut C, i: usize) -> bool {
    if uses(c, i) > 0 {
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
pub fn add(c: &mut impl SysParts) {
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

/// マクロ i の文を替える（前に解釈した物は捨て、次に使うときに解釈し直す）
pub fn set_source(c: &mut impl SysParts, i: usize, src: &str) {
    let m = &mut c.sys_mut().macros[i];
    *m = Macro::unparsed(&m.name, src);
}

/// 文の誤り（解釈できない行の最初のもの。走らせるとそこで止まる）
pub fn problem(src: &str) -> Option<String> {
    let e = match lensbench_core::zpl::Program::parse(src) {
        Ok(p) => p.first_problem()?,
        Err(e) => e.to_string(),
    };
    Some(lensbench_core::i18n::tr(&e))
}
