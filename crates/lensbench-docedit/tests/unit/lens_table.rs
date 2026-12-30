//! `lensbench_docedit::lens_table` の試験: 処方の表の文字から、状態つきの文書を作る。表は作り物のレンズ（特許の値でない）

use lensbench_core::System;
use lensbench_docedit::lens_table::{
    build, read, Built, ConicMeaning, LensTable, Options, Quantity,
};
use lensbench_project::open::{OpenSpec, Source};
use serde_json::{json, Value};

/// Optical Bench のテキスト形式（有効径は nd の次、像高は対角の長さ、`AS`・`FS`・`CG` は平面の印）
const BENCH: &str = "[descriptive data]
title\tMade-up lens
[constants]
[variable distances]
Focal Length\t50.0\tundefined
F-Number\t4.0\tundefined
NA\tundefined\t0.1
Image Height\t20\t20
Magnification\t0\t-0.1
d0\tInfinity\t520.5
d6\t3.5\t1.25
d9\t2\t4.25
Bf\t38.25\t38.25
Aperture Diameter\t8.4\t8.4
[lens data]
1\t24.5\t3.2\t1.72916\t18\t54.6
2\tInfinity\t0.8\t1.64769\t18\t33.7
3\t120.5\t4.1\t\t17\t
4\t-30.25\t1.2\t1.64769\t11\t33.7
5\t24\t1.5\t\t10.5\t
6\tAS\td6\t\t8.4\t
7\t90.5\t2.75\t1.72916\t12\t54.6
8\t-21.75\t0.6\t\t12\t
9\tFS\td9\t\t11.5\t
10\tCG\t1.5\t1.5168\t22\t64.1
11\tCG\tBf\t\t22\t
[aspherical data]
4\t-30.25\t-1.5\t-1.25E-05\t3.5E-08
8\t-21.75\t0\t2.5E-06\t-4E-09\t1.5E-11
[group data]
G1\t1\t60.5
[figure]
[notes]
";

/// 特許の公報の書き方（全角の字、`−`、`×10−5`、可変間隔は別の表、非球面は `A4=`）
const JA: &str = "数値実施例１
[面データ]
面番号　Ｒ　Ｄ　ｎｄ　νｄ　有効径
物面　∞
1　24.5　3.2　1.72916　54.6　18
2　∞　0.8　1.64769　33.7　18
3　120.5　4.1　　17
*4　−30.25　1.2　1.64769　33.7　11
5　24　1.5　10.5
6(絞り)　∞　(可変)　8.4
7　90.5　2.75　1.72916　54.6　12
8*　−21.75　0.6　12
9　∞　(可変)　11.5
10　∞　1.5　1.5168　64.1　22
11　∞　BF　22
像面　∞
[非球面データ]
第4面
 K =−1.5  A 4=−1.25×10−5  A 6= 3.5×10^-8
第8面
 K = 0.00000e+000  A 4= 2.5E−06
 A 6=−4.00000e-009  A 8= 1.5e-011
[各種データ]
ズーム比　1.0
焦点距離　50.0
Ｆナンバー　4.0
像高　10
BF　38.25
絞り径　8.4
[可変間隔データ]
　無限遠　近距離
d 0　∞　520.5
d 6　3.5　1.25
d 9　2　4.25
[レンズ群データ]
群 始面 焦点距離
1 1 60.5
";

/// 表計算から貼った形（列の題つき、使わない列あり、非球面は列が面）
const SHEET: &str = "Surface number\tr\td\tMaterial\tnd\tvd\tSemi-diameter\tNote
1\t24.5\t3.2\tS-LAL18\t1.72916\t54.6\t9\t
2\t0\t0.8\tS-TIM22\t1.64769\t33.7\t9\t
3\t120.5\t4.1\t\t1.0\t\t8.5\t
4\t-30.25\t1.2\tS-TIM22\t1.64769\t33.7\t5.5\tasph
5\t24\t1.5\t\t\t\t5.25\t
6\t∞\tD6\t\t\t\t4.2\tstop
7\t90.5\t2.75\tS-LAL18\t1.72916\t54.6\t6\t
8\t-21.75\t0.6\t\t\t\t6\tasph
9\t∞\tD9\t\t\t\t5.75\t
10\t∞\t1.5\tN-BK7\t1.5168\t64.1\t11\t
11\t∞\tBf\t\t\t\t11\t

Surface\t4\t8
K\t-1.5\t0
A4\t-1.25E-05\t2.5E-06
A6\t3.5E-08\t-4E-09
A8\t0\t1.5E-11

Focal length\t50.0
F-number\t4.0
Stop diameter\t8.4
Image height\t10
D0\tinf\t520.5
D6\t3.5\t1.25
D9\t2\t4.25
Bf\t38.25\t38.25
";

fn made(text: &str) -> (LensTable, Built) {
    let t = read(text).unwrap();
    let b = build(&t, "name", Options::default()).unwrap();
    (t, b)
}

fn refused(text: &str) -> String {
    match read(text) {
        Ok(t) => build(&t, "name", Options::default()).unwrap_err(),
        Err(e) => e,
    }
}

/// 文書の状態 `state` の系
fn system(b: &Built, state: Option<&str>) -> System {
    let s = Source::Project {
        path: "x.json".into(),
        text: serde_json::to_string(&b.project).unwrap(),
        project: Box::new(b.project.clone()),
        cache: Default::default(),
    };
    let o = OpenSpec {
        cfg: 1,
        state,
        ..Default::default()
    };
    s.open(&o).unwrap().system
}

#[test]
fn three_ways_of_writing_give_the_same_project() {
    let (_, bench) = made(BENCH);
    assert_eq!(bench.project.name, "Made-up lens");
    assert_eq!(bench.states, ["inf", "520.5 mm"]);
    for (text, states) in [(JA, ["無限遠", "近距離"]), (SHEET, ["inf", "520.5 mm"])] {
        let (t, b) = made(text);
        assert_eq!(t.unread, []);
        assert_eq!(b.states, states);
        let mut p = b.project.clone();
        p.name = bench.project.name.clone();
        for (s, n) in p.states.iter_mut().zip(&bench.states) {
            s.name = n.clone();
        }
        assert_eq!(p, bench.project, "{text}");
    }
}

/// 同じ値を書いた .zmx
fn zmx(near: bool) -> String {
    let (d0, d6, d9) = match near {
        false => ("INFINITY", 3.5, 2.0),
        true => ("520.5", 1.25, 4.25),
    };
    let glass = |n: f64, v: f64| format!("  GLAS ___BLANK 1 0 {n} {v} 0 0 0 0 0 0\n");
    let (a, b) = (glass(1.72916, 54.6), glass(1.64769, 33.7));
    let k = glass(1.5168, 64.1);
    let rows: [(f64, f64, &str, f64); 11] = [
        (24.5, 3.2, &a, 9.0),
        (0.0, 0.8, &b, 9.0),
        (120.5, 4.1, "", 8.5),
        (-30.25, 1.2, &b, 5.5),
        (24.0, 1.5, "", 5.25),
        (0.0, d6, "", 4.2),
        (90.5, 2.75, &a, 6.0),
        (-21.75, 0.6, "", 6.0),
        (0.0, d9, "", 5.75),
        (0.0, 1.5, &k, 11.0),
        (0.0, 38.25, "", 11.0),
    ];
    let mut s = format!(
        "VERS 140124 258 36214\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nFLOA\nENVD 20 1 0\nGCAT SCHOTT\n\
         RAIM 0 2 1 0 0 0 0 0 0 1\nFTYP 3 0 4 3 0 0 0 1\nXFLN 0 0 0 0\nYFLN 0 5 7 10\nFWGN 1 1 1 1\n\
         WAVM 1 0.4861327 1\nWAVM 2 0.5875618 1\nWAVM 3 0.6562725 1\nPWAV 2\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0 0 0 0 0 \"\"\n  DISZ {d0}\n"
    );
    for (i, (r, t, glass, semi)) in rows.into_iter().enumerate() {
        let c = if r == 0.0 { 0.0 } else { 1.0 / r };
        let (kind, more) = match i + 1 {
            4 => (
                "EVENASPH",
                "  CONI -1.5\n  PARM 2 -1.25E-05\n  PARM 3 3.5E-08\n",
            ),
            8 => (
                "EVENASPH",
                "  PARM 2 2.5E-06\n  PARM 3 -4E-09\n  PARM 4 1.5E-11\n",
            ),
            6 => ("STANDARD", "  STOP\n"),
            _ => ("STANDARD", ""),
        };
        let clip = match i + 1 {
            6 => String::new(),
            _ => format!("  CLAP 0 {semi} 0\n"),
        };
        s += &format!(
            "SURF {}\n{more}  TYPE {kind}\n  CURV {c:?} 0 0 0 0 \"\"\n  DISZ {t}\n{glass}  DIAM {semi} 1 0 0 1 \"\"\n{clip}",
            i + 1
        );
    }
    s + "SURF 12\n  TYPE STANDARD\n  CURV 0 0 0 0 0 \"\"\n  DISZ 0\n"
}

/// 状態ごとに、同じ値を書いた .zmx と面・開口・視野・近軸の値が同じ
#[test]
fn it_is_the_system_of_the_same_values_in_zmx() {
    let (_, b) = made(BENCH);
    let dir = std::env::temp_dir().join(format!("lb-table-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (near, state) in [(false, "inf"), (true, "520.5 mm")] {
        let f = dir.join(format!("{near}.zmx"));
        std::fs::write(&f, zmx(near)).unwrap();
        let o = OpenSpec {
            cfg: 1,
            ..Default::default()
        };
        let want = lensbench_project::open::open(&f, &o).unwrap().system;
        let got = system(&b, Some(state));
        assert_eq!(want.surfaces.len(), got.surfaces.len());
        for (i, (x, y)) in want.surfaces.iter().zip(&got.surfaces).enumerate() {
            assert_eq!(
                (x.t, &x.mat, x.stop, &x.ap),
                (y.t, &y.mat, y.stop, &y.ap),
                "{state}: surface {i}"
            );
            // 像面の半直径は光線から
            if i < 12 {
                assert_eq!(x.semi, y.semi, "{state}: surface {i}");
            }
            for r in [0.0, 1.5, 4.0] {
                assert_eq!(x.shape().sag(r, 0.5), y.shape().sag(r, 0.5), "{state}: {i}");
            }
        }
        let values = |s: &System| {
            let p = s.paraxial();
            (
                s.aperture.0,
                s.aiming,
                p.epd,
                p.pmag,
                format!("{:?}", s.fields),
            )
        };
        assert_eq!(values(&want), values(&got), "{state}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn stated_values_are_compared() {
    let (t, b) = made(BENCH);
    assert_eq!(t.positions[0].values[&Quantity::ImageHeight].v, 10.0);
    let at = |i: usize, q: Quantity| {
        let mut l = b.checks[i].items.iter();
        l.find(|x| x.quantity == q).unwrap().clone()
    };
    let f = at(0, Quantity::FocalLength);
    let s = system(&b, Some("inf"));
    assert_eq!((f.value, f.stated), (s.paraxial().efl, Some(50.0)));
    // 作り物の焦点距離は 50 でない
    assert!(f.differs);
    let near = system(&b, Some("520.5 mm"));
    let m = at(1, Quantity::Magnification);
    assert_eq!((m.value, m.stated), (near.paraxial().pmag, Some(-0.1)));
    let right = BENCH.replace(
        "Focal Length\t50.0",
        &format!("Focal Length\t{:.2}", f.value),
    );
    let (_, b) = made(&right);
    assert!(!b.checks[0].items[0].differs);
}

/// 絞り径が無ければ F 値から。近距離は無限遠と同じ絞り、状態ごとの F 値はその状態の絞り
#[test]
fn the_stop_comes_from_the_f_number() {
    let text = BENCH.replace("Aperture Diameter\t8.4\t8.4\n", "");
    let (_, b) = made(&text);
    let s = system(&b, Some("inf"));
    assert!((s.paraxial().efl / s.paraxial().epd - 4.0).abs() < 1e-9);
    let near = system(&b, Some("520.5 mm"));
    let semi = |s: &System| s.surfaces[s.stop()].semi;
    assert_eq!(semi(&s), semi(&near));
    let zoom = (text.replace("d0\tInfinity\t520.5", "d0\tInfinity\tInfinity"))
        .replace("F-Number\t4.0\tundefined", "F-Number\t4.0\t5.6");
    let (_, b) = made(&zoom);
    let tele = system(&b, Some(&b.states[1]));
    assert!((tele.paraxial().efl / tele.paraxial().epd - 5.6).abs() < 1e-9);
    // 玉の面の絞りは入射瞳径で書く
    let face = (text.replace("3\t120.5", "3(stop)\t120.5")).replace("6\tAS", "6\tInfinity");
    let (_, b) = made(&face);
    let s = system(&b, Some("inf"));
    assert_eq!(s.stop(), 3);
    assert!((s.paraxial().efl / s.paraxial().epd - 4.0).abs() < 1e-9);
    let near = system(&b, Some("520.5 mm"));
    let h = |s: &System| s.paraxial().marginal.0[s.stop()];
    assert!((h(&s) - h(&near)).abs() < 1e-9, "{} {}", h(&s), h(&near));
}

/// F 値から決めた絞りが、絞りの行に書いてある径と違えば言う（F 値の確かめは、いつも合ってしまう）
#[test]
fn another_stop_diameter_than_the_row_is_told() {
    let text = BENCH.replace("Aperture Diameter\t8.4\t8.4\n", "");
    let told = |t: &str| -> Vec<String> {
        let l = made(t).1.notes.into_iter();
        l.filter(|n| n.contains("stop diameter")).collect()
    };
    let (_, b) = made(&text);
    let s = system(&b, Some("inf"));
    let d = 2.0 * s.surfaces[s.stop()].semi;
    let d = (d * 100.0).round() / 100.0;
    assert_eq!(
        told(&text),
        [format!(
            "The stop diameter is {d} mm, from the F-number (the stop row of the table has 8.4 mm)"
        )]
    );
    // 行の径と合う、行に径が無い、絞り径が位置の表にある、のどれも言わない
    assert!(told(&text.replace("d6\t\t8.4", &format!("d6\t\t{d}"))).is_empty());
    assert!(told(&text.replace("d6\t\t8.4", "d6\t\t")).is_empty());
    assert!(told(BENCH).is_empty());
}

/// 近距離が倍率か撮影距離だけで書いてある表の物体距離
#[test]
fn the_object_distance_comes_from_the_magnification_or_the_shooting_distance() {
    let text = BENCH.replace("d0\tInfinity\t520.5\n", "");
    let (_, b) = made(&text);
    let near = system(&b, Some(&b.states[1]));
    assert!((near.paraxial().pmag + 0.1).abs() < 1e-12);
    assert_eq!(b.notes.len(), 1);
    let text = text
        .replace("Magnification\t0\t-0.1\n", "")
        .replace("\nBf\t", "\n撮影距離\tInfinity\t600\nBf\t");
    let (_, b) = made(&text);
    let near = system(&b, Some(&b.states[1]));
    let total: f64 = near.surfaces.iter().map(|x| x.t).sum();
    assert!((total - 600.0).abs() < 1e-9);
}

/// 広角・望遠の表が、無限遠と近距離の 2 つに分かれている
#[test]
fn tables_of_two_focus_distances_become_four_states() {
    let at = JA.find("[可変間隔データ]").unwrap();
    let text = JA[..at].to_string()
        + "[可変間隔データ]\n無限遠\n　広角　望遠\nD6 3.5 2.5\nD9 2 3\n近距離\n　広角　望遠\nD0 520.5 610.5\nD6 1.25 2\nD9 4.25 3.5\n";
    let (t, b) = made(&text);
    assert_eq!(t.unread, []);
    assert_eq!(
        b.states,
        ["無限遠 広角", "無限遠 望遠", "近距離 広角", "近距離 望遠"]
    );
    let gaps: Vec<_> = t
        .positions
        .iter()
        .map(|p| (p.gaps[&6], p.gaps[&9]))
        .collect();
    assert_eq!(gaps, [(3.5, 2.0), (2.5, 3.0), (1.25, 4.25), (2.0, 3.5)]);
    assert!(system(&b, Some("無限遠 望遠")).infinite());
    assert_eq!(system(&b, Some("近距離 望遠")).surfaces[0].t, 610.5);
}

#[test]
fn conic_columns_of_one_plus_k() {
    let conics = |text: &str, conic: ConicMeaning| {
        let o = Options {
            conic,
            apertures: false,
        };
        let b = build(&read(text).unwrap(), "x", o).unwrap();
        let v: Value = serde_json::to_value(&b.project).unwrap();
        let l = v["blocks"].as_array().unwrap().iter();
        let l = l
            .filter_map(|b| b["source"]["surfaces"].as_array())
            .flatten();
        let k: Vec<f64> = l.filter_map(|s| s["conic"].as_f64()).collect();
        assert!(!v.to_string().contains("circular"));
        (k, b.notes.len())
    };
    assert_eq!(conics(JA, ConicMeaning::Auto), (vec![-1.5], 0));
    assert_eq!(conics(JA, ConicMeaning::OnePlusK), (vec![-2.5, -1.0], 0));
    let kappa = JA.replace("K =", "κ =");
    assert_eq!(conics(&kappa, ConicMeaning::Auto), (vec![-1.5], 1));
    // 全部 1 なら球面の書き方
    let ones = (JA.replace("K =−1.5", "κ = 1.0000")).replace("K = 0.00000e+000", "κ = 1.0000");
    assert_eq!(conics(&ones, ConicMeaning::Auto), (vec![], 1));
    assert_eq!(conics(&ones, ConicMeaning::K), (vec![1.0, 1.0], 0));
}

/// θgF の列は、モデルガラスの ΔPgF に
#[test]
fn the_partial_dispersion_column_is_used() {
    let text = "No r d nd vd θgF
1 24.5 3.2 1.5168 64.17 0.5349
2 -120.5 4.1
3(stop) ∞ 40
F-number 8
";
    let (_, b) = made(text);
    let s = system(&b, None);
    let n = |um: f64| {
        let v = serde_json::to_value(&b.project).unwrap();
        let m = &v["blocks"][0]["source"]["surfaces"][0]["medium"];
        let x = |k: &str| m[k].as_f64().unwrap_or(0.0);
        lensbench_core::glass::model_index(x("n"), x("v"), x("dpgf"), um)
    };
    let (g, f, c) = (n(0.4358343), n(0.4861327), n(0.6562725));
    assert!(
        ((g - f) / (f - c) - 0.5349).abs() < 1e-3,
        "{}",
        (g - f) / (f - c)
    );
    // 像高の無い表は軸上だけ、注意を出す
    assert_eq!((s.fields.len(), b.notes.len()), (1, 1));
}

/// 奇数次の項は Odd Asphere に、使えない次数は断る
#[test]
fn odd_terms_and_orders_out_of_range() {
    let odd = BENCH.replace(
        "4\t-30.25\t-1.5\t-1.25E-05\t3.5E-08",
        "第4面 K=0 A3=1.5E-06 A4=2E-06 A5=0",
    );
    let (_, b) = made(&odd);
    let v = serde_json::to_value(&b.project).unwrap();
    let s = &v["blocks"][2]["source"]["surfaces"][0];
    assert_eq!(s["shape"], "odd_asphere");
    assert_eq!(s["asph"], json!([0.0, 0.0, 1.5e-6, 2e-6]));
    let high = BENCH.replace(
        "8\t-21.75\t0\t2.5E-06",
        "第8面 K=0 A20=1E-30\n8\t-21.75\t0\t2.5E-06",
    );
    assert_eq!(
        refused(&high),
        "surface 8: aspheric terms up to order 20 can't be used (up to 16 here)"
    );
}

/// 読めない表は、どこがおかしいかを出して断る。読まなかった行は残す
#[test]
fn what_cannot_be_read_is_told() {
    let e = |from: &str, to: &str| refused(&BENCH.replace(from, to));
    assert_eq!(
        refused("a letter"),
        "no surface rows found (a row is: surface number, radius, thickness, nd, vd)"
    );
    assert_eq!(
        e("6\tAS", "6\tInfinity"),
        "no aperture stop found (write AS or 絞り in its row)"
    );
    assert_eq!(
        e("9\tFS", "9\tAS"),
        "2 rows are marked as the aperture stop"
    );
    assert_eq!(
        e("d9\t2\t4.25\n", ""),
        "the variable space d9 has no value for position 1"
    );
    assert_eq!(
        e("d9\t2\t4.25", "d9\t2\t4.25\t5"),
        "line 10: d0 has 2 values but the other spaces have 3"
    );
    assert_eq!(
        e("5\t24\t1.5", "5\t2A\t1.5"),
        "line 20: the radius can't be read: 5\t2A\t1.5\t\t10.5"
    );
    assert_eq!(
        e("5\t24\t1.5\t\t10.5\t\n", ""),
        "line 20: surface 6 comes after surface 4: 6\tAS\td6\t\t8.4"
    );
    assert_eq!(
        e("4\t-30.25\t1.2\t1.64769", "4\t-30.25\t1.2\t11"),
        "line 19: the refractive index is out of range (1 to 5): 4\t-30.25\t1.2\t11\t11\t33.7"
    );
    assert_eq!(
        refused("No r d ne νe\n1 10 2 1.5 60\n"),
        "line 1: refractive indices at the e line (ne) can't be read, only at the d line (nd): No r d ne νe"
    );
    let no_f = (BENCH.replace("Aperture Diameter\t8.4\t8.4\n", ""))
        .replace("F-Number\t4.0\tundefined\n", "")
        .replace("d6\t\t8.4", "d6\t\t");
    assert_eq!(
        refused(&no_f),
        "the F-number is missing (add a line such as: F-number 2.8, or the diameter of the stop in its row)"
    );
    // 面の表だけで絞りの印も無ければ、足す物を両方言う
    assert_eq!(
        refused("No r d nd vd\n1 25 5 1.62 60.3\n2 -80 90\n"),
        "no aperture stop and no F-number found (write AS or 絞り in the row of the stop, and add a line such as: F-number 2.8)"
    );
    let t = read(&BENCH.replace("[aspherical data]", "[aspherical data]\nsee below")).unwrap();
    assert_eq!(t.unread, [(28, "see below".to_string())]);
}

/// バックフォーカスの無い表は、近軸像の位置に像面を置く
#[test]
fn without_a_back_focus_the_image_is_at_the_paraxial_image() {
    let (_, b) = made(&BENCH.replace("Bf\t38.25\t38.25\n", ""));
    for c in &b.checks {
        assert!(c.paraxial_image_shift.abs() < 1e-9);
    }
    assert_eq!(b.notes.len(), 1);
}

/// 英語の公報の見出し `[Lens Data]` だけでは Optical Bench の形式と見なさない（像高はそのまま、列は nd・νd・有効径）
#[test]
fn an_english_lens_data_heading_is_not_optical_bench() {
    let text = "[Lens Data]
1 24.5 3.2 1.72916 54.6 18
2 120.5 4.1 17
3(stop) Infinity 2 8.4
4 90.5 2.75 1.72916 54.6 12
5 -21.75 40 12
[Various Data]
Focal Length 26.0
F-number 4.0
Image Height 10
";
    let (t, b) = made(text);
    assert_eq!(t.rows[0].vd, 54.6);
    let f = &serde_json::to_value(&b.project).unwrap()["fields"];
    assert_eq!(f["points"][3], json!([0.0, 10.0]));
}

/// 書いてあるのに使えない値は、誤りか、読まなかった行か、注意になる
#[test]
fn nothing_is_dropped_silently() {
    let table = |from: &str, to: &str| {
        assert!(JA.contains(from), "{from}");
        JA.replace(from, to)
    };
    let unread = |text: &str| -> Vec<String> {
        let t = read(text).unwrap();
        t.unread.into_iter().map(|u| u.1).collect()
    };
    let plain = made(JA).0;
    // 非球面の見出しは `[非球面]` だけでもよい
    assert_eq!(made(&table("[非球面データ]", "[非球面]")).0, plain);
    // 知らない見出しの下の行
    let text = table("[各種データ]", "[ほかの値]\n12 34\n[各種データ]");
    assert_eq!(unread(&text), ["12 34"]);
    // 面の表に無い面の非球面、係数の無い印
    assert!(refused(&table("第4面", "第14面")).contains("surface 14"));
    let (_, b) = made(&table("9　∞　(可変)", "9*　∞　(可変)"));
    assert!(
        b.notes.iter().any(|n| n.contains("surface 9 is marked")),
        "{:?}",
        b.notes
    );
    // `=` の行の残りの数、前と違う値の 2 つ目
    let base = "[面データ]\n1 24.5 3 1.7 50\n2(絞り) -30 d2\nFナンバー 4.0\n";
    for line in [
        "d2 = 3.5 - 1.25",
        "D2 = 3.5 (INF) 1.25 (MOD)",
        "Fナンバー 5.6",
    ] {
        assert_eq!(unread(&format!("{base}{line}")), [line]);
    }
    for line in ["f = 50.0 mm Fno = 4.0", "Fナンバー 4.0"] {
        assert_eq!(unread(&format!("{base}{line}")), [""; 0]);
    }
    // 数の後ろに字が付いて読めない値は、状態の名前にせず、読まなかった行に
    let zoom = "[各種データ]\n 広角端 望遠端\n焦点距離 24.0 70.0\nd2 3.5 1.25\n";
    let known = "[面データ]\n1 24.5 3 1.7 50\n2(絞り) -30 d2\n";
    let good = read(&format!("{known}{zoom}")).unwrap();
    for line in [
        "Fナンバー 4.0x",
        "Fナンバー 4.0 5.6x",
        "Fナンバー\t4.0x\t5.6x",
        "Fno = 4.0x",
        "Fno. 1:2.8",
        "像高 21.6mm 21.6mm",
    ] {
        for text in [
            format!("{known}{line}\n{zoom}"),
            format!("{known}{zoom}{line}\n"),
            format!("{known}{}", zoom.replace("焦点", &format!("{line}\n焦点"))),
        ] {
            let t = read(&text).unwrap();
            assert_eq!(t.positions, good.positions, "{text}");
            assert_eq!(t.unread.len(), 1, "{text}: {:?}", t.unread);
            assert_eq!(t.unread[0].1, line);
        }
    }
    // 読めた値は使い、読めなかった値があることを知らせる
    let line = "f = 50.0 Fno = 4.0x 2ω = 46.8";
    let t = read(&format!("{base}{line}")).unwrap();
    assert_eq!(t.unread[0].1, line);
    assert_eq!(t.positions[0].values.len(), 3);
    // 値の題の無い状態の名前は、数と字の混ざったものでもよい
    let t = read(&format!(
        "{known}{}",
        zoom.replace("広角端 望遠端", "24mm 1.5m")
    ))
    .unwrap();
    let titles: Vec<&str> = t.positions.iter().map(|p| p.title.as_str()).collect();
    assert_eq!((titles, t.unread), (vec!["24mm", "1.5m"], vec![]));
    // θgF の欄に有効径が入る行
    let gapped = "No r d nd vd θgF 有効径\n1 24.5 3 1.7 50 0.55 18\n2 -30 1 1.6 33.7 11\n";
    assert!(refused(gapped).contains("out of range (0.4 to 0.8)"));
}

/// 表の途中の `* 非球面` は印の説明、番号と一緒に書いた像面・物体は面にしない
#[test]
fn rows_that_are_not_surfaces() {
    let base = "[面データ]
1 24.5 3 1.7 50 18
2 -30 2 18
3(絞り) ∞ 40 8
Fナンバー 4.0
";
    let plain = made(base).0;
    let with = |from: &str, to: &str| made(&base.replace(from, to)).0;
    assert_eq!(with("2 -30", "* 非球面\n2 -30").rows, plain.rows);
    assert_eq!(with("Fナ", "4(像面) ∞\nFナ").rows, plain.rows);
    let t = with("1 24.5", "0 ∞ 520.5\n1 24.5");
    assert_eq!((&t.rows, t.object), (&plain.rows, Some(520.5)));
    let t = with("1 24.5", "0 ∞ ∞\n1 24.5");
    assert_eq!(t.rows, plain.rows);
    assert!(refused(&base.replace("2 -30 2", "2 -30 ∞")).contains("infinite"));
}

/// バックフォーカスの無い表の撮影距離は、近軸像までの長さ
#[test]
fn the_shooting_distance_without_a_back_focus() {
    let text = "[面データ]
1 24.5 3 1.7 50 18
2 -30 2 18
3(絞り) ∞ Bf 8
Fナンバー 4.0
撮影距離 ∞ 400
";
    let (_, b) = made(text);
    let whole = |i: usize| {
        let of = b.checks[i].items.iter();
        of.clone()
            .find(|x| x.quantity == Quantity::ObjectToImage)
            .cloned()
    };
    assert!(whole(0).is_none());
    let w = whole(1).unwrap();
    assert!(
        (w.value - 400.0).abs() < 1e-6 && w.stated == Some(400.0) && !w.differs,
        "{w:?}"
    );
    assert!(b.checks[1].paraxial_image_shift.abs() < 1e-6);
    // 等倍より近くには届かない
    assert!(refused(&text.replace("400", "40")).contains("object to image distance"));
}
