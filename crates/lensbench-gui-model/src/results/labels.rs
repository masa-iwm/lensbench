//! 解析の結果の表で使う、JSON の鍵の画面での名前と単位。表に無い鍵は、鍵の `_` を空白にして出す（元の鍵は列の見出しの
//! ツールチップに出る）。

use lensbench_gui_base::i18n::{n_, tr};

/// 値の単位の付け方
#[derive(Clone, Copy, PartialEq)]
enum Q {
    /// 単位なし（番号・比・文字）
    Plain,
    /// 結果の `unit` で数えるスポット・波面の量（mm の結果は µm で出す）
    Spot,
    /// 結果の `unit` で数える長さ（mm のまま）
    Length,
    /// 決まった単位
    In(&'static str),
}

/// 面の数を値に持つ `surfaces`（中身が面の並びの表の題は「面」）
const COUNT: &str = "surfaces (count)";

/// そのまま名前に添える `unit`（面と値の単位を並べた文などは添えない）
const UNITS: [&str; 9] = ["mm", "µm", "m", "rad", "mrad", "deg", "°", "waves", "%"];

/// （解析、鍵、名前、単位）。解析が空の行はどの解析にも使い、解析を書いた行を先に見る
#[rustfmt::skip]
const LABELS: &[(&str, &str, &str, Q)] = &[
    ("", "field", n_("Field #"), Q::Plain),
    ("", "wave", n_("Wave #"), Q::Plain),
    ("", "primary", n_("Primary wavelength #"), Q::Plain),
    ("", "wavelength", n_("Wavelength"), Q::In("µm")),
    ("", "wavelength_um", n_("Wavelength"), Q::In("µm")),
    ("", "um", n_("Wavelength"), Q::In("µm")),
    ("", "weight", n_("Weight"), Q::Plain),
    ("", "surface", n_("Surface"), Q::Plain),
    ("", "surf", n_("Surface"), Q::Plain),
    ("", "first", n_("First surface"), Q::Plain),
    ("", "last", n_("Last surface"), Q::Plain),
    ("", "surfaces", n_("Surface"), Q::Plain),
    ("", COUNT, n_("Number of surfaces"), Q::Plain),
    ("", "medium", n_("Medium"), Q::Plain),
    ("", "glass", n_("Glass"), Q::Plain),
    ("", "materials", n_("Glass"), Q::Plain),
    ("", "index", n_("Index"), Q::Plain),
    ("", "name", n_("Name"), Q::Plain),
    ("", "kind", n_("Kind"), Q::Plain),
    ("", "type", n_("Type"), Q::Plain),
    ("", "state", n_("State"), Q::Plain),
    ("", "states", n_("State"), Q::Plain),
    ("", "comment", n_("Comment"), Q::Plain),
    ("", "value", n_("Value"), Q::Plain),
    ("", "rms_centroid", n_("RMS radius (centroid)"), Q::Spot),
    ("", "rms_chief", n_("RMS radius (chief ray)"), Q::Spot),
    ("", "geo", n_("GEO radius"), Q::Spot),
    ("spot", "best_focus", n_("Smallest spot"), Q::Plain),
    ("spot", "shift", n_("Shift of the image surface"), Q::Length),
    ("spot", "distance", n_("Distance from the surface before the image"), Q::Length),
    ("", "centroid", n_("Centroid"), Q::Spot),
    ("", "chief", n_("Chief ray"), Q::Spot),
    ("", "pv", n_("PV"), Q::Spot),
    ("", "pv_centroid", n_("PV (centroid)"), Q::Spot),
    ("", "rms", n_("RMS"), Q::Spot),
    ("", "rms_fit", n_("RMS of fit"), Q::Spot),
    ("", "max_fit", n_("Max fit error"), Q::Spot),
    ("", "strehl", n_("Strehl ratio"), Q::Plain),
    ("", "efl", n_("Effective focal length"), Q::Length),
    ("", "effl", n_("Effective focal length"), Q::Length),
    ("", "efl_x", n_("Effective focal length (X-Z plane)"), Q::Length),
    ("", "effl_x", n_("Effective focal length (X-Z plane)"), Q::Length),
    ("", "ffl", n_("Front focal length"), Q::Length),
    ("", "bfl", n_("Back focal length"), Q::Length),
    ("", "wfno", n_("Working F/#"), Q::Plain),
    ("", "fno", n_("F/#"), Q::Plain),
    ("", "total_track", n_("Total track"), Q::Length),
    ("", "object_to_image", n_("Object to image"), Q::Length),
    ("", "epd", n_("Entrance pupil diameter"), Q::Length),
    ("", "enpp", n_("Entrance pupil position"), Q::Length),
    ("", "expd", n_("Exit pupil diameter"), Q::Length),
    ("info", "paraxial_defocus", n_("Paraxial focus from the image surface"), Q::Length),
    ("", "expp", n_("Exit pupil position"), Q::Length),
    ("", "radius", n_("Radius"), Q::Length),
    ("", "thickness", n_("Thickness"), Q::Length),
    ("", "diameter", n_("Clear diameter"), Q::Length),
    ("", "edge", n_("Edge thickness"), Q::Length),
    ("", "object", n_("Object side"), Q::Plain),
    ("", "image", n_("Image side"), Q::Plain),
    ("", "detector", n_("Detector"), Q::Plain),
    ("", "detectors", n_("Detectors"), Q::Plain),
    ("", "beams", n_("Beams"), Q::Plain),
    ("", "source", n_("Light source"), Q::Plain),
    ("", "fields", n_("Fields"), Q::Plain),
    ("", "wavelengths", n_("Wavelengths"), Q::Plain),
    ("", "tan", n_("Tangential"), Q::Plain),
    ("", "sag", n_("Sagittal"), Q::Plain),
    ("", "tangential", n_("Tangential"), Q::Plain),
    ("", "sagittal", n_("Sagittal"), Q::Plain),
    ("", "freqs", n_("Frequency"), Q::Plain),
    ("", "mass", n_("Mass"), Q::In("g")),
    ("", "elements", n_("Elements"), Q::Plain),
    ("footprint", "edge", n_("Edge of the beam"), Q::Length),
    ("sag-table", "sag", n_("Sag"), Q::Length),
    ("bokeh", "edge", n_("Edge / center"), Q::Plain),
    ("bokeh", "image", n_("Picture"), Q::Plain),
    ("color-psf", "image", n_("Picture"), Q::Plain),
    ("cardinal", "focal_length", n_("Focal length in the medium"), Q::Length),
    ("cardinal", "focal", n_("Focal point"), Q::Length),
    ("cardinal", "principal", n_("Principal point"), Q::Length),
    ("cardinal", "anti_principal", n_("Anti-principal point"), Q::Length),
    ("cardinal", "nodal", n_("Nodal point"), Q::Length),
    ("cardinal", "anti_nodal", n_("Anti-nodal point"), Q::Length),
    ("cardinal", "x", n_("X-Z plane"), Q::Plain),
    ("cardinal", "paraxial_image", n_("Paraxial image of the object"), Q::Length),
    ("prescription", "focal_length", n_("Focal length in the medium"), Q::Length),
    ("prescription", "focal", n_("Focal point"), Q::Length),
    ("prescription", "principal", n_("Principal point"), Q::Length),
    ("prescription", "anti_principal", n_("Anti-principal point"), Q::Length),
    ("prescription", "nodal", n_("Nodal point"), Q::Length),
    ("prescription", "anti_nodal", n_("Anti-nodal point"), Q::Length),
    ("prescription", "x", n_("X-Z plane"), Q::Plain),
    ("prescription", "general", n_("General"), Q::Plain),
    ("prescription", "global", n_("Global coordinates"), Q::Plain),
    ("prescription", "cardinal", n_("Cardinal points"), Q::Plain),
    ("prescription", "fno", n_("Working F/#"), Q::Plain),
    ("prescription", "reference_surface", n_("Global reference surface"), Q::Plain),
    ("prescription", "total_mass", n_("Total mass of the lenses"), Q::In("g")),
    ("prescription", "stop", n_("Stop surface"), Q::Plain),
    ("prescription", "effl_image", n_("Effective focal length in image space"), Q::Length),
    ("prescription", "image_fno", n_("Image space F/#"), Q::Plain),
    ("prescription", "paraxial_wfno", n_("Paraxial working F/#"), Q::Plain),
    ("prescription", "image_na", n_("Image space NA"), Q::Plain),
    ("prescription", "object_na", n_("Object space NA"), Q::Plain),
    ("prescription", "stop_radius", n_("Stop radius"), Q::Length),
    ("prescription", "paraxial_image_height", n_("Paraxial image height"), Q::Length),
    ("prescription", "paraxial_mag", n_("Paraxial magnification"), Q::Plain),
    ("prescription", "angular_mag", n_("Angular magnification"), Q::Plain),
    ("prescription", "field_type", n_("Field type"), Q::Plain),
    ("prescription", "max_field", n_("Maximum field"), Q::Plain),
    ("prescription", "primary_wavelength", n_("Primary wavelength"), Q::In("µm")),
    ("prescription", "temperature", n_("Temperature"), Q::In("°C")),
    ("prescription", "pressure", n_("Pressure"), Q::In("atm")),
    ("prescription", "ignore", n_("Ignored"), Q::Plain),
    ("prescription", "clear_diameter", n_("Clear diameter"), Q::Length),
    ("prescription", "chip_zone", n_("Chip zone"), Q::Length),
    ("prescription", "mech_diameter", n_("Mechanical diameter"), Q::Length),
    ("prescription", "conic", n_("Conic"), Q::Plain),
    ("prescription", "tce", n_("Thermal expansion"), Q::In("1e-6/K")),
    ("prescription", "vertex", n_("Vertex"), Q::Length),
    ("prescription", "tilt", n_("Tilt"), Q::In("°")),
    ("prescription", "rotation", n_("Rotation"), Q::Plain),
    ("prescription", "center", n_("Centre of curvature"), Q::Length),
    ("prescription", "volume", n_("Volume"), Q::In("cm³")),
    ("prescription", "density", n_("Density"), Q::In("g/cm³")),
    ("curvature-centers", "front_reference", n_("Front reference surface"), Q::Plain),
    ("curvature-centers", "back_reference", n_("Back reference surface"), Q::Plain),
    ("curvature-centers", "height", n_("Ray height"), Q::In("mm")),
    ("curvature-centers", "front_index", n_("Front index"), Q::Plain),
    ("curvature-centers", "back_index", n_("Back index"), Q::Plain),
    ("curvature-centers", "front_center", n_("Centre of curvature (front)"), Q::Plain),
    ("curvature-centers", "front_vertex", n_("Vertex (front)"), Q::Plain),
    ("curvature-centers", "back_center", n_("Centre of curvature (back)"), Q::Plain),
    ("curvature-centers", "back_vertex", n_("Vertex (back)"), Q::Plain),
    ("curvature-centers", "position", n_("position"), Q::In("mm")),
    ("curvature-centers", "vergence", n_("vergence"), Q::In("1/m")),
    ("curvature-centers", "lateral", n_("lateral magnification"), Q::Plain),
    ("curvature-centers", "angular", n_("angular magnification"), Q::Plain),
    ("dispersion", "total", n_("Total"), Q::Plain),
    ("dispersion", "segments", n_("Segments"), Q::Plain),
    ("dispersion", "other", n_("Other beam"), Q::Plain),
    ("dispersion", "difference", n_("Difference"), Q::Plain),
    ("dispersion", "medium_surface", n_("Medium after surface"), Q::Plain),
    ("dispersion", "length", n_("Length"), Q::In("mm")),
    ("dispersion", "group_index", n_("Group index"), Q::Plain),
    ("dispersion", "phase_path", n_("Phase path"), Q::In("mm")),
    ("dispersion", "group_path", n_("Group path"), Q::In("mm")),
    ("dispersion", "group_delay", n_("Group delay"), Q::In("fs")),
    ("dispersion", "gdd", n_("GDD"), Q::In("fs²")),
    ("dispersion", "tod", n_("TOD"), Q::In("fs³")),
    ("dispersion", "path_gdd", n_("GDD of the angular dispersion"), Q::In("fs²")),
    ("elements", "lens", n_("Lens #"), Q::Plain),
    ("elements", "length", n_("Length"), Q::Length),
    ("elements", "reversed", n_("Reversed"), Q::Plain),
    ("elements", "written", n_("Written file"), Q::Plain),
    ("fiber-coupling", "eta", n_("Coupling efficiency"), Q::Plain),
    ("fiber-coupling", "system", n_("System efficiency"), Q::Plain),
    ("fiber-coupling", "receiver", n_("Receiver efficiency"), Q::Plain),
    ("fiber-coupling", "phase_step", n_("Largest phase step of the grid"), Q::In("rad")),
    ("ghost", "ghosts", n_("Ghosts"), Q::Plain),
    ("ghost", "a", n_("1st reflection (surface)"), Q::Plain),
    ("ghost", "b", n_("2nd reflection (surface)"), Q::Plain),
    ("ghost", "marginal_y", n_("Blur radius on the image"), Q::In("mm")),
    ("ghost", "marginal_u", n_("Marginal ray slope"), Q::Plain),
    ("ghost", "focus", n_("Ghost focus"), Q::In("mm")),
    ("ghost", "intensity", n_("Intensity ratio"), Q::Plain),
    ("ghost", "intensity_error", n_("Intensity error"), Q::Plain),
    ("ghost", "path_difference", n_("Phase path difference"), Q::In("mm")),
    ("ghost", "group_difference", n_("Group path difference"), Q::In("mm")),
    ("surface-data", "power", n_("Power"), Q::In("1/mm")),
    ("surface-data", "situated", n_("In the system"), Q::Plain),
    ("surface-data", "in_air", n_("In air"), Q::Plain),
    ("surface-data", "element", n_("Element"), Q::Plain),
    ("surface-data", "shape_factor", n_("Shape factor"), Q::Plain),
    ("pol-ray-trace", "total", n_("Intensity on the image"), Q::Plain),
    ("pol-ray-trace", "global", n_("Global coordinates"), Q::Plain),
    ("pol-ray-trace", "tau", n_("Path length"), Q::In("mm")),
    ("pol-ray-trace", "alpha", n_("Absorption coefficient"), Q::In("1/mm")),
    ("pol-ray-trace", "internal_t", n_("Internal transmittance"), Q::Plain),
    ("pol-ray-trace", "coating", n_("Coating"), Q::Plain),
    ("pol-ray-trace", "diattenuation", n_("Diattenuation"), Q::Plain),
    ("pol-ray-trace", "phase_xy", n_("Phase difference x–y"), Q::In("°")),
    ("pol-ray-trace", "major", n_("Major axis"), Q::Plain),
    ("pol-ray-trace", "minor", n_("Minor axis"), Q::Plain),
    ("pol-ray-trace", "angle", n_("Angle"), Q::In("°")),
    ("bom", "rows", n_("Parts"), Q::Plain),
    ("bom", "by", n_("Rows"), Q::Plain),
    ("bom", "origin", n_("Origin"), Q::Plain),
    ("bom", "vendor", n_("Vendor"), Q::Plain),
    ("bom", "part", n_("Part"), Q::Plain),
    ("bom", "title", n_("Description"), Q::Plain),
    ("bom", "count", n_("Count"), Q::Plain),
    ("bom", "at", n_("Placed at"), Q::Plain),
    ("bom", "mass_g", n_("Mass"), Q::In("g")),
    ("bom", "url", n_("URL"), Q::Plain),
    ("bom", "price", n_("Price"), Q::Plain),
    ("bom", "currency", n_("Currency"), Q::Plain),
    ("bom", "amount", n_("Amount"), Q::Plain),
    ("bom", "lead_time", n_("Lead time"), Q::Plain),
    ("bom", "note", n_("Note"), Q::Plain),
    ("bom", "reversed", n_("Reversed"), Q::Plain),
    ("bom", "vertex", n_("Vertex"), Q::In("mm")),
    ("bom", "axis", n_("Direction"), Q::Plain),
    ("bom", "total_count", n_("Total count"), Q::Plain),
    ("bom", "total_mass_g", n_("Total mass of the lenses"), Q::In("g")),
    ("bom", "total_price", n_("Total price"), Q::Plain),
    ("irradiance", "arrived_w", n_("Power on the image surface"), Q::In("W")),
    ("irradiance", "in_map_w", n_("Power in the map"), Q::In("W")),
    ("irradiance", "peak_w_mm2", n_("Peak irradiance"), Q::In("W/mm²")),
    ("irradiance", "light_center_mm", n_("Center of the light"), Q::In("mm")),
    ("irradiance", "light_rms_radius_mm", n_("RMS radius of the light"), Q::In("mm")),
    ("irradiance", "center_mm", n_("Map center"), Q::In("mm")),
    ("irradiance", "size_mm", n_("Map size"), Q::In("mm")),
    ("irradiance", "cell_mm", n_("Cell size"), Q::In("mm")),
    ("irradiance", "cell_pixels", n_("Cell size in pixels"), Q::Plain),
    ("irradiance", "cells", n_("Map cells"), Q::Plain),
    ("irradiance", "section_at_mm", n_("Sections through"), Q::In("mm")),
    ("irradiance", "from_beam", n_("From beam"), Q::Plain),
    ("irradiance", "from", n_("Taken from"), Q::Plain),
    ("irradiance", "grid_irradiance", n_("Irradiance"), Q::In("W/mm²")),
    ("irradiance", "grid_electrons", n_("Electrons"), Q::Plain),
    ("irradiance", "coupled", n_("Coupled fraction"), Q::Plain),
    ("irradiance", "power_w", n_("Power"), Q::In("W")),
    ("irradiance", "id", n_("Name"), Q::Plain),
    ("irradiance", "sensor_mm", n_("Sensor size"), Q::In("mm")),
    ("irradiance", "pixel_mm", n_("Pixel size"), Q::In("mm")),
    ("irradiance", "on_sensor_w", n_("Power on the sensor"), Q::In("W")),
    ("irradiance", "electrons_per_s", n_("Electrons"), Q::In("e⁻/s")),
    ("irradiance", "bin_pixels", n_("Bin size in pixels"), Q::Plain),
    ("irradiance", "mean_w_mm2", n_("Mean irradiance over the sensor"), Q::In("W/mm²")),
    ("irradiance", "peak_pixel_w", n_("Power on the brightest pixel"), Q::In("W")),
    ("irradiance", "peak_pixel_e_per_s", n_("Electrons of the brightest pixel"), Q::In("e⁻/s")),
    ("irradiance", "saturation_s", n_("Time to saturation"), Q::In("s")),
    ("irradiance", "exposure_s", n_("Exposure time"), Q::In("s")),
    ("irradiance", "exposure_from", n_("Exposure from"), Q::Plain),
    ("irradiance", "peak_pixel_e", n_("Electrons in the exposure"), Q::In("e⁻")),
    ("irradiance", "saturated", n_("Saturated"), Q::Plain),
    ("power-budget", "source_power_w", n_("Source power"), Q::In("W")),
    ("power-budget", "from_beam", n_("From beam"), Q::Plain),
    ("power-budget", "coupled", n_("Coupled fraction"), Q::Plain),
    ("power-budget", "rows", n_("Along the path"), Q::Plain),
    ("power-budget", "at", n_("Position"), Q::Plain),
    ("power-budget", "power_w", n_("Power"), Q::In("W")),
    ("power-budget", "transmission", n_("Transmittance"), Q::Plain),
    ("power-budget", "id", n_("Name"), Q::Plain),
    ("power-budget", "sensor_mm", n_("Sensor size"), Q::In("mm")),
    ("power-budget", "pixel_mm", n_("Pixel size"), Q::In("mm")),
    ("power-budget", "arrived_w", n_("Power on the detector"), Q::In("W")),
    ("power-budget", "on_sensor_w", n_("Power on the sensor"), Q::In("W")),
    ("power-budget", "electrons_per_s", n_("Electrons"), Q::In("e⁻/s")),
    ("power-budget", "bin_pixels", n_("Bin size in pixels"), Q::Plain),
    ("power-budget", "peak_w_mm2", n_("Peak irradiance"), Q::In("W/mm²")),
    ("power-budget", "mean_w_mm2", n_("Mean irradiance over the sensor"), Q::In("W/mm²")),
    ("power-budget", "peak_pixel_w", n_("Power on the brightest pixel"), Q::In("W")),
    ("power-budget", "peak_pixel_e_per_s", n_("Electrons of the brightest pixel"), Q::In("e⁻/s")),
    ("power-budget", "saturation_s", n_("Time to saturation"), Q::In("s")),
    ("power-budget", "exposure_s", n_("Exposure time"), Q::In("s")),
    ("power-budget", "exposure_from", n_("Exposure from"), Q::Plain),
    ("power-budget", "peak_pixel_e", n_("Electrons in the exposure"), Q::In("e⁻")),
    ("power-budget", "saturated", n_("Saturated"), Q::Plain),
    ("range-check", "ok", n_("OK"), Q::Plain),
    ("range-check", "ranges", n_("Ranges"), Q::Plain),
    ("range-check", "min", n_("Minimum"), Q::Plain),
    ("range-check", "max", n_("Maximum"), Q::Plain),
    ("range-check", "stage", n_("Stage"), Q::Plain),
    ("range-check", "v", n_("Value"), Q::Plain),
    ("range-check", "out_of_range", n_("Out of range"), Q::Plain),
    ("range-check", "mech_clipped_max_pct", n_("Largest mechanical vignetting"), Q::In("%")),
    ("", "pupil_rays", n_("Pupil rays"), Q::Plain),
    ("rays", "columns", n_("Ray data"), Q::Plain),
    ("rays", "rows", n_("Row count"), Q::Plain),
    ("rays", "ray", n_("Ray #"), Q::Plain),
    ("rays", "opl", n_("Optical path"), Q::Length),
    ("rays", "err", n_("Error"), Q::Plain),
    ("rays", "vig", n_("Vignetted"), Q::Plain),
    ("rays", "wavelengths_um", n_("Wavelengths"), Q::In("µm")),
    ("", "spot", n_("Spot"), Q::Plain),
    ("", "rays", n_("Rays"), Q::Plain),
    ("", "total", n_("Total"), Q::Plain),
    ("", "vignetted", n_("Vignetted"), Q::Plain),
    ("", "missed", n_("Missed a surface"), Q::Plain),
    ("", "tir", n_("Total internal reflection"), Q::Plain),
    ("", "evanescent", n_("Evanescent order"), Q::Plain),
    ("", "aim_failed", n_("Ray aiming failed"), Q::Plain),
    ("", "paraxial_mag", n_("Paraxial magnification"), Q::Plain),
    ("", "wavelength_nm", n_("Wavelength"), Q::In("nm")),
    ("", "wavelengths_um", n_("Wavelengths"), Q::In("µm")),
    ("", "exp_diameter", n_("Exit pupil diameter"), Q::Length),
    ("", "paraxial_wfno", n_("Paraxial working F/#"), Q::Plain),
    ("", "image_fno", n_("Image space F/#"), Q::Plain),
    ("", "paraxial_image_height", n_("Paraxial image height"), Q::Length),
    ("", "object_na", n_("Object space NA"), Q::Plain),
    ("", "image_na", n_("Image space NA"), Q::Plain),
    ("", "field_value", n_("Field value"), Q::Plain),
    ("", "field_unit", n_("Field unit"), Q::Plain),
    ("", "h", n_("Normalized field"), Q::Plain),
    ("", "waves", n_("By wavelength"), Q::Plain),
    ("", "wavefront", n_("Wavefront"), Q::Plain),
    ("", "zernike", n_("Zernike coefficients"), Q::Plain),
    ("", "coef", n_("Coefficients"), Q::Plain),
    ("", "mtf", n_("MTF"), Q::Plain),
    ("", "geometric_mtf", n_("Geometric MTF"), Q::Plain),
    ("", "cutoff", n_("Cutoff frequency"), Q::Plain),
    ("", "psf", n_("PSF"), Q::Plain),
    ("", "method", n_("Method"), Q::Plain),
    ("", "warnings", n_("Warnings"), Q::Plain),
    ("", "pupil", n_("Pupil sampling"), Q::Plain),
    ("", "max_distortion", n_("Maximum distortion"), Q::In("%")),
    ("grid-distortion", "points", n_("Points of the field grid"), Q::Plain),
    ("encircled", "shape", n_("Shape"), Q::Plain),
    ("encircled", "center", n_("Center"), Q::Length),
    ("encircled", "curves", n_("Curves"), Q::Plain),
    ("encircled", "size", n_("Size"), Q::Length),
    ("encircled", "fraction", n_("Encircled energy"), Q::Plain),
    ("field-curvature", "distortion", n_("Distortion"), Q::In("%")),
    ("", "projection", n_("Ideal image height"), Q::Plain),
    ("focal-shift", "shift", n_("Focal shift"), Q::Length),
    ("focal-shift", "range", n_("Range of the shift"), Q::Length),
    ("focal-shift", "diffraction_depth", n_("Diffraction depth of focus"), Q::Length),
    ("footprint", "semi", n_("Semi-diameter"), Q::Length),
    ("footprint", "aperture", n_("Aperture"), Q::Length),
    ("footprint", "rows", n_("Beam on the surface"), Q::Plain),
    ("footprint", "max_radius", n_("Max radius"), Q::Length),
    ("footprint", "fill", n_("Filled fraction"), Q::Plain),
    ("footprint", "through", n_("Passed fraction"), Q::Plain),
    ("footprint", "clipped", n_("Clipped fraction"), Q::Plain),
    ("gaussian-beam", "m2", n_("M²"), Q::Plain),
    ("gaussian-beam", "input_waist", n_("Input waist radius"), Q::Length),
    ("gaussian-beam", "input_distance", n_("Surface 1 to waist"), Q::Length),
    ("gaussian-beam", "orientation", n_("Orientation"), Q::Plain),
    ("gaussian-beam", "rows", n_("By surface"), Q::Plain),
    ("gaussian-beam", "size", n_("Beam size"), Q::Length),
    ("gaussian-beam", "waist", n_("Waist size"), Q::Length),
    ("gaussian-beam", "position", n_("Waist position"), Q::Length),
    ("gaussian-beam", "divergence", n_("Divergence"), Q::In("rad")),
    ("gaussian-beam", "mixed_size", n_("Beam size (M²)"), Q::Length),
    ("gaussian-beam", "mixed_waist", n_("Waist size (M²)"), Q::Length),
    ("gaussian-beam", "mixed_divergence", n_("Divergence (M²)"), Q::In("rad")),
    ("gaussian-beam", "rayleigh", n_("Rayleigh range"), Q::Length),
    ("gaussian-beam", "profile", n_("Profile"), Q::Length),
    ("grid-distortion", "grid", n_("Grid points"), Q::Plain),
    ("grid-distortion", "real", n_("Real"), Q::Length),
    ("grid-distortion", "ideal", n_("Ideal"), Q::Length),
    ("grid-distortion", "distortion", n_("Distortion"), Q::In("%")),
    ("grid-distortion", "max_at", n_("Field of the maximum"), Q::Plain),
    ("iris-table", "quantity", n_("Quantity"), Q::Plain),
    ("iris-table", "freq", n_("Frequency"), Q::Plain),
    ("iris-table", "freq_unit", n_("Frequency unit"), Q::Plain),
    ("iris-table", "focus", n_("Image position"), Q::Plain),
    ("iris-table", "shift_unit", n_("Unit of the shift"), Q::Plain),
    ("iris-table", "threshold", n_("Usable limit"), Q::Plain),
    ("iris-table", "open", n_("F-number fully open"), Q::Plain),
    ("iris-table", "state", n_("State whose aperture is taken as fully open"), Q::Plain),
    ("iris-table", "open_without_state", n_("F-number without the state"), Q::Plain),
    ("iris-table", "h", n_("Normalized field"), Q::Plain),
    ("iris-table", "field_value", n_("Field"), Q::Plain),
    ("iris-table", "columns", n_("By F-number"), Q::Plain),
    ("iris-table", "f_number", n_("F-number"), Q::Plain),
    ("iris-table", "values", n_("Value"), Q::Plain),
    ("iris-table", "tangential", n_("Tangential"), Q::Plain),
    ("iris-table", "sagittal", n_("Sagittal"), Q::Plain),
    ("iris-table", "usable_percent", n_("Usable field"), Q::In("%")),
    ("iris-table", "shift", n_("Shift of the image surface"), Q::Plain),
    ("iris-table", "best_shift", n_("Best position at the center"), Q::Plain),
    ("iris-table", "focus_movement", n_("Focus movement from fully open"), Q::Plain),
    ("iris-table", "pixel_mtf_um", n_("Pixel size"), Q::In("µm")),
    ("lateral-color", "airy", n_("Airy radius"), Q::Length),
    ("longitudinal", "zones", n_("Pupil height"), Q::Plain),
    ("psf", "axes", n_("Axes"), Q::Plain),
    ("psf", "center", n_("Center"), Q::Length),
    ("psf", "plane", n_("Plane"), Q::Plain),
    ("psf", "sampling", n_("Sampling"), Q::Plain),
    ("psf", "enclosed", n_("Energy in the grid"), Q::Plain),
    ("psf", "peak", n_("Peak"), Q::Plain),
    ("psf", "pixel", n_("Pixel size"), Q::Length),
    ("psf", "phase_step", n_("Largest phase step of the grid"), Q::In("rad")),
    ("ray-fan", "fans", n_("Ray aberration"), Q::Plain),
    ("opd-fan", "fans", n_("OPD"), Q::Plain),
    ("relative-illumination", "relative", n_("Relative illumination"), Q::Plain),
    ("relative-illumination", "effective_fno", n_("Effective F/#"), Q::Plain),
    ("rms", "vs", n_("Against"), Q::Plain),
    ("rms", "reference", n_("Reference"), Q::Plain),
    ("rms", "spot", n_("RMS radius"), Q::Spot),
    ("rms", "spot_x", n_("RMS x"), Q::Spot),
    ("rms", "spot_y", n_("RMS y"), Q::Spot),
    ("rms", "wfe", n_("Wavefront RMS"), Q::In("waves")),
    ("rms", "rms", n_("RMS"), Q::Plain),
    ("seidel", "sum", n_("Sum"), Q::Plain),
    ("seidel", "waves", n_("Wavefront coefficients [waves]"), Q::Plain),
    ("seidel", "transverse", n_("Transverse aberration"), Q::Plain),
    ("seidel", "longitudinal", n_("Longitudinal aberration"), Q::Plain),
    ("seidel", "petzval_radius", n_("Petzval radius"), Q::Length),
    ("seidel", "invariant", n_("Lagrange invariant"), Q::Plain),
    ("seidel", "spha", n_("Spherical aberration"), Q::Length),
    ("seidel", "coma", n_("Coma"), Q::Length),
    ("seidel", "asti", n_("Astigmatism"), Q::Length),
    ("seidel", "fcur", n_("Field curvature"), Q::Length),
    ("seidel", "dist", n_("Distortion"), Q::Length),
    ("seidel", "cla", n_("Axial color"), Q::Length),
    ("seidel", "ctr", n_("Lateral color"), Q::Length),
    ("transmission", "waves", n_("By wavelength"), Q::Plain),
    ("transmission", "total", n_("Transmittance"), Q::Plain),
    ("transmission", "chief_total", n_("Chief ray, up to the surface"), Q::Plain),
    ("transmission", "chief_relative", n_("Chief ray, at the surface"), Q::Plain),
    ("vignetting", "unvignetted", n_("Unvignetted fraction"), Q::Plain),
];

/// 並びの番号を x・y・z で出す、位置・向きの鍵
const XYZ: [&str; 13] = [
    "vertex", "tilt", "center", "axis", "xyz", "k_in", "k_out", "normal", "s_out", "p_out",
    "centroid", "chief", "edge",
];

/// 名前を付けた（解析、鍵）の全部（解析が空の行はどの解析にも使う）
pub fn labelled() -> impl Iterator<Item = (&'static str, &'static str)> {
    LABELS.iter().map(|l| (l.0, l.1))
}

/// 結果の単位と、比べる相手
#[derive(Clone, Copy)]
pub struct Units<'a> {
    /// 解析の名前
    pub cmd: &'a str,
    /// 結果の `unit`
    pub unit: Option<&'a str>,
    /// 比べる相手の名前（相手の値と差を並べた結果。[`lensbench_analysis::compare`]）
    pub with: Option<&'a str>,
}

impl Units<'_> {
    fn find(&self, key: &str) -> Option<&'static (&'static str, &'static str, &'static str, Q)> {
        let hit = |cmd: &str| LABELS.iter().find(|l| l.0 == cmd && l.1 == key);
        hit(self.cmd).or_else(|| hit(""))
    }

    /// 1 つの鍵（中のオブジェクト・番号を含まない）の名前・単位・倍率
    fn one(&self, key: &str) -> (String, String, f64) {
        let Some(&(_, _, name, q)) = self.find(key) else {
            return (key.replace('_', " "), String::new(), 1.0);
        };
        let (unit, k) = match (q, self.unit) {
            (Q::Spot, Some("mm")) => ("µm", 1e3),
            (Q::Spot, Some("waves")) => (tr("waves"), 1.0),
            (Q::Spot | Q::Length, Some(u)) if UNITS.contains(&u) => (u, 1.0),
            (Q::In(u), _) => (u, 1.0),
            _ => ("", 1.0),
        };
        (tr(name).to_string(), unit.to_string(), k)
    }

    /// 列か項目の鍵（[`super::tables`] の表の列。`front_center.position`・`vertex[1]` も）の見出しと倍率。
    /// 比べる相手の値・差の鍵は、もとの鍵の名前に相手の名前・Δ を添える
    pub fn column(&self, key: &str) -> (String, f64) {
        if let (Some(w), Some((base, diff))) =
            (self.with, lensbench_analysis::compare::split_key(key))
        {
            let (name, k) = self.column(base);
            let name = if diff {
                format!("Δ {name}")
            } else {
                format!("{name} — {w}")
            };
            return (name, k);
        }
        let mut name = String::new();
        let mut last = (String::new(), 1.0);
        for part in key.split('.') {
            let (base, at) = part.split_at(part.find('[').unwrap_or(part.len()));
            let (n, unit, k) = self.one(match part {
                "surfaces" => COUNT,
                _ => base,
            });
            if !name.is_empty() {
                name.push_str(" · ");
            }
            name.push_str(&n);
            match at {
                "" => {}
                "[1]" if XYZ.contains(&base) => name.push_str(" x"),
                "[2]" if XYZ.contains(&base) => name.push_str(" y"),
                "[3]" if XYZ.contains(&base) => name.push_str(" z"),
                _ => {
                    name.push(' ');
                    name.push_str(&at.replace("][", ",").replace(['[', ']'], ""));
                }
            }
            // 中のオブジェクトの値に単位が無ければ、外の鍵の単位（基点の物体側・像側）
            if !unit.is_empty() || k != 1.0 {
                last = (unit, k);
            }
        }
        if last.0.is_empty() {
            (name, last.1)
        } else {
            (format!("{name} [{}]", last.0), last.1)
        }
    }

    /// 表の題（結果の中の場所 `cardinal[1].focal` の名前。一番上は空）
    pub fn title(&self, path: &str) -> String {
        let part = |p: &str| {
            let (base, at) = p.split_at(p.find('[').unwrap_or(p.len()));
            let n = self.one(base).0;
            let at = at.replace("][", ",").replace(['[', ']'], "");
            if at.is_empty() {
                n
            } else {
                format!("{n} {at}")
            }
        };
        let parts: Vec<String> = path
            .split('.')
            .filter(|p| !p.is_empty())
            .map(part)
            .collect();
        parts.join(" · ")
    }
}
