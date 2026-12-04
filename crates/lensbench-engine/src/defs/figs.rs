//! engine の解析の図の記述（[`lensbench_analysis::figure`]）: 干渉縞・簡易 POP と系をまたぐ POP・像の模擬。
//! 結果は JSON の形（鍵の名前）で読む（GUI・serve・Python の結果と同じ）。

use lensbench_analysis::figure::{
    sig, Axis, Colormap, Figure, FigureCx, Image, Panel, Series, Stroke, Text, Tone, View,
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
    Some(
        Figure::new(
            Text::new("Interferogram"),
            fx,
            vec![image_view(Axis::new(xl), Axis::new(yl), im)],
        )
        .note(note)
        .warnings(&warnings(v)),
    )
}

/// 簡易 POP・系をまたぐ POP: 出力の照度の色の図と、中心を通る x・y の断面
pub fn pop(v: &Value, fx: &FigureCx) -> Option<Figure> {
    let xs = f64s(&v["x"]);
    let ys = f64s(&v["y"]);
    let ix = f64s(&v["irradiance_x"]);
    let iy = f64s(&v["irradiance_y"]);
    if xs.is_empty() || xs.len() != ix.len() || ys.len() != iy.len() {
        return None;
    }
    let mut panels = Vec::new();
    let g = f64s(&v["grid_irradiance"]);
    let (nx, ny) = (xs.len(), ys.len());
    if nx >= 2 && ny >= 2 && g.len() == nx * ny {
        let rows: Vec<Vec<f64>> = g.chunks(nx).map(<[f64]>::to_vec).collect();
        if let Some(im) = Image::from_rows(&xs, &ys, &rows) {
            let im = im.auto(Colormap::Viridis, Text::new("Irradiance"));
            let [lo, hi] = im.range;
            panels.push(Panel::image(
                Axis::new(Text::raw("x [mm]")),
                Axis::new(Text::raw("y [mm]")),
                im.range(lo.min(0.0), hi),
            ));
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
    let o = &v["output"];
    let width = o["rms_width"]
        .as_array()
        .map(|a| a.iter().map(|x| n(x, 4)).collect::<Vec<_>>().join(" × "))
        .unwrap_or_else(|| n(&o["rms_width"], 4));
    let mut f = Figure::new(
        Text::new("Physical optics propagation"),
        fx,
        vec![View {
            columns: 1,
            panels,
            ..Default::default()
        }],
    )
    .note(Text::with(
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn interference_grid_rows() {
        // 2×2、j = 0 が下（y の小さい側）
        let v = json!({
            "mode": "detector", "quantity": "intensity", "nx": 2, "ny": 2,
            "top_left_pixel_center_mm": [-0.5, 0.5], "pixel_mm": 1.0,
            "grid": [1.0, 2.0, 3.0, null],
        });
        let g = interference_image(&v, true).unwrap();
        assert_eq!(g.extent, [-1.0, 1.0, -1.0, 1.0]);
        assert_eq!(g.at(-0.5, 0.5), Some(3.0));
        assert_eq!(g.at(0.5, 0.5), None);
        assert_eq!(g.at(0.5, -0.5), Some(2.0));
        assert_eq!((g.colors, g.range), (Colormap::Gray, [0.0, 3.0]));
        let p = json!({
            "mode": "pupil", "quantity": "opd", "nx": 2, "ny": 2, "pupil_min": -0.5,
            "pupil_step": 1.0, "grid": [0.0, 0.0, 1.0, -2.0],
        });
        let g = interference_image(&p, true).unwrap();
        assert_eq!(g.values, vec![1.0, -2.0, 0.0, 0.0]);
        assert_eq!(g.range, [-2.0, 2.0]);
        assert!(interference(&p, &FigureCx::default()).is_some());
        assert!(interference_image(&json!({ "nx": 2, "ny": 2 }), true).is_none());
    }

    #[test]
    fn pop_image_and_sections() {
        let v = json!({ "x": [-1.0, 0.0, 1.0], "y": [-0.5, 0.5],
            "irradiance_x": [0.0, 1.0, 0.0], "irradiance_y": [0.5, 0.5],
            "grid_irradiance": [1.0, 2.0, 3.0, 4.0, 5.0, 6.0], "output": {} });
        let f = pop(&v, &FigureCx::default()).unwrap();
        let p = &f.views[0].panels;
        assert_eq!(p.len(), 2);
        let im = p[0].image.as_ref().unwrap();
        assert_eq!(im.values, vec![4.0, 5.0, 6.0, 1.0, 2.0, 3.0]);
        assert_eq!(im.extent, [-1.5, 1.5, -1.0, 1.0]);
        assert_eq!(p[1].series.len(), 2);
    }

    #[test]
    fn image_sim_rgb() {
        let f = image_sim(
            (1, 1),
            1.0,
            [0.0, 0.0],
            &[vec![1.0], vec![0.5], vec![0.0]],
            &[],
            &FigureCx::default(),
        )
        .unwrap();
        let im = f.views[0].panels[0].image.as_ref().unwrap();
        assert_eq!(im.pixels(0.0, 1.0), vec![[255, 128, 0, 255]]);
        assert!(f.has_content());
    }
}
