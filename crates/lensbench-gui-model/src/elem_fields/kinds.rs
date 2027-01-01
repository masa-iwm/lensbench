//! 要素の種類ごとの欄（寸法・ガラス・膜など）

use lensbench_docedit::elem::{ApData, ApShape, CustomLens, MirrorData, SurfRow};

use super::*;
use crate::fields::{Many, SOME};

/// 要素の種類ごとの欄。面の並び（[`surf_rows`]）・そのまま持つブロック（[`read_raw`]）・合流は、ここには出さない
pub fn kind_rows(e: &ElemDoc) -> Vec<Row<ElemDoc>> {
    let p = &e.pick;
    let mut v = match e.kind() {
        ElemKind::Lens if !p.lens_simple() => vec![Row::note(trf(
            "{} surfaces (edit them in the Lens Data table)",
            &[&p.lens_rows().len()],
        ))],
        ElemKind::Lens => lens(),
        ElemKind::Plate => thick(),
        ElemKind::ZmxRange => vec![range()],
        ElemKind::Zmx => vec![
            Row::int(
                (tr("Element no."), 1.0, 999.0),
                |e: &ElemDoc, _| e.pick.zmx_lens_no() as f64,
                |e, _, x| e.pick.set_zmx_lens_no(x.round() as usize),
            )
            .hint(tr("Which lens of the .zmx to take, from 1")),
            Row::int(
                (tr("Config"), 1.0, 999.0),
                |e: &ElemDoc, _| e.pick.zmx_config() as f64,
                |e, _, x| e.pick.set_zmx_config(x.round() as usize),
            )
            .hint(tr("Which configuration of the .zmx to take the lens from")),
        ],
        ElemKind::Mirror => mirror(p),
        ElemKind::Stop => vec![semi().hint(tr(
            "Used when the aperture of the system is \"Float by stop size\". With the other aperture types the size of the beam comes from the aperture value, and this radius does not cut the light",
        ))],
        ElemKind::Aperture => aperture(p.ap().shape),
        ElemKind::Splitter => splitter::rows(p),
        ElemKind::Prism => prism::rows(p),
        ElemKind::Catalog => vec![Row::note(tr(
            "The surfaces come from the catalog item (see them in Lens Data)",
        ))],
        ElemKind::Surfaces | ElemKind::Raw => Vec::new(),
    };
    v.extend(stop(e));
    v
}

/// 絞りにする欄
fn stop(e: &ElemDoc) -> Option<Row<ElemDoc>> {
    let (name, hint) = if e.kind() == ElemKind::ZmxRange {
        if !e.pick.range_has_stop() {
            return Some(Row::note(tr("The range has no .zmx stop surface")));
        }
        (tr("Use the .zmx stop"), tr("Make the stop of the imported surfaces the system stop. When off, the stop is the automatic stop or a stop element (one stop per system)"))
    } else if e.pick.can_stop_front() {
        (
            tr("Front is stop"),
            tr("Make the front surface of the lens the stop (only one stop per system)"),
        )
    } else {
        return None;
    };
    let row = Row::check(
        name,
        |e: &ElemDoc, _| e.pick.stop_front(),
        |e, _, on| e.pick.set_stop_front(on),
    );
    Some(row.hint(hint))
}

/// 自作の玉・平板の値を 1 つ書く
fn custom(e: &mut ElemDoc, f: impl FnOnce(&mut CustomLens)) {
    let mut c = e.pick.custom();
    f(&mut c);
    e.pick.set_custom(&c);
}

fn lens() -> Vec<Row<ElemDoc>> {
    let mut v = vec![
        Row::num(
            ("R1", "mm", ANY),
            |e: &ElemDoc, _| e.pick.custom().r1,
            |e, _, x| custom(e, |c| c.r1 = x),
        ),
        Row::num(
            ("R2", "mm", ANY),
            |e: &ElemDoc, _| e.pick.custom().r2,
            |e, _, x| custom(e, |c| c.r2 = x),
        ),
    ];
    v.extend(thick());
    let add = Kind::Button {
        label: tr("+ Surface"),
        about: false,
        run: add_surface,
    };
    v.push(Row::new("", add).hint(tr(
        "Add surfaces for a cemented doublet, triplet, etc. (edit them in the Lens Data table)",
    )));
    v
}

/// 自作の玉・平板の厚さ・ガラス・半径
fn thick() -> Vec<Row<ElemDoc>> {
    // 0 は径を書かない（開口なし。.zmx には自動の半直径で書く）ので、0 まで下げられる
    let semi = Row::num(
        (tr("Semi-diameter"), "mm", 0.0),
        |e: &ElemDoc, _| e.pick.custom().semi,
        |e, _, x| custom(e, |c| (c.semi, c.semi_auto) = (x, false)),
    )
    .hint(tr(
        "0 leaves the semi-diameter unwritten (no aperture on the surfaces)",
    ));
    let auto = Row::check(
        tr("Auto semi-diameter"),
        |e: &ElemDoc, _| e.pick.custom().semi_auto,
        |e, _, on| custom(e, |c| c.semi_auto = on),
    )
    .hint(tr(
        "Compute the semi-diameter from rays of all fields and wavelengths",
    ));
    vec![
        Row::num(
            (tr("Thickness"), "mm", 0.0),
            |e: &ElemDoc, _| e.pick.custom().t,
            |e, _, x| custom(e, |c| c.t = x),
        )
        .step(Step::Gap),
        Row::word(
            (tr("Glass"), ""),
            List::Glass,
            |e: &ElemDoc, _| e.pick.custom().glass,
            |e, _, t| custom(e, |c| c.glass = t),
        ),
        Row::new(
            tr("Semi-diameter"),
            Kind::Many(Many::Auto, vec![semi, auto]),
        ),
    ]
}

/// 自作の玉に面を足す（接合など）
fn add_surface(e: &mut ElemDoc) -> Result<(), String> {
    let c = e.pick.custom();
    let mut rows = e.pick.lens_rows();
    if let Some(r) = rows.get_mut(1) {
        (r.t, r.glass) = (2.0, "N-SF5".into());
    }
    rows.push(SurfRow {
        radius: -2.0 * c.r2,
        semi: c.semi,
        ..Default::default()
    });
    e.pick.set_lens_rows(&rows);
    Ok(())
}

/// .zmx から取り込む面の範囲
fn range() -> Row<ElemDoc> {
    let one = |i: usize, name, hint| {
        Row::int(
            (name, 0.0, 9999.0),
            |e: &ElemDoc, i| e.pick.range()[i] as f64,
            |e, i, x| {
                let mut r = e.pick.range();
                r[i] = x.round() as usize;
                e.pick.set_range(r);
            },
        )
        .hint(hint)
        .at(i)
    };
    let ends = vec![
        one(
            0,
            tr("First surface"),
            tr("First surface to import (0 is surface 1)"),
        ),
        one(
            1,
            tr("Last surface"),
            tr("Last surface to import (0 is the one before the image)"),
        ),
    ];
    Row::new(tr("Surfaces"), Kind::Many(Many::Range, ends))
}

/// 絞り・鏡の半径
fn semi() -> Row<ElemDoc> {
    Row::num(
        (tr("Semi-diameter"), "mm", SOME),
        |e: &ElemDoc, _| e.pick.semi(),
        |e, _, x| e.pick.set_semi(x),
    )
}

/// 鏡の半直径: 書いていなければ、光線（カタログの鏡は品）から決まることだけを見せる（0 mm の欄にしない）
fn mirror_semi(p: &Block) -> Vec<Row<ElemDoc>> {
    let auto = match p.mirror_source() {
        Some(_) => Row::check(
            tr("Semi-diameter of the catalog item"),
            |e: &ElemDoc, _| e.pick.semi() == 0.0,
            set_mirror_auto,
        ),
        None => Row::check(
            tr("Auto semi-diameter"),
            |e: &ElemDoc, _| e.pick.semi() == 0.0,
            set_mirror_auto,
        )
        .hint(tr(
            "Compute the semi-diameter from rays of all fields and wavelengths",
        )),
    };
    let own = (p.semi() != 0.0).then(semi);
    own.into_iter().chain([auto]).collect()
}

/// 鏡の半直径を自動に・自分の値（図に描いていた径）にする
fn set_mirror_auto(e: &mut ElemDoc, _: usize, on: bool) {
    let r = if on { 0.0 } else { e.pick.drawn_semi() };
    e.pick.set_semi(r);
}

/// 鏡: 半径・コーニック・軸外の距離・半直径・膜・往路を戻る
fn mirror(p: &Block) -> Vec<Row<ElemDoc>> {
    fn put(e: &mut ElemDoc, f: impl FnOnce(&mut MirrorData)) {
        let mut m = e.pick.mirror();
        f(&mut m);
        e.pick.set_mirror(m);
    }
    let shaped = p.mirror_shaped().is_some();
    let mut v = Vec::new();
    if shaped {
        v.push(Row::new(
            tr("Shape, semi-diameter and coating as a system file row"),
            Kind::Text,
        ));
    } else if p.mirror_source().is_none() {
        v.push(Row::num(
            ("R", "mm", ANY),
            |e: &ElemDoc, _| e.pick.mirror().radius,
            |e, _, x| put(e, |m| m.radius = x),
        ));
        v.push(Row::num(
            (tr("Conic"), "", ANY),
            |e: &ElemDoc, _| e.pick.mirror().conic,
            |e, _, x| put(e, |m| m.conic = x),
        ));
    }
    let m = p.mirror();
    // 軸外の鏡（軸外放物面鏡など）: 親の面の頂点から切り出しの中心まで。光軸の向きは面から決まる。往路を戻る鏡とは一緒に
    // 書けないので、往路を戻る鏡には出さない（軸外の値が残っていれば消せるように出す）
    if !m.back || m.off_axis != [0.0; 2] {
        let hint = tr("Off-axis mirror (such as an off-axis parabola): from the vertex of the parent surface to the center of the cut-out. The light leaves along the ray reflected at that center; the tilts are then mounting errors about it");
        let names = [tr("Off-axis x"), tr("Off-axis y")];
        v.extend(names.into_iter().enumerate().map(|(i, name)| {
            Row::num(
                (name, "mm", ANY),
                |e: &ElemDoc, i| e.pick.mirror().off_axis[i],
                |e, i, x| put(e, |m| m.off_axis[i] = x),
            )
            .at(i)
            .hint(hint)
        }));
    }
    if !shaped {
        v.extend(mirror_semi(p));
        v.push(coat(
            |e, _| e.pick.mirror_coat().to_string(),
            |e, _, t| e.pick.set_mirror_coat(&t),
        ));
    }
    let back = Row::check(
        tr("Return along the path"),
        |e: &ElemDoc, _| e.pick.mirror().back,
        |e, _, on| put(e, |m| m.back = on),
    );
    v.push(back.hint(tr("Light reflected by the mirror returns along its path (double pass, end of an interferometer arm). Inside a BS branch, the returning light splits again at the BS")));
    v
}

/// 膜の欄（鏡・BS の分ける面）。膜のファイル・モデルの名前も書ける
pub(super) fn coat(
    get: fn(&ElemDoc, usize) -> String,
    set: fn(&mut ElemDoc, usize, String),
) -> Row<ElemDoc> {
    Row::word((tr("Coating"), tr("no coating")), List::Coat, get, set).hint(tr("Name of a coating in a coating file (COATING.DAT, etc.), a coating model, a registered coating catalog, or one defined in the Definitions tab. Empty keeps an ideal mirror or the split ratio"))
}

const SHAPES: [ApShape; 5] = [
    ApShape::Circle,
    ApShape::Rect,
    ApShape::Ellipse,
    ApShape::Obscuration,
    ApShape::Spider,
];

/// 開口・遮蔽: 形・寸法・偏心
fn aperture(shape: ApShape) -> Vec<Row<ElemDoc>> {
    // 形と寸法・外の半径・偏心の 1 つを書く
    fn put(e: &mut ElemDoc, f: impl FnOnce(&mut ApData, &mut f64, &mut [f64; 2])) {
        let p = &mut e.pick;
        let (mut ap, mut semi, mut dec) = (p.ap(), p.ap_semi(), p.ap_dec());
        f(&mut ap, &mut semi, &mut dec);
        p.set_ap(ap, semi, dec);
    }
    let outer = |name| {
        Row::num(
            (name, "mm", SOME),
            |e: &ElemDoc, _| e.pick.ap_semi(),
            |e, _, x| put(e, |_, semi, _| *semi = x),
        )
    };
    let mut v = vec![Row::pick(
        tr("Aperture shape"),
        SHAPES.map(|s| s.label()).to_vec(),
        |e: &ElemDoc, _| SHAPES.iter().position(|s| *s == e.pick.ap().shape),
        |e, _, k| {
            // 円・遮蔽・スパイダーの径は前の外の縁から
            let edge = e.pick.ap_extent().max(1.0);
            put(e, |ap, semi, _| {
                ap.shape = SHAPES[k];
                if *semi <= 0.0 {
                    *semi = edge;
                }
            });
        },
    )];
    match shape {
        ApShape::Circle | ApShape::Obscuration => {
            v.push(Row::num(
                (tr("Inner radius"), "mm", 0.0),
                |e: &ElemDoc, _| e.pick.ap().min,
                |e, _, x| put(e, |ap, _, _| ap.min = x),
            ));
            v.push(outer(tr("Outer radius")));
        }
        ApShape::Rect | ApShape::Ellipse => {
            let names = [tr("Half width x"), tr("Half width y")];
            v.extend(names.into_iter().enumerate().map(|(i, name)| {
                Row::num(
                    (name, "mm", SOME),
                    |e: &ElemDoc, i| e.pick.ap().half[i],
                    |e, i, x| put(e, |ap, _, _| ap.half[i] = x),
                )
                .at(i)
            }));
        }
        ApShape::Spider => {
            v.push(Row::num(
                (tr("Arm width (full)"), "mm", 0.0),
                |e: &ElemDoc, _| e.pick.ap().spider_width,
                |e, _, x| put(e, |ap, _, _| ap.spider_width = x),
            ));
            v.push(
                Row::num(
                    (tr("Number of arms"), "", 1.0),
                    |e: &ElemDoc, _| f64::from(e.pick.ap().spider_arms),
                    |e, _, x| put(e, |ap, _, _| ap.spider_arms = x.round() as u32),
                )
                .up_to(360.0),
            );
            // 腕は無限に伸びる。図ではこの半径まで描く
            v.push(outer(tr("Drawn radius")));
        }
    }
    // 取り付けのずれの「偏心」と名前が同じなので、並べて見分けがつく名前も持つ
    let dec = [
        (tr("Decenter x"), tr("Aperture decenter x")),
        (tr("Decenter y"), tr("Aperture decenter y")),
    ];
    v.extend(dec.into_iter().enumerate().map(|(i, (name, full))| {
        Row::num(
            (name, "mm", ANY),
            |e: &ElemDoc, i| e.pick.ap_dec()[i],
            |e, i, x| put(e, |_, _, dec| dec[i] = x),
        )
        .step(Step::Offset)
        .at(i)
        .full(full)
    }));
    v
}
