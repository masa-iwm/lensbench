//! 参照しているファイルの無いプロジェクト

use lensbench_gui_model::missing_files::MissingFiles;
use serde_json::json;
use std::path::Path;

/// 見つからないファイルを名前で挙げ、1 つの場所を選ぶと、同じフォルダに移した物も決まる。あるファイルは変えない
#[test]
fn files_that_moved_together_are_found_together() {
    let dir = std::env::temp_dir().join(format!("lb-missing-files-{}", std::process::id()));
    let new = dir.join("new");
    std::fs::create_dir_all(&new).unwrap();
    for f in ["new/a.zmx", "new/b.zmx", "here.zmx"] {
        std::fs::write(dir.join(f), "").unwrap();
    }
    let lens = |p: &str| json!({"type": "lens", "source": {"file": {"path": p}}});
    let blocks = json!([
        lens("old/a.zmx"),
        lens("here.zmx"),
        lens("old/b.zmx"),
        lens("old/a.zmx")
    ]);
    let file = dir.join("p.json");
    std::fs::write(&file, json!({ "blocks": blocks }).to_string()).unwrap();
    let mut m = MissingFiles::read(&file).unwrap();
    let names = m.names();
    assert_eq!(names.len(), 2, "{names:?}");
    assert_eq!(
        m.text(),
        "p.json uses files that can't be found: a.zmx, b.zmx"
    );
    m.relink(&names[0], &new.join("a.zmx"));
    assert_eq!(m.names(), Vec::<String>::new());
    let at = |k: usize| m.content["blocks"][k]["source"]["file"]["path"].clone();
    let path = |d: &Path, f: &str| json!(d.join(f).display().to_string());
    assert_eq!(
        [at(0), at(1)],
        [path(&new, "a.zmx"), path(&dir, "here.zmx")]
    );
    assert_eq!([at(2), at(3)], [path(&new, "b.zmx"), path(&new, "a.zmx")]);
    assert!(m.was != m.content);
    // 全部あるプロジェクト・プロジェクトでないファイルは聞かない
    std::fs::write(&file, json!({"blocks": [lens("here.zmx")]}).to_string()).unwrap();
    assert_eq!(MissingFiles::read(&file), None);
    assert_eq!(MissingFiles::read(&dir.join("here.zmx")), None);
    let _ = std::fs::remove_dir_all(&dir);
}
