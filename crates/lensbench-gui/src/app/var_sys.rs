//! 最適化の変数の名前の候補（[`crate::param_pick::Sys`]）と、組合せの変数をブロックの住所で書く・当てる
//! （[`crate::var_names`]）

use super::*;

impl Core {
    pub(super) fn build_param_sys(&self) -> crate::param_pick::Sys {
        let rows = &self.d.sys.ld_rows;
        let n = rows.len();
        let mut faces = vec![None; n];
        for ((id, i), j) in self.face_index() {
            if let Some(f) = faces.get_mut(j) {
                *f = Some((id, i));
            }
        }
        let view = self.d.doc.view();
        let units: Vec<String> = self.d.sys.ld_units.iter().map(|u| u.name.clone()).collect();
        // 要素の後の空気の厚さは、要素の面の範囲の最後の面（置き方の戻りの座標ブレークを含む）の厚さ
        let mut airs = vec![None; n];
        let mut moves = Vec::new();
        if let Some(t) = self.d.doc.truth_ref() {
            let spans = lens_data::elem_spans(
                &view.span_ids(),
                &self.d.sys.elem_blocks,
                view.lead_stop,
                rows,
            );
            for (a, span) in air_names(t, &view.rows).into_iter().zip(spans) {
                if let (Some([_, b]), Some(a)) = (span, a) {
                    if let Some(x) = airs.get_mut(b).filter(|_| b + 1 < n) {
                        *x = Some(a);
                    }
                }
            }
            moves = doc_moves(t, view.groups(), &units);
        }
        crate::param_pick::Sys {
            surfs: rows
                .iter()
                .map(|r| {
                    (
                        r.typ.clone(),
                        r.comment.clone(),
                        r.material.eq_ignore_ascii_case("MIRROR"),
                    )
                })
                .collect(),
            units,
            waves: self.waves_um().len(),
            faces,
            airs,
            moves,
        }
    }

    /// 最適化の変数のうち、面の番号の名前をブロックの住所の名前に直し、住所の名前が指す空気の id を固める
    /// （固めると文書が変わり、系を作り直す）
    pub(super) fn sync_var_names(&mut self) {
        let sys = self.param_sys();
        if sys.faces.is_empty() {
            return;
        }
        for v in self.d.p.opt.vars.iter_mut() {
            if let Some(b) = crate::var_names::to_block(&sys, &v.name) {
                v.name = b;
            }
        }
        let Some(t) = self.d.doc.truth() else {
            return;
        };
        let wanted: Vec<&str> = (self.d.p.opt.vars.iter())
            .filter_map(|v| v.name.trim().strip_suffix(".t"))
            .collect();
        // 経路の要素の後の id の無い空気のうち、変数の名前（「要素の id_air」）のものに id を付ける
        let view = self.d.doc.view();
        let mut ops = Vec::new();
        for r in &view.rows {
            if r.air.as_ref().is_some_and(|a| !a.id.is_empty()) {
                continue;
            }
            match lensbench_combo::doc_edit::name_air_ops(&t, &r.id) {
                Some((o, name)) if wanted.contains(&name.as_str()) => ops.extend(o),
                Some(_) => {}
                None if wanted.contains(&air_name_of(&t, &r.id).as_str()) => {
                    return self.fail(tr("This value cannot be changed here"));
                }
                None => {}
            }
        }
        if ops.is_empty() {
            return;
        }
        if let Err(e) = self.apply_doc_ops(&ops) {
            return self.fail(e);
        }
        if !self.s.auto_build {
            {
                let p = self.d.doc.project();
                self.build_combo(p);
            }
        }
    }
}

/// 要素 id の後の id の無い空気に付ける名前（「要素の id_air」、ほかの id と重なれば `#2`…）
fn air_name_of(t: &lensbench_project::Project, id: &str) -> String {
    let taken = serde_json::to_value(t)
        .map(|v| lensbench_project::refs::ids(&v))
        .unwrap_or_default();
    next_air_name(&taken, id)
}

/// 要素 id の後の空気の名前の候補のうち、taken に無い最初のもの（[`lensbench_combo::doc_edit::name_air_ops`] と同じ）
fn next_air_name(taken: &std::collections::BTreeSet<String>, id: &str) -> String {
    let base = format!("{id}_air");
    std::iter::once(base.clone())
        .chain((2..).map(|j| format!("{base}#{j}")))
        .find(|x| !taken.contains(x))
        .unwrap_or(base)
}

/// 文書 t の行 rows（経路の順）の後の空気の名前: id があればその id、無ければ付ける名前（[`next_air_name`]）
pub(crate) fn air_names(
    t: &lensbench_project::Project,
    rows: &[lensbench_project::rows::Row],
) -> Vec<Option<String>> {
    let taken = serde_json::to_value(t)
        .map(|v| lensbench_project::refs::ids(&v))
        .unwrap_or_default();
    rows.iter()
        .map(|r| match &r.air {
            Some(a) if !a.id.is_empty() => Some(a.id.clone()),
            _ => Some(next_air_name(&taken, &r.id)),
        })
        .collect()
}

/// 最適化で動かせる要素と群（units の名前のもの）: (名前, 置き方を動かせる, 群の移動を動かせる)。構成で値が
/// 変わる動きは候補に出さない（当てるときに断る値）。要素は名前の順、群は木の順（groups）
pub(crate) fn doc_moves(
    t: &lensbench_project::Project,
    groups: &[crate::doc_view::DocGroup],
    units: &[String],
) -> Vec<(String, bool, bool)> {
    use lensbench_project::Block;
    // ブロック id の項目 k を値に持つ状態の数
    let count = |id: &str, k: &str| {
        (t.states.iter())
            .filter(|s| s.set.get(id).is_some_and(|m| m.contains_key(k)))
            .count()
    };
    fn walk<'a>(bs: &'a [Block], out: &mut Vec<&'a Block>) {
        for b in bs {
            match b {
                Block::Group { blocks, .. } => walk(blocks, out),
                Block::Air { .. } => {}
                Block::Splitter { spec, .. } => {
                    out.push(b);
                    for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        walk(l, out);
                    }
                }
                // 検出器は要素でない（系の検出器）
                _ if lensbench_combo::beam_doc::ELEMS.contains(&b.type_name()) => out.push(b),
                _ => {}
            }
        }
    }
    let mut elems = Vec::new();
    walk(&t.blocks, &mut elems);
    let mut moves: Vec<(String, bool, bool)> = elems
        .into_iter()
        .filter(|b| units.iter().any(|u| u == b.id()))
        .filter(|b| {
            // 状態の置き方の項目（鏡の傾きは fold、往路を戻る鏡は置き方の tilt。ほかは decenter・tilt）
            let keys: &[&str] = match b {
                Block::Mirror { .. } => &["fold", "tilt"],
                _ => &["decenter", "tilt"],
            };
            keys.iter().all(|k| count(b.id(), k) == 0)
        })
        .map(|b| (b.id().to_string(), true, false))
        .collect();
    moves.sort();
    moves.extend(
        groups
            .iter()
            .filter(|g| units.contains(&g.id))
            .map(|g| {
                let place = count(&g.id, "decenter") + count(&g.id, "tilt") == 0;
                (g.id.clone(), place, count(&g.id, "shift") == 0)
            })
            .filter(|(_, place, shift)| *place || *shift),
    );
    moves
}

/// 玉・群の動き（偏心 x・y、傾き x・y・z と群の移動）
type Motions = std::collections::BTreeMap<String, [Option<f64>; 6]>;
/// 動かす前の要素・群の置き方（id と偏心・傾き）
pub(crate) type PlaceUndo = Vec<(String, combo::StatePlace)>;

impl Core {
    /// 変数の値 vals のうち、玉・群の動き（`L1.decenter/0`・`L1.dx`・`G1.shift` …）を要素・群の置き方に足す。
    /// ブロックの住所の面・空気の名前は今の系の面の番号の名前にして返す（[`Core::apply_values`] が当てる）。
    /// 足した要素・群の前の置き方を返す。当てられない動きがあれば何も変えずに Err
    pub(super) fn apply_motions(
        &mut self,
        vals: &[(String, f64)],
    ) -> Result<(Vec<(String, f64)>, PlaceUndo), String> {
        let sys = self.param_sys();
        let mut moves = Motions::new();
        let mut rest = Vec::new();
        for (n, x) in vals {
            match crate::var_names::motion(n) {
                Some((id, i)) => moves.entry(id.to_string()).or_default()[i] = Some(*x),
                None => rest.push((
                    crate::var_names::to_system(&sys, n).unwrap_or_else(|| n.clone()),
                    *x,
                )),
            }
        }
        let t = self
            .d
            .doc
            .truth()
            .ok_or_else(|| tr("The combination can't be written as a project").to_string())?;
        let (q, undo) = motion_doc(&t, &moves)?;
        // 正との差の操作で当てる
        let ops = lensbench_project::doc_ops::diff(&t, &q)?;
        if !ops.is_empty() {
            self.apply_doc_ops(&ops)?;
        }
        Ok((rest, undo))
    }

    /// [`Core::apply_motions`] の前の置き方に戻す
    pub(super) fn undo_motions(&mut self, undo: &[(String, combo::StatePlace)]) {
        let Some(t) = self.d.doc.truth() else {
            return;
        };
        let mut q = t.clone();
        for (id, pl) in undo {
            if let Some(p) = lensbench_project::find_block_mut(&mut q.blocks, id)
                .and_then(lensbench_project::Block::place_mut)
            {
                p.decenter = pl.decenter;
                p.tilt = pl.tilt;
            }
        }
        let r = lensbench_project::doc_ops::diff(&t, &q).and_then(|ops| {
            if ops.is_empty() {
                Ok(())
            } else {
                self.apply_doc_ops(&ops)
            }
        });
        if let Err(e) = r {
            self.fail(e);
        }
    }
}

/// 文書 t の要素・群に動き moves を足した写しと、動かした要素・群の前の置き方（規則は組合せのときと同じ: 動くのは
/// 置き方を持つ玉など（鏡を除く）と群、状態が置き方・移動を変えていれば断る）
fn motion_doc(
    t: &lensbench_project::Project,
    moves: &Motions,
) -> Result<(lensbench_project::Project, PlaceUndo), String> {
    use lensbench_combo::combo::Pick;
    let mut q = t.clone();
    let mut undo = Vec::new();
    let in_state = |id: &str, k: &str| {
        t.states
            .iter()
            .any(|s| s.set.get(id).is_some_and(|m| m.contains_key(k)))
    };
    for (id, m) in moves {
        let d: [f64; 5] = std::array::from_fn(|i| m[i].unwrap_or(0.0));
        let moved = d.iter().any(|x| *x != 0.0);
        let cant = |why: &str| trf("{}: the motion can't be applied ({})", &[&id, &why]);
        let b = lensbench_project::find_block_mut(&mut q.blocks, id)
            .ok_or_else(|| cant(tr("no element or group with this id")))?;
        if let lensbench_project::Block::Group { shift, place, .. } = b {
            if let Some(x) = m[5] {
                if in_state(id, "shift") {
                    return Err(cant(tr("configurations change its shift")));
                }
                *shift = x;
            }
            if moved {
                if in_state(id, "decenter") || in_state(id, "tilt") {
                    return Err(cant(tr("configurations change its decenter or tilt")));
                }
                let old = place.clone();
                *place = old
                    .moved_by(d)
                    .ok_or_else(|| cant(tr("a tilt of a decentered element; change it by hand")))?;
                undo.push((
                    id.clone(),
                    combo::StatePlace {
                        decenter: old.decenter,
                        tilt: old.tilt,
                    },
                ));
            }
            continue;
        }
        let pk = serde_json::to_value(&*b)
            .ok()
            .and_then(|v| Pick::of_block(&v).ok())
            .ok_or_else(|| cant("no element"))?;
        if m[5].is_some() || !pk.has_state_place() || pk.kind() == combo::ElemKind::Mirror {
            return Err(cant(tr("only lenses and other placed elements move")));
        }
        if !moved {
            continue;
        }
        if in_state(id, "decenter") || in_state(id, "tilt") {
            return Err(cant(tr("configurations change its decenter or tilt")));
        }
        let p = b.place_mut().ok_or_else(|| cant("no element"))?;
        let old = combo::StatePlace {
            decenter: p.decenter,
            tilt: p.tilt,
        };
        let base = lensbench_project::Place {
            decenter: old.decenter,
            tilt: old.tilt,
            ..Default::default()
        };
        let new = base
            .moved_by(d)
            .ok_or_else(|| cant(tr("a tilt of a decentered element; change it by hand")))?;
        p.decenter = new.decenter;
        p.tilt = new.tilt;
        undo.push((id.clone(), old));
    }
    Ok((q, undo))
}
