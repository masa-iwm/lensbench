//! 開いてから系が組めるまでの「読み込み中」の表示（計算の返事を止めて見る）

use super::*;
use crate::worker::{Hold, HOLD};

const P5: &str = "examples/projects/P5_triplet_blocks.json";
const P8: &str = "examples/projects/P8_catalog_two.json";
const BUILDING: &str = "Building the system…";

/// 何も開いていないときの案内（待っている間に出ていてはいけない）
const HINTS: [&str; 4] = [
    "Open a system to analyze it.",
    "Open a system or build one from elements to see its surfaces here.",
    "Open a system file (.zmx or project .json), or drop it onto the window.",
    "Add elements from the tree (＋) or the Parts panel to see the layout here (light travels left to right).",
];

pub(super) fn hold(h: Hold) {
    *HOLD.lock().unwrap_or_else(|e| e.into_inner()) = h;
}

/// 落ちても後の試験の返事を止めたままにしない
pub(super) struct Release;

impl Drop for Release {
    fn drop(&mut self) {
        hold(Hold::Nothing);
    }
}

impl Drive {
    /// 文言 t を出している所の数
    fn count(&self, t: &str) -> usize {
        self.texts().iter().filter(|x| *x == t).count()
    }

    /// 1 フレームずつ、f になるまで回す
    fn step_until(&mut self, what: &str, f: impl Fn(&App) -> bool) {
        let t0 = Instant::now();
        while !f(self.app()) {
            assert!(t0.elapsed() < Duration::from_secs(30), "{what}");
            self.h.run_steps(1);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// 図・表・結果のカードの 3 か所以上が t を出し、何も開いていないときの案内は無い
    fn waits_with(&self, t: &str) {
        assert!(self.count(t) >= 3, "{t}: {:?}", self.texts());
        for hint in HINTS {
            assert!(self.count(hint) == 0, "{hint}");
        }
    }
}

/// 起動で開く → 読んでいる間・組んでいる間はどの区画も待ちの表示 → 届くと消える → 同じタブに次のファイルを開くと、
/// 読めるまでは前の文書のまま、開いた後は前の図を残さない
#[test]
fn flow_opening_shows_what_it_waits_for() {
    let g = crate::serve_lock();
    let _r = Release;
    hold(Hold::All);
    let h = Harness::builder()
        .allow_missing_glyphs()
        .with_size(SIZE)
        .with_max_steps(1000)
        .build_eframe(|cc| App::new(cc, open(P5)));
    i18n::set(i18n::Lang::En);
    let mut d = Drive {
        h,
        flow: "opening",
        _g: g,
    };
    d.h.run_steps(3);
    d.waits_with("Reading P5_triplet_blocks.json…");
    // 中身は読めた。図も系もまだ
    hold(Hold::Main);
    d.step_until("the file is never read", |a| a.c.d.reading.is_none());
    hold(Hold::All);
    d.h.run_steps(2);
    d.waits_with(BUILDING);
    // 図は下書きで先に届き、ほかは待ったまま
    hold(Hold::Main);
    d.step_until("no layout", |a| a.c.d.layout_data.is_some());
    d.h.run_steps(2);
    assert!(d.app().c.opening().is_some());
    assert!(d.count(BUILDING) >= 2, "{:?}", d.texts());
    hold(Hold::Nothing);
    d.settle_rest();
    assert_eq!(d.app().c.opening(), None);
    for t in [BUILDING, "Computing…"] {
        assert!(d.count(t) == 0, "{t}: {:?}", d.texts());
    }

    // 同じタブに開く
    hold(Hold::All);
    d.h.state_mut().c.open_here = true;
    d.h.state_mut().c.msgs.push(Msg::OpenFile(root().join(P8)));
    d.h.run_steps(3);
    assert_eq!(d.app().c.opening(), None, "the old document is still shown");
    assert!(d.app().c.d.status.text.starts_with("Reading P8_"));
    hold(Hold::Main);
    d.step_until("the file is never read", |a| a.c.d.reading.is_none());
    hold(Hold::All);
    d.h.run_steps(2);
    assert!(d.app().c.d.layout_old);
    d.waits_with(BUILDING);
    hold(Hold::Nothing);
    d.settle_rest();
    assert_eq!(d.app().c.opening(), None);
    assert!(!d.app().c.d.layout_old);
    assert!(d.count(BUILDING) == 0, "{:?}", d.texts());
}

/// 同じタブに開いたファイルを系として読めなければ、前の文書と前の図に戻る（待ちの表示も残らない）
#[test]
fn flow_opening_that_fails_brings_the_layout_back() {
    let mut d = Drive::quiet("opening fails", open(P5));
    let dir = std::env::temp_dir().join(format!("lb_opening_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // 読めない（JSON でない）と、文書にはなるが系を組めない（カタログに無い型番）
    let bad = dir.join("bad.json");
    std::fs::write(&bad, "{").unwrap();
    // 今の文書より要素を多くする（戻ると要素の数が減るが、「消した」の文で理由を隠さない）
    let mut blocks = vec![json!({"type": "stop", "semi": 5})];
    for k in 0..10 {
        blocks.push(json!({"type": "air", "t": 5}));
        blocks.push(json!({"type": "lens", "id": format!("none{k}"),
            "source": {"catalog": {"vendor": "LB", "part": "NO-SUCH-PART"}}}));
    }
    blocks.push(json!({"type": "air", "t": 50}));
    let v = json!({
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 5},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": blocks
    });
    let gone = dir.join("gone.json");
    std::fs::write(&gone, v.to_string()).unwrap();
    let before = d.app().c.d.doc.truth_ref().clone();
    for (f, why) in [(bad, "bad.json"), (gone, "NO-SUCH-PART")] {
        d.h.state_mut().c.open_here = true;
        d.h.state_mut().c.msgs.push(Msg::OpenFile(f.clone()));
        d.h.run_steps(2);
        d.settle_rest();
        let c = &d.app().c;
        assert!(c.d.status.error, "{f:?}: {}", c.d.status.text);
        assert!(c.d.status.text.contains(why), "{}", c.d.status.text);
        assert!(*c.d.doc.truth_ref() == before, "{f:?}: {}", c.d.status.text);
        assert!(c.d.layout_data.is_some() && !c.d.layout_old, "{f:?}");
        assert!(c.d.reading.is_none() && c.opening().is_none(), "{f:?}");
        assert!(c.d.sys.summary.is_some(), "{f:?}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// 最後の要素を複製した後、図（下書き）の返事が系の読み込みより遅れても、像面は組み直した系の近軸の焦点へ動く
/// （前の図の像面の番号で焦点を求めない）。元に戻すは 1 段
#[test]
fn flow_refocus_does_not_use_the_old_figure() {
    let mut d = Drive::quiet("refocus late figure", open(P5));
    let _release = Release;
    let last = d.ids().last().unwrap().clone();
    let mut docs = Vec::new();
    for late in [false, true] {
        d.press_row(&last);
        if late {
            hold(Hold::Draft);
        }
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::D);
        if late {
            d.step_until("the load starts", |a| a.c.busy_core());
            d.step_until("the system is loaded", |a| {
                !a.c.busy_core() && !a.c.busy_short()
            });
            d.h.run_steps(5);
            hold(Hold::Nothing);
        }
        d.settle();
        docs.push(d.app().c.d.doc.truth_ref().clone());
        assert_eq!(d.app().c.undo_list(true).len(), 1, "{late}");
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        d.settle();
    }
    assert!(docs[0] == docs[1], "{:?}", docs[1].blocks.last());
}

/// メニューの「像面を近軸の焦点へ」を、要素を外した・差し込んだ後の系を待つ間と、図だけが遅れている間に押しても、
/// 全部届いてから押したのと同じ所へ動く
#[test]
fn flow_focus_from_the_menu_does_not_use_the_old_figure() {
    use crate::combo::{Block, ElemKind, FigAct};
    use lensbench_docedit::fig_edit::FigEdit;
    let edits: [fn() -> FigEdit; 2] = [
        || FigEdit::Remove(0),
        || FigEdit::Insert {
            at: 1,
            pick: Box::new(Block::new(ElemKind::Plate)),
            air: 1.0,
            split: true,
            lock: false,
        },
    ];
    let mut d = Drive::quiet("focus menu late figure", open(P5));
    let _release = Release;
    for (k, edit) in edits.iter().enumerate() {
        let mut docs = Vec::new();
        for when in ["settled", "loading", "late figure"] {
            if when != "settled" {
                hold(Hold::Draft);
            }
            d.h.state_mut().c.apply_fig(FigAct::Edit(edit()));
            match when {
                "settled" => d.settle(),
                "loading" => d.step_until("the load starts", |a| a.c.busy_core()),
                _ => {
                    d.step_until("the load starts", |a| a.c.busy_core());
                    d.step_until("the system is loaded", |a| {
                        !a.c.busy_core() && !a.c.busy_short()
                    });
                    d.h.run_steps(5);
                }
            }
            d.h.state_mut().c.msgs.push(Msg::FocusImage(Refocus::Asked));
            d.h.run_steps(3);
            if when != "settled" {
                d.step_until("the focus is found", |a| {
                    !a.c.busy_core() && !a.c.busy_short() && a.c.d.doc.refocus.is_none()
                });
                d.h.run_steps(5);
                hold(Hold::Nothing);
            }
            d.settle();
            docs.push(d.app().c.d.doc.truth_ref().clone());
            for _ in 0..d.app().c.undo_list(true).len() {
                d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
                d.settle();
            }
        }
        for (n, x) in docs.iter().enumerate() {
            assert!(
                *x == docs[0],
                "{k} {n}: {:?} {:?}",
                x.blocks.last(),
                docs[0].blocks.last()
            );
        }
    }
}

/// 処方の表（作り物のレンズ）。焦点距離は写し間違いのつもりで違えてある
const TABLE: &str = "
[Lens data]
No r d nd vd dia
1 24.5 3.2 1.72916 54.6 18
2 120.5 4.1 - - 17
3 -30.25 1.2 1.64769 33.7 11
4 24 1.5 - - 10.5
5(stop) 0 (d5) - - 8.4
6 90.5 2.75 1.72916 54.6 12
7 -21.75 (d7) - - 12
[Various data]
Focal length 90 90
F-number 4 4
[Variable distances]
  far near
d0 inf 520.5
d5 3.5 1.25
d7 42.377 48.643
an odd line = 1 2 3
";

/// 処方の表から始める: メニュー → 貼る → 読めた値と、ずれ・読めない行が出る → 開くと、状態つきの保存していない文書が新しい
/// タブにできる。.txt を開いても同じ窓に入る
#[test]
fn flow_new_from_a_prescription_table() {
    let mut d = Drive::new("prescription table", open(P5));
    d.menu(&["File", "New from a prescription table…"]);
    d.expect("Open as a new document", "no window");
    d.h.state_mut().c.table.as_mut().unwrap().text = "1 24.5 x".into();
    d.settle();
    d.press("Open as a new document");
    assert!(d.app().c.table.is_some(), "opened an unreadable table");
    d.h.state_mut().c.table.as_mut().unwrap().text = TABLE.into();
    d.settle();
    for t in [
        "7 surfaces, states: far, near",
        "⚠ 45.0395",
        "Line 19 was not read: an odd line = 1 2 3",
    ] {
        assert!(d.says(t), "[prescription table] {t:?} is not shown");
    }
    // 読めない行が多くても、ボタンは小さい画面（高さ 768）の中
    let junk: String = (0..80).map(|n| format!("some text {n} = x\n")).collect();
    d.h.state_mut().c.table.as_mut().unwrap().text = format!("{TABLE}{junk}");
    d.settle();
    let bottom = d.nth_rect("Open as a new document", 0).bottom();
    assert!(bottom < 768.0, "the button is at {bottom}");
    let was = d.app().c.d.id;
    d.press("Open as a new document");
    let c = &d.app().c;
    assert!(c.table.is_none() && c.d.id != was);
    let t = c.d.doc.truth_ref();
    let names: Vec<_> = t.states.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["far", "near"]);
    assert!(c.d.loc.doc_path.is_none() && c.d.dirty());
    assert_eq!(d.app().test_state()["status_error"], false);
    let f = d.app().c.info_num("effl").unwrap();
    assert!(f.is_finite() && f > 0.0, "{f}");

    let dir = std::env::temp_dir().join(format!("lb_table_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // 2 つ以上なら最初の 1 つを窓に入れ、開かなかった物を窓で言う
    for n in ["patent.txt", "two.txt", "three.txt"] {
        let p = dir.join(n);
        std::fs::write(&p, TABLE).unwrap();
        d.h.state_mut().c.msgs.push(Msg::OpenFile(p));
    }
    d.settle();
    let a = d.app().c.table.as_ref().unwrap();
    assert_eq!((a.name.as_str(), a.text.as_str()), ("patent", TABLE));
    let note = "Not opened (one table at a time): two.txt, three.txt";
    assert!(d.says(note), "[prescription table] {note:?} is not shown");
    std::fs::remove_dir_all(&dir).unwrap();
}
