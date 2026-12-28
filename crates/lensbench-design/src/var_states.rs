//! 並べた構成（状態）と変数の行き来: 変数の名前が構成ごとに指す所、今の値が違う構成ごとの変数への分け方、効く構成と注意の出し方

use crate::dls_spec::{VarDef, VarSpec};
use crate::var_link::{numbered, own_bounds, var_at, Place};
use lensbench_core::param::Kind;
use lensbench_core::pickup::Pickup;
use lensbench_core::{Error, Result, System};
use lensbench_optim::{Problem, Var};

/// 名前 d の変数。名前（空気の id・玉・復路の面など）が指す番号・光の向き・間隔の中身が構成で違えば、構成ごとの所を
/// その分を合わせてつなぐ（[`var_at`]）。効く構成を書いていなければ、その名前の無い構成（要素を外した状態など）には効かない
pub(crate) fn named_variable(configs: &[System], d: &VarDef) -> Result<Var> {
    let mut var = own_bounds(var_at(configs, &named_places(configs, d)?)?, d.lo, d.hi);
    // 全部の構成に効く変数は、効く構成を書かない
    if d.configs.is_none() && var.configs.as_ref().map(Vec::len) == Some(configs.len()) {
        var.configs = None;
    }
    Ok(var)
}

/// 名前 d が構成ごとに指す所（[`named_variable`]）
fn named_places(configs: &[System], d: &VarDef) -> Result<Vec<Place>> {
    let used = (d.configs.clone()).unwrap_or_else(|| (0..configs.len()).collect());
    let mut at = Vec::new();
    // 要素を外して空気で残した構成では、その空気の長さ
    let mut off = Vec::new();
    let mut missing = None;
    for c in used {
        match Place::named(c, &configs[c], &d.name) {
            Ok(q) => at.push(q),
            Err(_) if Place::kept(c, &configs[c], &d.name).is_some() => {
                off.extend(Place::kept(c, &configs[c], &d.name));
            }
            Err(e) if d.configs.is_none() && !numbered(&d.name) => missing = Some(e),
            Err(e) => return Err(e),
        }
    }
    if at.is_empty() {
        return Err(missing.unwrap_or_else(|| Error::Invalid("no configurations".into())));
    }
    at.append(&mut off);
    Ok(at)
}

/// ブロックの面の変数 `ブロック:面.種類`（[`crate::dls_spec::OptimizeParams::problem_with`]）: 効く構成のうち、そのブロックの面が通る
/// すべての面に、光の向きの符号を合わせて同じ値を当てる。種類は面の形（c・r・k・非球面・Zernike の係数）、ブロックの中の厚さ t（最後の面の後の
/// 厚さは後の空気のブロックの `id.t`）、面の後のモデルガラスの数（nd・vd・dpgf）
pub(crate) fn face_places(
    configs: &[System],
    spans: &[Vec<lensbench_project::BlockSpans>],
    d: &VarDef,
    face: lensbench_project::value_at::FaceAt,
) -> Result<Vec<Place>> {
    let name = &d.name;
    // 状態のピックアップの面の欄の名前（radius・conic）も読む
    let kind = match face.field.as_str() {
        "radius" => "r",
        "conic" => "k",
        f => f,
    };
    let (block, k) = (face.block.as_str(), face.surface);
    let cs: Vec<usize> = d
        .configs
        .clone()
        .unwrap_or_else(|| (0..configs.len()).collect());
    let mut at: Vec<Place> = Vec::new();
    let mut off: Vec<Place> = Vec::new();
    // BS を空気に替えた構成があるか（その空気は BS の中の厚さとつながっていない）
    let mut bs_air = false;
    for c in cs {
        let s = &configs[c];
        let sp = spans.get(c).map(Vec::as_slice).unwrap_or(&[]);
        let js = lensbench_project::face_surfaces(s, sp, block, k)
            .map_err(|e| Error::Invalid(format!("variable {name}: {e}")))?;
        // 外して空気で残した構成では、その空気の長さ
        if js.is_empty() {
            off.extend(Place::kept(c, s, name));
            bs_air |= matches!(Kind::parse(kind), Ok(Kind::Thick))
                && s.air_splitters.iter().any(|b| b == block);
        }
        // ブロックの最後の面の後の厚さは後のブロック（空気）のもの
        let last = !js.is_empty() && lensbench_project::face_surfaces(s, sp, block, k + 1).is_err();
        for j in js {
            // 往復の 2 回目からの面は最初の面のピックアップ（展開がつなぐ）なので、最初の面に当てれば従う
            let q = s.param(&format!("{j}.{kind}"))?;
            // モデルガラスの数は面の後の媒質のもの: 復路では 1 つ前に通る面にある。材料のピックアップの先は元の面に従う
            if q.kind.is_model_glass() {
                let g = match in_back(sp, block, j) {
                    false => Some(j),
                    true => (0..j).rev().find(|&g| !s.surfaces[g].is_coord_break()),
                };
                let own = |g: &usize| {
                    let picked = |x: &Pickup| x.dst == *g && x.what == Kind::Dn;
                    !s.surfaces[*g].is_mirror() && !s.pickups.iter().any(picked)
                };
                if let Some(g) = g.filter(own) {
                    at.push(Place::of(c, s, s.param(&format!("{g}.{kind}"))?));
                }
                continue;
            }
            let pk = if q.kind == Kind::Radius {
                Kind::Curv
            } else {
                q.kind
            };
            if s.pickups.iter().any(|x| x.dst == j && x.what == pk) {
                continue;
            }
            if q.kind == Kind::Thick && last {
                return Err(Error::Invalid(format!(
                    "variable {name}: the thickness after the last surface of block {block} belongs to the next block (vary the air block, id.t)"
                )));
            }
            if !matches!(
                q.kind,
                Kind::Curv
                    | Kind::Radius
                    | Kind::Conic
                    | Kind::Asph(_)
                    | Kind::Zern(_)
                    | Kind::Thick
            ) {
                return Err(Error::Invalid(format!(
                    "variable {name}: a block face variable takes a surface shape (c, r, k, aspheric or Zernike terms), the thickness inside the block (t), or a number of a model glass (nd, vd, dpgf)"
                )));
            }
            let to = Place::of(c, s, q);
            // 裏から通る面の形は、表から通るときと符号が逆（厚さは往路の 1 回だけなので、ここには来ない）
            let back = in_back(sp, block, j);
            let shape = !matches!(q.kind, Kind::Conic | Kind::Thick);
            at.push(if back && shape { to.flipped() } else { to });
        }
        // 厚さは面の形と違い、復路では別の間隔になる。往路の 1 回だけ通るブロックに限る
        if at
            .iter()
            .filter(|x| x.config == c && x.param.kind == Kind::Thick)
            .count()
            > 1
        {
            return Err(Error::Invalid(format!(
                "variable {name}: block {block} is passed more than once, so its thickness can't be a variable"
            )));
        }
    }
    if at.is_empty() {
        return Err(Error::Invalid(format!(
            "variable {name}: block {block} is in none of the configurations"
        )));
    }
    if bs_air {
        return Err(Error::Invalid(format!(
            "variable {name}: the thickness inside BS {block} can't be varied together with a state that replaces the BS with air (that air keeps its length)"
        )));
    }
    at.append(&mut off);
    Ok(at)
}

/// 面 j がブロック block の復路の面か
fn in_back(sp: &[lensbench_project::BlockSpans], block: &str, j: usize) -> bool {
    (sp.iter().filter(|b| b.id == block)).any(|b| b.back.iter().any(|r| r[0] <= j && j <= r[1]))
}

/// 変数 d が構成ごとに指す所
pub(crate) fn places(
    configs: &[System],
    spans: &[Vec<lensbench_project::BlockSpans>],
    d: &VarDef,
) -> Result<Vec<Place>> {
    match lensbench_project::face_var(&d.name) {
        Some(face) => face_places(configs, spans, d, face),
        None => named_places(configs, d),
    }
}

/// 効く構成（省けば全部）で今の値が違う変数を、値の同じ構成ごとの変数に分ける（ズームの群の移動・状態が変えている間隔や
/// 曲率。効く構成を書いた `Full` になる）。分けた変数は構成ごとに別の値へ動く。名前の引けない変数はそのまま（問題を作るときに
/// 誤りになる）。spans は [`crate::dls_spec::OptimizeParams::problem_with`] と同じ
pub fn split_by_value(
    vars: &mut Vec<VarSpec>,
    configs: &[System],
    spans: &[Vec<lensbench_project::BlockSpans>],
) {
    if configs.len() < 2 {
        return;
    }
    // 値の違う構成の組（1 つなら分けない）
    let groups = |v: &VarSpec| -> Result<(VarDef, Vec<Vec<usize>>)> {
        let d = v.resolve(configs.len())?;
        let mut out: Vec<(Place, Vec<usize>)> = Vec::new();
        for p in places(configs, spans, &d)? {
            // 1 つの構成の 2 つ目からの所（往復で通る面）は、最初の所と同じ値
            if out.iter().any(|g| g.1.contains(&p.config)) {
                continue;
            }
            let mut to = None;
            for (i, g) in out.iter().enumerate() {
                if p.same_own(&g.0, configs)? {
                    to = Some(i);
                    break;
                }
            }
            match to {
                Some(i) => out[i].1.push(p.config),
                None => out.push((p, vec![p.config])),
            }
        }
        let mut out: Vec<Vec<usize>> = out.into_iter().map(|g| g.1).collect();
        out.iter_mut().for_each(|g| g.sort_unstable());
        out.sort();
        Ok((d, out))
    };
    *vars = std::mem::take(vars)
        .into_iter()
        .flat_map(|v| match groups(&v) {
            Ok((d, g)) if g.len() > 1 => (g.into_iter())
                .map(|c| VarSpec::Full {
                    name: d.name.clone(),
                    lo: d.lo.is_finite().then_some(d.lo),
                    hi: d.hi.is_finite().then_some(d.hi),
                    configs: Some(c.into_iter().map(|k| k + 1).collect()),
                })
                .collect(),
            _ => vec![v],
        })
        .collect();
}

/// 構成ごとに分けた変数（[`split_by_value`]。同じ名前で並ぶ）が、違う値 x0 から同じ値 x に着いたときの注意: 評価関数に構成を
/// 分ける物（構成ごとの焦点距離の目標など）が無く、ズームなら全部の状態が同じ位置になっている
pub(crate) fn merged_notes(names: &[String], x0: &[f64], x: &[f64]) -> Vec<String> {
    let spread = |name: &String, v: &[f64]| {
        let of = (names.iter().zip(v)).filter(|(n, _)| *n == name);
        let (lo, hi) = of.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), (_, x)| {
            (lo.min(*x), hi.max(*x))
        });
        hi - lo
    };
    let first = |(i, n): &(usize, &String)| names.iter().position(|m| m == *n) == Some(*i);
    let same: Vec<&str> = (names.iter().enumerate())
        .filter(first)
        .filter(|(_, n)| {
            let d = spread(n, x0);
            d > 0.0 && spread(n, x) < 1e-3 * d
        })
        .map(|(_, n)| n.as_str())
        .collect();
    if same.is_empty() {
        return Vec::new();
    }
    vec![format!(
        "{}: the states started from different values and all ended at the same value, because nothing in the merit function keeps them apart (add a term per state, such as a focal length target, or solve the zoom curves)",
        same.join(", ")
    )]
}

/// 変数の効く構成（1 始まり、変数の順。全部の構成に効けば None）
pub fn var_configs(p: &Problem) -> Vec<Option<Vec<usize>>> {
    let n = p.configs.len();
    (p.vars.iter())
        .map(|v| {
            let on: Vec<usize> = (0..n).filter(|&c| v.acts(c)).map(|c| c + 1).collect();
            (on.len() < n).then_some(on)
        })
        .collect()
}
