//! 操作の記録と流し直しのつなぎ: どの操作を記録に残すか（[`from_msg`]）と、ファイルの窓・流し直しの順。ファイルの形と
//! 決まりは [`lensbench_gui_model::record`]。
//!
//! 組合せは、頼んだ操作でなく組合せに起きた変更を書き換え（[`Rec::Edit`]）として残す。欄の書き換え・元に戻す・
//! 差し替え探索の挿入・最適化の反映・像面を焦点へのように、返事を待ってから当たる変更も、次の操作の前（と記録を
//! やめるとき）に変わった所として残るので、流し直しでも順が入れ替わらない。組合せを変えなかった操作のうち、開いた系
//! （組合せでない）の編集・元に戻す・構成の切り替えと、見るパラメータ・系を作るは操作として残す。パネルの出し入れ・
//! 見た目・ファイルの窓・計算の実行は記録しない

use super::*;
use lensbench_gui_model::record::Replay;
pub(super) use lensbench_gui_model::record::{Rec, Record, Recording};
use lensbench_project::Project;

/// 組合せを変えなかったときに操作として残すなら、その記録（組合せの変更は [`Recording::note`] が残す）
pub(super) fn from_msg(m: &Msg) -> Option<Rec> {
    use lens_data::Act as L;
    Some(match m {
        Msg::Undo(back, n) => Rec::Undo {
            back: *back,
            steps: *n,
        },
        Msg::AddParam(p) | Msg::ShowParam(p) => Rec::AddParam { param: p.clone() },
        Msg::RemoveParam(i) => Rec::RemoveParam { index: *i },
        Msg::CycleConfig(back) => Rec::CycleConfig { back: *back },
        Msg::Combo(combo::Act::Build) => Rec::Build,
        Msg::LensData(a) => match a {
            L::Edit { .. }
            | L::Lock(..)
            | L::Fields { .. }
            | L::Data { .. }
            | L::Ops(_)
            | L::DropOverride { .. }
            | L::ConfigRow { .. }
            | L::DropPick { .. }
            | L::MakeGroup { .. }
            | L::Ungroup(_)
            | L::Duplicate(_)
            | L::Remove(_)
            | L::Paste { .. }
            | L::Batch(_) => Rec::LensData { act: a.clone() },
            // 選ぶ・読む・書き出す・断った理由・最適化の変数は文書を変えない
            L::Select(_)
            | L::Block(_)
            | L::Rename(_)
            | L::OptVar(_)
            | L::ExportRange(_)
            | L::Refused(_)
            | L::NeedData(_)
            | L::NeedGlasses
            | L::NeedCoatings => return None,
        },
        // 組合せの変更（欄の書き換え・パネルの操作）は note が残す。ファイル・画面・計算の操作は文書を変えない。
        // Msg を足したらここでどちらかを決める（黙って記録から漏らさない）
        Msg::Edit(_)
        | Msg::DocOps(_)
        | Msg::Combo(_)
        | Msg::Run(_)
        | Msg::Catalog(_)
        | Msg::New
        | Msg::Doc(_)
        | Msg::Open
        | Msg::OpenFile(_)
        | Msg::Reload
        | Msg::ClearRecent
        | Msg::RunAll
        | Msg::WriteZmx(_)
        | Msg::Report
        | Msg::ReportExcel
        | Msg::Drawing
        | Msg::Save(_)
        | Msg::Add(_)
        | Msg::Focus(_)
        | Msg::FocusKind(_)
        | Msg::ShowGlass(_)
        | Msg::UseGlass(..)
        | Msg::SystemSettings
        | Msg::SystemSec(_)
        | Msg::AddThing(_)
        | Msg::Picked(_)
        | Msg::Reveal(_)
        | Msg::AddPart(..)
        | Msg::Plane(_)
        | Msg::SetParam(..)
        | Msg::DisplaySettings
        | Msg::ExportLayout
        | Msg::Manual(_)
        | Msg::ShowTimings(_)
        | Msg::SurfaceSettings
        | Msg::Pick(_)
        | Msg::Select(_)
        | Msg::Properties
        | Msg::InMain(..)
        | Msg::PaletteIn(_)
        | Msg::ToWindow(..)
        | Msg::RaiseWindow(_)
        | Msg::CloseWindow(_)
        | Msg::TabBack(_)
        | Msg::Conds(_)
        | Msg::Iris(_)
        | Msg::Motions(_)
        | Msg::Space(_)
        | Msg::NextArea(_)
        | Msg::FoldArea(..)
        | Msg::ZoomArea(_)
        | Msg::NextView
        | Msg::View(_)
        | Msg::ResetAreas
        | Msg::AreaWindow(..)
        | Msg::Theme(_)
        | Msg::Accent(_)
        | Msg::Lang(_)
        | Msg::Folders
        | Msg::Help
        | Msg::MenuBar
        | Msg::ToggleHelp
        | Msg::TogglePalette
        | Msg::ToggleHistory
        | Msg::FocusImage(_)
        | Msg::Analyze(_)
        | Msg::SetCompare(_)
        | Msg::Board(_)
        | Msg::Record
        | Msg::DropRecord
        | Msg::Replay => return None,
        #[cfg(not(target_arch = "wasm32"))]
        Msg::Quit | Msg::OsTitlebar(_) => return None,
        Msg::Replayed(_, m) => return from_msg(m),
    })
}

/// 当て直す操作
fn into_msg(r: Rec) -> Msg {
    match r {
        Rec::Edit { ops } => Msg::DocOps(ops),
        Rec::Undo { back, steps } => Msg::Undo(back, steps),
        Rec::AddParam { param } => Msg::AddParam(param),
        Rec::RemoveParam { index } => Msg::RemoveParam(index),
        Rec::CycleConfig { back } => Msg::CycleConfig(back),
        Rec::Build => Msg::Combo(combo::Act::Build),
        Rec::LensData { act } => Msg::LensData(act),
    }
}

/// 文書の正（組合せの変更を当ててから。組合せが空なら None）
fn truth(doc: &mut crate::combo_doc::ComboDoc) -> Option<Project> {
    (!doc.view().is_empty()).then(|| doc.truth())
}

impl Core {
    /// 記録を始める。記録中なら保存先を選び、書けたらやめる（選ぶのをやめたとき・書けなかったときは記録を続ける。
    /// 窓を出している間の操作も覚え、続けるときに抜けないようにする。書くのは選んだ時まで）
    pub(super) fn toggle_record(&mut self) {
        let doc = truth(&mut self.d.doc);
        match self.rec.as_mut() {
            None => {
                self.rec = Some(Recording::new(doc));
                self.info(tr(
                    "Recording operations (run the command again to stop and save)",
                ));
            }
            Some(r) => {
                r.note(doc);
                let n = r.file.ops.len();
                let text = r.file.text();
                let d = crate::files::FileDialog::new()
                    .add_filter(tr("Recorded operations"), &["json"])
                    .set_file_name("operations.json");
                self.save_as(d, move |c, p| match lensbench_core::vfs::write(&p, text) {
                    Ok(()) => {
                        c.rec = None;
                        c.info(trf(
                            "Saved {} recorded operations to {}",
                            &[&n.to_string(), &p.display().to_string()],
                        ));
                    }
                    Err(e) => c.fail(format!("{}: {e}", p.display())),
                });
            }
        }
    }

    /// 記録を保存せずにやめる（保存先を選んでいる間は断る）
    pub(super) fn drop_record(&mut self) {
        if self.save_dialog_open() {
            self.d.status = super::save_as::busy_status();
        } else if self.rec.take().is_some() {
            self.info(tr("Discarded the recording"));
        }
    }

    /// 流し直すファイルを選ぶ窓を出す
    pub(super) fn pick_replay(&mut self) {
        self.dialog(
            "replay-ops",
            crate::files::FileDialog::new().add_filter(tr("Recorded operations"), &["json"]),
        );
    }

    /// 流し直すファイルを選び終わっていれば流し直す（毎フレーム）
    pub(super) fn poll_replay(&mut self) {
        if let Some(p) = crate::files::open("replay-ops", false, crate::files::FileDialog::new) {
            self.replay_file(&p);
        }
    }

    /// ファイルの操作を流し直す
    pub(super) fn replay_file(&mut self, p: &Path) {
        let r = lensbench_core::vfs::read(p)
            .map_err(|e| e.to_string())
            .and_then(|b| Record::read(&String::from_utf8_lossy(&b)));
        match r {
            Ok(r) => self.replay(r),
            Err(e) => self.fail(format!("{}: {e}", p.display())),
        }
    }

    /// 記録の操作を順に当てる（操作は順番待ちに入れ、パネルを描いた後に当てる）
    pub(super) fn replay(&mut self, r: Record) {
        match r.start_ops(truth(&mut self.d.doc).as_ref()) {
            Ok(ops) if !ops.is_empty() => self.msgs.push(Msg::DocOps(ops)),
            Ok(_) => {}
            Err(e) => return self.fail(e),
        }
        let replay = Replay::new(r.ops.len());
        let started = replay.started();
        self.replay = Some(replay);
        self.msgs.extend(
            r.ops
                .into_iter()
                .enumerate()
                .map(|(i, o)| Msg::Replayed(i + 1, Box::new(into_msg(o)))),
        );
        self.info(started);
    }

    /// 流し直す操作 i を当ててよいか（前の操作が当たらなかったら当てない。元に戻すは記録を始めた所より前へは戻さない）
    pub(super) fn replay_ok(&mut self, i: usize, m: &Msg) -> bool {
        let depth = self.combo_depth();
        let Some(r) = self.replay.as_mut() else {
            return false;
        };
        let undo = match m {
            Msg::Undo(true, n) => Some(*n),
            _ => None,
        };
        match r.may(i, undo, depth) {
            Ok(go) => go,
            Err(e) => {
                self.fail(e);
                false
            }
        }
    }

    /// 流し直す操作 i を当てた後: 誤りが出ていたら（fails が増えた）残りを当てない
    pub(super) fn replayed(&mut self, i: usize, fails: u64) {
        let failed = self.fails > fails;
        let Some(r) = self.replay.as_mut() else {
            return;
        };
        if failed {
            let why = r.failed(i, &self.d.status.text);
            self.fail(why);
        } else if let Some(said) = r.done(i) {
            self.replay = None;
            self.info(said);
        }
    }
}

impl App {
    /// 記録中なら、操作を当てる前の変更（返事を待って当たった変更など）を残す
    pub(super) fn record_before(&mut self) {
        if let Some(r) = self.c.rec.as_mut() {
            r.note(truth(&mut self.c.d.doc));
        }
    }

    /// 当てた操作を記録する（記録中だけ）: 組合せが変わったら変わった所を、変わらなければ操作を残す
    pub(super) fn record(&mut self, rec: Option<Rec>) {
        let Some(r) = self.c.rec.as_mut() else {
            return;
        };
        if !r.note(truth(&mut self.c.d.doc)) {
            r.file.ops.extend(rec);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 文書を変えない操作は記録しない
    #[test]
    fn only_document_changes_are_recorded() {
        assert!(from_msg(&Msg::RunAll).is_none());
        assert!(from_msg(&Msg::LensData(lens_data::Act::NeedGlasses)).is_none());
        // パラメータの値は、文書に書いた変更として残る（操作としても残すと、流し直しで 2 回当てる）
        assert!(from_msg(&Msg::SetParam("2.r".into(), 10.0)).is_none());
    }
}
