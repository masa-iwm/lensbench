//! 組合せの系の設定のうち、開いたファイル（.zmx・プロジェクト）から来ることが多いもの
//! （視野の正規化・大域座標の基準の面・温度と気圧・像面の形と傾き）。正規化と温度・気圧は設定の欄で変えられ、基準の面は持つだけ。ケラレ係数は視野の点（[`crate::sysset::FieldPt`]）が持つ

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use lensbench_core::pupil::Apodization;
use lensbench_core::system::{AimPupil, GlassTemplate, InputPolarization, VigInterp};
use lensbench_project::sysfile_v2::Row;
use lensbench_project::{Beam, Environment, SurfAt};

/// プロジェクトの型の値（既定と同じ・書いていない値は None）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SysExtra {
    /// 視野の正規化が矩形（プロジェクトの fields.norm = rect）
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub field_rect: bool,
    /// 大域座標の基準の面（プロジェクトの glrs）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glrs: Option<SurfAt>,
    /// 温度・気圧（プロジェクトの environment）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<Environment>,
    /// 像面の形・傾き（プロジェクトの image）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<Box<Row>>,
    /// 物体面の形・開口（プロジェクトの object）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<Box<Row>>,
    /// 瞳の振幅の分布・OPD の基準（プロジェクトの apodization・ropd）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apodization: Option<Apodization>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ropd: Option<i64>,
    /// 光線エイミングの瞳のずれ・圧縮（プロジェクトの aim_pupil）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aim_pupil: Option<AimPupil>,
    /// 系の入射偏光（プロジェクトの input_pol）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_pol: Option<InputPolarization>,
    /// 光束の組（プロジェクトの beams）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub beams: Vec<Beam>,
    /// 面の仕上げの一覧（[`lensbench_project::finish_json`] の形。プロジェクトでは面の行・玉の縁・機構部品などに分けて書く。非順次の追跡の散乱・反射率）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finishes: Option<Value>,
    /// 定義した視野以外の点のケラレ係数の求め方（プロジェクトの vig_interp。既定の連続は書かない）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vig_interp: Option<VigInterp>,
    /// 硝材置換のテンプレート（プロジェクトの glass_template、.zmx の GSTD。既定は書かない）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glass_template: Option<GlassTemplate>,
}

impl SysExtra {
    pub fn is_empty(&self) -> bool {
        *self == SysExtra::default()
    }

    /// プロジェクトの値から（fields は norm だけを見る）
    pub fn read(v: &Value) -> Result<SysExtra, String> {
        /// 項目 k の値（無い・null・既定 d と同じなら None）
        fn get<T: DeserializeOwned + PartialEq>(
            v: &Value,
            k: &str,
            d: Option<T>,
        ) -> Result<Option<T>, String> {
            match v.get(k).filter(|x| !x.is_null()) {
                None => Ok(None),
                Some(x) => {
                    let t: T =
                        serde_json::from_value(x.clone()).map_err(|e| format!("{k}: {e}"))?;
                    Ok((Some(&t) != d.as_ref()).then_some(t))
                }
            }
        }
        Ok(SysExtra {
            field_rect: v.pointer("/fields/norm").and_then(Value::as_str) == Some("rect"),
            glrs: get(v, "glrs", None)?,
            environment: get(v, "environment", Some(Environment::default()))?,
            image: get(v, "image", None)?,
            object: get(v, "object", None)?,
            apodization: get(v, "apodization", Some(Apodization::default()))?,
            ropd: get(v, "ropd", Some(2))?,
            aim_pupil: get(v, "aim_pupil", Some(AimPupil::default()))?,
            input_pol: get(v, "input_pol", Some(InputPolarization::default()))?,
            beams: get(v, "beams", None)?.unwrap_or_default(),
            finishes: v
                .get("finishes")
                .filter(|g| !g.is_null() && **g != json!([]))
                .cloned(),
            vig_interp: get(v, "vig_interp", Some(VigInterp::Continuous))?,
            glass_template: get(v, "glass_template", None)?
                .filter(|g: &GlassTemplate| !g.is_default()),
        })
    }

    /// プロジェクトの系の値に足す（fields は先に書いておく）
    pub fn put(&self, v: &mut Value) {
        if self.field_rect {
            v["fields"]["norm"] = json!("rect");
        }
        if let Some(g) = &self.glrs {
            v["glrs"] = json!(g);
        }
        if let Some(e) = &self.environment {
            v["environment"] = json!(e);
        }
        if let Some(g) = &self.image {
            v["image"] = json!(g);
        }
        if let Some(g) = &self.object {
            v["object"] = json!(g);
        }
        if let Some(g) = &self.apodization {
            v["apodization"] = json!(g);
        }
        if let Some(g) = &self.ropd {
            v["ropd"] = json!(g);
        }
        if let Some(g) = &self.aim_pupil {
            v["aim_pupil"] = json!(g);
        }
        if let Some(g) = &self.input_pol {
            v["input_pol"] = json!(g);
        }
        if !self.beams.is_empty() {
            v["beams"] = json!(self.beams);
        }
        if let Some(g) = &self.finishes {
            v["finishes"] = g.clone();
        }
        if let Some(g) = self.vig_interp {
            v["vig_interp"] = json!(g);
        }
        if let Some(g) = self.glass_template.filter(|g| !g.is_default()) {
            v["glass_template"] = json!(g);
        }
    }
}
