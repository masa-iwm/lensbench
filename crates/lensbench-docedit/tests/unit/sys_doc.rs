//! `lensbench_docedit::sys_doc` の試験: 系の窓が描く文書の写し（`SysDoc`）の読む系の値と、書き換えた文書が期待値
//! （`tests/data/expect/sys_doc.txt`。組合せと同じだったもの）と同じ

use super::expect::{digest, docs, Expect};
use lensbench_docedit::sys_doc::SysDoc;
use lensbench_docedit::sys_parts::{SysHead, SysParts};
use lensbench_docedit::sysset::{FieldPt, StopAt, SysSnap};
use std::collections::BTreeSet;

/// 読む値の要約
fn reads(d: &SysDoc) -> String {
    let mut s = format!(
        "{:?} {:?} {:?} {} {}",
        d.snap(),
        d.settings_summary(),
        d.settings_problems(),
        SysParts::lead_semi(d),
        SysHead::lead_stop(d),
    );
    if SysHead::lead_stop(d) {
        s += &format!(" gap {}", SysHead::stop_gap(d));
    } else {
        s += &format!(" front {:?}", SysHead::front_air(d));
    }
    for n in d.state_list() {
        s += &format!(" {n}: {:?} {:?}", d.state_snap(&n), d.state_project(&n));
    }
    // 絞りの場所: 種類と、要素なら名前
    s += &match SysParts::stop_at(d) {
        StopAt::Pick(i) => format!(" stop {:?}", d.stop_label(i)),
        StopAt::Many(a) => format!(" stops {}", a.len()),
        a => format!(" stop {:?}", std::mem::discriminant(&a)),
    };
    s
}

fn bigger(s: &SysSnap) -> SysSnap {
    let mut s = s.clone();
    s.aperture.value *= 1.5;
    s.fields.push(FieldPt::y(0.25));
    s.waves.reverse();
    s.object_distance = s.object_distance.map(|d| d + 10.0);
    s
}

/// 例題全部とその各状態で、系の値の読みと、系の窓の書き換え（基本の値・状態だけの値の入/切と値・前の絞りの径と
/// 間隔・最初の空気・絞りを要素に・検出器を外す）を当てた文書が期待値と同じ
#[test]
fn sys_doc_gives_the_expected_documents() {
    let mut ex = Expect::new("sys_doc");
    let (mut files, mut states, mut leads, mut fronts) = (0, 0, 0, 0);
    for (f, p) in docs(&["examples/projects"], &[]) {
        files += 1;
        let names: Vec<Option<String>> = std::iter::once(None)
            .chain(p.state_names().into_iter().map(|n| Some(n.to_string())))
            .collect();
        for st in names {
            let d0 = SysDoc::new(&p, st.as_deref(), &BTreeSet::new());
            let at = format!("{f} {st:?}");
            ex.line(format!("{at} reads"), digest(&reads(&d0)));
            let mut edit = |what: &str, e: &dyn Fn(&mut SysDoc)| {
                let mut d = d0.clone();
                e(&mut d);
                ex.line(
                    format!("{at} {what}"),
                    format!("{} {:?}", digest(&d.doc()), d.sys_own()),
                );
            };
            edit("base", &|e| {
                let s = bigger(&e.snap());
                e.set_base_snap(&s);
            });
            if let Some(n) = &st {
                states += 1;
                edit("own on", &|e| {
                    e.set_state_has_sys(n, true);
                    let s = bigger(&e.state_snap(n).unwrap());
                    e.set_state_snap(n, &s);
                });
                edit("own off", &|e| e.set_state_has_sys(n, false));
            }
            if SysHead::lead_stop(&d0) {
                leads += 1;
                edit("lead", &|e| {
                    let (r, t) = (e.stop_semi(), e.stop_gap());
                    e.set_stop_semi(r + 1.0);
                    e.set_stop_gap(t + 2.0);
                });
                edit("stop element", &|e| {
                    e.make_stop_element();
                });
            } else {
                fronts += 1;
                edit("front", &|e| e.set_front_air(Some(3.5)));
                edit("no front", &|e| e.set_front_air(None));
            }
            edit("detector", &|e| e.set_detector(None));
        }
    }
    assert!(
        files >= 20 && states >= 15 && leads >= 10 && fronts >= 20,
        "{files} {states} {leads} {fronts}"
    );
    ex.check();
}

#[test]
fn sys_doc_keeps_unknown_states_out() {
    let (_, p) = docs(&["examples/projects"], &[])
        .into_iter()
        .next()
        .unwrap();
    let own: BTreeSet<String> = ["nope".to_string()].into();
    let d = SysDoc::new(&p, Some("nope"), &own);
    assert!(d.active_state().is_none() && d.sys_own().is_empty());
}

/// 絞りを数えるときの型の下書き（`draft_block`）が、JSON を通す下書き（`block_of`）と同じ（例題・BS の照合の系の
/// 全部の状態の、経路の全部のブロック。面の上書きが開けない誤りも同じ）
#[test]
fn draft_block_matches_block_of() {
    use lensbench_docedit::doc_from::{block_of, draft_block};
    let mut n = 0;
    for (f, p) in docs(
        &["examples/projects", "tests/splitter"],
        &["crates/lensbench-docedit/tests/data/bs_in_group.json"],
    ) {
        let states: Vec<String> = p.state_names().into_iter().map(str::to_string).collect();
        let qs =
            std::iter::once(p.clone()).chain(states.iter().filter_map(|s| p.with_state(s).ok()));
        for q in qs {
            for r in lensbench_project::rows::rows(&q) {
                let want = block_of(&serde_json::to_value(&r.block).unwrap());
                assert_eq!(draft_block(r.block.clone()), want, "{f} {}", r.id);
                n += 1;
            }
        }
    }
    assert!(n > 100, "{n}");
}

/// 同じ視野の点を書き戻しても文書は変わらない（系の設定の欄は描くたびに欄の値を書き戻す。重みを 1 と書いた文書の
/// 重みを落とすと、欄を開いただけで変更になる）
#[test]
fn same_fields_keep_the_written_weights() {
    let (_, mut p) = docs(&["examples/projects"], &[])
        .into_iter()
        .next()
        .unwrap();
    p.fields.points = vec![[0.0, 0.0], [0.0, 1.0]];
    p.fields.weights = vec![1.0, 1.0];
    let mut d = SysDoc::new(&p, None, &BTreeSet::new());
    let before = d.clone();
    let pts = SysParts::fields(&d);
    SysParts::set_fields(&mut d, &pts);
    assert!(d == before, "{:?}", SysParts::sys(&d).fields);
    // 変えたときは今までどおり（重みが全部 1 なら書かない）
    SysParts::set_fields(&mut d, &[FieldPt::y(0.0), FieldPt::y(2.0)]);
    assert!(SysParts::sys(&d).fields.weights.is_empty());
}

/// 状態の系の値を同じ値で書き戻しても、「この状態だけの値を使う」の印は付かない（欄を開いただけで見え方が変わらない）
#[test]
fn same_state_values_leave_the_view_alone() {
    let mut n = 0;
    for (f, p) in docs(&["examples/projects"], &[]) {
        for st in p.states.iter().map(|s| s.name.clone()) {
            let mut d = SysDoc::new(&p, Some(&st), &BTreeSet::new());
            let Some(snap) = d.state_snap(&st) else {
                continue;
            };
            let before = d.clone();
            d.set_state_snap(&st, &snap);
            assert!(d == before, "{f} {st}");
            n += 1;
        }
    }
    assert!(n >= 2, "{n}");
}
