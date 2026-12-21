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
    /// 像面の局所座標 [レンズの単位]（通った光線だけ）
    pub x: Vec<f64>,
    pub y: Vec<f64>,
}

/// trace の結果（配列）から通った光線の点を取る
pub fn rays_from(field: usize, wave: usize, arrays: &[(String, Vec<f64>)]) -> SpotRays {
    let get = |k: &str| {
        arrays
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.as_slice())
            .unwrap_or(&[])
    };
    let (x, y, err, vig) = (get("x"), get("y"), get("err"), get("vig"));
    let mut r = SpotRays {
        field,
        wave,
        ..Default::default()
    };
    for i in 0..x.len().min(y.len()) {
        let ok =
            err.get(i).copied().unwrap_or(0.0) == 0.0 && vig.get(i).copied().unwrap_or(0.0) == 0.0;
        if ok && x[i].is_finite() && y[i].is_finite() {
            r.x.push(x[i]);
            r.y.push(y[i]);
        }
    }
    r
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

/// 枠の列の数と一辺。幅 w・高さ h に n 個の枠が入る中で枠がいちばん大きくなる列の数を選ぶ。枠の下には縮尺など
/// （below）と名前の行（高さ line）。名前の行は幅 label_w で、枠より広ければ 2 行に折り返す。枠は 260 まで、狭すぎる
/// ときは 60 を下限にしてはみ出す
pub fn grid(n: usize, w: f32, h: f32, below: f32, line: f32, label_w: f32) -> (usize, f32) {
    let n = n.max(1);
    if !h.is_finite() {
        // 高さの決まらない所では幅だけで決める
        let cols = ((w / 150.0).floor() as usize).clamp(1, n);
        let c = (w - GAP * (cols as f32 - 1.0)) / cols as f32;
        return (cols, c.clamp(60.0, 260.0));
    }
    let mut best = (1, f32::MIN);
    for cols in 1..=n {
        let rows = n.div_ceil(cols) as f32;
        let cw = (w - GAP * (cols as f32 - 1.0)) / cols as f32;
        let fit = |lines: f32| {
            let ch = (h - (below + line * lines + GAP) * rows) / rows;
            cw.min(ch).min(260.0)
        };
        let c1 = fit(1.0);
        let c = if c1 >= label_w { c1 } else { fit(2.0) };
        if c > best.1 + 0.5 {
            best = (cols, c);
        }
    }
    (best.0, best.1.max(60.0))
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
    for r in rays {
        let col = color(r.wave);
        for i in 0..r.x.len() {
            let p = c + v2(
                ((r.x[i] - center.0) * 1e3) as f32 * s,
                // 像の y は上が正
                -((r.y[i] - center.1) * 1e3) as f32 * s,
            );
            out.push(Prim::Dot(p, 1.3, col));
        }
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

    /// 通った光線だけを取り、中心は主波長の重心、縮尺は中心からの最大の距離
    #[test]
    fn rays_centers_and_scale() {
        let arrays = vec![
            ("x".to_owned(), vec![0.0, 1.0, f64::NAN, 3.0]),
            ("y".to_owned(), vec![0.0, 1.0, 2.0, 3.0]),
            ("err".to_owned(), vec![0.0, 0.0, 0.0, 0.0]),
            ("vig".to_owned(), vec![0.0, 0.0, 0.0, 1.0]),
        ];
        let r = rays_from(2, 1, &arrays);
        assert_eq!((r.x, r.y), (vec![0.0, 1.0], vec![0.0, 1.0]));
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
        let (cols, cell) = grid(4, 380.0, 300.0, below, line, 150.0);
        let rows = 4usize.div_ceil(cols) as f32;
        let lines = if cell >= 150.0 { 1.0 } else { 2.0 };
        assert!(rows * (cell + below + line * lines + GAP) <= 300.0 + 1e-3);
        assert!(cols as f32 * cell + (cols as f32 - 1.0) * GAP <= 380.0 + 1e-3);
        // 横長なら 1 行、縦長なら 1 列
        assert_eq!(grid(4, 1200.0, 300.0, below, line, 100.0).0, 4);
        assert_eq!(grid(4, 200.0, 1200.0, below, line, 100.0).0, 1);
        // 1 つだけなら上限 260
        assert_eq!(grid(1, 1000.0, 1000.0, below, line, 100.0), (1, 260.0));
        // 狭すぎるときは下限 60
        assert_eq!(grid(9, 100.0, 100.0, below, line, 100.0).1, 60.0);
        // 高さが決まらないときは幅だけ
        assert_eq!(grid(4, 500.0, f32::INFINITY, below, line, 100.0).0, 3);
    }

    /// 十字・Airy 円・点を枠の写し方で置き、指した所は重心からの µm
    #[test]
    fn paint_cell() {
        let rect = Rect2::from_min_size(V2::ZERO, v2(100.0, 100.0));
        let cell = SpotView::FIT.cell(rect, 2.0);
        assert_eq!(cell.center, v2(50.0, 50.0));
        let r = [rays(1, 3, &[(0.001, 0.002)])];
        let style = Style {
            grid: Rgba::rgb(1, 1, 1),
            airy: Rgba::rgb(2, 2, 2),
        };
        let col = |w: usize| Rgba::rgb(w as u8, 0, 0);
        let p = paint(rect, cell, Some(5.0), (0.0, 0.0), r.iter(), &col, style);
        assert_eq!(p.len(), 4);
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
