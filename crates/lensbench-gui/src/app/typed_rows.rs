//! 組み直しを待つ間の面の表の値。行（[`SysCopy::ld_rows`]）は最後に組んだ系のものなので、そのままでは、打った値が
//! 組み直すまで表に出ず、消えたように見える（続けて打つ・すぐ元に戻すと、前の値のまま待たせる）。打った値と前の値を
//! 当て先と一緒に覚えておき、今の文書がその値なら行に重ねて出す。元に戻した・やり直した後も、文書で決まる

use super::*;
use lensbench_docedit::face_edit::FaceWrite;
use lensbench_project::doc_ops::DocOp;
use std::rc::Rc;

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
pub(super) struct TypedRows {
    all: Vec<Typed>,
    /// 今の文書の値になっているもの（文書の版と、all の番号）
    now: Option<(u64, Vec<usize>)>,
    /// まとめて打つ間（[`lens_data::Act::Batch`]）の、打つ前の行。セルごとに重ね直さない
    base: Option<Vec<lens_data::Row>>,
}

impl TypedRows {
    /// 行が今の文書に追いついた
    pub(super) fn clear(&mut self) {
        *self = TypedRows::default();
    }
}

/// 表に重ねる値か（行の並び・ほかの行の値を変えない列）
fn shown(key: &str) -> bool {
    matches!(
        key,
        "comment" | "r" | "t" | "k" | "semi" | "mech" | "chip" | "material" | "coating"
    )
}

/// 値 v を行 r の列 key に置く（自動など、値の分からないものは置かない）
fn put(r: &mut lens_data::Row, key: &str, v: &Value) {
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
fn value_of(r: &lens_data::Row, key: &str) -> Option<Value> {
    match key {
        "semi" if r.semi_auto => None,
        "mech" if r.mech_auto => None,
        "mech" => Some(json!(r.mech)),
        "chip" => Some(json!(r.chip)),
        _ => ld_combo::face_value(r, key),
    }
}

impl Core {
    /// 続けて打つ値をまとめる: 前の値は、始めの行（今の表に出ている行）から読む
    pub(super) fn typed_batch(&mut self, on: bool) {
        self.d.sys.typed.base = on.then(|| {
            let rows = self.rows_now();
            rows.unwrap_or_else(|| self.d.sys.ld_rows.clone())
        });
    }

    /// 面 j の行で打つ値 fields のうち、前の値も覚える列とその前の値（今の表に出ている値）
    pub(super) fn typed_before(
        &mut self,
        j: usize,
        fields: &Map<String, Value>,
    ) -> Vec<(String, Value)> {
        let now = match &self.d.sys.typed.base {
            Some(_) => None,
            None => self.rows_now(),
        };
        let sys = &self.d.sys;
        let rows = now.as_ref().or(sys.typed.base.as_ref());
        let Some(row) = rows.unwrap_or(&sys.ld_rows).get(j) else {
            return Vec::new();
        };
        let keys = fields.keys().filter(|k| shown(k));
        keys.filter_map(|k| Some((k.clone(), value_of(row, k)?)))
            .collect()
    }

    /// 面 j の行の値（列・値・文書での当て先）を覚える。ids は要素の id（経路に沿った並び）
    pub(super) fn typed(
        &mut self,
        j: usize,
        ids: &[String],
        cells: Vec<(String, Value, Vec<FaceWrite>)>,
    ) {
        // 分け直し・系の値（物体距離など）の当て先は、文書がその値かを確かめられない
        let plain = |w: &FaceWrite| {
            matches!(
                w,
                FaceWrite::Face { .. } | FaceWrite::Gap { .. } | FaceWrite::BackGap { .. }
            )
        };
        let rows = self.d.sys.ld_rows.len();
        let sys = &mut self.d.sys.typed;
        sys.now = None;
        let last = sys.all.last().map(|x| x.ids.clone());
        let ids = last.filter(|x| **x == *ids).unwrap_or_else(|| ids.into());
        for (key, value, writes) in cells {
            if !shown(&key) || writes.is_empty() || !writes.iter().all(plain) {
                continue;
            }
            // 同じ値は 1 つだけ（続けて動かす値で増やさない）
            sys.all
                .retain(|x| x.j != j || x.key != key || x.value != value || x.ids != ids);
            let same = |x: &Typed| x.j == j && x.key == key;
            if sys.all.iter().filter(|x| same(x)).count() >= KEEP {
                if let Some(i) = sys.all.iter().position(same) {
                    sys.all.remove(i);
                }
            }
            sys.all.push(Typed {
                j,
                key,
                value,
                writes,
                ids: ids.clone(),
                rows,
            });
        }
    }

    /// 今の文書が、覚えた値 x になっている（同じ値を当てても変わらない）
    fn holds(&self, x: &Typed, on: &lensbench_project::Project) -> bool {
        let state = self.d.doc.gui_view().state.as_deref();
        let ops = lensbench_docedit::doc_edit::face_ops(on, &x.ids, state, &x.writes);
        let Some(Ok(ops)) = ops else {
            return false;
        };
        let t = self.d.doc.truth_ref();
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
            op => lensbench_project::doc_ops::apply(t, std::slice::from_ref(op))
                .is_ok_and(|p| p == *t),
        })
    }

    /// 面の表に出す行: 行がまだ追いついていない値を重ねたもの。重ねる値が無ければ None（行のまま）
    pub(super) fn rows_now(&mut self) -> Option<Vec<lens_data::Row>> {
        if self.d.sys.typed.all.is_empty() {
            return None;
        }
        self.d.doc.sync();
        let rev = self.d.doc.rev;
        if self.d.sys.typed.now.as_ref().is_none_or(|n| n.0 != rev) {
            let ids = self.d.doc.view().span_ids();
            let on = self.d.doc.gui_view().on_path(self.d.doc.truth_ref());
            let all = &self.d.sys.typed.all;
            // 文書の値は 1 つなので、列ごとに新しい方から 1 つ見つければよい
            let mut live: Vec<usize> = Vec::new();
            for (i, x) in all.iter().enumerate().rev() {
                let found = live
                    .iter()
                    .any(|&n| (all[n].j, &all[n].key) == (x.j, &x.key));
                if !found && *x.ids == *ids && self.holds(x, &on) {
                    live.push(i);
                }
            }
            self.d.sys.typed.now = Some((rev, live));
        }
        let sys = &self.d.sys;
        let live = &sys.typed.now.as_ref()?.1;
        let mut rows = sys.ld_rows.clone();
        for x in live.iter().map(|&i| &sys.typed.all[i]) {
            if x.rows == rows.len() {
                put(&mut rows[x.j], &x.key, &x.value);
            }
        }
        (!live.is_empty()).then_some(rows)
    }
}
