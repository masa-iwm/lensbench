//! 条件の帯の下のスライダーのつまみ: 横の線・印・印の字・つまみ。位置は 0〜1 の割合で受け渡し、目盛りの決まりは呼ぶ側が持つ

use super::*;

/// つまみへの操作
#[derive(Default)]
pub(super) struct Slid {
    /// 押した・引いた所の割合
    pub(super) to: Option<f64>,
    /// ← → の回数（右が正）と、PageUp・PageDown の回数（PageUp が正）
    pub(super) arrows: i32,
    pub(super) pages: i32,
    /// Home（−1）・End（1）
    pub(super) end: i32,
    /// キーと一緒に押している Shift・Ctrl
    pub(super) mods: egui::Modifiers,
    /// つまみを押している
    pub(super) held: bool,
}

/// つまみを置く行。下に印の字の場所を空ける
pub(super) fn row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let r = ui.horizontal(add).inner;
    let font = egui::TextStyle::Small.resolve(ui.style());
    ui.add_space(font.size);
    r
}

/// 幅 w のつまみを描き、操作を返す。t はつまみの割合（None は今のシステムがどの位置でもない: 選んでいる間だけ始めに薄く描く）、marks は印の割合と字、name は読み上げの名前、value は読み上げの値。
/// on でなければ、つまみを薄く描く（位置を選んでいない）
pub(super) fn slide(
    ui: &mut Ui,
    w: f32,
    t: Option<f64>,
    marks: &[(f64, String)],
    (name, value): (&str, f64),
    on: bool,
) -> (Slid, egui::Response) {
    let font = egui::TextStyle::Small.resolve(ui.style());
    let (id, mut rect) = ui.allocate_space(egui::vec2(w, ui.spacing().interact_size.y));
    // 印の字は行の下にはみ出す（[`row`] が場所を空ける）。行の高さに数えると、横に並ぶ部品がつまみの線とそろわない
    rect.max.y += font.size;
    let mut r = ui.interact(rect, id, egui::Sense::click_and_drag());
    let rail = egui::Rangef::new(rect.left() + 12.0, rect.right() - 12.0);
    let y = rect.top() + ui.spacing().interact_size.y / 2.0;
    let mut out = Slid {
        held: r.is_pointer_button_down_on(),
        ..Default::default()
    };
    if let Some(p) = r.interact_pointer_pos() {
        if r.dragged() || r.clicked() {
            out.to = Some(f64::from((p.x - rail.min) / rail.span()).clamp(0.0, 1.0));
        }
    }
    if r.clicked() || r.drag_started() {
        r.request_focus();
    }
    if r.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                r.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                },
            )
        });
        ui.input(|i| {
            let k = |k| i.num_presses(k) as i32;
            out.arrows = k(egui::Key::ArrowRight) - k(egui::Key::ArrowLeft);
            out.pages = k(egui::Key::PageUp) - k(egui::Key::PageDown);
            out.end = k(egui::Key::End).min(1) - k(egui::Key::Home).min(1);
            out.mods = i.modifiers;
        });
    }
    if out.to.is_some() || out.arrows != 0 || out.pages != 0 || out.end != 0 {
        r.mark_changed();
    }
    let enabled = ui.is_enabled();
    r.widget_info(|| egui::WidgetInfo::slider(enabled, value, name));
    if !ui.is_rect_visible(rect) {
        return (out, r);
    }
    let x_of = |t: f64| rail.min + rail.span() * t as f32;
    let vis = ui.style().interact(&r);
    let weak = ui.visuals().weak_text_color();
    let p = ui.painter();
    p.hline(
        rail,
        y,
        egui::Stroke::new(3.0, ui.visuals().widgets.inactive.bg_fill),
    );
    let mut free = rect.left();
    for (t, label) in marks {
        let x = x_of(*t);
        p.vline(
            x,
            egui::Rangef::new(y + 4.0, y + 8.0),
            egui::Stroke::new(1.0, weak),
        );
        let g = p.layout_no_wrap(label.clone(), font.clone(), weak);
        // 端の字は枠の中に寄せ、前の字と重なる字は書かない（すぐ隣の印）
        let half = g.size().x / 2.0;
        let left = (x - half).min(rect.right() - 2.0 * half).max(rect.left());
        if left >= free {
            free = left + g.size().x + 2.0;
            p.galley(egui::pos2(left, y + 8.0), g, weak);
        }
    }
    if t.is_none() && !r.has_focus() {
        return (out, r);
    }
    let t = t.unwrap_or(0.0);
    let fill = match on {
        true => vis.bg_fill,
        false => ui.visuals().panel_fill,
    };
    p.circle(egui::pos2(x_of(t), y), 6.0, fill, vis.fg_stroke);
    (out, r)
}
