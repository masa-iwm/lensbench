//! 動き（ズーム・フォーカス）のスライダーの目盛りと、文書ごとの動き・絞りの位置（[`Positions`]）。位置は文書を変えず、計算の側
//! （serve の `motion_at`）に当てる。選んだ位置と、計算の側に当たっている位置を別に持ち、違えば画面が当て直す

use std::collections::{BTreeMap, BTreeSet};

use lensbench_core::text::fmt_sig;
use lensbench_docedit::doc::Doc;
use lensbench_docedit::doc_edit::find_block;
use lensbench_docedit::runs::RunKind;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::doc_ops::DocOp;
use lensbench_project::motions::{Motion, MotionAxis, MotionPos, MotionRole, IRIS};
use lensbench_project::notices::Notice;
use lensbench_project::turn_edits::{turned_face, turned_ids};
use lensbench_project::value_at::{FaceAt, ValueAt};
use lensbench_project::{Project, SurfaceEdit};
use serde_json::{json, Map, Value};

use crate::iris::{self, Iris};
use crate::lens_data::Row;
use crate::run_set::names::{param_desc, Sys};
use crate::run_set::{placed, var_names};

/// 動きの位置（None は無限遠）
pub type At = Option<f64>;

/// 端から端までを再生する時間 [s]
pub const PLAY_SECS: f64 = 4.0;

/// つまみが状態の印に吸い付く幅（全体に対する割合）
const SNAP: f64 = 0.012;

/// 数 x を有効 n 桁に
fn round_sig(x: f64, n: i32) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    let d = 10f64.powi(n - 1 - x.abs().log10().floor() as i32);
    (x * d).round() / d
}

/// 動きの名前の見せ方。役の名前のままなら訳し、違えば名前を添える
pub fn title(m: &Motion) -> String {
    let (role, plain) = match m.role {
        MotionRole::Zoom => (tr("Zoom"), "zoom"),
        MotionRole::Focus => (tr("Focus"), "focus"),
    };
    match m.name == plain {
        true => role.to_string(),
        false => format!("{role} ({})", m.name),
    }
}

/// 位置の数の意味
pub fn axis_name(a: MotionAxis) -> &'static str {
    match a {
        MotionAxis::Efl => tr("Focal length"),
        MotionAxis::Pmag => tr("Paraxial magnification"),
        MotionAxis::ObjectDistance => tr("Object distance"),
        MotionAxis::Free => tr("Position"),
    }
}

/// どの位置でもないとき（[`Positions::placed`] が None）に、欄に出す字
pub const NOWHERE: &str = "–";

/// 位置の字（単位つき）
pub fn text(m: &Motion, at: At) -> String {
    match at {
        Some(x) => format!("{}{}", fmt_sig(x, 5), m.axis.unit()),
        None => "∞".into(),
    }
}

/// 割合 t（0 = 表の始め、1 = 終わり）の位置を、読みやすい桁に
pub fn at(m: &Motion, t: f64, digits: i32) -> At {
    let x = m.at_fraction(t)?;
    if t <= 0.0 || t >= 1.0 {
        return Some(x);
    }
    let r = round_sig(x, digits);
    Some(if m.fraction(Some(r)).is_some() { r } else { x })
}

/// 状態の印の割合と、位置・状態の名前（割合の順）
pub fn marks(m: &Motion) -> Vec<(f64, At, &str)> {
    let mut v: Vec<_> = (m.marks.iter())
        .filter_map(|k| Some((m.fraction(k.at)?, k.at, &*k.state)))
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

/// つまみを割合 t へ引いた位置。状態の印の近くでは印に吸い付く
pub fn pulled(m: &Motion, t: f64) -> At {
    let near = (marks(m).into_iter())
        .map(|k| ((k.0 - t).abs(), k.1))
        .filter(|k| k.0 <= SNAP)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    near.map_or_else(|| at(m, t, 4), |k| k.1)
}

/// つまみのキー
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Key {
    /// 全体に対する割合だけ動かす
    By(f64),
    /// 前（−1）・次（1）の印か端へ
    Mark(i32),
}

/// 位置 now から、キー k を n 回押した位置
pub fn keyed(m: &Motion, now: At, k: Key, n: i32) -> At {
    let mut t = m.fraction(now).unwrap_or(0.0);
    match k {
        Key::By(d) => at(m, t + d * f64::from(n), 5),
        Key::Mark(way) => {
            let mut stops = vec![(0.0, m.ends()[0])];
            stops.extend(marks(m).into_iter().map(|k| (k.0, k.1)));
            stops.push((1.0, m.ends()[1]));
            let mut to = now;
            for _ in 0..n {
                let next = match way > 0 {
                    true => stops.iter().find(|s| s.0 > t + 1e-9),
                    false => stops.iter().rev().find(|s| s.0 < t - 1e-9),
                };
                let Some(s) = next else { break };
                (t, to) = *s;
            }
            to
        }
    }
}

/// 端から端まで行って戻る再生の、始めの割合 from・向き back から secs 秒後の割合
pub fn played(from: f64, back: bool, secs: f64) -> f64 {
    // 行って戻る 1 周を 2 とした道のり
    let start = if back { 2.0 - from } else { from };
    let s = (start + secs / PLAY_SECS).rem_euclid(2.0);
    if s > 1.0 {
        2.0 - s
    } else {
        s
    }
}

/// 動きの位置が決めている量
#[derive(Debug, Clone, PartialEq)]
pub struct Moved {
    /// 動きの名前
    pub motion: String,
    /// 位置での値（物体距離の無限遠は None）
    pub value: At,
}

/// 動きの位置が決める値を変えられない理由
pub fn moved_reason() -> String {
    tr("The motion slider decides this value now. To change it, choose a state in the conditions bar or hide the motion sliders").into()
}

/// 動きの注意の文 t の中の量の名前（`d2.t`・`G2.shift`）を、画面の言葉にする
pub fn named(t: &str) -> String {
    let word = |w: &str| {
        let end = w.trim_end_matches([',', ')', '、', '）']);
        match end.ends_with(".t") || end.ends_with(".shift") {
            true => format!("{}{}", param_desc(end), &w[end.len()..]),
            false => w.to_string(),
        }
    };
    t.split(' ').map(word).collect::<Vec<_>>().join(" ")
}

/// 文書ごとの、動きと絞りの位置
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Positions {
    /// 選んだ F 値（None は開放）
    pub iris: Option<f64>,
    /// 選んだ動きの位置（動きの名前ごと。無ければ状態の値のまま）
    motions: BTreeMap<String, At>,
    /// 最後に動かした動き
    moved_last: Option<String>,
    /// 計算の側に当てている位置（最後の返事の `at`）
    held: Value,
    /// 計算の側に頼んだ位置
    pub sent: Value,
    /// 計算の側の絞りの様子。F 値の無いシステムでは None
    pub now: Option<Iris>,
    /// 当てたときの注意
    pub notes: Vec<String>,
    /// 位置の数と違う、当てた系の焦点距離・倍率（動きの名前ごと）
    actual: BTreeMap<String, f64>,
    /// 動きの位置が決めている量（量の住所ごと）
    moved: BTreeMap<String, Moved>,
    /// 前に見た状態
    state: Option<String>,
}

fn is_iris(k: &str) -> bool {
    k == IRIS
}

impl Positions {
    /// 計算の側に当てる位置（serve の `at`）
    pub fn at(&self) -> Value {
        let mut m: Map<String, Value> = (self.motions.iter())
            .map(|(k, v)| (k.clone(), json!(v)))
            .collect();
        if let Some(f) = self.iris {
            m.insert(IRIS.into(), json!(f));
        }
        Value::Object(m)
    }

    /// [`Positions::at`] を型の並びに
    pub fn list(&self) -> Vec<MotionPos> {
        lensbench_project::motions::from_json(&self.at()).unwrap_or_default()
    }

    /// 計算の側に当てている位置（まだ何も読んでいなければ空）
    fn held(&self) -> Value {
        match &self.held {
            Value::Object(_) => self.held.clone(),
            _ => json!({}),
        }
    }

    /// 計算の側に当てている位置を型の並びに
    pub fn held_list(&self) -> Vec<MotionPos> {
        lensbench_project::motions::from_json(&self.held).unwrap_or_default()
    }

    /// 選んだ位置を、まだ計算の側に頼んでいないか
    pub fn pending(&self) -> bool {
        self.at() != self.sent
    }

    /// 動きの位置を選んでいるか
    pub fn moving(&self) -> bool {
        !self.motions.is_empty()
    }

    /// 動き name を選んだ位置（選んでいなければ None）
    pub fn chosen(&self, name: &str) -> Option<At> {
        self.motions.get(name).copied()
    }

    /// 絞っていれば、当てている F 値
    pub fn stopped(&self) -> Option<f64> {
        self.iris.and(self.now.as_ref()).map(|i| i.f_number)
    }

    /// 今のシステムが動き m のどこにあるか: 選んだ位置か、状態 state の印。どちらも無ければ None（値は動きと関わりがない）
    pub fn placed(&self, m: &Motion, state: Option<&str>) -> Option<At> {
        (self.chosen(&m.name)).or_else(|| m.mark_of(state?))
    }

    /// 動き m のキー・再生の始まりの位置: [`Positions::placed`]、無ければ表の始め（画面はつまみを描かない）
    pub fn thumb(&self, m: &Motion, state: Option<&str>) -> At {
        self.placed(m, state).unwrap_or(m.ends()[0])
    }

    /// 動き name を位置 at にする。量がズームの位置で変わるフォーカスは、ズームの位置が決まっていなければ、表の始めに決める
    pub fn put(&mut self, p: &Project, state: Option<&str>, name: &str, at: At) {
        let Some(m) = p.motion(name) else { return };
        let over = m.over.as_ref().and_then(|o| p.motion(&o.motion));
        if let Some(z) = over.filter(|z| !self.motions.contains_key(&z.name)) {
            if state.and_then(|s| z.mark_of(s)).is_none() {
                let at = self.thumb(z, state);
                self.motions.insert(z.name.clone(), at);
            }
        }
        self.motions.insert(name.into(), at);
        self.moved_last = Some(name.into());
    }

    /// 図に薄く重ねる位置: 最後に動かした動きを両端に置き、ほかの動きは今の位置のまま（絞りは外形を変えないので入れない）。
    /// 動きを選んでいなければ空
    pub fn ends(&self, p: &Project) -> Vec<Vec<MotionPos>> {
        let name = (self.moved_last.as_ref()).filter(|n| self.motions.contains_key(*n));
        let m = name
            .or(self.motions.keys().next())
            .and_then(|n| p.motion(n));
        let Some(m) = m else {
            return Vec::new();
        };
        (m.ends().into_iter())
            .map(|at| {
                let mut all = self.motions.clone();
                all.insert(m.name.clone(), at);
                lensbench_project::motions::from_json(&json!(all)).unwrap_or_default()
            })
            .collect()
    }

    /// 動きの行の ⚠ の文: 位置を当てたときの注意と、文書の注意 `doc` のうち動きの物（状態の値が動きの表とずれた、など）
    pub fn bar_notes(&self, doc: &[Notice]) -> Vec<String> {
        let mut v = match self.moving() {
            true => self.notes.clone(),
            false => Vec::new(),
        };
        for n in doc.iter().filter(|n| n.kind == "motion") {
            let t = named(&lensbench_core::i18n::tr(&n.text));
            if !v.contains(&t) {
                v.push(t);
            }
        }
        v
    }

    /// 動きの位置を全部外す（状態の値に戻す）
    pub fn release(&mut self) {
        self.motions.clear();
    }

    /// 見ている状態が替わったら、動きの位置を外す。外したかを返す
    pub fn follow_state(&mut self, state: Option<&str>) -> bool {
        if self.state.as_deref() == state {
            return false;
        }
        self.state = state.map(str::to_string);
        let had = self.moving();
        self.release();
        had
    }

    /// 選んだ位置を当てられなかった（計算の側は前の位置のまま）: 前の位置に戻す
    pub fn refused(&mut self) {
        self.sent = self.held();
        self.take_held();
    }

    /// 選んだ位置を、計算の側に当てている位置にする
    fn take_held(&mut self) {
        let list = self.held_list();
        self.iris = list.iter().find(|p| is_iris(&p.name)).and_then(|p| p.at);
        self.motions = (list.into_iter())
            .filter(|p| !is_iris(&p.name))
            .map(|p| (p.name, p.at))
            .collect();
    }

    /// 計算の側の返事 v を読む
    pub fn read(&mut self, v: &Value) {
        self.now = Iris::read(v);
        self.held = v["at"].clone();
        self.sent = self.held();
        self.notes = (v["at_notes"].as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .map(|t| named(&lensbench_core::i18n::warning(t)))
            .collect();
        self.actual = (v["actual"].as_object().into_iter().flatten())
            .filter_map(|(k, x)| Some((k.clone(), x.as_f64()?)))
            .collect();
        self.moved = (v["moved"].as_object().into_iter().flatten())
            .map(|(k, x)| {
                let m = Moved {
                    motion: x["motion"].as_str().unwrap_or_default().into(),
                    value: x["value"].as_f64(),
                };
                (k.clone(), m)
            })
            .collect();
    }

    /// システムを読んだ返事 v。same は同じ文書 p の組み直し（違う文書なら位置を外す）、follower は写しの別の窓（位置は元の
    /// タブが決める）。計算の側が外した位置のうち、もう使えないものは外して理由を返す。使えるものは残り、画面が当て直す
    pub fn loaded(&mut self, v: &Value, p: &Project, same: bool, follower: bool) -> Option<String> {
        let had = std::mem::take(&mut self.sent);
        self.read(v);
        if follower {
            self.take_held();
            return None;
        }
        if !same {
            self.iris = None;
            self.release();
            self.state = None;
            return None;
        }
        let gone: Vec<String> = (had.as_object().into_iter().flatten())
            .filter(|(k, _)| self.held.get(k).is_none())
            .filter(|(k, at)| match is_iris(k) {
                true => self.now.is_none(),
                false => p
                    .motion(k)
                    .is_none_or(|m| m.fraction(at.as_f64()).is_none()),
            })
            .map(|(k, _)| k.clone())
            .collect();
        for k in &gone {
            if is_iris(k) {
                self.iris = None;
            }
        }
        // 動かしている間に消えた・表の範囲が変わった位置も外す
        self.motions
            .retain(|k, at| p.motion(k).is_some_and(|m| m.fraction(*at).is_some()));
        (!gone.is_empty() && !self.notes.is_empty()).then(|| self.notes.join(tr(", ")))
    }

    /// 量 name（`G2.shift`・`d12.t`・`object_distance`）を動きの位置が決めていれば、その様子
    pub fn moved(&self, name: &str) -> Option<&Moved> {
        self.moved.get(name)
    }

    /// 見るパラメータ name（文書 d・名前を引く系 sys・面の表の行 rows）を動きの位置が決めていれば、位置での値
    pub fn param(&self, name: &str, d: &Doc, sys: &Sys, rows: &[Row]) -> Option<f64> {
        let name = name.trim();
        if let Some(m) = self.moved(name) {
            return m.value;
        }
        if !self.moving() {
            return None;
        }
        // 文書に値のある名前は、住所がそのまま名前（上）。ほかは面の表の値
        if let Some((id, i)) = var_names::motion(name) {
            let k = match i {
                0 | 1 => format!("{id}.decenter/{i}"),
                2..=4 => format!("{id}.tilt/{}", i - 2),
                _ => return None,
            };
            return self.moved(&k)?.value;
        }
        if placed::get(d, name).is_some() {
            return None;
        }
        let n = var_names::to_system(sys, name).unwrap_or_else(|| name.to_string());
        let (j, k) = n.split_once('.')?;
        let r = rows.get(j.parse::<usize>().ok()?)?;
        if k == "t" && r.moved.contains_key("t") {
            return Some(r.shown().gap());
        }
        r.moved.get(k)?.as_f64()
    }

    /// 動きの位置が決めている量の全部
    pub fn all_moved(&self) -> &BTreeMap<String, Moved> {
        &self.moved
    }

    /// 印刷・書き出しの見出しに書く、当てている位置（名前と値）
    pub fn lines(&self, p: &Project) -> Vec<(String, String)> {
        self.words(p, |_, at| at)
    }

    /// [`Positions::lines`] の、動きの位置の数を of で直したもの
    fn words(&self, p: &Project, of: impl Fn(&Motion, At) -> At) -> Vec<(String, String)> {
        let list = lensbench_project::motions::from_json(&self.held).unwrap_or_default();
        let mut v: Vec<_> = (p.motions.iter())
            .filter_map(|m| {
                let at = list.iter().find(|x| x.name == m.name)?.at;
                Some((m.role, (title(m), text(m, of(m, at)))))
            })
            .collect();
        v.sort_by_key(|x| x.0);
        let iris = self.stopped().map(|f| (tr("Iris").into(), iris::label(f)));
        v.into_iter().map(|x| x.1).chain(iris).collect()
    }

    /// 計算の側に当てている位置があるか
    pub fn on(&self) -> bool {
        self.held.as_object().is_some_and(|m| !m.is_empty())
    }

    /// 当てている位置の 1 行（ズーム 50 mm・絞り F/5.6）。当てていなければ None
    pub fn summary(&self, p: &Project) -> Option<String> {
        let at: Vec<String> = (self.lines(p).into_iter())
            .map(|(n, v)| format!("{n} {v}"))
            .collect();
        (!at.is_empty()).then(|| at.join(tr(", ")))
    }

    /// 絞りを絞っているときの、カードの題の行の印と説明
    pub fn iris_mark(&self) -> Option<(String, String)> {
        let f = iris::label(self.stopped()?);
        let tip = trf(
            "Computed with the iris stopped down to {}. Fully open is the Iris slider's left end",
            &[&f],
        );
        Some((f, tip))
    }

    /// 文書を保存したときの、当てている位置が残らないことの知らせ（当てていなければ None）
    pub fn not_saved(&self, p: &Project) -> Option<String> {
        let at = self.summary(p)?;
        Some(trf(
            "The slider position ({}) is not saved: the file opens with the values of the document. To keep this position, press Add as a state and save again",
            &[&at],
        ))
    }

    /// 種類 kind の計算が、当てている位置を使わないことの知らせ（位置を当てていないか、位置を使う計算なら None）。
    /// params は計算の設定、state は見ている状態
    pub fn left_out(
        &self,
        p: &Project,
        kind: RunKind,
        params: &Value,
        state: Option<&str>,
    ) -> Option<String> {
        if kind.is_analysis() || kind == RunKind::Script {
            return None;
        }
        let at = self.summary(p)?;
        let listed = ["configs", "states"]
            .iter()
            .any(|k| params[*k].as_array().is_some_and(|v| !v.is_empty()));
        let one = matches!(kind, RunKind::Optimize | RunKind::Swap | RunKind::Tolerance);
        Some(match one && !listed {
            true => trf(
                "The slider position ({}) is not used: this runs with the values of the state {}. To work at this position, press Add as a state first",
                &[&at, &state.unwrap_or(tr("Base"))],
            ),
            false => trf(
                "The slider position ({}) is not used: this runs with the values of the states. To work at this position, press Add as a state first",
                &[&at],
            ),
        })
    }

    /// 今の位置を状態として足すときの名前（taken は使えない名前か）。焦点距離・倍率は、位置の数でなく当てた系の値で
    pub fn state_name(&self, p: &Project, taken: impl Fn(&str) -> bool) -> String {
        let words = self.words(p, |m, at| self.actual.get(&m.name).copied().or(at));
        let words: Vec<String> = words.into_iter().map(|x| x.1).collect();
        // 状態の名前に使えない字と空白は入れない
        let base: String = (words.join("_").chars())
            .filter(|c| !matches!(c, '/' | ' ' | '=' | ','))
            .collect();
        std::iter::once(base.clone())
            .chain((2..).map(|k| format!("{base} {k}")))
            .find(|n| !taken(n))
            .unwrap_or_default()
    }

    /// 状態 from（None は基本）の後に、当てている位置の値を持つ状態 name を足す操作。face は面の名前（`L1:0`）と値の名前から、
    /// 位置を当てた面の値（配列・開口の全体）
    pub fn state_ops(
        &self,
        p: &Project,
        from: Option<&str>,
        name: &str,
        face: &dyn Fn(&str, &str) -> Option<Value>,
    ) -> Result<Vec<DocOp>, String> {
        let base = match from {
            Some(s) => p.with_state(s).map_err(|e| e.to_string())?,
            None => p.clone(),
        };
        let mut blocks: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
        let mut system = Map::new();
        let mut edited = BTreeSet::new();
        for (k, m) in &self.moved {
            let v = json!(m.value);
            match k.parse::<ValueAt>()? {
                ValueAt::System(x) if x.system == "object_distance" => {
                    if v.is_null() && p.object_distance.is_some() {
                        return Err(tr("A state can't put the object at infinity while the base has an object distance").into());
                    }
                    system.insert(x.system, v);
                }
                ValueAt::System(x) => part(&base, &mut system, "", &x.system, v)?,
                ValueAt::Item(i) => {
                    let set = blocks.entry(i.block.clone()).or_default();
                    part(&base, set, &i.block, &i.item, v)?;
                }
                ValueAt::Face(f) => {
                    let set = blocks.entry(f.block.clone()).or_default();
                    edit(&base, set, &f, v, face)?;
                    edited.insert(f.block.clone());
                }
            }
        }
        // 上書きは、状態が向きを変えるブロックでも基本の向きで書く
        let turned = turned_ids(p, from);
        for id in edited.iter().filter(|id| turned.contains(*id)) {
            if let Some(list) = blocks.get_mut(id).and_then(|set| set.get_mut(EDITS)) {
                *list = turned_back(&base, id, list, face)?;
            }
        }
        let iris = self.iris.and(self.now.as_ref());
        let mut ops = iris::state_ops(p, (from, name), iris, system, |to| {
            // ピックアップの面も基本の向きの番号
            let mut to = to.clone();
            if let ValueAt::Face(f) = &mut to {
                if turned.contains(&f.block) {
                    let n = faces(&f.block, face);
                    f.surface = turned_face(&f.field, f.surface, n).unwrap_or(f.surface);
                }
            }
            self.moved.contains_key(&to.to_string())
        })?;
        ops.extend(blocks.into_iter().map(|(b, fields)| DocOp::SetState {
            state: name.into(),
            block: Some(b),
            fields,
            rows: None,
        }));
        Ok(ops)
    }
}

/// 項目の道 path（`shift`・`decenter/0`）の値 v を、項目の全体にして set に入れる。block は空ならシステムの値
fn part(
    base: &Project,
    set: &mut Map<String, Value>,
    block: &str,
    path: &str,
    v: Value,
) -> Result<(), String> {
    let Some((top, rest)) = path.split_once('/') else {
        set.insert(path.into(), v);
        return Ok(());
    };
    if !set.contains_key(top) {
        let whole = match block {
            "" => top.to_string(),
            b => format!("{b}.{top}"),
        };
        let now = lensbench_project::state_picks::value_of(base, &whole.parse()?);
        let now = now.map_err(|e| e.to_string())?;
        set.insert(top.into(), now.ok_or_else(|| format!("no value {whole}"))?);
    }
    let slot = set[top].pointer_mut(&format!("/{rest}"));
    *slot.ok_or_else(|| format!("no value {path}"))? = v;
    Ok(())
}

const EDITS: &str = "surface_edits";

/// 位置を当てた系の、ブロック id の面の数
fn faces(id: &str, face: &dyn Fn(&str, &str) -> Option<Value>) -> usize {
    (0..)
        .take_while(|i| face(&format!("{id}:{i}"), "k").is_some())
        .count()
}

/// 今の向きの番号と値で書いたブロック id の上書き list を、基本の向きに
fn turned_back(
    base: &Project,
    id: &str,
    list: &Value,
    face: &dyn Fn(&str, &str) -> Option<Value>,
) -> Result<Value, String> {
    let v: Vec<SurfaceEdit> = serde_json::from_value(list.clone()).map_err(|e| e.to_string())?;
    let b = find_block(&base.blocks, id);
    let n = faces(id, face);
    // 中身の面は基本の向きで数える
    let kinds = |i: usize, t| b?.written_kind(n.checked_sub(i + 1)?, t);
    let v = lensbench_project::turn_edits::turned_edits(&v, n, true, &kinds)?;
    serde_json::to_value(v).map_err(|e| e.to_string())
}

/// 面の値 v を、ブロックの面の上書きの全体に足して set に入れる（状態の上書きは基本の上書きと置き換わる）
fn edit(
    base: &Project,
    set: &mut Map<String, Value>,
    f: &FaceAt,
    v: Value,
    face: &dyn Fn(&str, &str) -> Option<Value>,
) -> Result<(), String> {
    if !set.contains_key(EDITS) {
        let b =
            find_block(&base.blocks, &f.block).ok_or_else(|| format!("no block {}", f.block))?;
        let mut b = b.clone();
        b.settle_edits(faces(&f.block, face))?;
        let b = serde_json::to_value(b).map_err(|e| e.to_string())?;
        set.insert(EDITS.into(), b.get(EDITS).cloned().unwrap_or(json!([])));
    }
    let name = format!("{}:{}", f.block, f.surface);
    let whole = |k: &str| face(&name, k).ok_or_else(|| format!("{name}.{k}: no value"));
    let (key, v) = match (&*f.field, f.index) {
        ("asph", Some(_)) => ("asph", whole("asph")?),
        ("aperture_max", _) => ("aperture", whole("aperture")?),
        (k, _) => (k, v),
    };
    let list = set[EDITS].as_array_mut().ok_or("surface_edits")?;
    let i = list.iter().position(|e| e["surface"] == f.surface);
    let i = i.unwrap_or_else(|| {
        list.push(json!({ "surface": f.surface, "set": {} }));
        list.len() - 1
    });
    // 曲率はどちらか一方で書く
    if let (true, Some(o)) = (key == "c", list[i]["set"].as_object_mut()) {
        o.remove("radius");
    }
    list[i]["set"][key] = v;
    Ok(())
}
