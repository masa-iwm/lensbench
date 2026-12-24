//! 傾き・偏心のあるファイルを折り曲げミラーの後ろに取り込んでも、中身の位置関係は変わらない（ミラーなしの系の鏡像）
use lensbench_core::system::{FieldSel, System};
use lensbench_project::{expand, Env, ExpandOpts, Note, Project};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const HEAD: &str =
    "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 6\nFTYP 0 0 1 1 0 0 0\n\
XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\nSURF 0\n  TYPE STANDARD\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  DISZ 1\n";

const GLASS: &str = "  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n";

/// 面 2 から後ろの面の行 v を付けた .zmx（最後の面は平面で、その後ろが像面）
fn zmx(v: &[String]) -> String {
    let mut t = HEAD.to_string();
    let end = [
        "  TYPE STANDARD\n  DISZ 2\n".to_string(),
        "  TYPE STANDARD\n  DISZ 0\n".into(),
    ];
    for (i, s) in v.iter().chain(&end).enumerate() {
        t += &format!("SURF {}\n{s}", i + 2);
    }
    t
}

/// 座標ブレーク（偏心 x・y、傾き x・y・z、順序）と厚さ
fn cb(p: [f64; 5], order: u8, t: f64) -> String {
    let [a, b, c, d, e] = p;
    format!("  TYPE COORDBRK\n  PARM 1 {a}\n  PARM 2 {b}\n  PARM 3 {c}\n  PARM 4 {d}\n  PARM 5 {e}\n  PARM 6 {order}\n  DISZ {t}\n")
}

fn face(c: f64, t: f64, more: &str) -> String {
    format!("  TYPE STANDARD\n  CURV {c}\n  DISZ {t}\n{more}")
}

/// 取り込むファイルの面の並び（名前, 面 2 から）
fn files() -> Vec<(&'static str, Vec<String>)> {
    let lens = || [face(0.0166, 8.0, GLASS), face(0.0, 0.0, "")];
    let with = |a: String, b: String| {
        let [f, g] = lens();
        vec![a, f, g, b]
    };
    vec![
        // 傾けた玉を値の戻りで元の軸に戻す
        (
            "one tilt",
            with(
                cb([0.0, 0.0, 20.0, 0.0, 0.0], 0, 0.0),
                cb([0.0, 2.736, -20.0, 0.0, 0.0], 1, -0.48),
            ),
        ),
        // 順序 0・1、z まわりの回転つき。厚さのある座標ブレーク
        (
            "both orders",
            with(
                cb([0.4, -0.3, 6.0, -4.0, 25.0], 0, 1.5),
                cb([-0.2, 0.6, -5.0, 3.0, 12.0], 1, 2.0),
            ),
        ),
        // 面の前後の傾き偏心（後ろは 前を戻す・別の値）、x・y で違う形
        (
            "surface tilts",
            vec![
                face(
                    0.0166,
                    6.0,
                    &format!("{GLASS}  SCBD 1 0 0 0.3 -0.2 4 -3 15\n  SCBD 2 1 0 -0.1 0.4 -2 1 7\n"),
                ),
                "  TYPE TOROIDAL\n  CURV -0.012\n  PARM 1 45\n  DISZ 3\n  SCBD 1 1 0 0.2 0.1 -3 2 30\n".into(),
                face(0.0, 1.0, "  SCBD 1 0 0 0 0.5 5 2 0\n"),
            ],
        ),
        // 座標の戻り（SCBD 3、向きと x・y・z）で入口の座標へ戻す
        (
            "coordinate return",
            with(
                cb([0.4, -0.3, 6.0, -4.0, 25.0], 0, 0.0),
                cb([0.0; 5], 1, 0.0) + "  SCBD 3 3 2\n",
            ),
        ),
        // 傾き・偏心のピックアップ（倍率と足す値つき）
        (
            "pickups",
            with(
                cb([0.4, -0.3, 6.0, -4.0, 25.0], 0, 0.0),
                "  TYPE COORDBRK\n  PPAR 1 2 -1 0.1 0\n  PPAR 3 2 -1 0.5 0\n  PPAR 4 2 0.5 0.2 0\n  PPAR 5 2 -1 0 0\n  PARM 6 1\n  DISZ 1\n"
                    .into(),
            ),
        ),
    ]
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lb_import_fold_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn open(d: &Path, p: &Value) -> (System, Vec<Note>) {
    let env = Env {
        step_files: None,
        base: d.to_path_buf(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let q = Project::from_json(&p.to_string()).unwrap();
    let x = expand(&q, &env, &ExpandOpts::default()).unwrap_or_else(|e| panic!("{p}: {e}"));
    (x.system, x.notes)
}

/// 絞り・空気・（fold なら折り曲げミラー・空気）・blocks・後ろの玉
fn project(blocks: &[Value], fold: bool) -> Value {
    let mut b = vec![
        json!({"type": "stop", "id": "st", "semi": 3}),
        json!({"type": "air", "id": "o1", "t": 20}),
    ];
    if fold {
        b.push(json!({"type": "mirror", "id": "F", "fold": [90, 0], "surface": {"semi": 60}}));
    }
    b.push(json!({"type": "air", "id": "o2", "t": 30}));
    b.extend_from_slice(blocks);
    b.extend([
        json!({"type": "air", "id": "o3", "t": 11}),
        json!({"type": "lens", "id": "K", "source": {"surfaces": [
            {"radius": 40, "semi": 14, "t": 4, "medium": "N-BK7"}, {"radius": -40, "semi": 14}]}}),
        json!({"type": "air", "id": "o4", "t": 30}),
    ]);
    json!({"wavelengths": [{"um": 0.55}], "glass_catalogs": ["SCHOTT"],
        "aperture": {"type": "epd", "value": 5},
        "fields": {"type": "angle", "points": [[0, 0], [0.7, 1.1]]}, "blocks": b})
}

fn import(path: &str, from: Option<usize>) -> Value {
    let mut f = json!({"path": path});
    if let Some(i) = from {
        f["from"] = json!(i);
    }
    json!({"type": "import", "id": "T", "source": {"file": f}})
}

/// 像面での光線の x・y と光路長
fn rays(s: &System) -> Vec<[f64; 3]> {
    let (px, py) = ([0.0, 0.8, 0.0, -0.5], [0.0, 0.0, 0.8, 0.4]);
    let mut v = Vec::new();
    for f in 0..s.fields.len() {
        let t = s
            .try_trace(FieldSel::Index(f), &px, &py, None, None, false)
            .unwrap();
        for r in &t.rays {
            assert!(r.status.is_ok(), "{:?}", r.status);
            v.push([r.xyz[0], r.xyz[1], r.opl]);
        }
    }
    v
}

fn congruent(a: &System, b: &System, what: &str) {
    for (i, (x, y)) in rays(a).iter().zip(rays(b)).enumerate() {
        let d = (0..3).map(|k| (x[k] - y[k]).abs()).fold(0.0, f64::max);
        assert!(d < 1e-9, "{what} 光線 {i}: {x:?} {y:?}");
    }
}

/// .zmx・それを書いた系ファイル・それを取り込んだプロジェクトのどれでも、折り曲げミラーの後ろの光線がミラーなしの系と同じ
#[test]
fn an_import_after_a_fold_is_the_mirror_image() {
    let d = dir("all");
    for (i, (name, v)) in files().into_iter().enumerate() {
        let z = format!("{i}.zmx");
        std::fs::write(d.join(&z), zmx(&v)).unwrap();
        // 前に絞りと空気を置いて取り込むプロジェクト（入れ子の取り込み）
        let mut inner = project(&[], false);
        inner["blocks"] = json!([
            {"type": "stop", "id": "s0", "semi": 30},
            import(&z, Some(2)),
        ]);
        let n = format!("{i}.json");
        std::fs::write(d.join(&n), inner.to_string()).unwrap();
        for f in [&z, &n] {
            let at = |fold| open(&d, &project(&[import(f, Some(2))], fold));
            let ((a, _), (b, notes)) = (at(false), at(true));
            congruent(&a, &b, &format!("{name} {f}"));
            assert!(notes.is_empty(), "{name} {f}: {notes:?}");
        }
    }
    std::fs::remove_dir_all(&d).ok();
}

/// 鏡の後ろの取り込みを往復する光: 面の前の傾き（後ろで戻す）が往路・復路で同じ面になる
#[test]
fn a_double_pass_through_an_import_after_a_fold() {
    let d = dir("back");
    let v = [
        face(0.0166, 6.0, GLASS) + "  SCBD 1 0 0 0.3 -0.2 4 -3 15\n  SCBD 2 0 2\n",
        face(-0.01, 3.0, "  SCBD 1 0 0 0 0.5 -2 1 0\n  SCBD 2 0 2\n"),
    ];
    std::fs::write(d.join("a.zmx"), zmx(&v)).unwrap();
    // 同じ取り込みと戻る鏡を、ビームスプリッターの透過（ミラーなし）と反射（ミラーの後）の腕に置く
    let arm = |id: &str| {
        let mut i = import("a.zmx", Some(2));
        i["id"] = json!(id);
        json!([{"type": "air", "t": 25}, i, {"type": "air", "t": 11},
            {"type": "mirror", "back": true, "surface": {"radius": -200, "semi": 25}}])
    };
    let mut p = project(&[], false);
    p["blocks"] = json!([{"type": "stop", "semi": 3}, {"type": "air", "t": 10},
        {"type": "splitter", "id": "BS", "form": "ideal", "angle": [45, 0],
            "ports": {"b": arm("B"), "c": arm("C"), "d": [{"type": "air", "t": 30}]}}]);
    let at = |path| {
        let env = Env {
            step_files: None,
            base: d.clone(),
            glass_dirs: vec![root().join("tests/glass")],
            catalog: None,
        };
        let o = ExpandOpts {
            path: Some(path),
            ..Default::default()
        };
        let q = Project::from_json(&p.to_string()).unwrap();
        expand(&q, &env, &o).unwrap().system
    };
    congruent(&at("TR"), &at("RT"), "back");
    std::fs::remove_dir_all(&d).ok();
}

/// 座標の戻り・ピックアップは、鏡の後ろでも展開した系に残って値が合う。マクロで決まる傾きは値で固定して注意を出す
#[test]
fn links_of_an_import_after_a_fold() {
    let d = dir("links");
    let all = files();
    let find = |n: &str| zmx(&all.iter().find(|f| f.0 == n).unwrap().1);
    std::fs::write(d.join("r.zmx"), find("coordinate return")).unwrap();
    std::fs::write(d.join("p.zmx"), find("pickups")).unwrap();
    let breaks = |s: &System| -> Vec<usize> {
        let j = (1..s.surfaces.len()).filter(|&j| s.surfaces[j].is_coord_break());
        j.rev().take(2).collect()
    };
    for fold in [false, true] {
        // 後ろに空気を足す厚さは座標の戻りが決める値ではなくなるので、取り込みの後ろの面までを使う
        let (s, notes) = open(&d, &project(&[import("r.zmx", Some(2))], fold));
        assert!(notes.is_empty(), "{notes:?}");
        let [out, inp] = breaks(&s)[..] else { panic!() };
        assert_eq!(
            s.surfaces[out].coord_return.unwrap().surf,
            inp,
            "fold {fold}"
        );
        // 入口の傾きを変えると、出口は変えた値で戻る（後ろは元の軸のまま）
        let q = s.param(&format!("{inp}.tx")).unwrap();
        let v = s.get_param(q).unwrap();
        let t = s.with_params(&[(q, v * 1.5)]).unwrap();
        assert_ne!(t.surfaces[out].cb(), s.surfaces[out].cb());

        let (s, notes) = open(&d, &project(&[import("p.zmx", Some(2))], fold));
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(s.pickups.len(), 4, "fold {fold}");
        let [_, inp] = breaks(&s)[..] else { panic!() };
        let sign = if fold { -1.0 } else { 1.0 };
        let q = s.param(&format!("{inp}.tx")).unwrap();
        let t = s.with_params(&[(q, sign * 8.0)]).unwrap();
        let [out, _] = breaks(&t)[..] else { panic!() };
        assert!(
            (t.surfaces[out].cb()[2] - sign * -7.5).abs() < 1e-12,
            "fold {fold}"
        );
    }
    // 戻り先が取り込んだ範囲の外なら値で固定（別の面を指さない）
    let (s, notes) = open(&d, &project(&[import("r.zmx", Some(3))], false));
    assert!(s.surfaces.iter().all(|x| x.coord_return.is_none()));
    assert!(
        notes
            .iter()
            .any(|n| n.to_string().contains("coordinate return")),
        "{notes:?}"
    );
    // 傾きがマクロの値（向きによらない）
    for f in ["sys", "Macros"] {
        std::fs::create_dir_all(d.join(f)).unwrap();
    }
    std::fs::write(d.join("Macros/LBTX.ZPL"), "SOLVERETURN 6\n").unwrap();
    let v = [
        cb([0.0, 1.0, 6.0, 0.0, 0.0], 0, 0.0) + "  PZPL 3 \"LBTX\"\n",
        face(0.0166, 8.0, GLASS),
    ];
    std::fs::write(d.join("sys/m.zmx"), zmx(&v)).unwrap();
    let at = |fold| open(&d, &project(&[import("sys/m.zmx", Some(2))], fold));
    let ((a, m), (b, n)) = (at(false), at(true));
    assert_eq!((a.macro_parms.len(), m.len()), (1, 0), "{m:?}");
    assert_eq!((b.macro_parms.len(), n.len()), (0, 1), "{n:?}");
    congruent(&a, &b, "macro");
    std::fs::remove_dir_all(&d).ok();
}
