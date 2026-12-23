//! 組合せの書き換えを送る形（[`Edit`]: 文書の操作と見え方）。Web 版の別の窓が元のタブへ送る（[`Msg::Edit`]）。
//! 窓の編集は文書の操作と見え方で当てる（`Core::apply_doc_ops`・`apply_doc_view`）

use super::*;
use lensbench_docedit::gui_view::GuiView;
use lensbench_project::doc_ops::DocOp;

/// 組合せの書き換え: 文書の操作（serve の `doc_edit` と同じ）と、変わった見え方（`gui.view`。状態だけの値の印も）
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Edit {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ops: Vec<DocOp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<GuiView>,
}

impl Edit {
    /// 文書の写し a から b への書き換え。同じか、差にできなければ None
    pub(crate) fn of_marks(
        a: &lensbench_docedit::doc::Doc,
        b: &lensbench_docedit::doc::Doc,
    ) -> Option<Edit> {
        let (p, q) = (&a.project, &b.project);
        let ops = lensbench_project::doc_ops::diff(p, q).ok()?;
        let view = (a.view != b.view).then(|| b.view.clone());
        (!ops.is_empty() || view.is_some()).then_some(Edit { ops, view })
    }

    /// 試験だけ: 文書 a から b への書き換え（[`Edit::of_marks`]）
    #[cfg(test)]
    pub(crate) fn between(
        a: &crate::combo_doc::ComboDoc,
        b: &crate::combo_doc::ComboDoc,
    ) -> Option<Edit> {
        Edit::of_marks(&a.mark_ref(), &b.mark_ref())
    }

    /// 試験だけ: 文書 d に当てる（見え方が無ければ今の見え方を操作に合わせる）。当てられなければ何も変えずに誤り
    #[cfg(test)]
    pub(crate) fn apply(&self, d: &mut crate::combo_doc::ComboDoc) -> Result<(), String> {
        d.apply_ops(&self.ops, self.view.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combo_doc::ComboDoc;

    /// 玉 2 枚の文書
    fn sample() -> ComboDoc {
        let mut d = ComboDoc::default();
        d.put_doc(
            crate::combo::lens_doc(2.5, 2.0, &[5.0, 5.0]),
            &GuiView::default(),
        )
        .unwrap();
        d
    }

    /// 文書 d の写しを f で書き換えた文書
    fn changed(d: &ComboDoc, f: impl FnOnce(&mut ComboDoc)) -> ComboDoc {
        let mut b = ComboDoc::of_mark(d.mark_ref());
        f(&mut b);
        b
    }

    /// 書き換えは文書の操作で、当てると同じ文書になる。JSON を通しても同じ
    #[test]
    fn edit_is_doc_ops_and_reapplies() {
        let a = sample();
        let b = changed(&a, |b| {
            b.edit_truth(|p| {
                p.aperture.value = 7.5;
                p.fields.points[1][1] = 3.0;
                p.wavelengths.push(p.wavelengths[0]);
                p.wavelengths.last_mut().unwrap().um = 0.7;
            });
            let id = b.view().ids()[0].clone();
            let ops = [DocOp::RemoveBlock {
                block: id,
                air: true,
            }];
            b.apply_ops(&ops, None).unwrap();
        });
        let e = Edit::between(&a, &b).expect("changed");
        assert!(!e.ops.is_empty() && e.view.is_none(), "{e:?}");
        let e: Edit = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        let mut c = ComboDoc::of_mark(a.mark_ref());
        e.apply(&mut c).unwrap();
        assert_eq!(c.project_now(), b.project_now());
        assert!(Edit::between(&a, &a).is_none());
    }

    /// 見え方だけの書き換え（ロック）は文書の操作を持たず、当てると見え方が変わる
    #[test]
    fn a_view_only_edit_carries_the_view() {
        let a = sample();
        let id = a.view().ids()[0].clone();
        let b = changed(&a, |b| {
            let mut v = b.gui_view().clone();
            v.set_lock(&id, true, false);
            b.apply_ops(&[], Some(&v)).unwrap();
        });
        let e = Edit::between(&a, &b).expect("changed");
        assert!(e.ops.is_empty(), "{e:?}");
        let mut c = ComboDoc::of_mark(a.mark_ref());
        e.apply(&mut c).unwrap();
        assert!(c.view().locked(0));
    }

    /// 文書に出ない「状態だけの値を使う」の印も運ぶ
    #[test]
    fn the_own_values_mark_travels_with_the_edit() {
        let a = changed(&sample(), |a| {
            let ops = [DocOp::AddState {
                state: "S".into(),
                from: None,
                after: None,
            }];
            a.apply_ops(&ops, None).unwrap();
        });
        let b = changed(&a, |b| {
            let mut v = b.gui_view().clone();
            v.sys_own.insert("S".into());
            b.apply_ops(&[], Some(&v)).unwrap();
        });
        let e = Edit::between(&a, &b).expect("changed");
        let e: Edit = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        let mut c = ComboDoc::of_mark(a.mark_ref());
        e.apply(&mut c).unwrap();
        assert!(c.gui_view().sys_own.contains("S"));
    }

    /// 当てられない操作は誤りで、文書は変えない
    #[test]
    fn an_edit_to_a_missing_block_is_refused() {
        let a = sample();
        let e = Edit {
            ops: vec![DocOp::RemoveBlock {
                block: "nothing".into(),
                air: false,
            }],
            view: None,
        };
        let mut c = ComboDoc::of_mark(a.mark_ref());
        assert!(e.apply(&mut c).is_err());
        assert!(c.is_at(&a.mark_ref()));
    }

    /// 欄の書き換え 1 回（写しとの差 → 当てる → 段の名前）の時間。249 面・16 構成。
    /// 時間は環境で変わるので普段は回さない:
    /// `cargo test --release -p lensbench-gui --lib -- --ignored edit_speed --nocapture`
    #[test]
    #[ignore]
    fn edit_speed() {
        use serde_json::json;
        let airs = vec![5.0; 124];
        let mut v = serde_json::to_value(crate::combo::lens_doc(2.5, 2.0, &airs)).unwrap();
        let mut n = 0;
        for b in v["blocks"].as_array_mut().unwrap() {
            if b["type"] == "air" {
                b["id"] = json!(format!("A{n}"));
                n += 1;
            }
        }
        v["states"] = (1..=16usize)
            .map(|i| json!({"name": format!("C{i}"), "set": {format!("A{}", i * 7): {"t": 3.0 + i as f64}}}))
            .collect();
        let mut doc = ComboDoc::of_json(&v, Path::new(""));
        let n = 20;
        let ms = |x: f64| x * 1e3 / n as f64;
        let set_c2 = |d: &mut ComboDoc, t: f64| {
            d.edit_truth(|p| {
                let s = p.states.iter_mut().find(|s| s.name == "C2").unwrap();
                s.set
                    .insert("A3".into(), json!({ "t": t }).as_object().unwrap().clone());
            })
        };
        let (mut tb, mut ta) = (0.0, 0.0);
        for k in 0..n {
            let d = changed(&doc, |d| set_c2(d, 10.0 + k as f64));
            let t = web_time::Instant::now();
            let e = Edit::between(&doc, &d).unwrap();
            tb += t.elapsed().as_secs_f64();
            let t = web_time::Instant::now();
            e.apply(&mut doc).unwrap();
            ta += t.elapsed().as_secs_f64();
        }
        let mut d = changed(&doc, |d| set_c2(d, 99.0));
        let (pa, pb) = (doc.truth(), d.truth());
        let rows = |p: &lensbench_project::Project| {
            lensbench_docedit::doc_view::DocView::build(p, None, &GuiView::default())
        };
        let (ra, rb) = (rows(&pa), rows(&pb));
        let t = web_time::Instant::now();
        for _ in 0..n {
            let _ = lensbench_docedit::steps::describe_docs(
                [Some(&pa), Some(&pb)],
                [&ra, &rb],
                None,
                &|_, _, _| 1.0,
            );
        }
        println!("describe with docs {:.2} ms", ms(t.elapsed().as_secs_f64()));
        println!(
            "between {:.2} ms, apply {:.2} ms, total {:.2} ms",
            ms(tb),
            ms(ta),
            ms(tb + ta)
        );
    }
}
