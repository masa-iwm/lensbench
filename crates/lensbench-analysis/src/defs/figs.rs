//! 同梱の解析の図の記述（[`crate::figure`]）: 折れ線の図（MTF の系統・包囲エネルギー・線像・収差図・RMS・照度・
//! ガウスビーム・膜の特性）。各解析の [`crate::Analysis::figure`] がここを呼ぶ。GUI・レポート・CLI の `--plot` は
//! どれもこの記述から描くので、図を変えるときはここだけを直す。

use super::beam::GaussParams;
use super::{
    CoatCurveOut, CoatVs, EncircledOut, EnergyShapeSel, FanOut, FieldCurvOut, GaussOut, LatOut,
    LineSpreadOut, LongOut, MtfDiffLimit, MtfFieldOut, MtfFocusOut, MtfRow, OtfType, PhaseUnit,
    RelIllumOut, RmsOut, RmsVs, ShiftOut, SpotOut, VignettingOut, ZernikeFieldOut,
};
use crate::figure::{
    distinct, sig, Axis, Cursor, Figure, FigureCx, Key, Panel, Row, Rule, Series, Stroke, Text,
    Tone, View,
};
use lensbench_core::system::FieldKind;

/// 長さの単位 mm（とレンズ単位）は µm で見せる（像の点の大きさ・RMS スポット）
pub(super) fn micro(unit: &str) -> (f64, String) {
    if matches!(unit, "mm" | "lens") {
        (1e3, "µm".into())
    } else {
        (1.0, unit.to_string())
    }
}

/// OTF の値の種類の縦軸: (名前, 下限, 上限)
pub(super) fn otf_axis(part: OtfType, unit: Option<PhaseUnit>) -> (Text, f64, f64) {
    match part {
        OtfType::Modulus => (Text::raw("MTF"), 0.0, 1.0),
        OtfType::Real => (Text::new("OTF real part"), -1.0, 1.0),
        OtfType::Imaginary => (Text::new("OTF imaginary part"), -1.0, 1.0),
        OtfType::Phase if unit == Some(PhaseUnit::Deg) => {
            (Text::new("OTF phase [deg]"), -180.0, 180.0)
        }
        OtfType::Phase => (
            Text::new("OTF phase [rad]"),
            -std::f64::consts::PI,
            std::f64::consts::PI,
        ),
        OtfType::Square => (Text::new("Square-wave MTF"), 0.0, 1.0),
    }
}

/// 子午（実線）・球欠（破線）の見本
fn ts_keys() -> Vec<Key> {
    vec![
        Key::stroke(Stroke::Solid, Text::new("tangential")),
        Key::stroke(Stroke::Dashed, Text::new("sagittal")),
    ]
}

/// 波長の色の見本
pub(super) fn wave_keys(fx: &FigureCx, waves: &[usize]) -> Vec<Key> {
    waves
        .iter()
        .map(|&w| Key::tone(Tone::Wave(w), fx.wave_name(w)))
        .collect()
}

/// 1 本の線と、その凡例を出さない破線の組（子午・球欠）
fn ts_pair(t_name: Text, s_name: Text, tone: Tone, x: &[f64], t: &[f64], s: &[f64]) -> [Series; 2] {
    [
        Series::xy(t_name, tone, x, t),
        Series::xy(s_name, tone, x, s).stroke(Stroke::Dashed),
    ]
}

// ------------------------------------------------------------------------------------- MTF

/// 回折 MTF・Huygens MTF・幾何 MTF: 視野ごとに色、子午は実線・球欠は破線。回折限界は弱い色。
/// 波長ごとの値（[`MtfRow::waves`]）があれば視野ごとにグラフを分け、多色を文字の色、各波長を波長の色で描く
#[allow(clippy::too_many_arguments)]
pub(super) fn mtf(
    title: Text,
    rows: &[MtfRow],
    unit: &str,
    part: OtfType,
    phase_unit: Option<PhaseUnit>,
    dl: Option<&MtfDiffLimit>,
    nyquist: Option<[f64; 2]>,
    warnings: &[String],
    fx: &FigureCx,
) -> Option<Figure> {
    if rows.is_empty() {
        return None;
    }
    let (yl, lo, hi) = otf_axis(part, phase_unit);
    let mut base = Panel::new(
        Axis::new(Text::with("Spatial frequency [{}]", &[&unit]))
            .unit(unit)
            .include(&[0.0]),
        Axis::new(yl).include(&[lo, hi]),
    );
    if let Some(d) = dl {
        base.series.extend(ts_pair(
            Text::new("Diffraction limit tangential"),
            Text::new("Diffraction limit sagittal"),
            Tone::Ref,
            &d.freqs,
            &d.tangential,
            &d.sagittal,
        ));
    }
    let mut key = ts_keys();
    let mut panels: Vec<Panel> = if rows.iter().any(|r| r.waves.is_some()) {
        key.push(Key::tone(Tone::Ink, Text::new("Polychromatic")));
        let waves = rows.iter().flat_map(|r| r.waves.iter().flatten());
        key.extend(wave_keys(fx, &distinct(waves.map(|w| w.wave))));
        rows.iter().map(|r| mtf_by_wave(&base, r, fx)).collect()
    } else {
        for f in distinct(rows.iter().map(|r| r.field)) {
            key.push(Key::tone(Tone::Field(f), fx.field_name(f)));
        }
        for r in rows {
            base.series.extend(ts_pair(
                Text::with("Field {} tangential", &[&r.field]),
                Text::with("Field {} sagittal", &[&r.field]),
                Tone::Field(r.field),
                &r.freqs,
                &r.tangential,
                &r.sagittal,
            ));
        }
        vec![base]
    };
    if dl.is_some() {
        key.push(Key::tone(Tone::Ref, Text::new("Diffraction limit")));
    }
    // 像面の検出器のセンサのナイキスト周波数（描いた周波数の範囲の中だけ。x と y の画素が違えば 2 本）
    if let Some(n) = nyquist {
        let top = rows
            .iter()
            .flat_map(|r| r.freqs.iter().copied())
            .filter(|f| f.is_finite())
            .fold(0.0_f64, f64::max);
        // x と y の画素が違えば 2 本（凡例で x・y を書き分ける）
        let lines: Vec<(f64, &str)> = if n[1] != n[0] {
            vec![(n[0], "x"), (n[1], "y")]
        } else {
            vec![(n[0], "")]
        };
        let lines: Vec<(f64, &str)> = lines
            .into_iter()
            .filter(|&(f, _)| f > 0.0 && f <= top)
            .collect();
        for p in &mut panels {
            p.rules.extend(lines.iter().map(|&(at, _)| Rule {
                vertical: true,
                at,
                tone: Tone::Ink,
                stroke: Stroke::Dotted,
            }));
        }
        if !lines.is_empty() {
            let vals: Vec<String> = lines
                .iter()
                .map(|&(f, ax)| {
                    if ax.is_empty() {
                        sig(f, 4)
                    } else {
                        format!("{ax} {}", sig(f, 4))
                    }
                })
                .collect();
            key.push(Key::stroke(
                Stroke::Dotted,
                Text::of(
                    "Sensor Nyquist {} {}",
                    vec![vals.join(", ").into(), unit.to_string().into()],
                ),
            ));
        }
    }
    let v = View {
        columns: panels.len().min(3),
        panels,
        key,
        ..Default::default()
    };
    Some(Figure::new(title, fx, vec![v]).warnings(warnings))
}

/// 1 視野の多色と波長ごとの MTF のグラフ（base は軸と回折限界の線）
fn mtf_by_wave(base: &Panel, r: &MtfRow, fx: &FigureCx) -> Panel {
    let mut p = Panel {
        title: Some(fx.field_name(r.field)),
        ..base.clone()
    };
    for w in r.waves.iter().flatten() {
        // 名前は番号で（比べる相手の線を波長の番号で合わせる）
        p.series.extend(ts_pair(
            Text::with("Wavelength {} tangential", &[&w.wave]),
            Text::with("Wavelength {} sagittal", &[&w.wave]),
            Tone::Wave(w.wave),
            &r.freqs,
            &w.tangential,
            &w.sagittal,
        ));
    }
    p.series.extend(ts_pair(
        Text::new("Polychromatic tangential"),
        Text::new("Polychromatic sagittal"),
        Tone::Ink,
        &r.freqs,
        &r.tangential,
        &r.sagittal,
    ));
    p
}

/// フィールド MTF: 周波数ごとに色、子午は実線・球欠は破線。横軸は正規化視野
pub(super) fn mtf_field(v: &MtfFieldOut, fx: &FigureCx) -> Option<Figure> {
    if v.field_mtf.is_empty() {
        return None;
    }
    let (yl, lo, hi) = otf_axis(v.part, v.phase_unit);
    let mut p = Panel::new(
        Axis::new(Text::new("Field (normalized)")),
        Axis::new(yl).include(&[lo, hi]),
    );
    for (i, fr) in distinct(v.field_mtf.iter().map(|r| r.freq))
        .into_iter()
        .enumerate()
    {
        let rows: Vec<_> = v.field_mtf.iter().filter(|r| r.freq == fr).collect();
        let x: Vec<f64> = rows.iter().map(|r| r.h).collect();
        let t: Vec<f64> = rows.iter().map(|r| r.tangential).collect();
        let s: Vec<f64> = rows.iter().map(|r| r.sagittal).collect();
        let f = sig(fr, 3);
        p.series.extend(ts_pair(
            Text::with("{} {} tangential", &[&f, &v.unit]),
            Text::with("{} {} sagittal", &[&f, &v.unit]),
            Tone::Index(i),
            &x,
            &t,
            &s,
        ));
    }
    Some(
        Figure::new(Text::new("FFT MTF vs. field"), fx, vec![View::single(p)])
            .warnings(&v.warnings),
    )
}

/// スルーフォーカス MTF: 周波数ごとの見方、視野ごとに色、子午は実線・球欠は破線
pub(super) fn mtf_focus(v: &MtfFocusOut, fx: &FigureCx) -> Option<Figure> {
    if v.through_focus.is_empty() {
        return None;
    }
    let (yl, lo, hi) = otf_axis(v.part, v.phase_unit);
    let views = distinct(v.through_focus.iter().map(|r| r.freq))
        .into_iter()
        .map(|fr| {
            let mut p = Panel::new(
                Axis::new(Text::new("Image plane shift [lens units]")),
                Axis::new(yl.clone()).include(&[lo, hi]),
            );
            let rows: Vec<_> = v.through_focus.iter().filter(|r| r.freq == fr).collect();
            for f in distinct(rows.iter().map(|r| r.field)) {
                let rf: Vec<_> = rows.iter().filter(|r| r.field == f).collect();
                let x: Vec<f64> = rf.iter().map(|r| r.dz).collect();
                let t: Vec<f64> = rf.iter().map(|r| r.tangential).collect();
                let s: Vec<f64> = rf.iter().map(|r| r.sagittal).collect();
                p.series.extend(ts_pair(
                    Text::with("Field {} tangential", &[&f]),
                    Text::with("Field {} sagittal", &[&f]),
                    Tone::Field(f),
                    &x,
                    &t,
                    &s,
                ));
            }
            View {
                label: Text::raw(format!("{} {}", sig(fr, 3), v.unit)),
                ..View::single(p)
            }
        })
        .collect();
    Some(Figure::new(Text::new("Through-focus MTF"), fx, views).warnings(&v.warnings))
}

// ------------------------------------------------------------------------------------- RMS

/// RMS の量の見方: (札, 縦軸, 値, 倍率)
type Quantity = (Text, Text, fn(&super::RmsRow) -> f64, f64);

/// RMS の掃引: 量（スポット・波面・Strehl）ごとの見方、視野ごとに色
pub(super) fn rms(v: &RmsOut, fx: &FigureCx) -> Option<Figure> {
    if v.rms.is_empty() {
        return None;
    }
    let xl = match v.vs {
        RmsVs::Focus => Text::new("Image plane shift [lens units]"),
        RmsVs::Wavelength => Text::new("Wavelengths [µm]"),
        RmsVs::Field => Text::new("Field (normalized)"),
    };
    let x = |r: &super::RmsRow| {
        match v.vs {
            RmsVs::Focus => r.dz,
            RmsVs::Wavelength => r.wavelength,
            RmsVs::Field => r.h,
        }
        .unwrap_or(f64::NAN)
    };
    let (k, _) = micro(&v.unit);
    let spot = if k != 1.0 {
        Text::new("RMS spot [µm]")
    } else {
        Text::new("RMS spot")
    };
    let qs: [Quantity; 3] = [
        (Text::new("Spot"), spot, |r| r.spot, k),
        (
            Text::new("Wavefront"),
            Text::new("RMS wavefront [waves]"),
            |r| r.wfe,
            1.0,
        ),
        (Text::raw("Strehl"), Text::raw("Strehl"), |r| r.strehl, 1.0),
    ];
    let fields = distinct(v.rms.iter().map(|r| r.field.unwrap_or(0)));
    let views = qs
        .into_iter()
        .map(|(label, yl, get, k)| {
            let mut p = Panel::new(Axis::new(xl.clone()), Axis::new(yl).include(&[0.0]));
            for &f in &fields {
                let pts = v
                    .rms
                    .iter()
                    .filter(|r| r.field.unwrap_or(0) == f)
                    .map(|r| [x(r), get(r) * k])
                    .collect();
                let name = if f > 0 {
                    fx.field_name(f)
                } else {
                    Text::raw("RMS")
                };
                p.series.push(Series::new(name, Tone::Field(f.max(1)), pts));
            }
            View {
                label,
                ..View::single(p)
            }
        })
        .collect();
    Some(Figure::new(Text::new("RMS"), fx, views).warnings(&v.warnings))
}

// ------------------------------------------------------------------------------- 包囲エネルギー

/// 包囲エネルギー: 視野ごとの割合と回折限界の破線
pub(super) fn encircled(v: &EncircledOut, fx: &FigureCx) -> Option<Figure> {
    if v.curves.is_empty() {
        return None;
    }
    let (k, unit) = micro(&v.unit);
    let xl = match v.shape {
        EnergyShapeSel::Circle => Text::with("Radius [{}]", &[&unit]),
        _ => Text::with("Half width [{}]", &[&unit]),
    };
    let mut p = Panel::new(
        Axis::new(xl).unit(&unit).include(&[0.0]),
        Axis::new(Text::new("Fraction of enclosed energy")).include(&[0.0, 1.0]),
    );
    for c in &v.curves {
        let x: Vec<f64> = c.size.iter().map(|r| r * k).collect();
        p.series.push(Series::xy(
            Text::with("Field {}", &[&c.field]),
            Tone::Field(c.field),
            &x,
            &c.fraction,
        ));
        if let Some(d) = &c.diff_limit {
            p.series.push(
                Series::xy(
                    Text::with("Diffraction limit (field {})", &[&c.field]),
                    Tone::Field(c.field),
                    &x,
                    d,
                )
                .stroke(Stroke::Dashed),
            );
        }
    }
    Some(
        Figure::new(Text::new("Encircled energy"), fx, vec![View::single(p)]).warnings(&v.warnings),
    )
}

/// 線像・縁像: 上に線像（各視野の最大を 1）、下に縁像。x は実線、y は破線
pub(super) fn line_spread(v: &LineSpreadOut, fx: &FigureCx) -> Option<Figure> {
    if v.rows.is_empty() {
        return None;
    }
    let (k, unit) = micro(&v.unit);
    let rel = |l: &[f64]| -> Vec<f64> {
        let top = l
            .iter()
            .copied()
            .filter(|x| x.is_finite())
            .fold(0.0, f64::max);
        l.iter()
            .map(|x| if top > 0.0 { x / top } else { f64::NAN })
            .collect()
    };
    let panels = [
        Text::new("Line spread (relative)"),
        Text::new("Edge spread"),
    ]
    .into_iter()
    .enumerate()
    .map(|(what, yl)| {
        let mut p = Panel::new(
            Axis::new(Text::with("Position [{}]", &[&unit])).unit(&unit),
            Axis::new(yl).include(&[0.0, 1.0]),
        );
        for r in &v.rows {
            let x: Vec<f64> = r.position.iter().map(|u| u * k).collect();
            let (ax, ay) = if what == 0 {
                (rel(&r.lsf_x), rel(&r.lsf_y))
            } else {
                (r.esf_x.clone(), r.esf_y.clone())
            };
            p.series.push(Series::xy(
                Text::with("Field {} {}", &[&r.field, &"x"]),
                Tone::Field(r.field),
                &x,
                &ax,
            ));
            p.series.push(
                Series::xy(
                    Text::with("Field {} {}", &[&r.field, &"y"]),
                    Tone::Field(r.field),
                    &x,
                    &ay,
                )
                .stroke(Stroke::Dashed),
            );
        }
        p
    })
    .collect();
    let view = View {
        columns: 1,
        panels,
        ..Default::default()
    };
    Some(Figure::new(Text::new("Line/edge spread"), fx, vec![view]).warnings(&v.warnings))
}

// ------------------------------------------------------------------------------------- スポット

/// x 以上の 1・2・5 × 10^k の最小のもの（x > 0）
pub(super) fn ceil_125(x: f64) -> f64 {
    let e = 10f64.powf(x.log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * e)
        .find(|v| *v >= x * (1.0 - 1e-12))
        .unwrap_or(10.0 * e)
}

/// スポットダイアグラム: 視野ごとに 1 枚（主波長の主光線から、縦横同じ縮尺、全部の視野で同じ範囲）、波長の色の点。
/// 見出しに RMS と GEO の半径（どちらも重心から。GUI のカードと同じ）。点（`points`）の無い結果は図なし
pub(super) fn spot(v: &SpotOut, fx: &FigureCx) -> Option<Figure> {
    if v.spot.iter().all(|r| r.points.is_empty()) {
        return None;
    }
    let (k, unit) = micro(&v.unit);
    let half = v
        .spot
        .iter()
        .flat_map(|r| r.points.iter().flat_map(|w| w.points.iter()))
        .flat_map(|q| [q[0].abs(), q[1].abs()])
        .filter(|x| x.is_finite())
        .fold(0.0_f64, f64::max)
        * k;
    // 像面の検出器の画素の升（基準の点を中心に。升が入る広さにする）
    let pixel = v
        .pixel_um
        .map(|p| [p[0] * 1e-3 * k / 2.0, p[1] * 1e-3 * k / 2.0]);
    let half = half.max(pixel.map_or(0.0, |p| p[0].max(p[1])));
    let half = if half > 0.0 {
        ceil_125(half * 1.05)
    } else {
        1.0
    };
    let mut panels = Vec::new();
    let mut waves = Vec::new();
    for r in v.spot.iter().filter(|r| !r.points.is_empty()) {
        let mut p = Panel::new(
            Axis::new(Text::raw(format!("x [{unit}]")))
                .unit(unit.clone())
                .range(-half, half),
            Axis::new(Text::raw(format!("y [{unit}]")))
                .unit(unit.clone())
                .range(-half, half),
        );
        p.equal = true;
        p.legend = false;
        p.title = Some(Text::of(
            "{} · {}",
            vec![
                fx.field_name(r.field).into(),
                // 光線が 1 本も届かない視野（全部ケラレるなど）は半径が無い
                if r.points.iter().any(|w| !w.points.is_empty()) {
                    Text::of(
                        "RMS radius {} · GEO radius {} {}",
                        vec![
                            sig(r.rms_centroid * k, 4).into(),
                            sig(r.geo * k, 4).into(),
                            unit.clone().into(),
                        ],
                    )
                    .into()
                } else {
                    Text::of("No rays reach the image", vec![]).into()
                },
            ],
        ));
        let rms = if r.rms_centroid.is_finite() {
            format!("{} {unit}", sig(r.rms_centroid * k, 4))
        } else {
            "—".into()
        };
        let field = fx.field_name(r.field).into();
        p.readings = vec![Row::new(
            Text::of("{} · RMS radius", vec![field]),
            Text::raw(rms),
        )];
        for w in &r.points {
            if !waves.contains(&w.wave) {
                waves.push(w.wave);
            }
            let pts = w.points.iter().map(|q| [q[0] * k, q[1] * k]).collect();
            p.series
                .push(Series::new(fx.wave_name(w.wave), Tone::Wave(w.wave), pts).dots());
        }
        if let Some([hx, hy]) = pixel {
            let sq = vec![[-hx, -hy], [hx, -hy], [hx, hy], [-hx, hy], [-hx, -hy]];
            p.series
                .push(Series::new(Text::new("Sensor pixel"), Tone::Ink, sq).stroke(Stroke::Dotted));
        }
        panels.push(p);
    }
    waves.sort_unstable();
    let mut key = wave_keys(fx, &waves);
    if let Some(p) = v.pixel_um {
        key.push(Key::stroke(
            Stroke::Dotted,
            Text::of(
                "Sensor pixel {} µm",
                vec![if p[0] == p[1] {
                    sig(p[0], 4)
                } else {
                    format!("{} × {}", sig(p[0], 4), sig(p[1], 4))
                }
                .into()],
            ),
        ));
    }
    let view = View {
        columns: panels.len().min(3),
        panels,
        key,
        ..Default::default()
    };
    Some(Figure::new(Text::new("Spot diagram"), fx, vec![view]).warnings(&v.warnings))
}

// ------------------------------------------------------------------------------------- 収差図

/// 横収差・OPD・瞳収差の扇: 視野ごとに 1 段、左が子午（値 対 Py）・右が球欠（値 対 Px）。縦軸は全部の段でそろえる
pub(super) fn fans(cmd: &str, v: &FanOut, fx: &FigureCx) -> Option<Figure> {
    if v.fans.is_empty() {
        return None;
    }
    let ymax = v
        .fans
        .iter()
        .flat_map(|f| f.tangential.iter().chain(&f.sagittal))
        .filter(|x| x.is_finite())
        .fold(0.0_f64, |m, x| m.max(x.abs()));
    let ymax = if ymax > 0.0 { ymax } else { 1.0 };
    let (title, yl) = match cmd {
        "opd-fan" => (Text::new("OPD fan"), Text::with("OPD [{}]", &[&v.unit])),
        "pupil-fan" => (
            Text::new("Pupil aberration fan"),
            Text::with("Pupil aberration [{}]", &[&v.unit]),
        ),
        _ => (
            Text::new("Ray fan"),
            Text::with("Ray error [{}]", &[&v.unit]),
        ),
    };
    let mut panels = Vec::new();
    for f in distinct(v.fans.iter().map(|r| r.field)) {
        for tan in [true, false] {
            let mut p = Panel::new(
                Axis::new(if tan {
                    Text::new("Py (tangential)")
                } else {
                    Text::new("Px (sagittal)")
                })
                .include(&[-1.0, 1.0]),
                Axis::new(yl.clone()).include(&[-ymax, ymax]),
            );
            p.legend = false;
            if tan {
                p.title = Some(fx.field_name(f));
            }
            for r in v.fans.iter().filter(|r| r.field == f) {
                let y = if tan { &r.tangential } else { &r.sagittal };
                p.series.push(Series::xy(
                    fx.wave_name(r.wave),
                    Tone::Wave(r.wave),
                    &r.p,
                    y,
                ));
            }
            panels.push(p);
        }
    }
    let mut waves: Vec<usize> = distinct(v.fans.iter().map(|r| r.wave));
    waves.sort_unstable();
    let view = View {
        columns: 2,
        panels,
        key: wave_keys(fx, &waves),
        ..Default::default()
    };
    Some(Figure::new(title, fx, vec![view]).warnings(&v.warnings))
}

/// 歪曲 [%] の字。糸巻き形（+）と樽形（-）を見分けられるように、正にも符号を付ける
pub(super) fn signed(x: f64) -> String {
    let t = sig(x, 4);
    match x > 0.0 {
        true => format!("+{t}"),
        false => t,
    }
}

/// 像面湾曲（左: 焦点の z 対 視野、子午は実線・球欠は破線）と歪曲（右: % 対 視野）。歪曲が求められなければ左だけ
pub(super) fn field_curvature(v: &FieldCurvOut, fx: &FigureCx) -> Option<Figure> {
    if v.waves.is_empty() {
        return None;
    }
    let kind = v.projection.formula();
    let mut cur = Panel::new(
        Axis::new(Text::with("Focus from the image surface [{}]", &[&v.unit])).include(&[0.0]),
        Axis::of_field(v.field_kind, &v.field_unit),
    );
    cur.cursor = Cursor::Y;
    cur.legend = false;
    let mut dis = Panel::new(
        Axis::new(Text::new("Distortion [%]")).include(&[0.0]),
        Axis::of_field(v.field_kind, &v.field_unit),
    );
    dis.cursor = Cursor::Y;
    dis.legend = false;
    for w in &v.waves {
        let n = fx.wave_name(w.wave).english();
        let at = |x: &[f64]| -> Vec<[f64; 2]> {
            x.iter()
                .zip(&v.field_value)
                .map(|(&a, &b)| [a, b])
                .collect()
        };
        cur.series.push(Series::new(
            Text::raw(format!("{n} T")),
            Tone::Wave(w.wave),
            at(&w.tangential),
        ));
        cur.series.push(
            Series::new(
                Text::raw(format!("{n} S")),
                Tone::Wave(w.wave),
                at(&w.sagittal),
            )
            .stroke(Stroke::Dashed),
        );
        dis.series.push(Series::new(
            fx.wave_name(w.wave),
            Tone::Wave(w.wave),
            at(&w.distortion),
        ));
    }
    // 軸上（h = 0）は常に 0 なので、それ以外の視野で求められたかで見る
    let has_dist = v.waves.iter().any(|w| {
        w.distortion
            .iter()
            .zip(&v.h)
            .any(|(d, &h)| h != 0.0 && d.is_finite())
    });
    let mut panels = vec![cur];
    if has_dist {
        panels.push(dis);
    }
    let waves: Vec<usize> = v.waves.iter().map(|w| w.wave).collect();
    let mut key = wave_keys(fx, &waves);
    key.extend(ts_keys());
    let view = View {
        columns: panels.len(),
        panels,
        key,
        ..Default::default()
    };
    let f = Figure::new(Text::new("Field curvature / distortion"), fx, vec![view]);
    let f = if has_dist {
        f.note(Text::with(
            "Maximum distortion {} % ({})",
            &[&signed(v.max_distortion), &kind],
        ))
    } else {
        f
    };
    let f = match v.scale.filter(|_| has_dist) {
        Some(k) => f.note(k.note()),
        None => f,
    };
    Some(f.warnings(&v.warnings))
}

/// 縦収差: 横軸は像面からの距離、縦軸は正規化瞳の高さ
pub(super) fn longitudinal(v: &LongOut, fx: &FigureCx) -> Option<Figure> {
    if v.waves.is_empty() {
        return None;
    }
    let mut p = Panel::new(
        Axis::new(Text::with("Longitudinal aberration [{}]", &[&v.unit])).include(&[0.0]),
        Axis::new(Text::new("Pupil height (normalized)")).include(&[0.0, 1.0]),
    );
    p.cursor = Cursor::Y;
    p.legend = false;
    for w in &v.waves {
        p.series.push(Series::xy(
            fx.wave_name(w.wave),
            Tone::Wave(w.wave),
            &w.z,
            &v.zones,
        ));
    }
    let waves: Vec<usize> = v.waves.iter().map(|w| w.wave).collect();
    let view = View {
        key: wave_keys(fx, &waves),
        ..View::single(p)
    };
    Some(Figure::new(Text::new("Longitudinal aberration"), fx, vec![view]).warnings(&v.warnings))
}

/// 倍率色収差: 横軸は視野、縦軸は主波長との像高の差。エアリー半径を破線で
pub(super) fn lateral_color(v: &LatOut, fx: &FigureCx) -> Option<Figure> {
    if v.waves.is_empty() {
        return None;
    }
    let mut p = Panel::new(
        Axis::of_field(v.field_kind, &v.field_unit),
        Axis::new(Text::with("Lateral color [{}]", &[&v.unit])).include(&[0.0]),
    );
    p.legend = false;
    if v.airy.is_finite() {
        for s in [1.0, -1.0] {
            p.rules.push(Rule {
                vertical: false,
                at: s * v.airy,
                tone: Tone::Ref,
                stroke: Stroke::Dashed,
            });
        }
    }
    for w in &v.waves {
        p.series.push(Series::xy(
            fx.wave_name(w.wave),
            Tone::Wave(w.wave),
            &v.field_value,
            &w.d,
        ));
    }
    let waves: Vec<usize> = v.waves.iter().map(|w| w.wave).collect();
    let view = View {
        key: wave_keys(fx, &waves),
        ..View::single(p)
    };
    let mut f = Figure::new(Text::new("Lateral color"), fx, vec![view]);
    if v.airy.is_finite() {
        f = f.note(Text::with(
            "Dashed lines: Airy radius ±{} {}",
            &[&sig(v.airy, 3), &v.unit],
        ));
    }
    Some(f.warnings(&v.warnings))
}

/// 色の焦点ずれ: 横軸は波長、縦軸は主波長の近軸焦点からのずれ
pub(super) fn focal_shift(v: &ShiftOut, fx: &FigureCx) -> Option<Figure> {
    if v.shift.is_empty() {
        return None;
    }
    let mut p = Panel::new(
        Axis::new(Text::new("Wavelength [µm]")).unit("µm"),
        Axis::new(Text::with("Focal shift [{}]", &[&v.unit])).include(&[0.0]),
    );
    p.legend = false;
    p.series.push(Series::xy(
        Text::new("Focal shift"),
        Tone::Index(0),
        &v.wavelengths,
        &v.shift,
    ));
    let f = Figure::new(
        Text::new("Chromatic focal shift"),
        fx,
        vec![View::single(p)],
    )
    .note(Text::with(
        "Maximum focal shift range {} {} · diffraction-limited depth {} {}",
        &[
            &sig(v.range, 4),
            &v.unit,
            &sig(v.diffraction_depth, 4),
            &v.unit,
        ],
    ));
    Some(f.warnings(&v.warnings))
}

// --------------------------------------------------------------------------- 照度・けられ・Zernike

/// 1 本の線の図（横軸は視野の値 x、種類 kind、単位 unit）
fn one_line(
    title: Text,
    yl: Text,
    tone: Tone,
    (x, kind, unit): (&[f64], FieldKind, &str),
    y: &[f64],
    fx: &FigureCx,
) -> Figure {
    let mut p = Panel::new(
        Axis::of_field(kind, unit),
        Axis::new(yl.clone()).include(&[0.0, 1.0]),
    );
    p.legend = false;
    p.series.push(Series::xy(yl, tone, x, y));
    Figure::new(title, fx, vec![View::single(p)])
}

/// 相対照度
pub(super) fn rel_illum(v: &RelIllumOut, fx: &FigureCx) -> Option<Figure> {
    if v.relative.is_empty() {
        return None;
    }
    let mut f = one_line(
        Text::new("Relative illumination"),
        Text::new("Relative illumination"),
        Tone::Index(0),
        (&v.field_value, v.field_kind, &v.field_unit),
        &v.relative,
        fx,
    );
    if v.transmission.is_some() {
        f = f.note(Text::new(
            "Includes the coating and Fresnel transmission relative to the axis",
        ));
    }
    Some(f.warnings(&v.warnings))
}

/// けられずに通る光線の割合
pub(super) fn vignetting(v: &VignettingOut, fx: &FigureCx) -> Option<Figure> {
    if v.unvignetted.is_empty() {
        return None;
    }
    let f = one_line(
        Text::new("Vignetting plot"),
        Text::new("Unvignetted rays"),
        Tone::Index(1),
        (&v.field_value, v.field_kind, &v.field_unit),
        &v.unvignetted,
        fx,
    );
    Some(f.warnings(&v.warnings))
}

/// Zernike 係数と視野: 項ごとの線（横軸は正規化視野）
pub(super) fn zernike_field(v: &ZernikeFieldOut, fx: &FigureCx) -> Option<Figure> {
    if v.terms.is_empty() {
        return None;
    }
    let kind = super::figs_map::zernike_kind(v.kind);
    let mut p = Panel::new(
        Axis::new(Text::new("Field (normalized)")),
        Axis::new(super::figs_map::with_unit(
            Text::with("Zernike {} coefficient", &[&kind]),
            &v.unit,
        ))
        .include(&[0.0]),
    );
    for (k, t) in v.terms.iter().enumerate() {
        p.series.push(Series::xy(
            Text::raw(format!("Z{}", t.term)),
            Tone::Index(k),
            &v.h,
            &t.coef,
        ));
    }
    Some(
        Figure::new(
            Text::with("Zernike {} coefficients vs. field", &[&kind]),
            fx,
            vec![View::single(p)],
        )
        .warnings(&v.warnings),
    )
}

// ------------------------------------------------------------------------------ ガウスビーム・膜

/// 近軸ガウスビーム: 光軸に沿ったビームの半径（±）と、面の位置の縦線。M² > 1 は混合モードを破線で
pub(super) fn gauss(v: &GaussOut, fx: &FigureCx) -> Option<Figure> {
    if v.profile.is_empty() {
        return None;
    }
    let mut p = Panel::new(
        Axis::new(Text::with("Position along the axis [{}]", &[&v.unit])).unit(&v.unit),
        Axis::new(Text::with("Beam radius [{}]", &[&v.unit])).include(&[0.0]),
    );
    p.legend = false;
    for r in &v.rows {
        if r.z.is_finite() {
            p.rules.push(Rule {
                vertical: true,
                at: r.z,
                tone: Tone::Ref,
                stroke: Stroke::Solid,
            });
        }
    }
    // 間ごとの線を NaN でつなぐ（k は半径の倍率）
    let joined = |k: f64| -> Vec<[f64; 2]> {
        let mut o = Vec::new();
        for s in &v.profile {
            if !o.is_empty() {
                o.push([f64::NAN, f64::NAN]);
            }
            o.extend(s.iter().map(|q| [q[0], k * q[1]]));
        }
        o
    };
    if v.m2 > 1.0 {
        let m = v.m2.sqrt();
        let name = Text::new("Mixed-mode beam radius");
        p.series
            .push(Series::new(name.clone(), Tone::Index(1), joined(m)).stroke(Stroke::Dashed));
        p.series.push(
            Series::new(name, Tone::Index(1), joined(-m))
                .stroke(Stroke::Dashed)
                .hidden(),
        );
    }
    let name = Text::new("Beam radius");
    p.series
        .push(Series::new(name.clone(), Tone::Index(0), joined(1.0)));
    p.series
        .push(Series::new(name, Tone::Index(0), joined(-1.0)).hidden());
    let mut f = Figure::new(
        Text::new("Paraxial Gaussian beam"),
        fx,
        vec![View::single(p)],
    );
    // 入射ビームは系からは決まらない設定なので、値をいつも見せる（省いたときは既定の値だと分かるように）
    let given = GaussParams::default();
    let default = (v.input_waist, v.input_distance) == (given.waist, given.surf1_to_waist);
    let key = match default {
        true => "Input beam: waist radius w₀ = {} {} at {} {} from surface 1 (default)",
        false => "Input beam: waist radius w₀ = {} {} at {} {} from surface 1",
    };
    let (w0, at) = (sig(v.input_waist, 4), sig(v.input_distance, 4));
    f = f.note(Text::with(key, &[&w0, &v.unit, &at, &v.unit]));
    if let Some(last) = v.rows.last() {
        f = f.note(Text::with(
            "Image: beam radius {} {} · waist {} {} · waist to image {} {} · divergence {} mrad",
            &[
                &sig(last.size, 4),
                &v.unit,
                &sig(last.waist, 4),
                &v.unit,
                &sig(last.position, 4),
                &v.unit,
                &sig(last.divergence * 1e3, 4),
            ],
        ));
    }
    Some(f.warnings(&v.warnings))
}

/// 膜の特性: 量（反射・透過・吸収・二色性・位相・リターデーション）ごとの見方、s・p・平均を横軸（角度か波長）に対して
pub(super) fn coat_curve(v: &CoatCurveOut, fx: &FigureCx) -> Option<Figure> {
    if v.x.is_empty() {
        return None;
    }
    let xl = match v.vs {
        CoatVs::Angle => Text::new("Incidence angle [deg]"),
        CoatVs::Wavelength => Text::new("Wavelength [µm]"),
    };
    let s = |n: &str| Text::raw(n.to_string());
    let avg = Text::new("Average");
    // (札, 縦軸, 0〜1 か, 線（名前, 値, 破線）)
    type Lines<'a> = Vec<(Text, &'a Vec<f64>, bool)>;
    let mut qs: Vec<(Text, Text, bool, Lines<'_>)> = vec![(
        Text::new("Reflection"),
        Text::new("Reflection"),
        true,
        vec![
            (s("s"), &v.r_s, false),
            (s("p"), &v.r_p, false),
            (avg.clone(), &v.r_avg, true),
        ],
    )];
    // 鏡は透過しない
    if !v.mirror {
        qs.push((
            Text::new("Transmission"),
            Text::new("Transmission"),
            true,
            vec![
                (s("s"), &v.t_s, false),
                (s("p"), &v.t_p, false),
                (avg.clone(), &v.t_avg, true),
            ],
        ));
    }
    qs.push((
        Text::new("Absorption"),
        Text::new("Absorption"),
        true,
        vec![
            (s("s"), &v.a_s, false),
            (s("p"), &v.a_p, false),
            (avg, &v.a_avg, true),
        ],
    ));
    let mut dia = vec![(s("R"), &v.d_r, false)];
    let mut ph = vec![
        (s("R s"), &v.phase_r_s, false),
        (s("R p"), &v.phase_r_p, false),
    ];
    let mut ret = vec![(s("R"), &v.ret_r, false)];
    if !v.mirror {
        dia.push((s("T"), &v.d_t, false));
        ph.push((s("T s"), &v.phase_t_s, true));
        ph.push((s("T p"), &v.phase_t_p, true));
        ret.push((s("T"), &v.ret_t, false));
    }
    qs.push((
        Text::new("Diattenuation"),
        Text::new("Diattenuation"),
        false,
        dia,
    ));
    qs.push((Text::new("Phase"), Text::new("Phase [deg]"), false, ph));
    qs.push((
        Text::new("Retardance"),
        Text::new("Retardance [deg]"),
        false,
        ret,
    ));
    let views = qs
        .into_iter()
        .map(|(label, yl, unit01, lines)| {
            let mut ya = Axis::new(yl);
            if unit01 {
                ya = ya.include(&[0.0, 1.0]);
            }
            let mut p = Panel::new(Axis::new(xl.clone()), ya);
            for (i, (name, y, dashed)) in lines.into_iter().enumerate() {
                p.series
                    .push(Series::xy(name, Tone::Index(i), &v.x, y).dashed_if(dashed));
            }
            View {
                label,
                ..View::single(p)
            }
        })
        .collect();
    let at = match v.vs {
        CoatVs::Angle => v.wavelength.map(|w| format!("{} µm", sig(w, 4))),
        CoatVs::Wavelength => v.angle.map(|a| format!("{} deg", sig(a, 4))),
    }
    .unwrap_or_default();
    let note = if v.coating.is_empty() {
        Text::with("Surface {} · no coating · {}", &[&v.surface, &at])
    } else {
        Text::with("Surface {} · {} · {}", &[&v.surface, &v.coating, &at])
    };
    let f = Figure::new(Text::new("Coating"), fx, views).note(note);
    Some(f.warnings(&v.warnings))
}
