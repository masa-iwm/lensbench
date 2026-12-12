//! `lensbench_combo::sys_doc` の試験: 系の窓が描く文書の写し（`SysDoc`）は、組合せと同じ系の値を読み、同じ書き換えで
//! 同じ文書になる

use lensbench_combo::combo::Combo;
use lensbench_combo::sys_doc::SysDoc;
use lensbench_combo::sys_parts::{SysHead, SysParts};
use lensbench_combo::sysset::{FieldPt, StopAt, SysSnap};
use std::collections::BTreeSet;

fn examples() -> Vec<(String, Combo)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    files
        .into_iter()
        .filter_map(|f| {
            let v: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
            let mut c = Combo::from_project(&v, &dir).ok()?;
            c.freeze_ids();
            c.to_project().ok()?;
            Some((f.file_stem()?.to_string_lossy().into_owned(), c))
        })
        .collect()
}

/// 組合せ c と、その文書から作った写し（今の状態・この状態だけの値も同じ）
fn pair(c: &Combo) -> SysDoc {
    SysDoc::new(&c.to_project().unwrap(), c.active_state(), c.sys_own())
}

fn doc(c: &Combo) -> serde_json::Value {
    serde_json::to_value(c.to_project().unwrap()).unwrap()
}

fn same_reads(at: &str, c: &Combo, d: &SysDoc) {
    assert_eq!(d.snap(), c.snap(), "{at}");
    assert_eq!(d.settings_summary(), c.settings_summary(), "{at}");
    assert_eq!(d.settings_problems(), c.settings_problems(), "{at}");
    assert_eq!(SysParts::lead_semi(d), SysParts::lead_semi(c), "{at}");
    assert_eq!(SysHead::lead_stop(d), SysHead::lead_stop(c), "{at}");
    // 前の絞りが無いとき組合せは見えない間隔を覚えている（文書に出ない）ので比べない
    if SysHead::lead_stop(c) {
        assert_eq!(SysHead::stop_gap(d), SysHead::stop_gap(c), "{at}");
    } else {
        assert_eq!(SysHead::front_air(d), SysHead::front_air(c), "{at}");
    }
    for n in c.state_list() {
        assert_eq!(d.state_snap(&n), c.state_snap(&n), "{at} {n}");
        assert_eq!(d.state_project(&n), c.state_project(&n), "{at} {n}");
    }
    // 絞りの場所: 種類と、要素なら名前（番号は数え方が違う: 組合せは木の順、写しは経路の行の順）
    match (SysParts::stop_at(d), SysParts::stop_at(c)) {
        (StopAt::Pick(i), StopAt::Pick(k)) => assert_eq!(d.stop_label(i), c.stop_label(k), "{at}"),
        (StopAt::Many(a), StopAt::Many(b)) => assert_eq!(a.len(), b.len(), "{at}"),
        (a, b) => assert_eq!(
            std::mem::discriminant(&a),
            std::mem::discriminant(&b),
            "{at}: {a:?} {b:?}"
        ),
    }
}

/// 系の窓の書き換え（e に当てる本体）を組合せと写しの両方に当て、同じ文書になる
macro_rules! same_edit {
    ($at:expr, $c:expr, |$e:ident| $body:expr) => {{
        let (mut a, mut b) = ($c.clone(), pair(&$c));
        {
            let $e = &mut a;
            $body;
        }
        {
            let $e = &mut b;
            $body;
        }
        let want = doc(&a);
        let got = serde_json::to_value(b.doc()).unwrap();
        assert_eq!(got, want, "{}", $at);
        assert_eq!(b.sys_own(), a.sys_own(), "{}", $at);
    }};
}

fn bigger(s: &SysSnap) -> SysSnap {
    let mut s = s.clone();
    s.aperture.value *= 1.5;
    s.fields.push(FieldPt::y(0.25));
    s.waves.reverse();
    s.object_distance = s.object_distance.map(|d| d + 10.0);
    s
}

/// 例題全部とその各状態で、系の値の読みが組合せと同じ。系の窓の書き換え（基本の値・状態だけの値の入/切と値・前の
/// 絞りの径と間隔・最初の空気・絞りを要素に・検出器を外す）を当てると、組合せと同じ文書になる
#[test]
fn sys_doc_matches_the_combination() {
    let (mut files, mut states, mut leads, mut fronts) = (0, 0, 0, 0);
    for (f, c0) in examples() {
        files += 1;
        let names: Vec<Option<String>> = std::iter::once(None)
            .chain(c0.state_list().into_iter().map(Some))
            .collect();
        for st in names {
            let mut c = c0.clone();
            c.state = st.clone();
            let at = format!("{f} {st:?}");
            same_reads(&at, &c, &pair(&c));
            same_edit!(format!("{at} base"), c, |e| {
                let s = bigger(&e.snap());
                e.set_base_snap(&s);
            });
            if let Some(n) = &st {
                states += 1;
                same_edit!(format!("{at} own on"), c, |e| {
                    e.set_state_has_sys(n, true);
                    let s = bigger(&e.state_snap(n).unwrap());
                    e.set_state_snap(n, &s);
                });
                same_edit!(format!("{at} own off"), c, |e| e
                    .set_state_has_sys(n, false));
            }
            if SysHead::lead_stop(&c) {
                leads += 1;
                same_edit!(format!("{at} lead"), c, |e| {
                    let (r, t) = (e.stop_semi(), e.stop_gap());
                    e.set_stop_semi(r + 1.0);
                    e.set_stop_gap(t + 2.0);
                });
                same_edit!(format!("{at} stop element"), c, |e| {
                    e.make_stop_element();
                });
            } else {
                fronts += 1;
                same_edit!(format!("{at} front"), c, |e| e.set_front_air(Some(3.5)));
                same_edit!(format!("{at} no front"), c, |e| e.set_front_air(None));
            }
            same_edit!(format!("{at} detector"), c, |e| e.set_detector(None));
        }
    }
    assert!(
        files >= 20 && states >= 15 && leads >= 10 && fronts >= 20,
        "{files} {states} {leads} {fronts}"
    );
}

#[test]
fn sys_doc_keeps_unknown_states_out() {
    let (_, c) = examples().into_iter().next().unwrap();
    let own: BTreeSet<String> = ["nope".to_string()].into();
    let d = SysDoc::new(&c.to_project().unwrap(), Some("nope"), &own);
    assert!(d.active_state().is_none() && d.sys_own().is_empty());
}
