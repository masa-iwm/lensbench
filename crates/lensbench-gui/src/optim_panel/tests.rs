//! 最適化のパネルの試験

use super::*;

/// 結果の置き換えたガラス: 面ごとに最後の材料、元に戻すときは最初の材料
#[test]
fn result_glasses_first_and_last() {
    use lensbench_engine::session::views::{GlassChangeView, GlassView};
    let ch = |j: usize, from: &str, to: &str| GlassChangeView {
        surface: j,
        from: from.into(),
        to: to.into(),
        ..Default::default()
    };
    let r = OptimizeView {
        glass: Some(GlassView {
            changes: vec![
                ch(1, "1.6,58", "N-SK16"),
                ch(3, "F2", "N-F2"),
                ch(1, "N-SK16", "N-SK14"),
            ],
            materials: vec![(1, "N-SK14".into()), (3, "N-F2".into())],
            ..Default::default()
        }),
        ..Default::default()
    };
    let one = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
    assert_eq!(
        result_glass_configs(&r, 0),
        vec![
            GlassApply {
                surface: 1,
                per: vec![one("1.6,58", "N-SK14")]
            },
            GlassApply {
                surface: 3,
                per: vec![one("F2", "N-F2")]
            },
        ]
    );
    assert!(result_glass_configs(&OptimizeView::default(), 1).is_empty());
}

/// 構成ごとの置き換え: 構成ごとの最後の材料と、置き換えなかった構成は None。固定の dn・disp は 0 にし、元に戻すときは前の値
#[test]
fn result_glasses_configs_and_resets() {
    use lensbench_engine::session::views::{GlassChangeView, GlassView};
    let r = OptimizeView {
        glass: Some(GlassView {
            changes: vec![
                GlassChangeView {
                    surface: 3,
                    from: "1.7,30".into(),
                    to: "N-F2".into(),
                    configs: Some(vec![2]),
                    ..Default::default()
                },
                GlassChangeView {
                    surface: 6,
                    from: "N-SK16".into(),
                    to: "N-SK14".into(),
                    configs: Some(vec![1, 3]),
                    ..Default::default()
                },
            ],
            materials: vec![(3, "F2".into()), (6, "N-SK14".into())],
            config_materials: vec![(3, vec!["F2".into(), "N-F2".into(), "F2".into()])],
            reset: vec![("6.dn".into(), 0.01)],
            ..Default::default()
        }),
        ..Default::default()
    };
    let one = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
    assert_eq!(
        result_glass_configs(&r, 3),
        vec![
            GlassApply {
                surface: 3,
                per: vec![None, one("1.7,30", "N-F2"), None]
            },
            GlassApply {
                surface: 6,
                per: vec![one("N-SK16", "N-SK14"), None, one("N-SK16", "N-SK14")]
            },
        ]
    );
    assert_eq!(result_resets(&r), vec![("6.dn".to_string(), 0.0)]);
}

/// 状態への置き換えの書き方: 基本の系にも書く・状態だけに書く・前のガラスが分からない状態があるとき
#[test]
fn plan_glass_writes_base_and_states() {
    let s = |x: &str| x.to_string();
    let users = |v: &[(&str, usize)]| v.iter().map(|(n, c)| (s(n), *c)).collect::<Vec<_>>();
    let hits = |v: &[(&str, &str, &str)]| {
        v.iter()
            .map(|(n, a, b)| (s(n), s(a), s(b)))
            .collect::<Vec<_>>()
    };
    // 面の材料に従う状態がどれも同じガラスに: 面の材料だけ（上書きを持つ C はその上書き）
    let p = plan_glass(
        &users(&[("A", 1), ("B", 1)]),
        &hits(&[("A", "X", "Y"), ("B", "X", "Y"), ("C", "Z", "W")]),
        1,
        false,
    );
    assert_eq!(p.base, Some((s("X"), s("Y"))));
    assert_eq!(p.writes, vec![(s("C"), s("W"))]);
    // 違うガラスに: 面は基本の構成の最初の状態 A のガラス、B は上書き
    let u = users(&[("A", 1), ("B", 1)]);
    let h = hits(&[("A", "X", "Y"), ("B", "X", "V")]);
    let p = plan_glass(&u, &h, 1, false);
    assert_eq!(p.base, Some((s("X"), s("Y"))));
    assert_eq!(p.writes, vec![(s("B"), s("V"))]);
    // 状態だけに書く
    let p = plan_glass(&u, &h, 1, true);
    assert_eq!(p.base, None);
    assert_eq!(p.writes, vec![(s("A"), s("Y")), (s("B"), s("V"))]);
    assert!(!p.base_kept);
    // 置き換えなかった状態 D（同じ構成）は前のガラスで上書きして保つ
    let p = plan_glass(
        &users(&[("A", 1), ("D", 1)]),
        &hits(&[("A", "X", "Y")]),
        1,
        false,
    );
    assert_eq!(p.base, Some((s("X"), s("Y"))));
    assert_eq!(p.writes, vec![(s("D"), s("X"))]);
    // 置き換えなかった状態 E が別の構成: 前のガラスが分からないので状態だけ
    let p = plan_glass(
        &users(&[("A", 1), ("B", 2), ("E", 3)]),
        &hits(&[("A", "X", "Y"), ("B", "Z", "V")]),
        1,
        false,
    );
    assert_eq!(p.base, None);
    assert!(p.base_kept);
    assert_eq!(p.writes, vec![(s("A"), s("Y")), (s("B"), s("V"))]);
    // 基本の構成の状態を置き換えなかった: 基本の系はそのまま
    let p = plan_glass(
        &users(&[("A", 1), ("B", 2)]),
        &hits(&[("B", "Z", "V")]),
        1,
        false,
    );
    assert_eq!(p.base, None);
    assert!(!p.base_kept);
    assert_eq!(p.writes, vec![(s("B"), s("V"))]);
}

/// 項の値の列はコメントの行を飛ばした順に当て、回した後に変えた行には出さない
#[test]
fn term_values_skip_comments() {
    let mut c = TermRow::new("comment");
    c.set("text", "image quality");
    let mut q = TermRow::new("paraxial");
    q.set("target", "50");
    let mut p = OptSet::new();
    p.terms = vec![c, q];
    let params = p.params().unwrap();
    let tv = |default: bool, value: f64| TermValue {
        default,
        value0: value,
        value,
        value_kind: "quantity".into(),
        contrib0: 100.0,
        contrib: 100.0,
        rays: None,
    };
    let r = OptimizeView {
        terms: vec![tv(true, 1.0), tv(false, 49.0)],
        ..Default::default()
    };
    assert_eq!(
        term_vals(&p, Some((&r, &params))),
        vec![None, Some((49.0, 100.0))]
    );
    // 回した後に変えた行には出さない
    p.terms[1].weight = "3".into();
    assert_eq!(term_vals(&p, Some((&r, &params))), vec![None, None]);
}
