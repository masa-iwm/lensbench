//! 折り返し（光束の `turn`）のある系で、面の表の値の当て先が正しいか

use super::*;
use lensbench_project::{Beam, TurnFace};

/// 折り返しの面の並び turn の光束を足して選ぶ
fn with_turn(
    f: &str,
    path: Option<&str>,
    tilt: bool,
    turn: &[(usize, usize)],
) -> Harness<'static, App> {
    let r = root();
    let mut h = harness_quiet(Args {
        open: Some(r.join(format!("examples/projects/{f}.json"))),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let c = &mut h.state_mut().c;
    let ids = c.d.doc.view().ids();
    if tilt {
        let fields = Map::from_iter([("tilt".to_string(), json!([0.5, 0.0, 0.0]))]);
        let block = ids[turn[0].0].clone();
        let op = lensbench_project::doc_ops::DocOp::SetBlock { block, fields };
        c.apply_doc_ops(&[op]).unwrap();
    }
    let p = c.d.doc.truth();
    let turn = (turn.iter())
        .map(|(k, s)| {
            serde_json::from_value::<TurnFace>(json!({"block": ids[*k], "surface": s})).unwrap()
        })
        .collect();
    let mut v = p.beams.clone();
    v.push(Beam {
        name: "turned".into(),
        path: path.map(str::to_string),
        state: None,
        role: None,
        source: None,
        turn,
        analyze: true,
    });
    let ops = lensbench_docedit::beam_doc::beam_ops(&p, &v).unwrap();
    c.apply_doc_ops(&ops).unwrap();
    settle(&mut h);
    let c = &mut h.state_mut().c;
    let mut g = c.d.doc.gui_view().clone();
    g.set_beam(&c.d.doc.truth(), "turned");
    c.apply_doc_view(&[], g).unwrap();
    settle(&mut h);
    h
}

/// 表の全部の行の値を変えて組み直すと、その行が打った値になるか、断って文書が変わらない。表で変えられる厚さは断らない
#[test]
fn turned_beam_rows_take_the_value_or_refuse() {
    use lens_data::Col;
    let _g = serial();
    for (f, path, tilt, turn, want) in CASES {
        let mut h = with_turn(f, *path, *tilt, turn);
        let rows = h.state().c.d.sys.ld_rows.clone();
        let s = h.state().test_state();
        assert_eq!(s["status_error"], false, "{f} {tilt} {turn:?}: {s}");
        let before = h.state_mut().c.d.doc.truth();
        let runs = h.state().c.d.sys.elem_blocks.clone();
        let mut taken = Vec::new();
        for j in 1..rows.len() - 1 {
            let r = &rows[j];
            // 偏心・傾きの座標の行は要素の設定で変える
            if r.is_cb() {
                continue;
            }
            let t = r.t + if r.t < 0.0 { -0.5 } else { 0.5 };
            let radius = if r.r == 0.0 || r.r.is_infinite() {
                80.0
            } else {
                r.r * 1.05
            };
            for (key, col, x) in [
                ("t", Col::T, t),
                ("r", Col::R, radius),
                ("semi", Col::Semi, r.semi + 0.25),
            ] {
                // 傾けた玉の最後の面の後は座標の行で、間隔はその行が持つ（折り返しと関係がない）
                let inside = |s: &[usize; 2]| s[0] <= j && j < s[1];
                if key == "t"
                    && rows[j + 1].is_cb()
                    && (runs.iter()).any(|(_, r)| r.iter().any(inside))
                {
                    continue;
                }
                let at = format!("{f} {tilt} {turn:?} surface {j} {key}");
                let c = &mut h.state_mut().c;
                let open = c.with_ld_ctx(|_, ctx| (ctx.read_only)(j, col).is_none());
                let spans = lens_data::elem_spans(
                    &c.d.doc.view().span_ids(),
                    &c.d.sys.elem_blocks,
                    c.d.doc.view().lead_stop,
                    &c.d.sys.ld_rows,
                );
                c.surface_fields(&spans, j, Map::from_iter([(key.to_string(), json!(x))]));
                settle(&mut h);
                let changed = h.state_mut().c.d.doc.truth() != before;
                if !changed {
                    // 平面の鏡の半径のように、ブロックの側で断る値もある
                    assert!(
                        !open || key != "t",
                        "{at}: the table lets it change, but it was refused"
                    );
                    continue;
                }
                let s = h.state().test_state();
                assert_eq!(s["status_error"], false, "{at}: {s}");
                let r = &h.state().c.d.sys.ld_rows[j];
                let got = match key {
                    "t" => r.t,
                    "r" => r.r,
                    _ => r.semi,
                };
                assert!((got - x).abs() < 1e-9, "{at}: {x} became {got}");
                taken.push((j, key));
                h.state_mut().c.undo(true, 1);
                settle(&mut h);
                assert!(h.state_mut().c.d.doc.truth() == before, "{at}: undo");
            }
        }
        let gaps: Vec<usize> = (taken.iter()).filter(|x| x.1 == "t").map(|x| x.0).collect();
        assert_eq!(gaps, *want, "{f} {tilt} {turn:?}: {taken:?}");
    }
}

/// 見本・経路・折り返す玉を傾けるか・折り返す面（経路の要素の番号と面の番号）・厚さを変えられる行
type Case = (
    &'static str,
    Option<&'static str>,
    bool,
    &'static [(usize, usize)],
    &'static [usize],
);
const CASES: &[Case] = &[
    (
        "P16_twyman_green",
        Some("TR"),
        false,
        &[(1, 0)],
        &[1, 6, 12],
    ),
    (
        "P16_twyman_green",
        Some("TR"),
        false,
        &[(1, 1)],
        &[1, 6, 7, 14],
    ),
    (
        "P16_twyman_green",
        Some("TR"),
        false,
        &[(1, 1), (1, 0)],
        &[1, 6, 7, 10, 12, 18],
    ),
    ("P16_twyman_green", Some("TR"), true, &[(1, 0)], &[1, 6, 14]),
    (
        "P16_twyman_green",
        Some("TR"),
        true,
        &[(1, 1)],
        &[1, 6, 8, 16],
    ),
    // 面を直接持たない玉（ファイルの玉）
    (
        "P5_triplet_blocks",
        None,
        false,
        &[(3, 1), (3, 0)],
        &[1, 2, 4, 7, 11],
    ),
    (
        "P5_triplet_blocks",
        None,
        false,
        &[(3, 0)],
        &[1, 2, 4, 7, 11, 14],
    ),
    (
        "P5_triplet_blocks",
        None,
        false,
        &[(3, 1)],
        &[1, 2, 4, 7, 13, 16],
    ),
];
