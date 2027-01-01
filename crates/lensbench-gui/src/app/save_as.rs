//! 保存先を選んでから書く。窓はネイティブでは別のスレッドで出すので、選んだ後の仕事を預けて、
//! 選び終わった後のフレームで [`Core::poll_saves`] が呼ぶ（メニューの中など、毎フレーム同じ所で呼べない所から使う）

use super::*;

/// 選んだパスで呼ぶ仕事
pub(super) type SaveThen = Box<dyn FnOnce(&mut Core, PathBuf)>;

/// 待たせた保存（[`Core::save_to`]）
pub(super) struct SaveTo {
    path: PathBuf,
    /// 書き換わったファイルでも聞かずに書く（窓で選んだ保存先か、上書きしてよいと答えた）
    over: bool,
}

/// 選んでいる途中の保存（窓の id、頼んだ文書の番号と、選んだ後の仕事。仕事は頼んだ文書を今の文書にして呼ぶ）
#[derive(Default)]
pub(super) struct Saves {
    next: u64,
    wait: Vec<(String, u64, SaveThen)>,
}

impl Saves {
    /// 保存先を選ぶ窓の作用を返し、選んだら `then` を呼ぶ（やめたら呼ばない）。Core のほかの欄を借りている所から
    pub(super) fn push(
        &mut self,
        doc: u64,
        d: crate::files::FileDialog,
        then: impl FnOnce(&mut Core, PathBuf) + 'static,
    ) -> Option<msg::Effect> {
        // 保存の窓は 1 つずつ（窓を出している間も画面は動くので、Ctrl+S を続けて押しても 2 つ目は出さない）
        if !self.wait.is_empty() {
            return None;
        }
        let id = format!("save-as-{}", self.next);
        self.next += 1;
        self.wait.push((id.clone(), doc, Box::new(then)));
        Some(msg::Effect::Dialog {
            id,
            kind: crate::files::DialogKind::Save,
            dialog: d,
        })
    }

    /// 閉じた文書の保存を忘れる（選び終わっても書かない）
    pub(super) fn forget_doc(&mut self, doc: u64) {
        self.wait.retain(|w| w.1 != doc);
    }
}

impl Core {
    /// 保存先を選び、選んだら `then` を呼ぶ（やめたら呼ばない）
    pub(super) fn save_as(
        &mut self,
        d: crate::files::FileDialog,
        then: impl FnOnce(&mut Core, PathBuf) + 'static,
    ) {
        match self.saves.push(
            self.d.id,
            d.or_directory(self.d.loc.dir(&doc_loc::work_dir())),
            then,
        ) {
            Some(e) => self.fx.push(e),
            None => self.d.status = busy_status(),
        }
    }

    /// 保存の途中か（保存先を選んでいる・書き終えていない値を待っている）
    pub(super) fn saving(&self) -> bool {
        self.save_dialog_open() || self.d.save_waits() || self.others.iter().any(|d| d.save_waits())
    }

    /// 保存先を選ぶ窓を出しているか
    pub(super) fn save_dialog_open(&self) -> bool {
        !self.saves.wait.is_empty()
    }

    /// 選び終わった保存の仕事を呼ぶ（毎フレーム）
    pub(super) fn poll_saves(&mut self) {
        let mut keep = Vec::new();
        for (id, doc, then) in std::mem::take(&mut self.saves.wait) {
            match crate::files::finished(&id) {
                None => keep.push((id, doc, then)),
                // 頼んだ文書に書く（ほかのタブに切り替えていても）
                Some(Some(p)) => {
                    self.with_doc(doc, |c| then(c, p));
                }
                Some(None) => {}
            }
        }
        // 仕事の中で足した保存は後ろに
        keep.append(&mut self.saves.wait);
        self.saves.wait = keep;
    }

    /// 組合せをプロジェクトの .json として path に書く（[`Core::save`] が書き先を決めてから）。見るパラメータの値が
    /// まだ文書に入っていなければ、入ってから書く（[`Core::save_held`]）。待たせた操作があれば、それを終えてから。`over` は [`SaveTo`]
    pub(super) fn save_to(&mut self, path: PathBuf, over: bool) {
        self.save_when_ready(SaveTo { path, over });
    }

    pub(super) fn save_when_ready(&mut self, to: SaveTo) {
        if self.d.put_off.is_empty() {
            self.d.save_later = Some(to);
            self.flush_set();
            self.save_held();
        } else {
            self.d.queue(super::params::PutOff::Save(to));
        }
        if self.d.save_waits() && !self.asks_to_save() {
            self.info(tr("The project will be saved when the system is rebuilt"));
        }
    }

    /// 待たせた保存を、値を書き終えていれば書く（値を断ったら保存もやめ、理由を残す。[`Core::refuse_set`]）
    pub(super) fn save_held(&mut self) {
        let held = self.rows_waiting();
        if held || !self.d.pending_set.is_empty() || self.d.sys.asked_back.is_some() {
            return;
        }
        let Some(SaveTo { path, over }) = self.d.save_later.take() else {
            return;
        };
        if !over && doc_save::changed_on_disk(&path, self.d.loc.doc_mark.as_deref()) {
            return self.ask_changed(path);
        }
        {
            let (doc, panels) = (self.d.doc.mark(), self.panels_value());
            let (board, errs) = self.board_file();
            let dir = path.parent().filter(|d| !d.as_os_str().is_empty());
            let v = doc_save::content(&doc, &panels, board, dir);
            for e in errs {
                self.fail(trf("The settings of the analysis {} can't be read, so it is saved with the default settings", &[&e]));
            }
            let text = lensbench_project::schema::pretty_with_schema(&v, "project");
            match lensbench_core::vfs::write(&path, &text) {
                Ok(()) => {
                    self.d.loc.doc_path = Some(path.clone());
                    self.d.loc.doc_mark = Some(doc_save::file_mark(text.as_ref()));
                    self.d.loc.saved_combo = Snap::of(&self.d.doc);
                    self.d.p.keeps_unsaved = false;
                    self.d.accept_sets();
                    // 設定し直した項目は、もう残す物が無い
                    self.d.p.set_unread(&panels);
                    self.push_recent(&path.display().to_string());
                    let mut said = trf("Saved to {}", &[&path.display()]);
                    if let Some(t) = self.d.pos.at.not_saved(self.d.doc.truth_ref()) {
                        said = format!("{said}\n{t}");
                    }
                    self.info(said);
                    for k in RunKind::ALL {
                        if let Some(why) = self.d.p.unusable(k) {
                            self.fail(lensbench_gui_model::run_set::unread::not_saved(
                                k, &why, &panels,
                            ));
                        }
                    }
                }
                Err(e) => self.fail(format!("{}: {e}", path.display())),
            }
        }
    }

    /// 開いた後に書き換わったファイル `path` に書く前に、別の名前にするか、上書きするかを聞く（閉じれば保存しない）
    fn ask_changed(&mut self, path: PathBuf) {
        let (title, text) = docs::ask_changed(&waiting::file_name(&path));
        self.ask_with(title, &text, docs::changed_choices(), move |c, a| match a {
            Some(true) => c.save(true),
            Some(false) => c.save_to(path, true),
            None => c.info(tr("Not saved")),
        });
        if let Some(a) = &mut self.d.ask {
            a.saves = true;
        }
    }

    /// 文字列を書いて、状態の行に知らせる
    pub(super) fn write_reported(&mut self, path: &Path, txt: String) {
        match lensbench_core::vfs::write(path, txt) {
            Ok(()) => self.info(trf("Saved to {}", &[&path.display()])),
            Err(e) => self.fail(format!("{}: {e}", path.display())),
        }
    }
}

/// 保存の窓がもう出ているので新しい保存はしない、という下の行の誤り（保存して閉じるのもこれで止まる）
pub(super) fn busy_status() -> Said {
    Said::error(tr(
        "A save dialog is already open; finish or cancel it first",
    ))
}
