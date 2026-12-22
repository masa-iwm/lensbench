//! 組合せの欄（要素の並び・空気・反転・群・状態）。catalog.rs から分けた

use super::*;
use lensbench_docedit::sys_parts::SysParts;

/// カタログのレンズの一覧（検索・絞り込み・品の操作・表の最低の行）に要る高さ
const LOW_LIST_H: f32 = 340.0;
/// 一覧と組合せを上下に分ける最低の高さ（一覧が 65 % で [`LOW_LIST_H`] を割らない）
pub(super) const STACK_H: f32 = LOW_LIST_H / 0.65;

impl Browser {
    /// 一覧と組合せを上下に分けると表の行が残らない低い区画（構造の木の下など）: 一覧に要る高さを取り、組合せまで通して
    /// 縦に送る。w はパネルの幅
    pub(super) fn lens_stack(&mut self, ui: &mut Ui, doc: &ComboDoc, w: f32) -> Option<Action> {
        egui::ScrollArea::vertical()
            .id_salt("lens_stack")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(w);
                let size = egui::vec2(ui.available_width(), LOW_LIST_H);
                ui.allocate_ui(size, |ui| {
                    ui.set_min_height(LOW_LIST_H);
                    self.lens_list(ui, doc);
                });
                ui.separator();
                self.combo_ui(ui, doc)
            })
            .inner
    }

    pub(super) fn combo_ui(&mut self, ui: &mut Ui, doc: &ComboDoc) -> Option<Action> {
        let mut act = None;
        let mut edit = None;
        // 名前・設定の要約・機構部品は文書の正から読む
        let md = doc.mc_doc();
        let (summary, problems) = (md.sys().settings_summary(), md.sys().settings_problems());
        let name0 = doc.name().to_string();
        ui.heading(tr("Combination"));
        ui.label(tr("Double-click a row in the list (or \"Add to combination\") to add it right after the element selected in the layout figure (or at the end). The list is in the order light travels (indented rows are behind a BS branch)."));
        ui.horizontal(|ui| {
            let lbl = ui.label(tr("Name"));
            // 欄はパネルの幅に合わせる（既定の幅だと狭いパネルで中身全体が広がる）
            let mut name = name0.clone();
            if ui
                .add(egui::TextEdit::singleline(&mut name).desired_width(ui.available_width()))
                .labelled_by(lbl.id)
                .changed()
            {
                act = Some(Action::Edit(ComboEdit::Name(name)));
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(tr("⚙ System settings"))
                .on_hover_text(tr(
                    "Aperture, fields, wavelengths and weights, ray aiming, object distance, stop position, and more",
                ))
                .clicked()
            {
                act = Some(Action::SysSettings);
            }
            ui.label(RichText::new(summary).small().weak());
        });
        for p in &problems {
            ui.label(RichText::new(format!("⚠ {p}")).color(theme::error(ui.visuals())));
        }
        ui.separator();
        // 文書の行（図・要素の設定と同じ経路に沿った並び。分岐の先も）。ロック・状態・分岐を尊重する
        let w = doc.view();
        let n = w.len();
        let mut op: Option<(usize, i32)> = None; // (行, -1 上へ / +1 下へ / 0 消す)
        egui::ScrollArea::vertical()
            .max_height(ui.available_height() - 40.0)
            .show(ui, |ui| {
                egui::Grid::new("picks")
                    .striped(true)
                    .num_columns(4)
                    .show(ui, |ui| {
                        // 見えない行は同じ大きさの空きにする（板の多い系で毎フレーム全部の行を組まない）。行の高さと
                        // 列の幅は組んだ行で測って覚える（列の幅が変わると下の欄の折り返しが変わる）
                        let mid = ui.scope_id().with("picks-measure");
                        let (mut row_h, mut cols): (f32, [f32; 4]) =
                            ui.data(|d| d.get_temp(mid)).unwrap_or((
                                ui.spacing().interact_size.y + ui.spacing().item_spacing.y,
                                [0.0; 4],
                            ));
                        let clip = ui.clip_rect();
                        for k in 0..n {
                            let top = ui.cursor().top();
                            if k > 0 && (top > clip.bottom() || top + row_h < clip.top()) {
                                let gap = (row_h - ui.spacing().item_spacing.y).max(0.0);
                                for (c, &cw) in cols.iter().enumerate() {
                                    let h = if c == 0 { gap } else { 0.0 };
                                    ui.allocate_exact_size(egui::vec2(cw, h), egui::Sense::hover());
                                }
                                ui.end_row();
                                continue;
                            }
                            let indent = "  ".repeat(2 * w.depth(k));
                            let mut cell = [0.0f32; 4];
                            cell[0] = ui
                                .label(if w.branched(k) {
                                    // 分岐の先は組合せの図・要素の設定で
                                    trf(
                                        "{}. {} (branched)",
                                        &[&format!("{indent}{}", k + 1), &w.label(k)],
                                    )
                                } else {
                                    format!("{indent}{}. {}", k + 1, w.label(k))
                                })
                                .rect
                                .width();
                            cell[1] = if w.reversible(k) {
                                let mut rev = w.reversed(k);
                                let r = ui
                                    .add_enabled(
                                        !w.locked(k),
                                        egui::Checkbox::new(&mut rev, tr("Reverse")),
                                    )
                                    .on_hover_text(tr("Place the lens reversed"));
                                if r.changed() {
                                    edit = Some(ComboEdit::Reverse(k, rev));
                                }
                                r.rect.width()
                            } else {
                                ui.label("").rect.width()
                            };
                            cell[2] = ui
                                .horizontal(|ui| {
                                    if let Some(was) = w.air(k) {
                                        let lbl = ui.label(if k + 1 == n {
                                            tr("To image")
                                        } else {
                                            tr("Air after")
                                        });
                                        let mut t = was;
                                        ui.add_enabled(
                                            !w.fixed(k),
                                            lensbench_gui_kit::widgets::Num::new(&mut t)
                                                .range(0.0..=f64::INFINITY)
                                                .suffix(" mm"),
                                        )
                                        .labelled_by(lbl.id);
                                        if t != was {
                                            edit = Some(ComboEdit::Air(k, t));
                                        }
                                    }
                                })
                                .response
                                .rect
                                .width();
                            cell[3] = ui
                                .horizontal(|ui| {
                                    if ui
                                        .add_enabled(w.can_swap(k, -1), egui::Button::new("↑"))
                                        .clicked()
                                    {
                                        op = Some((k, -1));
                                    }
                                    if ui
                                        .add_enabled(w.can_swap(k, 1), egui::Button::new("↓"))
                                        .clicked()
                                    {
                                        op = Some((k, 1));
                                    }
                                    if ui
                                        .button("✖")
                                        .on_hover_text(tr("Remove (Ctrl+Z to undo)"))
                                        .clicked()
                                    {
                                        op = Some((k, 0));
                                    }
                                })
                                .response
                                .rect
                                .width();
                            ui.end_row();
                            let h = ui.cursor().top() - top;
                            if h > 0.0 {
                                row_h = h;
                            }
                            for (c, v) in cols.iter_mut().zip(cell) {
                                *c = c.max(v);
                            }
                        }
                        ui.data_mut(|d| d.insert_temp(mid, (row_h, cols)));
                    });
                if let Some(t) = Some(doc.truth_ref()).filter(|t| !t.mechanics.is_empty()) {
                    ui.separator();
                    let held = mech_rows::held_diameters(t, &self.lenses);
                    // 保持する要素（id のあるもの）と、間隔環を置ける空気（id のあるもの）
                    let ids: Vec<String> = w.ids().into_iter().filter(|x| !x.is_empty()).collect();
                    let airs = md.spacer_airs();
                    // 写しに描き、変えたら編集にする（文書を直接書かない）
                    let mut ms = t.mechanics.clone();
                    if let Some((name, kind)) =
                        mech_ui(ui, &mut ms, &ids, &airs, &self.lenses, &held)
                    {
                        act = Some(Action::SaveMech(name, kind));
                    }
                    if ms != t.mechanics {
                        edit = Some(ComboEdit::Mechanics(ms));
                    }
                }
            });
        match op {
            Some((k, 0)) => edit = Some(ComboEdit::Remove(k)),
            Some((k, d)) => edit = Some(ComboEdit::Swap(k, d)),
            None => {}
        }
        if let Some(e) = edit {
            act = Some(Action::Edit(e));
        }
        ui.horizontal_wrapped(|ui| {
            let ok = !w.is_empty() && problems.is_empty();
            if ui
                .add_enabled(
                    ok,
                    egui::Button::new(
                        RichText::new(tr("▶ Build a system from this combination")).strong(),
                    ),
                )
                .on_hover_text(tr("Writes a project file (.json) and loads it"))
                .clicked()
            {
                act = Some(Action::Build(doc.project_now()));
            }
            if ui
                .add_enabled(!w.is_empty(), egui::Button::new(tr("Clear")))
                .on_hover_text(tr("Same as New (Ctrl+N). Ctrl+Z to undo"))
                .clicked()
            {
                act = Some(Action::New);
            }
        });
        act
    }
}
