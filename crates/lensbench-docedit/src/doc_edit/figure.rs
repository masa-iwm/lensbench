//! 面の誤差の変更を、基本と状態のどちらに書くか。大きさの決め方・単位を替えるときは、どの状態の大きさも変えない

use super::*;
use crate::face_error::Written;

/// 状態 n（None は基本）の要素 id の面 rel の、文書に書いてある面の誤差
fn written(p: &Project, n: Option<&str>, (id, rel): (&str, usize)) -> Option<Written> {
    let set = n.and_then(|n| p.states.iter().find(|s| s.name == n)?.set.get(id));
    let Some(set) = set else {
        return Some(Written::of(find_block(&p.blocks, id)?, rel));
    };
    let mut fields = set.clone();
    fields.retain(|k, _| {
        matches!(
            k.as_str(),
            "source" | "surface" | "surfaces" | "vendor" | "part" | "reversed" | "surface_edits"
        )
    });
    let shown = DocOp::SetBlock {
        block: id.to_string(),
        fields,
    };
    let shown = lensbench_project::doc_ops::apply(p, &[shown]).ok()?;
    Some(Written::of(find_block(&shown.blocks, id)?, rel))
}

/// 面の誤差の大きさの決め方か単位を替えた後も、大きさを残す状態
pub(super) struct KeptSize {
    id: String,
    state: String,
    /// 状態での面の番号
    rel: usize,
    was: Written,
}

impl KeptSize {
    /// 文書 p（変更の後）で大きさが変わっていれば、戻す操作
    fn ops(&self, p: &Project) -> Option<Result<Vec<DocOp>, String>> {
        let now = written(p, Some(&self.state), (&self.id, self.rel))?;
        if now.sized_as(&self.was) {
            return Some(Ok(Vec::new()));
        }
        let (field, x) = match now.back_to(&self.was) {
            Ok(x) => x,
            Err(e) => return Some(Err(self.why(&e))),
        };
        crate::elem::state_face_ops(p, &self.state, &self.id, self.rel, field, Some(x)).map(Ok)
    }

    fn why(&self, e: &str) -> String {
        crate::i18n::trf(
            "The size in state {} can't be converted: {}",
            &[&self.state, &e],
        )
    }
}

/// 状態 state で見ている要素 id の面 rel の誤差の、基本での面の番号。上書きの番号はどの向きでも同じで、面の行の誤差は、
/// 反対向きの状態では反対の端から数えた番号になる
fn base_face(p: &Project, state: Option<&str>, (id, rel): (&str, usize)) -> Option<usize> {
    let b = find_block(&p.blocks, id)?;
    let by_edit = (b.edits().iter()).any(|e| e.surface == rel && is_figure(&e.field));
    let n = b.lens_rows().len();
    Some(match !by_edit && turned_in(p, state, id) {
        true => n.checked_sub(rel + 1).unwrap_or(rel),
        false => rel,
    })
}

/// 要素 id の面 rel の面の誤差の値 v（書いた項目だけ）を書く: 状態 state が自分の値を持つ項目は状態に、ほかは基本に。誤差を外す・
/// 大きさと倍率を入れ替える変更では、要らなくなった値をどの状態からも外す。大きさの決め方と単位は基本に 1 つだけなので、
/// 替えるときは、自分の大きさを持つ状態と基本の数を換算する（状態の分は、呼ぶ側が kept で文書を変えた後に）
pub(super) fn figure_ops(
    p: &Project,
    state: Option<&str>,
    (id, rel): (&str, usize),
    v: &Value,
    (ed, own): (&mut Edited, &mut Put),
    kept: &mut Vec<KeptSize>,
) -> Option<Result<(), String>> {
    use lensbench_project::surface_edit::{figure_items, figure_joined, figure_value};
    // 大きさと倍率を書かない変更は、大きさの決め方に関わらない
    let sizes = v.get("size").is_some() || v.get("scale").is_some();
    let seen = match sizes {
        true => written(p, state, (id, rel))?,
        false => Written::default(),
    };
    let v = match seen.filled(v) {
        Ok(v) => v,
        Err(e) => return Some(Err(e)),
    };
    let recast = sizes && seen.recast_by(&v);
    let owns = |n: &str, rel: usize| {
        let own = |f: &str| crate::elem::owns_face(p, n, id, rel, f);
        (own(FIGURE), own("err_size") || own("err_scale"))
    };
    // 状態が中身や大きさの決め方を自分で持てば全部を状態に、大きさか倍率だけを持てばどちらの数も状態に。書くたびに見直さない
    // （途中で基本と同じ値になると、残りが基本に入る）
    let (whole, sized) = state.map_or((false, false), |n| owns(n, rel));
    let to_state = |f: &str| whole || sized && matches!(f, "err_size" | "err_scale");
    let mut base: Option<Value> = None;
    for (f, x) in figure_items(&v) {
        let now = own.1.as_ref().unwrap_or(p);
        let o = match state {
            Some(n) if to_state(f) => {
                crate::elem::state_face_ops(now, n, id, rel, f, Some(x.clone())).map(Ok)
            }
            _ => state.and_then(|n| state_value_ops(now, n, (id, rel), f, &x)),
        };
        match o {
            Some(Err(e)) => return Some(Err(e)),
            Some(Ok(o)) => {
                if let Err(e) = put_ops(p, own, o) {
                    return Some(Err(e));
                }
            }
            None => {
                let x = figure_value(f, &x)?;
                base = Some(base.map_or_else(|| x.clone(), |b| figure_joined(&b, &x)));
            }
        }
    }
    let Some(v_base) = base else {
        return Some(Ok(()));
    };
    // 数を状態に書いたときも、基本には基本の大きさを新しい決め方で
    let was = match sizes {
        true => written(p, None, (id, base_face(p, state, (id, rel))?))?,
        false => Written::default(),
    };
    let recast = recast || sizes && was.recast_by(&v_base);
    let v_base = match was.filled(&v_base) {
        Ok(v) => v,
        Err(e) => return Some(Err(e)),
    };
    if let Err(e) = ed.write_face(p, state, (id, rel), FIGURE, v_base.clone())? {
        return Some(Err(e));
    }
    let pk = ed.pick(p, id)?;
    let by_edit = (pk.edits().iter()).any(|e| e.surface == rel && is_figure(&e.field));
    let at = (by_edit, pk.lens_rows().len(), turned_in(p, state, id));
    let surface = |s: &lensbench_project::State| face_in(p, s, (id, rel), at);
    if recast {
        for s in &p.states {
            let here = state == Some(s.name.as_str());
            let i = if here { rel } else { surface(s) };
            let (whole, sized) = owns(&s.name, i);
            if !(whole || sized) {
                continue;
            }
            let own = written(p, Some(&s.name), (id, i))?;
            if own.like(&was) {
                continue;
            }
            // 見ている状態の大きさは、書いた数が決める
            let was = if here { own.then(&v) } else { own };
            let k = KeptSize {
                id: id.to_string(),
                state: s.name.clone(),
                rel: i,
                was,
            };
            if let Err(e) = k.was.known() {
                return Some(Err(k.why(&e)));
            }
            kept.push(k);
        }
    }
    let now = own.1.as_ref().unwrap_or(p);
    let o = crate::elem::drop_figure_ops(now, id, surface, &v_base);
    Some(put_ops(p, own, o))
}

/// 操作 ops の後に、決め方か単位を替えた誤差の、状態の大きさ kept を戻す操作を足す
pub(super) fn keep_sizes(
    p: &Project,
    ops: Vec<DocOp>,
    kept: &[KeptSize],
) -> Option<Result<Vec<DocOp>, String>> {
    if kept.is_empty() {
        return Some(Ok(ops));
    }
    let mut put: Put = Default::default();
    if let Err(e) = put_ops(p, &mut put, ops) {
        return Some(Err(e));
    }
    for k in kept {
        let o = k.ops(put.1.as_ref()?)?;
        if let Err(e) = o.and_then(|o| put_ops(p, &mut put, o)) {
            return Some(Err(e));
        }
    }
    Some(Ok(put.0))
}
