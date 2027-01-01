//! スポット図: 光線の点の中心と縮尺、枠の並べ方、見え方（拡大・移動）と塗る形。点は µm、縦は上が正。
//! 字（視野の名前・RMS・縮尺の長さ）と縮尺の棒はツールキットの側が足す

use crate::color::Rgba;
use crate::geom::{v2, Rect2, V2};
use crate::nav::PanZoom;
use crate::prim::Prim;

/// スポット図の光線の点（1 視野・1 波長）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpotRays {
    /// 視野の番号（1 始まり）
    pub field: usize,
    /// 波長の番号（1 始まり）
    pub wave: usize,
    /// 像面の点 [レンズの単位]（通った光線だけ。原点は視野ごとに同じならどこでもよい）
    pub x: Vec<f64>,
    pub y: Vec<f64>,
}

/// 点の中心と縮尺: 視野の番号（昇順）・視野ごとの中心（各視野の主波長の重心、無ければ全体の重心）・全視野で
/// 共通の縮尺（中心からの最大の距離 [レンズの単位]）
pub fn scale(rays: &[SpotRays], primary: usize) -> (Vec<usize>, Vec<(f64, f64)>, f64) {
    let mut fields: Vec<usize> = rays.iter().map(|r| r.field).collect();
    fields.sort();
    fields.dedup();
    let centers: Vec<(f64, f64)> = fields
        .iter()
        .map(|&f| {
            let pick = |only_primary: bool| {
                let (mut sx, mut sy, mut n) = (0.0, 0.0, 0usize);
                for r in rays
                    .iter()
                    .filter(|r| r.field == f && (!only_primary || r.wave == primary))
                {
                    for i in 0..r.x.len() {
                        sx += r.x[i];
                        sy += r.y[i];
                        n += 1;
                    }
                }
                (n > 0).then(|| (sx / n as f64, sy / n as f64))
            };
            pick(true).or_else(|| pick(false)).unwrap_or((0.0, 0.0))
        })
        .collect();
    let mut rmax: f64 = 0.0;
    for r in rays {
        // fields は rays の視野を全部持つ
        let Some(c) = fields
            .iter()
            .position(|&f| f == r.field)
            .map(|k| centers[k])
        else {
            continue;
        };
        for i in 0..r.x.len() {
            rmax = rmax.max(((r.x[i] - c.0).powi(2) + (r.y[i] - c.1).powi(2)).sqrt());
        }
    }
    (fields, centers, rmax)
}

/// 枠どうしの間 [px]
pub const GAP: f32 = 8.0;

/// 枠の下の字（視野の名前・RMS・前との差）の行の幅
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Caption {
    /// 1 行に並べたときの、いちばん広い幅
    pub all: f32,
    /// 名前のほか（RMS と前との差）を 1 行に並べたときの、いちばん広い幅
    pub value: f32,
}

impl Caption {
    /// 幅 w の列の、枠の下の行の数: 1 = 全部を 1 行、2 = 名前・残り、3 = 名前・RMS・前との差
    pub fn lines(&self, w: f32) -> usize {
        match w {
            c if c >= self.all => 1,
            c if c + 1.0 >= self.value => 2,
            _ => 3,
        }
    }
}

/// 枠の並べ方（[`grid`]）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cells {
    /// 列の数
    pub cols: usize,
    /// 枠の一辺
    pub side: f32,
    /// 列の幅（枠の下の字はここまで使える。列の間は [`GAP`]）
    pub width: f32,
    /// 枠の下の字の行の数（[`Caption::lines`]）
    pub lines: usize,
}

/// 枠の一辺の下限（狭すぎるときは、はみ出してもこれより小さくしない）と上限
const SIDE: [f32; 2] = [60.0, 260.0];
/// 全部の枠を見せるために下限から縮めてよい所まで
const SQUEEZED: f32 = 50.0;

/// 枠の並べ方。幅 w・高さ h に n 個の枠が入る中で枠がいちばん大きくなる列の数を選ぶ。枠の下には縮尺など（below）と
/// 字の行（1 行の高さ line）。低い所では枠が列より狭くなるので、字の行は枠でなく列の幅で折る（行が増えて下が切れない）
pub fn grid(n: usize, w: f32, h: f32, below: f32, line: f32, text: Caption) -> Cells {
    let n = n.max(1);
    let share = |cols: usize| (w - GAP * (cols as f32 - 1.0)) / cols as f32;
    let cells = |cols: usize, side: f32| {
        let most = share(cols).max(side);
        let lines = text.lines(most);
        // 字が 1 行に入るなら、列は字の幅まで
        let width = match lines {
            1 => side.max(text.all),
            _ => most,
        };
        Cells {
            cols,
            side,
            width,
            lines,
        }
    };
    if !h.is_finite() {
        // 高さの決まらない所では幅だけで決める
        let cols = ((w / 150.0).floor() as usize).clamp(1, n);
        return cells(cols, share(cols).clamp(SIDE[0], SIDE[1]));
    }
    let mut best = (1, f32::MIN);
    for cols in 1..=n {
        let rows = n.div_ceil(cols) as f32;
        let words = line * text.lines(share(cols)) as f32;
        let ch = (h - (below + words + GAP) * rows) / rows;
        let c = share(cols).min(ch).min(SIDE[1]);
        if c > best.1 + 0.5 {
            best = (cols, c);
        }
    }
    // 下限の枠では右へはみ出す並べ方（はみ出した枠は見えない）: 少し小さくして全部が入るなら小さくし、入らなければ、幅に
    // 入る列の数で折り返して下へ送る
    let fit = ((w + GAP) / (SIDE[0] + GAP)).floor() as usize;
    if best.0 > fit.max(1) {
        return match best.1 >= SQUEEZED {
            true => cells(best.0, best.1),
            false => cells(fit.max(1), SIDE[0]),
        };
    }
    cells(best.0, best.1.max(SIDE[0]))
}

/// 1 つの枠の写し方: 点の中心（重心）が来る画面の点と、1 µm の画面の長さ [px]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    pub center: V2,
    pub s: f32,
}

impl Cell {
    /// 画面の点 p の、重心からの差 [µm]（縦は上が正）
    pub fn at(&self, p: V2) -> V2 {
        let d = (p - self.center) / self.s;
        v2(d.x, -d.y)
    }
}

/// 色
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// 十字の線
    pub grid: Rgba,
    /// Airy 円の破線
    pub airy: Rgba,
}

/// 1 つの枠の塗る形: 十字・Airy 円（半径 airy_um、破線）・光線の点（色は波長の番号から）。center は視野の点の
/// 中心 [レンズの単位]
pub fn paint<'r>(
    rect: Rect2,
    cell: Cell,
    airy_um: Option<f64>,
    center: (f64, f64),
    rays: impl Iterator<Item = &'r SpotRays>,
    color: &dyn Fn(usize) -> Rgba,
    style: Style,
) -> Vec<Prim<'static>> {
    let (c, s) = (cell.center, cell.s);
    let mut out = vec![
        Prim::Seg(
            [v2(rect.left() + 4.0, c.y), v2(rect.right() - 4.0, c.y)],
            style.grid,
            0.5,
        ),
        Prim::Seg(
            [v2(c.x, rect.top() + 4.0), v2(c.x, rect.bottom() - 4.0)],
            style.grid,
            0.5,
        ),
    ];
    if let Some(a) = airy_um {
        let pts: Vec<V2> = (0..=48)
            .map(|j| {
                let t = std::f32::consts::TAU * j as f32 / 48.0;
                c + v2(t.cos(), t.sin()) * a as f32 * s
            })
            .collect();
        out.push(Prim::Dashed(pts, style.airy, 1.0, 3.0, 3.0));
    }
    let (mut first, mut size) = (None, 0.0_f32);
    for r in rays {
        let col = color(r.wave);
        for i in 0..r.x.len() {
            let p = c + v2(
                ((r.x[i] - center.0) * 1e3) as f32 * s,
                // 像の y は上が正
                -((r.y[i] - center.1) * 1e3) as f32 * s,
            );
            size = size.max((p - first.get_or_insert((p, col)).0).length());
            out.push(Prim::Dot(p, 1.3, col));
        }
    }
    // 全部の光線が 1 点に重なる視野（収差が 0 など）は、十字に紛れないように点を大きく
    if let Some((p, col)) = first.filter(|_| size < 1.0) {
        out.push(Prim::Dot(p, 3.0, col));
    }
    out
}

/// スポット図の拡大の倍率 z（1 が全体）と、枠の中心に来る点 off [µm]（縦は上が正）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpotView {
    pub z: f32,
    pub off: V2,
}

impl SpotView {
    /// 枠 rect の写し方（拡大の中心、重心から off µm ずれた所を枠の中央に）。s0 は倍率 1 の 1 µm の長さ [px]
    pub fn cell(&self, rect: Rect2, s0: f32) -> Cell {
        let s = s0 * self.z;
        Cell {
            center: rect.center() - v2(self.off.x, -self.off.y) * s,
            s,
        }
    }

    /// 全体表示
    pub const FIT: SpotView = SpotView {
        z: 1.0,
        off: V2::ZERO,
    };

    /// 操作 pz を当てる（戻る・進むは先に [`crate::nav::History::step`] で）。center は枠の中心（画面）、
    /// s0 は倍率 1 の 1 µm の画面の長さ [px]。拡大は指した点を動かさず、全体より縮小しない
    pub fn apply(&mut self, pz: &PanZoom, center: V2, s0: f32) {
        if pz.reset {
            *self = Self::FIT;
            return;
        }
        let SpotView { mut z, mut off } = *self;
        // 画面の px の差を µm に（y は上が正）
        let to_um = |v: V2, z: f32| v2(v.x, -v.y) / (s0 * z);
        off -= to_um(pz.pan, z);
        if let Some(p) = pz.at {
            let d = p - center;
            let under = off + to_um(d, z);
            z = (z * pz.zoom).clamp(1.0, 1e4);
            off = under - to_um(d, z);
        }
        if z <= 1.0 + 1e-4 {
            off = V2::ZERO;
        }
        *self = SpotView { z, off };
    }
}

impl Default for SpotView {
    fn default() -> Self {
        Self::FIT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rays(field: usize, wave: usize, pts: &[(f64, f64)]) -> SpotRays {
        SpotRays {
            field,
            wave,
            x: pts.iter().map(|p| p.0).collect(),
            y: pts.iter().map(|p| p.1).collect(),
        }
    }

    /// 中心は主波長の重心、縮尺は中心からの最大の距離
    #[test]
    fn rays_centers_and_scale() {
        let all = [
            rays(2, 1, &[(1.0, 0.0), (3.0, 0.0)]),
            rays(2, 2, &[(10.0, 0.0)]),
            rays(1, 2, &[(0.0, 4.0)]),
        ];
        let (fields, centers, rmax) = scale(&all, 1);
        assert_eq!(fields, vec![1, 2]);
        // 視野 1 は主波長が無いので全体の重心
        assert_eq!(centers, vec![(0.0, 4.0), (2.0, 0.0)]);
        assert_eq!(rmax, 8.0);
    }

    #[test]
    fn spot_grid_fits_height() {
        let (below, line) = (22.0, 22.0);
        // 幅 380・高さ 300・視野 4・名前の行 150: 最後の行の縮尺・名前（折り返しも）まで入る
        let text = |all, value| Caption { all, value };
        // 狭くて差が次の行へ回るときは、その行も高さに入れる（直す前は最後の行が切れた）
        for (value, want) in [(60.0, 2), (200.0, 3)] {
            let g = grid(4, 380.0, 300.0, below, line, text(400.0, value));
            let rows = 4usize.div_ceil(g.cols) as f32;
            assert_eq!(g.lines, want, "{g:?}");
            assert!(rows * (g.side + below + line * g.lines as f32 + GAP) <= 300.0 + 1e-3);
            assert!(g.cols as f32 * g.width + (g.cols as f32 - 1.0) * GAP <= 380.0 + 1e-3);
        }
        // 低い所では枠が列より狭い。字は列の幅を使うので、枠に入らなくても行は増えない（直す前は 3 行で下が切れた）
        let g = grid(3, 380.0, 150.0, below, line, text(200.0, 110.0));
        assert_eq!((g.cols, g.lines), (3, 2), "{g:?}");
        assert!(g.side < 110.0 && g.width > 110.0, "{g:?}");
        assert!(g.side + below + line * 2.0 + GAP <= 150.0 + 1e-3, "{g:?}");
        let text = text(100.0, 50.0);
        // 横長なら 1 行、縦長なら 1 列
        assert_eq!(grid(4, 1200.0, 300.0, below, line, text).cols, 4);
        assert_eq!(grid(4, 200.0, 1200.0, below, line, text).cols, 1);
        // 1 つだけなら上限 260
        let g = grid(1, 1000.0, 1000.0, below, line, text);
        assert_eq!((g.cols, g.side, g.lines), (1, 260.0, 1));
        // 狭すぎるときは下限 60
        assert_eq!(grid(9, 100.0, 100.0, below, line, text).side, 60.0);
        // 少し小さくすれば 1 行に全部入るなら、下限より小さくする（右へも下へもはみ出さない）
        let g = grid(4, 240.0, 150.0, below, line, text);
        assert_eq!((g.cols, g.side), (4, 54.0));
        // 枠が下限まで小さくなる数では、幅で折り返す（1 行に並べて右へはみ出さない）
        for n in [16, 80] {
            let g = grid(n, 535.0, 150.0, below, line, text);
            let w = g.cols as f32 * g.width + GAP * (g.cols as f32 - 1.0);
            assert!(g.side == 60.0 && g.cols > 4 && w <= 535.5, "{n}: {g:?}");
        }
        // 高さが決まらないときは幅だけ
        assert_eq!(grid(4, 500.0, f32::INFINITY, below, line, text).cols, 3);
    }

    /// 十字・Airy 円・点を枠の写し方で置き、指した所は重心からの µm
    #[test]
    fn paint_cell() {
        let rect = Rect2::from_min_size(V2::ZERO, v2(100.0, 100.0));
        let cell = SpotView::FIT.cell(rect, 2.0);
        assert_eq!(cell.center, v2(50.0, 50.0));
        let r = [rays(1, 3, &[(0.001, 0.002), (0.0, 0.0)])];
        let style = Style {
            grid: Rgba::rgb(1, 1, 1),
            airy: Rgba::rgb(2, 2, 2),
        };
        let col = |w: usize| Rgba::rgb(w as u8, 0, 0);
        let p = paint(rect, cell, Some(5.0), (0.0, 0.0), r.iter(), &col, style);
        assert_eq!(p.len(), 5);
        assert_eq!(
            p[0],
            Prim::Seg([v2(4.0, 50.0), v2(96.0, 50.0)], style.grid, 0.5)
        );
        let Prim::Dashed(pts, _, _, _, _) = &p[2] else {
            panic!("{:?}", p[2]);
        };
        assert_eq!(pts.len(), 49);
        assert!((pts[0] - v2(60.0, 50.0)).length() < 1e-5);
        let Prim::Dot(d, r, c) = p[3] else {
            panic!("{:?}", p[3]);
        };
        assert!((d - v2(52.0, 46.0)).length() < 1e-4 && r == 1.3 && c == col(3));
        assert!((cell.at(d) - v2(1.0, 2.0)).length() < 1e-4);
        // 光線が全部 1 点に重なる視野は、大きい点も
        let one = [rays(1, 3, &[(0.0, 0.0), (0.0, 0.0)])];
        let p = paint(rect, cell, None, (0.0, 0.0), one.iter(), &col, style);
        assert_eq!(p.last(), Some(&Prim::Dot(v2(50.0, 50.0), 3.0, col(3))));
        // 拡大して中心をずらすと、ずらした点が枠の中央
        let v = SpotView {
            z: 2.0,
            off: v2(1.0, 2.0),
        };
        assert!((v.cell(rect, 2.0).at(rect.center()) - v2(1.0, 2.0)).length() < 1e-5);
    }

    /// 指した所の点は拡大しても動かず、移動は画面の向き（縦は上が正）、全体に戻すと中心へ
    #[test]
    fn spot_zoom_keeps_point_under_pointer() {
        let c = v2(100.0, 100.0);
        let s0 = 2.0;
        let mut v = SpotView::FIT;
        v.apply(
            &PanZoom {
                zoom: 4.0,
                at: Some(v2(120.0, 90.0)),
                ..PanZoom::NONE
            },
            c,
            s0,
        );
        // 指した点 (20, -10) px は倍率 1 で (10, 5) µm
        let under = v.off + v2(20.0, 10.0) / (s0 * v.z);
        assert_eq!(v.z, 4.0);
        assert!((under - v2(10.0, 5.0)).length() < 1e-5, "{v:?}");
        let before = v.off;
        v.apply(
            &PanZoom {
                pan: v2(8.0, 8.0),
                ..PanZoom::NONE
            },
            c,
            s0,
        );
        assert!((v.off - (before + v2(-1.0, 1.0))).length() < 1e-6, "{v:?}");
        // 縮小は全体まで（中心に戻る）
        v.apply(
            &PanZoom {
                zoom: 0.01,
                at: Some(c),
                ..PanZoom::NONE
            },
            c,
            s0,
        );
        assert_eq!(v, SpotView::FIT);
        v.z = 3.0;
        v.apply(
            &PanZoom {
                reset: true,
                ..PanZoom::NONE
            },
            c,
            s0,
        );
        assert_eq!(v, SpotView::FIT);
    }
}
