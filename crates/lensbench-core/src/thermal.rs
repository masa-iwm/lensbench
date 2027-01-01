//! 熱の構成を作る（OpticStudio の Make Thermal に当たる）。
//!
//! 温度の一覧から、マルチコンフィグの表に温度・気圧の行と、各温度での曲率・厚さ・非球面の係数・半直径・機械半径・
//! チップゾーンの行を作る。構成 1 は元の系（今の温度・気圧）で、構成 2 以降が与えた温度。屈折率は構成の温度・気圧から
//! 材料の式で決まる（屈折率を環境に合わせる設定 [`System::adjust_index`] が切れていれば入れる。OpticStudio と同じ）。
//!
//! 規則（OpticStudio 2026 R1.01 の Make Thermal の熱のピックアップの値で確かめた）:
//! - 線膨張係数 α: ガラスの面はカタログの TCE（面の後ろがガラスならそのガラス、空気なら前のガラス）、鏡と前後とも空気の
//!   面はレンズデータの TCE の列。温度差 ΔT は元の系の温度から
//! - 曲率 c / (1 + α ΔT)、非球面（偶数次）の r^(2n) の係数 × (1 + α ΔT)^(1 − 2n)、円錐係数はそのまま。半直径・機械半径・
//!   チップゾーンは × (1 + α ΔT)。ガラスの厚さは × (1 + α ΔT)（そのガラスの α）
//! - 面タイプのパラメータ（2026 R1.01 で 10 種を確かめた）は [`asph_exponent`]。表に置けないもの（トロイダル面・Fresnel の
//!   曲率と係数、Zernike の項、Binary 2 の位相の正規化半径など）は変えずに注意を出す
//! - 空気の間隔は、間隔の前後の面の縁を結ぶ薄い円筒のスペーサー（α は間隔の面のレンズデータの TCE）とみる。
//!   0 なら設定の鏡筒の係数 [`ThermalSpec::housing_tce`]。スペーサーの長さ（縁から縁）が × (1 + α_m ΔT)、縁の高さの伸びは面ごとに [`Edge`]。中心の厚さは縁の長さと、その高さでの
//!   温度の後の矢高から決める
//!
//! 熱のピックアップ（元の系を変えると追いかける）は作らず、作った時の値を表に書く。

use crate::error::Result;
use crate::invalid;
use crate::material::Material;
use crate::param::{Kind, Param};
use crate::surface::{SurfType, Surface};
use crate::system::System;
use serde::{Deserialize, Serialize};

/// 熱の構成の設定（serve の `thermal` の params と `write` の `thermal`、プロジェクトの `design.thermal` も同じ形）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThermalSpec {
    /// 足す構成の温度 [°C]
    pub temps: Vec<f64>,
    /// 足す構成の気圧 [atm]（空なら元の系の気圧、それ以外は temps と同じ数）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pressures: Vec<f64>,
    /// 空気の間隔を決める鏡筒の線膨張係数 [1e-6/°C]（アルミニウム合金で約 23.6）。面に間隔の膨張係数（TCE）のある所はその値。
    /// 省くと 0（伸びない）で、注意を出す
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub housing_tce: Option<f64>,
}

/// 熱の構成を作った結果
#[derive(Debug, Clone)]
pub struct Thermal {
    /// 構成 1 が元の系、構成 2 以降が与えた温度の系（今の構成は 1）
    pub system: System,
    /// 構成の名前（「20 °C」、気圧が元の系と違えば「60 °C, 0.5 atm」。.zmx の構成の題名に使う）
    pub names: Vec<String>,
    pub warnings: Vec<String>,
}

/// 温度 temps [°C]・気圧 pres [atm] の構成の名前（先頭が元の系）。同じ温度・気圧が 2 つあれば後ろに番号
fn names(temps: &[f64], pres: &[f64]) -> Vec<String> {
    let num = crate::text::fmt_num;
    let mut out: Vec<String> = Vec::new();
    for (t, p) in temps.iter().zip(pres) {
        let mut n = format!("{} °C", num(*t));
        if *p != pres[0] {
            n += &format!(", {} atm", num(*p));
        }
        let base = n.clone();
        for k in 2.. {
            if !out.contains(&n) {
                break;
            }
            n = format!("{base} ({k})");
        }
        out.push(n);
    }
    out
}

/// 鏡筒の線膨張係数 a [1e-6/°C] の桁がおかしいときの注意。1/°C のつもりの値（0.000023）は、膨張なしと同じ答えになるのに
/// 気付けない。低膨張のガラスセラミックスは 0.05 ほど、樹脂は 200 ほどまであるので、その外だけ
fn odd_tce(a: f64) -> Option<String> {
    let per_deg = crate::text::fmt_num((a * 1e12).round() / 1e6);
    match a.abs() {
        x if x > 0.0 && x < 0.01 => Some(format!(
            "the housing expansion coefficient {a} is taken in 1e-6/°C, which is almost no expansion (for {a} /°C give {per_deg})"
        )),
        x if x > 300.0 => Some(format!(
            "the housing expansion coefficient {a} is taken in 1e-6/°C, which is more than plastics expand (aluminum is about 23.6)"
        )),
        _ => None,
    }
}

/// ガラスの屈折率を、室温から遠く離れた温度 temps [°C] へ外挿しているときの注意（屈折率を環境に合わせる系で、カタログの
/// ガラスがあるとき）。温度の式が使える範囲はカタログに無いので、広めに決めた範囲の外だけ
pub fn extrapolation_note(s: &System, temps: &[f64]) -> Option<String> {
    let t = temps.iter().find(|t| !(-150.0..=200.0).contains(*t))?;
    let catalog = |m: &Material| match m {
        Material::Glass(name) => s
            .glasses
            .get(name)
            .is_some_and(|g| g.formula != crate::usermaterial::USER_FORMULA),
        _ => false,
    };
    (s.adjust_index && s.surfaces.iter().any(|d| catalog(&d.mat))).then(|| {
        format!("the temperature {t} °C is far from room temperature, so the glass indices are extrapolated (the glass catalogs don't give the range of their temperature formulas)")
    })
}

/// 面 j の線膨張係数 [1/°C]（モジュールの説明の規則）
fn alpha(s: &System, j: usize, warn: &mut Vec<String>) -> f64 {
    let glass_tce = |m: &Material, warn: &mut Vec<String>| -> Option<f64> {
        match m {
            Material::Glass(name) => Some(match s.glasses.get(name).and_then(|g| g.props) {
                Some(p) => p.tce * 1e-6,
                None => {
                    warn.push(format!("surface {j}: no TCE for {name} (taken as 0)"));
                    0.0
                }
            }),
            Material::Model { .. } | Material::Index(_) => {
                warn.push(format!(
                    "surface {j}: a model glass has no TCE (taken as 0)"
                ));
                Some(0.0)
            }
            _ => None,
        }
    };
    let d = &s.surfaces[j];
    if let Some(a) = glass_tce(&d.mat, warn) {
        return a;
    }
    if !d.is_mirror() && j > 0 {
        if let Some(a) = glass_tce(&s.surfaces[j - 1].mat, warn) {
            return a;
        }
    }
    d.tce * 1e-6
}

/// 面 j がレンズの面（前か後ろがガラス、または鏡）か
fn lens_surface(s: &System, j: usize) -> bool {
    let glass = |m: &Material| m.is_medium() && !m.is_air();
    let d = &s.surfaces[j];
    d.is_mirror() || glass(&d.mat) || (j > 0 && glass(&s.surfaces[j - 1].mat))
}

/// 面 j の y = h の矢高（面の無い所では、面がある所の終わりの矢高）
fn sag(s: &System, j: usize, h: f64) -> f64 {
    let d = &s.surfaces[j];
    d.nominal().sag(0.0, d.formed_to(h)).0
}

/// 空気の間隔のスペーサーが当たる縁（OpticStudio 2026 R1.01 で確かめた）。高さはクリア半径と円形の開口の大きい方 + チップゾーン。
/// 機械半径（[`System::mech_radius`]。表に書く値と同じ）がそれより大きい面は、形が終わる所（[`System::edge_radius`]）に当たる
struct Edge {
    /// 元の温度の高さ
    h: f64,
    /// 縁の外に平らな輪がある
    ring: bool,
    /// 高さのうち、ガラスと一緒に伸びる分（円形の開口は表に行が無く、温度で変わらない）
    grows: f64,
    chip: bool,
}

impl Edge {
    fn of(s: &System, j: usize) -> Edge {
        let d = &s.surfaces[j];
        let end = s.edge_radius(j);
        let semi = d.semi.abs() + d.chip_zone;
        let ring = s.mech_radius(j) > end.max(semi) * (1.0 + 1e-12);
        let h = if ring { end } else { end.max(semi) };
        let open = matches!(d.ap, crate::surface::Aperture::Circular { .. }) && h == end;
        Edge {
            h,
            ring,
            grows: if open { d.chip_zone } else { h },
            chip: d.chip_zone > 0.0,
        }
    }

    /// 温度の後の高さ。`air`・`glass` はスペーサーと面のガラスの α ΔT。輪のある面は形の終わりと一緒に、無い面はスペーサーと
    /// 一緒に動く。チップゾーンのある面は、2 つの低い方。間隔の前後の大小・相手がダミー面かにはよらない
    fn at(&self, air: f64, glass: f64) -> f64 {
        let (end, spacer) = (self.h + self.grows * glass, self.h * (1.0 + air));
        if self.ring {
            end
        } else if self.chip {
            end.min(spacer)
        } else {
            spacer
        }
    }
}

/// 熱の構成を作る（元の系がマルチコンフィグなら、構成 base の系を元にし、表はその系の値で作り直す）
pub fn make_thermal(s: &System, base: usize, spec: &ThermalSpec) -> Result<Thermal> {
    if spec.temps.is_empty() {
        invalid!("give one or more temperatures");
    }
    if !spec.pressures.is_empty() && spec.pressures.len() != spec.temps.len() {
        invalid!(
            "{} pressures for {} temperatures",
            spec.pressures.len(),
            spec.temps.len()
        );
    }
    if let Some(t) = spec
        .temps
        .iter()
        .find(|t| !(t.is_finite() && **t >= -273.15))
    {
        invalid!("temperature {t} °C (give -273.15 °C or more)");
    }
    if let Some(p) = spec
        .pressures
        .iter()
        .find(|p| !(p.is_finite() && **p >= 0.0))
    {
        invalid!("pressure {p} atm");
    }
    if let Some(a) = spec.housing_tce.filter(|a| !a.is_finite()) {
        invalid!("housing expansion coefficient {a}");
    }
    let mut warnings: Vec<String> = spec.housing_tce.and_then(odd_tce).into_iter().collect();
    let mut s0 = s.config(base)?;
    if s0.configs.is_some() {
        s0.set_config_count(1)?;
    }
    if !s0.adjust_index {
        // 屈折率を構成の温度・気圧に合わせる（OpticStudio の Make Thermal も入れる）
        s0.edit(|p| {
            p.adjust_index = true;
            Ok(())
        })?;
        warnings.push(
            "turned on adjust index to the environment (the glass indices follow the temperature and pressure)"
                .into(),
        );
    }
    warnings.extend(extrapolation_note(&s0, &spec.temps));
    let img = s0.image();
    let t_nom = s0.temperature;
    let al: Vec<f64> = (0..=img).map(|j| alpha(&s0, j, &mut warnings)).collect();
    let lens: Vec<bool> = (0..=img).map(|j| lens_surface(&s0, j)).collect();
    let in_air = crate::elements::air_after(&s0);
    let left = |j: usize| {
        let d = &s0.surfaces[j];
        d.is_coord_break() && !d.ignore && !(in_air[j] && spec.housing_tce.is_some())
    };
    if (0..=img).any(left) {
        warnings
            .push("coordinate breaks are left as they are (their thickness doesn't expand)".into());
    }
    let n = spec.temps.len() + 1;
    // 構成 k（0 始まり、0 が元の系）の温度差
    let dts: Vec<f64> = std::iter::once(0.0)
        .chain(spec.temps.iter().map(|t| t - t_nom))
        .collect();
    let mut rows: Vec<(Param, Vec<f64>)> = Vec::new();
    let temps: Vec<f64> = std::iter::once(t_nom)
        .chain(spec.temps.iter().copied())
        .collect();
    let pres: Vec<f64> = std::iter::once(s0.pressure)
        .chain((0..spec.temps.len()).map(|i| spec.pressures.get(i).copied().unwrap_or(s0.pressure)))
        .collect();
    let names = names(&temps, &pres);
    rows.push((Param::system(Kind::Temp), temps));
    rows.push((Param::system(Kind::Pres), pres));
    let scaled = |v: f64, a: f64| -> Vec<f64> { dts.iter().map(|dt| v * (1.0 + a * dt)).collect() };
    // 曲率
    for j in 1..img {
        let d = &s0.surfaces[j];
        if d.ignore || d.is_coord_break() || !lens[j] {
            continue;
        }
        // 曲率を表に置けない面（Tilted は形に効かない。トロイダル面・Fresnel は lensbench の表に置けない）
        if s0.check_param(Param::new(j, Kind::Curv)).is_err() {
            if d.c != 0.0 {
                warnings.push(format!("surface {j}: the curvature is not scaled (it can't be a configuration row of this surface type)"));
            }
            continue;
        }
        rows.push((
            Param::new(j, Kind::Curv),
            dts.iter().map(|dt| d.c / (1.0 + al[j] * dt)).collect(),
        ));
        // x の向きの断面を別に持つ面（半径で書く。0 は平ら）
        if let Some(x) = d.x_section().filter(|x| x.c != 0.0) {
            rows.push((Param::new(j, Kind::RadiusX), scaled(1.0 / x.c, al[j])));
        }
    }
    // 厚さ
    let mut fixed_gaps = false;
    for j in 1..img {
        let d = &s0.surfaces[j];
        if d.ignore || !d.t.is_finite() {
            continue;
        }
        if d.is_coord_break() {
            // 空気の中の座標ブレークの厚みも鏡筒が決める間隔（傾けたレンズ・ミラーの後）。縁の高さの分は、前の光学面の行に出る。
            // ガラスの中（プリズムの面へ戻る厚みなど）は鏡筒の間隔ではない
            if in_air[j] && d.t != 0.0 {
                match spec.housing_tce {
                    Some(a) => rows.push((Param::new(j, Kind::Thick), scaled(d.t, a * 1e-6))),
                    None => fixed_gaps = true,
                }
            }
            continue;
        }
        let glass = d.mat.is_medium() && !d.mat.is_air();
        let v = if glass {
            scaled(d.t, al[j])
        } else {
            // 次の有効な面（無視した面は飛ばす）
            let Some(b) = (j + 1..=img).find(|&i| !s0.surfaces[i].ignore) else {
                continue;
            };
            // ガラスの中のミラーの後（裏面鏡の戻りなど）は鏡筒の間隔ではない
            let housing = spec.housing_tce.filter(|_| in_air[j]);
            let tce = match d.tce == 0.0 {
                true => housing.unwrap_or(0.0),
                false => d.tce,
            };
            fixed_gaps |= tce == 0.0 && d.t != 0.0 && in_air[j] && spec.housing_tce.is_none();
            let am = tce * 1e-6;
            let (ef, eb) = (Edge::of(&s0, j), Edge::of(&s0, b));
            let sf = |h: f64| if lens[j] { sag(&s0, j, h) } else { 0.0 };
            let sb = |h: f64| if lens[b] { sag(&s0, b, h) } else { 0.0 };
            let e0 = d.t - sf(ef.h) + sb(eb.h);
            dts.iter()
                .map(|dt| {
                    let (gf, gb) = (1.0 + al[j] * dt, 1.0 + al[b] * dt);
                    // 温度の後の形は長さが全部 (1 + α ΔT) 倍: z_T(h) = g z(h / g)
                    let zf = gf * sf(ef.at(am * dt, al[j] * dt) / gf);
                    let zb = gb * sb(eb.at(am * dt, al[b] * dt) / gb);
                    e0 * (1.0 + am * dt) + zf - zb
                })
                .collect()
        };
        if v.iter().any(|x| !x.is_finite()) {
            invalid!("surface {j}: the thickness can't be expanded (the sag at the semi-diameter is undefined)");
        }
        rows.push((Param::new(j, Kind::Thick), v));
    }
    if fixed_gaps && dts.iter().any(|dt| *dt != 0.0) {
        warnings.push(
            "some air spaces have no expansion coefficient, so the housing doesn't expand (give the coefficient of the housing)"
                .into(),
        );
    }
    // 非球面の係数・半直径・機械半径・チップゾーン
    for j in 1..img {
        let d = &s0.surfaces[j];
        if d.ignore || d.is_coord_break() || !lens[j] {
            continue;
        }
        // 面タイプのパラメータ（asph の i 番目）: 形の長さが全部 (1 + α ΔT) 倍になる z_T(h) = g z(h / g) の倍率
        let n_asph = d.asph().len().min(crate::form::asph_parm_last(d.typ()));
        let mut lost = false;
        for i in 0..n_asph as u8 {
            let Some(e) = asph_exponent(d.typ(), i as usize) else {
                continue;
            };
            let par = Param::new(j, Kind::Asph(i));
            let Ok(v) = s0.get_param(par) else {
                if d.asph()[i as usize] != 0.0 {
                    lost = true;
                }
                continue;
            };
            rows.push((
                par,
                dts.iter()
                    .map(|dt| v * (1.0 + al[j] * dt).powf(e))
                    .collect(),
            ));
        }
        // XY 多項式 a (x/N)^m (y/N)^n: 正規化半径は変えず、係数を (1 + α ΔT)^(1 − m − n) 倍にする
        for (m, n, a) in d.xy().into_iter().flat_map(|p| p.terms()) {
            let e = 1 - (m + n) as i32;
            let kind = Kind::Xy(crate::biconic::term_index(m, n) as u8);
            rows.push((
                Param::new(j, kind),
                dts.iter()
                    .map(|dt| a * crate::jet::powi(1.0 + al[j] * dt, e))
                    .collect(),
            ));
        }
        // Binary 1 の位相: 係数はそのままで正規化半径が (1 + α ΔT) 倍になるのと同じに、係数を (1 + α ΔT)^(−m − n) 倍にする
        for (m, n, a) in d.bin1().into_iter().flat_map(|b| b.poly.terms()) {
            let kind = Kind::Phase(crate::biconic::term_index(m, n) as u8);
            let v = dts
                .iter()
                .map(|dt| a * crate::jet::powi(1.0 + al[j] * dt, -((m + n) as i32)))
                .collect();
            rows.push((Param::new(j, kind), v));
        }
        // 回折格子の溝の間隔が (1 + α ΔT) 倍
        if let Some(g) = d.grating() {
            let v = dts
                .iter()
                .map(|dt| g.lines_per_mm / (1.0 + al[j] * dt))
                .collect();
            rows.push((Param::new(j, Kind::Lines), v));
        }
        if lost {
            warnings.push(format!(
                "surface {j}: the surface type parameters are not scaled (they can't be configuration rows of this surface type)"
            ));
        }
        if let Some(w) = unscaled(d, j) {
            warnings.push(w);
        }
        rows.push((Param::new(j, Kind::Semi), scaled(d.semi.abs(), al[j])));
        rows.push((
            Param::new(j, Kind::MechSemi),
            scaled(s0.mech_radius(j), al[j]),
        ));
        rows.push((Param::new(j, Kind::ChipZone), scaled(d.chip_zone, al[j])));
    }
    let mut out = s0.clone();
    // 表の値を書く曲率・厚さのソルブは外す（値は元の系のまま。OpticStudio も熱の解析の前に外すよう求める）
    for (p, _) in &rows {
        let k = match p.kind {
            Kind::Curv | Kind::Thick => p.kind,
            _ => continue,
        };
        let j = p.index();
        if out
            .solves
            .iter()
            .any(|q| q.surf == j && q.kind.param_kind() == k)
        {
            out.remove_solve(j, k)?;
            warnings.push(if k == Kind::Curv {
                format!("removed the curvature solve of surface {j} (the value of the original system is kept)")
            } else {
                format!("removed the thickness solve of surface {j} (the value of the original system is kept)")
            });
        }
    }
    out.set_config_count(n)?;
    out.set_config_rows(rows)?;
    let system = out.config(1)?;
    Ok(Thermal {
        system,
        names,
        warnings,
    })
}

/// 面タイプ t のパラメータ asph[i]（.zmx の PARM i + 1。トロイダル面は表に置けないので使わない）の、(1 + α ΔT) の何乗を掛けるか。
/// 変えないものは None（OpticStudio 2026 R1.01 の Make Thermal と同じ）
fn asph_exponent(t: SurfType, i: usize) -> Option<f64> {
    let n = i as f64 + 1.0;
    match t {
        // r^(2n) の係数
        SurfType::EvenAsph
        | SurfType::Binary1
        | SurfType::Binary2
        | SurfType::Fresnel
        | SurfType::CylFresnel
        | SurfType::ZernikeStd
        | SurfType::ZernikeFringe
        | SurfType::GridSag => Some(1.0 - 2.0 * n),
        // r^n の係数
        SurfType::OddAsph => Some(1.0 - n),
        // 偏心 x・y と Zs・Za・Zc（半直径で正規化した ρ の項の大きさ）は長さ、傾き・角度は変えない
        SurfType::Irregular => matches!(i, 0 | 1 | 4 | 5 | 6).then_some(1.0),
        // Tilted の tan は変えない
        _ => None,
    }
}

/// 熱の構成で伸び縮みさせられない面 j のパラメータの注意（OpticStudio は伸び縮みさせるが、lensbench のマルチコンフィグの表に置けないもの）
fn unscaled(d: &Surface, j: usize) -> Option<String> {
    Some(match d.typ() {
        SurfType::Toroidal => format!(
            "surface {j}: the radius of rotation and the aspheric terms of the toroidal surface are not scaled"
        ),
        SurfType::ZernikeStd | SurfType::ZernikeFringe => format!(
            "surface {j}: the Zernike terms and their normalization radius and decenter are not scaled"
        ),
        SurfType::GridSag => {
            format!("surface {j}: the Zernike terms and the grid of the grid sag surface are not scaled")
        }
        SurfType::Binary2 => {
            format!("surface {j}: the normalization radius of the binary 2 phase is not scaled")
        }
        SurfType::User | SurfType::UserShape => {
            format!("surface {j}: the parameters of the user-defined surface are not scaled")
        }
        _ => return None,
    })
}
