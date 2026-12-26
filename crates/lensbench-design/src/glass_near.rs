//! 近い実在のガラス: 面の今の媒質（モデルガラス・屈折率だけの媒質・ガラス）の実効の nd・vd・ΔPgF に近いガラスを近い順に並べ、
//! 替えただけのとき（ほかは動かさない）の評価関数の値を添える。
//!
//! 近さと実効の nd・vd はガラスの置き換え（[`crate::glass_sub`]）と同じ。置き換えのほうは候補ごとに最適化し直して系を変え、
//! こちらは系を変えずに候補を見せるだけ。系の波長が分散式の範囲の外に出るガラスも、そうと分かるように並べる（値は添えない）。

use lensbench_core::error::Result;
use lensbench_core::glass::Glass;
use lensbench_core::material::Material;
use lensbench_core::param::Kind;
use lensbench_core::pickup::Pickup;
use lensbench_core::{invalid, par, System};
use lensbench_optim::Problem;

use crate::glass_sub::{
    effective_dpgf, effective_nd_vd, glass_values, with_glass, Closeness, STATUS_NAMES,
};

/// 候補 1 つ
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct NearGlass {
    /// 面に書く名前（系のガラスカタログから名前だけで引けなければ `名前@カタログ`）
    pub glass: String,
    pub catalog: String,
    /// 系の温度・気圧での nd・vd と、カタログの ΔPgF
    pub nd: f64,
    pub vd: f64,
    pub dpgf: f64,
    /// 候補 − 今の値（屈折率だけの媒質は分散が無いので vd の差は無し）
    pub dnd: f64,
    pub dvd: Option<f64>,
    pub ddpgf: f64,
    /// 近さ √((Δnd / nd_step)² + (Δvd / vd_step)² …)（小さいほど近い）
    pub distance: f64,
    /// 系の波長がすべて分散式の範囲に入るか（範囲の無いガラスは true）
    pub in_range: bool,
    /// 分散式の範囲 [µm]
    pub range_um: Option<[f64; 2]>,
    /// 相対価格（カタログに無ければ無し）
    pub cost: Option<f64>,
    /// カタログの状態（standard・preferred・obsolete・special・melt）
    pub status: Option<String>,
    /// このガラスに替えただけのときの評価関数の値（範囲の外・計算できないときは無し）
    pub merit: Option<f64>,
}

/// 面 1 つの候補
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct NearSurface {
    pub surface: usize,
    /// 面の名前（`L1:0` など）
    pub name: Option<String>,
    /// 同じ玉の同じ所を通るほかの面（復路など）。いっしょに替えて値を出す
    pub also: Vec<usize>,
    pub material: String,
    /// 今の媒質の実効の nd・vd・ΔPgF（屈折率だけの媒質は vd 無し）
    pub nd: f64,
    pub vd: Option<f64>,
    pub dpgf: f64,
    pub glasses: Vec<NearGlass>,
}

/// 近い実在のガラスの結果
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct NearOut {
    /// 今の系の評価関数の値
    pub merit0: Option<f64>,
    pub surfaces: Vec<NearSurface>,
    /// どの面も一番近いガラス（範囲に入るもの）に替えたときの評価関数の値（面が 2 つ以上のとき）
    pub merit_all: Option<f64>,
    pub notes: Vec<String>,
}

/// 面 j の媒質が、どのブロックの何番目の間隔か（`L1:0` は L1 の 0、逆向きに通る `L1:1:back` の後ろも L1 の 0）
fn gap_of(s: &System, j: usize) -> Option<(&str, usize)> {
    let mut t = s.surface_name(j)?.split(':');
    let (id, i) = (t.next()?, t.next()?.parse::<usize>().ok()?);
    match t.next() {
        Some("back") => Some((id, i.checked_sub(1)?)),
        _ => Some((id, i)),
    }
}

/// 面 j と同じ玉の同じ所を通り、材料も同じほかの面
fn same_gap(s: &System, j: usize) -> Vec<usize> {
    let Some(at) = gap_of(s, j) else {
        return Vec::new();
    };
    (1..s.image())
        .filter(|&k| k != j && gap_of(s, k) == Some(at) && s.surfaces[k].mat == s.surfaces[j].mat)
        .collect()
}

/// モデルガラスの面（同じ玉の同じ所を通る面は初めの 1 つ）
pub fn model_surfaces(s: &System) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    for j in 1..s.image() {
        let d = &s.surfaces[j];
        if matches!(d.mat, Material::Model { .. })
            && !d.ignore
            && picked_from(s, j).is_none()
            && !same_gap(s, j).iter().any(|k| out.contains(k))
        {
            out.push(j);
        }
    }
    out
}

/// 面 j の材料をピックアップで決めている元の面
fn picked_from(s: &System, j: usize) -> Option<usize> {
    let of = |q: &&Pickup| q.dst == j && q.what == Kind::Dn;
    s.pickups.iter().find(of).map(|q| q.src)
}

/// 面 surfaces のそれぞれに、候補の表 pool（面に書く名前とガラス）から近い count 個。それが全部範囲の外なら、範囲に入る
/// 一番近いガラスを後ろに 1 つ足す。材料がピックアップの面は断る（替えても元の面の材料に戻る）。merit は系 1 つの評価関数
/// （変数は見ない。無ければ値を添えない）
pub fn near(
    s: &System,
    surfaces: &[usize],
    pool: &[(String, Glass)],
    count: usize,
    closeness: &Closeness,
    merit: Option<&Problem>,
) -> Result<NearOut> {
    closeness.check()?;
    if count == 0 {
        invalid!("count must be 1 or more");
    }
    let value = |t: System| -> Option<f64> {
        let p = merit?;
        let v = p.with_configs(vec![t]).merit(&[]).ok()?;
        v.is_finite().then_some(v)
    };
    let replaced = |t: &System, j: usize, also: &[usize], (n, g): &(String, Glass)| {
        let mut t = t.clone();
        for &k in std::iter::once(&j).chain(also) {
            t = with_glass(&t, k, n, g)?.0;
        }
        Ok::<_, lensbench_core::Error>(t)
    };
    let values: Vec<_> = pool
        .iter()
        .filter(|(_, g)| !g.no_substitute)
        .filter_map(|e| Some((e, glass_values(s, &e.1)?)))
        .collect();
    let mut out = Vec::new();
    let mut all = Some(s.clone());
    for &j in surfaces {
        if j == 0 || j >= s.image() {
            invalid!("surface {j} to find glasses for (1 to {})", s.image() - 1);
        }
        if let Some(k) = picked_from(s, j) {
            invalid!("surface {j}: the material is picked up from surface {k} (look for glasses for that surface)");
        }
        let (nd, vd) = effective_nd_vd(s, j)?;
        let dpgf = effective_dpgf(s, j);
        let also = same_gap(s, j);
        let mut v: Vec<_> = values
            .iter()
            .map(|(e, x)| (closeness.distance2(x.nv, (nd, vd, dpgf)), *e, x))
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1 .0.cmp(&b.1 .0)));
        let first = v.iter().position(|x| x.2.in_range);
        let beyond = first.filter(|&i| i >= count).map(|i| v[i]);
        v.truncate(count);
        v.extend(beyond);
        if let Some(t) = all.take() {
            let best = v.iter().find(|(_, _, x)| x.in_range);
            all = best.and_then(|(_, e, _)| replaced(&t, j, &also, e).ok());
        }
        let merits = par::map_or_cancel(&v, |(_, e, x)| {
            let t = (x.in_range && merit.is_some()).then(|| replaced(s, j, &also, e));
            value(t?.ok()?)
        })?;
        let glasses = v.iter().zip(merits).map(|((d2, (name, g), x), merit)| {
            let (gn, gv, gp) = x.nv;
            NearGlass {
                glass: name.clone(),
                catalog: g.catalog.clone(),
                nd: gn,
                vd: gv,
                dpgf: gp,
                dnd: gn - nd,
                dvd: vd.is_finite().then_some(gv - vd),
                ddpgf: gp - dpgf,
                distance: d2.sqrt(),
                in_range: x.in_range,
                range_um: g.ld,
                cost: g.props.and_then(|p| p.cost()),
                status: (g.status)
                    .and_then(|k| STATUS_NAMES.get(k as usize))
                    .map(|t| t.to_string()),
                merit,
            }
        });
        out.push(NearSurface {
            surface: j,
            name: s.surface_name(j).map(str::to_string),
            material: s.surfaces[j].mat.name(),
            nd,
            vd: vd.is_finite().then_some(vd),
            dpgf,
            glasses: glasses.collect(),
            also,
        });
    }
    Ok(NearOut {
        merit0: value(s.clone()),
        merit_all: (surfaces.len() > 1).then(|| value(all?)).flatten(),
        surfaces: out,
        notes: Vec::new(),
    })
}
