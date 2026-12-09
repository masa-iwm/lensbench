//! 玉・群の剛体の動きをブロックの置き方に足す（GUI が最適化の結果の `id.decenter/0` などを組合せに当てる）

use crate::Place;

impl Place {
    /// 剛体の動き m = [dx, dy, tx, ty, tz]（core の玉・群のパラメータ `id.dx`・`id.decenter/0` …。置き方の前の座標で、
    /// 前面の頂点のまわりに「偏心のあと X→Y→Z」）をこの置き方の後に当てた置き方。動きの傾きで置き方の偏心が光軸の
    /// 向きの成分を持つ（偏心した置き方を傾ける）ときは、偏心 2 つと傾き 3 つで書けないので None
    pub fn moved_by(&self, m: [f64; 5]) -> Option<Place> {
        use lensbench_core::math::{mm, mv, rot};
        let r = |t: &[f64]| mm(&mm(&rot(0, t[0]), &rot(1, t[1])), &rot(2, t[2]));
        let ru = r(&m[2..]);
        let d0 = [self.decenter[0], self.decenter[1], 0.0];
        let d = mv(&ru, d0);
        if d[2].abs() > 1e-12 * (1.0 + d0[0].abs() + d0[1].abs()) {
            return None;
        }
        let rn = mm(&ru, &r(&self.tilt));
        let deg = f64::to_degrees;
        let ty = deg(rn[0][2].clamp(-1.0, 1.0).asin());
        let tx = deg((-rn[1][2]).atan2(rn[2][2]));
        let tz = deg((-rn[0][1]).atan2(rn[0][0]));
        Some(Place {
            decenter: [d[0] + m[0], d[1] + m[1]],
            tilt: [tx, ty, tz],
            ..self.clone()
        })
    }
}
