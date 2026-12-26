//! 表の部品のコピー・貼り付けのうち egui に触る所: 貼る前の確かめの一覧と、CSV のファイルの受け渡し。何を写すか・
//! いつ書くかは [`lensbench_gui_base::sheet`]

use egui::{RichText, Ui};

use super::{Out, SheetState};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::sheet::{self, Pasted, Sheet};
use lensbench_gui_base::table_io;
use std::cell::RefCell;

/// 貼り付け: 書けない値が無ければすぐ書く。あれば一覧を出して、残りを書くかを聞く
pub(super) fn paste(st: &mut SheetState, sh: &dyn Sheet, out: &mut Out, text: String) {
    let Some(at) = st.cur else { return };
    let sel = st.sel().filter(|_| st.multi());
    take(st, out, sheet::paste(sh, text, at, sel));
}

fn take(st: &mut SheetState, out: &mut Out, p: Pasted) {
    match p {
        Pasted::Write(w) => out.set.extend(w),
        Pasted::Ask(p) => st.pending = Some(p),
        Pasted::Refused(why) => st.note = Some(why),
    }
}

/// 貼る前の確かめの一覧のキー（表のキーより先に取る）: Enter で残りを書く、Esc でやめる。free は、フォーカスを持つ部品が
/// 無い（一覧のボタンを Tab で選んでいれば、Enter はそのボタンに任せる）
pub(super) fn pending_keys(ui: &mut Ui, st: &SheetState, free: bool) -> Option<bool> {
    let p = st.pending.as_ref()?;
    if !st.active.held() || st.edit.is_some() || ui.ctx().text_edit_focused() {
        return None;
    }
    let none = egui::Modifiers::NONE;
    let (enter, esc) = ui.input_mut(|i| {
        (
            free && i.consume_key(none, egui::Key::Enter),
            i.consume_key(none, egui::Key::Escape),
        )
    });
    p.answer(enter, esc)
}

/// 貼る前の確かめの一覧（書けない値と、残りを書く・やめる）。answered はキーで決めた答え
pub(super) fn pending_ui(
    ui: &mut Ui,
    st: &mut SheetState,
    sh: &dyn Sheet,
    out: &mut Out,
    answered: Option<bool>,
) {
    let Some(p) = st.pending.as_ref().map(|x| &x.plan) else {
        return;
    };
    let mut done = answered;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        let warn = ui.visuals().warn_fg_color;
        ui.label(
            RichText::new(trf("{} values cannot be pasted:", &[&p.problems.len()])).color(warn),
        );
        const SHOW: usize = 8;
        for q in p.problems.iter().take(SHOW) {
            let at = if q.col.is_empty() {
                trf("Line {}", &[&q.line])
            } else {
                trf("Line {}, {}", &[&q.line, &q.col])
            };
            let v = if q.value.is_empty() {
                String::new()
            } else {
                format!(" “{}”", q.value)
            };
            ui.label(RichText::new(format!("{at}{v}: {}", q.why)).small());
        }
        if p.problems.len() > SHOW {
            ui.label(RichText::new(trf("… and {} more", &[&(p.problems.len() - SHOW)])).small());
        }
        ui.horizontal(|ui| {
            let n = p.writes.len();
            if ui
                .add_enabled(n > 0, egui::Button::new(trf("Paste the other {}", &[&n])))
                .on_hover_text("Enter")
                .clicked()
            {
                done = Some(true);
            }
            if ui.button(tr("Cancel")).on_hover_text("Esc").clicked() {
                done = Some(false);
            }
        });
    });
    if let Some(ok) = done {
        if let Some(q) = st.pending.take().filter(|_| ok) {
            take(st, out, q.accept(sh));
        }
        st.active.take();
    }
}

/// 表の CSV のファイルの頼み。表の部品はファイルの窓を持たないので、アプリが毎フレーム
/// [`take_file_requests`] で受けて窓を出し、開いたファイルの中身を [`deliver_csv`] で返す
#[derive(Debug, Clone, PartialEq)]
pub enum FileReq {
    /// 表まるごとを CSV で保存する（中身は頼んだときの表）
    Save { text: String },
    /// CSV を開いて表 id に貼る
    Open { id: egui::Id },
}

thread_local! {
    static REQS: RefCell<Vec<FileReq>> = const { RefCell::new(Vec::new()) };
    static INBOX: RefCell<Vec<(egui::Id, String)>> = const { RefCell::new(Vec::new()) };
}

/// 表から出た CSV のファイルの頼み（受けたら消える）
pub fn take_file_requests() -> Vec<FileReq> {
    REQS.with(|r| std::mem::take(&mut *r.borrow_mut()))
}

/// 開いた CSV の中身を表 id に渡す（次にその表を描くとき、見出しつきの貼り付けと同じに当てる）
pub fn deliver_csv(id: egui::Id, text: String) {
    INBOX.with(|r| r.borrow_mut().push((id, text)));
}

/// CSV のファイルを頼む（共通の表の部品でない表から）
pub fn ask_file(req: FileReq) {
    REQS.with(|r| r.borrow_mut().push(req));
}

/// 表 id に届いた CSV の中身を、貼り付けの字（タブ区切り）で受ける（受けたら消える）
pub fn take_csv(id: egui::Id) -> Option<String> {
    INBOX.with(|r| {
        let mut r = r.borrow_mut();
        let k = r.iter().position(|x| x.0 == id)?;
        Some(table_io::csv_to_tsv(&r.remove(k).1))
    })
}

/// 右クリックの「CSV で保存」「CSV を開く」を頼む
pub(super) fn request(sh: &dyn Sheet, out: &Out) {
    let req = if out.save_csv {
        FileReq::Save {
            text: sheet::csv_file(sh),
        }
    } else if let (true, Some(id)) = (out.open_csv, out.id) {
        FileReq::Open { id }
    } else {
        return;
    };
    ask_file(req);
}

/// 表 id に届いた CSV を、表の左上から見出しつきの貼り付けと同じに当てる
pub(super) fn take_delivered(st: &mut SheetState, sh: &dyn Sheet, out: &mut Out) {
    let Some(id) = out.id else { return };
    if let Some(tsv) = take_csv(id) {
        let (cur, anchor) = (st.cur, st.anchor);
        st.cur = Some((0, 0));
        st.anchor = None;
        paste(st, sh, out, tsv);
        (st.cur, st.anchor) = (cur, anchor);
        st.active.take();
    }
}
