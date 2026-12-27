//! 参照しているファイルの無いプロジェクトを開く

use super::*;

impl Drive {
    /// 開き終わるまで待つ
    pub(super) fn opened(&mut self) {
        let t0 = Instant::now();
        self.h.run_steps(2);
        while self.app().c.opening().is_some() {
            assert!(t0.elapsed() < Duration::from_secs(20), "still opening");
            self.h.run_steps(1);
            std::thread::sleep(Duration::from_millis(5));
        }
        self.settle();
    }

    /// 開き終わるまで待ち、参照しているファイルが無いと聞かれたら、そのまま開く
    pub(super) fn open_as_is(&mut self) {
        self.opened();
        if self.app().c.d.missing_files.is_some() {
            self.press("Open as is");
            self.settle();
        }
    }
}

/// 見つからないファイルの名前と場所を選ぶボタンが出て、選ぶと開く。替えた場所は、まだ保存していない変更になる
#[test]
fn flow_choose_where_a_missing_file_is() {
    let r = root();
    let dir = std::env::temp_dir().join(format!("lb-flow-missing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let here = dir.join("moved.zmx");
    std::fs::copy(r.join("tests/refs/A0/system.zmx"), &here).unwrap();
    let mut v: Value = serde_json::from_str(
        &std::fs::read_to_string(r.join("examples/projects/P5_triplet_blocks.json")).unwrap(),
    )
    .unwrap();
    v["blocks"] =
        json!([{"type": "import", "id": "Z", "source": {"file": {"path": "gone/moved.zmx"}}}]);
    let f = dir.join("uses.json");
    std::fs::write(&f, v.to_string()).unwrap();
    let mut d = Drive::quiet("missing file", open("examples/projects/P3_fold.json"));
    let was = d.ids();
    // 場所を選ばずに閉じると、足したタブは残らず、理由は元のタブに出る
    d.h.state_mut().c.msgs.push(Msg::OpenFile(f.clone()));
    d.opened();
    assert_eq!(d.app().c.doc_count(), 2);
    d.press("Close window");
    d.settle();
    let c = &d.app().c;
    assert!(c.doc_count() == 1 && c.d.status.text.contains("moved.zmx"));
    d.h.state_mut().c.msgs.push(Msg::OpenFile(f.clone()));
    d.opened();
    let said = "uses.json uses files that can't be found: moved.zmx";
    assert!(d.texts().iter().any(|t| t == said), "{:?}", d.texts());
    assert!(d.app().c.d.missing_files.is_some() && was != ["Z"]);
    crate::files::answer_next(Some(here.clone()));
    d.press("Choose the location of moved.zmx…");
    d.settle();
    let c = &d.app().c;
    assert!(
        c.d.missing_files.is_none() && !c.d.status.error,
        "{}",
        c.d.status.text
    );
    let text = c.d.doc.truth_ref().to_json().to_string();
    assert!(
        text.contains("moved.zmx") && !text.contains("gone"),
        "{text}"
    );
    assert!(c.d.sys.summary.is_some() && c.d.dirty());
    // 無いまま開くと、要素はあって計算はできない（同じファイルはもう開いているので、写しを）
    let g = dir.join("uses-too.json");
    std::fs::copy(&f, &g).unwrap();
    d.h.state_mut().c.msgs.push(Msg::OpenFile(g));
    d.opened();
    d.press("Open as is");
    d.settle();
    let c = &d.app().c;
    assert!(c.d.missing_files.is_none() && c.d.sys.summary.is_none() && !c.d.dirty());
    assert_eq!(d.ids(), ["Z"]);
    let _ = std::fs::remove_dir_all(&dir);
}
