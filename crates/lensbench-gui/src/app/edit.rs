//! 欄の値の書き換え: 文書（組合せ）を書き換えるウィジェットは組合せの下書きを変え、描いた後に変わった所だけを
//! 書き換え（[`Edit`]: 文書の操作と見え方）として [`Msg::Edit`] に出す（[`stage`]）。当てるのは [`App::update`]

use super::*;
use lensbench_combo::sys_parts::SysParts;
use lensbench_project::doc_ops::DocOp;

/// 組合せの書き換え: 文書の操作（serve の `doc_edit` と同じ）と、変わった見え方（`gui.view`）。同じ窓の欄が出した
/// 書き換えは、前後の組合せ（`local`）だけを持ち、当てるときに前が今の組合せと同じなら後と文書の正の差を操作にして
/// 当てる（[`Core::apply_combo`]）。別の窓へ送るときも操作にする（[`Edit::resolve`]）
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Edit {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ops: Vec<DocOp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<Map<String, Value>>,
    /// 自分の系の値を使うと決めて、まだ値を持たない状態（[`Combo::sys_own`]。文書にも見え方にも出ない）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sys_own: Option<std::collections::BTreeSet<String>>,
    #[serde(skip)]
    pub local: Option<Box<(Combo, Combo)>>,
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
            local: None,
        })
    }

    /// 同じ窓の欄の書き換え: 前 a と後 b（同じなら None）
    pub(crate) fn local(a: Combo, b: Combo) -> Option<Edit> {
        (a != b).then(|| Edit {
            ops: Vec::new(),
            view: None,
            sys_own: None,
            local: Some(Box::new((a, b))),
        })
    }

    /// 操作と見え方の形（同じ窓の書き換えは前後の差から。文書にも見え方にも出ない違いだけなら None）
    pub(crate) fn resolve(&self) -> Option<Edit> {
        match &self.local {
            Some(l) => Edit::between(&l.0, &l.1),
            None => Some(self.clone()),
        }
    }

    /// 組合せに当てる（文書の操作を当てて組合せを作り直し、見え方を戻す）。base は相対パスの基点。
    /// 当てられなければ何も変えずに誤りを返す
    pub(crate) fn apply(&self, c: &mut Combo, base: &Path) -> Result<(), String> {
        if let Some(l) = &self.local {
            if l.0 == *c {
                *c = l.1.clone();
                return Ok(());
            }
            return match self.resolve() {
                Some(e) => e.apply(c, base),
                None => Ok(()),
            };
        }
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

/// 組合せを書き換えるウィジェット f を描く: f が組合せを変えたら、変えた所を [`Msg::Edit`] として msgs に足し、
/// 組合せは描く前に戻す（当てるのは [`App::update`]）
pub(super) fn stage<R>(
    doc: &mut crate::combo_doc::ComboDoc,
    msgs: &mut Vec<Msg>,
    f: impl FnOnce(&mut Combo) -> R,
) -> R {
    let (r, ch) = doc.draft(f);
    push(ch, msgs);
    r
}

/// [`ComboDoc::draft`] の変えた所（前, 後）を [`Msg::Edit`] として msgs に足す
///
/// [`ComboDoc::draft`]: crate::combo_doc::ComboDoc::draft
pub(super) fn push(ch: Option<(Combo, Combo)>, msgs: &mut Vec<Msg>) {
    if let Some((before, after)) = ch {
        msgs.extend(Edit::local(before, after).map(Msg::Edit));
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

    /// 文書にも見え方にも出ない「状態だけの値を使う」の印も運び、同じ画面で重なった書き換えでも落ちない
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
        // 同じ前から 2 つの欄が書き換えた（1 つ目が空気、2 つ目が印）
        let mut gap = a.clone();
        *gap.stop_gap_mut() = 4.0;
        let (e1, e2) = (
            Edit::local(a.clone(), gap).unwrap(),
            Edit::local(a.clone(), b).unwrap(),
        );
        let mut c = a.clone();
        e1.apply(&mut c, Path::new("")).unwrap();
        e2.apply(&mut c, Path::new("")).unwrap();
        assert_eq!(c.stop_gap(), 4.0);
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
            local: None,
        };
        let mut c = a.clone();
        assert!(e.apply(&mut c, Path::new("")).is_err());
        assert_eq!(c, a);
    }

    /// stage: 変えたウィジェットは書き換えを出し、組合せは描く前のまま
    #[test]
    fn stage_turns_widget_changes_into_messages() {
        let mut doc = crate::combo_doc::ComboDoc::new(sample());
        let before = doc.combo().clone();
        let mut msgs = Vec::new();
        let r = stage(&mut doc, &mut msgs, |c| {
            *c.stop_gap_mut() = 4.0;
            7
        });
        assert_eq!(r, 7);
        assert_eq!(*doc.combo(), before);
        let [Msg::Edit(e)] = msgs.as_slice() else {
            panic!("{msgs:?}");
        };
        let mut c = before;
        e.apply(&mut c, Path::new("")).unwrap();
        assert_eq!(c.stop_gap(), 4.0);
        // 変えなければ何も出さない
        let mut msgs = Vec::new();
        stage(&mut doc, &mut msgs, |_| ());
        assert!(msgs.is_empty());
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
            let e = Edit::local(doc.combo().clone(), d).unwrap();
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
