//! 表の「CSV で保存」「CSV を開く」の窓（表の部品はファイルの窓を持たないので、頼みを毎フレーム受けて出す）

use std::cell::Cell;

use lensbench_gui_base::table_io::decode_csv;
use lensbench_gui_kit::widgets::sheet::{deliver_csv, take_file_requests, FileReq};

use super::*;

// 開く窓の答えを待っている表
thread_local! {
    static OPENING: Cell<Option<egui::Id>> = const { Cell::new(None) };
}

const OPEN_ID: &str = "table-csv-open";

fn csv_dialog() -> crate::files::FileDialog {
    crate::files::FileDialog::new().add_filter("CSV", &["csv"])
}

impl Core {
    /// 表から出た CSV の頼みを受けて窓を出し、開いたファイルを頼んだ表に渡す
    pub(in crate::app) fn table_files(&mut self) {
        for req in take_file_requests() {
            match req {
                FileReq::Save { text } => {
                    let d = csv_dialog()
                        .set_file_name("table.csv")
                        .or_directory(self.d.loc.dir(&doc_loc::work_dir()));
                    match self
                        .saves
                        .push(self.d.id, d, move |c, p| c.write_reported(&p, text))
                    {
                        Some(e) => self.fx.push(e),
                        // 別の保存の窓が開いている（解析の結果の保存と同じく知らせる）
                        None => self.d.status = crate::app::save_as::busy_status(),
                    }
                }
                FileReq::Open { id } => {
                    OPENING.with(|o| o.set(Some(id)));
                    crate::files::start(
                        OPEN_ID,
                        crate::files::DialogKind::Open,
                        csv_dialog().or_directory(self.d.loc.dir(&doc_loc::work_dir())),
                    );
                }
            }
        }
        if let Some(p) = crate::files::open(OPEN_ID, false, csv_dialog) {
            let Some(id) = OPENING.with(|o| o.take()) else {
                return;
            };
            let text = lensbench_core::vfs::read(&p)
                .map_err(|e| e.to_string())
                .and_then(decode_csv);
            match text {
                Ok(t) => deliver_csv(id, t),
                Err(e) => self.fail(format!("{}: {e}", p.display())),
            }
        }
    }
}
