//! 材料の種類（カタログのガラス・モデルガラス・屈折率だけ・空気・ミラー）と、直接指定した数（nd・νd・ΔPgF）。
//!
//! 文書と表の材料は 1 つの字（`N-BK7`・`1.85,40.8[,ΔPgF]`・`1.5,0`・`MIRROR`・空）で、右の設定はこれを種類の選びと数の欄に
//! 分けて見せる。1 つの数を変えても、ほかの数は全部の桁のまま

use lensbench_core::material::Material;
use lensbench_docedit::elem::MODEL_NUMS;
use lensbench_gui_base::i18n::{n_, tr};

use super::choices::{glass_name, nearest_choice, GlassChoice, MAX_INDEX};

/// 材料の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MatKind {
    Air,
    /// 名前で引く材料
    Catalog,
    /// nd・νd・ΔPgF を直接指定した材料
    Model,
    /// 分散の無い屈折率
    Index,
    Mirror,
}

/// 材料の欄のある所（選べる種類が違う）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatPlace {
    /// 要素のガラス
    Glass,
    /// 間隔の媒質
    Medium,
    /// 面の後の材料
    Face,
}

impl MatPlace {
    /// 選べる種類
    pub fn kinds(self) -> &'static [MatKind] {
        use MatKind::*;
        match self {
            MatPlace::Glass => &[Catalog, Model, Index],
            MatPlace::Medium => &[Air, Catalog, Model, Index],
            MatPlace::Face => &[Air, Catalog, Model, Index, Mirror],
        }
    }
}

impl MatKind {
    /// 欄の字 text の種類
    pub fn of(text: &str) -> MatKind {
        match material(text) {
            Material::Air => MatKind::Air,
            Material::Glass(_) | Material::Inherit => MatKind::Catalog,
            Material::Model { .. } => MatKind::Model,
            Material::Index(_) => MatKind::Index,
            Material::Mirror => MatKind::Mirror,
        }
    }

    pub fn label(self) -> &'static str {
        tr(match self {
            MatKind::Air => n_("Air"),
            MatKind::Catalog => n_("Catalog glass"),
            MatKind::Model => n_("Model (nd, νd)"),
            MatKind::Index => n_("Index only"),
            MatKind::Mirror => n_("Mirror"),
        })
    }

    /// 名前の欄を出す種類（空気は、名前を打てばガラスになる）
    pub fn named(self) -> bool {
        matches!(self, MatKind::Air | MatKind::Catalog)
    }

    /// この種類の数の欄
    pub fn nums(self) -> &'static [MatNum] {
        match self {
            MatKind::Model => &MODEL,
            MatKind::Index => &INDEX,
            _ => &[],
        }
    }
}

/// 数の欄 1 つ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatNum {
    /// [`mat_nums`] の何番目か
    pub i: usize,
    /// 欄の名前の訳の鍵
    name: &'static str,
    hint: &'static str,
    pub min: f64,
    pub max: f64,
    /// 見せる小数の桁の上限
    pub decimals: usize,
}

impl MatNum {
    pub fn name(&self) -> &'static str {
        tr(self.name)
    }

    /// 材料 text の、この数だけを指す面の値の名前（[`MODEL_NUMS`]。状態ごとの値と最適化の変数に使う）。モデルガラスでない
    /// 材料は None
    pub fn field(&self, text: &str) -> Option<&'static str> {
        (MatKind::of(text) == MatKind::Model).then(|| MODEL_NUMS[self.i])
    }

    pub fn hint(&self) -> &'static str {
        tr(self.hint)
    }
}

const MODEL: [MatNum; 3] = [
    MatNum {
        i: 0,
        name: "nd",
        hint: n_("Refractive index at the d line (587.56 nm)"),
        min: 1.0,
        max: MAX_INDEX,
        decimals: 6,
    },
    MatNum {
        i: 1,
        name: "νd",
        hint: n_("Abbe number at the d line; 0 means no dispersion (index only)"),
        min: f64::NEG_INFINITY,
        max: f64::INFINITY,
        decimals: 4,
    },
    MatNum {
        i: 2,
        name: "ΔPgF",
        hint: n_("Deviation of the partial dispersion PgF from the normal line"),
        min: f64::NEG_INFINITY,
        max: f64::INFINITY,
        decimals: 6,
    },
];

const INDEX: [MatNum; 1] = [MatNum {
    name: n_("Refractive index"),
    hint: n_("Same index at every wavelength"),
    ..MODEL[0]
}];

/// 欄の字の材料（間隔の媒質の屈折率だけの字 `1.33` も）
fn material(text: &str) -> Material {
    match text.trim().parse::<f64>() {
        Ok(n) if n.is_finite() => Material::Index(n),
        _ => Material::parse(text),
    }
}

/// 直接指定した nd・νd・ΔPgF（屈折率だけなら νd は 0）。ほかの材料は None
pub fn mat_nums(text: &str) -> Option<[f64; 3]> {
    match material(text) {
        Material::Model { nd, vd, dpgf } => Some([nd, vd, dpgf]),
        Material::Index(n) => Some([n, 0.0, 0.0]),
        _ => None,
    }
}

/// nd・νd・ΔPgF の材料の字（νd が 0 なら屈折率だけ）
fn text_of([nd, vd, dpgf]: [f64; 3]) -> String {
    match vd == 0.0 {
        true => Material::Index(nd).name(),
        false => Material::Model { nd, vd, dpgf }.name(),
    }
}

/// 直接指定した材料の i 番目の数を x にした字（ほかの数はそのまま）。直接指定でない材料はそのまま
pub fn with_mat_num(text: &str, i: usize, x: f64) -> String {
    let Some(mut v) = mat_nums(text) else {
        return text.to_string();
    };
    if let Some(n) = v.get_mut(i) {
        *n = x;
    }
    text_of(v)
}

/// 直接指定の材料を狭い所に見せる字（nd は小数 5 桁、νd は 2 桁、ΔPgF は出さない）。ほかの材料はそのまま
pub fn mat_short(text: &str) -> String {
    let Some([nd, vd, _]) = mat_nums(text) else {
        return text.to_string();
    };
    format!("{}, {}", round(nd, 5), round(vd, 2))
}

/// 直接指定の材料の全部の数（狭い所のツールチップ）。ほかの材料は None
pub fn mat_full(text: &str) -> Option<String> {
    let [nd, vd, dpgf] = mat_nums(text)?;
    Some(format!("nd {nd}\nνd {vd}\nΔPgF {dpgf}"))
}

fn round(x: f64, digits: i32) -> f64 {
    let k = 10f64.powi(digits);
    (x * k).round() / k
}

/// 種類を替えるときの、数の無い材料（空気・ミラー）の初めの nd・νd・ΔPgF（N-BK7 の値）
const START: [f64; 3] = [1.5168, 64.17, 0.0];

/// 材料の欄の字 text を種類 to に替えた字。モデルの初めの値は今のガラスの nd・νd・ΔPgF、カタログのガラスの初めの値は今の数に
/// 一番近いガラス。ガラスの候補 glasses に無くて値が分からなければ、断る理由
pub fn to_mat_kind(text: &str, to: MatKind, glasses: &[GlassChoice]) -> Result<String, String> {
    if MatKind::of(text) == to {
        return Ok(text.to_string());
    }
    let nums = || -> Result<[f64; 3], String> {
        if let Some(v) = mat_nums(text) {
            return Ok(v);
        }
        if MatKind::of(text) != MatKind::Catalog {
            return Ok(START);
        }
        if glasses.is_empty() {
            return Err(waiting());
        }
        let name = glass_name(text, glasses, &[])?;
        let g = glasses.iter().find(|g| g.name == name);
        let [nd, vd, dpgf] = g
            .map(|g| g.nums)
            .filter(|v| v[0].is_finite())
            .ok_or_else(|| tr("The nd and νd of this glass cannot be computed").to_string())?;
        Ok([round(nd, 6), round(vd, 4), dpgf])
    };
    Ok(match to {
        MatKind::Air => String::new(),
        MatKind::Mirror => "MIRROR".into(),
        MatKind::Index => text_of([nums()?[0], 0.0, 0.0]),
        MatKind::Model => {
            let [nd, vd, dpgf] = nums()?;
            // 分散の無い材料と、νd が決まらないガラスは、初めの νd から
            let vd = if vd == 0.0 || !vd.is_finite() {
                START[1]
            } else {
                vd
            };
            text_of([nd, vd, dpgf])
        }
        MatKind::Catalog => {
            let near = nearest_choice(nums()?, glasses).ok_or_else(waiting)?;
            near.name.clone()
        }
    })
}

fn waiting() -> String {
    tr("The glass catalogs are not loaded yet. Try again in a moment").to_string()
}
