//! .zmx の面: 面の行（RawSurf）を面（Surface）にする。面タイプ・材料・面タイプごとの形・傾き偏心・開口・屈折率

use super::values::Glasses;
use super::*;
use lensbench_core::coord_return::{CoordReturn, ReturnMode};
use lensbench_core::material::Material as M;
use std::sync::Arc;

/// 面を作るのに要る、系の値と解いた値
pub(super) struct Ctx<'a> {
    pub raw: &'a Raw,
    pub opt: &'a LoadOptions,
    pub ops: &'a Ops,
    /// 面ごとの厚さ・PARM・材料（ピックアップとマルチコンフィグを当てたもの）
    pub th: &'a [f64],
    pub parm: &'a [BTreeMap<i64, f64>],
    pub mats: &'a [Material],
    pub stop: usize,
    /// GRIN の材料（GRIN の面があるときだけ）
    pub grin: Option<&'a lensbench_core::grin::GrinData>,
    pub wl: &'a [f64],
    pub glasses: &'a Glasses,
    /// 温度 [°C]・気圧 [atm]・屈折率を空気に合わせるか（ENVD）
    pub env: (f64, f64, bool),
}

/// 面の後の傾き偏心のピックアップ（元の面, 反転）
pub(super) type AfterPick = Option<(usize, bool)>;

/// 面の並びと、面ごとの面の後の傾き偏心のピックアップ
pub(super) type Surfaces = (Vec<Surface>, Vec<AfterPick>);

/// 続いた足す面（面の番号と面。無視する面も）
pub(super) type Adds = Vec<(usize, Surface)>;

impl Ctx<'_> {
    pub(super) fn surfaces(&self) -> Result<Surfaces> {
        let ns = self.raw.surfs.len();
        let mut sf: Vec<Surface> = Vec::with_capacity(ns);
        let mut after: Vec<AfterPick> = Vec::with_capacity(ns);
        let mut nprev = vec![1.0; self.wl.len()];
        let mut adds = Vec::new();
        for (k, s) in self.raw.surfs.iter().enumerate() {
            if s.composite {
                // 厚さなどの列の値は、ピックアップの元になるので残す
                let (d, a) = self.composite(k)?;
                sf.push(Surface {
                    form: Form::Standard,
                    ignore: true,
                    stop: false,
                    ..d.clone()
                });
                after.push(a);
                adds.push((k, d));
                continue;
            }
            let (mut d, a, n) = self.surface(k, s, &nprev)?;
            if !adds.is_empty() {
                super::composite::put(&mut d, k, &std::mem::take(&mut adds))?;
            }
            if !d.ignore {
                nprev = n;
            }
            after.push(a);
            sf.push(d);
        }
        if self.opt.fixed_semi {
            self.fill_semi(&mut sf);
        }
        Ok((sf, after))
    }

    /// 足す面 k と、面の後の傾き偏心のピックアップ（材料は使わない）
    fn composite(&self, k: usize) -> Result<(Surface, AfterPick)> {
        let mats = vec![(String::new(), None); self.mats.len()];
        let cx = Ctx {
            mats: &mats,
            ..*self
        };
        let one = vec![1.0; self.wl.len()];
        let (d, after, _) = cx.surface(k, &self.raw.surfs[k], &one)?;
        Ok((d, after))
    }

    /// 受ける面ごとの、前に続いた足す面
    pub(super) fn composites(&self) -> Result<Vec<(usize, Adds)>> {
        let mut out = Vec::new();
        let mut adds = Vec::new();
        for (k, s) in self.raw.surfs.iter().enumerate() {
            if s.composite {
                adds.push((k, self.composite(k)?.0));
            } else if !adds.is_empty() {
                out.push((k, std::mem::take(&mut adds)));
            }
        }
        Ok(out)
    }

    /// カタログの玉の、自動で径が書いていない面（DIAM の行が無い。値は 0）の半直径を、ファイルの機械半径（MEMA。自動でも
    /// 値は書いてある）で埋める。0 のまま固定すると浮動開口が光を全部止め、玉の径も 0 になる。同じガラスの両側の面は
    /// 1 つの玉なので、大きい方の値にする（円柱レンズの後ろの面などは、自動の機械半径が光線の高さのままで玉より小さい）
    fn fill_semi(&self, sf: &mut [Surface]) {
        let raws = &self.raw.surfs;
        let listed = |k: usize, sf: &[Surface]| {
            let mech = raws[k].mema.unwrap_or(raws[k].mema_auto);
            sf[k].semi.max(mech)
        };
        let glass = |k: usize, sf: &[Surface]| {
            !sf[k].is_coord_break() && !sf[k].is_mirror() && !matches!(sf[k].mat, M::Air)
        };
        let found: Vec<(usize, f64)> = (1..sf.len().saturating_sub(1))
            .filter(|&k| {
                sf[k].semi == 0.0
                    && raws[k].diam_mode.unwrap_or(0) == 0
                    && !self.ops.contains_key(&("SDIA".to_string(), k as i64))
            })
            .map(|k| {
                let mut r = listed(k, sf);
                if glass(k, sf) {
                    r = r.max(listed(k + 1, sf));
                }
                if k > 1 && glass(k - 1, sf) {
                    r = r.max(listed(k - 1, sf));
                }
                (k, r)
            })
            .collect();
        for (k, r) in found {
            sf[k].semi = r;
            if let Aperture::Floating { semi } = &mut sf[k].ap {
                *semi = r;
            }
        }
    }

    /// 面 k。面の後の傾き偏心のピックアップと、面の後の媒質の屈折率（波長ごと、nprev は前の媒質）も返す
    fn surface(
        &self,
        k: usize,
        s: &RawSurf,
        nprev: &[f64],
    ) -> Result<(Surface, AfterPick, Vec<f64>)> {
        let ki = k as i64;
        let fop = |op: &str, p1: i64, default: f64| fop(self.ops, op, p1, default);
        let name = s.typ.clone().unwrap_or_else(|| "STANDARD".into());
        let typ = surf_type(&name, k)?;
        let (mut mat, model) = self.mats[k].clone();
        if let Some((nd, vd, dp)) = model {
            mat = if vd == 0.0 {
                format!("{nd:.2},{vd:.1}")
            } else if dp == 0.0 {
                // 分散あり: 書き出しで値を戻せるように丸めない
                format!("{nd},{vd}")
            } else {
                format!("{nd},{vd},{dp}")
            };
        }
        let ign = k > 0 && fop("IGNR", ki, if s.ignore { 1.0 } else { 0.0 }) != 0.0;
        let p = |i: i64| self.parm[k].get(&i).copied().unwrap_or(0.0);
        let mut d = Surface {
            form: Form::of(typ),
            ignore: ign,
            t: self.th[k],
            comment: s.comment.clone(),
            // モデルガラスは値で持つ（分散のないものも丸めない）
            mat: match model {
                _ if typ == SurfType::CoordBrk => M::Inherit,
                Some((nd, 0.0, _)) => M::Index(nd),
                Some((nd, vd, dpgf)) => M::Model { nd, vd, dpgf },
                None => M::parse(&mat),
            },
            coat: s.coat.clone().unwrap_or_default(),
            stop: k == self.stop,
            tce: s.tced.unwrap_or(0.0),
            semi: fop("SDIA", ki, s.diam.unwrap_or(0.0)),
            // 自動（DIAM … 0、欄がなければ自動）。マルチコンフィグの SDIA で値を決める面は固定
            semi_auto: !self.opt.fixed_semi
                && s.diam_mode.unwrap_or(0) == 0
                && !self.ops.contains_key(&("SDIA".to_string(), ki)),
            mech_semi: s.mema,
            chip_zone: s.oema,
            ..Default::default()
        };
        birefringent(&name, s, &p, k, &mut d)?;
        // 面タイプの PARM の値（番号と値の対応は Surface::set_parm の 1 か所）
        let set_parms = |d: &mut Surface| {
            for i in 1..=8 {
                d.set_parm(i, p(i as i64));
            }
        };
        if matches!(
            typ,
            SurfType::Jones | SurfType::CoordBrk | SurfType::Paraxial
        ) {
            set_parms(&mut d);
        }
        self.shape(typ, s, &mut d, &mat, &p, k)?;
        // 係数の並び（Tilted・Irregular は決まった数だけ）とトロイダルの回転半径（0 は無限 = 円柱面）
        if is_extended(&name) {
            *d.asph_mut().expect("asphere terms") = extended_terms(s, typ, k)?;
        } else if lensbench_core::form::asph_parm_base(typ).is_some() {
            set_parms(&mut d);
        }
        self.profile(typ, s, &mut d, k)?;
        let after = tilts(s, &mut d, k)?;
        aperture(s, k, &mut d, self.ops);
        let n = self.index(&d, typ, &mat, model, nprev, k)?;
        if let Some(lensbench_core::surface::Bire::In { ne, .. }) = d.bire.as_mut() {
            let en = lensbench_core::surface::Bire::e_name(&mat);
            let Some(g) = self.glasses.map.get(&en) else {
                let why = &self.glasses.why;
                invalid!(code = lensbench_core::error::code::GLASS_NOT_FOUND; "extraordinary glass {en} of birefringent material {mat} (surface {k}) is not in the catalogs{why}");
            };
            let (temp, pres, adjust) = self.env;
            *ne = self
                .wl
                .iter()
                .map(|&l| g.index(l, temp, pres, adjust))
                .collect();
        }
        Ok((d, after, n))
    }

    /// 面タイプごとの形（近軸レンズの確かめ、Zernike・Grid Sag、Binary 2、GRIN、円柱フレネル）
    fn shape(
        &self,
        typ: SurfType,
        s: &RawSurf,
        d: &mut Surface,
        mat: &str,
        p: &dyn Fn(i64) -> f64,
        k: usize,
    ) -> Result<()> {
        match typ {
            SurfType::Paraxial => {
                // 0・1 は基準 D0〜D3 で OpticStudio と一致を確認済み。それ以外は未確認
                if !(0..=1).contains(&d.opd_mode()) {
                    notimpl!("paraxial lens (surface {k}) OPD mode {}", d.opd_mode());
                }
                if d.focal() == 0.0 {
                    invalid!("paraxial lens (surface {k}) focal length is 0");
                }
            }
            SurfType::ZernikeStd | SurfType::ZernikeFringe | SurfType::GridSag => {
                freeform_surface(s, d, typ, p, k)?;
            }
            SurfType::Binary2 => {
                // PARM 0 は回折次数。XDAT 1 は項の数、2 は正規化半径、k+2 は ρ^{2k} の係数 [rad]
                let nt = s.xdat.get(&1).copied().unwrap_or(0.0);
                if nt < 0.0 || nt.fract() != 0.0 || nt > 240.0 {
                    invalid!("surface {k}: {nt} Binary 2 terms");
                }
                let norm = s.xdat.get(&2).copied().unwrap_or(1.0);
                if !(norm > 0.0 && norm.is_finite()) {
                    invalid!("surface {k}: Binary 2 normalization radius {norm}");
                }
                let coef = (0..nt as i64)
                    .map(|j| s.xdat.get(&(j + 3)).copied().unwrap_or(0.0))
                    .collect();
                d.form = Form::Binary2 {
                    asph: Vec::new(),
                    bin2: Some(Arc::new(lensbench_core::surface::Binary2 {
                        order: p(0),
                        norm,
                        coef,
                    })),
                };
            }
            SurfType::Binary1 => binary1_surface(s, d, p, k)?,
            SurfType::Grating => {
                // PARM 1 は溝の密度 [本/µm]、2 は回折次数
                let grating = lensbench_core::diffract::Grating {
                    lines_per_mm: p(1) * 1e3,
                    order: p(2),
                };
                d.form = Form::Grating { grating };
            }
            SurfType::Gradium | SurfType::Gradient9 | SurfType::Gradient5 => {
                if mat.eq_ignore_ascii_case("MIRROR") {
                    notimpl!("surface {k}: mirror on a GRIN surface");
                }
                let gd = self.grin.expect("GRIN のデータは読込済み");
                let g = if typ == SurfType::Gradium {
                    // PARM 0 素材の厚さ（分布のファイルの値）、1 Δt、2 Δz、3 頂点の基準の屈折率（表示用）、
                    // 4〜7 dx dy tx ty、8 端の扱い
                    let cap = p(8);
                    if !(0.0..=3.0).contains(&cap) || cap.fract() != 0.0 {
                        invalid!("surface {k}: Gradium end handling {cap}");
                    }
                    gd.gradium(mat, p(2), [p(4), p(5), p(6), p(7)], cap as u8, p(1))?
                } else if typ == SurfType::Gradient5 {
                    // PARM 1 Δt、2 n0、3・4 Nr2 Nr4、5〜8 Nz1〜Nz4、9・10 X・Y Tangent（OpticStudio 26.1 の列）。
                    // 分散の名前は GLAS。Tangent はまだ扱わない
                    if let Some(i) = (9..=29).find(|&i| p(i) != 0.0) {
                        notimpl!("surface {k}: Gradient 5 parameter {i} (only 1 to 8 are read)");
                    }
                    let coef = lensbench_core::grin::Grad5Coef {
                        n0: p(2),
                        r: [p(3), p(4)],
                        z: [p(5), p(6), p(7), p(8)],
                    };
                    gd.grad5(mat, coef, p(1))?
                } else {
                    gd.grad9(mat, [p(2), p(3)], p(1))?
                };
                let grin = Some(Arc::new(g));
                d.form = match typ {
                    SurfType::Gradium => Form::Gradium { grin },
                    SurfType::Gradient5 => Form::Gradient5 { grin },
                    _ => Form::Gradient9 { grin },
                };
            }
            SurfType::CylFresnel => {
                // XDAT 1 は項の数、2・3 は屈折の面の曲率・円錐係数、k+3 は y^{2k} の係数
                let nt = s.xdat.get(&1).copied().unwrap_or(0.0);
                if nt < 0.0 || nt.fract() != 0.0 || nt > 240.0 {
                    invalid!("surface {k}: {nt} Cylinder Fresnel terms");
                }
                let coef = (0..nt as i64)
                    .map(|j| s.xdat.get(&(j + 4)).copied().unwrap_or(0.0))
                    .collect();
                d.form = Form::CylFresnel {
                    asph: Vec::new(),
                    cylf: Some(Arc::new(lensbench_core::surface::CylFresnel {
                        c: s.xdat.get(&2).copied().unwrap_or(0.0),
                        k: s.xdat.get(&3).copied().unwrap_or(0.0),
                        coef,
                    })),
                };
            }
            SurfType::BiconicXy => biconic_surface(s, d, p, k)?,
            _ => {}
        }
        Ok(())
    }

    /// 曲率・円錐係数（曲率を持つ面タイプだけ）と、面タイプに合わない値の確かめ
    fn profile(&self, typ: SurfType, s: &RawSurf, d: &mut Surface, k: usize) -> Result<()> {
        if !matches!(
            typ,
            SurfType::Standard
                | SurfType::Fresnel
                | SurfType::CylFresnel
                | SurfType::Binary1
                | SurfType::Binary2
                | SurfType::Grating
                | SurfType::EvenAsph
                | SurfType::Jones
                | SurfType::Toroidal
                | SurfType::ZernikeStd
                | SurfType::ZernikeFringe
                | SurfType::GridSag
                | SurfType::Gradium
                | SurfType::Gradient9
                | SurfType::Gradient5
                | SurfType::OddAsph
                | SurfType::TiltSurf
                | SurfType::Irregular
                | SurfType::BiconicXy
        ) {
            return Ok(());
        }
        let ki = k as i64;
        d.c = fop(self.ops, "CRVT", ki, s.curv.unwrap_or(0.0));
        d.k = fop(self.ops, "CONN", ki, s.coni.unwrap_or(0.0));
        if typ == SurfType::Toroidal {
            let nz = s.xdat.get(&1).copied().unwrap_or(0.0);
            if nz != 0.0 {
                notimpl!("surface {k}: Zernike terms on a toroidal surface ({nz} terms)");
            }
        } else if typ == SurfType::Standard
            && d.bire.is_none()
            && self.parm[k].values().any(|&v| v != 0.0)
        {
            notimpl!("surface {k}: parameters on a standard surface");
        }
        if typ == SurfType::Jones && d.c != 0.0 {
            notimpl!("Jones matrix surface {k} on a curved surface");
        }
        Ok(())
    }

    /// 面の後の媒質の屈折率（波長ごと）。鏡と座標ブレークは前の媒質のまま、GRIN は頂点の屈折率
    fn index(
        &self,
        d: &Surface,
        typ: SurfType,
        mat: &str,
        model: Option<(f64, f64, f64)>,
        nprev: &[f64],
        k: usize,
    ) -> Result<Vec<f64>> {
        let wl = self.wl;
        Ok(if d.is_mirror() || typ == SurfType::CoordBrk {
            nprev.to_vec()
        } else if let Some(g) = &d.grin() {
            // GRIN: 頂点の屈折率
            wl.iter()
                .map(|&l| {
                    g.vertex_index(l).ok_or_else(|| {
                        Error::Invalid(format!("surface {k}: the GRIN vertex is out of range"))
                    })
                })
                .collect::<Result<Vec<f64>>>()?
        } else if mat.is_empty() || mat == "AIR" {
            vec![1.0; wl.len()]
        } else if let Some((nd, vd, dp)) = model {
            if vd == 0.0 {
                vec![nd; wl.len()]
            } else {
                wl.iter()
                    .map(|&l| glass::model_index(nd, vd, dp, l))
                    .collect()
            }
        } else {
            let Some(g) = self.glasses.map.get(mat) else {
                let why = &self.glasses.why;
                invalid!(code = lensbench_core::error::code::GLASS_NOT_FOUND; "glass {mat} (surface {k}) is not in the catalogs{why}");
            };
            let (temp, pres, adjust) = self.env;
            wl.iter().map(|&l| g.index(l, temp, pres, adjust)).collect()
        })
    }
}

/// 拡張の非球面（Extended Asphere・Extended Odd Asphere）の面タイプの名前か。PARM は使わない
pub(super) fn is_extended(typ: &str) -> bool {
    matches!(typ, "XASPHERE" | "XOSPHERE")
}

/// 拡張の非球面の係数を r^{2i}（偶数次）・r^i（奇数次）の係数に直す。XDAT 1 は項の数、2 は正規化半径 R、
/// i+2 は ρ^{2i}・ρ^i（ρ = r / R）の係数 [長さ]
fn extended_terms(s: &RawSurf, typ: SurfType, k: usize) -> Result<Vec<f64>> {
    let x = |i: i64, default: f64| s.xdat.get(&i).copied().unwrap_or(default);
    let nt = x(1, 0.0);
    let max = lensbench_core::form::asph_parm_last(typ);
    if !(0.0..=max as f64).contains(&nt) || nt.fract() != 0.0 {
        invalid!("surface {k}: the number of extended asphere terms is {nt} (0 to {max})");
    }
    let norm = x(2, 1.0);
    if nt > 0.0 && !(norm > 0.0 && norm.is_finite()) {
        invalid!("surface {k}: the normalization radius of the extended asphere is {norm}");
    }
    let step = if typ == SurfType::EvenAsph { 2 } else { 1 };
    (1..=nt as i32)
        .map(|i| {
            let v = x(i as i64 + 2, 0.0);
            let a = if v == 0.0 {
                0.0
            } else {
                v / lensbench_core::jet::powi(norm, step * i)
            };
            if !a.is_finite() || (a == 0.0 && v != 0.0) {
                invalid!("surface {k}: extended asphere term {i} is out of range with the normalization radius {norm}");
            }
            Ok(a)
        })
        .collect()
}

/// Biconic・Extended Polynomial の面の読込（OpticStudio 26.1 の書き方）: y の向きは CURV・CONI。Biconic は PARM 1 が x の
/// 向きの半径（0 は平ら）、2 が円錐係数。Extended Polynomial は XDAT 1 が項の数、2 が正規化半径、k+2 が項 k の係数
/// （並びは [`lensbench_core::biconic::term_index`]）
fn biconic_surface(s: &RawSurf, d: &mut Surface, p: &dyn Fn(i64) -> f64, k: usize) -> Result<()> {
    use lensbench_core::biconic::{XSection, XyPoly, MAX_TERMS};
    d.form = if s.typ.as_deref() == Some("BICONICX") {
        let r = p(1);
        let c = if r == 0.0 { 0.0 } else { 1.0 / r };
        Form::BiconicXy {
            x: Some(XSection { c, k: p(2) }),
            xy: None,
        }
    } else {
        let x = |i: i64, default: f64| s.xdat.get(&i).copied().unwrap_or(default);
        let nt = x(1, 0.0);
        if !(0.0..=MAX_TERMS as f64).contains(&nt) || nt.fract() != 0.0 {
            invalid!(
                "surface {k}: the number of extended polynomial terms is {nt} (0 to {MAX_TERMS})"
            );
        }
        // 項が無くても正規化半径は残す
        let xy = match nt as i64 {
            0 if x(2, 0.0) <= 0.0 => None,
            nt => {
                let coef = (0..nt).map(|i| x(i + 3, 0.0)).collect();
                match XyPoly::new(x(2, 100.0), coef) {
                    Ok(p) => Some(Arc::new(p)),
                    Err(e) => invalid!("surface {k}: {e}"),
                }
            }
        };
        Form::BiconicXy { x: None, xy }
    };
    Ok(())
}

/// Binary 1（BINARY_1）: PARM 0 は回折次数、1〜8 は r²〜r¹⁶ の係数（ほかの係数と同じ所で読む）。XDAT 1 は項の数、2 は正規化半径、
/// 2 + i は位相の項 i の係数 [rad]（並びは Extended Polynomial と同じ）
fn binary1_surface(s: &RawSurf, d: &mut Surface, p: &dyn Fn(i64) -> f64, k: usize) -> Result<()> {
    use lensbench_core::biconic::{XyPoly, MAX_TERMS};
    if p(9) != 0.0 {
        notimpl!("surface {k}: the Absolute setting of a Binary 1 surface");
    }
    let x = |i: i64, v: f64| s.xdat.get(&i).copied().unwrap_or(v);
    let nt = x(1, 0.0);
    if !(0.0..=MAX_TERMS as f64).contains(&nt) || nt.fract() != 0.0 {
        invalid!("surface {k}: {nt} Binary 1 terms");
    }
    let coef = (0..nt as i64).map(|i| x(i + 3, 0.0)).collect();
    let bin1 = match XyPoly::new(x(2, 1.0), coef) {
        Ok(poly) => Some(Arc::new(lensbench_core::diffract::Binary1 {
            order: p(0),
            poly,
        })),
        Err(e) => invalid!("surface {k}: {e}"),
    };
    d.form = Form::Binary1 {
        asph: Vec::new(),
        bin1,
    };
    Ok(())
}

/// .zmx の面タイプの名前から面タイプ
fn surf_type(name: &str, k: usize) -> Result<SurfType> {
    Ok(match name {
        "STANDARD" => SurfType::Standard,
        // 拡張の非球面は項の多い偶数次・奇数次非球面（係数は拡張データ）
        "EVENASPH" | "XASPHERE" => SurfType::EvenAsph,
        "COORDBRK" => SurfType::CoordBrk,
        "JONESMAT" => SurfType::Jones,
        "PARAXIAL" => SurfType::Paraxial,
        "TOROIDAL" => SurfType::Toroidal,
        "SZERNSAG" => SurfType::ZernikeStd,
        "FZERNSAG" => SurfType::ZernikeFringe,
        "GRID_SAG" => SurfType::GridSag,
        "FRESNELS" => SurfType::Fresnel,
        "CFRESNEL" => SurfType::CylFresnel,
        "BINARY_1" => SurfType::Binary1,
        "BINARY_2" => SurfType::Binary2,
        "DGRATING" => SurfType::Grating,
        "GRINSUR8" => SurfType::Gradium,
        "GRINSUR9" => SurfType::Gradient9,
        "GRINSUR5" => SurfType::Gradient5,
        "ODDASPHE" | "XOSPHERE" => SurfType::OddAsph,
        "TILTSURF" => SurfType::TiltSurf,
        "IRREGULA" => SurfType::Irregular,
        "BICONICX" | "XPOLYNOM" => SurfType::BiconicXy,
        // 複屈折材の板の入口・出口は形は標準面（偏光の位相は Surface::bire）
        "BIRE__IN" | "BIRE_OUT" => SurfType::Standard,
        _ => notimpl!("surface {k}: surface type {name}"),
    })
}

/// 複屈折材の板の入口・出口（BIRE__IN・BIRE_OUT）の偏光の設定
fn birefringent(
    name: &str,
    s: &RawSurf,
    p: &dyn Fn(i64) -> f64,
    k: usize,
    d: &mut Surface,
) -> Result<()> {
    if name == "BIRE__IN" {
        let mode = p(1);
        if !matches!(mode, 0.0 | 1.0 | 2.0 | 3.0) {
            invalid!("surface {k}: Birefringent In Mode {mode} (0 to 3)");
        }
        if s.xdat.get(&1).copied().unwrap_or(0.0) != 0.0 {
            notimpl!("surface {k}: Birefringent In Gradient Mode");
        }
        let axis = [p(2), p(3), p(4)];
        if !(axis.iter().map(|v| v * v).sum::<f64>() > 0.0) {
            invalid!("surface {k}: Birefringent In crystal axis is 0");
        }
        d.bire = Some(lensbench_core::surface::Bire::In {
            mode: mode as u8,
            axis,
            ne: Vec::new(),
        });
    } else if name == "BIRE_OUT" {
        d.bire = Some(lensbench_core::surface::Bire::Out);
    }
    Ok(())
}

/// 面ごとの材料（名前, モデルガラス）。マルチコンフィグの GLSS を当て、材料のピックアップ（GLAS … 2 元の面）は元の面の
/// 材料にする（連なっていても、元の面が後ろにあってもよい）
pub(super) type Material = (String, Option<(f64, f64, f64)>);

pub(super) fn materials(raw: &Raw, ops: &Ops) -> Result<Vec<Material>> {
    let ns = raw.surfs.len();
    let own = |k: usize| -> Material {
        let s = &raw.surfs[k];
        match ops.get(&("GLSS".to_string(), k as i64)) {
            Some(v) => (v.trim_matches('"').to_string(), None),
            None => (s.glas.clone().unwrap_or_default(), s.model_glass),
        }
    };
    (0..ns)
        .map(|k| {
            let mut j = k;
            for _ in 0..=ns {
                // マルチコンフィグで材料を与えた面はピックアップよりマルチコンフィグが勝つ
                let picked = raw.surfs[j]
                    .glas_pickup
                    .filter(|_| !ops.contains_key(&("GLSS".to_string(), j as i64)));
                match picked {
                    None => return Ok(own(j)),
                    Some(src) if src >= ns => {
                        invalid!("surface {j}: no material pickup source surface {src}")
                    }
                    Some(src) => j = src,
                }
            }
            invalid!("surface {k}: material pickups go round in a loop")
        })
        .collect()
}

/// SCBD 3 の行の戻り先の面
fn mode_surf(v: &[String]) -> i64 {
    v.get(2).and_then(|x| fv(x).ok()).unwrap_or(-1.0) as i64
}

fn tilts(s: &RawSurf, d: &mut Surface, k: usize) -> Result<AfterPick> {
    let mut pick = None;
    for v in &s.scbd {
        let g = |i: usize| -> f64 { v.get(i).and_then(|x| fv(x).ok()).unwrap_or(0.0) };
        let (which, order, mode) = (g(0) as i64, g(1) as i64, g(2) as i64);
        // 座標の戻り（SCBD 3 戻し方 戻り先の面）: 座標ブレークだけ（標準面の行は OpticStudio 2026 R1.01 でも使わない）
        if which == 3 {
            if d.typ() == SurfType::CoordBrk {
                let Some(mode) = ReturnMode::from_os_code(order) else {
                    notimpl!("surface {k}: coordinate return {order}");
                };
                if mode != ReturnMode::Off {
                    if !(0..k as i64).contains(&mode_surf(v)) {
                        invalid!(
                            "surface {k}: coordinate return to surface {} (an earlier surface)",
                            mode_surf(v)
                        );
                    }
                    d.coord_return = Some(CoordReturn {
                        mode,
                        surf: mode_surf(v) as usize,
                    });
                }
            }
            continue;
        }
        let vals = [g(3), g(4), g(5), g(6), g(7)];
        let any = vals.iter().any(|&x| x != 0.0);
        if d.typ() == SurfType::CoordBrk && any {
            notimpl!("surface {k}: surface tilt or decenter on a coordinate break");
        }
        if order != 0 && order != 1 {
            notimpl!("surface {k}: tilt and decenter order {order}");
        }
        let t = Tilt {
            d: vals,
            order: order as u8,
        };
        match which {
            1 => {
                if any {
                    d.before = Some(t);
                }
            }
            2 => match mode {
                2 => {
                    if d.before.is_some() {
                        d.after = After::Reverse;
                    }
                }
                0 => {
                    if any {
                        d.after = After::Tilt(t);
                    }
                }
                // 1 = この面の前と同じ、2·(この面 − 元の面) + 1 は元の面の前の値、+2 は反転（OpticStudio 2026 R1.01
                // で実測。元の面の後の値は使わない。後ろの面からは取れない）
                m if m >= 1 => {
                    let off = ((m - 1) / 2) as usize;
                    if off > k {
                        invalid!("surface {k}: pickup source surface of the tilt and decenter after the surface (mode {m})");
                    }
                    pick = Some((k - off, m % 2 == 0));
                }
                _ => notimpl!("surface {k}: tilt and decenter after the surface, mode {mode}"),
            },
            _ => notimpl!("surface {k}: SCBD {which}"),
        }
    }
    Ok(pick)
}

/// k は面の並びの添字（マルチコンフィグの行の面の番号。SURF の行の番号 s.n ではない）
fn aperture(s: &RawSurf, k: usize, d: &mut Surface, ops: &Ops) {
    let dec = s.obdc.clone().unwrap_or_default();
    let (dx, dy) = (
        dec.first().copied().unwrap_or(0.0),
        dec.get(1).copied().unwrap_or(0.0),
    );
    let k = k as i64;
    let g = |v: &Vec<f64>, i: usize| v.get(i).copied().unwrap_or(0.0);
    d.ap = if let Some(c) = &s.clap {
        let max = ops
            .get(&("APMX".to_string(), k))
            .and_then(|v| fv(v).ok())
            .unwrap_or(g(c, 1));
        Aperture::Circular {
            min: g(c, 0),
            max,
            dx,
            dy,
            hdx: 0.0,
            hdy: 0.0,
        }
    } else if let Some(c) = &s.sqap {
        Aperture::Rect {
            hx: g(c, 0),
            hy: g(c, 1),
            dx,
            dy,
        }
    } else if let Some(c) = &s.elap {
        Aperture::Ellipse {
            hx: g(c, 0),
            hy: g(c, 1),
            dx,
            dy,
        }
    } else if s.flap.is_some() {
        Aperture::Floating { semi: d.semi }
    } else if let Some(c) = &s.obsc {
        Aperture::Obsc {
            min: g(c, 0),
            max: g(c, 1),
            dx,
            dy,
        }
    } else if let Some(c) = &s.spid {
        Aperture::Spider {
            width: g(c, 0),
            arms: g(c, 1) as u32,
            dx,
            dy,
        }
    } else if let (Some(1.0 | 2.0), Some(max)) = (op(ops, "APTP", k), op(ops, "APMX", k)) {
        // 今の構成で開口の無い面（CLAP の行が無い）でも、マルチコンフィグで円形の開口・遮蔽にする構成は APMN・APMX の値
        // （OpticStudio 26.1 で確認）。種類・最小の半径・偏心は後で表の値を入れる（configs::apply_config_values）
        Aperture::Circular {
            min: 0.0,
            max,
            dx,
            dy,
            hdx: 0.0,
            hdy: 0.0,
        }
    } else {
        Aperture::None
    };
}

/// マルチコンフィグの演算子 name・番号 k の今の構成の値
fn op(ops: &Ops, name: &str, k: i64) -> Option<f64> {
    ops.get(&(name.to_string(), k)).and_then(|v| fv(v).ok())
}

/// Zernike Sag・Grid Sag の面の読込（OpticStudio 26.1 の書き方、OpticStudio で書き出した .zmx で確認）:
/// PARM 0 は外挿（Zernike、1 = する）か補間（Grid、0 = 双三次・1 = 双一次）、PARM 1〜8 は r^2〜r^16、
/// PARM 9・10 は Zernike の項の偏心、XDAT 1 は項の数、XDAT 2 は正規化半径、XDAT k+2 は項 k の係数。
/// Grid Sag は GDAT（nx ny dx dy xdec ydec unit …）と GARR（.DAT の行の順: +y の行から、行の中は −x から）
fn freeform_surface(
    s: &RawSurf,
    d: &mut Surface,
    typ: SurfType,
    p: &dyn Fn(i64) -> f64,
    k: usize,
) -> Result<()> {
    use lensbench_core::freeform::{GridSag, ZernSag};
    use std::sync::Arc;
    let fringe = typ == SurfType::ZernikeFringe;
    let nterm = s.xdat.get(&1).copied().unwrap_or(0.0);
    if nterm < 0.0 || nterm.fract() != 0.0 || nterm as usize > ZernSag::max_terms(fringe) {
        invalid!("surface {k}: {nterm} Zernike terms");
    }
    let nterm = nterm as usize;
    if nterm > 0 {
        let norm = s.xdat.get(&2).copied().unwrap_or(100.0);
        if !(norm > 0.0) {
            invalid!("surface {k}: Zernike normalization radius {norm}");
        }
        let coef = (1..=nterm)
            .map(|j| s.xdat.get(&(j as i64 + 2)).copied().unwrap_or(0.0))
            .collect();
        // Grid Sag には外挿の列がない（常に外挿する）
        let extrapolate = typ == SurfType::GridSag || s.parm.get(&0).copied().unwrap_or(1.0) != 0.0;
        let mut z = ZernSag::new(fringe, norm, coef, extrapolate);
        z.dx = p(9);
        z.dy = p(10);
        d.set_type(typ);
        *d.zern_mut().expect("Zernike・Grid Sag の面") = Some(Arc::new(z));
    } else if typ != SurfType::GridSag {
        d.set_type(typ);
        *d.zern_mut().expect("Zernike の面") =
            Some(Arc::new(ZernSag::new(fringe, 100.0, Vec::new(), true)));
    }
    if typ == SurfType::GridSag {
        let Some(h) = &s.gdat else {
            invalid!("surface {k}: no Grid Sag grid (GDAT)");
        };
        let g = |i: usize| h.get(i).copied().unwrap_or(0.0);
        let (nx, ny) = (
            count_in(
                g(0),
                &format!("surface {k}: Grid Sag grid columns"),
                2,
                MAX_GRID,
            )?,
            count_in(
                g(1),
                &format!("surface {k}: Grid Sag grid rows"),
                2,
                MAX_GRID,
            )?,
        );
        if nx.saturating_mul(ny) > MAX_GRID {
            invalid!("surface {k}: Grid Sag grid {nx}×{ny} (up to {MAX_GRID} points)");
        }
        if !(g(2) > 0.0 && g(3) > 0.0) {
            let (dx, dy) = (g(2), g(3));
            invalid!("surface {k}: Grid Sag grid {nx}×{ny}, spacing {dx} {dy}");
        }
        if g(6) != 0.0 {
            notimpl!("surface {k}: Grid Sag grid unit {} (not mm)", g(6));
        }
        // 点の足りない格子は配列を取る前に断る
        let few = || -> Result<()> {
            invalid!(
                "surface {k}: too few GARR points ({} / {})",
                s.garr.len(),
                nx * ny
            )
        };
        if s.garr.len() < nx * ny {
            few()?;
        }
        let mut z = vec![[0.0; 4]; nx * ny];
        let mut nodata = vec![false; nx * ny];
        let mut seen = vec![false; nx * ny];
        for &(i, v) in &s.garr {
            if i >= nx * ny {
                invalid!("surface {k}: GARR number {i} (the grid is {nx}×{ny})");
            }
            let kk = (ny - 1 - i / nx) * nx + i % nx;
            z[kk] = [v[0], v[1], v[2], v[3]];
            nodata[kk] = v[4] != 0.0;
            seen[kk] = true;
        }
        if seen.iter().any(|&b| !b) {
            few()?;
        }
        let interp = p(0);
        if interp != 0.0 && interp != 1.0 {
            notimpl!("surface {k}: Grid Sag interpolation {interp}");
        }
        let grid = Some(Arc::new(GridSag {
            nx,
            ny,
            dx: g(2),
            dy: g(3),
            xdec: g(4),
            ydec: g(5),
            z,
            nodata,
            linear: interp == 1.0,
            cells: Default::default(),
        }));
        let zern = d.zern_mut().and_then(|z| z.take());
        d.form = Form::GridSag {
            asph: d.asph().to_vec(),
            grid,
            grid_file: s.fimp.clone().unwrap_or_default(),
            zern,
        };
    } else {
        let z = d
            .zern_mut()
            .and_then(|z| z.as_mut())
            .map(Arc::make_mut)
            .expect("Zernike data");
        z.dx = p(9);
        z.dy = p(10);
    }
    Ok(())
}
