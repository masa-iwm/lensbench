//! 組み直しを待つ間の面の表の値。行は最後に組んだ系のものなので、そのままでは、打った値が
//! 組み直すまで表に出ず、消えたように見える（続けて打つ・すぐ元に戻すと、前の値のまま待たせる）。打った値と前の値を
//! 当て先と一緒に覚えておき、今の文書がその値なら行に重ねて出す。元に戻した・やり直した後も、文書で決まる

use std::rc::Rc;

use lensbench_docedit::face_edit::FaceWrite;
use lensbench_docedit::gui_view::GuiView;
use lensbench_project::doc_ops::DocOp;
use lensbench_project::Project;
use serde_json::{json, Map, Value};

use super::{face_value, Row};

/// 面の表で打った値（か、その前の値）
#[derive(Clone)]
struct Typed {
    j: usize,
    key: String,
    /// 行の値（面の上書きの JSON の形）
    value: Value,
    /// 文書での当て先
    writes: Vec<FaceWrite>,
    /// 打ったときの要素の id（経路に沿った並び）と行の数。変わっていれば行の番号が合わない
    ids: Rc<[String]>,
    rows: usize,
}

/// 1 つのセルで覚える値の数（動かし続ける値で増え続けないように。追いついたら空になる）
const KEEP: usize = 16;

/// 面の上書きの並び v（順によらない形で）
fn sorted(v: &Value) -> Value {
    let mut v = v.clone();
    v.sort_all_objects();
    if let Value::Array(a) = &mut v {
        a.sort_by_cached_key(Value::to_string);
    }
    v
}

/// 行がまだ追いついていない、打った値
#[derive(Default)]
pub struct TypedRows {
    all: Vec<Typed>,
    /// 今の文書の値になっているもの（文書の版と、all の番号）
    now: Option<(u64, Vec<usize>)>,
    /// まとめて打つ間（[`super::Act::Batch`]）の、打つ前の行。セルごとに重ね直さない
    base: Option<Vec<Row>>,
}

impl TypedRows {
    /// 行が今の文書に追いついた
    pub fn clear(&mut self) {
        *self = TypedRows::default();
    }

    /// 覚えた値が無い（重ねるものが無い）
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// 続けて打つ値をまとめる: 前の値は、始めの行（今の表に出ている行）base から読む。None でまとめ終わり
    pub fn batch(&mut self, base: Option<Vec<Row>>) {
        self.base = base;
    }

    /// まとめて打つ間の、打つ前の行
    pub fn base(&self) -> Option<&[Row]> {
        self.base.as_deref()
    }

    /// 面 j の行の値 cells（列・値・文書での当て先）を覚える。ids は要素の id（経路に沿った並び）、rows は行の数
    pub fn push(
        &mut self,
        j: usize,
        ids: &[String],
        rows: usize,
        cells: Vec<(String, Value, Vec<FaceWrite>)>,
    ) {
        // 分け直し・系の値（物体距離など）の当て先は、文書がその値かを確かめられない
        let plain = |w: &FaceWrite| {
            matches!(
                w,
                FaceWrite::Face { .. } | FaceWrite::Gap { .. } | FaceWrite::BackGap { .. }
            )
        };
        self.now = None;
        let last = self.all.last().map(|x| x.ids.clone());
        let ids = last.filter(|x| **x == *ids).unwrap_or_else(|| ids.into());
        for (key, value, writes) in cells {
            if !shown(&key) || writes.is_empty() || !writes.iter().all(plain) {
                continue;
            }
            // 同じ値は 1 つだけ（続けて動かす値で増やさない）
            self.all
                .retain(|x| x.j != j || x.key != key || x.value != value || x.ids != ids);
            let same = |x: &Typed| x.j == j && x.key == key;
            if self.all.iter().filter(|x| same(x)).count() >= KEEP {
                if let Some(i) = self.all.iter().position(same) {
                    self.all.remove(i);
                }
            }
            self.all.push(Typed {
                j,
                key,
                value,
                writes,
                ids: ids.clone(),
                rows,
            });
        }
    }

    /// 組んだ系の行 rows に、文書 doc（版 rev、見せ方 view）の値になっている覚えた値を重ねたもの。重ねる値が無ければ
    /// None（行のまま）。ids は経路に沿った要素の id（版が進んだときだけ呼ぶ）
    pub fn over(
        &mut self,
        rows: &[Row],
        rev: u64,
        doc: &Project,
        view: &GuiView,
        ids: impl FnOnce() -> Vec<String>,
    ) -> Option<Vec<Row>> {
        let all = &self.all;
        if all.is_empty() {
            return None;
        }
        if self.now.as_ref().is_none_or(|n| n.0 != rev) {
            let ids = ids();
            let on = view.on_path(doc);
            // 文書の値は 1 つなので、列ごとに新しい方から 1 つ見つければよい
            let mut live: Vec<usize> = Vec::new();
            for (i, x) in all.iter().enumerate().rev() {
                let found = live
                    .iter()
                    .any(|&n| (all[n].j, &all[n].key) == (x.j, &x.key));
                if !found && *x.ids == *ids && holds(x, &on, doc, view.state.as_deref()) {
                    live.push(i);
                }
            }
            self.now = Some((rev, live));
        }
        let live = &self.now.as_ref()?.1;
        let mut rows = rows.to_vec();
        for x in live.iter().map(|&i| &all[i]) {
            if x.rows == rows.len() {
                put(&mut rows[x.j], &x.key, &x.value);
            }
        }
        (!live.is_empty()).then_some(rows)
    }
}

/// 行 row で打つ値 fields のうち、前の値も覚える列とその前の値
pub fn typed_before(row: &Row, fields: &Map<String, Value>) -> Vec<(String, Value)> {
    let keys = fields.keys().filter(|k| shown(k));
    keys.filter_map(|k| Some((k.clone(), value_of(row, k)?)))
        .collect()
}

/// 表に重ねる値か（行の並び・ほかの行の値を変えない列）
fn shown(key: &str) -> bool {
    matches!(
        key,
        "comment" | "r" | "t" | "k" | "semi" | "mech" | "chip" | "material" | "coating"
    )
}

/// 値 v を行 r の列 key に置く（自動など、値の分からないものは置かない）
fn put(r: &mut Row, key: &str, v: &Value) {
    let num = match v {
        Value::Object(o) => match o.get("$f").and_then(Value::as_str) {
            Some("inf") => Some(f64::INFINITY),
            Some("-inf") => Some(f64::NEG_INFINITY),
            _ => None,
        },
        v => v.as_f64(),
    };
    match (key, num, v.as_str()) {
        ("comment", _, Some(s)) => r.comment = s.into(),
        ("material", _, Some(s)) => r.material = s.into(),
        ("coating", _, Some(s)) => r.coating = s.into(),
        ("r", Some(x), _) => r.r = if x == 0.0 { f64::INFINITY } else { x },
        ("t", Some(x), _) => r.t = x,
        ("k", Some(x), _) => r.k = x,
        ("chip", Some(x), _) => r.chip = x,
        ("semi", Some(x), _) => (r.semi, r.semi_auto) = (x, false),
        ("mech", Some(x), _) => (r.mech, r.mech_auto) = (x, false),
        _ => {}
    }
}

/// 行 r の列 key の今の値（自動は値にしない）
fn value_of(r: &Row, key: &str) -> Option<Value> {
    match key {
        "semi" if r.semi_auto => None,
        "mech" if r.mech_auto => None,
        "mech" => Some(json!(r.mech)),
        "chip" => Some(json!(r.chip)),
        _ => face_value(r, key),
    }
}

/// 今の文書 t（on は経路の木だけにしたもの、state は今の状態）が、覚えた値 x になっている（同じ値を当てても変わらない）
fn holds(x: &Typed, on: &Project, t: &Project, state: Option<&str>) -> bool {
    let ops = lensbench_docedit::doc_edit::face_ops(on, &x.ids, state, &x.writes);
    let Some(Ok(ops)) = ops else {
        return false;
    };
    ops.iter().all(|op| match op {
        // 面の上書きは書き直すと後ろへ移るので、並びの順は見ない
        DocOp::SetBlock { block, fields } => {
            let b = lensbench_docedit::doc_edit::find_block(&t.blocks, block);
            let b = serde_json::to_value(b).unwrap_or_default();
            fields.iter().all(|(k, v)| match k.as_str() {
                "surface_edits" => sorted(&b[k]) == sorted(v),
                _ => b[k] == *v,
            })
        }
        op => lensbench_project::doc_ops::apply(t, std::slice::from_ref(op)).is_ok_and(|p| p == *t),
    })
}
