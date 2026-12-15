//! serve の layout の点（面の頂点と、光軸がプリズムに入る点・出る点）

use serde_json::Value;

use super::LayoutData;

/// 点 [z, y]（3D の点 [x, y, z] は [z, y] に）
pub(super) fn pt2(v: &Value) -> Option<[f64; 2]> {
    let a = v.as_array()?;
    if a.len() == 3 {
        Some([a[2].as_f64()?, a[1].as_f64()?])
    } else {
        Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])
    }
}

/// serve の `ports`: (面の番号, 出る点か, 点)
pub(super) fn parse(v: &Value) -> Vec<(usize, bool, [f64; 2])> {
    v["ports"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|q| {
            let j = q["surface"].as_u64()? as usize;
            Some((j, q["out"] == true, pt2(&q["pt"])?))
        })
        .collect()
}

impl LayoutData {
    /// 光軸が面の範囲 sp の要素に入る点（出る点）。プリズムは基準の点、ほかは最初（最後）の面の頂点
    pub(crate) fn port(&self, sp: [usize; 2], out: bool) -> Option<[f64; 2]> {
        self.ports
            .iter()
            .find(|(j, o, _)| *o == out && (sp[0]..=sp[1]).contains(j))
            .map(|x| x.2)
            .or_else(|| {
                self.vertices
                    .get(if out { sp[1] } else { sp[0] })
                    .copied()
                    .flatten()
            })
    }
}
