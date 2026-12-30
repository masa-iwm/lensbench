//! マルチコンフィグの表の面の行（[`Face`]）: 値の読み方と、状態が上書きしている面の行

use super::*;

impl Face {
    pub(super) fn label(&self, c: &dyn McRead) -> String {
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
    fn base(&self, c: &dyn McRead, now: FaceNow, cache: &HashMap<Face, Value>) -> Option<Value> {
        let key = Face {
            idx: None,
            ..self.clone()
        };
        let cur_own = c
            .active()
            .is_some_and(|n| c.face(&self.id, &n, self.surf, &self.field).is_some());
        c.face_base(&self.id, self.surf, &self.field)
            .or_else(|| if cur_own { None } else { now(&key) })
            .or_else(|| cache.get(&key).cloned())
    }

    /// 状態 st（None は基本）の値の JSON（並びは並びのまま）
    pub(super) fn raw(
        &self,
        c: &dyn McRead,
        st: Option<&str>,
        now: FaceNow,
        cache: &HashMap<Face, Value>,
    ) -> Option<Value> {
        if !c.has(&self.id) {
            return None;
        }
        st.and_then(|n| c.face(&self.id, n, self.surf, &self.field))
            .or_else(|| self.base(c, now, cache))
    }
}

/// 場所 l（id）の要素の面の行: どれかの状態が上書きしている面の値（asph は値の入った番号ごと）
pub fn face_items(c: &dyn McRead, id: &str) -> Vec<Face> {
    let own: Vec<Edit> = c
        .surf_edits(id)
        .into_iter()
        .map(|(surface, field, value)| Edit {
            surface,
            field,
            value,
        })
        .collect();
    let mut out: Vec<Face> = Vec::new();
    for e in &own {
        // 並びの値（非球面の係数・座標ブレークの偏心と傾き）は 0 でない番号ごとの行
        let listed = matches!(
            e.field.as_str(),
            "asph" | "zern_coef" | "xy_coef" | "binary1_coef"
        ) || e.field == format!("{CB_FIELD}cb");
        let idxs: Vec<Option<usize>> = if listed {
            let n = own
                .iter()
                .filter(|x| x.surface == e.surface && x.field == e.field)
                .filter_map(|x| x.value.as_array().map(Vec::len))
                .max()
                .unwrap_or(0);
            (0..n)
                .filter(|&i| {
                    own.iter().any(|x| {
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

/// 状態が上書きした面の値 1 つ
struct Edit {
    surface: usize,
    field: String,
    value: Value,
}
