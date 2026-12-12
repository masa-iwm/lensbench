//! 最適化の変数の名前の候補（[`crate::param_pick::Sys`]）と、組合せの変数をブロックの住所で書く・当てる
//! （[`crate::var_names`]）

use super::*;

impl Core {
    pub(super) fn build_param_sys(&self) -> crate::param_pick::Sys {
        let rows = &self.d.sys.ld_rows;
        let c = &self.d.doc.combo();
        let n = rows.len();
        let ids: HashMap<crate::combo_tree::Loc, String> = c.ids_all().into_iter().collect();
        let mut faces = vec![None; n];
        for ((l, i), j) in self.face_index() {
            if let (Some(id), Some(f)) = (ids.get(&l), faces.get_mut(j)) {
                *f = Some((id.clone(), i));
            }
        }
        // 要素の後の空気の厚さは、要素の面の範囲の最後の面（置き方の戻りの座標ブレークを含む）の厚さ
        let mut airs = vec![None; n];
        let view = self.d.doc.view();
        let spans = lens_data::elem_spans(
            &view.span_ids(),
            &self.d.sys.elem_blocks,
            view.lead_stop,
            rows,
        );
        let air_names = c.air_names();
        for (step, span) in c.chain().iter().zip(spans) {
            if let (Some([_, b]), Some(a)) = (span, air_names.name(&step.loc, 0)) {
                if let Some(x) = airs.get_mut(b).filter(|_| b + 1 < n) {
                    *x = Some(a);
                }
            }
        }
        let units: Vec<String> = self.d.sys.ld_units.iter().map(|u| u.name.clone()).collect();
        // 構成で値が変わる動きは候補に出さない（当てるときに断る値）
        let mut moves: Vec<(String, bool, bool)> = ids
            .iter()
            .filter(|(l, id)| units.contains(id) && !c.has_state_place_values(l))
            .map(|(_, id)| (id.clone(), true, false))
            .collect();
        moves.sort();
        moves.extend(
            c.groups()
                .into_iter()
                .enumerate()
                .filter(|(_, g)| units.contains(&g.name))
                .map(|(i, g)| {
                    let place = c.state_item_count(&g.name, "decenter")
                        + c.state_item_count(&g.name, "tilt")
                        == 0;
                    (g.name.clone(), place, !c.group_has_state_shift(i))
                })
                .filter(|(_, place, shift)| *place || *shift),
        );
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
    /// （固めると組合せが変わり、系を作り直す）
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
        let c = &self.d.doc.combo();
        let mut freeze = Vec::new();
        let air_names = c.air_names();
        for v in &self.d.p.opt.vars {
            let Some(air) = v.name.trim().strip_suffix(".t") else {
                continue;
            };
            for l in c.chain().into_iter().map(|s| s.loc) {
                if c.air_key(&l, 0).is_none() && air_names.name(&l, 0).as_deref() == Some(air) {
                    freeze.push(l);
                }
            }
        }
        if freeze.is_empty() {
            return;
        }
        let r = self.edit_combo(|c| {
            for l in freeze {
                c.freeze_air(&l, 0);
            }
            Ok(())
        });
        if let Err(e) = r {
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
        let mut c = self.d.doc.combo().clone();
        let mut undo = Vec::new();
        let ids: HashMap<String, crate::combo_tree::Loc> =
            c.ids_all().into_iter().map(|(l, id)| (id, l)).collect();
        for (id, m) in &moves {
            let d: [f64; 5] = std::array::from_fn(|i| m[i].unwrap_or(0.0));
            let moved = d.iter().any(|x| *x != 0.0);
            let cant = |why: &str| trf("{}: the motion can't be applied ({})", &[&id, &why]);
            if let Some(l) = ids.get(id) {
                let p = c.get(l).ok_or_else(|| cant("no element"))?;
                if m[5].is_some() || !p.has_state_place() || p.kind() == combo::ElemKind::Mirror {
                    return Err(cant(tr("only lenses and other placed elements move")));
                }
                if !moved {
                    continue;
                }
                if c.has_state_place_values(l) {
                    return Err(cant(tr("configurations change its decenter or tilt")));
                }
                let old = p.base_place();
                let base = lensbench_project::Place {
                    decenter: old.decenter,
                    tilt: old.tilt,
                    ..Default::default()
                };
                let new = base
                    .moved_by(d)
                    .ok_or_else(|| cant(tr("a tilt of a decentered element; change it by hand")))?;
                if let Some(p) = c.get_mut(l) {
                    p.set_base_place(combo::StatePlace {
                        decenter: new.decenter,
                        tilt: new.tilt,
                    });
                }
                undo.push((id.clone(), old));
                continue;
            }
            let g = c
                .groups()
                .iter()
                .position(|g| g.name == *id)
                .ok_or_else(|| cant(tr("no element or group with this id")))?;
            if let Some(x) = m[5] {
                if c.group_has_state_shift(g) {
                    return Err(cant(tr("configurations change its shift")));
                }
                if let Some(d) = c.group_at_mut(g) {
                    d.shift = x;
                }
            }
            if moved {
                if c.state_item_count(id, "decenter") + c.state_item_count(id, "tilt") > 0 {
                    return Err(cant(tr("configurations change its decenter or tilt")));
                }
                let old = c.groups()[g].place.clone();
                let new = old
                    .moved_by(d)
                    .ok_or_else(|| cant(tr("a tilt of a decentered element; change it by hand")))?;
                if let Some(d) = c.group_at_mut(g) {
                    d.place = new;
                }
                undo.push((
                    id.clone(),
                    combo::StatePlace {
                        decenter: old.decenter,
                        tilt: old.tilt,
                    },
                ));
            }
        }
        // 正との差の操作で当てる（組合せを直接置かない）
        self.apply_combo(c)?;
        Ok((rest, undo))
    }

    /// [`Core::apply_motions`] の前の置き方に戻す
    pub(super) fn undo_motions(&mut self, undo: &[(String, combo::StatePlace)]) {
        let mut c = self.d.doc.combo().clone();
        let ids: HashMap<String, crate::combo_tree::Loc> =
            c.ids_all().into_iter().map(|(l, id)| (id, l)).collect();
        for (id, pl) in undo {
            if let Some(p) = ids.get(id).and_then(|l| c.get_mut(l)) {
                p.set_base_place(*pl);
            } else if let Some(g) = c.group_mut(id) {
                g.place.decenter = pl.decenter;
                g.place.tilt = pl.tilt;
            }
        }
        if let Err(e) = self.apply_combo(c) {
            self.fail(e);
        }
    }
}
