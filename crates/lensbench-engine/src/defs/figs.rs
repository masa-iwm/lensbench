//! engine の解析の図の記述（[`lensbench_analysis::figure`]）: 干渉縞・簡易 POP と系をまたぐ POP・像の模擬。
//! 結果は JSON の形（鍵の名前）で読む（GUI・serve・Python の結果と同じ）。

use lensbench_analysis::figure::{
    sig, Axis, Colormap, Figure, FigureCx, Image, Panel, Row, Series, Stroke, Text, Tone, View,
};
use serde_json::Value;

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
    .auto(colors, Text::raw(q));
    let [lo, hi] = im.range;
    Some(if colors == Colormap::Gray && lo >= 0.0 {
        im.range(0.0, hi.max(1e-300))
    } else {
        im
    })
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
            Text::with(
                "{} · pupil · P-V {} · RMS {} waves",
                &[&q, &n(&v["pv_waves"], 3), &n(&v["rms_waves"], 3)],
            ),
        )
    } else {
        (
            Text::raw("x [mm]"),
            Text::raw("y [mm]"),
            Text::with(
                "{} · detector · mean visibility {}",
                &[&q, &n(&v["visibility_mean"], 3)],
            ),
        )
    };
    let mut f = Figure::new(
        Text::new("Interferogram"),
        fx,
        vec![image_view(Axis::new(xl), Axis::new(yl), im)],
    )
    .note(note);
    if let Some(t) = arms_note(v) {
        f = f.note(t);
    }
    // 偏光の追跡でない 2 本の強さは、どちらも透過率 1 とした値（光束の並びを重ねる縞は、光束ごとの透過率が入る）
    if !pupil && v["polarized"] == false && v["beams"].is_null() {
        f = f.note(Text::new(
            "Coatings, Fresnel losses and the splitting ratio are not in the intensity (turn on Polarized overlap to include them)",
        ));
    }
    Some(f.warnings(&warnings(v)))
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
                im.auto(Colormap::CoolWarm, Text::new("Phase [waves]")),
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

/// 像の模擬: 検出器の像（グレーは白黒の色の図、RGB はそのままの色）。channels はチャンネルごとの行優先（行 0 が上）
pub fn image_sim(
    (w, h): (usize, usize),
    pixel: f64,
    center: [f64; 2],
    channels: &[Vec<f64>],
    warn: &[String],
    fx: &FigureCx,
) -> Option<Figure> {
    if w == 0 || channels.is_empty() || channels.iter().any(|c| c.len() != w * h) {
        return None;
    }
    let (hw, hh) = (w as f64 * pixel / 2.0, h as f64 * pixel / 2.0);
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
        range: [0.0, 1.0],
        value: Text::new("Brightness"),
        ..Default::default()
    };
    if channels.len() >= 3 {
        im.rgb = (0..w * h)
            .map(|k| [channels[0][k], channels[1][k], channels[2][k]])
            .collect();
    } else {
        im.values = channels[0].clone();
    }
    Some(
        Figure::new(
            Text::new("Image simulation"),
            fx,
            vec![image_view(
                Axis::new(Text::raw("x [mm]")).unit("mm"),
                Axis::new(Text::raw("y [mm]")).unit("mm"),
                im,
            )],
        )
        .warnings(warn),
    )
}

/// 照度分布: 照度の地図と断面、センサがあれば画素の電子数の地図と断面
pub fn irradiance(v: &Value, fx: &FigureCx) -> Option<Figure> {
    let (xs, ys) = (f64s(&v["x"]), f64s(&v["y"]));
    let (nx, ny) = (xs.len(), ys.len());
    let [hx, hy] = [0, 1].map(|q| 0.5 * v["size_mm"][q].as_f64().unwrap_or(0.0));
    let [cx, cy] = [0, 1].map(|q| v["center_mm"][q].as_f64().unwrap_or(0.0));
    // 名前・地図・断面から 1 つの見方
    let view = |label: Text, value: Text, grid: &str, sx: &str, sy: &str| -> Option<View> {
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
        let mut cut = Panel::new(
            Axis::new(Text::new("Position [mm]")).unit("mm"),
            Axis::new(value).include(&[0.0]),
        );
        cut.series = vec![
            Series::xy(Text::new("x section"), Tone::Index(0), &xs, &ix),
            Series::xy(Text::new("y section"), Tone::Index(1), &ys, &iy).stroke(Stroke::Dashed),
        ];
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
        "irradiance_x",
        "irradiance_y",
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
        "electrons_x",
        "electrons_y",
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
    if v["method"] == "diffraction" {
        f = f.note(Text::new("Computed with diffraction"));
    }
    let d = &v["detector"];
    if d.is_object() {
        f = f.note(Text::with(
            "Sensor {} × {} mm · {} W on the sensor · mean {} W/mm²",
            &[
                &n(&d["sensor_mm"][0], 4),
                &n(&d["sensor_mm"][1], 4),
                &n(&d["on_sensor_w"], 4),
                &n(&d["mean_w_mm2"], 4),
            ],
        ));
        if d["cells"].is_array() {
            f = f.note(Text::new(
                "Electrons per pixel: average over the color and polarizer pixels (the detector values give each kind)",
            ));
        }
    }
    Some(f.warnings(&warnings(v)))
}

/// 像の模擬の JSON（width・height・pixel・center・image）から
pub fn image_sim_json(v: &Value, fx: &FigureCx) -> Option<Figure> {
    let ch: Vec<Vec<f64>> = v["image"]
        .as_array()
        .map(|a| a.iter().map(f64s).collect())
        .unwrap_or_default();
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
        &ch,
        &warnings(v),
        fx,
    )
}
