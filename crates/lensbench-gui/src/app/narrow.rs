//! 狭い画面（スマートフォンの縦など）: ドックの代わりにパネルを 1 枚ずつ出し、下のタブで切り替える。
//! パネルの並び・中身はドックのまま（広げればドックに戻る）。出すのはドックで今選んでいるパネル（フォーカスのある
//! 葉の表のタブ）で、下のタブで選ぶとドックでもそのパネルを選ぶ

use super::*;

/// これより狭い（pt）とドックの代わりにパネルを 1 枚ずつ出す。タブレットの縦（768）はドックのまま
pub(crate) const NARROW_W: f32 = 720.0;

/// パネルを 1 枚ずつ出す幅か。Web 版だけ（デスクトップは窓を狭めてもドックのまま。高い倍率の画面で窓を
/// 半分に寄せると 720 pt を切るため）。試験はネイティブで回すので試験でも見る
pub(crate) fn narrow(ctx: &egui::Context) -> bool {
    let n = cfg!(any(target_arch = "wasm32", test)) && ctx.content_rect().width() < NARROW_W;
    if !n && LAST_NARROW.swap(false, std::sync::atomic::Ordering::Relaxed) {
        if let Ok(mut t) = TAB_RECTS.lock() {
            t.clear();
        }
    }
    n
}

/// 前のフレームをパネル 1 枚ずつで描いたか（試験用の口 test_state が見る）
pub(super) static LAST_NARROW: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// 前のフレームの下のタブ（名前と場所、pt）。試験用の口 test_state が見る（Web 版の確かめがタップする所）
pub(super) static TAB_RECTS: std::sync::Mutex<Vec<(String, [f32; 4])>> =
    std::sync::Mutex::new(Vec::new());

/// ドックで今選んでいるパネル（フォーカスのある葉の表のタブ。どこにもフォーカスが無ければ最初のパネル）
pub(super) fn shown_id(dock: &egui_dock::DockState<Pane>) -> Option<u64> {
    dock.focused_leaf()
        .and_then(|path| dock.leaf(path).ok())
        .and_then(|leaf| leaf.tabs.get(leaf.active.0))
        .or_else(|| dock.iter_all_tabs().next().map(|(_, p)| p))
        .map(|p| p.id)
}

/// 下のタブ（パネルの名前と「＋」）を描き、残りに選んでいるパネルを描く。選び直したパネルの番号を返す
/// （ドックで選ぶのは呼ぶ側。viewer が Core を借りているので）
pub(super) fn show(
    ui: &mut Ui,
    dock: &mut egui_dock::DockState<Pane>,
    viewer: &mut Viewer<'_>,
) -> Option<u64> {
    let tabs: Vec<(u64, String)> = dock
        .iter_all_tabs()
        .map(|(_, p)| (p.id, p.title()))
        .collect();
    let shown = shown_id(dock);
    LAST_NARROW.store(true, std::sync::atomic::Ordering::Relaxed);
    let mut pick = None;
    let mut rects = Vec::new();
    egui::Panel::bottom("narrow-tabs")
        .frame(
            egui::Frame::side_top_panel(&ui.ctx().global_style())
                .inner_margin(egui::Margin::symmetric(6, 4)),
        )
        .show(ui, |ui| {
            egui::ScrollArea::horizontal()
                .id_salt("narrow-tabs-scroll")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (id, title) in &tabs {
                            let on = shown == Some(*id);
                            let r = ui.add(
                                egui::Button::selectable(on, title.as_str())
                                    .min_size(egui::vec2(56.0, 36.0)),
                            );
                            if on
                                && ui
                                    .ctx()
                                    .data(|d| d.get_temp::<u64>(scrolled_id()) != Some(*id))
                            {
                                // 選んだタブが帯の外なら見える所まで送る（選び直したときだけ）
                                r.scroll_to_me(None);
                                ui.ctx().data_mut(|d| d.insert_temp(scrolled_id(), *id));
                            }
                            let b = r.rect;
                            rects.push((title.clone(), [b.min.x, b.min.y, b.max.x, b.max.y]));
                            if r.clicked() && !on {
                                pick = Some(*id);
                            }
                        }
                        // パネルを足す（ドックの「＋」と同じ一覧）
                        let path = dock
                            .focused_leaf()
                            .or_else(|| dock.iter_leaves().next().map(|(p, _)| p));
                        if let Some(path) = path {
                            let b =
                                ui.add(egui::Button::new("＋").min_size(egui::vec2(40.0, 36.0)));
                            let b = b.on_hover_text(tr("Add a panel"));
                            egui::Popup::menu(&b).show(|ui| viewer.add_popup(ui, path));
                        }
                    });
                });
        });
    if let Ok(mut t) = TAB_RECTS.lock() {
        *t = rects;
    }
    egui::CentralPanel::default()
        .frame(
            egui::Frame::central_panel(&ui.ctx().global_style())
                .inner_margin(egui::Margin::same(8)),
        )
        .show(ui, |ui| {
            let pane = dock
                .iter_all_tabs_mut()
                .map(|(_, p)| p)
                .find(|p| Some(p.id) == shown);
            if let Some(pane) = pane {
                ui.push_id(("pane", pane.id), |ui| viewer.ui(ui, pane));
            } else {
                ui.centered_and_justified(|ui| ui.weak(tr("No panel. Add one with ＋ below.")));
            }
        });
    pick
}

fn scrolled_id() -> egui::Id {
    egui::Id::unique("lensbench-narrow-scrolled")
}
