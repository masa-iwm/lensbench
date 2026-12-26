//! レポートの並びのタブ: 文書の並びを作る → 解析を足して上へ動かす → エクスポート → 保存したプロジェクトの `design.report`

use super::*;
use lensbench_project::report_layout::ReportItem;

const P5: &str = "examples/projects/P5_triplet_blocks.json";

/// 並びのタブを開く → この文書用に変える → 光線収差の図を足して 1 つ上へ → エクスポートと保存に同じ並び
#[test]
fn flow_report_order() {
    let mut d = Drive::quiet("report order", open(P5));
    d.menu(&["File", "Export", "Report order…"]);
    d.press("Customize for this document");
    let base = d.app().c.d.p.report.clone().expect("[customize] no order");
    d.press("Add a section");
    d.press("Analysis");
    d.press("Ray fan");
    d.expect("Report order", "the tab closed after adding");
    let l = d.app().c.d.p.report.clone().unwrap();
    assert_eq!(l.items.len(), base.items.len() + 1, "[add] {l:?}");
    assert_eq!(l.items.last(), Some(&ReportItem::analysis("ray-fan")));
    // 最後の行の「上へ」
    let n = l.items.len();
    let r = d.nth_rect("⏶", n - 1);
    d.click_at(r.center());
    let l = d.app().c.d.p.report.clone().unwrap();
    assert_eq!(
        l.items[n - 2],
        ReportItem::analysis("ray-fan"),
        "[up] {l:?}"
    );
    let dir = std::env::temp_dir().join(format!("lensbench-flows-order-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("order.json");
    crate::files::answer_next(Some(out.clone()));
    d.press("More for the report order");
    // ほかのパネルにも「エクスポート…」があるので、後に描くメニューの方
    let r = *d
        .rects(&named("Export…", None))
        .last()
        .expect("[export] no button");
    d.click_at(r.center());
    let text = std::fs::read_to_string(&out).unwrap_or_else(|e| panic!("[export] {e}"));
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(super::super::report_ui::parse(&v).unwrap(), l, "[export]");
    let saved = dir.join("saved.json");
    crate::files::answer_next(Some(saved.clone()));
    d.menu(&["File", "Save As… (Ctrl+Shift+S)"]);
    let text = std::fs::read_to_string(&saved).unwrap_or_else(|e| panic!("[save as] {e}"));
    let _ = std::fs::remove_dir_all(&dir);
    let p: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(p["design"]["report"], l.to_value(), "[save as]");
}

/// レポートの「ファイル」は開いている文書の名前（保存済みも、変更があっても）。計算が読む一時ファイルのパスは書かない
#[test]
fn flow_the_report_names_the_document() {
    let mut d = Drive::quiet("report file", open(P5));
    d.settle_rest();
    let work = d.app().c.d.loc.combo_path.clone().unwrap();
    let work = work.parent().unwrap().display().to_string();
    let dir = std::env::temp_dir().join(format!("lensbench-flows-report-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for changed in [false, true] {
        if changed {
            let first = d.ids()[0].clone();
            let c = &mut d.h.state_mut().c;
            let ops = lensbench_docedit::doc_edit::swap_ops(c.d.doc.truth_ref(), &first, 1);
            c.apply_doc_ops(&ops.unwrap().unwrap()).unwrap();
            d.settle_rest();
        }
        assert_eq!(d.app().c.d.dirty(), changed);
        for (msg, ext) in [(Msg::Report, "html"), (Msg::ReportExcel, "xlsx")] {
            let out = dir.join(format!("r{changed}.{ext}"));
            crate::files::answer_next(Some(out.clone()));
            d.h.state_mut().c.msgs.push(msg);
            d.settle_rest();
            // .xlsx の入れ物は無圧縮なので、字がそのまま見える
            let text = std::fs::read(&out).unwrap_or_else(|e| panic!("{changed} {ext}: {e}"));
            let text = String::from_utf8_lossy(&text);
            assert!(text.contains("P5_triplet_blocks.json"), "{changed} {ext}");
            assert!(!text.contains(&work), "{changed} {ext}: {work}");
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
