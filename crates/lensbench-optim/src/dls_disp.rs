//! 分散の項（[`TermKind::Dispersion`]）: 1 本の光線の位相の光路長・群路長・群遅延・GDD・TOD
//! （[`lensbench_core::dispersion`]）。光束の間の差は diff の項で

use super::*;
use lensbench_core::dispersion::Disp;

/// 分散の量
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispQ {
    /// 位相の光路長 [mm]（真空の長さ）
    PhasePath,
    /// 群路長 [mm]
    GroupPath,
    /// 群遅延 [fs]
    GroupDelay,
    /// 群遅延分散 [fs²]
    Gdd,
    /// 3 次分散 [fs³]
    Tod,
}

impl DispQ {
    pub const ALL: [DispQ; 5] = [
        DispQ::PhasePath,
        DispQ::GroupPath,
        DispQ::GroupDelay,
        DispQ::Gdd,
        DispQ::Tod,
    ];
    pub fn name(self) -> &'static str {
        match self {
            DispQ::PhasePath => "phase_path",
            DispQ::GroupPath => "group_path",
            DispQ::GroupDelay => "group_delay",
            DispQ::Gdd => "gdd",
            DispQ::Tod => "tod",
        }
    }
    pub fn parse(s: &str) -> Result<DispQ> {
        let t = s.trim().to_ascii_lowercase();
        match DispQ::ALL.iter().find(|q| q.name() == t) {
            Some(q) => Ok(*q),
            None => invalid!(
                "dispersion quantity {s} ({})",
                DispQ::ALL.map(|q| q.name()).join(", ")
            ),
        }
    }
    fn of(self, d: &Disp) -> f64 {
        match self {
            DispQ::PhasePath => d.phase_path,
            DispQ::GroupPath => d.group_path,
            DispQ::GroupDelay => d.group_delay,
            DispQ::Gdd => d.gdd,
            DispQ::Tod => d.tod,
        }
    }
}

/// 視野 field・瞳 (px, py)・波長 w の光線の量 q
pub(super) fn disp_value(
    s: &System,
    field: FieldSel,
    w: usize,
    (px, py): (f64, f64),
    q: DispQ,
) -> Result<f64> {
    let hxy = s.field_sel_norm(field, w)?;
    let segs = s.ray_segments(w, hxy, (px, py))?;
    let v = q.of(&Disp::of_segments(&segs, s.wavelengths[w]));
    if !v.is_finite() {
        invalid!("dispersion {} is not finite", q.name());
    }
    Ok(v)
}

fn parts(k: &TermKind) -> (FieldSel, Option<usize>, f64, f64, DispQ, f64) {
    let TermKind::Dispersion {
        field,
        wave,
        px,
        py,
        q,
        target,
    } = k
    else {
        unreachable!("not a dispersion term");
    };
    (*field, *wave, *px, *py, *q, *target)
}

pub(super) fn check(i: usize, k: &TermKind, s: &System) -> Result<()> {
    let (field, wave, px, py, q, target) = parts(k);
    if !target.is_finite() {
        invalid!("term {i}: target {target} of {}", q.name());
    }
    let w = wave.unwrap_or(s.primary);
    disp_value(s, field, w, (px, py), q)
        .map(|_| ())
        .map_err(|e| Error::Invalid(format!("term {i}: {e}")))
}

pub(super) fn term(s: &System, k: &TermKind) -> Result<TermOut> {
    let (field, wave, px, py, q, target) = parts(k);
    let w = wave.unwrap_or(s.primary);
    Ok((vec![disp_value(s, field, w, (px, py), q)? - target], None))
}
