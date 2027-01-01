//! パラメータの名前（`3.t`・`G1.shift` など）の候補と説明。マルチコンフィグ・最適化・公差・差し替え・ズーム・システムの欄で
//! 共通に使う

use std::collections::BTreeSet;

use super::follow::GONE;
use super::refs::At;
use lensbench_core::surface::SurfType;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::sheet::Cell;
use lensbench_project::row_refs::Configs;

/// 名前の候補を作るための系の面・玉・群
#[derive(Debug, Clone, Default)]
pub struct Sys {
    /// 面ごとの (面タイプ, コメント, 鏡か)
    pub surfs: Vec<(String, String, bool)>,
    /// 面ごとの非球面の係数の数（XY 多項式の面はその項の数。候補は、決まった数と、それより多い分）。短ければ無いとみる
    pub terms: Vec<usize>,
    /// 面の誤差のある面と、その大きさの変数の名前（`errsize` か `errscale`）
    pub errs: std::collections::BTreeMap<usize, &'static str>,
    /// モデルガラス（nd・νd で書いた材料）の面
    pub models: BTreeSet<usize>,
    /// 玉・群の名前
    pub units: Vec<String>,
    /// 波長の数（wave1〜）
    pub waves: usize,
    /// 組合せの系: 面ごとの要素の面（要素の id と、座標ブレークを除いた面の番号）。変数をブロックの住所で書く
    /// （[`crate::run_set::var_names`]）
    pub faces: Vec<Option<(String, usize)>>,
    /// 組合せの系: 面ごとの、その面の厚さが入る空気の id（固めていない空気は付ける名前）
    pub airs: Vec<Option<String>>,
    /// 組合せの系: 面ごとの、その面の厚さに入っている `airs` の空気以外の分 [mm]（群の移動・合わさったほかの空気。
    /// 光の進む向きが正。[`lensbench_core::System::param_rest`] と同じ）。短ければ無いとみる
    pub rests: Vec<f64>,
    /// 面ごとの名前（`L1:0`・`L1:0:back`・`L1:cb0` など）。設定の面の番号は、これで直す
    pub points: Vec<Option<String>>,
    /// 文書の要素・群・空気の id（[`crate::run_set::follow::known`]。空なら文書の無い系）
    pub known: BTreeSet<String>,
    /// 並びの順の間隔の名前（`d1`）と、その間隔の名前（`L1_air`。[`crate::run_set::swap::doc::gap_names`]）
    pub gaps: Vec<(String, String)>,
    /// 自動の玉の名前（`lens1` …。並びの順の番号で、要素を並べ替えると別の玉になる）
    pub autos: Vec<AutoLens>,
    /// 組合せの系: 動かせる玉・群の id と、偏心・チルトを・群の移動を変数にできるか（構成で値が変われば外す）
    pub moves: Vec<(String, bool, bool)>,
    /// 文書の状態の名前（並びの順）
    pub states: Vec<String>,
    /// 今見ている状態（基本の値を見ていれば None）
    pub shown: Option<String>,
}

impl Sys {
    /// 設定の状態の欄 `list`（名前の並びか `all`）が並べる状態の名前。並べていなければ空。番号で並べた所は、その番号の状態
    pub fn listed(&self, list: &str) -> Vec<String> {
        let name = |t: &str| {
            let n = || t.parse::<usize>().ok()?.checked_sub(1);
            let of = |s: &&String| *s == t;
            let s = (self.states.iter().find(of)).or_else(|| self.states.get(n()?));
            s.map_or(t, String::as_str).to_owned()
        };
        match Configs::text(list) {
            Configs::One => Vec::new(),
            Configs::All => self.states.clone(),
            Configs::Named(v) => v.into_iter().map(name).collect(),
        }
    }

    /// 移動（`G1.shift`）を足す候補の玉・群。自動の名前（`lens1`）は、同じ玉の名前（`L1`）があれば出さない
    pub fn shift_units(&self) -> impl Iterator<Item = &String> {
        let twin = |u: &&String| self.autos.iter().any(|a| a.whole && a.auto == **u);
        self.units.iter().filter(move |u| !twin(u))
    }

    /// 字 s の指す物が、今の文書に無いか（分からなければ false。ほかの状態だけにある要素は文書にある）
    pub fn lost(&self, at: At, s: &str) -> bool {
        if s.contains(GONE) {
            return true;
        }
        let head = match at {
            // 系の値（wave1 など）は物を指さない
            At::Param if !s.contains('.') => return false,
            At::Param => s.rsplit_once('.').map_or(s, |x| x.0),
            _ => s,
        };
        if let Ok(j) = head.trim().parse::<usize>() {
            return at != At::Block && !self.surfs.is_empty() && j >= self.surfs.len();
        }
        let head = head.trim();
        let head = (head
            .strip_prefix("surf:")
            .or_else(|| head.strip_prefix("unit:")))
        .unwrap_or(head);
        let id = head.split([':', '/']).next().unwrap_or(head);
        let named = |n: &String| n == head || n == id;
        let fixed = ["object", "image", "*"].contains(&head);
        let comment = |x: &(String, String, bool)| x.1.trim().eq_ignore_ascii_case(head);
        !(self.known.is_empty()
            || fixed
            || self.known.contains(id)
            || self.units.iter().any(named)
            || self.gaps.iter().any(|g| g.0 == head)
            || self.autos.iter().any(|l| l.auto == head)
            || self.surfs.iter().any(comment))
    }
}

/// 指す所の字 text（パラメータならカンマ区切りの並びも）のセル c に、今の文書に無い物を指していれば注意を付ける
pub fn flagged(c: Cell, sys: &Sys, at: At, text: &str) -> Cell {
    let list = text.split(',').map(str::trim).filter(|x| !x.is_empty());
    let gone: Vec<&str> = list.filter(|x| sys.lost(at, x)).collect();
    if gone.is_empty() {
        return c;
    }
    c.warn(trf(
        "{} is not in the system any more. Pick another one, or undo the change that removed it",
        &[&gone.join(", ")],
    ))
}

/// 自動の玉の名前と、同じ玉のブロック
#[derive(Debug, Clone, PartialEq)]
pub struct AutoLens {
    pub auto: String,
    pub block: String,
    /// 面の範囲がブロックと同じ（偏心・傾きも同じ動き。置き方つきで往復する玉のブロックは、範囲に座標ブレークを含むので違う）
    pub whole: bool,
}

/// 玉・群 units の自動の玉の名前
pub fn auto_lenses(units: &[crate::lens_data::Unit]) -> Vec<AutoLens> {
    let mut out = Vec::new();
    for u in units {
        let all = u.lens.iter().flat_map(|l| &l.aliases);
        out.extend(all.filter(|a| **a != u.name).map(|a| AutoLens {
            auto: a.clone(),
            block: u.name.clone(),
            whole: (units.iter()).any(|v| v.auto && v.name == *a && v.spans == u.spans),
        }));
    }
    out
}

/// どの名前を候補にするか
#[derive(Debug, Clone, Copy)]
pub enum Set<'a> {
    /// 最適化・ズームの変数（組合せの系なら面の t・r・k と形の係数だけ）
    Var { combo: bool },
    /// 系のパネル（物体の位置・波長も）
    Any,
    /// 公差（系のパネルの名前と、面の不規則性）
    Tol,
    /// 入れ替えの変数: 組合せの間隔 (id, 説明) の `id.t` と玉・群
    Swap { gaps: &'a [(String, String)] },
}

/// 面の前後の傾き偏心の値の名前（before0〜4・after0〜4）の (後か, 値の位置 dx dy tx ty tz)
fn tilt_slot(k: &str) -> Option<(bool, usize)> {
    let (after, n) = match k.strip_prefix("before") {
        Some(n) => (false, n),
        None => (true, k.strip_prefix("after")?),
    };
    let i = n.parse::<usize>().ok().filter(|&i| i < 5)?;
    Some((after, i))
}

/// パラメータの名前の説明（3.t → 面 3 の厚さ、G1.shift → G1 の移動）
pub fn param_desc(name: &str) -> String {
    let Some((who, k)) = name.trim().rsplit_once('.') else {
        let n = name.trim();
        return match n {
            "objx" => tr("Object position X").into(),
            "objy" => tr("Object position Y").into(),
            "primary" => tr("Primary wavelength").into(),
            "aper" => tr("Aperture value").into(),
            "atype" => tr("Aperture type").into(),
            "stop" => tr("Stop surface").into(),
            "ftype" => tr("Field type").into(),
            "temp" => tr("Temperature").into(),
            "pres" => tr("Pressure").into(),
            "afocal" => tr("Afocal").into(),
            "apodtype" => tr("Apodization type").into(),
            "apod" => tr("Apodization factor").into(),
            "aiming" => tr("Ray aiming").into(),
            "ropd" => tr("OPD reference").into(),
            "pshx" => tr("Pupil shift X").into(),
            "pshy" => tr("Pupil shift Y").into(),
            "pshz" => tr("Pupil shift Z").into(),
            "pscx" => tr("Pupil compress X").into(),
            "pscy" => tr("Pupil compress Y").into(),
            "polun" => tr("Unpolarized").into(),
            "poljx" => tr("Input polarization Jx").into(),
            "poljy" => tr("Input polarization Jy").into(),
            "polpx" => tr("Input polarization X phase").into(),
            "polpy" => tr("Input polarization Y phase").into(),
            _ if n.starts_with("wave") => trf("Wave {}", &[&&n[4..]]),
            _ if n.starts_with("wwt") => trf("Wave {} weight", &[&&n[3..]]),
            _ if n.starts_with("fwt") => trf("Field {} weight", &[&&n[3..]]),
            _ if n.starts_with("fx") => trf("Field {} X", &[&&n[2..]]),
            _ if n.starts_with("fy") => trf("Field {} Y", &[&&n[2..]]),
            _ if n.len() > 3 && ["vdx", "vdy", "vcx", "vcy", "van"].contains(&&n[..3]) => trf(
                "Field {} vignetting {}",
                &[&&n[3..], &n[..3].to_ascii_uppercase()],
            ),
            _ => String::new(),
        };
    };
    let what = match k.to_ascii_lowercase().as_str() {
        "decenter/0" => tr("Decenter X").to_string(),
        "decenter/1" => tr("Decenter Y").into(),
        "tilt/0" => tr("Tilt X").into(),
        "tilt/1" => tr("Tilt Y").into(),
        "tilt/2" => tr("Tilt Z").into(),
        "c" => tr("Curvature").to_string(),
        "r" => tr("Radius").into(),
        "k" => tr("Conic").into(),
        "cx" => tr("X curvature").into(),
        "rx" => tr("X radius").into(),
        "kx" => tr("X conic").into(),
        "lines" => tr("Lines per mm").into(),
        "order" => tr("Diffraction order").into(),
        p if p.starts_with("phx") => trf("Phase {}", &[&&p[2..]]),
        "t" => tr("Thickness").into(),
        "dx" => tr("Decenter X").into(),
        "dy" => tr("Decenter Y").into(),
        "tx" => tr("Tilt X").into(),
        "ty" => tr("Tilt Y").into(),
        "tz" => tr("Tilt Z").into(),
        "dn" => tr("index offset").into(),
        "disp" => tr("dispersion change").into(),
        "irr" => tr("Irregularity (µm)").into(),
        "errsize" => tr("Size of the figure error").into(),
        "errscale" => tr("Scale of the figure error").into(),
        "errangle" => tr("Angle of the figure error").into(),
        z if z
            .strip_prefix("errz")
            .is_some_and(|n| n.parse::<u16>().is_ok()) =>
        {
            trf("Added figure error Z{}", &[&&z[4..]])
        }
        "semi" => tr("Semi-diameter").into(),
        "ignore" => tr("Ignore this surface").into(),
        "apmax" => tr("Aperture maximum radius").into(),
        "apmin" => tr("Aperture minimum radius").into(),
        "apdx" => tr("Aperture decenter X").into(),
        "apdy" => tr("Aperture decenter Y").into(),
        "aptype" => tr("Aperture type").into(),
        "beforeorder" => tr("Order before the surface").into(),
        "afterorder" => tr("Order after the surface").into(),
        "nd" => tr("Model glass nd").into(),
        "vd" => tr("Model glass vd").into(),
        "dpgf" => tr("Model glass dPgF").into(),
        "tce" => tr("Thermal expansion coefficient").into(),
        "mech" => tr("Mechanical semi-diameter").into(),
        "chip" => tr("Chip zone").into(),
        "cror" => tr("Coordinate return").into(),
        "crsr" => tr("Coordinate return surface").into(),
        "coating" => tr("Coating").into(),
        "csp1" | "csp2" => trf("Curvature solve value {}", &[&&k[3..]]),
        "tsp1" | "tsp2" | "tsp3" => trf("Thickness solve value {}", &[&&k[3..]]),
        p if p.starts_with("psp") && p.contains('_') => {
            let (i, n) = p[3..].split_once('_').unwrap_or_default();
            trf("Parameter {} pickup value {}", &[&n, &i])
        }
        b if tilt_slot(b).is_some() => {
            let (after, i) = tilt_slot(b).unwrap_or_default();
            let what = [
                tr("Decenter X"),
                tr("Decenter Y"),
                tr("Tilt X"),
                tr("Tilt Y"),
                tr("Tilt Z"),
            ][i];
            if after {
                trf("{} after the surface", &[&what])
            } else {
                trf("{} before the surface", &[&what])
            }
        }
        "material" => tr("Material").into(),
        "shift" => tr("Shift").into(),
        a if a.starts_with('a') && a[1..].parse::<u16>().is_ok() => {
            trf("r^{} coefficient", &[&&a[1..]])
        }
        z if z.starts_with('z') && z[1..].parse::<u16>().is_ok() => trf("Zernike {}", &[&&z[1..]]),
        x if x.starts_with('x') && x.contains('y') => trf("XY term {}", &[&x.to_ascii_uppercase()]),
        _ => return String::new(),
    };
    if who.trim().parse::<usize>().is_ok() {
        trf("Surface {} {}", &[&who.trim(), &what])
    } else {
        trf("{} {}", &[&who.trim(), &what])
    }
}

/// 面タイプの係数（偶数次非球面・自由曲面 a2〜a16 と、terms 個までの続き、Zernike z1〜z37、バイコーニックの x の向きの
/// 半径・円錐係数と XY 多項式の項）
fn coef_kinds(typ: &str, terms: usize) -> Vec<String> {
    let t = lensbench_core::edit::surf_type_parse(typ).ok();
    let mut v = Vec::new();
    let asph = |t| {
        t == SurfType::EvenAsph
            || matches!(t, SurfType::Binary1 | SurfType::Binary2)
            || t != SurfType::BiconicXy && lensbench_core::freeform::is_freeform(t)
    };
    if t.is_some_and(asph) {
        let n = if t == Some(SurfType::Binary1) {
            8
        } else {
            terms.max(8)
        };
        v.extend((1..=n).map(|i| format!("a{}", 2 * i)));
    }
    if matches!(t, Some(SurfType::ZernikeStd | SurfType::ZernikeFringe)) {
        v.extend((1..=37).map(|i| format!("z{i}")));
    }
    if t == Some(SurfType::BiconicXy) {
        v.extend(strs(&["rx", "kx"]));
        v.extend((0..crate::lens_data::xy_shown(terms)).map(lensbench_docedit::names::xy_name));
    }
    match t {
        Some(SurfType::Grating) => v.extend(strs(&["lines"])),
        Some(SurfType::Binary1) => v.extend(
            (0..crate::lens_data::xy_shown(terms))
                .map(|i| format!("ph{}", lensbench_docedit::names::xy_name(i))),
        ),
        _ => {}
    }
    v
}

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

/// 面 j の種類 k を core が受け付けるか（core の `System::check_param` と同じ条件）
fn surf_ok(sys: &Sys, j: usize, k: &str) -> bool {
    let (typ, _, mirror) = &sys.surfs[j];
    let t = lensbench_core::edit::surf_type_parse(typ).ok();
    let curved = t.is_some_and(|t| {
        matches!(
            t,
            SurfType::Standard
                | SurfType::EvenAsph
                | SurfType::Grating
                | SurfType::Binary1
                | SurfType::Binary2
        ) || lensbench_core::freeform::is_freeform(t)
    });
    let cb = t == Some(SurfType::CoordBrk);
    match k {
        "r" | "c" | "k" => j > 0 && curved,
        "dx" | "dy" | "tx" | "ty" | "tz" => j > 0,
        "t" => j + 1 < sys.surfs.len(),
        "dn" | "disp" => !mirror && !cb,
        "nd" | "vd" | "dpgf" => sys.models.contains(&j),
        "irr" => j > 0 && j + 1 < sys.surfs.len() && t.is_some_and(SurfType::takes_figure_error),
        _ => true,
    }
}

/// 面 j で候補にする種類
pub fn surf_kinds(sys: &Sys, j: usize, set: Set) -> Vec<String> {
    let typ = sys.surfs[j].0.as_str();
    let cb = typ == "COORDBRK";
    let mut v = match set {
        Set::Var { combo: true } => strs(&["t", "r", "k", "nd", "vd", "dpgf"]),
        Set::Var { .. } if cb => strs(&["t", "dx", "dy", "tx", "ty", "tz"]),
        Set::Var { .. } => strs(&[
            "r", "c", "t", "k", "dx", "dy", "tx", "ty", "tz", "nd", "vd", "dpgf",
        ]),
        Set::Any | Set::Tol if cb => strs(&["t", "dx", "dy", "tx", "ty", "tz"]),
        Set::Any | Set::Tol => strs(&[
            "r", "c", "t", "k", "dx", "dy", "tx", "ty", "tz", "dn", "disp", "nd", "vd", "dpgf",
        ]),
        Set::Swap { .. } => return Vec::new(),
    };
    if !cb {
        v.extend(coef_kinds(typ, sys.terms.get(j).copied().unwrap_or(0)));
    }
    if let (Some(size), Set::Any | Set::Var { combo: false }) = (sys.errs.get(&j), set) {
        v.extend(strs(&[size, "errangle"]));
    }
    if matches!(set, Set::Tol) {
        v.push("irr".into());
    }
    v.retain(|k| surf_ok(sys, j, k));
    v
}

/// 玉・群で候補にする種類
pub fn unit_kinds(set: Set) -> &'static [&'static str] {
    match set {
        Set::Any | Set::Tol => &["shift", "dx", "dy", "tx", "ty", "tz", "dn", "disp"],
        Set::Var { combo: true } => &[],
        Set::Var { .. } | Set::Swap { .. } => &["shift", "dx", "dy", "tx", "ty", "tz"],
    }
}

/// 面の番号で書いた名前（`3.t`）の全部。[`names`] は要素の面を住所で出すので、番号で打っても引けるように足す
pub fn numbered(sys: &Sys, set: Set) -> Vec<String> {
    let of = |j| surf_kinds(sys, j, set).into_iter().map(move |k| (j, k));
    let all = (0..sys.surfs.len()).flat_map(of);
    all.map(|(j, k)| format!("{j}.{k}")).collect()
}

/// 打って絞る欄の候補（[`complete`]）
#[derive(Debug, Clone, PartialEq)]
pub struct Cand {
    pub name: String,
    pub desc: String,
    /// 名前と説明の小文字（打つたびに作らないように）
    low: (String, String),
    /// 住所で書く面・空気の、面の番号の名前（`7.t`）
    number: Option<String>,
}

/// 候補の全部（[`names`] に、面の番号で打っても引けるように番号の名前を添えたもの）
pub fn cands(sys: &Sys, set: Set) -> Vec<Cand> {
    let mut number: std::collections::HashMap<String, String> = Default::default();
    if !matches!(set, Set::Swap { .. }) {
        for n in numbered(sys, set) {
            if let Some(b) = super::var_names::to_block(sys, &n) {
                number.insert(b, n);
            }
        }
    }
    (names(sys, set).into_iter())
        .map(|(name, desc)| Cand {
            low: (name.to_lowercase(), desc.to_lowercase()),
            number: number.remove(&name),
            name,
            desc,
        })
        .collect()
}

/// 候補の (名前, 説明) の全部
pub fn names(sys: &Sys, set: Set) -> Vec<(String, String)> {
    // 自動の玉の名前（`lens1`）は、同じ玉・群のブロックの名前（`L1`）があれば並べない
    let twice = |u: &String| {
        let same = |a: &AutoLens| a.whole && a.auto == *u && sys.units.contains(&a.block);
        sys.autos.iter().any(same)
    };
    let units = || sys.units.iter().filter(|u| !twice(u));
    let mut v: Vec<String> = Vec::new();
    if let Set::Swap { gaps } = set {
        let mut out: Vec<(String, String)> = gaps
            .iter()
            .map(|(id, d)| (format!("{id}.t"), d.clone()))
            .collect();
        for u in units() {
            for k in unit_kinds(set) {
                let n = format!("{u}.{k}");
                let d = param_desc(&n);
                out.push((n, d));
            }
        }
        return out;
    }
    // 要素の面・空気は住所で（番号のままは、名前の無い面と、文書の無い系だけ）。説明に今の番号も出す
    let mut at: std::collections::HashMap<String, usize> = Default::default();
    for j in 0..sys.surfs.len() {
        for k in surf_kinds(sys, j, set) {
            let n = format!("{j}.{k}");
            v.push(match super::var_names::to_block(sys, &n) {
                Some(b) => {
                    at.insert(b.clone(), j);
                    b
                }
                None => n,
            });
        }
    }
    if matches!(set, Set::Var { combo: true }) {
        for (id, place, shift) in &sys.moves {
            v.extend(super::var_names::motion_names(id, *place, *shift));
        }
    }
    for u in units() {
        for k in unit_kinds(set) {
            v.push(format!("{u}.{k}"));
        }
    }
    if matches!(set, Set::Any | Set::Tol) {
        v.push("objx".into());
        v.push("objy".into());
        v.extend((1..=sys.waves).map(|i| format!("wave{i}")));
    }
    v.into_iter()
        .map(|n| {
            let mut d = param_desc(&n);
            if let Some(j) = at.get(&n) {
                d = format!("{d} · {}", trf("Surface {}", &[j]));
            }
            (n, d)
        })
        .collect()
}

/// 打った文字に合う候補（前方一致を先に、次に名前・説明の部分一致）。多すぎるときは先頭だけ。面の番号の名前（`7.t`）は
/// その番号の面だけに当てる（要素の中の番号 `L1:7.t` や、続きの同じ `L7.tilt/0` を番号のつもりの字に当てない）
pub fn complete(all: &[Cand], text: &str) -> Vec<(String, String)> {
    let q = text.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let of_surface = (q.split_once('.'))
        .is_some_and(|(j, _)| !j.is_empty() && j.bytes().all(|b| b.is_ascii_digit()));
    let (mut same, mut head, mut rest) = (Vec::new(), Vec::new(), Vec::new());
    for c in all {
        let pair = || (c.name.clone(), c.desc.clone());
        let number = c.number.as_deref().unwrap_or_default();
        match lensbench_gui_base::choices::match_rank(&c.low.0, &c.low.1, &q) {
            // 面の番号の名前が先（番号の名前が無い候補は number が空で、どちらにも当たらない）
            _ if number == q => same.push(pair()),
            _ if number.starts_with(&q) => head.push(pair()),
            Some(true) => head.push(pair()),
            Some(false) if !of_surface && rest.len() < 200 => rest.push(pair()),
            _ => {}
        }
    }
    same.extend(head);
    same.extend(rest);
    same.truncate(200);
    same
}
