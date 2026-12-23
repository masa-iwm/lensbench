//! 機構部品の寸法の断面図（[`lensbench_gui_model::mech_section`]）

use lensbench_draw::color::Rgba;
use lensbench_draw::geom::{v2, Rect2};
use lensbench_draw::prim::Prim;
use lensbench_gui_model::mech_section::{paint, Look};
use lensbench_project::MechSpec;

const LOOK: Look = Look {
    back: Rgba::rgb(0, 0, 0),
    wall: Rgba::rgb(1, 0, 0),
    edge: Rgba::rgb(2, 0, 0),
    axis: Rgba::rgb(3, 0, 0),
    seat: Rgba::rgb(4, 0, 0),
    thread: Rgba::rgb(5, 0, 0),
};

fn spec(v: serde_json::Value) -> MechSpec {
    serde_json::from_value(v).unwrap()
}

/// 長さ 20・外径 20 のチューブを 212×112 の図に: 1 mm が 5 px、軸は真ん中、z 0 は左から 56 px
#[test]
fn a_tube_is_drawn_to_scale() {
    let s = spec(serde_json::json!({
        "length": 20.0, "outer_diameter": 20.0,
        "bores": [{ "z0": 0.0, "z1": 20.0, "diameter": 10.0 }],
        "holds": { "diameter": 12.0, "seat_z": 4.0 },
        "front_thread": { "thread": "SM1", "male": false, "length": 2.0 },
        "back_thread": { "thread": "SM1", "male": true, "length": 3.0, "recess": 1.0 },
    }));
    let rect = Rect2::from_min_size(v2(0.0, 0.0), v2(212.0, 112.0));
    let p = paint(rect, &s, &LOOK);
    let fills: Vec<(Rect2, Rgba)> = p
        .iter()
        .filter_map(|p| match p {
            Prim::Fill(r, c) => Some((*r, *c)),
            _ => None,
        })
        .collect();
    let r = |x0, y0, x1, y1| Rect2::from_min_max(v2(x0, y0), v2(x1, y1));
    assert_eq!(
        fills,
        [
            (r(56.0, 6.0, 156.0, 56.0), LOOK.wall),
            (r(56.0, 56.0, 156.0, 106.0), LOOK.wall),
            (r(56.0, 31.0, 156.0, 81.0), LOOK.back),
        ]
    );
    let segs = |c: Rgba| -> Vec<[f32; 4]> {
        p.iter()
            .filter_map(|p| match p {
                Prim::Seg([a, b], k, _) if *k == c => Some([a.x, a.y, b.x, b.y]),
                _ => None,
            })
            .collect()
    };
    assert_eq!(segs(LOOK.seat), [[76.0, 26.0, 76.0, 86.0]]);
    // 前のメスは穴の縁、後ろのオスは外形の縁
    assert_eq!(
        segs(LOOK.thread),
        [
            [56.0, 31.0, 66.0, 31.0],
            [56.0, 81.0, 66.0, 81.0],
            [136.0, 6.0, 151.0, 6.0],
            [136.0, 106.0, 151.0, 106.0],
        ]
    );
    assert!(paint(rect, &spec(serde_json::json!({})), &LOOK).is_empty());
}
