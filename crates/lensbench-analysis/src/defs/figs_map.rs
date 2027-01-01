//! 同梱の解析の図の記述の続き: 色の図（波面・PSF・視野の地図・面の図）と棒の図（Zernike 係数・ザイデル係数）、
//! 面の形の折れ線（断面・Sag Table）。折れ線の図は [`super::figs`]。

use super::{
    FfAberration, FullFieldOut, IrisColumn, IrisFocus, IrisQty, IrisTableOut, MtfMapOut, PsfOut,
    RmsMapOut, SagTableOut, SeidelOut, SeidelRow, SurfDir, SurfQty, SurfaceMapOut, SurfaceMtfOut,
    SurfaceSectionOut, WavefrontOut, ZernikeOut,
};
use crate::figure::{
    sig, Arg, Axis, Bars, Colormap, Figure, FigureCx, Image, Key, Panel, Row, Series, Stroke, Text,
    Tick, Tone, View,
};

/// 単位の穴の値（waves は訳す）
pub(crate) fn unit_arg(u: &str) -> Arg {
    if u == "waves" {
        Text::new("waves").into()
    } else {
        u.into()
    }
}

/// `名前 [単位]`（単位が空なら名前だけ）
pub(crate) fn with_unit(name: Text, u: &str) -> Text {
    if u.is_empty() {
        name
    } else {
        Text::of("{} [{}]", vec![name.into(), unit_arg(u)])
    }
}

/// 色の図の見方 1 つ（縦横の縮尺をそろえる）
fn image_view(label: Text, x: Text, y: Text, im: Image) -> View {
    View {
        label,
        ..View::single(Panel::image(Axis::new(x), Axis::new(y), im))
    }
}

/// 視野の格子の図の軸（視野の単位つき）
fn field_axes(unit: &str) -> (Text, Text) {
    (
        with_unit(Text::new("Field x"), unit),
        with_unit(Text::new("Field y"), unit),
    )
}

/// 波面の図の色の範囲の最小の幅（波の図だけ）
fn least(unit: &str) -> f64 {
    if unit == "waves" {
        1e-6
    } else {
        0.0
    }
}

// ------------------------------------------------------------------------------------- 波面・PSF

/// 波面図: 視野ごとの見方。値は波（描く側は干渉縞でも見せられる）
#[doc(hidden)]
pub fn wavefront(o: &WavefrontOut, fx: &FigureCx) -> Option<Figure> {
    let views: Vec<View> = o
        .wavefront
        .iter()
        .filter_map(|r| {
            let p = r.p.as_deref()?;
            let im = Image::from_rows(p, p, r.map.as_deref()?)?;
            // 1e-6 波より細かい違いは光路長の丸めの誤差（平らな波面を縞のように塗らない）
            let mut im = im.least(least(&o.unit)).auto(
                Colormap::CoolWarm,
                with_unit(Text::new("Wavefront"), &o.unit),
            );
            im.fringes = true;
            let mut v = image_view(
                fx.field_name(r.field),
                Text::new("Pupil x"),
                Text::new("Pupil y"),
                im,
            );
            v.notes.push(Text::of(
                "P-V {} · RMS {} {}",
                vec![sig(r.pv, 4).into(), sig(r.rms, 4).into(), unit_arg(&o.unit)],
            ));
            Some(v)
        })
        .collect();
    if views.is_empty() {
        return None;
    }
    Some(Figure::new(Text::new("Wavefront map"), fx, views).warnings(&o.warnings))
}

/// PSF の結果（field・x・y・i の並び）から視野ごとの色の図（座標は mm なら µm、強度の格子）
#[doc(hidden)]
pub fn psf_images(v: &PsfOut) -> Vec<(usize, Image)> {
    type Pts = Vec<(f64, f64, f64)>;
    let mut out: Vec<(usize, Pts)> = Vec::new();
    for p in &v.psf {
        let q = (p.x, p.y, p.i);
        match out.iter_mut().find(|(g, _)| *g == p.field) {
            Some((_, pts)) => pts.push(q),
            None => out.push((p.field, vec![q])),
        }
    }
    let k = if matches!(v.unit.as_str(), "mm" | "lens") {
        1e3
    } else {
        1.0
    };
    out.into_iter()
        .filter_map(|(f, pts)| {
            let uniq = |sel: fn(&(f64, f64, f64)) -> f64| {
                let mut a: Vec<f64> = pts.iter().map(sel).filter(|x| x.is_finite()).collect();
                a.sort_by(|p, q| p.total_cmp(q));
                a.dedup_by(|p, q| (*p - *q).abs() <= 1e-12 * q.abs().max(1e-300));
                a
            };
            let xs = uniq(|p| p.0);
            let ys = uniq(|p| p.1);
            let (w, h) = (xs.len(), ys.len());
            if w < 2 || h < 2 {
                return None;
            }
            let idx = |a: &[f64], x: f64| {
                a.binary_search_by(|p| p.total_cmp(&x))
                    .unwrap_or_else(|i| i.min(a.len() - 1))
            };
            let mut g = vec![f64::NAN; w * h];
            for &(x, y, i) in &pts {
                if x.is_finite() && y.is_finite() {
                    g[(h - 1 - idx(&ys, y)) * w + idx(&xs, x)] = i;
                }
            }
            let dx = (xs[w - 1] - xs[0]) / (w - 1) as f64;
            let dy = (ys[h - 1] - ys[0]) / (h - 1) as f64;
            Some((
                f,
                Image {
                    w,
                    h,
                    values: g,
                    extent: [
                        (xs[0] - dx / 2.0) * k,
                        (xs[w - 1] + dx / 2.0) * k,
                        (ys[0] - dy / 2.0) * k,
                        (ys[h - 1] + dy / 2.0) * k,
                    ],
                    ..Default::default()
                },
            ))
        })
        .collect()
}

/// 値がピークの rel 倍を超える所を 1.5 倍に広げた正方形に切り出す（PSF の像の格子は広いので）
#[doc(hidden)]
pub fn crop_to_signal(g: &Image, rel: f64) -> Image {
    let Some((_, peak)) = g.value_range() else {
        return g.clone();
    };
    let (mut x0, mut x1, mut y0, mut y1) = (usize::MAX, 0, usize::MAX, 0);
    for iy in 0..g.h {
        for ix in 0..g.w {
            let v = g.values[iy * g.w + ix];
            if v.is_finite() && v > peak * rel {
                x0 = x0.min(ix);
                x1 = x1.max(ix);
                y0 = y0.min(iy);
                y1 = y1.max(iy);
            }
        }
    }
    if x0 > x1 || y0 > y1 {
        return g.clone();
    }
    // 中心と半幅（画素）。正方形にして 1.5 倍、最小 8 画素
    let (cx, cy) = ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0);
    let half = (((x1 - x0).max(y1 - y0) as f64 + 1.0) * 0.75).max(4.0);
    let lo = |c: f64, n: usize| ((c - half).floor().max(0.0) as usize).min(n - 1);
    let hi = |c: f64, n: usize| ((c + half).ceil() as usize).min(n - 1);
    let (ax, bx, ay, by) = (lo(cx, g.w), hi(cx, g.w), lo(cy, g.h), hi(cy, g.h));
    let (w, h) = (bx - ax + 1, by - ay + 1);
    let mut v = Vec::with_capacity(w * h);
    for iy in ay..=by {
        v.extend_from_slice(&g.values[iy * g.w + ax..=iy * g.w + bx]);
    }
    let [ex0, ex1, ey0, ey1] = g.extent;
    let (dx, dy) = ((ex1 - ex0) / g.w as f64, (ey1 - ey0) / g.h as f64);
    Image {
        w,
        h,
        values: v,
        extent: [
            ex0 + ax as f64 * dx,
            ex0 + (bx + 1) as f64 * dx,
            ey1 - (by + 1) as f64 * dy,
            ey1 - ay as f64 * dy,
        ],
        ..g.clone()
    }
}

/// 視野ごとの PSF の図 v の、ピークを通る x・y の断面（1 つの見方に並べる。比べる相手の線を重ねて形を比べられる）
fn psf_sections(v: &[View], unit: &str) -> Option<View> {
    let one = |v: &View| {
        let g = v.panels[0].image.as_ref()?;
        let finite = |k: &usize| g.values[*k].is_finite();
        let k = (0..g.values.len())
            .filter(finite)
            .max_by(|&a, &b| g.values[a].total_cmp(&g.values[b]))?;
        let (ix, iy) = (k % g.w, k / g.w);
        let [x0, x1, y0, y1] = g.extent;
        let at =
            |i: usize, lo: f64, hi: f64, n: usize| lo + (i as f64 + 0.5) * (hi - lo) / n as f64;
        let along_x = (0..g.w).map(|i| [at(i, x0, x1, g.w), g.values[iy * g.w + i]]);
        let along_y = (0..g.h).rev();
        let along_y = along_y.map(|j| [at(j, y1, y0, g.h), g.values[j * g.w + ix]]);
        let mut p = Panel::new(
            Axis::new(Text::with("Position [{}]", &[&unit])).unit(unit),
            Axis::new(Text::new("Relative intensity")).include(&[0.0]),
        );
        p.title = Some(v.label.clone());
        p.legend = false;
        p.series = vec![
            Series::new(Text::new(ALONG[0]), Tone::Index(0), along_x.collect()),
            Series::new(Text::new(ALONG[1]), Tone::Index(1), along_y.collect())
                .stroke(Stroke::Dashed),
        ];
        Some(p)
    };
    let panels: Vec<Panel> = v.iter().filter_map(one).collect();
    (!panels.is_empty()).then(|| View {
        label: Text::new("Cross sections"),
        notes: vec![Text::new(
            "Sections along x and y through the peak of each field",
        )],
        columns: panels.len().min(3),
        panels,
        key: vec![
            Key::stroke(Stroke::Solid, Text::new(ALONG[0])),
            Key::stroke(Stroke::Dashed, Text::new(ALONG[1])),
        ],
    })
}

const ALONG: [&str; 2] = ["Along x", "Along y"];

/// 回折 PSF: 視野ごとの見方、光のある所に切り出す（描く側は対数でも見せられる）
#[doc(hidden)]
pub fn psf(o: &PsfOut, fx: &FigureCx) -> Option<Figure> {
    let unit = if matches!(o.unit.as_str(), "mm" | "lens") {
        "µm"
    } else {
        o.unit.as_str()
    };
    let views: Vec<View> = psf_images(o)
        .into_iter()
        .map(|(f, g)| {
            let g = crop_to_signal(&g, 1e-2);
            let peak = g.value_range().map_or(1.0, |r| r.1);
            let mut im = g.auto(Colormap::Viridis, Text::new("Relative intensity"));
            im.range = [0.0, peak.max(1e-300)];
            im.log = true;
            let mut v = image_view(
                fx.field_name(f),
                Text::raw(format!("x [{unit}]")),
                Text::raw(format!("y [{unit}]")),
                im,
            );
            v.notes.push(Text::with(
                "Peak {} (1 = the center for this pupil, with its vignetting, without aberration)",
                &[&sig(peak, 4)],
            ));
            v
        })
        .collect();
    if views.is_empty() {
        return None;
    }
    let mut views = views;
    views.extend(psf_sections(&views, unit));
    let title = if o.method == "huygens" {
        "Huygens PSF"
    } else {
        "FFT PSF"
    };
    Some(Figure::new(Text::new(title), fx, views).warnings(&o.warnings))
}

// ------------------------------------------------------------------------------------- 棒

/// 組ごとの棒の中心のずれ（n 組を幅 0.8 に並べる）
fn bar_offset(k: usize, n: usize) -> f64 {
    let w = 0.8 / n.max(1) as f64;
    (k as f64 - (n as f64 - 1.0) / 2.0) * w
}

/// Zernike の種類の名前（同じ番号の項でも種類で値が違うので、題と軸に出す）
pub(super) fn zernike_kind(k: super::ZKind) -> &'static str {
    match k {
        super::ZKind::Standard => "Standard",
        super::ZKind::Fringe => "Fringe",
        super::ZKind::Annular => "Annular",
    }
}

/// Zernike 係数: 項の番号ごとに視野の棒を並べる
pub(super) fn zernike(o: &ZernikeOut, fx: &FigureCx) -> Option<Figure> {
    let nf = o.zernike.len();
    if nf == 0 || o.zernike.iter().all(|r| r.coef.is_empty()) {
        return None;
    }
    let width = 0.8 / nf as f64 * 0.95;
    let kind = zernike_kind(o.kind);
    let mut p = Panel::new(
        Axis::new(Text::new("Term number")),
        Axis::new(with_unit(
            Text::with("Zernike {} coefficient", &[&kind]),
            &o.unit,
        )),
    );
    p.bars = o
        .zernike
        .iter()
        .enumerate()
        .map(|(k, r)| Bars {
            name: fx.field_name(r.field),
            tone: Tone::Field(r.field),
            bars: r
                .coef
                .iter()
                .enumerate()
                .map(|(j, &c)| [(j + 1) as f64 + bar_offset(k, nf), c])
                .collect(),
            width,
            labels: (1..=r.coef.len())
                .map(|j| Text::raw(format!("Z{j}")))
                .collect(),
        })
        .collect();
    let mut f = Figure::new(
        Text::with("Zernike {} coefficients", &[&kind]),
        fx,
        vec![View::single(p)],
    );
    for r in &o.zernike {
        f = f.note(Text::of(
            "{}: fit residual RMS {} · Strehl {}",
            vec![
                fx.field_name(r.field).into(),
                sig(r.rms_fit, 3).into(),
                sig(r.strehl, 3).into(),
            ],
        ));
    }
    Some(f.warnings(&o.warnings))
}

/// ザイデル係数: 面ごとに 7 つの係数の棒、最後の組が和
#[doc(hidden)]
pub fn seidel(o: &SeidelOut, fx: &FigureCx) -> Option<Figure> {
    const NAMES: [&str; 7] = ["SPHA", "COMA", "ASTI", "FCUR", "DIST", "CLA", "CTR"];
    let vals = |r: &SeidelRow| [r.spha, r.coma, r.asti, r.fcur, r.dist, r.cla, r.ctr];
    let rows: Vec<&SeidelRow> = o.surfaces.iter().chain(std::iter::once(&o.sum)).collect();
    let n = rows.len();
    let label = |i: usize, r: &SeidelRow| {
        if i + 1 == n {
            Text::new("Sum")
        } else {
            Text::with("Surface {}", &[&r.surf])
        }
    };
    let ticks = rows
        .iter()
        .enumerate()
        .map(|(i, r)| Tick {
            at: (i + 1) as f64,
            label: if i + 1 == n {
                Text::new("Sum")
            } else {
                Text::raw(r.surf.to_string())
            },
            ..Tick::default()
        })
        .collect();
    let mut p = Panel::new(
        Axis::new(Text::new("Surface")).ticks(ticks),
        Axis::new(Text::with("Seidel sum [{}]", &[&o.unit])).include(&[0.0]),
    );
    p.legend = false;
    p.bars = NAMES
        .iter()
        .enumerate()
        .map(|(k, name)| Bars {
            name: Text::raw(*name),
            tone: Tone::Index(k),
            bars: rows
                .iter()
                .enumerate()
                .map(|(i, r)| [(i + 1) as f64 + bar_offset(k, NAMES.len()), vals(r)[k]])
                .collect(),
            width: 0.8 / NAMES.len() as f64 * 0.95,
            labels: rows.iter().enumerate().map(|(i, r)| label(i, r)).collect(),
        })
        .collect();
    let mut v = View::single(p);
    v.key = NAMES
        .iter()
        .enumerate()
        .map(|(k, name)| Key::tone(Tone::Index(k), Text::raw(*name)))
        .collect();
    let s = vals(&o.sum).map(|x| sig(x, 4));
    let sum = Text::with(
        "Sum: SPHA {} · COMA {} · ASTI {} · FCUR {} · DIST {} · CLA {} · CTR {} [{}]",
        &[&s[0], &s[1], &s[2], &s[3], &s[4], &s[5], &s[6], &o.unit],
    );
    Some(Figure::new(Text::new("Seidel diagram"), fx, vec![v]).note(sum))
}

// ------------------------------------------------------------------------------------- 視野の地図

/// MTF Map: 周波数と子午・球欠ごとの見方
pub(super) fn mtf_map(o: &MtfMapOut, fx: &FigureCx) -> Option<Figure> {
    let (xl, yl) = field_axes(&o.field_unit);
    let mut views = Vec::new();
    for g in &o.maps {
        for (rows, key) in [
            (&g.tangential, "{} {} tangential"),
            (&g.sagittal, "{} {} sagittal"),
        ] {
            let Some(im) = Image::from_rows(&o.x, &o.y, rows) else {
                continue;
            };
            let im = im.auto(Colormap::Viridis, Text::raw("MTF")).range(0.0, 1.0);
            views.push(image_view(
                Text::with(key, &[&sig(g.freq, 4), &o.unit]),
                xl.clone(),
                yl.clone(),
                im,
            ));
        }
    }
    if views.is_empty() {
        return None;
    }
    Some(Figure::new(Text::new("MTF map"), fx, views).warnings(&o.warnings))
}

/// 絞りごとの性能: F 値 × 像高の色の図、像高ごとの曲線、焦点移動
pub(super) fn iris_table(o: &IrisTableOut, fx: &FigureCx) -> Option<Figure> {
    if o.columns.is_empty() {
        return None;
    }
    let value = match (o.quantity, o.freq) {
        (IrisQty::Mtf, Some(f)) => Text::with("MTF at {} {}", &[&sig(f, 4), &o.freq_unit]),
        (IrisQty::Mtf, None) => Text::raw("MTF"),
        (IrisQty::Spot, _) => with_unit(Text::new("RMS spot radius"), &o.unit),
        (IrisQty::Illumination, _) => Text::new("Relative illumination"),
    };
    let name = |c: &IrisColumn| Text::raw(format!("F/{}", sig(c.f_number, 3)));
    // 前の結果・比べる相手は、同じ F 値どうし（開放はその値によらず開放どうし）を重ねる
    let id = |c: &IrisColumn| match c.f_number == o.open {
        true => "open".to_owned(),
        false => format!("F/{}", c.f_number),
    };
    // 列は等間隔に並べ、目盛りに F 値を書く（色の図は等間隔の升だけ）
    let at: Vec<f64> = (0..o.columns.len()).map(|k| k as f64).collect();
    let ticks: Vec<Tick> = (at.iter().zip(&o.columns))
        .map(|(&at, c)| Tick {
            at,
            label: name(c),
            id: id(c),
        })
        .collect();
    let stops = || Axis::new(Text::new("F-number")).ticks(ticks.clone());
    let field = with_unit(Text::new("Field"), &o.field_unit);
    let mut views = Vec::new();
    let rows: Vec<Vec<f64>> = (0..o.h.len())
        .map(|j| o.columns.iter().map(|c| c.values[j]).collect())
        .collect();
    if let Some(im) = Image::from_rows(&at, &o.field_value, &rows) {
        let im = im.auto(Colormap::Viridis, value.clone());
        let hi = match o.quantity {
            IrisQty::Spot => im.range[1].max(1e-300),
            _ => im.range[1].max(1.0),
        };
        views.push(View {
            label: Text::new("Table"),
            ..View::single(Panel {
                // 横は F 値の列なので、縦の像高と縮尺をそろえない
                equal: false,
                ..Panel::image(stops(), Axis::new(field.clone()), im.range(0.0, hi))
            })
        });
    }
    let mut p = Panel::new(
        Axis::new(field),
        Axis::new(value).include(if o.quantity == IrisQty::Spot {
            &[0.0]
        } else {
            &[0.0, 1.0]
        }),
    );
    for (i, c) in o.columns.iter().enumerate() {
        p.series
            .push(Series::xy(name(c), Tone::Index(i), &o.field_value, &c.values).id(id(c)));
    }
    views.push(View {
        label: Text::new("Against field"),
        ..View::single(p)
    });
    let moved: Vec<f64> = o.columns.iter().map(|c| c.focus_movement).collect();
    if moved.iter().any(|x| x.is_finite()) {
        let mut p = Panel::new(
            stops(),
            Axis::new(with_unit(
                Text::new("Focus movement from fully open"),
                &o.shift_unit,
            ))
            .include(&[0.0]),
        );
        p.series.push(Series::xy(
            Text::new("Best position at the center"),
            Tone::Index(0),
            &at,
            &moved,
        ));
        views.push(View {
            label: Text::new("Focus movement"),
            ..View::single(p)
        });
    }
    // F 値ごとの数: 中心の値・使える像高・焦点移動
    let dash = |x: f64, t: String| Text::raw(if x.is_finite() { t } else { "–".into() });
    let mut rows = vec![Row {
        more: vec![
            Text::new("Usable field [%]"),
            with_unit(Text::new("Focus movement"), &o.shift_unit),
        ],
        ..Row::new(Text::new("F-number"), Text::new("Center"))
    }];
    rows.extend(o.columns.iter().map(|c| {
        let used = c.usable_percent.unwrap_or(f64::NAN);
        Row {
            more: vec![
                dash(used, format!("{used:.0}")),
                dash(c.focus_movement, sig(c.focus_movement, 3)),
            ],
            ..Row::new(name(c), dash(c.values[0], sig(c.values[0], 3)))
        }
    }));
    views.push(View {
        label: Text::new("Numbers"),
        ..View::single(Panel::rows(rows))
    });
    let focus = match o.focus {
        IrisFocus::Image => Text::new("Image surface where it is"),
        IrisFocus::Open => Text::with(
            "Image surface fixed at the best position fully open ({} {})",
            &[&sig(o.columns[0].shift, 3), &o.shift_unit],
        ),
        IrisFocus::Each => Text::new("Image surface at the best position of each F-number"),
    };
    let open = format!("F/{}", sig(o.open, 4));
    let open = match (&o.state, o.open_without_state) {
        (Some(n), Some(f)) => Text::with(
            "Fully open: {}, the aperture of the state {} ({} without the state)",
            &[&open, n, &format!("F/{}", sig(f, 4))],
        ),
        _ => Text::with("Fully open: {}", &[&open]),
    };
    Some(
        Figure::new(Text::new("Performance for each F-number"), fx, views)
            .note(open)
            .note(focus)
            .warnings(&o.warnings),
    )
}

/// RMS Field Map: スポット半径・波面・ストレール比の見方
pub(super) fn rms_map(o: &RmsMapOut, fx: &FigureCx) -> Option<Figure> {
    let (xl, yl) = field_axes(&o.field_unit);
    let views: Vec<View> = [
        (Text::new("Spot radius"), &o.spot, o.unit.as_str()),
        (Text::new("Wavefront"), &o.wfe, o.wfe_unit.as_str()),
        (Text::new("Strehl ratio"), &o.strehl, ""),
    ]
    .into_iter()
    .filter_map(|(name, rows, unit)| {
        let im = Image::from_rows(&o.x, &o.y, rows)?;
        let strehl = unit.is_empty();
        let im = im.auto(Colormap::Viridis, with_unit(name.clone(), unit));
        let hi = if strehl { 1.0 } else { im.range[1].max(1e-300) };
        Some(image_view(name, xl.clone(), yl.clone(), im.range(0.0, hi)))
    })
    .collect();
    if views.is_empty() {
        return None;
    }
    Some(Figure::new(Text::new("RMS field map"), fx, views).warnings(&o.warnings))
}

/// Surface MTF: 視野ごとの見方（色の範囲は MTF の図の縦軸と同じ）
pub(super) fn surface_mtf(o: &SurfaceMtfOut, fx: &FigureCx) -> Option<Figure> {
    let (name, lo, hi) = super::figs::otf_axis(o.part, o.phase_unit);
    let c = if lo < 0.0 {
        Colormap::CoolWarm
    } else {
        Colormap::Viridis
    };
    let views: Vec<View> = o
        .surfaces
        .iter()
        .filter_map(|r| {
            let im = Image::from_rows(&r.fx, &r.fy, &r.values)?;
            Some(image_view(
                fx.field_name(r.field),
                with_unit(Text::new("Frequency x"), &o.unit),
                with_unit(Text::new("Frequency y"), &o.unit),
                im.auto(c, name.clone()).range(lo, hi),
            ))
        })
        .collect();
    if views.is_empty() {
        return None;
    }
    Some(Figure::new(Text::new("Surface MTF"), fx, views).warnings(&o.warnings))
}

/// Full-Field Aberration: 大きさ（非点・コマは向きも）の地図
pub(super) fn full_field(o: &FullFieldOut, fx: &FigureCx) -> Option<Figure> {
    let (xl, yl) = field_axes(&o.field_unit);
    let vector = !o.angle.is_empty();
    let name = match o.aberration {
        FfAberration::Defocus => Text::new("Defocus"),
        FfAberration::Astigmatism => Text::new("Astigmatism"),
        FfAberration::Coma => Text::new("Coma"),
        FfAberration::Term => Text::with(
            "Term {}",
            &[&o.terms
                .iter()
                .map(|t| format!("Z{t}"))
                .collect::<Vec<_>>()
                .join(", ")],
        ),
    };
    let mut views = Vec::new();
    let im = Image::from_rows(&o.x, &o.y, &o.value)?.least(least(&o.unit));
    let value = with_unit(name.clone(), &o.unit);
    let im = if vector {
        let im = im.auto(Colormap::Viridis, value);
        let hi = im.range[1].max(im.least).max(1e-12);
        im.range(0.0, hi)
    } else {
        im.auto(Colormap::CoolWarm, value)
    };
    views.push(image_view(
        Text::new("Magnitude"),
        xl.clone(),
        yl.clone(),
        im,
    ));
    if vector {
        if let Some(a) = Image::from_rows(&o.x, &o.y, &o.angle) {
            let a = a.auto(Colormap::CoolWarm, Text::new("Angle [deg]"));
            views.push(image_view(Text::new("Angle"), xl, yl, a));
        }
    }
    let mut f = Figure::new(Text::new("Full-field aberration"), fx, views).note(Text::of(
        "{} · average {} {}",
        vec![name.into(), sig(o.average, 4).into(), unit_arg(&o.unit)],
    ));
    f = f.warnings(&o.warnings);
    Some(f)
}

// ------------------------------------------------------------------------------------- 面の形

/// 面の量の名前（単位つき）
#[doc(hidden)]
pub fn qty_label(q: SurfQty, d: SurfDir, unit: &str) -> Text {
    let dir = match d {
        SurfDir::Tangential => Text::new("tangential"),
        SurfDir::Sagittal => Text::new("sagittal"),
        SurfDir::X => Text::raw("x"),
        SurfDir::Y => Text::raw("y"),
        SurfDir::Modulus => Text::new("modulus"),
    };
    let name = match q {
        SurfQty::Sag => Text::new("Sag"),
        SurfQty::Phase => Text::new("Phase"),
        SurfQty::Curvature => Text::of("Curvature ({})", vec![dir.into()]),
        SurfQty::Slope => Text::of("Slope ({})", vec![dir.into()]),
        SurfQty::PhaseSlope => Text::of("Phase slope ({})", vec![dir.into()]),
    };
    with_unit(name, unit)
}

/// 面の番号・コメント・引いた球の文
fn caption(surface: usize, comment: &str, sphere: Option<f64>) -> Vec<Text> {
    let mut v = vec![if comment.is_empty() {
        Text::with("Surface {}", &[&surface])
    } else {
        Text::with("Surface {} · {}", &[&surface, &comment])
    }];
    if let Some(r) = sphere {
        v.push(Text::with("Sphere removed, radius {}", &[&sig(r, 7)]));
    }
    v
}

/// 面の図: 面の量の色の図
pub(super) fn surface_map(o: &SurfaceMapOut, fx: &FigureCx) -> Option<Figure> {
    let im = Image::from_rows(&o.x, &o.y, &o.values)?;
    let im = im.auto(Colormap::Viridis, qty_label(o.data, o.dir, &o.unit));
    let v = image_view(
        Text::default(),
        Text::raw("x [mm]"),
        Text::raw("y [mm]"),
        im,
    );
    let mut f = Figure::new(Text::new("Surface map"), fx, vec![v]);
    f.notes = caption(o.surface, &o.comment, o.sphere.as_ref().map(|s| s.radius));
    f = f.note(Text::with(
        "P-V {} · RMS {}",
        &[&sig(o.pv, 4), &sig(o.rms, 4)],
    ));
    Some(f.warnings(&o.warnings))
}

/// 面の断面: 向きに沿った量の折れ線
pub(super) fn surface_section(o: &SurfaceSectionOut, fx: &FigureCx) -> Option<Figure> {
    if o.s.is_empty() {
        return None;
    }
    let name = qty_label(o.data, o.dir, &o.unit);
    let mut p = Panel::new(
        Axis::new(Text::with(
            "Position along {} deg [mm]",
            &[&sig(o.angle, 4)],
        ))
        .unit("mm"),
        Axis::new(name.clone()),
    );
    p.series
        .push(Series::xy(name, Tone::Index(0), &o.s, &o.values));
    p.legend = false;
    let mut f = Figure::new(Text::new("Surface section"), fx, vec![View::single(p)]);
    f.notes = caption(o.surface, &o.comment, o.sphere.as_ref().map(|s| s.radius));
    Some(f.warnings(&o.warnings))
}

/// Sag Table: 球からのずれ・傾きのずれ・矢高の見方
pub(super) fn sag_table(o: &SagTableOut, fx: &FigureCx) -> Option<Figure> {
    if o.y.is_empty() {
        return None;
    }
    let view = |label: &str, yl: Text, lines: Vec<(Text, &Vec<f64>, bool)>| {
        let mut p = Panel::new(Axis::new(Text::raw("y [mm]")).unit("mm"), Axis::new(yl));
        p.series = lines
            .into_iter()
            .enumerate()
            .map(|(i, (n, v, dashed))| Series::xy(n, Tone::Index(i), &o.y, v).dashed_if(dashed))
            .collect();
        View {
            label: Text::new(label),
            ..View::single(p)
        }
    };
    let mm = Text::raw("[mm]");
    let views = vec![
        view(
            "Deviation from the sphere",
            mm.clone(),
            vec![
                (Text::new("Deviation"), &o.deviation, false),
                (Text::new("Depth to remove"), &o.remove, true),
            ],
        ),
        view(
            "Slope deviation",
            Text::default(),
            vec![(Text::new("Slope deviation"), &o.slope_delta, false)],
        ),
        view(
            "Sag",
            mm,
            vec![
                (Text::new("Sag"), &o.sag, false),
                (Text::new("Sphere"), &o.bfs_sag, true),
            ],
        ),
    ];
    let mut f = Figure::new(Text::new("Sag table"), fx, views);
    f.notes = caption(o.surface, &o.comment, None);
    f = f.note(Text::with(
        "Best-fit sphere radius {}",
        &[&sig(o.bfs_radius, 7)],
    ));
    f = f.note(Text::with(
        "Max depth {} · volume {} mm³ · max slope deviation {}",
        &[
            &sig(o.max_depth, 4),
            &sig(o.volume, 4),
            &sig(o.max_slope_dev, 4),
        ],
    ));
    Some(f.warnings(&o.warnings))
}
