//! 面の誤差: 品の面に右の設定で足し、大きさ・測ったデータ・状態ごとの有り無しを変える

use super::*;
use lensbench_gui_model::surf_fields::figure;

const P6: &str = "examples/projects/P6_states_focus_group.json";

impl Drive {
    fn figure(&self, j: usize) -> Option<(bool, Option<f64>, Option<f64>, f64)> {
        let e = self.app().c.d.sys.ld_rows[j].err.as_ref()?;
        Some((e.on, e.size, e.scale, e.angle))
    }

    /// 面 j を選び、右の設定にその面の値が出るまで待つ
    fn pick_face(&mut self, j: usize) {
        self.press(&format!("Surface {j} Radius"));
        self.settle();
    }
}

/// 要素の面に誤差を足し、項・大きさの決め方・角度を変える。元に戻すと誤差は消える。状態の印で行を足し、1 つの状態だけ切れる
#[test]
fn flow_figure_error_on_a_surface() {
    let mut d = Drive::quiet("figure error", open(P6));
    let j = (d.app().c.d.sys.ld_rows.iter())
        .position(|r| r.typ == "STANDARD" && r.r.is_finite())
        .unwrap();
    d.pick_face(j);
    // 形を名前で選ぶと PV λ/4。取り消して、項から作る
    d.press("Astigmatism");
    d.settle();
    assert_eq!(
        d.figure(j),
        Some((true, Some(0.25), None, 0.0)),
        "{}",
        d.status()
    );
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert_eq!(d.figure(j), None);
    d.press("Add Zernike terms");
    d.settle();
    assert_eq!(
        d.figure(j),
        Some((true, None, Some(1.0), 0.0)),
        "{}",
        d.status()
    );
    d.type_into("Z5 Astigmatism", 0, "0.0002");
    d.press("PV");
    d.settle();
    let (_, size, scale, _) = d.figure(j).unwrap();
    assert!(
        (size.unwrap() - 0.4).abs() < 1e-3 && scale.is_none(),
        "{size:?}"
    );
    d.type_into("Size", 0, "0.5");
    d.type_into("Angle", 0, "30");
    assert_eq!(
        d.figure(j),
        Some((true, Some(0.5), None, 30.0)),
        "{}",
        d.status()
    );

    assert_eq!(j, 1);
    d.press("Change per state: L1 system.zmx #1 surface 1 figure error on");
    d.settle();
    let mc = |n: &str| {
        let doc: Value = serde_json::from_str(&d.doc_text()).unwrap();
        doc["states"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["name"] == n)
    };
    assert!(mc("near") && mc("far"));
    let row = (1..=6)
        .find(|n| {
            d.cell_value(&format!("Row {n} Value"))
                .contains("figure error on")
        })
        .expect("the row of the figure error");
    d.press(&format!("Row {row} far"));
    d.type_cell("0");
    d.settle();
    let doc: Value = serde_json::from_str(&d.doc_text()).unwrap();
    let far = doc["states"].as_array().unwrap().iter();
    let far = far.clone().find(|s| s["name"] == "far").unwrap();
    assert!(
        far.to_string().contains(r#""on":false"#),
        "{far} {}",
        d.status()
    );

    d.press_role("Lens Data", egui::accesskit::Role::Tab);
    d.pick_face(j);
    d.press("Remove the figure error");
    d.settle();
    assert_eq!(d.figure(j), None, "{}", d.status());
    // 読んだファイルの面なので、外したことが上書きに残る。状態の値は残らない
    let doc: Value = serde_json::from_str(&d.doc_text()).unwrap();
    let edits = &doc["blocks"][0]["blocks"][0]["surface_edits"];
    assert_eq!(
        edits,
        &json!([{ "surface": 0, "set": { figure::KEY: null } }])
    );
    assert!(!doc["states"].to_string().contains(figure::KEY), "{doc}");
}

/// 測ったデータのファイルを読んで誤差にする。読めないファイルは面を変えずに理由を出す
#[test]
fn flow_figure_error_from_a_file() {
    let mut d = Drive::quiet("figure data", open(P6));
    let j = (d.app().c.d.sys.ld_rows.iter())
        .position(|r| r.typ == "STANDARD" && r.r.is_finite())
        .unwrap();
    let was = d.doc_text();
    d.pick_face(j);
    crate::files::answer_next(Some(root().join("tests/freeform/none.dat")));
    d.press("Load measured data…");
    d.settle();
    assert!(d.status().contains("none.dat"), "{}", d.status());
    assert_eq!(d.doc_text(), was);
    let dat = "lb_grid_nod_cubic.dat";
    crate::files::answer_next(Some(root().join("tests/freeform").join(dat)));
    d.press("Load measured data…");
    d.settle();
    assert_eq!(
        d.figure(j),
        Some((true, None, Some(1.0), 0.0)),
        "{}",
        d.status()
    );
    let t = d.texts();
    assert!(t.iter().any(|t| t.starts_with(dat)), "{t:?}");
    let list = d.app().c.undo_list(true);
    assert!(list[0].title.contains("figure error"), "{list:?}");
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert_eq!(d.doc_text(), was);
}

/// 大きさの違う 2 つの面を選んで、単位・決め方を替える。どちらの面も、自分の大きさのまま
#[test]
fn flow_figure_error_units_of_two_surfaces() {
    let mut d = Drive::quiet("figure units", open(P6));
    let j = (d.app().c.d.sys.ld_rows.iter())
        .position(|r| r.typ == "STANDARD" && r.r.is_finite())
        .unwrap();
    for (i, size) in [(j + 1, "1.5"), (j, "0.5")] {
        d.pick_face(i);
        d.press("Add Zernike terms");
        d.settle();
        d.type_into("Z5 Astigmatism", 0, "0.0002");
        d.press("PV");
        d.settle();
        d.type_into("Size", 0, size);
    }
    d.h.key_press_modifiers(egui::Modifiers::NONE, egui::Key::Escape);
    d.press(&format!("Surface {j} Radius"));
    d.h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowDown);
    d.settle();
    // 狭い画面では、表を触ると設定の欄が隠れる
    d.go_to(lensbench_gui_base::frame::Area::Settings);
    d.settle();
    let t = d.texts();
    assert!(
        t.iter().any(|t| t.contains("all 2 selected surfaces")),
        "{t:?}"
    );
    // 面ごとの (大きさか倍率, 大きさか)
    let sizes = |d: &Drive| {
        [j, j + 1].map(|j| {
            let (_, size, scale, _) = d.figure(j).unwrap();
            (size.or(scale).unwrap(), size.is_some())
        })
    };
    let close = |d: &Drive, want: [f64; 2], sized: bool| {
        let got = sizes(d);
        let ok = |(g, w): (&(f64, bool), &f64)| (g.0 - w).abs() < 1e-3 * w && g.1 == sized;
        assert!(
            got.iter().zip(&want).all(ok),
            "{got:?} {want:?} {}",
            d.status()
        );
    };
    close(&d, [0.5, 1.5], true);
    d.press("waves");
    d.settle();
    close(&d, [0.5 / 0.6328, 1.5 / 0.6328], true);
    d.press("Scale of the data");
    d.settle();
    // Z5（PV 0.4 µm）の何倍か
    close(&d, [1.25, 3.75], false);
    d.press("PV");
    d.settle();
    close(&d, [0.5, 1.5], true);
}
