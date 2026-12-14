//! 面の仕上げ（散乱・光を通さない面の反射率）の一覧を、要素のブロック・機構部品にあるまま読み書きする口。
//! 仕上げはプロジェクトと同じく面の行・面の上書き・絞り・玉の縁・機構部品の項目に持ち、一覧
//! （[`lensbench_project::finish_json`] の形）は読むたびに集めた見え方

#[cfg(feature = "combination")]
use serde_json::{json, Value};

#[cfg(feature = "combination")]
use super::Combo;
#[cfg(feature = "combination")]
use crate::combo_tree::Loc;

#[cfg(feature = "combination")]
impl Combo {
    /// 要素のブロック（id 付き）と機構部品を、プロジェクトの JSON の形で並べたもの（仕上げの行き来に使う）
    fn finish_doc(&self) -> (Vec<Loc>, Value) {
        let ids: std::collections::BTreeMap<Loc, String> = self.ids_all().into_iter().collect();
        let locs = self.all();
        let blocks: Vec<Value> = locs
            .iter()
            .map(|l| {
                let id = ids.get(l).cloned().unwrap_or_default();
                self.get(l).map_or(Value::Null, |p| p.raw_block(&id))
            })
            .collect();
        let mechanics = serde_json::to_value(&self.sys.mechanics).unwrap_or_default();
        (locs, json!({ "blocks": blocks, "mechanics": mechanics }))
    }

    /// 仕上げの一覧（要素の面・玉の縁・機構部品に書いたものを集めて）
    pub fn finishes(&self) -> Vec<Value> {
        lensbench_project::finish_json::gather(&mut self.finish_doc().1)
    }

    /// 仕上げを list にする（前の仕上げは消し、一覧の項目を要素のブロック・機構部品に書く）。書けなかった項目の注意を返す
    pub fn set_finishes(&mut self, list: Vec<Value>) -> Vec<String> {
        let (locs, mut v) = self.finish_doc();
        lensbench_project::finish_json::gather(&mut v);
        let mut notes = lensbench_project::finish_json::spread(&mut v, list);
        let blocks = v["blocks"].as_array().cloned().unwrap_or_default();
        for (l, b) in locs.iter().zip(blocks) {
            let Some(p) = self.get_mut(l) else { continue };
            match super::raw::read_block(&b) {
                Ok(nb) => p.set_block(nb),
                Err(e) => notes.push(format!("{}: {e}", p.id())),
            }
        }
        match serde_json::from_value(v["mechanics"].take()) {
            Ok(ms) => self.sys.mechanics = ms,
            Err(e) => notes.push(format!("mechanics: {e}")),
        }
        notes
    }
}
