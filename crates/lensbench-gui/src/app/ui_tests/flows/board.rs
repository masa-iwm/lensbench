//! 文書の結果のボード（`gui.board`）: 解析のパネルがカードとして保存され、開くとカードの解析のパネルに置き換わる。
//! 控えと比べる相手も文書と一緒に残る

use super::*;
use crate::layout::Conds;
use lensbench_docedit::board::Compare;

const P5: &str = "examples/projects/P5_triplet_blocks.json";

impl Drive {
    /// 解析のパネルの設定（ドック・別の窓の順）
    fn ana_cfgs(&self) -> Vec<AnaCfg> {
        let l = &self.app().c.d.lay;
        l.areas
            .tabs()
            .chain(l.windows.iter().map(|w| &w.pane))
            .filter_map(|p| match &p.kind {
                Kind::Analysis(a) => Some(a.clone()),
                _ => None,
            })
            .collect()
    }

    /// path を開く（ファイルの窓は出さずに答えを置く）
    fn open_file(&mut self, path: &std::path::Path) {
        crate::files::answer_next(Some(path.to_path_buf()));
        self.menu(&["File", "Open… (Ctrl+O)"]);
    }
}

/// RMS を足して留め、控えを残して比べる相手にする → 名前を付けて保存すると `gui.board` にカード・控え（中のパスは相対）・比べる相手 →
/// 別の系（.zmx）を開くと控えは消える → 保存したファイルを開き直すと、パネルがカードに戻り控えも戻る（パスは絶対）
#[test]
fn flow_board_in_the_document() {
    let mut d = Drive::new("board", open(P5));
    d.add_analysis("RMS");
    let dir = std::env::temp_dir().join(format!("lensbench-flows-board-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let zmx = dir.join("kept.zmx");
    {
        let c = &mut d.h.state_mut().c;
        for p in c.d.lay.areas.tabs_mut() {
            if let Kind::Analysis(a) = &mut p.kind {
                if a.cmd == "rms" {
                    a.pin = Some(Conds { field: 1, wave: 0 });
                    a.live = false;
                }
            }
        }
        let mut project = c.d.doc.project_file();
        // 控えの中の保存先のフォルダのファイルは、保存で相対パスに、開くと絶対パスに戻る
        project["blocks"] = json!([{"type": "import", "id": "Z", "source": {"file": {"path": zmx.display().to_string()}}}]);
        c.d.p.board.keep("before", project).unwrap();
        c.d.p
            .board
            .set_compare(Some(Compare::Keep("before".into())))
            .unwrap();
    }
    // 控えの中のファイルが無いので計算できない: 選びは残し、理由をカードに出す
    let t0 = Instant::now();
    let told = |a: &App| {
        a.c.d.results.values().all(|r| {
            let e = r.cmp.as_ref().and_then(|c| c.error.as_deref());
            e.is_some_and(|e| e.contains("kept.zmx"))
        })
    };
    while !told(d.app()) {
        assert!(t0.elapsed() < Duration::from_secs(30), "[keep] no reason");
        d.settle();
    }
    d.settle();
    let want: Vec<String> = d.ana_cfgs().iter().map(|a| a.cmd.clone()).collect();
    assert!(want.contains(&"rms".to_string()), "[add] {want:?}");
    let saved = dir.join("board.json");
    crate::files::answer_next(Some(saved.clone()));
    d.menu(&["File", "Save As… (Ctrl+Shift+S)"]);
    let text = std::fs::read_to_string(&saved).unwrap_or_else(|e| panic!("[save as] {e}"));
    let p: Value = serde_json::from_str(&text).unwrap();
    let b = &p["gui"]["board"];
    let names: Vec<&str> = b["cards"]
        .as_array()
        .unwrap_or_else(|| panic!("[save as] no cards: {b}"))
        .iter()
        .filter_map(|c| c["analysis"]["name"].as_str())
        .collect();
    assert_eq!(names, want, "[save as] {b}");
    let rms = b["cards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["analysis"]["name"] == "rms")
        .unwrap();
    assert_eq!(
        rms["pin"],
        json!({"field": 1, "wave": 0}),
        "[save as] {rms}"
    );
    assert_eq!(rms["live"], false, "[save as] {rms}");
    assert_eq!(b["compare"], "before", "[save as] {b}");
    assert!(
        b["keeps"][0]["project"]["blocks"].is_array(),
        "[save as] {b}"
    );
    // 系のファイルにはボードが無い: 控えは前の文書の物なので持ち越さない
    d.open_file(&root().join("tests/refs/A0/system.zmx"));
    assert!(d.app().c.d.p.board.keeps.is_empty(), "[open zmx]");
    assert_eq!(d.app().c.d.p.board.compare, None, "[open zmx]");
    // ほかの解析を足してから開き直す: パネルは保存したカードに置き換わる
    d.add_analysis("Spot");
    // 1 枚を広げたまま開いても、開いたボードは全部のカードが見える
    let first = d.app().c.d.lay.areas.cards[0].id;
    d.h.state_mut().c.d.p.board_ui.big = Some(first);
    d.settle();
    d.open_file(&saved);
    assert_eq!(d.app().c.d.p.board_ui.big, None, "[reopen]");
    let _ = std::fs::remove_dir_all(&dir);
    let back = d.ana_cfgs();
    let got: Vec<&str> = back.iter().map(|a| a.cmd.as_str()).collect();
    assert_eq!(got, want, "[reopen]");
    let r = back.iter().find(|a| a.cmd == "rms").unwrap();
    assert_eq!(r.pin, Some(Conds { field: 1, wave: 0 }), "[reopen]");
    assert!(!r.live, "[reopen]");
    let board = &d.app().c.d.p.board;
    assert_eq!(
        board.compare,
        Some(Compare::Keep("before".into())),
        "[reopen]"
    );
    let kept = &board.keep_of("before").expect("[reopen] no keep").project;
    let path = kept["blocks"][0]["source"]["file"]["path"]
        .as_str()
        .unwrap();
    assert!(
        std::path::Path::new(path).is_absolute() && path.ends_with("kept.zmx"),
        "[reopen] {path}"
    );
}
