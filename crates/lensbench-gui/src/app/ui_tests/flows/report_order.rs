//! レポートの並びの窓: 文書の並びを作る → 解析を足して上へ動かす → エクスポート → 保存したプロジェクトの `design.report`

use super::*;
use lensbench_project::report_layout::ReportItem;

/// 並びの窓を開く → この文書用に変える → 光線収差の図を足して 1 つ上へ → エクスポートと保存に同じ並び
#[test]
fn flow_report_order() {
    let mut d = Drive::quiet(
        "report order",
        open("examples/projects/P5_triplet_blocks.json"),
    );
    d.menu(&["File", "Report order…"]);
    d.press("Customize for this document");
    let base = d.app().c.d.p.report.clone().expect("[customize] no order");
    d.press("Add a section");
    d.press("Analysis");
    d.press("Ray fan");
    d.expect("Report order", "the window closed after adding");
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
    // レイアウトのパネルにも「エクスポート…」があるので、後に描く窓の方
    let r = *d
        .rects(&named("Export…", None))
        .last()
        .expect("[export] no button");
    d.click_at(r.center());
    let text = std::fs::read_to_string(&out).unwrap_or_else(|e| panic!("[export] {e}"));
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(super::super::report_ui::parse(&v).unwrap(), l, "[export]");
    // 窓を閉じてから保存する（窓がファイルのメニューの下の項目にかぶる）
    d.h.state_mut().c.d.report_dlg = None;
    d.settle();
    let saved = dir.join("saved.json");
    crate::files::answer_next(Some(saved.clone()));
    d.menu(&["File", "Save As… (Ctrl+Shift+S)"]);
    let text = std::fs::read_to_string(&saved).unwrap_or_else(|e| panic!("[save as] {e}"));
    let _ = std::fs::remove_dir_all(&dir);
    let p: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(p["design"]["report"], l.to_value(), "[save as]");
}
