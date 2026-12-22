//! 熱の構成（OpticStudio の Make Thermal、[`lensbench_core::thermal`]）: 表にする `thermal` と、.zmx に書く `write` の
//! `thermal`。どちらも今の構成を構成 1 にし、読み込んだ系は変えない

use super::views::{ConfigRow, ThermalPoint, ThermalView};
use super::{RpcErr, ThermalReq};
use lensbench_core::report::system_data;
use lensbench_core::thermal::{make_thermal, Thermal, ThermalSpec};
use lensbench_core::System;

/// 系 s の今の構成から熱の構成を作る
pub(super) fn make(s: &System, t: ThermalReq) -> Result<Thermal, RpcErr> {
    let spec = ThermalSpec {
        temps: t.temps,
        pressures: t.pressures,
    };
    let base = s.configs().map_or(1, |c| c.active);
    Ok(make_thermal(s, base, &spec)?)
}

/// 像面から近軸の像までの距離 [mm]（像面の局所 z、主波長。像が無限遠なら NaN）
fn focus_offset(s: &System) -> f64 {
    let img = s.image();
    let (y, u) = &s.paraxial().marginal;
    // 鏡が奇数枚なら、展開した向きと像面の局所 z の向きが逆
    let mirrors = (s.surfaces[1..img].iter())
        .filter(|d| d.is_mirror() && !d.ignore)
        .count();
    let sgn = if mirrors % 2 == 1 { -1.0 } else { 1.0 };
    let z = -sgn * y[img] / u[img - 1];
    if z.is_finite() {
        z
    } else {
        f64::NAN
    }
}

/// `thermal` の結果: 構成ごとの近軸量・作動 F 値と、マルチコンフィグの表
pub(super) fn view(s: &System, t: ThermalReq) -> Result<ThermalView, RpcErr> {
    let th = make(s, t)?;
    let n = th.system.configs().map_or(1, |c| c.n);
    let configs = (1..=n)
        .map(|k| {
            let c = th.system.config(k)?;
            let p = c.paraxial();
            Ok(ThermalPoint {
                temperature: c.temperature,
                pressure: c.pressure,
                efl: p.efl,
                wfno: system_data(&c).wfno,
                focus: focus_offset(&c),
            })
        })
        .collect::<Result<Vec<_>, lensbench_core::Error>>()?;
    Ok(ThermalView {
        configs,
        rows: ConfigRow::of(&th.system),
        warnings: th.warnings,
    })
}
