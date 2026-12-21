//! 2D の図の塗る形と字（レイアウトの 2D 表示・点と線の図で共通）。座標はツールキットの画素（下が正）

use crate::color::Rgba;
use crate::geom::{Align, Rect2, V2};
use std::borrow::Cow;
use std::sync::Arc;

/// 字の組み方
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Font {
    /// 比例の字（大きさ [px]）
    Prop(f32),
    /// 等幅の字
    Mono(f32),
}

/// 置く字。`align` の合わせ方で点 `pos` に置く
#[derive(Debug, Clone, PartialEq)]
pub struct Text<'a> {
    pub pos: V2,
    pub align: [Align; 2],
    pub text: Cow<'a, str>,
    pub font: Font,
    pub color: Rgba,
}

/// 塗る形（並びの順に塗る）。字は場面・文書から借りる（借りないときは `Cow::Owned`）
#[derive(Debug, Clone, PartialEq)]
pub enum Prim<'a> {
    /// 線分・色・太さ
    Seg([V2; 2], Rgba, f32),
    /// 折れ線・色・太さ
    Line(Vec<V2>, Rgba, f32),
    /// 破線（折れ線・色・太さ・線の長さ・間の長さ）
    Dashed(Vec<V2>, Rgba, f32, f32, f32),
    /// 凸の多角形（塗り・縁の色・縁の太さ。太さ 0 は縁なし）
    Convex(Vec<V2>, Rgba, Rgba, f32),
    /// 閉じた折れ線（最後の点は最初と同じ）の中を三角形（点の番号）に分けて塗り、縁を引く
    /// （閉じた線・三角形・塗り・縁の色・縁の太さ）
    Body(Vec<V2>, Arc<Vec<[usize; 3]>>, Rgba, Rgba, f32),
    /// 円の縁（中心・半径・色・太さ）
    Ring(V2, f32, Rgba, f32),
    /// 塗った円（中心・半径・色）。点の図の点
    Dot(V2, f32, Rgba),
    /// 塗った矩形（角は丸めない）
    Fill(Rect2, Rgba),
    Text(Text<'a>),
}
