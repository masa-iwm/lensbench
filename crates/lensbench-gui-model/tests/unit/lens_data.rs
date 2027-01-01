//! レンズデータの表の行・列・ブロックの木の試験

use std::collections::BTreeSet;

use lensbench_gui_base::num::Step;
use lensbench_gui_model::lens_data::*;
use serde_json::{json, Value};

fn unit(name: &str, spans: &[[usize; 2]], auto: bool) -> Unit {
    Unit {
        name: name.into(),
        spans: spans.to_vec(),
        auto,
        ..Default::default()
    }
}

#[test]
fn tree_nests_by_surfaces_and_hides_auto_lenses_inside_blocks() {
    let units = vec![
        unit("lens1", &[[3, 4]], true),
        unit("lens2", &[[9, 10]], true),
        unit("lens3", &[[12, 13]], true),
        unit("L1", &[[2, 5]], false),
        unit("G", &[[6, 10]], false),
        unit("M1", &[[6, 8]], false),
        unit("L2", &[[9, 10]], false),
    ];
    let t = tree(&units);
    let names: Vec<&str> = t.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["L1", "G", "M1", "L2", "lens3"]);
    let parent = |n: &str| {
        let b = t.iter().find(|b| b.name == n).unwrap();
        b.parent.map(|p| t[p].name.as_str())
    };
    assert_eq!(parent("L1"), None);
    assert_eq!(parent("M1"), Some("G"));
    assert_eq!(parent("L2"), Some("G"));
    assert_eq!(parent("lens3"), None);
    assert_eq!(path_to(&t, "L2").unwrap(), ["G", "L2"]);
    let locked: BTreeSet<String> = ["G".to_string()].into();
    assert_eq!(locked_at(&t, &locked, 9).as_deref(), Some("G"));
    assert_eq!(locked_at(&t, &locked, 3), None);
    assert!(block_locked(&t, &locked, 3));
}

#[test]
fn parse_surface_reply() {
    use lensbench_project::surface_view::{SurfaceView, SurfacesView};
    let parse = |v: &Value| serde_json::from_value::<SurfacesView>(v.clone()).map(parse_view);
    let surf = |f: SurfaceView| serde_json::to_value(f).unwrap();
    let v = json!({
        "surfaces": [
            surf(SurfaceView { typ: "STANDARD".into(), r: f64::INFINITY, t: f64::INFINITY, ..Default::default() }),
            surf(SurfaceView {
                typ: "STANDARD".into(), comment: "front".into(), r: 50.0, t: 4.0, material: "N-BK7".into(),
                coating: "AR".into(), semi: 10.0, k: -1.0, stop: true, ..Default::default()
            }),
        ],
        "units": [{"name": "lens1", "spans": [[1, 2]], "auto": true,
                   "motion": [0.0, 0.0, 0.0, 0.0, 0.0], "shift": 0.0, "dn": null, "disp": null}],
        "mechanics": [],
    });
    assert_eq!(v["surfaces"][0]["r"], json!({"$f": "inf"}));
    // 面の鍵が足りなければ誤り
    let mut short = v.clone();
    short["surfaces"][1].as_object_mut().unwrap().remove("semi");
    assert!(parse(&short).is_err());
    let (rows, units) = parse(&v).unwrap();
    // 玉・群の鍵が足りなければ黙って既定にせず誤り
    assert!(
        parse(&json!({ "surfaces": [], "units": [{ "name": "lens1" }], "mechanics": [] })).is_err()
    );
    assert_eq!(rows.len(), 2);
    assert!(rows[0].r.is_infinite());
    assert_eq!(Col::R.text(&rows[0]), "Infinity");
    assert_eq!(rows[1].comment, "front");
    assert!(rows[1].stop);
    assert_eq!(Col::Conic.text(&rows[1]), "-1");
    assert_eq!(units, vec![unit("lens1", &[[1, 2]], true)]);
}

#[test]
fn parse_input() {
    assert_eq!(Col::R.parse("inf").unwrap(), json!(0.0));
    assert_eq!(Col::R.parse("").unwrap(), json!(0.0));
    assert_eq!(Col::R.parse(" -40.5 ").unwrap(), json!(-40.5));
    assert!(Col::T.parse("abc").is_err());
    assert!(Col::T.parse("").is_err());
    assert_eq!(Col::Material.parse(" F2 ").unwrap(), json!("F2"));
}

/// 機械半径の列: 自動は値の後に印、auto で自動に戻す・数で固定。チップゾーンは数
#[test]
fn mech_and_chip_columns() {
    let auto = Row {
        mech: 12.5,
        mech_auto: true,
        chip: 0.5,
        ..Default::default()
    };
    assert!(Col::Mech.text(&auto).starts_with("12.5 ("));
    assert_eq!(Col::Mech.edit_text(&auto), "auto");
    assert_eq!(Col::Chip.text(&auto), "0.5");
    assert_eq!(Col::Mech.parse("Auto").unwrap(), json!("auto"));
    assert!(Col::Chip.parse("auto").is_err());
    assert_eq!(Col::Mech.field(), "mech");
}

/// 要素の行の範囲はブロックの id で引く（名前の無い BS も id を持つ。推定はしない）
#[test]
fn element_spans_from_block_ids() {
    let rows: Vec<Row> = (0..12)
        .map(|j| Row {
            stop: j == 1,
            ..Default::default()
        })
        .collect();
    let blocks = vec![
        ("L1".to_string(), vec![[2, 5]]),
        ("BS1".to_string(), vec![[6, 8]]),
        ("L2".to_string(), vec![[9, 10]]),
    ];
    let ids: Vec<String> = ["L1", "BS1", "L2", "X"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let v = elem_spans(&ids, &blocks, true, &rows);
    assert_eq!(v, vec![Some([2, 5]), Some([6, 8]), Some([9, 10]), None]);
}

#[test]
fn type_column_matches_by_prefix_then_description() {
    assert_eq!(type_matches("ev")[0], "EVENASPH");
    assert_eq!(type_matches("co")[0], "COORDBRK");
    assert!(type_matches("asphere").contains(&"EVENASPH"));
    assert_eq!(type_matches("").len(), TYPE_NAMES.len());
    assert!(type_matches("xyz").is_empty());
    assert_eq!(Col::Type.parse("st"), Ok(json!("STANDARD")));
    assert!(Col::Type.parse("xyz").is_err());
}

/// 組合せのマルチコンフィグの行にできるパラメータの列: 係数の並びで持つ面タイプ（偶数次・奇数次非球面・傾けた面・Irregular・
/// トロイダルの係数など）は面の値 asph の番号、座標ブレーク・近軸面・トロイダルの回転半径は行にしない
#[test]
fn multi_config_rows_of_surface_parameters() {
    let row = |t: &str| Row {
        typ: t.into(),
        ..Default::default()
    };
    let cases = [
        ("EVENASPH", 1, Some(("asph", Some(0)))),
        ("EVENASPH", 8, Some(("asph", Some(7)))),
        ("ODDASPHE", 3, Some(("asph", Some(2)))),
        ("TILTSURF", 2, Some(("asph", Some(1)))),
        ("IRREGULA", 1, Some(("asph", Some(0)))),
        ("TOROIDAL", 1, None),
        ("TOROIDAL", 2, Some(("asph", Some(0)))),
        ("COORDBRK", 1, None),
        ("PARAXIAL", 1, None),
        ("JONESMAT", 1, None),
        ("STANDARD", 1, None),
    ];
    for (t, i, want) in cases {
        assert_eq!(mc_field(&row(t), Col::Par(i)), want, "{t} {i}");
    }
}

/// 右クリックで変数にする値: 選んだ行の全部。変えられない行・平面・無限遠は飛ばし、選びの外の行ならその行だけ
#[test]
fn variables_of_the_selected_rows() {
    let row = |r: f64, t: f64| Row {
        typ: "STANDARD".into(),
        r,
        t,
        ..Default::default()
    };
    let inf = f64::INFINITY;
    let rows = [row(inf, inf), row(20.0, 3.0), row(inf, 5.0), row(-9.0, 1.0)];
    let ro = |k: usize, _: Col| (k == 3).then(|| "locked".to_string());
    let of = |j, col, sel: &[usize]| var_names(&rows, (j, col), sel, &ro);
    assert_eq!(of(1, Col::T, &[0, 1, 2, 3]), [["1.t", "2.t"]]);
    assert_eq!(of(1, Col::R, &[0, 1, 2, 3]), [["1.r"]]);
    assert_eq!(of(2, Col::T, &[0, 1]), [["2.t"]]);
    assert!(of(1, Col::Material, &[1, 2]).is_empty());
    // モデルガラスの材料は数ごと（選んだ行のうちモデルガラスだけ）
    let mut glass = rows.clone();
    for (k, m) in [(1, "1.6,40"), (2, "N-BK7"), (3, "1.7,30,0.01")] {
        glass[k].material = m.into();
    }
    let nums = |sel: &[usize], ro: &dyn Fn(usize, Col) -> Option<String>| {
        var_names(&glass, (1, Col::Material), sel, ro)
    };
    assert_eq!(nums(&[1, 2, 3], &ro), [["1.nd"], ["1.vd"], ["1.dpgf"]]);
    let all = nums(&[1, 2, 3], &|_, _| None);
    assert_eq!(all[0], ["1.nd", "3.nd"]);
    assert!(of(1, Col::Semi, &[1]).is_empty());
}

/// セルの「マルチコンフィグの行にする」の名前は core のマルチコンフィグの名前として読める
#[test]
fn config_param_names() {
    let cb = Row {
        typ: "COORDBRK".into(),
        ..Default::default()
    };
    let asph = Row {
        typ: "EVENASPH".into(),
        ..Default::default()
    };
    let std = Row {
        typ: "STANDARD".into(),
        ..Default::default()
    };
    let cases = [
        (config_param(&std, 2, Col::R), Some("2.r")),
        (config_param(&std, 2, Col::T), Some("2.t")),
        (config_param(&std, 2, Col::Conic), Some("2.k")),
        (config_param(&std, 2, Col::Material), Some("2.dn")),
        (config_param(&std, 2, Col::Semi), None),
        (config_param(&asph, 3, Col::Par(1)), Some("3.a2")),
        (config_param(&asph, 3, Col::Par(4)), Some("3.a8")),
        (config_param(&cb, 4, Col::Par(3)), Some("4.tx")),
        (config_param(&cb, 4, Col::Par(6)), None),
    ];
    for (got, want) in cases {
        assert_eq!(got.as_deref(), want);
        if let Some(n) = got {
            let k = n.split_once('.').unwrap().1;
            lensbench_core::param::Kind::parse(k).unwrap();
        }
    }
}

fn row_of(typ: &str) -> Row {
    Row {
        typ: typ.into(),
        ..Default::default()
    }
}

/// Zernike の面の列: 偶数次の係数・偏心・正規化半径の後に、面の持つ項の数だけ Z1 から
#[test]
fn zernike_terms_are_columns() {
    let mut r = Row {
        typ: "STANDARD".into(),
        semi: 8.0,
        asph: vec![0.0, 1e-6],
        ..Default::default()
    };
    r.set_type("FZERNSAG").unwrap();
    let n = par_count(&r);
    let z = r.zern.clone().unwrap();
    assert_eq!((z.norm, z.extrapolate, z.coef), (8.0, true, vec![0.0; 16]));
    assert_eq!(n, 11 + 16);
    // 係数は 0 からでも細かく動く
    let by = [8, 10, 11, 12, 27].map(|i| step(2, &r.typ, Col::Par(i)));
    let (d, o, s) = (Step::Digits, Step::Offset, Step::Sag);
    assert_eq!(by, [d, o, d, s, s]);
    let head = |i| Col::Par(i).header(Some("FZERNSAG"));
    let names = [2, 9, 11, 12, 27].map(head);
    assert_eq!(
        names,
        [
            "r⁴ coeff",
            "Zernike decenter X",
            "Normalization radius",
            "Z1",
            "Z16"
        ]
    );
    assert_eq!(par_value(&r, 2), Some(1e-6));
    assert_eq!(par_value(&r, 11), Some(8.0));
    assert_eq!(par_value(&r, 16), Some(0.0));
    let f = par_fields(&r, 16, 2e-4).unwrap();
    assert_eq!(f["zern_coef"][4], json!(2e-4));
    assert_eq!(f["zern_coef"].as_array().unwrap().len(), 16);
    assert!(par_fields(&r, 11, 0.0).is_err());
    assert_eq!(par_fields(&r, 11, 9.0).unwrap()["zern_norm"], json!(9.0));
    // 状態の表の行・変数の名前。ソルブとピックアップの量は 8 番まで
    assert_eq!(mc_field(&r, Col::Par(16)), Some(("zern_coef", Some(4))));
    assert_eq!(mc_field(&r, Col::Par(11)), Some(("zern_norm", None)));
    assert_eq!(mc_field(&r, Col::Par(9)), None);
    assert_eq!(config_param(&r, 3, Col::Par(16)).as_deref(), Some("3.z5"));
    assert_eq!(config_param(&r, 3, Col::Par(2)).as_deref(), Some("3.a4"));
    assert_eq!(Col::Par(16).pick_what("SZERNSAG"), None);
    assert_eq!(Col::Par(2).pick_what("SZERNSAG").as_deref(), Some("p2"));
    // Standard の順では同じ項が別の番号・大きさになる: Fringe の Z5（ρ² cos 2θ）は Noll の Z6（√6 ρ² cos 2θ）
    r.set("zern_coef", &f["zern_coef"]);
    r.set_type("SZERNSAG").unwrap();
    let c = &r.zern.as_ref().unwrap().coef;
    assert!((c[5] - 2e-4 / 6f64.sqrt()).abs() < 1e-18, "{c:?}");
    // もう一方の順に無い項があれば替えない
    r.set("zern_coef", &json!(vec![1e-3; 60]));
    assert!(r.set_type("FZERNSAG").is_err());
    assert_eq!((r.typ.as_str(), par_count(&r)), ("SZERNSAG", 48));
    r.set_type("STANDARD").unwrap();
    assert!(r.zern.is_none());
}

/// バイコーニックの面の列: x の向きの半径・円錐係数、正規化半径、項（少なくとも 4 次まで）。種類を替えた面は元の面と
/// 同じ形で、x の値を書くまで x の向きは y と同じ
#[test]
fn biconic_and_xy_terms_are_columns() {
    let mut r = Row {
        r: 50.0,
        k: -1.0,
        semi: 8.0,
        ..row_of("STANDARD")
    };
    r.set_type("BICONICXY").unwrap();
    assert_eq!(par_count(&r), 17);
    let label = |i| par_label("BICONICXY", i).unwrap().into_owned();
    assert_eq!([label(4), label(5), label(10)], ["x1y0", "x0y1", "x2y1"]);
    let shown: Vec<_> = (1..=4).map(|i| par_value(&r, i).unwrap()).collect();
    assert_eq!(shown, [50.0, -1.0, 8.0, 0.0]);

    // x の向きの値を書くと、もう一方は y の値から始まる
    for (i, v) in [(1, 40.0), (10, 2e-4)] {
        for (k, v) in par_fields(&r, i, v).unwrap() {
            r.set(&k, &v);
        }
    }
    let b = r.bic.clone().unwrap();
    assert_eq!((b.x, b.norm), (Some([0.025, -1.0]), Some(8.0)));
    assert_eq!(b.coef, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2e-4]);
    assert_eq!(Col::Par(1).text(&r), "40");
    // 平らな x の向き
    assert_eq!(par_fields(&r, 1, 0.0).unwrap()["bic_cx"], json!(0.0));
    assert!(par_fields(&r, 3, 0.0).is_err());
    r.set("bic_free", &json!(false));
    assert_eq!(par_value(&r, 1), Some(50.0));

    // 状態の表の行・変数の名前・ピックアップの量
    assert_eq!(mc_field(&r, Col::Par(1)), Some(("bic_cx", None)));
    assert_eq!(mc_field(&r, Col::Par(3)), Some(("xy_norm", None)));
    assert_eq!(mc_field(&r, Col::Par(10)), Some(("xy_coef", Some(6))));
    let name = |i| config_param(&r, 3, Col::Par(i));
    assert_eq!(name(1).as_deref(), Some("3.rx"));
    assert_eq!(name(3), None);
    assert_eq!(name(10).as_deref(), Some("3.x2y1"));
    let pick = |i| Col::Par(i).pick_what(&r.typ);
    assert_eq!(pick(2).as_deref(), Some("p2"));
    assert_eq!(pick(3), None);
    assert_eq!(pick(10).as_deref(), Some("x2y1"));
    // 使っている次数の終わりまで出す。列に入りきらない項は右の設定で
    r.set("xy_coef", &json!(vec![1e-3; 15]));
    assert_eq!(par_count(&r), 23);
    r.set("xy_coef", &json!(vec![1e-3; 230]));
    assert_eq!((par_count(&r), xy_shown(230)), (48, 230));
    r.set_type("STANDARD").unwrap();
    assert!(r.bic.is_none());

    // 偶数次非球面の係数は同じ形の項に直る（正規化半径 8、4e-6 r⁴）
    let mut r = Row {
        semi: 8.0,
        asph: vec![0.0, 4e-6],
        ..row_of("EVENASPH")
    };
    r.set_type("BICONICXY").unwrap();
    let c = r.bic.unwrap().coef;
    let at = |i, j| c[lensbench_core::biconic::term_index(i, j)] / (4e-6 * 8f64.powi(4));
    assert_eq!(
        (c.len(), [at(4, 0), at(2, 2), at(0, 4), at(3, 1)]),
        (14, [1.0, 2.0, 1.0, 0.0])
    );
}

/// 替えただけでは面にならない種類は、一覧に出さず、名前を打つと理由を出す。一覧の下に、出していない種類と理由
#[test]
fn types_that_need_data_cannot_be_chosen() {
    let all = list_choices(Col::Type, &[], &[], "", false);
    let has = |t: &str| all.iter().any(|x| x.0 == t);
    assert!(has("SZERNSAG") && has("FZERNSAG") && has("TOROIDAL") && has("BICONICXY"));
    let foot = type_footer();
    for (t, _) in TYPE_NAMES {
        assert_eq!(has(t), type_off(t).is_none(), "{t}");
        assert_eq!(has(t), !foot.contains(t), "{t}");
    }
    let r = row_of("STANDARD");
    for t in ["GRID_SAG", "grinsur5"] {
        match commit_act(&r, 1, Col::Type, t) {
            Some(Act::Refused(why)) => assert!(why.contains(".zmx"), "{why}"),
            a => panic!("{t}: {a:?}"),
        }
    }
    // 今の種類なら何もしない
    assert_eq!(
        commit_act(&row_of("GRID_SAG"), 1, Col::Type, "GRID_SAG"),
        None
    );
}

#[test]
fn parameters_follow_opticstudio_numbers() {
    let cb = Row {
        typ: "COORDBRK".into(),
        cb: vec![1.0, 2.0, 3.0, 4.0, 5.0],
        cb_order: 1.0,
        ..Default::default()
    };
    assert_eq!(par_count(&row_of("COORDBRK")), 6);
    assert_eq!(par_value(&cb, 3), Some(3.0));
    assert_eq!(par_value(&cb, 6), Some(1.0));
    assert_eq!(par_value(&cb, 7), None);
    let f = par_fields(&cb, 2, 9.0).unwrap();
    assert_eq!(f["cb"], json!([1.0, 9.0, 3.0, 4.0, 5.0]));
    assert!(par_fields(&cb, 6, 2.0).is_err());
    let asph = Row {
        typ: "EVENASPH".into(),
        asph: vec![0.0, 1e-5],
        ..Default::default()
    };
    assert_eq!(par_count(&row_of("EVENASPH")), 8);
    assert_eq!(par_value(&asph, 2), Some(1e-5));
    assert_eq!(par_value(&asph, 5), Some(0.0));
    assert_eq!(
        par_fields(&asph, 4, 2e-9).unwrap()["asph"],
        json!([0.0, 1e-5, 0.0, 2e-9])
    );
    let tor = Row {
        typ: "TOROIDAL".into(),
        cx: 0.02,
        ..Default::default()
    };
    assert_eq!(par_value(&tor, 1), Some(50.0));
    assert_eq!(par_fields(&tor, 1, 25.0).unwrap()["cx"], json!(0.04));
    assert_eq!(par_count(&row_of("STANDARD")), 0);
    assert_eq!(par_count(&row_of("PARAXIAL")), 1);
    assert_eq!(par_count(&row_of("JONESMAT")), 8);
    // Odd Asphere・Tilted・Irregular はパラメータ i が asph[i - 1]
    assert_eq!(par_count(&row_of("ODDASPHE")), 8);
    assert_eq!(par_count(&row_of("TILTSURF")), 2);
    assert_eq!(par_count(&row_of("IRREGULA")), 8);
    let tilt = Row {
        typ: "TILTSURF".into(),
        asph: vec![0.1],
        ..Default::default()
    };
    assert_eq!(par_value(&tilt, 1), Some(0.1));
    assert_eq!(
        par_fields(&tilt, 2, 0.2).unwrap()["asph"],
        json!([0.1, 0.2])
    );
}

/// 非球面係数のような小さい値は 0 と見せず、指数で見せる。ほかの値は小数 6 桁まで
#[test]
fn small_values_do_not_look_like_zero() {
    let r = Row {
        typ: "EVENASPH".into(),
        asph: vec![0.0, 5.608e-8, -6.233e-18, 1.234e-5],
        k: -1.27712345678,
        ..Default::default()
    };
    let par = |i| Col::Par(i).text(&r);
    assert_eq!(
        [par(1), par(2), par(3), par(4)],
        ["0", "5.60800e-8", "-6.23300e-18", "1.23400e-5"]
    );
    assert_eq!(Col::Conic.text(&r), "-1.277123");
    // 書き換えとコピーの字は全桁
    assert_eq!(Col::Par(2).edit_text(&r).parse::<f64>().unwrap(), 5.608e-8);
    assert_eq!(Col::Conic.edit_text(&r), "-1.27712345678");
}

fn glass(n: &str) -> GlassChoice {
    GlassChoice {
        name: n.into(),
        ..Default::default()
    }
}

#[test]
fn material_choices_put_an_exact_match_first() {
    let g = [glass("F2HT"), glass("MGF2"), glass("F2"), glass("SF2")];
    let names = |text: &str| -> Vec<String> {
        list_choices(Col::Material, &g, &[], text, true)
            .into_iter()
            .map(|x| x.0)
            .collect()
    };
    assert_eq!(names("f2"), ["F2", "F2HT", "MGF2", "SF2"]);
    assert_eq!(names("F2H"), ["F2HT"]);
}

#[test]
fn coating_choices_list_coatings_with_their_origin_and_used_names() {
    let c = [
        GlassChoice {
            name: "AR".into(),
            desc: "COATING.DAT".into(),
            ..Default::default()
        },
        GlassChoice {
            name: "AR_V".into(),
            desc: "MY_CAT".into(),
            ..Default::default()
        },
    ];
    let names = |text: &str, filter: bool| -> Vec<(String, String)> {
        list_choices(Col::Coating, &c, &["MYMODEL".to_string()], text, filter)
    };
    let all = names("", false);
    assert_eq!(all[0], ("AR".to_string(), "COATING.DAT".to_string()));
    assert_eq!(all[1].1, "MY_CAT");
    assert_eq!(all[2].0, "MYMODEL", "{all:?}");
    let ar: Vec<String> = names("ar", true).into_iter().map(|x| x.0).collect();
    assert_eq!(ar, ["AR", "AR_V"]);
}

/// 膜の候補の頭に、膜のファイルの無い系でも使える理想の反射防止がある
#[test]
fn an_ideal_ar_coating_is_offered() {
    let c = coat_choices(&json!({"available": [{"coat": "AR", "origin": "system"}]}));
    let all = list_choices(Col::Coating, &c, &[], "", false);
    assert_eq!(all[0].0, "I.995");
    assert!(all.iter().any(|x| x.0 == "AR"));
    for (name, desc) in list_choices(
        Col::Coating,
        &coat_choices(&json!({})),
        &[],
        "ar coat",
        true,
    ) {
        assert!(
            name.starts_with("I.9") && desc.contains('%'),
            "{name} {desc}"
        );
    }
}

/// ガラスの欄: 空・空気・鏡、カタログか系で使っている名前、nd,νd のモデルガラスだけ。候補を読む前は何でも受ける
#[test]
fn material_names_that_can_be_written() {
    let g = [glass("N-BK7")];
    let used = [Row {
        material: "MYGLASS".into(),
        ..Default::default()
    }];
    for ok in [
        "",
        "air",
        "MIRROR",
        "n-bk7",
        "myglass",
        "1.5,60",
        "1.5, 60, 0.01",
        "ｎ－ｂｋ７",
        "１．５，６０",
    ] {
        assert!(glass_name(ok, &g, &used).is_ok(), "{ok}");
    }
    for bad in ["N-BK8", "1.5", "1.5,x", "0,60"] {
        assert!(glass_name(bad, &g, &used).is_err(), "{bad}");
    }
    assert!(glass_name("N-BK8", &[], &used).is_ok());
    // 全角で打っても、書くのは半角
    assert_eq!(glass_name("ｎ－ｂｋ７", &g, &used).unwrap(), "N-BK7");
}

/// 文書のガラスカタログに無いガラスは、候補・打った字・貼り付けのどれでも `名前@カタログ` になる。名前だけのガラスは文書の
/// カタログの順のまま。同じ名前が複数のカタログにあれば、候補で選んだ方になる
#[test]
fn glasses_outside_the_catalogs_of_the_document() {
    let of = |n: &str, c: &str| GlassChoice {
        name: n.into(),
        desc: format!("{c}  nd"),
        catalog: c.into(),
        ..Default::default()
    };
    let all = [
        of("F2", "AAA"),
        of("G1", "AAA"),
        of("G2", "AAA"),
        of("F2", "SCHOTT"),
        of("F2HT", "SCHOTT"),
        of("G2", "ZZZ"),
    ];
    let names = |cats: &[&str]| -> Vec<String> {
        let cats: Vec<String> = cats.iter().map(|c| c.to_string()).collect();
        let v = doc_glasses(&all, &cats);
        v.into_iter().map(|g| g.name).collect()
    };
    assert_eq!(
        names(&["schott"]),
        ["F2@AAA", "G1@AAA", "G2@AAA", "F2", "F2HT", "G2@ZZZ"]
    );
    // 先のカタログのガラスが名前だけで引ける
    assert_eq!(
        names(&["SCHOTT", "AAA"]),
        ["F2@AAA", "G1", "G2", "F2", "F2HT", "G2@ZZZ"]
    );
    let g = doc_glasses(&all, &["SCHOTT".into()]);
    let row = |m: &str| Row {
        material: m.into(),
        ..Default::default()
    };
    let name = |t: &str, used: &[Row]| glass_name(t, &g, used).unwrap();
    for (typed, put) in [
        ("f2", "F2"),
        ("F2@schott", "F2"),
        ("F2@AAA", "F2@AAA"),
        ("g1", "G1@AAA"),
        ("G2", "G2@AAA"),
        ("G2@ZZZ", "G2@ZZZ"),
    ] {
        assert_eq!(name(typed, &[]), put, "{typed}");
    }
    // 系で使っているガラスと同じ名前: 1 つに決まればカタログを付け、決まらなければ同じ名前のまま
    assert_eq!(name("G1", &[row("G1")]), "G1@AAA");
    assert_eq!(name("G2", &[row("G2")]), "G2");
    assert!(glass_name("F2@NONE", &g, &[]).is_err());
    // 打った字と同じガラスが一覧の先に
    let list = |t: &str, used: &[&str]| -> Vec<String> {
        let used: Vec<String> = used.iter().map(|u| u.to_string()).collect();
        let v = list_choices(Col::Material, &g, &used, t, true);
        v.into_iter().map(|x| x.0).collect()
    };
    assert_eq!(list("f2", &[]), ["F2", "F2@AAA", "F2HT"]);
    assert_eq!(list("G1", &["G1"]), ["G1@AAA"]);
    assert_eq!(list("G2", &["G2"]), ["G2", "G2@AAA", "G2@ZZZ"]);
    assert_eq!(settle(Col::Material, &g, &[], "g1".into()), "G1@AAA");
    // 欄を通らない変更（まとめた貼り付け）
    let mut a = Act::Batch(vec![
        Act::Edit {
            j: 1,
            col: Col::Material,
            value: json!("G1"),
        },
        Act::Fields {
            j: 2,
            fields: serde_json::Map::from_iter([
                ("material".into(), json!("F2")),
                ("t".into(), json!(1.0)),
            ]),
        },
    ]);
    assert!(name_glasses(&mut a, &g, &[]));
    let Act::Batch(v) = a else { unreachable!() };
    assert!(matches!(&v[0], Act::Edit { value, .. } if value == "G1@AAA"));
    assert!(matches!(&v[1], Act::Fields { fields, .. } if fields["material"] == "F2"));
}

/// 1 つの要素だけの群と、その要素は同じ面を持つ。系は内側から定義するので、後に出てきた群が外
#[test]
fn a_group_of_one_element_is_outside_it() {
    let t = tree(&[
        unit("L1", &[[2, 3]], false),
        unit("G2", &[[2, 3]], false),
        unit("G3", &[[2, 3]], false),
    ]);
    assert_eq!(path_to(&t, "L1").unwrap(), ["G3", "G2", "L1"]);
    let l = lines_of(&t, None, &[0, 1, 2, 3, 4], &|_| true, 0);
    let names = |heads: &[usize]| heads.iter().map(|&i| t[i].name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&l[2].heads), ["G3", "G2", "L1"]);
}

/// nd・νd・ΔPgF の分かる候補
fn known(n: &str, nums: [f64; 3]) -> GlassChoice {
    GlassChoice {
        catalog: n.rsplit_once('@').map_or("SCHOTT", |x| x.1).into(),
        nums,
        ..glass(n)
    }
}

/// 直接指定の材料の 1 つの数だけを変えると、ほかの数は .zmx から来た全部の桁のまま。νd を 0 にすると屈折率だけになる
#[test]
fn one_number_of_a_model_glass_keeps_the_others() {
    let m = "1.8515,40.78228997348117,-0.005647402485059572";
    assert_eq!(MatKind::of(m), MatKind::Model);
    let nums = mat_nums(m).unwrap();
    assert_eq!(nums, [1.8515, 40.78228997348117, -0.005647402485059572]);
    let nd = with_mat_num(m, 0, 1.86);
    assert_eq!(nd, "1.86,40.78228997348117,-0.005647402485059572");
    let vd = with_mat_num(m, 1, 41.0);
    assert_eq!(vd, "1.8515,41,-0.005647402485059572");
    assert_eq!(with_mat_num(m, 1, 0.0), "1.8515,0");
    assert_eq!(MatKind::of("1.8515,0"), MatKind::Index);
    // 間隔の媒質の屈折率だけの字も
    assert_eq!(MatKind::of("1.33"), MatKind::Index);
    assert_eq!(with_mat_num("N-BK7", 0, 1.6), "N-BK7");
}

/// 表のセルは短い桁、書き換えの字は全部の桁。打ち直さずに決めても変わらない
#[test]
fn model_glass_cells_are_short_and_edited_in_full() {
    let full = "1.8339999999999999,37.20687841855877,-0.00042418110138653375";
    let r = Row {
        material: full.into(),
        ..Default::default()
    };
    assert_eq!(Col::Material.text(&r), "1.834, 37.21");
    assert_eq!(Col::Material.edit_text(&r), full);
    assert_eq!(commit_act(&r, 3, Col::Material, full), None);
    assert!(mat_full(full).unwrap().contains("37.20687841855877"));
    assert_eq!(
        (mat_short("N-BK7"), mat_full("N-BK7")),
        ("N-BK7".into(), None)
    );
}

/// 種類を替えたときの初めの値: モデルは今のガラスの値、カタログのガラスは一番近いガラス（文書のカタログのガラスを先に）
#[test]
fn changing_the_kind_of_a_material_keeps_its_values() {
    let g = [
        known("X@OHARA", [1.6, 40.0, 0.0]),
        known("N-BK7", [1.5168000345, 64.16733, -0.0009]),
        known("F2", [1.62004, 36.37, 0.0002]),
        known("BAD", [f64::NAN, f64::NAN, 0.0]),
    ];
    let to = |t: &str, k| to_mat_kind(t, k, &g);
    let same = |t: &str, k, want: &str| assert_eq!(to(t, k).as_deref(), Ok(want), "{t}");
    same("N-BK7", MatKind::Model, "1.5168,64.1673,-0.0009");
    same("n-bk7", MatKind::Index, "1.5168,0");
    same("1.6,40", MatKind::Catalog, "F2");
    same("1.52,0", MatKind::Catalog, "N-BK7");
    same("1.7,0", MatKind::Model, "1.7,64.17");
    same("", MatKind::Model, "1.5168,64.17");
    same("", MatKind::Catalog, "N-BK7");
    same("F2", MatKind::Air, "");
    same("F2", MatKind::Mirror, "MIRROR");
    same("1.6,40,0.01", MatKind::Model, "1.6,40,0.01");
    for t in ["N-XX", "BAD"] {
        assert!(to(t, MatKind::Model).is_err(), "{t}");
    }
    // 文書のカタログのガラスが無ければ、ほかのカタログから
    assert_eq!(
        to_mat_kind("1.5,60", MatKind::Catalog, &g[..1]).as_deref(),
        Ok("X@OHARA")
    );
    // 候補を読む前は、値の分からない物だけ断る
    assert!(to_mat_kind("F2", MatKind::Model, &[]).is_err());
    assert!(to_mat_kind("1.6,40", MatKind::Catalog, &[]).is_err());
    assert_eq!(
        to_mat_kind("", MatKind::Index, &[]).as_deref(),
        Ok("1.5168,0")
    );
}

/// 何行か選んで 1 つの数を変えると、直接指定の行のその数だけが変わる（中の面には、その数だけを書く）。種類・名前を変えると全部の行が同じ材料になる
#[test]
fn a_number_changes_only_that_number_in_the_selected_rows() {
    let row = |m: &str| Row {
        material: m.into(),
        ..Default::default()
    };
    let rows = [row("1.5,60"), row(""), row("1.6,40,0.01"), row("N-BK7")];
    let of = |t: &str, num: Option<usize>, sel: &[usize]| -> Vec<(usize, String)> {
        let acts = material_acts(&rows, 0, t, num, sel).into_iter();
        acts.map(|a| match a {
            Act::Edit { j, value, .. } => (j, value.as_str().unwrap().to_string()),
            Act::Fields { j, fields } => (j, serde_json::to_string(&fields).unwrap()),
            a => panic!("{a:?}"),
        })
        .collect()
    };
    let all = [0, 1, 2, 3];
    assert_eq!(
        of("1.55,60", Some(0), &all),
        [(0, "1.55,60".into()), (2, r#"{"nd":1.55}"#.into())]
    );
    // νd を 0 にすると種類は「屈折率だけ」に変わるが、空気・ガラスの行と、ほかの行の nd はそのまま
    assert_eq!(
        of("1.5,0", Some(1), &all),
        [(0, "1.5,0".into()), (2, "1.6,0".into())]
    );
    let same = |t: &str, js: &[usize]| -> Vec<_> { js.iter().map(|&j| (j, t.into())).collect() };
    assert_eq!(of("1.5,0", None, &all), same("1.5,0", &all));
    assert_eq!(of("N-BK7", None, &all), same("N-BK7", &[0, 1, 2]));
    assert_eq!(of("1.5,60", Some(0), &[0]), []);
}

/// 群の解除で消えるものに、置き方の全部と、状態の `set`・ピックアップで決めたものが出る
#[test]
fn ungrouping_lists_every_setting_of_the_group() {
    let lost = |group: Value, states: Value| {
        let mut g = json!({"type": "group", "id": "G", "blocks": [{"type": "lens", "id": "L1",
            "source": {"surfaces": [{"radius": 40, "medium": 1.5, "t": 4}, {"radius": 0}]}}]});
        for (k, x) in group.as_object().unwrap() {
            g[k] = x.clone();
        }
        let p: lensbench_project::Project = serde_json::from_value(json!({
            "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 8},
            "blocks": [{"type": "stop", "semi": 4}, g], "states": states
        }))
        .unwrap();
        let view = lensbench_docedit::doc_view::DocView::build(&p, None, &Default::default());
        let mut list = groups(&view, &p.states);
        assert_eq!(list.len(), 1);
        list.remove(0).1
    };
    let to = |item: &str| json!({"to": {"block": "G", "item": item}, "offset": 1});
    assert_eq!(lost(json!({}), json!([{"name": "a"}])), None);
    let own = json!({"role": "zoom", "shift": 1.5, "decenter": [0.5, 0], "tilt": [2, 0, -1], "on": false});
    assert_eq!(
        lost(own, json!([])).unwrap(),
        "role zoom, shift 1.5 mm, decenter 0.5, 0 mm, tilt 2, 0, -1°, OFF"
    );
    // 状態は 1 つにつき 1 回数え、ほかのブロックを指すピックアップは数えない
    let states = json!([
        {"name": "a", "set": {"G": {"shift": 1, "decenter": [1, 0]}}, "picks": [to("shift"), to("tilt/0"), to("tilt/2")]},
        {"name": "b", "picks": [to("shift"), {"to": {"block": "L1", "item": "decenter/0"}}]},
        {"name": "c", "set": {"G": {"on": false}, "L1": {"tilt": [1, 0, 0]}}}
    ]);
    assert_eq!(
        lost(json!({}), states).unwrap(),
        "shift in 2 states, decenter in 1 states, tilt in 1 states, ON/OFF in 1 states"
    );
}

/// 回折格子の列は溝の密度と次数、Binary 1 は偶数次の係数・次数・正規化半径・位相の項。種類を替えた面は、溝・項の無い 1 次から
#[test]
fn diffraction_values_are_columns() {
    let start = Row {
        r: 50.0,
        semi: 8.0,
        ..row_of("STANDARD")
    };
    let put = |r: &mut Row, i: u8, v: f64| {
        for (k, v) in par_fields(r, i, v).unwrap() {
            r.set(&k, &v);
        }
    };
    let mut g = start.clone();
    g.set_type("DGRATING").unwrap();
    assert_eq!((par_count(&g), g.r), (2, 50.0));
    assert_eq!([par_value(&g, 1), par_value(&g, 2)], [Some(0.0), Some(1.0)]);
    put(&mut g, 1, 600.0);
    put(&mut g, 2, -1.0);
    let p = g.phase.clone().unwrap();
    assert_eq!((p.lines, p.order), (600.0, -1.0));
    assert_eq!(mc_field(&g, Col::Par(1)), Some(("grating_lines", None)));
    let name = |r: &Row, i| config_param(r, 3, Col::Par(i));
    assert_eq!(name(&g, 1).as_deref(), Some("3.lines"));
    assert_eq!(name(&g, 2).as_deref(), Some("3.order"));
    let pick = |r: &Row, i| Col::Par(i).pick_what(&r.typ);
    assert_eq!(pick(&g, 1).as_deref(), Some("p1"));

    let mut b = start;
    b.set_type("BINARY_1").unwrap();
    assert_eq!(par_count(&b), 24);
    let label = |i| par_label("BINARY_1", i).unwrap().into_owned();
    assert_eq!([label(11), label(17)], ["Phase x1y0", "Phase x2y1"]);
    assert_eq!(
        [par_value(&b, 9), par_value(&b, 10)],
        [Some(1.0), Some(8.0)]
    );
    put(&mut b, 2, 1e-6);
    put(&mut b, 12, 30.0);
    assert!(par_fields(&b, 10, 0.0).is_err());
    let p = b.phase.clone().unwrap();
    assert_eq!((p.coef, &b.asph), (vec![0.0, 30.0], &vec![0.0, 1e-6]));
    assert_eq!(mc_field(&b, Col::Par(12)), Some(("binary1_coef", Some(1))));
    assert_eq!(name(&b, 9).as_deref(), Some("3.order"));
    assert_eq!(name(&b, 10), None);
    assert_eq!(name(&b, 12).as_deref(), Some("3.phx0y1"));
    assert_eq!(pick(&b, 9).as_deref(), Some("p0"));
    assert_eq!(pick(&b, 12).as_deref(), Some("phx0y1"));
    b.set_type("STANDARD").unwrap();
    assert!(b.phase.is_none());
}
