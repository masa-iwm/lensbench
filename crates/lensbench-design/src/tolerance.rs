//! モンテカルロ公差の設定の JSON と、結果の JSON。CLI の `tolerance`・serve の `tolerance`・Python の
//! `System.tolerance` で同じ形を使う。計算は [`crate::montecarlo`]。
//!
//! 設定は [`crate::tol_spec::TolSpec`] の型で読む（スキーマ `docs/schema/tolerance.schema.json`、知らないキーは誤り）。
//!
//! 設定（すべて省略可。省くと「一般」の公差の組をすべての玉に、ピントを補償子にせず、RMS 波面で 100 回）:
//!
//! | キー | 意味 |
//! |---|---|
//! | `trials` | 試行の数（100）。0 なら感度だけ |
//! | `seed` | 乱数の種（1）。同じ種なら同じ結果（スレッド数によらない） |
//! | `dist` | 既定の分布（"normal"）: "uniform"・"normal"（範囲の端が ±2σ）・"normal:3"・"end"（端の値を半々） |
//! | `radial` | 偏心・傾き・くさびの x・y を組にして、円の中で引く（省けば組にしない）。`{}` は円の中で一様、`{"dist": "normal"}`・`{"dist": "normal:σの数"}` は等方の 2 次元正規分布を円で切ったもの（σ = 公差 / σの数、既定 2）。隣り合う x・y の公差（同じ面・玉・群の dx と dy、tx と ty）が対象で、大きさが公差以下になる（x・y 別々では角で √2 倍まで）。組の分布は `dist` によらない |
//! | `preset` | 玉の既定の公差の組: "commercial"（一般）・"precision"（精密）・"high"（高精度）・"none" |
//! | `wedge_face` | くさびを入れる面（"back"）: "back" は玉の後ろの面、"front" は前の面。前・後ろは玉のもとの向き（カタログ・.zmx の向き）で、ブロックを裏返して置いても（`reversed`）、鏡で往復しても同じ面。玉ごとには `lenses` の {"wedge_face": "front"} |
//! | `catalog` | カタログの玉（プロジェクトのレンズカタログのブロック）はカタログの玉の公差（[`catalog_lens_tol`]、`catalog_tols`）を既定にする（true） |
//! | `catalog_tols` | メーカーごとの公差 {"メーカー": {玉の公差と外径・焦点距離の条件つきの rules}}（[`catalog_rule`]。名前は大文字小文字・空白・記号を無視して、ブロックのメーカー名に含まれれば合う。複数が合えばいちばん長い名前。"*" はほか） |
//! | `lenses` | 玉ごとの上書き {"名前": {玉の公差} か 組の名前 か null（公差なし）}。名前はブロックの id か lens1 …。"*" は全部の玉（組への上書き。カタログの玉の曲率半径・焦点距離・中心厚・くさびはカタログの玉の公差のまま。[`LensDefaults`]） |
//! | `groups` | 群・ブロックの公差 {"名前": {"decenter", "tilt", "shift"}}。玉 1 つのブロックでは玉の公差（`lenses`）と別に足す（組立の公差。名前は「G1 group decenter x」など） |
//! | `tols` | 個別の公差の並び（下） |
//! | `compensators` | 補償子（"9.t"・"G1.shift=-1:1"、または {"param", "lo", "hi", "configs"}。configs は効く構成の番号（1 から）の並びで、省くと全構成で同じ値（今の値が構成で違えば、同じだけ動かす）。構成ごとに別の値にするときは構成ごとに 1 つずつ書く） |
//! | `comp_iters` | 補償子の DLS の反復の上限（10） |
//! | `merit` | 評価関数: "wavefront"（既定）・"spot"・"none"（terms だけ） |
//! | `rings`・`reference` | 既定の評価関数の瞳のリング数（3）・基準（"centroid"・"chief"） |
//! | `terms` | 足す評価関数の項（[`crate::merit`] の形。MTF・近軸量など） |
//! | `along` | 動き（プロジェクトの `motions`）に沿った評価 {"motion", "points", "cam", "focus"}。[`place_along`] |
//! | `stopped_as_vignetted` | 止まった光線を、けられた光線と同じく除く（false は誤り） |
//! | `sensitivity` | 公差ごとの感度も求める（true） |
//! | `percentiles` | 出す百分位（[50, 80, 90, 95, 98]） |
//! | `samples` | 試行ごとのずれと値も返す（false） |
//!
//! 玉の公差 {"radius_rel", "focal_rel", "thickness", "wedge", "wedge_face", "dn", "disp", "decenter", "tilt", "space"}
//! （[`LensTol`]。比・mm・deg。書いた項目だけ既定の組を上書きする。`lenses` では "preset" も書け、その組の値を元にして
//! 書いた項目だけ替える）。
//!
//! 個別の公差: {"param": "3.t"} か {"params": ["2.r", "3.r"]} に、`pm`（±）か `lo`・`hi`、`relative`（比、false）、
//! `dist`、`label`、`configs`（効く構成の番号の並び。1 から、省けば全構成に同じずれ）、`scale`（パラメータごとにずれに掛ける数の並び。往復する面の厚さのように逆の符号で与えるとき -1）。
//! 向きを試行ごとに乱数で決める公差は、後ろにパラメータの無い補助の公差を並べる（.zmx の公差の表から作る。感度には出ない）:
//! {"dist": "dir_angle"} 1 つでパラメータ 2 つの公差を大きさ |ずれ|・一様な向きの組に（大きさは 0 を中心に ±max(|lo|, |hi|) で引く）、
//! {"dist": "dir_comp"} をパラメータの数だけ並べると、各パラメータが端のときの √Σ² の大きさで乱数の向きに。パラメータ付きの
//! {"param": "2.a16", "dist": "dir_angle"} は値を 0〜360 の一様で引く（感度には出ない）。
//! "j.nd"・"j.vd" は面 j のガラスの d 線の屈折率・アッベ数のずれ（OpticStudio の TIND・TABB と同じくモデルガラスの式で
//! 波長ごとの変化を決め、面の dnd・dvd に足す。[`glass_shift`]）。
//!
//! "j.irr" は面 j の不規則性（値は µm。面の誤差にそのまま足すので、どの種類の面でも、もう誤差のある面でも使える。近軸の量には
//! 入らない。[`crate::irregularity`]）。形は球面収差と非点収差が半々で値は PV、非点収差の向きは試行ごとに一様。
//! `zernike` {"order": "standard"・"fringe", "from", "to"} を足せば Zernike の項: standard は値が RMS で、試行では項の割合が
//! 乱数（RMS はいつも上限）、fringe はどの項も値/√(項の数)。`params` に面を並べると、最初の面と同じ誤差をほかの面にも与える（同じ物を
//! 通る面。プロジェクトの往復する系では、並べなくても同じ面に入る）。
//!
//! 鏡の `back` で同じ玉を往復する系では、玉の公差の組は往きと戻りの面に同じ誤差を与える（曲率・くさびは同じ面、
//! 厚さ・間隔は戻りで逆の符号、偏心・傾きは往復の範囲を持つブロックの動き）。玉の名前はブロックの id。
//!
//! 光源の波長のずれは {"param": "wave", "pm": 0.01}（µm。すべての波長を試行ごとに同じだけずらし、全媒質の屈折率が
//! その波長の値になる）。1 つの波長だけなら "wave1" など（1 から）。

use std::collections::{HashMap, HashSet};

use crate::irregularity::{self, Item};
use crate::montecarlo::{
    self as tolerance, CompMode, Dist, GlassShift, GroupTol, Inverse, InverseTarget, LensTol,
    McMethod, McResult, McSpec, Tol,
};
use lensbench_analysis::sweep::RmsRef;
use lensbench_core::catalog::VendorKey;
use lensbench_core::param::{Kind, Param};
use lensbench_core::System;
use lensbench_optim::{DefaultMerit, DlsOpts, Link, Problem, Var};
use serde_json::{json, Value};

use crate::term_spec::RefName;
pub use crate::tol_along::{cam_values, place_along, AlongSystems};
pub use crate::tol_report::ToleranceReport;
use crate::tol_report::{
    fin, CompStats, ConfigStats, CorrInfo, InverseInfo, InverseTolInfo, Sample, SensInfo,
    StatsInfo, TermStats, TiltStats, TolInfo,
};
use crate::tol_spec::{
    self, CatEntry, CompModeName, Face, MeritName, MethodName, TolItem, TolSpec, VarSpec,
};
use crate::var_link::{own_bounds, var_at, Place};
use lensbench_project::lenient;

use lensbench_project::{each_block, Block, LensSource, Project};

/// カタログの玉の既定の公差（メーカーによらない目安）: 中心厚 ±0.1 mm・焦点距離 ±2%・芯取り 5′。偏心・傾き・間隔は
/// 組立の公差なので、既定の組（`preset`）の値を使う。メーカーごとの公表値は `catalog_tols` で与える
/// （[`catalog_rule`]）
pub fn catalog_lens_tol(base: LensTol) -> LensTol {
    LensTol {
        radius_rel: 0.0,
        focal_rel: 0.02,
        thickness: 0.1,
        wedge: 5.0 / 60.0,
        ..base
    }
}

/// `catalog_tols` の 1 つのメーカーの値を、形 g（外径・焦点距離 [mm]・ガラスの枚数）の玉に当てる。値は玉の公差の項目
/// （[`LensTol`] の名前）に、`rules`（外径・焦点距離の条件つきの上書きの並び。前から順に、条件が合うものを当てる）:
///
/// ```json
/// {"thickness": 0.1, "focal_rel": 0.01, "wedge": 0.05,
///  "rules": [{"dia_lt": 10, "focal_rel": 0.02}, {"dia_le": 12, "thickness": 0.05}, {"efl_gt": 10, "wedge": 0.0167}]}
/// ```
///
/// 条件は `dia_lt` `dia_le` `dia_gt` `dia_ge` `efl_lt` `efl_le` `efl_gt` `efl_ge`（焦点距離は絶対値で比べる）と
/// `cemented`（true は貼り合わせ = ガラスが 2 枚以上の玉、false は単レンズ）。
/// 1 つの規則に条件が複数あればすべてを満たすとき。外径・焦点距離が分からない（NaN）と条件は満たさない
pub fn catalog_rule(
    v: &Value,
    base: LensTol,
    g: LensGeom,
    what: &str,
) -> lensbench_core::Result<Option<LensTol>> {
    let e: Option<CatEntry> = lenient::from_json(v, what)?;
    cat_entry(e.as_ref(), base, g, what)
}

/// [`catalog_rule`] の型にした値
fn cat_entry(
    e: Option<&CatEntry>,
    base: LensTol,
    g: LensGeom,
    what: &str,
) -> lensbench_core::Result<Option<LensTol>> {
    Ok(match e {
        None => None,
        Some(CatEntry::Preset(p)) => Some(tol_spec::preset(p, base).map_err(|e| e.at(what))?),
        Some(CatEntry::Fields(f)) => {
            let mut t = f.apply(base);
            for r in f.rules.iter().flatten() {
                if r.matches(g.dia, g.efl, g.glasses) {
                    t = r.fields().apply(t);
                }
            }
            Some(t)
        }
    })
}

/// 玉の形（[`catalog_rule`] の条件）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LensGeom {
    /// 外径 [mm]（面の半径の最大の 2 倍）
    pub dia: f64,
    /// 主波長の焦点距離 [mm]
    pub efl: f64,
    /// ガラスの枚数（貼り合わせなら 2 以上）
    pub glasses: usize,
}

impl LensGeom {
    pub const UNKNOWN: LensGeom = LensGeom {
        dia: f64::NAN,
        efl: f64::NAN,
        glasses: 1,
    };
}

/// 玉ごとの上書き（`lenses`）の無いときの玉の公差: 組（`preset`）に `lenses` の "*" を当てたもの。カタログの玉は、曲率半径・
/// 焦点距離・中心厚・くさびをカタログの玉の公差（[`catalog_lens_tol`]、`catalog_tols`）に替える（`catalog` のとき）
pub struct LensDefaults<'a> {
    /// カタログの玉でない玉の公差
    pub base: LensTol,
    catalog: bool,
    /// メーカー名（[`VendorKey::matches`]: 大文字小文字・空白・記号を無視して、ブロックのメーカー名に含まれれば合う。
    /// 複数が合えばいちばん長い（具体的な）名前。"*" はほかのすべて）→ 公差
    vendors: Vec<(&'a str, VendorKey, Option<&'a CatEntry>)>,
}

impl<'a> LensDefaults<'a> {
    pub fn new(m: &'a TolSpec) -> lensbench_core::Result<LensDefaults<'a>> {
        let mut base = LensTol::preset(m.lens_set())?;
        // ここでの wedge_first は玉のもとの向きで前の面か。系の面の順へは spec_from_read が直す
        base.wedge_first = m.wedge_face == Face::Front;
        if let Some(x) = m.lenses.as_ref().and_then(|l| l.get(ALL)) {
            base = match x {
                Some(x) => x.apply(base).map_err(|e| e.at("lenses.*"))?,
                None => LensTol {
                    wedge_first: base.wedge_first,
                    ..Default::default()
                },
            };
        }
        Ok(LensDefaults {
            base,
            catalog: m.catalog_lenses(),
            vendors: (m.catalog_tols.iter().flatten())
                .map(|(k, x)| (k.as_str(), VendorKey::new(k), x.as_ref()))
                .collect(),
        })
    }

    /// 形 g の玉の公差。vendor はカタログの玉のメーカー（カタログの玉でなければ None）
    pub fn of(&self, vendor: Option<&str>, g: LensGeom) -> lensbench_core::Result<LensTol> {
        let Some(vd) = vendor.filter(|_| self.catalog) else {
            return Ok(self.base);
        };
        let u = VendorKey::new(vd);
        let hit = (self.vendors.iter())
            .filter(|(k, key, _)| *k != ALL && !key.is_empty() && u.matches(key))
            .max_by_key(|(_, key, _)| key.as_str().len())
            .or_else(|| self.vendors.iter().find(|(k, _, _)| *k == ALL));
        let t = catalog_lens_tol(self.base);
        match hit {
            Some((k, _, x)) => {
                Ok(cat_entry(*x, t, g, &format!("catalog_tols.{k}"))?.unwrap_or_default())
            }
            None => Ok(t),
        }
    }
}

/// `lenses`・`catalog_tols` の「ほかの全部」の名前
pub const ALL: &str = "*";

/// 玉の名前（lens1 … と、同じ範囲のブロックの id）→ 玉の形
pub fn lens_geometry(s: &System) -> HashMap<String, LensGeom> {
    let mut m = HashMap::new();
    let Ok(els) = lensbench_core::elements::split(s) else {
        return m;
    };
    let lenses: Vec<_> = els
        .iter()
        .filter(|e| e.kind == lensbench_core::elements::Kind::Lens)
        .collect();
    for (k, e) in lenses.iter().enumerate() {
        let dia = 2.0 * e.surfaces.iter().map(|d| d.semi).fold(0.0, f64::max);
        let glasses = e
            .surfaces
            .iter()
            .take(e.surfaces.len().saturating_sub(1))
            .filter(|d| d.mat.is_medium() && !d.mat.is_air())
            .count()
            .max(1);
        let g = LensGeom {
            dia,
            efl: e.efl(s.primary),
            glasses,
        };
        // 自動の玉は範囲で探す（同じ名前のブロックがあると、自動の玉の名前は lens{k} ではない）
        let span = [e.from, e.from + e.surfaces.len() - 1];
        let hit = |u: &&lensbench_core::units::Unit| u.auto && u.spans.contains(&span);
        if let Some(u) = s.units.iter().find(hit) {
            // 往復する玉の形は、最初にガラスを通る範囲から
            if m.contains_key(&u.name) {
                continue;
            }
            for v in s
                .units
                .iter()
                .filter(|v| !v.auto && (v.spans == u.spans || v.spans.first() == u.spans.first()))
            {
                m.insert(v.name.clone(), g);
            }
            m.insert(u.name.clone(), g);
            continue;
        }
        let auto = format!("lens{}", k + 1);
        if s.find_unit(&auto).is_none_or(|i| s.units[i].auto) {
            m.insert(auto, g);
        }
    }
    // 置き方つきで往復する玉のブロックは、範囲が座標ブレークを含むので上では合わない
    for l in crate::montecarlo::lens_units(s) {
        if let Some(&g) = m.get(&s.units[l.auto].name) {
            m.entry(l.name).or_insert(g);
        }
    }
    m
}

/// プロジェクトのレンズカタログの玉: ブロックの id → メーカー
pub fn catalog_vendors(p: &Project) -> HashMap<String, String> {
    let mut m = HashMap::new();
    each_block(&p.blocks, &mut |b| {
        if let Block::Lens {
            id,
            source: LensSource::Catalog { vendor, .. },
            ..
        } = b
        {
            m.insert(id.clone(), vendor.clone());
        }
    });
    m.remove("");
    m
}

/// 裏返して置いた玉のブロックの id（`reversed` の玉。カタログの品の取り込みは、品の中の玉も裏返っていれば元の向きなので
/// 入れない。系の印（[`lensbench_core::units::Unit::flipped`]）で分かる。[`spec_from_json_with`] の reversed に渡す）
pub fn reversed_lenses(p: &Project) -> HashSet<String> {
    let mut m = HashSet::new();
    each_block(&p.blocks, &mut |b| {
        if let Block::Lens {
            id, reversed: true, ..
        } = b
        {
            m.insert(id.clone());
        }
    });
    m.remove("");
    m
}

/// "9.t"・"G1.shift=-1:1"・{"param", "lo", "hi", "configs"}
/// 補償子の変数。構成で光の向き・合わさった間隔の中身が違えば、その分を合わせてつなぐ（[`var_at`]）。apart なら（構成ごとに
/// 違う公差がある）、どの構成でも今の値に同じだけ足す（1 つの値をそろえて当てると、構成ごとのずれが消えるため）
fn var_from(v: &VarSpec, all: &[System], apart: bool) -> lensbench_core::Result<Var> {
    let (spec, lo, hi, configs) = match v {
        VarSpec::Text(t) => match t.split_once('=') {
            Some((a, r)) => {
                let (l, h) = r
                    .split_once(':')
                    .ok_or_else(|| format!("the range of compensator {t} is min:max"))?;
                let n = |x: &str, d: f64| -> lensbench_core::Result<f64> {
                    if x.trim().is_empty() {
                        Ok(d)
                    } else {
                        x.trim()
                            .parse()
                            .map_err(|_| format!("range {x} of compensator {t}").into())
                    }
                };
                let (l, h) = (n(l, f64::NEG_INFINITY)?, n(h, f64::INFINITY)?);
                (a.trim().to_string(), l, h, None)
            }
            None => (t.trim().to_string(), f64::NEG_INFINITY, f64::INFINITY, None),
        },
        VarSpec::Obj(o) => {
            if o.configs.iter().flatten().any(|&k| k == 0) {
                return Err(format!(
                    "compensator {}: configs must be a list of configuration numbers (from 1)",
                    o.param
                )
                .into());
            }
            (
                o.param.clone(),
                o.lo.unwrap_or(f64::NEG_INFINITY),
                o.hi.unwrap_or(f64::INFINITY),
                o.configs
                    .as_ref()
                    .map(|c| c.iter().map(|k| k - 1).collect::<Vec<_>>()),
            )
        }
    };
    let used: Vec<usize> = match &configs {
        Some(c) => c.iter().copied().filter(|&k| k < all.len()).collect(),
        None => (0..all.len()).collect(),
    };
    let at = used
        .iter()
        .map(|&k| Place::named(k, &all[k], &spec))
        .collect::<lensbench_core::Result<Vec<_>>>()?;
    same_surface(&spec, &at)?;
    let mut v = var_at(all, &at)?;
    if apart && at.len() > 1 {
        let mut links = Vec::new();
        for c in 0..all.len() {
            let mut own = v.params_in(c);
            own.dedup_by_key(|x| x.0);
            for (param, _) in own {
                let l = v.links.iter().find(|l| l.config == c && l.param == param);
                links.push(Link {
                    config: c,
                    param,
                    scale: l.map_or(1.0, |l| l.scale),
                    part: true,
                });
            }
        }
        // 値を読む構成を先頭に
        let (c, p, _) = v.source(all.len());
        links.sort_by_key(|l| (l.config, l.param) != (c, p));
        v = Var {
            configs: Some(Vec::new()),
            links,
            ..v
        };
    }
    let v = own_bounds(v, lo, hi);
    Ok(match configs {
        // 書いた構成のほか、つないだ構成が無ければ書いたまま
        Some(c) if v.links.is_empty() => v.in_configs(c),
        None if v.links.is_empty() => Var { configs: None, ..v },
        _ => v,
    })
}

/// 名前 n の所 at が、どの構成でも同じ面の番号か（公差は 1 つの面の番号をどの構成にも使う）
fn same_surface(n: &str, at: &[Place]) -> lensbench_core::Result<()> {
    if at.windows(2).any(|w| w[0].param != w[1].param) {
        return Err(format!("{n} is on different surface numbers in the configurations").into());
    }
    Ok(())
}

/// 名前 n のパラメータ。1 つの面の番号を構成 acts（None は全部）のどれにも使うので、名前が指す面の番号が構成で違えば誤り
fn same_param(
    n: &str,
    configs: &[&System],
    acts: Option<&[usize]>,
) -> lensbench_core::Result<Param> {
    same_param_as(n, n, configs, acts)
}

/// [`same_param`] の、誤りの文に出す名前 n と、引く名前 find が別のもの
fn same_param_as(
    n: &str,
    find: &str,
    configs: &[&System],
    acts: Option<&[usize]>,
) -> lensbench_core::Result<Param> {
    let at = configs
        .iter()
        .enumerate()
        .filter(|(k, _)| acts.is_none_or(|a| a.contains(k)))
        .map(|(k, s)| Place::named(k, s, find))
        .collect::<lensbench_core::Result<Vec<_>>>()?;
    let first = at.first().ok_or("no configurations")?;
    same_surface(n, &at)?;
    // ずれの向きも 1 つなので、光の向きが構成で違う面（反射の数が違う）には当てられない
    if at.iter().any(|p| p.sign != first.sign) {
        return Err(other_mirrors(n));
    }
    Ok(first.param)
}

fn other_mirrors(n: &str) -> lensbench_core::Error {
    format!(
        "{n} is after a different number of mirrors in the configurations, so one tolerance can't be used for all of them"
    )
    .into()
}

/// 個別の公差 m の効く構成（0 から。None は全部）。n は構成の数、i は公差の番号（誤りの文）
fn acts_of(m: &TolItem, n: usize, i: usize) -> lensbench_core::Result<Option<Vec<usize>>> {
    let Some(c) = &m.configs else {
        return Ok(None);
    };
    if c.is_empty() || c.iter().any(|&k| k == 0 || k > n) {
        return Err(
            format!("tolerance {i}: configs must be configuration numbers from 1 to {n}").into(),
        );
    }
    Ok(Some(c.iter().map(|k| k - 1).collect()))
}

/// 個別の公差 m が面の不規則性（`j.irr`）なら、その面。i は公差の番号（誤りの文）
fn irregular<'a>(
    m: &'a TolItem,
    all: &[&System],
    i: usize,
) -> lensbench_core::Result<Option<Item<'a>>> {
    let names: Vec<&String> = (m.param.iter()).chain(m.params.iter().flatten()).collect();
    let surf = |n: &str| {
        let (j, k) = n.trim().rsplit_once('.')?;
        (k.trim().eq_ignore_ascii_case("irr")).then(|| j.to_string())
    };
    let of: Vec<String> = names.iter().filter_map(|n| surf(n)).collect();
    if of.is_empty() {
        if m.zernike.is_some() {
            return Err(format!("tolerance {i}: zernike is for an irregularity (3.irr)").into());
        }
        return Ok(None);
    }
    if of.len() != names.len() || (m.param.is_some() && m.params.is_some()) {
        return Err(
            format!("tolerance {i}: an irregularity can't be mixed with other parameters").into(),
        );
    }
    if m.scale.is_some() || m.relative == Some(true) {
        return Err(
            format!("tolerance {i}: an irregularity takes no scale and isn't relative").into(),
        );
    }
    let configs = acts_of(m, all.len(), i)?;
    // 誤差を当てる構成の系
    let on: Vec<&System> = (all.iter().enumerate())
        .filter(|(c, _)| configs.as_ref().is_none_or(|v| v.contains(c)))
        .map(|x| *x.1)
        .collect();
    let find = |(n, j): (&&String, &String)| {
        let at = |e: lensbench_core::Error| e.map_message(|e| format!("tolerance {i}: {e}"));
        // 面の番号は、どの種類の面にもある値で引く（形を持たない面は、面の種類で断る）
        let k = same_param_as(n, &format!("{j}.dx"), all, configs.as_deref())
            .map_err(at)?
            .index();
        if let Some(d) = on
            .iter()
            .find_map(|s| s.surfaces.get(k))
            .filter(|d| !d.takes_figure_error())
        {
            return Err(format!(
                "tolerance {i}: surface {k} ({:?}) can't have an irregularity",
                d.typ()
            )
            .into());
        }
        // 光の向きが構成で違う面には、同じ向きの誤差を当てられない
        let dir = |s: &&System| s.light_dir(k);
        if on.iter().any(|s| dir(s) != on.first().map_or(1.0, dir)) {
            return Err(at(other_mirrors(n)));
        }
        Ok(k)
    };
    let surfaces = (names.iter().zip(&of))
        .map(find)
        .collect::<lensbench_core::Result<Vec<_>>>()?;
    Ok(Some(Item {
        surfaces,
        zernike: m.zernike.as_ref(),
        configs,
    }))
}

/// ずれの範囲（`pm` か `lo`・`hi`）。向きの補助 aux には要らない
fn range_of(m: &TolItem, aux: bool, i: usize) -> lensbench_core::Result<(f64, f64)> {
    Ok(match (m.pm, m.lo, m.hi) {
        (Some(p), None, None) => (-p.abs(), p.abs()),
        (None, Some(l), Some(h)) => (l, h),
        // 向きの補助の範囲は分布で決まる（角度 0〜360°、成分 −1〜1）
        (None, None, None) if aux => (0.0, 0.0),
        _ => return Err(format!("tolerance {i}: pm or the pair lo and hi").into()),
    })
}

fn tol_from(m: &TolItem, all: &[&System], dist: Dist, i: usize) -> lensbench_core::Result<Tol> {
    let configs = acts_of(m, all.len(), i)?;
    let s = *all
        .get(configs.as_ref().map_or(0, |c| c[0]))
        .ok_or("no configurations")?;
    let aux = matches!(m.dist, Some(Dist::DirAngle | Dist::DirComp));
    let names: Vec<String> = match (&m.param, &m.params) {
        (Some(p), None) => vec![p.clone()],
        (None, Some(a)) => a.clone(),
        // 向きの補助（dir_angle・dir_comp）はパラメータなしで前の公差の向きを決める
        (None, None) if aux => Vec::new(),
        _ => {
            return Err(format!("tolerance {i}: either param (a string) or params (a list)").into())
        }
    };
    // "j.nd"・"j.vd": モデルガラスの式で d 線の屈折率・アッベ数を変える（面の dnd・dvd に足す）
    if let [n] = names.as_slice() {
        if let Some((j, which)) = glass_dn_param(n) {
            let at = |e: lensbench_core::Error| e.map_message(|e| format!("tolerance {i}: {e}"));
            let j = same_param(&format!("{j}.dn"), all, configs.as_deref())
                .map_err(at)?
                .index();
            if m.scale.is_some() {
                return Err(format!("tolerance {i}: {n} takes no scale").into());
            }
            if m.relative == Some(true) {
                return Err(format!("tolerance {i}: {n} cannot be relative").into());
            }
            let g = glass_shift(s, j, which)
                .map_err(|e| e.map_message(|e| format!("tolerance {i}: {e}")))?;
            let mut t = tol_from(
                &TolItem {
                    param: Some(format!("{j}.dn")),
                    params: None,
                    scale: None,
                    ..m.clone()
                },
                all,
                dist,
                i,
            )?;
            t.glass = Some(g);
            t.label = m.label.clone().unwrap_or_else(|| n.clone());
            return Ok(t);
        }
    }
    let mut params = Vec::new();
    for n in &names {
        // "wave" はすべての波長（光源の波長のずれ。全波長を同じだけずらす）
        if n.trim().eq_ignore_ascii_case("wave") {
            params.extend((0..s.wavelengths.len()).map(|w| Param::new(0, Kind::Wave(w as u8))));
            continue;
        }
        params.push(
            same_param(n, all, configs.as_deref())
                .map_err(|e| e.map_message(|e| format!("tolerance {i}: {e}")))?,
        );
    }
    let (lo, hi) = range_of(m, aux, i)?;
    let dist = m.dist.unwrap_or(dist);
    let scale = m.scale.clone().unwrap_or_default();
    if !scale.is_empty() && scale.len() != params.len() {
        return Err(format!(
            "tolerance {i}: scale must be a list of {} numbers, as many as the parameters ({} given)",
            params.len(),
            scale.len()
        ).into());
    }
    Ok(Tol {
        label: m
            .label
            .clone()
            .unwrap_or_else(|| if aux { dist.name() } else { names.join("+") }),
        params,
        lo,
        hi,
        relative: m.relative.unwrap_or(false),
        dist,
        scale,
        glass: None,
        configs,
        irregular: false,
    })
}

/// "j.nd"・"j.vd"（面の番号か名前 j と、nd なら false・vd なら true）
fn glass_dn_param(n: &str) -> Option<(&str, bool)> {
    let (j, k) = n.trim().rsplit_once('.')?;
    match k.trim() {
        "nd" => Some((j, false)),
        "vd" => Some((j, true)),
        _ => None,
    }
}

/// 面 j の媒質の d 線の屈折率（abbe が false）かアッベ数（true）のずれ（[`GlassShift`]）。
/// 面の媒質がガラス（分散のある）かモデルガラスであることを確かめる
pub fn glass_shift(s: &System, j: usize, abbe: bool) -> lensbench_core::Result<GlassShift> {
    let d = s
        .surfaces
        .get(j)
        .ok_or_else(|| format!("surface {j} does not exist"))?;
    if d.grin().is_some() {
        return Err(format!(
            "surface {j}: nd and vd tolerances need a glass or a model glass, not a GRIN surface"
        )
        .into());
    }
    s.glass_nd_vd(&d.mat)
        .map_err(|e| e.map_message(|e| format!("surface {j}: {e}")))?;
    Ok(GlassShift { surf: j, abbe })
}

/// 設定の JSON を型に読む（null は空の設定）。誤りには欄の道が付く
pub fn read_spec(v: &Value) -> lensbench_core::Result<TolSpec> {
    if v.is_null() {
        return Ok(TolSpec::default());
    }
    if !v.is_object() {
        return Err("tolerance settings must be an object".into());
    }
    lenient::from_json(v, "tolerance")
}

/// 設定の JSON から [`McSpec`] を作る。vendors はブロックの id → メーカー（[`catalog_vendors`]。.zmx なら空）。
/// 裏返した玉は系の玉・群の印（[`lensbench_core::units::Unit::flipped`]、プロジェクトの展開で付く）で分かる
pub fn spec_from_json(
    v: &Value,
    configs: Vec<System>,
    vendors: &HashMap<String, String>,
) -> lensbench_core::Result<McSpec> {
    spec_from_json_with(v, configs, vendors, &HashSet::new())
}

/// [`spec_from_json`] に、裏返して置いた玉の名前（ブロックの id、[`reversed_lenses`]）を足したもの。`wedge_face` の
/// 前・後ろは玉のもとの向き（カタログ・.zmx の向き）で決めるので、裏返した玉では系の中の面の順と逆になる。
/// 名前は、系の玉・群に裏返しの印が無いとき（印を持たない系）だけ使う
pub fn spec_from_json_with(
    v: &Value,
    configs: Vec<System>,
    vendors: &HashMap<String, String>,
    reversed: &HashSet<String>,
) -> lensbench_core::Result<McSpec> {
    spec_from_read(read_spec(v)?, configs, vendors, reversed)
}

/// 読んだ設定（[`read_spec`]）から [`McSpec`] を作る（[`spec_from_json_with`] と同じ。serve が項のファイルを
/// 確かめてから渡す）
pub fn spec_from_read(
    m: TolSpec,
    mut configs: Vec<System>,
    vendors: &HashMap<String, String>,
    reversed: &HashSet<String>,
) -> lensbench_core::Result<McSpec> {
    // 不規則性の公差の面に、係数 0 の項を足しておく
    let all: Vec<&System> = configs.iter().collect();
    let irregulars = (m.tols.iter().flatten().enumerate())
        .map(|(i, x)| irregular(x, &all, i + 1))
        .collect::<lensbench_core::Result<Vec<_>>>()?;
    let items: Vec<Item> = irregulars.iter().flatten().cloned().collect();
    irregularity::prepare(&mut configs, &items)?;
    let s0 = configs.first().ok_or("no configurations")?.clone();
    if m.along.is_some() {
        return Err(
            "along needs a project file with motions (the tolerance command or serve)".into(),
        );
    }
    let dist = m.dist;
    let defaults = LensDefaults::new(&m)?;
    let geom = lens_geometry(&s0);
    let lens_base = |name: &str| -> lensbench_core::Result<LensTol> {
        let g = geom.get(name).copied().unwrap_or(LensGeom::UNKNOWN);
        defaults.of(vendors.get(name).map(String::as_str), g)
    };
    let mut lens_over: HashMap<String, Option<LensTol>> = HashMap::new();
    // ブロックのある玉を lens1 … の名前で書いても、公差の玉の名前（ブロックの id）に当てる（id で書いたものが先）
    let lenses = tolerance::lens_units(&s0);
    let canon = |k: &str| {
        let hit = lenses.iter().find(|l| l.aliases.iter().any(|a| a == k));
        let hit = hit.map(|l| l.name.clone());
        hit.unwrap_or_else(|| k.to_string())
    };
    let over: Vec<_> = (m.lenses.iter().flatten())
        .filter(|(k, _)| *k != ALL)
        .map(|(k, x)| (k, canon(k), x))
        .collect();
    for (k, name, x) in &over {
        if *k != name && over.iter().any(|(j, _, _)| *j == name) {
            continue;
        }
        // 往復する玉を範囲ごとの名前で 2 回書いたら、どちらを使うか決められない
        let twin = |o: &&(&String, String, _)| o.1 == *name && o.0 != *k && o.0 != name;
        if let Some((j, _, _)) = over.iter().find(twin).filter(|_| *k != name) {
            return Err(format!("lenses.{k} and lenses.{j} are the same lens ({name})").into());
        }
        let t = x.as_ref().map(|x| x.apply(lens_base(name)?)).transpose();
        lens_over.insert(name.clone(), t.map_err(|e| e.at(format!("lenses.{k}")))?);
    }
    let group_over: HashMap<String, Option<GroupTol>> = m
        .groups
        .iter()
        .flatten()
        .map(|(k, x)| (k.clone(), *x))
        .collect();
    // 名前の誤りを見つける
    for k in lens_over.keys().chain(group_over.keys()) {
        if s0.find_unit(k).is_none() {
            return Err(format!("no lens or group {k}").into());
        }
    }
    let base_err = std::cell::RefCell::new(None);
    let lens_fn = |name: &str| -> Option<LensTol> {
        let t = match lens_over.get(name) {
            Some(t) => *t,
            None => match lens_base(name) {
                Ok(t) => Some(t),
                Err(e) => {
                    base_err.borrow_mut().get_or_insert(e);
                    None
                }
            },
        };
        // 裏返した玉は、もとの向きの後ろの面が系の中では最初の面。系の玉・群に裏返しの印（Unit::flipped）があれば
        // simple が直すので、ここでは印の無い系に名前で渡されたときだけ直す
        let marked = s0.units.iter().any(|v| v.name == name && v.flipped);
        t.map(|t| LensTol {
            wedge_first: t.wedge_first != (reversed.contains(name) && !marked),
            ..t
        })
    };
    let group_fn = |name: &str| group_over.get(name).copied().flatten();
    let mut tols = tolerance::simple(&s0, &lens_fn, &group_fn, dist);
    if let Some(e) = base_err.into_inner() {
        return Err(e);
    }
    let all: Vec<&System> = configs.iter().collect();
    for (i, x) in m.tols.iter().flatten().enumerate() {
        let Some(it) = &irregulars[i] else {
            tols.push(tol_from(x, &all, dist, i + 1)?);
            continue;
        };
        let names = x.param.iter().chain(x.params.iter().flatten());
        let label = x.label.clone();
        let label = label.unwrap_or_else(|| names.cloned().collect::<Vec<_>>().join("+"));
        let range = range_of(x, false, i + 1)?;
        let new = irregularity::tols(it, label, range, x.dist.unwrap_or(dist));
        tols.extend(new.map_err(|e| e.map_message(|e| format!("tolerance {}: {e}", i + 1)))?);
    }
    let mut p = Problem::new(configs);
    p.stopped_as_vignetted = m.stopped_as_vignetted;
    let apart = tols.iter().any(|t| t.configs.is_some());
    let comp_mode = match m.comp_mode {
        CompModeName::Optimize => CompMode::Optimize,
        CompModeName::Paraxial => CompMode::Paraxial,
        CompModeName::None => CompMode::None,
    };
    // 補償子は DLS で合わせるときだけ（ほかの補償のしかたでは使わない。OpticStudio も同じ）
    if comp_mode == CompMode::Optimize {
        for x in m.compensators.iter().flat_map(|c| c.list()) {
            let v = var_from(x, &p.configs, apart)?;
            p.vars.push(v);
        }
    }
    let rings = m.rings;
    // 名前は CLI・Python と同じ reference
    let reference = match m.reference {
        RefName::Centroid => RmsRef::Centroid,
        RefName::Chief => RmsRef::Chief,
    };
    match m.merit {
        MeritName::Wavefront => p.add_default(DefaultMerit::Wavefront, rings, reference),
        MeritName::Spot => p.add_default(DefaultMerit::Spot, rings, reference),
        MeritName::None => {}
    }
    if let Some(t) = &m.terms {
        let ts = crate::merit::terms_of(t, &p.configs)?;
        p.terms.extend(ts);
    }
    if let Some(r) = &m.radial {
        let normal = match r.dist {
            Dist::Uniform => None,
            Dist::Normal { cut } => Some(cut),
            d => {
                let d = d.name();
                return Err(
                    format!("radial.dist must be uniform, normal or normal:σ ({d})").into(),
                );
            }
        };
        tolerance::pair_disc(&mut tols, normal);
    }
    let mut spec = McSpec::new(p, tols);
    spec.trials = m.trials;
    spec.seed = m.seed;
    spec.comp = DlsOpts {
        max_iter: m.comp_iters,
        ..spec.comp
    };
    spec.sensitivity = m.sensitivity;
    spec.comp_mode = comp_mode;
    spec.method = match m.method {
        MethodName::Surrogate => McMethod::Surrogate,
        MethodName::Full => McMethod::Full,
    };
    let x = m.surrogate_tol;
    if !(x.is_finite() && x > 0.0) {
        return Err(format!("surrogate_tol must be positive ({x})").into());
    }
    spec.surrogate_tol = m.surrogate_tol;
    if let Some(x) = &m.inverse {
        let target = match (x.limit, x.increment) {
            (Some(l), None) => InverseTarget::Limit(l),
            (None, Some(d)) => InverseTarget::Increment(d),
            _ => return Err("inverse: give either limit or increment".into()),
        };
        let mut inv = Inverse::new(target);
        if let Some(r) = x.rtol {
            inv.rtol = r;
        }
        for name in x.skip.iter().flatten() {
            let k: Vec<usize> = (0..spec.tols.len())
                .filter(|&k| spec.tols[k].label == *name)
                .collect();
            if k.is_empty() {
                return Err(format!("inverse.skip: no tolerance named {name}").into());
            }
            inv.skip.extend(k);
        }
        spec.inverse = Some(inv);
        spec.sensitivity = true;
    }
    Ok(spec)
}

/// 公差の評価を書く一括実行のファイル（[`crate::montecarlo::run_to`]）の頭。設定 v（試行の数・出力だけの指定
/// trials・threads・percentiles・samples は除く。試行を足して続きから回せる）・系の hash・玉のメーカーと裏返しから作る
pub fn runs_header(
    v: &Value,
    configs: &[System],
    vendors: &HashMap<String, String>,
    reversed: &HashSet<String>,
) -> lensbench_core::Result<String> {
    let mut settings = v.clone();
    if let Some(m) = settings.as_object_mut() {
        for k in ["trials", "threads", "percentiles", "samples"] {
            m.remove(k);
        }
    }
    let systems = configs
        .iter()
        .map(lensbench_project::sysfile::system_hash)
        .collect::<lensbench_core::Result<Vec<_>>>()?;
    let vendors: std::collections::BTreeMap<_, _> = vendors.iter().collect();
    let mut reversed: Vec<_> = reversed.iter().collect();
    reversed.sort();
    Ok(json!({
        "lensbench": lensbench_core::VERSION,
        "kind": "tolerance",
        "settings": settings,
        "systems": systems,
        "vendors": vendors,
        "reversed": reversed,
    })
    .to_string())
}

/// 設定の JSON の百分位・samples・threads
pub struct OutOpts {
    pub percentiles: Vec<f64>,
    pub samples: bool,
    pub threads: Option<usize>,
}

pub fn out_opts(v: &Value) -> lensbench_core::Result<OutOpts> {
    let m = read_spec(v)?;
    Ok(OutOpts {
        percentiles: m.percentiles,
        samples: m.samples,
        threads: m.threads,
    })
}

fn sorted(mut v: Vec<f64>) -> Vec<f64> {
    v.retain(|x| x.is_finite());
    v.sort_by(|a, b| a.total_cmp(b));
    v
}

/// 項の説明（"wavefront f1" など）
/// 項の種類の名前（評価関数の JSON の type と同じ）。型の名前（Debug）から作らない
fn kind_name(k: &lensbench_optim::TermKind) -> &'static str {
    use lensbench_optim::TermKind as K;
    match k {
        K::Spot { .. } => "spot",
        K::Wavefront { .. } => "wavefront",
        K::Mtf { .. } => "mtf",
        K::Paraxial { .. } => "paraxial",
        K::Cardinal { .. } => "cardinal",
        K::Dispersion { .. } => "dispersion",
        K::FNum { .. } => "fnum",
        K::Seidel { .. } => "seidel",
        K::Distortion { .. } => "distortion",
        K::Energy { .. } => "energy",
        K::Strehl { .. } => "strehl",
        K::Param { .. } => "param",
        K::Spread { .. } => "spread",
        K::Diff { .. } => "diff",
        K::Illum { .. } => "illum",
        K::Longitudinal { .. } => "longitudinal",
        K::LateralColor { .. } => "lateral_color",
        K::SurfEach {
            q: lensbench_optim::SurfQ::Semi,
            ..
        } => "semi",
        K::SurfEach { .. } => "surface",
        K::Centroid { .. } => "centroid",
        K::Ray { .. } => "ray",
        K::RayPath { .. } => "ray",
        K::ParaxRay { .. } => "ray",
        K::Opd { .. } => "opd",
        K::Zernike { .. } => "zernike",
        K::Coupling { .. } => "coupling",
        K::Thickness { .. } => "thickness",
        K::Surface { .. } => "surface",
        K::Volume { .. } => "volume",
        K::Shape {
            q: lensbench_optim::ShapeQ::Tsag { .. },
            ..
        } => "tsag",
        K::Shape {
            q: lensbench_optim::ShapeQ::Curv { .. },
            ..
        } => "local_curv",
        K::Shape { .. } => "bfs",
        K::Calc { .. } => "calc",
        K::Clearance { .. } => "clearance",
        K::User(_) => "user",
    }
}

fn term_label(spec: &McSpec, k: usize) -> String {
    let t = &spec.problem.terms[k];
    let name = kind_name(&t.kind);
    if spec.problem.configs.len() < 2 {
        return format!("{name} #{}", k + 1);
    }
    match spec.names.get(t.config) {
        Some(c) => format!("{name} #{} ({c})", k + 1),
        None => format!("{name} #{} (config {})", k + 1, t.config + 1),
    }
}

/// 補償子の傾きの x・y の組: 同じ玉・群・面の `.tx` と `.ty` で、効く構成も同じもの。(名前, x の位置, y の位置)。
/// 名前は「M.tilt」（面なら「5.tilt」）
pub fn tilt_pairs(vars: &[Var], names: &[String]) -> Vec<(String, usize, usize)> {
    let mut out = Vec::new();
    for (qx, nx) in names.iter().enumerate() {
        let Some(base) = nx.strip_suffix(".tx") else {
            continue;
        };
        let ny = format!("{base}.ty");
        if let Some(qy) = names
            .iter()
            .enumerate()
            .position(|(q, n)| *n == ny && vars[q].configs == vars[qx].configs)
        {
            out.push((format!("{base}.tilt"), qx, qy));
        }
    }
    out
}

/// 試行ごとの補償子の CSV（[`result_json`] の結果から）。列は 試行（1 から）・評価関数・補償子・傾きの大きさ [分]。
/// 追跡できなかった試行は値を空にする
pub fn compensators_csv(result: &Value) -> lensbench_core::Result<String> {
    let comps = result["compensators"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let tilts = result["tilt_magnitudes"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let merits = result["merit_values"]
        .as_array()
        .ok_or("the result has no per-trial values (merit_values)")?;
    let n = merits.len();
    let cols: Vec<(String, &Vec<Value>)> = comps
        .iter()
        .map(|c| (c["name"].as_str().unwrap_or("").to_string(), &c["values"]))
        .chain(tilts.iter().map(|t| {
            (
                format!("{} [arcmin]", t["name"].as_str().unwrap_or("")),
                &t["values"],
            )
        }))
        .map(|(h, v)| {
            v.as_array()
                .filter(|a| a.len() == n)
                .map(|a| (h.clone(), a))
                .ok_or_else(|| format!("no per-trial values of compensator {h}"))
        })
        .collect::<Result<_, _>>()?;
    let esc = |s: &str| {
        if s.contains([',', '"', '\n']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    };
    let cell = |v: &Value| v.as_f64().map_or(String::new(), |x| format!("{x}"));
    let mut out = String::from("trial,merit");
    for (h, _) in &cols {
        out.push(',');
        out.push_str(&esc(h));
    }
    out.push('\n');
    for i in 0..n {
        out.push_str(&format!("{},{}", i + 1, cell(&merits[i])));
        for (_, a) in &cols {
            out.push(',');
            out.push_str(&cell(&a[i]));
        }
        out.push('\n');
    }
    Ok(out)
}

/// 結果の JSON（[`report`] を JSON に）
pub fn result_json(spec: &McSpec, r: &McResult, o: &OutOpts) -> Value {
    serde_json::to_value(report(spec, r, o)).unwrap_or_default()
}

/// 補償子の効く構成（1 から。全部なら None）
fn acts_in(v: &Var, n: usize) -> Option<Vec<usize>> {
    let at: Vec<usize> = (0..n).filter(|&c| v.acts(c)).map(|c| c + 1).collect();
    (at.len() < n).then_some(at)
}

/// 構成ごとの統計と、試行ごとのいちばん悪い構成の値の統計（構成が 1 つなら無し）
fn config_stats(spec: &McSpec, r: &McResult, pc: &[f64]) -> (Vec<ConfigStats>, Option<StatsInfo>) {
    let n = spec.problem.configs.len();
    if n < 2 {
        return Default::default();
    }
    let all: Vec<&[f64]> = (r.trials.iter())
        .filter_map(|t| t.eval.as_ref().map(|e| e.configs.as_slice()))
        .collect();
    // 項の無い構成（NaN）は比べない
    let worst: Vec<(usize, f64)> = (all.iter())
        .filter_map(|v| {
            (v.iter().copied().enumerate())
                .filter(|x| x.1.is_finite())
                .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)))
        })
        .collect();
    let rows = (0..n)
        .map(|c| {
            let v: Vec<f64> = (all.iter().filter_map(|v| v.get(c).copied()))
                .filter(|x| x.is_finite())
                .collect();
            ConfigStats {
                label: (spec.names.get(c).cloned()).unwrap_or_else(|| format!("config {}", c + 1)),
                nominal: r.nominal.configs.get(c).copied().and_then(fin),
                stats: stats_info(&v, pc),
                worst: worst.iter().filter(|x| x.0 == c).count(),
            }
        })
        .collect();
    let w: Vec<f64> = worst.iter().map(|x| x.1).collect();
    (rows, Some(stats_info(&w, pc)))
}

fn stats_info(v: &[f64], pcts: &[f64]) -> StatsInfo {
    let st = tolerance::stats(v, pcts);
    StatsInfo {
        n: st.n,
        mean: fin(st.mean),
        std: fin(st.std),
        min: fin(st.min),
        max: fin(st.max),
        percentiles: st.percentiles.iter().map(|&(p, x)| (p, fin(x))).collect(),
    }
}

/// 結果（CLI・serve・GUI で同じ型）
pub fn report(spec: &McSpec, r: &McResult, o: &OutOpts) -> ToleranceReport {
    let s0 = &spec.problem.configs[0];
    let pc = &o.percentiles;
    let merits = r.merits();
    let nm = r.nominal.merit;
    let tolerances = spec
        .tols
        .iter()
        .map(|t| TolInfo {
            label: t.label.clone(),
            params: match t.params.first() {
                Some(p) if t.irregular => vec![format!("{}.irr", p.index())],
                _ => t.params.iter().map(|&p| s0.param_name(p)).collect(),
            },
            lo: t.lo,
            hi: t.hi,
            relative: t.relative,
            dist: t.dist.name(),
            configs: (t.configs.as_ref()).map(|c| c.iter().map(|k| k + 1).collect()),
            scale: (!t.scale.is_empty() && !t.irregular).then(|| t.scale.clone()),
        })
        .collect();
    let mut sens: Vec<(f64, SensInfo)> = r
        .sensitivity
        .iter()
        .map(|x| {
            let t = &spec.tols[x.tol];
            let d = |e: &Option<tolerance::Eval>| e.as_ref().map(|e| e.merit - nm);
            let comp = |e: &Option<tolerance::Eval>| {
                e.as_ref()
                    .filter(|e| !e.comp.is_empty())
                    .map(|e| e.comp.clone())
            };
            let w = x.worst(nm);
            // 逆感度で締めた範囲（感度の評価はその端のもの）
            let (lo, hi) = r
                .inverse
                .as_ref()
                .and_then(|v| v.get(x.tol))
                .map_or((t.lo, t.hi), |v| (v.lo, v.hi));
            (
                w,
                SensInfo {
                    label: t.label.clone(),
                    lo,
                    hi,
                    comp_lo: comp(&x.lo),
                    comp_hi: comp(&x.hi),
                    merit_lo: x.lo.as_ref().map(|e| e.merit),
                    merit_hi: x.hi.as_ref().map(|e| e.merit),
                    change_lo: d(&x.lo),
                    change_hi: d(&x.hi),
                    worst: fin(w),
                },
            )
        })
        .collect();
    sens.sort_by(|a, b| b.0.total_cmp(&a.0));
    // 感度の RSS による見積り（公称 + √Σ 変化²。変化² は lo 側と hi 側の平均で、OpticStudio と同じ）
    let rss_estimate = (!r.sensitivity.is_empty()).then(|| {
        let s2: f64 = sens
            .iter()
            .map(|(w, x)| {
                let v: Vec<f64> = [x.change_lo, x.change_hi].into_iter().flatten().collect();
                if !w.is_finite() || v.is_empty() {
                    w * w
                } else {
                    v.iter().map(|c| c * c).sum::<f64>() / v.len() as f64
                }
            })
            .sum();
        nm + s2.sqrt()
    });
    let corr = r.correlation(&spec.tols);
    let mut cv: Vec<(f64, CorrInfo)> = corr
        .iter()
        .zip(&spec.tols)
        .map(|(&(r, ra), t)| {
            let k = [r.abs(), ra.abs()]
                .into_iter()
                .filter(|x| x.is_finite())
                .fold(f64::NEG_INFINITY, f64::max);
            (
                k,
                CorrInfo {
                    label: t.label.clone(),
                    r: fin(r),
                    r_abs: fin(ra),
                },
            )
        })
        .collect();
    cv.sort_by(|a, b| b.0.total_cmp(&a.0));
    let terms = (0..spec.problem.terms.len())
        .map(|k| {
            let v = r.term(k);
            TermStats {
                label: term_label(spec, k),
                nominal: r.nominal.terms.get(k).copied(),
                stats: stats_info(&v, pc),
                cdf: sorted(v),
            }
        })
        .collect();
    // 補償子の試行ごとの値（試行の順、追跡できなかった試行は None）
    let per_trial = |q: usize| -> Vec<Option<f64>> {
        r.trials
            .iter()
            .map(|t| t.eval.as_ref().map(|e| e.comp[q]))
            .collect()
    };
    let opt =
        |v: &[Option<f64>]| -> Vec<Option<f64>> { v.iter().map(|x| x.and_then(fin)).collect() };
    let names: Vec<String> = spec
        .problem
        .vars
        .iter()
        .map(|v| s0.param_name(v.param))
        .collect();
    let compensators = spec
        .problem
        .vars
        .iter()
        .enumerate()
        .map(|(q, v)| {
            let vals = per_trial(q);
            let x: Vec<f64> = vals.iter().flatten().copied().collect();
            CompStats {
                name: names[q].clone(),
                configs: acts_in(v, spec.problem.configs.len()),
                nominal: r.nominal.comp.get(q).copied(),
                stats: stats_info(&x, pc),
                values: opt(&vals),
            }
        })
        .collect();
    // 傾きの x・y の組（同じ玉・群・面の tx と ty、効く構成も同じ）は大きさ √(tx² + ty²) を分で
    let tilt_magnitudes = tilt_pairs(&spec.problem.vars, &names)
        .into_iter()
        .map(|(name, qx, qy)| {
            let (vx, vy) = (per_trial(qx), per_trial(qy));
            let vals: Vec<Option<f64>> = vx
                .iter()
                .zip(&vy)
                .map(|(a, b)| Some(60.0 * a.as_ref()?.hypot(*b.as_ref()?)))
                .collect();
            let x: Vec<f64> = vals.iter().flatten().copied().collect();
            let nominal = match (r.nominal.comp.get(qx), r.nominal.comp.get(qy)) {
                (Some(a), Some(b)) => Some(60.0 * a.hypot(*b)),
                _ => None,
            };
            TiltStats {
                name,
                x: names[qx].clone(),
                y: names[qy].clone(),
                unit: "arcmin".into(),
                nominal,
                stats: stats_info(&x, pc),
                values: opt(&vals),
            }
        })
        .collect();
    let failed: Vec<&tolerance::Trial> = r.trials.iter().filter(|t| t.eval.is_none()).collect();
    let mut errors: Vec<String> = Vec::new();
    for t in &failed {
        if let Some(e) = &t.error {
            if !errors.contains(e) && errors.len() < 5 {
                errors.push(e.clone());
            }
        }
    }
    let merit_values = opt(&r
        .trials
        .iter()
        .map(|t| t.eval.as_ref().map(|e| e.merit))
        .collect::<Vec<_>>());
    // 構成で同じ注意は 1 度だけ
    let mut notes: Vec<String> = Vec::new();
    let solves = spec.problem.configs.iter().flat_map(tolerance::solve_notes);
    for n in solves {
        if !notes.contains(&n) {
            notes.push(n);
        }
    }
    notes.extend(tolerance::pass_notes(spec));
    if let Some(e) = &r.no_surrogate {
        notes.push(format!(
            "the surrogate model can't be used ({e}), so every trial was traced"
        ));
    }
    let (configs, worst_config) = config_stats(spec, r, pc);
    ToleranceReport {
        configs,
        worst_config,
        along: None,
        nominal: Some(r.nominal.clone()),
        trials: r.trials.len(),
        failed: failed.len(),
        errors,
        cancelled: r.cancelled,
        seed: spec.seed,
        spot_unit: System::common_image_unit(&spec.problem.configs),
        tolerances,
        merit: stats_info(&merits, pc),
        cdf: sorted(merits),
        terms,
        compensators,
        tilt_magnitudes,
        merit_values,
        sensitivity: sens.into_iter().map(|x| x.1).collect(),
        rss_estimate,
        correlation: cv.into_iter().map(|x| x.1).collect(),
        comp_mode: match spec.comp_mode {
            tolerance::CompMode::Optimize => "optimize",
            tolerance::CompMode::Paraxial => "paraxial",
            tolerance::CompMode::None => "none",
        }
        .into(),
        surrogate: r.surrogate.clone(),
        inverse: match (&spec.inverse, &r.inverse) {
            (Some(inv), Some(v)) => Some(InverseInfo {
                mode: match inv.target {
                    InverseTarget::Limit(_) => "limit",
                    InverseTarget::Increment(_) => "increment",
                }
                .into(),
                value: match inv.target {
                    InverseTarget::Limit(x) | InverseTarget::Increment(x) => x,
                },
                limit: inv.limit(nm),
                tightened: v.iter().filter(|x| x.tightened.iter().any(|b| *b)).count(),
                tolerances: v
                    .iter()
                    .map(|x| InverseTolInfo {
                        label: spec.tols[x.tol].label.clone(),
                        lo0: x.lo0,
                        hi0: x.hi0,
                        lo: x.lo,
                        hi: x.hi,
                        tightened_lo: x.tightened[0],
                        tightened_hi: x.tightened[1],
                        skipped: inv.skip.contains(&x.tol),
                    })
                    .collect(),
            }),
            _ => None,
        },
        samples: o.samples.then(|| {
            r.trials
                .iter()
                .map(|t| Sample {
                    deltas: t.deltas.clone(),
                    eval: t.eval.clone(),
                    error: t.error.clone(),
                })
                .collect()
        }),
        notes: (!notes.is_empty()).then_some(notes),
    }
}
