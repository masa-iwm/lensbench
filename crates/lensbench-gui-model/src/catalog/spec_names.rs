//! カタログの品の仕様の名前（製品のファイルの鍵）の、画面での名前

use lensbench_gui_base::i18n::{n_, tr};

/// （鍵、名前）。表に無い鍵は `_` を空白にして出す
#[rustfmt::skip]
const NAMES: &[(&str, &str)] = &[
    ("wavelength_nm", n_("Wavelength")),
    ("coating", n_("Coating")),
    ("material", n_("Material")),
    ("diameter", n_("Diameter")),
    ("thickness", n_("Thickness")),
    ("price", n_("Price")),
    ("surface_quality", n_("Surface quality")),
    ("diameter_tol", n_("Diameter tolerance")),
    ("thickness_tol", n_("Thickness tolerance")),
    ("clear_aperture", n_("Clear aperture")),
    ("flatness", n_("Flatness")),
    ("aoi_deg", n_("Angle of incidence")),
    ("transmittance", n_("Transmittance")),
    ("reflectance", n_("Reflectance")),
    ("damage_threshold", n_("Damage threshold")),
    ("efl", n_("Effective focal length")),
    ("bfl", n_("Back focal length")),
    ("focal_length", n_("Focal length")),
    ("length", n_("Length")),
    ("inner_diameter", n_("Inner diameter")),
    ("od", n_("Optical density")),
    ("mounted_diameter", n_("Mounted diameter")),
    ("mounted_thickness", n_("Mounted thickness")),
    ("edge_nm", n_("Edge wavelength")),
    ("cut_on_nm", n_("Cut-on wavelength")),
    ("center_nm", n_("Center wavelength")),
    ("fwhm_nm", n_("FWHM")),
    ("transmit_nm", n_("Transmission band")),
    ("block_nm", n_("Blocking band")),
    ("reflect_nm", n_("Reflection band")),
    ("ar_coating_nm", n_("AR coating band")),
    ("mount", n_("Mount")),
    ("thread", n_("Thread")),
    ("sensor", n_("Sensor")),
    ("sensor_model", n_("Sensor model")),
    ("sensor_size", n_("Sensor size")),
    ("sensor_format", n_("Sensor format")),
    ("pixel_um", n_("Pixel size")),
    ("pixels", n_("Pixels")),
    ("frame_rate", n_("Frame rate")),
    ("adc_bits", n_("ADC bits")),
    ("interface", n_("Interface")),
    ("lens_mount", n_("Lens mount")),
    ("exposure_time", n_("Exposure time")),
    ("qe_peak", n_("Peak quantum efficiency")),
    ("retardance", n_("Retardance")),
    ("retardance_tolerance", n_("Retardance tolerance")),
    ("order", n_("Order")),
    ("split_ratio", n_("Split ratio")),
    ("extinction_ratio", n_("Extinction ratio")),
    ("radius", n_("Radius")),
    ("wedge", n_("Wedge")),
    ("substrate", n_("Substrate")),
    ("surface_roughness", n_("Surface roughness")),
    ("angle_tolerance", n_("Angle tolerance")),
    ("off_axis_deg", n_("Off-axis angle")),
    ("off_axis_distance", n_("Off-axis distance")),
    ("stock", n_("Stock")),
    ("status", n_("Status")),
    ("power_mw", n_("Power")),
    ("filter", n_("Filter")),
    ("fiber", n_("Fiber")),
    ("deviation", n_("Deviation angle")),
    ("dimensions", n_("Dimensions")),
    ("spectrum_from", n_("Spectrum source")),
    ("qe_from", n_("QE source")),
];

/// 仕様 `key` の画面での名前。絞り込みの条件に書くのは鍵なので、呼ぶ側はツールチップに鍵を出す
pub fn spec_name(key: &str) -> String {
    match NAMES.iter().find(|n| n.0 == key) {
        Some(n) => tr(n.1).into(),
        None => key.replace('_', " "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_named_once() {
        assert_eq!(spec_name("wavelength_nm"), tr("Wavelength"));
        assert_eq!(spec_name("emva_bits_note"), "emva bits note");
        let mut seen = std::collections::HashSet::new();
        assert!(NAMES.iter().all(|n| seen.insert(n.0)));
    }
}
