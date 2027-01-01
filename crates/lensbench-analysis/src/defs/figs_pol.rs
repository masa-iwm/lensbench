//! 同梱の解析の図の記述の続き: 偏光（瞳の偏光の楕円・透過率・透過の扇・位相収差）、グリッド歪曲、フットプリント。

use super::{
    FootprintOut, GridOut, PolFrom, PolPhaseOut, PolPupilMapOut, PolUsed, TransFanOut,
    TransmissionOut,
};
use crate::figure::{
    distinct, sig, Axis, Figure, FigureCx, Key, Panel, Series, Stroke, Text, Tone, View,
};

/// 縦横の縮尺をそろえた 1 枚
fn equal(x: Text, y: Text) -> Panel {
    Panel {
        equal: true,
        ..Panel::new(Axis::new(x), Axis::new(y))
    }
}

/// 使った入射の偏光と、その出どころの文
fn input_note(u: &PolUsed) -> Text {
    let p = &u.pol;
    let n = |x: f64| sig(x, 4).into();
    let all = |t| Text::of(t, vec![n(p.jx), n(p.jy), n(p.phase_x), n(p.phase_y)]);
    match (u.from, p.unpolarized) {
        (PolFrom::System, true) => Text::new("Input: unpolarized (the system's setting)"),
        (_, true) => Text::new("Input: unpolarized (this analysis's setting)"),
        (PolFrom::System, _) => {
            all("Input: Jx {}, Jy {}, phases {}° and {}° (the system's setting)")
        }
        (PolFrom::Settings, _) => {
            all("Input: Jx {}, Jy {}, phases {}° and {}° (this analysis's setting)")
        }
        (PolFrom::Assumed, _) => Text::new(
            "Input: linear along y, because the system is unpolarized (set Jx and Jy to change it)",
        ),
    }
}

/// 瞳の偏光の図: 瞳の点ごとに偏光の楕円（大きさは電場の振幅、最大の楕円が点の間隔に収まる）
pub(super) fn pol_pupil_map(o: &PolPupilMapOut, fx: &FigureCx) -> Option<Figure> {
    if o.px.is_empty() {
        return None;
    }
    let mut ys: Vec<f64> =
        o.py.iter()
            .zip(&o.px)
            .filter(|(_, &x)| x == o.px[0])
            .map(|(&y, _)| y)
            .collect();
    ys.sort_by(f64::total_cmp);
    let step = ys
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .filter(|d| *d > 0.0)
        .fold(f64::INFINITY, f64::min);
    let step = if step.is_finite() { step } else { 0.25 };
    let top = o
        .major
        .iter()
        .copied()
        .filter(|x| x.is_finite())
        .fold(0.0, f64::max);
    let k = if top > 0.0 { 0.45 * step / top } else { 0.0 };
    // 楕円は 1 本の線に NaN で区切ってつなぐ
    let mut pts = Vec::new();
    for i in 0..o.px.len() {
        let (a, b, t) = (o.major[i], o.minor[i], o.orientation[i].to_radians());
        if !(a.is_finite() && b.is_finite() && t.is_finite()) {
            continue;
        }
        let (c, s) = (t.cos(), t.sin());
        pts.extend((0..=32).map(|m| {
            let u = std::f64::consts::TAU * m as f64 / 32.0;
            let (x, y) = (a * k * u.cos(), b * k * u.sin());
            [o.px[i] + c * x - s * y, o.py[i] + s * x + c * y]
        }));
        pts.push([f64::NAN; 2]);
    }
    let mut p = equal(Text::raw("Px"), Text::raw("Py"));
    p.series.push(Series::new(
        Text::new("Polarization ellipse"),
        Tone::Index(0),
        pts,
    ));
    p.legend = false;
    let f = Figure::new(
        Text::new("Polarization pupil map"),
        fx,
        vec![View::single(p)],
    )
    .note(Text::of(
        "{} · {} · surface {} · transmission {} %",
        vec![
            fx.field_name(o.field).into(),
            fx.wave_name(o.wave).into(),
            o.surface.to_string().into(),
            sig(100.0 * o.transmission, 6).into(),
        ],
    ))
    .note(input_note(&o.input));
    Some(f.warnings(&o.warnings))
}

/// 透過率: 横軸が視野の番号、波長ごとの線と重みの平均（破線）
pub(super) fn transmission(o: &TransmissionOut, fx: &FigureCx) -> Option<Figure> {
    if o.fields.is_empty() {
        return None;
    }
    let x: Vec<f64> = o.fields.iter().map(|f| f.field as f64).collect();
    let mut p = Panel::new(
        Axis::new(Text::new("Field number")),
        Axis::new(Text::new("Transmission")).include(&[0.0, 1.0]),
    );
    for (w, &um) in o.wavelengths.iter().enumerate() {
        let y: Vec<f64> = o
            .fields
            .iter()
            .map(|f| f.waves.get(w).copied().unwrap_or(f64::NAN))
            .collect();
        p.series.push(Series::xy(
            Text::raw(format!("{} µm", sig(um, 4))),
            Tone::Wave(w + 1),
            &x,
            &y,
        ));
    }
    let total: Vec<f64> = o.fields.iter().map(|f| f.total).collect();
    p.series
        .push(Series::xy(Text::new("Total"), Tone::Ref, &x, &total).stroke(Stroke::Dashed));
    let f = Figure::new(Text::new("Transmission"), fx, vec![View::single(p)]);
    Some(f.note(input_note(&o.input)).warnings(&o.warnings))
}

/// 透過の扇: 左が子午、右が球欠。線は視野の色、波長ごとに線の種類
pub(super) fn transmission_fan(o: &TransFanOut, fx: &FigureCx) -> Option<Figure> {
    if o.fans.is_empty() {
        return None;
    }
    let waves = distinct(o.fans.iter().map(|r| r.wave));
    let stroke = |w: usize| match waves.iter().position(|&x| x == w).unwrap_or(0) % 3 {
        0 => Stroke::Solid,
        1 => Stroke::Dashed,
        _ => Stroke::Dotted,
    };
    let panel = |tan: bool| {
        let mut p = Panel::new(
            Axis::new(Text::raw(if tan { "Py" } else { "Px" })),
            Axis::new(Text::new("Transmission")),
        );
        p.title = Some(Text::new(if tan { "tangential" } else { "sagittal" }));
        p.series = o
            .fans
            .iter()
            .map(|r| {
                Series::xy(
                    Text::of(
                        "{} · {}",
                        vec![fx.field_name(r.field).into(), fx.wave_name(r.wave).into()],
                    ),
                    Tone::Field(r.field),
                    &o.p,
                    if tan { &r.tangential } else { &r.sagittal },
                )
                .stroke(stroke(r.wave))
            })
            .collect();
        p
    };
    let mut v = View {
        columns: 2,
        panels: vec![panel(true), panel(false)],
        ..Default::default()
    };
    let fields = distinct(o.fans.iter().map(|r| r.field));
    v.key = fields
        .iter()
        .map(|&f| Key::tone(Tone::Field(f), fx.field_name(f)))
        .chain(
            waves
                .iter()
                .map(|&w| Key::stroke(stroke(w), fx.wave_name(w))),
        )
        .collect();
    let f = Figure::new(Text::new("Transmission fan"), fx, vec![v]);
    Some(f.note(input_note(&o.input)).warnings(&o.warnings))
}

/// 偏光による位相収差: Ex・Ey の位相の、球欠（実線）・子午（破線）の扇
pub(super) fn pol_phase(o: &PolPhaseOut, fx: &FigureCx) -> Option<Figure> {
    if o.p.is_empty() {
        return None;
    }
    let mut p = Panel::new(
        Axis::new(Text::new("Pupil coordinate")),
        Axis::new(Text::new("Phase [waves]")),
    );
    for (i, (name, y, dashed)) in [
        ("Sagittal x", &o.sagittal_x, false),
        ("Sagittal y", &o.sagittal_y, false),
        ("Tangential x", &o.tangential_x, true),
        ("Tangential y", &o.tangential_y, true),
    ]
    .into_iter()
    .enumerate()
    {
        p.series
            .push(Series::xy(Text::new(name), Tone::Index(i % 2), &o.p, y).dashed_if(dashed));
    }
    let f = Figure::new(
        Text::new("Polarization phase aberration"),
        fx,
        vec![View::single(p)],
    )
    .note(Text::of(
        "{} · {}",
        vec![fx.field_name(o.field).into(), fx.wave_name(o.wave).into()],
    ))
    .note(input_note(&o.input));
    Some(f.warnings(&o.warnings))
}

/// グリッド歪曲: 理想の格子（弱い色）と実際の主光線の点を結んだ格子
pub(super) fn grid_distortion(o: &GridOut, fx: &FigureCx) -> Option<Figure> {
    let n = o.grid;
    if n < 2 || o.points.len() != n * n {
        return None;
    }
    let at = |i: usize, j: usize| &o.points[j * n + i];
    let net = |real: bool| {
        let mut pts = Vec::new();
        for a in 0..n {
            for row in [true, false] {
                pts.extend((0..n).map(|b| {
                    let g = if row { at(b, a) } else { at(a, b) };
                    if real {
                        g.real
                    } else {
                        g.ideal
                    }
                }));
                pts.push([f64::NAN; 2]);
            }
        }
        pts
    };
    let mut p = equal(
        Text::raw(format!("x [{}]", o.unit)),
        Text::raw(format!("y [{}]", o.unit)),
    );
    p.series = vec![
        Series::new(
            Text::with("Ideal ({})", &[&o.projection.formula()]),
            Tone::Ref,
            net(false),
        ),
        Series::new(Text::new("Real chief rays"), Tone::Wave(o.wave), net(true)),
    ];
    let f = Figure::new(Text::new("Grid distortion"), fx, vec![View::single(p)]).note(Text::with(
        "Maximum distortion {} % at field ({}, {})",
        &[
            &super::figs::signed(o.max_distortion),
            &sig(o.max_at[0], 3),
            &sig(o.max_at[1], 3),
        ],
    ));
    let f = match o.scale {
        Some(k) => f.note(k.note()),
        None => f,
    };
    Some(f.warnings(&o.warnings))
}

/// フットプリント: 面の開口の輪郭（弱い色。光線を切らない半直径の円は破線）と、視野ごとの色の光線の交点・瞳の縁
#[doc(hidden)]
pub fn footprint(o: &FootprintOut, fx: &FigureCx) -> Option<Figure> {
    let mut p = equal(
        Text::raw(format!("x [{}]", o.unit)),
        Text::raw(format!("y [{}]", o.unit)),
    );
    let mut outlines = &o.aperture[..];
    if let Some((c, rest)) = outlines
        .split_first()
        .filter(|_| !o.rim && o.semi > 0.0 && o.semi.is_finite())
    {
        outlines = rest;
        let name = Text::new("Semi-diameter (does not clip)");
        p.series
            .push(Series::new(name, Tone::Ref, c.clone()).stroke(Stroke::Dashed));
    }
    let mut ap = Vec::new();
    for a in outlines {
        ap.extend_from_slice(a);
        ap.push([f64::NAN; 2]);
    }
    if !ap.is_empty() {
        p.series
            .push(Series::new(Text::new("Aperture"), Tone::Ref, ap));
    }
    let mut seen = Vec::new();
    for r in &o.rows {
        // 凡例は視野ごとに 1 つ（波長ごとの行は同じ色）
        let dots = Series::new(
            fx.field_name(r.field),
            Tone::Field(r.field),
            r.points.clone(),
        )
        .dots();
        p.series.push(if seen.contains(&r.field) {
            dots.hidden()
        } else {
            seen.push(r.field);
            dots
        });
        let edge: Vec<[f64; 2]> = r
            .edge
            .iter()
            .map(|q| [q[0].unwrap_or(f64::NAN), q[1].unwrap_or(f64::NAN)])
            .collect();
        p.series
            .push(Series::new(fx.field_name(r.field), Tone::Field(r.field), edge).hidden());
    }
    if !p.has_content() {
        return None;
    }
    let (surf, largest) = (o.surface.to_string(), sig(o.max_radius, 4));
    let size = if o.semi.is_finite() {
        Text::with(
            "Surface {} · semi-diameter {} {} · largest beam radius {} {} ({} % of the semi-diameter)",
            &[
                &surf,
                &sig(o.semi, 4),
                &o.unit,
                &largest,
                &o.unit,
                &sig(100.0 * o.fill, 3),
            ],
        )
    } else {
        Text::with(
            "Surface {} · no semi-diameter set · largest beam radius {} {}",
            &[&surf, &largest, &o.unit],
        )
    };
    let mut f = Figure::new(Text::new("Footprint"), fx, vec![View::single(p)]).note(size);
    if !o.rim && o.fill > 1.0 {
        f = f.note(Text::new(
            "Nothing clips at the semi-diameter of this surface, so rays outside it also pass",
        ));
    }
    for r in &o.rows {
        f = f.note(Text::of(
            "{} · wavelength {}: radius {} · through {} % · clipped here {} %",
            vec![
                fx.field_name(r.field).into(),
                r.wave.to_string().into(),
                sig(r.max_radius, 4).into(),
                sig(100.0 * r.through, 3).into(),
                sig(100.0 * r.clipped, 3).into(),
            ],
        ));
    }
    Some(f.warnings(&o.warnings))
}
