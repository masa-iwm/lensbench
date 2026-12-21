//! 狭い画面（スマートフォンの縦など）: 区画の枠の代わりにパネルを 1 枚ずつ出し、下のタブで切り替える。
//! パネルの並び・中身は区画のまま（広げれば枠に戻る）。出すのは最後に触った区画で今選んでいるパネルで、下のタブで
//! 選ぶと区画でもそのパネルを選ぶ

use super::*;
use crate::layout::Areas;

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

/// 出すパネル: 最後に触った区画（無ければ図）で選んでいるパネル。その区画が空なら最初のパネル
pub(super) fn shown_id(areas: &Areas, last: Option<layout::Area>) -> Option<u64> {
    areas
        .shown(last.unwrap_or(layout::Area::Figure))
        .or_else(|| areas.tabs().next())
        .map(|p| p.id)
}

/// 下のタブ（パネルの名前と「＋」）を描き、残りに選んでいるパネルを描く。選び直したパネルの番号を返す
/// （ドックで選ぶのは呼ぶ側。viewer が Core を借りているので）
pub(super) fn show(
    ui: &mut Ui,
    areas: &mut Areas,
    last: Option<layout::Area>,
    viewer: &mut Viewer<'_>,
) -> Option<u64> {
    let tabs: Vec<(u64, String)> = areas.tabs().map(|p| (p.id, p.title())).collect();
    let shown = shown_id(areas, last);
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
                        // パネルを足す（全部の種類。種類の区画に入る）
                        let b = ui.add(egui::Button::new("＋").min_size(egui::vec2(40.0, 36.0)));
                        let b = b.on_hover_text(tr("Add a panel"));
                        egui::Popup::menu(&b).show(|ui| {
                            if let Some(k) = menus::add_list(ui, None) {
                                viewer.added.push((None, k));
                            }
                        });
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
            viewer.area = None;
            let pane = areas.tabs_mut().find(|p| Some(p.id) == shown);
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
