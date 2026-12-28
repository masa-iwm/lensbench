//! 射影方式（画角 θ と理想の像高 h の関係）の欄

use lensbench_core::projection::{Projection, ProjectionTable};
use lensbench_gui_base::i18n::{n_, tr, trf};

use super::SysForm;
use crate::fields::{List, Row};

/// 表に変えたときの、初めの点の間隔と終わり [deg]
const TABLE_STEP: f64 = 10.0;
const TABLE_END: f64 = 80.0;

/// 方式の名前（[`kinds`] の順）
const NAMES: [&str; 7] = [
    "f tan θ",
    n_("f θ (equidistant)"),
    n_("f sin θ (orthographic)"),
    n_("2f sin(θ/2) (equisolid angle)"),
    n_("2f tan(θ/2) (stereographic)"),
    n_("Polynomial"),
    n_("Table"),
];

/// 選択肢の番号
fn index(p: &Projection) -> usize {
    match p {
        Projection::Poly(_) => 5,
        Projection::Table(_) => 6,
        _ => (Projection::NAMED.iter())
            .position(|q| q == p)
            .unwrap_or_default(),
    }
}

/// 番号 k の方式にする。多項式は係数なし（f θ）から、表は前の方式の値から始める
fn choose(was: &Projection, k: usize) -> Projection {
    if let Some(p) = Projection::NAMED.get(k) {
        return p.clone();
    }
    if k == 5 {
        return Projection::Poly(Vec::new());
    }
    let end = TABLE_END.min(was.max_angle().to_degrees());
    let mut points = vec![[0.0, 0.0]];
    for i in 1..=(TABLE_END / TABLE_STEP) as usize {
        let deg = (i as f64 * TABLE_STEP).min(end);
        if points[i - 1][0] < deg {
            let ratio = was.ratio(deg.to_radians()).unwrap_or_default();
            points.push([deg, (ratio * 1e6).round() / 1e6]);
        } else {
            break;
        }
    }
    ProjectionTable::new(&points).map_or_else(|_| was.clone(), Projection::Table)
}

fn list(l: &[f64]) -> String {
    let l: Vec<String> = l.iter().map(f64::to_string).collect();
    l.join(", ")
}

/// 係数の並び（コンマか空白で区切る）
fn coefficients(t: &str) -> Result<Projection, String> {
    let one = |x: &str| x.parse().map_err(|_| trf("{} is not a number", &[&x]));
    let words = t.split([',', ' ']).filter(|x| !x.is_empty());
    words
        .map(one)
        .collect::<Result<_, _>>()
        .map(Projection::Poly)
}

/// 表の点の並び（「画角:h/f」をコンマか空白で区切る）
fn table(t: &str) -> Result<Projection, String> {
    let words = t.split([',', ' ']).filter(|x| !x.is_empty());
    let one = |x: &str| {
        let (a, b) = x.split_once(':')?;
        Some([a.parse().ok()?, b.parse().ok()?])
    };
    let points = words
        .map(|x| one(x).ok_or_else(|| trf("{} is not \"field angle:h/f\"", &[&x])))
        .collect::<Result<Vec<_>, _>>()?;
    ProjectionTable::new(&points)
        .map(Projection::Table)
        .map_err(|e| e.to_string())
}

/// 読めた方式を使う。使えない値なら前のまま、理由を残す
fn put(f: &mut SysForm, p: Result<Projection, String>) {
    match p.and_then(|p| p.check().map(|()| p).map_err(|e| e.to_string())) {
        Ok(p) => f.projection = p,
        Err(e) => f.refused = Some(e),
    }
}

/// 射影方式と、多項式の係数か表の点の欄（変えたら、近軸像高の視野の値は [`super::follow_fields`] で換算する）
pub fn projection_rows(f: &SysForm) -> Vec<Row<SysForm>> {
    let mut v = vec![Row::pick(
        tr("Projection"),
        NAMES.map(tr).to_vec(),
        |f: &SysForm, _| Some(index(&f.projection)),
        |f, _, k| {
            if index(&f.projection) != k {
                f.projection = choose(&f.projection, k);
            }
        },
    )
    .hint(tr("Relation between the field angle θ and the ideal image height h. Fields given by ideal image height, distortion and distortion correction use it"))];
    match &f.projection {
        Projection::Poly(_) => v.push(
            Row::word(
                (tr("Coefficients"), "c1, c2, …"),
                List::Free,
                |f: &SysForm, _| match &f.projection {
                    Projection::Poly(c) => list(c),
                    _ => String::new(),
                },
                |f, _, t| put(f, coefficients(&t)),
            )
            .hint(tr("h/f = θ + c1 θ³ + c2 θ⁵ + … (θ in radians)")),
        ),
        Projection::Table(_) => v.push(
            Row::word(
                (tr("Points (θ:h/f)"), "0:0, 30:0.5, …"),
                List::Free,
                |f: &SysForm, _| match &f.projection {
                    Projection::Table(t) => {
                        let l = t.points();
                        let l: Vec<String> = l.iter().map(|[a, b]| format!("{a}:{b}")).collect();
                        l.join(", ")
                    }
                    _ => String::new(),
                },
                |f, _, t| put(f, table(&t)),
            )
            .hint(tr(
                "Field angle in degrees and h/f, starting from 0:0 and ascending",
            )),
        ),
        _ => {}
    }
    v
}
