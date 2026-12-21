//! レイアウトの 3D 表示の egui の当て板: 描き手（[`lensbench_draw::view3d`]）に図の大きさと、egui の入力から作った
//! そのフレームの操作を渡し、返ってきた形を egui の網と線で塗る。縮尺・構成の名前・操作の案内・拡大縮小の道具の
//! ボタン、要素を指したときのカーソルとクリックはここで足す。
//!
//! 操作: ドラッグで回す、Shift・右・中ドラッグで動かす、ホイールで拡大、ダブルクリックで初めの向き、クリックで
//! 要素を選ぶ。キーは ← → ↑ ↓ で回す、+ − で拡大、Home で初めの向き。

use crate::draw_egui::{color, rgba};
use egui::{Color32, Key, Pos2, Stroke, Ui, Vec2};

use lensbench_draw::color::Rgba;
pub(crate) use lensbench_draw::view3d::Scene3;
use lensbench_draw::view3d::{self as d3, Cam, Nav3, Owner3, Prim};
use lensbench_gui_kit::i18n::tr;
use lensbench_gui_kit::theme;

/// 同じプロセスの serve の 3D の図を場面に（JSON から読む [`Scene3::parse`] と同じ場面。`color` は layout の
/// `color`、`by_cfg` は構成を重ねた図か）
pub(crate) fn scene_of(t: &lensbench_engine::Layout3d, color: &str, by_cfg: bool) -> Scene3 {
    use lensbench_draw::rays::{ray_class, split_faint, RayTag};
    let f = |p: &[f64; 3]| p.map(|x| x as f32);
    let meshes = t
        .meshes
        .iter()
        .map(|m| {
            let n = m.pos.len();
            d3::Mesh3 {
                kind: d3::Kind::of(m.kind),
                name: m.name.clone(),
                surfaces: m.surfaces,
                pos: m.pos.iter().map(f).collect(),
                tris: m
                    .tris
                    .iter()
                    .filter(|c| c.iter().all(|&i| (i as usize) < n))
                    .copied()
                    .collect(),
            }
        })
        .collect();
    let rays = t
        .rays
        .iter()
        .flat_map(|r| {
            let tag = RayTag {
                field: r.field + 1,
                wave: r.wave + 1,
                cfg: r.cfg,
                faint: r.faint,
            };
            split_faint(
                tag.faint,
                ray_class(&tag, color, by_cfg),
                r.points.iter().map(f).collect(),
            )
        })
        .collect();
    Scene3::new(meshes, rays)
}

/// 3D 表示でクリックしたもの
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Click3 {
    /// 何も無い所
    Empty,
    /// 要素（`owner` が面の範囲から決める番号）
    El(usize),
    /// 機構部品（名前）
    Mech(String),
}

/// 図の上の点（図の左上を原点とする画素）を指したときの持ち主
type Hit = Box<dyn Fn([f32; 2]) -> Owner3>;

/// 図の中の 3D 表示。クリックしたもの（要素か機構部品か何も無い所）を返す。mech_sel は選んでいる機構部品の名前。
/// `pick_mech` が false（組合せでない図）なら機構部品は選べず、その網は面の範囲を持つ要素のものにする
/// `full` はパネルいっぱいの図（素のホイールで拡大縮小。[`lensbench_gui_kit::widgets::NavOpts::full`]）
#[allow(clippy::too_many_arguments)]
pub(crate) fn show(
    ui: &mut Ui,
    resp: &egui::Response,
    full: bool,
    sc: &std::sync::Arc<Scene3>,
    configs: &[String],
    owner: &dyn Fn([usize; 2]) -> Option<usize>,
    sel: Option<usize>,
    mech_sel: Option<&str>,
    pick_mech: bool,
    accent: Color32,
    stray: Option<&std::sync::Arc<crate::nsc_view::StrayLines>>,
) -> Option<Click3> {
    let rect = resp.rect;
    let size = [rect.width(), rect.height()];
    let vis = ui.visuals().clone();
    let weak = theme::weak_text(&vis);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, vis.extreme_bg_color);
    let id = resp.id.with("lensbench-view3d");
    // 見る向きは egui の記憶に図ごとに持つ
    let mut cam: Cam = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    // 全体が入る倍率: 全体表示のときの向きで箱の 8 つの角を画面へ写した広がりで決め、回す間は変えない
    // （系を直して場面の箱が変わったときも決め直す）
    cam.track(sc);
    // 拡大・移動・全体表示・戻るはほかの図と同じ操作（widgets::pan_zoom）。左ドラッグは回す（Shift+左は移動）、
    // 矢印は回す。右下の＋・－・囲んで拡大（Ctrl＋左ドラッグでも）は図の中心で拡大する
    let opts = lensbench_gui_kit::widgets::NavOpts {
        full,
        arrows: false,
        ..lensbench_gui_kit::widgets::NavOpts::FIGURE
    };
    let pz = lensbench_gui_kit::widgets::pan_zoom(ui, resp, opts);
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

    let series = |i: usize| rgba(theme::series(i));
    let style = d3::Style3 {
        glass: rgba(theme::glass_3d(&vis)),
        mirror: rgba(theme::mirror_3d(&vis)),
        plate: rgba(vis.strong_text_color()),
        sensor: rgba(vis.warn_fg_color),
        mech: rgba(theme::mech_3d(&vis)),
        accent: rgba(accent),
        series: &series,
    };
    let pick = d3::Pick {
        owner,
        sel,
        mech_sel,
        pick_mech,
    };
    let stray_arc = stray;
    let stray: Vec<(Rgba, Vec<[f32; 3]>)> = stray
        .into_iter()
        .flat_map(|s| s.lines.iter())
        .map(|(c, p)| (rgba(*c), p.iter().map(|q| q.map(|x| x as f32)).collect()))
        .collect();
    let at = |p: [f32; 2]| rect.min + Vec2::new(p[0], p[1]);
    // GPU で描けるなら網を GPU に置いて描く（指すのは指したときだけ求める）。描けなければ CPU で形を並べて塗る
    let (scale, overlay, labels, hit): (f32, _, _, Hit) =
        if let Some(gl) = crate::view3d_gl::get(ui.ctx()) {
            let look = d3::Look::new(sc, &pick, &style, &stray);
            let owners: Vec<Owner3> = look.meshes.iter().map(|m| m.who).collect();
            gl.lock().prepare(
                id,
                ui.ctx().cumulative_pass_nr(),
                sc,
                stray_arc,
                look,
                &stray,
                &cam,
            );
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
            let f = d3::frame(sc, &cam, size, &pick, &style, &stray);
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
    // 構成を重ねたときは構成の名前と色（左上）
    if configs.len() > 1 {
        let font = egui::FontId::proportional(11.0);
        for (k, name) in configs.iter().enumerate() {
            let p = rect.left_top() + egui::vec2(10.0, 10.0 + 15.0 * k as f32);
            let c = theme::series(k);
            painter.line_segment(
                [p + egui::vec2(0.0, 6.0), p + egui::vec2(14.0, 6.0)],
                (2.0, c),
            );
            painter.text(
                p + egui::vec2(18.0, 0.0),
                egui::Align2::LEFT_TOP,
                name,
                font.clone(),
                weak,
            );
        }
    }
    // 縮尺（正射影なので図のどこでも同じ。OpticStudio と同じく左下）
    lensbench_gui_kit::widgets::scale_bar::draw(
        &painter,
        rect.left_bottom() + Vec2::new(12.0, -6.0),
        egui::Align2::LEFT_BOTTOM,
        scale as f64,
        (rect.width() / 5.0).clamp(40.0, 160.0),
        weak,
    );
    painter.text(
        rect.right_bottom() - Vec2::new(10.0, 8.0),
        egui::Align2::RIGHT_BOTTOM,
        tr(if full {
            "Drag to rotate, Shift- or middle-drag to pan, wheel or pinch to zoom, double-click to reset, right-click for more"
        } else {
            "Drag to rotate, Shift- or middle-drag to pan, Ctrl (⌘ on Mac) + wheel or pinch to zoom, double-click to reset, right-click for more"
        }),
        egui::FontId::proportional(10.5),
        weak,
    );

    lensbench_gui_kit::widgets::paint_zoom_tools(ui, resp);

    // 要素を指す: 手前から、点を含む三角形
    // （回すドラッグの間は求めない。網が大きいと重い）
    let hit = resp
        .hover_pos()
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
    if resp.clicked() {
        return Some(hit);
    }
    None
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
