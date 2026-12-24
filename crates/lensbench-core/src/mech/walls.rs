//! 光線を切る壁: 穴の壁と、穴の無い z の範囲（閉じた壁。ふた・板・ロッド、ミラーの裏のふさがったホルダ）

use super::{Bore, MechPart};

impl MechPart {
    /// 光軸を折る部品の枝か、素子の表が外に出たマウントの本体（穴の無い z の範囲が、詰まった壁とは限らない部品）
    pub fn folds(&self) -> bool {
        !self.fold_with.is_empty() || self.open_front
    }

    /// 穴の無い z の範囲（中まで詰まった円柱・角柱で、光を通さない）。z の小さい順。
    ///
    /// 光軸を折る部品の枝と、素子の表が外に出たマウントの本体では空: 穴の並びは素子の手前までで、その先は光の折れる
    /// 空間（穴が無いのは、詰まっているからでない）。穴も外径も無い部品は形が分からないので空
    pub fn closed(&self) -> Vec<[f64; 2]> {
        if self.folds() || (self.bores.is_empty() && self.outer_radius <= 0.0) {
            return Vec::new();
        }
        let [lo, hi] = self.z_range();
        let mut spans: Vec<[f64; 2]> = self
            .bores
            .iter()
            .map(|b| [b.z0.min(b.z1), b.z0.max(b.z1)])
            .collect();
        spans.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut out = Vec::new();
        let mut z = lo;
        for [a, b] in spans.into_iter().chain([[hi, hi]]) {
            // 穴のつなぎ目の丸めの違いは隙間としない
            if a.min(hi) > z + 10.0 * super::CLOSED_TOL {
                out.push([z, a.min(hi)]);
            }
            z = z.max(b);
        }
        out
    }

    /// 光線を切る壁: 穴（[`MechPart::bores`]）と、閉じた壁（[`MechPart::closed`]）を半径 0 の穴として並べたもの。
    /// 光線を部品で切る計算は、すべてこれを使う
    pub fn walls(&self) -> Vec<Bore> {
        let closed = self.closed().into_iter().map(|[z0, z1]| Bore {
            z0,
            z1,
            radius: 0.0,
        });
        self.bores.iter().copied().chain(closed).collect()
    }

    /// 非順次の追跡で光を通さない輪 [z0, z1, 内側の半径, 外側の半径]（部品の座標）。順次の追跡（[`MechPart::walls`]）と同じ所を
    /// 切る: 内側は穴の半径（重なる穴は細い方）で、描く断面（[`MechPart::profile`]）と違って保持径まで広げない（素子を受ける
    /// 縁も壁）。両端は少し縮めて、壁に当てた素子の面と重ならないようにする（端に触れるだけの光線は切らない）
    pub fn opaque(&self) -> Vec<[f64; 4]> {
        let mut rings = self.profile();
        for q in &mut rings {
            let m = 0.5 * (q[0] + q[1]);
            let bore = self
                .bores
                .iter()
                .filter(|b| b.z0.min(b.z1) <= m && m <= b.z0.max(b.z1))
                .map(|b| b.radius)
                .fold(f64::INFINITY, f64::min);
            q[2] = if bore.is_finite() {
                bore.min(q[3])
            } else {
                0.0
            };
            q[0] += super::CLOSED_TOL;
            q[1] -= super::CLOSED_TOL;
        }
        // 光軸を折る部品の折れる点の先と、表が外に出たマウントの素子の穴より奥は、中まで詰まった形でない
        let folds = self.folds();
        rings.retain(|q| q[1] > q[0] && (!folds || q[2] > 0.0));
        rings
    }
}
