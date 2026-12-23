//! 画面の写しの切り出しと PNG

/// 画面の写し（ColorImage）の矩形 r（画面の点）を切り出す
pub fn crop_image(img: &egui::ColorImage, r: egui::Rect, ppp: f32) -> Option<egui::ColorImage> {
    let [w, h] = img.resolution();
    let x0 = ((r.left() * ppp).round().max(0.0) as usize).min(w);
    let y0 = ((r.top() * ppp).round().max(0.0) as usize).min(h);
    let x1 = ((r.right() * ppp).round().max(0.0) as usize).min(w);
    let y1 = ((r.bottom() * ppp).round().max(0.0) as usize).min(h);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let mut px = Vec::with_capacity((x1 - x0) * (y1 - y0));
    for y in y0..y1 {
        px.extend_from_slice(&img.pixels()[y * w + x0..y * w + x1]);
    }
    Some(egui::ColorImage::new([x1 - x0, y1 - y0], px))
}

/// 画像の下に文 lines を幅いっぱいで折り返して書き足す（画面と同じ字形と ppp、色は字 fg・地 bg）
pub fn with_text(
    ctx: &egui::Context,
    img: egui::ColorImage,
    lines: &[String],
    (fg, bg): (egui::Color32, egui::Color32),
) -> egui::ColorImage {
    const PAD: f32 = 8.0;
    let ppp = ctx.pixels_per_point();
    let [w, h] = img.resolution();
    if lines.is_empty() || w == 0 {
        return img;
    }
    let wrap = (w as f32 / ppp - 2.0 * PAD).max(1.0);
    let (rows, atlas) = ctx.fonts_mut(|f| {
        let font = egui::FontId::proportional(12.0);
        let mut rows = Vec::new();
        for t in lines {
            rows.push(f.layout(t.clone(), font.clone(), egui::Color32::WHITE, wrap));
        }
        (rows, f.image())
    });
    let tall: f32 = rows.iter().map(|g| g.size().y + PAD).sum::<f32>() + PAD;
    let new_h = h + (tall * ppp).ceil() as usize;
    let mut px = img.pixels().to_vec();
    px.resize(w * new_h, bg);
    let aw = atlas.resolution()[0];
    let mut top = h as f32 / ppp + PAD;
    for g in &rows {
        for r in &g.rows {
            let at = r.pos + egui::vec2(PAD, top);
            // 字 1 つは 4 点の矩形で、字形の表の同じ大きさの所を指す
            let glyphs = &r.visuals.mesh.vertices[r.visuals.glyph_vertex_range.clone()];
            for q in glyphs.as_chunks::<4>().0 {
                let mut to = egui::Rect::NOTHING;
                let mut uv = egui::Rect::NOTHING;
                for v in q {
                    to.extend_with(v.pos + at.to_vec2());
                    uv.extend_with(v.uv);
                }
                let (x0, y0) = ((to.min.x * ppp).round(), (to.min.y * ppp).round());
                for dy in 0..uv.height().round() as usize {
                    for dx in 0..uv.width().round() as usize {
                        let (x, y) = (x0 + dx as f32, y0 + dy as f32);
                        if x < 0.0 || x >= w as f32 || y < 0.0 || y >= new_h as f32 {
                            continue;
                        }
                        let k = (uv.min.y as usize + dy) * aw + uv.min.x as usize + dx;
                        let Some(a) = atlas.pixels().get(k) else {
                            continue;
                        };
                        let p = &mut px[y as usize * w + x as usize];
                        *p = p.lerp_to_gamma(fg, f32::from(a.a()) / 255.0);
                    }
                }
            }
        }
        top += g.size().y + PAD;
    }
    egui::ColorImage::new([w, new_h], px)
}

/// ColorImage を PNG のバイト列に
pub fn png_bytes(img: &egui::ColorImage) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    {
        let mut enc = png::Encoder::new(
            &mut buf,
            img.resolution()[0] as u32,
            img.resolution()[1] as u32,
        );
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().map_err(|e| e.to_string())?;
        let raw: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
        w.write_image_data(&raw).map_err(|e| e.to_string())?;
    }
    Ok(buf)
}

/// 画面の写しを頼む。届いた画像は [`take_screenshot`] で受け取る（egui 0.37 から写しは呼び返しで届く）
pub fn request_screenshot(ctx: &egui::Context) {
    let c = ctx.clone();
    ctx.request_screenshot(move |img| put_screenshot(&c, img));
}

/// 画面の写しを置く（[`take_screenshot`] で受け取る）
pub fn put_screenshot(ctx: &egui::Context, img: std::sync::Arc<egui::ColorImage>) {
    ctx.data_mut(|d| d.insert_temp(shot_id(), img));
    ctx.request_repaint();
}

/// 届いた画面の写し（まだなら None。一度受け取ると消える）
pub fn take_screenshot(ctx: &egui::Context) -> Option<std::sync::Arc<egui::ColorImage>> {
    ctx.data_mut(|d| d.remove_temp::<std::sync::Arc<egui::ColorImage>>(shot_id()))
}

fn shot_id() -> egui::Id {
    egui::Id::unique("lensbench-screenshot")
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, ColorImage};

    /// 文は絵の下に、折り返して全部入る。絵はそのまま
    #[test]
    fn text_goes_below_the_image() {
        let ctx = egui::Context::default();
        let (fg, bg) = (Color32::WHITE, Color32::BLACK);
        let mut out = Vec::new();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let img = || ColorImage::filled([200, 50], Color32::RED);
            let of = |t: &[String]| with_text(ui.ctx(), img(), t, (fg, bg));
            let one = "a short line".to_string();
            let long = "words that need more than one line to be read in full ".repeat(4);
            out = vec![
                of(&[]),
                of(std::slice::from_ref(&one)),
                of(&[one.clone(), long]),
            ];
        });
        let h: Vec<usize> = out.iter().map(|i| i.resolution()[1]).collect();
        assert!(h[0] == 50 && h[1] > 60 && h[2] > h[1] + 60, "{h:?}");
        for i in &out {
            assert!(i.pixels()[..200 * 50].iter().all(|p| *p == Color32::RED));
        }
        // 書いた字の行が、地の色と違う画素で下まで続く
        let ink = |i: &ColorImage, y: usize| i.pixels()[y * 200..][..200].iter().any(|p| *p != bg);
        assert!((50..h[1]).any(|y| ink(&out[1], y)));
        assert!((h[2] - 30..h[2]).any(|y| ink(&out[2], y)));
    }
}
