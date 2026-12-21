//! ガラスマップの見えている範囲の当て板（範囲と操作の当て方は [`lensbench_draw::glass_map`]）

pub(crate) use lensbench_draw::glass_map::MapView;

/// 図の上の操作を読んで見えている範囲 v に当てる（ほかの図と同じ widgets::pan_zoom。左ドラッグでも移動、パネル
/// いっぱいの図なので素のホイールでも拡大縮小。戻る・進むも）。rect は点を描く所（画面）
pub(crate) fn navigate(v: &mut MapView, ui: &egui::Ui, resp: &egui::Response, rect: egui::Rect) {
    let opts = lensbench_gui_kit::widgets::NavOpts {
        left_pans: true,
        full: true,
        ..lensbench_gui_kit::widgets::NavOpts::FIGURE
    };
    let pz = lensbench_gui_kit::widgets::pan_zoom(ui, resp, opts);
    if !lensbench_gui_kit::widgets::fig_nav::history(ui, resp, &pz, v) {
        v.apply(&pz, crate::draw_egui::rect2(rect));
    }
}
