//! プリズムの欄（種類・寸法・ガラス・使い方・置き方・反射の順・膜）

use lensbench_project::prism::{PrismKind, PrismSpec, RightUse};

use super::*;
use crate::fields::SOME;

const KINDS: [PrismKind; 5] = [
    PrismKind::RightAngle,
    PrismKind::Roof,
    PrismKind::CornerCube,
    PrismKind::KnifeEdge,
    PrismKind::HypotenuseMirror,
];

const USES: [RightUse; 2] = [RightUse::Fold, RightUse::Retro];

/// プリズムの種類の表示名
pub fn kind_label(k: PrismKind) -> &'static str {
    match k {
        PrismKind::RightAngle => tr("Right-angle prism"),
        PrismKind::Roof => tr("Roof (hollow)"),
        PrismKind::CornerCube => tr("Corner cube"),
        PrismKind::KnifeEdge => tr("Knife-edge mirror"),
        PrismKind::HypotenuseMirror => tr("Hypotenuse mirror"),
    }
}

/// 直角プリズムの使い方の表示名
pub fn use_label(m: RightUse) -> &'static str {
    match m {
        RightUse::Fold => tr("Fold 90°"),
        RightUse::Retro => tr("Retro (enter the hypotenuse)"),
    }
}

/// 反射の順を選べる形か
fn orders(s: &PrismSpec) -> bool {
    !matches!(s.kind, PrismKind::KnifeEdge | PrismKind::HypotenuseMirror)
        && !(s.kind == PrismKind::RightAngle && s.use_mode() == RightUse::Fold)
}

/// 種類を変えたときに、その種類で書けない項目を消し、要る項目に初めの値を入れる
fn fit_kind(s: &mut PrismSpec) {
    match s.kind {
        PrismKind::RightAngle => {
            s.depth = 0.0;
            if s.glass.trim().is_empty() {
                s.glass = "N-BK7".into();
            }
        }
        PrismKind::Roof | PrismKind::KnifeEdge | PrismKind::HypotenuseMirror => {
            s.depth = 0.0;
            s.glass.clear();
            s.mode = None;
        }
        PrismKind::CornerCube => {
            s.length = 0.0;
            s.mode = None;
        }
    }
    if !orders(s) {
        s.order.clear();
        s.clip = false;
    }
}

fn put(e: &mut ElemDoc, f: impl FnOnce(&mut PrismSpec)) {
    if let Some(mut s) = e.pick.prism() {
        f(&mut s);
        e.pick.set_prism(&s);
    }
}

/// 値を読む（プリズムでなければ既定）
fn of<T: Default>(e: &ElemDoc, f: impl FnOnce(PrismSpec) -> T) -> T {
    e.pick.prism().map(f).unwrap_or_default()
}

/// プリズムの欄。カタログのプリズムは形の欄を変えられない（[`Row::fixed`]）が、使い方・置き方は書ける
pub(super) fn rows(p: &Block) -> Vec<Row<ElemDoc>> {
    let Some(s) = p.prism() else {
        return Vec::new();
    };
    let own = p.prism_source().is_none();
    let mut v = Vec::new();
    if !own {
        v.push(splitter::detach(
            tr("The shape comes from the catalog item"),
            tr("Copy the catalog item's kind, size and glass into this element so they can be edited (the system does not change)"),
            |e| e.pick.detach_prism(),
        ));
    }
    v.extend(shape(&s).into_iter().map(|r| r.fixed(!own)));
    if s.kind == PrismKind::RightAngle {
        v.push(Row::pick(
            tr("Prism use"),
            || USES.map(use_label).to_vec(),
            |e: &ElemDoc, _| {
                let now = e.pick.prism()?.use_mode();
                USES.iter().position(|m| *m == now)
            },
            |e, _, k| {
                put(e, |s| {
                    s.mode = Some(USES[k]);
                    fit_kind(s);
                })
            },
        ));
    }
    v.extend(turn());
    if orders(&s) {
        v.push(
            Row::word(
                (tr("Face order"), tr("Auto")),
                List::Free,
                |e: &ElemDoc, _| of(e, |s| s.order),
                |e, _, t| put(e, |s| s.order = t),
            )
            .hint(tr("Reflecting faces in the order they are hit (e.g. bca). Empty follows the optical axis")),
        );
        v.push(
            Row::check(
                tr("Clip to the faces"),
                |e: &ElemDoc, _| of(e, |s| s.clip),
                |e, _, on| put(e, |s| s.clip = on),
            )
            .hint(tr("Cut the reflecting faces to their real shape so only light through this order's section remains")),
        );
    }
    if own {
        v.extend(coats(&s));
    }
    v
}

/// 形（種類・寸法・ガラス）
fn shape(s: &PrismSpec) -> Vec<Row<ElemDoc>> {
    let cube = s.kind == PrismKind::CornerCube;
    let mut v = vec![
        Row::pick(
            tr("Prism kind"),
            || KINDS.map(kind_label).to_vec(),
            |e: &ElemDoc, _| {
                let now = e.pick.prism()?.kind;
                KINDS.iter().position(|k| *k == now)
            },
            |e, _, k| {
                put(e, |s| {
                    s.kind = KINDS[k];
                    fit_kind(s);
                })
            },
        ),
        Row::num(
            (tr("Size"), "mm", SOME),
            |e: &ElemDoc, _| of(e, |s| s.size),
            |e, _, x| put(e, |s| s.size = x),
        )
        .hint(if cube {
            tr("Diameter of the entrance circle")
        } else {
            tr("Width of a leg face (from the ridge to the edge)")
        }),
    ];
    v.push(if cube {
        Row::num(
            (tr("Depth"), "mm", 0.0),
            |e: &ElemDoc, _| of(e, |s| s.depth),
            |e, _, x| put(e, |s| s.depth = x),
        )
        .hint(tr(
            "From the entrance face to the apex. 0 is size/√2 (the shallowest)",
        ))
    } else {
        Row::num(
            (tr("Ridge length"), "mm", 0.0),
            |e: &ElemDoc, _| of(e, |s| s.length),
            |e, _, x| put(e, |s| s.length = x),
        )
        .hint(tr("0 is the same as the size"))
    });
    if cube || s.kind == PrismKind::RightAngle {
        let (empty, hint) = if cube {
            (
                tr("Hollow"),
                tr("Empty is a hollow corner cube (three mirrors)"),
            )
        } else {
            ("", "")
        };
        v.push(
            Row::word(
                (tr("Glass"), empty),
                List::Glass,
                |e: &ElemDoc, _| of(e, |s| s.glass),
                |e, _, t| put(e, |s| s.glass = t),
            )
            .hint(hint),
        );
    }
    v
}

/// 形の置き方（光軸が従う）。取り付けのずれ（偏心・チルト、光軸は従わない）は「置き方」の節
fn turn() -> Vec<Row<ElemDoc>> {
    let hint = tr("Turns and shifts the prism shape about the point where the axis enters it; the optical axis of the following elements follows the light through the turned shape. Decenter and tilt under Placement are mounting errors that the axis does not follow");
    let rotate = |i: usize, name| {
        Row::num(
            (name, "°", ANY),
            |e: &ElemDoc, i| of(e, |s| s.rotate[i]),
            |e, i, x| put(e, |s| s.rotate[i] = x),
        )
        .step(Step::Offset)
        .at(i)
    };
    let offset = |i: usize, name| {
        Row::num(
            (name, "mm", ANY),
            |e: &ElemDoc, i| of(e, |s| s.offset[i]),
            |e, i, x| put(e, |s| s.offset[i] = x),
        )
        .step(Step::Offset)
        .at(i)
    };
    let roll = Row::num(
        (tr("Roll"), "°", ANY),
        |e: &ElemDoc, _| of(e, |s| s.roll),
        |e, _, x| put(e, |s| s.roll = x),
    )
    .step(Step::Offset);
    let all = [
        roll,
        rotate(0, tr("Rotate x")),
        rotate(1, tr("Rotate y")),
        offset(0, tr("Offset x")),
        offset(1, tr("Offset y")),
    ];
    all.map(|r| r.hint(hint)).to_vec()
}

fn coats(s: &PrismSpec) -> Vec<Row<ElemDoc>> {
    let mut v = vec![Row::word(
        (tr("Reflecting faces' coating"), tr("Default")),
        List::Coat,
        |e: &ElemDoc, _| of(e, |s| s.coat),
        |e, _, t| put(e, |s| s.coat = t),
    )
    .hint(tr(
        "Empty is total internal reflection for a solid prism and an ideal mirror for a hollow one",
    ))];
    if s.kind == PrismKind::RightAngle || !s.glass.trim().is_empty() {
        v.push(Row::word(
            (tr("Other faces' coating"), tr("no coating")),
            List::Coat,
            |e: &ElemDoc, _| of(e, |s| s.ar),
            |e, _, t| put(e, |s| s.ar = t),
        ));
    }
    v
}
