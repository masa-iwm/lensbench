//! 媒質の屈折率を材料から作る（dn・disp をかける前の値）。
//!
//! 媒質（[`Material`]）の屈折率は 1 か所（[`Prescription::material_index_at`]）: 空気は 1、系のガラス（温度・気圧・
//! Adjust Index は系の設定）、モデルガラス、屈折率だけの媒質。GRIN の面は頂点の屈折率、
//! 鏡・座標ブレークは前の媒質を引き継ぐ。屈折率は文書から [`resolve`] で作り、[`crate::System`] が
//! 持つ（文書には屈折率を置かない）。

use crate::error::{Error, Result};
use crate::glass;
use crate::invalid;
use crate::jet::Re;
use crate::surface::{Bire, Material};
use crate::system::{Prescription, System};

/// 文書から求めた媒質の屈折率（面ごと・波長ごと）。[`crate::System`] が持ち、文書を直すたびに作り直す
#[derive(Debug, Clone, Default)]
pub(crate) struct Media {
    /// 面の後の媒質の屈折率（dn・disp 込み。鏡・座標ブレーク・像面は前の媒質）
    pub n: Vec<Vec<f64>>,
    /// dn・disp をかける前の屈折率
    pub base: Vec<Vec<f64>>,
}

/// 面 j の後の媒質の、波長 lams [µm] での屈折率（dn・disp をかける前）。鏡・座標ブレーク・次の面に矢高を足すだけの面は None（前の媒質）
fn medium_index_at(p: &Prescription, j: usize, lams: &[f64]) -> Result<Option<Vec<f64>>> {
    let d = &p.surfaces[j];
    if j > 0 && (d.is_mirror() || d.is_coord_break() || d.is_sag_only()) {
        return Ok(None);
    }
    lams.iter()
        .map(|&l| medium_index_g(p, j, l))
        .collect::<Result<Option<Vec<f64>>>>()
}

/// [`medium_index_at`] を 1 つの波長 l で、数の型 T で（[`crate::jet::Jet3`] なら波長の微分も）
pub(crate) fn medium_index_g<T: Re>(p: &Prescription, j: usize, l: T) -> Result<Option<T>> {
    let d = &p.surfaces[j];
    if j > 0 && (d.is_mirror() || d.is_coord_break() || d.is_sag_only()) {
        return Ok(None);
    }
    if let Some(g) = d.grin() {
        if d.dnd != 0.0 || d.dvd != 0.0 {
            invalid!(
                "surface {j}: nd and vd offsets need a glass or a model glass, not a GRIN surface"
            );
        }
        if g.vertex_index(l.v()).is_none() {
            invalid!("surface {j}: the GRIN vertex is outside the profile range");
        }
        return Ok(Some(l.map_num(&|x| g.vertex_index(x).unwrap_or(f64::NAN))));
    }
    let mut n = p
        .material_index_g(&d.mat, l)
        .map_err(|e| Error::Invalid(format!("surface {j}: {e}")))?;
    if d.dnd != 0.0 || d.dvd != 0.0 {
        let (nd, vd, dpgf) = p
            .glass_nd_vd(&d.mat)
            .map_err(|e| Error::Invalid(format!("surface {j}: {e}")))?;
        n = n
            + (glass::model_index_g(nd + d.dnd, vd + d.dvd, dpgf, l)
                - glass::model_index_g(nd, vd, dpgf, l));
    }
    Ok(Some(n))
}

/// 文書の全面の媒質の屈折率を作る（屈折率を求めるのはここだけ）。無視した面は次の面の「前の媒質」にならない。
///
/// 像面の後ろの媒質は、像面の材料によらず前の媒質（像空間の媒質）にする。像は像面の前の媒質の中にできるので、
/// 光線を像面で屈折させると、方向と [`System::image_index`]（前の媒質の屈折率）が別の媒質の量になり、OPD・作動 F 値・
/// 回折の目盛りが屈折率の分だけずれる
pub(crate) fn resolve(p: &Prescription) -> Result<Media> {
    let ns = p.surfaces.len();
    let wp = p.primary;
    let mut m = Media {
        n: Vec::with_capacity(ns),
        base: Vec::with_capacity(ns),
    };
    let mut prev = vec![1.0; p.wavelengths.len()];
    let mut prev_base = prev.clone();
    for j in 0..ns {
        let d = &p.surfaces[j];
        let (n, base) = match medium_index_at(p, j, &p.wavelengths)? {
            // 鏡・座標ブレーク: 前の媒質（ずれをかける前の値も前の媒質の値）
            None => (prev.clone(), prev_base.clone()),
            Some(b) => {
                let n = if (d.dn != 0.0 || d.disp != 0.0) && wp < b.len() {
                    let bp = b[wp];
                    b.iter().map(|&x| x + d.dn + d.disp * (x - bp)).collect()
                } else {
                    b.clone()
                };
                (n, b)
            }
        };
        let (n, base) = if p.image_keeps_medium(j) {
            (prev.clone(), prev_base.clone())
        } else {
            (n, base)
        };
        if !d.ignore || j == 0 {
            prev = n.clone();
            prev_base = base.clone();
        }
        m.n.push(n);
        m.base.push(base);
    }
    Ok(m)
}

impl Prescription {
    /// 面 j が、後ろの媒質を持たずに前の媒質を引き継ぐ像面か（鏡の像面は鏡の決まりのまま）
    pub(crate) fn image_keeps_medium(&self, j: usize) -> bool {
        j > 0 && j + 1 == self.surfaces.len() && !self.surfaces[j].is_mirror()
    }

    /// 媒質の屈折率（系の波長ごと、dn・disp をかける前）。ガラスは系のガラス（[`System::add_glasses`] で足せる）
    pub fn material_index(&self, mat: &Material) -> Result<Vec<f64>> {
        self.material_index_at(mat, &self.wavelengths)
    }

    /// ガラス（系の温度・気圧・Adjust Index での値）かモデルガラスの d 線の屈折率・アッベ数・ΔPgF。
    /// 面の nd・vd のずれ（[`crate::surface::Surface::dnd`]・`dvd`、OpticStudio の TIND・TABB）の元の値
    pub fn glass_nd_vd(&self, mat: &Material) -> Result<(f64, f64, f64)> {
        let (nd, vd, dpgf) = match mat {
            Material::Model { nd, vd, dpgf } => (*nd, *vd, *dpgf),
            Material::Glass(m) => {
                let n = self.material_index_at(mat, &[glass::WL_D, glass::WL_F, glass::WL_C])?;
                let dpgf = self
                    .glasses
                    .get(m)
                    .and_then(|g| g.props.map(|x| x.dpgf))
                    .unwrap_or(0.0);
                (n[0], (n[0] - 1.0) / (n[1] - n[2]), dpgf)
            }
            _ => invalid!(
                "nd and vd offsets need a glass or a model glass (nd, vd), not {}",
                mat.name()
            ),
        };
        if !(vd.is_finite() && vd > 0.0) {
            invalid!("nd and vd offsets need a glass with dispersion (vd {vd})");
        }
        Ok((nd, vd, dpgf))
    }

    /// 面 j の後の媒質の、波長 lams [µm] での屈折率（ガラスの nd・vd のずれ dnd・dvd 込み、dn・disp をかける前）。
    /// 鏡・座標ブレークは None（前の媒質）
    pub fn surface_medium_index_at(&self, j: usize, lams: &[f64]) -> Result<Option<Vec<f64>>> {
        medium_index_at(self, j, lams)
    }

    /// [`Prescription::material_index`] を波長 lams [µm] で
    pub fn material_index_at(&self, mat: &Material, lams: &[f64]) -> Result<Vec<f64>> {
        lams.iter()
            .map(|&l| self.material_index_g(mat, l))
            .collect()
    }

    /// [`Prescription::material_index`] を 1 つの波長 l で、数の型 T で（[`crate::jet::Jet3`] なら波長の微分も）
    pub fn material_index_g<T: Re>(&self, mat: &Material, l: T) -> Result<T> {
        match mat {
            Material::Air => Ok(T::k(1.0)),
            Material::Index(n) => Ok(T::k(*n)),
            Material::Model { nd, vd, dpgf } => Ok(glass::model_index_g(*nd, *vd, *dpgf, l)),
            Material::Glass(m) => {
                let Some(g) = self.glasses.get(m) else {
                    invalid!("no glass {m} (add catalogs: add_glasses, add_glass_catalogs)");
                };
                if let Some(e) = crate::usermaterial::missing(g) {
                    invalid!("{e}");
                }
                let (t, p, a) = (self.temperature, self.pressure, self.adjust_index);
                Ok(g.index_g(l, t, p, a))
            }
            Material::Mirror | Material::Inherit => invalid!("{} is not a medium", mat.name()),
        }
    }
}

impl System {
    /// 複屈折材の異常光の屈折率（材料の名前-E）を、数が波長の数と違えば材料から作り直す
    pub(crate) fn refresh_media(&mut self) -> Result<()> {
        let nw = self.wavelengths.len();
        for j in 0..self.surfaces.len() {
            let d = &self.surfaces[j];
            let Some(Bire::In { ne, .. }) = &d.bire else {
                continue;
            };
            if ne.len() == nw {
                continue;
            }
            let en = Bire::e_name(&d.mat.name());
            let v = self
                .material_index(&Material::Glass(en.clone()))
                .map_err(|e| {
                    Error::Invalid(format!(
                    "surface {j}: extraordinary material {en} of the birefringent material: {e}"
                ))
                })?;
            if let Some(Bire::In { ne, .. }) = &mut self.rx_mut().surfaces[j].bire {
                *ne = v;
            }
        }
        Ok(())
    }

    /// 複屈折材の異常光の屈折率を材料から作り直す（波長を変えた・足したとき）
    fn rebuild_extraordinary(&mut self) -> Result<()> {
        if !self
            .surfaces
            .iter()
            .any(|d| matches!(d.bire, Some(Bire::In { .. })))
        {
            return Ok(());
        }
        for d in self.rx_mut().surfaces.iter_mut() {
            if let Some(Bire::In { ne, .. }) = &mut d.bire {
                ne.clear();
            }
        }
        self.refresh_media()
    }

    /// 波長 i を lam [µm] に変える（(i, lam) の並び）。複屈折材の異常光も作り直す。媒質の屈折率と
    /// キャッシュの扱いは呼ぶ側（[`System::set_params`]）で
    pub(crate) fn set_wavelengths(&mut self, waves: &[(usize, f64)]) -> Result<()> {
        for &(i, lam) in waves {
            if i >= self.wavelengths.len() || !(lam > 0.0) {
                invalid!(
                    "wavelength {} = {lam} µm (there are {} wavelengths)",
                    i + 1,
                    self.wavelengths.len()
                );
            }
        }
        for &(i, lam) in waves {
            self.rx_mut().wavelengths[i] = lam;
        }
        self.rebuild_extraordinary()
    }

    /// 波長 lam [µm] を末尾に重み 0 で足した系と、その波長の番号（0 始まり）。主波長・視野・エイミングは変えない。
    /// 媒質の屈折率は材料から作る（[`System::set_wavelengths`] と同じ）
    pub fn with_wavelength(&self, lam: f64) -> Result<(System, usize)> {
        if !(lam > 0.0) {
            invalid!("wavelength {lam} µm");
        }
        let mut d = self.clone();
        d.rx_mut().wavelengths.push(lam);
        d.rx_mut().weights.push(0.0);
        d.rebuild_extraordinary()?;
        d.changed()?;
        Ok((d, self.wavelengths.len()))
    }
}
