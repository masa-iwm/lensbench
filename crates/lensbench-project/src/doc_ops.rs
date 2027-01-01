//! 文書の操作（serve の `doc_edit` の ops）: プロジェクトのブロックを id で指して変える・足す・消す、系の値を変える。
//! どれかが失敗すればプロジェクトは変えない。当てた後のプロジェクトは型で読み直して確かめる（スキーマ
//! `docs/schema/doc-ops.schema.json`）

mod diff;
mod follow;
mod model_nums;
pub use follow::{find_block, follow_base_edits};
mod states;

pub use diff::{changed_fields, changes, diff, diff_applied};

use crate::row_refs::{self, RowMove};
use crate::{Block, Project};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// 取り込んだ .zmx を 2 つに分ける場所（ファイルの面の番号。[`DocOp::SplitBlock`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileCut {
    /// 前の取り込みの最後の面の、ファイルの面の番号
    pub surface: usize,
    /// 後ろの取り込みに入る面の数（座標ブレークを除く）
    pub faces_after: usize,
    /// 前と後ろの取り込みに入る座標ブレークの数
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub coordinate_breaks: [usize; 2],
}

/// 系やファイルを読まないと当てられない操作に、読んだ値を入れる（群の反転の `sizes`、取り込みの分割の `file`）。もう
/// 入っているもの・ほかの操作はそのまま。[`needs_measure`] が false なら env は使わない
pub fn measured(p: &Project, env: &crate::Env, op: DocOp) -> lensbench_core::Result<DocOp> {
    match &op {
        o if !needs_measure(o) => Ok(op),
        DocOp::ReverseGroup { group, .. } => crate::reverse_group_op(p, env, group),
        DocOp::SplitBlock {
            block, after, to, ..
        } => crate::merge_blocks::split_block_op(p, env, block, *after, to),
        _ => Ok(op),
    }
}

/// [`measured`] で値を入れる操作か
pub fn needs_measure(op: &DocOp) -> bool {
    match op {
        DocOp::ReverseGroup { sizes, .. } => sizes.is_empty(),
        DocOp::SplitBlock { file, .. } => file.is_none(),
        _ => false,
    }
}

/// 文書の操作 1 つ
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum DocOp {
    /// ブロック `block`（id）の項目を変える（ブロックの JSON の項目名と値。null はその項目を消して既定に戻す）。
    /// `type` と `id` は変えられない（別の種類にするときは remove_block と insert_block）。`surface_edits` を変えると、
    /// 状態の `surface_edits` のうち基本と同じ値の項目は新しい値に合わせる（状態で変えた項目は残す）
    SetBlock {
        /// 変えるブロックの id
        block: String,
        /// 変える項目（ブロックの JSON の項目名と値、null は既定に戻す）
        fields: Map<String, Value>,
    },
    /// ブロックを足す。`after`・`before` は同じ並びのブロックの id（どちらも無ければ最上位の並びの最後。最後が
    /// 検出器ならその前。`into` があればその群の並びの最後）。id は文書の中で別々に
    InsertBlock {
        /// 足すブロック
        block: Box<Block>,
        /// このブロック（id）のすぐ後に置く
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<String>,
        /// このブロック（id）のすぐ前に置く
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<String>,
        /// この群（id）の並びの最後に置く
        #[serde(default, skip_serializing_if = "Option::is_none")]
        into: Option<String>,
    },
    /// ブロック `after`（id）のすぐ後の空気（id の無い間隔）の項目を変える（`t`・`medium` など。null は項目を消す）。
    /// 空気が無ければ足す。`after` が無ければ前の絞り（先頭の id の無い絞り）の後の空気
    SetAir {
        /// この id のブロックのすぐ後の空気（省くと前の絞りの後の空気）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<String>,
        /// 変える項目（`t`・`medium` など、null は項目を消す）
        fields: Map<String, Value>,
    },
    /// 前の絞り（最上位の先頭の id の無い絞り）を置く・外す。`stop`（id の無い絞り）があれば置き（あれば置き換える）、
    /// 無ければ外す。置くとき、先頭が id の無い空気ならそれを絞りの後の空気にし、無ければ厚み 0 の空気を足す。
    /// 外すとき、絞りの後の空気は先頭の空気として残る（物体から最初の要素までの長さは変わらない）
    SetLead {
        /// 置く絞り（省くと外す）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stop: Option<Box<Block>>,
    },
    /// ブロック `block`（id）を消す（群・BS は中のブロックごと）。消えたブロックを指す参照（状態の値・ピックアップ・
    /// 光束の折り返し・`surface_ops`・機構部品の `holds`・`glrs`）も消す。消えたブロックに置いた機構部品（`on`・`seat`・`gap`）と、
    /// その後ろにつないだ部品（`after`）も一緒に消す。視野の条件の面・合流（`join`）が指していれば誤り。
    /// `air` ならすぐ後に続く空気（id のあるものも）も消す（要素を後の空気ごと外すとき）
    RemoveBlock {
        /// 消すブロックの id
        block: String,
        /// すぐ後に続く空気も消す
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        air: bool,
    },
    /// ブロック `block`（id）を `with` に置き換える（同じ場所・同じ id。種類が変わってもよい）。ほかの所からの参照は
    /// そのまま（無くなった面を指していれば誤り）
    ReplaceBlock {
        /// 置き換えるブロックの id
        block: String,
        /// 新しいブロック（id は `block` にする）
        with: Box<Block>,
    },
    /// ブロック `block`（id）を動かす。`after`・`before`・`into` は insert_block と同じ（群への出し入れもこれで）
    MoveBlock {
        /// 動かすブロックの id
        block: String,
        /// このブロック（id）のすぐ後へ
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<String>,
        /// このブロック（id）のすぐ前へ
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<String>,
        /// この群（id）の並びの最後へ
        #[serde(default, skip_serializing_if = "Option::is_none")]
        into: Option<String>,
        /// すぐ後に続く空気もいっしょに動かす
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        air: bool,
    },
    /// ブロック `block` の id を `to` にする。id を指す参照（状態の値の鍵・面の参照など）も一緒に直す
    RenameBlock {
        /// 今の id
        block: String,
        /// 新しい id
        to: String,
    },
    /// 同じ並びのブロック `first` から `last` まで（間の空気も）を、id `group` の群にまとめる（その場所に置く）
    Group {
        /// まとめる最初のブロックの id
        first: String,
        /// まとめる最後のブロックの id
        last: String,
        /// 作る群の id
        group: String,
    },
    /// 群 `group` を解く: 中のブロックをその場所に戻し、群を指す参照（状態の値など）を消す。群の面を番号で指す所
    /// （機構部品・変数・解析の面・ピックアップなど）は、中のブロックの同じ面を指すようにする（中のブロックの面の数が文書から
    /// 分からなければ消す）
    Ungroup {
        /// 解く群の id
        group: String,
    },
    /// 同じ並びのブロック `first` から `last` まで（間の空気も）を 1 つの面の並び（`surfaces`、id は `first`）にまとめる。
    /// 系の面は変わらず、面・間隔を指す所（変数・公差・解析の設定・状態の値など）は同じ面に付いて行く。まとめられるのは面を
    /// 直接書いたレンズ（平板も）・面の並び・絞りのブロックと空気。偏心・チルト・OFF のもの、カタログの品、ミラー・BS・群などと、
    /// 要素をまるごと指す設定（要素の偏心の公差、機構部品の `holds` など）があれば誤り
    MergeBlocks {
        /// まとめる最初のブロックの id
        first: String,
        /// まとめる最後のブロックの id
        last: String,
    },
    /// 面の並び（`surfaces`）`block` を、面 `after`（座標ブレークを除いて 0 から）の後の空気で 2 つの面の並びに分ける。後ろの
    /// 分の id は `to`。間は id のある空気のブロックになり、その厚さを指す所は空気に、面を指す所は同じ面に付いて行く。
    /// `after` の後がガラスのとき、偏心・チルトのある並びは誤り。取り込んだ .zmx（`import` の `source.file`）なら、ファイルの面の
    /// 範囲（`from`・`to`）を分けた 2 つの取り込みにする。間の空気は .zmx の面の厚さなので、前の取り込みの最後の面に付いた
    /// まま。分けた所をまたぐピックアップ・ソルブ・座標の戻りは値になり、システムの注意に出る。玉の群 `groups`・偏心・
    /// チルトのある取り込みと、プロジェクト・システムの .json の取り込みは誤り
    SplitBlock {
        /// 分ける面の並び・取り込みのブロックの id
        block: String,
        /// この面の後で分ける
        after: usize,
        /// 後ろの分の id
        to: String,
        /// 取り込んだ .zmx を分けるときの、ファイルの中の場所（ファイルを読むと分かる）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file: Option<FileCut>,
    },
    /// 群 `group` を同じ場所で前後に裏返す（y 軸のまわりに 180°）: 中のブロックの順を逆にして、レンズ・品の `reversed`、
    /// 偏心・傾き、面の上書きを裏返した値に書き直し、中の面・値を指す所（状態・ピックアップ・範囲・設計の変数・`turn` など）も
    /// 直す。群の前後の端の空気と、群そのものの置き方は変えない。ミラー・BS・プリズムを含む群や、裏返した値に
    /// 書けないものがあれば誤り
    ReverseGroup {
        /// 裏返す群の id
        group: String,
        /// 中のブロックと群の大きさ（id ごと。系を組むと分かる）。面の番号で値を持つブロックと、傾いたブロックに要る
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        sizes: crate::Sizes,
    },
    /// ブロック `block` の面 `at`（座標ブレークを除く番号）の前に面を 1 つ足した（`remove` なら面 `at` を消した）
    /// ように、その面を指す所（ほかのブロックの面の参照・状態の上書き・ピックアップなど）の番号を付け替える。消した面を
    /// 指すものは外す。`coordbrk` なら座標ブレーク（座標ブレークだけを数えた番号）を指す所を付け替える。ブロックの
    /// 中身は変えない（面の行と自分の上書き・操作は `set_block` で書く。この操作を先に当てる）。レンズの向きを基本と
    /// 変える状態の中の番号は、同じ面を指すように反対の端から数える
    RenumberSurfaces {
        /// 面を足す・消すブロックの id
        block: String,
        /// 足す面の位置（この番号の面の前に足す）か、消す面の番号
        at: usize,
        /// 面を消す（省くと足す）
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        remove: bool,
        /// 座標ブレークの番号（座標ブレークを指す参照を付け替える。省くと座標ブレークでない面）
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        coordbrk: bool,
    },
    /// 取り込み `block` の群（`groups`）の番号を `map` のように付け替えた（前の i 番の群は `map[i]` 番、null は消した群）
    /// ように、群を番号で指す所（状態のピックアップの `groups/i/…`、設計の変数の名前、GUI のマルチコンフィグの表の行の並び）
    /// を付け替える。消した群を指すものは外す。ブロックの中身は変えない（群は `set_block` で書く）
    RenumberGroups {
        /// 群を変えた取り込みのブロックの id
        block: String,
        /// 前の群の番号ごとの後の番号（null は消した群）
        map: Vec<Option<usize>>,
    },
    /// 状態 `state` を足す。`from` があればその状態の値を写す。`after` の状態のすぐ後（無ければ最後）に置く
    AddState {
        /// 足す状態の名前
        state: String,
        /// 値を写す状態の名前（省くと空の状態）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        /// この状態のすぐ後に置く（省くと最後）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<String>,
    },
    /// 状態 `state` を `after` の状態のすぐ後へ動かす（省くと最初へ）。状態は名前で指すので値はそのまま
    MoveState {
        /// 動かす状態の名前
        state: String,
        /// この状態のすぐ後へ（省くと最初）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<String>,
    },
    /// 状態の名前を変える（光束の `state`・ピックアップの `from` も）
    RenameState {
        /// 今の名前
        state: String,
        /// 新しい名前
        to: String,
    },
    /// 状態を消す（ほかの状態のピックアップでこの状態から写すものも消す）。光束が当てていれば誤り
    RemoveState {
        /// 消す状態の名前
        state: String,
    },
    /// 状態 `state` の値を変える。`block` があればそのブロックの項目（状態の `set`）、無ければ系の値（状態の
    /// `system`）。null はその項目を状態から外す（基本の値に戻る）
    SetState {
        /// 状態の名前
        state: String,
        /// 値を変えるブロックの id（省くと系の値）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        block: Option<String>,
        /// 変える項目と値（null は状態から外す）
        fields: Map<String, Value>,
        /// 状態の視野・波長（`fields`・`wavelengths`）の行の動き（`set_project` の `rows` と同じ。`state` はこの状態）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rows: Option<Vec<RowMove>>,
    },
    /// 状態 `state` のピックアップ（状態の `picks`）を `picks` に置き換える（空は外す）
    SetPicks {
        /// 状態の名前
        state: String,
        /// 新しいピックアップの並び
        picks: Vec<crate::state_picks::StatePick>,
    },
    /// 系の値を変える（プロジェクトの JSON の最上位の項目名と値。null は項目を消して既定に戻す）。`blocks` は変えられない。
    /// 視野・波長・状態の並びを変えると、行を番号・名前で指す所（設計の設定の項の `field`・`wave`・`config`、解析の引数、
    /// ピックアップ、`primary` など）も付いて行く。無くなった行を指す項は外し、解析の引数には印 `?` を付ける
    SetProject {
        /// 変える項目（プロジェクトの JSON の最上位の項目名と値、null は既定に戻す）
        fields: Map<String, Value>,
        /// 視野・波長の行の動き。省くと前後の行の値から決める（同じ値の行、無ければ同じ所の行。1 行も同じでなければ新しい
        /// 並びとみて番号のまま）。空なら、どの行も動いていない
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rows: Option<Vec<RowMove>>,
    },
    /// ブロックの並びをまるごと置き換える（id の無いブロックの形が変わるときなど、ほかの操作で書けない変更）。
    /// 消えたブロックを指す参照は直さない（残っていれば誤り）
    ReplaceBlocks {
        /// 新しいブロックの並び
        blocks: Vec<Block>,
    },
}

/// 並び v（JSON）の中で id のブロックの道（群・BS の口の先も）: 途中の (番号, 鍵) と最後の番号
fn locate(v: &[Value], id: &str) -> Option<(Vec<(usize, &'static str)>, usize)> {
    if let Some(i) = v.iter().position(|b| b["id"] == id) {
        return Some((Vec::new(), i));
    }
    for (i, b) in v.iter().enumerate() {
        for k in crate::BLOCK_LISTS {
            if let Some(Value::Array(sub)) = b.pointer(k) {
                if let Some((mut path, j)) = locate(sub, id) {
                    path.insert(0, (i, k));
                    return Some((path, j));
                }
            }
        }
    }
    None
}

/// id の無い（空の）ブロック
fn no_id(b: &Value) -> bool {
    b["id"].as_str().unwrap_or_default().is_empty()
}

/// id のブロックのある並びと番号
fn find<'v>(v: &'v mut Vec<Value>, id: &str) -> Option<(&'v mut Vec<Value>, usize)> {
    if id.is_empty() {
        return None;
    }
    let (path, i) = locate(v, id)?;
    let mut list = v;
    for (j, k) in path {
        list = list[j].pointer_mut(k)?.as_array_mut()?;
    }
    Some((list, i))
}

/// 文書 v の、id のブロックの入っている並びと、その中の位置
pub(crate) fn find_list<'v>(v: &'v mut Value, id: &str) -> Option<(&'v mut Vec<Value>, usize)> {
    find(v["blocks"].as_array_mut()?, id)
}

/// 文書の中の id の数（id の無いブロックは数えない）
fn count_id(v: &[Value], id: &str) -> usize {
    v.iter()
        .map(|b| {
            let mut n = usize::from(!id.is_empty() && b["id"] == id);
            for k in crate::BLOCK_LISTS {
                if let Some(Value::Array(sub)) = b.pointer(k) {
                    n += count_id(sub, id);
                }
            }
            n
        })
        .sum()
}

fn merge(o: &mut Map<String, Value>, fields: &Map<String, Value>) {
    for (k, x) in fields {
        if x.is_null() {
            o.remove(k);
        } else {
            o.insert(k.clone(), x.clone());
        }
    }
}

fn single_finite_f64(fields: &Map<String, Value>, key: &str) -> Option<(f64, Value)> {
    if fields.len() != 1 {
        return None;
    }
    let v = fields.get(key)?;
    let n = v.as_f64().filter(|x| x.is_finite())?;
    Some((n, v.clone()))
}

fn block_id_typed(b: &crate::Block) -> &str {
    match b {
        crate::Block::Lens { id, .. }
        | crate::Block::Air { id, .. }
        | crate::Block::Stop { id, .. }
        | crate::Block::Mirror { id, .. }
        | crate::Block::Surfaces { id, .. }
        | crate::Block::Import { id, .. }
        | crate::Block::Detector(crate::DetectorBlock { id, .. })
        | crate::Block::Splitter { id, .. }
        | crate::Block::Prism { id, .. }
        | crate::Block::Join { id, .. }
        | crate::Block::Pass { id, .. }
        | crate::Block::Group { id, .. } => id,
    }
}

fn locate_typed(blocks: &[crate::Block], id: &str) -> Option<(Vec<(usize, u8)>, usize)> {
    if let Some(i) = blocks.iter().position(|b| block_id_typed(b) == id) {
        return Some((Vec::new(), i));
    }
    for (i, b) in blocks.iter().enumerate() {
        let lists: [(u8, &[crate::Block]); 4] = match b {
            crate::Block::Group { blocks: sub, .. } => [(0, sub), (1, &[]), (2, &[]), (3, &[])],
            crate::Block::Splitter { spec, .. } => [
                (0, &[]),
                (1, &spec.ports.b),
                (2, &spec.ports.c),
                (3, &spec.ports.d),
            ],
            _ => continue,
        };
        for (k, sub) in lists {
            if sub.is_empty() {
                continue;
            }
            if let Some((mut path, j)) = locate_typed(sub, id) {
                path.insert(0, (i, k));
                return Some((path, j));
            }
        }
    }
    None
}

fn list_at_mut<'a>(
    mut list: &'a mut [crate::Block],
    path: &[(usize, u8)],
) -> Option<&'a mut [crate::Block]> {
    for &(i, k) in path {
        list = match (&mut list[i], k) {
            (crate::Block::Group { blocks, .. }, 0) => blocks,
            (crate::Block::Splitter { spec, .. }, 1) => &mut spec.ports.b,
            (crate::Block::Splitter { spec, .. }, 2) => &mut spec.ports.c,
            (crate::Block::Splitter { spec, .. }, 3) => &mut spec.ports.d,
            _ => return None,
        };
    }
    Some(list)
}

fn find_block_typed<'a>(blocks: &'a [crate::Block], id: &str) -> Option<&'a crate::Block> {
    if id.is_empty() {
        return None;
    }
    let (path, i) = locate_typed(blocks, id)?;
    let mut list = blocks;
    for (j, k) in path {
        list = match (&list[j], k) {
            (crate::Block::Group { blocks, .. }, 0) => blocks,
            (crate::Block::Splitter { spec, .. }, 1) => &spec.ports.b,
            (crate::Block::Splitter { spec, .. }, 2) => &spec.ports.c,
            (crate::Block::Splitter { spec, .. }, 3) => &spec.ports.d,
            _ => return None,
        };
    }
    list.get(i)
}

fn find_block_typed_mut<'a>(
    blocks: &'a mut [crate::Block],
    id: &str,
) -> Option<&'a mut crate::Block> {
    if id.is_empty() {
        return None;
    }
    let (path, i) = locate_typed(blocks, id)?;
    list_at_mut(blocks, &path)?.get_mut(i)
}

fn find_unnamed_air_after_mut<'a>(
    blocks: &'a mut [crate::Block],
    after: Option<&str>,
) -> Option<&'a mut crate::Block> {
    let (list, idx) = match after {
        Some(a) => {
            if a.is_empty() {
                return None;
            }
            let (path, i) = locate_typed(blocks, a)?;
            (list_at_mut(blocks, &path)?, i + 1)
        }
        None => {
            let lead =
                matches!(blocks.first(), Some(crate::Block::Stop { id, .. }) if id.is_empty());
            if !lead {
                return None;
            }
            (blocks, 1)
        }
    };
    if matches!(list.get(idx), Some(crate::Block::Air { id, .. }) if id.is_empty()) {
        list.get_mut(idx)
    } else {
        None
    }
}

fn try_apply_fast(p: &Project, ops: &[DocOp]) -> Option<Result<Project, String>> {
    if ops.is_empty() {
        if let Err(e) = crate::model::check_detectors(&p.blocks) {
            return Some(Err(e.to_string()));
        }
        if let Err(e) = crate::model::check_branches(&p.blocks) {
            return Some(Err(e.to_string()));
        }
        return Some(Ok(p.clone()));
    }
    for op in ops {
        match op {
            DocOp::SetBlock { block, fields } => {
                single_finite_f64(fields, "t")?;
                if !matches!(
                    find_block_typed(&p.blocks, block),
                    Some(crate::Block::Air { .. })
                ) {
                    return None;
                }
            }
            DocOp::SetAir { after, fields } => {
                single_finite_f64(fields, "t")?;
                let mut probe = false;
                match after {
                    Some(a) if !a.is_empty() => {
                        if let Some((path, i)) = locate_typed(&p.blocks, a) {
                            let mut list = p.blocks.as_slice();
                            for (j, k) in path {
                                list = match (&list[j], k) {
                                    (crate::Block::Group { blocks, .. }, 0) => blocks,
                                    (crate::Block::Splitter { spec, .. }, 1) => &spec.ports.b,
                                    (crate::Block::Splitter { spec, .. }, 2) => &spec.ports.c,
                                    (crate::Block::Splitter { spec, .. }, 3) => &spec.ports.d,
                                    _ => return None,
                                };
                            }
                            probe = matches!(
                                list.get(i + 1),
                                Some(crate::Block::Air { id, .. }) if id.is_empty()
                            );
                        }
                    }
                    None => {
                        probe = matches!(p.blocks.first(), Some(crate::Block::Stop { id, .. }) if id.is_empty())
                            && matches!(p.blocks.get(1), Some(crate::Block::Air { id, .. }) if id.is_empty());
                    }
                    _ => {}
                }
                if !probe {
                    return None;
                }
            }
            DocOp::SetState {
                state,
                block: Some(id),
                fields,
                rows: None,
            } => {
                single_finite_f64(fields, "t")?;
                if !matches!(
                    find_block_typed(&p.blocks, id),
                    Some(crate::Block::Air { .. })
                ) {
                    return None;
                }
                if !p.states.iter().any(|s| s.name == *state) {
                    return None;
                }
            }
            _ => return None,
        }
    }
    let mut q = p.clone();
    for op in ops {
        match op {
            DocOp::SetBlock { block, fields } => {
                let (val, _) = single_finite_f64(fields, "t")?;
                let Some(crate::Block::Air { t, .. }) = find_block_typed_mut(&mut q.blocks, block)
                else {
                    return None;
                };
                *t = val;
            }
            DocOp::SetAir { after, fields } => {
                let (val, _) = single_finite_f64(fields, "t")?;
                let Some(crate::Block::Air { t, .. }) =
                    find_unnamed_air_after_mut(&mut q.blocks, after.as_deref())
                else {
                    return None;
                };
                *t = val;
            }
            DocOp::SetState {
                state,
                block: Some(id),
                fields,
                ..
            } => {
                let (_, v) = single_finite_f64(fields, "t")?;
                let st = q.states.iter_mut().find(|s| s.name == *state)?;
                st.set.entry(id.clone()).or_default().insert("t".into(), v);
            }
            _ => return None,
        }
    }
    if let Err(e) = crate::model::check_detectors(&q.blocks) {
        return Some(Err(e.to_string()));
    }
    if let Err(e) = crate::model::check_branches(&q.blocks) {
        return Some(Err(e.to_string()));
    }
    Some(Ok(q))
}

/// ops を順に当てたプロジェクト（どれかが失敗すれば誤り。何番目の操作かを頭に付ける）
pub fn apply(p: &Project, ops: &[DocOp]) -> Result<Project, String> {
    if let Some(res) = try_apply_fast(p, ops) {
        return res;
    }
    let v = serde_json::to_value(p).map_err(|e| e.to_string())?;
    let q = read_checked(apply_value(v, ops)?)?;
    // 保存したファイルとして読めるか。前から読めない所のある文書は、ほかの所を直せるように通す
    if let Err(e) = q.validate() {
        if p.validate().is_ok() {
            return Err(e.to_string());
        }
    }
    Ok(q)
}

/// 操作 ops で a から b にしたとき、置いてあったブロックと一緒に消えた機構部品の名前
/// （書いていない部品は、展開と同じ品の名前か `mech1`・`mech2`…）
pub fn dropped_mechs(ops: &[DocOp], a: &Project, b: &Project) -> Vec<String> {
    let takes = |o: &DocOp| matches!(o, DocOp::RemoveBlock { .. } | DocOp::Ungroup { .. });
    if a.mechanics.len() <= b.mechanics.len() || !ops.iter().any(takes) {
        return Vec::new();
    }
    // 部品は並びの順のまま抜けるので、残った部品は前から順に見つかる。strict なら置いた面も同じ物だけ
    let lost = |strict: bool| {
        let same = |k: usize, x: &crate::MechPlacement, y: &crate::MechPlacement| {
            // 番号の名前は、書いて残すことがある
            (x.name == y.name || x.called(k) == y.name)
                && (&x.source, &x.mech, &x.offset, &x.after)
                    == (&y.source, &y.mech, &y.offset, &y.after)
                && (!strict || (&x.on, x.seat, &x.gap) == (&y.on, y.seat, &y.gap))
        };
        let mut left = b.mechanics.iter().peekable();
        let names: Vec<String> = (a.mechanics.iter().enumerate())
            .filter(|(k, m)| left.next_if(|x| same(*k, m, x)).is_none())
            .map(|(k, m)| m.called(k))
            .collect();
        (left.next().is_none(), names)
    };
    // 群を解いて置き直した部品は、置いた面が変わる
    match lost(true) {
        (true, names) => names,
        _ => lost(false).1,
    }
}

/// 文書の操作で外れた動きの量と、表ごと外れた動き
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DroppedMotions {
    /// 残った動きの名前と、その表から外れた量の住所
    pub values: Vec<(String, Vec<String>)>,
    /// 表ごと外れた動きの名前
    pub tables: Vec<String>,
}

impl DroppedMotions {
    pub fn is_empty(&self) -> bool {
        self.values.is_empty() && self.tables.is_empty()
    }

    /// 続けて外れた物 later を足す
    pub fn append(&mut self, later: DroppedMotions) {
        for (name, gone) in later.values {
            match self.values.iter_mut().find(|x| x.0 == name) {
                Some(x) => x.1.extend(gone),
                None => self.values.push((name, gone)),
            }
        }
        self.tables.extend(later.tables);
        self.values.retain(|x| !self.tables.contains(&x.0));
    }

    /// 外れた量の書き方「動き（量, 量）」
    pub fn values_text(&self) -> String {
        let one = |(name, gone): &(String, Vec<String>)| format!("{name} ({})", gone.join(", "));
        self.values.iter().map(one).collect::<Vec<_>>().join(", ")
    }
}

/// 操作 ops を a に当てたとき、消したブロックなどと一緒に動きの表から外れた物。動きそのものを書き換える操作で消した物は
/// 含まない
pub fn dropped_motions(ops: &[DocOp], a: &Project) -> DroppedMotions {
    let mut out = DroppedMotions::default();
    if a.motions.is_empty() {
        return out;
    }
    let Ok(mut v) = serde_json::to_value(a) else {
        return out;
    };
    for op in ops {
        let was = moved_amounts(&v);
        if one(&mut v, op).is_err() {
            break;
        }
        if matches!(op, DocOp::SetProject { fields, .. } if fields.contains_key("motions")) {
            continue;
        }
        let now = moved_amounts(&v);
        let mut step = DroppedMotions::default();
        for (name, was) in was {
            match now.iter().find(|x| x.0 == name) {
                None => step.tables.push(name),
                // 数が同じなら、住所の書き換え（名前の変更など）だけ
                Some((_, now)) if now.len() < was.len() => {
                    let gone = was.into_iter().filter(|x| !now.contains(x)).collect();
                    step.values.push((name, gone));
                }
                Some(_) => {}
            }
        }
        out.append(step);
    }
    out
}

/// 文書 v の動きの名前と、表にある量の住所
fn moved_amounts(v: &Value) -> Vec<(String, Vec<String>)> {
    let of = |m: &Value| {
        let keys = |k: &str| m[k].as_object().into_iter().flat_map(|o| o.keys().cloned());
        let name = m["name"].as_str().unwrap_or_default().to_string();
        (name, keys("values").chain(keys("add")).collect())
    };
    (v["motions"].as_array().into_iter().flatten().map(of)).collect()
}

/// ops を順に当てたプロジェクトの JSON（v はプロジェクトを型から書いた JSON。切れた参照は確かめ、型では読まない）
fn apply_value(mut v: Value, ops: &[DocOp]) -> Result<Value, String> {
    let before = crate::refs::dangling(&v);
    for (n, op) in ops.iter().enumerate() {
        one(&mut v, op).map_err(|e| format!("operation {}: {e}", n + 1))?;
    }
    // 操作で切れた参照（前から切れていたものは問わない）
    if let Some(e) = crate::refs::dangling(&v)
        .into_iter()
        .find(|e| !before.contains(e))
    {
        return Err(e);
    }
    Ok(v)
}

/// 当てた後の JSON を型で読み、検出器・分岐の決まりを確かめる
fn read_checked(v: Value) -> Result<Project, String> {
    let q: Project = serde_json::from_value(v).map_err(|e| e.to_string())?;
    crate::model::check_detectors(&q.blocks).map_err(|e| e.to_string())?;
    crate::model::check_branches(&q.blocks).map_err(|e| e.to_string())?;
    Ok(q)
}

/// ブロックの JSON b が検出器か
fn is_detector(b: &Value) -> bool {
    matches!(
        serde_json::from_value::<Block>(b.clone()),
        Ok(Block::Detector(_))
    )
}

/// ブロック b を置く（`after`・`before`・`into` は [`DocOp::InsertBlock`] と同じ）
fn place(
    blocks: &mut Vec<Value>,
    b: Value,
    after: &Option<String>,
    before: &Option<String>,
    into: &Option<String>,
) -> Result<(), String> {
    match (after, before, into) {
        (Some(a), None, None) => {
            let (list, i) = find(blocks, a).ok_or_else(|| format!("no block {a}"))?;
            list.insert(i + 1, b);
        }
        (None, Some(a), None) => {
            let (list, i) = find(blocks, a).ok_or_else(|| format!("no block {a}"))?;
            list.insert(i, b);
        }
        (None, None, Some(g)) => {
            let (list, i) = find(blocks, g).ok_or_else(|| format!("no block {g}"))?;
            let group = list[i]["type"] == "group";
            match list[i].get_mut("blocks") {
                Some(Value::Array(sub)) if group => sub.push(b),
                _ => return Err(format!("block {g} is not a group")),
            }
        }
        (None, None, None) => {
            // 検出器は最後のブロックなので、後ろには置けない
            let end = blocks.last().is_some_and(is_detector);
            blocks.insert(blocks.len() - usize::from(end), b);
        }
        _ => return Err("give at most one of after, before and into".into()),
    }
    Ok(())
}

fn one(v: &mut Value, op: &DocOp) -> Result<(), String> {
    // モデルガラスの数だけを変えている状態があれば、変える前の状態の並び
    let nums = match op {
        DocOp::SetBlock { block, .. } if model_nums::any(&v["states"], block) => {
            Some(v["states"].clone())
        }
        _ => None,
    };
    let Value::Array(blocks) = &mut v["blocks"] else {
        return Err("the project has no blocks".into());
    };
    match op {
        DocOp::SetBlock { block, fields } => {
            if let Some(k) = ["type", "id"].iter().find(|k| fields.contains_key(**k)) {
                return Err(format!("set_block can't change {k}"));
            }
            let (list, i) = find(blocks, block).ok_or_else(|| format!("no block {block}"))?;
            let was = nums.as_ref().map(|_| list[i].clone());
            let o = list[i]
                .as_object_mut()
                .ok_or_else(|| format!("block {block} is not an object"))?;
            let old = o.get("surface_edits").cloned().unwrap_or(Value::Null);
            merge(o, fields);
            let new = o.get("surface_edits").cloned().unwrap_or(Value::Null);
            // 型で読めるか（項目の名前・値の形）
            let b = serde_json::from_value::<Block>(list[i].clone())
                .map_err(|e| format!("block {block}: {e}"))?;
            let unknown = crate::model::unknown_keys(&list[i], &b);
            if !unknown.is_empty() {
                return Err(format!("block {block}: unknown key {}", unknown.join(", ")));
            }
            let now = nums.as_ref().map(|_| list[i].clone());
            if old != new {
                follow::follow_base_edits(v, block, &old, &new);
            }
            if let (Some(nums), Some(was), Some(now)) = (nums, was, now) {
                model_nums::keep(v, block, &nums, &was, &now)?;
            }
        }
        DocOp::InsertBlock {
            block,
            after,
            before,
            into,
        } => {
            let b = serde_json::to_value(block).map_err(|e| e.to_string())?;
            let id = b["id"].as_str().unwrap_or_default().to_string();
            if count_id(blocks, &id) > 0 {
                return Err(format!("block id {id} is already used"));
            }
            place(blocks, b, after, before, into)?;
        }
        DocOp::SetAir { after, fields } => {
            if fields.contains_key("type") {
                return Err("set_air can't change type".into());
            }
            let (list, i) = match after {
                Some(a) => find(blocks, a).ok_or_else(|| format!("no block {a}"))?,
                None => {
                    let lead = blocks
                        .first()
                        .is_some_and(|b| b["type"] == "stop" && no_id(b));
                    if !lead {
                        return Err("the project has no lead stop (give after)".into());
                    }
                    (blocks, 0)
                }
            };
            let has_air = list
                .get(i + 1)
                .is_some_and(|b| b["type"] == "air" && no_id(b));
            if !has_air {
                list.insert(i + 1, serde_json::json!({ "type": "air", "t": 0.0 }));
            }
            let o = list[i + 1]
                .as_object_mut()
                .ok_or("the air is not an object")?;
            merge(o, fields);
            let at = after.as_deref().unwrap_or("the stop");
            let b = serde_json::from_value::<Block>(list[i + 1].clone())
                .map_err(|e| format!("gap after {at}: {e}"))?;
            let unknown = crate::model::unknown_keys(&list[i + 1], &b);
            if !unknown.is_empty() {
                return Err(format!(
                    "gap after {at}: unknown key {}",
                    unknown.join(", ")
                ));
            }
        }
        DocOp::SetLead { stop } => {
            let lead = blocks
                .first()
                .is_some_and(|b| b["type"] == "stop" && no_id(b));
            match stop {
                Some(s) => {
                    let s = serde_json::to_value(s).map_err(|e| e.to_string())?;
                    if s["type"] != "stop" || !no_id(&s) {
                        return Err("set_lead takes a stop without id".into());
                    }
                    if lead {
                        blocks[0] = s;
                    } else {
                        let air = blocks
                            .first()
                            .is_some_and(|b| b["type"] == "air" && no_id(b));
                        if !air {
                            blocks.insert(0, serde_json::json!({ "type": "air", "t": 0.0 }));
                        }
                        blocks.insert(0, s);
                    }
                }
                None if lead => {
                    blocks.remove(0);
                }
                None => return Err("the project has no lead stop".into()),
            }
        }
        DocOp::RemoveBlock { block, air } => {
            let (list, i) = find(blocks, block).ok_or_else(|| format!("no block {block}"))?;
            let b = list.remove(i);
            let mut gone = crate::refs::ids_in(&b);
            while *air && list.get(i).is_some_and(|x| x["type"] == "air") {
                gone.extend(crate::refs::ids_in(&list.remove(i)));
            }
            if let Some(e) = crate::refs::forget(v, &gone).into_iter().next() {
                return Err(format!("remove {block}: {e}"));
            }
        }
        DocOp::ReplaceBlock { block, with } => {
            let (list, i) = find(blocks, block).ok_or_else(|| format!("no block {block}"))?;
            let mut b = serde_json::to_value(with).map_err(|e| e.to_string())?;
            b["id"] = Value::from(block.as_str());
            list[i] = b;
        }
        DocOp::MoveBlock {
            block,
            after,
            before,
            into,
            air,
        } => {
            if [after, before, into]
                .iter()
                .any(|x| x.as_deref() == Some(block))
            {
                return Err(format!("can't move {} next to or into itself", block));
            }
            let (list, i) = find(blocks, block).ok_or_else(|| format!("no block {block}"))?;
            let b = list.remove(i);
            let mut airs = Vec::new();
            while *air && list.get(i).is_some_and(|x| x["type"] == "air") {
                airs.push(list.remove(i));
            }
            if [after, before, into]
                .iter()
                .filter_map(|x| x.as_deref())
                .any(|x| crate::refs::ids_in(&b).contains(x) || airs.iter().any(|a| a["id"] == x))
            {
                return Err(format!("can't move {} into itself", block));
            }
            place(blocks, b, after, before, into)?;
            let (list, i) = find(blocks, block).ok_or_else(|| format!("no block {block}"))?;
            for (n, a) in airs.into_iter().enumerate() {
                list.insert(i + 1 + n, a);
            }
        }
        DocOp::RenameBlock { block, to } => crate::refs::rename_block(v, block, to)?,
        DocOp::Group { first, last, group } => {
            if group.is_empty() || count_id(blocks, group) > 0 {
                return Err(format!("block id {group} is already used"));
            }
            let (list, i) = find(blocks, first).ok_or_else(|| format!("no block {first}"))?;
            let j = list
                .iter()
                .position(|b| b["id"] == last.as_str())
                .filter(|&j| j >= i)
                .ok_or_else(|| format!("{} is not after {} in the same list", last, first))?;
            let inner: Vec<Value> = list.drain(i..=j).collect();
            list.insert(
                i,
                serde_json::json!({ "type": "group", "id": group, "blocks": inner }),
            );
        }
        DocOp::RenumberSurfaces {
            block,
            at,
            remove,
            coordbrk,
        } => {
            if find(blocks, block).is_none() {
                return Err(format!("no block {block}"));
            }
            crate::refs::count_faces(v, block, *coordbrk, *at, *remove)?;
        }
        DocOp::RenumberGroups { block, map } => {
            if find(blocks, block).is_none() {
                return Err(format!("no block {block}"));
            }
            crate::refs::renumber_groups(v, block, map);
        }
        DocOp::ReverseGroup { group, sizes } => {
            crate::reverse_group(v, group, sizes)
                .map_err(|e| format!("the group {group} can't be reversed: {e}"))?;
        }
        DocOp::Ungroup { group } => {
            let (list, i) = find(blocks, group).ok_or_else(|| format!("no block {group}"))?;
            if list[i]["type"] != "group" {
                return Err(format!("block {group} is not a group"));
            }
            let inner = match list.remove(i).get_mut("blocks").map(Value::take) {
                Some(Value::Array(a)) => a,
                _ => Vec::new(),
            };
            list.splice(i..i, inner.iter().cloned());
            crate::group_faces::leave(v, group, &inner);
            let gone = std::iter::once(group.clone()).collect();
            if let Some(e) = crate::refs::forget(v, &gone).into_iter().next() {
                return Err(format!("ungroup {group}: {e}"));
            }
        }
        DocOp::MergeBlocks { first, last } => {
            crate::merge_blocks::merge(v, first, last)
                .map_err(|e| format!("{first} to {last} can't be merged: {e}"))?;
        }
        DocOp::SplitBlock {
            block,
            after,
            to,
            file,
        } => {
            let import = find_list(v, block).is_some_and(|(l, i)| l[i]["type"] == "import");
            let done = match import {
                true => crate::merge_blocks::split_import(v, block, *after, to, file.as_ref()),
                false => crate::merge_blocks::split(v, block, *after, to),
            };
            done.map_err(|e| format!("{block} can't be split: {e}"))?;
        }
        DocOp::AddState { state, from, after } => {
            with_states(v, None, |v| states::add(v, state, from, after))?
        }
        DocOp::MoveState { state, after } => {
            with_states(v, None, |v| states::move_to(v, state, after))?
        }
        DocOp::RenameState { state, to } => {
            with_states(v, Some((state, to)), |v| states::rename(v, state, to))?
        }
        DocOp::RemoveState { state } => with_states(v, None, |v| states::remove(v, state))?,
        DocOp::SetState {
            state,
            block,
            fields,
            rows,
        } => {
            if block.is_none() {
                let mine = |m: &RowMove| RowMove {
                    state: Some(state.clone()),
                    ..m.clone()
                };
                let rows = rows.as_ref().map(|r| r.iter().map(mine).collect());
                follow_rows(v, fields, rows, |w| states::set(w, state, None, fields))?;
            } else if rows.as_ref().is_some_and(|r| !r.is_empty()) {
                return Err("rows: only for the system values of the state (no block)".into());
            }
            states::set(v, state, block.as_deref(), fields)?
        }
        DocOp::SetPicks { state, picks } => states::set_picks(v, state, picks)?,
        DocOp::ReplaceBlocks { blocks: new } => {
            *blocks = new
                .iter()
                .map(serde_json::to_value)
                .collect::<Result<_, _>>()
                .map_err(|e| e.to_string())?;
        }
        DocOp::SetProject { fields, rows } => {
            if fields.contains_key("blocks") {
                return Err("set_project can't change blocks (use the block operations)".into());
            }
            let set = |v: &mut Value| {
                merge(
                    v.as_object_mut().ok_or("the project is not an object")?,
                    fields,
                );
                Ok(())
            };
            follow_rows(v, fields, rows.clone(), set)?;
            set(v)?;
        }
    }
    Ok(())
}

/// 状態の並びを変える操作 f を当て、状態を指す所を付いて行かせる（renamed は名前を変えた状態の前と後）
fn with_states(
    v: &mut Value,
    renamed: Option<(&str, &str)>,
    f: impl FnOnce(&mut Value) -> Result<(), String>,
) -> Result<(), String> {
    let before = row_refs::state_names(v);
    f(v)?;
    let after = row_refs::state_names(v);
    row_refs::follow_states(v, &before, &after, renamed);
    Ok(())
}

/// 視野・波長・状態の並びを変える操作（変える項目 fields、当てる手続き set）の前に、行を指す所を直す。rows は行の動き
/// （None は前後の値から決める）
fn follow_rows(
    v: &mut Value,
    fields: &Map<String, Value>,
    rows: Option<Vec<RowMove>>,
    set: impl Fn(&mut Value) -> Result<(), String>,
) -> Result<(), String> {
    let lists = ["fields", "wavelengths", "states"];
    if !lists.iter().any(|k| fields.contains_key(*k)) {
        return if rows.is_some_and(|r| !r.is_empty()) {
            Err("rows: the operation doesn't change the fields or the wavelengths".into())
        } else {
            Ok(())
        };
    }
    let before = v.clone();
    let mut after = v.clone();
    set(&mut after)?;
    let infer = rows.is_none();
    let rows = rows.unwrap_or_else(|| row_refs::moves(&before, &after));
    row_refs::check(&rows, &before, &after)?;
    row_refs::follow_moves(v, &rows, &after)?;
    if infer && fields.contains_key("states") {
        row_refs::follow_state_list(v, &before, &after);
    }
    Ok(())
}

/// `renumber_surfaces` の面の番号の付け替え: 面 at の前に面を足す（remove なら面 at を消す。消えた面は None）
pub fn surface_map(at: usize, remove: bool) -> impl Fn(usize) -> Option<usize> {
    move |i: usize| match (remove, i.cmp(&at)) {
        (_, std::cmp::Ordering::Less) => Some(i),
        (false, _) => Some(i + 1),
        (true, std::cmp::Ordering::Equal) => None,
        (true, std::cmp::Ordering::Greater) => Some(i - 1),
    }
}

/// プロジェクトの JSON の中のファイルのパス（.zmx の玉・取り込み、ユーザーカタログ、機構部品のカタログ、膜の実測表
/// `coating_tables`、膜ファイル `coating_file`。状態の `system` の分も）の
/// 相対パスを base からの絶対パスにする（別のフォルダに書き直して読むとき。`%`・`$` で始まる名前はそのまま）。
/// 膜ファイルは材料の検索フォルダからも引くので、base に無い名前はそのまま（展開のときに検索フォルダで探す）
pub fn absolutize(v: &mut Value, base: &std::path::Path) {
    let abs = |p: &str| {
        if std::path::Path::new(p).is_relative() && !p.starts_with(['%', '$']) && !p.is_empty() {
            base.join(p).display().to_string()
        } else {
            p.to_string()
        }
    };
    map_paths(v, &abs, &|p| lensbench_core::vfs::exists(base.join(p)));
}

/// [`absolutize`] の逆（プロジェクトを base のフォルダへ保存するとき）: base の中のファイルの絶対パスを base からの
/// `/` 区切りの相対パスにする。base の外のファイル・相対パス（検索フォルダから引く膜ファイルなど）はそのまま
/// （外のファイルを `..` で書くと、プロジェクトだけを動かしたときに読めなくなる）
pub fn relativize(v: &mut Value, base: &std::path::Path) {
    let base = std::path::absolute(base).unwrap_or_else(|_| base.to_path_buf());
    let rel = |p: &str| {
        let q = std::path::Path::new(p);
        if !q.is_absolute() {
            return p.to_string();
        }
        // base と同じに整えてから比べる（Windows の `absolute` は `..` と区切りを畳むので、片方だけだと外れる）
        let q = std::path::absolute(q).unwrap_or_else(|_| q.to_path_buf());
        match q.strip_prefix(&base) {
            Ok(r) if !r.as_os_str().is_empty() => r
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/"),
            _ => p.to_string(),
        }
    };
    map_paths(v, &rel, &|_| true);
}

/// プロジェクトの JSON の中のファイルのパス（[`absolutize`] と同じ所）を f で書き換える。膜ファイル `coating_file`
/// は coat_file が true を返す名前だけ（検索フォルダで引く名前を書き換えない）。f は空の名前・`%`・`$` で始まる
/// 名前・絶対パスにも呼ぶ（振り分けは f の側で）
pub fn map_paths(v: &mut Value, f: &dyn Fn(&str) -> String, coat_file: &dyn Fn(&str) -> bool) {
    let abs = |x: &mut Value| {
        if let Some(p) = x.as_str() {
            *x = Value::from(f(p));
        }
    };
    fn walk(bs: &mut Value, abs: &dyn Fn(&mut Value)) {
        for b in bs.as_array_mut().into_iter().flatten() {
            match b["type"].as_str() {
                Some("lens") => {
                    if b["source"].pointer("/file/path").is_some() {
                        abs(&mut b["source"]["file"]["path"]);
                    }
                }
                Some("import") => {
                    for k in ["file", "user"] {
                        if b["source"].pointer(&format!("/{k}/path")).is_some() {
                            abs(&mut b["source"][k]["path"]);
                        }
                    }
                }
                Some("group") => walk(&mut b["blocks"], abs),
                Some("mirror" | "prism") => {
                    if let Some(x) = b.pointer_mut("/source/user/path") {
                        abs(x);
                    }
                }
                Some("splitter") => {
                    if let Some(x) = b.pointer_mut("/source/user/path") {
                        abs(x);
                    }
                    for k in crate::PORT_LISTS {
                        if let Some(x) = b.pointer_mut(k) {
                            walk(x, abs);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    walk(&mut v["blocks"], &abs);
    let coats = |o: &mut Value| {
        for x in o
            .get_mut("coating_tables")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            abs(x);
        }
        if let Some(x) = o.get_mut("coating_file") {
            if x.as_str().is_some_and(coat_file) {
                abs(x);
            }
        }
    };
    coats(v);
    for st in v
        .get_mut("states")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if let Some(sys) = st.get_mut("system") {
            coats(sys);
        }
    }
    // 状態の set の出どころ（取り込み・玉の source をまるごと書き換える）
    for st in v
        .get_mut("states")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        for part in st
            .get_mut("set")
            .and_then(Value::as_object_mut)
            .into_iter()
            .flat_map(|m| m.values_mut())
        {
            for k in ["file", "user"] {
                if let Some(x) = part.pointer_mut(&format!("/source/{k}/path")) {
                    abs(x);
                }
            }
        }
    }
    for m in v
        .get_mut("mechanics")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if let Some(x) = m.pointer_mut("/source/user/path") {
            abs(x);
        }
    }
}
