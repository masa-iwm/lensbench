//! 選んだ品 1 つの断面を見るための文書

use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::elem::ElemKind;
use serde_json::{json, Value};

use super::detail::tilted;
use super::pick::pick_from;
use super::rows::{LensRow, RowKind};

/// プレビューで向きを変える負の単レンズか（貼り合わせ・多枚玉は無限共役を前側に想定した設計が多いので今の向き）
fn negative_singlet(r: &LensRow) -> bool {
    r.kind == RowKind::Lens
        && r.mirror.is_none()
        && r.pieces == 1
        && r.efl.is_finite()
        && r.efl < -1e-3
}

/// 負の単レンズの断面: 玉を反転するか（曲率の強い面＝無限共役の側を後ろへ）と、前側焦点の位置（前の面の頂点から後ろへ [mm]）。
/// ガラスの屈折率は分からないので 1.55 とみた厚肉の近軸の式（向きの分かる図にするだけ）。曲率が無ければ主点を玉の中ほどとみる
pub fn negative_preview_focus(efl: f64, t: f64, curv: Option<[f64; 2]>) -> (bool, f64) {
    let Some([c1, c2]) = curv else {
        return (false, efl.abs() + 0.5 * t);
    };
    // 前の面の方が強く曲がっていれば反転（反転すると面の順と曲率の符号が入れ替わる）
    let reversed = c1.abs() > c2.abs() + 1e-9;
    let c_back = if reversed { -c1 } else { c2 };
    let n = 1.55;
    let phi = 1.0 / efl;
    let phi2 = (1.0 - n) * c_back;
    // 前側焦点: 頂点から z_F = -(1 - (t/n)·φ2)/φ（φ < 0 なので後ろ）
    let z = -(1.0 - t / n * phi2) / phi;
    (
        reversed,
        if z.is_finite() && z > 0.0 {
            z
        } else {
            efl.abs() + 0.5 * t
        },
    )
}

/// カタログの玉 1 枚の断面を見るためのプロジェクト（玉の径の 6 割の平行光、像面は焦点距離の所）
pub fn preview_project(r: &LensRow) -> serde_json::Value {
    // 機構部品: 絞りの後に部品を置き、外径の 45 % の平行光を通す
    if r.kind == RowKind::Mech {
        // diameter は外径。光束は外径の 45 %（内径を少しはみ出すと切れて見える）
        let outer = if r.diameter.is_finite() && r.diameter > 0.0 {
            r.diameter
        } else {
            10.0
        };
        let len = if r.thickness.is_finite() {
            r.thickness.max(1.0)
        } else {
            10.0
        };
        let mut v = json!({
            "name": format!("{} {}", r.vendor, r.part),
            "wavelengths": [{"um": 0.5876}],
            "aperture": {"type": "epd", "value": outer * 0.45},
            "fields": {"type": "angle", "points": [[0, 0]]},
            "blocks": [{"type": "stop"}, {"type": "air", "t": len + 10.0}],
        });
        if let Some(src) = &r.source {
            v["mechanics"] = json!([{ "source": {"user": {"path": **src, "item": r.part}}, "offset": [0, 0, 5] }]);
        }
        return v;
    }
    let (mut p, ..) = pick_from(r);
    let mut air = if r.efl.is_finite() && r.efl.abs() > 1e-3 {
        r.efl.abs()
    } else {
        20.0
    };
    if negative_singlet(r) {
        // 負の単レンズ: 無限共役の側（曲率の強い面）を後ろに向け、絞りは前。前側焦点（玉の後ろ）へ集まる光を
        // 入れて（物体は負の距離）、平行光で出す
        let f = r.efl.abs();
        let t = if r.thickness.is_finite() {
            r.thickness.max(0.0)
        } else {
            0.0
        };
        let (reversed, z) = negative_preview_focus(r.efl, t, r.curv());
        p.set_reversed(reversed != p.reversed());
        let stop_gap = 2.0;
        return one_elem_doc(r, &p, stop_gap, f, Some(-(stop_gap + z)));
    }
    // 傾けた素子（45° の鏡など）は光軸方向にも広がるので、絞りを素子の手前の端より前に置き、
    // 像面も素子の端より外に置く（絞りが素子に重なり、光線が絞りより前で折れて見えるのを避ける）
    // 平板・理想面の BS は分ける面が傾いている（既定 45°）。表の面がブロックの始まりにあり、径の分だけ前後へ広がる
    let plate = r.splitter().and_then(|s| s["form"].as_str());
    let a = if p.kind() == ElemKind::Splitter && plate.is_some_and(tilted) {
        p.split_angle()
    } else {
        [0, 1].map(|i| p.base_place().tilt[i])
    };
    let tilt = a[0].abs().max(a[1].abs()).min(89.0).to_radians();
    let half = match p.drawn_semi() {
        s if s.is_finite() && s > 0.0 => s,
        _ if r.diameter.is_finite() => r.diameter / 2.0,
        _ => 0.0,
    };
    let stop_gap = 2.0 + half * tilt.sin();
    if tilt > 0.0 {
        air = air.max(half * tilt.cos() + 10.0);
    }
    one_elem_doc(r, &p, stop_gap, air, None)
}

/// 要素 p を 1 つ置く文書（新しい文書の系の値で、入射瞳径は玉の径の 6 割。前の絞りから stop_gap、要素の後の空気は
/// air、物体距離は obj）
fn one_elem_doc(
    r: &LensRow,
    p: &lensbench_project::Block,
    stop_gap: f64,
    air: f64,
    obj: Option<f64>,
) -> Value {
    use lensbench_project::Block;
    let mut q = lensbench_docedit::doc_open::empty();
    q.name = format!("{} {}", r.vendor, r.part);
    let d = (r.diameter * 0.6).max(0.5);
    q.aperture.value = d;
    q.object_distance = obj;
    let id = lensbench_docedit::fig_edit::new_id(&q, p);
    let air_block = |t| Block::Air {
        id: String::new(),
        t,
        medium: None,
    };
    q.blocks = vec![
        Block::Stop {
            id: String::new(),
            semi: d / 2.0,
            aperture: None,
            scatter: None,
            reflectance: None,
            place: Default::default(),
            faces: Default::default(),
        },
        air_block(stop_gap),
        p.out_block(&id),
        air_block(air),
    ];
    serde_json::to_value(q).unwrap_or_default()
}
