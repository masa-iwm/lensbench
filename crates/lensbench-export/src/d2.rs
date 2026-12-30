//! 2D の書き出し（SVG・PNG・DXF）: 場面を大域の yz 面（または xz 面）へ投影した断面図。
//!
//! 横軸は大域 z（光軸）、縦軸は大域 y（`Plane::XZ` なら x）。単位は mm。

use std::io::Write;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use lensbench_core::math::V3;

use crate::notes::Text;
use crate::scene::{solid_sections, PlateKind, Scene, SolidKind};
use crate::{dash, palette, Rgb};

/// 検出器のセンサの外形の色（2D の線・3D の網）
pub const SENSOR: Rgb = Rgb(200, 80, 30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plane {
    YZ,
    XZ,
}

impl std::str::FromStr for Plane {
    type Err = String;
    fn from_str(s: &str) -> Result<Plane, String> {
        match s.to_ascii_lowercase().as_str() {
            "yz" => Ok(Plane::YZ),
            "xz" => Ok(Plane::XZ),
            _ => Err(format!("projection plane {s} must be yz or xz")),
        }
    }
}

/// 光線の色の付け方
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorBy {
    Field,
    Wave,
    /// 重ね描きの構成（[`crate::scene::overlay`]）
    Config,
}

impl std::str::FromStr for ColorBy {
    type Err = String;
    fn from_str(s: &str) -> Result<ColorBy, String> {
        match s.to_ascii_lowercase().as_str() {
            "field" => Ok(ColorBy::Field),
            "wave" => Ok(ColorBy::Wave),
            "cfg" | "config" => Ok(ColorBy::Config),
            _ => Err(format!("color by {s} must be field, wave or cfg")),
        }
    }
}

/// 図の地（SVG と PNG。DXF に地は無い）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Background {
    #[default]
    White,
    /// 地を塗らず、ガラスの塗りも透かす。白の上に重ねると [`Background::White`] と同じ見た目
    Transparent,
}

impl std::str::FromStr for Background {
    type Err = String;
    fn from_str(s: &str) -> Result<Background, String> {
        match s.to_ascii_lowercase().as_str() {
            "white" => Ok(Background::White),
            "transparent" => Ok(Background::Transparent),
            _ => Err(format!("background {s} must be white or transparent")),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Options2D {
    pub plane: Plane,
    pub color: ColorBy,
    /// PNG の横幅 [px]（SVG の width 属性にも使う）
    pub width: u32,
    /// 面の線の分割数
    pub segments: usize,
    /// 注記（品の名前・型番、空気の間隔・全長の寸法。None で書かない）
    pub notes: Option<crate::notes::Notes>,
    pub background: Background,
}

impl Default for Options2D {
    fn default() -> Self {
        Options2D {
            plane: Plane::YZ,
            color: ColorBy::Field,
            width: 1600,
            segments: 64,
            notes: None,
            background: Background::White,
        }
    }
}

/// 図の要素の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Lens,
    Mirror,
    Surface,
    /// 機構部品
    Mech,
    Rays,
    /// 注記（引き出し線・寸法線と文字）
    Notes,
}

impl Layer {
    pub fn name(self) -> &'static str {
        match self {
            Layer::Lens => "LENS",
            Layer::Mirror => "MIRROR",
            Layer::Surface => "SURFACE",
            Layer::Mech => "MECH",
            Layer::Rays => "RAYS",
            Layer::Notes => "NOTES",
        }
    }
}

/// 2D の図形（座標は [横, 縦] mm）
#[derive(Debug, Clone)]
pub struct Shape {
    pub layer: Layer,
    pub pts: Vec<[f64; 2]>,
    pub closed: bool,
    pub fill: Option<Rgb>,
    pub stroke: Rgb,
    /// 線の太さ [px]
    pub width: f64,
    /// 破線・点線の [線の長さ, 間の長さ]（px。None は実線）
    pub dash: Option<[f64; 2]>,
    pub name: String,
    /// 玉・鏡・面の形の系の面の範囲 [最初, 最後]（注記の引き出し線の先を探す）。ほかは None
    pub surfs: Option<[usize; 2]>,
}

/// 絞りの印の線の長さ（絞りの半径との比）
const STOP_MARK: f64 = 0.3;

/// 場面を投影した図形の並び（塗りつぶしを先、光線を後）
pub fn shapes(sc: &Scene, o: &Options2D) -> Vec<Shape> {
    let pr = |p: V3| -> [f64; 2] {
        match o.plane {
            Plane::YZ => [p[2], p[1]],
            Plane::XZ => [p[2], p[0]],
        }
    };
    let n = o.segments.max(4);
    let black = Rgb(0, 0, 0);
    let mut v = Vec::new();
    for sd in &sc.solids {
        let (layer, fill) = match sd.kind {
            SolidKind::Glass => (Layer::Lens, Rgb(205, 228, 248)),
            SolidKind::Mirror => (Layer::Mirror, Rgb(190, 190, 196)),
        };
        // 穴あきの鏡は穴で分かれた多角形
        for pts in solid_sections(sd, n, o.plane == Plane::XZ) {
            v.push(Shape {
                layer,
                pts: pts.into_iter().map(pr).collect(),
                closed: true,
                fill: Some(fill),
                stroke: black,
                width: 1.2,
                dash: None,
                name: sd.name.clone(),
                surfs: Some([sd.front.surf, sd.back.surf]),
            });
        }
    }
    for m in &sc.mechs {
        for q in m.section(o.plane == Plane::XZ) {
            v.push(Shape {
                layer: Layer::Mech,
                pts: q.into_iter().map(pr).collect(),
                closed: true,
                fill: Some(Rgb(214, 204, 188)),
                stroke: Rgb(110, 96, 80),
                width: 1.0,
                dash: None,
                name: m.name.clone(),
                surfs: None,
            });
        }
    }
    for p in &sc.plates {
        let pts = p.section(o.plane == Plane::XZ, n);
        v.push(Shape {
            layer: Layer::Surface,
            pts: pts.into_iter().map(pr).collect(),
            closed: false,
            fill: None,
            stroke: match p.kind {
                PlateKind::Paraxial => Rgb(90, 90, 90),
                PlateKind::Sensor | PlateKind::Evaluation => SENSOR,
                PlateKind::Image | PlateKind::Object => black,
            },
            width: if p.kind == PlateKind::Sensor {
                2.4
            } else {
                1.2
            },
            dash: (p.kind == PlateKind::Evaluation).then_some([6.0, 4.0]),
            name: p.name.clone(),
            surfs: Some([p.face.surf, p.face.surf]),
        });
    }
    // 絞りは、開いた所の両側の短い線（画面の図と同じ）
    for f in sc.stops.iter().filter(|f| f.semi > 0.0) {
        for sgn in [1.0, -1.0] {
            let end = |k: f64| {
                let y = sgn * k * f.semi;
                pr(match o.plane {
                    Plane::YZ => f.point(0.0, y),
                    Plane::XZ => f.point(y, 0.0),
                })
            };
            v.push(Shape {
                layer: Layer::Surface,
                pts: vec![end(1.0), end(1.0 + STOP_MARK)],
                closed: false,
                fill: None,
                stroke: Rgb(90, 90, 90),
                width: 2.4,
                dash: None,
                name: "STO".into(),
                surfs: Some([f.surf, f.surf]),
            });
        }
    }
    for r in &sc.rays {
        if r.points.len() < 2 {
            continue;
        }
        let i = match o.color {
            ColorBy::Field => r.field,
            ColorBy::Wave => r.wave,
            ColorBy::Config => r.cfg,
        };
        let c = palette(i);
        // 機構部品に切られた後ろは薄く
        let (solid, faint) = r.split_faint();
        for (pts, stroke) in [(solid, c), (faint, c.faint(crate::scene::FAINT))] {
            if pts.len() < 2 {
                continue;
            }
            v.push(Shape {
                layer: Layer::Rays,
                pts: pts.iter().map(|&p| pr(p)).collect(),
                closed: false,
                fill: None,
                stroke,
                width: 1.0,
                dash: dash(i),
                name: ray_name(sc, r),
                surfs: None,
            });
        }
    }
    v
}

/// 光線の名前（重ね描きなら頭に構成の名前）
pub(crate) fn ray_name(sc: &Scene, r: &crate::scene::RayPath) -> String {
    let n = format!("F{} W{}", r.field + 1, r.wave + 1);
    match sc.configs.get(r.cfg).filter(|_| sc.configs.len() > 1) {
        Some(c) => format!("{c} {n}"),
        None => n,
    }
}

/// 図形の箱（[横min, 縦min], [横max, 縦max]）。空なら単位の箱
pub fn bbox(v: &[Shape]) -> ([f64; 2], [f64; 2]) {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for s in v {
        for p in &s.pts {
            if p[0].is_finite() && p[1].is_finite() {
                for i in 0..2 {
                    lo[i] = lo[i].min(p[i]);
                    hi[i] = hi[i].max(p[i]);
                }
            }
        }
    }
    if !lo[0].is_finite() {
        return ([0.0, 0.0], [1.0, 1.0]);
    }
    for i in 0..2 {
        if hi[i] - lo[i] < 1e-9 {
            lo[i] -= 0.5;
            hi[i] += 0.5;
        }
    }
    (lo, hi)
}

/// 図形と文字の箱
fn bbox_all(v: &[Shape], t: &[Text]) -> ([f64; 2], [f64; 2]) {
    let (mut lo, mut hi) = bbox(v);
    for x in t {
        let b = x.bounds();
        lo = [lo[0].min(b[0]), lo[1].min(b[1])];
        hi = [hi[0].max(b[2]), hi[1].max(b[3])];
    }
    (lo, hi)
}

/// 余白（大きい方の辺の 4%）を付けた箱
fn framed(v: &[Shape], t: &[Text]) -> ([f64; 2], [f64; 2]) {
    let (lo, hi) = bbox_all(v, t);
    let m = 0.04 * (hi[0] - lo[0]).max(hi[1] - lo[1]);
    ([lo[0] - m, lo[1] - m], [hi[0] + m, hi[1] + m])
}

/// 図形（注記の線は後ろに）と注記の文字（[`crate::notes::annotate`]。注記なしなら文字は空）
pub fn full(sc: &Scene, o: &Options2D) -> (Vec<Shape>, Vec<Text>) {
    let mut v = shapes(sc, o);
    let Some(n) = &o.notes else {
        return (v, Vec::new());
    };
    let (extra, texts) = crate::notes::annotate(sc, o.plane, &v, n, o.width);
    v.extend(extra);
    (v, texts)
}

#[doc(hidden)]
pub fn num(v: f64) -> String {
    // 0.1 µm より細かい桁は書かない
    let s = format!("{:.5}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".into()
    } else {
        s.into()
    }
}

/// 白の上の色 `c` を、白の上に重ねると同じ色になるいちばん透ける色と不透明度に分ける
fn see_through(c: Rgb) -> (Rgb, f64) {
    let v = [c.0, c.1, c.2].map(|v| 255.0 - f64::from(v));
    let a = v[0].max(v[1]).max(v[2]);
    if a == 0.0 {
        return (c, 0.0);
    }
    let [r, g, b] = v.map(|v| (255.0 * (1.0 - v / a)).round() as u8);
    (Rgb(r, g, b), a / 255.0)
}

/// 高さ y の横線が多角形 q の中を通る区間（左から順に。偶奇規則）
fn crossings(q: &[[f64; 2]], y: f64) -> Vec<[f64; 2]> {
    let mut x: Vec<f64> = (q.iter().zip(q.iter().cycle().skip(1)))
        .filter(|(a, b)| (a[1] <= y) != (b[1] <= y))
        .map(|(a, b)| a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
        .collect();
    x.sort_by(f64::total_cmp);
    x.as_chunks::<2>().0.to_vec()
}

/// 多角形 a と b の内側が重なるか（貼り合わせのように縁で接するだけなら false、同じ輪郭なら true）。両方のある高さを
/// 横線で切り、eps より長く重なる所を探す
fn overlap(a: &[[f64; 2]], b: &[[f64; 2]], eps: f64) -> bool {
    const LINES: usize = 64;
    let span = |v: &[[f64; 2]], i: usize| {
        v.iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| {
                (l.min(p[i]), h.max(p[i]))
            })
    };
    let [(x0, x1), (y0, y1)] = [0, 1].map(|i| {
        let ((a0, a1), (b0, b1)) = (span(a, i), span(b, i));
        (a0.max(b0), a1.min(b1))
    });
    let both = |y: f64| {
        let q = crossings(b, y);
        (crossings(a, y).iter()).any(|p| q.iter().any(|q| p[1].min(q[1]) - p[0].max(q[0]) > eps))
    };
    x1 - x0 > eps
        && y1 - y0 > eps
        && (0..LINES).any(|k| both(y0 + (y1 - y0) * (k as f64 + 0.5) / LINES as f64))
}

/// 透かすガラスの塗りの下になる図形: 図形ごとに、後から上に塗るガラスの番号。白い地の図ではガラスの塗りは下の線を
/// 隠すので、透かす図では下の図形のその所を切り抜く
fn covered(v: &[Shape], eps: f64) -> Vec<Vec<usize>> {
    let glass = |s: &Shape| s.layer == Layer::Lens && s.fill.is_some();
    (v.iter().enumerate())
        .map(|(j, s)| {
            (v.iter().enumerate().skip(j + 1))
                .filter(|(_, g)| glass(g) && overlap(&s.pts, &g.pts, eps))
                .map(|(k, _)| k)
                .collect()
        })
        .collect()
}

/// SVG の多角形・折れ線の points
fn svg_points(s: &Shape) -> String {
    let pts: Vec<String> = (s.pts.iter())
        .map(|p| format!("{},{}", num(p[0]), num(-p[1])))
        .collect();
    pts.join(" ")
}

/// SVG（viewBox は mm、縦は上向きが正になるよう反転して書く）
pub fn write_svg<W: Write>(w: &mut W, sc: &Scene, o: &Options2D) -> std::io::Result<()> {
    let (v, texts) = full(sc, o);
    let (lo, hi) = framed(&v, &texts);
    let (dw, dh) = (hi[0] - lo[0], hi[1] - lo[1]);
    let px_w = o.width.max(16) as f64;
    let px_h = (px_w * dh / dw).round().max(1.0);
    writeln!(
        w,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="{} {} {} {}">"#,
        px_w,
        px_h,
        num(lo[0]),
        num(-hi[1]),
        num(dw),
        num(dh)
    )?;
    writeln!(w, "<title>{}</title>", xml_escape(&sc.name))?;
    let whole = format!(
        r#"<rect x="{}" y="{}" width="{}" height="{}" fill="white"/>"#,
        num(lo[0]),
        num(-hi[1]),
        num(dw),
        num(dh)
    );
    let clear = o.background == Background::Transparent;
    let mut under = Vec::new();
    if clear {
        under = covered(&v, dw / px_w);
        for (j, over) in under.iter().enumerate().filter(|(_, o)| !o.is_empty()) {
            writeln!(
                w,
                r#"<mask id="under-{j}" maskUnits="userSpaceOnUse" x="{}" y="{}" width="{}" height="{}">{whole}"#,
                num(lo[0]),
                num(-hi[1]),
                num(dw),
                num(dh)
            )?;
            for &k in over {
                let p = svg_points(&v[k]);
                writeln!(w, r#"<polygon points="{p}" fill="black"/>"#)?;
            }
            writeln!(w, "</mask>")?;
        }
    } else {
        writeln!(w, "{whole}")?;
    }
    let mut cur: Option<Layer> = None;
    for (j, s) in v.iter().enumerate() {
        if cur != Some(s.layer) {
            if cur.is_some() {
                writeln!(w, "</g>")?;
            }
            writeln!(w, r#"<g id="{}">"#, s.layer.name().to_ascii_lowercase())?;
            cur = Some(s.layer);
        }
        let tag = if s.closed { "polygon" } else { "polyline" };
        let fill = match s.fill {
            Some(c) if clear && s.layer == Layer::Lens => {
                let (c, a) = see_through(c);
                format!(r#"{}" fill-opacity="{}"#, c.hex(), num(a))
            }
            Some(c) => c.hex(),
            None => "none".into(),
        };
        let mask = match under.get(j) {
            Some(o) if !o.is_empty() => format!(r#" mask="url(#under-{j})""#),
            _ => String::new(),
        };
        let dash = match s.dash {
            Some([on, off]) => format!(r#" stroke-dasharray="{} {}""#, num(on), num(off)),
            None => String::new(),
        };
        writeln!(
            w,
            r#"<{tag} points="{}" fill="{fill}" stroke="{}" stroke-width="{}"{dash}{mask} vector-effect="non-scaling-stroke" stroke-linejoin="round"><title>{}</title></{tag}>"#,
            svg_points(s),
            s.stroke.hex(),
            s.width,
            xml_escape(&s.name)
        )?;
    }
    if cur.is_some() {
        writeln!(w, "</g>")?;
    }
    if !texts.is_empty() {
        writeln!(
            w,
            r##"<g id="notes-text" font-family="Hack, 'DejaVu Sans Mono', monospace" fill="#3c3c3c">"##
        )?;
        for t in &texts {
            // 箱の下から字の下がりの分（高さの 0.22）だけ上が基準線
            writeln!(
                w,
                r#"<text x="{}" y="{}" font-size="{}" textLength="{}" lengthAdjust="spacingAndGlyphs">{}</text>"#,
                num(t.pos[0]),
                num(-(t.pos[1] + 0.22 * t.h)),
                num(t.h),
                num(t.bounds()[2] - t.pos[0]),
                xml_escape(&t.text)
            )?;
        }
        writeln!(w, "</g>")?;
    }
    writeln!(w, "</svg>")
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// AutoCAD の色番号（ACI）に近いもの
fn aci(c: Rgb, layer: Layer) -> i32 {
    if layer != Layer::Rays {
        return 7;
    }
    // 光線の色: 赤 1、黄 2、緑 3、シアン 4、青 5、マゼンタ 6 のうち近いもの
    let t = [
        (1, Rgb(255, 0, 0)),
        (2, Rgb(255, 255, 0)),
        (3, Rgb(0, 255, 0)),
        (4, Rgb(0, 255, 255)),
        (5, Rgb(0, 0, 255)),
        (6, Rgb(255, 0, 255)),
        (30, Rgb(255, 127, 0)),
    ];
    let d = |a: Rgb, b: Rgb| {
        let f = |x: u8, y: u8| (x as i32 - y as i32).pow(2);
        f(a.0, b.0) + f(a.1, b.1) + f(a.2, b.2)
    };
    t.iter()
        .min_by_key(|(_, r)| d(c, *r))
        .expect("non-empty candidates")
        .0
}

/// DXF（R12 の ASCII、単位 mm。レイヤー LENS・MIRROR・SURFACE・MECH・RAYS・NOTES（注記の線と文字）に分ける）
pub fn write_dxf<W: Write>(w: &mut W, sc: &Scene, o: &Options2D) -> std::io::Result<()> {
    let (v, texts) = full(sc, o);
    let (lo, hi) = bbox_all(&v, &texts);
    let g = |w: &mut W, code: i32, val: &str| writeln!(w, "{code:>3}\n{val}");
    g(w, 0, "SECTION")?;
    g(w, 2, "HEADER")?;
    g(w, 9, "$ACADVER")?;
    g(w, 1, "AC1009")?;
    g(w, 9, "$EXTMIN")?;
    g(w, 10, &num(lo[0]))?;
    g(w, 20, &num(lo[1]))?;
    g(w, 9, "$EXTMAX")?;
    g(w, 10, &num(hi[0]))?;
    g(w, 20, &num(hi[1]))?;
    g(w, 0, "ENDSEC")?;
    g(w, 0, "SECTION")?;
    g(w, 2, "TABLES")?;
    // 破線・点線（使うときだけ）。長さは、図の幅を 1600 px とした mm
    let mm = (hi[0] - lo[0]) / 1600.0;
    let mut kinds: Vec<[f64; 2]> = Vec::new();
    for d in v.iter().filter_map(|s| s.dash) {
        if !kinds.contains(&d) {
            kinds.push(d);
        }
    }
    let kind = |d: [f64; 2]| format!("DASH{}", num(d[0]).replace('.', "_"));
    if !kinds.is_empty() {
        g(w, 0, "TABLE")?;
        g(w, 2, "LTYPE")?;
        g(w, 70, &(kinds.len() + 1).to_string())?;
        g(w, 0, "LTYPE")?;
        g(w, 2, "CONTINUOUS")?;
        g(w, 70, "0")?;
        g(w, 3, "Solid line")?;
        g(w, 72, "65")?;
        g(w, 73, "0")?;
        g(w, 40, "0")?;
        for &d in &kinds {
            g(w, 0, "LTYPE")?;
            g(w, 2, &kind(d))?;
            g(w, 70, "0")?;
            g(w, 3, "Dashed line")?;
            g(w, 72, "65")?;
            g(w, 73, "2")?;
            g(w, 40, &num((d[0] + d[1]) * mm))?;
            g(w, 49, &num(d[0] * mm))?;
            g(w, 49, &num(-d[1] * mm))?;
        }
        g(w, 0, "ENDTAB")?;
    }
    g(w, 0, "TABLE")?;
    g(w, 2, "LAYER")?;
    g(w, 70, "6")?;
    for (l, c) in [
        (Layer::Lens, 5),
        (Layer::Mirror, 8),
        (Layer::Surface, 7),
        (Layer::Mech, 9),
        (Layer::Rays, 1),
        (Layer::Notes, 7),
    ] {
        g(w, 0, "LAYER")?;
        g(w, 2, l.name())?;
        g(w, 70, "0")?;
        g(w, 62, &c.to_string())?;
        g(w, 6, "CONTINUOUS")?;
    }
    g(w, 0, "ENDTAB")?;
    g(w, 0, "ENDSEC")?;
    g(w, 0, "SECTION")?;
    g(w, 2, "ENTITIES")?;
    for s in &v {
        g(w, 0, "POLYLINE")?;
        g(w, 8, s.layer.name())?;
        g(w, 62, &aci(s.stroke, s.layer).to_string())?;
        if let Some(d) = s.dash {
            g(w, 6, &kind(d))?;
        }
        g(w, 66, "1")?;
        g(w, 10, "0")?;
        g(w, 20, "0")?;
        g(w, 30, "0")?;
        // 128 は線の種類の模様を頂点の先へ続ける
        let flags = i32::from(s.closed) + if s.dash.is_some() { 128 } else { 0 };
        g(w, 70, &flags.to_string())?;
        for p in &s.pts {
            g(w, 0, "VERTEX")?;
            g(w, 8, s.layer.name())?;
            g(w, 10, &num(p[0]))?;
            g(w, 20, &num(p[1]))?;
            g(w, 30, "0")?;
        }
        g(w, 0, "SEQEND")?;
        g(w, 8, s.layer.name())?;
    }
    for t in &texts {
        g(w, 0, "TEXT")?;
        g(w, 8, Layer::Notes.name())?;
        g(w, 10, &num(t.pos[0]))?;
        g(w, 20, &num(t.pos[1] + 0.22 * t.h))?;
        g(w, 30, "0")?;
        g(w, 40, &num(t.h * 0.72))?;
        g(w, 1, &t.text)?;
    }
    g(w, 0, "ENDSEC")?;
    g(w, 0, "EOF")
}

/// 画素の画像（RGBA、不透明度を掛けた色。白い地なら不透明度は 1 のまま）
pub struct Raster {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[f32; 4]>,
}

impl Raster {
    fn blend(&mut self, x: i64, y: i64, c: Rgb, a: f32) {
        let [r, g, b] = [c.0, c.1, c.2].map(|v| f32::from(v) / 255.0);
        self.put(x, y, [r, g, b, 1.0], a);
    }

    /// 画素を割合 a だけ色 c（不透明度を掛けた色）に置き換える
    fn put(&mut self, x: i64, y: i64, c: [f32; 4], a: f32) {
        if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 || a <= 0.0 {
            return;
        }
        let a = a.min(1.0);
        let p = &mut self.px[y as usize * self.w + x as usize];
        for i in 0..4 {
            p[i] = p[i] * (1.0 - a) + c[i] * a;
        }
    }

    /// 多角形の塗りつぶし（偶奇規則、縦 4 段の副走査線で縁をなめらかに）
    #[doc(hidden)]
    pub fn fill(&mut self, pts: &[[f64; 2]], c: Rgb) {
        let [r, g, b] = [c.0, c.1, c.2].map(|v| f32::from(v) / 255.0);
        self.fill_with(pts, [r, g, b, 1.0]);
    }

    /// 透かして塗る（下にあった物は隠す。[`see_through`]）
    fn fill_clear(&mut self, pts: &[[f64; 2]], c: Rgb) {
        let (_, a) = see_through(c);
        let [r, g, b] = [c.0, c.1, c.2].map(|v| (f64::from(v) / 255.0 - 1.0 + a) as f32);
        self.fill_with(pts, [r, g, b, a as f32]);
    }

    fn fill_with(&mut self, pts: &[[f64; 2]], c: [f32; 4]) {
        const SUB: usize = 4;
        let n = pts.len();
        if n < 3 {
            return;
        }
        let ymin = pts
            .iter()
            .map(|p| p[1])
            .fold(f64::INFINITY, f64::min)
            .floor()
            .max(0.0) as usize;
        let ymax = (pts
            .iter()
            .map(|p| p[1])
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil() as i64)
            .min(self.h as i64 - 1);
        if ymax < 0 {
            return;
        }
        let mut cov = vec![0.0f32; self.w + 2];
        for y in ymin..=ymax as usize {
            cov.iter_mut().for_each(|v| *v = 0.0);
            let mut touched = false;
            for s in 0..SUB {
                let yy = y as f64 + (s as f64 + 0.5) / SUB as f64;
                let mut xs: Vec<f64> = Vec::new();
                for i in 0..n {
                    let (a, b) = (pts[i], pts[(i + 1) % n]);
                    if (a[1] <= yy) != (b[1] <= yy) {
                        xs.push(a[0] + (yy - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                    }
                }
                xs.sort_by(f64::total_cmp);
                for p in xs.chunks(2) {
                    if p.len() < 2 {
                        break;
                    }
                    let (x0, x1) = (p[0].max(0.0), p[1].min(self.w as f64));
                    if x1 <= x0 {
                        continue;
                    }
                    touched = true;
                    let (i0, i1) = (x0.floor() as usize, (x1.ceil() as usize).min(self.w));
                    for i in i0..i1 {
                        let l = (i as f64).max(x0);
                        let r = ((i + 1) as f64).min(x1);
                        if r > l {
                            cov[i] += ((r - l) / SUB as f64) as f32;
                        }
                    }
                }
            }
            if touched {
                for x in 0..self.w {
                    if cov[x] > 0.0 {
                        self.put(x as i64, y as i64, c, cov[x]);
                    }
                }
            }
        }
    }

    /// 太さ w [px] の線分（端は丸めない、縁は距離でなめらかに）
    #[doc(hidden)]
    pub fn line(&mut self, a: [f64; 2], b: [f64; 2], c: Rgb, w: f64) {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        let hw = w / 2.0;
        let ext = hw + 1.0;
        let xmin = (a[0].min(b[0]) - ext).floor().max(0.0) as i64;
        let xmax = ((a[0].max(b[0]) + ext).ceil() as i64).min(self.w as i64 - 1);
        let ymin = (a[1].min(b[1]) - ext).floor().max(0.0) as i64;
        let ymax = ((a[1].max(b[1]) + ext).ceil() as i64).min(self.h as i64 - 1);
        if xmax < xmin || ymax < ymin {
            return;
        }
        // 主な向きに沿って 1 画素ずつ進み、横切る向きの数画素だけを見る
        let steep = dy.abs() > dx.abs();
        let (u0, u1) = if steep { (ymin, ymax) } else { (xmin, xmax) };
        for u in u0..=u1 {
            let uc = u as f64 + 0.5;
            // 中心線の横切る座標
            let vc = if len < 1e-12 {
                if steep {
                    a[0]
                } else {
                    a[1]
                }
            } else if steep {
                if dy.abs() < 1e-12 {
                    a[0]
                } else {
                    a[0] + (uc - a[1]) / dy * dx
                }
            } else if dx.abs() < 1e-12 {
                a[1]
            } else {
                a[1] + (uc - a[0]) / dx * dy
            };
            let span = ext
                * (1.0
                    + if steep {
                        (dx / dy).abs()
                    } else {
                        (dy / dx).abs()
                    });
            let v0 = (vc - span).floor() as i64;
            let v1 = (vc + span).ceil() as i64;
            for v in v0..=v1 {
                let (x, y) = if steep { (v, u) } else { (u, v) };
                let p = [x as f64 + 0.5, y as f64 + 0.5];
                let d = seg_dist(p, a, b);
                let cov = (hw + 0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend(x, y, c, cov as f32);
                }
            }
        }
    }

    /// 等幅の字（Hack。無い字は日本語のフォント ja）の文字列。at は文字の箱の左下 [px]、h は箱の高さ [px]
    #[doc(hidden)]
    pub fn text(&mut self, at: [f64; 2], s: &str, h: f64, c: Rgb, ja: Option<&FontRef<'_>>) {
        let Some(font) = hack() else {
            return;
        };
        // 字の大きさ（em）は箱の高さ（上がり＋下がり）に合わせる
        let em = h as f32 / (font.ascent_unscaled() - font.descent_unscaled())
            * font.units_per_em().unwrap_or(2048.0);
        let scale = PxScale::from(em);
        let sf = font.as_scaled(scale);
        let base = at[1] as f32 + sf.descent();
        let mut x = at[0] as f32;
        // 1 em の大きさをそろえた日本語のフォント
        let per_em = |f: &FontRef<'_>| f.height_unscaled() / f.units_per_em().unwrap_or(1000.0);
        let ja = ja.map(|f| (f, PxScale::from(em / per_em(&font) * per_em(f))));
        for ch in s.chars() {
            let own = has(&font, ch);
            let (font, scale) = ja.filter(|_| !own).unwrap_or((&font, scale));
            let sf = font.as_scaled(scale);
            let gid = font.glyph_id(ch);
            let g = gid.with_scale_and_position(scale, ab_glyph::point(x, base));
            x += sf.h_advance(gid);
            if let Some(o) = font.outline_glyph(g) {
                let bb = o.px_bounds();
                o.draw(|gx, gy, a| {
                    self.blend(
                        bb.min.x as i64 + gx as i64,
                        bb.min.y as i64 + gy as i64,
                        c,
                        a,
                    );
                });
            }
        }
    }

    pub(crate) fn rgb8(&self) -> Vec<u8> {
        self.px
            .iter()
            .flat_map(|&[r, g, b, _]| [r, g, b].map(byte))
            .collect()
    }

    /// PNG の RGBA（色は不透明度で割った値。不透明度を 8 bit に丸めた分は、白の上に重ねた色が変わらないように色へ入れる）
    fn rgba8(&self) -> Vec<u8> {
        let one = |&[r, g, b, a]: &[f32; 4]| {
            let to = f32::from(byte(a)) / 255.0;
            let one = |v: f32| if to > 0.0 { byte((v + to - a) / to) } else { 0 };
            [one(r), one(g), one(b), byte(a)]
        };
        self.px.iter().flat_map(one).collect()
    }
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn hack() -> Option<FontRef<'static>> {
    FontRef::try_from_slice(epaint_default_fonts::HACK_REGULAR).ok()
}

/// 字 c がフォント f にあるか
fn has(f: &FontRef<'_>, c: char) -> bool {
    f.glyph_id(c).0 != 0
}

fn seg_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

/// 線分 a–b を [線, 間] の長さに切った線。`phase` は周期の中の始まりの位置（折れ線の次の線分へ続ける）
fn dashes(a: [f64; 2], b: [f64; 2], [on, off]: [f64; 2], phase: &mut f64) -> Vec<[[f64; 2]; 2]> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len = d[0].hypot(d[1]);
    if !(len > 0.0 && len.is_finite()) {
        return Vec::new();
    }
    let p = |s: f64| [a[0] + d[0] * s / len, a[1] + d[1] * s / len];
    let start = -*phase;
    *phase = (*phase + len) % (on + off);
    (0..)
        .map(|k| start + (on + off) * f64::from(k))
        .take_while(|s| *s < len)
        .filter(|s| s + on > 0.0)
        .map(|s| [p(s.max(0.0)), p((s + on).min(len))])
        .collect()
}

/// 場面を画素に描く
pub fn rasterize(sc: &Scene, o: &Options2D) -> Raster {
    rasterize_with(sc, o, &lensbench_core::fonts::japanese)
}

/// [`rasterize`] の、日本語のフォントの探し方を渡す形（Hack に無い字があるときだけ探す）
#[doc(hidden)]
pub fn rasterize_with(
    sc: &Scene,
    o: &Options2D,
    japanese: &dyn Fn() -> Option<lensbench_core::fonts::Found>,
) -> Raster {
    raster(sc, o, japanese, None)
}

/// 図の範囲と、左下に書く字（動画のコマ。無ければ図に合わせる）
type Frame<'a> = ([[f64; 2]; 2], &'a str);

/// 動画のコマの、位置の字の高さ（横幅に対する割合）
const CAPTION: f64 = 0.022;

/// 場面と字のコマを、同じ範囲・同じ大きさの画素に描く（字は左下）
pub(crate) fn frames<'a>(
    all: &'a [(Scene, String)],
    o: &'a Options2D,
) -> impl Iterator<Item = Raster> + 'a {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for (sc, _) in all {
        let (v, t) = full(sc, o);
        let (a, b) = framed(&v, &t);
        lo = [lo[0].min(a[0]), lo[1].min(a[1])];
        hi = [hi[0].max(b[0]), hi[1].max(b[1])];
    }
    // 字の場所を下に空ける
    lo[1] -= 1.6 * CAPTION * (hi[0] - lo[0]);
    all.iter().map(move |(sc, c)| {
        let at = Some(([lo, hi], c.as_str()));
        raster(sc, o, &lensbench_core::fonts::japanese, at)
    })
}

fn raster(
    sc: &Scene,
    o: &Options2D,
    japanese: &dyn Fn() -> Option<lensbench_core::fonts::Found>,
    frame: Option<Frame<'_>>,
) -> Raster {
    let full = |sc: &Scene, o: &Options2D| {
        let (v, mut t) = full(sc, o);
        t.extend(frame.map(|([lo, hi], c)| {
            let h = CAPTION * (hi[0] - lo[0]);
            Text {
                pos: [lo[0] + 0.5 * h, lo[1] + 0.4 * h],
                text: c.to_string(),
                h,
            }
        }));
        (v, t)
    };
    let (mut v, mut texts) = full(sc, o);
    let lacks = |t: &Text| hack().is_some_and(|f| t.text.chars().any(|c| !has(&f, c)));
    let found = texts.iter().any(lacks).then(japanese).flatten();
    let ja =
        (found.as_ref()).and_then(|f| FontRef::try_from_slice_and_index(&f.bytes, f.index).ok());
    // 日本語のフォントが無ければ、決まった語は英語で書く（字が □ にならないように）
    if ja.is_none() && texts.iter().any(lacks) {
        let mut o = o.clone();
        o.notes.iter_mut().for_each(|n| n.english = true);
        (v, texts) = full(sc, &o);
    }
    let (lo, hi) = frame.map_or_else(|| framed(&v, &texts), |f| (f.0[0], f.0[1]));
    let w = o.width.max(16) as usize;
    let sc_px = w as f64 / (hi[0] - lo[0]);
    let h = ((hi[1] - lo[1]) * sc_px).round().max(1.0) as usize;
    let clear = o.background == Background::Transparent;
    let mut r = Raster {
        w,
        h,
        px: vec![[if clear { 0.0 } else { 1.0 }; 4]; w * h],
    };
    let tr = |p: [f64; 2]| [(p[0] - lo[0]) * sc_px, (hi[1] - p[1]) * sc_px];
    // 線の太さは横幅 1600 px で 1 倍
    let k = (w as f64 / 1600.0).max(0.5);
    for s in &v {
        let pts: Vec<[f64; 2]> = s.pts.iter().map(|&p| tr(p)).collect();
        match s.fill {
            Some(f) if clear && s.layer == Layer::Lens => r.fill_clear(&pts, f),
            Some(f) => r.fill(&pts, f),
            None => {}
        }
        let n = pts.len();
        let m = if s.closed { n } else { n.saturating_sub(1) };
        let mut phase = 0.0;
        for i in 0..m {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            match s.dash {
                None => r.line(a, b, s.stroke, s.width * k),
                Some(d) => {
                    for [a, b] in dashes(a, b, d.map(|x| x * k), &mut phase) {
                        r.line(a, b, s.stroke, s.width * k);
                    }
                }
            }
        }
    }
    for t in &texts {
        let p = tr([t.pos[0], t.pos[1]]);
        r.text(p, &t.text, t.h * sc_px, Rgb(60, 60, 60), ja.as_ref());
    }
    r
}

/// PNG（8 bit。白い地は RGB、透明な地は RGBA）
pub fn write_png<W: Write>(w: W, sc: &Scene, o: &Options2D) -> std::io::Result<()> {
    write_raster(w, &rasterize(sc, o), o.background)
}

/// 画素を PNG に書く（back は描いたときの地）
pub(crate) fn write_raster<W: Write>(w: W, r: &Raster, back: Background) -> std::io::Result<()> {
    let mut e = png::Encoder::new(w, r.w as u32, r.h as u32);
    let (kind, bytes) = match back {
        Background::White => (png::ColorType::Rgb, r.rgb8()),
        Background::Transparent => (png::ColorType::Rgba, r.rgba8()),
    };
    e.set_color(kind);
    e.set_depth(png::BitDepth::Eight);
    let mut wr = e.write_header().map_err(std::io::Error::other)?;
    wr.write_image_data(&bytes).map_err(std::io::Error::other)?;
    wr.finish().map_err(std::io::Error::other)
}
