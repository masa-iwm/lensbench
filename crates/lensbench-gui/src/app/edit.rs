//! 組合せの書き換えを送る形（[`Edit`]: 文書の操作と見え方）。Web 版の別の窓が元のタブへ送る（[`Msg::Edit`]）。
//! 窓の欄は組合せの下書きに描き、描いた後すぐ差の操作で当てる（`Core::apply_draft`）

use super::*;
use lensbench_combo::sys_parts::SysParts;
use lensbench_project::doc_ops::DocOp;

/// 組合せの書き換え: 文書の操作（serve の `doc_edit` と同じ）と、変わった見え方（`gui.view`）
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Edit {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ops: Vec<DocOp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<Map<String, Value>>,
    /// 自分の系の値を使うと決めて、まだ値を持たない状態（[`Combo::sys_own`]。文書にも見え方にも出ない）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sys_own: Option<std::collections::BTreeSet<String>>,
}

impl Edit {
    /// a から b への書き換え。同じか、文書にも見え方にも出ない違いだけなら None
    pub(crate) fn between(a: &Combo, b: &Combo) -> Option<Edit> {
        if a == b {
            return None;
        }
        let ops = match (doc_file::doc_of(a), doc_file::doc_of(b)) {
            (Ok(p), Ok(q)) => lensbench_project::doc_ops::diff(&p, &q).ok()?,
            _ => return None,
        };
        let view = doc_file::view_of(b);
        let view = (view != doc_file::view_of(a)).then_some(view);
        let sys_own = (a.sys_own() != b.sys_own()).then(|| b.sys_own().clone());
        (!ops.is_empty() || view.is_some() || sys_own.is_some()).then_some(Edit {
            ops,
            view,
            sys_own,
        })
    }

    /// 組合せに当てる（文書の操作を当てて組合せを作り直し、見え方を戻す）。base は相対パスの基点。
    /// 当てられなければ何も変えずに誤りを返す
    pub(crate) fn apply(&self, c: &mut Combo, base: &Path) -> Result<(), String> {
        let mut next = if self.ops.is_empty() {
            c.clone()
        } else {
            let p = lensbench_project::doc_ops::apply(&doc_file::doc_of(c)?, &self.ops)?;
            let v = serde_json::to_value(&p).map_err(|e| e.to_string())?;
            let mut n = Combo::from_project(&v, base)?;
            doc_file::apply_view(&mut n, Some(&json!({ "view": doc_file::view_of(c) })));
            n
        };
        if let Some(v) = &self.view {
            doc_file::apply_view(&mut next, Some(&json!({ "view": v })));
        }
        next.set_sys_own(self.sys_own.clone().unwrap_or_else(|| c.sys_own().clone()));
        *c = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Combo {
        let mut c = Combo::default();
        c.insert_plane(0);
        c.insert_plane(1);
        c
    }

    /// 書き換えは文書の操作で、当てると同じ文書になる。JSON を通しても同じ
    #[test]
    fn edit_is_doc_ops_and_reapplies() {
        let a = sample();
        let mut b = a.clone();
        b.set_lead_dia(7.5);
        b.sys.fields.points[1][1] = 3.0;
        b.remove_elem(0);
        b.sys.wavelengths.push(crate::sysset::Wave::um(0.7));
        let e = Edit::between(&a, &b).expect("changed");
        assert!(!e.ops.is_empty() && e.view.is_none(), "{e:?}");
        let e: Edit = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        let mut c = a.clone();
        e.apply(&mut c, Path::new("")).unwrap();
        assert_eq!(c.project(), b.project());
        assert!(Edit::between(&a, &a).is_none());
    }

    /// 見え方だけの書き換え（ロック）は文書の操作を持たず、当てると見え方が変わる
    #[test]
    fn a_view_only_edit_carries_the_view() {
        let a = sample();
        let mut b = a.clone();
        b.elem_mut(0).set_locked(true);
        let e = Edit::between(&a, &b).expect("changed");
        assert!(e.ops.is_empty(), "{e:?}");
        let mut c = a.clone();
        e.apply(&mut c, Path::new("")).unwrap();
        assert!(c.elems()[0].locked());
    }

    /// 文書にも見え方にも出ない「状態だけの値を使う」の印も運ぶ
    #[test]
    fn the_own_values_mark_travels_with_the_edit() {
        let mut a = sample();
        a.set_state_names(&["S"]);
        a.freeze_ids();
        let mut b = a.clone();
        b.set_state_has_sys("S", true);
        let e = Edit::between(&a, &b).expect("changed");
        let e: Edit = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        let mut c = a.clone();
        e.apply(&mut c, Path::new("")).unwrap();
        assert!(c.state_has_sys("S"));
    }

    /// 当てられない操作は誤りで、組合せは変えない
    #[test]
    fn an_edit_to_a_missing_block_is_refused() {
        let a = sample();
        let e = Edit {
            ops: vec![DocOp::RemoveBlock {
                block: "nothing".into(),
                air: false,
            }],
            view: None,
            sys_own: None,
        };
        let mut c = a.clone();
        assert!(e.apply(&mut c, Path::new("")).is_err());
        assert_eq!(c, a);
    }

    /// 欄の書き換え 1 回（下書きと比べる → 当てる → 正に当てる）の時間。249 面・16 構成。
    /// 時間は環境で変わるので普段は回さない:
    /// `cargo test --release -p lensbench-gui --lib -- --ignored edit_speed --nocapture`
    #[test]
    #[ignore]
    fn edit_speed() {
        use crate::combo::{ElemKind, Pick};
        let mut c = Combo::default();
        for _ in 0..124 {
            c.push_elem(Pick::new(ElemKind::Plate));
        }
        let names: Vec<String> = (1..=16).map(|i| format!("C{i}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        c.set_state_names(&refs);
        for (i, n) in names.iter().enumerate() {
            c.set_state_air(&[i * 7], n, Some(3.0 + i as f64));
        }
        crate::combo_doc::SKIP_ROUND_TRIP.with(|s| s.set(true));
        let mut doc = crate::combo_doc::ComboDoc::new(c);
        doc.sync();
        let n = 20;
        // 毎フレームの写しと比べ（欄 1 つの stage と sync の比べ）
        let t = web_time::Instant::now();
        for _ in 0..n {
            let b = doc.combo().clone();
            assert!(b == *doc.combo());
        }
        println!(
            "clone+eq {:.3} ms",
            t.elapsed().as_secs_f64() * 1e3 / n as f64
        );
        let t0 = doc_file::doc_of(doc.combo()).unwrap();
        let t = web_time::Instant::now();
        for _ in 0..n {
            let _ = doc_file::doc_of(doc.combo()).unwrap();
        }
        println!(
            "doc_of {:.3} ms",
            t.elapsed().as_secs_f64() * 1e3 / n as f64
        );
        let mut d = doc.combo().clone();
        d.set_state_air(&[3], "C2", Some(10.0));
        let p1 = doc_file::doc_of(&d).unwrap();
        let t = web_time::Instant::now();
        for _ in 0..n {
            let _ = lensbench_project::doc_ops::diff_applied(&t0, &p1).unwrap();
        }
        println!(
            "diff_applied {:.3} ms",
            t.elapsed().as_secs_f64() * 1e3 / n as f64
        );
        let t = web_time::Instant::now();
        for _ in 0..n {
            let mut x = d.clone();
            x.freeze_ids();
            x.follow_base_edits(&t0);
        }
        println!(
            "freeze+follow {:.3} ms",
            t.elapsed().as_secs_f64() * 1e3 / n as f64
        );
        let (mut tb, mut ta, mut ts) = (0.0, 0.0, 0.0);
        for k in 0..n {
            let mut d = doc.combo().clone();
            d.set_state_air(&[3], "C2", Some(10.0 + k as f64));
            let t = web_time::Instant::now();
            let e = Edit::between(doc.combo(), &d).unwrap();
            tb += t.elapsed().as_secs_f64();
            let t = web_time::Instant::now();
            e.apply(doc.combo_mut(), Path::new("")).unwrap();
            ta += t.elapsed().as_secs_f64();
            let t = web_time::Instant::now();
            doc.sync();
            ts += t.elapsed().as_secs_f64();
        }
        let ms = |x: f64| x * 1e3 / n as f64;
        let mut d = doc.combo().clone();
        d.set_state_air(&[3], "C2", Some(99.0));
        let t = web_time::Instant::now();
        for _ in 0..n {
            let _ = super::super::history::hist_names::describe(doc.combo(), &d, None);
        }
        println!("describe {:.2} ms", ms(t.elapsed().as_secs_f64()));
        let (pa, pb) = (
            doc_file::doc_of(doc.combo()).unwrap(),
            doc_file::doc_of(&d).unwrap(),
        );
        let t = web_time::Instant::now();
        for _ in 0..n {
            let _ = super::super::history::hist_names::describe_docs(
                doc.combo(),
                &d,
                [Some(&pa), Some(&pb)],
                None,
            );
        }
        println!("describe with docs {:.2} ms", ms(t.elapsed().as_secs_f64()));
        println!(
            "between {:.2} ms, apply {:.2} ms, sync {:.2} ms, total {:.2} ms",
            ms(tb),
            ms(ta),
            ms(ts),
            ms(tb + ta + ts)
        );
    }
}
