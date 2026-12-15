//! .zmx の取り込みの中の群（[`ZGroup`]）: 取り込みのブロックの `groups` に持つ（GUI で作りかけの群＝面の範囲の
//! 無いものも持ち、書き出すときに落とす）

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::Block;
use lensbench_project::{Role, ZmxGroup};

/// .zmx の取り込みの中の群（プロジェクトの zmx の groups）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ZGroup {
    pub from: usize,
    pub to: usize,
    pub name: String,
    pub role: String,
    /// 状態が指す id（開いたプロジェクトの id。空なら名前）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
}

impl ZGroup {
    /// 状態が指す id
    pub fn key(&self) -> &str {
        if self.id.is_empty() {
            self.name.trim()
        } else {
            &self.id
        }
    }
}

impl ZGroup {
    fn of(g: &ZmxGroup) -> ZGroup {
        ZGroup {
            from: g.from,
            to: g.to,
            name: g.name.clone(),
            role: g
                .role
                .and_then(|r| serde_json::to_value(r).ok())
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_default(),
            id: g.id.clone(),
        }
    }

    /// ブロックの群に（基本の移動・置き方は old から引き継ぐ。面の上書きは面の範囲が同じか後ろへ広げただけのとき）
    fn to_block(&self, old: Option<&ZmxGroup>) -> ZmxGroup {
        let role: Option<Role> = (!self.role.is_empty())
            .then(|| serde_json::from_value(json!(self.role)).ok())
            .flatten();
        ZmxGroup {
            id: self.id.clone(),
            name: self.name.clone(),
            role,
            from: self.from,
            to: self.to,
            shift: old.map_or(0.0, |g| g.shift),
            place: old.map(|g| g.place.clone()).unwrap_or_default(),
            // 面の上書きは群の最初の面から数えるので、最初の面が同じで範囲が狭まらないときだけ残す（動かすと指す面が
            // ずれる）
            faces: old
                .filter(|g| g.from == self.from && self.to >= g.to)
                .map(|g| g.faces.clone())
                .unwrap_or_default(),
        }
    }

    /// 書き出せる群か（面の範囲がある）
    pub fn valid(&self) -> bool {
        self.from > 0 && self.to >= self.from
    }
}

/// .zmx の取り込みの群（要素のブロック [`lensbench_project::Block`] に）
pub trait ZGroupEdit {
    /// .zmx の取り込みの玉モードの群（取り込みのブロックの `groups`。ほかの種類は空）
    fn zgroups(&self) -> Vec<ZGroup>;
    /// 玉モードの群 g の基本の移動 [mm]（群が無ければ None）
    fn zgroup_shift(&self, g: usize) -> Option<f64>;
    /// 玉モードの群を gs に（同じ id の群、無ければ同じ番号の群の基本の移動・置き方・面の上書きは残す。
    /// 取り込みでなければ何もしない）
    fn set_zgroups(&mut self, gs: &[ZGroup]);
    /// 玉モードの群を f で変える（変わったときだけ書く）
    fn with_zgroups<R>(&mut self, f: impl FnOnce(&mut Vec<ZGroup>) -> R) -> R;
    /// 書き出すブロックの群（面の範囲の無い作りかけの群を落とし、id の無い群は名前を id に）
    fn zgroups_out(&self) -> Vec<ZmxGroup>;
}

impl ZGroupEdit for Block {
    fn zgroups(&self) -> Vec<ZGroup> {
        match self {
            Block::Import { groups, .. } => groups.iter().map(ZGroup::of).collect(),
            _ => Vec::new(),
        }
    }

    fn zgroup_shift(&self, g: usize) -> Option<f64> {
        match self {
            Block::Import { groups, .. } => groups.get(g).map(|x| x.shift),
            _ => None,
        }
    }

    fn set_zgroups(&mut self, gs: &[ZGroup]) {
        if let Block::Import { groups, .. } = self {
            let old = std::mem::take(groups);
            let n = gs.len() == old.len();
            *groups = gs
                .iter()
                .enumerate()
                .map(|(i, g)| {
                    let same = old
                        .iter()
                        .find(|o| !g.key().is_empty() && ZGroup::of(o).key() == g.key())
                        .or_else(|| old.get(i).filter(|_| n));
                    g.to_block(same)
                })
                .collect();
        }
    }

    fn with_zgroups<R>(&mut self, f: impl FnOnce(&mut Vec<ZGroup>) -> R) -> R {
        let before = self.zgroups();
        let mut v = before.clone();
        let r = f(&mut v);
        if v != before {
            self.set_zgroups(&v);
        }
        r
    }

    fn zgroups_out(&self) -> Vec<ZmxGroup> {
        let Block::Import { groups, .. } = self else {
            return Vec::new();
        };
        groups
            .iter()
            .filter(|g| ZGroup::of(g).valid())
            .map(|g| {
                let z = ZGroup::of(g);
                ZmxGroup {
                    id: z.key().to_string(),
                    name: g.name.trim().to_string(),
                    ..g.clone()
                }
            })
            .collect()
    }
}
