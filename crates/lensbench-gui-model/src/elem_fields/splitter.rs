//! ビームスプリッターの欄（形・寸法・分け方・経路の向き・分ける面の傾き・くさび・ほかの面の膜）

use lensbench_docedit::elem::{Bs, BsForm, BsSplit};

use super::*;
use crate::fields::SOME;

const FORMS: [BsForm; 4] = [BsForm::Cube, BsForm::Plate, BsForm::Ideal, BsForm::Hex];
const SPLITS: [BsSplit; 3] = [BsSplit::Ratio, BsSplit::Coat, BsSplit::Pbs];

fn put(e: &mut ElemDoc, f: impl FnOnce(&mut Bs)) {
    let mut b = e.pick.bs();
    f(&mut b);
    e.pick.set_bs(&b);
}

/// 形を変え、寸法と分ける面の傾きを新しい形の初めの値に
fn reform(b: &mut Bs, f: BsForm) {
    let was = std::mem::replace(&mut b.form, f);
    if was == f {
        return;
    }
    if f != BsForm::Ideal {
        b.size = if f == BsForm::Plate { 1.0 } else { 12.7 };
    }
    // 六角柱の分ける面の傾きは 45° より大きい（初めは反射の振れ 67.5° の 56.25°）
    if f == BsForm::Hex {
        b.bs_angle = [56.25, 0.0];
    } else if was == BsForm::Hex {
        b.bs_angle = [45.0, 0.0];
    }
}

/// 膜を付けられる面の名前（番号は [`BsForm::faces`] の順）
fn face(b: &Bs, i: usize) -> &'static str {
    b.form.faces().get(i).copied().unwrap_or_default()
}

/// BS の欄。カタログの BS は形から分け方までと面の膜を変えられない（[`Row::fixed`]）
pub(super) fn rows(p: &Block) -> Vec<Row<ElemDoc>> {
    let b = p.bs();
    let own = p.splitter_source().is_none();
    let mut v = Vec::new();
    if !own {
        v.push(detach(
            tr("The contents come from the catalog item"),
            tr("Copy the catalog item's form, size, glass, split and coatings into this element so they can be edited (the system does not change)"),
            |e| e.pick.detach_splitter(),
        ));
    }
    v.extend(split(&b).into_iter().map(|r| r.fixed(!own)));
    v.push(
        Row::check(
            tr("Follow reflected arm"),
            |e: &ElemDoc, _| e.pick.bs().arm_r,
            |e, _, on| put(e, |b| b.arm_r = on),
        )
        .hint(tr(
            "Port to take when the path has no letter for this BS (default: transmitted)",
        )),
    );
    v.extend(faces(&b).into_iter().map(|r| r.fixed(!own)));
    v
}

/// 反射の向き（置き方の節に出す）
pub(super) fn flip() -> Row<ElemDoc> {
    Row::check(
        tr("Flip reflection"),
        |e: &ElemDoc, _| e.pick.bs().bs_flip,
        |e, _, on| put(e, |b| b.bs_flip = on),
    )
    .hint(tr(
        "Swap the split face so the reflection goes to the other side (F key)",
    ))
}

/// カタログの品の中身を自作の値に写す行
pub(super) fn detach(
    about: &'static str,
    hint: &'static str,
    run: fn(&mut ElemDoc) -> Result<(), String>,
) -> Row<ElemDoc> {
    let button = Kind::Button {
        label: tr("Detach from catalog"),
        about: true,
        run,
    };
    Row::new(about, button).hint(hint)
}

/// 形・寸法・分け方
fn split(b: &Bs) -> Vec<Row<ElemDoc>> {
    let size = |name, min| {
        Row::num(
            (name, "mm", min),
            |e: &ElemDoc, _| e.pick.bs().size,
            |e, _, x| put(e, |b| b.size = x),
        )
    };
    let mut v = vec![Row::pick(
        tr("Beam splitter form"),
        || FORMS.map(|f| f.label()).to_vec(),
        |e: &ElemDoc, _| FORMS.iter().position(|f| *f == e.pick.bs().form),
        |e, _, k| put(e, |b| reform(b, FORMS[k])),
    )];
    match b.form {
        BsForm::Cube | BsForm::Hex => v.push(size(tr("Size"), SOME)),
        BsForm::Plate => v.push(size(tr("Thickness"), 0.0).step(Step::Gap)),
        BsForm::Ideal => {}
    }
    if b.form != BsForm::Ideal {
        v.push(Row::word(
            (tr("Glass"), ""),
            List::Glass,
            |e: &ElemDoc, _| e.pick.bs().glass,
            |e, _, t| put(e, |b| b.glass = t),
        ));
    }
    if !matches!(b.form, BsForm::Cube | BsForm::Hex) {
        v.push(Row::num(
            (tr("Semi-diameter"), "mm", SOME),
            |e: &ElemDoc, _| e.pick.bs().semi,
            |e, _, x| put(e, |b| b.semi = x),
        ));
    }
    v.push(Row::pick(
        tr("Split"),
        || SPLITS.map(|m| m.label()).to_vec(),
        |e: &ElemDoc, _| {
            let now = e.pick.bs().split_mode();
            SPLITS.iter().position(|m| *m == now)
        },
        |e, _, k| put(e, |b| b.split = Some(SPLITS[k])),
    ));
    let ratio = |r: Row<ElemDoc>| {
        r.with(|n| {
            n.max = 1.0;
            n.decimals = None;
        })
    };
    match b.split_mode() {
        BsSplit::Ratio => v.push(ratio(Row::num(
            (tr("Transmittance"), "", 0.0),
            |e: &ElemDoc, _| e.pick.bs().ratio,
            |e, _, x| put(e, |b| b.ratio = x),
        ))),
        BsSplit::Coat => v.push(kinds::coat(
            |e, _| e.pick.bs().coat,
            |e, _, t| put(e, |b| b.coat = t),
        )),
        BsSplit::Pbs => v.extend(["Tp", "Ts"].into_iter().enumerate().map(|(i, name)| {
            ratio(Row::num(
                (name, "", 0.0),
                |e: &ElemDoc, i| e.pick.bs().pbs[i],
                |e, i, x| put(e, |b| b.pbs[i] = x),
            ))
            .at(i)
        })),
    }
    v
}

/// 分ける面の傾き・くさび・ほかの面の膜
fn faces(b: &Bs) -> Vec<Row<ElemDoc>> {
    let tilt = |i: usize, name| {
        Row::num(
            (name, "°", ANY),
            |e: &ElemDoc, i| e.pick.bs().bs_angle[i],
            |e, i, x| put(e, |b| b.bs_angle[i] = x),
        )
        .step(Step::Offset)
        .at(i)
    };
    let solid = matches!(b.form, BsForm::Cube | BsForm::Hex);
    let mut v = Vec::new();
    if b.form != BsForm::Cube {
        v.push(tilt(0, tr("Splitting face tilt x")));
    }
    // 六角柱の分ける面は 1 軸のチルト（x）だけ
    if !solid {
        v.push(tilt(1, tr("Splitting face tilt y")));
    }
    if b.form == BsForm::Plate {
        let names = [tr("Wedge x"), tr("Wedge y")];
        v.extend(names.into_iter().enumerate().map(|(i, name)| {
            Row::num(
                (name, "°", ANY),
                |e: &ElemDoc, i| e.pick.bs().wedge[i],
                |e, i, x| put(e, |b| b.wedge[i] = x),
            )
            .at(i)
        }));
        v.push(Row::check(
            tr("Split at the back face"),
            |e: &ElemDoc, _| e.pick.bs().split_back,
            |e, _, on| put(e, |b| b.split_back = on),
        ));
    }
    if b.form == BsForm::Ideal {
        return v;
    }
    v.push(
        Row::word(
            (tr("Other faces' coating"), tr("no coating")),
            List::Coat,
            |e: &ElemDoc, _| e.pick.bs().ar,
            |e, _, t| put(e, |b| b.ar = t),
        )
        .hint(tr("Default coating of faces other than the splitting face (faces without their own coating)")),
    );
    let about = if solid {
        tr("Coating of cube face a (port A), b (B), c (C), d (D). Empty uses the other faces' coating")
    } else {
        tr("Coating of the plate's front/back (not applied to the splitting face). Empty uses the other faces' coating")
    };
    v.extend(b.form.faces().iter().enumerate().map(|(i, f)| {
        let name = match *f {
            "front" => tr("Table"),
            "back" => tr("Back"),
            x => x,
        };
        Row::word(
            (trf("Surface {}", &[&name]), tr("Default")),
            List::Coat,
            |e: &ElemDoc, i| {
                let b = e.pick.bs();
                b.faces.get(face(&b, i)).cloned().unwrap_or_default()
            },
            |e, i, t| {
                put(e, |b| {
                    let f = face(b, i);
                    if t.trim().is_empty() {
                        b.faces.remove(f);
                    } else {
                        b.faces.insert(f.to_string(), t);
                    }
                })
            },
        )
        .at(i)
        .hint(about)
    }));
    v
}
