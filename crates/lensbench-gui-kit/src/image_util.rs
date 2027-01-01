//! 画面の写しの切り出しと PNG

use lensbench_gui_base::image_back::ImageBack;

/// 画面の写し（ColorImage）の矩形 r（画面の点）を切り出す
fn crop_image(img: &egui::ColorImage, r: egui::Rect, ppp: f32) -> Option<egui::ColorImage> {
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

/// 画面の外で描いた画像: 大きさ `size` [点] の紙（地の色 `back`）に `body` で描き、1 点を `ppp` 画素にする。フォントは
/// 画面と同じ。描画は CPU の上で（画面の写しと違い、窓の大きさ・ほかの物の重なりに依らない）
pub fn render(
    ctx: &egui::Context,
    size: egui::Vec2,
    ppp: f32,
    back: egui::Color32,
    mut body: impl FnMut(&mut egui::Ui),
) -> egui::ColorImage {
    let page = egui::Context::default();
    page.data_mut(|d| d.insert_temp(page_id(), true));
    page.set_fonts(ctx.fonts(|f| f.definitions().clone()));
    let mut raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        ..Default::default()
    };
    raw.viewports
        .entry(raw.viewport_id)
        .or_default()
        .native_pixels_per_point = Some(ppp);
    let out = page.run_ui(raw, |ui| body(ui));
    // 字体の表と、描く間に作った画像（色の図など）
    let mut made = std::collections::HashMap::new();
    for (id, sent) in &out.textures_delta.set {
        let tex: &mut egui::ColorImage = made.entry(*id).or_default();
        for d in sent {
            let egui::ImageData::Color(im) = &d.image;
            match d.pos {
                None => *tex = egui::ColorImage::clone(im),
                Some([x, y]) => {
                    let ([w, h], aw) = (im.resolution(), tex.resolution()[0]);
                    for j in 0..h {
                        let to = (y + j) * aw + x;
                        tex.pixels_mut()[to..to + w]
                            .copy_from_slice(&im.pixels()[j * w..(j + 1) * w]);
                    }
                }
            }
        }
    }
    let dims = [size.x, size.y].map(|v| (v * ppp).round().max(1.0) as usize);
    let mut img = egui::ColorImage::filled(dims, back);
    for p in page.tessellate(out.shapes, out.pixels_per_point) {
        if let egui::epaint::Primitive::Mesh(m) = &p.primitive {
            let Some(tex) = made.get(&m.texture_id) else {
                continue;
            };
            for t in m.indices.as_chunks::<3>().0 {
                let t = t.map(|i| m.vertices[i as usize]);
                fill(&mut img, tex, t, p.clip_rect, out.pixels_per_point);
            }
        }
    }
    img
}

fn page_id() -> egui::Id {
    egui::Id::unique("lensbench-off-screen-page")
}

/// [`render`] の紙の上に描いているか（地は紙の色なので、図は自分の地を塗らない。GPU でも描けない）
pub fn off_screen(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(page_id())).unwrap_or(false)
}

/// 図 `resp` を、同じ大きさで画面の外に描き直した画像（背景 `back`、1 点を `ppp` 画素に）。`draw` には、色を決めた ui と、
/// 図の覚え（見る向きなど）を写した同じ番号の図を渡す。ポインタは無い
pub fn redraw_figure(
    ui: &egui::Ui,
    resp: &egui::Response,
    back: ImageBack,
    ppp: f32,
    mut draw: impl FnMut(&mut egui::Ui, &egui::Response),
) -> egui::ColorImage {
    let size = resp.rect.size();
    redraw_page(ui, size, back, ppp, |ui| {
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let resp = ui.interact(rect, resp.id, egui::Sense::hover());
        draw(ui, &resp);
    })
}

/// 中身の多いカードの図 `draw` を、スクロールで隠れた所も全部、大きさ `card` のカードに出すのと同じ組み方で画面の外に描いた
/// 画像。下に文 `notes` を足す。幅が [`PICTURE`] 画素に足りなければ、その分細かく描く（資料に貼っても字が読めるように）
pub fn whole_figure(
    ui: &egui::Ui,
    card: egui::Vec2,
    back: ImageBack,
    notes: &[String],
    mut draw: impl FnMut(&mut egui::Ui),
) -> egui::ColorImage {
    const PAD: f32 = 8.0;
    let ui_scope = ui.scope_id();
    let full = std::cell::Cell::new(egui::Vec2::ZERO);
    let mut page = |size: egui::Vec2, ppp: f32| {
        redraw_page(ui, size, back, ppp, |ui| {
            let room = egui::Rect::from_min_size(egui::pos2(PAD, PAD), card);
            let r = ui.scope_builder(
                egui::UiBuilder::new().scope_id(ui_scope).max_rect(room),
                |ui| {
                    ui.set_width(card.x);
                    draw(ui);
                    for t in notes {
                        ui.label(egui::RichText::new(t).small());
                    }
                },
            );
            full.set(r.response.rect.max.to_vec2() + egui::Vec2::splat(PAD));
        })
    };
    let w = card.x + 2.0 * PAD;
    let screen = ui.ctx().pixels_per_point();
    // 高さを測るだけ。字の高さは画素に丸めるので、粗く描いて測ると後で足りなくなる
    page(egui::vec2(w, card.y), screen);
    let size = full.get().max(egui::vec2(w, 0.0));
    let ppp = (PICTURE / size.x).clamp(screen, 4.0_f32.max(screen));
    let img = page(size, ppp);
    // 細かく描いて伸びた分があれば、その大きさで描き直す
    let need = full.get();
    if need.y > size.y + 0.5 {
        return page(egui::vec2(size.x, need.y), ppp);
    }
    img
}

/// [`whole_figure`] の画像の幅の目安 [画素]
const PICTURE: f32 = 1600.0;

/// 大きさ `size` [点] の紙に、画面と同じ覚え（一時データ）で `draw` を描いた画像（背景 `back`、1 点を `ppp` 画素に）
fn redraw_page(
    ui: &egui::Ui,
    size: egui::Vec2,
    back: ImageBack,
    ppp: f32,
    mut draw: impl FnMut(&mut egui::Ui),
) -> egui::ColorImage {
    let ctx = ui.ctx();
    let style = if back.light() {
        ctx.style_of(egui::Theme::Light)
    } else {
        ui.style().clone()
    };
    let mut memory = Some(ctx.data(|d| d.clone()));
    let ground = match back {
        ImageBack::Screen => style.visuals.panel_fill,
        _ => egui::Color32::TRANSPARENT,
    };
    let img = render(ctx, size, ppp, ground, |ui| {
        // 覚えは 1 回目だけ移す（表は、1 回目で幅を測って覚え、2 回目で描く。移し直すと幅を忘れ、見えないままになる）
        if let Some(m) = memory.take() {
            ui.data_mut(|d| {
                *d = m;
                d.insert_temp(page_id(), true);
            });
        }
        ui.set_style(style.clone());
        draw(ui);
    });
    // 白い地は、透明な地に描いた物を白の上に重ねて作る（2 つの見た目が必ず同じになる）
    if back == ImageBack::White {
        return over(img, egui::Color32::WHITE);
    }
    img
}

/// 画像を不透明な地 `back` の上に重ねる
fn over(mut img: egui::ColorImage, back: egui::Color32) -> egui::ColorImage {
    for p in img.pixels_mut() {
        *p = back.blend(*p);
    }
    img
}

/// 縦横とも半分の、`to` 画素の画像（2 倍で描いた物の縁をなめらかにする）。図の大きさに端数があると 2 倍の画像の画素数は
/// ちょうど 2 倍にならないので、等倍の図の画素数を `to` に渡す（端の足りない画素は隣で埋める）
pub fn halved(img: &egui::ColorImage, to: [usize; 2]) -> egui::ColorImage {
    let [w, h] = img.resolution();
    let [nw, nh] = to.map(|n| n.max(1));
    let at = |x: usize, y: usize| img.pixels()[y.min(h - 1) * w + x.min(w - 1)].to_array();
    let mut px = Vec::with_capacity(nw * nh);
    for y in 0..nh {
        for x in 0..nw {
            let q = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| at(2 * x + i, 2 * y + j));
            let [r, g, b, a] = std::array::from_fn(|c| {
                let sum: u16 = q.iter().map(|p| u16::from(p[c])).sum();
                ((sum + 2) / 4) as u8
            });
            px.push(egui::Color32::from_rgba_premultiplied(r, g, b, a));
        }
    }
    egui::ColorImage::new([nw, nh], px)
}

/// 三角形 1 つを `img` に塗る。隣り合う三角形の境の画素は、どちらか片方だけが塗る（半透明の色が 2 度重ならない）
fn fill(
    img: &mut egui::ColorImage,
    atlas: &egui::ColorImage,
    mut t: [egui::epaint::Vertex; 3],
    clip: egui::Rect,
    ppp: f32,
) {
    for v in &mut t {
        v.pos = (v.pos.to_vec2() * ppp).to_pos2();
    }
    let turn = |a: egui::Pos2, b: egui::Pos2, p: egui::Pos2| {
        (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
    };
    let mut area = turn(t[0].pos, t[1].pos, t[2].pos);
    if area < 0.0 {
        t.swap(1, 2);
        area = -area;
    }
    if area <= 0.0 || !area.is_finite() {
        return;
    }
    let mut r = egui::Rect::from_points(&t.map(|v| v.pos));
    r = r.intersect(egui::Rect::from_min_max(
        (clip.min.to_vec2() * ppp).to_pos2(),
        (clip.max.to_vec2() * ppp).to_pos2(),
    ));
    let [w, h] = img.resolution();
    let cells = |a: f32, b: f32, n: usize| {
        let lo = (a - 0.5).ceil().max(0.0) as usize;
        lo..((b - 0.5).ceil().max(0.0) as usize).min(n)
    };
    let edges = [(1, 2), (2, 0), (0, 1)].map(|(i, j)| (t[i].pos, t[j].pos));
    // 境の上の点は、左の辺と上の辺のものにする
    let owns = edges.map(|(a, b)| b.y < a.y || (b.y == a.y && b.x > a.x));
    let [aw, ah] = atlas.resolution();
    for y in cells(r.min.y, r.max.y, h) {
        for x in cells(r.min.x, r.max.x, w) {
            let p = egui::pos2(x as f32 + 0.5, y as f32 + 0.5);
            let k = edges.map(|(a, b)| turn(a, b, p));
            if (0..3).any(|i| k[i] < 0.0 || (k[i] == 0.0 && !owns[i])) {
                continue;
            }
            let k = k.map(|v| v / area);
            let mix = |f: &dyn Fn(&egui::epaint::Vertex) -> f32| -> f32 {
                (0..3).map(|i| k[i] * f(&t[i])).sum()
            };
            let at = |v: f32, n: usize| ((v * n as f32).max(0.0) as usize).min(n.max(1) - 1);
            let (u, v) = (at(mix(&|q| q.uv.x), aw), at(mix(&|q| q.uv.y), ah));
            let Some(tex) = atlas.pixels().get(v * aw + u).map(|c| c.to_array()) else {
                continue;
            };
            let src: [f32; 4] = std::array::from_fn(|c| {
                mix(&|q| f32::from(q.color.to_array()[c])) * f32::from(tex[c]) / 255.0
            });
            let to = &mut img.pixels_mut()[y * w + x];
            let under = to.to_array();
            let keep = 1.0 - src[3] / 255.0;
            let [r, g, b, a] =
                std::array::from_fn(|c| (src[c] + f32::from(under[c]) * keep).round() as u8);
            *to = egui::Color32::from_rgba_premultiplied(r, g, b, a);
        }
    }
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
        let raw: Vec<u8> = img
            .pixels()
            .iter()
            .flat_map(|c| c.to_srgba_unmultiplied())
            .collect();
        w.write_image_data(&raw).map_err(|e| e.to_string())?;
    }
    Ok(buf)
}

/// 届いた画面の写し
#[derive(Clone, Default)]
pub struct Shot {
    img: std::sync::Arc<egui::ColorImage>,
    /// 写した窓の、画面の点 1 つの画素数（窓のある画面ごとに違う）
    ppp: f32,
}

impl Shot {
    pub fn image(&self) -> &egui::ColorImage {
        &self.img
    }

    /// 写した窓の矩形 r（画面の点）を切り出す
    pub fn crop(&self, r: egui::Rect) -> Option<egui::ColorImage> {
        crop_image(&self.img, r, self.ppp)
    }
}

/// 頼んだメニューが消えるのを待つフレームの数
const MENU: u8 = 2;

/// ctx の今の窓の写しを頼む。頼んだメニューが消えてから [`shoot_window`] が写し、[`take_screenshot`] で受け取る
pub fn request_screenshot(ctx: &egui::Context) {
    let window = ctx.viewport_id();
    let id = wanted_id(window);
    ctx.data_mut(|d| {
        // 待つのをやめた前の頼みの写しが遅れて届いていれば捨てる
        d.remove::<Shot>(shot_id());
        d.insert_temp(id, MENU);
        d.insert_temp(shooting_id(window), true);
    });
    ctx.request_repaint();
}

/// 今の窓の写しを頼んで、まだ届いていないか。この間は、図の道具・案内を描かない（写り込む）
pub fn shooting(ctx: &egui::Context) -> bool {
    let id = shooting_id(ctx.viewport_id());
    ctx.data(|d| d.get_temp(id).unwrap_or(false))
}

/// 図 resp の指している点。写しに値の案内が入らないよう、[`shooting`] の間は無し
pub fn pointed(resp: &egui::Response) -> Option<egui::Pos2> {
    resp.hover_pos().filter(|_| !shooting(&resp.ctx))
}

/// 今の窓の写しの頼みがあれば写す。どの窓でも、中身を全部描いた後に毎フレーム呼ぶ
pub fn shoot_window(ctx: &egui::Context) {
    let window = ctx.viewport_id();
    let id = wanted_id(window);
    let Some(wait) = ctx.data(|d| d.get_temp::<u8>(id)) else {
        return;
    };
    ctx.request_repaint();
    if wait > 0 {
        ctx.data_mut(|d| d.insert_temp(id, wait - 1));
        return;
    }
    let c = ctx.clone();
    if window == egui::ViewportId::ROOT {
        ctx.data_mut(|d| d.remove::<u8>(id));
        ctx.request_screenshot(move |img| put_screenshot(&c, img));
        return;
    }
    // eframe の glow は、本体でない窓への写しの頼み（`ViewportCommand::Screenshot`）を読み捨てるので、塗るときに撮る
    let shoot = move |info: egui::PaintCallbackInfo, p: &egui_glow::Painter| {
        // 頼みは写したときに消す（描き直しで捨てられたフレームの分は、次のフレームで写す）
        if c.data_mut(|d| d.remove_temp::<u8>(id)).is_none() {
            return;
        }
        let img = std::sync::Arc::new(p.read_screen_rgba(info.screen_size_px));
        let ppp = info.pixels_per_point;
        put(&c, window, Shot { img, ppp });
    };
    // ほかのどの層よりも後に塗る
    ctx.debug_painter().add(egui::PaintCallback {
        rect: ctx.viewport_rect(),
        callback: std::sync::Arc::new(egui_glow::CallbackFn::new(shoot)),
    });
}

/// 本体の窓の写しを置く（[`take_screenshot`] で受け取る）
pub fn put_screenshot(ctx: &egui::Context, img: std::sync::Arc<egui::ColorImage>) {
    let ppp = ctx.pixels_per_point();
    put(ctx, egui::ViewportId::ROOT, Shot { img, ppp });
}

fn put(ctx: &egui::Context, window: egui::ViewportId, s: Shot) {
    ctx.data_mut(|d| {
        d.remove::<bool>(shooting_id(window));
        d.insert_temp(shot_id(), s)
    });
    ctx.request_repaint_of(egui::ViewportId::ROOT);
}

/// 届いた画面の写し（まだなら None。一度受け取ると消える）
pub fn take_screenshot(ctx: &egui::Context) -> Option<Shot> {
    ctx.data_mut(|d| d.remove_temp::<Shot>(shot_id()))
}

fn shot_id() -> egui::Id {
    egui::Id::unique("lensbench-screenshot")
}

/// 窓の写しを頼んでから届くまでの印
fn shooting_id(window: egui::ViewportId) -> egui::Id {
    egui::Id::unique(("lensbench-screenshot-shooting", window))
}

/// 窓の写しの頼み（値は待つフレームの数）
fn wanted_id(window: egui::ViewportId) -> egui::Id {
    egui::Id::unique(("lensbench-screenshot-wanted", window))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, ColorImage};

    /// 画面の外で描いた半透明の四角（三角形 2 つ）は、対角の線の上でも色が 2 度重ならない。大きさは点 × 倍率
    #[test]
    fn a_translucent_box_is_filled_once() {
        let ctx = egui::Context::default();
        let mut out = None;
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let half = Color32::from_rgba_premultiplied(100, 0, 0, 128);
            let size = egui::vec2(60.0, 40.0);
            let r = egui::Rect::from_min_max(egui::pos2(10.0, 10.0), egui::pos2(50.0, 30.0));
            let draw = |ui: &mut egui::Ui| {
                ui.painter().rect_filled(r, 0.0, half);
            };
            out = Some(render(
                ui.ctx(),
                size,
                2.0,
                Color32::from_rgb(0, 0, 200),
                draw,
            ));
        });
        let img = out.unwrap();
        assert_eq!(img.resolution(), [120, 80]);
        let at = |x: usize, y: usize| img.pixels()[y * 120 + x];
        assert_eq!(at(5, 5), Color32::from_rgb(0, 0, 200));
        for y in 24..56 {
            for x in 24..96 {
                assert_eq!(at(x, y), Color32::from_rgb(100, 0, 100), "{x} {y}");
            }
        }
    }

    /// PNG の色は不透明度で割った値（半透明の所が暗くならない）。半分にした画像は、透明な所の色を混ぜない
    #[test]
    fn half_transparent_pixels_keep_their_color() {
        let half = Color32::from_rgba_premultiplied(100, 0, 0, 128);
        let img = ColorImage::new([2, 1], vec![half, Color32::TRANSPARENT]);
        let png = png_bytes(&img).unwrap();
        let mut r = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        let mut px = vec![0; r.output_buffer_size().unwrap()];
        r.next_frame(&mut px).unwrap();
        assert_eq!(px[..8], [199, 0, 0, 128, 0, 0, 0, 0]);
        let img = ColorImage::new([2, 2], [Color32::RED, Color32::TRANSPARENT].repeat(2));
        let small = halved(&img, [1, 1]);
        assert_eq!(small.resolution(), [1, 1]);
        assert_eq!(small.pixels()[0].to_srgba_unmultiplied(), [255, 0, 0, 128]);
    }

    /// 大きさに端数のある図（高さ 989.69 と 989.3）でも、半分にした画像は等倍の図と同じ画素数になる
    #[test]
    fn halved_images_keep_the_size_of_the_figure() {
        for h in [989.69_f32, 989.3] {
            let fine = [2, (2.0 * h).round() as usize];
            let to = [1, h.round() as usize];
            let img = halved(&ColorImage::filled(fine, Color32::RED), to);
            assert_eq!(img.resolution(), to, "{h}");
            assert!(img.pixels().iter().all(|p| *p == Color32::RED));
        }
    }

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

    /// 別の窓の写しは、その窓の最後の層で塗るときに撮る（本体の窓への頼みの道は、別の窓では届かない）
    #[test]
    fn a_window_is_shot_while_it_is_painted() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let id = egui::ViewportId::from_hash_of("card");
        let shots = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = shots.clone();
        egui::Context::set_immediate_viewport_renderer(move |ctx, v| {
            let mut raw = egui::RawInput {
                viewport_id: v.ids.this,
                ..Default::default()
            };
            raw.viewports.insert(v.ids.this, Default::default());
            let mut body = v.viewport_ui_cb;
            let out = ctx.run_ui(raw, |ui| body(ui));
            let last = out.shapes.last().map(|s| &s.shape);
            let shot = matches!(last, Some(egui::Shape::Callback(_)));
            seen.lock().unwrap().push(shot);
        });
        let pass = |ask: bool| {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                let b = egui::ViewportBuilder::default();
                ui.ctx().show_viewport_immediate(id, b, |ui, _| {
                    if ask {
                        request_screenshot(ui.ctx());
                    }
                    ui.label("card");
                    shoot_window(ui.ctx());
                });
            });
        };
        pass(false);
        pass(true);
        // 頼んだメニューが消えてから撮り、撮れるまでは頼みが残る
        (0..3).for_each(|_| pass(false));
        assert_eq!(*shots.lock().unwrap(), [false, false, false, true, true]);
    }

    /// 誰も受け取らなかった前の写しは、次の頼みの写しにならない
    #[test]
    fn a_late_shot_is_not_taken_for_the_next_request() {
        let ctx = egui::Context::default();
        let img = || std::sync::Arc::new(ColorImage::filled([2, 2], Color32::RED));
        put_screenshot(&ctx, img());
        request_screenshot(&ctx);
        assert!(take_screenshot(&ctx).is_none());
        put_screenshot(&ctx, img());
        assert!(take_screenshot(&ctx).is_some());
    }
}
