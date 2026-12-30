//! 同梱の解析の一覧: 表示名・群・説明・視野と波長を選べるか。計算の側の一覧（serve の `analyses`）とは別に、
//! 画面で見せる名前と並びだけを持つ。拡張の解析は画面の側が足す。文字は訳の鍵（英語。表示は [`crate::i18n::tr`] で）

use crate::i18n::{n_, tr};

/// 解析の種類（serve の analyze の cmd）、表示名、視野・波長を選べるか
pub const ANALYSES: &[(&str, &str, bool)] = &[
    ("spot", n_("Spot"), true),
    ("mtf", n_("Diffraction MTF"), true),
    ("wavefront", n_("Wavefront Map"), true),
    ("zernike", n_("Zernike coefficients"), true),
    ("zernike-field", n_("Zernike coefficients vs field"), false),
    ("full-field-aberration", n_("Full-field aberration"), false),
    ("rms", "RMS", true),
    ("rms-map", n_("RMS field map"), false),
    ("psf", n_("Diffraction PSF"), true),
    ("color-psf", n_("Point images in color"), false),
    ("color-focus", n_("Through-focus section in color"), false),
    ("bokeh", n_("Bokeh"), false),
    ("camera-correction", n_("After in-camera correction"), false),
    ("geo-mtf", n_("Geometric MTF"), true),
    ("huygens-mtf", "Huygens MTF", true),
    ("mtf-field", n_("MTF vs field"), false),
    ("mtf-focus", n_("Through-focus MTF"), true),
    ("encircled", n_("Encircled energy"), true),
    ("line-spread", n_("Line / edge spread"), true),
    ("mtf-map", n_("MTF map"), false),
    ("iris-table", n_("Performance for each F-number"), false),
    ("surface-mtf", n_("Surface MTF"), false),
    ("interference", n_("Two-beam fringes"), true),
    ("irradiance", n_("Irradiance distribution"), false),
    ("pop", n_("Simple POP"), true),
    ("pop-beam", n_("POP through the system"), false),
    ("image-sim", n_("Image simulation"), false),
    ("rays", n_("Ray table"), false),
    ("coatings", n_("Coating interfaces"), false),
    ("info", n_("System data"), false),
    ("elements", n_("Element mode"), false),
    ("ghost", n_("Ghosts"), false),
    ("nsc", n_("Non-sequential trace"), false),
    ("pst", n_("Stray light PST"), false),
    ("mech-check", n_("Mechanical vignetting"), false),
    ("bom", n_("Parts list"), false),
    ("power-budget", n_("Power budget"), false),
    ("ray-fan", n_("Ray fan"), true),
    ("opd-fan", n_("OPD fan"), true),
    ("pupil-fan", n_("Pupil aberration fan"), true),
    ("field-curvature", n_("Field curvature / distortion"), false),
    ("longitudinal", n_("Longitudinal aberration"), false),
    ("lateral-color", n_("Lateral color"), false),
    ("focal-shift", n_("Chromatic focal shift"), false),
    ("grid-distortion", n_("Grid distortion"), false),
    ("seidel", n_("Seidel coefficients"), false),
    ("footprint", n_("Footprint diagram"), true),
    ("relative-illumination", n_("Relative illumination"), false),
    ("vignetting", n_("Vignetting plot"), false),
    ("gaussian-beam", n_("Paraxial Gaussian beam"), false),
    ("fiber-coupling", n_("Single-mode fiber coupling"), false),
    ("coating-curve", n_("Coating curves"), false),
    ("surface-map", n_("Surface map"), false),
    ("surface-section", n_("Surface cross section"), false),
    ("sag-table", n_("Sag table"), false),
    ("pol-pupil-map", n_("Polarization pupil map"), false),
    ("transmission", n_("Transmission"), false),
    ("transmission-fan", n_("Transmission fan"), false),
    ("pol-phase", n_("Polarization phase aberration"), false),
    ("pol-ray-trace", n_("Polarization ray trace"), false),
    ("cardinal", n_("Cardinal points"), false),
    (
        "dispersion",
        n_("Dispersion (group delay, GDD, TOD)"),
        false,
    ),
    (
        "curvature-centers",
        n_("Apparent centres of curvature"),
        false,
    ),
    ("prescription", n_("Prescription data"), false),
    ("surface-data", n_("Surface data"), false),
    ("universal-plot", n_("Universal plot"), false),
    ("system-summary", n_("System summary"), false),
    ("state-compare", n_("State comparison"), false),
    ("motion-curve", n_("Performance along a motion"), false),
    ("motion-check", n_("Check along a motion"), false),
    ("cam-table", n_("Cam table"), false),
];

/// cmd の同梱の解析（[`ANALYSES`] の 1 行）
pub fn find(cmd: &str) -> Option<(&'static str, &'static str, bool)> {
    ANALYSES.iter().find(|a| a.0 == cmd).copied()
}

/// 像面で決まり、途中の面に置いた像面（設定 `image_at`）で計算できる同梱の解析（登録簿の `at_image` と同じ）
const AT_IMAGE: &[&str] = &[
    "spot",
    "wavefront",
    "zernike",
    "zernike-field",
    "full-field-aberration",
    "mtf",
    "mtf-focus",
    "mtf-field",
    "mtf-map",
    "geo-mtf",
    "huygens-mtf",
    "surface-mtf",
    "psf",
    "color-psf",
    "color-focus",
    "encircled",
    "line-spread",
    "rms",
    "rms-map",
    "bokeh",
    "ray-fan",
    "opd-fan",
    "field-curvature",
    "longitudinal",
    "lateral-color",
    "focal-shift",
    "grid-distortion",
    "relative-illumination",
    "irradiance",
    "image-sim",
    "fiber-coupling",
];

/// 視野の単位で大きさを書く設定（登録簿の `field_sizes` と同じ）。像で視野を決めた系では、途中の面の評価と一緒に使えない
const FIELD_SIZES: &[(&str, &[&str])] = &[
    ("rms-map", &["width_x", "width_y"]),
    ("mtf-map", &["width_x", "width_y"]),
    ("full-field-aberration", &["half_x", "half_y"]),
    ("image-sim", &["field_height"]),
];

/// 同梱の解析 cmd が、途中の面に置いた像面で計算できるか
pub fn at_image(cmd: &str) -> bool {
    AT_IMAGE.contains(&cmd)
}

/// 解析 cmd の、視野の単位で大きさを書く設定
pub fn field_sizes(cmd: &str) -> &'static [&'static str] {
    FIELD_SIZES.iter().find(|x| x.0 == cmd).map_or(&[], |x| x.1)
}

/// 解析の説明（ツールチップ、日本語。表示は tr で）。無ければ None
pub fn help(cmd: &str) -> Option<&'static str> {
    Some(match cmd {
        "spot" => "Spot diagram: ray positions on the image and RMS/GEO radius",
        "mtf" => "Diffraction MTF: modulation per frequency (tangential/sagittal), from the pupil autocorrelation",
        "wavefront" => "Wavefront: OPD map referenced to the chief ray, with P-V and RMS [waves]",
        "zernike" => "Zernike coefficients [waves] (fit of the wavefront)",
        "zernike-field" => "Zernike coefficients versus field: the wavefront fit at field points along an axis",
        "curvature-centers" => "Apparent centres of curvature and vertices of each surface seen from the front and from the back",
        "dispersion" => "Dispersion of one ray: phase and group path, group delay, GDD and TOD, by segment and against another beam",
        "cardinal" => "Cardinal points: focal, principal and nodal planes and focal lengths of the paraxial system",
        "prescription" => "Prescription data: system data, surface table, edge thicknesses, indices, global coordinates, element masses, F-numbers and cardinal points",
        "surface-data" => "Surface data: thickness, edge thickness, index, and surface and element powers of one surface",
        "rms" => "RMS (spot radius, wavefront, approximate Strehl) versus field, focus or wavelength",
        "psf" => "Diffraction PSF: DFT of the pupil function, normalized to the aberration-free peak",
        "color-psf" => "Point images in color: the point images of the wavelengths overlaid in their colors, per field (color fringes)",
        "color-focus" => "Through-focus section in color: the light before and behind the image overlaid in the colors of the wavelengths (axial color)",
        "camera-correction" => "After in-camera correction: MTF, image height, remaining lateral color and noise versus field, with the distortion, lateral color and light falloff corrected as a camera does",
        "bokeh" => "Bokeh: images of out-of-focus points in front of and behind the subject, over the field (vignetting, bright rims, colored edges)",
        "geo-mtf" => "Geometric MTF: MTF from the ray position distribution",
        "huygens-mtf" => "Huygens MTF: Fourier transform of the Huygens PSF (frequencies on the image surface)",
        "mtf-field" => "Field MTF: MTF versus normalized field 0–1 (per frequency)",
        "mtf-focus" => "Through-focus MTF: MTF as the image plane shifts",
        "encircled" => "Encircled energy: fraction of the light within a circle, strip or square versus its size (diffraction or geometric)",
        "line-spread" => "Line and edge spread: the light integrated along one direction, in x and y (diffraction or geometric)",
        "mtf-map" => "MTF map: MTF on a grid of fields in x and y (diffraction, Huygens or geometric)",
        "iris-table" => "Performance for each F-number: MTF, RMS spot or relative illumination against F-number and field, with the usable field and the focus movement",
        "surface-mtf" => "Surface MTF: the two-dimensional OTF against the frequencies in x and y (from the FFT or Huygens PSF)",
        "rms-map" => "RMS field map: RMS spot radius, wavefront and Strehl ratio on a grid of fields in x and y",
        "full-field-aberration" => "Full-field aberration: Zernike defocus, astigmatism, coma or one term on a grid of fields in x and y",
        "interference" => "Two-beam fringes: overlap of two states",
        "irradiance" => "Irradiance distribution: a map on the image surface or the camera from the light source's power [W/mm²], by rays or with diffraction",
        "pop" => "Simple POP: irradiance of a field built from rays and propagated",
        "pop-beam" => "POP through the system: a beam propagated surface by surface (Gaussian, top hat or from rays)",
        "image-sim" => "Image simulation: a source image through the diffraction PSF, distortion and relative illumination",
        "rays" => "Ray table: intersections, directions and optical path per surface",
        "coatings" => "Coating boundaries: every boundary (coating, media) and how it is handled",
        "info" => "System data: focal length, F-number, pupils, image height, etc.",
        "elements" => "Lens mode: the system split into lenses, mirrors, coordinate breaks and air gaps",
        "ghost" => "Ghosts: paraxial focus, blur at the image and intensity ratio of double bounces",
        "nsc" => "Non-sequential trace: detector irradiance and power by ray path (reflections, ghosts) with the energy budget",
        "pst" => "Stray light: point source transmittance (PST) by source angle, with the paths that bring the light",
        "mech-check" => "Mechanical vignetting: share of rays outside the mechanical apertures",
        "bom" => "Parts list: the parts placed in the project with their makers, part numbers, counts and places",
        "power-budget" => "Power budget: the power of the project's light sources through each beam, block by block, to the sensor",
        "ray-fan" => "Ray fan: transverse ray error versus pupil coordinate (tangential and sagittal) per field and wavelength",
        "opd-fan" => "OPD fan: optical path difference [waves] versus pupil coordinate (tangential and sagittal)",
        "pupil-fan" => "Pupil aberration fan: where real rays aimed at the paraxial entrance pupil cross the stop, against the paraxial point [% of the stop radius]",
        "field-curvature" => "Field curvature and distortion: tangential and sagittal focus and distortion % versus field",
        "longitudinal" => "Longitudinal aberration: where on-axis rays cross the axis versus pupil height",
        "lateral-color" => "Lateral color: chief ray height of each wavelength minus the primary wavelength versus field",
        "focal-shift" => "Chromatic focal shift: paraxial focus versus wavelength relative to the primary wavelength",
        "grid-distortion" => "Grid distortion: real chief ray points of a field grid against the ideal grid",
        "seidel" => "Seidel coefficients: third-order aberration sums and first-order color per surface",
        "footprint" => "Footprint diagram: where the beam of each field crosses a surface, against its aperture",
        "relative-illumination" => "Relative illumination: image irradiance versus field relative to the axis",
        "vignetting" => "Vignetting plot: fraction of unvignetted rays versus field",
        "gaussian-beam" => "Paraxial Gaussian beam: beam size, waist, divergence and Rayleigh range after each surface",
        "fiber-coupling" => "Single-mode fiber coupling: efficiency from a source fiber at an object point into a receiver fiber at an image point",
        "coating-curve" => "Coating curves: reflectance, transmittance, absorption, diattenuation, phase and retardance of a surface versus angle or wavelength",
        "surface-map" => "Surface map: sag, curvature, slope, phase or phase slope of a surface on a grid across its clear aperture",
        "surface-section" => "Surface cross section: sag, curvature, slope, phase or phase slope of a surface along a line through the vertex",
        "sag-table" => "Sag table: sag, best-fit sphere, depth to remove and slopes of a surface along y",
        "universal-plot" => "Universal plot: a merit function term against one or two system parameters",
        "system-summary" => "System summary graphic: the key numbers of the system and the layout in one figure",
        "motion-curve" => "Performance along a motion: focal length, F-number, RMS spot, MTF, distortion, illumination and chief ray angle against the zoom or focus position, with the worst position",
        "motion-check" => "Check along a motion: clearances, collisions of mechanical parts, travel ranges and cam curves (turning back, jumps) from one end to the other",
        "cam-table" => "Cam table: the values of a zoom or focus motion and the travel of each group at equal steps of the cam angle, to write as CSV or Excel",
        "state-compare" => "State comparison: the focal length, F-number, total track and RMS spot of every state side by side",
        "pol-pupil-map" => "Polarization pupil map: the polarization ellipse of the field after a surface across the pupil",
        "transmission" => "Transmission: integrated transmission of each field and wavelength, and the chief ray's surface by surface",
        "transmission-fan" => "Transmission fans: transmitted intensity across the tangential and sagittal pupil fans",
        "pol-phase" => "Polarization phase aberration: phase of Ex and Ey at the image across the pupil fans, relative to the chief ray",
        "pol-ray-trace" => "Polarization ray trace: the field, s and p vectors and coating coefficients of one ray at each surface",
        _ => return None,
    })
}

/// 一覧の 1 群: 群の名前と、解析（cmd・表示名）
pub type Group = (&'static str, Vec<(&'static str, &'static str)>);

/// 解析 all（cmd・表示名）を群に分けた一覧。q を打っていれば、cmd・名前（英語と今の言語）・説明に q を含むものだけ。
/// 名前に合うもの（cmd がそのままの字なら先頭）を、説明にだけ合うものより前に並べる（群も、群の中も）
pub fn grouped(all: &[(&'static str, &'static str)], q: &str) -> Vec<Group> {
    let q = q.trim().to_lowercase();
    let hit = |cmd: &str, label: &'static str| {
        let has = |t: &str| t.to_lowercase().contains(&q);
        q.is_empty() || by_name(cmd, label, &q) || help(cmd).is_some_and(|h| has(tr(h)))
    };
    let rank = |a: &(&str, &'static str)| (a.0 != q, !by_name(a.0, a.1, &q));
    let mut out: Vec<Group> = (GROUPS.iter())
        .map(|g| {
            let of = all.iter().filter(|a| group(a.0) == *g && hit(a.0, a.1));
            (*g, of.copied().collect())
        })
        .filter(|g: &Group| !g.1.is_empty())
        .collect();
    if !q.is_empty() {
        for g in &mut out {
            g.1.sort_by_key(rank);
        }
        out.sort_by_key(|g| rank(&g.1[0]));
    }
    out
}

/// cmd か名前に q（小文字）を含む
fn by_name(cmd: &str, label: &'static str, q: &str) -> bool {
    [cmd, label, tr(label)]
        .iter()
        .any(|t| t.to_lowercase().contains(q))
}

/// 解析の群の並び
pub const GROUPS: &[&str] = &[
    n_("Image quality"),
    n_("MTF / PSF"),
    n_("Aberrations"),
    n_("Interference / propagation"),
    n_("Tables / system"),
    n_("Extra analyses"),
];

/// 解析の群（一覧の見出し、日本語。表示は tr で）。拡張の解析は「追加の解析」
pub fn group(cmd: &str) -> &'static str {
    match cmd {
        "spot"
        | "wavefront"
        | "zernike"
        | "zernike-field"
        | "full-field-aberration"
        | "rms"
        | "rms-map"
        | "footprint"
        | "relative-illumination"
        | "vignetting" => "Image quality",
        "mtf" | "geo-mtf" | "huygens-mtf" | "mtf-field" | "mtf-focus" | "mtf-map"
        | "iris-table" | "surface-mtf" | "psf" | "color-psf" | "color-focus" | "bokeh"
        | "camera-correction" | "image-sim" | "encircled" | "line-spread" => "MTF / PSF",
        "interference" | "irradiance" | "pop" | "pop-beam" | "gaussian-beam" | "fiber-coupling"
        | "nsc" | "pst" => "Interference / propagation",
        "ray-fan" | "opd-fan" | "pupil-fan" | "field-curvature" | "longitudinal"
        | "lateral-color" | "focal-shift" | "grid-distortion" | "seidel" => "Aberrations",
        "rays" | "coatings" | "coating-curve" | "info" | "elements" | "cardinal" | "dispersion"
        | "curvature-centers" | "prescription" | "surface-data" | "ghost" | "mech-check"
        | "bom" | "power-budget" | "surface-map" | "surface-section" | "sag-table"
        | "pol-pupil-map" | "transmission" | "transmission-fan" | "pol-phase" | "pol-ray-trace"
        | "universal-plot" | "system-summary" | "state-compare" | "motion-curve"
        | "motion-check" | "cam-table" => "Tables / system",
        _ => "Extra analyses",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 群は決まった順に、どの解析も 1 度だけ並ぶ。打つと群をまたいで絞り、名前に合う行が先頭になる
    #[test]
    fn the_list_is_grouped_and_filtered() {
        let list: Vec<_> = ANALYSES.iter().map(|a| (a.0, a.1)).collect();
        let grouped = |q| grouped(&list, q);
        let all = grouped("");
        let names: Vec<_> = all.iter().map(|g| g.0).collect();
        assert_eq!(names, &GROUPS[..GROUPS.len() - 1]);
        assert_eq!(all.iter().map(|g| g.1.len()).sum::<usize>(), ANALYSES.len());
        let hit = grouped(" Fan");
        assert!(hit.len() > 1, "{hit:?}");
        // 「coma」は名前には無く、説明にある
        assert!(!grouped("coma").is_empty());
        assert!(grouped("no such analysis").is_empty());
        // 「PSF」は、前に並ぶ解析の説明にもある
        for (q, cmd) in [
            ("polarization ray", "pol-ray-trace"),
            ("PSF", "psf"),
            ("mtf", "mtf"),
        ] {
            assert_eq!(grouped(q)[0].1[0].0, cmd, "{q}");
        }
    }
}
