//! 1 つの問題に一緒に入れられない変数の組の判定

use super::*;

impl Problem {
    /// 変数 a と b が 1 つの問題に一緒に入れられないなら、その理由: 同じ所に値を当てるか、群の移動と、それが動かす間隔
    pub fn clash(&self, a: &Var, b: &Var) -> Option<String> {
        // どちらも今の値に動いた分を足すだけなら、同じ所を分けて動かせる
        let twice = (0..self.configs.len()).any(|c| {
            let own = a.params_in(c);
            (b.params_in(c).iter())
                .any(|(p, part)| own.iter().any(|x| x.0 == *p && !(x.1 && *part)))
        });
        if twice {
            return Some("the same parameter twice in overlapping configurations".into());
        }
        // 群の移動は前後の間隔の厚さを今の値から動かすので、その厚さも変数だと片方の値が消える
        for (c, s) in self.configs.iter().enumerate() {
            for (x, _) in a.params_in(c) {
                for (y, _) in b.params_in(c) {
                    let (Some(u), Some(j)) = (shifted(x).or(shifted(y)), gap(x).or(gap(y))) else {
                        continue;
                    };
                    let unit = &s.units[u];
                    if s.shift_is_rigid(u) {
                        continue;
                    }
                    if unit.spans.iter().any(|r| r[0] == j + 1 || r[1] == j) {
                        return Some(format!(
                            "the shift of {} also moves the thickness of surface {j}; vary either the shift or the thicknesses on both sides",
                            unit.name
                        ));
                    }
                }
            }
        }
        None
    }
}

/// p が玉・群の移動なら、その玉・群の番号
fn shifted(p: Param) -> Option<usize> {
    (p.kind == Kind::Unit(UnitKind::Shift)).then(|| p.index())
}

/// p が面の後の厚さなら、その面の番号
fn gap(p: Param) -> Option<usize> {
    (p.kind == Kind::Thick).then(|| p.index())
}
