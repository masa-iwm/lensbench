//! レイアウトの 3D 表示の egui の当て板: 描き手（[`lensbench_draw::view3d`]）に図の大きさと、egui の入力から作った
//! そのフレームの操作を渡し、返ってきた形を egui の網と線で塗る。縮尺・構成の名前・操作の案内・拡大縮小の道具の
//! ボタン、要素を指したときのカーソルとクリックはここで足す。
//!
//! 操作: ドラッグで回す、Shift・右・中ドラッグで動かす、ホイールで拡大、ダブルクリックで初めの向き、クリックで
//! 要素を選ぶ。キーは ← → ↑ ↓ で回す、+ − で拡大、Home で初めの向き。

use crate::draw_egui::{self as de, color, rgba};
use std::sync::{Arc, LazyLock};

use egui::{Color32, Key, Pos2, Stroke, Ui, Vec2};

use lensbench_draw::legend::Legend;
use lensbench_draw::stray::StrayLines;
pub(crate) use lensbench_draw::view3d::Scene3;
use lensbench_draw::view3d::{self as d3, Cam, Nav3, Owner3, Prim};
use lensbench_gui_base::colors;
use lensbench_gui_base::i18n::trf;
use lensbench_gui_kit::theme;

/// 3D 表示でクリックしたもの
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Click3 {
    /// 何も無い所
    Empty,
    /// 要素（`owner` が面の範囲から決める番号）
    El(usize),
    /// 要素をダブルクリックした（面をレンズデータの表で見る）
    Open(usize),
    /// 機構部品（名前）
    Mech(String),
}

/// 図の上の点（図の左上を原点とする画素）を指したときの持ち主
type Hit = Box<dyn Fn([f32; 2]) -> Owner3>;

/// 字の大きさを測る（塗るときと同じ色で組めば、組んだ字の覚えを塗るときにも使う）
pub(crate) fn measure(
    painter: &egui::Painter,
    color: Color32,
) -> impl FnMut(&str, lensbench_draw::prim::Font) -> lensbench_draw::geom::V2 + '_ {
    move |t, f| de::vv((painter.layout_no_wrap(t.to_string(), de::font(f), color)).size())
}

/// 重ねた図の名前と色の一覧（2D・3D。帯を指すと全部の名前）
pub(crate) fn legend(
    painter: &egui::Painter,
    resp: &egui::Response,
    rect: egui::Rect,
    configs: &[String],
    hidden_rays: usize,
    weak: Color32,
) -> Legend {
    let mut measure = measure(painter, weak);
    let at = lensbench_gui_kit::image_util::pointed(resp)
        .filter(|_| !resp.dragged())
        .map(de::v);
    let l = Legend::new(configs, de::rect2(rect), at, &mut measure, &|n| {
        trf("+{} more", &[&n])
    });
    match lensbench_gui_base::text::hidden_rays(hidden_rays) {
        Some(t) => l.with_note(&t, de::rect2(rect), &mut measure),
        None => l,
    }
}

/// 一覧の下に断りの行を足す
pub(crate) fn add_notes(
    painter: &egui::Painter,
    rect: egui::Rect,
    l: Legend,
    notes: &[String],
    weak: Color32,
) -> Legend {
    let mut measure = measure(painter, weak);
    (notes.iter()).fold(l, |l, t| l.with_note(t, de::rect2(rect), &mut measure))
}

/// 図の地。画面の外に描き直すときは、紙の地のままにする
pub(crate) fn ground(painter: &egui::Painter, rect: egui::Rect, vis: &egui::Visuals) {
    if !lensbench_gui_kit::image_util::off_screen(painter.ctx()) {
        painter.rect_filled(rect, 8.0, vis.extreme_bg_color);
    }
}

pub(crate) fn paint_legend(painter: &egui::Painter, l: &Legend, vis: &egui::Visuals) {
    let back = de::rgba(vis.extreme_bg_color.gamma_multiply(0.93));
    let ink = de::rgba(theme::weak_text(vis));
    de::paint2(painter, l.prims(&|k| de::rgba(theme::series(k)), ink, back));
}

/// 図の中の 3D 表示。クリックしたもの（要素か機構部品か何も無い所）を返す。mech_sel は選んでいる機構部品の名前。
/// `pick_mech` が false（組合せでない図）なら機構部品は選べず、その網は面の範囲を持つ要素のものにする
/// `full` はパネルいっぱいの図（素のホイールで拡大縮小。[`lensbench_gui_kit::widgets::NavOpts::full`]）
#[allow(clippy::too_many_arguments)]
pub(crate) fn show(
    ui: &mut Ui,
    resp: &egui::Response,
    full: bool,
    sc: &Arc<Scene3>,
    configs: &[String],
    owner: &dyn Fn([usize; 2]) -> Option<usize>,
    sel: Option<usize>,
    also: &[usize],
    mech_sel: Option<&str>,
    pick_mech: bool,
    accent: Color32,
    stray: Option<&Arc<StrayLines>>,
) -> Option<Click3> {
    let rect = resp.rect;
    let size = [rect.width(), rect.height()];
    let vis = ui.visuals().clone();
    let weak = theme::weak_text(&vis);
    let painter = ui.painter_at(rect);
    ground(&painter, rect, &vis);
    let id = resp.id.with("lensbench-view3d");
    // 見る向きは egui の記憶に図ごとに持つ
    let mut cam: Cam = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    // 全体が入る倍率: 全体表示のときの向きで箱の 8 つの角を画面へ写した広がりで決め、回す間は変えない
    // （系を直して場面の箱が変わったときも決め直す）
    let legend = legend(&painter, resp, rect, configs, sc.hidden_rays, weak);
    let missing = lensbench_gui_base::text::missing_faces(sc.missing_faces);
    let legend = add_notes(&painter, rect, legend, missing.as_slice(), weak);
    cam.top = legend.height;
    cam.track(sc);
    // 拡大・移動・全体表示・戻るはほかの図と同じ操作（widgets::pan_zoom）。左ドラッグは回す（Shift+左は移動）、
    // 矢印は回す。右下の＋・－・囲んで拡大（Ctrl＋左ドラッグでも）は図の中心で拡大する
    let opts = lensbench_gui_kit::widgets::NavOpts {
        full,
        arrows: false,
        redraws: true,
        ..lensbench_gui_kit::widgets::NavOpts::FIGURE
    };
    let mut pz = lensbench_gui_kit::widgets::pan_zoom(ui, resp, opts);
    // ダブルクリックの全体表示は何も無い所だけ。要素・部品の上では向きも倍率も変えない（指している物が分かる下で決める）
    let twice = resp.double_clicked();
    pz.reset &= !twice;
    // 戻る・進むはこのフレームのほかの操作を当てない。回すドラッグも戻れるように始めに覚える
    let swapped = lensbench_gui_kit::widgets::fig_nav::history(ui, resp, &pz, &mut cam);
    if !swapped && resp.drag_started() && !pz.changes() {
        lensbench_gui_kit::widgets::fig_nav::history_push(ui, resp, &cam);
    }
    // 矢印は修飾キーなしで回す
    let mut keys = [false; 4];
    if lensbench_gui_kit::widgets::keys_active(ui, resp) {
        ui.input(|i| {
            if i.modifiers.is_none() {
                keys = [
                    Key::ArrowLeft,
                    Key::ArrowRight,
                    Key::ArrowUp,
                    Key::ArrowDown,
                ]
                .map(|k| i.key_pressed(k));
            }
        });
    }
    let nav = if swapped {
        Nav3 {
            keys,
            ..Nav3::default()
        }
    } else {
        let drag = (resp.dragged() && !lensbench_gui_kit::widgets::box_zooming(ui, resp))
            .then(|| resp.drag_delta())
            .map(|d| [d.x, d.y]);
        let shift_pans =
            ui.input(|i| i.modifiers.shift) || resp.dragged_by(egui::PointerButton::Middle);
        Nav3::from_pz(&pz, drag, shift_pans, keys)
    };
    cam.apply(&nav, sc, size);
    ui.data_mut(|d| d.insert_temp(id, cam));

    let style = colors::style3(vis.dark_mode, rgba(accent));
    let pick = d3::Pick {
        owner,
        sel,
        also,
        mech_sel,
        pick_mech,
    };
    static NONE: LazyLock<Arc<StrayLines>> = LazyLock::new(Arc::default);
    let stray = stray.unwrap_or(&NONE);
    let at = |p: [f32; 2]| rect.min + Vec2::new(p[0], p[1]);
    // GPU で描けるなら網を GPU に置いて描く（指すのは指したときだけ求める）。描けなければ CPU で形を並べて塗る
    let (scale, overlay, labels, hit): (f32, _, _, Hit) =
        if let Some(gl) = crate::view3d_gl::get(ui.ctx()) {
            let look = d3::Look::new(sc, &pick, &style, stray);
            let owners: Vec<Owner3> = look.meshes.iter().map(|m| m.who).collect();
            gl.lock()
                .prepare(id, ui.ctx().cumulative_pass_nr(), sc, stray, look, &cam);
            let x = lensbench_draw::gpu3::xform(sc, &cam, size);
            painter.add(crate::view3d_gl::callback(gl, id, rect, x));
            let (overlay, labels) = d3::axes(&cam, size);
            let sc = sc.clone();
            (
                d3::pixel_scale(&sc, &cam, size),
                overlay,
                labels,
                Box::new(move |p| d3::hit(&sc, &cam, size, &owners, p)),
            )
        } else {
            let f = d3::frame(sc, &cam, size, &pick, &style, stray);
            paint_cpu(&painter, &f, at);
            let (overlay, labels) = (f.overlay.clone(), f.labels.clone());
            (f.scale, overlay, labels, Box::new(move |p| f.hit(p)))
        };
    // 向きの印: 線とその字を 1 本ずつ
    for (p, l) in overlay.iter().zip(&labels) {
        if let Prim::Seg(q, c, w) = p {
            painter.line_segment([at(q[0]), at(q[1])], Stroke::new(*w, color(*c)));
        }
        painter.text(
            at(l.pos),
            egui::Align2::CENTER_CENTER,
            l.text,
            egui::FontId::proportional(l.size),
            color(l.color),
        );
    }
    paint_legend(&painter, &legend, &vis);
    // 縮尺（正射影なので図のどこでも同じ。OpticStudio と同じく左下）
    lensbench_gui_kit::widgets::scale_bar::draw(
        &painter,
        rect.left_bottom() + Vec2::new(12.0, -6.0),
        egui::Align2::LEFT_BOTTOM,
        scale as f64,
        (rect.width() / 5.0).clamp(40.0, 160.0),
        weak,
    );
    lensbench_gui_kit::widgets::paint_zoom_tools(ui, resp);

    // 要素を指す: 手前から、点を含む三角形
    // （回すドラッグの間は求めない。網が大きいと重い）
    let hit = lensbench_gui_kit::image_util::pointed(resp)
        .filter(|_| !resp.dragged())
        .map_or(Owner3::None, |q: Pos2| {
            hit([q.x - rect.min.x, q.y - rect.min.y])
        });
    let hit = match hit {
        Owner3::El(k) => Click3::El(k),
        Owner3::Mech(i) => Click3::Mech(sc.meshes[i].name.clone()),
        Owner3::None => Click3::Empty,
    };
    if hit != Click3::Empty {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if twice {
        match hit {
            Click3::El(k) => return Some(Click3::Open(k)),
            Click3::Empty => {
                lensbench_gui_kit::widgets::fig_nav::history_push(ui, resp, &cam);
                let whole = Nav3 {
                    reset: true,
                    ..Nav3::default()
                };
                cam.apply(&whole, sc, size);
                ui.data_mut(|d| d.insert_temp(id, cam));
                ui.ctx().request_repaint();
            }
            // 部品は 1 回目の押しで選んである（2 回目で外さない）
            _ => return None,
        }
    }
    resp.clicked().then_some(hit)
}

/// CPU の描き手の形を egui の網と線で塗る（続く三角形は 1 つの網にまとめる）
fn paint_cpu(painter: &egui::Painter, f: &d3::Frame, at: impl Fn([f32; 2]) -> Pos2) {
    let mut mesh = egui::Mesh::default();
    let flush = |mesh: &mut egui::Mesh| {
        if !mesh.is_empty() {
            painter.add(egui::Shape::mesh(std::mem::take(mesh)));
        }
    };
    for p in &f.prims {
        match p {
            Prim::Tri(q, c, _) => {
                let i0 = mesh.vertices.len() as u32;
                for &v in q {
                    mesh.colored_vertex(at(v), color(*c));
                }
                mesh.add_triangle(i0, i0 + 1, i0 + 2);
            }
            Prim::Seg(q, c, w) => {
                flush(&mut mesh);
                painter.line_segment([at(q[0]), at(q[1])], Stroke::new(*w, color(*c)));
            }
        }
    }
    flush(&mut mesh);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 機構部品の網をクリックすると部品の名前を返し、選んだ部品は網の色で分かる。何も無い所は Empty
    #[test]
    fn click_picks_mechanical_part() {
        // 部品 tube の箱（一辺 20）
        let cube = |name: &str, kind: &str| {
            let mut pos = Vec::new();
            for i in 0..8 {
                pos.extend(
                    [(i & 1) as f64, ((i >> 1) & 1) as f64, ((i >> 2) & 1) as f64]
                        .map(|x| 20.0 * x - 10.0),
                );
            }
            let tris = [
                0, 1, 3, 0, 3, 2, 4, 6, 7, 4, 7, 5, 0, 4, 5, 0, 5, 1, 2, 3, 7, 2, 7, 6, 0, 2, 6, 0,
                6, 4, 1, 5, 7, 1, 7, 3,
            ];
            json!({ "name": name, "kind": kind, "surfaces": [0, 0], "pos": pos, "tris": tris.to_vec() })
        };
        let sc = std::sync::Arc::new(Scene3::parse(
            &json!({ "meshes": [cube("tube", "mech")], "rays": [] }),
            false,
        ));
        let ctx = egui::Context::default();
        let size = egui::vec2(400.0, 300.0);
        let run_with = |events: Vec<egui::Event>, pick_mech: bool| {
            let mut out = None;
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, size)),
                events,
                ..Default::default()
            };
            let _ = ctx.run_ui(raw, |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    let (rect, resp) =
                        ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
                    let _ = rect;
                    out = show(
                        ui,
                        &resp,
                        true,
                        &sc,
                        &[],
                        &|_| Some(0),
                        None,
                        &[],
                        Some("tube"),
                        pick_mech,
                        Color32::RED,
                        None,
                    );
                });
            });
            out
        };
        let run = |events: Vec<egui::Event>| run_with(events, true);
        let press = |at: Pos2, button: egui::PointerButton| {
            let ev = |pressed| egui::Event::PointerButton {
                pos: at,
                button,
                pressed,
                modifiers: Default::default(),
            };
            vec![egui::Event::PointerMoved(at), ev(true), ev(false)]
        };
        let click = |at: Pos2| press(at, egui::PointerButton::Primary);
        run(Vec::new());
        let mid = Pos2::new(size.x / 2.0, size.y / 2.0);
        assert_eq!(run(click(mid)), Some(Click3::Mech("tube".into())));
        // 右クリックはメニュー: 部品も要素も選ばない
        assert_eq!(run(press(mid, egui::PointerButton::Secondary)), None);
        run(vec![egui::Event::PointerMoved(Pos2::new(20.0, 20.0))]);
        assert_eq!(run(click(Pos2::new(20.0, 20.0))), Some(Click3::Empty));
        // 組合せでない図: 部品は選べず、網は面の範囲を持つ要素のもの（要素の選択が外れない）
        run_with(vec![egui::Event::PointerMoved(mid)], false);
        assert_eq!(run_with(click(mid), false), Some(Click3::El(0)));
    }
}
