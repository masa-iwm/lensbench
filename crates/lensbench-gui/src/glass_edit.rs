//! ガラスの名前（硝材）の欄: 名前の欄の補完（[`lensbench_gui_kit::widgets::name_edit`]）に、ガラスカタログの候補と、カタログに無い
//! 名前の ⚠ を足したもの。
//!
//! ガラスの候補は App が画面ごとに egui の記憶に置き（[`set_glasses`]）、欄はそこから読む（要素の欄まで
//! ガラスの一覧を引数で渡さない）。まだ読んでいなければ、欄に入ったときに頼み（[`take_glass_request`]）、App が読む

use std::sync::Arc;

use egui::{Id, Response, Ui};

use crate::lens_data::GlassChoice;
use lensbench_gui_kit::i18n::tr;
use lensbench_gui_kit::widgets::name_edit::{name_edit, Named};

impl Named for GlassChoice {
    fn name(&self) -> &str {
        &self.name
    }
    fn desc(&self) -> &str {
        &self.desc
    }
}

fn glass_id() -> Id {
    Id::unique("lensbench-glass-names")
}

fn want_id() -> Id {
    Id::unique("lensbench-glass-wanted")
}

/// 画面ごとに App が置くガラスの候補
pub(crate) fn set_glasses(ctx: &egui::Context, glasses: Arc<Vec<GlassChoice>>) {
    ctx.data_mut(|d| d.insert_temp(glass_id(), glasses));
}

/// ガラスの欄が候補を頼んだか（頼みは取り消す）
pub(crate) fn take_glass_request(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(want_id()))
        .unwrap_or(false)
}

/// ガラスの名前（硝材）の欄。候補はガラスカタログ。モデルガラス nd,νd も受け、medium なら屈折率の数も受ける
/// （間隔の媒質）。カタログに無い名前は ⚠
pub(crate) fn glass_edit(
    ui: &mut Ui,
    s: &mut String,
    width: f32,
    hint: &str,
    medium: bool,
) -> Response {
    let glasses: Arc<Vec<GlassChoice>> = ui.data(|d| d.get_temp(glass_id())).unwrap_or_default();
    let known = |t: &str| glass_known(t, &glasses, medium);
    let unknown = if medium {
        tr("Not in the glass catalogs (write a glass name, a refractive index, or a model glass as nd,νd like 1.5,60)")
    } else {
        tr("Not in the glass catalogs (write a model glass as nd,νd like 1.5,60; add catalogs in File > Catalog folders…)")
    };
    let r = name_edit(ui, s, width, hint, &glasses, known, unknown);
    // 候補が無ければ、欄に入ったときに頼む（欄を出しただけではカタログを読まない。表の硝材の欄と同じ）
    if r.has_focus() && glasses.is_empty() {
        ui.data_mut(|d| d.insert_temp(want_id(), true));
    }
    r
}

/// ガラスの欄の名前を受けるか: 空・AIR・MIRROR、カタログのガラス、モデルガラス nd,νd、medium なら屈折率（1 以上の数）。
/// カタログをまだ読んでいなければ受ける
pub(crate) fn glass_known(t: &str, glasses: &[GlassChoice], medium: bool) -> bool {
    crate::lens_data::material_ok(t, glasses, &[]).is_ok()
        || (medium && t.trim().parse::<f64>().is_ok_and(|n| n >= 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, Rect};

    /// 1 フレーム回す
    fn frame(ctx: &egui::Context, events: Vec<Event>, mut body: impl FnMut(&mut Ui)) {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(600.0, 400.0))),
            events,
            ..Default::default()
        };
        let _ = ctx.run_ui(raw, |root| {
            egui::CentralPanel::default().show(root, |ui| body(ui));
        });
    }

    /// ガラスの欄: 出しただけでは頼まず、候補が無いまま欄に入ったら頼む。カタログに無い名前を見分ける
    /// （モデルガラス・媒質の屈折率は受ける）
    #[test]
    fn glass_edit_requests_and_checks_names() {
        let ctx = egui::Context::default();
        let t = std::cell::RefCell::new(String::from("N-BK7"));
        let rect = std::cell::Cell::new(Rect::NOTHING);
        let glass = |ui: &mut Ui| {
            rect.set(glass_edit(ui, &mut t.borrow_mut(), 80.0, "", false).rect);
        };
        frame(&ctx, Vec::new(), glass);
        assert!(!take_glass_request(&ctx));
        let p = rect.get().center();
        frame(&ctx, vec![Event::PointerMoved(p)], glass);
        for pressed in [true, false] {
            let e = Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(&ctx, vec![e], glass);
        }
        assert!(take_glass_request(&ctx));
        assert!(!take_glass_request(&ctx));
        let g = vec![GlassChoice {
            name: "N-BK7".into(),
            desc: String::new(),
        }];
        // 読む前（候補が空）は何でも受ける
        assert!(glass_known("XX", &[], false));
        assert!(glass_known("n-bk7", &g, false));
        assert!(glass_known("1.5,60", &g, false));
        assert!(!glass_known("N-BK8", &g, false));
        assert!(!glass_known("1.33", &g, false));
        assert!(glass_known("1.33", &g, true));
        set_glasses(&ctx, Arc::new(g));
        frame(&ctx, Vec::new(), glass);
        assert!(!take_glass_request(&ctx));
    }
}
