//! Zernike の面: 種類の列で作り、表の列・右の設定・状態の表で係数と正規化半径を変える

use super::*;
use egui::accesskit::Role;
use lensbench_gui_model::lens_data::{commit_act, type_off, Act, Col};

const P5: &str = "examples/projects/P5_triplet_blocks.json";
const P6: &str = "examples/projects/P6_states_focus_group.json";

/// 値 v の中の鍵 key の値を全部（面の上書きは、変えた値ごとに書く）
fn all<'a>(v: &'a Value, key: &str) -> Vec<&'a Value> {
    match v {
        Value::Object(o) => (o.iter())
            .flat_map(|(k, x)| if k == key { vec![x] } else { all(x, key) })
            .collect(),
        Value::Array(a) => a.iter().flat_map(|x| all(x, key)).collect(),
        _ => Vec::new(),
    }
}

impl Drive {
    fn block_json(&self) -> Value {
        let doc: Value = serde_json::from_str(&self.doc_text()).unwrap();
        doc["blocks"].clone()
    }

    fn coef(&self, j: usize) -> Vec<f64> {
        let z = &self.app().c.d.sys.ld_rows[j].zern;
        z.as_ref().map(|z| z.coef.clone()).unwrap_or_default()
    }

    /// 面 j の列 col に text を打って決めたとき（列は横に送った先にあるので、表の部品は通さない）
    fn put_par(&mut self, j: usize, col: Col, text: &str) {
        let act = commit_act(&self.app().c.d.sys.ld_rows[j], j, col, text).expect("a change");
        self.act(act);
    }

    fn put_cell(&mut self, label: &str, text: &str) {
        self.press(label);
        self.type_cell(text);
    }
}

/// 種類の列で Fringe を選ぶと、今の曲率を残して係数 0・正規化半径はクリア半径の面になる。係数と正規化半径は表の列でも
/// 右の設定でも変えられ、Standard に替えると同じ形の係数になる。標準の面に戻せば項は残らない
#[test]
fn flow_zernike_surface_from_the_type_list() {
    let mut d = Drive::quiet("zernike", open(P5));
    let j = 2;
    let row = d.app().c.d.sys.ld_rows[j].clone();
    assert_eq!(row.typ, "STANDARD");
    d.put_cell("Surface 2 Type", "fringe");
    let r = d.app().c.d.sys.ld_rows[j].clone();
    assert_eq!((r.typ.as_str(), r.r), ("FZERNSAG", row.r), "{}", d.status());
    let z = r.zern.expect("terms");
    assert_eq!((z.norm, z.coef), (row.semi, vec![0.0; 16]));

    d.put_par(j, Col::Par(16), "0.001");
    assert_eq!(d.coef(j)[4], 1e-3, "{}", d.status());
    d.type_into("Z4 Power", 0, "0.002");
    assert_eq!(d.coef(j)[3], 2e-3, "{}", d.status());
    d.type_into("Normalization radius", 0, "12");
    d.type_into("Number of terms", 0, "9");
    let z = d.app().c.d.sys.ld_rows[j].zern.clone().unwrap();
    assert_eq!((z.norm, z.coef.len()), (12.0, 9), "{}", d.status());
    let doc = d.block_json();
    assert_eq!(all(&doc, "shape"), ["zernike_fringe"]);
    assert_eq!(all(&doc, "norm"), [12.0]);
    assert_eq!(all(&doc, "coef")[0][4], 1e-3);
    // 0 の正規化半径は断る
    d.put_par(j, Col::Par(11), "0");
    assert!(d.status().contains("larger than 0"), "{}", d.status());

    d.put_cell("Surface 2 Type", "SZERNSAG");
    let c = d.coef(j);
    assert!((c[5] - 1e-3 / 6f64.sqrt()).abs() < 1e-15, "{c:?}");
    assert!((c[3] - 2e-3 / 3f64.sqrt()).abs() < 1e-15, "{c:?}");
    d.put_cell("Surface 2 Type", "STANDARD");
    let doc = d.block_json();
    assert!(all(&doc, "zernike").is_empty(), "{doc}");
    let r = &d.app().c.d.sys.ld_rows[j];
    assert_eq!((r.typ.as_str(), r.r, r.semi), ("STANDARD", row.r, row.semi));
}

/// 係数の欄を引いている間、欄は消えず値は引いた向きに増え、元に戻すは 1 段
#[test]
fn flow_zernike_terms_drag_smoothly() {
    let mut d = Drive::quiet("zernike drag", open(P5));
    d.put_cell("Surface 2 Type", "SZERNSAG");
    d.type_into("Z4 Power", 0, "0.001");
    let steps = d.app().c.undo_list(true).len();
    let doc = d.doc_text();
    let at = d.find("Z4 Power", Some(Role::SpinButton)).center();
    d.drag(at, at + egui::vec2(60.0, 0.0));
    d.settle();
    let x = d.coef(2)[3];
    assert!(x > 1e-3, "{x} {}", d.status());
    let list = d.app().c.undo_list(true);
    assert_eq!(list.len(), steps + 1, "{list:?}");
    assert!(list[0].title.contains("Z4: 0.001 → "), "{list:?}");
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert_eq!(d.doc_text(), doc);
}

/// 一覧に無い種類の名前を打つと、面を変えずに理由を出す
#[test]
fn flow_types_that_need_data_are_refused() {
    let mut d = Drive::quiet("no type", open(P5));
    let was = d.doc_text();
    d.put_cell("Surface 2 Type", "grid_sag");
    assert_eq!(d.doc_text(), was);
    let why = type_off("GRID_SAG").unwrap();
    let t = d.texts();
    assert!(t.iter().any(|t| t.contains(&why)), "{t:?}");
}

/// 係数を状態の表の行にし、状態ごとに変える（誤差の有り・無しを比べる）
#[test]
fn flow_zernike_terms_per_state() {
    let mut d = Drive::quiet("zernike states", open(P6));
    let j = (d.app().c.d.sys.ld_rows.iter())
        .position(|r| r.typ == "STANDARD" && r.r.is_finite())
        .unwrap();
    d.put_cell(&format!("Surface {j} Type"), "fringe");
    assert_eq!(d.app().c.d.sys.ld_rows[j].typ, "FZERNSAG", "{}", d.status());
    let z5 = Col::Par(16);
    d.h.state_mut().c.on_ld(Act::ConfigRow { j, col: z5 });
    d.settle();
    d.press_role("States", Role::Tab);
    let row = (1..=4)
        .find(|n| d.cell_value(&format!("Row {n} Value")).contains("Z5"))
        .expect("the row of Z5");
    d.put_cell(&format!("Row {row} far"), "0.002");
    let doc: Value = serde_json::from_str(&d.doc_text()).unwrap();
    let coefs = |name: &str| {
        let s = doc["states"].as_array().unwrap().iter();
        let s = s.clone().find(|s| s["name"] == name).unwrap();
        all(s, "coef").first().map(|c| c[4].as_f64())
    };
    assert_eq!(coefs("far"), Some(Some(2e-3)), "{doc}");
    assert_eq!(coefs("near"), None, "{doc}");
    assert!(d.coef(j).iter().all(|c| *c == 0.0), "{:?}", d.coef(j));
}
