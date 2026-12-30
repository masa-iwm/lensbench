//! 要素の図面（ISO 10110 の書き方）: ガラス 1 つの要素ごとに、断面図と寸法、表（左の面・材料・右の面）、球面でない面の
//! 式と係数・矢高の表、表題欄を A4 横の SVG に描く。1 枚に入らない面の形は続きの紙に書く。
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

mod shape_spec;

use shape_spec::{base_curvs, radius, shape_spec, SagRows, ShapeSpec};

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

/// 要素 1 つの図面
#[derive(Debug, Clone)]
pub struct Drawing {
    /// 要素の名前（玉・群の名前、貼り合わせの要素は a・b … を付ける）
    pub name: String,
    /// 面の範囲（前の面・後ろの面）
    pub first: usize,
    pub last: usize,
    /// カタログ品（メーカー 型番）。特注は空
    pub part: String,
    /// 紙ごとの SVG（1 枚目が断面図と表、入らない面の形があれば続きの紙）
    pub sheets: Vec<String>,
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
    let mut m = lensbench_design::tolerance::read_spec(v)?;
    // 図面に書くのは要素の公差だけ（動きに沿った評価の設定は要らない）
    m.along = None;
    let ms =
        lensbench_design::tolerance::spec_from_read(m, vec![s.clone()], &o.vendors, &o.reversed)?;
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

/// ガラスの n_d・ν_d（20 °C・1 atm、カタログの式）。カタログに無ければ None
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

/// 面 j の形がある半径（r まで。半球を超える半径なら形の縁まで）。その外の外形は縁の高さの平らな面として描く
fn shape_radius(s: &System, j: usize, r: f64) -> f64 {
    if sag(s, j, r).is_finite() {
        return r;
    }
    let (mut lo, mut hi) = (0.0, r);
    for _ in 0..60 {
        let m = 0.5 * (lo + hi);
        if sag(s, j, m).is_finite() {
            lo = m;
        } else {
            hi = m;
        }
    }
    lo
}

/// 曲率半径の文字（凸・凹は光の進む向きの面の向き: 前の面は R > 0 が凸、後ろの面は R < 0 が凸）
#[doc(hidden)]
pub fn radius_text(r: f64, front: bool) -> String {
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
#[doc(hidden)]
pub fn scale_text(k: f64) -> String {
    if k >= 1.0 {
        format!("{}:1", num(k, 3))
    } else {
        format!("1:{}", num(1.0 / k, 3))
    }
}

/// 図に入る区切りのよい縮尺（1・2・2.5・5 × 10^n の中で、幅 w・高さ h の箱に寸法の余白をとって入る最大）
#[doc(hidden)]
pub fn fit_scale(len_z: f64, dia: f64, w: f64, h: f64) -> f64 {
    let k = (w / len_z.max(1e-6)).min(h / dia.max(1e-6));
    let p = 10f64.powf(k.log10().floor());
    [10.0, 5.0, 2.5, 2.0, 1.0]
        .iter()
        .map(|m| m * p)
        .find(|&m| m <= k)
        .unwrap_or(p)
}

/// 紙の大きさ（A4 横）[mm]
const WPAGE: f64 = 297.0;
const HPAGE: f64 = 210.0;
/// 1 枚目の面の形の欄: 左端・幅と、下端（表題欄の上）
const SHAPE_X: f64 = 178.0;
const SHAPE_W: f64 = 109.0;
const SHAPE_END: f64 = 157.0;
/// 「形は続きの紙」の 1 行の高さ
const REF_LINE: f64 = 5.0;
/// 式の 1 行と表の行の高さ
const EQ_LINE: f64 = 4.0;
const ROW: f64 = 4.6;
/// 係数の表の列の幅（1 枚目・続きの紙）と矢高の表の列の幅
const TERM_W: [f64; 2] = [16.0, 28.0];
const TERM_W_WIDE: [f64; 2] = [23.0, 27.0];
const SAG_W: [f64; 3] = [14.0, 18.0, 30.0];
const SEC_W: [f64; 3] = [18.0, 22.0, 22.0];

/// 球面でない面 1 つの形の欄（題・式・係数の表と、その右に矢高の表）
struct ShapeBlock {
    spec: ShapeSpec,
    /// 矢高の表（見出しの行から。空は書かない）と列の幅、下の 1 行
    sag: Vec<Vec<String>>,
    sag_w: [f64; 3],
    foot: String,
}

impl ShapeBlock {
    /// 面 j の欄。矢高の表が作れなければ注意を足して省く
    fn new(
        s: &System,
        name: &str,
        j: usize,
        spec: ShapeSpec,
        notes: &mut Vec<String>,
    ) -> Result<ShapeBlock> {
        let mut bl = ShapeBlock {
            sag: Vec::new(),
            sag_w: SEC_W,
            foot: String::new(),
            spec,
        };
        let d = &s.surfaces[j];
        match bl.spec.rows {
            SagRows::None => {}
            SagRows::Sections { signed } => {
                bl.sag
                    .push(vec!["h [mm]".into(), "z(h, 0)".into(), "z(0, h)".into()]);
                let (from, n) = if signed { (-4, 4) } else { (0, 6) };
                for q in from..=n {
                    let h = d.semi * q as f64 / n as f64;
                    let z = |x: f64, y: f64| match lensbench_core::freeform::sag_xy(d, x, y).0 {
                        z if z.is_finite() => fixed(z, 5),
                        _ => "—".into(),
                    };
                    bl.sag.push(vec![len(h), z(h, 0.0), z(0.0, h)]);
                }
                bl.foot = tr("The section drawing is the y–z plane.");
            }
            SagRows::Radial => {
                // 矢高と最適球（sag-table の最小体積の球）
                let all = lensbench_analysis::Analyses::builtin();
                let cx = lensbench_analysis::Cx::new(s);
                let st = match all
                    .get("sag-table")
                    .ok_or("no analysis sag-table")?
                    .run_typed(&cx, &json!({ "surface": j.to_string() }))
                {
                    Ok(st) => st,
                    // 形がクリア半径まで無い面など。式と係数は書ける
                    Err(e) => {
                        notes.push(format!("{name}: no sag table for surface {j}: {e}"));
                        return Ok(bl);
                    }
                };
                let Some(st) = st.get::<lensbench_analysis::defs::SagTableOut>() else {
                    return Ok(bl);
                };
                bl.sag_w = SAG_W;
                bl.sag.push(vec![
                    "h [mm]".into(),
                    "z [mm]".into(),
                    format!("Δz {} [µm]", tr("from BFS")),
                ]);
                let pick = 6usize;
                for q in 0..=pick {
                    let i = q * st.y.len().saturating_sub(1) / pick;
                    if let (Some(y), Some(z), Some(dz)) =
                        (st.y.get(i), st.sag.get(i), st.deviation.get(i))
                    {
                        bl.sag
                            .push(vec![len(*y), fixed(*z, 5), fixed(dz * 1000.0, 3)]);
                    }
                }
                bl.foot = format!(
                    "BFS R {} · {} |Δz| {} µm",
                    num(st.bfs_radius, 7),
                    tr("max"),
                    num(
                        st.deviation.iter().fold(0.0_f64, |m, x| m.max(x.abs())) * 1000.0,
                        4
                    )
                );
            }
        }
        Ok(bl)
    }

    /// 係数の表の行の数（見出しを含む。係数が無ければ 0）
    fn term_rows(&self) -> usize {
        match self.spec.terms.len() {
            0 => 0,
            n => n + 1,
        }
    }

    /// 1 枚目の欄の高さ
    fn height(&self) -> f64 {
        4.5 + EQ_LINE * self.spec.lines.len() as f64
            + ROW * self.term_rows().max(self.sag.len()) as f64
            + 9.5
    }

    /// 1 枚目の欄（高さ h）に入るか（式と係数の名前の幅も）
    fn fits(&self, h: f64) -> bool {
        // 字の大きさ 2.6 の幅
        let w = |t: &str| label_width(t) * 2.6 / 3.0;
        self.height() <= h
            && self.spec.lines.iter().all(|t| w(t) <= SHAPE_W)
            && self.spec.terms.iter().all(|t| w(&t[0]) <= TERM_W[0] - 1.2)
    }

    /// 題と式。次の y を返す
    fn head(&self, sh: &mut Sheet, x: f64, mut y: f64, title: &str) -> f64 {
        sh.text(x, y, 3.2, "start", title);
        y += 4.5;
        for t in &self.spec.lines {
            sh.text(x, y, 2.6, "start", t);
            y += EQ_LINE;
        }
        y - 1.5
    }

    /// 矢高の表と下の 1 行（右端を欄の右端に）
    fn draw_sag(&self, sh: &mut Sheet, y: f64) {
        if self.sag.is_empty() {
            return;
        }
        let x = SHAPE_X + SHAPE_W - self.sag_w.iter().sum::<f64>();
        grid(sh, x, y, &self.sag_w, ROW, &self.sag);
        let yy = y + ROW * self.sag.len() as f64 + 3.5;
        sh.text(x, yy, 2.5, "start", &self.foot);
    }

    /// 係数の表（見出しつき）
    fn draw_terms(sh: &mut Sheet, x: f64, y: f64, w: &[f64; 2], t: &[[String; 2]]) {
        if t.is_empty() {
            return;
        }
        let mut rows = vec![vec![tr("Term"), tr("Value")]];
        rows.extend(t.iter().map(|r| r.to_vec()));
        grid(sh, x, y, w, ROW, &rows);
    }

    /// 1 枚目の欄に描く。次の y を返す
    fn draw_beside(&self, sh: &mut Sheet, y: f64) -> f64 {
        let y1 = self.head(sh, SHAPE_X, y, &self.spec.title);
        Self::draw_terms(sh, SHAPE_X, y1, &TERM_W, &self.spec.terms);
        self.draw_sag(sh, y1);
        y + self.height()
    }

    /// 続きの紙に描く（係数は 4 列、入らなければ次の紙へ）
    fn draw_sheets(&self, out: &mut Vec<Sheet>) {
        let mut left = &self.spec.terms[..];
        let mut first = true;
        while first || !left.is_empty() {
            let mut sh = Sheet { o: String::new() };
            let y = self.head(&mut sh, 18.0, 20.0, &self.spec.title);
            let per = (((SHAPE_END - y) / ROW) as usize).saturating_sub(1).max(1);
            for q in 0..4 {
                let (now, later) = left.split_at(per.min(left.len()));
                let x = 18.0 + 52.0 * q as f64;
                Self::draw_terms(&mut sh, x, y, &TERM_W_WIDE, now);
                left = later;
            }
            if first {
                self.draw_sag(&mut sh, y);
            }
            first = false;
            out.push(sh);
        }
    }
}

/// 要素 1 つの図面（紙ごとの SVG）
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
) -> Result<Vec<String>> {
    let mut sh = Sheet { o: String::new() };
    let t = s.surfaces[a].t;
    let ra = s.lens_radius(a);
    let rb = s.lens_radius(b);
    let rm = ra.max(rb);
    let (ea, eb) = (s.surfaces[a].semi, s.surfaces[b].semi);
    let glass = s.surfaces[a].mat.name();
    let (ca, xa) = base_curvs(&s.surfaces[a]);
    let (cb, xb) = base_curvs(&s.surfaces[b]);
    let (r_a, r_b) = (radius(ca), radius(cb));
    let specs = [shape_spec(&s.surfaces[a], 1), shape_spec(&s.surfaces[b], 2)];

    // ---- 断面図（左上の箱）
    let (bx, by, bw, bh) = (18.0, 16.0, 150.0, 100.0);
    // 外形の点（面は機械半径まで。クリア半径の外も面の式のまま）
    let n = 60;
    let (za_r, zb_r) = (shape_radius(s, a, ra), shape_radius(s, b, rb));
    let za = |y: f64| sag(s, a, y.clamp(-za_r, za_r));
    let zb = |y: f64| t + sag(s, b, y.clamp(-zb_r, zb_r));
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
    // R の欄: 球面でない面は、R だけの面と読まれないよう印を付ける。x の断面を別に持つ面は R_x の行も
    let rcell = |i: usize, r: f64, x: Option<f64>| {
        let t = radius_text(r, i == 0);
        let t = match x {
            Some(_) => t.replacen('R', "R_y", 1),
            None => t,
        };
        let mark = match &specs[i] {
            None => String::new(),
            Some(p) if p.rows == SagRows::Radial => " ASPH".into(),
            Some(_) => format!(", {}", tr("see the shape")),
        };
        format!("{t}{}{mark}", rtol(i, r))
    };
    let mut rows = vec![
        vec![tr("Left surface"), tr("Material"), tr("Right surface")],
        vec![rcell(0, r_a, xa), glass.clone(), rcell(1, r_b, xb)],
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
    if xa.is_some() || xb.is_some() {
        let x = |i: usize, c: Option<f64>| match c {
            Some(c) => radius_text(radius(c), i == 0).replacen('R', "R_x", 1),
            None => String::new(),
        };
        rows.insert(2, vec![x(0, xa), String::new(), x(1, xb)]);
    }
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

    // ---- 球面でない面の式・係数と矢高の表（右上。入らない面は続きの紙に）
    let mut blocks = Vec::new();
    for (j, spec) in [a, b].into_iter().zip(specs) {
        let Some(spec) = spec else { continue };
        if spec.partial {
            let typ = lensbench_core::edit::surf_type_name(s.surfaces[j].typ());
            notes.push(format!(
                "{name}: the drawing doesn't give the whole shape of surface {j} ({typ})"
            ));
        }
        blocks.push(ShapeBlock::new(s, name, j, spec, notes)?);
    }
    let mut more: Vec<Sheet> = Vec::new();
    let mut y = 20.0;
    for (i, bl) in blocks.iter().enumerate() {
        // 後の面の「続きの紙」の 1 行の分は残す
        let rest = REF_LINE * (blocks.len() - i - 1) as f64;
        if bl.fits(SHAPE_END - rest - y) {
            y = bl.draw_beside(&mut sh, y);
        } else {
            let t = format!("{}: {} {}", bl.spec.title, tr("sheet"), more.len() + 2);
            sh.text(SHAPE_X, y, 3.2, "start", &t);
            y += REF_LINE;
            bl.draw_sheets(&mut more);
        }
    }

    // ---- 枠と表題欄（右下）
    let title = if o.title.is_empty() {
        s.name.clone()
    } else {
        o.title.clone()
    };
    let total = 1 + more.len();
    let mut out = Vec::new();
    for (i, mut sh) in std::iter::once(sh).chain(more).enumerate() {
        let shown = if total > 1 {
            format!("{name} ({}/{total})", i + 1)
        } else {
            name.to_string()
        };
        let tb = vec![
            vec![tr("Element"), shown],
            vec![tr("Title"), title.clone()],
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
        grid(&mut sh, 187.0, 160.0, &[22.0, 78.0], 7.0, &tb);
        sh.rect(10.0, 10.0, WPAGE - 20.0, HPAGE - 20.0, 0.5);
        out.push(format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{WPAGE}mm" height="{HPAGE}mm" viewBox="0 0 {WPAGE} {HPAGE}" font-family="sans-serif"><rect width="{WPAGE}" height="{HPAGE}" fill="white"/>{}</svg>"#,
            sh.o
        ));
    }
    Ok(out)
}

/// 面 a・b の間のガラスを 1 つの玉として図面に書けない理由（書けるなら None）。図面は 2 つの面の軸がそろい、
/// 間が 1 つのガラスの玉だけを表す
fn undrawable(s: &System, a: usize, b: usize) -> Option<&'static str> {
    use lensbench_core::surface::After;
    let (da, db) = (&s.surfaces[a], &s.surfaces[b]);
    if da.is_mirror() {
        return Some("the glass after a mirror surface");
    }
    let moved = |t: &lensbench_core::surface::Tilt| t.d.iter().any(|&v| v != 0.0);
    // 前の面の後ろで座標が動く（前の変換を戻すのも含む）か、後ろの面の前で動く
    let after = match &da.after {
        After::None => false,
        After::Reverse => da.before.as_ref().is_some_and(moved),
        After::Tilt(t) => moved(t),
    };
    if db.is_coord_break() || after || db.before.as_ref().is_some_and(moved) {
        return Some("a tilt or decenter between its surfaces");
    }
    None
}

/// ミラーの後（光が −z へ進み、厚さが負）の面 a・b の玉を、光が +z へ進む向きに書き直した系。同じ玉を y 軸のまわりに
/// 180° 回した座標で見るので、z と x の符号が変わる（z だけ変えると、x について対称でない面が鏡像の別の物になる）
fn facing_forward(s: &System, a: usize, b: usize) -> Result<System> {
    let mut s = s.clone();
    s.edit_raw(|p| {
        for j in [a, b] {
            p.surfaces[j].flip_z()?;
            p.surfaces[j].mirror_x()?;
        }
        p.surfaces[a].t = -p.surfaces[a].t;
        Ok(())
    })?;
    Ok(s)
}

/// 面の誤差を外した系（誤差の入った面が無ければ None）。外した面は notes に書く
fn without_figure_errors(s: &System, notes: &mut Vec<String>) -> Result<Option<System>> {
    let on: Vec<String> = s
        .surfaces
        .iter()
        .enumerate()
        .filter(|(_, d)| d.figure_error.as_ref().is_some_and(|e| e.on()))
        .map(|(j, _)| j.to_string())
        .collect();
    if on.is_empty() {
        return Ok(None);
    }
    let on = on.join(", ");
    notes.push(format!(
        "the drawings show the design shape without the figure error (surfaces {on})"
    ));
    let mut rx = s.clone().into_prescription();
    for d in &mut rx.surfaces {
        d.figure_error = None;
    }
    Ok(Some(rx.build_raw()?))
}

/// 要素（ガラス 1 つ）ごとの図面。カタログ品は o.catalog のときだけ
pub fn drawings(
    s: &System,
    parts: &[CatalogPart],
    o: &DrawingOptions,
) -> Result<(Vec<Drawing>, Vec<String>)> {
    let mut notes = Vec::new();
    // 図面は設計の形で書く（面の誤差は作った物の形で、図面の指示ではない）
    let design = without_figure_errors(s, &mut notes)?;
    let s = design.as_ref().unwrap_or(s);
    let els = lensbench_core::elements::split(s)?;
    // 要素: 玉（貼り合わせはガラスごと）の (前の面, 後ろの面) と名前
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
    // 座標ブレークの後のガラスは、その前の面からの 1 つとして断る（2 度は言わない）
    let keep: Vec<_> = keep
        .into_iter()
        .filter(|&(ref name, a, b, _)| match undrawable(s, a, b) {
            _ if s.surfaces[a].is_coord_break() => false,
            Some(why) => {
                notes.push(format!("{name}: not drawn (surfaces {a}–{b}): {why}"));
                false
            }
            None => true,
        })
        .collect();
    let spans: Vec<(usize, usize)> = keep.iter().map(|x| (x.1, x.2)).collect();
    let tols = element_tols(s, o, &spans)?;
    let mut out = Vec::new();
    for ((name, a, b, part), tol) in keep.into_iter().zip(tols) {
        let turned = if s.surfaces[a].t < 0.0 {
            match facing_forward(s, a, b) {
                Ok(t) => Some(t),
                // 裏返しに対応しない利用者定義の面
                Err(e) => {
                    notes.push(format!("{name}: not drawn (surfaces {a}–{b}): {e}"));
                    continue;
                }
            }
        } else {
            None
        };
        let s = turned.as_ref().unwrap_or(s);
        let sheets = sheet(s, &name, &part, a, b, &tol, o, &mut notes)?;
        out.push(Drawing {
            name,
            first: a,
            last: b,
            part,
            sheets,
        });
    }
    Ok((out, notes))
}

/// 描く要素が無いときの誤りの文: 断った理由があればそれを、無ければ none
pub fn nothing_drawn(notes: &[String], none: &str) -> String {
    if notes.is_empty() {
        none.into()
    } else {
        let v: Vec<String> = notes.iter().map(|n| tr(n)).collect();
        v.join("\n")
    }
}

/// 図面を 1 つの HTML に（1 枚ごとに A4 横のページ）
pub fn drawings_html(title: &str, v: &[Drawing]) -> String {
    let mut body = String::new();
    for svg in v.iter().flat_map(|d| &d.sheets) {
        let _ = write!(body, r#"<section class="sheet">{svg}</section>"#);
    }
    format!(
        "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n<style>\nbody {{ margin: 0; background: #888; }}\n.sheet {{ background: #fff; margin: 12px auto; width: min(297mm, 100% - 24px); }}\n.sheet svg {{ display: block; width: 100%; height: auto; }}\n@page {{ size: A4 landscape; margin: 0; }}\n@media print {{ body {{ background: #fff; }} .sheet {{ margin: 0; width: 297mm; break-after: page; }} }}\n</style>\n</head>\n<body>\n{body}\n</body>\n</html>\n",
        esc(title)
    )
}

/// 図面を書く: .html は全部を 1 つに（1 枚ごとに A4 横のページ）、.svg は 1 枚ならそのまま、2 枚以上なら
/// `<名前>-<要素>.svg`（続きの紙は `<名前>-<要素>-sheet2.svg` …）に 1 枚ずつ。書いたファイルを返す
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
            .map_err(lensbench_core::Error::io_at(p.display()))
    };
    match ext.as_str() {
        "html" | "htm" => {
            write(path, &drawings_html(title, v))?;
            Ok(vec![path.to_path_buf()])
        }
        "svg" if v.len() == 1 && v[0].sheets.len() == 1 => {
            write(path, &v[0].sheets[0])?;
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
                for (i, svg) in d.sheets.iter().enumerate() {
                    let more = match i {
                        0 => String::new(),
                        _ => format!("-sheet{}", i + 1),
                    };
                    let p = path.with_file_name(format!("{stem}-{safe}{more}.svg"));
                    write(&p, svg)?;
                    out.push(p);
                }
            }
            Ok(out)
        }
        _ => Err(format!("{}: the extension must be html or svg", path.display()).into()),
    }
}
