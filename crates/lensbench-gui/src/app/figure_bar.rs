//! 図の上の帯（1 行）: 左に表示面、右に「表示の設定」（吹き出し）・「…」（写す・書き出す・仕上げ）・「?」（操作の案内）。
//! 書き出しの窓（形式と細かさ）もここ

use super::export_menu::{copy_items, LAYOUT_EXPORT_FORMATS, LAYOUT_MOVIE};
use super::*;
use lensbench_gui_base::image_back::ImageBack;
use lensbench_gui_kit::widgets::fig_nav;
use lensbench_gui_model::plane::turn_hint;

/// 帯がこれより狭ければ「表示の設定」を印だけにする
const SHORT: f32 = 380.0;

impl Core {
    /// 図の上の帯。id はパネル（図を画像で写すときの切り出しに使う）
    pub(super) fn figure_bar(&mut self, ui: &mut Ui, id: u64) {
        let before = self.layout_params();
        ui.horizontal(|ui| {
            let short = ui.available_width() < SHORT;
            for p in ViewPlane::ALL {
                let r = ui.selectable_value(&mut self.d.ses.view_plane, p, p.label());
                match p {
                    ViewPlane::Unfold => {
                        r.on_hover_text(tr(
                            "Sections after mirror/BS folds laid out along the original axis (moves along the axis only)",
                        ));
                    }
                    ViewPlane::D3 => {
                        r.on_hover_text(turn_hint());
                    }
                    _ => {}
                }
            }
            // 別の窓に出しているとき（本体の帯が見えない）
            self.window_conds(ui, false);
            self.window_busy(ui, self.busy_short());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.figure_help(ui);
                self.figure_menu(ui, id);
                self.display_settings(ui, short);
            });
        });
        // 写し方・書き出しだけの変更では頼み直さない
        if self.layout_params() != before {
            self.request_layout();
        }
    }

    /// 「?」: 図の操作の案内
    fn figure_help(&mut self, ui: &mut Ui) {
        let low = self.d.p.combo_view.low();
        let d3 = self.d.ses.view_plane == ViewPlane::D3;
        let b = ui.button("?").accessible_name(tr("How to use the layout"));
        egui::Popup::from_toggle_button_response(&b)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(380.0)
            .show(|ui| {
                if d3 {
                    ui.label(turn_hint());
                    return;
                }
                ui.label(crate::combo::element::pick_hint(low));
                ui.label(tr("Wheel to zoom, middle-drag or Space+drag to pan, double-click an empty place to fit. In 3D, drag to rotate"));
                ui.label(tr("With a group selected in the tree, drag any of its elements to move the group along the axis"));
            });
    }

    /// 「…」: 写す・書き出す
    fn figure_menu(&mut self, ui: &mut Ui, id: u64) {
        let (mut shot, mut export) = (false, false);
        let r = lensbench_gui_kit::widgets::menu::menu_button(ui, "…", |ui| {
            if let Some(d) = &self.d.layout_data {
                ui.weak(tr("Copy"));
                shot = copy_items(ui, || d.json(), true);
                fig_nav::image_back_menu(ui);
                ui.separator();
            }
            export = ui
                .button(tr("Export the layout…"))
                .on_hover_text(tr(
                    "Export with the current view and overlaid states. 2D formats draw the section, 3D formats the solids",
                ))
                .clicked();
            if export {
                ui.close();
            }
        });
        r.response.accessible_name(tr("More for the layout"));
        if shot && fig_nav::image_back(ui.ctx()) != ImageBack::Screen {
            self.d.p.combo_view.copy = true;
        } else if shot {
            self.shot = Some((id, true, "layout".into()));
            image_util::request_screenshot(ui.ctx());
        }
        if export {
            self.export_open = true;
        }
    }

    /// 「表示の設定」: 描く視野・波長・光線、重ねる構成、名前と寸法
    fn display_settings(&mut self, ui: &mut Ui, short: bool) {
        let mut text = if short { "⚙" } else { tr("Display settings") }.to_string();
        if !self.s.rays.is_default() || self.d.overlay.any() {
            text += " ●";
        }
        let b = ui.button(text).accessible_name(tr("Display settings"));
        if let Some(open) = self.show_display.take() {
            let id = egui::Popup::default_response_id(&b);
            if open {
                egui::Popup::open_id(ui.ctx(), id);
            } else {
                egui::Popup::close_id(ui.ctx(), id);
            }
        }
        let (nf, nw) = (self.n_fields(), self.waves_um().len());
        egui::Popup::from_toggle_button_response(&b)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(440.0)
            .show(|ui| {
                lensbench_gui_kit::widgets::menu::scroll(ui, |ui| {
                    self.s.rays.ui(ui, nf, nw);
                    crate::layout_rays::overlay_ui(
                        &mut self.d.overlay,
                        ui,
                        self.d.ses.view_plane.vert(),
                    );
                    if !self.s.rays.is_default() && ui.button(tr("Reset to default")).clicked() {
                        self.s.rays = Default::default();
                    }
                });
            });
    }

    /// 書き出しの窓: 形式と、その形式で効く細かさ。「エクスポート…」で保存先を選ぶ
    pub(super) fn export_window(&mut self, ctx: &egui::Context) {
        if !self.export_open {
            return;
        }
        let mut open = true;
        let mut go = false;
        // 選んでいなければ見る面から（2D は断面、3D は立体）
        let chosen = (self.export_ext).filter(|e| *e != LAYOUT_MOVIE.1 || self.has_motions());
        let ext = chosen.unwrap_or(match self.d.ses.view_plane {
            ViewPlane::D3 => "step",
            _ => "svg",
        });
        egui::Window::new(tr("Export the layout"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let gif = self.has_motions().then_some(LAYOUT_MOVIE);
                    for (name, e) in LAYOUT_EXPORT_FORMATS.into_iter().chain(gif) {
                        if ui.selectable_label(e == ext, name).clicked() {
                            self.export_ext = Some(e);
                        }
                    }
                });
                ui.separator();
                let flat = LAYOUT_EXPORT_FORMATS
                    .iter()
                    .chain([&LAYOUT_MOVIE])
                    .any(|(n, e)| *e == ext && n.ends_with("(2D)"));
                let motions = &self.d.doc.truth_ref().motions;
                self.s.export.ui(ui, ext, flat, motions);
                ui.separator();
                go = ui.button(tr("Export…")).clicked();
            });
        self.export_open = open && !go;
        if go {
            self.export_layout(ext);
        }
    }

    /// レイアウトを形式 ext で書き出す。今の見る面・重ねた構成・表示の設定で
    fn export_layout(&mut self, ext: &'static str) {
        let file = self.d.loc.file.as_ref().and_then(|f| f.file_stem());
        let base = file.map_or("layout".into(), |x| x.to_string_lossy().into_owned());
        let d = crate::files::FileDialog::new()
            .add_filter(ext.to_uppercase(), &[ext])
            .set_file_name(format!("{base}.{ext}"));
        self.save_as(d, move |c, p| {
            let mut r = c.s.export.req(c.layout_params(), p.display().to_string());
            r.movie = c.s.export.movie(ext, &c.d.doc.truth_ref().motions);
            // 連番の名前は、保存の窓が確かめていない
            let frames = r.movie.as_ref().filter(|_| ext == "png");
            let taken = frames.map_or_else(Vec::new, |m| docs::frames_taken(&p, m.frames));
            let write = move |c: &mut Core| {
                c.call(Tag::LayoutExport, Call::LayoutExport(Box::new(r)));
            };
            if taken.is_empty() {
                return write(c);
            }
            let (title, text) = docs::ask_frames(&taken);
            c.ask_with(title, &text, docs::changed_choices(), move |c, a| match a {
                Some(true) => c.export_layout(ext),
                Some(false) => write(c),
                None => c.info(tr("Not exported")),
            });
        });
    }
}
