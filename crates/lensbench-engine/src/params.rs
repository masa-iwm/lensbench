//! 解析・プラグインの設定の項目の一覧（名前・型・既定・説明。GUI の設定欄、serve の `analysis_args`）。
//!
//! 形はプラグインの設定の項目（[`lensbench_core::plugin::ParamSpec`]）の JSON と同じ:
//! `{"name", "type", "default", "unit", "doc", "choices"?, "len"?, "min"?, "required"?}`。`type` は `num`（実数）・`count`
//! （0 以上の整数）・`int`・`flag`（旗）・`str`・`choice`・`nums`（数の並び）・`path`・`paths`・`json`・`surface`（面の番号か名前）。

use lensbench_core::plugin::{ParamSpec, ParamType, Value as PVal};
use serde_json::{json, Value};

/// analyze の解析 `cmd`（解析の登録簿の解析と膜の境界 coatings）の設定の項目。`cmd` が無ければ None
pub fn analysis_args(cmd: &str) -> Option<Vec<Value>> {
    if cmd == "coatings" {
        // 膜の境界は登録簿の外（serve の analyze が読み込んだ系で直に求める）。受けるのは table と table_rows だけ
        return Some(vec![
            json!({
                "name": "table",
                "type": "path",
                "default": null,
                "unit": "",
                "doc": "Measured coating tables (LBCT format, more than one allowed)",
                "repeat": true,
            }),
            json!({
                "name": "table_rows",
                "type": "flag",
                "default": false,
                "unit": "",
                "doc": "Also return the rows of the table coatings the system can use (tables)",
            }),
        ]);
    }
    let a = crate::analyses().get(cmd).cloned()?;
    Some(a.params().iter().map(|p| p.to_json()).collect())
}

/// 登録したプラグイン `name` の設定の項目（[`param_json`] の並び）。プラグインが無ければ None
pub fn plugin_params(name: &str) -> Option<Vec<Value>> {
    let reg = crate::builtin_plugins();
    let p = reg.get(name).ok()?;
    Some(p.params().iter().map(param_json).collect())
}

/// プラグインの設定の項目を JSON に（[`analysis_args`] と同じ形）
pub fn param_json(p: &ParamSpec) -> Value {
    let val = |v: &PVal| match v {
        PVal::Num(x) => json!(x),
        PVal::Bool(b) => json!(b),
        PVal::Str(s) => json!(s),
        PVal::Nums(v) => json!(v),
    };
    let mut v = json!({
        "name": p.name,
        "type": p.ty.as_str(),
        "default": p.default.as_ref().map(val).unwrap_or(Value::Null),
        "unit": p.unit,
        "doc": p.doc,
    });
    match &p.ty {
        ParamType::Choice(c) => v["choices"] = json!(c),
        ParamType::Nums { len: Some(n) } => v["len"] = json!(n),
        _ => {}
    }
    v
}
