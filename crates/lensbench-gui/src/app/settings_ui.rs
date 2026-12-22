//! 右の設定（設定の区画の 1 枚）: 文書の選択（[`lensbench_docedit::selection::Selection`]）を読むだけで中身を決める。
//! 面を選んでいれば面の詳細、機構部品ならその欄、要素・寸法・先頭の絞りなら要素の欄、群・光束・光源・結果のボードのカード・実行ならその欄、何も選ばなければ系の要約とシステムの設定

use super::*;
use lensbench_docedit::selection::Pick;

/// 右の設定に出す物
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shown {
    /// 何も選んでいない: 系の要約とシステムの設定
    System,
    /// 要素・寸法・先頭の絞り（図・札で選んだ）
    Element,
    /// 機構部品
    Mech,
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
    /// 今の種類の実行
    Run,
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
            _ if s.shown_mech().is_some() => Shown::Mech,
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
            _ if matches!(s.pick(), Pick::Run) => Shown::Run,
            _ if s.card().is_some() && self.d.p.board_ui.editing.is_some() => Shown::Card,
            _ if cv.sel().is_some() || cv.lead() || cv.dim.is_some() => Shown::Element,
            _ => Shown::System,
        }
    }

    pub(super) fn settings_ui(&mut self, ui: &mut Ui) {
        let shown = self.settings_shown();
        if shown != Shown::Element {
            // ガラスの欄が出ていない（面の詳細など）: 行き先は無く、残った名前を後で遅れて入れない
            self.d.p.glass_to = None;
            if self.d.p.glass_put.take().is_some() {
                self.fail(tr("The glass field to fill is no longer in the settings"));
            }
        }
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
        let marks = shown != Shown::System || self.d.p.sys_tab == SysTab::Settings;
        if marks && self.d.loc.combo_path.is_some() {
            self.begin_state_marks(shown);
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
                Shown::Element => self.element_settings_ui(ui),
                Shown::Group => {
                    let rows = self.d.doc.view();
                    let id = self.d.p.sel.group().unwrap_or_default();
                    if let Some(e) = crate::combo::group_settings(ui, self.d.doc.win(&rows), id) {
                        self.apply_fig(crate::combo::FigAct::Bar(e));
                    }
                }
                Shown::Mech => self.mech_settings_ui(ui),
                Shown::Surface(_) => self.surface_settings_ui(ui),
                Shown::Beam => self.beam_settings_ui(ui),
                Shown::Source => self.source_settings_ui(ui),
                Shown::Card => self.card_settings_ui(ui),
                Shown::Run => self.run_set_ui(ui),
            });
        if let Some(it) = crate::state_table::mark::end() {
            self.vary_by_state(it);
        }
    }

    /// 値の横の「状態ごとに変える」の印の読む物を置く（欄の持ち主の要素・面）
    fn begin_state_marks(&self, shown: Shown) {
        let elem = match shown {
            Shown::Element => {
                let cv = &self.d.p.combo_view;
                // 寸法はその前の要素の後ろの間隔
                (cv.dim.or(cv.sel())).and_then(|k| self.d.doc.view().ids().get(k).cloned())
            }
            _ => None,
        };
        let face = match shown {
            Shown::Surface(j) => {
                let v = self.d.doc.view();
                let (ids, rows) = (v.span_ids(), &self.d.sys.ld_rows);
                let spans = lens_data::elem_spans(&ids, &self.d.sys.elem_blocks, v.lead_stop, rows);
                self.combo_face(&spans, j)
                    .and_then(|(k, i)| Some((ids.get(k)?.clone(), i)))
            }
            _ => None,
        };
        let mc = self.d.doc.mc_doc();
        crate::state_table::mark::begin(mc, &self.d.p.states.pinned, elem, face);
    }

    /// 選んだ要素・寸法・先頭の絞りの欄
    fn element_settings_ui(&mut self, ui: &mut Ui) {
        let rows = self.d.doc.view();
        let (mut elem, mut act) = (None, None);
        let owner = self.d.p.sel.pick().clone();
        let put = self.d.p.glass_put.take();
        let drawn = crate::glass_edit::fields_of(ui, owner.clone(), put, |ui| {
            let view = &mut self.d.p.combo_view;
            act = crate::combo::settings(ui, self.d.doc.win(&rows), view, &mut elem);
        });
        self.apply_window(elem);
        if let Some(a) = act {
            self.msgs.push(Msg::Combo(a));
        }
        if drawn.lost {
            self.fail(tr("The glass field to fill is no longer in the settings"));
        }
        let to = &mut self.d.p.glass_to;
        if let Some(f) = drawn.ask {
            self.browser.pick_glass(&f.text);
            *to = Some(f);
            self.msgs.push(Msg::FocusKind(Kind::Glasses));
        } else {
            // 同じ物の欄を選んで開いていれば、その欄のまま（字は今のものに）
            *to = drawn.keep(to.take());
        }
        lensbench_gui_kit::widgets::scroll_gap(ui);
    }

    /// 選んだ機構部品の欄（置く所・保持・寸法・差し替え）
    fn mech_settings_ui(&mut self, ui: &mut Ui) {
        use crate::catalog::mech_rows::{held_diameter, mech_ui, MechAct, MechRefs};
        let t = self.d.doc.truth_ref();
        let name = self.d.p.sel.shown_mech();
        let Some(k) = name.and_then(|n| t.mechanics.iter().position(|m| m.name == n)) else {
            return;
        };
        // 差し替えの候補・保持する要素の径はカタログの一覧から
        let lenses = &self.browser.lenses;
        let held = held_diameter(t, &t.mechanics[k], lenses);
        let ids: Vec<String> = (self.d.doc.view().ids().into_iter())
            .filter(|x| !x.is_empty())
            .collect();
        let airs = self.d.doc.mc_doc().spacer_airs();
        // 写しに描き、変えたら文書の操作にする
        let mut ms = t.mechanics.clone();
        let draft = &mut self.d.p.mech_name;
        let refs = MechRefs {
            ids: &ids,
            airs: &airs,
            lenses,
            held,
        };
        let act = mech_ui(ui, &mut ms, k, &refs, draft);
        let changed = ms != t.mechanics;
        let name = ms[k].name.clone();
        if act == Some(MechAct::Remove) {
            ms.remove(k);
        }
        if changed || act == Some(MechAct::Remove) {
            if let Err(e) = self.set_mechanics(ms) {
                self.fail(e);
            }
        }
        match act {
            Some(MechAct::Save(kind)) => {
                self.p.cat_save.open_for_mech(&name, kind);
                self.list_cat_save();
            }
            Some(MechAct::Rename(n)) => self.rename_mech(&name, n),
            _ => {}
        }
    }

    /// 選んだ要素・寸法・先頭の絞り・光束・光源・機構部品の名前（右の設定の頭）
    pub(super) fn picked_name(&self) -> String {
        if let Some(n) = self.d.p.sel.shown_mech() {
            return trf("Mechanical part {}", &[&n]);
        }
        match self.d.p.sel.pick() {
            Pick::Group(n) => return trf("Group {}", &[n]),
            Pick::Beam(n) => return trf("Beam {}", &[n]),
            Pick::Source(n) => return trf("Light source {}", &[n]),
            Pick::Run => return trf("Run: {}", &[&tr(self.d.p.run_kind.label())]),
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
