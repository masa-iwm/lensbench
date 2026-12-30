//! 回折格子・Binary 1 の面: 種類の列で作り、表の列・右の設定・状態の表で値を変える

use super::*;
use egui::accesskit::Role;
use lensbench_gui_model::lens_data::{commit_act, Act, Col};

const P5: &str = "examples/projects/P5_triplet_blocks.json";
const P6: &str = "examples/projects/P6_states_focus_group.json";

impl Drive {
    /// 文書のブロックの、面の働き（上書きは値ごとの行なので、まとめた形に）
    fn action(&self) -> Value {
        fn merge(to: &mut Value, v: &Value) {
            match v {
                Value::Object(o) => o.iter().for_each(|(k, x)| merge(&mut to[k], x)),
                _ => *to = v.clone(),
            }
        }
        fn find(v: &Value, out: &mut Value) {
            match v {
                Value::Object(o) => o.iter().for_each(|(k, x)| match k.as_str() {
                    "action" => merge(out, x),
                    _ => find(x, out),
                }),
                Value::Array(a) => a.iter().for_each(|x| find(x, out)),
                _ => {}
            }
        }
        let doc: Value = serde_json::from_str(&self.doc_text()).unwrap();
        let mut out = json!({});
        find(&doc["blocks"], &mut out);
        out
    }

    /// 面 j の列 col に text を打って決めたとき（列は横に送った先にあるので、表の部品は通さない）
    fn put_diff(&mut self, j: usize, i: u8, text: &str) {
        let act = commit_act(&self.app().c.d.sys.ld_rows[j], j, Col::Par(i), text);
        self.act(act.expect("a change"));
    }

    fn make_diff(&mut self, j: usize, text: &str) {
        self.press(&format!("Surface {j} Type"));
        self.type_cell(text);
    }
}

/// 種類の列で回折格子を選ぶと溝の無い 1 次で始まり、表の列と右の設定で溝の密度と次数を変えられる。Binary 1 も同じ。
/// 種類を戻すと何も残らない
#[test]
fn flow_diffractive_surfaces_from_the_type_list() {
    let mut d = Drive::quiet("grating", open(P5));
    let j = 2;
    let row = d.app().c.d.sys.ld_rows[j].clone();
    d.make_diff(j, "dgrating");
    let r = d.app().c.d.sys.ld_rows[j].clone();
    assert_eq!((r.typ.as_str(), r.r), ("DGRATING", row.r), "{}", d.status());
    d.put_diff(j, 1, "100");
    assert_eq!(
        d.action()["grating"]["lines_per_mm"],
        json!(100.0),
        "{}",
        d.status()
    );
    d.type_into("Diffraction order", 0, "-1");
    let p = d.app().c.d.sys.ld_rows[j].phase.clone().unwrap();
    assert_eq!((p.lines, p.order), (100.0, -1.0), "{}", d.status());
    let step = d.app().c.undo_list(true)[0].clone();
    assert!(step.title.contains("diffraction order"), "{step:?}");

    d.make_diff(j, "binary_1");
    let p = d.app().c.d.sys.ld_rows[j].phase.clone().unwrap();
    assert_eq!((p.order, p.norm), (1.0, row.semi), "{}", d.status());
    d.put_diff(j, 2, "1e-6");
    d.put_diff(j, 12, "30");
    d.type_into("Phase x0y2", 0, "-4");
    let r = d.app().c.d.sys.ld_rows[j].clone();
    assert_eq!(
        r.phase.unwrap().coef,
        [0.0, 30.0, 0.0, 0.0, -4.0],
        "{}",
        d.status()
    );
    assert_eq!(r.asph[1], 1e-6);
    d.put_diff(j, 10, "0");
    assert!(d.status().contains("larger than 0"), "{}", d.status());

    d.make_diff(j, "standard");
    let r = &d.app().c.d.sys.ld_rows[j];
    assert_eq!(
        (r.typ.as_str(), r.r, &r.phase),
        ("STANDARD", row.r, &None),
        "{}",
        d.status()
    );
    assert!(d.action().as_object().unwrap().is_empty(), "{}", d.action());
}

/// 溝の密度を状態の表の行にし、状態ごとに変える
#[test]
fn flow_groove_density_per_state() {
    let mut d = Drive::quiet("grating states", open(P6));
    let j = (d.app().c.d.sys.ld_rows.iter())
        .position(|r| r.typ == "STANDARD" && r.r.is_finite())
        .unwrap();
    d.make_diff(j, "dgrating");
    d.put_diff(j, 1, "50");
    d.h.state_mut().c.on_ld(Act::ConfigRow {
        j,
        col: Col::Par(1),
    });
    d.settle();
    d.press_role("States", Role::Tab);
    let row = (1..=4)
        .find(|n| {
            d.cell_value(&format!("Row {n} Value"))
                .contains("lines per mm")
        })
        .expect("the row of the groove density");
    d.press(&format!("Row {row} far"));
    d.type_cell("60");
    let doc: Value = serde_json::from_str(&d.doc_text()).unwrap();
    let far = (doc["states"].as_array().unwrap().iter())
        .find(|s| s["name"] == "far")
        .unwrap()
        .to_string();
    assert!(far.contains(r#""lines_per_mm":60.0"#), "{far}");
    let p = d.app().c.d.sys.ld_rows[j].phase.clone().unwrap();
    assert_eq!(p.lines, 50.0);
}

/// 同じ値を何回変えても、文書の面の上書きの数は増えない
#[test]
fn changing_a_diffractive_value_again_keeps_the_number_of_edits() {
    for (t, c) in [("binary_1", 12u8), ("dgrating", 1)] {
        let mut d = Drive::quiet("diffraction edits", open(P5));
        d.make_diff(2, t);
        let n = |d: &Drive| {
            let v: Value = serde_json::from_str(&d.doc_text()).unwrap();
            v["blocks"][0]["surface_edits"].as_array().unwrap().len()
        };
        let mut counts = Vec::new();
        for k in 1..=4 {
            let row = &d.app().c.d.sys.ld_rows[2];
            let a = commit_act(row, 2, Col::Par(c), &format!("{}", 10 * k)).unwrap();
            d.act(a);
            counts.push(n(&d));
        }
        assert!(counts.iter().all(|x| *x == counts[0]), "{t}: {counts:?}");
    }
}
