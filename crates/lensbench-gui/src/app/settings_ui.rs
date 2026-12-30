//! 右の設定（設定の区画の 1 枚）: 文書の選択（[`lensbench_docedit::selection::Selection`]）を読むだけで中身を決める。
//! 面を選んでいれば面の詳細、機構部品ならその欄、要素・寸法・先頭の絞りなら要素の欄、群・光束・光源・表面の仕上げ・結果のボードのカード・実行ならその欄、何も選ばなければシステムの設定

use super::*;
use lensbench_docedit::selection::Pick;

/// 右の設定に出す物
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shown {
    /// 何も選んでいない: システムの設定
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
    /// 表面の仕上げ
    Finish,
    /// 結果のボードのカード
    Card,
    /// 今の種類の実行
    Run,
}

impl Core {
    /// 右の設定に今出す物（選択が `sel_in` で図・表へ写った後に読む）
    pub(crate) fn settings_shown(&self) -> Shown {
        let s = &self.d.p.sel;
        let cv = &self.d.p.combo_view;
        let row = self.d.p.ld.cur.map(|c| c.0);
        // 設計・公差の場は、選び直すまで実行の設定
        let runs = matches!(self.s.space, Space::Design | Space::Tolerance);
        if runs && s.aside() {
            return Shown::Run;
        }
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
            _ if matches!(s.pick(), Pick::Finish(_)) => Shown::Finish,
            _ if matches!(s.pick(), Pick::Run) => Shown::Run,
            _ if s.card().is_some() && self.d.p.board_ui.editing.is_some() => Shown::Card,
            _ if cv.sel().is_some() || cv.lead() || cv.dim.is_some() => Shown::Element,
            _ => Shown::System,
        }
    }

    pub(super) fn settings_ui(&mut self, ui: &mut Ui) {
        let shown = self.settings_shown();
        if !matches!(shown, Shown::Element | Shown::Surface(_)) {
            // ガラスの欄が出ていない（光束など）: 行き先は無く、残った名前を後で遅れて入れない
            self.d.p.glass_to = None;
            if self.d.p.glass_put.take().is_some() {
                self.fail(tr("The glass field to fill is no longer in the settings"));
            }
        }
        if shown != Shown::System {
            let what = match shown {
                Shown::Surface(j) => trf("Surface {}", &[&j]),
                Shown::Run => trf("Run: {}", &[&tr(self.d.p.run_kind.label())]),
                _ => self.picked_name(),
            };
            let kind = self.picked_kind();
            let line = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
            let right = egui::Layout::right_to_left(egui::Align::Center);
            // 操作は右の端に、名前は残りの幅で（入りきらなければ後ろを省く）
            ui.allocate_ui_with_layout(line, right, |ui| {
                if ui
                    .small_button(tr("System"))
                    .accessible_name(tr("Back to the system properties"))
                    .on_hover_text(tr(
                        "Clear the selection and show the system properties here (Esc in the figure)",
                    ))
                    .clicked()
                {
                    self.msgs.push(Msg::SystemSettings);
                }
                // 面の詳細では出さない（操作は面でなく要素にかかり、要素ごと消える）
                if !matches!(shown, Shown::Surface(_) | Shown::Run) {
                    self.picked_menu(ui);
                }
                let left = egui::Layout::left_to_right(egui::Align::Center);
                ui.with_layout(left, |ui| {
                    let name = egui::Label::new(RichText::new(what).strong()).truncate();
                    let id = match (shown, self.d.p.sel.pick()) {
                        (Shown::Element, Pick::Element(id)) | (Shown::Group, Pick::Group(id)) => {
                            Some(id.clone())
                        }
                        _ => None,
                    };
                    match id {
                        Some(id) => {
                            let r = ui.add(name.sense(egui::Sense::click()));
                            if r.on_hover_text(tr("Double-click to rename")).double_clicked() {
                                self.ask_rename(&id);
                            }
                        }
                        None => {
                            ui.add(name);
                        }
                    }
                    if !kind.is_empty() {
                        let weak = theme::weak_text(ui.visuals());
                        ui.add(egui::Label::new(RichText::new(kind).color(weak)).truncate());
                    }
                });
            });
            ui.separator();
        }
        // システムの設定の目次は送っても頭に残す。部品が 1 つも無くても、波長や開口を先に決められる（開いている途中は欄を
        // 出さない）
        let opened = self.d.sys.summary.is_some() || self.d.loc.combo_path.is_some();
        let can_set = opened || self.opening().is_none();
        if shown == Shown::System && can_set {
            if let Some(s) = self.sys_goto.take() {
                crate::sysset::goto(ui.ctx(), s);
            }
            crate::sysset::toc(ui);
            ui.separator();
        }
        if self.d.loc.combo_path.is_some() {
            self.begin_state_marks(shown);
        }
        // 横にも送る（BS の口の並びなど、細い区画に収まらない行がある）
        let area = egui::ScrollArea::both()
            .id_salt(("settings", std::mem::discriminant(&shown)))
            .auto_shrink([false, false]);
        let margin = super::frame_ui::PANE_MARGIN.rightf();
        lensbench_gui_kit::widgets::scroll_beside(ui, margin, area, |ui| match shown {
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
                if !opened {
                    self.system_empty_ui(ui);
                    if can_set {
                        ui.separator();
                    }
                }
                if can_set {
                    self.sysset_ui(ui);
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
            Shown::Finish => self.finish_settings_ui(ui),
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
        let drawn = crate::glass_edit::fields_of(ui, (owner, None), put, |ui| {
            let view = &mut self.d.p.combo_view;
            act = crate::combo::settings(ui, self.d.core.doc.win(&rows), view, &mut elem);
        });
        self.apply_window(elem);
        if let Some(a) = act {
            self.msgs.push(Msg::Combo(a));
        }
        if let Some(m) = self.d.p.combo_view.mech.take() {
            self.choose_mech(&m);
        }
        self.glass_drawn(drawn);
        lensbench_gui_kit::widgets::scroll_gap(ui);
    }

    /// 描いた設定のガラスの欄の、頼みと行き先
    pub(super) fn glass_drawn(&mut self, drawn: crate::glass_edit::Drawn) {
        if drawn.lost {
            self.fail(tr("The glass field to fill is no longer in the settings"));
        }
        let glasses = self.doc_glasses();
        let to = &mut self.d.p.glass_to;
        if let Some(f) = drawn.ask {
            self.msgs
                .push(Msg::ShowGlass(lens_data::full_name(&f.text, &glasses)));
            *to = Some(f);
        } else {
            // 同じ物の欄を選んで開いていれば、その欄のまま（字は今のものに）
            *to = drawn.keep(to.take());
        }
    }

    /// 選んだ機構部品の欄（置く所・保持・寸法・差し替え）
    fn mech_settings_ui(&mut self, ui: &mut Ui) {
        use crate::catalog::mech_rows::{mech_ui, MechAct, MechRefs};
        use lensbench_gui_model::catalog::held_diameter;
        let t = self.d.core.doc.truth_ref();
        let name = self.d.p.sel.shown_mech();
        let Some(k) = name.and_then(|n| t.mechanics.iter().position(|m| m.name == n)) else {
            return;
        };
        // 差し替えの候補・保持する要素の径はカタログの一覧から
        let lenses = &self.browser.list.lenses;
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
        if changed {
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
            Some(MechAct::Swap(c)) => {
                let t = self.d.doc.target();
                let part = (&*c.vendor, &*c.catalog, &*c.item);
                match t.swap_mech(&name, part, None, &self.browser.list.lenses) {
                    Ok((msg, e)) => {
                        self.apply_cat(e);
                        self.info(msg);
                    }
                    Err(e) => self.fail(e),
                }
            }
            _ => {}
        }
    }

    /// 選んだ要素の型番と種類、BS の口の先ならその場所（プロパティの頭の名前の横）
    fn picked_kind(&self) -> String {
        let rows = self.d.doc.view();
        let Some(k) = (self.settings_shown() == Shown::Element)
            .then(|| self.d.p.combo_view.sel())
            .flatten()
            .filter(|&k| k < rows.len())
        else {
            return String::new();
        };
        let kind = rows.kind(k).label();
        let (id, label) = (&rows.rows[k].id, rows.label(k));
        let mut out = kind.to_string();
        // 名前（id）と種類のほかに、型番・ファイルの名前があれば前に
        if !id.is_empty() && label != *id && label != kind {
            out = format!("{label} · {out}");
        }
        match rows.where_label(k) {
            "" => out,
            at => format!("{out} {}", trf("(beyond {})", &[&at])),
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
            Pick::Finish(at) => return trf("Surface finish on {}", &[&at.label()]),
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
            Some(k) if !rows.rows[k].id.is_empty() => rows.rows[k].id.clone(),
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
    if g == crate::combo::OBJECT_GAP {
        let to = match rows.lead_stop {
            true => tr("Object → stop"),
            false => tr("Object → first element"),
        };
        return format!(" {to}");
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
