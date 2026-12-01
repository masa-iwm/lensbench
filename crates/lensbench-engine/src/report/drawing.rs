//! 要素の図面（ISO 10110 の書き方）: 硝材 1 つの要素ごとに、断面図と寸法、表（左の面・材料・右の面）、非球面の式と
//! 係数・矢高の表（最適球からのずれ）、表題欄を A4 横の SVG に描く。
//!
//! 表の欄は ISO 10110-1:2019 の書き方（面の欄 R・Ø_e・保護面取り・3/・4/・5/・6/、材料の欄 n_d・ν_d・0/・1/・2/）。
//! 公差の欄は公差の設定（tolerance の JSON）から引けるものだけ入れ、無い欄は空ける。単位は mm

use std::fmt::Write as _;

use lensbench_core::i18n::tr;
use lensbench_core::param::{Kind, Target};
use lensbench_core::{Result, System};
use serde_json::json;

use super::plot::esc;
use super::{len, num, CatalogPart};

/// 図面の設定
#[derive(Debug, Clone, Default)]
pub struct DrawingOptions {
    /// 表題欄の題（空ならシステムの名前）
    pub title: String,
    /// 表題欄の日付（空なら書かない）
    pub date: String,
    /// 公差の設定（tolerance の JSON。None なら公差の欄は空ける）
    pub tolerance: Option<serde_json::Value>,
    /// プロジェクトのカタログ品のメーカー（ブロックの id → メーカー）と裏返した玉（公差の設定の展開に使う）
    pub vendors: std::collections::HashMap<String, String>,
    pub reversed: std::collections::HashSet<String>,
    /// カタログ品の要素も描く（既定は特注の要素だけ）
    pub catalog: bool,
    /// 描く要素の名前（空なら全部。名前は [`Drawing::name`]）
    pub only: Vec<String>,
}

/// 図面 1 枚
#[derive(Debug, Clone)]
pub struct Drawing {
    /// 要素の名前（玉・群の名前、貼り合わせの要素は a・b … を付ける）
    pub name: String,
    /// 面の範囲（前の面・後ろの面）
    pub first: usize,
    pub last: usize,
    /// カタログ品（メーカー 型番）。特注は空
    pub part: String,
    pub svg: String,
}

/// 要素の公差（引けたものだけ）
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct ElemTol {
    /// 曲率半径の比（前・後ろの面）
    radius_rel: [Option<f64>; 2],
    /// 中心厚 [mm]
    thickness: Option<f64>,
    /// 面の傾き [deg]（前・後ろの面、x・y の大きい方）
    tilt: [Option<f64>; 2],
    /// 屈折率のずれ
    dn: Option<f64>,
    /// 分散の相対変化（アッベ数の比）
    disp: Option<f64>,
}

/// 公差の設定を展開し、要素（面 a・b）の公差を引く
fn element_tols(s: &System, o: &DrawingOptions, pieces: &[(usize, usize)]) -> Result<Vec<ElemTol>> {
    let Some(v) = &o.tolerance else {
        return Ok(vec![ElemTol::default(); pieces.len()]);
    };
    let ms = lensbench_design::tolerance::spec_from_json_with(
        v,
        vec![s.clone()],
        &o.vendors,
        &o.reversed,
    )?;
    let mut out = vec![ElemTol::default(); pieces.len()];
    let pm = |t: &lensbench_design::montecarlo::Tol| t.lo.abs().max(t.hi.abs());
    for t in &ms.tols {
        for p in &t.params {
            let Target::Surf(j) = p.target else {
                continue;
            };
            for (k, &(a, b)) in pieces.iter().enumerate() {
                let side = if j == a {
                    Some(0)
                } else if j == b {
                    Some(1)
                } else {
                    None
                };
                let e = &mut out[k];
                match (p.kind, side) {
                    (Kind::Radius | Kind::Curv, Some(i)) if t.relative => {
                        e.radius_rel[i] = Some(pm(t));
                    }
                    (Kind::Thick, Some(0)) if !t.relative => e.thickness = Some(pm(t)),
                    (Kind::Tx | Kind::Ty, Some(i)) if !t.relative => {
                        let x = pm(t);
                        e.tilt[i] = Some(e.tilt[i].map_or(x, |y: f64| y.max(x)));
                    }
                    (Kind::Dn, Some(0)) => e.dn = Some(pm(t)),
                    (Kind::Disp, Some(0)) => e.disp = Some(pm(t)),
                    _ => {}
                }
            }
        }
    }
    Ok(out)
}

/// 硝材の n_d・ν_d（20 °C・1 atm、カタログの式）。カタログに無ければ None
fn nd_vd(s: &System, name: &str) -> Option<(f64, f64)> {
    let g = s.glasses.get(name)?;
    let n = |wl: f64| g.index(wl, 20.0, 1.0, false);
    let (nd, nf, nc) = (n(0.5875618), n(0.4861327), n(0.6562725));
    (nd.is_finite() && nf != nc).then(|| (nd, (nd - 1.0) / (nf - nc)))
}

/// 面 j の矢高（y の断面）。座標ブレークは 0
fn sag(s: &System, j: usize, y: f64) -> f64 {
    let d = &s.surfaces[j];
    if d.is_coord_break() {
        return 0.0;
    }
    lensbench_core::freeform::sag_xy(d, 0.0, y).0
}

/// 非球面か（二次曲面でない面）
fn is_asphere(s: &System, j: usize) -> bool {
    use lensbench_core::shape::Shape;
    !matches!(s.surfaces[j].shape(), Shape::Conic { .. } | Shape::Plane)
}

/// 曲率半径の文字（凸・凹は光の進む向きの面の向き: 前の面は R > 0 が凸、後ろの面は R < 0 が凸）
fn radius_text(r: f64, front: bool) -> String {
    if !r.is_finite() || r == 0.0 {
        return "R ∞".into();
    }
    let cx = (r > 0.0) == front;
    format!("R {} {}", num(r.abs(), 7), if cx { "CX" } else { "CC" })
}

/// 小数 d 桁の文字（-0 は 0）
fn fixed(v: f64, d: usize) -> String {
    let t = format!("{v:.d$}");
    if t.trim_start_matches('-')
        .chars()
        .all(|c| c == '0' || c == '.')
    {
        t.trim_start_matches('-').to_string()
    } else {
        t
    }
}

/// 寸法の文字と寸法線の間 [mm]（文字の大きさ 3 の数字の下端から）
const DIM_GAP: f64 = 2.0;

/// 大きさ 3 の文字の幅の見込み [mm]（数字・記号の平均の幅を字の大きさの 0.56 とみる）
fn label_width(t: &str) -> f64 {
    t.chars().count() as f64 * 3.0 * 0.56
}

/// 図面の SVG の部品を書く道具（座標は mm、y は下向き）
struct Sheet {
    o: String,
}

impl Sheet {
    fn text(&mut self, x: f64, y: f64, size: f64, anchor: &str, t: &str) {
        let _ = write!(
            self.o,
            r#"<text x="{x:.2}" y="{y:.2}" font-size="{size}" text-anchor="{anchor}">{}</text>"#,
            esc(t)
        );
    }
    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, w: f64) {
        let _ = write!(
            self.o,
            r##"<path d="M{x1:.3} {y1:.3}L{x2:.3} {y2:.3}" stroke="#000" stroke-width="{w}"/>"##
        );
    }
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, sw: f64) {
        let _ = write!(
            self.o,
            r##"<rect x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}" fill="none" stroke="#000" stroke-width="{sw}"/>"##
        );
    }
    /// 寸法線（両端に矢印）と文字（線の中央、horizontal なら上に）
    fn dim(&mut self, a: [f64; 2], b: [f64; 2], label: &str) {
        self.line(a[0], a[1], b[0], b[1], 0.18);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy).max(1e-9);
        let (ux, uy) = (dx / l, dy / l);
        for (p, sg) in [(a, 1.0), (b, -1.0)] {
            let (tx, ty) = (p[0] + sg * ux * 2.5, p[1] + sg * uy * 2.5);
            let (nx, ny) = (-uy * 0.8, ux * 0.8);
            let _ = write!(
                self.o,
                r##"<path d="M{:.3} {:.3}L{:.3} {:.3}L{:.3} {:.3}Z" fill="#000"/>"##,
                p[0],
                p[1],
                tx + nx,
                ty + ny,
                tx - nx,
                ty - ny
            );
        }
        let (mx, my) = ((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0);
        if dy.abs() < 1e-9 {
            // 線から離して上に。寸法より文字が長い（両端の補助線が文字を横切る）ときは線の下に
            if label_width(label) + 1.0 < l {
                self.text(mx, my - DIM_GAP, 3.0, "middle", label);
            } else {
                self.text(mx, my + DIM_GAP + 2.2, 3.0, "middle", label);
            }
        } else {
            let _ = write!(
                self.o,
                r#"<text transform="translate({:.2} {my:.2}) rotate(-90)" font-size="3" text-anchor="middle">{}</text>"#,
                mx - DIM_GAP,
                esc(label)
            );
        }
    }
}

/// 表を書く（左上 (x, y)、列の幅 ws、行の高さ h）。1 行目は見出し
fn grid(sh: &mut Sheet, x: f64, y: f64, ws: &[f64], h: f64, rows: &[Vec<String>]) {
    let w: f64 = ws.iter().sum();
    sh.rect(x, y, w, h * rows.len() as f64, 0.35);
    for (i, r) in rows.iter().enumerate() {
        let yy = y + h * i as f64;
        if i > 0 {
            sh.line(x, yy, x + w, yy, if i == 1 { 0.35 } else { 0.13 });
        }
        let mut xx = x;
        for (k, c) in r.iter().enumerate() {
            if k > 0 && i == 0 || (k > 0 && i > 0) {
                sh.line(xx, yy, xx, yy + h, 0.13);
            }
            sh.text(xx + 1.2, yy + h * 0.7, 2.6, "start", c);
            xx += ws.get(k).copied().unwrap_or(0.0);
        }
    }
}

/// 縮尺（図の倍率。1:1・2:1・1:2 などの区切りのよい値）の文字
fn scale_text(k: f64) -> String {
    if k >= 1.0 {
        format!("{}:1", num(k, 3))
    } else {
        format!("1:{}", num(1.0 / k, 3))
    }
}

/// 図に入る区切りのよい縮尺（1・2・2.5・5 × 10^n の中で、幅 w・高さ h の箱に寸法の余白をとって入る最大）
fn fit_scale(len_z: f64, dia: f64, w: f64, h: f64) -> f64 {
    let k = (w / len_z.max(1e-6)).min(h / dia.max(1e-6));
    let p = 10f64.powf(k.log10().floor());
    [10.0, 5.0, 2.5, 2.0, 1.0]
        .iter()
        .map(|m| m * p)
        .find(|&m| m <= k)
        .unwrap_or(p)
}

/// 要素 1 つの図面
#[allow(clippy::too_many_arguments)]
fn sheet(
    s: &System,
    name: &str,
    part: &str,
    a: usize,
    b: usize,
    tol: &ElemTol,
    o: &DrawingOptions,
    notes: &mut Vec<String>,
) -> Result<String> {
    let (wpage, hpage) = (297.0, 210.0);
    let mut sh = Sheet { o: String::new() };
    sh.rect(10.0, 10.0, wpage - 20.0, hpage - 20.0, 0.5);
    let t = s.surfaces[a].t;
    let ra = s.lens_radius(a);
    let rb = s.lens_radius(b);
    let rm = ra.max(rb);
    let (ea, eb) = (s.surfaces[a].semi, s.surfaces[b].semi);
    let glass = s.surfaces[a].mat.name();
    let ca = s.surfaces[a].shape().paraxial_curv();
    let cb = s.surfaces[b].shape().paraxial_curv();
    let r_a = if ca == 0.0 { f64::INFINITY } else { 1.0 / ca };
    let r_b = if cb == 0.0 { f64::INFINITY } else { 1.0 / cb };

    // ---- 断面図（左上の箱）
    let (bx, by, bw, bh) = (18.0, 16.0, 150.0, 100.0);
    // 外形の点（面は機械半径まで。クリア半径の外も面の式のまま）
    let n = 60;
    let za = |y: f64| sag(s, a, y.clamp(-ra, ra));
    let zb = |y: f64| t + sag(s, b, y.clamp(-rb, rb));
    let mut zmin = f64::INFINITY;
    let mut zmax = f64::NEG_INFINITY;
    for i in 0..=n {
        let y = -rm + 2.0 * rm * i as f64 / n as f64;
        for z in [za(y), zb(y)] {
            if z.is_finite() {
                zmin = zmin.min(z);
                zmax = zmax.max(z);
            }
        }
    }
    if !zmin.is_finite() {
        return Err(
            format!("{name}: the surfaces have no sag at the mechanical semi-diameter").into(),
        );
    }
    let k = fit_scale((zmax - zmin) + 0.0, 2.0 * rm, bw - 50.0, bh - 30.0);
    let cx0 = bx + bw / 2.0 - (zmin + zmax) / 2.0 * k;
    let cy0 = by + bh / 2.0;
    let px = |z: f64| cx0 + z * k;
    let py = |y: f64| cy0 - y * k;
    // 外形: 前の面を下から上へ、上の縁、後ろの面を上から下へ、下の縁
    let mut d = String::new();
    for i in 0..=n {
        let y = -rm + 2.0 * rm * i as f64 / n as f64;
        let _ = write!(
            d,
            "{}{:.3} {:.3}",
            if i == 0 { "M" } else { "L" },
            px(za(y)),
            py(y)
        );
    }
    for i in (0..=n).rev() {
        let y = -rm + 2.0 * rm * i as f64 / n as f64;
        let _ = write!(d, "L{:.3} {:.3}", px(zb(y)), py(y));
    }
    d.push('Z');
    let _ = write!(
        sh.o,
        r##"<path d="{d}" fill="#e8f0f8" stroke="#000" stroke-width="0.5"/>"##
    );
    // 光軸（一点鎖線）。右は直径の寸法の文字（px(zmax) + 10 − DIM_GAP から左へ字の高さ分）の手前で止める
    let _ = write!(
        sh.o,
        r##"<path d="M{:.2} {cy0:.2}H{:.2}" stroke="#000" stroke-width="0.18" stroke-dasharray="6 1.5 1 1.5"/>"##,
        px(zmin) - 8.0,
        px(zmax) + 4.0
    );
    // クリア径の印（面の上の短い線）
    for (j, e, zf) in [(a, ea, &za as &dyn Fn(f64) -> f64), (b, eb, &zb)] {
        let _ = j;
        for sg in [1.0, -1.0] {
            let y = sg * e;
            let z = zf(y);
            let _ = write!(
                sh.o,
                r##"<circle cx="{:.2}" cy="{:.2}" r="0.5" fill="#000"/>"##,
                px(z),
                py(y)
            );
        }
    }
    // 寸法: 中心厚（光軸の下）、直径（右）
    let ty = py(-rm) + 8.0;
    sh.line(px(0.0), cy0, px(0.0), ty + 1.5, 0.13);
    sh.line(px(t), cy0, px(t), ty + 1.5, 0.13);
    let tt = match tol.thickness {
        Some(x) => format!("{} ± {}", len(t), num(x, 3)),
        None => len(t),
    };
    sh.dim([px(0.0), ty], [px(t), ty], &tt);
    let dx = px(zmax) + 10.0;
    sh.line(px(zb(rm)), py(rm), dx + 1.5, py(rm), 0.13);
    sh.line(px(zb(-rm)), py(-rm), dx + 1.5, py(-rm), 0.13);
    sh.dim([dx, py(-rm)], [dx, py(rm)], &format!("Ø{}", len(2.0 * rm)));
    // 面の名前（R1・R2）
    sh.text(px(za(rm * 0.6)) - 3.0, py(rm * 0.6), 3.0, "end", "1");
    sh.text(px(zb(rm * 0.6)) + 3.0, py(rm * 0.6), 3.0, "start", "2");
    sh.text(
        bx + 2.0,
        by + bh - 2.0,
        2.6,
        "start",
        &format!("{} {}", tr("Scale"), scale_text(k)),
    );

    // ---- 表（ISO 10110: 左の面・材料・右の面）
    let rtol = |i: usize, r: f64| match tol.radius_rel[i] {
        Some(x) if r.is_finite() => format!(" ± {}", num(x * r.abs(), 3)),
        _ => String::new(),
    };
    let tilt = |i: usize| match tol.tilt[i] {
        Some(x) => format!("4/ {}′", num(x * 60.0, 3)),
        None => "4/".into(),
    };
    let coat = |j: usize| {
        let c = &s.surfaces[j].coat;
        if c.is_empty() {
            String::new()
        } else {
            format!("{}: {c}", tr("Coating"))
        }
    };
    let (nd, vd) = match nd_vd(s, &glass) {
        Some(x) => x,
        None => {
            notes.push(format!("{name}: no catalog data for {glass} (n_d, ν_d)"));
            (f64::NAN, f64::NAN)
        }
    };
    let ndt = match tol.dn {
        Some(x) => format!("n_d {} ± {}", num(nd, 6), num(x, 2)),
        None => format!("n_d {}", num(nd, 6)),
    };
    let vdt = match tol.disp {
        Some(x) => format!("ν_d {} ± {} %", num(vd, 4), num(x * 100.0, 2)),
        None => format!("ν_d {}", num(vd, 4)),
    };
    let rows = vec![
        vec![tr("Left surface"), tr("Material"), tr("Right surface")],
        vec![
            format!("{}{}", radius_text(r_a, true), rtol(0, r_a)),
            glass.clone(),
            format!("{}{}", radius_text(r_b, false), rtol(1, r_b)),
        ],
        vec![
            format!("Ø_e {}", len(2.0 * ea)),
            ndt,
            format!("Ø_e {}", len(2.0 * eb)),
        ],
        vec![tr("Protective chamfer"), vdt, tr("Protective chamfer")],
        vec!["3/".into(), "0/".into(), "3/".into()],
        vec![tilt(0), "1/".into(), tilt(1)],
        vec!["5/".into(), "2/".into(), "5/".into()],
        vec!["6/".into(), String::new(), "6/".into()],
        vec![coat(a), String::new(), coat(b)],
    ];
    grid(&mut sh, 18.0, 122.0, &[56.0, 48.0, 56.0], 6.0, &rows);
    let foot = 122.0 + 6.0 * rows.len() as f64 + 4.5;
    sh.text(
        18.0,
        foot,
        2.4,
        "start",
        &tr("ISO 10110-1:2019. 3/ form, 4/ centering (surface tilt), 5/ imperfections, 6/ laser damage."),
    );
    sh.text(
        18.0,
        foot + 3.6,
        2.4,
        "start",
        &tr("0/ stress birefringence, 1/ bubbles, 2/ inhomogeneity. Blank fields are not specified."),
    );

    // ---- 非球面の式・係数と矢高の表（右上）
    let mut ry = 20.0;
    let rx = 178.0;
    for (i, j) in [a, b].into_iter().enumerate() {
        if !is_asphere(s, j) {
            continue;
        }
        let d = &s.surfaces[j];
        sh.text(
            rx,
            ry,
            3.2,
            "start",
            &format!(
                "{} {} ({})",
                tr("Aspheric surface"),
                i + 1,
                lensbench_core::edit::surf_type_name(d.typ())
            ),
        );
        ry += 4.5;
        if matches!(d.shape(), lensbench_core::shape::Shape::EvenAsphere(_)) {
            sh.text(
                rx,
                ry,
                2.6,
                "start",
                "z = h²/[R(1 + √(1 − (1+k)h²/R²))] + Σ A_2i h^2i",
            );
            ry += 4.0;
            let mut co = vec![
                vec![tr("Term"), tr("Value")],
                vec![
                    "R".into(),
                    num(if ca != 0.0 && i == 0 { r_a } else { r_b }, 8),
                ],
                vec!["k".into(), num(d.k, 8)],
            ];
            for (m, &v) in d.asph().iter().enumerate() {
                if v != 0.0 {
                    co.push(vec![format!("A{}", 2 * m + 2), format!("{v:.6e}")]);
                }
            }
            grid(&mut sh, rx, ry, &[18.0, 38.0], 4.6, &co);
            ry += 4.6 * co.len() as f64 + 3.0;
        } else {
            sh.text(
                rx,
                ry,
                2.6,
                "start",
                &tr("Not an even asphere: the shape is given by the sag table."),
            );
            ry += 4.0;
        }
        // 矢高と最適球（sag-table の最小体積の球）
        let a_ = lensbench_analysis::Analyses::builtin();
        let cx = lensbench_analysis::Cx::new(s);
        let st = a_
            .get("sag-table")
            .ok_or("no analysis sag-table")?
            .run_typed(&cx, &json!({ "surface": j.to_string() }))?;
        let Some(st) = st.get::<lensbench_analysis::defs::SagTableOut>() else {
            continue;
        };
        let pick = 6usize;
        let mut tb = vec![vec![
            "h [mm]".into(),
            "z [mm]".into(),
            format!("Δz {} [µm]", tr("from BFS")),
        ]];
        let nrow = st.y.len();
        for q in 0..=pick {
            let idx = (q * (nrow.saturating_sub(1))) / pick;
            if let (Some(y), Some(z), Some(dz)) =
                (st.y.get(idx), st.sag.get(idx), st.deviation.get(idx))
            {
                tb.push(vec![len(*y), fixed(*z, 5), fixed(dz * 1000.0, 3)]);
            }
        }
        grid(&mut sh, rx, ry, &[18.0, 20.0, 30.0], 4.6, &tb);
        ry += 4.6 * tb.len() as f64 + 3.5;
        sh.text(
            rx,
            ry,
            2.5,
            "start",
            &format!(
                "BFS R {} · {} |Δz| {} µm",
                num(st.bfs_radius, 7),
                tr("max"),
                num(
                    st.deviation.iter().fold(0.0_f64, |m, x| m.max(x.abs())) * 1000.0,
                    4
                )
            ),
        );
        ry += 6.0;
    }

    // ---- 表題欄（右下）
    let title = if o.title.is_empty() {
        s.name.clone()
    } else {
        o.title.clone()
    };
    let (tx, tyb, tw) = (187.0, 160.0, 100.0);
    let tb = vec![
        vec![tr("Element"), name.to_string()],
        vec![tr("Title"), title],
        vec![
            tr("Surfaces"),
            format!(
                "{a}–{b}{}",
                if part.is_empty() {
                    String::new()
                } else {
                    format!(" ({part})")
                }
            ),
        ],
        vec![tr("Date"), o.date.clone()],
        vec![
            tr("Unit"),
            format!("mm · ISO 10110 · lensbench {}", lensbench_core::VERSION),
        ],
    ];
    grid(&mut sh, tx, tyb, &[22.0, tw - 22.0], 7.0, &tb);

    let mut svg = String::new();
    let _ = write!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{wpage}mm" height="{hpage}mm" viewBox="0 0 {wpage} {hpage}" font-family="sans-serif"><rect width="{wpage}" height="{hpage}" fill="white"/>{}</svg>"#,
        sh.o
    );
    Ok(svg)
}

/// 要素（硝材 1 つ）ごとの図面。カタログ品は o.catalog のときだけ
pub fn drawings(
    s: &System,
    parts: &[CatalogPart],
    o: &DrawingOptions,
) -> Result<(Vec<Drawing>, Vec<String>)> {
    let mut notes = Vec::new();
    let els = lensbench_core::elements::split(s)?;
    // 要素: 玉（貼り合わせは硝材ごと）の (前の面, 後ろの面) と名前
    let mut pieces: Vec<(String, usize, usize, String)> = Vec::new();
    for (i, e) in els
        .iter()
        .filter(|e| e.kind == lensbench_core::elements::Kind::Lens)
        .enumerate()
    {
        let nlens = i + 1;
        let last = e.from + e.surfaces.len().saturating_sub(1);
        let unit = s
            .units
            .iter()
            .filter(|u| u.spans.iter().any(|r| r[0] <= e.from && last <= r[1]))
            .min_by_key(|u| u.spans.iter().map(|r| r[1] - r[0]).sum::<usize>())
            .map(|u| u.name.clone())
            .unwrap_or_else(|| format!("L{nlens}"));
        let n = e.surfaces.len().saturating_sub(1);
        for k in 0..n {
            let a = e.from + k;
            let part = parts
                .iter()
                .find(|p| p.spans.iter().any(|r| r[0] <= a && a < r[1]))
                .map(|p| format!("{} {}", p.vendor, p.part))
                .unwrap_or_default();
            let name = if n > 1 {
                format!("{unit}{}", (b'a' + (k as u8).min(25)) as char)
            } else {
                unit.clone()
            };
            pieces.push((name, a, a + 1, part));
        }
    }
    let keep: Vec<_> = pieces
        .into_iter()
        .filter(|(n, _, _, p)| {
            (o.catalog || p.is_empty()) && (o.only.is_empty() || o.only.contains(n))
        })
        .collect();
    let spans: Vec<(usize, usize)> = keep.iter().map(|x| (x.1, x.2)).collect();
    let tols = element_tols(s, o, &spans)?;
    let mut out = Vec::new();
    for ((name, a, b, part), tol) in keep.into_iter().zip(tols) {
        let svg = sheet(s, &name, &part, a, b, &tol, o, &mut notes)?;
        out.push(Drawing {
            name,
            first: a,
            last: b,
            part,
            svg,
        });
    }
    Ok((out, notes))
}

/// 図面を 1 つの HTML に（1 枚ごとに A4 横のページ）
pub fn drawings_html(title: &str, v: &[Drawing]) -> String {
    let mut body = String::new();
    for d in v {
        let _ = write!(body, r#"<section class="sheet">{}</section>"#, d.svg);
    }
    format!(
        "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n<style>\nbody {{ margin: 0; background: #888; }}\n.sheet {{ background: #fff; margin: 12px auto; width: min(297mm, 100% - 24px); }}\n.sheet svg {{ display: block; width: 100%; height: auto; }}\n@page {{ size: A4 landscape; margin: 0; }}\n@media print {{ body {{ background: #fff; }} .sheet {{ margin: 0; width: 297mm; break-after: page; }} }}\n</style>\n</head>\n<body>\n{body}\n</body>\n</html>\n",
        esc(title)
    )
}

/// 図面を書く: .html は全部を 1 つに（1 枚ごとに A4 横のページ）、.svg は 1 枚ならそのまま、2 枚以上なら
/// `<名前>-<要素>.svg` に 1 枚ずつ。書いたファイルを返す
pub fn write_drawings(
    path: &std::path::Path,
    title: &str,
    v: &[Drawing],
) -> Result<Vec<std::path::PathBuf>> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let write = |p: &std::path::Path, b: &str| -> Result<()> {
        lensbench_core::vfs::write(p, b.as_bytes())
            .map_err(|e| format!("{}: {e}", p.display()).into())
    };
    match ext.as_str() {
        "html" | "htm" => {
            write(path, &drawings_html(title, v))?;
            Ok(vec![path.to_path_buf()])
        }
        "svg" if v.len() == 1 => {
            write(path, &v[0].svg)?;
            Ok(vec![path.to_path_buf()])
        }
        "svg" => {
            let stem = path
                .file_stem()
                .map(|x| x.to_string_lossy().into_owned())
                .unwrap_or_default();
            let mut out = Vec::new();
            for d in v {
                let safe: String = d
                    .name
                    .chars()
                    .map(|c| {
                        if c.is_alphanumeric() || c == '-' || c == '_' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                let p = path.with_file_name(format!("{stem}-{safe}.svg"));
                write(&p, &d.svg)?;
                out.push(p);
            }
            Ok(out)
        }
        _ => Err(format!("{}: the extension must be html or svg", path.display()).into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_are_round() {
        assert_eq!(fit_scale(10.0, 20.0, 100.0, 70.0), 2.5);
        assert_eq!(fit_scale(100.0, 200.0, 100.0, 70.0), 0.25);
        assert_eq!(scale_text(2.5), "2.5:1");
        assert_eq!(scale_text(0.25), "1:4");
        assert_eq!(radius_text(23.6, true), "R 23.6 CX");
        assert_eq!(radius_text(-19.1, false), "R 19.1 CX");
        assert_eq!(radius_text(-360.0, true), "R 360 CC");
        assert_eq!(radius_text(f64::INFINITY, true), "R ∞");
    }

    fn a0() -> System {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let opt = lensbench_formats::zmx::LoadOptions {
            catalog_dirs: vec![root.join("tests/glass")],
            ..Default::default()
        };
        lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap()
    }

    #[test]
    fn asphere_gets_the_equation_and_the_sag_table() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let opt = lensbench_formats::zmx::LoadOptions {
            catalog_dirs: vec![root.join("tests/glass")],
            ..Default::default()
        };
        let s =
            lensbench_formats::zmx::load_with(&root.join("tests/projects/P0/template.zmx"), &opt)
                .unwrap();
        let (v, notes) = drawings(&s, &[], &DrawingOptions::default()).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        let d = v
            .iter()
            .find(|d| d.svg.contains("EVENASPH"))
            .expect("an asphere sheet");
        assert!(
            d.svg.contains("A4") && d.svg.contains("1.000000e-6"),
            "coefficients"
        );
        assert!(d.svg.contains("BFS R"), "best-fit sphere");
        // 貼り合わせ（面 3–4 の F2 と前の N-BK7 は空気をはさむ）でない単玉は a・b を付けない
        assert!(
            v.iter().all(|d| !d.name.ends_with('a')),
            "{:?}",
            v.iter().map(|d| &d.name).collect::<Vec<_>>()
        );
    }

    #[test]
    fn one_sheet_per_element_with_tolerances() {
        let s = a0();
        let (v, notes) = drawings(&s, &[], &DrawingOptions::default()).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(v.len(), 3);
        assert_eq!((v[0].first, v[0].last), (1, 2));
        assert!(v[0].svg.contains("R 23.6 CX") && v[0].svg.contains("N-SK16"));
        assert!(
            !v[0].svg.contains(" ± "),
            "no tolerance fields without a spec"
        );
        let o = DrawingOptions {
            tolerance: Some(json!({ "preset": "precision" })),
            ..Default::default()
        };
        let (v, _) = drawings(&s, &[], &o).unwrap();
        // 精密の組: 曲率半径 ±0.1%、中心厚 ±0.05 mm、くさび 1′
        assert!(v[0].svg.contains("R 23.6 CX ± 0.0236"), "radius");
        assert!(v[0].svg.contains("3.5 ± 0.05"), "thickness");
        assert!(v[0].svg.contains("4/ 1′"), "wedge on the back surface");
        // カタログ品は既定で描かない
        let parts = vec![CatalogPart {
            id: "L1".into(),
            vendor: "LB".into(),
            part: "X".into(),
            reversed: false,
            spans: vec![[1, 2]],
        }];
        let (v, _) = drawings(&s, &parts, &DrawingOptions::default()).unwrap();
        assert_eq!(v.len(), 2);
        let h = drawings_html("t", &v);
        assert_eq!(h.matches("<section").count(), 2);
    }
}
