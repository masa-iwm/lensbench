//! 玉・鏡・機構部品を大域の座標に置く（`at`）: 並びで置いた系と同じ所に面・部品が来る
use lensbench_core::math::{mm, transpose, xyz_angles};
use lensbench_core::System;
use lensbench_project::{expand, Env, ExpandOpts, Project};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn env() -> Env<'static> {
    Env {
        step_files: None,
        base: root(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    }
}

/// 絞りの後にブロック blocks を並べ、機構部品 mechanics を置いた系
fn sys(blocks: &str, mechanics: &str) -> Result<System, String> {
    let txt = format!(
        r#"{{"wavelengths": [{{"um": 0.5876}}], "glass_catalogs": ["SCHOTT"], "aperture": {{"type": "epd", "value": 6}},
          "fields": {{"points": [[0, 0], [0, 2]]}},
          "blocks": [{{"type": "stop", "id": "S"}}, {blocks}], "mechanics": [{mechanics}]}}"#
    );
    let p = Project::from_json(&txt).map_err(|e| e.to_string())?;
    expand(&p, &env(), &ExpandOpts::default())
        .map(|x| x.system)
        .map_err(|e| e.to_string())
}

fn lens(id: &str, more: &str) -> String {
    format!(
        r#"{{"type": "lens", "id": "{id}"{more}, "source": {{"surfaces": [
          {{"radius": 40, "t": 4, "medium": "N-BK7", "semi": 6}}, {{"radius": -60, "semi": 6}}]}}}}"#
    )
}

fn mirror(id: &str, more: &str) -> String {
    format!(r#"{{"type": "mirror", "id": "{id}"{more}, "surface": {{"semi": 10}}}}"#)
}

/// 系 s の面（名前）の大域の座標
fn frame(s: &System, name: &str) -> ([f64; 3], [[f64; 3]; 3]) {
    let j = s.find_surface(name).unwrap();
    let f = s.frames().surf[j].unwrap();
    (f.o, f.r)
}

fn close(a: ([f64; 3], [[f64; 3]; 3]), b: ([f64; 3], [[f64; 3]; 3]), what: &str) {
    for i in 0..3 {
        assert!(
            (a.0[i] - b.0[i]).abs() < 1e-9,
            "{what}: o {:?} {:?}",
            a.0,
            b.0
        );
        for k in 0..3 {
            assert!(
                (a.1[i][k] - b.1[i][k]).abs() < 1e-12,
                "{what}: r {:?} {:?}",
                a.1,
                b.1
            );
        }
    }
}

/// 系 s の面 name の座標を `at` の書き方に（大域の座標は面 1 の前、光の進む向きが z。back なら面の z は光と逆）
fn at_of(s: &System, name: &str, back: bool) -> String {
    let fr = s.frames();
    let (o, r) = frame(s, name);
    let ot = transpose(&fr.obj.r);
    let d = [o[0] - fr.obj.o[0], o[1] - fr.obj.o[1], o[2] - fr.obj.o[2]];
    let o = lensbench_core::math::mv(&ot, d);
    let mut r = mm(&ot, &r);
    if back {
        r = mm(&r, &[[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]]);
    }
    let t = xyz_angles(&r);
    format!(
        r#", "at": {{"o": [{}, {}, {}], "tilt": [{}, {}, {}]}}"#,
        o[0], o[1], o[2], t[0], t[1], t[2]
    )
}

#[test]
fn a_lens_placed_with_at_sits_where_the_path_puts_it() {
    // 軸の上: 前の空気の長さは効かない
    let want = sys(
        &format!(
            r#"{{"type": "air", "t": 10}}, {}, {{"type": "air", "t": 20}}"#,
            lens("L", "")
        ),
        "",
    )
    .unwrap();
    let at = r#", "at": {"o": [0, 0, 10]}"#;
    let got = sys(
        &format!(
            r#"{{"type": "air", "t": 99}}, {}, {{"type": "air", "t": 20}}"#,
            lens("L", at)
        ),
        "",
    )
    .unwrap();
    for n in ["L:0", "L:1"] {
        close(frame(&want, n), frame(&got, n), n);
    }
    close(frame(&want, "L:1"), frame(&got, "L:1"), "L:1");
    let img = |s: &System| {
        let f = s.frames().surf[s.image()].unwrap();
        (f.o, f.r)
    };
    close(img(&want), img(&got), "image");
    // 偏心・傾きを付けた玉と同じ所（後ろの軸は玉の軸の上に続く）
    let moved = sys(
        &format!(
            r#"{{"type": "air", "t": 10}}, {}"#,
            lens("L", r#", "decenter": [0, 2], "tilt": [3, -2, 0]"#)
        ),
        "",
    )
    .unwrap();
    let got = sys(&lens("L", &at_of(&moved, "L:0", false)), "").unwrap();
    for n in ["L:0", "L:1"] {
        close(frame(&moved, n), frame(&got, n), n);
    }
    // 偏心・傾きとは一緒に書けない。折り返し・戻る道も不可
    let e = sys(
        &lens("L", r#", "at": {"o": [0, 0, 1]}, "tilt": [1, 0, 0]"#),
        "",
    )
    .unwrap_err();
    assert!(e.contains("at can't be used with decenter or tilt"), "{e}");
    // 偏心・傾けた群、空気で残す群の中にも置けない
    for g in [r#""tilt": [1, 0, 0]"#, r#""on": false, "off": "air""#] {
        let body = format!(
            r#"{{"type": "group", "id": "G", {g}, "blocks": [{}]}}"#,
            lens("L", at)
        );
        let e = sys(&body, "").unwrap_err();
        assert!(
            e.contains("can't be inside a decentered or tilted block"),
            "{e}"
        );
    }
    // BS も同じ
    let bs =
        r#"{"type": "splitter", "id": "B", "form": "ideal", "size": 10, "at": {"o": [0, 0, 5]}}"#;
    let e = sys(
        &format!(r#"{{"type": "group", "id": "G", "tilt": [1, 0, 0], "blocks": [{bs}]}}"#),
        "",
    )
    .unwrap_err();
    assert!(
        e.contains("BS B: a BS placed in global coordinates (at) can't be inside"),
        "{e}"
    );
    let e = sys(
        &format!(
            r#"{}, {{"type": "air", "t": 5}}, {}"#,
            lens("L", at),
            mirror("M", r#", "back": true"#)
        ),
        "",
    )
    .unwrap_err();
    assert!(
        e.contains("a lens placed in global coordinates (at) can't be on the return path"),
        "{e}"
    );
}

#[test]
fn a_mirror_placed_with_at_folds_like_fold() {
    // 1 枚目は傾いた鏡（大域の軸の向き）、2 枚目は反転した空間の鏡
    let after = format!(
        r#"{{"type": "air", "t": 40}}, {}, {{"type": "air", "t": 20}}"#,
        lens("L", "")
    );
    let fold = |a: &str, b: &str| {
        format!(
            r#"{{"type": "air", "t": 30}}, {}, {{"type": "air", "t": 25}}, {}, {after}"#,
            mirror("M1", a),
            mirror("M2", b)
        )
    };
    for (f1, f2) in [
        ([45.0, 0.0], [-45.0, 0.0]),
        ([30.0, 0.0], [0.0, 20.0]),
        ([0.0, 40.0], [10.0, 0.0]),
    ] {
        let want = sys(
            &fold(
                &format!(r#", "fold": [{}, {}]"#, f1[0], f1[1]),
                &format!(r#", "fold": [{}, {}]"#, f2[0], f2[1]),
            ),
            "",
        )
        .unwrap();
        let a1 = at_of(&want, "M1:0", false);
        let a2 = at_of(&want, "M2:0", true);
        let got = sys(&fold(&a1, &a2), "").unwrap();
        for n in ["M1:0", "M2:0", "L:0", "L:1"] {
            close(
                frame(&want, n),
                frame(&got, n),
                &format!("{f1:?} {f2:?} {n}"),
            );
        }
        // 2 枚目だけ at
        let got = sys(
            &fold(&format!(r#", "fold": [{}, {}]"#, f1[0], f1[1]), &a2),
            "",
        )
        .unwrap();
        close(frame(&want, "L:1"), frame(&got, "L:1"), "M2 only");
    }
    let e = sys(
        &mirror("M", r#", "fold": [45, 0], "at": {"o": [0, 0, 1]}"#),
        "",
    )
    .unwrap_err();
    assert!(
        e.contains("a mirror placed in global coordinates (at) can't have fold"),
        "{e}"
    );
    // 光軸と平行になる角はエラー（前は当たらない光を桁落ちした座標で追っていた）
    for f in ["[30, 90]", "[90, 0]", "[-90, 20]"] {
        let e = sys(&mirror("M", &format!(r#", "fold": {f}"#)), "").unwrap_err();
        assert!(e.contains("parallel to the optical axis"), "{f}: {e}");
    }
    assert!(sys(&mirror("M", r#", "fold": [45, 0]"#), "").is_ok());
    // 光が鏡の裏から来る
    let e = sys(
        &mirror("M", r#", "at": {"o": [0, 0, 1], "tilt": [180, 0, 0]}"#),
        "",
    )
    .unwrap_err();
    assert!(e.contains("the beam doesn't head into the mirror"), "{e}");
}

#[test]
fn a_mech_part_placed_with_at_sits_where_on_puts_it() {
    let blocks = format!(
        r#"{{"type": "air", "t": 10}}, {}, {{"type": "air", "t": 20}}"#,
        lens("L", r#", "tilt": [2, 0, 0]"#)
    );
    let tube = r#""name": "tube", "mech": {"bores": [{"z0": 0, "z1": 8, "diameter": 14}], "length": 8, "outer_diameter": 18}"#;
    let want = sys(&blocks, &format!(r#"{{{tube}, "on": {{"block": "L", "surface": 1}}, "offset": [0, 1, 2], "tilt": [0, 5, 0]}}"#)).unwrap();
    let wf = lensbench_core::mech::frames(&want, &want.mechanics).unwrap()[0];
    // 部品の座標を大域（面 1 の前）で at に書く
    let fr = want.frames();
    let ot = transpose(&fr.obj.r);
    let d = [
        wf.0[0] - fr.obj.o[0],
        wf.0[1] - fr.obj.o[1],
        wf.0[2] - fr.obj.o[2],
    ];
    let o = lensbench_core::math::mv(&ot, d);
    let t = xyz_angles(&mm(&ot, &wf.1));
    let at = format!(
        r#""at": {{"o": [{}, {}, {}], "tilt": [{}, {}, {}]}}"#,
        o[0], o[1], o[2], t[0], t[1], t[2]
    );
    let got = sys(&blocks, &format!("{{{tube}, {at}}}")).unwrap();
    let gf = lensbench_core::mech::frames(&got, &got.mechanics).unwrap()[0];
    close(wf, gf, "tube");
    let e = sys(
        &blocks,
        &format!(r#"{{{tube}, {at}, "offset": [0, 0, 1]}}"#),
    )
    .unwrap_err();
    assert!(e.contains("at can't be used with offset or tilt"), "{e}");
    let e = sys(
        &blocks,
        &format!(r#"{{{tube}, {at}, "on": {{"block": "L"}}}}"#),
    )
    .unwrap_err();
    assert!(
        e.contains("at can't be used with on, seat, after or gap"),
        "{e}"
    );
}

/// 今の玉・鏡の置き方（[`lensbench_project::block_frames`]）を `at` に書き、偏心・傾き・`fold` を外すと、面は同じ所に置かれる
/// （GUI で「大域に置く」を入れても系が動かない）。反転した空間の鏡・玉も
#[test]
fn block_frames_place_lenses_and_mirrors_where_they_are() {
    let blocks = |m1: &str, m2: &str, l: &str| {
        format!(
            r#"{{"type": "air", "t": 30}}, {}, {{"type": "air", "t": 25}}, {}, {{"type": "air", "t": 40}}, {}, {{"type": "air", "t": 20}}"#,
            mirror("M1", m1),
            mirror("M2", m2),
            lens("L", l)
        )
    };
    let b0 = blocks(
        r#", "fold": [45, 0]"#,
        r#", "fold": [0, -30]"#,
        r#", "decenter": [0, 1], "tilt": [2, 0, 1]"#,
    );
    let txt = format!(
        r#"{{"wavelengths": [{{"um": 0.5876}}], "glass_catalogs": ["SCHOTT"], "aperture": {{"type": "epd", "value": 6}},
          "blocks": [{{"type": "stop", "id": "S"}}, {b0}]}}"#
    );
    let p = Project::from_json(&txt).unwrap();
    let fr = lensbench_project::block_frames(&p, &env(), None).unwrap();
    assert_eq!(fr.keys().collect::<Vec<_>>(), ["L", "M1", "M2"]);
    let at = |id: &str| {
        let a = fr[id];
        format!(
            r#", "at": {{"o": [{}, {}, {}], "tilt": [{}, {}, {}]}}"#,
            a.o[0], a.o[1], a.o[2], a.tilt[0], a.tilt[1], a.tilt[2]
        )
    };
    let want = sys(&b0, "").unwrap();
    let got = sys(&blocks(&at("M1"), &at("M2"), &at("L")), "").unwrap();
    for n in ["M1:0", "M2:0", "L:0", "L:1"] {
        close(frame(&want, n), frame(&got, n), n);
    }
}
