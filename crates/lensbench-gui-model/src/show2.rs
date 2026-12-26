//! 図の「表示の設定」の「2D に出すもの」: 要素の名前・寸法線・カーソルの座標と、光軸の上の点（焦点・瞳など）

use lensbench_core::text::fmt_sig;
use lensbench_draw::axis_points::{self, AxisPoint, PointKind};
use lensbench_draw::geom::Rect2;
use lensbench_draw::view2d::Xform;
use lensbench_gui_base::i18n::{n_, tr, trf};
use serde::{Deserialize, Serialize};

/// 2D の図に出すもの（初めは [`ITEMS`] の全部で、[`POINTS`] は無し。アプリに 1 つで、次に開いたときも使う）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Show2 {
    /// 要素の名前
    pub names: bool,
    /// 間隔の寸法線
    pub dims: bool,
    /// 指した点の座標と、そこを通るクロスライン・原点の印
    pub cursor: bool,
    /// 焦点・主点・節点・瞳・近軸像・絞りの印
    pub focal: bool,
    pub principal: bool,
    pub nodal: bool,
    pub pupils: bool,
    pub paraxial_image: bool,
    pub stop: bool,
}

impl Default for Show2 {
    fn default() -> Self {
        Show2 {
            names: true,
            dims: true,
            cursor: true,
            focal: false,
            principal: false,
            nodal: false,
            pupils: false,
            paraxial_image: false,
            stop: false,
        }
    }
}

impl Show2 {
    /// 光軸の上の点 p を出すか
    pub fn point(&self, p: &AxisPoint) -> bool {
        match p.kind {
            PointKind::Focal => self.focal,
            PointKind::Principal => self.principal,
            PointKind::Nodal => self.nodal,
            PointKind::Pupil => self.pupils,
            PointKind::ParaxialImage => self.paraxial_image,
            PointKind::Stop => self.stop,
        }
    }

    /// 図の外にある点・無限遠の点の断りの行（whole は全体表示の写し方、area は図の矩形）
    pub fn outside(&self, points: &[AxisPoint], whole: Xform, area: Rect2) -> Vec<String> {
        let out = axis_points::outside(points, &|p| self.point(p), whole, area);
        let (near, far): (Vec<&AxisPoint>, Vec<&AxisPoint>) = out
            .into_iter()
            .map(|i| &points[i])
            .partition(|p| p.at.is_some());
        let join = |v: &[&AxisPoint], f: fn(&AxisPoint) -> String| {
            v.iter().map(|p| f(p)).collect::<Vec<_>>().join(", ")
        };
        let mut lines = Vec::new();
        if !near.is_empty() {
            lines.push(trf("Outside the figure: {}", &[&join(&near, point_value)]));
        }
        if !far.is_empty() {
            lines.push(trf("At infinity: {}", &[&join(&far, point_name)]));
        }
        lines
    }
}

/// 光軸の上の点の、図に出す名前
pub fn point_name(p: &AxisPoint) -> String {
    match (p.kind, p.image_side) {
        (PointKind::Focal, false) => "F",
        (PointKind::Focal, true) => "F′",
        (PointKind::Principal, false) => "H",
        (PointKind::Principal, true) => "H′",
        (PointKind::Nodal, false) => "N",
        (PointKind::Nodal, true) => "N′",
        (PointKind::Pupil, false) => tr("Entrance pupil"),
        (PointKind::Pupil, true) => tr("Exit pupil"),
        (PointKind::ParaxialImage, _) => tr("Paraxial image"),
        (PointKind::Stop, _) => tr("Aperture stop"),
    }
    .to_string()
}

/// 名前と、基準の面からの位置
fn point_value(p: &AxisPoint) -> String {
    let (name, v) = (point_name(p), fmt_sig(p.value, 6));
    match (p.kind, p.image_side) {
        (PointKind::Stop, _) => trf("{} (surface {})", &[&name, &p.surface]),
        (_, true) => trf("{} {} mm from the image surface", &[&name, &v]),
        (_, false) => trf("{} {} mm from surface {}", &[&name, &v, &p.surface]),
    }
}

/// 指した点の説明の 1 行（基準の面からの位置と、直径か波長）
pub fn point_tip(p: &AxisPoint) -> String {
    let at = point_value(p);
    match (p.kind, p.semi) {
        (PointKind::Pupil | PointKind::Stop, Some(r)) => {
            trf("{}, diameter {} mm", &[&at, &fmt_sig(2.0 * r, 6)])
        }
        (PointKind::Pupil | PointKind::Stop, None) => at,
        _ => trf("{}, wavelength {}", &[&at, &p.wave]),
    }
}

/// 描く光線の選び「像面まで届く光線だけ」（2D・3D の図と書き出し。初めは切: けられに気づけるように）の名前と説明
pub const WHOLE_RAYS: (&str, &str) = (
    n_("Only rays that reach the image"),
    n_("Leaves out the rays stopped on the way by an aperture, a mechanical part or a ray error (2D, 3D and exports). The figure says how many are left out"),
);

/// 項目 1 つの、[`Show2`] の中の場所
pub type Item = fn(&mut Show2) -> &mut bool;

/// 「2D に出すもの」に並べる項目（訳す前の名前と場所）
pub const ITEMS: [(&str, Item); 3] = [
    (n_("Element names"), |s| &mut s.names),
    (n_("Dimensions"), |s| &mut s.dims),
    (n_("Cursor coordinates and crosshair"), |s| &mut s.cursor),
];

/// 「光軸の上の点」に並べる項目（訳す前の名前と場所）
pub const POINTS: [(&str, Item); 6] = [
    (n_("Focal points F, F′"), |s| &mut s.focal),
    (n_("Principal points H, H′"), |s| &mut s.principal),
    (n_("Nodal points N, N′"), |s| &mut s.nodal),
    (n_("Entrance and exit pupils"), |s| &mut s.pupils),
    (n_("Paraxial image"), |s| &mut s.paraxial_image),
    (n_("Stop surface"), |s| &mut s.stop),
];

/// 「光軸の上の点」の説明
pub const POINTS_WHY: &str = n_("Marks the paraxial points of the whole system on the optical axis (2D). Object-space points lie on the axis entering surface 1 and image-space points on the axis leaving the last surface, so in a folded system they are on the extension of that axis. Point at a mark to see its position; points outside the figure or at infinity are listed at the top");

#[cfg(test)]
mod tests {
    use super::*;
    use lensbench_draw::geom::v2;

    fn point(kind: PointKind, image_side: bool, at: Option<f64>) -> AxisPoint {
        AxisPoint {
            kind,
            image_side,
            wave: 2,
            surface: 1,
            value: at.unwrap_or(f64::INFINITY),
            semi: at.map(|_| 5.0),
            at: at.map(|z| [z, 0.0, 0.0]),
            axis: [1.0, 0.0, 0.0],
        }
    }

    /// 図の外の点は位置と一緒に、無限遠の点は名前だけ、選んだ種類の分が断りの行に出る
    #[test]
    fn points_out_of_the_figure_are_listed() {
        let area = Rect2::from_min_size(v2(0.0, 0.0), v2(200.0, 100.0));
        let whole = Xform {
            center: area.center(),
            cz: 0.0,
            cy: 0.0,
            s: 1.0,
        };
        let points = [
            point(PointKind::Focal, false, Some(-500.0)),
            point(PointKind::Focal, true, Some(50.0)),
            point(PointKind::Pupil, true, None),
            point(PointKind::Nodal, true, None),
        ];
        let mut show = Show2::default();
        assert!(show.outside(&points, whole, area).is_empty());
        for (_, at) in POINTS {
            *at(&mut show) = true;
        }
        let lines = show.outside(&points, whole, area);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].contains("F -500 mm") && !lines[0].contains("F′"));
        assert!(lines[1].contains("N′"), "{lines:?}");
        assert!(point_tip(&points[1]).contains("50 mm"));
    }
}
