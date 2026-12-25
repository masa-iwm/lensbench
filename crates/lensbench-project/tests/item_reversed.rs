//! カタログの品を裏返して置く（取り込みの `reversed`）: 同じ面を手で裏返して書いた系・玉のブロックの `reversed` と同じ系に
//! なる。2 回裏返せば元に戻り、裏返せない品は理由の誤りになる

use lensbench_core::System;
use lensbench_project::{bom, expand, Env, ExpandOpts, Project, SurfOrigin};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn env() -> Env<'static> {
    Env {
        step_files: None,
        base: root().join("tests/refs"),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    }
}

/// 非球面と膜・偏心した矩形の開口、トロイドの玉
const ASPH: &str = r#"{"surfaces": [
    {"radius": 30, "conic": -1.2, "asph": [0, 2e-6, -3e-10], "semi": 8, "t": 5, "medium": "N-BK7",
     "coating": "I.98", "aperture": {"type": "rect", "hx": 6, "hy": 7, "dx": 0.5, "dy": 0.25}},
    {"radius": -80, "conic": 0.5, "shape": "toroid", "semi": 7}]}"#;
/// [`ASPH`] を手で裏返したもの
const ASPH_TURNED: &str = r#"{"surfaces": [
    {"radius": 80, "conic": 0.5, "shape": "toroid", "semi": 7, "t": 5, "medium": "N-BK7"},
    {"radius": -30, "conic": -1.2, "asph": [0, -2e-6, 3e-10], "semi": 8,
     "coating": "I.98", "aperture": {"type": "rect", "hx": 6, "hy": 7, "dx": -0.5, "dy": 0.25}}]}"#;
const F2: &str = r#"{"surfaces": [{"radius": 40, "t": 3, "medium": "F2", "semi": 9}, {"radius": 100, "semi": 8}]}"#;
const F2_TURNED: &str = r#"{"surfaces": [{"radius": -100, "t": 3, "medium": "F2", "semi": 8}, {"radius": -40, "semi": 9}]}"#;

fn lens(src: &str, rest: &str) -> String {
    format!(r#"{{"type": "lens", "source": {src}{rest}}}"#)
}

/// 品のファイル: L（玉 1 つ）、LL（空気 1・玉・空気 2・玉・空気 4）、BACK（中で裏返した玉）、NEST（品 LL を裏返した品）と、
/// 裏返せない品
fn catalog(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lb-item-rev-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("cat.json");
    let air = |t: f64| format!(r#"{{"type": "air", "t": {t}}}"#);
    let items = [
        ("L", lens(ASPH, "")),
        (
            "LL",
            [air(1.0), lens(ASPH, ""), air(2.0), lens(F2, ""), air(4.0)].join(","),
        ),
        ("BACK", lens(ASPH, r#", "reversed": true"#)),
        (
            "NEST",
            r#"{"type": "import", "reversed": true, "source": {"user": {"path": "cat.json", "item": "LL"}}}"#
                .into(),
        ),
        ("MIRROR", format!("{}, {}", lens(F2, ""), r#"{"type": "mirror"}"#)),
        ("FACES", r#"{"type": "surfaces", "surfaces": [{"semi": 5}]}"#.into()),
        ("MOVED", lens(F2, r#", "decenter": [0.1, 0]"#)),
        (
            "IDEAL",
            lens(
                r#"{"surfaces": [{"action": {"paraxial": {"f": 50}}, "t": 3, "medium": "F2"}, {}]}"#,
                "",
            ),
        ),
        ("AIR", air(1.0)),
    ];
    let mut items: Vec<String> = items
        .iter()
        .map(|(k, b)| format!(r#""{k}": {{"glass_catalogs": ["SCHOTT"], "blocks": [{b}]}}"#))
        .collect();
    // 枠付きの品と、中の玉と枠を裏返して書いた品
    for (k, rev) in [("FRAMED", ""), ("FRAMED_BACK", REV)] {
        let frame_rev = !rev.is_empty();
        let body = lens(F2, rev);
        items.push(format!(
            r#""{k}": {{"glass_catalogs": ["SCHOTT"], "blocks": [{body}], "frame_reversed": {frame_rev},
              "frame": {{"bores": [{{"z0": 0, "z1": 0.4, "diameter": 16}}, {{"z0": 0.4, "z1": 6, "diameter": 19}}],
                "outer_diameter": 25, "length": 6, "holds": {{"diameter": 18, "seat_z": 0.4}}}}}}"#
        ));
    }
    std::fs::write(&f, format!(r#"{{"items": {{{}}}}}"#, items.join(","))).unwrap();
    f
}

/// 品 item の取り込み T（rest は残りの項目）
fn item(cat: &Path, item: &str, rest: &str) -> String {
    let path = serde_json::to_string(&cat.display().to_string()).unwrap();
    format!(
        r#"{{"type": "import", "id": "T", "source": {{"user": {{"path": {path}, "item": "{item}"}}}}{rest}}}"#
    )
}

fn project(blocks: &str, more: &str) -> Project {
    Project::from_json(&format!(
        r#"{{"wavelengths": [{{"um": 0.5875618}}, {{"um": 0.4861327}}], "glass_catalogs": ["SCHOTT"],
  "fields": {{"type": "object_height", "points": [[0, 0], [1, 2]]}}, "aperture": {{"type": "epd", "value": 4}},
  "object_distance": 100, "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {blocks}]{more}}}"#
    ))
    .unwrap()
}

fn built(p: &Project, state: Option<&str>) -> Result<(System, Vec<SurfOrigin>), String> {
    let o = ExpandOpts {
        state,
        ..Default::default()
    };
    expand(p, &env(), &o)
        .map(|x| (x.system, x.map))
        .map_err(|e| e.to_string())
}

/// 面の値（形・厚さ・材料・開口・膜・偏心…の全部）と光線がビットまで同じ
fn same(a: &System, b: &System, what: &str) {
    assert_eq!(a.surfaces.len(), b.surfaces.len(), "{what}");
    for (j, (x, y)) in a.surfaces.iter().zip(&b.surfaces).enumerate() {
        assert_eq!(x, y, "{what}: surface {j}");
    }
    assert_eq!(a.pickups, b.pickups, "{what}");
    use lensbench_core::system::FieldSel;
    let (px, py) = ([0.0, 0.7, -0.5, 0.3], [0.0, 0.2, 0.6, -0.9]);
    let mut through = 0;
    for f in 0..a.fields.len() {
        for w in 0..a.wavelengths.len() {
            let t = |s: &System| {
                s.try_trace(FieldSel::Index(f), &px, &py, Some(w), None, false)
                    .unwrap()
            };
            for (ra, rb) in t(a).rays.iter().zip(&t(b).rays) {
                assert_eq!((ra.status, ra.vig), (rb.status, rb.vig), "{what}");
                assert_eq!((ra.p, ra.k, ra.opl), (rb.p, rb.k, rb.opl), "{what}");
                through += usize::from(ra.vig == 0);
            }
        }
    }
    assert!(through >= 12, "{what}: {through} rays");
}

const REV: &str = r#", "reversed": true"#;

#[test]
fn a_reversed_item_is_the_same_as_its_surfaces_written_backwards() {
    let cat = catalog("hand");
    let air = |t: f64| format!(r#"{{"type": "air", "t": {t}}}"#);
    let sys = |b: &str| {
        built(&project(&format!("{b}, {}", air(60.0)), ""), None)
            .unwrap()
            .0
    };
    let one = lens(ASPH_TURNED, "");
    same(&sys(&item(&cat, "L", REV)), &sys(&one), "one lens");
    // 複数の玉: 順が逆になり、両端の空気はその場に残る
    let two = [
        air(1.0),
        lens(F2_TURNED, ""),
        air(2.0),
        lens(ASPH_TURNED, ""),
        air(4.0),
    ]
    .join(",");
    same(&sys(&item(&cat, "LL", REV)), &sys(&two), "two lenses");
    // 2 回裏返すと元のまま
    let back = item(&cat, "BACK", REV);
    same(
        &sys(&back),
        &sys(&lens(ASPH, "")),
        "a lens reversed in the item",
    );
    same(
        &sys(&item(&cat, "NEST", "")),
        &sys(&two),
        "an item in an item",
    );
    same(
        &sys(&item(&cat, "NEST", REV)),
        &sys(&item(&cat, "LL", "")),
        "an item reversed in an item, reversed again",
    );
    // 品の枠も一緒に裏返る
    for (a, b) in [("FRAMED", "FRAMED_BACK"), ("FRAMED_BACK", "FRAMED")] {
        let (x, y) = (sys(&item(&cat, a, REV)), sys(&item(&cat, b, "")));
        same(&x, &y, a);
        assert_eq!(x.mechanics.len(), 1, "{a}");
        assert_eq!(x.mechanics, y.mechanics, "{a}");
        assert_ne!(x.mechanics, sys(&item(&cat, a, "")).mechanics, "{a}");
    }
    // 裏返すと違う系になる（上の比べが、裏返していない系どうしになっていない）
    assert_ne!(
        sys(&item(&cat, "L", "")).surfaces,
        sys(&item(&cat, "L", REV)).surfaces
    );
}

#[test]
fn a_reversed_item_follows_the_rules_of_a_reversed_lens() {
    let cat = catalog("rules");
    let edits = r#", "surface_edits": [{"surface": 0, "set": {"semi": 6.5}}, {"surface": 1, "set": {"coating": "I.5"}}]"#;
    let moved = r#", "decenter": [0.2, -0.1], "tilt": [0.5, 1, 2]"#;
    let fold = r#"{"type": "mirror", "id": "M", "fold": [45, 0], "surface": {"semi": 30}}, {"type": "air", "t": 20}, "#;
    let ret = r#", {"type": "air", "t": 15}, {"type": "mirror", "id": "M", "back": true, "surface": {"semi": 30}}"#;
    let cut = r#", {"type": "air", "t": 60}"#;
    let turn = r#", "beams": [{"name": "g", "turn": [{"block": "T", "surface": 1}, {"block": "T", "surface": 0}]}]"#;
    let state = r#", "states": [{"name": "g", "set": {"T": {"reversed": true}}}]"#;
    for (what, before, rest, after, more, st) in [
        ("edits", "", format!("{REV}{edits}"), cut, "", None),
        ("moved", "", format!("{REV}{moved}"), cut, "", None),
        ("after a mirror", fold, REV.into(), cut, "", None),
        ("way back", "", format!("{REV}{edits}"), ret, "", None),
        (
            "way back, moved",
            "",
            format!("{REV}{moved}"),
            ret,
            "",
            None,
        ),
        ("turn", "", REV.into(), cut, turn, Some("g")),
        ("state", "", String::new(), cut, state, Some("g")),
        (
            "off",
            "",
            format!(r#"{REV}, "on": false, "off": "air""#),
            cut,
            "",
            None,
        ),
    ] {
        let block = lens(ASPH, &format!(r#", "id": "T"{rest}"#));
        let got = [item(&cat, "L", &rest), block].map(|b| {
            let p = project(&format!("{before}{b}{after}"), more);
            built(&p, st).unwrap_or_else(|e| panic!("{what}: {e}"))
        });
        same(&got[0].0, &got[1].0, what);
        // 公差のくさびの面を決める裏返しの印
        let marks = |s: &System| {
            let units = s.units.iter().filter(|u| u.name == "T");
            units.map(|u| u.flipped).collect::<Vec<_>>()
        };
        assert_eq!(marks(&got[0].0), marks(&got[1].0), "{what}");
        let marked = what != "off";
        assert_eq!(marks(&got[0].0).contains(&true), marked, "{what}");
    }
}

/// 公差のくさびの面を決める裏返しの印は、品の中の玉の向きと取り込みの向きを合わせたもの（2 回裏返れば印は無い）
#[test]
fn a_lens_reversed_twice_is_not_marked_reversed() {
    let cat = catalog("twice");
    let turn = r#", "beams": [{"name": "g", "turn": [{"block": "T", "surface": 1}, {"block": "T", "surface": 0}]}]"#;
    for (more, state) in [("", None), (turn, Some("g"))] {
        for (name, rest, want) in [
            ("L", "", false),
            ("L", REV, true),
            ("BACK", "", true),
            ("BACK", REV, false),
        ] {
            let b = item(&cat, name, rest) + r#", {"type": "air", "t": 60}"#;
            let (s, _) = built(&project(&b, more), state).unwrap();
            let marks = s.units.iter().filter(|u| u.name == "T" && u.flipped);
            assert_eq!(marks.count() > 0, want, "{name}{rest}{more}");
        }
    }
}

#[test]
fn a_reversed_item_is_written_and_listed_as_reversed() {
    let cat = catalog("list");
    let p = project(&item(&cat, "L", REV), "");
    let v = serde_json::to_value(&p).unwrap();
    assert_eq!(v["blocks"][2]["reversed"], true);
    let q = project(&item(&cat, "L", ""), "");
    assert!(serde_json::to_value(&q).unwrap()["blocks"][2]
        .get("reversed")
        .is_none());
    let (s, map) = built(&p, None).unwrap();
    let faces: Vec<_> = map.iter().map(|o| o.face.clone()).collect();
    let it = bom::items(&p, &env(), &faces);
    assert!(it.iter().any(|x| x.part == "L" && x.reversed), "{it:?}");
    // .zmx に書いて読んでも、裏返した面のまま
    let txt = lensbench_formats::zmx_write::write(&s).unwrap();
    let c: Vec<f64> = s.surfaces.iter().map(|x| x.c).collect();
    assert!(
        c.contains(&(1.0 / 80.0)) && c.contains(&(-1.0 / 30.0)),
        "{c:?}"
    );
    let raw = lensbench_formats::zmx::parse_text(&txt).unwrap();
    assert_eq!(raw.surfs.len(), s.surfaces.len());
}

#[test]
fn items_that_cannot_be_reversed_say_why() {
    let cat = catalog("refuse");
    for (name, why) in [
        ("MIRROR", "it has a mirror block"),
        ("FACES", "it has a surfaces block"),
        ("MOVED", "it has a decentered or tilted lens block"),
        ("IDEAL", "it has a surface that can't be reversed"),
        ("AIR", "it has no lens"),
    ] {
        let e = built(&project(&item(&cat, name, REV), ""), None).unwrap_err();
        assert!(
            e.contains(&format!("import {name}: the item can't be reversed: {why}")),
            "{e}"
        );
    }
    let f = r#"{"type": "import", "source": {"file": {"path": "x.zmx"}}, "reversed": true}"#;
    let e = built(&project(f, ""), None).unwrap_err();
    assert!(e.contains("reversed is only for a catalog item"), "{e}");
}
