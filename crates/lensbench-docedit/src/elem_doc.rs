//! 要素の設定の窓（図の下の欄・レンズデータの下の欄）の下書き: 文書（[`Project`]）の要素のブロック 1 つの写しと、
//! その状態の値・後の空気・群の道。窓はこれに描き、変わった所を文書の操作（[`ElemDoc::ops`]）で当てる
//! （組合せの写しの差を取らない）

use crate::elem::prelude::*;
use lensbench_project::doc_ops::DocOp;
use lensbench_project::turn_edits::{turn_base, FaceCoefs};
use lensbench_project::{Block, Project};
use serde_json::{json, Map, Value};

use crate::doc_edit::{air_after, air_ops, changed, find_block, nested};
use crate::elem::state_elem::{config_of, place_items, read_place};
use crate::elem::{ElemKind, StatePlace};

/// 要素の欄の、状態で変わる値（ON/OFF・置き方・取り込みの構成）
#[derive(Debug, Clone, PartialEq)]
pub struct ElemState {
    /// 今の状態の ON/OFF
    pub on: bool,
    /// 今の状態の向き（反転しているか）
    pub reversed: bool,
    /// 今の状態の偏心・傾き
    pub place: StatePlace,
    /// 今の状態の .zmx の取り込みの構成の番号
    pub config: usize,
    /// 今の状態で変えた値があるか
    pub own: bool,
    /// 「基本の値に従う」を押した
    pub clear: bool,
}

/// 要素の設定の窓の下書き
#[derive(Debug, Clone, PartialEq)]
pub struct ElemDoc {
    /// 要素のブロックの id
    pub id: String,
    /// 要素のブロックの写し（基本の値。状態の値は [`ElemDoc::es`]）
    pub pick: Block,
    /// 欄で書けないブロック（[`crate::doc_from::draft_of`]）。欄の代わりにブロックをそのまま見せる
    pub raw: bool,
    pub es: ElemState,
    /// 後に空気の間隔を持つ（往路を戻る鏡・合流・分岐した BS は持たない）
    pub air_gap: bool,
    /// 後の空気の厚さ（今の状態の値。空気が無ければ 0）
    pub air: f64,
    /// 後の空気を満たす媒質の欄の文字（空は空気）
    pub medium: String,
    /// 入っている群の id（外から内。BS の口の外の群は含まない）
    pub group: Vec<String>,
    /// 面の並びの行を足した・消した・種類を変えたときの面の番号の付け替え（ほかの所の参照を合わせる）
    pub remap: Option<crate::elem::write_face::RowRemap>,
    /// ロック: 中身（種類ごとの欄・面・反転）を変えない。位置・後の空気は変えられる。見え方（`gui.view.locked`）の
    /// 写しで、[`ElemDoc::ops`] の操作には出ない（[`ElemDoc::read`] は外した形で読み、見え方を持つ側が置く）
    pub locked: bool,
    /// ロックしたとき、位置（図のドラッグ・キー・偏心・傾き）と後の空気も変えない（`gui.view.lock_place`）
    pub lock_place: bool,
    /// 見ている系での要素の面の係数の並び（文書に無い。基本の向きを替えるとき、面の数が読まないと分からない玉の上書きを
    /// 裏返すのに使う。[`turn_base`]）
    pub faces: Option<Vec<FaceCoefs>>,
}

impl ElemDoc {
    /// 文書 p の要素 id の下書き（今の状態 state の値で）。群・空気・id の無い要素は None
    pub fn read(p: &Project, state: Option<&str>, id: &str) -> Option<ElemDoc> {
        if id.is_empty() {
            return None;
        }
        let b = find_block(&p.blocks, id)?;
        if matches!(b, Block::Group { .. } | Block::Air { .. }) {
            return None;
        }
        let (pick, raw) = crate::doc_from::draft(b).ok()?;
        let set = |k: &str| -> Option<&Map<String, Value>> {
            p.states
                .iter()
                .find(|s| Some(s.name.as_str()) == state)?
                .set
                .get(k)
        };
        let m = set(id);
        let on = m
            .and_then(|m| m.get("on"))
            .and_then(Value::as_bool)
            .unwrap_or_else(|| pick.on());
        let reversed = own_reversed(p, state, id).unwrap_or_else(|| pick.reversed());
        let place = m
            .filter(|_| pick.has_state_place())
            .and_then(|m| read_place(&pick, m))
            .unwrap_or_else(|| pick.base_place());
        let config = m
            .filter(|_| pick.kind() == ElemKind::ZmxRange)
            .and_then(|m| m.get("source"))
            .and_then(|s| config_of(&pick, s))
            .unwrap_or_else(|| pick.zmx_config());
        let (air, _) = air_after(&p.blocks, id)?;
        let air_id = air.map_or("", Block::id);
        let air_t = air.map_or(0.0, |a| match a {
            Block::Air { t, .. } => *t,
            _ => 0.0,
        });
        let air_t = set(air_id)
            .filter(|_| !air_id.is_empty())
            .and_then(|m| m.get("t"))
            .and_then(Value::as_f64)
            .unwrap_or(air_t);
        let medium = air
            .and_then(crate::elem::Air::of_block)
            .map(|a| a.medium_text())
            .unwrap_or_default();
        let own = state.is_some_and(|n| {
            m.is_some()
                || (!air_id.is_empty() && set(air_id).is_some())
                || p.states
                    .iter()
                    .find(|s| s.name == n)
                    .is_some_and(|s| s.picks.iter().any(|x| x.to.block() == Some(id)))
        });
        // 分岐した BS の後は口の先の空気（BS の欄）
        let air_gap =
            !nested(b) && !matches!(b, Block::Mirror { back: true, .. } | Block::Join { .. });
        Some(ElemDoc {
            id: id.to_string(),
            pick,
            raw,
            es: ElemState {
                on,
                reversed,
                place,
                config,
                own,
                clear: false,
            },
            air_gap,
            air: air_t,
            medium,
            group: group_path(&p.blocks, id).unwrap_or_default(),
            remap: None,
            locked: false,
            lock_place: false,
            faces: None,
        })
    }

    /// 下書き before からの変更を文書 p の操作にする（状態 state を選んでいればその状態の値に）。変わらなければ空
    pub fn ops(
        &self,
        before: &ElemDoc,
        p: &Project,
        state: Option<&str>,
    ) -> Result<Vec<DocOp>, String> {
        let bad = || crate::i18n::tr("The element can't be written back").to_string();
        let id = self.id.as_str();
        let mut q = p.clone();
        let mut ops: Vec<DocOp> = Vec::new();
        let mut push = |q: &mut Project, more: Vec<DocOp>| -> Result<(), String> {
            if !more.is_empty() {
                *q = lensbench_project::doc_ops::apply(q, &more)?;
                ops.extend(more);
            }
            Ok(())
        };
        // 面の並びの行の付け替え（ほかの所の参照。自分の中身は写しが付け替えた）
        if let Some(m) = self.remap.as_ref().filter(|m| !m.is_identity()) {
            let more = renumber_ops(id, m).ok_or_else(bad)?;
            push(&mut q, more)?;
        }
        // 取り込みの群の番号の付け替え（群を番号で指すピックアップ・変数・表の行）
        if let Some(map) = zgroup_map(&before.pick, &self.pick) {
            push(
                &mut q,
                vec![DocOp::RenumberGroups {
                    block: id.to_string(),
                    map,
                }],
            )?;
        }
        // ブロックの項目（欄で変えた中身と、基本の値の ON/OFF・置き方・構成）
        let mut pk = self.pick.clone();
        let (es, es0) = (&self.es, &before.es);
        let mut st = Map::new();
        if es.on != es0.on && pk.kind().has_on() {
            match state {
                Some(_) => {
                    st.insert("on".into(), Value::from(es.on));
                }
                None => pk.set_on(es.on),
            }
        }
        let mut turn = false;
        if es.reversed != es0.reversed {
            match state.filter(|_| own_reversed(p, state, id).is_some()) {
                Some(_) => {
                    st.insert("reversed".into(), state_reversed(&pk, es.reversed));
                }
                None => turn = true,
            }
        }
        if es.place != es0.place {
            match state {
                Some(_) if pk.has_state_place() => {
                    for (k, v) in place_items(&pk, Some(&es.place)) {
                        st.insert(k.into(), v.unwrap_or(Value::Null));
                    }
                }
                _ => pk.set_base_place(es.place),
            }
        }
        if es.config != es0.config && pk.kind() == ElemKind::ZmxRange {
            match state {
                Some(_) => {
                    let mut src = pk.block(id)["source"].clone();
                    src["file"]["config"] = json!(es.config);
                    st.insert("source".into(), src);
                }
                None => pk.set_zmx_config(es.config),
            }
        }
        // 往路を戻る鏡にするとき、BS の口の先なら並びを鏡で終わる形に（後の空気を外す）
        let back = |b: &Block| matches!(b, Block::Mirror { back: true, .. });
        if back(&pk) && !back(&before.pick) {
            let more = crate::port_edit::close_ops(&q, id)?;
            push(&mut q, more)?;
        }
        let va = serde_json::to_value(find_block(&q.blocks, id).ok_or_else(bad)?)
            .map_err(|e| e.to_string())?;
        let mut vb = serde_json::to_value(pk.out_block(id)).map_err(|e| e.to_string())?;
        // 分岐した BS の口の先の並びは文書のまま（写しは口の先を持たない）
        if let (Some(x), Some(o)) = (va.get("ports"), vb.as_object_mut()) {
            o.insert("ports".into(), x.clone());
        }
        let f = changed(&va, &vb).ok_or_else(bad)?;
        if !f.is_empty() {
            push(
                &mut q,
                vec![DocOp::SetBlock {
                    block: id.to_string(),
                    fields: f,
                }],
            )?;
        }
        // 基本の向き（面の上書き・ピックアップも一緒に裏返す）
        if turn {
            let more = turn_base(&q, id, (state, self.faces.as_deref()))?;
            push(&mut q, more)?;
        }
        // 状態の値
        if let Some(n) = state {
            if es.clear {
                let more = clear_ops(&q, n, id);
                push(&mut q, more)?;
            }
            if !st.is_empty() {
                push(
                    &mut q,
                    vec![DocOp::SetState {
                        state: n.to_string(),
                        block: Some(id.to_string()),
                        fields: st,
                        rows: None,
                    }],
                )?;
            }
        }
        // 後の空気
        if self.air != before.air {
            let more = air_ops(&q, id, state, Some(self.air)).ok_or_else(bad)?;
            push(&mut q, more)?;
        }
        if self.medium != before.medium {
            let more = medium_ops(&q, id, &self.medium).ok_or_else(bad)?;
            push(&mut q, more)?;
        }
        // 群の道
        if self.group != before.group {
            let more = regroup_ops(&q, id, &self.group)?;
            push(&mut q, more)?;
        }
        Ok(ops)
    }
}

/// 状態 state が書いている、要素 id の向き（`reversed`。書いていなければ None）
fn own_reversed(p: &Project, state: Option<&str>, id: &str) -> Option<bool> {
    let st = p.states.iter().find(|s| Some(s.name.as_str()) == state)?;
    st.set.get(id)?.get("reversed")?.as_bool()
}

/// 要素 b を on の向きにする状態の値（基本と同じなら、状態の値をやめる null）
fn state_reversed(b: &Block, on: bool) -> Value {
    match on == b.reversed() {
        true => Value::Null,
        false => Value::from(on),
    }
}

/// 状態 state で見ている要素 id を反対に向ける操作。状態が向きを書いていればその状態の値を、いなければ基本の値を変える
/// （状態の値が基本を隠すので、基本を変えても見ている向きは変わらない）。faces は見ている系での面の係数の並び
/// （[`turn_base`]）。操作にできなければ None
pub fn reverse_ops(
    p: &Project,
    state: Option<&str>,
    id: &str,
    faces: Option<&[FaceCoefs]>,
) -> Option<Result<Vec<DocOp>, String>> {
    let (Some(on), Some(n)) = (own_reversed(p, state, id), state) else {
        find_block(&p.blocks, id)?;
        return Some(turn_base(p, id, (state, faces)));
    };
    let fields = Map::from_iter([(
        "reversed".to_string(),
        state_reversed(find_block(&p.blocks, id)?, !on),
    )]);
    Some(Ok(vec![DocOp::SetState {
        state: n.to_string(),
        block: Some(id.to_string()),
        fields,
        rows: None,
    }]))
}

/// 取り込みの群を before から after に変えたときの、文書の群の番号の付け替え（前の番号 → 後の番号、None は消した群）。
/// 群は同じ鍵（id、無ければ名前）で、鍵の無い群は数が同じなら同じ番号で対応させる。文書に書く群（面の範囲のあるもの）
/// だけを数える。変わらなければ None
fn zgroup_map(before: &Block, after: &Block) -> Option<Vec<Option<usize>>> {
    let valid = |b: &Block| {
        b.zgroups()
            .into_iter()
            .filter(crate::elem::ZGroup::valid)
            .collect::<Vec<_>>()
    };
    let (old, new) = (valid(before), valid(after));
    let map: Vec<Option<usize>> = old
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let k = o.key();
            if k.is_empty() {
                (old.len() == new.len()).then_some(i)
            } else {
                new.iter().position(|g| g.key() == k)
            }
        })
        .collect();
    (map.iter().enumerate().any(|(i, x)| *x != Some(i))).then_some(map)
}

/// 要素 id の面の行の付け替え m の、ほかの所の参照の付け替えの操作（面と座標ブレークのそれぞれで、1 つを足す・
/// 消すだけ）。操作にできなければ None
fn renumber_ops(id: &str, m: &crate::elem::write_face::RowRemap) -> Option<Vec<DocOp>> {
    let mut ops = Vec::new();
    for (map, coordbrk) in [(&m.face, false), (&m.cb, true)] {
        if let Some((at, remove)) = one_shift(map)? {
            ops.push(DocOp::RenumberSurfaces {
                block: id.to_string(),
                at,
                remove,
                coordbrk,
            });
        }
    }
    Some(ops)
}

/// 番号の付け替え map（前の番号 → 後の番号）を 1 つの足す・消すにする: 変わらなければ Some(None)、番号 at の前に
/// 足すなら (at, false)、at を消すなら (at, true)。どちらでもなければ None
fn one_shift(map: &[Option<usize>]) -> Option<Option<(usize, bool)>> {
    let n = map.len();
    if map.iter().enumerate().all(|(i, x)| *x == Some(i)) {
        return Some(None);
    }
    // 面 at を消す: at は None、前は同じ、後は 1 つ詰める
    if let Some(at) = map.iter().position(Option::is_none) {
        let ok = (0..n).all(|i| match i.cmp(&at) {
            std::cmp::Ordering::Less => map[i] == Some(i),
            std::cmp::Ordering::Equal => true,
            std::cmp::Ordering::Greater => map[i] == Some(i - 1),
        });
        return ok.then_some(Some((at, true)));
    }
    // 面 at の前に足す: 前は同じ、後は 1 つずれる
    let at = (0..n).find(|&i| map[i] != Some(i)).unwrap_or(n);
    let ok = (at..n).all(|i| map[i] == Some(i + 1));
    ok.then_some(Some((at, false)))
}

/// 状態でやめられる要素の値（マルチコンフィグの表の行）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElemItem {
    /// 偏心・傾き（鏡は傾きか折り返しの角度）
    Place,
    /// .zmx の取り込みの構成の番号
    Config,
}

/// 文書 p の要素 id を反転できる（今の状態 state の値で）。欄で書けないブロックは反転しない
pub fn can_reverse(p: &Project, state: Option<&str>, id: &str) -> bool {
    ElemDoc::read(p, state, id).is_some_and(|d| d.kind() != ElemKind::Raw && d.pick.can_reverse())
}

/// 群 id を反転できない理由（種類・面の形・中の品だけで見る。値を指す所は反転するときに確かめる。反転できそうなら None）
pub fn group_refusal(p: &Project, state: Option<&str>, id: &str) -> Option<String> {
    fn items(p: &Project, state: Option<&str>, v: &[Block]) -> Option<String> {
        v.iter().find_map(|b| match b {
            Block::Group { blocks, .. } => items(p, state, blocks),
            Block::Import { id, .. } => reverse_refusal(p, state, id).map(|e| format!("{id}: {e}")),
            _ => None,
        })
    }
    let Some(Block::Group { blocks, .. }) = find_block(&p.blocks, id) else {
        return None;
    };
    lensbench_project::group_refusal(blocks)
        .map(|e| {
            crate::i18n::trf(
                "This group can't be reversed: {}",
                &[&lensbench_core::i18n::tr(&e)],
            )
        })
        .or_else(|| items(p, state, blocks))
}

/// 要素 id（カタログの品）を反転できない理由（[`RetypeEdit::reverse_refusal`]。反転できれば None）
pub fn reverse_refusal(p: &Project, state: Option<&str>, id: &str) -> Option<String> {
    let d = ElemDoc::read(p, state, id)?;
    (!d.pick.can_reverse()).then(|| d.pick.reverse_refusal())?
}

impl ElemDoc {
    /// 要素の種類（欄で書けないブロックは [`ElemKind::Raw`]）
    pub fn kind(&self) -> ElemKind {
        if self.raw {
            ElemKind::Raw
        } else {
            self.pick.kind()
        }
    }

    /// 一覧・窓の名前（欄で書けないブロックはブロックの種類）
    pub fn label(&self) -> String {
        if self.raw {
            self.pick.raw_label()
        } else {
            self.pick.label()
        }
    }
}

impl ElemDoc {
    /// 文書 p の状態 n の、要素の値 what をやめる操作（基本の値に従う）。状態が書いていなければ空。取り込みの
    /// 出どころは構成の番号だけを変えたときだけやめる（ほかも変えた出どころは構成の欄からは外さない）
    pub fn clear_item_ops(&self, p: &Project, n: &str, what: ElemItem) -> Vec<DocOp> {
        let id = self.id.as_str();
        let Some(m) = p
            .states
            .iter()
            .find(|s| s.name == n)
            .and_then(|s| s.set.get(id))
        else {
            return Vec::new();
        };
        let keys: Vec<&str> = match what {
            ElemItem::Place if self.pick.has_state_place() => place_items(&self.pick, None)
                .into_iter()
                .map(|(k, _)| k)
                .collect(),
            ElemItem::Config
                if m.get("source")
                    .is_some_and(|s| config_of(&self.pick, s).is_some()) =>
            {
                vec!["source"]
            }
            _ => Vec::new(),
        };
        let fields: Map<String, Value> = keys
            .into_iter()
            .filter(|k| m.contains_key(*k))
            .map(|k| (k.to_string(), Value::Null))
            .collect();
        if fields.is_empty() {
            return Vec::new();
        }
        vec![DocOp::SetState {
            state: n.to_string(),
            block: Some(id.to_string()),
            fields,
            rows: None,
        }]
    }
}

/// 状態 n の、要素 id と後の空気の値・その要素へのマルチコンフィグのピックアップをやめる操作
fn clear_ops(p: &Project, n: &str, id: &str) -> Vec<DocOp> {
    let Some(s) = p.states.iter().find(|s| s.name == n) else {
        return Vec::new();
    };
    let mut ops = Vec::new();
    let mut ids = vec![id.to_string()];
    if let Some((Some(a), _)) = air_after(&p.blocks, id) {
        if !a.id().is_empty() {
            ids.push(a.id().to_string());
        }
    }
    for k in ids {
        if let Some(m) = s.set.get(&k) {
            ops.push(DocOp::SetState {
                state: n.to_string(),
                block: Some(k.clone()),
                fields: m.keys().map(|x| (x.clone(), Value::Null)).collect(),
                rows: None,
            });
        }
    }
    if s.picks.iter().any(|x| x.to.block() == Some(id)) {
        ops.push(DocOp::SetPicks {
            state: n.to_string(),
            picks: s
                .picks
                .iter()
                .filter(|x| x.to.block() != Some(id))
                .cloned()
                .collect(),
        });
    }
    ops
}

/// 要素 id の後の空気を満たす媒質を欄の文字 text にする操作（空は空気）。空気が無ければ置く。操作にできなければ None
fn medium_ops(p: &Project, id: &str, text: &str) -> Option<Vec<DocOp>> {
    let (air, at) = air_after(&p.blocks, id)?;
    let v = match crate::elem::air::medium_of_text(text) {
        Some(m) => serde_json::to_value(m).ok()?,
        None => Value::Null,
    };
    if air.is_none() && v.is_null() {
        return Some(Vec::new());
    }
    let mut f = Map::new();
    f.insert("medium".into(), v);
    let air_id = air.map_or("", Block::id);
    Some(vec![if air_id.is_empty() {
        DocOp::SetAir {
            after: Some(at.to_string()),
            fields: f,
        }
    } else {
        DocOp::SetBlock {
            block: air_id.to_string(),
            fields: f,
        }
    }])
}

/// 並び blocks の中の要素 id の群の道（外から内。BS の口の先では口の中の群だけ）
pub fn group_path(blocks: &[Block], id: &str) -> Option<Vec<String>> {
    path_in(blocks, id).map(|x| x.0)
}

/// [`group_path`] と、BS の口の先で見つけたか（口の外の群を付けない）
fn path_in(blocks: &[Block], id: &str) -> Option<(Vec<String>, bool)> {
    for b in blocks {
        if b.id() == id {
            return Some((Vec::new(), false));
        }
        match b {
            Block::Group { blocks: kids, .. } => {
                if let Some((mut g, port)) = path_in(kids, id) {
                    if !port {
                        g.insert(0, b.id().to_string());
                    }
                    return Some((g, port));
                }
            }
            Block::Splitter { spec, .. } => {
                for k in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    if let Some((g, _)) = path_in(k, id) {
                        return Some((g, true));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// 要素 1 つと後の空気（群を開いた並びの 1 つ）
struct Unit {
    block: Block,
    airs: Vec<Block>,
    path: Vec<String>,
}

/// 要素 id の群の道を path にする操作: 要素の入っている並び（最上位か BS の口の先）の群を開き、要素ごとの群の道で
/// 組み直す（続く同じ名前の要素が 1 つの群、同じ名前の群は最初の続きだけ。群の項目は名前で引き継ぐ。群の最後の
/// 要素の後の空気は群の後）。要素の名前と同じ名前は群にしない
pub fn regroup_ops(p: &Project, id: &str, path: &[String]) -> Result<Vec<DocOp>, String> {
    let mut elems = std::collections::BTreeSet::new();
    collect_elems(&p.blocks, &mut elems);
    let path: Vec<String> = path
        .iter()
        .filter(|g| !elems.contains(*g))
        .cloned()
        .collect();
    let mut q = p.clone();
    let mut gone = Vec::new();
    if !regroup_in(&mut q.blocks, id, &path, &mut gone) {
        return Err(crate::i18n::tr("The element can't be written back").to_string());
    }
    // 無くなった群の状態の値は書かない
    for s in &mut q.states {
        for g in &gone {
            s.set.remove(g);
        }
    }
    let q = crate::tree_move::keep_faces(p, &q)?;
    lensbench_project::doc_ops::diff(p, &q)
}

fn collect_elems(blocks: &[Block], out: &mut std::collections::BTreeSet<String>) {
    for b in blocks {
        match b {
            Block::Group { blocks: kids, .. } => collect_elems(kids, out),
            Block::Air { .. } => {}
            Block::Splitter { spec, .. } => {
                out.insert(b.id().to_string());
                for k in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    collect_elems(k, out);
                }
            }
            _ => {
                out.insert(b.id().to_string());
            }
        }
    }
}

/// 要素 id のある並び（群を開いて見る）を組み直す。gone は無くなった群の名前
fn regroup_in(blocks: &mut Vec<Block>, id: &str, path: &[String], gone: &mut Vec<String>) -> bool {
    if in_list(blocks, id) {
        let mut lead = Vec::new();
        let mut units = Vec::new();
        let mut heads = Vec::new();
        flatten(
            std::mem::take(blocks),
            &[],
            &mut lead,
            &mut units,
            &mut heads,
        );
        for u in &mut units {
            if u.block.id() == id {
                u.path = path.to_vec();
            }
        }
        let mut used = std::collections::BTreeSet::new();
        *blocks = lead;
        blocks.extend(build(units, 0, &heads, &mut used));
        gone.extend(
            heads
                .iter()
                .map(|h| h.id().to_string())
                .filter(|g| !used.contains(g)),
        );
        return true;
    }
    // BS の口の先（群の中の BS も）
    for b in blocks.iter_mut() {
        match b {
            Block::Splitter { spec, .. } => {
                for k in [&mut spec.ports.b, &mut spec.ports.c, &mut spec.ports.d] {
                    if regroup_in(k, id, path, gone) {
                        return true;
                    }
                }
            }
            Block::Group { blocks: kids, .. } => {
                if regroup_in(kids, id, path, gone) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// 並びの中（群の中も、BS の口の先は除く）に id のブロックがある
fn in_list(blocks: &[Block], id: &str) -> bool {
    blocks.iter().any(|b| {
        b.id() == id || matches!(b, Block::Group { blocks: kids, .. } if in_list(kids, id))
    })
}

fn flatten(
    blocks: Vec<Block>,
    path: &[String],
    lead: &mut Vec<Block>,
    units: &mut Vec<Unit>,
    heads: &mut Vec<Block>,
) {
    for b in blocks {
        match b {
            Block::Air { .. } => match units.last_mut() {
                Some(u) => u.airs.push(b),
                None => lead.push(b),
            },
            Block::Group {
                id,
                name,
                role,
                shift,
                blocks: kids,
                place,
                faces,
            } => {
                let mut p = path.to_vec();
                p.push(id.clone());
                heads.push(Block::Group {
                    id,
                    name,
                    role,
                    shift,
                    blocks: Vec::new(),
                    place,
                    faces,
                });
                flatten(kids, &p, lead, units, heads);
            }
            b => units.push(Unit {
                block: b,
                airs: Vec::new(),
                path: path.to_vec(),
            }),
        }
    }
}

/// 群の道の段 depth で、続く同じ名前の要素を群にする（同じ名前の群は最初の続きだけ）
fn build(
    units: Vec<Unit>,
    depth: usize,
    heads: &[Block],
    used: &mut std::collections::BTreeSet<String>,
) -> Vec<Block> {
    let mut out = Vec::new();
    let mut it = units.into_iter().peekable();
    while let Some(u) = it.next() {
        let Some(g) = u.path.get(depth).cloned() else {
            out.push(u.block);
            out.extend(u.airs);
            continue;
        };
        let mut run = vec![u];
        while let Some(x) = it.next_if(|x| x.path.get(depth) == Some(&g)) {
            run.push(x);
        }
        let mut inner = build(run, depth + 1, heads, used);
        if used.insert(g.clone()) {
            // 群の最後の要素の後の空気は群の後
            let mut tail = Vec::new();
            while matches!(inner.last(), Some(Block::Air { .. })) {
                tail.extend(inner.pop());
            }
            tail.reverse();
            let mut head = heads
                .iter()
                .find(|h| h.id() == g)
                .cloned()
                .unwrap_or_else(|| Block::Group {
                    id: g.clone(),
                    name: String::new(),
                    role: None,
                    shift: 0.0,
                    blocks: Vec::new(),
                    place: Default::default(),
                    faces: Default::default(),
                });
            if let Block::Group { blocks, .. } = &mut head {
                *blocks = inner;
            }
            out.push(head);
            out.extend(tail);
        } else {
            out.extend(inner);
        }
    }
    out
}

/// 要素 me の群の欄の補完の候補: ほかの要素の群の道（外の群だけのものも、`G1`・`G1/G2`）
pub fn group_choices(p: &Project, me: &str) -> Vec<String> {
    let mut ids = std::collections::BTreeSet::new();
    collect_elems(&p.blocks, &mut ids);
    let mut out: Vec<String> = Vec::new();
    for id in order(&p.blocks)
        .into_iter()
        .filter(|x| x != me && ids.contains(x))
    {
        let g = group_path(&p.blocks, &id).unwrap_or_default();
        for n in 1..=g.len() {
            let t = g[..n].join("/");
            if !out.contains(&t) {
                out.push(t);
            }
        }
    }
    out
}

/// 木の中のブロックの id（前から、群・BS の口の先も）
fn order(blocks: &[Block]) -> Vec<String> {
    let mut out = Vec::new();
    for b in blocks {
        out.push(b.id().to_string());
        match b {
            Block::Group { blocks: kids, .. } => out.extend(order(kids)),
            Block::Splitter { spec, .. } => {
                for k in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    out.extend(order(k));
                }
            }
            _ => {}
        }
    }
    out
}

/// 要素・群 `id` の名前を `to` に変える操作（状態・変数・機構部品など、名前で指す所も付いて行く）。同じ名前なら空、
/// 使えない名前なら理由の誤り
pub fn rename_ops(p: &Project, id: &str, to: &str) -> Result<Vec<DocOp>, String> {
    use crate::i18n::{tr, trf};
    let v = serde_json::to_value(p).map_err(|e| e.to_string())?;
    let ids = lensbench_project::refs::ids(&v);
    if id.is_empty() || !ids.contains(id) {
        return Err(trf("{} is not in the system", &[&id]));
    }
    let to = to.trim();
    if to == id {
        return Ok(Vec::new());
    }
    if to.is_empty() {
        return Err(tr("Enter a name").into());
    }
    if to.contains(['/', ':', '.']) {
        return Err(tr("A name can't contain / : or .").into());
    }
    // `2.t` は面 2 の値
    if to.bytes().all(|c| c.is_ascii_digit()) {
        return Err(tr("A name can't be only digits (that is a surface number)").into());
    }
    // id の無い空気は `L1_air` の名前で指される
    let air = |x: &String| x != id && lensbench_project::air_name(&ids, x) == to;
    if ids.contains(to) || ids.iter().any(air) {
        return Err(trf("{} is already used", &[&to]));
    }
    let op = DocOp::RenameBlock {
        block: id.to_owned(),
        to: to.to_owned(),
    };
    Ok(vec![op])
}
