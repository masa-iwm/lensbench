//! engine の解析の図の記述（[`lensbench_analysis::figure`]）: 干渉縞・簡易 POP と系をまたぐ POP・イメージシミュレーション。
//! 結果は JSON の形（鍵の名前）で読む（GUI・serve・Python の結果と同じ）。

use lensbench_analysis::figure::{
    sig, Axis, Colormap, Figure, FigureCx, Image, Key, Panel, Row, Series, Stroke, Text, Tone, View,
};
use serde_json::{json, Value};

/// 数の並び（数でない要素は NaN）
fn f64s(v: &Value) -> Vec<f64> {
    v.as_array()
        .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect())
        .unwrap_or_default()
}

/// 数の文字（有効数字 n 桁、数でなければ空）
fn n(v: &Value, k: i32) -> String {
    v.as_f64().map(|x| sig(x, k)).unwrap_or_default()
}

/// 結果の注意
fn warnings(v: &Value) -> Vec<String> {
    v["warnings"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|w| w.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// 色の図 1 枚の見方
fn image_view(x: Axis, y: Axis, im: Image) -> View {
    View::single(Panel::image(x, y, im))
}

/// 干渉の JSON（nx・ny・grid（番号 j·nx + i、j = 0 が下）・mode・pupil_min・pupil_step・
/// top_left_pixel_center_mm・pixel_mm）の色の図（色の範囲は量から: 符号のある量は 0 を中心に、縞の強度は白黒）。
/// gray_intensity は強度を白黒にするか（quantity を書かない結果は強度で白黒）
pub fn interference_image(v: &Value, gray_intensity: bool) -> Option<Image> {
    let nx = v["nx"].as_u64()? as usize;
    let ny = v["ny"].as_u64()? as usize;
    let g = f64s(&v["grid"]);
    if nx == 0 || ny == 0 || g.len() != nx * ny {
        return None;
    }
    let mut values = Vec::with_capacity(nx * ny);
    for j in (0..ny).rev() {
        values.extend_from_slice(&g[j * nx..(j + 1) * nx]);
    }
    // 左上の画素の中心と間隔
    let (x0, ytop, d) = if v["mode"].as_str() == Some("pupil") {
        let p0 = v["pupil_min"].as_f64()?;
        let d = v["pupil_step"].as_f64()?;
        (p0, p0 + (ny as f64 - 1.0) * d, d)
    } else {
        let tl = &v["top_left_pixel_center_mm"];
        (tl[0].as_f64()?, tl[1].as_f64()?, v["pixel_mm"].as_f64()?)
    };
    let q = v["quantity"].as_str().unwrap_or("intensity");
    let colors = match q {
        "opd" | "gd" | "delta" | "aolp" | "chi" => Colormap::CoolWarm,
        "intensity" if gray_intensity || v["quantity"].is_null() => Colormap::Gray,
        _ => Colormap::Viridis,
    };
    let im = Image {
        w: nx,
        h: ny,
        values,
        extent: [
            x0 - d / 2.0,
            x0 + (nx as f64 - 0.5) * d,
            ytop - (ny as f64 - 0.5) * d,
            ytop + d / 2.0,
        ],
        ..Default::default()
    }
    .auto(colors, quantity(q));
    let [lo, hi] = im.range;
    Some(if colors == Colormap::Gray && lo >= 0.0 {
        im.range(0.0, hi.max(1e-300))
    } else {
        im
    })
}

/// 干渉縞の量の名前
fn quantity(q: &str) -> Text {
    match q {
        "intensity" => Text::new("Intensity"),
        "delta" => Text::new("Phase difference"),
        "opd" => Text::new("Path difference"),
        "visibility" => Text::new("Visibility"),
        "sample" => Text::new("Intensity of beam 1"),
        "reference" => Text::new("Intensity of beam 2"),
        _ => Text::raw(q),
    }
}

/// 干渉縞の図（瞳の上は正規化瞳座標、検出器の上は mm）
pub fn interference(v: &Value, fx: &FigureCx) -> Option<Figure> {
    let im = interference_image(v, true)?;
    let q = v["quantity"].as_str().unwrap_or("intensity");
    let pupil = v["mode"].as_str() == Some("pupil");
    let (xl, yl, note) = if pupil {
        (
            Text::new("Pupil x"),
            Text::new("Pupil y"),
            Text::of(
                "{} · pupil · P-V {} · RMS {} waves",
                vec![
                    quantity(q).into(),
                    n(&v["pv_waves"], 3).into(),
                    n(&v["rms_waves"], 3).into(),
                ],
            ),
        )
    } else {
        (
            Text::raw("x [mm]"),
            Text::raw("y [mm]"),
            Text::of(
                "{} · detector · mean visibility {}",
                vec![quantity(q).into(), n(&v["visibility_mean"], 3).into()],
            ),
        )
    };
    let mut f = Figure::new(
        Text::new("Interferogram"),
        fx,
        vec![image_view(Axis::new(xl), Axis::new(yl), im)],
    );
    // 差と縞の本数を先に（低いカードでは下の行が隠れる）
    for t in [arms_note(v), fringes_note(v)].into_iter().flatten() {
        f = f.note(t);
    }
    f = f.note(note);
    // 偏光の追跡でない 2 本の強さは、どちらも透過率 1 とした値（光束の並びを重ねる縞は、光束ごとの透過率が入る）
    if !pupil && v["polarized"] == false && v["beams"].is_null() {
        f = f.note(Text::new(
            "Coatings, Fresnel losses and the splitting ratio are not in the intensity (turn on Polarized overlap to include them)",
        ));
    }
    Some(f.warnings(&warnings(v)))
}

/// 検出面の幅・高さに並ぶ、傾きの差による縞の本数（波面の曲がりの分は入らない）
fn fringes_note(v: &Value) -> Option<Text> {
    let um = v["wavelength_um"].as_f64()?;
    let tilt = f64s(&v["tilt_difference_deg"]);
    let across = |n: &Value, tilt: Option<&f64>| {
        let mm = n.as_f64()? * v["pixel_mm"].as_f64()?;
        Some(mm * tilt?.to_radians().sin().abs() / (um * 1e-3))
    };
    let nx = across(&v["nx"], tilt.first())?;
    let ny = across(&v["ny"], tilt.get(1))?;
    let n = |x: f64| sig(if x < 1e-3 { 0.0 } else { x }, 3);
    Some(Text::with(
        "Tilt fringes: {} across the width, {} across the height",
        &[&n(nx), &n(ny)],
    ))
}

/// 重ねた 2 本の光束の名前と、主光線の光路長・傾きの差（参照球との縞・主光線の届かない光束では None）
fn arms_note(v: &Value) -> Option<Text> {
    let path = v["path_difference_mm"].as_f64()?;
    let tilt = f64s(&v["tilt_difference_deg"]);
    let size = tilt.first()?.hypot(*tilt.get(1)?);
    // 追跡の丸めを 0 と見せる
    let zero = |x: f64, min: f64| if x.abs() < min { 0.0 } else { x };
    Some(Text::with(
        "{} − {}: path difference {} mm · tilt difference {}°",
        &[
            &v["beam1"].as_str()?,
            &v["beam2"].as_str()?,
            &sig(zero(path, 1e-9), 6),
            &sig(zero(size, 1e-9), 3),
        ],
    ))
}

/// 簡易 POP・系をまたぐ POP: 出力の照度の色の図と、中心を通る x・y の断面。位相の格子（grid_phase）があれば
/// 位相の色の図と断面の見方、Zernike（zernike）があれば係数の表の見方を足す
pub fn pop(v: &Value, fx: &FigureCx) -> Option<Figure> {
    let xs = f64s(&v["x"]);
    let ys = f64s(&v["y"]);
    let ix = f64s(&v["irradiance_x"]);
    let iy = f64s(&v["irradiance_y"]);
    if xs.is_empty() || xs.len() != ix.len() || ys.len() != iy.len() {
        return None;
    }
    let (nx, ny) = (xs.len(), ys.len());
    let xy_axes = || {
        (
            Axis::new(Text::raw("x [mm]")),
            Axis::new(Text::raw("y [mm]")),
        )
    };
    let mut panels = Vec::new();
    let g = f64s(&v["grid_irradiance"]);
    if nx >= 2 && ny >= 2 && g.len() == nx * ny {
        let rows: Vec<Vec<f64>> = g.chunks(nx).map(<[f64]>::to_vec).collect();
        if let Some(im) = Image::from_rows(&xs, &ys, &rows) {
            let im = im.auto(Colormap::Viridis, Text::new("Irradiance"));
            let [lo, hi] = im.range;
            let (ax, ay) = xy_axes();
            panels.push(Panel::image(ax, ay, im.range(lo.min(0.0), hi)));
        }
    }
    let mut cut = Panel::new(
        Axis::new(Text::new("Position [mm]")).unit("mm"),
        Axis::new(Text::new("Irradiance [W/mm²]")).include(&[0.0]),
    );
    cut.series = vec![
        Series::xy(Text::new("x section"), Tone::Index(0), &xs, &ix),
        Series::xy(Text::new("y section"), Tone::Index(1), &ys, &iy).stroke(Stroke::Dashed),
    ];
    panels.push(cut);
    let mut views = vec![View {
        label: Text::new("Irradiance"),
        columns: 1,
        panels,
        ..Default::default()
    }];
    // 位相 [波]（2 次元でつないだ地図。断面も地図の中心の行・列から取って、地図と同じ 2π の基準にする）
    let gp = f64s(&v["grid_phase"]);
    if nx >= 2 && ny >= 2 && gp.len() == nx * ny {
        let waves: Vec<f64> = gp
            .iter()
            .map(|p| p / (2.0 * std::f64::consts::PI))
            .collect();
        let rows: Vec<Vec<f64>> = waves.chunks(nx).map(<[f64]>::to_vec).collect();
        let mut panels = Vec::new();
        if let Some(im) = Image::from_rows(&xs, &ys, &rows) {
            let (ax, ay) = xy_axes();
            panels.push(Panel::image(
                ax,
                ay,
                // 平らな位相の丸めの誤差を縞のように塗らない
                im.least(1e-6)
                    .auto(Colormap::CoolWarm, Text::new("Phase [waves]")),
            ));
        }
        let px: Vec<f64> = rows[ny / 2].clone();
        let py: Vec<f64> = rows.iter().map(|r| r[nx / 2]).collect();
        let mut cut = Panel::new(
            Axis::new(Text::new("Position [mm]")).unit("mm"),
            Axis::new(Text::new("Phase [waves]")),
        );
        cut.series = vec![
            Series::xy(Text::new("x section"), Tone::Index(0), &xs, &px),
            Series::xy(Text::new("y section"), Tone::Index(1), &ys, &py).stroke(Stroke::Dashed),
        ];
        panels.push(cut);
        views.push(View {
            label: Text::new("Phase"),
            notes: vec![Text::new(
                "Phase without the pilot beam (its tilt and sphere), connected in 2D; blank below 1e-3 of the peak irradiance",
            )],
            columns: 1,
            panels,
            ..Default::default()
        });
    }
    let z = &v["zernike"];
    if let Some(coef) = z["coef"].as_array() {
        let mut rows = vec![
            Row::new(
                Text::new("RMS (piston removed)"),
                Text::raw(n(&z["rms"], 4)),
            ),
            Row::new(
                Text::new("Fit residual RMS"),
                Text::raw(n(&z["rms_residual"], 4)),
            ),
        ];
        rows.extend(
            coef.iter()
                .enumerate()
                .map(|(j, c)| Row::new(Text::raw(format!("Z{}", j + 1)), Text::raw(n(c, 4)))),
        );
        let mut p = Panel::rows(rows);
        p.head = vec![Text::new("Term"), Text::new("Coefficient [waves]")];
        views.push(View {
            label: Text::new("Zernike"),
            notes: vec![Text::with(
                "Standard terms weighted by the irradiance, in the circle at {}, {} mm with radius {} mm",
                &[&n(&z["center"][0], 4), &n(&z["center"][1], 4), &n(&z["radius"], 4)],
            )],
            columns: 1,
            panels: vec![p],
            ..Default::default()
        });
    }
    let o = &v["output"];
    let width = o["rms_width"]
        .as_array()
        .map(|a| a.iter().map(|x| n(x, 4)).collect::<Vec<_>>().join(" × "))
        .unwrap_or_else(|| n(&o["rms_width"], 4));
    let mut f = Figure::new(Text::new("Physical optics propagation"), fx, views).note(Text::with(
        "After surface {}: {} mm · {} · power {} · RMS width {} mm",
        &[
            &v["surface"],
            &n(&v["distance"], 4),
            &v["method"].as_str().unwrap_or_default(),
            &n(&o["power"], 4),
            &width,
        ],
    ));
    if o["m2"].is_array() {
        let p2 = |k: &str| format!("{} × {}", n(&o[k][0], 4), n(&o[k][1], 4));
        f = f.note(Text::with(
            "D4σ {} mm · M² {} · waist {} mm at {} mm · 86% encircled radius {} mm",
            &[
                &p2("d4s"),
                &p2("m2"),
                &p2("waist"),
                &p2("waist_z"),
                &n(&v["encircled"]["r86"], 4),
            ],
        ));
    }
    Some(f.warnings(&warnings(v)))
}

/// イメージシミュレーション: 検出器の像（グレーは白黒の色の図、RGB はそのままの色）。display は白にする値とガンマ、source は
/// 元の画像の細かさ（結果の JSON の同じ名前の欄）。channels はチャンネルごとの行優先（行 0 が上）
pub fn image_sim(
    (w, h): (usize, usize),
    pixel: f64,
    center: [f64; 2],
    (channels, corrected): (&[Vec<f64>], Option<&[Vec<f64>]>),
    (display, source): (Value, Value),
    warn: &[String],
    fx: &FigureCx,
) -> Option<Figure> {
    let whole = |c: &[Vec<f64>]| !c.is_empty() && c.iter().all(|c| c.len() == w * h);
    if w == 0 || !whole(channels) {
        return None;
    }
    let (hw, hh) = (w as f64 * pixel / 2.0, h as f64 * pixel / 2.0);
    let show = super::imagesim::Display::of(&display);
    let picture = |channels: &[Vec<f64>]| {
        let mut im = Image {
            w,
            h,
            extent: [
                center[0] - hw,
                center[0] + hw,
                center[1] - hh,
                center[1] + hh,
            ],
            colors: Colormap::Gray,
            range: [0.0, show.white],
            gamma: (show.gamma != 1.0).then_some(show.gamma),
            value: Text::new("Brightness"),
            ..Default::default()
        };
        if channels.len() >= 3 {
            im.rgb = (0..w * h)
                .map(|k| [0, 1, 2].map(|c| show.show(channels[c][k])))
                .collect();
        } else {
            im.values = channels[0].clone();
        }
        Panel::image(
            Axis::new(Text::raw("x [mm]")).unit("mm"),
            Axis::new(Text::raw("y [mm]")).unit("mm"),
            im,
        )
    };
    let mut panels = vec![picture(channels)];
    if let Some(c) = corrected.filter(|c| whole(c)) {
        panels[0].title = Some(Text::new("Before the correction"));
        let mut p = picture(c);
        p.title = Some(Text::new("After the correction"));
        panels.push(p);
    }
    let view = View {
        columns: panels.len(),
        panels,
        ..Default::default()
    };
    let mut notes = Vec::new();
    if let (Some(f), Some(l)) = (
        source["finest_lw_ph"].as_f64(),
        source["finest_lp_mm"].as_f64(),
    ) {
        let (lw, lp) = (sig(f, 4).into(), sig(l, 4).into());
        // 元の画像の画素より細かい線は、画像の中で灰色につぶれている
        notes.push(if source["height"].as_f64().is_some_and(|h| h < f.floor()) {
            Text::of(
                "Finest lines of the chart: {} LW/PH ({} lp/mm in the image); they need a chart {} pixels high",
                vec![lw, lp, format!("{:.0}", f.ceil()).into()],
            )
        } else {
            Text::of(
                "Finest lines of the chart: {} LW/PH ({} lp/mm in the image)",
                vec![lw, lp],
            )
        });
    }
    if let (Some(p), Some(l)) = (source["pixel"].as_f64(), source["limit_lp_mm"].as_f64()) {
        notes.push(Text::of(
            "Source image: {} × {} pixels of {} µm in the image (lines up to {} lp/mm)",
            vec![
                source["width"].to_string().into(),
                source["height"].to_string().into(),
                sig(p * 1e3, 4).into(),
                sig(l, 4).into(),
            ],
        ));
    }
    if show.white != 1.0 {
        notes.push(Text::of(
            "Shown with {} as white",
            vec![sig(show.white, 4).into()],
        ));
    }
    let fig = notes.into_iter().fold(
        Figure::new(Text::new("Image simulation"), fx, vec![view]).warnings(warn),
        Figure::note,
    );
    Some(fig)
}

/// 照度分布: 照度の地図と断面、センサがあれば画素の電子数の地図と断面
pub fn irradiance(v: &Value, fx: &FigureCx) -> Option<Figure> {
    let (xs, ys) = (f64s(&v["x"]), f64s(&v["y"]));
    let (nx, ny) = (xs.len(), ys.len());
    let [hx, hy] = [0, 1].map(|q| 0.5 * v["size_mm"][q].as_f64().unwrap_or(0.0));
    let [cx, cy] = [0, 1].map(|q| v["center_mm"][q].as_f64().unwrap_or(0.0));
    let d = &v["detector"];
    let num = |k: &str| d[k].as_f64();
    // 画素のあふれる電子数（飽和までの時間と、露光時間・その間の電子数から）
    let full = (|| Some(num("peak_pixel_e")? * num("saturation_s")? / num("exposure_s")?))();
    // 名前・地図・断面と、値の上限から 1 つの見方
    let view = |label: Text,
                value: Text,
                grid: &str,
                [sx, sy]: [&str; 2],
                limit: Option<f64>|
     -> Option<View> {
        let g = f64s(&v[grid]);
        let (ix, iy) = (f64s(&v[sx]), f64s(&v[sy]));
        if nx == 0 || ny == 0 || g.len() != nx * ny || ix.len() != nx || iy.len() != ny {
            return None;
        }
        let top = g.iter().copied().fold(0.0, f64::max);
        let rows: Vec<Vec<f64>> = g.chunks(nx).map(<[f64]>::to_vec).collect();
        let mut im = Image::from_rows(&xs, &ys, &rows)?;
        // 升が 1 つの向きは座標から幅が決まらないので、窓の大きさから
        im.extent = [cx - hx, cx + hx, cy - hy, cy + hy];
        im.colors = Colormap::Viridis;
        im.range = [0.0, if top > 0.0 { top } else { 1.0 }];
        im.value = value.clone();
        im.limit = limit;
        let mut cut = Panel::new(
            Axis::new(Text::new("Position [mm]")).unit("mm"),
            Axis::new(value).include(&[0.0]),
        );
        cut.series = vec![
            Series::xy(Text::new("x section"), Tone::Index(0), &xs, &ix),
            Series::xy(Text::new("y section"), Tone::Index(1), &ys, &iy).stroke(Stroke::Dashed),
        ];
        // 上限に近いときだけ線を引く（遠いと曲線がつぶれる）
        if let Some(at) = limit.filter(|l| top > 0.5 * l) {
            let ends = [(cx - hx).min(cy - hy), (cx + hx).max(cy + hy)];
            let s = Series::xy(Text::new("Full well"), Tone::Ref, &ends, &[at, at]);
            cut.series.push(s.stroke(Stroke::Dotted));
        }
        let (ax, ay) = (
            Axis::new(Text::raw("x [mm]")).unit("mm"),
            Axis::new(Text::raw("y [mm]")).unit("mm"),
        );
        Some(View {
            label,
            columns: 1,
            panels: vec![Panel::image(ax, ay, im), cut],
            ..Default::default()
        })
    };
    let mut views = vec![view(
        Text::new("Irradiance"),
        Text::new("Irradiance [W/mm²]"),
        "grid_irradiance",
        ["irradiance_x", "irradiance_y"],
        None,
    )?];
    let per_s = v["electrons_unit"] == "e⁻/s";
    views.extend(view(
        Text::new("Electrons per pixel"),
        if per_s {
            Text::new("Electrons per pixel [e⁻/s]")
        } else {
            Text::new("Electrons per pixel [e⁻]")
        },
        "grid_electrons",
        ["electrons_x", "electrons_y"],
        full.filter(|_| !per_s),
    ));
    let mut f = Figure::new(Text::new("Irradiance distribution"), fx, views).note(Text::with(
        "Power {} W on the image surface · {} W in the map · peak {} W/mm² · sections through {}, {} mm",
        &[
            &n(&v["arrived_w"], 4),
            &n(&v["in_map_w"], 4),
            &n(&v["peak_w_mm2"], 4),
            &n(&v["section_at_mm"][0], 4),
            &n(&v["section_at_mm"][1], 4),
        ],
    ));
    // どの光源・状態・経路・検出器の結果か（カードを並べたときに取り違えない）
    let from = [&v["source"]["id"], &v["state"], &v["path"], &d["id"]];
    let from: Vec<&str> = from.iter().filter_map(|x| x.as_str()).collect();
    if !from.is_empty() {
        f.notes.insert(0, Text::raw(from.join(" → ")));
    }
    if v["method"] == "diffraction" {
        f = f.note(Text::new("Computed with diffraction"));
    }
    if d.is_object() {
        if let (Some(e), Some(t), Some(full)) = (num("peak_pixel_e"), num("exposure_s"), full) {
            let part = n(&json!(100.0 * e / full), 3);
            let a: [&dyn std::fmt::Display; 3] = [&n(&json!(e), 4), &part, &n(&json!(t), 4)];
            if d["saturated"] == true {
                // 図の上に必ず出るように、いちばん前へ
                let t = Text::with("⚠ Saturated: the brightest pixel would collect {} e⁻, {} % of its full well, in {} s (red in the electron map: pixels over the full well)", &a);
                f.notes.insert(0, t);
            } else {
                let t = "Brightest pixel: {} e⁻, {} % of its full well, in {} s";
                f = f.note(Text::with(t, &a));
            }
        }
        f = f.note(Text::with(
            "Sensor {} × {} mm · {} W on the sensor · mean {} W/mm²",
            &[
                &n(&d["sensor_mm"][0], 4),
                &n(&d["sensor_mm"][1], 4),
                &n(&d["on_sensor_w"], 4),
                &n(&d["mean_w_mm2"], 4),
            ],
        ));
        // 図の最大と最も明るい画素の電子数は、平均する広さが違うぶんずれる
        let (c, b) = (&v["cell_pixels"], &d["bin_pixels"]);
        if c.is_array() && b.is_array() && c != b {
            f = f.note(Text::with(
                "The electron map averages over cells of {} × {} pixels and the brightest pixel over boxes of {} × {} pixels, so their maxima can differ slightly",
                &[&n(&c[0], 3), &n(&c[1], 3), &n(&b[0], 3), &n(&b[1], 3)],
            ));
        }
        if d["cells"].is_array() {
            f = f.note(Text::new(
                "Electrons per pixel: average over the color and polarizer pixels (the detector values give each kind)",
            ));
        }
    }
    Some(f.warnings(&warnings(v)))
}

/// イメージシミュレーションの JSON（width・height・pixel・center・image）から
pub fn image_sim_json(v: &Value, fx: &FigureCx) -> Option<Figure> {
    let planes =
        |v: &Value| -> Option<Vec<Vec<f64>>> { Some(v.as_array()?.iter().map(f64s).collect()) };
    let ch = planes(&v["image"]).unwrap_or_default();
    let c = f64s(&v["center"]);
    image_sim(
        (
            v["width"].as_u64()? as usize,
            v["height"].as_u64()? as usize,
        ),
        v["pixel"].as_f64().unwrap_or(1.0),
        [
            c.first().copied().unwrap_or(0.0),
            c.get(1).copied().unwrap_or(0.0),
        ],
        (&ch, planes(&v["corrected"]).as_deref()),
        (v["display"].clone(), v["source"].clone()),
        &warnings(v),
        fx,
    )
}

/// 機構のケラレ: 視野・波長ごとの割合の表と、瞳のどこがどの部品で切れるかの図。部品の収まりは注意に出す
pub(super) fn mech_check(v: &Value, fx: &FigureCx) -> Option<Figure> {
    let rows = v["results"].as_array().filter(|r| !r.is_empty())?;
    let list = |x: &Value| x.as_array().cloned().unwrap_or_default();
    let parts: Vec<String> = (list(&v["parts"]).iter())
        .map(|p| p["name"].as_str().unwrap_or("?").to_string())
        .collect();
    let nums =
        |x: &Value| -> Vec<f64> { list(x).iter().filter_map(Value::as_f64).collect::<Vec<_>>() };
    let pct = |x: &Value| Text::raw(x.as_f64().map_or("—".into(), |x| format!("{x:.1}")));
    let at = |r: &Value| {
        let k = |key: &str| r[key].as_u64().unwrap_or(0) as usize;
        Text::of(
            "{} · {}",
            vec![
                fx.field_name(k("field")).into(),
                fx.wave_name(k("wave")).into(),
            ],
        )
    };
    let stopped = (rows.iter()).any(|r| r["failed_pct"].as_f64().is_some_and(|x| x > 0.0));
    let table = rows.iter().map(|r| {
        let mut row = Row::new(at(r), pct(&r["passed_pct"]));
        row.more.push(pct(&r["optical_pct"]));
        if stopped {
            row.more.push(pct(&r["failed_pct"]));
        }
        let first = list(&r["parts"]);
        row.more.extend(first.iter().map(|p| pct(&p["first_pct"])));
        row
    });
    let mut table = Panel::rows(table.collect());
    table.head = vec![
        Text::new("Field, wavelength"),
        Text::new("Passes [%]"),
        Text::new("Aperture [%]"),
    ];
    if stopped {
        table.head.push(Text::new("Stopped [%]"));
    }
    (table.head).extend(parts.iter().map(|p| Text::raw(format!("{p} [%]"))));

    // 瞳の点の色: 通る・開口・止まる・最初に切った部品（部品は、通る・止まるの色と重ならない並びの色）
    const PARTS: [usize; 5] = [0, 2, 4, 5, 6];
    let (px, py) = (nums(&v["pupil"]["px"]), nums(&v["pupil"]["py"]));
    let mut kinds: Vec<(i64, Tone, Text)> = vec![
        (0, Tone::Index(1), Text::new("Reaches the image")),
        (-1, Tone::Ref, Text::new("Vignetted by an aperture")),
        (-2, Tone::Index(3), Text::new("Trace stopped")),
    ];
    let name = |(k, p): (usize, &String)| {
        (
            k as i64 + 1,
            Tone::Index(PARTS[k % PARTS.len()]),
            Text::raw(p),
        )
    };
    kinds.extend(parts.iter().enumerate().map(name));
    let states: Vec<Vec<i64>> = (rows.iter())
        .map(|r| list(&r["state"]).iter().filter_map(Value::as_i64).collect())
        .collect();
    let panels = rows.iter().zip(&states).map(|(r, st)| {
        let mut p = Panel {
            title: Some(at(r)),
            equal: true,
            legend: false,
            ..Panel::new(
                Axis::new(Text::raw("Px")).range(-1.0, 1.0),
                Axis::new(Text::raw("Py")).range(-1.0, 1.0),
            )
        };
        for (q, tone, name) in &kinds {
            let pts: Vec<[f64; 2]> = (px.iter().zip(&py).zip(st))
                .filter(|(_, s)| *s == q)
                .map(|((x, y), _)| [*x, *y])
                .collect();
            if !pts.is_empty() {
                p.series.push(Series::new(name.clone(), *tone, pts).dots());
            }
        }
        p
    });
    let pupil = View {
        label: Text::new("Pupil"),
        columns: 3,
        panels: panels.collect(),
        key: (kinds.iter())
            .filter(|(q, ..)| *q == 0 || states.iter().flatten().any(|s| s == q))
            .map(|(_, tone, name)| Key::tone(*tone, name.clone()))
            .collect(),
        ..Default::default()
    };
    let table = View {
        label: Text::new("Table"),
        ..View::single(table)
    };
    let note = if v["mech_clip"] == true {
        Text::new(
            "The other analyses also vignette rays at the mechanical parts (system properties).",
        )
    } else {
        Text::new("The other analyses do not vignette rays at the mechanical parts (system properties). The layout draws the clipped rays faint.")
    };
    let fit: Vec<String> = (list(&v["fit"]).iter())
        .filter_map(|f| f["message"].as_str().map(str::to_string))
        .collect();
    let title = Text::new("Mechanical vignetting");
    Some(
        Figure::new(title, fx, vec![table, pupil])
            .note(Text::new(
                "Share of the pupil: rays that pass, and rays cut first by an aperture or by each part",
            ))
            .note(note)
            .warnings(&fit),
    )
}
