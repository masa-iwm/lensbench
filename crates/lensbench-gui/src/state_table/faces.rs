//! 多重構成の表の面の行（[`Face`]）: 値の読み方と、状態が上書きしている面の行

use super::*;

impl Face {
    pub(super) fn label(&self, c: &Combo) -> String {
        let what = field_label(&self.field, self.idx);
        if self.field.starts_with(CB_FIELD) {
            return trf(
                "{} coordinate break {} {}",
                &[&el_name(c, &self.id), &(self.surf + 1), &what],
            );
        }
        trf(
            "{} surface {} {}",
            &[&el_name(c, &self.id), &(self.surf + 1), &what],
        )
    }

    /// 基本の値（基本の上書き、無ければ今の系の値か覚えた値）。今の状態がこの値を上書きしているときは
    /// 今の系の値は基本の値ではないので読まない（覚えた値が無ければ分からない）
    fn base(
        &self,
        c: &Combo,
        p: &Pick,
        now: FaceNow,
        cache: &HashMap<Face, Value>,
    ) -> Option<Value> {
        let key = Face {
            idx: None,
            ..self.clone()
        };
        let cur_own = c.active_state().is_some_and(|n| {
            c.loc_of(&self.id)
                .is_some_and(|l| c.state_edit(&l, n, self.surf, &self.field).is_some())
        });
        p.base_edit(self.surf, &self.field)
            .or_else(|| if cur_own { None } else { now(&key) })
            .or_else(|| cache.get(&key).cloned())
    }

    /// 状態 st（None は基本）の値の JSON（並びは並びのまま）
    pub(super) fn raw(
        &self,
        c: &Combo,
        st: Option<&str>,
        now: FaceNow,
        cache: &HashMap<Face, Value>,
    ) -> Option<Value> {
        let l = c.loc_of(&self.id)?;
        let p = c.get(&l)?;
        st.and_then(|n| c.state_edit(&l, n, self.surf, &self.field))
            .or_else(|| self.base(c, p, now, cache))
    }
}

/// 場所 l（id）の要素の面の行: どれかの状態が上書きしている面の値（asph は値の入った番号ごと）
pub(super) fn face_items(c: &Combo, l: &Loc, id: &str) -> Vec<Face> {
    let own = c.state_edits(l);
    let mut out: Vec<Face> = Vec::new();
    for e in own.values().flatten() {
        // 並びの値（非球面の係数・座標ブレークの偏心と傾き）は 0 でない番号ごとの行
        let listed = e.field == "asph" || e.field == format!("{CB_FIELD}cb");
        let idxs: Vec<Option<usize>> = if listed {
            let n = own
                .values()
                .flatten()
                .filter(|x| x.surface == e.surface && x.field == e.field)
                .filter_map(|x| x.value.as_array().map(Vec::len))
                .max()
                .unwrap_or(0);
            (0..n)
                .filter(|&i| {
                    own.values().flatten().any(|x| {
                        x.surface == e.surface
                            && x.field == e.field
                            && x.value
                                .get(i)
                                .and_then(Value::as_f64)
                                .is_some_and(|v| v != 0.0)
                    })
                })
                .map(Some)
                .collect()
        } else {
            vec![None]
        };
        for idx in idxs {
            let f = Face {
                id: id.to_string(),
                surf: e.surface,
                field: e.field.clone(),
                idx,
            };
            if !out.contains(&f) {
                out.push(f);
            }
        }
    }
    out.sort_by(|a, b| (a.surf, &a.field, a.idx).cmp(&(b.surf, &b.field, b.idx)));
    out
}
