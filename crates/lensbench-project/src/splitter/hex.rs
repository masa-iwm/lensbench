//! 六角柱の BS（[`SplitForm::Hex`]）の寸法と描く形。
//!
//! 柱の断面は、口 A・B の面（向かい合う 2 辺、一辺 `size`）と口 C・D の面（向かい合う 2 辺、一辺 `size`、
//! 反射の向き dC に垂直）と、光の通らない 2 辺の六角形。分ける面は口 A の面の C から遠い端から口 B の面の C の側の端
//! へ渡る対角線で、中心から 4 つの口の面の中心までがどれも A から B までの長さの半分になる。

use lensbench_core::math::{add, cross, dot, mtv, mv, norm, scale, sub, M3, V3};

use super::{SplitForm, SplitterSpec};
use crate::Ctx;

/// 分ける面の傾き θ [deg]（1 軸の傾きの大きさ）
fn theta(sp: &SplitterSpec) -> f64 {
    sp.angle[0].abs().max(sp.angle[1].abs())
}

/// 口 A から B までの長さ: size·tan θ
pub(super) fn length(sp: &SplitterSpec) -> f64 {
    sp.size * theta(sp).to_radians().tan()
}

pub(super) fn check(sp: &SplitterSpec) -> Result<(), String> {
    let [tx, ty] = sp.angle;
    let t = theta(sp);
    if (tx != 0.0 && ty != 0.0) || !(t > 45.0 && t < 90.0) {
        return Err(
            "a hexagonal prism's angle must tilt about one axis by more than 45 and less than 90 degrees ([±θ, 0] or [0, ±θ]; 45 is a cube)"
                .into(),
        );
    }
    if sp.size.is_nan() || sp.size <= 0.0 {
        return Err("a hexagonal prism needs size (the edge of the port faces)".into());
    }
    if sp.glass.is_empty() {
        return Err("a hexagonal prism needs glass".into());
    }
    Ok(())
}

/// 2 つの半分（口 A の側・口 B の側）の頂点（BS の座標）
pub(super) fn halves(sp: &SplitterSpec) -> [Vec<V3>; 2] {
    debug_assert_eq!(sp.form, SplitForm::Hex);
    let (a, l) = (sp.size, length(sp));
    let (_, dc) = sp.dirs();
    let ez = [0.0, 0.0, 1.0];
    // 断面の横の向き（C の側）と柱の向き
    let side = sub(dc, scale(ez, dc[2]));
    let ey = scale(side, 1.0 / norm(side));
    let ex = cross(ey, ez);
    let (cd, sd) = (dc[2], dot(dc, ey));
    let h = 0.5 * a;
    let p = |z: f64, y: f64| [z, y];
    // 断面の頂点 [z, y]: A の面の遠い端・近い端、C の面の外の端、B の面の近い端・遠い端、D の面の外の端
    let af = p(0.0, -h);
    let ac = p(0.0, h);
    let cv = p(l - a * sd, h + a * cd);
    let bc = p(l, h);
    let bf = p(l, -h);
    let dv = p(a * sd, -h - a * cd);
    let prism = |q: &[[f64; 2]]| -> Vec<V3> {
        [-h, h]
            .iter()
            .flat_map(|&x| {
                q.iter()
                    .map(move |&[z, y]| add(add(scale(ez, z), scale(ey, y)), scale(ex, x)))
            })
            .collect()
    };
    [prism(&[af, ac, cv, bc]), prism(&[bc, bf, dv, af])]
}

impl Ctx<'_, '_> {
    /// 六角柱の BS の描く形: 最初に通ったときに 2 つの半分を作り（点は最初の面 j0 の座標 fr で）、ほかの通り方は面を足す
    pub(super) fn hex_drawn(&mut self, key: &str, fr: (V3, M3), j0: usize, surfaces: Vec<usize>) {
        if let Some(v) = self.prisms.bs_drawn.get(key) {
            for &i in v {
                if let Some(d) = self.prisms.drawn.get_mut(i) {
                    d.surfaces.extend(surfaces.iter().copied());
                }
            }
            return;
        }
        let info = &self.split.info[key];
        let (so, sr) = info.s;
        let (fo, fm) = fr;
        let mut made = Vec::new();
        for (pts, half) in halves(&info.spec).into_iter().zip(["a", "b"]) {
            let pts = pts
                .iter()
                .map(|&p| mtv(&fm, sub(add(so, mv(&sr, p)), fo)))
                .collect();
            made.push(self.prisms.drawn.len());
            self.prisms.drawn.push(lensbench_core::mech::DrawnSolid {
                name: format!("{} {half}", info.id),
                glass: info.spec.glass.clone(),
                surface: j0,
                surfaces: surfaces.clone(),
                pts,
            });
        }
        self.prisms.bs_drawn.insert(key.to_string(), made);
    }
}
