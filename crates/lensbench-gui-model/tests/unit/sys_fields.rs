//! 右の設定のシステムの欄（開口・視野・波長・環境・検出器）の試験

use lensbench_core::projection::Projection;
use lensbench_core::pupil::Apodization;
use lensbench_core::system::ApertureKind;
use lensbench_docedit::sys_doc::SysDoc;
use lensbench_docedit::sys_parts::{SysHead, SysParts};
use lensbench_docedit::sysset::{Choice, FieldKind, FieldPt, Wave};
use lensbench_gui_base::sheet::{copy_all, paste_plan, Sheet};
use lensbench_gui_model::fields::{Kind, Row};
use lensbench_gui_model::sys_fields::*;
use serde_json::{json, Map, Value};

fn blank() -> SysForm {
    SysForm::of_combo(&SysDoc::blank())
}

/// 見本の文書の系の値
fn sample(name: &str) -> SysDoc {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let t = std::fs::read_to_string(root.join(name)).unwrap();
    let v: Value = serde_json::from_str(&t).unwrap();
    let p = lensbench_docedit::doc_open::open(&v, &root).unwrap();
    SysDoc::new(&p, None, &Default::default())
}

fn names(rows: &[Row<SysForm>]) -> Vec<String> {
    rows.iter().map(|r| r.full_name().to_string()).collect()
}

/// 欄 r に k 番目を選ぶ
fn pick(f: &mut SysForm, r: Row<SysForm>, k: usize) {
    let Kind::Pick { all, get, set } = r.kind else {
        panic!("{}", r.name)
    };
    assert!(k < all.len());
    set(f, r.i, k);
    assert_eq!(get(f, r.i), Some(k), "{}", r.name);
}

/// 描く前に写して書き戻しても、文書の値は変わらない
#[test]
fn the_form_writes_back_what_it_read() {
    for name in [
        "P1_tilted.json",
        "P6_states_focus_group.json",
        "P16_twyman_green.json",
        "P27_power_budget.json",
    ] {
        let mut d = sample(name);
        let was = d.doc();
        SysForm::of_combo(&d).apply_to(&mut d);
        assert!(d.doc() == was, "{name}");
    }
}

/// 開口の種類で出す欄が決まる。種類を変えても入射瞳径と前の絞りの径は引き継ぎ、値のある種類は初めの値から
#[test]
fn aperture_fields_follow_the_kind() {
    let mut f = blank();
    pick(&mut f, aperture_kind(), 0);
    f.epd = 8.0;
    assert_eq!(names(&aperture_rows(&f, true)), ["Aperture value"]);
    pick(&mut f, aperture_kind(), 1);
    assert_eq!(
        (f.aperture, f.ap_value, f.epd),
        (ApertureKind::FNum, 5.0, 8.0)
    );
    assert_eq!(
        names(&aperture_rows(&f, true)),
        ["Aperture value", "Stop diameter (drawing only)"]
    );
    assert_eq!(names(&aperture_rows(&f, false)), ["Aperture value"]);
    f.ap_value = 2.8;
    pick(&mut f, aperture_kind(), 1);
    assert_eq!(f.ap_value, 2.8);
    let float = ApertureKind::ALL
        .iter()
        .position(|k| *k == ApertureKind::Float)
        .unwrap();
    pick(&mut f, aperture_kind(), float);
    assert_eq!(names(&aperture_rows(&f, true)), ["Stop diameter"]);
    assert!(aperture_rows(&f, false).is_empty());
    // 前の絞りの要素へ書き戻す
    let mut d = sample("P1_tilted.json");
    f.epd = 9.0;
    f.apply_to(&mut d);
    assert_eq!((d.sys().aperture.value, d.stop_semi()), (0.0, 4.5));
}

/// アポダイゼーションの係数の欄はガウスだけに出る。ガウスに変えると縁が 1/e² の係数 1 から、選び直しても係数は残り、
/// 文書の値になる
#[test]
fn the_apodization_factor_is_for_the_gaussian() {
    let mut f = blank();
    assert!(apodization_factor(&f).is_none());
    pick(&mut f, apodization_kind(), 1);
    assert_eq!(f.apodization, Apodization::Gaussian(1.0));
    let Kind::Num(n) = apodization_factor(&f).unwrap().kind else {
        panic!("not a number");
    };
    (n.set)(&mut f, 0, 2.5);
    pick(&mut f, apodization_kind(), 1);
    assert_eq!((n.get)(&f, 0), 2.5);
    let mut d = sample("P1_tilted.json");
    let mut g = SysForm::of_combo(&d);
    g.apodization = Apodization::Gaussian(2.5);
    g.apply_to(&mut d);
    assert_eq!(d.sys().apodization, Apodization::Gaussian(2.5));
    pick(&mut g, apodization_kind(), 2);
    assert!(apodization_factor(&g).is_none());
    g.apply_to(&mut d);
    assert_eq!(d.sys().apodization, Apodization::CosineCubed);
}

/// どの欄も、書いた値を読み返す
#[test]
fn every_field_reads_back_what_it_writes() {
    let mut f = blank();
    for r in [
        aiming(),
        apodization_kind(),
        afocal(),
        field_kind(&f),
        field_norm(),
    ] {
        let Kind::Pick { all, .. } = &r.kind else {
            panic!("{}", r.name)
        };
        for k in 0..all.len() {
            pick(&mut f, r.clone(), k);
        }
    }
    pick(&mut f, afocal(), 0);
    assert!(f.afocal.is_none());
    let rows = [telecentric(), vig_interp()].into_iter();
    for r in rows
        .chain(clips())
        .chain(env_rows().into_iter().map(|x| x.1))
    {
        match r.kind {
            Kind::Num(n) => {
                (n.set)(&mut f, r.i, 0.5);
                assert_eq!((n.get)(&f, r.i), 0.5, "{}", r.name);
            }
            Kind::Check { get, set } => {
                let was = get(&f, r.i);
                set(&mut f, r.i, !was);
                assert_eq!(get(&f, r.i), !was, "{}", r.name);
            }
            _ => panic!("{}", r.name),
        }
    }
}

/// 条件で定める視野だけ、条件と面の欄が出る。面での位置なら面は 1 つ
#[test]
fn solve_fields_follow_the_condition() {
    let mut f = blank();
    f.field_kind = FieldKind::Angle;
    assert!(solve_rows(&f).is_empty());
    f.field_kind = FieldKind::Solve;
    assert_eq!(names(&solve_rows(&f)), ["Condition", "Surface"]);
    let cond = solve_rows(&f).remove(0);
    pick(&mut f, cond, 1);
    let rows = solve_rows(&f);
    assert_eq!(names(&rows), ["Condition", "Surface 1", "Surface 2"]);
    for (r, t) in rows.iter().skip(1).zip(["L1:1", "image"]) {
        let Kind::Word { set, .. } = r.kind else {
            panic!("{}", r.name)
        };
        set(&mut f, r.i, t.into());
    }
    assert_eq!((&*f.field_solve.s1, &*f.field_solve.s2), ("L1:1", "image"));
}

/// 波長の組は、3 つなら真ん中が主波長
#[test]
fn presets_set_the_primary_wave() {
    let mut f = blank();
    f.primary = 3;
    for (name, set) in PRESETS {
        use_preset(&mut f, set);
        let mid = if set.len() == 3 { 2 } else { 1 };
        assert_eq!((f.waves.len(), f.primary), (set.len(), mid), "{name}");
    }
}

/// ガラスカタログの名前は大文字と小文字を分けない。候補がまだ無ければ、無いとは言わない
#[test]
fn glass_catalogs_are_compared_without_case() {
    let of = |v: &[&str]| -> Vec<String> { v.iter().map(|s| s.to_string()).collect() };
    let known = of(&["SCHOTT", "OHARA"]);
    assert!(!glass_missing("schott", &known) && glass_missing("HOYA", &known));
    assert!(!glass_missing("HOYA", &[]));
    assert_eq!(glass_rest(&of(&["Schott"]), &known), ["OHARA"]);
}

/// 検出器: 欄に出さないセンサの参照は、読んだ項目に残す
#[test]
fn a_catalog_sensor_is_kept() {
    let map = |v: Value| -> Map<String, Value> { v.as_object().cloned().unwrap() };
    let was = map(json!({"sensor": {"catalog": {"vendor": "V", "part": "P"}}, "exposure_s": 1}));
    let own = map(json!({"sensor": {"bits": 8}}));
    assert!(sensor_is_ref(&was) && !sensor_is_ref(&own));
    let mut new = map(json!({"exposure_s": 2}));
    keep_sensor(&was, &mut new);
    assert_eq!(new["sensor"], was["sensor"]);
    let mut new = Map::new();
    keep_sensor(&own, &mut new);
    assert!(new.is_empty());
    let specs = camera_specs();
    assert!(specs.iter().any(|s| s["name"] == "exposure_target_e"));
}

/// カメラに合わせる: マウントの面は空気と検出器のほかの要素。することが無ければ頼まない
#[test]
fn camera_fit_asks_only_for_something() {
    let d = sample("P27_power_budget.json");
    let ids = mount_ids(&d);
    let own = &d.detector().unwrap().id;
    assert!(!ids.is_empty() && !ids.contains(own) && !ids.iter().any(String::is_empty));
    assert_eq!(fit_params(false, None, false), None);
    // 前に足した板を外す
    assert_eq!(
        fit_params(false, None, true),
        Some(json!({"window": false}))
    );
    assert_eq!(fit_params(true, None, false), Some(json!({"window": true})));
    let m = fit_params(false, Some("L1"), false);
    assert_eq!(m, Some(json!({"window": false, "mount": "L1"})));
    let checks = [
        json!({"fit": "waves", "ok": false, "note": "a"}),
        json!({"fit": "waves", "ok": true, "note": "b"}),
        json!({"fit": "camera", "ok": false, "note": "c"}),
    ];
    assert_eq!(fit_problems(&checks, "waves"), ["a"]);
    assert_eq!(notes_of(&json!({"notes": ["x"]})), ["x"]);
}

/// 視野: 書いた値・誤り・前の行から足す・全部消しても 1 行残す
#[test]
fn field_sheet() {
    let mut v = vec![FieldPt::y(0.0), FieldPt::y(5.0)];
    let mut from = vec![Some(0), Some(1)];
    let mut sh = FieldSheet {
        fields: &mut v,
        from: &mut from,
        vig: true,
        unit: "°",
    };
    assert_eq!(sh.cols(), 8);
    assert_eq!(sh.header(0, None), "x [°]");
    sh.set(1, 0, "2").unwrap();
    assert!(sh.set(1, 2, "-1").is_err());
    assert!(sh.set(1, 1, "a").is_err());
    sh.set(1, 7, "0.5").unwrap();
    sh.add_row("3").unwrap();
    assert_eq!((sh.fields[2].x, sh.fields[2].y), (3.0, 6.0));
    assert!(sh.add_row("x").is_err());
    assert_eq!(sh.rows(), 3);
    sh.remove(0..=2).unwrap();
    assert_eq!(sh.rows(), 1);
    assert_eq!(v[0], FieldPt::y(0.0));
    // 残った行は、開いたときの 1 行目
    assert_eq!(from, [Some(0)]);
}

/// 波長: 範囲・主波長は 1 つで、挿入・入れ替え・削除に付いていく
#[test]
fn wave_sheet() {
    let mut f = SysForm::of_combo(&SysDoc::blank());
    f.waves = [0.48, 0.55, 0.65].map(Wave::um).to_vec();
    f.primary = 2;
    let mut sh = WaveSheet { f: &mut f };
    assert!(sh.set(0, 0, "40").is_err());
    assert!(sh.set(0, 0, "").is_err());
    sh.set(2, 2, "true").unwrap();
    assert_eq!(sh.f.primary, 3);
    sh.set(2, 2, "false").unwrap();
    assert_eq!(sh.f.primary, 3);
    sh.insert(0);
    assert_eq!(sh.f.primary, 4);
    sh.swap(2);
    assert_eq!(sh.f.primary, 3);
    sh.remove(0..=0).unwrap();
    assert_eq!(sh.f.primary, 2);
    assert_eq!(sh.f.waves[1].um, 0.65);
    sh.remove(1..=1).unwrap();
    assert_eq!(sh.f.primary, 2);
    sh.remove(0..=1).unwrap();
    assert_eq!((sh.rows(), sh.f.primary), (1, 1));
}

/// 表の行を足す・消す・入れ替えると、同じ値の行があっても、文書の操作にどの行が動いたかを書く。今の状態が自分の波長を
/// 持つなら、その状態の行の動き
#[test]
fn the_sheets_tell_which_rows_moved() {
    use lensbench_docedit::doc::Doc;
    use lensbench_docedit::gui_view::GuiView;
    use lensbench_project::doc_ops::DocOp;
    use lensbench_project::row_refs::{RowList, RowMove};
    let mut a = sample("P6_states_focus_group.json").doc();
    a.wavelengths[1].um = a.wavelengths[0].um;
    // 行の動きと、操作を当てた文書
    let moved = |a: &lensbench_project::Project, state: Option<&str>, f: &dyn Fn(&mut SysForm)| {
        let view = GuiView {
            state: state.map(str::to_string),
            ..Default::default()
        };
        let d = Doc::new(a.clone(), &view).unwrap();
        let edit = |d: &mut SysDoc| {
            let mut form = SysForm::of_combo(d);
            f(&mut form);
            form.apply_to(d);
        };
        let ops = d.sys_change(edit).unwrap();
        let p = d.apply(&ops).unwrap().project;
        let rows = |o: DocOp| match o {
            DocOp::SetProject { rows, .. } | DocOp::SetState { rows, .. } => rows,
            _ => None,
        };
        let rows: Vec<RowMove> = ops.into_iter().filter_map(rows).flatten().collect();
        (rows, p)
    };
    let mv = |list, state: Option<&str>, map: &[Option<usize>]| RowMove {
        list,
        state: state.map(str::to_string),
        map: map.to_vec(),
    };
    let cut = |f: &mut SysForm| WaveSheet { f }.remove(0..=0).unwrap();
    let want = [mv(RowList::Wavelengths, None, &[None, Some(0), Some(1)])];
    let (got, p) = moved(&a, None, &cut);
    assert_eq!((got, p.wavelengths.len(), p.primary), (want.to_vec(), 2, 1));
    let swap = |f: &mut SysForm| assert!(WaveSheet { f }.swap(0));
    let want = [mv(RowList::Wavelengths, None, &[Some(1), Some(0), Some(2)])];
    let (got, p) = moved(&a, None, &swap);
    assert_eq!((got, p.wavelengths.len(), p.primary), (want.to_vec(), 3, 1));
    let own = serde_json::to_value(&a.wavelengths).unwrap();
    a.states[1].system.insert("wavelengths".into(), own);
    let want = [mv(
        RowList::Wavelengths,
        Some("near"),
        &[None, Some(0), Some(1)],
    )];
    let (got, p) = moved(&a, Some("near"), &cut);
    assert_eq!((got, p.wavelengths.len()), (want.to_vec(), 3));
    let own = &p.states[1].system["wavelengths"];
    assert_eq!(own.as_array().unwrap().len(), 2);
}

/// 視野と波長の表まるごとを見出しつきで写して貼り戻すと何も書かない（全桁）。表計算で変えた値だけ書く
#[test]
fn copy_paste_back_keeps_values() {
    let mut v = vec![FieldPt::y(0.0), FieldPt::y(1.0 / 3.0)];
    let mut from = vec![Some(0), Some(1)];
    let sh = FieldSheet {
        fields: &mut v,
        from: &mut from,
        vig: true,
        unit: "°",
    };
    let t = copy_all(&sh);
    assert!(t.contains(&format!("{}", 1.0 / 3.0)), "{t}");
    let p = paste_plan(&sh, &t, (0, 0), None);
    assert_eq!((p.writes.len(), p.problems.len()), (0, 0), "{p:?}");
    let mut f = SysForm::of_combo(&SysDoc::blank());
    f.waves = [0.4861327, 0.5875618, 0.6562725].map(Wave::um).to_vec();
    f.primary = 2;
    let sh = WaveSheet { f: &mut f };
    let t = copy_all(&sh);
    assert!(t.contains("0.4861327\t"), "{t}");
    let p = paste_plan(&sh, &t, (0, 0), None);
    assert_eq!((p.writes.len(), p.problems.len()), (0, 0), "{p:?}");
    // 表計算は true を TRUE に変える: 同じ値と見る。変えた主波長だけ書く
    let up = t.replace("true", "TRUE").replacen("false", "TRUE", 1);
    let p = paste_plan(&sh, &up, (0, 0), None);
    assert_eq!(p.writes, vec![(0, 2, "true".to_string())], "{p:?}");
}

/// 表計算で行を消した見出しつきの視野・波長の表は貼らない（直す前は次の行の値が上の行に入った）。行を足した表は足す
#[test]
fn a_shorter_table_is_not_pasted() {
    let mut v = [0.0, 7.0, 10.0].map(FieldPt::y).to_vec();
    let mut from = vec![Some(0); v.len()];
    let sh = FieldSheet {
        from: &mut from,
        fields: &mut v,
        vig: false,
        unit: "°",
    };
    let t = copy_all(&sh);
    let cut: Vec<&str> = t
        .lines()
        .enumerate()
        .filter(|l| l.0 != 2)
        .map(|l| l.1)
        .collect();
    let p = paste_plan(&sh, &cut.join("\r\n"), (0, 0), None);
    assert!(p.writes.is_empty() && p.refused.is_some(), "{p:?}");
    let p = paste_plan(&sh, &format!("{t}\n0\t14\t1"), (0, 0), None);
    assert_eq!((p.refused, p.writes.len()), (None, 3));
    let mut f = SysForm::of_combo(&SysDoc::blank());
    f.waves = [0.4861327, 0.5875618, 0.6562725].map(Wave::um).to_vec();
    let sh = WaveSheet { f: &mut f };
    let text = format!("{}\r\n1\r\n2\r\n1\r\n", sh.col_name(1));
    let p = paste_plan(&sh, &text, (0, 0), None);
    assert_eq!(p.writes, vec![(1, 1, "2".to_string())], "{p:?}");
}

/// 種類を変えた後の換算
fn change_field_kind(f: &mut SysForm, was: FieldKind, by: &KindValues) -> Option<FieldNote> {
    let mut old = f.clone();
    old.field_kind = was;
    follow_fields(f, &old, by, &[])
}

/// 視野の種類を変えたら、点の値を同じ近軸主光線の値に換算する。換算できないときは数を残し、そう書く
#[test]
fn field_values_follow_the_field_type() {
    // 物体まで 100 mm、入射瞳は面 1 から 20 mm、近軸の倍率 −0.5
    let finite = json!({"heights_per_slope": {"object": -120.0, "image": 60.0}});
    let by = &KindValues::of(&finite);
    let form = |k: FieldKind, l: &[[f64; 2]]| {
        let mut f = blank();
        f.field_kind = k;
        f.fields = l.iter().map(|p| FieldPt::xyw(p[0], p[1], 2.0)).collect();
        f
    };
    let turn = |f: &mut SysForm, k: FieldKind, by: &KindValues| {
        let was = std::mem::replace(&mut f.field_kind, k);
        change_field_kind(f, was, by)
    };
    let xy = |f: &SysForm| f.fields.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>();
    use FieldKind::*;
    let first = [[0.0, 0.0], [0.0, 0.5], [-3.0, 0.0]];
    let mut f = form(ObjectHeight, &first);
    let note = turn(&mut f, Angle, by).unwrap();
    // −atan(0.5/120) と atan(3/120)
    assert_eq!(xy(&f), [[0.0, 0.0], [0.0, -0.238731], [1.4321, 0.0]]);
    assert!(f.fields.iter().all(|p| p.w == 2.0));
    assert!(
        note.shown(&f).unwrap().contains("-3 mm → 1.43°"),
        "{note:?}"
    );
    assert!(turn(&mut f, ObjectHeight, by).is_some());
    assert_eq!(xy(&f), first);
    // 文は、点か種類をさらに変えたら出さない
    assert!(note.shown(&f).is_none());
    turn(&mut f, ParaxialImageHeight, by).unwrap();
    assert_eq!(xy(&f), [[0.0, 0.0], [0.0, -0.25], [1.5, 0.0]]);

    // 換算できない: 条件で定める視野、無限遠の系の物体高、組んだ系が無い、90° 以上、実光線の値が分からない実像高
    let far = &KindValues::of(&json!({"heights_per_slope": {"object": null, "image": 50.0}}));
    for (from, to, by, y) in [
        (Angle, Solve, by, 5.0),
        (Angle, ObjectHeight, far, 5.0),
        (ObjectHeight, Angle, &KindValues::default(), 5.0),
        (Angle, ParaxialImageHeight, far, 95.0),
        (Angle, RealImageHeight, far, 5.0),
        (ParaxialImageHeight, RealImageHeight, far, 5.0),
    ] {
        let mut f = form(from, &[[0.0, y]]);
        let note = turn(&mut f, to, by).unwrap();
        assert_eq!(xy(&f), [[0.0, y]]);
        assert!(note.shown(&f).unwrap().contains("not converted"));
    }
    // 物体側テレセントリックでは角度と高さが対応しない（直す前は 1 mm が 0° に近い値になった）。高さどうしは換算する
    let mut f = form(ObjectHeight, &[[0.0, 1.0]]);
    f.telecentric = true;
    let note = turn(&mut f, Angle, by).unwrap();
    assert_eq!(xy(&f), [[0.0, 1.0]]);
    assert!(note.shown(&f).unwrap().contains("not converted"));
    let mut f = form(ObjectHeight, &[[0.0, 1.0]]);
    f.telecentric = true;
    turn(&mut f, ParaxialImageHeight, by).unwrap();
    assert_eq!(xy(&f), [[0.0, -0.5]]);
    // 軸上だけなら何も言わない
    let mut f = form(ObjectHeight, &[[0.0, 0.0]]);
    assert!(turn(&mut f, Angle, &KindValues::default()).is_none());
}

/// 実像高は、組んである系の視野ごとの実光線の値で換算し、丸めた値からでも元の数に戻る（直す前は近軸の倍率で換算し、魚眼の
/// 89° が届かない 390 mm になった）。実光線の主光線が無い視野があれば、数を残してその番号を書く
#[test]
fn real_image_heights_come_from_the_real_chief_rays() {
    use FieldKind::*;
    let row = |a: f64, p: Option<f64>, r: Option<f64>| {
        json!({"angle": [0.0, a], "object_height": null, "paraxial_image_height": p.map(|p| [0.0, p]),
            "real_image_height": r.map(|r| [2e-17, r]), "solve": null})
    };
    let info = |l: &[Value]| {
        KindValues::of(
            &json!({"heights_per_slope": {"object": null, "image": 6.816}, "field_values": l}),
        )
    };
    let by = info(&[
        row(0.0, Some(0.0), Some(0.0)),
        row(62.3, Some(12.983_312), Some(7.412_628_335)),
        row(95.0, None, Some(11.156_061_16)),
    ]);
    let mut f = blank();
    f.fields = [0.0, 62.3, 95.0]
        .map(|y| FieldPt::xyw(0.0, y, 1.0))
        .to_vec();
    let y = |f: &SysForm| f.fields.iter().map(|p| p.y).collect::<Vec<_>>();
    f.field_kind = RealImageHeight;
    let note = change_field_kind(&mut f, Angle, &by).unwrap();
    assert_eq!(y(&f), [0.0, 7.41263, 11.1561]);
    assert!(f.fields.iter().all(|p| p.x == 0.0));
    assert!(
        note.shown(&f).unwrap().contains("95° → 11.2 mm"),
        "{note:?}"
    );
    f.field_kind = Angle;
    change_field_kind(&mut f, RealImageHeight, &by).unwrap();
    assert_eq!(y(&f), [0.0, 62.3, 95.0]);

    let by = info(&[row(62.3, Some(12.983_312), None)]);
    f.fields = vec![FieldPt::xyw(0.0, 62.3, 1.0)];
    f.field_kind = RealImageHeight;
    let note = change_field_kind(&mut f, Angle, &by).unwrap();
    assert_eq!(y(&f), [62.3]);
    let said = note.shown(&f).unwrap();
    assert!(
        said.contains("chief ray of field 1 doesn't reach"),
        "{said}"
    );
}

/// 番号 k の射影方式を選び、視野の値を換算する
fn project(f: &mut SysForm, k: usize, by: &KindValues, others: &[String]) -> Option<FieldNote> {
    let was = f.clone();
    let row = projection_rows(f).remove(0);
    pick(f, row, k);
    follow_fields(f, &was, by, others)
}

fn heights(l: &[[f64; 2]]) -> SysForm {
    let mut f = blank();
    f.field_kind = FieldKind::ParaxialImageHeight;
    f.fields = l.iter().map(|p| FieldPt::xyw(p[0], p[1], 1.0)).collect();
    f
}

/// 射影方式を変えると、近軸像高の視野の値は同じ主光線（f tan θ の角度）の高さになり、戻すと元のきりのよい数に戻る。斜めの視野は半径で換算し、
/// f が負でも同じ
#[test]
fn field_values_follow_the_projection() {
    let xy = |f: &SysForm| f.fields.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>();
    // f 50 で約 30°・斜めの約 45°
    let first = [[0.0, 0.0], [0.0, 28.9], [35.4, -35.4]];
    let chief = [28.9f64, 35.4 * 2f64.sqrt()].map(|h| (h / 50.0).atan());
    for f50 in [50.0, -50.0] {
        let info =
            json!({"heights_per_slope": {"object": null, "image": f50}, "projection": "tan"});
        let by = KindValues::of(&info);
        for (k, g) in [
            (1, (|t| t) as fn(f64) -> f64),
            (2, f64::sin),
            (3, |t| 2.0 * (t / 2.0).sin()),
            (4, |t| 2.0 * (t / 2.0).tan()),
            (5, |t| t),
        ] {
            let mut f = heights(&first);
            let note = project(&mut f, k, &by, &[]).unwrap();
            let [a, b] = chief.map(|a| 50.0 * g(a));
            let want = [[0.0, 0.0], [0.0, a], [b / 2f64.sqrt(), -b / 2f64.sqrt()]];
            for (p, q) in xy(&f).iter().flatten().zip(want.iter().flatten()) {
                assert!((p - q).abs() < 2e-5 * q.abs().max(1.0), "{k} {p} {q}");
            }
            assert!(note.shown(&f).unwrap().contains("were converted"));
            // まだ組み直していない（by は f tan θ の系）ままで戻す
            project(&mut f, 0, &by, &[]).unwrap();
            assert_eq!(xy(&f), first, "{k}");
            assert!(note.shown(&f).is_none());
        }
    }
}

/// 視野の種類の換算は射影方式の像高で（90° を超える視野も）。組んだ系と違う方式の値は、組んだ系の近軸像高でなく角度から
#[test]
fn field_types_convert_with_the_projection() {
    let row = |a: f64, p: f64| json!({"angle": [0.0, a], "object_height": null, "paraxial_image_height": [0.0, p], "real_image_height": null, "solve": null});
    let rad = |a: f64| 10.0 * a.to_radians();
    let by = KindValues::of(
        &json!({"heights_per_slope": {"object": null, "image": 10.0},
        "projection": "theta", "field_values": [row(95.0, rad(95.0))]}),
    );
    let mut f = blank();
    f.projection = Projection::Theta;
    // 95° は組んだ系の視野、100° は組んだ後に足した視野
    f.fields = [95.0, 100.0].map(|y| FieldPt::xyw(0.0, y, 1.0)).to_vec();
    f.field_kind = FieldKind::ParaxialImageHeight;
    change_field_kind(&mut f, FieldKind::Angle, &by).unwrap();
    for (p, a) in f.fields.iter().zip([95.0, 100.0]) {
        assert!((p.y - rad(a)).abs() < 1e-4, "{p:?}");
    }
    // 2f sin(θ/2) に変えても 90° を超えたまま
    project(&mut f, 3, &by, &[]).unwrap();
    let want = 20.0 * 47.5f64.to_radians().sin();
    assert!((f.fields[0].y - want).abs() < 1e-4, "{:?}", f.fields);
    // f tan θ では表せない: 数を残し、視野の番号を書く
    let was = f.fields.clone();
    let note = project(&mut f, 0, &by, &[]).unwrap();
    assert_eq!(f.fields, was);
    let said = note.shown(&f).unwrap();
    assert!(
        said.contains("f tan θ doesn't reach") && said.contains("field 1"),
        "{said}"
    );
}

/// 近軸像高でない視野は変えない。換算しない視野を別に持つ所は名前を書き、組んだ系が無い・テレセントリックなら換算しないと書く
#[test]
fn the_projection_tells_what_it_did_not_convert() {
    let by = KindValues::of(&json!({"heights_per_slope": {"object": null, "image": 50.0}}));
    let mut f = blank();
    f.fields = vec![FieldPt::xyw(0.0, 20.0, 1.0)];
    let was = f.fields.clone();
    assert!(project(&mut f, 1, &by, &[]).is_none());
    let note = project(&mut f, 2, &by, &["near".into()]).unwrap();
    assert!(note.shown(&f).unwrap().contains("(near)"), "{note:?}");
    assert_eq!(f.fields, was);
    for (by, telecentric) in [(&KindValues::default(), false), (&by, true)] {
        let mut f = heights(&[[0.0, 5.0]]);
        f.telecentric = telecentric;
        let note = project(&mut f, 1, by, &[]).unwrap();
        assert_eq!(f.fields[0].y, 5.0);
        assert!(note.shown(&f).unwrap().contains("not converted"));
    }
}

/// 多項式の係数と表の点は字の欄。読めない字・使えない値は前のまま、理由を欄の下に出す。表は前の方式の値から始まる
#[test]
fn projection_coefficients_and_tables_are_typed() {
    let by = &KindValues::of(&json!({"heights_per_slope": {"object": null, "image": 50.0}}));
    let word = |f: &mut SysForm, t: &str| {
        let was = f.clone();
        let Kind::Word { set, .. } = projection_rows(f).remove(1).kind else {
            panic!("not a word");
        };
        set(f, 0, t.into());
        follow_fields(f, &was, by, &[])
    };
    let read = |f: &SysForm| match projection_rows(f).remove(1).kind {
        Kind::Word { get, .. } => get(f, 0),
        _ => panic!("not a word"),
    };
    let mut f = heights(&[[0.0, 20.0]]);
    assert_eq!(projection_rows(&f).len(), 1);
    project(&mut f, 5, by, &[]);
    assert_eq!(f.projection, Projection::Poly(vec![]));
    word(&mut f, "-0.05, 1e-3").unwrap();
    assert_eq!(f.projection, Projection::Poly(vec![-0.05, 1e-3]));
    assert_eq!(read(&f), "-0.05, 0.001");
    let note = word(&mut f, "0.1, x").unwrap();
    assert!(
        note.shown(&f).unwrap().contains("x is not a number"),
        "{note:?}"
    );
    assert!(f.refused.is_none());
    assert_eq!(read(&f), "-0.05, 0.001");

    project(&mut f, 4, by, &[]);
    let y = f.fields[0].y;
    project(&mut f, 6, by, &[]).unwrap();
    // 点の間は補間なので、わずかに違う
    assert!((f.fields[0].y - y).abs() < 1e-3 * y, "{y} {:?}", f.fields);
    assert!(
        read(&f).starts_with("0:0, 10:0.174977, 20:0.352654,"),
        "{}",
        read(&f)
    );
    let table = f.projection.clone();
    for (t, why) in [
        ("0:0, 30", "30 is not"),
        ("0:0, 30:0.5, 60:0.4", "ascending"),
        ("5:0, 30:0.5", "start at"),
        ("0:0", "2 or more"),
    ] {
        let note = word(&mut f, t).unwrap();
        assert!(note.shown(&f).unwrap().contains(why), "{note:?}");
        assert_eq!(f.projection, table);
    }
    word(&mut f, "0:0 30:0.5 60:0.9").unwrap();
    assert_eq!(read(&f), "0:0, 30:0.5, 60:0.9");
    // 文書を通しても同じ
    let mut d = sample("P1_tilted.json");
    f.apply_to(&mut d);
    assert_eq!(SysForm::of_combo(&d).projection, f.projection);
}

/// 視野の種類の近軸像高は、射影方式の付いた名前になる
#[test]
fn the_paraxial_image_height_is_named_by_the_projection() {
    let k = FieldKind::ALL
        .iter()
        .position(|k| *k == FieldKind::ParaxialImageHeight)
        .unwrap();
    let name = |p: &Projection| kind_labels(p)[k];
    assert_eq!(name(&Projection::Tan), "Paraxial image height");
    assert_eq!(name(&Projection::Theta), "Ideal image height (f θ)");
}

/// 状態が自分の系の値を持つとき: 自分の視野が無ければ、換算した視野は基本に書く（状態には印を付けない）。あれば状態に書き、
/// 基本とほかの状態の視野は換算していない所として名前を出す
#[test]
fn a_state_without_its_own_fields_converts_the_shared_ones() {
    use lensbench_docedit::doc::Doc;
    use lensbench_docedit::gui_view::GuiView;
    let by = KindValues::of(&json!({"heights_per_slope": {"object": null, "image": 50.0}}));
    let mut p = sample("P6_states_focus_group.json").doc();
    p.fields.kind = FieldKind::ParaxialImageHeight;
    p.fields.points = vec![[0.0, 0.0], [0.0, 20.0]];
    let own = |p: &mut lensbench_project::Project, i: usize, k: &str, v: Value| {
        p.states[i].system.insert(k.into(), v);
    };
    own(&mut p, 1, "aiming", json!("real"));
    let near = p.states[1].name.clone();
    let change = |p: &lensbench_project::Project| {
        let view = GuiView {
            state: Some(near.clone()),
            ..Default::default()
        };
        let d = Doc::new(p.clone(), &view).unwrap();
        let others = other_heights(&SysDoc::new(p, Some(&near), &Default::default()));
        let edit = |d: &mut SysDoc| {
            let mut f = SysForm::of_combo(d);
            project(&mut f, 1, &by, &others);
            f.apply_to(d);
        };
        let ops = d.sys_change(edit).unwrap();
        (d.apply(&ops).unwrap().project, others)
    };
    let want = 50.0 * 0.4f64.atan();
    let (q, others) = change(&p);
    assert!(others.is_empty(), "{others:?}");
    assert_eq!(q.projection, Projection::Theta);
    assert!(
        (q.fields.points[1][1] - want).abs() < 1e-4,
        "{:?}",
        q.fields
    );
    assert_eq!(q.states[1].system, p.states[1].system);

    let mut fields = serde_json::to_value(&p.fields).unwrap();
    fields["points"] = json!([[0.0, 0.0], [0.0, 10.0]]);
    own(&mut p, 1, "fields", fields.clone());
    own(&mut p, 0, "fields", fields);
    let (q, others) = change(&p);
    assert_eq!(others, ["Base", &p.states[0].name]);
    assert_eq!(q.fields, p.fields);
    assert_eq!(q.states[0].system, p.states[0].system);
    let y = q.states[1].system["fields"]["points"][1][1]
        .as_f64()
        .unwrap();
    assert!((y - 50.0 * 0.2f64.atan()).abs() < 1e-4, "{y}");
}

/// 射影方式を変えて基本の視野を換算しても、自分の視野を持つほかの状態の視野は、基本と同じ値の点も含めて書いてあるまま
/// （一部の点だけ換算した値に付いていかない）。基本を見ているときも、自分の視野の無い状態を見ているときも同じ。
/// 射影方式を変えない書き換えでは、今までどおり同じ値の点が付いていく
#[test]
fn the_projection_leaves_the_own_fields_of_other_states() {
    use lensbench_docedit::doc::Doc;
    use lensbench_docedit::gui_view::GuiView;
    let by = KindValues::of(&json!({"heights_per_slope": {"object": null, "image": 50.0}}));
    let mut p = sample("P6_states_focus_group.json").doc();
    p.fields.kind = FieldKind::ParaxialImageHeight;
    p.fields.points = vec![[0.0, 0.0], [0.0, 20.0], [0.0, 30.0]];
    let mut fields = serde_json::to_value(&p.fields).unwrap();
    fields["points"] = json!([[0.0, 0.0], [0.0, 20.0], [0.0, 40.0]]);
    p.states[0].system.insert("fields".into(), fields);
    let (far, near) = (p.states[0].name.clone(), p.states[1].name.clone());
    for state in [None, Some(near)] {
        let view = GuiView {
            state: state.clone(),
            ..Default::default()
        };
        let d = Doc::new(p.clone(), &view).unwrap();
        let others = other_heights(&SysDoc::new(&p, state.as_deref(), &Default::default()));
        assert_eq!(others, [far.as_str()]);
        let ops = d.sys_change(|d| {
            let mut f = SysForm::of_combo(d);
            project(&mut f, 1, &by, &others);
            f.apply_to(d);
        });
        let q = d.apply(&ops.unwrap()).unwrap().project;
        for (a, h) in q.fields.points.iter().zip([0.0, 20.0, 30.0f64]) {
            let want = 50.0 * (h / 50.0).atan();
            assert!((a[1] - want).abs() < 1e-4, "{state:?} {a:?} {want}");
        }
        assert_eq!(q.states[0].system, p.states[0].system, "{state:?}");
    }
    let d = Doc::new(p.clone(), &GuiView::default()).unwrap();
    let ops = d.sys_change(|d| {
        let mut f = SysForm::of_combo(d);
        f.fields[1].y = 21.0;
        f.apply_to(d);
    });
    let q = d.apply(&ops.unwrap()).unwrap().project;
    let points = &q.states[0].system["fields"]["points"];
    let y = |i: usize| points[i][1].as_f64().unwrap();
    assert_eq!([y(1), y(2)], [21.0, 40.0]);
}
