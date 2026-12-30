//! 組み直しの順番（[`DocCore`] の `turn`）の試験: 画面も計算も無しで、返事待ちの間に文書を変える

use std::path::Path;

use lensbench_gui_model::combo_doc::lens_doc;
use lensbench_gui_model::doc_core::DocCore;

fn edit(c: &mut DocCore, r: f64) {
    let view = c.doc.gui_view().clone();
    c.doc.put_doc(lens_doc(r, 2.0, &[5.0, 5.0]), &view).unwrap();
    c.doc.sync();
    c.commit();
}

/// 今の文書を書く。読み込みを頼んだか
fn write(c: &mut DocCore, busy: bool) -> bool {
    let path = c.build_path(Path::new("/work"));
    c.building();
    let p = c.doc.project();
    c.built_to(p, None, &path);
    let now = c.reads_now(busy);
    if now {
        c.begin_load(&path);
    }
    now
}

/// 玉 2 つの文書を組み終えた所
fn core() -> DocCore {
    let mut c = DocCore::default();
    edit(&mut c, 2.5);
    assert!(write(&mut c, false));
    c.end_load();
    c.loc.file = c.loc.combo_path.clone();
    assert!(c.loc.file.is_some());
    c
}

/// 読み込みの返事を待つ間に何度変えても、来てからいちばん新しいファイルを 1 回だけ読む
#[test]
fn only_the_newest_document_is_read_after_the_load_on_its_way() {
    let mut c = core();
    assert!(c.caught_up(false) && !c.caught_up(true));
    edit(&mut c, 3.0);
    assert!(c.may_build(false) && !c.may_build(true));
    assert!(!c.caught_up(false) && c.rebuilding(false, false) && !c.rebuilding(false, true));
    assert!(write(&mut c, false));
    let reading = c.loc.combo_path.clone().unwrap();
    for r in [3.5, 4.0] {
        edit(&mut c, r);
        assert!(!write(&mut c, true));
        // 読んでいるファイルは書き直さない
        assert_ne!(c.loc.combo_path.as_ref(), Some(&reading));
        assert!(c.load_stale() && c.next_load(true).is_none());
    }
    assert!(c.load_pending(false) && c.rebuilding(false, true) && !c.caught_up(false));
    c.end_load();
    let next = c.next_load(false);
    assert_eq!(next, c.loc.combo_path);
    let (_, passed) = c.begin_load(&next.unwrap());
    assert_eq!(passed.len(), 1);
    assert!(!c.load_stale() && c.next_load(false).is_none());
    c.end_load();
    assert!(c.caught_up(false));
}

/// 待つ間に、組んだ文書より前へ戻ったら、書いてあるファイルは読まずに今の文書を組む
#[test]
fn a_file_newer_than_the_document_is_not_read() {
    let mut c = core();
    edit(&mut c, 3.0);
    assert!(write(&mut c, false));
    edit(&mut c, 3.5);
    assert!(!write(&mut c, true));
    c.undo_steps(true, 1, true);
    c.end_load();
    assert_eq!(c.next_load(false), None);
    assert!(!c.load_stale() && c.may_build(false) && !c.is_built());
}

/// 別のファイルを開いたら・文書を空にしたら、待たせていた組合せは読まない。読み直しも前の返事の後
#[test]
fn a_waiting_load_ends_with_its_document() {
    let mut c = core();
    edit(&mut c, 3.0);
    assert!(!write(&mut c, true));
    c.begin_load(Path::new("/other/a.zmx"));
    assert!(!c.load_stale());
    let mut c = core();
    assert_eq!(c.reload(true), None);
    assert!(c.load_stale());
    c.drop_waiting_load();
    assert_eq!(c.next_load(false), None);
    assert_eq!(c.reload(false), c.loc.combo_path);
    assert!(!c.load_stale());
    c.doc.clear();
    assert!(!c.may_build(false));
}

/// serve に作らせた物の返事は、頼んだ後に文書が変わっていれば使わない
#[test]
fn answers_for_an_earlier_document_are_refused() {
    let mut c = core();
    assert_eq!(c.before_ask(true), Ok(false));
    c.may_write_back().unwrap();
    let asked = Some(c.doc.rev);
    c.sys.asked_back = asked;
    assert!(c.may_write_back().is_err());
    assert!(c.answer_fits(asked).is_ok() && c.answer_fits(None).is_err());
    assert!(!c.write_back_late() && c.take_asked_back().is_ok());
    c.sys.asked_back = asked;
    edit(&mut c, 3.0);
    assert!(c.answer_fits(asked).is_err());
    assert!(c.write_back_late() && c.take_asked_back().is_err());
    // 頼みは終わり、次を頼める。先に組む（組み直しの途中なら断る）
    c.may_write_back().unwrap();
    assert_eq!(c.before_ask(false), Ok(true));
    assert!(c.before_ask(true).is_err());
}
