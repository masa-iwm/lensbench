//! 群を反転した後、設計の設定（最適化・公差・差し替え探索・ズーム）が、同じ物の同じ量を指し続けるように直す: 面・間隔の番号、
//! 符号の変わる量の範囲と目標、位置の変わる量の値。直し方の決まっていない設定は誤りにする（黙って別の量を見ない）。
//! 文書の `design` と、GUI の実行の表（文書に入らない）が同じ決まりを使う

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};

use crate::design::FocusVarRow;

use super::group::{face_to, kind_turn, odd_item, Res, Turn};
use crate::turn_edits::Coefs;

/// 値の変わり方: 符号を変えて（neg）、add を足す
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Change {
    pub neg: bool,
    pub add: f64,
}

impl Change {
    fn num(self, x: f64) -> f64 {
        (if self.neg { 0.0 - x } else { x }) + self.add
    }

    /// 数か、数の文字（空・数でない文字はそのまま）
    pub(super) fn value(self, v: &Value) -> Value {
        if self == Change::default() {
            return v.clone();
        }
        match v {
            Value::String(s) => json!(self.text(s)),
            v => v.as_f64().map_or_else(|| v.clone(), |x| json!(self.num(x))),
        }
    }

    fn text(self, s: &str) -> String {
        let t = s.trim();
        let Ok(x) = t.parse::<f64>() else {
            return s.to_string();
        };
        if self.add != 0.0 {
            return self.num(x).to_string();
        }
        // 書いた桁のまま符号だけ変える
        match t.strip_prefix('-') {
            _ if !self.neg || x == 0.0 => s.to_string(),
            Some(y) => y.to_string(),
            None => format!("-{}", t.trim_start_matches('+')),
        }
    }

    fn inverse(self) -> Change {
        let add = if self.neg { self.add } else { 0.0 - self.add };
        Change { add, ..self }
    }

    /// 下限 lo・上限 hi の欄を直す（符号が変われば入れ替える）
    pub(super) fn range(self, o: &mut Map<String, Value>, lo: &str, hi: &str) {
        if self == Change::default() {
            return;
        }
        let (a, b) = (o.remove(lo), o.remove(hi));
        let (a, b) = if self.neg { (b, a) } else { (a, b) };
        for (k, v) in [(lo, a), (hi, b)] {
            if let Some(v) = v {
                o.insert(k.into(), self.value(&v));
            }
        }
    }

    /// 欄 key の値を直す
    pub(super) fn field(self, o: &mut Map<String, Value>, key: &str) {
        if let Some(v) = o.get_mut(key) {
            *v = self.value(v);
        }
    }
}

/// 反転した群の中の物を指す名前の直し方
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReversedNames {
    /// 反転した群
    pub(super) group: String,
    /// 中の要素・群の面の数（空気は 0）
    pub(super) faces: BTreeMap<String, usize>,
    /// 中の要素・群の面ごとの、反転の前の並びの係数の読み方（どの面も冪の係数なら無い）
    pub(super) coefs: BTreeMap<String, Vec<Coefs>>,
    /// 中のブロックの項目（`decenter/0`・`t`）の値の変わり方。無い項目は [`odd_item`] のとおり
    pub(super) items: BTreeMap<(String, String), Change>,
    /// すぐ後ろの要素（最後の面の後の間隔は、反転の後にその要素の後ろになる。群の最後なら最初の要素）
    pub(super) after: BTreeMap<String, String>,
    /// すぐ前の要素（群の最初なら最後の要素）
    pub(super) before: BTreeMap<String, String>,
    /// 群の最初・最後の要素（で始まる・終わる群も）
    pub(super) first: BTreeSet<String>,
    pub(super) last: BTreeSet<String>,
    /// チルトした要素がある（前後の間隔の厚みが変わるので、要素をまたぐ和は同じにならない）
    pub(super) tilted: bool,
}

/// 面の後ろに付く字（`:back` など。無ければ空）と、パラメータの種類
struct FaceName<'a> {
    id: &'a str,
    face: usize,
    pass: &'a str,
    kind: &'a str,
}

/// 項の面の扱い
struct Rule {
    turn: Turn,
    neg: bool,
}

impl ReversedNames {
    /// もう 1 回反転する（元に戻す）ときの直し方
    pub fn inverse(&self) -> ReversedNames {
        ReversedNames {
            items: (self.items.iter())
                .map(|(k, c)| (k.clone(), c.inverse()))
                .collect(),
            coefs: (self.coefs.iter())
                .map(|(k, v)| (k.clone(), v.iter().rev().copied().collect()))
                .collect(),
            after: self.before.clone(),
            before: self.after.clone(),
            first: self.last.clone(),
            last: self.first.clone(),
            ..self.clone()
        }
    }

    /// 名前 s が中のブロックを指すなら、その id と残り
    pub fn inside<'a>(&'a self, s: &'a str) -> Option<(&'a str, &'a str)> {
        let s = s.trim();
        (self.faces.keys())
            .filter_map(|id| {
                let rest = s.strip_prefix(id.as_str())?;
                // 数字だけの id の `7.t` は系の面の番号の名前
                let number = id.bytes().all(|b| b.is_ascii_digit());
                let hit = match rest.bytes().next() {
                    None | Some(b':' | b'/') => true,
                    Some(b'.') => !number,
                    _ => false,
                };
                hit.then_some((id.as_str(), rest))
            })
            .max_by_key(|x| x.0.len())
    }

    fn no(&self, s: &str) -> String {
        format!("the setting of {} can't be reversed", s.trim())
    }

    /// 面 f の後の間隔・その媒質を指す名前の、反転の後の id と番号
    fn gap(&self, f: &FaceName) -> Option<(String, usize)> {
        let n = self.faces[f.id];
        match f.pass {
            "" if f.face + 1 < n => Some((f.id.into(), n - 2 - f.face)),
            // チルトした要素の前後の間隔は、反転で厚みも変わる
            "" if self.tilted => None,
            // 反転した群の最後の面の後は、群の外との間なので同じ所
            "" if f.id == self.group && f.face + 1 == n => Some((f.id.into(), f.face)),
            "" if f.face + 1 == n => {
                let to = self.after.get(f.id)?;
                Some((to.clone(), self.faces.get(to)?.checked_sub(1)?))
            }
            // 戻りの光は番号の大きい方から小さい方へ進む
            ":back" if (1..n).contains(&f.face) => Some((f.id.into(), n - f.face)),
            _ => None,
        }
    }

    /// 面の名前 s（`L1:0`・`L1:0:back`・`L1:0.c`）。中の面でなければ None
    fn face_name<'a>(&'a self, s: &'a str) -> Option<Res<FaceName<'a>>> {
        let (id, rest) = self.inside(s)?;
        let read = || {
            let f = rest.strip_prefix(':')?;
            let (at, kind) = f.split_once('.').unwrap_or((f, ""));
            let (i, pass) = at.split_at(at.find(':').unwrap_or(at.len()));
            let face = i.parse().ok().filter(|i| *i < self.faces[id])?;
            Some(FaceName {
                id,
                face,
                pass,
                kind,
            })
        };
        Some(read().ok_or_else(|| self.no(s)))
    }

    /// 面の名前を、欄の扱い turn で直す
    fn turned(&self, f: &FaceName, turn: Turn) -> Option<(String, usize)> {
        match turn {
            Turn::Gap => self.gap(f),
            _ => Some((f.id.into(), face_to(f.face, self.faces[f.id], turn)?)),
        }
    }

    /// 面だけを指す名前 s を、欄の扱い turn で直す（中の面でなければ None）
    fn face(&self, s: &str, turn: Turn) -> Option<Res<String>> {
        let f = match self.face_name(s)? {
            Ok(f) if f.kind.is_empty() => f,
            Ok(_) => return Some(Err(self.no(s))),
            Err(e) => return Some(Err(e)),
        };
        let to = self.turned(&f, turn).ok_or_else(|| self.no(s));
        Some(to.map(|(id, j)| format!("{id}:{j}{}", f.pass)))
    }

    /// 面だけを指す名前 s（光線の当たる面など、面と一緒に動く物）を直す
    pub fn surface(&self, s: &str) -> Option<Res<String>> {
        self.face(s, Turn::Same)
    }

    /// 変数・パラメータの名前 s（`L1:0.c`・`L1.shift`、範囲つきの `L1:0.c=-0.1:0.1`、id だけ）の、反転の後の名前と値の
    /// 変わり方（範囲は直してある）。中のブロックを指さなければ None
    pub fn param(&self, s: &str) -> Option<Res<(String, Change)>> {
        let (name, range) = match s.split_once('=') {
            Some((a, r)) => (a.trim(), Some(r)),
            None => (s.trim(), None),
        };
        let (id, rest) = self.inside(name)?;
        let read = || -> Option<(String, Change)> {
            let (to, change) = if rest.is_empty() {
                (name.to_string(), Change::default())
            } else if let Some(item) = rest.strip_prefix('.') {
                (name.to_string(), self.item(id, item)?)
            } else {
                let f = self.face_name(name)?.ok()?;
                let turn = match f.kind {
                    "" => Turn::Same,
                    k => {
                        let coefs = self.coefs.get(id).and_then(|v| v.get(f.face));
                        kind_turn(&k.to_ascii_lowercase(), coefs.copied())?
                    }
                };
                let (id, j) = self.turned(&f, turn)?;
                let dot = if f.kind.is_empty() { "" } else { "." };
                let neg = turn == Turn::Odd;
                let name = format!("{id}:{j}{}{dot}{}", f.pass, f.kind);
                (name, Change { neg, add: 0.0 })
            };
            let Some(r) = range else {
                return Some((to, change));
            };
            let (lo, hi) = r.split_once(':')?;
            let (lo, hi) = if change.neg { (hi, lo) } else { (lo, hi) };
            let (lo, hi) = (change.text(lo), change.text(hi));
            Some((format!("{to}={lo}:{hi}"), change))
        };
        Some(read().ok_or_else(|| self.no(s)))
    }

    /// ブロック id の項目 item の値の変わり方（書き直せない項目は None）
    fn item(&self, id: &str, item: &str) -> Option<Change> {
        if id == self.group {
            return Some(Change::default());
        }
        let known = matches!(
            item,
            "t" | "shift" | "semi" | "dx" | "dy" | "tx" | "ty" | "tz"
        ) || item.starts_with("decenter/")
            || item.starts_with("tilt/");
        let own = (self.items.get(&(id.into(), item.into()))).copied();
        let plain = Change {
            neg: odd_item(item),
            add: 0.0,
        };
        known.then(|| own.unwrap_or(plain))
    }

    /// 変数 1 つ: 名前の文字（範囲つきも）か、名前（`name`・`param`）と範囲（`min`・`max`、`lo`・`hi`）の表
    pub fn var(&self, v: &mut Value) -> Res<()> {
        match v {
            Value::String(s) => {
                if let Some(x) = self.param(s) {
                    *s = x?.0;
                }
            }
            Value::Object(o) => {
                for k in ["name", "param"] {
                    let hit = o.get(k).and_then(Value::as_str);
                    if let Some(x) = hit.and_then(|s| self.param(s)) {
                        let (name, change) = x?;
                        o.insert(k.into(), json!(name));
                        change.range(o, "min", "max");
                        change.range(o, "lo", "hi");
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// 出発点の表 {変数の名前: 値}
    pub fn start(&self, o: &mut Map<String, Value>) -> Res<()> {
        for (k, v) in std::mem::take(o) {
            let (k, v) = match self.param(&k) {
                Some(x) => {
                    let (name, change) = x?;
                    (name, change.value(&v))
                }
                None => (k, v),
            };
            o.insert(k, v);
        }
        Ok(())
    }

    /// 個別の公差 1 つ（`param`（カンマ区切りも）・`params`、`lo`・`hi`、`scale`（並びかカンマ区切り））
    pub fn tolerance(&self, o: &mut Map<String, Value>) -> Res<()> {
        let mut signs: Vec<bool> = Vec::new();
        let mut one = |s: &str| -> Res<String> {
            let x = self.param(s).transpose()?;
            signs.push(x.as_ref().is_some_and(|x| x.1.neg));
            Ok(x.map_or_else(|| s.to_string(), |x| x.0))
        };
        if let Some(Value::String(s)) = o.get_mut("param") {
            let parts: Res<Vec<String>> = s.split(',').map(&mut one).collect();
            *s = parts?.join(",");
        }
        for x in (o.get_mut("params").and_then(Value::as_array_mut))
            .into_iter()
            .flatten()
        {
            if let Value::String(s) = x {
                *s = one(s)?;
            }
        }
        // 比のずれは、値と一緒に符号が変わる
        let relative = o.get("relative").and_then(Value::as_bool) == Some(true);
        if relative || !signs.contains(&true) {
            return Ok(());
        }
        let neg = Change {
            neg: true,
            add: 0.0,
        };
        if !signs.contains(&false) {
            neg.range(o, "lo", "hi");
            return Ok(());
        }
        // 符号の変わる物と変わらない物に同じずれを与えるので、掛ける数の側で合わせる
        let text = matches!(o.get("scale"), Some(Value::String(s)) if !s.trim().is_empty());
        let mut scale: Vec<Value> = match o.get("scale") {
            Some(Value::Array(a)) => a.clone(),
            Some(Value::String(s)) if text => s.split(',').map(|x| json!(x.trim())).collect(),
            _ => Vec::new(),
        };
        let word = o.contains_key("scale") && !matches!(o["scale"], Value::Array(_));
        scale.resize(signs.len(), if word { json!("1") } else { json!(1.0) });
        for (x, odd) in scale.iter_mut().zip(&signs) {
            if *odd {
                *x = neg.value(x);
            }
        }
        let new = if word {
            let parts: Vec<&str> = scale.iter().filter_map(Value::as_str).collect();
            json!(parts.join(","))
        } else {
            Value::Array(scale)
        };
        o.insert("scale".into(), new);
        Ok(())
    }

    /// 評価関数の項 1 つ
    pub fn term(&self, o: &mut Map<String, Value>) -> Res<()> {
        self.term_in(o, false)
    }

    /// inner なら、ほかの項の中の項（符号の変わる値は、外の計算が変わるので誤り）
    fn term_in(&self, o: &mut Map<String, Value>, inner: bool) -> Res<()> {
        let ty = o.get("type").and_then(Value::as_str).unwrap_or_default();
        let ty = ty.to_string();
        match ty.as_str() {
            "plugin" => return Ok(()),
            "calc" | "spread" => {
                for v in o.values_mut() {
                    let list = match v {
                        Value::Array(a) => a.as_mut_slice(),
                        v => std::slice::from_mut(v),
                    };
                    for x in list.iter_mut().filter_map(Value::as_object_mut) {
                        self.term_in(x, true)?;
                    }
                }
                return Ok(());
            }
            "param" => {
                let name = o.get("name").and_then(Value::as_str).unwrap_or_default();
                let Some(x) = self.param(name) else {
                    return Ok(());
                };
                let no = self.no(name);
                let (name, change) = x?;
                if inner && change != Change::default() {
                    return Err(no);
                }
                o.insert("name".into(), json!(name));
                change.field(o, "target");
                change.range(o, "min", "max");
                return Ok(());
            }
            _ => {}
        }
        let (from, to) = match ty.as_str() {
            "cardinal" => ("from", "to"),
            _ => ("surf", "to"),
        };
        let text = |o: &Map<String, Value>, k: &str| match o.get(k) {
            Some(Value::String(s)) => s.trim().to_string(),
            Some(Value::Number(n)) => n.to_string(),
            _ => String::new(),
        };
        let (a, b) = (text(o, from), text(o, to));
        if self.inside(&a).is_none() && self.inside(&b).is_none() {
            return Ok(());
        }
        let no = || {
            let name = if self.inside(&a).is_some() { &a } else { &b };
            format!("the {ty} term of {name} can't be reversed")
        };
        let rule = rule(&ty, o).ok_or_else(no)?;
        if inner && rule.neg {
            return Err(no());
        }
        if b.is_empty() {
            let new = self.face(&a, rule.turn).ok_or_else(no)??;
            o.insert(from.into(), json!(new));
        } else {
            let (new_a, new_b) = self.span(&a, &b, rule.turn).ok_or_else(no)?;
            o.insert(from.into(), json!(new_a));
            o.insert(to.into(), json!(new_b));
        }
        // 面の上の点と測る向きは、x が反対になる
        let neg = Change {
            neg: true,
            add: 0.0,
        };
        if ty == "surface" {
            neg.field(o, "x");
        }
        if let Some(Value::String(s)) = o.get_mut("axis") {
            let flip = match s.as_str() {
                "+x" => "-x",
                "-x" => "+x",
                _ => "",
            };
            if !flip.is_empty() {
                *s = flip.into();
            }
        }
        if rule.neg {
            neg.field(o, "target");
            neg.range(o, "min", "max");
            let q = o.get("q").and_then(Value::as_str);
            let swap = match (ty.as_str(), q) {
                ("local_curv", Some("min")) => Some("max"),
                ("local_curv", Some("max")) => Some("min"),
                _ => None,
            };
            if let Some(q) = swap {
                o.insert("q".into(), json!(q));
            }
        }
        Ok(())
    }

    /// 面 a から b までの範囲（両端が中にあり、続いたまま反転する物だけ）
    fn span(&self, a: &str, b: &str, turn: Turn) -> Option<(String, String)> {
        let (x, y) = (self.face_name(a)?.ok()?, self.face_name(b)?.ok()?);
        let gap = turn == Turn::Gap;
        let end = |f: &FaceName| gap && f.face + 1 == self.faces[f.id];
        let across = x.id != y.id;
        // 群の最後の面の後の間隔は動かないので、それを入れた範囲は続かない
        let split = end(&y) && self.last.contains(y.id);
        if !x.pass.is_empty() || !y.pass.is_empty() || split || (gap && across && self.tilted) {
            return None;
        }
        let new = |s: &str| self.face(s, turn)?.ok();
        Some((new(b)?, new(a)?))
    }

    /// 文書の設計の設定 d（`design`）を直す
    pub(super) fn design(&self, d: &mut Value) -> Res<()> {
        let Some(o) = d.as_object_mut() else {
            return Ok(());
        };
        for (k, v) in o.iter_mut() {
            match k.as_str() {
                "analyses" | "report" => self.plain(v)?,
                "focus_curve" => {
                    if let Some(rows) = v.get_mut("vars") {
                        self.saved_ratios(rows);
                    }
                    self.settings(v, "")?;
                }
                _ => self.settings(v, "")?,
            }
        }
        Ok(())
    }

    /// 文書のフォーカスカーブの設定の、動かす量の並び v の比を直す（[`Self::ratios`]）
    fn saved_ratios(&self, v: &mut Value) {
        let Ok(mut rows) = serde_json::from_value::<Vec<FocusVarRow>>(v.clone()) else {
            return;
        };
        if self.ratios(&mut rows) {
            for (x, r) in v.as_array_mut().into_iter().flatten().zip(rows) {
                if !r.ratio.is_empty() {
                    x["ratio"] = r.ratio.into();
                }
            }
        }
    }

    /// フォーカスカーブの動かす量 rows の比: 比は最初の量の動きに対するものなので、その量と最初の量の片方だけ符号が変われば
    /// 比の符号を変える。変わったか。名前を直す前の並びに使う
    pub fn ratios(&self, rows: &mut [FocusVarRow]) -> bool {
        let odd = |r: &FocusVarRow| matches!(self.param(&r.name), Some(Ok((_, c))) if c.neg);
        let Some(lead) = rows.iter().find(|r| r.is_solved()).map(odd) else {
            return false;
        };
        let neg = Change {
            neg: true,
            add: 0.0,
        };
        let mut done = false;
        for r in rows.iter_mut().filter(|r| !r.is_solved()) {
            if odd(r) != lead {
                let new = neg.text(&r.ratio);
                done |= new != r.ratio;
                r.ratio = new;
            }
        }
        done
    }

    /// 解析の引数など、名前だけを持つ設定（グラフの軸の項は [`Self::term`]）
    fn plain(&self, v: &mut Value) -> Res<()> {
        let list = match v {
            Value::Object(o) => o,
            Value::Array(a) => return a.iter_mut().try_for_each(|x| self.plain(x)),
            _ => return Ok(()),
        };
        for (k, x) in list.iter_mut() {
            match x {
                Value::Object(o) if o.get("type").is_some_and(Value::is_string) && k == "term" => {
                    self.term(o)?;
                }
                Value::Object(_) => self.plain(x)?,
                Value::Array(a) if a.iter().any(Value::is_object) => self.plain(x)?,
                x => {
                    let bad = std::cell::RefCell::new(None);
                    let mut one = json!({ k.as_str(): x.take() });
                    crate::var_refs::map_names(&mut one, &|s| match self.param(s)? {
                        Ok(x) => Some(Some(x.0)),
                        Err(e) => {
                            bad.borrow_mut().get_or_insert(e);
                            None
                        }
                    });
                    *x = one[k.as_str()].take();
                    if let Some(e) = bad.into_inner() {
                        return Err(e);
                    }
                }
            }
        }
        Ok(())
    }

    /// 欄 key の下の設定 v
    fn settings(&self, v: &mut Value, key: &str) -> Res<()> {
        let var = matches!(key, "vars" | "state_vars" | "compensators");
        match v {
            Value::Array(a) => a.iter_mut().try_for_each(|x| self.settings(x, key)),
            v if var => self.var(v),
            Value::Object(o) => match key {
                "terms" => self.term(o),
                "tols" => self.tolerance(o),
                "starts" => self.start(o),
                "lenses" => {
                    let space = |t: &Value| !t["space"].is_null();
                    match o.iter().find(|(k, t)| self.inside(k).is_some() && space(t)) {
                        Some((k, _)) => Err(self.no(&format!("{k} space"))),
                        None => Ok(()),
                    }
                }
                _ => {
                    for (k, x) in o.iter_mut() {
                        match (key, k.as_str(), x) {
                            ("glass", "surfaces", x) => self.list(x, true)?,
                            ("best_asphere", "surfaces", x) => self.list(x, false)?,
                            (_, k, x) => self.settings(x, k)?,
                        }
                    }
                    Ok(())
                }
            },
            _ => Ok(()),
        }
    }

    fn list(&self, v: &mut Value, glass: bool) -> Res<()> {
        for x in v.as_array_mut().into_iter().flatten() {
            if let Value::String(s) = x {
                *s = self.listed(s, glass)?;
            }
        }
        Ok(())
    }

    /// 探索の面の並びの 1 つ（glass ならガラスの置き換え＝面の後の媒質、そうでなければ非球面の探索＝面）
    pub fn listed(&self, s: &str, glass: bool) -> Res<String> {
        let turn = if glass { Turn::Gap } else { Turn::Same };
        self.face(s, turn).unwrap_or_else(|| Ok(s.to_string()))
    }
}

/// 種類 ty の項 o の面の扱い（反転した後の書き方の決まっていない項は None）
fn rule(ty: &str, o: &Map<String, Value>) -> Option<Rule> {
    let q = o.get("q").and_then(Value::as_str).unwrap_or_default();
    let (turn, neg) = match (ty, q) {
        ("thickness" | "volume", _) => (Turn::Gap, false),
        ("semi" | "seidel" | "ray", _) | ("cardinal", "efl") => (Turn::Same, false),
        ("local_curv", "min" | "max") | ("bfs", "curv" | "radius") => (Turn::Same, true),
        ("local_curv", "inflection") => (Turn::Same, false),
        ("surface", "curv" | "sag" | "sagy") => (Turn::Same, true),
        ("surface", "conic" | "diam" | "mech_diam" | "semi" | "power") => (Turn::Same, false),
        ("surface", "thick" | "index" | "nd" | "vd" | "dpgf" | "cost" | "tce") => {
            (Turn::Gap, false)
        }
        _ => return None,
    };
    Some(Rule { turn, neg })
}
