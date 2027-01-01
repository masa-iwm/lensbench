//! フォーカスカーブの結果: 物体距離ごとの値の表（ズームの位置ごとに畳む）と、動かす量・ブリージングの図

use lensbench_core::text::{fmt_num, fmt_sig};
use lensbench_design::views::{FocusCurve, FocusPoint, FocusView};
use lensbench_gui_base::i18n::{tr, trf};

use super::{num, with_unit, Cell, Grid, Line, Look, Part, Plot};

/// 図に重ねるズームの位置の数の上限
const DRAWN: usize = 5;

/// 結果 r の中身。unit は像の評価関数の倍率と単位
pub fn parts(r: &FocusView, unit: (f64, &str)) -> Vec<Part> {
    let mut out = Vec::new();
    // 解けなかった理由は、表より先に注意の色で（表の下では見落とす）
    let warn = |w: &String| Part::line(lensbench_core::i18n::tr(w), Look::Warn);
    out.extend(r.notes.iter().map(warn));
    let one = r.curves.len() == 1;
    for (i, c) in r.curves.iter().enumerate() {
        let table = grid("focus_points", r, c, true, unit);
        out.push(match c.zoom {
            Some(z) if !one => Part::Fold {
                id: format!("focus_zoom_{i}"),
                title: zoom_name(z),
                strong: false,
                open: i == 0,
                parts: vec![table],
            },
            _ => table,
        });
    }
    let drawn = spread(&r.curves);
    let name = |v: &str, c: &FocusCurve| match c.zoom {
        Some(z) => format!("{v} ({})", fmt_sig(z, 4)),
        None => v.to_string(),
    };
    let some = drawn.len() < r.curves.len();
    let title = some.then(|| trf("{} of {} zoom positions", &[&drawn.len(), &r.curves.len()]));
    let mut plot = |id, y: String, lines: Vec<Line>| {
        out.push(Part::Plot(Plot {
            id,
            height: 180.0,
            title: title.clone(),
            x: tr("1 / object distance [1/m]").into(),
            y: Some(y),
            legend: lines.len() > 1,
            lines,
            ..Plot::default()
        }));
    };
    let moved = (r.moved.iter().enumerate()).flat_map(|(k, v)| {
        drawn.iter().map(move |c| {
            let start = c.points.first().and_then(|p| p.values.get(k).copied());
            line(name(v, c), c, move |p| Some(p.values.get(k)? - start?))
        })
    });
    // 量ごとの値は離れていることがあるので、一番遠い点からの動きで重ねる
    plot(
        "focus_moved",
        with_unit(tr("Movement"), "mm"),
        moved.collect(),
    );
    let breathing: Vec<Line> = (drawn.iter())
        .map(|c| line(name(tr("Breathing"), c), c, |p| Some(p.breathing? * 100.0)))
        .filter(|l| !l.points.is_empty())
        .collect();
    if !breathing.is_empty() {
        plot(
            "focus_breathing",
            with_unit(tr("Breathing"), "%"),
            breathing,
        );
    }
    let spread: Vec<String> = (r.zoom_spread.iter())
        .map(|(v, x)| format!("{v} {} mm", fmt_sig(*x, 3)))
        .collect();
    if !spread.is_empty() {
        out.push(Part::line(
            trf(
                "Largest change of the focusing movement with zoom: {}",
                &[&spread.join(", ")],
            ),
            Look::Small,
        ));
    }
    let between: Vec<Part> = (r.curves.iter())
        .flat_map(|c| {
            let name = (c.zoom.filter(|_| !one)).map(|z| Part::line(zoom_name(z), Look::Small));
            (name.into_iter()).chain([grid("focus_between", r, c, false, unit)])
        })
        .collect();
    out.push(Part::Fold {
        id: "focus_between_points".into(),
        title: tr("Check between the points of the table").into(),
        strong: false,
        open: false,
        parts: between,
    });
    out
}

fn zoom_name(z: f64) -> String {
    trf("Zoom position {}", &[&fmt_num(z)])
}

/// 図に重ねるカーブ（多ければ、両端を入れて均等に選ぶ）
fn spread(all: &[FocusCurve]) -> Vec<&FocusCurve> {
    let n = all.len();
    if n <= DRAWN {
        return all.iter().collect();
    }
    (0..DRAWN)
        .map(|k| &all[k * (n - 1) / (DRAWN - 1)])
        .collect()
}

/// カーブ c の値 y の折れ線（横軸は物体距離の逆数）
fn line(name: String, c: &FocusCurve, y: impl Fn(&FocusPoint) -> Option<f64>) -> Line {
    let at = |p: &FocusPoint| p.at.map_or(0.0, |x| 1000.0 / x);
    Line {
        name,
        points: (c.points.iter())
            .filter(|p| p.in_table)
            .filter_map(|p| Some([at(p), y(p)?]))
            .collect(),
        dots: true,
        cumulative: false,
    }
}

/// カーブ c の、表の点（table）か点の真ん中の値の表
fn grid(id: &'static str, r: &FocusView, c: &FocusCurve, table: bool, unit: (f64, &str)) -> Part {
    let mut head = vec![with_unit(tr("Object distance"), "mm")];
    head.extend(r.moved.iter().map(|v| with_unit(v, "mm")));
    head.extend([
        tr("Paraxial magnification").to_string(),
        with_unit(tr("Focal length"), "mm"),
        with_unit(tr("Breathing"), "%"),
        with_unit(tr("Total track"), "mm"),
    ]);
    if table {
        head.push(tr("Effective F/#").into());
        head.push(with_unit(tr("Corner illumination"), "%"));
    }
    head.push(with_unit(tr("Image merit"), unit.1));
    head.push(with_unit(tr("Defocus"), "µm"));
    let row = |p: &FocusPoint| {
        let times = |v: Option<f64>, k: f64| num(v.map(|x| x * k));
        let short = |v: Option<f64>, k: f64| v.map_or("—".into(), |x| fmt_sig(x * k, 4));
        let mut v = vec![p.at.map_or("∞".into(), fmt_num)];
        v.extend(p.values.iter().map(|x| fmt_num(*x)));
        v.extend([
            num(p.pmag),
            num(p.efl),
            short(p.breathing, 100.0),
            num(p.total_track),
        ]);
        if table {
            v.extend([short(p.wfno, 1.0), short(p.illumination, 100.0)]);
        }
        v.push(times(p.merit, unit.0));
        v.push(short(p.defocus, 1000.0));
        v.into_iter().map(Cell::Text).collect()
    };
    Part::Grid(Grid {
        id,
        fill: true,
        wide: true,
        head,
        strong: table,
        rows: (c.points.iter())
            .filter(|p| p.in_table == table)
            .map(row)
            .collect(),
    })
}
