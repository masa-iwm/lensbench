//! `lensbench_docedit::figure` の試験: 図の上の動きの読み方と、ソルブで決まる寸法（図の要素・寸法線は GUI の
//! `figure_reads_rows_like_the_elements` が見本の全部の状態で見る）

use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::figure::*;
use lensbench_docedit::gui_view::GuiView;
use lensbench_docedit::selection::{FRONT_GAP, OBJECT_GAP};
use lensbench_draw::blocks::{block_spans, spans_in};
use lensbench_draw::geom::{v2, V2};
use lensbench_draw::layout::LayoutData;
use serde_json::json;

const LEFT: V2 = v2(-1.0, 0.0);
const RIGHT: V2 = v2(1.0, 0.0);
const UP: V2 = v2(0.0, -1.0);
const DOWN: V2 = v2(0.0, 1.0);

/// 矢印キー: 光軸が斜め 45° でも ← → だけが光軸に沿い、↑ ↓ は偏心
#[test]
fn arrow_keys_follow_axis() {
    let s = std::f32::consts::FRAC_1_SQRT_2;
    let go = |u: V2, d: V2| elem_arrow(u, d, false, 1.0, 1.0);
    let slant = v2(s, -s);
    assert_eq!(go(slant, RIGHT), ElemArrow::Slide(1.0));
    assert_eq!(go(slant, LEFT), ElemArrow::Slide(-1.0));
    assert_eq!(go(slant, UP), ElemArrow::Decenter(1.0));
    // 上向きの光軸は ↑ で進む、← → は偏心
    assert_eq!(go(UP, UP), ElemArrow::Slide(1.0));
    assert!(matches!(go(UP, RIGHT), ElemArrow::Decenter(_)));
}

/// Shift（傾き）は光軸に垂直な矢印だけに効き、傾きは Shift を数えない刻みの 10 倍
#[test]
fn arrow_steps() {
    let go = |d: V2| elem_arrow(V2::X, d, true, 1.0, 0.1);
    assert_eq!(go(RIGHT), ElemArrow::Slide(1.0));
    assert_eq!(go(UP), ElemArrow::Tilt(1.0));
    assert_eq!(go(DOWN), ElemArrow::Tilt(-1.0));
    let gap = [RIGHT, UP, LEFT, DOWN].map(|d| gap_arrow(d, 0.1));
    assert_eq!(gap, [0.1, 0.1, -0.1, -0.1]);
    assert_eq!(drag_mm(10.0, 3.0), 3.33);
}

/// ソルブで決まる寸法: 要素の最後の面と、前の絞りの面の厚み。要素の中の面の厚みは寸法ではない
#[test]
fn solved_gaps_are_the_air_after_the_elements() {
    let lens = |id: &str| {
        json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": 50.0, "t": 4.0, "medium": "N-BK7"}, {"radius": -50.0}]}})
    };
    let v = json!({
        "wavelengths": [{"um": 0.5875618}],
        "aperture": {"type": "epd", "value": 5.0},
        "fields": {"type": "angle", "points": [[0.0, 0.0]]},
        "blocks": [{"type": "stop", "semi": 2.5}, {"type": "air", "t": 5.0},
            lens("L1"), {"type": "air", "t": 1.0}, lens("L2"), {"type": "air", "t": 1.0}],
    });
    let p = lensbench_docedit::doc_open::open(&v, "/".as_ref()).unwrap();
    assert_eq!(lead_semi(&p), 2.5);
    let view = DocView::build(&p, None, &GuiView::default());
    assert!(view.lead_stop);
    // 物体・絞り・L1（2・3）・L2（4・5）・像
    let spans = [Some([2, 3]), Some([4, 5])];
    let of = |solved: &[usize]| {
        let at = |j: usize| {
            solved
                .contains(&j)
                .then(|| (j as f64, 'S', "marginal".into()))
        };
        solved_gaps(&view, &spans, at)
    };
    let gaps = |s: &[usize]| of(s).iter().map(|x| (x.gap, x.value)).collect::<Vec<_>>();
    assert_eq!(gaps(&[1, 2, 3]), [(0, 3.0), (FRONT_GAP, 1.0)]);
    let one = of(&[3]);
    assert_eq!(gap_text(&view, &one, 0), "3 S");
    assert_eq!(gap_text(&view, &one, 1), "1");
    assert!(SolvedGap::find(&one, gap_before(1)).is_some());
    assert!(SolvedGap::find(&one, gap_before(0)).is_none());
}

/// 有限の物体までの寸法: 値は物体距離と先頭の空気の和、ソルブは物体面の厚みの分。無限遠では寸法が無い
#[test]
fn a_finite_object_has_a_dimension() {
    let doc = |more: serde_json::Value| {
        let mut v = json!({
            "wavelengths": [{"um": 0.5875618}],
            "aperture": {"type": "epd", "value": 5.0},
            "fields": {"type": "angle", "points": [[0.0, 0.0]]},
            "blocks": [{"type": "air", "t": 5.0},
                {"type": "lens", "id": "L1", "source": {"surfaces": [
                    {"radius": 50.0, "t": 4.0, "medium": "N-BK7"}, {"radius": -50.0}]}},
                {"type": "air", "t": 1.0}],
            "states": [{"name": "near", "system": {"object_distance": 20.0}}],
        });
        v.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        lensbench_docedit::doc_open::open(&v, "/".as_ref()).unwrap()
    };
    let view = |p: &lensbench_project::Project, on| DocView::build(p, on, &GuiView::default());
    let far = doc(json!({}));
    assert_eq!(view(&far, None).gap(OBJECT_GAP), None);
    // 状態だけが有限の物体を持つ
    assert_eq!(view(&far, Some("near")).gap(OBJECT_GAP), Some(25.0));
    let p = doc(json!({"object_distance": 395.0}));
    let v = view(&p, None);
    assert_eq!(gap_text(&v, &[], OBJECT_GAP), "400");
    let solved = |v: &DocView| {
        solved_gaps(v, &[Some([1, 2])], |j| {
            (j == 0).then(|| (12.0, 'P', "pickup".into()))
        })
    };
    let s = solved(&v);
    assert_eq!((s.len(), s[0].gap), (1, OBJECT_GAP));
    assert_eq!(gap_text(&v, &s, OBJECT_GAP), "12 P");
    assert!(solved(&view(&far, None)).is_empty());
}

/// 引く・矢印では 0 をまたがない（もう負なら負のまま）。打てば負も入る。群の移動の入る寸法も、面の間の長さが 0 の所で止まる
#[test]
fn a_moved_gap_stops_at_zero() {
    let v = json!({
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 5.0},
        "fields": {"type": "angle", "points": [[0.0, 0.0]]},
        "blocks": [{"type": "stop", "semi": 2.5}, {"type": "air", "t": 5.0},
            {"type": "group", "id": "G", "shift": 2.0, "blocks": [
                {"type": "lens", "id": "A", "source": {"surfaces": [
                    {"radius": 50.0, "t": 4.0, "medium": "N-BK7"}, {"radius": -50.0}]}}]},
            {"type": "air", "t": 7.0}],
    });
    let p = lensbench_docedit::doc_open::open(&v, "/".as_ref()).unwrap();
    let dv = DocView::build(&p, None, &GuiView::default());
    let go = |from, to| within(gap_bounds(from), to);
    assert_eq!([go(3.0, -1.0), go(3.0, 2.0)], [0.0, 2.0]);
    assert_eq!([go(-3.0, 1.0), go(-3.0, -4.0)], [0.0, -4.0]);
    assert!([OBJECT_GAP, FRONT_GAP, 0]
        .iter()
        .all(|&g| gap_range(g)[0] < 0.0));
    // 前は空気 5 と移動 2、後ろは空気 7 から移動 2 を引く
    assert_eq!([dv.gap(FRONT_GAP), dv.gap(0)], [Some(7.0), Some(5.0)]);
    // 負の値を打つと、群の移動は残して空気だけが変わる
    let typed = |k, t| {
        let e = lensbench_docedit::fig_edit::FigEdit::Span { k, t, inside: 0.0 };
        let ops = lensbench_docedit::fig_edit::fig_ops(&p, None, &e);
        let q = lensbench_project::doc_ops::apply(&p, &ops.unwrap().unwrap()).unwrap();
        let dv = DocView::build(&q, None, &GuiView::default());
        let g = k.unwrap_or(FRONT_GAP);
        (
            dv.gap(g),
            if k.is_none() {
                dv.stop_gap()
            } else {
                dv.gap_after(0)
            },
        )
    };
    assert_eq!(typed(None, -1.0), (Some(-1.0), Some(-3.0)));
    assert_eq!(typed(Some(0), -4.0), (Some(-4.0), Some(-2.0)));
}

/// 状態・経路を重ねた図でも、物体面・像面は今の系の番号で、像面までの寸法線が残る（直す前は番号が無くなり、寸法線が消えた）
#[test]
fn the_dimension_to_the_image_stays_in_an_overlay() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (name, over) in [
        ("P17_zoom_three_groups", json!({ "states": "all" })),
        ("P16_twyman_green", json!({ "beam_paths": "all" })),
    ] {
        let f = root.join(format!("examples/projects/{name}.json"));
        // GUI と同じく、開くときに要素に id を付けたもの
        let v = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        let p = lensbench_docedit::doc_open::open(&v, f.parent().unwrap()).unwrap();
        let f = std::env::temp_dir().join(format!("overlay-{name}-{}.json", std::process::id()));
        std::fs::write(&f, serde_json::to_string(&p).unwrap()).unwrap();
        let dv = DocView::build(&p, None, &GuiView::default());
        let s = lensbench_engine::Session::new();
        let glass = [root.join("tests/glass")];
        s.call("load", &json!({ "file": f, "glass_dirs": glass }), None)
            .unwrap();
        for plane in ["yz", "3d"] {
            let draw = |over: &serde_json::Value| {
                let mut r = json!({ "rays": 3, "plane": plane });
                r.as_object_mut()
                    .unwrap()
                    .extend(over.as_object().unwrap().clone());
                s.call("layout", &r, None).unwrap()
            };
            let (one, all) = (draw(&json!({})), draw(&over));
            let kinds = |v: &serde_json::Value| -> std::collections::BTreeSet<String> {
                let l = v[if plane == "3d" { "meshes" } else { "plates" }].as_array();
                (l.unwrap().iter())
                    .filter(|x| x["kind"] == "image" || x["kind"] == "object")
                    .map(|x| format!("{} {} {}", x["kind"], x["surface"], x["surfaces"]))
                    .collect()
            };
            assert!(!kinds(&one).is_empty(), "{name} {plane}");
            assert!(kinds(&all).is_superset(&kinds(&one)), "{name} {plane}");
            assert!(
                kinds(&all)
                    .iter()
                    .all(|k| !k.contains("null,") && !k.contains("null]")),
                "{name} {plane}: {:?}",
                kinds(&all)
            );
            if plane == "3d" {
                continue;
            }
            let dims = |v: &serde_json::Value| {
                let d = LayoutData::parse(v);
                let stop =
                    (v["surfaces"].as_array().unwrap().iter()).position(|x| x["stop"] == true);
                let spans = spans_in(&block_spans(v), stop, &dv.span_ids(), dv.lead_stop);
                assert!(d.image_surface().and_then(|j| d.vertex(j)).is_some());
                gaps(&dv, &d, &spans).len()
            };
            assert!(dims(&one) > 0, "{name}");
            assert_eq!(dims(&all), dims(&one), "{name}");
        }
        std::fs::remove_file(&f).unwrap();
    }
}
