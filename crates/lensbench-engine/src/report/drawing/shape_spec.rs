//! 図面に書く面の形: 式・係数・表の選び方。図面の数字だけから面を作り直せるよう、形に効く値を全部並べる
//! （書けない値のある種類は [`ShapeSpec::partial`]）

use lensbench_core::diffract::Diffraction;
use lensbench_core::edit::surf_type_name;
use lensbench_core::freeform::{zern_nm, ZernSag};
use lensbench_core::i18n::tr;
use lensbench_core::shape::{Base, Shape};
use lensbench_core::surface::{SurfType, Surface};

use super::super::num;

/// 矢高の表の形
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum SagRows {
    /// 回転対称: h・z と最適球からのずれ
    Radial,
    /// x・y の断面（signed は負の側も。向きで矢高の違う面）
    Sections { signed: bool },
    /// 書かない（形は頂点の平面か、R だけの球面）
    None,
}

/// 球面・平面でない面の、図面に書く形
#[derive(Debug, Clone)]
pub(super) struct ShapeSpec {
    pub title: String,
    /// 式（1 行ずつ）
    pub lines: Vec<String>,
    /// 式の値（名前・値）
    pub terms: Vec<[String; 2]>,
    pub rows: SagRows,
    /// 図面の数字だけでは形が決まらない
    pub partial: bool,
}

/// 回転対称の二次曲面の式
const CONIC: &str = "h²/[R(1 + √(1 − (1+k)h²/R²))]";
const EVEN: &str = " + Σ A_2i h^2i";

/// 曲率 c の半径（平面は ∞）
pub(super) fn radius(c: f64) -> f64 {
    if c == 0.0 {
        f64::INFINITY
    } else {
        1.0 / c
    }
}

/// 有効数字 10 桁の値（末尾の 0 は省く。小さい係数も 0 に丸めない）
fn full(v: f64) -> String {
    if v == 0.0 || !v.is_finite() || (1e-4..1e7).contains(&v.abs()) {
        return num(v, 10);
    }
    let t = format!("{v:.9e}");
    match t.split_once('e') {
        Some((m, e)) => format!("{}e{e}", m.trim_end_matches('0').trim_end_matches('.')),
        None => t,
    }
}

fn term(name: impl Into<String>, v: f64) -> [String; 2] {
    [name.into(), full(v)]
}

/// 0 でない係数（番号は 1 から、step おき）
fn series(out: &mut Vec<[String; 2]>, name: &str, step: usize, a: &[f64]) {
    for (i, &v) in a.iter().enumerate().filter(|x| *x.1 != 0.0) {
        out.push(term(format!("{name}{}", step * (i + 1)), v));
    }
}

/// R・k・A2, A4, …
fn base_terms(b: Base) -> Vec<[String; 2]> {
    let mut v = vec![term("R", radius(b.c)), term("k", b.k)];
    series(&mut v, "A", 2, b.a);
    v
}

/// Zernike の項の式と値
fn zernike(z: &ZernSag, lines: &mut Vec<String>, terms: &mut Vec<[String; 2]>) {
    lines.push("ρ cos φ = (x − x0)/N, ρ sin φ = (y − y0)/N; C_j (n, ±m):".into());
    lines.push(
        if z.fringe {
            "Z_j = R_n^m(ρ) cos mφ (+m), R_n^m(ρ) sin mφ (−m)"
        } else {
            "Z_j = √(2n+2) R_n^m(ρ) cos mφ (+m), sin mφ (−m); √(n+1) R_n^0(ρ)"
        }
        .into(),
    );
    if !z.extrapolate {
        lines.push("ρ > 1: Z_j = 0".into());
    }
    terms.push(term("N", z.norm));
    if z.dx != 0.0 || z.dy != 0.0 {
        terms.push(term("x0", z.dx));
        terms.push(term("y0", z.dy));
    }
    for (i, &c) in z.coef.iter().enumerate().filter(|x| *x.1 != 0.0) {
        let (n, m, cos) = zern_nm(i + 1, z.fringe);
        let sign = match (m, cos) {
            (0, _) => "",
            (_, true) => "+",
            (_, false) => "-",
        };
        terms.push(term(format!("C{} ({n}, {sign}{m})", i + 1), c));
    }
}

/// 回折の面の位相の式と値（溝・項の無い面は None）
fn phase(d: &Surface) -> Option<(&'static str, Vec<[String; 2]>)> {
    Some(match d.diffraction()? {
        Diffraction::Grating(g) if g.lines_per_mm != 0.0 => (
            "Φ = 2π M T y [rad]",
            vec![term("M", g.order), term("T [1/mm]", g.lines_per_mm)],
        ),
        Diffraction::Binary2(p) if p.coef.iter().any(|&v| v != 0.0) => {
            let mut v = vec![term("M", p.order), term("N", p.norm)];
            series(&mut v, "P", 1, &p.coef);
            ("Φ = M Σ P_i (h/N)^2i [rad]", v)
        }
        Diffraction::Binary1(p) if p.poly.coef().iter().any(|&v| v != 0.0) => {
            let mut v = vec![term("M", p.order), term("N", p.poly.norm())];
            v.extend((p.poly.terms()).map(|(i, j, a)| term(format!("P{i},{j}"), a)));
            ("Φ = M Σ P_i,j (x/N)^i (y/N)^j [rad]", v)
        }
        Diffraction::Grating(_) | Diffraction::Binary2(_) | Diffraction::Binary1(_) => return None,
        // 位相は設定のファイルの中で、形と一緒に「図面だけでは決まらない」と書く
        Diffraction::User(_) => return None,
    })
}

/// 要素の no 番目の面 d の形の書き方。球面・平面（R だけで決まる面）は None
pub(super) fn shape_spec(d: &Surface, no: usize) -> Option<ShapeSpec> {
    let shape = d.nominal();
    let phase = phase(d);
    let mut partial = false;
    let mut rows = SagRows::Sections { signed: true };
    let mut lines = Vec::new();
    let mut terms;
    match shape {
        Shape::Conic { c, k }
        | Shape::ConicTilted {
            c,
            k,
            tan: [0.0, 0.0],
        } => {
            let sphere = c == 0.0 || k == 0.0;
            if sphere && phase.is_none() {
                return None;
            }
            rows = match sphere {
                true => SagRows::None,
                false => SagRows::Radial,
            };
            lines.push(format!("z = {CONIC}"));
            terms = base_terms(Base { c, k, a: &[] });
        }
        Shape::EvenAsphere(b) => {
            if !b.has_terms() && (b.c == 0.0 || b.k == 0.0) && phase.is_none() {
                return None;
            }
            rows = SagRows::Radial;
            lines.push(format!("z = {CONIC}{EVEN}"));
            terms = base_terms(b);
        }
        Shape::OddAsphere { c, k, b } => {
            if b.iter().all(|&v| v == 0.0) && (c == 0.0 || k == 0.0) {
                return None;
            }
            rows = SagRows::Radial;
            lines.push(format!("z = {CONIC} + Σ B_i h^i"));
            terms = base_terms(Base { c, k, a: &[] });
            series(&mut terms, "B", 1, b);
        }
        Shape::Toroid { c, k, a, cx } => {
            rows = SagRows::Sections { signed: false };
            lines.push("z_y = y²/[R_y(1 + √(1 − (1+k)y²/R_y²))] + Σ A_2i y^2i".into());
            lines.push("z = z_y + x²/[r(1 + √(1 − x²/r²))], r = R_x − z_y".into());
            terms = vec![
                term("R_y", radius(c)),
                term("k", k),
                term("R_x", radius(cx)),
            ];
            series(&mut terms, "A", 2, a);
        }
        Shape::Cylinder(b) => {
            rows = SagRows::Sections { signed: false };
            lines.push("z = y²/[R_y(1 + √(1 − (1+k)y²/R_y²))] + Σ A_2i y^2i".into());
            terms = vec![term("R_y", radius(b.c)), term("k", b.k)];
            series(&mut terms, "A", 2, b.a);
            // 屈折の面（細かい段の傾き）
            if let Some(f) = d.cylf() {
                lines.push("z_F = y²/[R_F(1 + √(1 − (1+k_F)y²/R_F²))] + Σ F_2i y^2i".into());
                lines.push(tr("Fresnel facets: the slope is that of z_F."));
                terms.push(term("R_F", radius(f.c)));
                terms.push(term("k_F", f.k));
                series(&mut terms, "F", 2, &f.coef);
            }
        }
        Shape::BiconicXy(b) => {
            lines.push("z = (x²/R_x + y²/R_y)/[1 + √(1 − (1+k_x)x²/R_x² − (1+k_y)y²/R_y²)]".into());
            terms = vec![
                term("R_y", radius(b.c)),
                term("k_y", b.k),
                term("R_x", radius(b.cx)),
                term("k_x", b.kx),
            ];
            if let Some(p) = b.xy {
                lines.push("+ Σ C_i,j (x/N)^i (y/N)^j".into());
                terms.push(term("N", p.norm()));
                terms.extend(p.terms().map(|(i, j, a)| term(format!("C{i},{j}"), a)));
            }
        }
        Shape::Zernike { base, terms: z } | Shape::GridSag { base, terms: z, .. } => {
            let grid = match shape {
                Shape::GridSag { grid, .. } => grid,
                _ => None,
            };
            let z = z.filter(|z| z.coef.iter().any(|&v| v != 0.0));
            lines.push(format!(
                "z = {CONIC}{EVEN}{}{}",
                if z.is_some() {
                    " + Σ C_j Z_j(ρ, φ)"
                } else {
                    ""
                },
                if grid.is_some() { " + G(x, y)" } else { "" },
            ));
            terms = base_terms(base);
            if let Some(z) = z {
                zernike(z, &mut lines, &mut terms);
            }
            if let Some(g) = grid {
                partial = true;
                terms.push(["G".into(), format!("{} × {}", g.nx, g.ny)]);
                terms.push(term("G Δx", g.dx));
                terms.push(term("G Δy", g.dy));
            }
        }
        Shape::Tilted { tan, .. } | Shape::ConicTilted { tan, .. } => {
            let conic = match shape {
                Shape::ConicTilted { c, k, .. } => Some(Base { c, k, a: &[] }),
                _ => None,
            };
            lines.push(match conic {
                Some(_) => format!("z = {CONIC} + T_x x + T_y y"),
                None => "z = T_x x + T_y y".into(),
            });
            terms = conic.map(base_terms).unwrap_or_default();
            terms.push(term("T_x", tan[0]));
            terms.push(term("T_y", tan[1]));
        }
        Shape::Irregular(r) => {
            lines.push(format!("z_Q = {CONIC} + Zs ρ⁴ + Za v² + Zc ρ² v"));
            lines.push("h² = x_Q² + y_Q², ρ = h/N, v = (y_Q cos θ − x_Q sin θ)/N".into());
            lines.push("(x, y, z) = (x0, y0, 0) + Rot_x(α) Rot_y(β) (x_Q, y_Q, z_Q)".into());
            terms = base_terms(Base {
                c: r.c,
                k: r.k,
                a: &[],
            });
            terms.extend([
                term("N", r.radius),
                term("x0", r.decenter[0]),
                term("y0", r.decenter[1]),
                term("α [°]", r.tilt[0]),
                term("β [°]", r.tilt[1]),
                term("Zs", r.zs),
                term("Za", r.za),
                term("Zc", r.zc),
                term("θ [°]", r.angle),
            ]);
        }
        Shape::User { c, k, shape, .. } => {
            partial = true;
            lines.push(format!("z = {CONIC} + G(x, y)"));
            terms = base_terms(Base { c, k, a: &[] });
            terms.push(["G".into(), shape.model.clone()]);
        }
        // 設計の形（`nominal`）には出てこない
        Shape::Figured(_) => return None,
        Shape::Plane => {
            rows = SagRows::None;
            terms = Vec::new();
            match d.typ() {
                SurfType::Fresnel => {
                    let b = Base {
                        c: d.c,
                        k: d.k,
                        a: d.asph(),
                    };
                    if b.c == 0.0 && !b.has_terms() {
                        return None;
                    }
                    lines.push(format!("z_F = {CONIC}{EVEN}"));
                    lines.push(tr("Fresnel facets: the slope is that of z_F."));
                    terms = base_terms(b);
                }
                SurfType::CoordBrk => return None,
                // 働きを面の形で書けない面（利用者定義・Jones・理想レンズ）
                _ => partial = true,
            }
        }
    }
    if let Some((line, v)) = phase {
        lines.push(line.into());
        terms.extend(v);
    }
    if partial {
        lines.push(tr("The data here don't give the whole shape."));
    }
    let kind = if rows == SagRows::Radial {
        tr("Aspheric surface")
    } else {
        tr("Surface shape")
    };
    Some(ShapeSpec {
        title: format!("{kind} {no} ({})", surf_type_name(d.typ())),
        lines,
        terms,
        rows,
        partial,
    })
}

/// 表の R の欄に書く土台の曲率（y の断面。非球面の項は入れない）と、別に持つ x の断面の曲率
pub(super) fn base_curvs(d: &Surface) -> (f64, Option<f64>) {
    match d.nominal() {
        Shape::Plane | Shape::Tilted { .. } => (0.0, None),
        Shape::Toroid { c, cx, .. } => (c, Some(cx)),
        Shape::Cylinder(b) => (b.c, Some(0.0)),
        Shape::BiconicXy(b) => (b.c, b.own_x.then_some(b.cx)),
        _ => (d.c, None),
    }
}
