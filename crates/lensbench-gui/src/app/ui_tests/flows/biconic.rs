//! バイコーニック + XY 多項式の面: 種類の列で作り、表の列・右の設定・まとめて打つ欄・状態の表で値を変える

use super::*;
use egui::accesskit::Role;
use lensbench_gui_model::lens_data::{commit_act, range_pick_ops, Act, Col, RangePick};

const P5: &str = "examples/projects/P5_triplet_blocks.json";
const P7: &str = "examples/projects/P7_zmx_groups.json";
const P6: &str = "examples/projects/P6_states_focus_group.json";

impl Drive {
    /// 文書の面の種類・x の向きの断面・項（面の上書きは値ごとの行なので、まとめた形に）
    fn xy_face(&self) -> Value {
        fn merge(v: &Value, out: &mut Value) {
            match v {
                Value::Object(o) => {
                    for (k, x) in o {
                        match (k.as_str(), x) {
                            ("biconic" | "xy", Value::Object(x)) => {
                                x.iter().for_each(|(q, x)| out[k][q] = x.clone())
                            }
                            ("shape" | "biconic", _) => out[k] = x.clone(),
                            _ => merge(x, out),
                        }
                    }
                }
                Value::Array(a) => a.iter().for_each(|x| merge(x, out)),
                _ => {}
            }
        }
        let doc: Value = serde_json::from_str(&self.doc_text()).unwrap();
        let mut out = json!({});
        merge(&doc["blocks"], &mut out);
        out
    }

    /// 面 j の列 col に text を打って決めたとき（列は横に送った先にあるので、表の部品は通さない）
    fn put_col(&mut self, j: usize, col: Col, text: &str) {
        let act = commit_act(&self.app().c.d.sys.ld_rows[j], j, col, text).expect("a change");
        self.act(act);
    }

    fn put_type(&mut self, j: usize, text: &str) {
        self.press(&format!("Surface {j} Type"));
        self.type_cell(text);
    }
}

/// 種類の列で選ぶと元の面と同じ形で始まる。X 曲率半径を書くと X 断面が分かれ、項は表の列・右の設定・まとめて打つ欄で変えられる。
/// アナモルフィック係数を打つと項に直り、X 断面を外して項を消した面は Y だけの面に、種類を戻すと何も残らない
#[test]
fn flow_biconic_surface_from_the_type_list() {
    let mut d = Drive::quiet("biconic", open(P5));
    let j = 2;
    let row = d.app().c.d.sys.ld_rows[j].clone();
    d.put_type(j, "biconic");
    let r = d.app().c.d.sys.ld_rows[j].clone();
    assert_eq!(
        (r.typ.as_str(), r.r),
        ("BICONICXY", row.r),
        "{}",
        d.status()
    );
    let b = r.bic.expect("the terms");
    assert_eq!((b.x, b.norm), (None, Some(row.semi)));

    d.put_col(j, Col::Par(1), "-90");
    let f = d.xy_face();
    assert_eq!(f["biconic"]["cx"], json!(1.0 / -90.0), "{f} {}", d.status());
    d.put_col(j, Col::Par(10), "0.0001");
    d.type_into("x0y2", 0, "0.0002");
    let f = d.xy_face();
    assert_eq!(f["xy"]["terms"], json!([[0, 2, 2e-4], [2, 1, 1e-4]]), "{f}");
    let step = d.app().c.undo_list(true)[0].clone();
    assert!(step.title.contains("x0y2"), "{step:?}");
    // 0 の正規化半径は断る
    d.put_col(j, Col::Par(3), "0");
    assert!(d.status().contains("larger than 0"), "{}", d.status());

    let bulk = "Anamorphic (AR BR CR DR; AP BP CP DP)";
    d.type_into(bulk, 0, "1e-7; 0.5");
    let terms = d.xy_face()["xy"]["terms"].clone();
    let powers: Vec<_> = (terms.as_array().unwrap().iter())
        .map(|t| (t[0].as_u64().unwrap(), t[1].as_u64().unwrap()))
        .collect();
    assert_eq!(powers, [(4, 0), (2, 2), (0, 4)], "{terms} {}", d.status());

    d.press("X section of its own");
    let r = d.app().c.d.sys.ld_rows[j].clone();
    assert_eq!(r.bic.unwrap().x, None, "{}", d.status());
    d.put_type(j, "STANDARD");
    let f = d.xy_face();
    assert!(f["biconic"].is_null() && f["xy"].is_null(), "{f}");
    let r = &d.app().c.d.sys.ld_rows[j];
    assert_eq!((r.typ.as_str(), r.r, r.semi), ("STANDARD", row.r, row.semi));
}

/// 「X 断面を別に持つ」を入れると、別ファイルのレンズの面でも文書の中の面でも、Y と同じ値の X 断面が入ったままになり、
/// 元に戻す 1 回で外れる。外すと Y に合わせた形に戻り、これも 1 回で戻る
#[test]
fn flow_x_section_of_its_own_stays() {
    for (file, j) in [(P7, 2), (P5, 2)] {
        let mut d = Drive::quiet("biconic own X", open(file));
        d.put_type(j, "biconic");
        d.put_col(j, Col::Conic, "-0.4");
        let row = |d: &Drive| d.app().c.d.sys.ld_rows[j].clone();
        let x = |d: &Drive| row(d).bic.expect("a biconic surface").x;
        assert_eq!(x(&d), None, "{file}: {}", d.status());
        let undo = |d: &mut Drive| {
            d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
            d.settle();
        };
        let label = "X section of its own";
        d.press(label);
        let own = Some([1.0 / row(&d).r, -0.4]);
        assert_eq!(x(&d), own, "{file}: {}", d.status());
        d.expect("X radius", "the X values are shown");
        undo(&mut d);
        assert_eq!(x(&d), None, "{file}: {}", d.status());
        d.press(label);
        assert_eq!(x(&d), own, "{file}: {}", d.status());
        d.press(label);
        assert_eq!(x(&d), None, "{file}: {}", d.status());
        undo(&mut d);
        assert_eq!(x(&d), own, "{file}: {}", d.status());
    }
}

/// 範囲のピックアップは、X 断面を片方だけ別に持つ面どうしでも X 断面まで写す。断面の無い面の X 曲率半径にも置ける
#[test]
fn flow_range_pickup_copies_the_x_section() {
    let x_of = |d: &Drive, j: usize| {
        let r = &d.app().c.d.sys.ld_rows[j];
        1.0 / r.bic.as_ref().unwrap().x_section(r)[0]
    };
    for own in [2, 4] {
        let mut d = Drive::quiet("biconic pickup", open(P5));
        d.put_type(2, "biconic");
        d.put_type(4, "biconic");
        d.put_col(own, Col::Par(1), "-90");
        let want = x_of(&d, 2);
        let ops = range_pick_ops(&d.app().c.d.sys.ld_rows, &[4], &[2], RangePick::Same).unwrap();
        d.act(Act::Ops(ops));
        let (r, x) = (d.app().c.d.sys.ld_rows[4].clone(), x_of(&d, 4));
        assert!((x - want).abs() < 1e-9, "{own}: {x} {want} {}", d.status());
        assert!(r.links.iter().any(|l| l.0 == "p1"), "{:?}", r.links);
        // 元を変えると付いて来る
        d.put_col(2, Col::Par(1), "-70");
        let x = x_of(&d, 4);
        assert!((x + 70.0).abs() < 1e-9, "{own}: {x} {}", d.status());
    }
    let mut d = Drive::quiet("biconic pickup of X", open(P5));
    d.put_type(2, "biconic");
    d.put_type(4, "biconic");
    d.act(Act::Ops(vec![json!({
        "op": "add_pickup", "dst": 4, "src": 2, "what": "p1", "scale": 1.0, "offset": 0.0
    })]));
    let (a, b) = (x_of(&d, 2), x_of(&d, 4));
    assert!((a - b).abs() < 1e-9, "{a} {b} {}", d.status());
}

/// 偶数次非球面をバイコーニックに替えると、係数が同じ形の項になって文書に残る
#[test]
fn flow_even_asphere_becomes_xy_terms() {
    let mut d = Drive::quiet("biconic from asphere", open(P5));
    d.put_type(2, "evenasph");
    d.put_col(2, Col::Par(2), "1e-6");
    let n = d.app().c.d.sys.ld_rows[2].semi;
    d.put_type(2, "biconic");
    let b = d.app().c.d.sys.ld_rows[2].bic.clone().unwrap();
    let at = |i, j| b.coef[lensbench_core::biconic::term_index(i, j)] / (1e-6 * n.powi(4));
    let got = [at(4, 0), at(2, 2), at(0, 4)];
    let near = (got.iter().zip([1.0, 2.0, 1.0])).all(|(a, w)| (a - w).abs() < 1e-12);
    assert!(near, "{got:?} {}", d.status());
    assert!(d.xy_face()["asph"].is_null(), "{}", d.xy_face());
}

/// 項を状態の表の行にし、状態ごとに変える
#[test]
fn flow_xy_terms_per_state() {
    let mut d = Drive::quiet("biconic states", open(P6));
    let j = (d.app().c.d.sys.ld_rows.iter())
        .position(|r| r.typ == "STANDARD" && r.r.is_finite())
        .unwrap();
    d.put_type(j, "biconic");
    d.h.state_mut().c.on_ld(Act::ConfigRow {
        j,
        col: Col::Par(6),
    });
    d.settle();
    d.press_role("States", Role::Tab);
    let row = (1..=4)
        .find(|n| d.cell_value(&format!("Row {n} Value")).contains("x2y0"))
        .expect("the row of x2y0");
    d.press(&format!("Row {row} far"));
    d.type_cell("0.002");
    let doc: Value = serde_json::from_str(&d.doc_text()).unwrap();
    let far = doc["states"].as_array().unwrap().iter();
    let far = far
        .clone()
        .find(|s| s["name"] == "far")
        .unwrap()
        .to_string();
    assert!(far.contains(r#""terms":[[2,0,0.002]]"#), "{far}");
    let b = d.app().c.d.sys.ld_rows[j].bic.clone().unwrap();
    assert!(b.coef.is_empty(), "{b:?}");
}

/// 種類を替えると、前の種類だけの値はどの状態からも外れる（標準の面へ戻してまた替えると、項だけが状態に残って形が
/// 変わっていた）。トロイダルの面も、ほかの種類に替えられる
#[test]
fn flow_type_change_leaves_nothing_in_the_states() {
    let mut d = Drive::quiet("biconic back", open(P6));
    let j = (d.app().c.d.sys.ld_rows.iter())
        .position(|r| r.typ == "STANDARD" && r.r.is_finite())
        .unwrap();
    for (kind, col, label) in [("biconic", 6, "x2y0"), ("fringe", 16, "Z5")] {
        d.put_type(j, kind);
        d.h.state_mut().c.on_ld(Act::ConfigRow {
            j,
            col: Col::Par(col),
        });
        d.settle();
        d.press_role("States", Role::Tab);
        let row = (1..=6)
            .find(|n| d.cell_value(&format!("Row {n} Value")).contains(label))
            .expect(label);
        d.press(&format!("Row {row} far"));
        d.type_cell("0.002");
        d.press_role("Lens Data", Role::Tab);
        let states = |d: &Drive| {
            let doc: Value = serde_json::from_str(&d.doc_text()).unwrap();
            doc["states"].to_string()
        };
        assert!(
            states(&d).contains("0.002"),
            "{kind}: {} {}",
            states(&d),
            d.status()
        );
        d.put_type(j, "STANDARD");
        let s = states(&d);
        assert!(
            !s.contains("0.002") && !s.contains("\"xy\"") && !s.contains("zernike"),
            "{kind}: {s}"
        );
        let f = d.xy_face();
        assert!(f["biconic"].is_null() && f["xy"].is_null(), "{kind}: {f}");
    }
    for to in ["STANDARD", "EVENASPH", "biconic"] {
        d.put_type(j, "TOROIDAL");
        d.put_col(j, Col::Par(1), "-70");
        assert_eq!(d.app().c.d.sys.ld_rows[j].typ, "TOROIDAL", "{}", d.status());
        d.put_type(j, to);
        let r = &d.app().c.d.sys.ld_rows[j];
        assert!(
            r.typ != "TOROIDAL" && r.cx == 0.0,
            "{to}: {} {}",
            r.typ,
            d.status()
        );
        d.put_type(j, "STANDARD");
    }
}
