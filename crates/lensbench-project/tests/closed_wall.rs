//! 部品の長さのうち穴の無い z の範囲（閉じた壁）が光を止める: ふた・ロッド、後ろがふさがったミラーのホルダを裏向きに
//! 置いた系・往復の系。追跡・`vignetting`・`clip_point` が光線ごとに同じことも見る
use lensbench_core::mech::{as_apertures, clip_landings, clip_point, frames, vignetting};
use lensbench_core::system::FieldSel;
use lensbench_core::System;
use lensbench_project::{expand, Env, ExpandOpts, Project};

fn system(blocks: &str, mechanics: &str) -> System {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let env = Env {
        step_files: None,
        base: root.join("examples/lenses/LBP"),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    };
    let p = Project::from_json(&format!(
        r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
        "fields": {{"points": [[0, 0]]}},
        "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 60}}, {blocks}],
        "mechanics": [{mechanics}]}}"#
    ))
    .unwrap_or_else(|e| panic!("{blocks} {mechanics}: {e}"));
    expand(&p, &env, &ExpandOpts::default()).unwrap().system
}

/// 21 × 21 の瞳の格子（中心の軸の上の光線も入る）
fn pupil() -> (Vec<f64>, Vec<f64>) {
    let (mut px, mut py) = (Vec::new(), Vec::new());
    for i in 0..21 * 21 {
        let (x, y) = ((i % 21) as f64 / 10.0 - 1.0, (i / 21) as f64 / 10.0 - 1.0);
        if x * x + y * y <= 1.0 {
            px.push(x);
            py.push(y);
        }
    }
    (px, py)
}

/// 追跡で切れた面（0 は通った）を光線ごとに
fn traced(s: &System) -> Vec<usize> {
    let (px, py) = pupil();
    let t = s
        .try_trace(FieldSel::Index(0), &px, &py, None, None, false)
        .unwrap();
    t.rays.iter().map(|r| r.vig).collect()
}

/// [`traced`] と、`vignetting`・`clip_point` が同じことも見る
fn cut(s: &System) -> Vec<usize> {
    let (px, py) = pupil();
    let on = traced(s);
    let mut off = s.clone();
    off.edit(|r| {
        r.mech_clip = false;
        Ok(())
    })
    .unwrap();
    let off = off
        .try_trace(FieldSel::Index(0), &px, &py, None, None, true)
        .unwrap();
    let v = vignetting(s, &s.mechanics, &[0], &[0], &px, &py).unwrap();
    let fr = frames(s, &s.mechanics).unwrap();
    let lands = clip_landings(s, &s.mechanics, &fr);
    (0..px.len())
        .map(|i| {
            let pts = points(s, &off, i);
            let c = clip_point(&pts, &s.mechanics, &fr, &lands).map_or(0, |c| c.surface);
            assert_eq!(on[i], c, "光線 {i}");
            assert_eq!(c == 0, v[0].state[i] == 0, "光線 {i}");
            c
        })
        .collect()
}

fn all(v: &[usize]) -> bool {
    v.iter().all(|&j| j > 0)
}
fn none(v: &[usize]) -> bool {
    v.iter().all(|&j| j == 0)
}

/// 後ろがふさがったミラーのホルダ（z 0〜10 が壁）
const HOLDER: &str = r#""bores": [{"z0": 10, "z1": 15, "diameter": 25.5}], "length": 15, "outer_diameter": 30,
    "holds": {"diameter": 25.4, "seat_z": 10}"#;

/// 開いた側から光を入れる（`reversed`）と、平面・凹面・凸面のどのミラーも通る。ふさがった側からは、軸の上の光線も通らない
#[test]
fn a_mirror_holder_with_a_closed_back_stops_light_from_behind() {
    for surface in [
        r#"{"semi": 12.7}"#,
        r#"{"radius": -100, "semi": 12.7}"#,
        r#"{"radius": 100, "semi": 12.7}"#,
    ] {
        let run = |reversed: bool| {
            cut(&system(
                &format!(
                    r#"{{"type": "mirror", "id": "M", "surface": {surface}}}, {{"type": "air", "t": 40}}"#
                ),
                &format!(
                    r#"{{"name": "H", "mech": {{{HOLDER}}}, "holds": ["M"], "seat": true, "reversed": {reversed}}}"#
                ),
            ))
        };
        assert!(none(&run(true)), "{surface}");
        assert!(all(&run(false)), "{surface}");
    }
}

/// ふた: 光の通る所に置けば全部止まる。穴の端のふた・穴と穴の間の壁・穴の無い板。外形より外を通る光は切らない
#[test]
fn caps_and_plates_stop_light() {
    let air = r#"{"type": "air", "t": 60}"#;
    let at = |mech: &str, x: f64| {
        cut(&system(
            air,
            &format!(
                r#"{{"name": "C", "mech": {{{mech}}}, "on": {{"block": "stop"}}, "offset": [{x}, 0, 20]}}"#
            ),
        ))
    };
    for mech in [
        r#""bores": [{"z0": 0, "z1": 3, "diameter": 25.4}], "length": 4, "outer_diameter": 30"#,
        r#""bores": [{"z0": 1, "z1": 4, "diameter": 25.4}], "length": 4, "outer_diameter": 30"#,
        r#""bores": [{"z0": 0, "z1": 1, "diameter": 25.4}, {"z0": 2, "z1": 4, "diameter": 25.4}], "length": 4, "outer_diameter": 30"#,
        r#""bores": [], "length": 4, "outer_diameter": 30, "outline": "square""#,
    ] {
        assert!(all(&at(mech, 0.0)), "{mech}");
        assert!(none(&at(mech, 25.0)), "{mech}");
    }
    // 穴が端から端まで続く部品・つなぎ目が丸めだけ離れた穴・形の分からない部品は、今までどおり通す
    for mech in [
        r#""bores": [{"z0": 0, "z1": 4, "diameter": 25.4}], "length": 4, "outer_diameter": 30"#,
        r#""bores": [{"z0": 0, "z1": 2, "diameter": 25.4}, {"z0": 2.000001, "z1": 4, "diameter": 20}], "length": 4, "outer_diameter": 30"#,
        r#""bores": [], "length": 4"#,
    ] {
        assert!(none(&at(mech, 0.0)), "{mech}");
    }
    // 細いロッドは、当たった光線だけを止める
    let v = at(r#""bores": [], "length": 4, "outer_diameter": 6"#, 0.0);
    assert!(!all(&v) && !none(&v));
}

/// 往復: 1 回目は通り、折り返した光がふたの外形に当たる系でも、2 回目の区間で止まる
#[test]
fn a_closed_wall_stops_the_return_pass() {
    let blocks = r#"{"type": "mirror", "id": "M", "surface": {"radius": -40, "semi": 12.7}}, {"type": "air", "t": 60}"#;
    // 焦点（ミラーの手前 20 mm）の近くの細い板: 行きは周りの光が通り、帰りは絞られた光が全部当たる
    let v = cut(&system(
        blocks,
        r#"{"name": "P", "mech": {"bores": [], "length": 1, "outer_diameter": 2}, "on": {"block": "stop"}, "offset": [0, 0, 39.5]}"#,
    ));
    let image = v.iter().copied().max().unwrap();
    assert!(all(&v));
    // 行きに当たるのは板の外形の内側の光線だけ、ほかは帰りに当たる
    let first = v.iter().filter(|&&j| j < image).count();
    assert!(first > 0 && first < v.len() / 5, "{first} / {}", v.len());
}

/// 光軸を折る部品の穴は折れる点の手前までなので、その先を壁とみなさない
#[test]
fn a_folding_mount_is_not_closed_at_the_fold() {
    let s = system(
        r#"{"type": "mirror", "id": "M", "fold": [45, 0], "surface": {"semi": 18}}, {"type": "air", "t": 60}"#,
        r#"{"name": "K", "mech": {"bores": [{"z0": 0, "z1": 3, "diameter": 25.4}], "length": 30, "outer_diameter": 30,
        "holds": {"diameter": 25.5}, "fold": {"z": 15, "angle": 90, "exit": {"bores": [{"z0": 13, "z1": 15, "diameter": 25.4}], "length": 15}}},
        "holds": ["M"], "seat": true}"#,
    );
    assert!(s.mechanics.iter().all(|p| p.closed().is_empty()));
    assert!(none(&cut(&s)));
}

/// .zmx に書くときの円形開口の系でも、閉じた壁は光を止める（光の来ない所の壁は書かず、注意も出さない）
#[test]
fn closed_walls_become_obscurations() {
    let air = r#"{"type": "air", "t": 60}"#;
    let s = system(
        air,
        r#"{"name": "C", "mech": {"bores": [{"z0": 0, "z1": 3, "diameter": 25.4}], "length": 4, "outer_diameter": 6.3},
        "on": {"block": "stop"}, "offset": [0, 0, 20]}"#,
    );
    let (out, notes) = as_apertures(&s).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let pass = |v: Vec<usize>| v.iter().map(|&j| j == 0).collect::<Vec<_>>();
    let (a, b) = (pass(cut(&s)), pass(traced(&out)));
    assert!(a.contains(&true) && a.contains(&false));
    assert_eq!(a, b);
    let mirror = |reversed: bool| {
        as_apertures(&system(
            r#"{"type": "mirror", "id": "M", "surface": {"semi": 12.7}}, {"type": "air", "t": 40}"#,
            &format!(r#"{{"name": "H", "mech": {{{HOLDER}}}, "holds": ["M"], "seat": true, "reversed": {reversed}}}"#),
        ))
        .unwrap()
        .0
    };
    assert!(none(&traced(&mirror(true))));
    assert!(all(&traced(&mirror(false))));
}

/// 素子を受ける縁（保持径より細い穴）: ミラーの前にあれば縁に当たる光を切り、後ろにあれば（ミラーの面が縁の端に重なっても）
/// 切らない
#[test]
fn a_lip_behind_the_held_mirror_does_not_clip() {
    let run = |reversed: bool| {
        cut(&system(
            r#"{"type": "mirror", "id": "M", "surface": {"semi": 12.7}}, {"type": "air", "t": 40}"#,
            &format!(
                r#"{{"name": "L", "mech": {{"bores": [{{"z0": 0, "z1": 2, "diameter": 6}}, {{"z0": 2, "z1": 9, "diameter": 25.5}}],
                "length": 9, "outer_diameter": 30, "holds": {{"diameter": 25.4, "seat_z": 2}}}}, "holds": ["M"], "seat": true, "reversed": {reversed}}}"#
            ),
        ))
    };
    assert!(none(&run(true)));
    let front = run(false);
    assert!(!none(&front) && !all(&front));
}

/// 壁の真ん中がミラーの後ろにあっても、手前に出た壁は .zmx の形で光を止める。軸に斜めの部品の閉じた壁は書かずに注意を出す
#[test]
fn a_closed_wall_in_front_of_the_mirror_is_written() {
    let place = |tilt: f64| {
        system(
            r#"{"type": "mirror", "id": "M", "surface": {"semi": 12.7}}, {"type": "air", "t": 40}"#,
            &format!(
                r#"{{"name": "W", "mech": {{"bores": [{{"z0": 0, "z1": 7, "diameter": 25.4}}], "length": 11, "outer_diameter": 30}},
                "on": {{"block": "stop"}}, "offset": [0, 0, 52.5], "tilt": [{tilt}, 0, 0]}}"#
            ),
        )
    };
    let s = place(0.0);
    assert!(all(&cut(&s)));
    let (out, _) = as_apertures(&s).unwrap();
    assert!(all(&traced(&out)));
    let (_, notes) = as_apertures(&place(5.0)).unwrap();
    assert!(
        notes.iter().any(|n| n.starts_with("the closed section")),
        "{notes:?}"
    );
}

/// 追跡 `t` の光線 i の、光の通る順の点。先頭は物体からの区間の始まり（面 0）
fn points(s: &System, t: &lensbench_core::system::Trace, i: usize) -> Vec<(usize, [f64; 3])> {
    let fr = lensbench_core::mech::frames(s, &s.mechanics).unwrap();
    let lead = lensbench_core::mech::Lead::new(s, s.mechanics.iter().zip(&fr));
    let mut q: Vec<(usize, [f64; 3])> = (t.rec.iter())
        .filter(|q| q.surf >= 1)
        .map(|q| (q.surf, q.entry(i).p))
        .collect();
    q.insert(0, (0, lead.start(t.p0[i], t.k0[i], q[0].1)));
    q
}

/// 物体と先頭の面の間の穴（レンズを入れた筒の前の縁）でも切れる。無限遠・有限の物体、薄い穴・筒・閉じた壁。.zmx に書く開口の
/// 面でも同じ光線が切れる
#[test]
fn a_bore_in_front_of_the_first_surface_clips_light() {
    for object in ["", r#""object_distance": 100,"#] {
        let run = |mech: &str, z: f64| {
            let s = lens_first(
                object,
                &format!(
                    r#"{{"name": "F", "mech": {{{mech}}}, "on": {{"block": "L"}}, "offset": [0, 0, {z}]}}"#
                ),
            );
            let v = cut(&s);
            let (out, notes) = as_apertures(&s).unwrap();
            assert!(notes.is_empty(), "{object} {mech}: {notes:?}");
            let w = traced(&out);
            assert_eq!(v.len(), w.len());
            for (a, b) in v.iter().zip(&w) {
                assert_eq!(*a == 0, *b == 0, "{object} {mech}");
            }
            v
        };
        let open = |v: &[usize]| v.iter().filter(|&&j| j == 0).count() as f64 / v.len() as f64;
        let bore = |d: f64, l: f64| {
            format!(
                r#""bores": [{{"z0": 0, "z1": {l}, "diameter": {d}}}], "length": {l}, "outer_diameter": 30"#
            )
        };
        assert!(none(&run(&bore(20.0, 2.0), -10.0)), "{object}");
        for l in [1.0, 6.0] {
            let v = run(&bore(4.0, l), -10.0);
            // 面 1 で切れた光線として数える
            assert!(v.iter().all(|&j| j <= 1), "{object}");
            let f = open(&v);
            // 径 10 の光束に径 4 の穴（有限の物体は手前ほど細いので、少し多く通る）
            assert!((0.1..0.25).contains(&f), "{object}: {f}");
        }
        assert!(all(&run(
            r#""bores": [], "length": 4, "outer_diameter": 30"#,
            -10.0
        )));
    }
}

/// 先頭がレンズの系（絞りは後ろ）
fn lens_first(object: &str, mechanics: &str) -> System {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let env = Env {
        step_files: None,
        base: root.join("examples/lenses/LBP"),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    };
    let p = Project::from_json(&format!(
        r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}}, {object}
        "fields": {{"points": [[0, 0]]}},
        "blocks": [{{"type": "lens", "id": "L", "source": {{"surfaces": [
            {{"radius": 60, "t": 4, "medium": "N-BK7", "semi": 12.7}}, {{"radius": -60, "semi": 12.7}}]}}}},
          {{"type": "air", "t": 5}}, {{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 60}}],
        "mechanics": [{mechanics}]}}"#
    ))
    .unwrap_or_else(|e| panic!("{mechanics}: {e}"));
    expand(&p, &env, &ExpandOpts::default()).unwrap().system
}
