//! 組合せの欄で書けないブロックをそのまま持つ要素（[`ElemKind::Raw`]）。開いたプロジェクトのブロックを失わない
//! ために使う（文書モデル 1 段目）。中身は [`Pick::extra`]（id を除くブロックの JSON）

use serde_json::{json, Value};

use super::{ElemKind, Pick};
use crate::i18n::trf;

/// ブロックの JSON をそのまま [`Pick::extra`] に持つ種類（文書モデル 3 段目で移した種類。欄はブロックの項目を
/// 直接書き、組合せの欄から書き直さない）
pub fn holds_block(kind: ElemKind) -> bool {
    matches!(
        kind,
        ElemKind::Raw
            | ElemKind::Stop
            | ElemKind::Aperture
            | ElemKind::Mirror
            | ElemKind::Lens
            | ElemKind::Plate
            | ElemKind::Catalog
            | ElemKind::Zmx
            | ElemKind::ZmxRange
            | ElemKind::Surfaces
            | ElemKind::Splitter
    )
}

impl Pick {
    /// ブロックの JSON をそのまま持つ要素
    pub fn raw(block: &Value) -> Pick {
        Pick::held(ElemKind::Raw, block)
    }

    /// 種類 kind の要素で、ブロックの JSON（id を除く）をそのまま持つもの
    pub fn held(kind: ElemKind, block: &Value) -> Pick {
        let mut extra = block.clone();
        if let Some(o) = extra.as_object_mut() {
            o.remove("id");
            // ON/OFF・置き方・玉の反転と前面の絞りは要素の値（on・off_air・decenter・tilt・reversed・stop_front。
            // 状態ごとの値と同じ所。読むのは combo_from の要素の終わり）
            if kind.has_on() {
                o.remove("on");
                o.remove("off");
            }
            if super::place_fields(kind) {
                o.remove("decenter");
                o.remove("tilt");
            }
            if matches!(
                kind,
                ElemKind::Lens | ElemKind::Plate | ElemKind::Catalog | ElemKind::Zmx
            ) {
                o.remove("reversed");
                o.remove("stop");
            }
            // .zmx の取り込みの絞り・群は要素の値（stop_front・zmx().zgroups）
            if kind == ElemKind::ZmxRange {
                o.remove("stop");
                o.remove("groups");
            }
        }
        Pick {
            extra,
            ..Pick::new(kind)
        }
    }

    /// 持っているブロックの数の項目（無ければ 0）
    pub fn num(&self, k: &str) -> f64 {
        self.extra[k].as_f64().unwrap_or(0.0)
    }

    /// 持っているブロックの数の項目を書く
    pub fn set_num(&mut self, k: &str, v: f64) {
        if !self.extra.is_object() {
            self.extra = json!({});
        }
        self.extra[k] = json!(v);
    }

    /// 図に描く半径（ブロックを持つ種類はブロックの semi）
    pub fn drawn_semi(&self) -> f64 {
        match self.kind {
            ElemKind::Aperture => self.ap_semi(),
            ElemKind::Stop => self.num("semi"),
            ElemKind::Mirror => self.mirror_semi(),
            ElemKind::Lens | ElemKind::Plate => {
                self.lens_rows().iter().map(|r| r.semi).fold(0.0, f64::max)
            }
            ElemKind::Splitter => self.bs().semi,
            _ => 12.7,
        }
    }

    /// そのまま持つブロック（id 付き）
    pub fn raw_block(&self, id: &str) -> Value {
        // 書く順は type・id・ほかの項目（ファイルで読みやすいように）
        let mut b = serde_json::Map::new();
        if let Some(t) = self.extra.get("type") {
            b.insert("type".into(), t.clone());
        }
        b.insert("id".into(), json!(id));
        for (k, v) in self.extra.as_object().into_iter().flatten() {
            if k != "type" && k != "id" {
                b.insert(k.clone(), v.clone());
            }
        }
        Value::Object(b)
    }

    /// そのまま持つ合流のブロック（並びの最後に置き、後に空気を置かない）
    pub fn is_join(&self) -> bool {
        self.kind == ElemKind::Raw && self.extra["type"] == "join"
    }

    /// そのまま持つブロックが絞りか（絞りのブロック・前面を絞りにした玉・絞りを残す取り込み）
    pub fn raw_is_stop(&self) -> bool {
        let b = &self.extra;
        match b["type"].as_str() {
            Some("stop") => true,
            Some("lens") => b["stop"] == true,
            Some("zmx") => b["stop"] != false,
            _ => false,
        }
    }

    /// 一覧・図の名前（ブロックの種類）
    pub fn raw_label(&self) -> String {
        if self.is_join() {
            let bs = self.extra["splitter"].as_str().unwrap_or("?");
            let port = self.extra["port"].as_str().unwrap_or("?").to_uppercase();
            return trf("Join {} port {}", &[&bs, &port]);
        }
        trf("Block ({})", &[&self.extra["type"].as_str().unwrap_or("?")])
    }
}
