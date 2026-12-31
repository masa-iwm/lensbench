//! ズーム軌跡の結果: 点ごとの値の表と、変数の軌跡の図

use lensbench_core::text::fmt_num;
use lensbench_design::views::{ZoomPoint, ZoomView};
use lensbench_docedit::runs::by_number;
use lensbench_gui_base::i18n::tr;
use serde_json::Value;

use super::{with_unit, Cell, Grid, Line, Part, Plot};
use crate::run_set::opt::image_unit;

/// 結果 r の中身
pub fn parts(r: &ZoomView) -> Vec<Part> {
    let q = r.quantity.as_str();
    let f = |v: Option<f64>| {
        let t = v.filter(|x| x.is_finite()).map_or("—".into(), fmt_num);
        Cell::Text(t)
    };
    let key = |pt: &ZoomPoint, k: &str| pt.extra.get(k).and_then(Value::as_f64);
    // 要素の物は、範囲の欄と同じ、光の進む向きで書いた値（面の番号の物は面の表の値）
    let var = |pt: &ZoomPoint, (i, n): (usize, &String)| match by_number(n) {
        true => key(pt, n),
        false => pt.own.get(i).copied().filter(|x| x.is_finite()),
    };
    let mut head: Vec<String> = [
        tr("Position"),
        tr("State"),
        tr("Target"),
        if q == "pmag" {
            tr("Paraxial magnification")
        } else {
            tr("Focal length")
        },
    ]
    .map(str::to_string)
    .to_vec();
    head.extend(r.vars.iter().cloned());
    let (scale, unit) = image_unit(&r.merit_kind, &r.spot_unit);
    head.push(with_unit(tr("Image merit"), unit));
    let row = |pt: &ZoomPoint| {
        let mut v = vec![
            f(Some(pt.pos)),
            Cell::Text(pt.state.clone().unwrap_or_default()),
            f(pt.target),
            f(key(pt, q)),
        ];
        v.extend(r.vars.iter().enumerate().map(|n| f(var(pt, n))));
        v.push(f(Some(pt.merit * scale)));
        v
    };
    let line = |v: (usize, &String)| Line {
        name: v.1.clone(),
        points: (r.path.iter())
            .filter_map(|pt| Some([pt.pos, var(pt, v)?]))
            .collect(),
        dots: true,
        cumulative: false,
    };
    let mut out = vec![
        Part::Grid(Grid {
            id: "zoom_path",
            fill: true,
            wide: true,
            head,
            strong: true,
            rows: r.path.iter().map(row).collect(),
        }),
        // 変数の軌跡（横軸は位置: k 番目の状態は k）
        Part::Plot(Plot {
            id: "zoom_plot",
            height: 180.0,
            x: tr("Position (state number; between two states it is in between)").into(),
            legend: true,
            lines: r.vars.iter().enumerate().map(line).collect(),
            ..Plot::default()
        }),
    ];
    out.extend(r.warnings.iter().chain(&r.notes).map(|w| Part::note(w)));
    out
}
