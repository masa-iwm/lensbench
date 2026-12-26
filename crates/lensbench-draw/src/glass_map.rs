//! ガラスマップ（アッベ図。横 νd（右ほど小さい）、縦 nd）: 見えている範囲（拡大・移動・囲んで拡大）、目盛り、
//! 塗る形、指した点。ガラスの一覧と色はツールキットの側が渡す

use crate::color::Rgba;
use crate::geom::{v2, Align, Rect2, V2};
use crate::nav::PanZoom;
use crate::prim::{Font, Prim, Text};
use std::borrow::Cow;

/// lo..hi に n 本ほどのきりのよい（1・2・5×10^n の間隔の）目盛りと、その小数の桁
pub fn ticks(lo: f64, hi: f64, n: usize) -> (Vec<f64>, usize) {
    let (lo, hi) = (lo.min(hi), lo.max(hi));
    let raw = (hi - lo) / n.max(1) as f64;
    if !(raw.is_finite() && raw > 0.0) {
        return (vec![], 0);
    }
    let p = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * p)
        .find(|&s| s >= raw * (1.0 - 1e-9))
        .unwrap_or(10.0 * p);
    let digits = (-step.log10().floor()).max(0.0) as usize;
    let mut v = vec![];
    let mut k = (lo / step).ceil();
    // 10^digits（掛けて作る。10 の整数乗は桁が小さい間は丸めが無い）
    let q = (0..digits).fold(1.0, |q, _| q * 10.0);
    while k * step <= hi + step * 1e-9 {
        v.push((k * step * q).round() / q);
        k += 1.0;
    }
    (v, digits)
}

/// 図の場所 r の中の、点を描く所（左に nd の目盛り、下に νd の目盛りの分をあける）
pub fn plot_rect(r: Rect2) -> Rect2 {
    Rect2::from_min_max(r.min + v2(40.0, 22.0), r.max - v2(12.0, 32.0))
}

/// 塗る形の色
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// 目盛りの字（線はこれを薄めた色）
    pub axis: Rgba,
    /// ガラスの点
    pub dot: Rgba,
    /// 選んだガラスの輪
    pub highlight: Rgba,
}

/// 指した点に近いと見なす距離 [px]
const NEAR: f32 = 12.0;

impl MapView {
    /// (νd, nd) の、点を描く所 rect の上の画面の点
    pub fn to(&self, rect: Rect2, vd: f64, nd: f64) -> V2 {
        v2(
            rect.left() + ((vd - self.vd0) / (self.vd1 - self.vd0)) as f32 * rect.width(),
            rect.bottom() - ((nd - self.nd0) / (self.nd1 - self.nd0)) as f32 * rect.height(),
        )
    }

    /// 目盛りの線と字・軸の名前・案内（全体表示でないとき hint）。rect は点を描く所
    pub fn axes<'a>(&self, rect: Rect2, axis: Rgba, hint: &'a str) -> Vec<Prim<'a>> {
        let mut out = Vec::new();
        let font = Font::Prop(10.0);
        let line = axis.fade(0.3);
        let text = |pos: V2, align: [Align; 2], t: Cow<'a, str>| {
            Prim::Text(Text {
                pos,
                align,
                text: t,
                font,
                color: axis,
            })
        };
        let MapView { vd0, vd1, nd0, nd1 } = *self;
        let (vts, vdig) = ticks(vd1, vd0, 8);
        for vd in vts {
            let p = self.to(rect, vd, nd0);
            out.push(Prim::Seg([p, self.to(rect, vd, nd1)], line, 0.5));
            out.push(text(
                p + v2(0.0, 2.0),
                [Align::Center, Align::Min],
                Cow::Owned(format!("{vd:.vdig$}")),
            ));
        }
        let (nts, ndig) = ticks(nd0, nd1, 7);
        for nd in nts {
            let p = self.to(rect, vd0, nd);
            out.push(Prim::Seg([p, self.to(rect, vd1, nd)], line, 0.5));
            out.push(text(
                p - v2(3.0, 0.0),
                [Align::Max, Align::Center],
                Cow::Owned(format!("{nd:.ndig$}")),
            ));
        }
        let bottom = v2(rect.center().x, rect.bottom());
        out.push(text(
            bottom + v2(0.0, 16.0),
            [Align::Center, Align::Min],
            Cow::Borrowed("νd"),
        ));
        out.push(text(
            rect.min - v2(0.0, 6.0),
            [Align::Center, Align::Max],
            Cow::Borrowed("nd"),
        ));
        if !self.is_full() {
            out.push(text(
                rect.min + v2(16.0, -6.0),
                [Align::Min, Align::Max],
                Cow::Borrowed(hint),
            ));
        }
        out
    }

    /// ガラスの点（(νd, nd) の並び。有限でないものは描かない）と、選んだガラスの輪
    pub fn points(
        &self,
        rect: Rect2,
        pts: impl Iterator<Item = (f64, f64)>,
        sel: Option<(f64, f64)>,
        style: Style,
    ) -> Vec<Prim<'static>> {
        let ok = |vd: f64, nd: f64| nd.is_finite() && vd.is_finite();
        let mut out: Vec<Prim> = pts
            .filter(|&(vd, nd)| ok(vd, nd))
            .map(|(vd, nd)| Prim::Dot(self.to(rect, vd, nd), 2.0, style.dot))
            .collect();
        if let Some((vd, nd)) = sel.filter(|&(vd, nd)| ok(vd, nd)) {
            out.push(Prim::Ring(self.to(rect, vd, nd), 5.0, style.highlight, 2.0));
        }
        out
    }

    /// 探している値の印（十字）
    pub fn target(&self, rect: Rect2, (vd, nd): (f64, f64), style: Style) -> Vec<Prim<'static>> {
        let c = self.to(rect, vd, nd);
        let arm = |d: V2| Prim::Line(vec![c - d, c + d], style.highlight, 2.0);
        vec![arm(v2(7.0, 0.0)), arm(v2(0.0, 7.0))]
    }

    /// 画面の点 p にいちばん近いガラス（pts の何番目か。点を描く所の外や、近くに無ければ None）
    pub fn near(&self, rect: Rect2, pts: impl Iterator<Item = (f64, f64)>, p: V2) -> Option<usize> {
        if !rect.expand(3.0).contains(p) {
            return None;
        }
        pts.enumerate()
            .filter(|&(_, (vd, nd))| nd.is_finite() && vd.is_finite())
            .map(|(i, (vd, nd))| (i, (self.to(rect, vd, nd) - p).length()))
            .filter(|&(_, d)| d < NEAR)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }
}

/// ガラスマップの見えている範囲（νd は vd0 が左。左ほど大きい）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapView {
    pub vd0: f64,
    pub vd1: f64,
    pub nd0: f64,
    pub nd1: f64,
}

impl MapView {
    /// 全体表示
    pub const FULL: MapView = MapView {
        vd0: 95.0,
        vd1: 15.0,
        nd0: 1.4,
        nd1: 2.1,
    };
    /// 拡大の限り（幅の最小）
    pub const MIN_VD: f64 = 0.5;
    pub const MIN_ND: f64 = 0.005;

    pub fn is_full(&self) -> bool {
        *self == Self::FULL
    }

    /// 点 pts (νd, nd) が全部入る範囲（まわりに 1 割ずつあける。点が無ければ全体）
    pub fn around(pts: impl Iterator<Item = (f64, f64)>) -> MapView {
        let mut v: Option<[f64; 4]> = None;
        for (x, y) in pts.filter(|p| p.0.is_finite() && p.1.is_finite()) {
            let [a, b, c, d] = v.unwrap_or([x, x, y, y]);
            v = Some([a.max(x), b.min(x), c.min(y), d.max(y)]);
        }
        let mut out = Self::FULL;
        if let Some([a, b, c, d]) = v {
            let (w, h) = (0.1 * (a - b), 0.1 * (d - c));
            out.set_range(a + w, b - w, c - h, d + h);
        }
        out
    }

    /// (vd, nd) を中心に factor 倍に拡大する（1 より小さければ縮小）。全体より広くはしない
    pub fn zoom(&mut self, vd: f64, nd: f64, factor: f64) {
        self.zoom2(vd, nd, factor, factor);
    }

    /// 横を fx 倍、縦を fy 倍に拡大（Ctrl＋Shift／Alt＋ホイールは片方だけ）
    pub fn zoom2(&mut self, vd: f64, nd: f64, fx: f64, fy: f64) {
        if !(fx.is_finite() && fx > 0.0 && fy.is_finite() && fy > 0.0) {
            return;
        }
        let f = Self::FULL;
        let (fw, fh) = (f.vd0 - f.vd1, f.nd1 - f.nd0);
        let w = ((self.vd0 - self.vd1) / fx).clamp(Self::MIN_VD, fw);
        let h = ((self.nd1 - self.nd0) / fy).clamp(Self::MIN_ND, fh);
        // 指した点が画面上で動かないように
        let a = (self.vd0 - vd) / (self.vd0 - self.vd1);
        let b = (nd - self.nd0) / (self.nd1 - self.nd0);
        self.vd0 = vd + a * w;
        self.vd1 = self.vd0 - w;
        self.nd0 = nd - b * h;
        self.nd1 = self.nd0 + h;
        self.keep_inside();
    }

    /// 範囲を (dvd, dnd) だけずらす（全体の外へは出さない）
    pub fn pan(&mut self, dvd: f64, dnd: f64) {
        self.vd0 += dvd;
        self.vd1 += dvd;
        self.nd0 += dnd;
        self.nd1 += dnd;
        self.keep_inside();
    }

    fn keep_inside(&mut self) {
        let f = Self::FULL;
        if self.vd0 > f.vd0 {
            let d = self.vd0 - f.vd0;
            self.vd0 -= d;
            self.vd1 -= d;
        }
        if self.vd1 < f.vd1 {
            let d = f.vd1 - self.vd1;
            self.vd0 += d;
            self.vd1 += d;
        }
        if self.nd0 < f.nd0 {
            let d = f.nd0 - self.nd0;
            self.nd0 += d;
            self.nd1 += d;
        }
        if self.nd1 > f.nd1 {
            let d = self.nd1 - f.nd1;
            self.nd0 -= d;
            self.nd1 -= d;
        }
        // 全体と同じ幅なら丸めの誤差を残さない
        if (self.vd0 - self.vd1 - (f.vd0 - f.vd1)).abs() < 1e-9 {
            self.vd0 = f.vd0;
            self.vd1 = f.vd1;
        }
        if (self.nd1 - self.nd0 - (f.nd1 - f.nd0)).abs() < 1e-9 {
            self.nd0 = f.nd0;
            self.nd1 = f.nd1;
        }
    }
}

impl MapView {
    /// 図の上の操作 pz（[`crate::nav::read`]）を、点を描く所 rect（画面）の範囲に当てる。囲んで拡大は、
    /// 囲んだ枠（rect の外は切る）をそのまま見える範囲にする（縦横は別に決まる。移動を先にすると全体表示では
    /// 全体の外へ出せず効かない）
    pub fn apply(&mut self, pz: &PanZoom, rect: Rect2) {
        if pz.reset {
            *self = Self::FULL;
            return;
        }
        if let Some(b) = pz.area {
            let b = b.intersect(rect);
            if b.is_positive() {
                let (v0, n1) = self.at(rect, b.min);
                let (v1, n0) = self.at(rect, b.max);
                self.set_range(v0, v1, n0, n1);
            }
            return;
        }
        if pz.pan != V2::ZERO {
            let d = pz.pan;
            self.pan(
                -(d.x / rect.width()) as f64 * (self.vd1 - self.vd0),
                (d.y / rect.height()) as f64 * (self.nd1 - self.nd0),
            );
        }
        if let Some(p) = pz.at {
            let (v, n) = self.at(rect, p);
            self.zoom2(v, n, pz.zoom_xy.x as f64, pz.zoom_xy.y as f64);
        }
    }

    /// 画面の点 p（点を描く所 rect の中）の (νd, nd)
    fn at(&self, rect: Rect2, p: V2) -> (f64, f64) {
        let tx = ((p.x - rect.left()) / rect.width()) as f64;
        let ty = ((rect.bottom() - p.y) / rect.height()) as f64;
        (
            self.vd0 + tx * (self.vd1 - self.vd0),
            self.nd0 + ty * (self.nd1 - self.nd0),
        )
    }

    /// 見える範囲を νd vd0..vd1（vd0 が左）・nd nd0..nd1 にする（拡大の限りより狭ければ中心で広げ、全体の内側へ）
    fn set_range(&mut self, vd0: f64, vd1: f64, nd0: f64, nd1: f64) {
        let f = Self::FULL;
        let w = (vd0 - vd1).clamp(Self::MIN_VD, f.vd0 - f.vd1);
        let h = (nd1 - nd0).clamp(Self::MIN_ND, f.nd1 - f.nd0);
        let (cv, cn) = ((vd0 + vd1) / 2.0, (nd0 + nd1) / 2.0);
        self.vd0 = cv + w / 2.0;
        self.vd1 = cv - w / 2.0;
        self.nd0 = cn - h / 2.0;
        self.nd1 = cn + h / 2.0;
        self.keep_inside();
    }
}

impl Default for MapView {
    fn default() -> Self {
        Self::FULL
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_ticks() {
        let (t, d) = ticks(15.0, 95.0, 8);
        assert_eq!(t, vec![20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0]);
        assert_eq!(d, 0);
        let (t, d) = ticks(1.4, 2.1, 7);
        assert_eq!(t.len(), 8);
        assert_eq!(d, 1);
        let (t, d) = ticks(1.512, 1.53, 7);
        assert_eq!(d, 3);
        assert!(t.iter().all(|&x| (1.512..=1.53).contains(&x)));
        assert_eq!(ticks(1.0, 1.0, 5), (vec![], 0));
    }

    /// 点のまわりに合わせた範囲は、全体の内側で全部の点を含む。1 点だけなら拡大の限りまで、点が無ければ全体
    #[test]
    fn map_view_around_points() {
        let pts = [(40.0, 1.85), (37.0, 1.80), (f64::NAN, 1.0)];
        let v = MapView::around(pts.into_iter());
        assert!(
            (v.vd0 - 40.3).abs() < 1e-9 && (v.vd1 - 36.7).abs() < 1e-9,
            "{v:?}"
        );
        assert!(
            (v.nd0 - 1.795).abs() < 1e-9 && (v.nd1 - 1.855).abs() < 1e-9,
            "{v:?}"
        );
        let one = MapView::around([(40.0, 1.85)].into_iter());
        assert!((one.vd0 - one.vd1 - MapView::MIN_VD).abs() < 1e-9);
        assert!(MapView::around([].into_iter()).is_full());
    }

    /// 点は見える範囲の写しで置き、指した点はいちばん近いもの（遠い・外は無し）。全体表示では案内を出さない
    #[test]
    fn map_points_axes_and_near() {
        let rect = plot_rect(Rect2::from_min_size(V2::ZERO, v2(852.0, 754.0)));
        assert_eq!(rect, Rect2::from_min_max(v2(40.0, 22.0), v2(840.0, 722.0)));
        let v = MapView::FULL;
        // νd 95 が左、nd 1.4 が下
        assert_eq!(v.to(rect, 95.0, 1.4), v2(40.0, 722.0));
        assert!((v.to(rect, 55.0, 1.75) - rect.center()).length() < 1e-3);
        let st = Style {
            axis: Rgba::rgb(100, 100, 100),
            dot: Rgba::rgb(1, 2, 3),
            highlight: Rgba::rgb(4, 5, 6),
        };
        let pts = [(55.0, 1.75), (f64::NAN, 1.5), (60.0, 1.75)];
        let p = v.points(rect, pts.into_iter(), Some(pts[2]), st);
        assert_eq!(p.len(), 3);
        assert!(matches!(p[2], Prim::Ring(_, 5.0, c, 2.0) if c == st.highlight));
        let c = rect.center();
        assert_eq!(v.near(rect, pts.into_iter(), c + v2(3.0, 0.0)), Some(0));
        assert_eq!(v.near(rect, pts.into_iter(), c - v2(48.0, 0.0)), Some(2));
        assert_eq!(v.near(rect, pts.into_iter(), c + v2(0.0, 30.0)), None);
        assert_eq!(v.near(rect, pts.into_iter(), v2(0.0, 0.0)), None);
        let texts = |p: &[Prim]| {
            p.iter()
                .filter_map(|q| match q {
                    Prim::Text(t) => Some(t.text.to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let a = v.axes(rect, st.axis, "hint");
        let t = texts(&a);
        assert!(t.contains(&"90".to_owned()) && t.contains(&"1.4".to_owned()));
        assert!(!t.contains(&"hint".to_owned()));
        assert!(a
            .iter()
            .any(|q| matches!(q, Prim::Seg(_, c, 0.5) if *c == st.axis.fade(0.3))));
        let mut z = v;
        z.zoom(55.0, 1.75, 2.0);
        assert!(texts(&z.axes(rect, st.axis, "hint")).contains(&"hint".to_owned()));
    }
    use crate::geom::v2 as pos2;

    /// アッベ図の拡大は指した点を動かさず、縮小は全体まで、移動は全体の外へ出ない
    #[test]
    fn map_view_zoom_pan() {
        let mut v = MapView::default();
        assert!(v.is_full());
        // (60, 1.6) を中心に 4 倍
        let a = (v.vd0 - 60.0) / (v.vd0 - v.vd1);
        let b = (1.6 - v.nd0) / (v.nd1 - v.nd0);
        v.zoom(60.0, 1.6, 4.0);
        assert!((v.vd0 - v.vd1 - 20.0).abs() < 1e-9);
        assert!((v.nd1 - v.nd0 - 0.175).abs() < 1e-9);
        assert!(((v.vd0 - 60.0) / (v.vd0 - v.vd1) - a).abs() < 1e-9);
        assert!(((1.6 - v.nd0) / (v.nd1 - v.nd0) - b).abs() < 1e-9);
        // 右下へ大きく動かしても全体の内側
        v.pan(-1000.0, -10.0);
        assert!((v.vd1 - 15.0).abs() < 1e-9 && (v.nd0 - 1.4).abs() < 1e-9);
        assert!((v.vd0 - v.vd1 - 20.0).abs() < 1e-9);
        // 縮小しすぎても全体まで
        v.zoom(30.0, 1.5, 1e-3);
        assert!(v.is_full());
        // 拡大の限り
        v.zoom(50.0, 1.7, 1e9);
        assert!((v.vd0 - v.vd1 - MapView::MIN_VD).abs() < 1e-9);
        assert!((v.nd1 - v.nd0 - MapView::MIN_ND).abs() < 1e-9);
    }

    /// 囲んで拡大: 全体表示から囲んだ枠がそのまま見える範囲になる（移動が全体の外へ出せなくても効く）
    #[test]
    fn map_view_zoom_to_box() {
        let rect = Rect2::from_min_max(pos2(0.0, 0.0), pos2(800.0, 700.0));
        let mut v = MapView::FULL;
        // 横 νd 95→15 を 800 px、縦 nd 2.1→1.4 を 700 px: x 100..300 は νd 85..65、y 100..200 は nd 2.0..1.9
        let pz = PanZoom {
            zoom: 3.0,
            at: Some(rect.center()),
            pan: rect.center() - pos2(200.0, 150.0),
            area: Some(Rect2::from_min_max(pos2(100.0, 100.0), pos2(300.0, 200.0))),
            ..PanZoom::NONE
        };
        v.apply(&pz, rect);
        for (got, want) in [(v.vd0, 85.0), (v.vd1, 65.0), (v.nd0, 1.9), (v.nd1, 2.0)] {
            assert!((got - want).abs() < 1e-6, "{v:?}");
        }
        // 端の近くでも枠のとおり（全体の外の分は内側へ寄せる）
        let mut v = MapView::FULL;
        let pz = PanZoom {
            area: Some(Rect2::from_min_max(pos2(-50.0, 600.0), pos2(80.0, 690.0))),
            ..pz
        };
        v.apply(&pz, rect);
        assert!(
            (v.vd0 - 95.0).abs() < 1e-6 && (v.vd1 - 87.0).abs() < 1e-6,
            "{v:?}"
        );
        assert!(
            (v.nd0 - 1.41).abs() < 1e-6 && (v.nd1 - 1.5).abs() < 1e-6,
            "{v:?}"
        );
        // 囲まない操作は前のとおり（移動 → 指した所で拡大）
        let mut v = MapView::FULL;
        v.apply(
            &PanZoom {
                zoom: 2.0,
                zoom_xy: V2::splat(2.0),
                at: Some(rect.center()),
                ..PanZoom::NONE
            },
            rect,
        );
        assert!((v.vd0 - v.vd1 - 40.0).abs() < 1e-6 && (v.vd0 - 75.0).abs() < 1e-6);
    }
}
