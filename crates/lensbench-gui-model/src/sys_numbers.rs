//! 下の行に出すシステムの数値

use lensbench_core::text::fmt_num;
use lensbench_gui_base::i18n::tr;
use serde_json::Value;

/// 解析 `info` の結果 info から、下の行に出す (名前, 値と単位)。大事な順（入らない分は後ろから出さない）。
/// 物体から像までは、物体が有限のときだけ「全長」（最初の面から像面まで）の隣に出す
pub fn numbers(info: &Value) -> Vec<(&'static str, String)> {
    let text = |k: &str, d: f64| info[k].as_f64().map(|x| fmt_num((x * d).round() / d));
    let one = |name, k, d, unit: &str| {
        let v = text(k, d).unwrap_or_else(|| "—".into());
        (name, format!("{v}{unit}"))
    };
    let mut out = vec![
        one(tr("Focal length"), "effl", 1e3, " mm"),
        one(tr("Working F/#"), "wfno", 1e2, ""),
        one(tr("Image space NA"), "image_na", 1e4, ""),
        one(tr("Total track"), "total_track", 1e2, " mm"),
    ];
    if !info["object_to_image"].is_null() {
        out.push(one(tr("Object to image"), "object_to_image", 1e2, " mm"));
    }
    let height = "paraxial_image_height";
    out.push(one(tr("Paraxial image height"), height, 1e3, " mm"));
    out
}
