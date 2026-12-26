//! 光源（プロジェクトの `sources`）と光束の光源（`beams` の `source`）の欄の決まり: 選び・初めの値・カタログの品の参照。
//! 変更は系の値の操作（`set_project` の `sources`・`beams`）で当て、当てる前に光源の検査（`check_sources`）を通す

use lensbench_core::text::fmt_num;
use lensbench_docedit::beam_doc;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::doc_ops::DocOp;
use lensbench_project::light::{
    BeamProfile, Collimated, Emission, Fiber, FromBeam, LightSource, PointLaw, Spectrum,
};
use lensbench_project::{Beam, PartRef, Project};
use serde_json::{Map, Value};

use crate::catalog::{unknown_text, Device};

/// 光源と光束の欄にかかわる所だけ（`sources`・`beams`）の写し
#[derive(Debug, Clone, PartialEq)]
pub struct Lights {
    pub sources: Vec<LightSource>,
    pub beams: Vec<Beam>,
}

impl Lights {
    pub fn of(p: &Project) -> Lights {
        Lights {
            sources: p.sources.clone(),
            beams: p.beams.clone(),
        }
    }

    /// p に入れて光源の検査を通したもの（誤りは文）
    pub fn checked(&self, p: &Project) -> Result<Lights, String> {
        let mut q = p.clone();
        q.sources = self.sources.clone();
        q.beams = self.beams.clone();
        q.check_sources().map_err(|e| e.to_string())?;
        Ok(self.clone())
    }

    /// 系の値にする操作（空の並びは項目を消す）
    pub fn ops(&self) -> Vec<DocOp> {
        let val = |v: Value| match &v {
            Value::Array(a) if a.is_empty() => Value::Null,
            _ => v,
        };
        let mut fields = Map::new();
        fields.insert(
            "sources".into(),
            val(serde_json::to_value(&self.sources).unwrap_or(Value::Null)),
        );
        fields.insert(
            "beams".into(),
            val(serde_json::to_value(&self.beams).unwrap_or(Value::Null)),
        );
        vec![DocOp::SetProject { fields, rows: None }]
    }

    /// 光源を 1 つ足す（[`beam_doc::new_source`]）
    pub fn add(&mut self) {
        let s = beam_doc::new_source(&self.sources);
        self.sources.push(s);
    }

    /// i 番目の光源の id を替える（それを指す光束も付け替える）
    pub fn rename(&mut self, i: usize, to: &str) {
        let from = std::mem::replace(&mut self.sources[i].id, to.to_string());
        for b in &mut self.beams {
            if b.source.as_deref() == Some(from.as_str()) {
                b.source = Some(to.to_string());
            }
        }
    }

    /// i 番目の光源のパワーの決め方を替える（光束をつなぐなら最初の光束から、出方はファイバー、スペクトルは元の光束）
    pub fn set_from_beam(&mut self, i: usize, on: bool) {
        let first = self.beams.first().map(|b| b.name.clone());
        let s = &mut self.sources[i];
        match (on, first) {
            (true, Some(beam)) => {
                s.power_w = None;
                s.from_beam = Some(FromBeam {
                    beam,
                    loss_db: 0.0,
                    field: 1,
                });
                s.spectrum = None;
                if !matches!(s.emission, Some(Emission::Fiber(_))) {
                    s.emission = Some(Emission::Fiber(Fiber {
                        na: Some(0.1),
                        mfd_um: None,
                    }));
                }
            }
            (false, _) => {
                s.from_beam = None;
                s.power_w = Some(1e-3);
            }
            (true, None) => {}
        }
    }

    /// i 番目の光源のスペクトルと出方を、カタログの光源 d の参照に（パワーは品の最大まで。決まっていなければ 1 mW まで）
    pub fn refer(&mut self, i: usize, d: &Device) {
        let max = d.light.as_ref().and_then(|x| x.power_max_w);
        let s = &mut self.sources[i];
        s.catalog = Some(PartRef {
            vendor: d.vendor.clone(),
            part: d.part.clone(),
        });
        s.spectrum = None;
        s.emission = None;
        s.power_w = Some(match (s.power_w, max) {
            (Some(p), Some(m)) => p.min(m),
            (Some(p), None) => p,
            (None, m) => m.map_or(1e-3, |m| m.min(1e-3)),
        });
    }

    /// i 番目の光源の参照を外す: 品 found のスペクトル・出方を写す。品の値が分からなければ、参照のまま誤りにする
    /// （黙って系の波長・開口に替えない。reading: 一覧を読んでいる間）
    pub fn unrefer(
        &mut self,
        i: usize,
        found: Option<&Device>,
        reading: bool,
    ) -> Result<(), String> {
        let s = &mut self.sources[i];
        let Some(r) = &s.catalog else { return Ok(()) };
        let x = found
            .and_then(|d| d.light.as_ref())
            .ok_or_else(|| unknown_text(r, reading))?;
        s.catalog = None;
        s.spectrum = Some(x.spectrum.clone());
        s.emission.clone_from(&x.emission);
        Ok(())
    }

    /// i 番目の光源のパワーの決め方の選び（光束をつなぐか）。カタログの品の光源は光束から取れない（スペクトル・出方が品のもの）
    pub fn powers(&self, i: usize) -> Vec<(bool, String)> {
        let mut v = vec![(false, tr("Power").to_string())];
        if !self.beams.is_empty() && self.sources[i].catalog.is_none() {
            v.push((true, tr("From a beam").to_string()));
        }
        v
    }

    /// 光束の光源の選び（省くと光源が 1 つならそれ）
    pub fn choices(&self) -> Vec<(Option<String>, String)> {
        let one = |s: &LightSource| (Some(s.id.clone()), s.id.clone());
        std::iter::once((None, tr("Only source").to_string()))
            .chain(self.sources.iter().map(one))
            .collect()
    }

    /// 光束 k の光源を選ばないといけないか（光源が 2 つ以上なら、光束ごとに選ばないと解析が誤りにする）
    pub fn must_choose(&self, k: usize) -> bool {
        self.sources.len() > 1 && self.beams[k].source.is_none()
    }
}

/// スペクトルの種類（欄の選び。表と公称の波長は、持っている光源だけ）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecKind {
    System,
    Gaussian,
    Table,
    Nominal,
}

impl SpecKind {
    /// 光源 s の今の種類と、選べる種類
    pub fn of(s: &LightSource) -> (SpecKind, Vec<(SpecKind, String)>) {
        let mut v = vec![
            (SpecKind::System, tr("System wavelengths").to_string()),
            (SpecKind::Gaussian, tr("Gaussian").to_string()),
        ];
        let now = match &s.spectrum {
            None => SpecKind::System,
            Some(Spectrum::Gaussian { .. }) => SpecKind::Gaussian,
            Some(Spectrum::Table(t)) => {
                v.push((SpecKind::Table, trf("Table ({} points)", &[&t.len()])));
                SpecKind::Table
            }
            Some(Spectrum::Nominal { center_um, .. }) => {
                let t = trf("Nominal {} µm (no width)", &[&fmt_num(*center_um)]);
                v.push((SpecKind::Nominal, t));
                SpecKind::Nominal
            }
        };
        (now, v)
    }

    /// この種類を選び直したときの初めの値
    pub fn spectrum(self) -> Option<Spectrum> {
        (self == SpecKind::Gaussian).then_some(Spectrum::Gaussian {
            center_um: 0.55,
            fwhm_um: 0.01,
        })
    }
}

/// ファイバーの端の NA と MFD はどちらか一方: 片方を入れたら、もう片方は消す
pub fn fiber_na(f: &Fiber, na: Option<f64>) -> Fiber {
    Fiber {
        na,
        mfd_um: f.mfd_um.filter(|_| na.is_none()),
    }
}

/// [`fiber_na`] の、MFD を入れたとき
pub fn fiber_mfd(f: &Fiber, mfd_um: Option<f64>) -> Fiber {
    Fiber {
        na: f.na.filter(|_| mfd_um.is_none()),
        mfd_um,
    }
}

/// 光束の視野の番号（1 から）の読み
pub fn beam_field(v: f64) -> Result<usize, String> {
    if v.fract() != 0.0 || v < 1.0 {
        return Err(trf("Field {} (a number from 1)", &[&fmt_num(v)]));
    }
    Ok(v as usize)
}

/// 出方の種類（欄の選び）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmKind {
    Aperture,
    Fiber,
    Point,
    Collimated,
}

impl EmKind {
    pub const ALL: [EmKind; 4] = [
        EmKind::Aperture,
        EmKind::Fiber,
        EmKind::Point,
        EmKind::Collimated,
    ];
    pub fn of(e: Option<&Emission>) -> EmKind {
        match e {
            None => EmKind::Aperture,
            Some(Emission::Fiber(_)) => EmKind::Fiber,
            Some(Emission::Point(_)) => EmKind::Point,
            Some(Emission::Collimated(_)) => EmKind::Collimated,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            EmKind::Aperture => tr("System aperture"),
            EmKind::Fiber => tr("Fiber end"),
            EmKind::Point => tr("Point source"),
            EmKind::Collimated => tr("Collimated"),
        }
    }
    /// 光源 s で選べる種類（光束をつないだ光源はファイバーだけ）
    pub fn choices(s: &LightSource) -> Vec<(EmKind, String)> {
        EmKind::ALL
            .iter()
            .filter(|k| s.from_beam.is_none() || **k == EmKind::Fiber)
            .map(|k| (*k, k.label().to_string()))
            .collect()
    }

    /// この種類の出方の初めの値
    pub fn emission(self) -> Option<Emission> {
        match self {
            EmKind::Aperture => None,
            EmKind::Fiber => Some(Emission::Fiber(Fiber {
                na: Some(0.1),
                mfd_um: None,
            })),
            EmKind::Point => Some(Emission::Point(PointLaw::Isotropic)),
            EmKind::Collimated => Some(Emission::Collimated(Collimated {
                diameter_mm: 1.0,
                profile: BeamProfile::Gaussian,
            })),
        }
    }
}
