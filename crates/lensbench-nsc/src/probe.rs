//! 決まった分岐で枝が増えすぎる系を、追い始める前に見分ける見積もり（光源の光線の一部だけを追う）

use super::{Branch, Budget, End, StartRay, Tracer, MAX_STEPS};
use lensbench_core::Result;

/// 光源の光線の一部を追った見積もり（[`Tracer::probe`]）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Probe {
    /// 光源の光線 1 本あたりの、追った枝の区間の数（交点を探した回数）
    pub steps_per_ray: f64,
    /// 出来事の数の上限で止めたパワーの、光源のパワーに対する比
    pub truncated: f64,
    /// 光源の光線 1 本を追う区間の数の上限（[`MAX_STEPS_PER_RAY`]）に当たった光線があった（見込みは頭打ち）
    pub capped: bool,
}

impl Tracer<'_> {
    /// 光源の光線のうち ids の番号のものだけを追い、作業の量を見積もる（[`Probe`]。結果は数えない）。
    /// 決まった分岐で枝が増えすぎる系を、追い始める前に見分けるのに使う
    pub fn probe(&self, starts: &[StartRay], ids: &[usize]) -> Result<Probe> {
        let per = lensbench_core::par::map_or_cancel(ids, |&i| {
            let mut bud = Budget::default();
            let steps = self.trace_with(
                &starts[i],
                i as u64,
                &mut |b: Branch, bud: &mut Budget| {
                    if b.end == End::Truncated {
                        bud.truncated += b.power;
                    }
                },
                &mut bud,
            );
            (steps, bud.source, bud.truncated)
        })?;
        let capped = per.iter().any(|x| x.0 >= MAX_STEPS);
        let n = per.len().max(1) as f64;
        let (steps, source, truncated) = per
            .iter()
            .fold((0usize, 0.0, 0.0), |a, x| (a.0 + x.0, a.1 + x.1, a.2 + x.2));
        Ok(Probe {
            steps_per_ray: steps as f64 / n,
            truncated: if source > 0.0 {
                truncated / source
            } else {
                0.0
            },
            capped,
        })
    }
}
