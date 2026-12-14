//! レンズデータの表の物体面・像面の行（プロジェクトの `object`・`image` と物体距離）を変える。規則は系の値の
//! 読み書き（[`SysParts`]・[`SysHead`]）の上にあり、組合せと文書の写し（[`crate::sys_doc::SysDoc`]）で同じ

#[cfg(feature = "combination")]
use super::Combo;
use crate::i18n::tr;
use crate::sys_parts::{SysHead, SysParts};
use lensbench_project::edit_spec::EndSurf;
use serde_json::{Map, Value};

#[cfg(feature = "combination")]
impl Combo {
    /// [`end_fields`]
    pub fn end_fields(
        &mut self,
        image: bool,
        j: usize,
        row_t: f64,
        fields: Map<String, Value>,
    ) -> Result<(), String> {
        end_fields(self, image, j, row_t, fields)
    }
}

/// 組んだ系の物体面（j = 0）・像面（image）の値 fields を c に当てる。物体面の厚さ（row_t は今の系の値）は物体距離
/// （今の状態が自分の系の値を持てばその状態の値）。当てられなければ誤りで、c は変えない
pub fn end_fields<T: SysParts + SysHead + Clone>(
    c: &mut T,
    image: bool,
    j: usize,
    row_t: f64,
    mut fields: Map<String, Value>,
) -> Result<(), String> {
    let mut x = c.clone();
    if let Some(t) = fields.remove("t") {
        if image {
            return Err(tr("The image surface has no thickness").into());
        }
        set_object_thickness(&mut x, row_t, &t)?;
    }
    if !fields.is_empty() {
        let end = if image {
            EndSurf::Image
        } else {
            EndSurf::Object
        };
        x.sys_mut().set_end_fields(end, j, &fields)?;
    }
    *c = x;
    Ok(())
}

/// 物体面の厚さ（物体面から最初の面まで、row_t は今の系の値）を t（数か {"$f": "inf"}）にする。最初の要素の前の
/// 空気は残し、物体距離で合わせる
fn set_object_thickness<T: SysParts + SysHead>(
    c: &mut T,
    row_t: f64,
    t: &Value,
) -> Result<(), String> {
    let inf = t.as_f64().is_some_and(f64::is_infinite)
        || t.get("$f").and_then(Value::as_str) == Some("inf");
    let st = c
        .active_state()
        .map(str::to_string)
        .filter(|n| c.state_has_sys(n));
    let mut snap = match &st {
        Some(n) => c.state_snap(n).unwrap_or_else(|| c.snap()),
        None => c.snap(),
    };
    snap.object_distance = if inf {
        None
    } else {
        let x = t
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| tr("The thickness must be a number or Infinity").to_string())?;
        // 物体距離に足される最初の空気（今の系の値から。無限遠なら組合せの値）
        let lead = match snap.object_distance {
            Some(d) if row_t.is_finite() => row_t - d,
            _ if c.lead_stop() => 0.0,
            _ => c.front_air().unwrap_or(0.0),
        };
        Some(x - lead)
    };
    match st {
        Some(n) => c.set_state_snap(&n, &snap),
        None => c.set_base_snap(&snap),
    }
    Ok(())
}
