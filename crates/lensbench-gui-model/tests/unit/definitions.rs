//! 定義（コーティング・実測表・ガラス置換のテンプレート）の決まり（[`lensbench_gui_model::definitions`]）

use lensbench_gui_base::sheet::Sheet;
use lensbench_gui_model::definitions::{
    absorptive, add, auto_width, candidates, curves, kind_of, name_error, nums, read_rows,
    rows_text, set_auto_width, set_reflection, set_rows, shown, with_kind, CurveSheet, DefSel,
    SysTable, KINDS,
};
use lensbench_project::filter::CoatSpec;
use lensbench_project::Project;

/// 文書に無いコーティングの選びは最初の物を出し、選びそのものは変えない（文書が届けばその物に）
#[test]
fn missing_coating_shows_first() {
    let mut p = Project::from_json(
        r#"{"name": "t", "wavelengths": [{"um": 0.55}], "blocks": [],
            "aperture": {"type": "epd", "value": 1.0}}"#,
    )
    .unwrap();
    let sel = DefSel::Coat("B".into());
    assert!(shown(&sel, &p) == DefSel::First);
    let add = |p: &mut Project| add(&mut p.coatings);
    let a = add(&mut p);
    assert!(shown(&sel, &p) == DefSel::Coat(a.clone()));
    let b = add(&mut p);
    assert!(shown(&DefSel::Coat(b.clone()), &p) == DefSel::Coat(b));
    assert!(shown(&DefSel::Tables, &p) == DefSel::Tables);
}

/// 範囲・前の行から足す・2 行は残す・反射も一緒に動く
#[test]
fn curve_sheet() {
    let (mut l, mut t, mut r) = (vec![400.0, 500.0], vec![0.9, 0.8], vec![0.1, 0.2]);
    let mut sh = CurveSheet {
        l: &mut l,
        t: &mut t,
        r: &mut r,
    };
    assert_eq!(sh.cols(), 3);
    assert!(sh.set(0, 1, "1.5").is_err());
    assert!(sh.set(0, 0, "0").is_err());
    sh.add_row("650").unwrap();
    assert_eq!((sh.l[2], sh.t[2], sh.r[2]), (650.0, 0.8, 0.2));
    sh.swap(0);
    assert_eq!((sh.l[0], sh.r[0]), (500.0, 0.2));
    sh.remove(0..=2).unwrap();
    assert_eq!(sh.rows(), 2);
    assert!(sh.remove(0..=0).is_err());
    assert_eq!(sh.rows(), 2);
    assert_eq!(r.len(), 2);
}

#[test]
fn curve_sheet_round_trip() {
    let (mut l, mut t, mut r) = (vec![400.0, 512.5], vec![0.9, 1.0 / 3.0], vec![0.1, 0.2]);
    let sh = CurveSheet {
        l: &mut l,
        t: &mut t,
        r: &mut r,
    };
    let text = lensbench_gui_base::sheet::copy_all(&sh);
    assert!(text.contains(&format!("\t{}\t", 1.0 / 3.0)), "全桁: {text}");
    lensbench_gui_base::sheet::round_trip_check(&sh).unwrap();
}

#[test]
fn candidates_add_registered_coatings() {
    use lensbench_core::usercoating::CoatingSet;
    let mut e = lensbench_core::ext::Ext::default();
    e.add_coating_catalog(
        "T",
        CoatingSet::parse_dat("COAT REG_AR\nM 0.25\nCOAT bp\nM 0.1\n").unwrap(),
    );
    let defined = ["BP".to_string()];
    let v = lensbench_core::ext::with(std::sync::Arc::new(e), || candidates(defined.iter()));
    // 定義した膜が先、同じ名前（大文字小文字は問わない）は 1 つ
    assert_eq!(v, ["BP", "REG_AR"]);
}

/// serve の coatings の tables を一覧に。写すと同じ定義になる
#[test]
fn system_tables_from_serve() {
    let l = SysTable::read(&serde_json::json!([
        { "coat": "A", "origin": "system", "rows": [[0, 0.55, 0.1, 0.1, 0.9, 0.9]], "phase": [[0, 180, 0, 0]] },
        { "coat": "B", "rows": "bad" },
    ]));
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].phase, [[0.0, 180.0, 0.0, 0.0]]);
    assert_eq!(l[0].rows, [[0.0, 0.55, 0.1, 0.1, 0.9, 0.9]]);
    let mut all = std::collections::BTreeMap::new();
    assert_eq!(l[0].copy_label(&all), "Copy");
    all.insert("A".to_string(), l[0].spec());
    assert!(l[0].copied(&all));
    // 行の数を変えると位相は外れ、別の定義になる
    let a = all.get_mut("A").unwrap();
    let mut rows = read_rows(&rows_text(&l[0].rows)).unwrap();
    rows.push([45.0, 0.55, 0.2, 0.1, 0.8, 0.9]);
    set_rows(a, rows);
    assert!(matches!(a, CoatSpec::Table { rows, phase } if rows.len() == 2 && phase.is_empty()));
    assert_eq!(l[0].copy_label(&all), "Overwrite");
}

#[test]
fn kinds_round_trip_and_curves() {
    let mut all = std::collections::BTreeMap::new();
    let n = add(&mut all);
    let mut s = with_kind(&all[&n], "bandpass");
    let CoatSpec::Bandpass { fwhm_nm, .. } = &mut s else {
        panic!("{s:?}")
    };
    *fwhm_nm = 20.0;
    for (k, _) in KINDS {
        let t = with_kind(&s, k);
        assert_eq!(kind_of(&t), *k);
        assert!(t.table().is_ok(), "{k}");
    }
    // 帯域の中心で透過が高く、外で低い。45° では短波長側へずれる
    let c0 = curves(&s).unwrap().lines[0].clone();
    let at = |c: &[[f64; 2]], l: f64| {
        c.iter()
            .min_by(|a, b| (a[0] - l).abs().total_cmp(&(b[0] - l).abs()))
            .unwrap()[1]
    };
    assert!(at(&c0, 550.0) > 0.9);
    assert!(at(&c0, 600.0) < 1e-3);
    let c45 = curves(&s).unwrap().lines[1].clone();
    assert!(at(&c45, 550.0) < at(&c0, 550.0));
    let (lo, hi) = curves(&s).unwrap().range;
    assert!(
        (lo - 490.0 * (0.875f64).sqrt()).abs() < 1e-9 && hi == 610.0,
        "{lo} {hi}"
    );
}

/// 種類ごとの欄: 数は書き換えられ、エッジの幅は自動を外すと出る。反射は 1 − 透過から。名前の重なりは断る
#[test]
fn fields_of_each_kind() {
    let mut all = std::collections::BTreeMap::new();
    let n = add(&mut all);
    let long = all[&n].clone();
    for (k, _) in KINDS {
        let mut s = with_kind(&long, k);
        for n in nums(&s) {
            let v = (n.value)(&mut s).unwrap();
            assert!((n.range.0..=n.range.1).contains(v), "{k} {}", n.name);
        }
        let had = nums(&s).len();
        set_auto_width(&mut s, false);
        let more = usize::from(auto_width(&s).is_some());
        assert_eq!(nums(&s).len(), had + more, "{k}");
        assert_eq!(
            absorptive(&mut s).is_none(),
            matches!(*k, "curve" | "table")
        );
    }
    let mut c = with_kind(&long, "curve");
    set_reflection(&mut c, true);
    assert!(matches!(&c, CoatSpec::Curve { r, .. } if (r[0] - 0.1).abs() < 1e-12));
    let m = add(&mut all);
    assert!(name_error(&all, &n, &m).is_some() && name_error(&all, &n, &n).is_none());
}

/// 定義はプロジェクトの形（`type` と nm の値）で書く
#[test]
fn project_coatings_json() {
    let mut m = std::collections::BTreeMap::new();
    add(&mut m);
    let v = serde_json::to_value(&m).unwrap();
    assert_eq!(v["FILTER1"]["type"], "longpass");
    assert_eq!(v["FILTER1"]["edge_nm"], 550.0);
}
