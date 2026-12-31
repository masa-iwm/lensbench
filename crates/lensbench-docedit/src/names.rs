//! 文書の値の名前: 状態ごとに変えられる系の値（[`SysQ`]）、偏心・傾き（[`PLACE`]）、面の値（[`field_label`]）。
//! 状態の表の行の名前と、元に戻すの段の名前（[`crate::steps`]）で同じ物を使う

use crate::face_items::CB_FIELD;
use crate::i18n::{n_, tr, trf};

/// 状態ごとに変えられる系の値（[`crate::sysset::SysSnap`] の項目）
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum SysQ {
    Wave(usize),
    WaveW(usize),
    Primary,
    ApType,
    ApValue,
    FieldType,
    FieldX(usize),
    FieldY(usize),
    FieldW(usize),
    ObjDist,
    Telecentric,
    Temperature,
    Pressure,
    AdjustIndex,
}

impl SysQ {
    /// 行の名前（番号は 1 始まり）
    pub fn label(self) -> String {
        match self {
            SysQ::Wave(i) => trf("Wavelength {} [µm]", &[&(i + 1)]),
            SysQ::WaveW(i) => trf("Wavelength {} weight", &[&(i + 1)]),
            SysQ::Primary => tr("Primary wavelength").into(),
            SysQ::ApType => tr("Aperture type").into(),
            SysQ::ApValue => tr("Aperture value").into(),
            SysQ::FieldType => tr("Field type").into(),
            SysQ::FieldX(i) => trf("Field {} x", &[&(i + 1)]),
            SysQ::FieldY(i) => trf("Field {} y", &[&(i + 1)]),
            SysQ::FieldW(i) => trf("Field {} weight", &[&(i + 1)]),
            SysQ::ObjDist => tr("Object distance").into(),
            SysQ::Telecentric => tr("Object space telecentric").into(),
            SysQ::Temperature => format!("{} [°C]", tr("Temperature")),
            SysQ::Pressure => format!("{} [atm]", tr("Pressure")),
            SysQ::AdjustIndex => tr("Adjust refractive index").into(),
        }
    }
}

/// 偏心・傾きの名前（置き方の 0〜4 番目）
pub const PLACE: [&str; 5] = ["dx", "dy", "tx", "ty", "tz"];

/// 開口の数の欄の表示名（面のデータの名前と、プロジェクトの穴の偏心の名前）
pub fn ap_field_label(k: &str) -> &'static str {
    let name = match k {
        "min" => n_("Min radius"),
        "max" => n_("Max radius"),
        "dx" => n_("Decenter x"),
        "dy" => n_("Decenter y"),
        "hdx" | "hole_dx" => n_("Hole decenter x"),
        "hdy" | "hole_dy" => n_("Hole decenter y"),
        "hx" => n_("Half width x"),
        "hy" => n_("Half width y"),
        "width" => n_("Arm width"),
        "arms" => n_("Arms"),
        _ => n_("Semi-diameter"),
    };
    tr(name)
}

/// XY 多項式の i 番目（0 から）の項の名前（変数の名前と同じ。x² y なら x2y1）
pub fn xy_name(i: usize) -> String {
    let (x, y) = lensbench_core::biconic::term_powers(i);
    format!("x{x}y{y}")
}

/// 面の値の名前の表示（idx は並びの値の何番目か）
pub fn field_label(field: &str, idx: Option<usize>) -> String {
    let field = field.strip_prefix(CB_FIELD).unwrap_or(field);
    match (field, idx) {
        ("cb", Some(i)) => PLACE.get(i).copied().unwrap_or_default().to_string(),
        ("cb_order", _) => tr("order").into(),
        ("asph", Some(i)) => trf("asphere {}", &[&(i + 1)]),
        ("asph", None) => tr("asphere").into(),
        ("zern_coef", Some(i)) => format!("Z{}", i + 1),
        ("zern_coef", None) => tr("Zernike coefficients").into(),
        ("zern_norm", _) => tr("normalization radius").into(),
        ("zern_extrapolate", _) => tr("extrapolate").into(),
        ("zern_dx", _) => tr("Zernike decenter X").into(),
        ("zern_dy", _) => tr("Zernike decenter Y").into(),
        ("figure_error", _) => tr("figure error").into(),
        ("err_on", _) => tr("figure error on").into(),
        ("err_size", _) => tr("size of the figure error").into(),
        ("err_scale", _) => tr("scale of the figure error").into(),
        ("err_angle", _) => tr("angle of the figure error").into(),
        ("err_added", _) => tr("added terms of the figure error").into(),
        ("bic_free", _) => tr("X section of its own").into(),
        ("bic_cx", _) => tr("X curvature").into(),
        ("bic_kx", _) => tr("X conic").into(),
        ("xy_norm", _) => tr("XY polynomial normalization radius").into(),
        ("xy_coef", Some(i)) => xy_name(i),
        ("xy_coef", None) => tr("XY polynomial coefficients").into(),
        ("grating_lines", _) => tr("lines per mm").into(),
        ("grating_order" | "binary1_order" | "binary2_order", _) => tr("diffraction order").into(),
        ("binary1_norm", _) => tr("phase normalization radius").into(),
        ("binary1_coef", Some(i)) => trf("phase {}", &[&xy_name(i)]),
        ("binary1_coef", None) => tr("phase coefficients").into(),
        ("r", _) => tr("radius").into(),
        ("t", _) => tr("thickness").into(),
        ("k", _) => tr("conic").into(),
        ("semi", _) => tr("semi-diameter").into(),
        ("ignore", _) => tr("ignore").into(),
        ("material", _) => tr("material").into(),
        ("vd", _) => "νd".into(),
        ("dpgf", _) => "ΔPgF".into(),
        ("coating", _) => tr("coating").into(),
        ("aperture", _) => tr("aperture max radius").into(),
        (f, _) => f.to_string(),
    }
}
