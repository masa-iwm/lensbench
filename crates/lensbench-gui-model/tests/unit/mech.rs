//! 機構部品の説明とケラレの行の試験

use lensbench_docedit::elem::{MechExt, MechPlacement};
use lensbench_gui_model::mech::place::{
    hold, holdable, name_error, rename, takes_face, takes_seat, Place, Places,
};
use lensbench_gui_model::mech::{card, check_lines, closed_lines, dims};
use lensbench_project::SeatKind;
use serde_json::{json, Value};

/// 部品の行: 計算中・誤り・視野と波長ごとの割合・収まりの注意。無い部品は空
#[test]
fn check_lines_of_one_part() {
    assert_eq!(
        check_lines("cage", &Value::Null),
        ["Mechanical vignetting: computing…"]
    );
    assert_eq!(
        check_lines("cage", &json!({ "error": "no mechanical parts" })),
        ["Mechanical vignetting: no mechanical parts"]
    );
    // 収まりの注意はその部品（part か other）の分だけ。誤りは ⚠
    let v = json!({
        "parts": [{ "name": "cage" }],
        "results": [],
        "fit": [
            { "part": "cage", "other": null, "error": true, "message": "cage: held element protrudes" },
            { "part": "tube", "other": "cage", "error": false, "message": "tube and cage overlap" },
            { "part": "tube", "other": null, "error": false, "message": "tube only" },
        ],
    });
    let lines = check_lines("cage", &v);
    assert_eq!(
        &lines[1..],
        ["⚠ cage: held element protrudes", "tube and cage overlap"]
    );
    let v = json!({
        "parts": [{"name": "A"}, {"name": "B"}],
        "results": [{"field": 1, "wave": 2, "passed_pct": 90.0, "parts": [
            {"first_pct": 0.0, "clipped_pct": 0.0}, {"first_pct": 10.0, "clipped_pct": 12.0}]}],
    });
    assert_eq!(check_lines("B", &v)[1..], ["⚠ 1, 2: 90.0 / 10.0 (12.0)"]);
    assert!(check_lines("C", &v).is_empty());
}

/// 図の札は、名前と品番・種類・置いた所・注意（一番大きく切る割合、収まり）だけ
#[test]
fn the_card_on_the_figure_is_short() {
    let parts = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/lenses/LBP/parts.json"
    );
    let m: MechPlacement = serde_json::from_value(json!({"name": "cage", "on": {"block": "L1"},
        "holds": ["L1"], "source": {"user": {"path": parts, "item": "CP-30"}}}))
    .unwrap();
    let plain = card(&m, &Value::Null);
    assert_eq!(plain[..2], ["cage  CP-30", "Cage plate"], "{plain:?}");
    assert_eq!(plain[2..], [m.placement()]);
    let row = |pct: f64| json!({"parts": [{"clipped_pct": pct}]});
    let v = json!({"parts": [{"name": "cage"}], "results": [row(0.0), row(91.62), row(3.0)],
        "fit": [{"part": "cage", "other": null, "error": true, "message": "cage: held element protrudes"}]});
    let want = [
        "⚠ Cuts up to 91.6 % of the rays",
        "⚠ cage: held element protrudes",
    ];
    assert_eq!(card(&m, &v)[3..], want);
    let v = json!({"parts": [{"name": "cage"}], "results": [row(0.0)]});
    assert_eq!(card(&m, &v), plain);
}

/// 穴の無い z の範囲ごとに閉じた壁の注意。穴が端まであれば無し。光軸を折る部品では出さない
#[test]
fn closed_walls_are_named() {
    let lines = |t: &str| closed_lines(&serde_json::from_str(t).unwrap());
    let tube =
        r#"{"bores": [{"z0": 0, "z1": 30, "diameter": 23}], "length": 30, "outer_diameter": 30.5}"#;
    assert!(lines(tube).is_empty());
    assert_eq!(
        lines(&tube.replace(r#""z1": 30"#, r#""z1": 12"#)),
        ["⚠ No bore from z 12 to 30 mm: a closed wall that blocks the light"]
    );
    let fold = r#"{"bores": [{"z0": 0, "z1": 12, "diameter": 23}], "length": 30, "outer_diameter": 30.5,
        "holds": {"diameter": 25.4}, "fold": {"z": 12, "angle": 90, "exit": {"bores": []}}}"#;
    assert!(lines(fold).is_empty());
}

/// 置く所を替えると面の番号は残り、つなぐ・空気の中では座に合わせない。今は無い所は選び直してもらう
#[test]
fn a_part_moves_between_places() {
    let mut m: MechPlacement = serde_json::from_value(json!(
        {"name": "b", "on": {"block": "L1", "surface": 1}, "holds": ["L1", "gone"], "seat": true}
    ))
    .unwrap();
    let ids = ["L1".to_string(), "L2".to_string()];
    let (airs, prev) = (["a1".to_string()], ["a".to_string()]);
    let places = Places {
        ids: &ids,
        airs: &airs,
        prev: &prev,
    };
    assert_eq!(Place::of(&m), Place::Element("L1".into()));
    assert!(takes_seat(&m) && takes_face(&m));
    Place::Element("L2".into()).put(&mut m);
    assert_eq!((m.at(), m.face(), m.seat), ("L2", 1, true));
    for p in places.all() {
        p.put(&mut m);
        assert_eq!(Place::of(&m), p);
        assert!(!places.stale(&p), "{p:?}");
    }
    assert!(!m.seat && !takes_seat(&m) && !takes_face(&m));
    assert!(places.stale(&Place::After("b".into())));
    assert_eq!(holdable(&m, &ids), ["L1", "L2", "gone"]);
    hold(&mut m, "gone", false);
    hold(&mut m, "L2", true);
    assert_eq!(m.holds, ["L1", "L2"]);
    assert!(name_error(&[m.clone()], "b").is_some() && name_error(&[m], "").is_some());
}

/// 保持の径は一番広い穴、足す穴は最後の穴の後ろ。座を決めると「座は未確認」の印が外れる
#[test]
fn dimensions_start_from_the_bores() {
    let mut s: lensbench_project::MechSpec = serde_json::from_value(json!(
        {"length": 30, "bores": [{"z0": 0, "z1": 10, "diameter": 23}]}
    ))
    .unwrap();
    dims::add_bore(&mut s);
    assert_eq!((s.bores[1].z0, s.bores[1].z1), (10.0, 30.0));
    dims::set_holds(&mut s, true);
    let h = s.holds.as_mut().unwrap();
    assert_eq!(h.diameter, 23.0);
    h.seat_kind = SeatKind::Unverified;
    let was = s.clone();
    dims::settle_seat(&was, &mut s);
    assert_eq!(s.holds.unwrap().seat_kind, SeatKind::Unverified);
    s.holds.as_mut().unwrap().seat_z = 2.0;
    dims::settle_seat(&was, &mut s);
    assert_eq!(s.holds.unwrap().seat_kind, SeatKind::Fixed);
    for back in [false, true] {
        dims::set_end(dims::end(&mut s, back), true);
        for n in dims::end_nums(back) {
            assert_eq!((n.value)(&mut s).copied(), Some(0.0));
        }
    }
}

/// 名前を変えると、後ろにつないだ部品と部品表の利用者の欄も付いてくる。使われている名前は断って何も変えない
#[test]
fn a_new_name_is_followed_by_what_points_at_it() {
    let raw = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [{"type": "air", "t": 5.0}],
        "mechanics": [
            {"name": "tube"},
            {"name": "ring", "after": "tube"},
            {"name": "cap", "after": "ring"},
        ],
        "parts": [{"at": "tube", "note": "x"}, {"at": "ring"}],
    });
    let mut p = lensbench_project::Project::from_json(&raw.to_string()).unwrap();
    assert!(rename(&mut p, 0, "cap").is_err() && rename(&mut p, 0, "").is_err());
    assert_eq!(p.mechanics[0].name, "tube");
    rename(&mut p, 0, "barrel").unwrap();
    let after: Vec<_> = p.mechanics.iter().map(|m| m.after.as_deref()).collect();
    assert_eq!(after, [None, Some("barrel"), Some("ring")]);
    assert_eq!((&*p.parts[0].at, &*p.parts[1].at), ("barrel", "ring"));
}
