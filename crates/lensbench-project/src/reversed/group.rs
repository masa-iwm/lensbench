//! 文書の群を、同じ場所で前後に裏返す（[`crate::doc_ops::DocOp::ReverseGroup`]）。群に印は付けず、中のブロックの順と値を
//! 書き直す: 玉・品の `reversed`、偏心・傾き、面の上書き・ソルブ・絞りの面、それらを指す所（状態・ピックアップ・範囲・
//! 設計の変数・光束の `turn`）。群の前後の端の空気と、群そのものの置き方・移動は変えない。中身は、最初の面の頂点と
//! 最後の面の頂点の間で鏡像にする（端の要素が傾いていれば、回す中心が移る分だけ後ろの端の空気が変わる）

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::names::{Change, ReversedNames};
use super::reversed_surfaces;

use crate::model::block_id;
use crate::turn::tilted_axis;
use crate::turn_edits::{
    face_coefs, field_turn, keeps_numbers, kind_in, kind_of, mirror_aperture_value, negate,
    with_kept, Coefs, Terms,
};
pub(super) use crate::turn_edits::{face_to, kind_turn, mirror_aperture, Turn};
use crate::value_at::ValueAt;
use crate::{Block, FaceMods, ImportSource, LensSource, Place, Project};

/// 系を組んで分かる、ブロックの大きさ
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlockSize {
    /// 面の数（座標ブレークを除く）
    pub faces: usize,
    /// 最初の面から最後の面までの長さ [mm]
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub length: f64,
    /// 面ごとの、係数の並び（`asph`・Zernike の項）の読み方（光が当たる順）。どの面も冪の係数なら省く
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub coefs: Vec<Coefs>,
    /// 基本の面の上書きを除いた面の、係数の並びの読み方（`coefs` と同じなら省く）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_coefs: Option<Vec<Coefs>>,
    /// 面の上書きを除いた面の `asph` の値（光が当たる順・向き。種類だけを替える上書きのあるブロックだけ）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_asph: Vec<Vec<f64>>,
}

/// ブロックの大きさの表（id → 大きさ）
pub type Sizes = BTreeMap<String, BlockSize>;

/// 群 group の中のブロックと群の大きさ（[`reverse_group`] に渡す）。状態を当てず、中の OFF のブロックも置いて系を組む。
/// 経路の外で面の無いブロックは入らない
pub fn group_sizes(p: &Project, env: &crate::Env, group: &str) -> lensbench_core::Result<Sizes> {
    measure(p, env, group, None)
}

/// 状態 state の大きさ（[`group_sizes`]）
fn measure(
    p: &Project,
    env: &crate::Env,
    group: &str,
    state: Option<&str>,
) -> lensbench_core::Result<Sizes> {
    fn on(v: &mut [Block]) {
        for b in v {
            if let Some(p) = b.place_mut() {
                p.on = true;
            }
            if let Block::Group { blocks, .. } = b {
                on(blocks);
            }
        }
    }
    /// 並び v の、面の種類を替える上書きと、need のブロックの上書きを外す。あったか
    fn plain(v: &mut [Block], need: &BTreeSet<String>) -> bool {
        let mut any = false;
        for b in v {
            let kept = need.contains(block_id(b));
            if let Some(f) = b.faces_mut() {
                let typed = |e: &crate::SurfaceEdit| {
                    e.set.contains_key("action") || crate::surface_edit::type_in(&e.set).is_some()
                };
                if kept || f.surface_edits.iter().any(typed) {
                    f.surface_edits.clear();
                    any = true;
                }
            }
            if let Block::Group { blocks, .. } = b {
                any |= plain(blocks, need);
            }
        }
        any
    }
    let mut q = p.clone();
    let ids = match crate::find_block_mut(&mut q.blocks, group) {
        Some(b @ Block::Group { .. }) => {
            on(std::slice::from_mut(b));
            crate::refs::ids_in(&serde_json::to_value(&*b).unwrap_or_default())
        }
        _ => return Err(format!("no group {group}").into()),
    };
    let o = crate::ExpandOpts {
        state,
        ..crate::ExpandOpts::default()
    };
    let mut out = sizes_in(&crate::expand(&q, env, &o)?, &ids);
    // 状態の上書きの並びは基本の並びと置き換わるので、そこでは中身の面の読み方が要る
    // 種類だけを替える上書きは、中身の面の値も残す（[`with_kept`]）
    let need: BTreeSet<String> = (ids.iter())
        .filter(|id| edits_of(p, id).iter().any(|v| keeps_numbers(v)))
        .cloned()
        .collect();
    let typed = crate::find_block_mut(&mut q.blocks, group)
        .is_some_and(|b| plain(std::slice::from_mut(b), &need));
    if typed {
        let bare = crate::expand(&q, env, &o);
        let asph = bare.as_ref().map(source_asph);
        let bare = bare.as_ref().map(|e| sizes_in(e, &ids));
        for (id, x) in &mut out {
            if need.contains(id) {
                let a = asph.as_ref().map_err(|e| format!("{id}: {e}"))?;
                x.source_asph = a.get(id).cloned().unwrap_or_default();
            }
            let own = bare.as_ref().ok().and_then(|b| b.get(id));
            let own = own.map(|b| b.coefs.clone()).unwrap_or_default();
            x.source_coefs = (own != x.coefs).then_some(own);
        }
    }
    Ok(out)
}

/// ブロック id の、基本と状態の面の上書きの並び
fn edits_of(p: &Project, id: &str) -> Vec<Vec<crate::SurfaceEdit>> {
    let base = crate::doc_ops::find_block(&p.blocks, id)
        .and_then(Block::faces)
        .map(|f| f.surface_edits.clone());
    let states = (p.states.iter())
        .filter_map(|s| serde_json::from_value(s.set.get(id)?.get("surface_edits")?.clone()).ok());
    base.into_iter().chain(states).collect()
}

/// 展開した系 e の、ブロックごとの面の `asph` の値（光が当たる順・向き）
fn source_asph(e: &crate::Expansion) -> BTreeMap<String, Vec<Vec<f64>>> {
    let real = |j: &usize| !e.system.surfaces[*j].is_coord_break();
    (e.block_spans().into_iter())
        .filter_map(|s| {
            let [a, z] = *s.forward.first()?;
            let of = (a..=z).filter(real);
            Some((s.id, of.map(|j| face_coefs(&e.system, j).1).collect()))
        })
        .collect()
}

/// 展開した系 e の、ids のブロックの大きさ
fn sizes_in(e: &crate::Expansion, ids: &BTreeSet<String>) -> Sizes {
    let sf = &e.system.surfaces;
    e.block_spans()
        .into_iter()
        .filter(|s| ids.contains(&s.id))
        .filter_map(|s| {
            let [a, z] = *s.forward.first()?;
            let real: Vec<usize> = (a..=z).filter(|&j| !sf[j].is_coord_break()).collect();
            let (a, z) = (*real.first()?, *real.last()?);
            let mut coefs: Vec<Coefs> = (real.iter())
                .filter_map(|&j| kind_of(&sf[j], Terms::Shape))
                .collect();
            if coefs.iter().all(|c| *c == Coefs::Power) {
                coefs.clear();
            }
            let size = BlockSize {
                faces: real.len(),
                length: sf[a..z].iter().map(|x| x.t).sum(),
                coefs,
                source_coefs: None,
                source_asph: Vec::new(),
            };
            Some((s.id, size))
        })
        .collect()
}

/// 群 group を裏返す操作（[`crate::doc_ops::DocOp::ReverseGroup`]）。当てた文書の系が、基本と、前に組めた状態で組めることと、
/// チルトした要素の長さ（偏心と前後の間隔の補正に使う）がどの状態でも同じことを確かめる
pub fn reverse_group_op(
    p: &Project,
    env: &crate::Env,
    group: &str,
) -> lensbench_core::Result<crate::doc_ops::DocOp> {
    let sizes = group_sizes(p, env, group)?;
    let mut q = p.clone();
    let mut tilted = |id: &String| {
        let b = crate::find_block_mut(&mut q.blocks, id);
        b.is_some_and(|b| b.place().is_some_and(|p| p.tilt != [0.0; 3]))
    };
    let tilted: Vec<(&String, f64)> = (sizes.iter())
        .filter(|(id, _)| *id != group && tilted(id))
        .map(|(id, x)| (id, x.length))
        .collect();
    for s in p.states.iter().filter(|_| !tilted.is_empty()) {
        // 組めない状態は、下で前後を比べる
        let Ok(now) = measure(p, env, group, Some(&s.name)) else {
            continue;
        };
        let same = |id: &String, l: f64| now.get(id).is_none_or(|x| (x.length - l).abs() < 1e-12);
        if let Some((id, _)) = tilted.iter().find(|(id, l)| !same(id, *l)) {
            let name = &s.name;
            let why = format!("state {name} changes the length of the tilted block {id}");
            return Err(why.into());
        }
    }
    let op = crate::doc_ops::DocOp::ReverseGroup {
        group: group.to_string(),
        sizes,
    };
    let q = crate::doc_ops::apply(p, std::slice::from_ref(&op))?;
    let states = p.states.iter().map(|s| Some(s.name.as_str()));
    for state in std::iter::once(None).chain(states) {
        let o = crate::ExpandOpts {
            state,
            ..crate::ExpandOpts::default()
        };
        if let Err(e) = crate::expand(&q, env, &o) {
            if crate::expand(p, env, &o).is_ok() {
                return Err(format!("the group {group} can't be reversed: {e}").into());
            }
        }
    }
    Ok(op)
}

pub(super) type Res<T> = Result<T, String>;

/// 裏返すと符号の変わるブロックの項目（`decenter/0` など）
pub(super) fn odd_item(item: &str) -> bool {
    matches!(
        item,
        "decenter/0" | "dx" | "tilt/0" | "tilt/2" | "tx" | "tz" | "shift"
    )
}

/// 裏返す群の中のブロック 1 つ
struct Inner {
    /// 傾いたブロック（置き方の値が前後の間隔とつながる）
    tilted: bool,
    /// 位置を保つために直す偏心（[`moved_front`] の x・y）
    shift: [f64; 2],
    air: bool,
}

/// 状態が自分で持つ、裏返す前の面の上書きの並び（ブロックの id → 並び）
type Edits = BTreeMap<String, Vec<crate::SurfaceEdit>>;

struct Turner<'a> {
    /// 裏返す群の id（その置き方・移動は変えない）
    group: &'a str,
    sizes: &'a Sizes,
    inner: BTreeMap<String, Inner>,
    /// 空気 id → 足した厚さ
    airs: BTreeMap<String, f64>,
}

impl Turner<'_> {
    fn faces(&self, id: &str) -> Res<usize> {
        self.sizes
            .get(id)
            .map(|s| s.faces)
            .filter(|n| *n > 0)
            .ok_or_else(|| format!("the number of surfaces of {id} is not known"))
    }

    /// ブロック id の面 i（基本の上書きの後）の係数の並びの読み方（分からなければ None）
    fn coefs(&self, id: &str, i: usize) -> Option<Coefs> {
        self.sizes.get(id)?.coefs.get(i).copied()
    }

    /// ブロック id の面 i の、面の上書きを除いた中身の読み方（分からなければ None）
    fn source_coefs(&self, id: &str, i: usize) -> Option<Coefs> {
        let size = self.sizes.get(id)?;
        let list = size.source_coefs.as_ref().unwrap_or(&size.coefs);
        list.get(i).copied()
    }

    /// 上書きの並びが edits の状態での、ブロック id の面 i の読み方（自分の並びは基本の並びと置き換わる）
    fn coefs_in(&self, id: &str, i: usize, edits: &Edits) -> Option<Coefs> {
        match edits.get(id) {
            Some(list) => kind_in(list, i).or_else(|| self.source_coefs(id, i)),
            None => self.coefs(id, i),
        }
    }

    /// 上書きの並びが edits の状態で、値の住所 v が裏返す面の `asph` の並びの全部で、項ごとに符号の変わり方が違うなら、その読み方
    fn mixed(&self, v: &Value, edits: &Edits) -> Option<Coefs> {
        let id = v["block"]
            .as_str()
            .filter(|x| self.inner.contains_key(*x))?;
        let whole = v["field"] == "asph" && v["index"].is_null();
        let i = v["surface"].as_u64().unwrap_or_default() as usize;
        (self.coefs_in(id, i, edits))
            .filter(|c| whole && matches!(c, Coefs::Tilted | Coefs::Irregular))
    }

    /// 面の上書きの並び（JSON）を裏返す
    fn edits(&self, id: &str, v: &Value) -> Res<Value> {
        let list = v.as_array().map(Vec::as_slice).unwrap_or_default();
        if list.is_empty() {
            return Ok(v.clone());
        }
        let n = self.faces(id)?;
        let e = |e: String| format!("{id}: {e}");
        let list: Vec<crate::SurfaceEdit> =
            serde_json::from_value(v.clone()).map_err(|x| e(x.to_string()))?;
        let list = with_kept(&list, &|i| {
            let a = self.sizes.get(id)?.source_asph.get(i)?.clone();
            Some((Some(self.source_coefs(id, i).unwrap_or_default()), a))
        });
        let mut out: BTreeMap<usize, Map<String, Value>> = BTreeMap::new();
        for x in crate::turn_edits::turned_edits(&list, n, false, &|i, t| match t {
            Terms::Shape => self.source_coefs(id, i),
            _ => None,
        })
        .map_err(e)?
        {
            out.entry(x.surface).or_default().extend(x.set);
        }
        Ok(out
            .into_iter()
            .map(|(j, set)| json!({"surface": j, "set": set}))
            .collect())
    }

    /// 面の参照 r（own はその操作を持つブロック）が裏返すブロックの面なら、その番号を欄 what の扱い turn で直す。値の符号が
    /// 変わるなら true
    fn face_ref(&self, r: &mut Value, own: &str, (what, turn): (&str, Turn)) -> Res<bool> {
        let id = match &*r {
            Value::Object(o) => o["block"].as_str().unwrap_or_default().to_string(),
            _ => own.to_string(),
        };
        if !self.inner.contains_key(&id) {
            return Ok(false);
        }
        let n = self.faces(&id)?;
        let slot = match r {
            Value::Object(o) if o.get("coordbrk") == Some(&Value::Bool(true)) => {
                return Err(format!(
                    "a solve or a pickup names a coordinate break of {id}"
                ))
            }
            Value::Object(o) => o.entry("surface").or_insert(json!(0)),
            r => r,
        };
        let i = slot.as_u64().map(|i| i as usize);
        let j = i.and_then(|i| face_to(i, n, turn));
        let j = j.ok_or_else(|| format!("a solve or a pickup of {id} can't be reversed"))?;
        *slot = json!(j);
        let kind = i.and_then(|i| self.coefs(&id, i));
        Ok(kind_turn(what, kind) == Some(Turn::Odd))
    }

    /// ブロック own の面の操作（ソルブ・ピックアップ）の並びを直す
    fn ops(&self, own: &str, v: &mut Value) -> Res<()> {
        for o in v.as_array_mut().into_iter().flatten() {
            let kind = o["op"].as_str().unwrap_or_default().to_string();
            let what = o["what"].as_str().map(str::to_string);
            let no = || format!("a solve or a pickup ({kind}) of {own} can't be reversed");
            let turn = match kind.as_str() {
                "remove_solve" => field_turn(what.as_deref().unwrap_or("t")),
                "add_pickup" if o["from"].is_null() || o["from"] == o["what"] => {
                    what.as_deref().and_then(field_turn)
                }
                "remove_pickup" => what.as_deref().and_then(field_turn),
                _ => None,
            };
            let keys = ["surface", "dst", "src", "other"];
            let Some(turn) = turn else {
                // 直せない操作は、裏返すブロックに触れていなければそのまま
                let hit = keys.iter().any(|k| match &o[*k] {
                    Value::Null => false,
                    Value::Object(r) => (r.get("block").and_then(Value::as_str))
                        .is_some_and(|b| self.inner.contains_key(b)),
                    _ => self.inner.contains_key(own),
                });
                if hit {
                    return Err(no());
                }
                continue;
            };
            let mut moved = |k: &str| -> Res<bool> {
                match o.get_mut(k) {
                    Some(r) if !r.is_null() => {
                        self.face_ref(r, own, (what.as_deref().unwrap_or("t"), turn))
                    }
                    _ => Ok(false),
                }
            };
            moved("surface")?;
            let (dst, src) = (moved("dst")?, moved("src")?);
            if turn == Turn::Odd && kind == "add_pickup" {
                scale_pick(o, dst, src);
            }
        }
        Ok(())
    }

    /// ブロック id の項目の表 m（ブロックの JSON か、状態の `set`）の、面を指す欄を裏返す
    fn mods(&self, id: &str, m: &mut Map<String, Value>) -> Res<()> {
        if let Some(v) = m.get_mut("surface_edits") {
            *v = self.edits(id, v)?;
        }
        if let Some(i) = m.get("stop").and_then(Value::as_u64) {
            let n = self.faces(id)?;
            let j = face_to(i as usize, n, Turn::Same)
                .ok_or_else(|| format!("{id} has no surface {i}"))?;
            m.insert("stop".into(), json!(j));
        }
        Ok(())
    }

    /// 状態 name がブロック id に当てる値の表を直す
    fn state(&self, name: &str, id: &str, m: &mut Map<String, Value>) -> Res<()> {
        let b = &self.inner[id];
        self.mods(id, m)?;
        for (k, x) in m.iter_mut() {
            let no = || Err(format!("state {name} changes {k} of {id}"));
            match k.as_str() {
                "reversed" => *x = json!(!x.as_bool().unwrap_or_default()),
                "decenter" => {
                    let d = |i: usize| x[i].as_f64().unwrap_or_default();
                    *x = json!([0.0 - d(0) + b.shift[0], d(1) + b.shift[1]]);
                }
                "aperture" => *x = mirror_aperture_value(x)?,
                "shift" => *x = negate(x),
                "t" if b.air => {
                    if let (Some(d), Some(t)) = (self.airs.get(id), x.as_f64()) {
                        *x = json!(t + d);
                    }
                }
                "source" if !b.tilted => {}
                "surface_edits" | "surface_ops" | "stop" | "on" | "off" | "semi" | "medium"
                | "edge" | "set" | "reflectance" | "scatter" | "name" | "role" => {}
                _ => return no(),
            }
        }
        Ok(())
    }

    /// 値の住所 v（状態のピックアップの行）が裏返すブロックを指すなら直して、符号が変わるかを返す
    /// （edits は、値を読み書きする状態の上書きの並び）
    fn address(&self, v: &mut Value, edits: &Edits) -> Res<bool> {
        let Some(id) = v["block"].as_str().map(str::to_string) else {
            return Ok(false);
        };
        let Some(b) = self.inner.get(&id) else {
            return Ok(false);
        };
        if let Some(f) = v["field"].as_str().map(str::to_string) {
            let no = || format!("a pickup of {f} of {id} can't be reversed");
            let turn = field_turn(&f).ok_or_else(no)?;
            let i = v["surface"].as_u64().unwrap_or_default() as usize;
            v["surface"] = json!(face_to(i, self.faces(&id)?, turn).ok_or_else(no)?);
            let kind = self.coefs_in(&id, i, edits);
            let odd = match (v["index"].as_u64(), kind) {
                (Some(k), Some(c)) if f == "asph" => c.asph_odd(k as usize),
                // 並びの全部は、写す先と元が同じ読み方（[`turn_refs`]）なので、どちらも符号を変えなければ同じ
                (None, Some(Coefs::Tilted | Coefs::Irregular)) if f == "asph" => false,
                _ => turn == Turn::Odd,
            };
            return Ok(odd);
        }
        let item = v["item"].as_str().unwrap_or_default();
        let place = item.starts_with("decenter") || item.starts_with("tilt");
        // 群そのものの置き方・移動は変わらない
        if id == self.group && (place || item == "shift") {
            return Ok(false);
        }
        let whole = matches!(item, "decenter" | "tilt" | "stop" | "reversed" | "aperture")
            || item.starts_with("surface_")
            || item.starts_with("aperture/");
        if whole || (b.tilted && (place || item == "source")) || self.airs.contains_key(&id) {
            return Err(format!("a pickup of {item} of {id} can't be reversed"));
        }
        Ok(odd_item(item))
    }
}

/// ピックアップ（値 = 元 × scale + offset）を、先・元の符号が変わる（dst・src）ときに合わせる
fn scale_pick(o: &mut Value, dst: bool, src: bool) {
    if dst != src {
        let s = o["scale"].as_f64().unwrap_or(1.0);
        o["scale"] = json!(-s);
    }
    if dst {
        if let Some(x) = o.get("offset").and_then(Value::as_f64) {
            o["offset"] = json!(0.0 - x);
        }
    }
}

/// 長さ l のブロックを置き方 p で置いたものを y 軸のまわりに 180° 回したときの、新しい前面の頂点の、回した呼びの前面からの
/// ずれ [x, y, z]。傾きの中心が前面の頂点から後面の頂点に移る分（傾いていなければ 0、z は 0 以上）
fn moved_front(p: &Place, l: f64) -> [f64; 3] {
    if p.tilt == [0.0; 3] {
        return [0.0; 3];
    }
    let [x, y, z] = tilted_axis(p);
    [0.0 - l * x, l * y, l * (1.0 - z)]
}

fn mirror_place(p: &mut Place, shift: [f64; 2]) {
    p.decenter = [0.0 - p.decenter[0] + shift[0], p.decenter[1] + shift[1]];
    p.tilt = [0.0 - p.tilt[0], p.tilt[1], 0.0 - p.tilt[2]];
}

/// 裏返す並びに入れられないブロックの理由
fn refusal(b: &Block) -> Option<String> {
    let id = block_id(b);
    Some(match b {
        Block::Mirror { .. } => format!("{id} is a mirror"),
        Block::Splitter { .. } | Block::Join { .. } => format!("{id} is a beam splitter block"),
        Block::Prism { .. } | Block::Pass { .. } => format!("{id} is a prism block"),
        Block::Detector(_) => format!("{id} is a detector"),
        Block::Lens { at: Some(_), .. } => format!("{id} is placed in global coordinates (at)"),
        Block::Import {
            source: ImportSource::File(_),
            ..
        } => format!("{id} is an imported file"),
        Block::Group { place, .. } if place.tilt != [0.0; 3] => {
            format!("the group {id} in it is tilted")
        }
        _ => return None,
    })
}

/// ブロックの並び v を丸ごと裏返す（端の空気も）
fn turn_list(v: &[Block], t: &mut Turner) -> Res<Vec<Block>> {
    // (ブロック, 前の間隔に足す厚さ, 後の間隔に足す厚さ)
    let mut out: Vec<Block> = Vec::with_capacity(v.len());
    // 次のブロックの前に足す厚さ
    let mut carry = 0.0;
    for b in v.iter().rev() {
        let (b, dz) = turn_block(b, t)?;
        if let Block::Air { .. } = b {
            out.push(b);
            continue;
        }
        gap(&mut out, carry + dz, t);
        carry = -dz;
        out.push(b);
    }
    gap(&mut out, carry, t);
    Ok(out)
}

/// 群の中の並び v を、ブロックの種類・面の形だけで見て裏返せない理由（裏返せそうなら None。値を指す所は見ない）
pub fn group_refusal(v: &[Block]) -> Option<String> {
    if v.iter().all(|b| matches!(b, Block::Air { .. })) {
        return Some("it has no element".into());
    }
    v.iter().find_map(|b| {
        let own = refusal(b).or_else(|| turned_block(b).err());
        own.or_else(|| match b {
            Block::Group { blocks, .. } => group_refusal(blocks),
            _ => None,
        })
    })
}

/// 並びの最後の空気の厚さに d を足す（最後が空気でなければ空気を足す）
fn gap(out: &mut Vec<Block>, d: f64, t: &mut Turner) {
    if d == 0.0 {
        return;
    }
    if let Some(Block::Air { t: x, id, .. }) = out.last_mut() {
        *x += d;
        *t.airs.entry(id.clone()).or_default() += d;
        return;
    }
    out.push(Block::Air {
        id: String::new(),
        t: d,
        medium: None,
    });
}

/// ブロック 1 つを裏返す。返すのは裏返したブロックと、呼びの前面から新しい前面までの z のずれ
fn turn_block(b: &Block, t: &mut Turner) -> Res<(Block, f64)> {
    if let Some(why) = refusal(b) {
        return Err(why);
    }
    let id = block_id(b).to_string();
    let mut b = b.clone();
    let tilted = b.place().is_some_and(|p| p.tilt != [0.0; 3]);
    let front = match b.place() {
        Some(p) if tilted => {
            let l = if matches!(b, Block::Stop { .. }) {
                0.0
            } else {
                (t.sizes.get(&id))
                    .ok_or_else(|| format!("the length of the tilted block {id} is not known"))?
                    .length
            };
            moved_front(p, l)
        }
        _ => [0.0; 3],
    };
    let shift = [front[0], front[1]];
    let air = matches!(b, Block::Air { .. });
    if !id.is_empty() {
        t.inner.insert(id.clone(), Inner { tilted, shift, air });
    } else if b.faces().is_some_and(|f| *f != FaceMods::default()) {
        return Err(format!(
            "a {} block with surface edits has no id",
            b.type_name()
        ));
    }
    if let Block::Group { blocks, shift, .. } = &mut b {
        *blocks = turn_list(blocks, t)?;
        *shift = 0.0 - *shift;
    } else {
        b = turned_block(&b)?;
    }
    if let Some(p) = b.place_mut() {
        if p.moved() {
            mirror_place(p, shift);
        }
    }
    Ok((b, front[2]))
}

/// 中身（置き方・面を指す値のほか）を裏返したブロック。群はそのまま
fn turned_block(b: &Block) -> Res<Block> {
    let mut b = b.clone();
    let id = block_id(&b).to_string();
    match &mut b {
        Block::Lens {
            source, reversed, ..
        } => {
            if let LensSource::Surfaces { surfaces } = source {
                if !surfaces.iter().all(crate::spec_reversible) {
                    return Err(format!("{id} has a surface that can't be reversed"));
                }
            }
            *reversed = !*reversed;
        }
        Block::Import { reversed, .. } => *reversed = !*reversed,
        Block::Stop {
            aperture: Some(a), ..
        } => mirror_aperture(a)?,
        Block::Surfaces { surfaces, .. } => {
            *surfaces = reversed_surfaces(&id, surfaces)?;
        }
        _ => {}
    }
    Ok(b)
}

/// 要素 inner の後の、id の無い空気に、いまの名前（`L1_air`。[`crate::auto_air`] と同じ付け方）を id として書く。順が
/// 変わっても、名前で指す所（最適化の変数など）が同じ間隔を指すように。群のすぐ後の空気も、群の中の最後の要素の名前を持つ
fn name_airs(list: &mut Value, inner: &BTreeSet<String>, taken: &BTreeSet<String>) {
    let mut before: Option<String> = None;
    for b in list.as_array_mut().into_iter().flatten() {
        let bare = b["type"] == "air" && b["id"].as_str().unwrap_or_default().is_empty();
        if let Some(x) = before.filter(|x| bare && inner.contains(x)) {
            b["id"] = json!(crate::air_name(taken, &x));
        }
        for k in crate::BLOCK_LISTS {
            if let Some(sub) = b.pointer_mut(k) {
                name_airs(sub, inner, taken);
            }
        }
        before = owner(b);
    }
}

/// ブロック b の後の空気が属する要素（群なら、中の最後の要素）
fn owner(b: &Value) -> Option<String> {
    match b["type"].as_str()? {
        "air" | "splitter" => None,
        "group" => owner(b["blocks"].as_array()?.last()?),
        _ => (b["id"].as_str().filter(|x| !x.is_empty())).map(str::to_string),
    }
}

/// 文書の JSON v の群 id を裏返す（[`crate::doc_ops::DocOp::ReverseGroup`]）
pub(crate) fn reverse_group(v: &mut Value, group: &str, sizes: &Sizes) -> Res<ReversedNames> {
    let taken = crate::refs::ids(v);
    let ptr = pointer(&v["blocks"], group, "/blocks").ok_or_else(|| format!("no block {group}"))?;
    let inner = crate::refs::ids_in(v.pointer(&ptr).ok_or_else(|| format!("no block {group}"))?);
    name_airs(&mut v["blocks"], &inner, &taken);
    let at = v
        .pointer_mut(&ptr)
        .ok_or_else(|| format!("no block {group}"))?;
    if at["type"] != "group" {
        return Err(format!("block {group} is not a group"));
    }
    let blocks: Vec<Block> =
        serde_json::from_value(at["blocks"].clone()).map_err(|e| e.to_string())?;
    let air = |b: &Block| matches!(b, Block::Air { .. });
    let first = blocks.iter().position(|b| !air(b));
    let last = blocks.iter().rposition(|b| !air(b));
    let (Some(a), Some(z)) = (first, last) else {
        return Err("it has no element".into());
    };
    let mut t = Turner {
        group,
        sizes,
        inner: BTreeMap::new(),
        airs: BTreeMap::new(),
    };
    let mut out = blocks[..a].to_vec();
    let mut mid = turn_list(&blocks[a..=z], &mut t)?;
    let mut tail = blocks[z + 1..].to_vec();
    // 中身は、最初の面の頂点と最後の面の頂点の間で鏡像にする（どちらの頂点も動かない）。端の要素の傾きの分の間隔は、
    // 前の端には置かず、後ろの端にまとめる。前にも置くと、次の反転でそれが端の空気として残り、鏡像の面がずれて
    // 2 回で元に戻らない
    let mut rest = 0.0;
    if let Some(Block::Air { t: d, .. }) = mid.first() {
        rest += *d;
        mid.remove(0);
    }
    if let Some(Block::Air { t: d, .. }) = mid.last() {
        rest += *d;
        mid.pop();
    }
    let mut cleared = None;
    if rest != 0.0 {
        if let Some(Block::Air { t: x, id, .. }) = tail.first_mut() {
            *x += rest;
            *t.airs.entry(id.clone()).or_default() += rest;
            // 前の反転で出た間隔が、戻して無くなった
            if x.abs() < 1e-12 {
                cleared = Some((out.len() + mid.len(), id.clone()));
            }
        } else {
            let air = Block::Air {
                id: String::new(),
                t: rest,
                medium: None,
            };
            tail.insert(0, air);
        }
    }
    out.append(&mut mid);
    out.append(&mut tail);
    for id in t.airs.keys().filter(|x| !x.is_empty()) {
        t.inner.entry(id.clone()).or_insert(Inner {
            tilted: false,
            shift: [0.0; 2],
            air: true,
        });
    }
    // 群そのものは、面の番号だけが変わる
    let place = Inner {
        tilted: false,
        shift: [0.0; 2],
        air: false,
    };
    t.inner.insert(group.to_string(), place);
    at["blocks"] = serde_json::to_value(out).map_err(|e| e.to_string())?;
    ancestors(v, &ptr)?;
    turn_mods(&mut v["blocks"], &t)?;
    let names = names(group, &blocks[a..=z], &t);
    turn_refs(v, group, &t, &names)?;
    // 厚み 0 になった後ろの端の空気は、どこからも指されていなければ外す（指す所は [`crate::refs::forget`] が消す所）
    if let Some((k, id)) = cleared {
        let mut w = v.clone();
        let list = w.pointer_mut(&format!("{ptr}/blocks"));
        if let Some(list) = list.and_then(Value::as_array_mut) {
            list.remove(k);
        }
        let mut bare = w.clone();
        let kept = crate::refs::forget(&mut bare, &BTreeSet::from([id]));
        if kept.is_empty() && bare == w && crate::refs::dangling(&w) == crate::refs::dangling(v) {
            *v = w;
        }
    }
    Ok(names)
}

/// 文書 p の群 group を反転したときの、名前の直し方（反転できなければ None）
pub fn reversed_names(p: &Project, group: &str, sizes: &Sizes) -> Option<ReversedNames> {
    reverse_group(&mut serde_json::to_value(p).ok()?, group, sizes).ok()
}

/// 反転した並び v（もとの順）の、名前の直し方
fn names(group: &str, v: &[Block], t: &Turner) -> ReversedNames {
    /// 空気と群を除いた要素の並び（id の無い・OFF の要素は None）と、群の (id, 最初, 最後)
    fn flat(v: &[Block], out: &mut Vec<Option<String>>, sets: &mut Vec<(String, usize, usize)>) {
        for b in v {
            let id = block_id(b).to_string();
            match b {
                Block::Air { .. } => {}
                Block::Group { blocks, .. } => {
                    let a = out.len();
                    flat(blocks, out, sets);
                    if out.len() > a {
                        sets.push((id, a, out.len() - 1));
                    }
                }
                _ => {
                    let on = b.place().is_none_or(|p| p.on);
                    out.push(Some(id).filter(|x| on && !x.is_empty()));
                }
            }
        }
    }
    let (mut list, mut sets) = (Vec::new(), Vec::new());
    flat(v, &mut list, &mut sets);
    let n = list.len();
    let single = |(i, x): (usize, &Option<String>)| Some((x.clone()?, i, i));
    sets.extend(list.iter().enumerate().filter_map(single));
    let mut out = ReversedNames {
        group: group.to_string(),
        tilted: t.inner.values().any(|b| b.tilted),
        ..ReversedNames::default()
    };
    for (id, a, z) in sets.into_iter().filter(|x| !x.0.is_empty()) {
        if let Some(x) = &list[(z + 1) % n] {
            out.after.insert(id.clone(), x.clone());
        }
        if let Some(x) = &list[(a + n - 1) % n] {
            out.before.insert(id.clone(), x.clone());
        }
        if a == 0 {
            out.first.insert(id.clone());
        }
        if z + 1 == n {
            out.last.insert(id);
        }
    }
    out.first.insert(group.to_string());
    out.last.insert(group.to_string());
    for (id, b) in &t.inner {
        let faces = t.sizes.get(id).map_or(0, |x| x.faces);
        out.faces.insert(id.clone(), if b.air { 0 } else { faces });
        let coefs = t.sizes.get(id).map(|x| x.coefs.clone());
        if let Some(v) = coefs.filter(|v| !v.is_empty()) {
            out.coefs.insert(id.clone(), v);
        }
        if b.tilted {
            for (k, neg) in [(0, true), (1, false)] {
                let change = Change {
                    neg,
                    add: b.shift[k],
                };
                out.items
                    .insert((id.clone(), format!("decenter/{k}")), change);
            }
        }
        if let Some(add) = t.airs.get(id).copied() {
            let change = Change { neg: false, add };
            out.items.insert((id.clone(), "t".into()), change);
        }
    }
    out
}

/// id のブロックの JSON の道
fn pointer(v: &Value, id: &str, at: &str) -> Option<String> {
    for (i, b) in v.as_array()?.iter().enumerate() {
        let here = format!("{at}/{i}");
        if !id.is_empty() && b["id"] == id {
            return Some(here);
        }
        for k in crate::BLOCK_LISTS {
            if let Some(p) = (b.pointer(k)).and_then(|sub| pointer(sub, id, &format!("{here}{k}")))
            {
                return Some(p);
            }
        }
    }
    None
}

/// 群を持つ外の群が、面の番号で値を持てば誤り（外の群の中の番号が途中だけ変わる）
fn ancestors(v: &Value, ptr: &str) -> Res<()> {
    let mut at = ptr;
    while let Some((up, _)) = at.rsplit_once('/') {
        at = up;
        let Some(b) = v.pointer(up).filter(|b| b["type"] == "group") else {
            continue;
        };
        let id = b["id"].as_str().unwrap_or_default();
        let own = ["surface_edits", "surface_ops", "stop"];
        let used = own.iter().any(|k| !b[*k].is_null())
            || (v["states"].as_array().into_iter().flatten())
                .any(|s| own.iter().any(|k| !s["set"][id][*k].is_null()));
        let mut w = v.clone();
        let hit = std::cell::Cell::new(false);
        crate::refs::renumber_faces(&mut w, id, false, &|i| {
            hit.set(true);
            Some(i)
        })?;
        if used || hit.get() {
            return Err(format!("the group {id} around it names surfaces by number"));
        }
    }
    Ok(())
}

/// 並びの中のブロックの、面を指す欄とソルブ・ピックアップを直す
fn turn_mods(bs: &mut Value, t: &Turner) -> Res<()> {
    for b in bs.as_array_mut().into_iter().flatten() {
        let id = b["id"].as_str().unwrap_or_default().to_string();
        if let (true, Some(m)) = (t.inner.contains_key(&id), b.as_object_mut()) {
            t.mods(&id, m)?;
        }
        if let Some(o) = b.get_mut("surface_ops") {
            t.ops(&id, o)?;
        }
        for g in b
            .get_mut("groups")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if let Some(o) = g.get_mut("surface_ops") {
                t.ops("", o)?;
            }
        }
        for k in crate::BLOCK_LISTS {
            if let Some(sub) = b.pointer_mut(k) {
                turn_mods(sub, t)?;
            }
        }
    }
    Ok(())
}

/// ブロックの並びの外で、裏返すブロックを指す所を直す
fn turn_refs(v: &mut Value, group: &str, t: &Turner, names: &ReversedNames) -> Res<()> {
    let mut edits: BTreeMap<String, Edits> = BTreeMap::new();
    for st in crate::refs::arr_mut(v, "states") {
        let own = edits
            .entry(st["name"].as_str().unwrap_or_default().to_string())
            .or_default();
        for (id, m) in st["set"].as_object().into_iter().flatten() {
            if let Some(list) = m.get("surface_edits").filter(|x| !x.is_null()) {
                let list = serde_json::from_value(list.clone());
                own.insert(id.clone(), list.map_err(|e| format!("{id}: {e}"))?);
            }
        }
    }
    let none = Edits::new();
    for st in crate::refs::arr_mut(v, "states") {
        let name = st["name"].as_str().unwrap_or_default().to_string();
        let here = edits.get(&name).unwrap_or(&none);
        for p in crate::refs::arr_mut(st, "picks") {
            let own = p["src"].is_null();
            // 元の状態（空は基本）では、同じ面でも種類が違うことがある
            let from = (p["from"].as_str())
                .and_then(|n| edits.get(n))
                .unwrap_or(&none);
            let mut origin = p[if own { "to" } else { "src" }].clone();
            if t.mixed(&p["to"], here) != t.mixed(&origin, from) {
                let block = p["to"]["block"].as_str().unwrap_or_default();
                return Err(format!("a pickup of asph of {block} can't be reversed"));
            }
            let dst = t.address(&mut p["to"], here)?;
            let src = t.address(&mut origin, from)?;
            if !own {
                p["src"] = origin;
            }
            if own {
                if let Some(o) = p.as_object_mut() {
                    o.remove("src");
                }
            }
            scale_pick(p, dst, src);
        }
        for (id, m) in (st.get_mut("set").and_then(Value::as_object_mut))
            .into_iter()
            .flatten()
        {
            let Some(m) = m.as_object_mut() else { continue };
            if let Some(o) = m.get_mut("surface_ops") {
                t.ops(id, o)?;
            }
            if id == group {
                t.mods(id, m)?;
            } else if t.inner.contains_key(id) {
                t.state(&name, id, m)?;
            }
        }
    }
    for r in crate::refs::arr_mut(v, "ranges") {
        let Some(value) = r["value"].as_str().map(str::to_string) else {
            continue;
        };
        let (Some(x), Some(o)) = (names.param(&value), r.as_object_mut()) else {
            continue;
        };
        let (name, change) = x?;
        o.insert("value".into(), json!(name));
        change.range(o, "min", "max");
        change.field(o, "center");
    }
    reverse_motions(v, names, &t.inner)?;
    let sized = || (t.inner.keys()).filter_map(|id| Some((id, t.sizes.get(id)?.faces)));
    if let Some(d) = v.get_mut("design") {
        names.design(d)?;
    }
    // 光束の折り返し: 面は同じ面に付いて行く。全部が中の面なら、通る順も逆になる
    for b in crate::refs::arr_mut(v, "beams") {
        let Some(Value::Array(a)) = b.get_mut("turn") else {
            continue;
        };
        for x in a.iter_mut() {
            let Some((_, n)) = sized().find(|(id, _)| x["block"] == **id) else {
                continue;
            };
            let i = x["surface"].as_u64().unwrap_or_default() as usize;
            if let Some(j) = face_to(i, n, Turn::Same) {
                x["surface"] = json!(j);
            }
        }
        if a.iter()
            .all(|x| x["block"].as_str().is_some_and(|b| t.inner.contains_key(b)))
        {
            a.reverse();
        }
    }
    // ほかの面の参照（glrs・視野の条件・表の行の並び）。機構部品は、玉の反転と同じく置いた向きの番号のまま
    let mut rest = json!({});
    let keys = ["glrs", "fields", "gui"];
    for k in keys {
        if let Some(x) = v.get_mut(k) {
            rest[k] = x.take();
        }
    }
    rest["blocks"] = json!([]);
    let systems: Vec<Value> = crate::refs::arr_mut(v, "states")
        .map(|s| json!({"system": s.get_mut("system").map(Value::take).unwrap_or_default()}))
        .collect();
    rest["states"] = Value::Array(systems);
    for (id, n) in sized() {
        crate::refs::renumber_faces(&mut rest, id, false, &|i| face_to(i, n, Turn::Same))?;
    }
    for k in keys {
        if let (Some(slot), Some(x)) = (v.get_mut(k), rest.get_mut(k)) {
            *slot = x.take();
        }
    }
    for (s, r) in crate::refs::arr_mut(v, "states").zip(crate::refs::arr_mut(&mut rest, "states")) {
        if let Some(slot) = s.get_mut("system") {
            *slot = r["system"].take();
        }
    }
    Ok(())
}

/// 動き（`motions`）の量の住所と値を、反転の後の同じ物に直す。傾いた要素は、反転で傾きと長さに応じて偏心と前後の空気が変わる
/// （[`moved_front`]）。表の点ごとに違う直しは書けないので、中の要素 inner の傾き・傾いた要素の長さを動かす動きは断る
fn reverse_motions(
    v: &mut Value,
    names: &ReversedNames,
    inner: &BTreeMap<String, Inner>,
) -> Res<()> {
    let varies = |name: &str| {
        let (id, _) = names.inside(name)?;
        let b = inner.get(id).filter(|_| id != names.group)?;
        let what = match name.parse().ok()? {
            ValueAt::Item(i) if matches!(i.item.as_str(), "tilt/0" | "tilt/1") => "tilts",
            ValueAt::Item(i) if b.tilted && (i.item == "t" || i.item.starts_with("source")) => {
                "changes the length of"
            }
            ValueAt::Face(f) if b.tilted && f.field == "t" => "changes the length of",
            _ => return None,
        };
        Some((id.to_string(), what))
    };
    /// 数の並び（足す量の行の並びも）を直す
    fn turn(x: &mut Value, change: Change) {
        match x {
            Value::Array(a) => a.iter_mut().for_each(|y| turn(y, change)),
            x => *x = change.value(x),
        }
    }
    for m in crate::refs::arr_mut(v, "motions") {
        for k in ["values", "add"] {
            let Some(Value::Object(o)) = m.get_mut(k) else {
                continue;
            };
            for (name, mut x) in std::mem::take(o) {
                if let Some((id, what)) = varies(&name) {
                    let m = m["name"].as_str().unwrap_or_default();
                    return Err(match what {
                        "tilts" => format!("motion {m} tilts {id} in it"),
                        _ => format!("motion {m} changes the length of the tilted block {id}"),
                    });
                }
                let Some(r) = names.param(&name) else {
                    o.insert(name, x);
                    continue;
                };
                let (new, mut change) = r?;
                // 足す量は、符号だけが変わる
                if k == "add" {
                    change.add = 0.0;
                }
                turn(&mut x, change);
                o.insert(new, x);
            }
        }
    }
    Ok(())
}
