//! 最適化の結果の反映: 当てる変数の値と、置き換えたガラスを要素の面・状態のどこへ書くか

use lensbench_design::views::{GlassChangeView, OptimizeView};
use lensbench_docedit::elem::state_face_ops;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::doc_ops::{self, find_block, DocOp};
use lensbench_project::turn_edits::{turned_face, turned_ids};
use lensbench_project::{Block, LensSource, Project};
use serde_json::{json, Value};

use crate::state_table::{McDoc, McRead};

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

/// 回した設定 params の、問題の構成の並び（状態の名前。空は開いている系）
pub fn problem_states(params: &Value) -> Vec<String> {
    (params["configs"].as_array().into_iter().flatten())
        .map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string))
        .collect()
}

/// .zmx の玉のブロックの構成の番号（1 始まり。ほかのブロックは 1）
pub fn zmx_lens_config(b: &Block) -> usize {
    match b {
        Block::Lens {
            source: LensSource::Zmx { config, .. },
            ..
        } => (*config).max(1),
        _ => 1,
    }
}

/// ガラスの置き換えを文書のどこに書くか
#[derive(Debug, Default, PartialEq)]
pub struct GlassWrites {
    /// 状態の材料の上書きの操作
    pub ops: Vec<DocOp>,
    /// 面の材料にする (系の面の番号, 材料)
    pub base: Vec<(usize, String)>,
    /// 基本の系にも書く設定で、状態の上書きだけにした面
    pub kept: Vec<usize>,
}

impl GlassWrites {
    /// [`GlassWrites::kept`] があれば、その断り
    pub fn note(&self) -> Option<String> {
        let list: Vec<String> = self.kept.iter().map(usize::to_string).collect();
        (!list.is_empty()).then(|| {
            trf(
                "Surface {}: the glass was written only to the states (the earlier glass of a state that follows the base system is unknown)",
                &[&list.join(", ")],
            )
        })
    }
}

/// ガラスの置き換えの結果 gs（問題の構成 i は状態 states[i]。空は開いている系で、shown はその状態）を文書 t に書く所。状態が
/// あれば、置き換えた状態の材料を書き、states_only でなければ基本の系の面の材料も基本の構成の状態の新しいガラスにする
/// （[`plan_glass`]）。face は系の面の番号から、要素の id・要素の面の番号（光が当たる順）・面の数
pub fn glass_writes(
    t: &Project,
    gs: &[GlassApply],
    states: &[String],
    shown: Option<&str>,
    states_only: bool,
    face: &dyn Fn(usize) -> Option<(String, usize, usize)>,
) -> Result<GlassWrites, String> {
    let names: Vec<String> = t.states.iter().map(|s| s.name.clone()).collect();
    // 問題の構成の状態（状態の無い文書・基本を開いて構成を並べなかったときは面の材料だけ）
    let probs: Vec<String> = match (states, shown) {
        _ if names.is_empty() => Vec::new(),
        ([], None) => Vec::new(),
        ([], Some(n)) => vec![n.to_string()],
        _ => states.to_vec(),
    };
    let cannot = || tr("This value cannot be changed here").to_string();
    let mut out = GlassWrites::default();
    let mut doc = t.clone();
    for g in gs {
        let j = g.surface;
        if probs.is_empty() {
            if let Some(Some((_, to))) = g.per.first() {
                out.base.push((j, to.clone()));
            }
            continue;
        }
        // 置き換えた状態の (状態, 前, 後)
        let hits: Vec<(String, String, String)> = (probs.iter().zip(&g.per))
            .filter_map(|(n, x)| x.as_ref().map(|(a, b)| (n.clone(), a.clone(), b.clone())))
            .filter(|h| names.contains(&h.0))
            .collect();
        if hits.is_empty() {
            continue;
        }
        let (id, i, count) = face(j).ok_or_else(cannot)?;
        // 上書きは基本の向きの番号で書く。見ている系と向きの違う状態の面 j は、別の面
        let at = |n: Option<&str>| match turned_ids(t, n).contains(&id) {
            true => turned_face("material", i, count),
            false => Some(i),
        };
        let face = at(shown).ok_or_else(cannot)?;
        let (hits, others): (Vec<_>, Vec<_>) =
            (hits.into_iter()).partition(|h| at(Some(&h.0)) == Some(face));
        let mut write = |n: &str, face: usize, m: &str| -> Result<(), String> {
            let ops = state_face_ops(&doc, n, &id, face, "material", Some(json!(m)))
                .ok_or_else(cannot)?;
            if !ops.is_empty() {
                doc = doc_ops::apply(&doc, &ops)?;
                out.ops.extend(ops);
            }
            Ok(())
        };
        for (n, _, m) in &others {
            write(n, at(Some(n)).ok_or_else(cannot)?, m)?;
        }
        if hits.is_empty() {
            continue;
        }
        // 前の面に書いた状態の上書きの後の文書から読む
        let mc = McDoc::of(&doc, None, &Default::default());
        let own = |n: &str| mc.face(&id, n, face, "material");
        // 基本の .zmx の構成（取り込みは状態に従わない基本の番号、.zmx の玉はブロックの構成）
        let zmx = mc
            .config(&id, None)
            .unwrap_or_else(|| find_block(&doc.blocks, &id).map_or(1, zmx_lens_config));
        // 面の材料に従う状態と、その .zmx の構成
        let users: Vec<(String, usize)> = (names.iter())
            .filter(|n| own(n).is_none())
            .map(|n| (n.clone(), mc.config(&id, Some(n)).unwrap_or(zmx)))
            .collect();
        let plan = plan_glass(&users, &hits, zmx, states_only);
        out.kept.extend(plan.base_kept.then_some(j));
        out.base.extend(plan.base.map(|(_, m)| (j, m)));
        for (n, m) in &plan.writes {
            let ops = state_face_ops(&doc, n, &id, face, "material", Some(json!(m)))
                .ok_or_else(cannot)?;
            if !ops.is_empty() {
                doc = doc_ops::apply(&doc, &ops)?;
                out.ops.extend(ops);
            }
        }
    }
    Ok(out)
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
