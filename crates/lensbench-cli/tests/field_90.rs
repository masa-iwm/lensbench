//! 角度の視野がちょうど 90° のときと、その前後・90° を超える視野: 値は角度について滑らかにつながる（回帰。前は 90° では
//! 計算できず、その前後 0.01° ほどでは光線が抜けた値を注意なしに出し、相対照度は 89°・90.01° でも桁の違う値を出した）

use std::path::PathBuf;
use std::process::Command;

fn run(args: &[&str]) -> (bool, String, String) {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(root)
        .args(args)
        .args(["--glass-dir", "tests/glass", "--json"])
        .env_remove("LENSBENCH_GLASSCAT")
        .env("LENSBENCH_LANG", "en")
        .output()
        .unwrap();
    (
        o.status.success(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

/// 半径 10 mm の球面のガラスの中、頂点から 4 mm に半径 0.3 mm の絞り（実光線エイミング）。横から来る光も絞りの中心を通る。
/// 視野 3 が (@X@, @Y@)
const DOME: &str = r#"VERS 140124 258 36214
MODE SEQ
UNIT MM X W X CM MR CPMM
FLOA
GCAT SCHOTT
FTYP 0 0 3 1 0 0 0 1
XFLN 0 0 @X@
YFLN 0 50 @Y@
FWGN 1 1 1
WAVM 1 0.55 1
PWAV 1
RAIM 0 2 1 1 0 0 0
SURF 0
  TYPE STANDARD
  CURV 0 0 0 0 0 ""
  DISZ INFINITY
  DIAM 0 0 0 0 1 ""
SURF 1
  TYPE STANDARD
  CURV 0.1 0 0 0 0 ""
  DISZ 4
  DIAM 0 0 0 0 1 ""
  GLAS N-BK7 0 0 1.5 60
SURF 2
  STOP
  TYPE STANDARD
  CURV 0 0 0 0 0 ""
  DISZ 20
  DIAM 0.3 1 0 0 1 ""
  GLAS N-BK7 0 0 1.5 60
SURF 3
  TYPE STANDARD
  CURV 0 0 0 0 0 ""
  DISZ 0
  DIAM 0 0 0 0 1 ""
"#;

fn dome(name: &str, x: &str, y: &str) -> String {
    dome_with(name, x, y, "")
}

fn dome_with(name: &str, x: &str, y: &str, surf1: &str) -> String {
    let curv = "  CURV 0.1 0 0 0 0 \"\"\n";
    let mut text = DOME.replace(curv, &format!("{curv}{surf1}"));
    if surf1.contains("DIAM") {
        text = text.replace("  DISZ 4\n  DIAM 0 0 0 0 1 \"\"\n", "  DISZ 4\n");
    }
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("field90_{name}_{x}_{y}.zmx"));
    std::fs::write(&p, text.replace("@X@", x).replace("@Y@", y)).unwrap();
    p.to_string_lossy().into_owned()
}

fn json(args: &[&str]) -> serde_json::Value {
    let (ok, out, err) = run(args);
    assert!(ok, "{args:?}: {err}");
    serde_json::from_str(&out).unwrap()
}

/// 視野 3 の [スポットの RMS, 主光線の像高, 波面の RMS, 相対照度]
fn values(name: &str, x: &str, y: &str) -> [f64; 4] {
    values_of(&dome(name, x, y))
}

fn values_of(f: &str) -> [f64; 4] {
    let s = json(&["spot", f, "--field", "3"]);
    let r = &s["spot"][0];
    let n = |v: &serde_json::Value| v.as_f64().unwrap_or(f64::NAN);
    // 光線は 1 本も抜けない
    let c = &r["rays"];
    let lost =
        ["vignetted", "missed", "tir", "evanescent", "aim_failed"].map(|k| c[k].as_u64().unwrap());
    assert_eq!(lost, [0; 5], "{f}: {c}");
    let w = json(&["wavefront", f, "--field", "3"]);
    let ri = json(&["relative-illumination", f, "--points", "3"]);
    [
        n(&r["rms_centroid"]),
        n(&r["chief"][0]).hypot(n(&r["chief"][1])),
        n(&w["wavefront"][0]["rms"]),
        n(&ri["relative"][2]),
    ]
}

#[test]
fn values_run_smoothly_through_90_degrees() {
    smooth("y", "", ["89", "91"]);
}

/// 面 1 が円錐面・偶数次非球面でも同じ（面をほぼ横切る光線の交点の式の、円錐定数の項と、非球面の反復の始まり）
#[test]
fn conic_and_aspheric_first_surfaces_run_smoothly_too() {
    smooth("conic", "  CONI -0.6\n", ["89.5", "90.5"]);
    smooth("oblate", "  CONI 0.5\n", ["89.5", "90.5"]);
    smooth(
        "asph",
        "  TYPE EVENASPH\n  CONI -0.6\n  PARM 2 1e-5\n",
        ["89.5", "90.5"],
    );
}

/// 面 1 がニュートン法で交点を求める面でも同じ（回帰。前は 90° ちょうどで光線が 1 本も届かず、Irregular では注意なしに
/// 像高が 1.8 倍の値を出した）。トロイダル面は x の向きの視野でも（前は 89° でも届かなかった）
#[test]
fn first_surfaces_solved_by_iteration_run_smoothly_too() {
    let near = ["89.5", "90.5"];
    smooth(
        "odd",
        "  TYPE ODDASPHE\n  PARM 3 1e-4\n  PARM 4 1e-5\n",
        near,
    );
    let zern = xdat(&[
        11.0, 10.0, 0.0, 0.0, 0.0, 1e-3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1e-3,
    ]);
    smooth(
        "zern",
        &format!("  TYPE SZERNSAG\n  PARM 0 1\n{zern}"),
        near,
    );
    let tor = "  TYPE TOROIDAL\n  PARM 1 12\n  PARM 3 1e-5\n";
    smooth("tor", tor, near);
    smooth_along("x", "tor", tor, near);
    let irr = "  TYPE IRREGULA\n  PARM 3 0.5\n  PARM 6 0.01\n  PARM 7 0.01\n  PARM 8 10\n";
    smooth("irr", irr, near);
    smooth_along("x", "irr", irr, near);
}

/// 基準の曲率が 0 で係数の項だけで曲がる面 1 も（回帰。前は 90° を超えると光が出ていく側の交点を採り、像高の符号が
/// 注意なしに逆になった）
#[test]
fn flat_based_first_surfaces_run_smoothly_too() {
    const FLAT: &str = "  CURV 0 0 0 0 0 \"\"\n";
    let near = ["89.5", "90.5"];
    for (name, rows, wide) in [
        (
            "odd_flat",
            "  TYPE ODDASPHE\n  PARM 2 0.05\n".to_string(),
            near,
        ),
        (
            "even_flat",
            "  TYPE EVENASPH\n  PARM 1 0.05\n".to_string(),
            near,
        ),
        // 頂点の曲率も 0（r⁴ の項だけ）。相対照度が 1° で 3 割変わるので狭くとる
        (
            "r4_flat",
            "  TYPE EVENASPH\n  PARM 2 0.001\n".to_string(),
            ["89.8", "90.2"],
        ),
        (
            "zern_flat",
            format!(
                "  TYPE SZERNSAG\n  PARM 0 1\n{}",
                xdat(&[4.0, 10.0, 0.0, 0.0, 0.0, 1.0])
            ),
            near,
        ),
        // 球面収差の項だけ（r⁴ の項だけの面と同じ形）。項は半径で割った座標なので、半径を決めておく
        (
            "irr_flat",
            "  TYPE IRREGULA\n  PARM 5 10\n  DIAM 10 1 0 0 1 \"\"\n".to_string(),
            ["89.8", "90.2"],
        ),
        // y² の項だけの円柱と、それを x にも回した面
        (
            "cyl_flat",
            "  TYPE TOROIDAL\n  PARM 1 0\n  PARM 2 0.05\n".to_string(),
            near,
        ),
        (
            "tor_flat",
            "  TYPE TOROIDAL\n  PARM 1 12\n  PARM 2 0.05\n".to_string(),
            near,
        ),
        // 基準の曲率が 0 でなくても、係数の項で強く曲がる面
        (
            "tor_weak",
            "  CURV 1e-3 0 0 0 0 \"\"\n  TYPE TOROIDAL\n  PARM 1 12\n  PARM 2 0.05\n".to_string(),
            near,
        ),
        // 基準の曲率が 0 でなくても、係数の項に比べてごく小さい面
        (
            "even_almost_flat",
            "  CURV 1e-9 0 0 0 0 \"\"\n  TYPE EVENASPH\n  PARM 1 0.05\n".to_string(),
            near,
        ),
    ] {
        smooth(name, &format!("{FLAT}{rows}"), wide);
    }
}

/// 90° を超えると、頂点に最も近い点で光線がまだ面の手前にあり、面の後ろ側にいる区間がその手前の短い所だけになる。そこの
/// 入る交点を取りこぼさない（回帰。前は 91° で一部の光線が注意なしに抜けて RMS が 2 割小さく、91.5° から先は値なし）
#[test]
fn flat_based_first_surfaces_keep_every_ray_beyond_90_degrees() {
    let even = "  TYPE EVENASPH\n  PARM 2 3e-4\n  DIAM 10 1 0 0 1 \"\"\n";
    let irr = "  TYPE IRREGULA\n  PARM 5 3\n  DIAM 10 1 0 0 1 \"\"\n";
    for a in ["90.8", "91", "92", "93"] {
        // 比べるのは、基準の曲率がわずかにあってふつうの道で求まる面（抜ける光線なしは values_of が見る）
        let of = |name: &str, c: &str, rows: &str| {
            let rows = format!("  CURV {c} 0 0 0 0 \"\"\n{rows}");
            values_of(&dome_with(name, "0", a, &rows))
        };
        let want = of("even_c", "1e-5", even);
        for got in [of("even_beyond", "0", even), of("irr_beyond", "0", irr)] {
            for (g, w) in got.iter().zip(want).take(3) {
                assert!((g / w - 1.0).abs() < 1e-2, "{a}: {got:?} {want:?}");
            }
        }
    }
}

/// XDAT の行（1 から）
fn xdat(v: &[f64]) -> String {
    (v.iter().enumerate())
        .map(|(i, x)| format!("  XDAT {} {x:e} 0 0 1 0 0 \"\"\n", i + 1))
        .collect()
}

/// `surf1` は面 1 に足す行、`wide` は少し離れた両側の角度（相対照度の 2 次の差が大きい面では狭くとる）
fn smooth(name: &str, surf1: &str, wide: [&str; 2]) {
    smooth_along("y", name, surf1, wide);
}

/// `axis` は視野の向き（x か y）
fn smooth_along(axis: &str, name: &str, surf1: &str, wide: [&str; 2]) {
    let at = |a: &str| {
        let (x, y) = if axis == "x" { (a, "0") } else { ("0", a) };
        values_of(&dome_with(name, x, y, surf1))
    };
    let mid = at("90");
    // すぐ隣はほとんど同じ、少し離れた両側の平均も 90° の値（2 次の差だけ）
    for (a, b, tol) in [
        ("89.99999", "90.00001", 1e-5),
        ("89.99", "90.01", 1e-5),
        (wide[0], wide[1], 5e-3),
    ] {
        let (a, b) = (at(a), at(b));
        for k in 0..4 {
            let m = 0.5 * (a[k] + b[k]);
            assert!(
                (m / mid[k] - 1.0).abs() < tol,
                "{name} {k}: {a:?} {mid:?} {b:?}"
            );
            // 角度について単調（この系では 85° から 95° までどの値も単調）
            assert!(
                (mid[k] - a[k]) * (b[k] - mid[k]) > 0.0,
                "{name} {k}: {a:?} {mid:?} {b:?}"
            );
        }
    }
}

/// 回転対称な系なので、x の向き・負の角度でも同じ像高・波面・相対照度
#[test]
fn every_direction_gives_the_same_90_degrees() {
    let y = values("dir", "0", "90");
    for (a, b) in [("90", "0"), ("-90", "0"), ("0", "-90")] {
        let v = values("dir", a, b);
        for k in 1..4 {
            assert!(
                (v[k] / y[k] - 1.0).abs() < 1e-3,
                "({a}, {b}) {k}: {v:?} {y:?}"
            );
        }
    }
}

/// 90° 以上の視野に無い近軸の量は、巨大な数でなく「無い」と出す。x・y とも 90° は向きが決まらない
#[test]
fn paraxial_quantities_of_90_degrees_are_not_defined() {
    let f = dome("parax", "0", "90");
    assert!(json(&["info", &f])["paraxial_image_height"].is_null());
    let (ok, _, err) = run(&["seidel", &f]);
    assert!(!ok && err.contains("below 90 degrees"), "{err}");
    let (ok, _, err) = run(&["spot", &dome("parax", "90", "90"), "--field", "3"]);
    assert!(!ok && err.contains("both angles are 90°"), "{err}");
}

/// 偏光の解析も 90° の前後でつながる。直線偏光 45° の瞳の図は、入射の y の偏光の符号の反転を捕まえる（偏光なしの透過率では
/// 分からない）。x の向きの視野は、90° で基底の x 軸（x の射影）の向きが裏返るが、強度と偏光の形は変わらない
#[test]
fn polarization_runs_smoothly_through_90_degrees() {
    let nums = |v: &serde_json::Value| -> Vec<f64> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap_or(f64::NAN))
            .collect()
    };
    let at = |x: &str, y: &str| {
        let f = dome("pol", x, y);
        let map = [
            "pol-pupil-map",
            &f,
            "--field",
            "3",
            "--jx",
            "1",
            "--jy",
            "1",
            "--sampling",
            "5",
        ];
        let m = json(&map);
        let mut v: Vec<f64> = ["ex", "ey", "intensity"]
            .iter()
            .flat_map(|k| nums(&m[*k]))
            .collect();
        assert_eq!(v.len(), 39, "{m}");
        let t = json(&["transmission", &f]);
        assert_eq!(t["warnings"].as_array().unwrap().len(), 0, "{t}");
        v.push(t["fields"][2]["total"].as_f64().unwrap_or(f64::NAN));
        // 1 本の光線の表の最初の道のりは、頂点の面と交わらない 90° でも有限
        let (hx, hy) = if y == "0" { ("1", "0") } else { ("0", "1") };
        let r = json(&["pol-ray-trace", &f, "--hx", hx, "--hy", hy]);
        let tau = r["surfaces"][0]["tau"].as_f64().unwrap_or(f64::NAN);
        assert!(
            tau.abs() < if x == "90" || y == "90" { 10.0 } else { 1e8 },
            "{r}"
        );
        v
    };
    for axis in ["x", "y"] {
        let on = |a: &str| if axis == "x" { at(a, "0") } else { at("0", a) };
        let mid = on("90");
        for a in ["89.99999", "90.00001"] {
            for (k, (p, q)) in on(a).iter().zip(&mid).enumerate() {
                assert!((p - q).abs() < 1e-6, "{axis} {a} {k}: {p} {q}");
            }
        }
    }
}

/// 同じ主光線の実像高で書いても、90° の前でも後でも同じ視野になる（直す前は、傾きで解いていたので 90° 以上は届かなかった）。
/// `info` の `field_values` は、その実像高と、実像高で書いた系から戻した角度
#[test]
fn real_image_heights_reach_beyond_90_degrees() {
    let near = |a: &serde_json::Value, b: f64, tol: f64| {
        let a = a.as_f64().unwrap();
        assert!((a - b).abs() < tol, "{a} {b}");
    };
    for (x, y) in [
        ("0", "70"),
        ("0", "89.9"),
        ("0", "90"),
        ("0", "90.5"),
        ("0", "92"),
        ("0", "95"),
        ("0", "-95"),
        ("95", "0"),
        ("20", "95"),
    ] {
        let f = dome("real", x, y);
        let of = |f: &str| json(&["info", f])["field_values"].clone();
        let (a, b) = (of(&f), json(&["spot", &f, "--field", "3"]));
        let (ax, ay): (f64, f64) = (x.parse().unwrap(), y.parse().unwrap());
        assert_eq!(a[2]["angle"][1].as_f64(), Some(ay));
        assert!(a[2]["object_height"].is_null());
        assert_eq!(
            a[2]["paraxial_image_height"].is_null(),
            ax.max(ay.abs()) >= 90.0
        );
        let h = |i: usize, k: usize| a[i]["real_image_height"][k].as_f64().unwrap();
        near(&b["spot"][0]["chief"][0], h(2, 0), 1e-12);
        near(&b["spot"][0]["chief"][1], h(2, 1), 1e-12);
        let text = std::fs::read_to_string(&f).unwrap();
        let text = text
            .replace("FTYP 0 0 3", "FTYP 3 0 3")
            .replace(&format!("XFLN 0 0 {x}"), &format!("XFLN 0 0 {:e}", h(2, 0)))
            .replace(
                &format!("YFLN 0 50 {y}"),
                &format!("YFLN 0 {:e} {:e}", h(1, 1), h(2, 1)),
            );
        let g = f.replace(".zmx", "_h.zmx");
        std::fs::write(&g, text).unwrap();
        let (c, d) = (of(&g), json(&["spot", &g, "--field", "3"]));
        near(&c[1]["angle"][1], 50.0, 1e-6);
        near(&c[2]["angle"][0], ax, 1e-6);
        near(&c[2]["angle"][1], ay, 1e-6);
        let rms = |v: &serde_json::Value| v["spot"][0]["rms_centroid"].as_f64().unwrap();
        assert!((rms(&d) / rms(&b) - 1.0).abs() < 1e-6, "{b} {d}");
    }
}

/// 有限の物体の系の .zmx。`aper` は開口の行、`ftyp` は FTYP の種類とテレセントリックの 2 つの数、`y` は 3 つの視野、
/// `surfs` は面ごとの曲率・厚み・ガラス（最後が絞り）
fn finite(
    name: &str,
    [aper, ftyp]: [&str; 2],
    y: [f64; 3],
    obj: f64,
    surfs: &[(f64, f64, bool)],
) -> String {
    let mut t = format!(
        "VERS 200000 0 0\nMODE SEQ\nUNIT MM X W X CM MR CPMM\n{aper}\nFTYP {ftyp} 3 1 0 0 0 1\nXFLN 0 0 0\nYFLN {:e} {:e} {:e}\n\
         FWGN 1 1 1\nWAVM 1 0.5875618 1\nPWAV 1\nSURF 0\n  TYPE STANDARD\n  CURV 0\n  DISZ {obj}\n",
        y[0], y[1], y[2]
    );
    for (i, (c, d, glass)) in surfs.iter().enumerate() {
        let stop = if i + 1 == surfs.len() { "  STOP\n" } else { "" };
        let glass = if *glass {
            "  GLAS N-BK7 0 0 1.5 60\n"
        } else {
            ""
        };
        t += &format!(
            "SURF {}\n{stop}  TYPE STANDARD\n  CURV {c}\n  DISZ {d}\n{glass}",
            i + 1
        );
    }
    t += &format!(
        "SURF {}\n  TYPE STANDARD\n  CURV 0\n  DISZ 0\n",
        surfs.len() + 1
    );
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("finite_{name}.zmx"));
    std::fs::write(&p, t).unwrap();
    p.to_string_lossy().into_owned()
}

/// 有限の物体でも、歪曲の大きい系の主光線の像高を実像高で書くと同じ視野になる（直す前は「届く実主光線がない」で止まった）。
/// 物体側テレセントリックの系も
#[test]
fn real_image_heights_of_a_near_object_with_large_distortion() {
    let two = [
        (0.0261, 3.86, true),
        (-0.0289, 21.05, false),
        (0.0204, 4.42, true),
        (-0.0075, 11.69, false),
    ];
    let one = [(0.0216, 5.3, true), (-0.0286, 48.5, false)];
    let epd = "ENPD 2\nRAIM 0 0 1 1 0 0 0";
    let na = "OBNA 0.005 0\nRAIM 0 0 1 1 0 0 0";
    for (name, aper, kinds, key, y, obj, surfs) in [
        (
            "entrance",
            epd,
            ["0 0", "3 0"],
            "angle",
            8.23,
            319.9,
            &two[..],
        ),
        (
            "telecentric",
            na,
            ["1 1", "3 1"],
            "object_height",
            13.2,
            99.3,
            &one,
        ),
    ] {
        let y = [0.0, y / 2.0, y];
        let a = finite(name, [aper, kinds[0]], y, obj, surfs);
        let v = json(&["info", &a])["field_values"].clone();
        let h = [0, 1, 2].map(|i| v[i]["real_image_height"][1].as_f64().unwrap());
        let b = finite(&format!("{name}_h"), [aper, kinds[1]], h, obj, surfs);
        let w = json(&["info", &b])["field_values"].clone();
        let rms = |f: &str, i: usize| {
            json(&["spot", f])["spot"][i]["rms_centroid"]
                .as_f64()
                .unwrap()
        };
        for i in 0..3 {
            let back = w[i][key][1].as_f64().unwrap();
            assert!((back - y[i]).abs() < 1e-6, "{name} {i}: {back} {}", y[i]);
            let r = rms(&b, i) / rms(&a, i);
            assert!((r - 1.0).abs() < 1e-6, "{name} {i}: {r}");
        }
    }
}

/// 物体高を増やすと像高が下がる視野（物体側テレセントリックの単レンズの端）の実像高は、手前の別の主光線を指すので、`field_values` に出さない
#[test]
fn field_values_leave_out_a_real_image_height_of_another_chief_ray() {
    let surfs = [(0.0073, 3.5, true), (-0.0224, 17.8, false)];
    let na = "OBNA 0.005 0\nRAIM 0 0 1 1 0 0 0";
    let a = finite("folded", [na, "1 1"], [0.0, 12.0, 23.9], 275.8, &surfs);
    let v = json(&["info", &a])["field_values"].clone();
    assert!(v[1]["real_image_height"][1].is_number(), "{v}");
    assert!(v[2]["real_image_height"].is_null(), "{v}");
    // 主光線は像面に届いている
    let s = json(&["spot", &a, "--field", "3"]);
    assert!(s["spot"][0]["chief"][1].is_number(), "{s}");
}

/// 弱い r⁴ の項だけで曲がる面 1 では、面をかすめる光が光束の縁を切り、縁に角ができる。相対照度は縁の点の数によらず、
/// 90° の前後でもなめらか（回帰。前は 128 点で最大 1.3 % ずれ、90° のすぐ近くでは 0.03〜0.1 % 揺れた）
#[test]
fn a_corner_in_the_beam_edge_does_not_shake_the_illumination() {
    let of = |r4: &str, angle: &str, rim: &str| {
        let rows = format!("  CURV 0 0 0 0 0 \"\"\n  TYPE EVENASPH\n  PARM 2 {r4}\n");
        let f = dome_with(&format!("corner{r4}_{rim}"), "0", angle, &rows);
        let v = json(&["relative-illumination", &f, "--points", "3", "--rim", rim]);
        v["relative"][2].as_f64().unwrap()
    };
    for (r4, angle) in [("1e-4", "89.99"), ("1e-4", "90.1"), ("3e-4", "90")] {
        let (a, b) = (of(r4, angle, "128"), of(r4, angle, "1000"));
        assert!((a / b - 1.0).abs() < 1e-4, "{r4} {angle}: {a} と {b}");
    }
    for r4 in ["1e-4", "3e-4"] {
        let mid = of(r4, "90", "128");
        for angle in ["89.99999", "89.9999999", "90.00001"] {
            let v = of(r4, angle, "128");
            assert!((v / mid - 1.0).abs() < 1e-4, "{r4} {angle}: {v} と {mid}");
        }
    }
}

/// アポダイゼーションの重みを求める光線が、縁の角に足した向きで解けなくても、値は出る（足した向きは細い区間の一部なので、
/// その区間を細かくしないだけ）
#[test]
fn an_unsolved_ray_near_a_corner_keeps_the_illumination() {
    let text = DOME
        .replace("FLOA\n", "FLOA\nGFAC 2.98 1\n")
        .replace(
            "  CURV 0.1 0 0 0 0 \"\"\n",
            "  CURV 0.0230 0 0 0 0 \"\"\n  TYPE EVENASPH\n  PARM 2 -1.325e-04\n",
        )
        .replace("  DIAM 0.3 1 0 0 1 \"\"\n", "  DIAM 2.0 1 0 0 1 \"\"\n")
        .replace("@X@", "0")
        .replace("@Y@", "94.424968");
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("field90_apodized_corner.zmx");
    std::fs::write(&p, text).unwrap();
    let p = p.to_string_lossy();
    for rim in ["64", "128", "200", "256"] {
        let v = json(&["relative-illumination", &p, "--points", "3", "--rim", rim]);
        let r = v["relative"][2].as_f64();
        assert!(
            r.is_some_and(|r| (r / 0.02223 - 1.0).abs() < 1e-2),
            "{rim}: {r:?} {}",
            v["warnings"]
        );
    }
}
