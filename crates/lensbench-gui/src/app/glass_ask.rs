//! カタログに無いガラスで開けなかったときの案内と、モデルガラスにした写しで開き直す

use std::path::PathBuf;

use egui::RichText;

use super::*;
use lensbench_gui_base::i18n::{tr, trf};

impl Core {
    /// カタログに無いガラスで開けなかったときの案内
    pub(super) fn missing_glass_window(&mut self, ctx: &egui::Context) {
        let Some(m) = self.d.missing_glass.clone() else {
            return;
        };
        if m.model.is_some() {
            return;
        }
        let mut open = true;
        let mut act = None;
        egui::Window::new(tr("Glass not found"))
            .open(&mut open)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(trf(
                    "Cannot open {}: glass {} is not in the catalogs.",
                    &[
                        &m.file
                            .file_name()
                            .map(|x| x.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        &m.names.join(lensbench_gui_base::i18n::tr(", ")),
                    ],
                ));
                ui.label(
                    RichText::new(tr(
                        "Add the folder of the maker's glass catalog (.AGF), or open with model glasses from the nd and νd written in the .zmx.",
                    ))
                    .small(),
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button(tr("Add catalog folders…")).clicked() {
                        act = Some(0);
                    }
                    let zmx = m
                        .file
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("zmx"));
                    if ui
                        .add_enabled(zmx, egui::Button::new(tr("Open with model glasses (nd, νd)")))
                        .on_hover_text(tr(
                            "Opens a copy in a temporary folder (the original file is unchanged; use Save As)",
                        ))
                        .on_disabled_hover_text(tr("Only .zmx files can be substituted"))
                        .clicked()
                    {
                        act = Some(1);
                    }
                });
            });
        match act {
            Some(0) => {
                // 足した後に開き直すのは利用者なので、空のタブは片付ける
                self.folders_open = true;
                self.d.missing_glass = None;
                self.tab_opened(false);
            }
            Some(1) => self.open_model_glass(),
            _ if !open => {
                self.d.missing_glass = None;
                self.tab_opened(false);
            }
            _ => {}
        }
    }

    /// カタログに無いガラスをモデルガラスにした写しを一時フォルダに作って開く
    pub(super) fn open_model_glass(&mut self) {
        let Some(m) = self.d.missing_glass.as_mut() else {
            return;
        };
        m.tries += 1;
        let src = m.model.clone().unwrap_or_else(|| m.file.clone());
        let text = match lensbench_core::vfs::read(&src) {
            Ok(b) => lensbench_core::glass::decode_text(&b),
            Err(e) => {
                return self.no_model_glass(format!("{}: {e}", src.display()));
            }
        };
        let (out, done) = model_glass_zmx(&text, &m.names);
        if done.is_empty() {
            let text = trf(
                "Glass {} has no nd/νd in the file, so it cannot be substituted",
                &[&m.names.join(lensbench_gui_base::i18n::tr(", "))],
            );
            return self.no_model_glass(text);
        }
        let dir = if cfg!(target_arch = "wasm32") {
            PathBuf::from("/tmp/model-glass")
        } else {
            std::env::temp_dir().join("lensbench-model-glass")
        };
        let _ = lensbench_core::vfs::create_dir_all(&dir);
        let name = m
            .file
            .file_name()
            .map(|x| x.to_string_lossy().into_owned())
            .unwrap_or_else(|| "system.zmx".into());
        let dst = dir.join(name);
        if let Err(e) = lensbench_core::vfs::write(&dst, out.as_bytes()) {
            return self.no_model_glass(format!("{}: {e}", dst.display()));
        }
        m.model = Some(dst.clone());
        m.stand_ins.extend(done);
        (self.d.loc.doc_path, self.d.loc.doc_from) = (None, None);
        // 組合せとして開く（まだ無いガラスがあれば、系として読んだ誤りでもう一度ここへ来る）
        self.d.reopen_same = true;
        self.open_doc_unlisted(&dst);
    }

    /// モデルガラスでも開けない: 理由を出して聞くのをやめる
    fn no_model_glass(&mut self, why: String) {
        self.d.missing_glass = None;
        self.open_failed(why);
        self.tab_opened(false);
    }
}
