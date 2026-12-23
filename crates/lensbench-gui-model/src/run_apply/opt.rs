//! 最適化の結果の反映: 当てる変数の値と、置き換えたガラスを要素の面・状態のどこへ書くか

use lensbench_design::views::{GlassChangeView, OptimizeView};

/// 結果の (名前, 値) のうち開いている系に当てられるもの
pub fn result_values(r: &OptimizeView) -> Vec<(String, f64)> {
    r.names
        .iter()
        .enumerate()
        .filter(|(i, _)| r.applicable.get(*i) != Some(&false))
        .filter_map(|(i, n)| Some((n.clone(), *r.x.get(i).filter(|v| v.is_finite())?)))
        .collect()
}

/// ガラスの置き換えで変わった 1 つの面の、問題の構成ごとの材料
#[derive(Debug, Clone, PartialEq)]
pub struct GlassApply {
    pub surface: usize,
    /// 問題の構成 i（0 から）の (置き換える前, 最後) の材料。その構成を置き換えなかったら None
    pub per: Vec<Option<(String, String)>>,
}

/// 結果のガラスの置き換えで変わった面の、問題の構成（n 個、0 は 1 個とみなす）ごとの材料。置き換えた順
pub fn result_glass_configs(r: &OptimizeView, n: usize) -> Vec<GlassApply> {
    let Some(g) = &r.glass else {
        return Vec::new();
    };
    let n = n.max(1);
    // 構成 i（0 から）に効く置き換え
    let hits =
        |c: &GlassChangeView, i: usize| c.configs.as_ref().is_none_or(|k| k.contains(&(i + 1)));
    let mut out: Vec<GlassApply> = Vec::new();
    for c in &g.changes {
        if out.iter().any(|a| a.surface == c.surface) {
            continue;
        }
        let j = c.surface;
        let per = (0..n)
            .map(|i| {
                let first = g.changes.iter().find(|c| c.surface == j && hits(c, i))?;
                let last = g
                    .config_materials
                    .iter()
                    .find(|(k, _)| *k == j)
                    .and_then(|(_, v)| v.get(i))
                    .or_else(|| g.materials.iter().find(|(k, _)| *k == j).map(|x| &x.1))
                    .unwrap_or(&first.to);
                Some((first.from.clone(), last.clone()))
            })
            .collect();
        out.push(GlassApply { surface: j, per });
    }
    out
}

/// ガラスの置き換えで 0 にした、変数でない dn・disp の値 (名前, 0)
pub fn result_resets(r: &OptimizeView) -> Vec<(String, f64)> {
    r.glass
        .iter()
        .flat_map(|g| &g.reset)
        .map(|(n, _)| (n.clone(), 0.0))
        .collect()
}

/// 要素の 1 つの面への、ガラスの置き換えの書き方（[`plan_glass`]）
#[derive(Debug, Default, PartialEq)]
pub struct GlassPlan {
    /// 要素の面の材料（基本の系）の (前, 後)。None は面の材料を変えない
    pub base: Option<(String, String)>,
    /// 状態の材料の上書き (状態, 材料)
    pub writes: Vec<(String, String)>,
    /// 基本の系にも書く設定なのに、状態の上書きだけにした（面の材料に従う状態の前のガラスが分からない）
    pub base_kept: bool,
}

/// 状態のある組合せの要素の面への置き換えの書き方。users は面の材料に従う（その面の材料の上書きの無い）状態と
/// その .zmx の構成の番号（状態の並びの順）、hits は置き換えた状態の (状態, 前, 後)、base_cfg は基本の系の構成の番号。
/// states_only なら置き換えた状態の上書きだけを書く。そうでなければ基本の系も置き換える: 面の材料を基本の構成の
/// 状態（面の材料に従う最初のもの）の新しいガラスにし、ほかの状態は上書きで今の（置き換えたならその）ガラスのままにする
pub fn plan_glass(
    users: &[(String, usize)],
    hits: &[(String, String, String)],
    base_cfg: usize,
    states_only: bool,
) -> GlassPlan {
    let hit = |n: &str| hits.iter().find(|h| h.0 == n);
    let only_own = |base_kept| GlassPlan {
        base: None,
        writes: hits.iter().map(|h| (h.0.clone(), h.2.clone())).collect(),
        base_kept,
    };
    if states_only {
        return only_own(false);
    }
    // 基本の構成で面の材料に従う状態（無ければ、どの状態も上書きを持つので面の材料は変えない）。置き換えて
    // いなければ基本の系もそのまま
    let Some(b) = users.iter().find(|u| u.1 == base_cfg) else {
        return only_own(false);
    };
    let Some((_, from, to)) = hit(&b.0) else {
        return only_own(false);
    };
    let mut writes = Vec::new();
    for (n, cfg) in users {
        let m = match hit(n) {
            Some(h) => h.2.clone(),
            // 置き換えなかった状態は前のガラスで上書き（同じ構成の、置き換えた状態の前のガラス）
            None => match users
                .iter()
                .find(|u| u.1 == *cfg && hit(&u.0).is_some())
                .and_then(|u| hit(&u.0))
            {
                Some(h) => h.1.clone(),
                None => return only_own(true),
            },
        };
        if m != *to {
            writes.push((n.clone(), m));
        }
    }
    // 面の材料の上書きを持つ状態は、置き換えたらその上書きを
    for (n, _, m) in hits {
        if !users.iter().any(|u| u.0 == *n) {
            writes.push((n.clone(), m.clone()));
        }
    }
    GlassPlan {
        base: Some((from.clone(), to.clone())),
        writes,
        base_kept: false,
    }
}
