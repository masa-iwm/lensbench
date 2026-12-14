//! 状態（多重構成の構成に当たる）を足す・写す・名前を変える・消す（状態の表・配置のパネルから）

use super::*;

/// 状態の名前 → 値の表の、状態 from の値を to にも（from が無ければ to を外す）
fn copy_key<V: Clone>(m: &mut BTreeMap<String, V>, from: &str, to: &str) {
    match m.get(from).cloned() {
        Some(v) => {
            m.insert(to.to_string(), v);
        }
        None => {
            m.remove(to);
        }
    }
}

fn rename_key<V>(m: &mut BTreeMap<String, V>, from: &str, to: &str) {
    if let Some(v) = m.remove(from) {
        m.insert(to.to_string(), v);
    }
}

/// 多重構成のピックアップ: 状態 to の行 key の値を、状態 from（空なら基本）の行 row（空なら同じ行）の値 × scale ＋ offset
/// にする（数でない値は写すだけ。OpticStudio の構成のピックアップの構成と行）。key・row は行の持ち主（要素か組合せ）の中での
/// 名前（`face:面:欄[:番号]`・`air` など）で、row は同じ持ち主の行か組合せの行（系の値・絞り）。
/// 保存はプロジェクトの状態のピックアップ（`states[].picks`。書けない行はピックアップを持てない）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McPick {
    pub key: String,
    pub to: String,
    pub from: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub row: String,
    pub scale: f64,
    pub offset: f64,
}

/// 多重構成の表のコメント行（OpticStudio の MCOM）: 基本と状態ごとの文
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct McComment {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub base: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, String>,
}

/// 面の値の行の名前の、cb なら座標ブレークの行の座標ブレークの番号、でなければ面の行の面の番号
fn key_surf_of(k: &str, cb: bool) -> Option<usize> {
    let (i, field) = k.strip_prefix("face:")?.split_once(':')?;
    if field.starts_with(crate::combo_tree::CB_FIELD) != cb {
        return None;
    }
    i.parse().ok()
}

/// 面の値の行の名前の面の番号を i に
fn key_with_surf(k: &str, i: usize) -> String {
    match k.strip_prefix("face:") {
        Some(rest) => format!("face:{i}:{}", rest.split_once(':').map_or("", |(_, t)| t)),
        None => k.to_string(),
    }
}

impl McPick {
    /// 先・元の面の値の行の面の番号を map で付け替える（無くなった面があれば false）
    fn map_face_surf(&mut self, map: &dyn Fn(usize) -> Option<usize>) -> bool {
        self.map_key_surf(map, false)
    }

    /// 面の行（cb なら座標ブレークの行）の番号を map で付け替える。None になれば false（ピックアップを外す）
    fn map_key_surf(&mut self, map: &dyn Fn(usize) -> Option<usize>, cb: bool) -> bool {
        for k in [&mut self.key, &mut self.row] {
            if let Some(i) = key_surf_of(k, cb) {
                match map(i) {
                    Some(j) => *k = key_with_surf(k, j),
                    None => return false,
                }
            }
        }
        true
    }
}

impl Pick {
    /// 面の番号を map で付け替える（ピックアップの面の行）
    pub fn shift_face_picks(&mut self, map: &dyn Fn(usize) -> Option<usize>) {
        self.mc_picks.retain_mut(|m| m.map_face_surf(map));
        self.shift_rank_surf(map, false);
    }

    /// 多重構成の表の行の順位の、面（cb なら座標ブレーク）の行の番号を map で付け替える
    fn shift_rank_surf(&mut self, map: &dyn Fn(usize) -> Option<usize>, cb: bool) {
        remap_rank(&mut self.mc_rank, &|k| {
            key_surf_of(k, cb).map(|i| map(i).map(|j| key_with_surf(k, j)))
        });
    }

    /// 座標ブレークの行のピックアップの座標ブレークの番号を map で付け替える
    pub fn shift_cb_picks(&mut self, map: &dyn Fn(usize) -> Option<usize>) {
        self.mc_picks.retain_mut(|m| m.map_key_surf(map, true));
        self.shift_rank_surf(map, true);
    }
}

/// 状態の名前 → 値の表（値の型によらずに写す・外す・名前を変える）
pub trait StateMap {
    fn copy(&mut self, from: &str, to: &str);
    fn remove(&mut self, n: &str);
    fn rename(&mut self, from: &str, to: &str);
}

impl<V: Clone> StateMap for BTreeMap<String, V> {
    fn copy(&mut self, from: &str, to: &str) {
        copy_key(self, from, to)
    }
    fn remove(&mut self, n: &str) {
        BTreeMap::remove(self, n);
    }
    fn rename(&mut self, from: &str, to: &str) {
        rename_key(self, from, to)
    }
}

/// 行の順位の鍵（行の名前）を f で付け替える（f が None なら変えない、Some(None) なら外す）
pub fn remap_rank(m: &mut BTreeMap<String, u32>, f: &dyn Fn(&str) -> Option<Option<String>>) {
    *m = std::mem::take(m)
        .into_iter()
        .filter_map(|(k, r)| match f(&k) {
            None => Some((k, r)),
            Some(n) => n.map(|n| (n, r)),
        })
        .collect();
}

/// 番号で指す行（群の移動 `shift:g`・`zshift:g`）の番号を map で付け替える（ピックアップの行と元の行の両方）。
/// 消えた番号（map が None）を指すピックアップは外す
pub fn remap_index_picks(v: &mut Vec<McPick>, head: &str, map: &dyn Fn(usize) -> Option<usize>) {
    let re = |k: &str| -> Option<Option<String>> {
        let i = index_of(k, head)?;
        Some(map(i).map(|j| format!("{head}:{j}")))
    };
    v.retain_mut(|m| {
        for s in [&mut m.key, &mut m.row] {
            match re(s) {
                None => {}
                Some(None) => return false,
                Some(Some(n)) => *s = n,
            }
        }
        true
    });
}

/// 番号で指す行の名前 `head:i` の i
fn index_of(k: &str, head: &str) -> Option<usize> {
    k.strip_prefix(head)?.strip_prefix(':')?.parse().ok()
}

/// 番号で指す行（`head:i`）の順位の鍵を map で付け替える（消えた番号は外す）
pub fn remap_index_rank(
    m: &mut BTreeMap<String, u32>,
    head: &str,
    map: &dyn Fn(usize) -> Option<usize>,
) {
    remap_rank(m, &|k| {
        index_of(k, head).map(|i| map(i).map(|j| format!("{head}:{j}")))
    });
}
