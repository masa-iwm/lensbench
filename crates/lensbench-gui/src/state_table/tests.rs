//! 状態の表の試験のうち、描きと GUI の文書を通すもの（行・値・編集は lensbench-gui-model の試験）

use super::*;
use crate::combo_doc::ComboDoc;
use lensbench_docedit::doc::Doc;
use lensbench_docedit::gui_view::GuiView;
use lensbench_docedit::selection::Pick;
use lensbench_docedit::sys_parts::SysParts;
use lensbench_gui_model::state_table::{add::shown_rows, Face, McEdit, Val};
use lensbench_project::Project;
use serde_json::{json, Value};

/// 例題 f（`examples/projects`、拡張子なし）を開いた GUI の文書
fn opened(v: &Value, dir: &std::path::Path) -> Option<ComboDoc> {
    let p = lensbench_docedit::doc_open::open(v, dir).ok()?;
    Some(ComboDoc::of_mark(Doc {
        project: p.into(),
        view: GuiView::default(),
    }))
}

/// GUI の表は文書の正から読む: 版が同じ間は同じ読み口を使い、編集で版が進むと作り直す
#[test]
fn the_table_reads_the_document_of_the_gui() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let v: Value = serde_json::from_str(
        &std::fs::read_to_string(dir.join("P6_states_focus_group.json")).unwrap(),
    )
    .unwrap();
    let mut doc = opened(&v, &dir).unwrap();
    let a = doc.mc_doc();
    assert!(std::rc::Rc::ptr_eq(&a, &doc.mc_doc()));
    assert!(!shown_rows(&*a, &View::default()).is_empty());
    // 状態を変える編集で版が進むと読み直す
    let n = a.states()[0].clone();
    let id = a.elems()[0].id.clone();
    let e = McEdit::Set(Item::Air(id.clone()), Some(n.clone()), Val::Num(12.5));
    let t = doc.truth();
    let none = |_: &Face| None;
    let view = View::default();
    let Some(Ok((ops, _))) = e.ops(&t, &*a, doc.gui_view(), &view, &none) else {
        panic!("no ops");
    };
    doc.apply_ops(&ops, None).unwrap();
    let b = doc.mc_doc();
    assert!(!std::rc::Rc::ptr_eq(&a, &b));
    assert_eq!(b.air(&id, Some(&n)), Some(12.5));
    assert!(shown_rows(&*b, &View::default()).contains(&Item::Air(id)));
}

/// 組合せの欄が文書から読む値（設定の要約・作れない設定の説明・間隔環を置ける空気・保持する要素の径）が、
/// 例題の全部で期待値（前の読み方＝組合せから読んだものと同じだった値から作った）と同じ
#[test]
fn combination_list_reads_match_the_expected_values() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(str::to_string))
        .collect();
    names.sort();
    let (mut files, mut airs, mut held) = (0, 0, 0);
    let mut ex = crate::expect::Expect::new("combination_list_reads");
    for f in names {
        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap())
                .unwrap();
        let Some(doc) = opened(&v, &dir) else {
            continue;
        };
        let (md, t) = (doc.mc_doc(), doc.truth_ref());
        let ds = crate::catalog::held_diameters_for_tests(t);
        // 要素を保持する機構部品（カタログの品は径の一覧が無いので None）
        held += (t.mechanics.iter())
            .filter(|m| {
                m.holds.first().is_some_and(|id| {
                    lensbench_project::doc_ops::find_block(&t.blocks, id).is_some()
                })
            })
            .count();
        let sp = md.spacer_airs();
        // 間隔環を置ける空気は、要素の後の最初の空気を全部含む
        assert!(md.air_ids().iter().all(|a| sp.contains(a)), "{f}");
        airs += md.air_ids().len();
        let got = format!(
            "{:?} {:?} {:?} {:?} {:?}",
            md.sys().settings_summary(),
            md.sys().settings_problems(),
            md.air_ids(),
            ds,
            sp
        );
        ex.line(&f, crate::expect::digest(&got));
        files += 1;
    }
    ex.check();
    assert!(
        files >= 20 && airs >= 10 && held >= 3,
        "{files} {airs} {held}"
    );
}

/// 表を描いて、セルを選んで Alt+↑ で 1 増やす（表の部品のキーが状態の値に届く）
#[test]
fn sheet_keys_reach_state_values() {
    let _g = crate::serve_lock();
    let v = json!({
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 10},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [
            {"type": "lens", "id": "P", "source": {"surfaces": [{"t": 3, "medium": "N-BK7"}, {}]}},
            {"type": "air", "id": "Pa", "t": 7}
        ],
        "states": [{"name": "A"}]
    });
    let mut doc = opened(&v, &crate::expect::root()).unwrap();
    let (mut view, mut sheet) = (View::default(), SheetState::default());
    let edit = |doc: &mut ComboDoc, e: McEdit| {
        let (t, c) = (doc.truth(), doc.mc_doc());
        let r = e.ops(&t, &*c, doc.gui_view(), &View::default(), &|_| None);
        doc.apply_ops(&r.unwrap().unwrap().0, None).unwrap();
    };
    let air = Item::Air("P".into());
    edit(&mut doc, McEdit::Set(air, Some("A".into()), Val::Num(7.5)));
    let ctx = egui::Context::default();
    let mut t = 0.0;
    let mut frame = |doc: &mut ComboDoc,
                     sheet: &mut SheetState,
                     events: Vec<egui::Event>,
                     mods: egui::Modifiers| {
        t += 0.05;
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900.0, 500.0),
            )),
            time: Some(t),
            // egui 0.37 から修飾キーは RawInput の欄でなく出来事で渡す
            events: std::iter::once(egui::Event::ModifiersChanged(mods))
                .chain(events)
                .collect(),
            ..Default::default()
        };
        let c = doc.mc_doc();
        let _ = ctx.run_ui(raw, |root| {
            egui::CentralPanel::default().show(root, |ui| {
                let src = Source {
                    read: &*c,
                    now: &|_| None,
                    stops: &[],
                    surf_no: &|_, _, _| None,
                    sign: &|_| 1.0,
                    ranges: &[],
                    sel: &Pick::None,
                };
                super::ui(ui, &mut view, sheet, src);
            });
        });
        // 当てる側の代わりに、表の編集を文書に当てる
        for e in std::mem::take(&mut view.pending) {
            edit(doc, e);
        }
    };
    frame(&mut doc, &mut sheet, vec![], Default::default());
    frame(&mut doc, &mut sheet, vec![], Default::default());
    // 空気の行の A の列（行 1、列 3: 値の名前・基本・A）のセルを選ぶ
    sheet.select(0, 2);
    let key = |k: egui::Key, m: egui::Modifiers| egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: m,
    };
    frame(
        &mut doc,
        &mut sheet,
        vec![key(egui::Key::ArrowUp, egui::Modifiers::ALT)],
        egui::Modifiers::ALT,
    );
    frame(&mut doc, &mut sheet, vec![], Default::default());
    assert_eq!(doc.mc_doc().air("P", Some("A")), Some(7.6));
}

/// ステージの品を引く範囲: 表の注意はカタログの品のストロークを入れた範囲で見る（front.shift を LS-1 の 1 mm、
/// 真ん中 0 で [−0.5, 0.5]）。カタログが無ければ書いた側だけ（ここでは限りなし）
#[test]
fn stage_ranges_use_the_catalog_travel() {
    let root = crate::expect::root();
    let mut p: Project = Project::from_json(
        &std::fs::read_to_string(root.join("examples/projects/P6_states_focus_group.json"))
            .unwrap(),
    )
    .unwrap();
    p.ranges = vec![lensbench_project::ranges::Range {
        value: "front.shift".into(),
        min: None,
        max: None,
        stage: Some(lensbench_project::PartRef {
            vendor: "LB".into(),
            part: "LS-1".into(),
        }),
        center: Some(0.0),
    }];
    let cat = lensbench_project::Registered::load(&[root.join("examples/lenses/LBS")]).unwrap();
    let r = crate::combo_doc::stage_ranges(&p, Some(&cat));
    assert_eq!((r[0].min, r[0].max), (Some(-0.5), Some(0.5)));
    assert!(r[0].stage.is_none());
    let r = crate::combo_doc::stage_ranges(&p, None);
    assert_eq!((r[0].min, r[0].max), (None, None));
}

/// センサの印は渡した検出器のもの（BS の 2 つの口にカメラがあっても取り違えない）。検出器でない要素には出さない
#[test]
fn sensor_mark_is_of_the_given_detector() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let cam = |id: &str| {
        let sensor = json!({ "pixel_um": 5.0, "pixels": [100, 100], "qe": 0.5 });
        json!({ "type": "camera", "id": id, "sensor": sensor, "exposure_s": 0.01 })
    };
    let air = |id: &str, t: f64| json!({"type": "air", "id": id, "t": t});
    let bs = json!({ "type": "splitter", "id": "BS1", "form": "plate", "semi": 6.0, "thickness": 2.0,
        "glass": "BK7", "ports": { "b": [air("a1", 10.0), cam("CAM_B")],
        "c": [air("a2", 20.0), cam("CAM_C")], "d": [] } });
    let v = json!({
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 10},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [
            {"type": "lens", "id": "L1", "source": {"surfaces": [
                {"radius": 50, "t": 4, "medium": "N-BK7"}, {"radius": -50}]}},
            air("a0", 5.0),
            bs
        ]
    });
    let mc = opened(&v, &crate::expect::root()).unwrap().mc_doc();
    let marks = |id: &str| -> Vec<String> {
        let (mc, id) = (mc.clone(), id.to_string());
        let h = egui_kittest::Harness::new_ui(move |ui| {
            mark::begin(mc.clone(), &[], None, None);
            mark::sensor(ui, &id);
            mark::end();
        });
        h.query_all_by_role(egui::accesskit::Role::Button)
            .filter_map(|n| n.accesskit_node().label())
            .collect()
    };
    for id in ["CAM_B", "CAM_C"] {
        let m = marks(id);
        assert!(m.len() == 1 && m[0].contains(id), "{id}: {m:?}");
    }
    assert!(marks("L1").is_empty());
}
