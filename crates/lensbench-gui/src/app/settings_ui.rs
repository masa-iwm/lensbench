//! 右の設定（設定の区画の 1 枚）: 文書の選択（[`lensbench_docedit::selection::Selection`]）を読むだけで中身を決める。
//! 面を選んでいれば面の詳細、要素・寸法・先頭の絞りなら要素の欄、群・光束・光源・結果のボードのカードならその欄、何も選ばなければ系の要約とシステムの設定

use super::*;
use lensbench_docedit::selection::Pick;

/// 右の設定に出す物
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shown {
    /// 何も選んでいない: 系の要約とシステムの設定
    System,
    /// 要素・寸法・先頭の絞り（図・札で選んだ）
    Element,
    /// 群
    Group,
    /// 面（表で選んだ。系の面の番号）
    Surface(usize),
    /// 光束
    Beam,
    /// 光源
    Source,
    /// 結果のボードのカード
    Card,
}

/// 何も選んでいないときに出す物
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum SysTab {
    /// 系の要約（焦点距離・F 値などと見るパラメータ）
    #[default]
    Summary,
    /// システムの設定
    Settings,
}

impl Core {
    /// 右の設定に今出す物（選択が `sel_in` で図・表へ写った後に読む）
    pub(crate) fn settings_shown(&self) -> Shown {
        let s = &self.d.p.sel;
        let cv = &self.d.p.combo_view;
        let row = self.d.p.ld.cur.map(|c| c.0);
        match row {
            Some(j)
                if s.shown_face().is_some()
                    && !self.d.p.ld.cur_folded
                    && j < self.d.sys.ld_rows.len() =>
            {
                Shown::Surface(j)
            }
            _ if s.group().is_some() => Shown::Group,
            _ if matches!(s.pick(), Pick::Beam(_)) => Shown::Beam,
            _ if matches!(s.pick(), Pick::Source(_)) => Shown::Source,
            _ if s.card().is_some() && self.d.p.board_ui.editing.is_some() => Shown::Card,
            _ if cv.sel().is_some() || cv.lead() || cv.dim.is_some() => Shown::Element,
            _ => Shown::System,
        }
    }

    pub(super) fn settings_ui(&mut self, ui: &mut Ui) {
        let shown = self.settings_shown();
        if shown != Shown::System {
            ui.horizontal(|ui| {
                let what = match shown {
                    Shown::Surface(j) => trf("Surface {}", &[&j]),
                    _ => self.picked_name(),
                };
                ui.label(RichText::new(what).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button(tr("System settings"))
                        .accessible_name(tr("Back to the system settings"))
                        .on_hover_text(tr(
                            "Clear the selection and show the system settings here (Esc in the figure)",
                        ))
                        .clicked()
                    {
                        self.msgs.push(Msg::SystemSettings);
                    }
                });
            });
            ui.separator();
        }
        // 横にも送る（BS の口の並びなど、細い区画に収まらない行がある）
        egui::ScrollArea::both()
            .id_salt(("settings", std::mem::discriminant(&shown)))
            .auto_shrink([false, false])
            .show(ui, |ui| match shown {
                Shown::System => {
                    if self.d.loc.combo_path.is_some() && !self.d.doc.view().is_empty() {
                        ui.label(
                            RichText::new(tr(
                                "Select an element, a dimension or a surface to change its settings here",
                            ))
                            .small()
                            .color(theme::weak_text(ui.visuals())),
                        )
                        .on_hover_text(crate::combo::element::pick_hint(false));
                    }
                    let can_set = self.d.sys.summary.is_some() || self.d.loc.combo_path.is_some();
                    if can_set {
                        let tab = &mut self.d.p.sys_tab;
                        ui.horizontal(|ui| {
                            ui.selectable_value(tab, SysTab::Summary, tr("System summary"))
                                .accessible_name(tr("Show the system summary"));
                            ui.selectable_value(tab, SysTab::Settings, tr("System settings"))
                                .accessible_name(tr("Show the system settings"));
                        });
                        ui.separator();
                    }
                    match self.d.p.sys_tab {
                        SysTab::Settings if can_set => self.sysset_ui(ui),
                        _ => self.system_ui(ui),
                    }
                }
                Shown::Element => {
                    let rows = self.d.doc.view();
                    let mut elem = None;
                    let act = crate::combo::settings(
                        ui,
                        self.d.doc.win(&rows),
                        &mut self.d.p.combo_view,
                        &mut elem,
                    );
                    self.apply_window(elem);
                    if let Some(a) = act {
                        self.msgs.push(Msg::Combo(a));
                    }
                    lensbench_gui_kit::widgets::scroll_gap(ui);
                }
                Shown::Group => {
                    let rows = self.d.doc.view();
                    let id = self.d.p.sel.group().unwrap_or_default();
                    if let Some(e) = crate::combo::group_settings(ui, self.d.doc.win(&rows), id) {
                        self.apply_fig(crate::combo::FigAct::Bar(e));
                    }
                }
                Shown::Surface(_) => self.surface_settings_ui(ui),
                Shown::Beam => self.beam_settings_ui(ui),
                Shown::Source => self.source_settings_ui(ui),
                Shown::Card => self.card_settings_ui(ui),
            });
    }

    /// 選んだ要素・寸法・先頭の絞り・光束・光源の名前（右の設定の頭）
    fn picked_name(&self) -> String {
        match self.d.p.sel.pick() {
            Pick::Group(n) => return trf("Group {}", &[n]),
            Pick::Beam(n) => return trf("Beam {}", &[n]),
            Pick::Source(n) => return trf("Light source {}", &[n]),
            Pick::Card(_) => {
                let cmd = self.d.p.board_ui.editing.as_ref().map(|e| &e.1.cmd);
                return cmd.map(|c| layout::analysis_label(c)).unwrap_or_default();
            }
            _ => {}
        }
        let cv = &self.d.p.combo_view;
        let rows = self.d.doc.view();
        if cv.lead() {
            return tr("Aperture stop").to_string();
        }
        if let Some(g) = cv.dim {
            return tr("Gap").to_string() + &rows_gap_name(&rows, g);
        }
        match cv.sel().filter(|&k| k < rows.len()) {
            Some(k) => rows.label(k),
            None => String::new(),
        }
    }
}

/// 寸法 g の両端の名前（「 L1 → L2」）
fn rows_gap_name(rows: &lensbench_docedit::doc_view::DocView, g: usize) -> String {
    let n = rows.len();
    if g == crate::combo::STOP_GAP {
        return format!(" {}", tr("Stop → first element"));
    }
    if g >= n {
        return String::new();
    }
    if g + 1 == n {
        format!(" {}", trf("{} → image", &[&rows.label(g)]))
    } else {
        format!(" {}", trf("{} → {}", &[&rows.label(g), &rows.label(g + 1)]))
    }
}
