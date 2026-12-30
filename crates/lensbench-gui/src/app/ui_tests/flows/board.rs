//! 文書の結果のボード（`gui.board`）: 解析のパネルがカードとして保存され、開くとカードの解析のパネルに置き換わる。
//! 控えと比べる相手も文書と一緒に残る

use super::*;
use crate::layout::Conds;
use lensbench_docedit::board::Compare;
use lensbench_docedit::selection::Pick;

const P5: &str = "examples/projects/P5_triplet_blocks.json";

impl Drive {
    /// 解析のパネルの設定（ドック・別の窓の順）
    fn ana_cfgs(&self) -> Vec<AnaCfg> {
        (self.app().c.d.lay.panes())
            .filter_map(|p| match &p.kind {
                Kind::Analysis(a) => Some(a.clone()),
                _ => None,
            })
            .collect()
    }

    /// path を開く（ファイルの窓は出さずに答えを置く）
    pub(super) fn open_file(&mut self, path: &std::path::Path) {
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
                    a.pin = Some(Conds {
                        field: 1,
                        wave: 0,
                        image: None,
                    });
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
            .set_compare(Compare::Keep("before".into()))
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
    let params = |d: &Drive| d.app().c.d.ses.params.clone();
    let watched = [format!("{}.tx", d.ids()[0])];
    d.h.state_mut().c.add_param(watched[0].clone());
    assert_eq!(params(&d), watched, "[parameter]");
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
    // 控えの中のファイルのパスは、保存したファイルのフォルダからの相対になる
    assert_eq!(
        b["keeps"][0]["project"]["blocks"][0]["source"]["file"]["path"], "kept.zmx",
        "[save as] {b}"
    );
    // 系のファイルにはボードが無い: 控えは前の文書の物なので持ち越さない
    d.open_file(&root().join("tests/refs/A0/system.zmx"));
    assert!(d.app().c.d.p.board.keeps.is_empty(), "[open zmx]");
    assert!(params(&d).is_empty(), "[open zmx]");
    assert_eq!(d.app().c.d.p.board.compare, Compare::Before, "[open zmx]");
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
    assert_eq!(
        r.pin,
        Some(Conds {
            field: 1,
            wave: 0,
            image: None
        }),
        "[reopen]"
    );
    assert!(!r.live, "[reopen]");
    assert_eq!(params(&d), watched, "[reopen]");
    let board = &d.app().c.d.p.board;
    assert_eq!(board.compare, Compare::Keep("before".into()), "[reopen]");
    let kept = &board.keep_of("before").expect("[reopen] no keep").project;
    let path = kept["blocks"][0]["source"]["file"]["path"]
        .as_str()
        .unwrap();
    assert!(
        std::path::Path::new(path).is_absolute() && path.ends_with("kept.zmx"),
        "[reopen] {path}"
    );
}

/// 「＋ カードを足す」は、上のメニューの「解析」と同じ群が並び、横に中の解析が開く。キーだけで（↓ で群、→ で中へ）も、打って
/// 群をまたいで絞っても足せて、開き直すと絞り込みは空に戻る。カードの解析の選びも同じ一覧
#[test]
fn flow_add_card_list_has_two_levels() {
    let mut d = Drive::quiet("add card", open("tests/refs/A0/system.zmx"));
    let groups = &analyses::GROUPS[..5];
    let seen = |d: &Drive, l: &'static str| d.h.query_all_by_label(l).count();
    d.press("＋ Add card");
    for g in groups {
        assert!(seen(&d, g) > 0, "{g}");
    }
    assert_eq!(seen(&d, "RMS field map"), 0, "a group is open");
    // ↓ で最初の群、次の群（中が横に開く）、→ で中へ。← で戻って上の群へ
    d.key(Key::ArrowDown);
    d.key(Key::ArrowDown);
    d.expect("Geometric MTF", "the second group did not open");
    d.key(Key::ArrowUp);
    d.expect("RMS field map", "the first group did not open");
    d.key(Key::ArrowRight);
    d.key(Key::ArrowLeft);
    d.key(Key::ArrowDown);
    d.key(Key::ArrowRight);
    d.key(Key::ArrowDown);
    let second = analyses::grouped(&layout::analysis_names(), "")[1].1[1].0;
    d.key(Key::Enter);
    assert_eq!(d.cards(), [second]);
    assert_eq!(seen(&d, "Filter…"), 0, "the list is still open");
    // 群から ↑ で欄に戻って打つ。光線収差・波面収差・瞳収差の次は、次の群の透過率
    d.press("＋ Add card");
    d.key(Key::ArrowDown);
    d.key(Key::ArrowUp);
    d.h.event(egui::Event::Text("fan".into()));
    d.settle();
    let texts = d.texts();
    for g in ["Aberrations", "Tables / system"] {
        assert!(texts.iter().any(|t| t == g), "{g}: {texts:?}");
    }
    assert!(!texts.iter().any(|t| t == "MTF / PSF"));
    for _ in 0..3 {
        d.key(Key::ArrowDown);
    }
    d.key(Key::Enter);
    assert_eq!(d.cards(), [second, "transmission-fan"]);
    // ポインタだけで
    d.press("＋ Add card");
    d.press("Image quality");
    d.press("RMS field map");
    assert_eq!(d.cards(), [second, "transmission-fan", "rms-map"]);
    // カードの解析の選び
    let id = d.card_id("transmission-fan");
    d.h.state_mut().c.msgs.push(Msg::Pick(Pick::Card(id)));
    d.settle();
    d.choose("Analysis", 0, "Tables / system");
    d.press("Surface data");
    assert_eq!(d.card(id).cmd, "surface-data");
}

/// 低い窓・狭い窓でも、横に開いた一覧が窓に収まり、群の一覧と一番長い群の最後の解析まで選べる
#[test]
fn flow_add_card_list_fits_small_windows() {
    let mut d = Drive::quiet("add card small", open("tests/refs/A0/system.zmx"));
    for (w, h) in [
        (1024.0, 600.0),
        (1024.0, 420.0),
        (480.0, 600.0),
        (360.0, 640.0),
    ] {
        d.h.set_size(egui::vec2(w, h));
        d.settle();
        let n = d.cards().len();
        if d.h.query_all_by_label("＋ Add card").count() == 0 {
            d.press("Show Results");
        }
        d.press("＋ Add card");
        d.press("Tables / system");
        let win = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        // 横に開く幅が無ければ、群の一覧は中の一覧に替わる（戻る行だけが残る）
        let back = "Back to the groups from Tables / system";
        assert_eq!(d.shown("Tables / system"), w > 560.0, "{w}×{h}");
        let all = if w > 560.0 { "Tables / system" } else { back };
        let (all, first) = (d.find(all, None), d.find("Cardinal points", None));
        assert!(
            win.contains_rect(all) && win.contains_rect(first),
            "{w}×{h}: {all:?} {first:?}"
        );
        d.press("System summary");
        assert_eq!(d.cards().len(), n + 1, "{w}×{h}");
        assert_eq!(d.cards()[n], "system-summary");
    }
}

/// 携帯の幅（360×600）では、群の中が同じ枠に開く。どの群の中の行も、重なりなく全部押して足せる
#[test]
fn flow_add_card_list_opens_inside_on_a_phone() {
    let mut d = Drive::quiet("add card phone", Args::default());
    d.h.set_size(egui::vec2(360.0, 600.0));
    d.settle();
    let groups = lensbench_gui_model::menu::card_groups(layout::analysis_names(), "");
    let mut want = Vec::new();
    for (g, rows) in &groups {
        for (cmd, label) in rows {
            if !d.shown("＋ Add card") {
                d.press("Show Results");
            }
            d.press("＋ Add card");
            d.press(g);
            d.press(label);
            want.push(*cmd);
            assert_eq!(d.cards(), want, "{g}: {label}");
        }
    }
    // キーだけでも: → で中へ、Esc と ← で元の群へ。もう一度の Esc で閉じる
    let g = groups[1].0;
    let back = format!("Back to the groups from {g}");
    let in_group = |d: &Drive| (d.shown(&back), d.shown(g));
    d.press("＋ Add card");
    d.key(Key::ArrowDown);
    d.key(Key::ArrowDown);
    d.key(Key::ArrowRight);
    assert_eq!(in_group(&d), (true, false));
    d.key(Key::Escape);
    assert_eq!(in_group(&d), (false, true));
    d.key(Key::ArrowRight);
    d.key(Key::ArrowDown);
    d.key(Key::ArrowLeft);
    assert_eq!(in_group(&d), (false, true));
    d.key(Key::ArrowRight);
    d.key(Key::ArrowDown);
    d.key(Key::Enter);
    want.push(groups[1].1[1].0);
    assert_eq!(d.cards(), want);
    d.press("＋ Add card");
    d.key(Key::Escape);
    assert!(!d.shown(g));
}
