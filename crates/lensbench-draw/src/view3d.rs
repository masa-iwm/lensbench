//! レイアウトの 3D 表示の描き手: serve の `layout`（`plane: "3d"`）の網（書き出しの scene と同じ立体・面）と
//! 光線を、正射影で回して見る。
//!
//! [`Scene3`] は serve の結果を読んだ場面、[`Cam`] は見る向きと拡大、[`Nav3`] はそのフレームの操作（ツールキットの
//! 側が自分の入力から作る）。[`frame`] が図の大きさを受けて、塗る三角形と線分を遠い順に並べた [`Frame`] を返す
//! （GPU の深度は使わない。ガラスは半透明）。ツールキットの側はそれを順に塗り、縮尺・構成の名前・操作の案内を足す。

use serde_json::Value;

use crate::color::Rgba;
use crate::stray::StrayLines;

/// 3D の場面（serve の結果を読んだもの）
#[derive(Debug, Clone, Default)]
pub struct Scene3 {
    pub meshes: Vec<Mesh3>,
    /// 光線の色の番号（1 始まり。視野、構成を重ねたときは構成。機構部品に切られた後ろの部分は
    /// [`crate::rays::FAINT`] の印付き）と点
    pub rays: Vec<(usize, Vec<[f32; 3]>)>,
    /// 場面の真ん中と、それを囲む球の半径
    pub center: [f32; 3],
    pub radius: f32,
    /// 範囲の箱の半分の大きさ（初めの拡大を、見えている広がりに合わせる）
    pub half: [f32; 3],
    /// 途中で止まるので描いていない光線の数（serve の `hidden_rays`）
    pub hidden_rays: usize,
    /// 機構部品の詳しい形で、描けずに除いた面の数（serve の `missing_faces`）
    pub missing_faces: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Glass,
    Mirror,
    /// 機構部品
    Mech,
    /// 像面・物体面・理想レンズ・検出器のセンサの外形（"image"・"object"・"paraxial"・"sensor"）
    Plate(String),
}

impl Kind {
    /// serve の `layout` の網の kind から
    pub fn of(kind: &str) -> Kind {
        match kind {
            "glass" => Kind::Glass,
            "mirror" => Kind::Mirror,
            "mech" => Kind::Mech,
            k => Kind::Plate(k.to_string()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Mesh3 {
    pub kind: Kind,
    /// 網の名前（機構部品なら部品の名前）
    pub name: String,
    pub surfaces: [usize; 2],
    pub pos: Vec<[f32; 3]>,
    pub tris: Vec<[u32; 3]>,
}

impl Scene3 {
    pub fn parse(v: &Value, by_cfg: bool) -> Scene3 {
        let arr = |x: &Value| x.as_array().cloned().unwrap_or_default();
        let us = |x: &Value| x.as_u64().unwrap_or(0) as usize;
        let meshes: Vec<Mesh3> = arr(&v["meshes"])
            .iter()
            .map(|m| {
                let f: Vec<f32> = arr(&m["pos"])
                    .iter()
                    .map(|x| x.as_f64().unwrap_or(0.0) as f32)
                    .collect();
                let t: Vec<u32> = arr(&m["tris"])
                    .iter()
                    .map(|x| x.as_u64().unwrap_or(0) as u32)
                    .collect();
                let n = f.len() / 3;
                Mesh3 {
                    kind: Kind::of(m["kind"].as_str().unwrap_or_default()),
                    name: m["name"].as_str().unwrap_or_default().to_string(),
                    surfaces: [us(&m["surfaces"][0]), us(&m["surfaces"][1])],
                    pos: f
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .map(|c| [c[0], c[1], c[2]])
                        .collect(),
                    tris: t
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .map(|c| [c[0], c[1], c[2]])
                        .filter(|c| c.iter().all(|&i| (i as usize) < n))
                        .collect(),
                }
            })
            .collect();
        let rays: Vec<(usize, Vec<[f32; 3]>)> = arr(&v["rays"])
            .iter()
            .flat_map(|r| {
                let tag = crate::rays::RayTag::read(r);
                let c =
                    crate::rays::ray_class(&tag, v["color"].as_str().unwrap_or_default(), by_cfg);
                let pts = arr(&r["pts"])
                    .iter()
                    .filter_map(|p| {
                        Some([
                            p[0].as_f64()? as f32,
                            p[1].as_f64()? as f32,
                            p[2].as_f64()? as f32,
                        ])
                    })
                    .collect();
                crate::rays::split_faint(tag.faint, c, pts)
            })
            .collect();
        Scene3 {
            hidden_rays: us(&v["hidden_rays"]),
            missing_faces: us(&v["missing_faces"]),
            ..Scene3::new(meshes, rays)
        }
    }

    /// 網と光線（色の番号と点）から、真ん中と広がりを求めて
    pub fn new(meshes: Vec<Mesh3>, rays: Vec<(usize, Vec<[f32; 3]>)>) -> Scene3 {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for p in meshes
            .iter()
            .flat_map(|m| m.pos.iter())
            .chain(rays.iter().flat_map(|r| r.1.iter()))
        {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        let half = if lo[0].is_finite() {
            [0, 1, 2].map(|i| ((hi[i] - lo[i]) / 2.0).max(1e-3))
        } else {
            [1.0; 3]
        };
        let (center, radius) = if lo[0].is_finite() {
            let c = [0, 1, 2].map(|i| (lo[i] + hi[i]) / 2.0);
            let r = (0..3).map(|i| (hi[i] - lo[i]).powi(2)).sum::<f32>().sqrt() / 2.0;
            (c, r.max(1e-3))
        } else {
            ([0.0; 3], 1.0)
        };
        Scene3 {
            meshes,
            rays,
            center,
            radius,
            half,
            hidden_rays: 0,
            missing_faces: 0,
        }
    }
}

/// 見る向きと拡大（図ごとに持つ）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cam {
    /// 縦軸まわり・横軸まわりの回転 [rad]
    pub yaw: f32,
    pub pitch: f32,
    /// 全体が入る大きさに対する倍率
    pub zoom: f32,
    /// 画面の上でずらす量（右・下が正、場面の半径を 1 とした量）
    pub pan: [f32; 2],
    /// 全体表示のときの向きで場面の箱を画面へ写した広がり（右・上の半分、場面の半径を 1 とした量）。
    /// 全体表示（初め・ダブルクリック・Home）のときだけ決め、回す間は変えない（回しても縮尺が変わらないように）。
    /// None なら次に描くときに今の向きで決める
    pub fit: Option<[f32; 2]>,
    /// `fit` を決めたときの場面の箱（系を直して箱が変わったら決め直す）
    pub fit_half: [f32; 3],
    /// 図の上に空ける高さ（重ねた図の一覧 [`crate::legend::Legend::height`]）[px]。全体表示で図の真ん中を変えずに収める
    pub top: f32,
}

impl Default for Cam {
    /// 初めの向き: 2D の YZ 面の図（光軸が右、y が上）を斜め上手前から見る
    fn default() -> Self {
        Cam {
            yaw: -0.5,
            pitch: 0.35,
            zoom: 1.0,
            pan: [0.0; 2],
            fit: None,
            fit_half: [0.0; 3],
            top: 0.0,
        }
    }
}

/// 図の縁から内側の余白 [px]（全体表示はこの内側に入れる）
pub const MARGIN: f32 = 16.0;
/// 矢印のキー 1 回で回す角 [rad]
const TURN: f32 = 0.15;
/// 見下ろす角の上限 [rad]
const PITCH_MAX: f32 = 1.55;

/// 1 フレームの操作（ツールキットの側が自分の入力と拡大縮小の決まりから作る）
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Nav3 {
    /// ドラッグの動き [px]（囲んで拡大のドラッグは入れない）
    pub drag: Option<[f32; 2]>,
    /// ドラッグで回さずに動かす（Shift・中ドラッグ・移動の道具）
    pub drag_pans: bool,
    /// ドラッグの無いときに動かす量 [px]（囲んで拡大: 囲んだ所の中心を図の中心へ）
    pub shift: [f32; 2],
    /// 拡大の倍率（図の中心で）
    pub zoom: Option<f32>,
    /// 初めの向きに戻す
    pub reset: bool,
    /// 押した矢印のキー（左・右・上・下）
    pub keys: [bool; 4],
}

impl Nav3 {
    /// 図の上の操作 pz（[`crate::nav::read`]、戻る・進むはその前に当てる）から作る。drag はドラッグの動き [px]
    /// （囲んで拡大のドラッグの間は None）、shift_pans はドラッグを回さず動かす入力（Shift・中ドラッグ）、keys は
    /// 修飾キーなしで押した矢印（左・右・上・下）。移動のドラッグ（pz.pan のあるドラッグ）も回さず動かす。
    /// 拡大・移動・全体表示はほかの図と同じ操作で、右下の＋・－・囲んで拡大は図の中心で拡大する
    pub fn from_pz(
        pz: &crate::nav::PanZoom,
        drag: Option<[f32; 2]>,
        shift_pans: bool,
        keys: [bool; 4],
    ) -> Nav3 {
        let pans = pz.pan != crate::geom::V2::ZERO;
        Nav3 {
            drag,
            drag_pans: drag.is_some() && (shift_pans || pans),
            shift: [pz.pan.x, pz.pan.y],
            zoom: pz.at.is_some().then_some(pz.zoom),
            reset: pz.reset,
            keys,
        }
    }
}

impl Cam {
    /// 大域座標（真ん中からの差）を見る座標 [右, 上, 手前] に
    pub fn view(&self, p: [f32; 3]) -> [f32; 3] {
        // 回す前: 右 = z、上 = y、手前 = 右 × 上 = −x
        let (x, y, z) = (p[2], p[1], -p[0]);
        let (sy, cy) = self.yaw.sin_cos();
        let (x1, z1) = (x * cy + z * sy, -x * sy + z * cy);
        let (sp, cp) = self.pitch.sin_cos();
        let (y2, z2) = (y * cp - z1 * sp, y * sp + z1 * cp);
        [x1, y2, z2]
    }

    /// 場面の箱（真ん中からの半分の大きさ `half`）を今の向きで画面へ写した広がり（右・上の半分）を、
    /// 場面の半径 `radius` を 1 とした量で返す
    pub fn extent(&self, half: [f32; 3], radius: f32) -> [f32; 2] {
        let (mut ex, mut ey) = (1e-6f32, 1e-6f32);
        for k in 0..8 {
            let c = [0, 1, 2].map(|i| if k >> i & 1 == 1 { half[i] } else { -half[i] });
            let v = self.view(c);
            ex = ex.max(v[0].abs());
            ey = ey.max(v[1].abs());
        }
        let r = radius.max(1e-6);
        [ex / r, ey / r]
    }

    /// 全体表示の後（`fit` が無いとき）、今の向きで全体が入る広がりを決めて覚える
    pub fn refit(&mut self, sc: &Scene3) {
        if self.fit.is_none() {
            self.fit = Some(self.extent(sc.half, sc.radius));
            self.fit_half = sc.half;
        }
    }

    /// 描く前に: 系を直して場面の箱が変わっていたら全体が入る広がりを決め直す
    pub fn track(&mut self, sc: &Scene3) {
        if self.fit_half != sc.half {
            self.fit = None;
        }
        self.refit(sc);
    }

    /// 画面の 1 単位（場面の座標の 1）あたりの点の数。`inner` は全体表示で入れる広さ。`fit` が無ければ今の向きで決める
    pub fn scale(&self, inner: [f32; 2], half: [f32; 3], radius: f32) -> f32 {
        let [fx, fy] = self.fit.unwrap_or_else(|| self.extent(half, radius));
        let r = radius.max(1e-6);
        // 縁の余白より低い一覧の分だけ、上下を同じだけ狭める
        let h = (inner[1] - 2.0 * (self.top - MARGIN).max(0.0)).max(0.0);
        let base = (inner[0] / 2.0 / (fx * r)).min(h / 2.0 / (fy * r));
        base * self.zoom
    }

    /// 1 フレームの操作を当てる（[`Cam::track`] の後に呼ぶ）。`size` は図の大きさ [px]
    pub fn apply(&mut self, nav: &Nav3, sc: &Scene3, size: [f32; 2]) {
        let base = self.scale(inner(size), sc.half, sc.radius) / self.zoom;
        // 図が余白だけの大きさ（倍率 0）のときは動かさない（0 で割って pan が inf・NaN になるのを避ける）
        let per_px = match base * self.zoom * sc.radius {
            k if k > 0.0 && k.is_finite() => 1.0 / k,
            _ => 0.0,
        };
        match nav.drag {
            Some(d) if nav.drag_pans => {
                self.pan = [self.pan[0] + d[0] * per_px, self.pan[1] + d[1] * per_px];
            }
            Some(d) => {
                self.yaw += d[0] * 0.01;
                self.pitch = (self.pitch + d[1] * 0.01).clamp(-PITCH_MAX, PITCH_MAX);
            }
            None if nav.shift != [0.0; 2] => {
                let d = nav.shift;
                self.pan = [self.pan[0] + d[0] * per_px, self.pan[1] + d[1] * per_px];
            }
            None => {}
        }
        if let Some(z) = nav.zoom {
            self.zoom = (self.zoom * z).clamp(0.05, 200.0);
        }
        if nav.reset {
            *self = Cam {
                top: self.top,
                ..Cam::default()
            };
        }
        let [left, right, up, down] = nav.keys;
        if left {
            self.yaw -= TURN;
        }
        if right {
            self.yaw += TURN;
        }
        if up {
            self.pitch = (self.pitch - TURN).clamp(-PITCH_MAX, PITCH_MAX);
        }
        if down {
            self.pitch = (self.pitch + TURN).clamp(-PITCH_MAX, PITCH_MAX);
        }
        self.refit(sc);
    }
}

/// 大きさ `size` [px] の図で、場面の座標の 1 あたりの画素の数（縮尺の線に使う。[`Frame::scale`] と同じ）
pub fn pixel_scale(sc: &Scene3, cam: &Cam, size: [f32; 2]) -> f32 {
    cam.scale(inner(size), sc.half, sc.radius)
}

/// 全体表示で入れる広さ（図の大きさから縁の余白を除いたもの）
pub(crate) fn inner(size: [f32; 2]) -> [f32; 2] {
    [
        (size[0] - 2.0 * MARGIN).max(0.0),
        (size[1] - 2.0 * MARGIN).max(0.0),
    ]
}

/// 塗りの色（ツールキットの側が今の見た目の色から作る）
pub struct Style3<'a> {
    pub glass: Rgba,
    pub mirror: Rgba,
    /// 像面・物体面・理想レンズ
    pub plate: Rgba,
    /// 検出器のセンサ
    pub sensor: Rgba,
    pub mech: Rgba,
    /// 選んだ要素・部品
    pub accent: Rgba,
    /// 光線の色（色の番号から。0 始まり）
    pub series: &'a dyn Fn(usize) -> Rgba,
}

/// 何を選んでいて、何が選べるか
pub struct Pick<'a> {
    /// 網の面の範囲から要素の番号を決める
    pub owner: &'a dyn Fn([usize; 2]) -> Option<usize>,
    /// 選んでいる要素の番号・機構部品の名前
    pub sel: Option<usize>,
    /// 選んでいる群の要素の番号
    pub also: &'a [usize],
    pub mech_sel: Option<&'a str>,
    /// false（組合せでない図）なら機構部品は選べず、その網は面の範囲を持つ要素のものにする
    pub pick_mech: bool,
}

/// 三角形の持ち主
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner3 {
    None,
    El(usize),
    /// 機構部品の網（[`Scene3::meshes`] の番号）
    Mech(usize),
}

/// 塗る形（座標は図の左上を原点とする画素、下が正）
#[derive(Debug, Clone, PartialEq)]
pub enum Prim {
    /// 三角形・色・持ち主
    Tri([[f32; 2]; 3], Rgba, Owner3),
    /// 線分・色・太さ [px]
    Seg([[f32; 2]; 2], Rgba, f32),
}

/// 図に置く短い文字（ツールキットの側が字を組んで、真ん中を `pos` に合わせて置く）
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub pos: [f32; 2],
    pub text: &'static str,
    /// 字の大きさ [px]
    pub size: f32,
    pub color: Rgba,
}

/// 1 フレームに塗るもの
#[derive(Debug, Clone, Default)]
pub struct Frame {
    /// 場面の三角形と光線の短い線分（遠い順。この順に塗ると手前が上に来る）
    pub prims: Vec<Prim>,
    /// 場面の上に塗る線分（左下の向きの印）と、その字（`labels[i]` は `overlay[i]` の字。線、字、次の線の順に塗る）
    pub overlay: Vec<Prim>,
    pub labels: Vec<Label>,
    /// 場面の座標の 1 あたりの画素の数（縮尺の線に使う）
    pub scale: f32,
}

impl Frame {
    /// 点 `p` を手前から見て最初に含む三角形の持ち主
    pub fn hit(&self, p: [f32; 2]) -> Owner3 {
        self.prims
            .iter()
            .rev()
            .find_map(|q| match q {
                Prim::Tri(t, _, w) if in_tri(t, p) => Some(*w),
                _ => None,
            })
            .unwrap_or(Owner3::None)
    }
}

/// x・y・z の向きの印の色（赤・緑・青）
pub const AXES: [Rgba; 3] = [
    Rgba::rgb(0xD9, 0x53, 0x4F),
    Rgba::rgb(0x4C, 0xAF, 0x50),
    Rgba::rgb(0x42, 0x8B, 0xCA),
];

/// 大きさ `size` [px] の図に、場面 `sc` を向き `cam` で描く形を並べる。`stray` はレイアウトに重ねる枝の折れ線
pub fn frame(
    sc: &Scene3,
    cam: &Cam,
    size: [f32; 2],
    pick: &Pick,
    style: &Style3,
    stray: &StrayLines,
) -> Frame {
    let s = cam.scale(inner(size), sc.half, sc.radius);
    let c0 = [
        size[0] / 2.0 + cam.pan[0] * s * sc.radius,
        size[1] / 2.0 + cam.pan[1] * s * sc.radius,
    ];
    let to_view = |p: [f32; 3]| {
        cam.view([
            p[0] - sc.center[0],
            p[1] - sc.center[1],
            p[2] - sc.center[2],
        ])
    };
    let to_screen = |v: [f32; 3]| [c0[0] + v[0] * s, c0[1] - v[1] * s];

    let look = Look::new(sc, pick, style, stray);
    let mut prims: Vec<(f32, Prim)> = Vec::new();
    for (m, paint) in sc.meshes.iter().zip(&look.meshes) {
        let vs: Vec<[f32; 3]> = m.pos.iter().map(|&p| to_view(p)).collect();
        for t in &m.tris {
            let [a, b, c] = t.map(|i| vs[i as usize]);
            let Some(n) = unit_normal(a, b, c) else {
                continue;
            };
            let f = shade(n);
            let col = paint.color;
            let rgb = [col.r(), col.g(), col.b()].map(|x| (x as f32 * f).min(255.0) as u8);
            let fill = Rgba::unmultiplied(rgb[0], rgb[1], rgb[2], paint.alpha);
            let depth = (a[2] + b[2] + c[2]) / 3.0;
            prims.push((
                depth,
                Prim::Tri([to_screen(a), to_screen(b), to_screen(c)], fill, paint.who),
            ));
        }
    }
    // 光線は玉と前後が入れ替わるよう、短く切って並べる
    for (col, dash, pts) in look.lines(sc, stray) {
        for (p0, p1) in pieces(sc, pts, dash) {
            let (p0, p1) = (to_view(p0), to_view(p1));
            prims.push((
                (p0[2] + p1[2]) / 2.0,
                Prim::Seg([to_screen(p0), to_screen(p1)], col, RAY_WIDTH),
            ));
        }
    }
    prims.sort_by(|a, b| a.0.total_cmp(&b.0));

    let (overlay, labels) = axes(cam, size);
    Frame {
        prims: prims.into_iter().map(|p| p.1).collect(),
        overlay,
        labels,
        scale: s,
    }
}

/// 光線の太さ [px]
pub const RAY_WIDTH: f32 = 1.0;

/// 光の向き（見る座標、長さ 1）
pub(crate) fn light() -> [f32; 3] {
    let l = [0.35f32, 0.55, 1.0];
    let n = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
    l.map(|x| x / n)
}

/// 見る座標の法線 `n`（長さ 1）の面の明るさの倍率。両面とも照らす（網の向きは書き出しの約束どおりとは
/// 限らないので絶対値）
pub fn shade(n: [f32; 3]) -> f32 {
    let l = light();
    let lam = (n[0] * l[0] + n[1] * l[1] + n[2] * l[2]).abs();
    0.45 + 0.55 * lam
}

/// 三角形の長さ 1 の法線（つぶれた三角形は None）
pub(crate) fn unit_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> Option<[f32; 3]> {
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let w = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [
        u[1] * w[2] - u[2] * w[1],
        u[2] * w[0] - u[0] * w[2],
        u[0] * w[1] - u[1] * w[0],
    ];
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    (len > 0.0 && len.is_finite()).then(|| n.map(|x| x / len))
}

/// 折れ線 `pts` の各区間を、場面の半径の 1/40 ほどの短い線分に切る（光線が玉と前後を入れ替えられるように）。
/// 破線・点線 `dash` [px] は、場面の半径を 400 px とした長さで切る（回しても拡大しても切る所は変わらない）
pub(crate) fn pieces<'a>(
    sc: &Scene3,
    pts: &'a [[f32; 3]],
    dash: Option<[f32; 2]>,
) -> impl Iterator<Item = ([f32; 3], [f32; 3])> + 'a {
    let piece = sc.radius / 40.0;
    let px = sc.radius / 400.0;
    let dashed = dash.map(|[on, off]| dashes(pts, on * px, off * px));
    let solid = dash.is_none().then(|| pts.windows(2));
    let solid = solid.into_iter().flatten().flat_map(move |w| {
        let (a, b) = (w[0], w[1]);
        let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
        let n = ((len / piece).ceil() as usize).clamp(1, 200);
        let p = move |t: f32| [0, 1, 2].map(|j| a[j] + (b[j] - a[j]) * t);
        (0..n).map(move |i| (p(i as f32 / n as f32), p((i + 1) as f32 / n as f32)))
    });
    solid.chain(dashed.into_iter().flatten())
}

/// 折れ線を、長さ on の線と off の間に切った線の並び（模様は折れ目の先へ続く）
fn dashes(pts: &[[f32; 3]], on: f32, off: f32) -> Vec<([f32; 3], [f32; 3])> {
    let mut out = Vec::new();
    // 周期の中の、今の区間の始まりの位置
    let mut phase = 0.0f32;
    for w in pts.windows(2) {
        let d = [0, 1, 2].map(|j| w[1][j] - w[0][j]);
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if !(len > 0.0 && len.is_finite()) {
            continue;
        }
        let p = |s: f32| [0, 1, 2].map(|j| w[0][j] + d[j] * (s / len));
        let mut k = 0;
        loop {
            let s = (on + off) * k as f32 - phase;
            if s >= len {
                break;
            }
            if s + on > 0.0 {
                out.push((p(s.max(0.0)), p((s + on).min(len))));
            }
            k += 1;
        }
        phase = (phase + len) % (on + off);
    }
    out
}

/// 網ごとの塗り（色・不透明度・持ち主）と、光線の色。選択や見た目の色が変わったかはこれを比べて分かる
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Look {
    /// [`Scene3::meshes`] と同じ順
    pub meshes: Vec<Paint>,
    /// [`Scene3::rays`] と同じ順
    pub rays: Vec<Rgba>,
    /// 重ねる枝の折れ線の色
    pub stray: Vec<Rgba>,
}

/// 網の塗り
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paint {
    /// 陰を付ける前の色（不透明の色）
    pub color: Rgba,
    pub alpha: u8,
    pub who: Owner3,
}

impl Look {
    pub fn new(sc: &Scene3, pick: &Pick, style: &Style3, stray: &StrayLines) -> Look {
        let meshes = sc
            .meshes
            .iter()
            .enumerate()
            .map(|(mi, m)| {
                let k = (pick.owner)(m.surfaces);
                let selected = k.is_some_and(|k| pick.sel == Some(k) || pick.also.contains(&k));
                let mech_selected = m.kind == Kind::Mech && pick.mech_sel == Some(m.name.as_str());
                let who = match (&m.kind, k) {
                    (Kind::Mech, _) if pick.pick_mech && !m.name.is_empty() => Owner3::Mech(mi),
                    (Kind::Mech, _) if pick.pick_mech => Owner3::None,
                    (_, Some(k)) => Owner3::El(k),
                    _ => Owner3::None,
                };
                let (color, alpha) = match &m.kind {
                    Kind::Glass if selected => (style.accent, 0.85),
                    Kind::Glass => (style.glass, 0.5),
                    Kind::Mirror => (if selected { style.accent } else { style.mirror }, 0.9),
                    Kind::Plate(k) if k == "sensor" || k == "evaluation" => (style.sensor, 0.8),
                    Kind::Plate(_) => (style.plate, 0.35),
                    Kind::Mech if mech_selected => (style.accent, 0.7),
                    Kind::Mech => (style.mech, 0.45),
                };
                Paint {
                    color,
                    alpha: (alpha * 255.0) as u8,
                    who,
                }
            })
            .collect();
        let rays = sc
            .rays
            .iter()
            .map(|(f, _)| {
                let (f, faint) = crate::rays::class_of(*f);
                (style.series)(f.saturating_sub(1)).fade(if faint { 0.25 } else { 0.85 })
            })
            .collect();
        Look {
            meshes,
            rays,
            stray: stray.lines.iter().map(|s| s.color).collect(),
        }
    }

    /// 塗る折れ線（光線、重ねる枝の順）の色・線の種類（[`crate::rays::dash`]）・点
    pub(crate) fn lines<'a>(
        &'a self,
        sc: &'a Scene3,
        stray: &'a StrayLines,
    ) -> impl Iterator<Item = (Rgba, Option<[f32; 2]>, &'a [[f32; 3]])> + 'a {
        let rays = self.rays.iter().zip(&sc.rays).map(|(c, r)| {
            let i = crate::rays::class_of(r.0).0.saturating_sub(1);
            (*c, crate::rays::dash(i), &r.1[..])
        });
        rays.chain(stray.lines.iter().map(|l| (l.color, None, &l.pts3[..])))
    }
}

/// 点 `p`（図の左上を原点とする画素）を手前から見て最初に含む三角形の持ち主（[`Frame::hit`] と同じ答えを、
/// 形を並べずに求める。`owners` は網ごとの持ち主、[`Look::meshes`] の `who`）
pub fn hit(sc: &Scene3, cam: &Cam, size: [f32; 2], owners: &[Owner3], p: [f32; 2]) -> Owner3 {
    let s = cam.scale(inner(size), sc.half, sc.radius);
    let c0 = [
        size[0] / 2.0 + cam.pan[0] * s * sc.radius,
        size[1] / 2.0 + cam.pan[1] * s * sc.radius,
    ];
    let mut best: Option<(f32, Owner3)> = None;
    for (m, who) in sc.meshes.iter().zip(owners) {
        let vs: Vec<[f32; 3]> = m
            .pos
            .iter()
            .map(|&q| {
                cam.view([
                    q[0] - sc.center[0],
                    q[1] - sc.center[1],
                    q[2] - sc.center[2],
                ])
            })
            .collect();
        let sp = |v: [f32; 3]| [c0[0] + v[0] * s, c0[1] - v[1] * s];
        for t in &m.tris {
            let [a, b, c] = t.map(|i| vs[i as usize]);
            let depth = (a[2] + b[2] + c[2]) / 3.0;
            // 並べる順は深さの昇順で、同じ深さなら後のものが手前（並べ替えは安定）
            if best.is_some_and(|b| depth < b.0) || unit_normal(a, b, c).is_none() {
                continue;
            }
            if in_tri(&[sp(a), sp(b), sp(c)], p) {
                best = Some((depth, *who));
            }
        }
    }
    best.map_or(Owner3::None, |b| b.1)
}

/// 向きの印（左下）: x 赤・y 緑・z 青の線と、その字
pub fn axes(cam: &Cam, size: [f32; 2]) -> (Vec<Prim>, Vec<Label>) {
    let o = [34.0, size[1] - 34.0];
    let mut overlay = Vec::new();
    let mut labels = Vec::new();
    for (i, name) in ["x", "y", "z"].into_iter().enumerate() {
        let mut e = [0.0f32; 3];
        e[i] = 1.0;
        let v = cam.view(e);
        let d = [v[0], -v[1]];
        let tip = [o[0] + d[0] * 22.0, o[1] + d[1] * 22.0];
        overlay.push(Prim::Seg([o, tip], AXES[i], 1.5));
        labels.push(Label {
            pos: [tip[0] + d[0] * 6.0, tip[1] + d[1] * 6.0],
            text: name,
            size: 10.0,
            color: AXES[i],
        });
    }
    (overlay, labels)
}

fn in_tri(t: &[[f32; 2]; 3], p: [f32; 2]) -> bool {
    let s =
        |a: [f32; 2], b: [f32; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    let (d1, d2, d3) = (s(t[0], t[1]), s(t[1], t[2]), s(t[2], t[0]));
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 重ねた図の一覧の分を空けると、全体表示の場面はその下に入る（真ん中は動かない）。戻しても空けたまま
    #[test]
    fn the_scene_goes_under_the_legend() {
        let box_at = |s: f32| [[-s, -s, -s], [s, s, s], [-s, s, -s], [s, -s, s]];
        let sc = Scene3::new(Vec::new(), vec![(1, box_at(10.0).to_vec())]);
        let size = [300.0, 260.0];
        let highest = |cam: &Cam| {
            let k = pixel_scale(&sc, cam, size);
            let y = |c: [f32; 3]| size[1] / 2.0 - cam.view(c)[1] * k;
            let mut m = f32::MAX;
            for i in 0..8 {
                m = m.min(y(
                    [0, 1, 2].map(|a| if i >> a & 1 == 1 { 10.0 } else { -10.0 })
                ));
            }
            m
        };
        let mut cam = Cam::default();
        cam.track(&sc);
        assert!(highest(&cam) < 40.0);
        cam.top = 40.0;
        assert!(highest(&cam) >= 39.9, "{}", highest(&cam));
        let nav = Nav3 {
            reset: true,
            ..Nav3::default()
        };
        cam.apply(&nav, &sc, size);
        assert!(highest(&cam) >= 39.9);
    }

    #[test]
    fn default_view_matches_yz_plot() {
        // 向きが 0 なら 2D の YZ 面の図と同じ（z が右、y が上）
        let c = Cam {
            yaw: 0.0,
            pitch: 0.0,
            ..Cam::default()
        };
        assert_eq!(c.view([0.0, 0.0, 1.0]), [1.0, 0.0, 0.0]);
        assert_eq!(c.view([0.0, 1.0, 0.0]), [0.0, 1.0, 0.0]);
        // 回しても長さは同じ
        let c = Cam::default();
        let v = c.view([1.0, 2.0, 3.0]);
        let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        assert!((n - 14f32.sqrt()).abs() < 1e-5);
    }

    #[test]
    fn rotating_keeps_scale() {
        // 細長い箱（光軸 z に長い）: 向きを変えても全体表示で決めた倍率は変わらない
        let half = [5.0, 5.0, 100.0];
        let radius = (25.0f32 + 25.0 + 10000.0).sqrt();
        let inner = [800.0, 600.0];
        let mut cam = Cam::default();
        cam.fit = Some(cam.extent(half, radius));
        let s0 = cam.scale(inner, half, radius);
        for (yaw, pitch) in [(0.0, 0.0), (1.57, 0.0), (0.3, 1.2), (-2.0, -0.7)] {
            cam.yaw = yaw;
            cam.pitch = pitch;
            assert_eq!(cam.scale(inner, half, radius), s0);
        }
        // 全体表示し直す（fit を捨てる）と今の向きでぴったり入る倍率になる（光軸の方向から見ると大きい）
        cam.yaw = 1.57;
        cam.pitch = 0.0;
        cam.fit = None;
        assert!(cam.scale(inner, half, radius) > 5.0 * s0);
        // 拡大はそのまま掛かる
        cam.fit = Some(cam.extent(half, radius));
        let s1 = cam.scale(inner, half, radius);
        cam.zoom = 2.0;
        assert!((cam.scale(inner, half, radius) - 2.0 * s1).abs() < 1e-3);
    }

    #[test]
    fn parse_scene() {
        let v = json!({
            "meshes": [{ "kind": "glass", "surfaces": [1, 2],
                "pos": [0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 9], "tris": [0, 1, 2, 0, 1, 7] },
                { "kind": "image", "surfaces": [3, 3], "pos": [], "tris": [] }],
            "rays": [{ "field": 2, "cfg": 1, "pts": [[0, 0, 0], [0, 0, 10]] }],
        });
        let s = Scene3::parse(&v, false);
        assert_eq!(s.meshes.len(), 2);
        // 範囲外の番号の三角形は捨てる
        assert_eq!(s.meshes[0].tris.len(), 1);
        assert_eq!(s.meshes[1].kind, Kind::Plate("image".into()));
        assert_eq!(s.rays[0].0, 2);
        assert_eq!(Scene3::parse(&v, true).rays[0].0, 2);
        assert!((s.center[2] - 5.0).abs() < 1e-6);
        assert!(in_tri(&[[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]], [2.0, 2.0]));
        assert!(!in_tri(&[[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]], [8.0, 8.0]));
    }

    /// 一辺 20 の箱（機構部品）
    fn cube(name: &str) -> Value {
        let mut pos = Vec::new();
        for i in 0..8 {
            pos.extend(
                [(i & 1) as f64, ((i >> 1) & 1) as f64, ((i >> 2) & 1) as f64]
                    .map(|x| 20.0 * x - 10.0),
            );
        }
        let tris = [
            0, 1, 3, 0, 3, 2, 4, 6, 7, 4, 7, 5, 0, 4, 5, 0, 5, 1, 2, 3, 7, 2, 7, 6, 0, 2, 6, 0, 6,
            4, 1, 5, 7, 1, 7, 3,
        ];
        json!({ "name": name, "kind": "mech", "surfaces": [0, 0], "pos": pos, "tris": tris.to_vec() })
    }

    fn style(series: &dyn Fn(usize) -> Rgba) -> Style3<'_> {
        Style3 {
            glass: Rgba::hex(0x4A7AA6),
            mirror: Rgba::hex(0xA8AFB8),
            plate: Rgba::hex(0xFFFFFF),
            sensor: Rgba::hex(0xFFAA00),
            mech: Rgba::hex(0x9A8C7A),
            accent: Rgba::hex(0xFF0000),
            series,
        }
    }

    /// 機構部品の網を指すと部品、何も無い所は無し、組合せでない図では面の範囲を持つ要素。
    /// 選んだ部品はアクセント色で塗る
    #[test]
    fn hit_picks_mechanical_part() {
        let sc = Scene3::parse(&json!({ "meshes": [cube("tube")], "rays": [] }), false);
        let mut cam = Cam::default();
        cam.track(&sc);
        let size = [400.0, 300.0];
        let series = |_| Rgba::hex(0x4DB6FF);
        let st = style(&series);
        let pick = |pick_mech, mech_sel| Pick {
            owner: &|_| Some(0),
            sel: None,
            also: &[],
            mech_sel,
            pick_mech,
        };
        let f = frame(
            &sc,
            &cam,
            size,
            &pick(true, Some("tube")),
            &st,
            &StrayLines::default(),
        );
        assert_eq!(f.prims.len(), 12);
        assert_eq!(f.hit([200.0, 150.0]), Owner3::Mech(0));
        assert_eq!(f.hit([20.0, 20.0]), Owner3::None);
        let Prim::Tri(_, c, _) = f.prims[0] else {
            panic!("三角形でない")
        };
        assert_eq!((c.g(), c.0[3]), (0, (0.7f32 * 255.0) as u8));
        let f = frame(
            &sc,
            &cam,
            size,
            &pick(false, None),
            &st,
            &StrayLines::default(),
        );
        assert_eq!(f.hit([200.0, 150.0]), Owner3::El(0));
        // 向きの印は左下に 3 本、字は x・y・z
        assert_eq!(f.overlay.len(), 3);
        assert_eq!(
            f.labels.iter().map(|l| l.text).collect::<Vec<_>>(),
            ["x", "y", "z"]
        );
    }

    /// 光線は短く切り、機構部品に切られた後ろは薄い色
    #[test]
    fn rays_are_cut_short_and_faint_after_a_clip() {
        let sc = Scene3::parse(
            &json!({ "meshes": [], "rays": [{ "field": 1, "faint": 1, "pts": [[0, 0, 0], [0, 0, 10], [0, 0, 20]] }] }),
            false,
        );
        let cam = Cam::default();
        let series = |_| Rgba::rgb(200, 100, 0);
        let f = frame(
            &sc,
            &cam,
            [400.0, 300.0],
            &Pick {
                owner: &|_| None,
                sel: None,
                also: &[],
                mech_sel: None,
                pick_mech: true,
            },
            &style(&series),
            &StrayLines::default(),
        );
        let cols: Vec<Rgba> = f
            .prims
            .iter()
            .map(|p| match p {
                Prim::Seg(_, c, w) => {
                    assert_eq!(*w, 1.0);
                    *c
                }
                Prim::Tri(..) => panic!("三角形は無い"),
            })
            .collect();
        // 半径 10 の 1/40 ずつ: 前後とも 40 本
        assert_eq!(cols.len(), 80);
        assert!(cols.contains(&Rgba::rgb(200, 100, 0).fade(0.85)));
        assert!(cols.contains(&Rgba::rgb(200, 100, 0).fade(0.25)));
    }

    /// 9 つ目からの重ねた物の光線は間を空けて切り、8 つ目までは切れ目が無い
    #[test]
    fn rays_past_the_colors_are_dashed() {
        let sc = |f: usize| {
            let pts = json!([[0, 0, 0], [0, 0, 7], [0, 0, 20]]);
            let v = json!({ "rays": [{ "field": f, "pts": pts }] });
            Scene3::parse(&v, false)
        };
        let drawn = |f: usize| {
            let s = sc(f);
            let l: Vec<_> = pieces(&s, &s.rays[0].1, crate::rays::dash(f - 1)).collect();
            assert!(l.iter().all(|(a, b)| a[2] <= b[2]));
            assert!(l.windows(2).all(|w| w[0].1[2] <= w[1].0[2] + 1e-4));
            l.iter().map(|(a, b)| b[2] - a[2]).sum::<f32>()
        };
        assert!((drawn(8) - 20.0).abs() < 1e-3);
        assert!((drawn(9) / 20.0 - 6.0 / 9.0).abs() < 0.02, "{}", drawn(9));
        assert!((drawn(17) / 20.0 - 1.5 / 4.5).abs() < 0.02);
    }

    #[test]
    fn nav_rotates_pans_zooms_and_resets() {
        let sc = Scene3::parse(&json!({ "meshes": [cube("a")], "rays": [] }), false);
        let size = [400.0, 300.0];
        let mut cam = Cam::default();
        cam.track(&sc);
        let c0 = cam;
        cam.apply(
            &Nav3 {
                drag: Some([10.0, 500.0]),
                ..Nav3::default()
            },
            &sc,
            size,
        );
        assert!((cam.yaw - (c0.yaw + 0.1)).abs() < 1e-6);
        assert_eq!(cam.pitch, PITCH_MAX);
        assert_eq!(cam.pan, [0.0; 2]);
        // 動かす: 画素の動きを場面の半径を 1 とした量に
        let mut p = c0;
        p.apply(
            &Nav3 {
                drag: Some([10.0, 0.0]),
                drag_pans: true,
                ..Nav3::default()
            },
            &sc,
            size,
        );
        let s = c0.scale(inner(size), sc.half, sc.radius);
        assert!((p.pan[0] - 10.0 / (s * sc.radius)).abs() < 1e-6);
        assert_eq!(p.yaw, c0.yaw);
        p.apply(
            &Nav3 {
                zoom: Some(2.0),
                keys: [true, false, false, false],
                ..Nav3::default()
            },
            &sc,
            size,
        );
        assert_eq!(p.zoom, 2.0);
        assert!((p.yaw - (c0.yaw - TURN)).abs() < 1e-6);
        p.apply(
            &Nav3 {
                reset: true,
                ..Nav3::default()
            },
            &sc,
            size,
        );
        assert_eq!((p.yaw, p.zoom, p.pan), (c0.yaw, 1.0, [0.0; 2]));
        assert!(p.fit.is_some());
    }

    #[test]
    fn pan_on_a_tiny_view_stays_finite() {
        let sc = Scene3 {
            half: [1.0, 1.0, 1.0],
            radius: 1.0,
            ..Default::default()
        };
        for size in [[32.0, 32.0], [10.0, 400.0], [0.0, 0.0]] {
            let mut cam = Cam::default();
            cam.apply(
                &Nav3 {
                    drag: Some([10.0, 5.0]),
                    drag_pans: true,
                    ..Nav3::default()
                },
                &sc,
                size,
            );
            cam.apply(
                &Nav3 {
                    shift: [3.0, 3.0],
                    ..Nav3::default()
                },
                &sc,
                size,
            );
            assert!(
                cam.pan.iter().all(|v| v.is_finite()),
                "{size:?} {:?}",
                cam.pan
            );
        }
    }
}
