//! 面の並びの面: 種類と、レンズデータの表の列に無い値（偏光子・波長板・Jones・座標ブレーク）。半径・コーニック・厚さ・ガラス・
//! 半直径はレンズデータの表で変える

use lensbench_docedit::elem::{SurfKind, SurfRow};

use super::*;
use crate::fields::Many;

/// 選べる面の種類
pub const SURF_KINDS: [SurfKind; 5] = [
    SurfKind::Standard,
    SurfKind::Polarizer,
    SurfKind::Waveplate,
    SurfKind::Jones,
    SurfKind::Coordbrk,
];

/// i 番目の行の後に面を足す（クリア半径は自動）。足した番号
pub fn insert_row(rows: &mut Vec<SurfRow>, i: usize) -> usize {
    let at = (i + 1).min(rows.len());
    rows.insert(at, SurfRow::added());
    at
}

/// 変えた行を書く。行を足した（`add`）・消した（`del`）・種類（座標ブレークとほかの面）を変えたら、この要素の上書き・操作の
/// 番号を付け替え、その付け替えを下書きに残す（ほかの要素からの参照は下書きを文書の操作にするときに）
pub fn write_rows(e: &mut ElemDoc, rows: &[SurfRow], add: Option<usize>, del: Option<usize>) {
    let old = e.pick.surf_rows();
    if rows != old {
        e.pick.set_surf_rows(rows);
    }
    let before: Vec<bool> = old.iter().map(|r| r.kind == SurfKind::Coordbrk).collect();
    let remap = e.pick.rows_changed(&before, add, del);
    if remap.is_some() {
        e.remap = remap;
    }
}

/// 面 r の種類ごとの値
pub fn surf_rows(r: &SurfRow) -> Vec<Row<SurfRow>> {
    let six = |r: Row<SurfRow>| r.with(|n| n.decimals = Some(6));
    // 桁をそのまま見せる数
    let raw = |r: Row<SurfRow>| r.with(|n| n.decimals = None);
    let axis = |name| {
        raw(Row::num(
            (name, "°", ANY),
            |r: &SurfRow, _| r.axis_deg,
            |r, _, x| r.axis_deg = x,
        ))
    };
    match r.kind {
        SurfKind::Standard if r.special() || r.acts() => vec![Row::note(tr(
            "Special surface (values in the Lens Data table)",
        ))],
        SurfKind::Standard => Vec::new(),
        SurfKind::Jones => {
            const PARTS: [[&str; 2]; 4] = [
                ["A real", "A imag"],
                ["B real", "B imag"],
                ["C real", "C imag"],
                ["D real", "D imag"],
            ];
            let one = |i: usize, name| {
                six(Row::num(
                    (name, "", ANY),
                    |r: &SurfRow, i| r.jones[i],
                    |r, i, x| r.jones[i] = x,
                ))
                .at(i)
            };
            let pair = |(j, l)| {
                let [re, im] = PARTS[j];
                let both = vec![one(2 * j, re), one(2 * j + 1, im)];
                Row::new(l, Kind::Many(Many::Complex, both))
            };
            ["A", "B", "C", "D"]
                .into_iter()
                .enumerate()
                .map(pair)
                .collect()
        }
        SurfKind::Polarizer => vec![
            axis(tr("Transmission axis")),
            raw(Row::num(
                (tr("Extinction"), "", 0.0),
                |r: &SurfRow, _| r.extinction_ratio,
                |r, _, x| r.extinction_ratio = x,
            ))
            .hint(tr("0 means infinite (blocks the orthogonal direction)")),
            raw(Row::num(
                (tr("Transmittance"), "", 0.0),
                |r: &SurfRow, _| r.transmittance,
                |r, _, x| r.transmittance = x,
            ))
            .up_to(1.0),
        ],
        SurfKind::Waveplate => waveplate(axis(tr("Fast axis")), raw),
        SurfKind::Coordbrk => {
            const NAMES: [&str; 5] = ["dx", "dy", "tx", "ty", "tz"];
            let one = |(i, name)| {
                six(Row::num(
                    (name, if i < 2 { "mm" } else { "°" }, ANY),
                    |r: &SurfRow, i| r.cb[i],
                    |r, i, x| r.cb[i] = x,
                ))
                .step(Step::Offset)
                .at(i)
            };
            let mut v: Vec<_> = NAMES.into_iter().enumerate().map(one).collect();
            v.push(
                six(Row::num(
                    (tr("Thickness"), "mm", ANY),
                    |r: &SurfRow, _| r.t,
                    |r, _, x| r.t = x,
                ))
                .step(Step::Gap),
            );
            v.push(Row::check(
                tr("Tilt then decenter"),
                |r: &SurfRow, _| r.order == 1,
                |r, _, on| r.order = on.into(),
            ));
            v
        }
    }
}

fn waveplate(fast: Row<SurfRow>, raw: impl Fn(Row<SurfRow>) -> Row<SurfRow>) -> Vec<Row<SurfRow>> {
    let hint = tr("Ordinary index from the glass of this name, extraordinary from NAME-E (empty for an ideal retarder). A second material makes a two-material pair with crossed fast axes");
    let plate = |name: &'static str, thick, i| {
        let material = Row::word(
            (name, ""),
            List::Glass,
            |r: &SurfRow, i| [&r.wp_material, &r.wp_material2][i].clone(),
            |r, i, t| *[&mut r.wp_material, &mut r.wp_material2][i] = t,
        );
        let t = raw(Row::num(
            (thick, "mm", 0.0),
            |r: &SurfRow, i| [r.wp_thickness, r.wp_thickness2][i],
            |r, i, x| *[&mut r.wp_thickness, &mut r.wp_thickness2][i] = x,
        ))
        .step(Step::Gap)
        .up_to(100.0)
        .hint(tr(
            "0 derives the thickness from the design retardance (single material)",
        ));
        let both = vec![material.at(i), t.at(i)];
        Row::new(name, Kind::Many(Many::Plate, both)).hint(hint)
    };
    vec![
        raw(Row::num(
            (tr("Retardance"), "λ", ANY),
            |r: &SurfRow, _| r.retardance,
            |r, _, x| r.retardance = x,
        )),
        raw(Row::num(
            (tr("Design wavelength"), "µm", 0.01),
            |r: &SurfRow, _| r.wavelength_um,
            |r, _, x| r.wavelength_um = x,
        ))
        .up_to(100.0),
        fast,
        Row::int(
            (tr("Order"), 0.0, f64::from(u32::MAX)),
            |r: &SurfRow, _| f64::from(r.wp_order),
            |r, _, x| r.wp_order = x.round() as u32,
        ),
        plate(tr("Birefringent material"), tr("Thickness"), 0),
        plate(tr("Second material"), tr("Second thickness"), 1),
    ]
}
