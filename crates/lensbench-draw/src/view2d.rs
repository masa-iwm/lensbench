//! レイアウトの 2D 表示。段に分ける:
//!
//! 1. [`fit`]・[`Fit::xform`]：図の範囲から画面への写し方（拡大縮小・移動はツールキットの側が操作から決めて渡す）
//! 2. [`scene`]：画面の上の形（BS・玉・機構部品・開口・要素の名前・寸法線）を求める。塗らず、ポインタも見ない
//! 3. [`hits`]：ポインタの下にある要素・寸法線・寸法の数字・玉の面の範囲・機構部品
//! 4. [`paint`]：塗る形の並び（指した機構部品の名前だけ 3 の結果を使う）
//!
//! 座標はツールキットの画素（下が正）で、図の矩形と同じ原点。字の大きさだけはツールキットに測ってもらう
//! （[`scene`] の `measure`）。

use crate::color::Rgba;
use crate::geom::{anchor, bounds, join, v2, Align, Rect2, V2};
use crate::layout::AxisStep;
use crate::poly::{clip_line, inside, thin};
use crate::prim::{Font, Prim, Text};
use crate::shapes::{Ray2, Shapes};
use std::borrow::Cow;

/// serve の `layout` の玉・鏡の断面
#[derive(Debug, Clone, Default)]
pub struct Solid {
    pub mirror: bool,
    pub surfaces: [usize; 2],
    pub pts: Vec<[f64; 2]>,
}

/// serve の `layout` の結果（図の座標 [z, y] の mm。持ち主はツールキットの側）
#[derive(Debug, Clone, Copy)]
pub struct Layout2<'a> {
    pub solids: &'a Shapes<Solid>,
    /// 像面・物体面などの線（種類・面の番号・点）
    pub plates: &'a [(String, usize, Vec<[f64; 2]>)],
    /// 機構部品の名前と、壁の断面の四角
    pub mechs: &'a [(String, Vec<Vec<[f64; 2]>>)],
    /// 光線の色の番号（[`crate::rays`]）と点
    pub rays: &'a Shapes<Ray2>,
    /// 面の頂点
    pub vertices: &'a [Option<[f64; 2]>],
    /// 面ごとの、その面を出た後の光軸の向きと進む長さ [mm]（[`crate::layout::LayoutData::axes`]）
    pub axes: &'a [Option<AxisStep>],
    /// 絞りの面と、その半径 [mm]
    pub stop: Option<usize>,
    pub stop_semi: Option<f64>,
    /// 薄く重ねる外形（[`crate::layout::LayoutData::ends`]）
    pub ends: &'a [Vec<[f64; 2]>],
}

/// 要素の種類のうち、図の描き方が違うもの
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// ビームスプリッター（キューブ）
    Splitter,
    Mirror,
    Stop,
    /// 開口・遮蔽
    Aperture,
    /// ほかの要素（玉・平板・プリズムなど）
    Other,
}

/// 経路に沿った要素 1 つ（文書から読んだもの）
#[derive(Debug, Clone)]
pub struct Elem {
    pub kind: Kind,
    /// 要素の面の範囲（最初・最後）。無ければ図に出ない
    pub span: Option<[usize; 2]>,
    /// 名前の字
    pub label: String,
    /// 図に描く半径 [mm]
    pub semi: f64,
    /// 開口が光を遮る所の外までの半径 [mm]（開口だけ）
    pub ap_extent: f64,
    /// BS の一辺 [mm]（BS だけ）
    pub bs_size: f64,
    /// キューブの BS か
    pub cube: bool,
    /// 開口・遮蔽が断面で光を遮る区間（要素の真ん中から縦の向きの [mm]）
    pub ap: Vec<(f64, f64)>,
}

/// 寸法線 1 本（図の座標の両端。出す字は [`Doc2::gap_text`]）
#[derive(Debug, Clone)]
pub struct Gap {
    /// 寸法の番号（要素 g の後の空気。ツールキットの側の決まり）
    pub g: usize,
    pub a: [f64; 2],
    pub b: [f64; 2],
    /// a から光軸に沿って間隔の長さだけ進む向きと長さ [mm]（[`crate::layout::LayoutData::gap`]）。寸法線はこれを引く（偏心した
    /// 要素の頂点は光軸から外れるので、両端を結んだ線は使わない）
    pub along: [f64; 2],
    /// 途中で切った寸法線（遠い物体から。a は図に描く始まりで、本当の端ではない）
    pub cut: bool,
}

/// 文書と画面の状態のうち、図に効くもの
#[derive(Clone, Copy)]
pub struct Doc2<'a> {
    pub elems: &'a [Elem],
    pub gaps: &'a [Gap],
    /// 寸法線 g に出す数（図に見える寸法線だけ組む）
    pub gap_text: &'a dyn Fn(usize) -> String,
    /// 前の絞りの半径 [mm]（絞りの面の半径が無いとき）
    pub lead_semi: f64,
    /// 先頭に自動で置く絞り（要素ではない）があるか、それを選んでいるか
    pub lead_stop: bool,
    pub lead_sel: bool,
    /// 選んだ要素・寸法
    pub sel: Option<usize>,
    /// 選んだ群の要素（要素と同じく縁を太く）
    pub also: &'a [usize],
    pub dim: Option<usize>,
    /// 面の表で選んだ面
    pub hl_surf: Option<usize>,
}

/// 要素も選びも無い（カタログの品の断面など、図だけを描くとき）
impl Default for Doc2<'_> {
    fn default() -> Self {
        Doc2 {
            elems: &[],
            gaps: &[],
            gap_text: &|_| String::new(),
            lead_semi: 0.0,
            lead_stop: false,
            lead_sel: false,
            sel: None,
            also: &[],
            dim: None,
            hl_surf: None,
        }
    }
}

/// 色（ツールキットの見た目の設定から）
pub struct Style2<'a> {
    pub accent: Rgba,
    /// 名前・寸法などの弱い字
    pub weak: Rgba,
    pub glass: Rgba,
    pub mirror: Rgba,
    pub mech_fill: Rgba,
    pub mech_line: Rgba,
    /// 光軸の破線
    pub axis: Rgba,
    /// 像面の線・検出器のセンサの線
    pub image: Rgba,
    pub sensor: Rgba,
    /// 視野・構成ごとの色（0 始まり）
    pub series: &'a dyn Fn(usize) -> Rgba,
}

/// 図の座標 [z, y] から画面へ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Xform {
    pub center: V2,
    pub cz: f64,
    pub cy: f64,
    /// 図の 1 mm の画面の長さ [px]
    pub s: f64,
}

impl Xform {
    pub fn to(&self, p: [f64; 2]) -> V2 {
        v2(
            self.center.x + ((p[0] - self.cz) * self.s) as f32,
            self.center.y - ((p[1] - self.cy) * self.s) as f32,
        )
    }

    /// 画面の点の、図の座標（[`Xform::to`] の逆）
    pub fn from(&self, p: V2) -> [f64; 2] {
        [
            self.cz + (p.x - self.center.x) as f64 / self.s,
            self.cy - (p.y - self.center.y) as f64 / self.s,
        ]
    }
}

/// 図の座標の原点（グローバル座標の基準の面の頂点）の印: 丸と、2 つの軸の正の向きの線
pub fn origin_mark(xf: Xform, color: Rgba) -> Vec<Prim<'static>> {
    let o = xf.to([0.0, 0.0]);
    let r = 3.5;
    vec![
        Prim::Ring(o, r, color, 1.5),
        Prim::Seg([o + v2(r, 0.0), o + v2(18.0, 0.0)], color, 1.5),
        Prim::Seg([o - v2(0.0, r), o - v2(0.0, 18.0)], color, 1.5),
    ]
}

/// カーソルの座標の色（字・弱い字・図の地）
#[derive(Debug, Clone, Copy)]
pub struct CursorLook {
    pub ink: Rgba,
    pub weak: Rgba,
    pub back: Rgba,
}

/// 図 `rect` の点 `at` を指している間に出す物: 端から端までのクロスライン、原点の印、座標の字 `text`。
/// 字は左下の縮尺の右、右下の拡大縮小の道具に当たる狭い図では縮尺の上
pub fn cursor(
    xf: Xform,
    rect: Rect2,
    at: V2,
    text: String,
    look: CursorLook,
    measure: &mut Measure,
) -> Vec<Prim<'static>> {
    // 太さ 1 の線は画素の真ん中に（ぼけない）
    let c = v2(at.x.floor() + 0.5, at.y.floor() + 0.5);
    let line = look.weak.fade(0.45);
    let mut out = vec![
        Prim::Seg([v2(rect.left(), c.y), v2(rect.right(), c.y)], line, 1.0),
        Prim::Seg([v2(c.x, rect.top()), v2(c.x, rect.bottom())], line, 1.0),
    ];
    out.extend(origin_mark(xf, look.weak));
    let font = Font::Prop(12.0);
    let size = measure(&text, font);
    let bar = crate::scale::auto_length(xf.s, crate::scale::max_width(rect.width()));
    let x = 12.0 + ((bar.unwrap_or(0.0) * xf.s) as f32).max(40.0) + 16.0;
    let tools = crate::nav::tool_rects(rect, false);
    let right = tools.first().map_or(rect.right(), |t| t.1.left());
    let pos = if rect.left() + x + size.x + 8.0 < right {
        v2(rect.left() + x, rect.bottom() - 6.0 - size.y)
    } else {
        v2(rect.left() + 12.0, rect.bottom() - 30.0 - size.y)
    };
    let pad = v2(2.0, 2.0);
    out.push(Prim::Fill(
        Rect2::from_min_size(pos - pad, size + pad * 2.0),
        look.back.fade(0.8),
    ));
    out.push(Prim::Text(Text {
        pos,
        align: [Align::Min, Align::Min],
        text: text.into(),
        font,
        color: look.ink,
    }));
    out
}

/// 図を収める範囲と、全体を収める縮尺
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    /// 図を描く所（余白と寸法線の分を除いた所）
    pub inner: Rect2,
    /// 全体が収まる 1 mm の長さ [px]
    pub fit: f64,
    /// 図の範囲の真ん中 [z, y]
    pub center: [f64; 2],
}

impl Fit {
    /// 移動 `pan` [px] と拡大 `exp(zoom_log)` を当てた写し方
    pub fn xform(&self, pan: V2, zoom_log: f32) -> Xform {
        Xform {
            center: self.inner.center() + pan,
            cz: self.center[0],
            cy: self.center[1],
            s: self.fit * (zoom_log as f64).exp(),
        }
    }
}

/// 2D の図の拡大縮小・移動: 全体表示からの移動 `pan` [px] と、拡大の倍率の対数 `log`
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Zoom2 {
    pub log: f32,
    pub pan: V2,
}

impl Zoom2 {
    /// 画面の点 c を中心に f 倍する（c の下の図の点は動かない）。fit_center は全体表示の中心
    pub fn zoom_about(&mut self, fit_center: V2, c: V2, f: f32) {
        let old = self.log;
        self.log = (self.log + f.ln()).clamp(-3.0, 8.0);
        let k = (self.log - old).exp();
        let o = fit_center + self.pan;
        self.pan = (o - c) * k + c - fit_center;
    }

    /// 操作 pz を当てる（戻る・進むは先に [`crate::nav::History::step`] で）。inner は図を描く所（画面。全体表示の
    /// ときの中心はその中心）。囲んで拡大は、余白を除いた描く所いっぱいに広げる（図の場所全体で決めると囲んだ所の
    /// 端が切れる）
    pub fn apply(&mut self, pz: &crate::nav::PanZoom, inner: Rect2) {
        let pz = pz
            .area
            .and_then(|b| crate::nav::zoom_to_box(inner, b))
            .unwrap_or(*pz);
        self.pan += pz.pan;
        if let Some(c) = pz.at {
            self.zoom_about(inner.center(), c, pz.zoom);
        }
        if pz.reset {
            *self = Zoom2::default();
        }
    }
}

/// これより低い図では要素の名前・寸法の数字を選んだ・指したものだけにする [px]
pub const LOW_FIGURE: f32 = 120.0;

/// 名前・寸法を、図の端からこれだけ離す [px]
pub(crate) const LABEL_EDGE: f32 = 6.0;

/// 図の範囲（上に要素の名前 1 行、下に寸法線の分の余白。`empty` は要素が無い。`top` は重ねた図の一覧の高さ
/// [`crate::legend::Legend::height`]）を矩形 `rect` に収める。描くものが無ければ None
pub fn fit(l: &Layout2, rect: Rect2, empty: bool, top: f32) -> Option<Fit> {
    let plates = l.plates.iter().flat_map(|p| &p.2);
    let mechs = l.mechs.iter().flat_map(|m| m.1.iter().flatten());
    let ends = l.ends.iter().flatten();
    let shapes = join(l.solids.bounds(), l.rays.bounds());
    let [lo, hi] = join(shapes, bounds(plates.chain(mechs).chain(ends)));
    if !lo[0].is_finite() {
        return None;
    }
    // 余白と寸法線の分（要素が無ければ 0）。低い図では図に比べて小さく（固定だと内側が無くなり縮尺が極端に小さかった）
    let pad = v2(
        24.0_f32.min(rect.width() * 0.05),
        16.0_f32.min(rect.height() * 0.08),
    );
    let inner = rect.shrink2(pad);
    // 上の名前の分が無いと、いちばん大きい要素の名前が図の中へ寄せられて玉に重なる
    let (name_room, dim_room) = if empty {
        (0.0, 0.0)
    } else {
        let h = rect.height();
        (16.0_f32.min(h * 0.08), 44.0_f32.min(h * 0.25))
    };
    // 一覧のすぐ下は余白が無いので、名前 1 行と、名前と要素の間の分を空ける
    let under = if top > 0.0 { pad.y } else { 0.0 };
    let top = inner.min.y.max(rect.min.y + top + under) + name_room;
    let inner = Rect2::from_min_max(
        v2(inner.min.x, top),
        v2(inner.max.x, (inner.max.y - dim_room).max(top + 1.0)),
    );
    let w = (hi[0] - lo[0]).max(1e-6);
    let h = (hi[1] - lo[1]).max(1e-6);
    Some(Fit {
        inner,
        fit: (inner.width() as f64 / w).min(inner.height() as f64 / h),
        center: [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0],
    })
}

/// BS（経路に沿った要素 k）の正方形と、分ける面
#[derive(Debug, Clone)]
pub struct Cube {
    pub k: usize,
    pub sq: Vec<V2>,
    pub diag: [V2; 2],
}

/// 玉の断面（BS のものは [`Cube`]）
#[derive(Debug, Clone)]
pub struct Body {
    /// 持ち主の要素（経路に沿った番号）
    pub k: Option<usize>,
    /// [`Layout2::solids`] の番号
    pub solid: usize,
    pub poly: Vec<V2>,
    pub mirror: bool,
    pub surfaces: [usize; 2],
}

/// 要素の印: 名前と、開口・絞りの当たり
#[derive(Debug, Clone)]
pub struct Mark {
    pub k: usize,
    pub kind: Kind,
    /// 要素の真ん中
    pub pos: V2,
    /// 画面の上の光軸の向きと、名前を出す側（光軸に垂直）
    pub u: V2,
    pub n: V2,
    /// 名前を出す半径 [px]
    pub r: f32,
    /// 開口・遮蔽が光を遮る区間（pos から n の向きの [px]）
    pub ap: Vec<(f32, f32)>,
    /// 名前の範囲（字は [`Elem::label`]）
    pub label: Rect2,
    /// 名前を置く空いた所が無い（選んだ・指したときだけ描く）
    pub tight: bool,
    pub sel: bool,
}

/// 寸法線
#[derive(Debug, Clone)]
pub struct Dim {
    pub g: usize,
    pub sel: bool,
    /// 頂点から寸法線への細い線 2 本
    pub thin: [[V2; 2]; 2],
    /// 寸法線と、その始まりの向き（矢印は長さが 12 px を超えるときだけ）
    pub seg: [V2; 2],
    pub dir: V2,
    pub arrows: bool,
    /// 途中で切った寸法線の、切った端（引き出し線と矢印の代わりに切った印を描く）
    pub cut: Option<V2>,
    /// 数字の範囲と字
    pub text: Rect2,
    pub num: String,
    /// 数字がほかの寸法の数字に重なる（選んだ・指したときだけ描く）
    pub tight: bool,
}

/// 途中で切った寸法線のいちばん短い長さ [px]（光線を描いていない図でも、切った印と矢印が入る）
const CUT_MIN: f32 = 40.0;

/// 画面の上の形
#[derive(Debug, Clone, Default)]
pub struct Scene {
    pub cubes: Vec<Cube>,
    pub bodies: Vec<Body>,
    /// 要素の面のうち板の線で描くもの（理想レンズなど）の持ち主と線
    pub planes: Vec<(usize, Vec<V2>)>,
    /// 面の表で選んだ面を持つ玉の縁（閉じた線）と、その面の頂点
    pub hl: Vec<Vec<V2>>,
    pub hl_vertex: Option<(V2, usize)>,
    /// 機構部品の名前と壁の断面
    pub mechs: Vec<(String, Vec<Vec<V2>>)>,
    /// 絞りの面の中心・光軸に垂直な向き・半径 [px]
    pub stop: Option<(V2, V2, f32)>,
    /// 先頭に自動で置く絞り（要素ではない）があるか、それを選んでいるか
    pub lead: bool,
    pub lead_sel: bool,
    pub marks: Vec<Mark>,
    pub dims: Vec<Dim>,
    /// 選んだ要素・群の要素（縁を太く）
    pub sel: Vec<usize>,
    /// 要素ごとの画面の上の光軸の向き・真ん中
    pub axes: Vec<V2>,
    pub mids: Vec<Option<V2>>,
    /// 要素ごとの、真ん中から前の要素と次の要素へ向かう向きに測った端までの長さ [px]（隣が無ければ光軸に沿って）
    pub reach: Vec<[f32; 2]>,
    /// 像面の頂点
    pub image: Option<V2>,
}

impl Scene {
    /// 描く字（要素の名前と寸法の数字）の範囲
    pub fn texts(&self) -> Vec<Rect2> {
        let names = self.marks.iter().filter(|m| !m.tight).map(|m| m.label);
        let nums = self.dims.iter().filter(|d| !d.tight).map(|d| d.text);
        names.chain(nums).filter(Rect2::is_positive).collect()
    }

    /// カタログの行を落とす所を決める物（[`Spots`]）
    pub fn spots(&self) -> Spots<'_> {
        Spots {
            mids: &self.mids,
            axes: &self.axes,
            reach: &self.reach,
            image: self.image,
        }
    }
}

/// 要素ごとの画面の上の真ん中・光軸の向き・端までの長さと、像面の頂点。カタログの行を図に落とす所と、その印を決める
#[derive(Debug, Clone, Copy)]
pub struct Spots<'a> {
    pub mids: &'a [Option<V2>],
    pub axes: &'a [V2],
    pub reach: &'a [[f32; 2]],
    pub image: Option<V2>,
}

impl Spots<'_> {
    fn mid(&self, k: usize) -> Option<V2> {
        self.mids.get(k).copied().flatten()
    }

    fn axis(&self, k: usize) -> V2 {
        self.axes.get(k).copied().unwrap_or(v2(1.0, 0.0))
    }

    /// 点 q に一番近い要素と、その真ん中（機構部品を置く要素）
    pub fn nearest(&self, q: V2) -> Option<(usize, V2)> {
        (self.mids.iter().enumerate())
            .filter_map(|(k, m)| m.map(|m| (k, m)))
            .min_by(|a, b| (a.1 - q).length().total_cmp(&(b.1 - q).length()))
    }

    /// 要素が n 個の並びへ、点 q に落として差し込む番号: 一番近い要素の真ん中より光軸の先なら後ろ、手前なら前
    pub fn insert_at(&self, q: V2, n: usize) -> usize {
        self.nearest(q)
            .map_or(n, |(k, m)| {
                k + usize::from((q - m).dot(self.axis(k)) >= 0.0)
            })
            .min(n)
    }

    /// 要素 k の真ん中と、前（side = 0）か次（side = 1）の側の端までの長さ
    fn end(&self, k: usize, side: usize) -> Option<(V2, f32)> {
        let r = self.reach.get(k).map_or(0.0, |r| r[side]);
        self.mid(k).map(|m| (m, r))
    }

    /// 番号 at に差し込む印の線の両端（光軸に垂直。前後の要素の真ん中を結ぶ線の上で、端と端の間。先頭なら要素の外、
    /// 最後なら像面（足した要素は、像面までだった空気の後ろに入る）。要素が無ければ点 center）
    pub fn insert_mark(&self, at: usize, center: V2) -> [V2; 2] {
        let before = at.checked_sub(1);
        let p = match (before.and_then(|k| self.end(k, 1)), self.end(at, 0)) {
            (Some((a, ra)), Some((b, rb))) => {
                let d = (b - a).length();
                a + (b - a).normalized() * ((d + ra - rb) / 2.0).clamp(0.0, d)
            }
            (Some((a, r)), None) => match self.image.filter(|_| at >= self.mids.len()) {
                Some(p) => p,
                None => a + self.axis(at - 1) * (r + 24.0),
            },
            (None, Some((b, r))) => b - self.axis(at) * (r + 24.0),
            (None, None) => center,
        };
        let u = match (self.image, self.mids.last()) {
            // BS・ミラーの光軸は入ってくる向きなので、最後は像面への向きに測る
            (Some(p), Some(&Some(m))) if at >= self.mids.len() && (p - m).length() > 1.0 => {
                (p - m).normalized()
            }
            _ => self.axis(at.min(self.axes.len().saturating_sub(1))),
        };
        let n = v2(u.y, -u.x) * 40.0;
        [p - n, p + n]
    }
}

/// 字 text を font で組んだ大きさを測る（ツールキットの側）
pub type Measure<'a> = dyn FnMut(&str, Font) -> V2 + 'a;

/// 画面の上の形を求める。rect は名前・寸法を置いてよい範囲（重ねた図の一覧があれば [`crate::legend::Legend::below`]）、
/// inner は [`Fit::inner`]
pub fn scene(
    l: &Layout2,
    doc: &Doc2,
    xf: Xform,
    rect: Rect2,
    inner: Rect2,
    measure: &mut Measure,
) -> Scene {
    let to = |p: [f64; 2]| xf.to(p);
    let s = xf.s;
    // 名前・寸法を寄せる、図の見える範囲
    let view_area = rect.shrink(LABEL_EDGE);
    let elems = doc.elems;
    let kind = |k: usize| elems[k].kind;
    // 要素ごとの、画面の上での光軸の向き（矢印キー・ドラッグを画面の向きに合わせる）
    let vtx = |j: usize| l.vertices.get(j).copied().flatten().map(to);
    // 面 j へ入ってくる向き（前の面を出た後の光軸。長さ 0 の区間は要素の置き方の傾きなので見ない）
    let incoming = |j: usize| {
        let steps = l.axes.get(..j)?.iter().rev().flatten();
        steps
            .filter(|(_, len)| *len > 0.0)
            .find_map(|&([h, v, _], _)| {
                // 図の面に垂直な光軸は向きが決まらない
                (h.hypot(v) > 1e-3).then(|| v2(h as f32, -v as f32).normalized())
            })
    };
    let axes: Vec<V2> = elems
        .iter()
        .map(|e| {
            let sp = e.span?;
            // BS は入ってくる向き（反射側へ進むと、前後の面の差は光軸の向きにならない）
            if e.kind == Kind::Splitter {
                return incoming(sp[0]);
            }
            let (a, b) = (vtx(sp[0])?, vtx(sp[1])?);
            let u = b - a;
            if u.length() > 1.0 {
                return Some(u.normalized());
            }
            // 面が 1 枚（鏡・絞り）: 入ってくる向き
            incoming(sp[0])
        })
        .map(|u| u.unwrap_or(V2::X))
        .collect();
    let at_surface = |j: usize| {
        elems
            .iter()
            .position(|e| e.span.is_some_and(|sp| sp[0] <= j && j <= sp[1]))
    };
    let owner = |sd: &Solid| at_surface(sd.surfaces[0]);
    // BS: serve の断面（キューブの半分の直角プリズム = 直角三角形）から正方形と分ける面を作る。
    // 反射側へ進むと、通るのは片方の半分だけなので、もう半分は直角の頂点を斜辺の中点で折り返して補う
    let is_bs = |k: Option<usize>| k.is_some_and(|k| kind(k) == Kind::Splitter);
    let mut cubes = Vec::new();
    let mut bs_center: Vec<Option<V2>> = vec![None; elems.len()];
    for k in 0..elems.len() {
        if kind(k) != Kind::Splitter {
            continue;
        }
        let Some([sq, diag]) = l
            .solids
            .iter()
            .filter(|sd| owner(sd) == Some(k))
            .find_map(|sd| cube_of_prism(&sd.pts))
        else {
            continue;
        };
        let sq: Vec<V2> = sq.iter().map(|&q| to(q)).collect();
        let diag = [to(diag[0]), to(diag[1])];
        bs_center[k] = Some(diag[0] + (diag[1] - diag[0]) / 2.0);
        cubes.push(Cube { k, sq, diag });
    }
    // 形を別に持つ BS の立体（六角柱の半分。前後の面が同じ面）は、キューブにならないのでそのまま描く。分ける面が図に
    // 斜めのキューブ（XZ の図など）も、半分の外形が三角形でないのでそのまま描く。半分どうしの外形が同じなら 1 つだけ
    let cubed = |k: Option<usize>| k.is_some_and(|k| cubes.iter().any(|c: &Cube| c.k == k));
    let halves: Vec<&Solid> = l
        .solids
        .iter()
        .filter(|sd| owner(sd).is_some_and(|k| elems[k].cube))
        .collect();
    let again = |sd: &Solid| {
        halves
            .iter()
            .take_while(|h| !std::ptr::eq(**h, sd))
            .any(|h| owner(h) == owner(sd) && same_outline(&h.pts, &sd.pts))
    };
    // 往復で 2 回目に通るキューブは、どの要素の面でもない立体で来る。1 回目の形に重ねて描かない
    let square = |sd: &Solid| cube_of_prism(&sd.pts).map(|[sq, _]| sq);
    let passed = |sd: &Solid| {
        halves.iter().any(|h| {
            same_outline(&h.pts, &sd.pts)
                || matches!((square(h), square(sd)), (Some(a), Some(b)) if same_outline(&a, &b))
        })
    };
    let bodies: Vec<Body> = l
        .solids
        .iter()
        .enumerate()
        .filter_map(|(solid, sd)| {
            let k = owner(sd);
            let drawn = sd.surfaces[0] == sd.surfaces[1];
            let half = k.is_some_and(|k| elems[k].cube) && !again(sd);
            let shown = match k {
                None => !passed(sd),
                _ if is_bs(k) => (drawn || half) && !cubed(k),
                _ => true,
            };
            shown.then(|| Body {
                k,
                solid,
                poly: sd.pts.iter().map(|&q| to(q)).collect(),
                mirror: sd.mirror,
                surfaces: sd.surfaces,
            })
        })
        .collect();
    let planes = l
        .plates
        .iter()
        .filter(|p| p.0 != "evaluation")
        .filter_map(|(_, j, pts)| Some((at_surface(*j)?, pts.iter().map(|&q| to(q)).collect())))
        .collect();
    let closed = |pts: &[[f64; 2]]| {
        let mut v: Vec<V2> = pts.iter().map(|&q| to(q)).collect();
        if let Some(f) = v.first().copied() {
            v.push(f);
        }
        v
    };
    let (hl, hl_vertex) = match doc.hl_surf {
        Some(j) => (
            l.solids
                .iter()
                .filter(|sd| sd.surfaces[0] <= j && j <= sd.surfaces[1])
                .map(|sd| closed(&sd.pts))
                .collect(),
            l.vertices.get(j).copied().flatten().map(|v| (to(v), j)),
        ),
        None => (Vec::new(), None),
    };
    let mechs = l
        .mechs
        .iter()
        .map(|(name, quads)| {
            let polys = quads
                .iter()
                .map(|q| q.iter().map(|&p| to(p)).collect())
                .collect();
            (name.clone(), polys)
        })
        .collect();
    // 絞り（面の上下に短い線）。絞りの要素なら、その光軸に垂直に
    let stop = l.stop.and_then(|j| {
        let c = vtx(j)?;
        let r = (l.stop_semi.unwrap_or(doc.lead_semi) * s) as f32;
        let u = at_surface(j)
            .and_then(|k| axes.get(k).copied())
            .unwrap_or(V2::X);
        Some((c, v2(u.y, -u.x), r))
    });
    // 要素の名前（鏡・絞り・BS など玉で描かれない要素は頂点の位置に）
    let mut mids = vec![None; elems.len()];
    let mut marks: Vec<Mark> = Vec::new();
    // 名前を置きたい所・1 行ずらす量・収める範囲
    let mut spots: Vec<(Rect2, f32, Option<Rect2>)> = Vec::new();
    for (k, e) in elems.iter().enumerate() {
        let Some(sp) = e.span else { continue };
        let Some(front) = vtx(sp[0]) else {
            continue;
        };
        let u = axes.get(k).copied().unwrap_or(V2::X);
        // 名前は要素の真ん中から
        let pos = if let Some(c) = bs_center[k] {
            // BS は立方体の中心（反射側へ進むと、出る面は光軸の先にない）
            c
        } else if e.kind == Kind::Splitter {
            front + u * (e.bs_size * s) as f32 / 2.0
        } else {
            vtx(sp[1]).map_or(front, |b| front + (b - front) / 2.0)
        };
        mids[k] = Some(pos);
        let sel = doc.sel == Some(k) || doc.also.contains(&k);
        let r = (if e.kind == Kind::Aperture {
            e.ap_extent + 14.0 / s
        } else {
            e.semi
        }
        .max(1.0)
            * s) as f32;
        // 名前は光軸に垂直に、要素の外へ（折り曲げなしなら上。鏡は折れた先と重ならないよう反対側）
        let n = v2(u.y, -u.x) * if e.kind == Kind::Mirror { -1.0 } else { 1.0 };
        let ap =
            e.ap.iter()
                .map(|(a, b)| ((a * s) as f32, (b * s) as f32))
                .collect();
        let across_y = n.y.abs() >= n.x.abs();
        let (label_pos, align) = if across_y {
            let y = if n.y < 0.0 {
                pos.y - r - 10.0
            } else {
                pos.y + r + 10.0
            };
            (
                v2(pos.x, y),
                if n.y < 0.0 {
                    [Align::Center, Align::Max]
                } else {
                    [Align::Center, Align::Min]
                },
            )
        } else if n.x < 0.0 {
            (v2(pos.x - r - 10.0, pos.y), [Align::Max, Align::Center])
        } else {
            (v2(pos.x + r + 10.0, pos.y), [Align::Min, Align::Center])
        };
        let size = measure(&e.label, Font::Prop(11.0));
        // 要素が少しでも見えていれば、光軸に垂直な向きに図の中へ寄せる（要素がはみ出ても名前は見える。
        // 光軸の向きは下のとおり）。要素が全部図の外なら寄せない
        let label = anchor(align, label_pos, size);
        let keep = Rect2::from_center_size(pos, V2::splat(2.0 * r)).intersects(rect);
        let label = if keep {
            let (off, along) = if across_y { (1, 0) } else { (0, 1) };
            let label = keep_in(label, view_area, off);
            // 要素の真ん中が図の中なら、光軸の向きにも寄せる（図の左右の端にある要素の長い名前が切れない）
            let (lo, hi) = (view_area.min.at(along), view_area.max.at(along));
            match (lo..=hi).contains(&pos.at(along)) {
                true => keep_in(label, view_area, along),
                false => label,
            }
        } else {
            label
        };
        // 前の要素の名前と重なれば 1 行ずつずらす（近い 2 枚の札の字が重なっていた）。図の中へ寄せた後で比べる（前は寄せる前に比べていて、2 枚とも図の端へ寄せると同じ行に重なった）
        let away = if across_y && n.y >= 0.0 { 1.0 } else { -1.0 };
        spots.push((label, away * (size.y + 2.0), keep.then_some(view_area)));
        marks.push(Mark {
            k,
            kind: e.kind,
            pos,
            u,
            n,
            r,
            ap,
            label,
            tight: false,
            sel,
        });
    }
    for (m, spot) in marks.iter_mut().zip(name_spots(&spots)) {
        m.tight = spot.is_none();
        m.label = spot.unwrap_or(m.label);
    }
    // 玉・キューブの形の端まで。折り曲げる要素の光軸は入ってくる向きなので、隣の要素のある向きに測る
    let mut reach = vec![[0.0_f32; 2]; elems.len()];
    let shapes = (bodies.iter().filter_map(|b| Some((b.k?, &b.poly))))
        .chain(cubes.iter().map(|c| (c.k, &c.sq)));
    for (k, poly) in shapes {
        let Some(m) = mids[k] else { continue };
        let u = axes.get(k).copied().unwrap_or(V2::X);
        let to = |i: Option<usize>, or: V2| {
            let next = i.and_then(|i| mids.get(i).copied().flatten());
            next.map_or(or, |p| (p - m).normalized())
        };
        let dirs = [to(k.checked_sub(1), u * -1.0), to(Some(k + 1), u)];
        for (r, u) in reach[k].iter_mut().zip(dirs) {
            *r = poly.iter().map(|&q| (q - m).dot(u)).fold(*r, f32::max);
        }
    }
    let dim_y = inner.bottom() + 26.0;
    // 縦の寸法線を光軸からどれだけ離すか（要素の半径の最大 + 余白）
    let vr = (elems.iter().map(|e| e.semi).fold(doc.lead_semi, f64::max) * s) as f32 + 24.0;
    // 寸法線は、間隔の両側の要素（光軸の区間を要素の半径の最大だけ広げた所）が少しでも見えている間だけ描く
    let mut dims: Vec<Dim> = doc
        .gaps
        .iter()
        .map(|gp| (gp, to(gp.a), to(gp.b)))
        .filter(|&(_, a, b)| Rect2::from_two_pos(a, b).expand(vr).intersects(rect))
        .map(|(gp, a, b)| {
            let sel = doc.dim == Some(gp.g);
            let num = (doc.gap_text)(gp.g);
            let size = measure(&num, Font::Mono(11.0));
            // 光軸の向き（横・縦に近ければそろえる）と、a から光軸に沿って進んだ端
            let v = v2((gp.along[0] * s) as f32, (-gp.along[1] * s) as f32);
            let (a, v) = if gp.cut && v.length() < CUT_MIN {
                let v = v.normalized() * CUT_MIN;
                (b - v, v)
            } else {
                (a, v)
            };
            let u = if v.y.abs() < 1.0 || v.y.abs() < 0.02 * v.x.abs() {
                V2::X
            } else if v.x.abs() < 1.0 || v.x.abs() < 0.02 * v.y.abs() {
                V2::Y
            } else {
                v.normalized()
            };
            let foot = a + u * v.dot(u);
            // 引き出し線は光軸に垂直に、偏心した頂点の高さから
            let b = b - u * (b - foot).dot(u);
            let (thin, seg, dir, arrows, at, align) = if u == V2::X {
                // 横の間隔: 図の下にそろえる
                let (x0, x1) = (a.x.min(foot.x), a.x.max(foot.x));
                (
                    [[a, v2(a.x, dim_y + 4.0)], [b, v2(b.x, dim_y + 4.0)]],
                    [v2(x0, dim_y), v2(x1, dim_y)],
                    V2::X,
                    x1 - x0 > 12.0,
                    v2(along_in(x0, x1, view_area.range(0), size.x), dim_y - 3.0),
                    [Align::Center, Align::Max],
                )
            } else if u == V2::Y {
                // 縦の間隔（折り曲げの後）: 光軸の右に
                // 横の寸法線を図の下にそろえるのと同じく、光軸がはみ出ても寸法線は図の中へ寄せる
                let x = (a.x.max(b.x) + vr)
                    .min(view_area.right() - size.x - 5.0)
                    .max(view_area.left());
                let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
                (
                    [[a, v2(x + 4.0, a.y)], [b, v2(x + 4.0, b.y)]],
                    [v2(x, y0), v2(x, y1)],
                    V2::Y,
                    y1 - y0 > 12.0,
                    v2(x + 5.0, along_in(y0, y1, view_area.range(1), size.y)),
                    [Align::Min, Align::Center],
                )
            } else {
                // 斜めの間隔: 光軸に平行に、右側へずらす（横・縦への射影ではなく、光軸に沿った長さ）
                let mut n = v2(-u.y, u.x);
                if n.x < 0.0 {
                    n = -n;
                }
                // 縦の間隔と同じく、ずらす量を図の中に入るよう詰める（文字の分は右を空ける）
                let mut area = view_area;
                area.max.x -= size.x + 5.0;
                // 偏心で横にずれた端があれば、右側の端からずらす
                let side = n * (b - a).dot(n).max(0.0);
                let t = fit_along(a + (foot - a) / 2.0 + side, n, vr, area);
                let (a2, b2) = (a + side + n * t, foot + side + n * t);
                (
                    [[a, a2 + n * 4.0], [b, b2 + n * 4.0]],
                    [a2, b2],
                    u,
                    (b2 - a2).length() > 12.0,
                    a2 + (b2 - a2) / 2.0 + n * 5.0,
                    [Align::Min, Align::Center],
                )
            };
            let from_a = |p: V2| (p - a).length();
            let near = if from_a(seg[0]) <= from_a(seg[1]) {
                0
            } else {
                1
            };
            Dim {
                cut: gp.cut.then_some(seg[near]),
                g: gp.g,
                sel,
                thin,
                seg,
                dir,
                arrows,
                text: anchor(align, at, size),
                num,
                tight: false,
            }
        })
        .collect();
    // 前の数字と重なる・くっつく数字は出さない
    let mut shown: Vec<Rect2> = Vec::new();
    for dm in &mut dims {
        let near = dm.text.expand(1.0);
        dm.tight = shown.iter().any(|t| t.intersects(near));
        if !dm.tight {
            shown.push(near);
        }
    }
    Scene {
        cubes,
        bodies,
        planes,
        hl,
        hl_vertex,
        mechs,
        stop,
        lead: doc.lead_stop,
        lead_sel: doc.lead_stop && doc.lead_sel,
        marks,
        dims,
        sel: doc.sel.iter().chain(doc.also).copied().collect(),
        axes,
        mids,
        reach,
        image: l.vertices.last().copied().flatten().map(to),
    }
}

/// 名前を前から順に置く（[`unstack`]）。置く所の無い名前は None。1 つでも置けないほど混むときは、名前が光線と要素を
/// 覆わないよう、光軸から離れる向きの 1 行だけにずらし、横の隙間も空けて置き直す
fn name_spots(spots: &[(Rect2, f32, Option<Rect2>)]) -> Vec<Option<Rect2>> {
    let place = |rows: &[f32], gap: f32| {
        let mut out: Vec<Option<Rect2>> = Vec::new();
        for &(r, step, area) in spots {
            let wide = |p: Rect2| Rect2::from_min_max(p.min - v2(gap, 0.0), p.max + v2(gap, 0.0));
            let placed = out.iter().flatten().map(|&p| wide(p));
            let spot = unstack(r, placed, step, area, rows);
            out.push(spot);
        }
        out
    };
    let all = place(&[1.0, -1.0, 2.0, -2.0, 3.0, -3.0, 4.0, -4.0], 0.0);
    if all.iter().all(Option::is_some) {
        return all;
    }
    place(&[1.0], 6.0)
}

/// 名前の枠 r が前の名前 placed のどれかと重なれば、縦に step の `rows` 倍を順に試して、重ならない所にずらす。area が
/// あれば、その中に収まる所だけを選ぶ。どこも重なれば None
pub fn unstack(
    r: Rect2,
    placed: impl Iterator<Item = Rect2> + Clone,
    step: f32,
    area: Option<Rect2>,
    rows: &[f32],
) -> Option<Rect2> {
    let free = |c: Rect2| !placed.clone().any(|p| p.intersects(c));
    if free(r) {
        return Some(r);
    }
    let fits = |c: Rect2| area.is_none_or(|a| c.top() >= a.top() && c.bottom() <= a.bottom());
    rows.iter()
        .map(|i| r.translate(v2(0.0, step * i)))
        .find(|&c| fits(c) && free(c))
}

/// 矩形 r を、軸 axis（0 = 横、1 = 縦）の向きだけ area の中へずらす（area より大きければ area の始まりにそろえる）
pub fn keep_in(r: Rect2, area: Rect2, axis: usize) -> Rect2 {
    let d = (area.max.at(axis) - r.max.at(axis)).min(0.0)
        + (area.min.at(axis) - r.min.at(axis)).max(0.0);
    let d = if r.max.at(axis) - r.min.at(axis) > area.max.at(axis) - area.min.at(axis) {
        area.min.at(axis) - r.min.at(axis)
    } else {
        d
    };
    r.translate(V2::ZERO.with(axis, d))
}

/// 寸法の数字の位置（区間 [lo, hi] の真ん中）を、見える範囲 vis に入る区間の部分へ寄せる。
/// w は数字のその向きの大きさ。区間が見えなければ真ん中のまま
pub fn along_in(lo: f32, hi: f32, vis: [f32; 2], w: f32) -> f32 {
    let c = (lo + hi) / 2.0;
    let (a, b) = (lo.max(vis[0] + w / 2.0), hi.min(vis[1] - w / 2.0));
    if a <= b {
        c.clamp(a, b)
    } else {
        c
    }
}

/// 点 m から向き n へ t だけ離した所が area に入るよう t を詰める。入る t が無ければそのまま
pub fn fit_along(m: V2, n: V2, t: f32, area: Rect2) -> f32 {
    let (mut lo, mut hi) = (f32::NEG_INFINITY, f32::INFINITY);
    for ax in 0..2 {
        if n.at(ax).abs() < 1e-6 {
            if m.at(ax) < area.min.at(ax) || m.at(ax) > area.max.at(ax) {
                return t;
            }
            continue;
        }
        let (p, q) = (
            (area.min.at(ax) - m.at(ax)) / n.at(ax),
            (area.max.at(ax) - m.at(ax)) / n.at(ax),
        );
        lo = lo.max(p.min(q));
        hi = hi.min(p.max(q));
    }
    if lo <= hi {
        t.clamp(lo, hi)
    } else {
        t
    }
}

/// ポインタの下にあるもの
#[derive(Debug, Default, PartialEq)]
pub struct Hits {
    /// 要素（ポインタの下の物のうち、真ん中がいちばん近いもの。[`hits`]）
    pub el: Option<usize>,
    /// 先頭に自動で置く絞り（要素ではない）の面の線の近く
    pub lead: bool,
    /// 寸法線（数字の近くか、線から 5 px 以内）
    pub dim: Option<usize>,
    /// 寸法の数字の上
    pub num: Option<usize>,
    /// 玉の面の範囲
    pub surfs: Option<[usize; 2]>,
    /// 指した機構部品の壁（[`Scene::mechs`] の番号と壁の番号）。名前を出す
    pub mechs: Vec<(usize, usize)>,
    /// 一番上の指した機構部品の名前
    pub mech: Option<String>,
}

/// 点 q から折れ線 pts までの距離
fn to_line(q: V2, pts: &[V2]) -> f32 {
    pts.array_windows::<2>()
        .map(|&[a, b]| {
            let w = b - a;
            let t = ((q - a).dot(w) / w.length_sq().max(1e-6)).clamp(0.0, 1.0);
            (q - (a + w * t)).length()
        })
        .fold(f32::INFINITY, f32::min)
}

/// 線で描く要素（開口・絞り・理想レンズ）を指せる、線からの距離 [px]。BS・玉の中では [`LINE_ON_BODY`]
const LINE_REACH: f32 = 6.0;
/// BS・玉に重なる線を、BS・玉より先に指せる距離 [px]
const LINE_ON_BODY: f32 = 3.0;

/// 高さ `height` の図では、名前・寸法の数字は選んだ・指したものだけ描く
fn crowded(height: f32) -> bool {
    height < LOW_FIGURE
}

/// 描く字を決める。`pins` は選んだ・指した物の字の範囲（いつも描く）。ほかの字は、低い図でなく（`all`）、置く所があり、
/// `pins` に重ならないときだけ
struct Shown {
    all: bool,
    pins: Vec<Rect2>,
}

impl Shown {
    fn text(&self, pinned: bool, tight: bool, r: Rect2) -> bool {
        pinned || (self.all && !tight && !self.pins.iter().any(|p| p.intersects(r)))
    }

    /// 要素の名前。`el` は指した要素
    fn names(sc: &Scene, all: bool, el: Option<usize>) -> Shown {
        let pins = sc.marks.iter().filter(|m| m.sel || el == Some(m.k));
        Shown {
            all,
            pins: pins.map(|m| m.label).filter(|r| r.width() > 0.0).collect(),
        }
    }

    /// 寸法の数字。`g` は指した寸法
    fn nums(sc: &Scene, all: bool, g: Option<usize>) -> Shown {
        let pins = sc.dims.iter().filter(|d| d.sel || g == Some(d.g));
        Shown {
            all,
            pins: pins.map(|d| d.text).collect(),
        }
    }
}

/// 点 q にある要素と、先頭に自動で置く絞り（要素ではない）の近くか。`names` は全部の名前を描いてあるか。
///
/// 要素は、q を含む物（BS・玉の形、線で描く物の近く、描いてある名前）のうち、真ん中（線で描く物なら線）が q に
/// いちばん近いもの。小さい図では名前が隣の玉の上まで寄るので、重なる順だけで決めると隣の要素になる。
/// 同じ近さなら要素の真ん中が近いもの、それも同じなら後に描くもの
fn element_at(sc: &Scene, names: bool, q: V2) -> (Option<usize>, bool) {
    // q を含む物の、真ん中までの距離と要素（None は先頭に自動で置く絞り）
    let mut found: Vec<(f32, Option<usize>)> = Vec::new();
    let from_mid = |k: usize| {
        let mid = sc.mids.get(k).copied().flatten();
        mid.map_or(f32::INFINITY, |c| (q - c).length())
    };
    let cubes = sc.cubes.iter().map(|c| (Some(c.k), &c.sq));
    for (k, poly) in cubes.chain(sc.bodies.iter().map(|b| (b.k, &b.poly))) {
        if let Some(k) = k.filter(|_| inside(poly, q)) {
            found.push((from_mid(k), Some(k)));
        }
    }
    // 線で描く物は厚さが無いので、線の近くで指す
    let reach = if found.is_empty() {
        LINE_REACH
    } else {
        LINE_ON_BODY
    };
    let mut lead = false;
    if let (true, Some((c, n, r))) = (sc.lead, sc.stop) {
        let w = q - c;
        let d = w.dot(v2(-n.y, n.x)).abs();
        if d < LINE_REACH && w.dot(n).abs() < r + 14.0 {
            lead = true;
            if d < reach {
                found.push((d, None));
            }
        }
    }
    for (k, line) in &sc.planes {
        let d = to_line(q, line);
        if d < reach {
            found.push((d, Some(*k)));
        }
    }
    let shown = Shown::names(sc, names, None);
    for m in &sc.marks {
        let w = q - m.pos;
        let (d, t) = (w.dot(m.u).abs(), w.dot(m.n));
        let on_line = match m.kind {
            // 開口・遮蔽: 光を遮る太線
            Kind::Aperture => m.ap.iter().any(|(a, b)| t >= a - 4.0 && t <= b + 4.0),
            // 絞り: 面の線（光軸に垂直）
            Kind::Stop => t.abs() < m.r + 14.0,
            _ => false,
        };
        if on_line && d < reach {
            found.push((d, Some(m.k)));
        }
        // 真ん中に形が無い要素（玉の間が空いた群、平板の BS など）も、真ん中で指せる
        if w.length() < reach {
            found.push((w.length(), Some(m.k)));
        }
        let named = m.label.width() > 0.0 && shown.text(m.sel, m.tight, m.label);
        if named && m.label.expand(3.0).contains(q) {
            found.push(((q - m.label.center()).length(), Some(m.k)));
        }
    }
    let best = found.into_iter().reduce(|a, b| {
        // 線の上の点が別の要素の真ん中でもあるとき（折った腕の絞りの線など）は、真ん中が近い方
        let key = |x: &(f32, Option<usize>)| (x.0, x.1.map_or(0.0, from_mid));
        if key(&b) <= key(&a) {
            b
        } else {
            a
        }
    });
    (best.and_then(|b| b.1), lead)
}

/// ポインタ q の下にあるもの。rect は図の矩形（[`paint`] と同じ）
pub fn hits(sc: &Scene, rect: Rect2, q: Option<V2>) -> Hits {
    let mut h = Hits::default();
    let Some(q) = q else {
        return h;
    };
    for b in &sc.bodies {
        if inside(&b.poly, q) {
            h.surfs = Some(b.surfaces);
        }
    }
    (h.el, h.lead) = element_at(sc, !crowded(rect.height()), q);
    for (i, polys) in sc.mechs.iter().map(|m| &m.1).enumerate() {
        for (j, poly) in polys.iter().enumerate() {
            if inside(poly, q) {
                h.mechs.push((i, j));
                h.mech = Some(sc.mechs[i].0.clone());
            }
        }
    }
    let shown = Shown::nums(sc, true, None);
    let mut near = 5.0_f32;
    for dm in &sc.dims {
        // 出していない数字は押せない（寸法線は押せる）
        let num = shown.text(dm.sel, dm.tight, dm.text);
        if num && dm.text.expand(4.0).contains(q) {
            h.num = Some(dm.g);
        }
        // 寸法線から 5 px 以内で、いちばん近いもの
        let (p0, p1) = (dm.seg[0], dm.seg[1]);
        let w = p1 - p0;
        let t = ((q - p0).dot(w) / w.length_sq().max(1e-6)).clamp(0.0, 1.0);
        let d = (q - (p0 + w * t)).length();
        if d <= near {
            near = d;
            h.dim = Some(dm.g);
        }
    }
    // 数字の上では、その下を通る隣の寸法線でなく、数字の寸法
    h.dim = h.num.or(h.dim);
    h
}

/// 塗る形の並び。rect は図の矩形、`mech` は選んだ機構部品の名前と、指した部品に出す字。
/// 要素の名前の字は elems（[`Doc2::elems`]）から借りる
#[allow(clippy::too_many_arguments)]
pub fn paint<'a>(
    l: &Layout2<'a>,
    elems: &'a [Elem],
    sc: &'a Scene,
    h: &Hits,
    xf: Xform,
    rect: Rect2,
    st: &Style2,
    (mech_sel, mech_hover): (Option<&'a str>, Option<&'a str>),
) -> Vec<Prim<'a>> {
    let mut out = Vec::new();
    let text = |pos: V2, align: [Align; 2], t: Cow<'a, str>, font: Font, color: Rgba| {
        Prim::Text(Text {
            pos,
            align,
            text: t,
            font,
            color,
        })
    };
    const TOP_LEFT: [Align; 2] = [Align::Min, Align::Min];
    const BOTTOM_LEFT: [Align; 2] = [Align::Min, Align::Max];
    // 光軸
    let axis_y = xf.to([0.0, 0.0]).y;
    if rect.top() <= axis_y && axis_y <= rect.bottom() {
        out.push(Prim::Dashed(
            vec![
                v2(rect.left() + 8.0, axis_y),
                v2(rect.right() - 8.0, axis_y),
            ],
            st.axis,
            1.0,
            6.0,
            4.0,
        ));
    }
    // 動きの両端の位置の外形。今の位置の物と光線の下に、薄い線だけで
    for p in l.ends {
        let line = p.iter().chain(p.first()).map(|&q| xf.to(q)).collect();
        out.push(Prim::Line(thin(line, 0.2), st.accent.fade(0.3), 1.0));
    }
    // 光線（視野・重ねた物ごとの色と線の種類）
    for ((f, _), line) in l.rays.iter().zip(l.rays.on_screen(xf).iter()) {
        // 機構部品に切られた後ろ（部品で切らない設定のとき）は薄く
        let (f, faint) = crate::rays::class_of(*f);
        let a = if faint { 0.25 } else { 0.85 };
        let i = f.saturating_sub(1);
        let c = (st.series)(i).fade(a);
        match crate::rays::dash(i) {
            None => out.push(Prim::Line(line.clone(), c, 1.0)),
            Some([on, off]) => {
                let seen = clip_line(line, rect.expand(1.0), on + off);
                out.extend(seen.into_iter().map(|l| Prim::Dashed(l, c, 1.0, on, off)));
            }
        }
    }
    let outline = |selected: bool| {
        if selected {
            (st.accent, 2.2)
        } else {
            (st.accent.fade(0.75), 1.0)
        }
    };
    let sel = |k: Option<usize>| k.is_some_and(|k| sc.sel.contains(&k));
    for c in &sc.cubes {
        let (oc, ow) = outline(sel(Some(c.k)));
        out.push(Prim::Convex(c.sq.clone(), st.glass, oc, ow));
        out.push(Prim::Seg(c.diag, st.mirror, 1.5));
    }
    let solids = l.solids.on_screen(xf);
    for b in &sc.bodies {
        let Some((closed, tris)) = solids.get(b.solid) else {
            continue;
        };
        let fill = if b.mirror { st.mirror } else { st.glass };
        let (oc, ow) = outline(sel(b.k));
        out.push(Prim::Body(closed.clone(), tris.clone(), fill, oc, ow));
    }
    // 面の表で選んだ面: その面を持つ玉の縁と、面の頂点の印。選んだ要素と同じ色で、縁は要素の縁より太く
    // （注意・悪化の橙で描くと、値を戻した後も残る警告に見える）
    for line in &sc.hl {
        out.push(Prim::Line(line.clone(), st.accent, 3.0));
    }
    if let Some((c, j)) = sc.hl_vertex {
        out.push(Prim::Ring(c, 4.0, st.accent, 2.0));
        out.push(text(
            c + v2(5.0, -5.0),
            BOTTOM_LEFT,
            Cow::Owned(format!("S{j}")),
            Font::Prop(11.0),
            st.accent,
        ));
    }
    // 機構部品: 壁の断面。選んだ部品は輪郭を目立たせ、指した壁には名前と品番
    for (i, (name, polys)) in sc.mechs.iter().enumerate() {
        let (sc_, sw) = if mech_sel == Some(name.as_str()) {
            (st.accent, 2.2)
        } else {
            (st.mech_line, 1.0)
        };
        for (j, poly) in polys.iter().enumerate() {
            out.push(Prim::Convex(poly.clone(), st.mech_fill, sc_, sw));
            if h.mechs.last() == Some(&(i, j)) {
                if let Some(c) = poly.first() {
                    out.push(text(
                        *c,
                        BOTTOM_LEFT,
                        Cow::Borrowed(mech_hover.unwrap_or(name)),
                        Font::Prop(11.0),
                        st.mech_line,
                    ));
                }
            }
        }
    }
    // 像面・物体面（検出器のセンサの外形は太い線で）
    for (kind, _, p) in l.plates {
        let line: Vec<V2> = p.iter().map(|&q| xf.to(q)).collect();
        let (w, c) = match kind.as_str() {
            "image" => (1.5, st.image),
            "sensor" => (3.0, st.sensor),
            // 途中の面での評価の像面
            "evaluation" => {
                out.push(Prim::Dashed(line, st.sensor, 2.0, 6.0, 4.0));
                continue;
            }
            _ => (1.5, st.weak),
        };
        out.push(Prim::Line(line, c, w));
    }
    // 絞り（面の上下に短い線）
    if let Some((c, n, r)) = sc.stop {
        let (w, col) = if sc.lead_sel {
            (3.0, st.accent)
        } else {
            (2.0, st.weak)
        };
        for sgn in [-1.0f32, 1.0] {
            out.push(Prim::Seg(
                [c + n * sgn * r, c + n * sgn * (r + 14.0)],
                col,
                w,
            ));
        }
        if sc.lead_sel {
            out.push(Prim::Ring(c, 6.0, st.accent, 2.0));
        }
    }
    // 要素: 開口・遮蔽の光を遮る所の太線、名前（低い図・空いた所の無い名前は、選んだ・指した要素だけ）、選んだ鏡・絞り・開口の丸
    let all = !crowded(rect.height());
    let shown = Shown::names(sc, all, h.el);
    for m in &sc.marks {
        let col = if m.sel { st.accent } else { st.weak };
        for (a, b) in &m.ap {
            out.push(Prim::Seg(
                [m.pos + m.n * *a, m.pos + m.n * *b],
                col,
                if m.sel { 3.0 } else { 2.5 },
            ));
        }
        if shown.text(m.sel || h.el == Some(m.k), m.tight, m.label) {
            let t = Cow::Borrowed(elems[m.k].label.as_str());
            out.push(text(m.label.min, TOP_LEFT, t, Font::Prop(11.0), col));
        }
        if matches!(m.kind, Kind::Stop | Kind::Mirror | Kind::Aperture) && m.sel {
            out.push(Prim::Ring(m.pos, 6.0, st.accent, 2.0));
        }
    }
    // 寸法線（低い図では数字は選んだ・指した寸法だけ）
    let shown = Shown::nums(sc, all, h.dim);
    for dm in &sc.dims {
        let col = if dm.sel { st.accent } else { st.weak };
        let w = if dm.sel { 1.5 } else { 1.0 };
        let thin_col = col.fade(0.5);
        let arrow = |tip: V2, dir: V2| {
            let side = v2(-dir.y, dir.x) * 3.0;
            Prim::Convex(
                vec![tip, tip + dir * 6.0 + side, tip + dir * 6.0 - side],
                col,
                Rgba::default(),
                0.0,
            )
        };
        if dm.cut.is_none() {
            out.push(Prim::Seg(dm.thin[0], thin_col, 0.5));
        }
        out.push(Prim::Seg(dm.thin[1], thin_col, 0.5));
        out.push(Prim::Seg(dm.seg, col, w));
        for (tip, dir) in [(dm.seg[0], dm.dir), (dm.seg[1], -dm.dir)] {
            if dm.cut == Some(tip) {
                // 切った印: 線に斜めの 2 本
                let side = v2(-dir.y, dir.x);
                for along in [8.0, 12.0] {
                    let m = tip + dir * along;
                    let half = side * 5.0 + dir * 2.0;
                    out.push(Prim::Seg([m - half, m + half], col, w));
                }
            } else if dm.arrows {
                out.push(arrow(tip, dir));
            }
        }
        if shown.text(dm.sel || h.dim == Some(dm.g), dm.tight, dm.text) {
            let t = Cow::Borrowed(dm.num.as_str());
            out.push(text(dm.text.min, TOP_LEFT, t, Font::Mono(11.0), col));
        }
    }
    out
}

/// 同じ頂点の多角形か（始まりと回る向きは問わない）
fn same_outline(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
    let has = |v: &[[f64; 2]], p: &[f64; 2]| {
        let tol = 1e-6 * (1.0 + p[0].abs() + p[1].abs());
        v.iter()
            .any(|q| (q[0] - p[0]).abs() < tol && (q[1] - p[1]).abs() < tol)
    };
    a.iter().all(|p| has(b, p)) && b.iter().all(|p| has(a, p))
}

/// キューブの半分（直角三角形の断面 [z, y]）から、キューブの正方形（4 隅）と分ける面（斜辺）
pub fn cube_of_prism(pts: &[[f64; 2]]) -> Option<[Vec<[f64; 2]>; 2]> {
    // 重なった点（断面の端で同じ角が 2 度出ることがある）は 1 つに
    let mut q: Vec<[f64; 2]> = Vec::new();
    for p in pts {
        let tol = 1e-6 * (1.0 + p[0].abs() + p[1].abs());
        if !q
            .iter()
            .any(|r| (r[0] - p[0]).abs() < tol && (r[1] - p[1]).abs() < tol)
        {
            q.push(*p);
        }
    }
    let pts = &q[..];
    if pts.len() != 3 {
        return None;
    }
    let sub = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];
    let len = |v: [f64; 2]| v[0].hypot(v[1]);
    // 直角の頂点: 残りの 2 点への向きの内積がいちばん小さい
    let (i, cosv) = (0..3)
        .map(|i| {
            let (c, a, b) = (pts[i], pts[(i + 1) % 3], pts[(i + 2) % 3]);
            let (u, v) = (sub(a, c), sub(b, c));
            (
                i,
                (u[0] * v[0] + u[1] * v[1]) / (len(u) * len(v)).max(1e-300),
            )
        })
        .min_by(|x, y| x.1.abs().total_cmp(&y.1.abs()))?;
    if cosv.abs() > 1e-3 {
        return None;
    }
    let (c, a, b) = (pts[i], pts[(i + 1) % 3], pts[(i + 2) % 3]);
    let o = [a[0] + b[0] - c[0], a[1] + b[1] - c[1]];
    Some([vec![a, c, b, o], vec![a, b]])
}

#[cfg(test)]
#[path = "view2d_tests.rs"]
mod tests;
