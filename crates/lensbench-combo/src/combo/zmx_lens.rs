//! .zmx の玉（[`ElemKind::Zmx`]、玉のブロックの `source` の `zmx`・`lens`・`config`）と .zmx の取り込み
//! （[`ElemKind::ZmxRange`]、zmx のブロックの `path`・`from`・`to`・`config`）の要素: ブロックをそのまま持つ
//! （文書モデル 3 段目）。ファイル・何番目の玉か・面の範囲・構成の番号はブロックから読み書きする

use serde_json::{json, Value};

use super::{ElemKind, Pick};

impl Pick {
    /// .zmx（file）の lens 番目の玉
    pub fn new_zmx_lens(file: &str, lens: usize) -> Pick {
        let mut p = Pick::new(ElemKind::Zmx);
        p.set_source_file(file.to_string());
        p.set_zmx_lens_no(lens);
        p
    }

    /// .zmx（file）の取り込み（既定の範囲: 面 1〜像面の手前）
    pub fn new_zmx_range(file: &str) -> Pick {
        let mut p = Pick::new(ElemKind::ZmxRange);
        p.set_source_file(file.to_string());
        p
    }

    /// 要素が読むファイル（.zmx の玉・取り込みの .zmx、ユーザーカタログの項目のファイル。ほかは空）
    pub fn source_file(&self) -> &str {
        let v = match self.kind {
            ElemKind::Zmx => &self.extra["source"]["zmx"],
            ElemKind::ZmxRange => &self.extra["path"],
            ElemKind::Catalog if self.is_user_item() => &self.extra["catalog"],
            _ => &Value::Null,
        };
        v.as_str().unwrap_or("")
    }

    /// 要素が読むファイルを書く（ファイルを読まない種類では何もしない）
    pub fn set_source_file(&mut self, file: String) {
        match self.kind {
            ElemKind::Zmx => self.extra["source"]["zmx"] = json!(file),
            ElemKind::ZmxRange => self.extra["path"] = json!(file),
            ElemKind::Catalog if self.is_user_item() => self.extra["catalog"] = json!(file),
            _ => {}
        }
    }

    /// .zmx の玉: 何番目の玉か（1 始まり）
    pub fn zmx_lens_no(&self) -> usize {
        num(&self.extra["source"]["lens"], 1)
    }

    /// .zmx の玉の何番目の玉かを書く
    pub fn set_zmx_lens_no(&mut self, k: usize) {
        self.extra["source"]["lens"] = json!(k.max(1));
    }

    /// .zmx の玉・取り込みの基本のマルチコンフィグの番号（1 始まり。ほかの種類は 1）
    pub fn zmx_config(&self) -> usize {
        match self.zmx_obj() {
            Some(o) => num(o.get("config").unwrap_or(&Value::Null), 1),
            None => 1,
        }
    }

    /// .zmx の玉・取り込みの基本の構成の番号を書く（1 は書かない）
    pub fn set_zmx_config(&mut self, k: usize) {
        if let Some(o) = self.zmx_obj_mut() {
            if k > 1 {
                o.insert("config".into(), json!(k));
            } else {
                o.remove("config");
            }
        }
    }

    /// .zmx の取り込みの面 from〜to（0 は既定: 面 1〜像面の手前。ほかの種類は [0, 0]）
    pub fn range(&self) -> [usize; 2] {
        if self.kind != ElemKind::ZmxRange {
            return [0, 0];
        }
        [num(&self.extra["from"], 0), num(&self.extra["to"], 0)]
    }

    /// .zmx の取り込みの面の範囲を書く（0 は書かない）
    pub fn set_range(&mut self, r: [usize; 2]) {
        if self.kind != ElemKind::ZmxRange {
            return;
        }
        if let Some(o) = self.extra.as_object_mut() {
            for (k, x) in ["from", "to"].into_iter().zip(r) {
                if x > 0 {
                    o.insert(k.into(), json!(x));
                } else {
                    o.remove(k);
                }
            }
        }
    }

    /// 構成の番号を書くブロックの所（.zmx の玉は source、取り込みはブロック）
    fn zmx_obj(&self) -> Option<&serde_json::Map<String, Value>> {
        match self.kind {
            ElemKind::Zmx => self.extra["source"].as_object(),
            ElemKind::ZmxRange => self.extra.as_object(),
            _ => None,
        }
    }

    fn zmx_obj_mut(&mut self) -> Option<&mut serde_json::Map<String, Value>> {
        match self.kind {
            ElemKind::Zmx => self.extra.get_mut("source")?.as_object_mut(),
            ElemKind::ZmxRange => self.extra.as_object_mut(),
            _ => None,
        }
    }
}

fn num(v: &Value, or: usize) -> usize {
    v.as_u64().map_or(or, |k| k as usize).max(or)
}
