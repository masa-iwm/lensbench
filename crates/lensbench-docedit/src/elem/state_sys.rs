//! 状態の系の値（プロジェクトの `states[].system`）: 状態はプロジェクトの形のまま持ち、GUI の欄はそのつど基本の値に
//! 当てた見え方（[`SysSnap`]）を作って読み書きする。持つのは基本と違う項目だけ

use crate::sys_parts::SysParts;
use crate::sysset::SysSnap;
use serde_json::{json, Map, Value};

/// 状態ごとに変えられる系の値の項目（[`SysSnap`] が読み書きするもの。書く順もこの順）
pub const SNAP_KEYS: [&str; 11] = [
    "wavelengths",
    "primary",
    "aperture",
    "apodization",
    "fields",
    "object_distance",
    "telecentric",
    "aiming",
    "afocal",
    "afocal_unit",
    "environment",
];

impl SysSnap {
    /// 状態の `system` に持つ形の項目（[`SNAP_KEYS`] の全部。書かない既定の値も書く）。テレセントリックは物体が無限遠
    /// でも持つ（ファイルには書かない、[`Self::file_items`]）
    pub fn items(&self) -> Map<String, Value> {
        let mut m = self.file_items();
        m["telecentric"] = json!(self.telecentric);
        m
    }

    /// ファイルに書く形の項目（物体が無限遠ならテレセントリックは書かない＝なし）
    pub fn file_items(&self) -> Map<String, Value> {
        let mut t = crate::sys_doc::SysDoc::blank();
        t.apply_snap(self);
        let mut v = json!({});
        t.put_settings(&mut v);
        SNAP_KEYS
            .iter()
            .map(|&k| {
                // 書かない項目は既定（一様な瞳・無限遠・テレセントリックなし・エイミングなし・アフォーカルなし・20 °C と 1 気圧）
                let x = v.get(k).cloned().unwrap_or(match k {
                    "telecentric" => json!(false),
                    "apodization" => json!("uniform"),
                    "aiming" => json!("off"),
                    "afocal" => json!(false),
                    "afocal_unit" => json!(lensbench_core::system::AfocalUnit::default()),
                    "environment" => json!({}),
                    _ => Value::Null,
                });
                (k.to_string(), x)
            })
            .collect()
    }
}

/// 基本の値 base に、状態の `system` の系の値の項目を当てた値。読めなければ誤り
pub(crate) fn snap_of(base: &SysSnap, sys: &Map<String, Value>) -> Result<SysSnap, String> {
    let mut t = crate::sys_doc::SysDoc::blank();
    t.apply_snap(base);
    let mut v = json!({});
    t.put_settings(&mut v);
    for k in SNAP_KEYS {
        match sys.get(k) {
            Some(Value::Null) => {
                v.as_object_mut().map(|o| o.remove(k));
            }
            Some(x) => v[k] = x.clone(),
            None => {}
        }
    }
    crate::doc_from::snap_from(base, &v)
}
