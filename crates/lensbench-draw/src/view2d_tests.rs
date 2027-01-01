//! 2D の描き手の試験（ツールキット無し。字の大きさは字の数から決める）

use super::*;

/// 光軸がどの面の後も +z の系（面 6 つ）
const AXES: [Option<AxisStep>; 6] = [Some(([1.0, 0.0, 0.0], 1.0)); 6];

/// 名前を全部描く高さの図
const FIG: Rect2 = Rect2 {
    min: V2::ZERO,
    max: V2 { x: 400.0, y: 300.0 },
};

fn sq(x0: f32, y0: f32, w: f32) -> Vec<V2> {
    vec![
        v2(x0, y0),
        v2(x0 + w, y0),
        v2(x0 + w, y0 + w),
        v2(x0, y0 + w),
    ]
}

fn rect(x0: f32, y0: f32, w: f32, h: f32) -> Rect2 {
    Rect2::from_min_size(v2(x0, y0), v2(w, h))
}

/// 当たり判定は描かずに決まり、後に描くもの（BS → 玉 → 開口・絞り・名前）ほど上
#[test]
fn hits_follow_paint_order() {
    let mark = |k, kind, pos: V2, label: Rect2| Mark {
        k,
        kind,
        pos,
        u: V2::X,
        n: v2(0.0, -1.0),
        r: 10.0,
        ap: if kind == Kind::Aperture {
            vec![(10.0, 20.0), (-20.0, -10.0)]
        } else {
            Vec::new()
        },
        label,
        tight: false,
        sel: false,
    };
    let sc = Scene {
        cubes: vec![Cube {
            k: 0,
            sq: sq(0.0, 0.0, 20.0),
            diag: [V2::ZERO, v2(20.0, 20.0)],
        }],
        // 玉 1 は BS に重なる
        bodies: vec![Body {
            k: Some(1),
            solid: 0,
            poly: sq(10.0, 0.0, 20.0),
            mirror: false,
            surfaces: [3, 4],
        }],
        mechs: vec![("tube".into(), vec![sq(100.0, 0.0, 10.0)])],
        marks: vec![
            // 名前が玉 1 の上にある要素 2
            mark(2, Kind::Other, v2(60.0, 60.0), rect(25.0, 5.0, 10.0, 10.0)),
            mark(
                3,
                Kind::Aperture,
                v2(200.0, 100.0),
                rect(300.0, 300.0, 1.0, 1.0),
            ),
            mark(
                4,
                Kind::Stop,
                v2(250.0, 100.0),
                rect(300.0, 300.0, 1.0, 1.0),
            ),
        ],
        mids: vec![
            Some(v2(10.0, 10.0)),
            Some(v2(20.0, 10.0)),
            Some(v2(60.0, 60.0)),
            Some(v2(200.0, 100.0)),
            Some(v2(250.0, 100.0)),
        ],
        dims: vec![Dim {
            cut: None,
            g: 7,
            sel: false,
            thin: [[V2::ZERO; 2]; 2],
            seg: [v2(0.0, 200.0), v2(100.0, 200.0)],
            dir: V2::X,
            arrows: true,
            text: rect(45.0, 185.0, 10.0, 12.0),
            num: "5".into(),
            tight: false,
        }],
        ..Default::default()
    };
    let at = |x, y| hits(&sc, FIG, Some(v2(x, y)));
    assert_eq!(hits(&sc, FIG, None), Hits::default());
    assert_eq!(at(5.0, 10.0).el, Some(0));
    let h = at(15.0, 10.0);
    assert_eq!((h.el, h.surfs), (Some(1), Some([3, 4])));
    let h = at(27.0, 10.0);
    assert_eq!((h.el, h.surfs), (Some(2), Some([3, 4])));
    assert_eq!(at(105.0, 5.0).mechs, vec![(0, 0)]);
    // 開口: 光を遮る区間の上（n は上向き）と、区間の外（光が通る所は、ほかに何も無い真ん中だけ）
    assert_eq!(at(200.0, 85.0).el, Some(3));
    assert_eq!(at(200.0, 100.0).el, Some(3));
    assert_eq!(at(207.0, 100.0).el, None);
    // 絞り: 面の線の近く（半径 + 14 まで）
    assert_eq!(at(252.0, 78.0).el, Some(4));
    assert_eq!(at(260.0, 100.0).el, None);
    // 寸法: 数字の上は数字と線、線の近くは線だけ
    let h = at(50.0, 190.0);
    assert_eq!((h.num, h.dim), (Some(7), Some(7)));
    let h = at(80.0, 204.0);
    assert_eq!((h.num, h.dim), (None, Some(7)));
    assert_eq!(at(80.0, 210.0).dim, None);
    // 先頭に自動で置く絞りが BS の平らな前面に重なる（間隔 0）: 面の線の上は絞り、少し中は BS
    let mut sc = sc;
    sc.lead = true;
    sc.stop = Some((v2(0.0, 10.0), v2(0.0, -1.0), 5.0));
    let at = |x, y| hits(&sc, FIG, Some(v2(x, y)));
    let h = at(1.0, 10.0);
    assert_eq!((h.lead, h.el), (true, None));
    let h = at(5.0, 10.0);
    assert_eq!((h.lead, h.el), (true, Some(0)));
}

/// 隣の名前が玉の上まで寄っても、玉の真ん中はその玉。隠した名前（低い図・名前を出さない図）には当たらない
#[test]
fn a_name_over_a_neighbor_does_not_take_its_middle() {
    let body = |k: usize, x: f32| Body {
        k: Some(k),
        solid: k,
        poly: sq(x, 0.0, 40.0),
        mirror: false,
        surfaces: [2 * k + 1, 2 * k + 2],
    };
    let mark = |k: usize, x: f32, label: Rect2| Mark {
        k,
        kind: Kind::Other,
        pos: v2(x + 20.0, 20.0),
        u: V2::X,
        n: v2(0.0, -1.0),
        r: 20.0,
        ap: Vec::new(),
        label,
        tight: false,
        sel: false,
    };
    // 要素 1 の名前が要素 0 の真ん中に掛かる
    let mut sc = Scene {
        bodies: vec![body(0, 0.0), body(1, 50.0)],
        marks: vec![
            mark(0, 0.0, rect(0.0, -20.0, 40.0, 13.0)),
            mark(1, 50.0, rect(15.0, 14.0, 90.0, 13.0)),
        ],
        mids: vec![Some(v2(20.0, 20.0)), Some(v2(70.0, 20.0))],
        ..Default::default()
    };
    let low = rect(0.0, 0.0, 400.0, LOW_FIGURE - 1.0);
    let at = |sc: &Scene, r, x, y| hits(sc, r, Some(v2(x, y))).el;
    assert_eq!(at(&sc, FIG, 20.0, 20.0), Some(0));
    assert_eq!(at(&sc, FIG, 70.0, 20.0), Some(1));
    // 玉の間の名前
    assert_eq!(at(&sc, FIG, 45.0, 20.0), Some(1));
    assert_eq!(at(&sc, low, 45.0, 20.0), None);
    sc.marks[1].sel = true;
    assert_eq!(at(&sc, low, 45.0, 20.0), Some(1));
    sc.marks[1].label = rect(45.0, 20.0, 0.0, 13.0);
    assert_eq!(at(&sc, FIG, 45.0, 20.0), None);
}

/// 線で描く要素（理想レンズ・絞り）は線の近くで。玉に重なれば線の上だけで、玉の真ん中がもっと近ければ玉
#[test]
fn thin_elements_are_picked_near_their_line() {
    let mut sc = Scene {
        bodies: vec![Body {
            k: Some(0),
            solid: 0,
            poly: sq(0.0, 0.0, 40.0),
            mirror: false,
            surfaces: [1, 2],
        }],
        planes: vec![(1, vec![v2(39.0, -30.0), v2(39.0, 70.0)])],
        mids: vec![Some(v2(20.0, 20.0)), Some(v2(39.0, 20.0))],
        ..Default::default()
    };
    let at = |sc: &Scene, x, y| hits(sc, FIG, Some(v2(x, y))).el;
    assert_eq!(at(&sc, 44.0, 60.0), Some(1));
    assert_eq!(at(&sc, 46.0, 60.0), None);
    assert_eq!(at(&sc, 38.0, 20.0), Some(1));
    assert_eq!(at(&sc, 35.0, 20.0), Some(0));
    sc.planes[0].1 = vec![v2(21.0, -30.0), v2(21.0, 70.0)];
    assert_eq!(at(&sc, 20.0, 20.0), Some(0));
}

/// 9 つ目に重ねた物の光線は破線で、図の外の遠い所は切らない
#[test]
fn rays_past_the_colors_are_dashed_inside_the_figure() {
    let rays: Shapes<Ray2> = [1, 8, 9, 16, 17]
        .map(|c| (c, vec![[-1.0e4, 0.0], [1.0e4, 0.0]]))
        .into_iter()
        .collect();
    let l = Layout2 {
        solids: &Shapes::default(),
        plates: &[],
        mechs: &[],
        rays: &rays,
        vertices: &[],
        axes: &[],
        stop: None,
        stop_semi: None,
        ends: &[],
    };
    let xf = Xform {
        center: FIG.center(),
        cz: 0.0,
        cy: 0.0,
        s: 1.0,
    };
    let c = Rgba::hex(0);
    let style = Style2 {
        accent: c,
        weak: c,
        glass: c,
        mirror: c,
        mech_fill: c,
        mech_line: c,
        axis: c,
        image: c,
        sensor: c,
        series: &|_| Rgba::rgb(0, 160, 0),
    };
    let (sc, h) = (Scene::default(), Hits::default());
    let p = paint(&l, &[], &sc, &h, xf, FIG, &style, (None, None));
    let on: Vec<Option<f32>> = p
        .iter()
        .skip(1)
        .map(|p| match p {
            Prim::Line(..) => None,
            Prim::Dashed(q, _, _, on, _) => {
                let (a, b) = (q[0].x, q[1].x);
                assert!(a > -20.0 && b < 420.0, "{q:?}");
                Some(*on)
            }
            _ => panic!("{p:?}"),
        })
        .collect();
    assert_eq!(on, [None, None, Some(6.0), Some(6.0), Some(1.5)]);
}

/// 名前・寸法を図の中へ寄せる計算（光軸がどの向きでも同じ: 横・縦・斜め）
#[test]
fn labels_and_dims_stay_in_view() {
    let area = Rect2::from_min_max(v2(0.0, 0.0), v2(100.0, 50.0));
    // 名前: 寄せる軸だけずらす（もう一方の軸ははみ出たまま）
    let r = rect(120.0, 70.0, 20.0, 10.0);
    let x = keep_in(r, area, 0);
    assert_eq!((x.min.x, x.min.y), (80.0, 70.0));
    let y = keep_in(r, area, 1);
    assert_eq!((y.min.x, y.min.y), (120.0, 40.0));
    let l = keep_in(r.translate(v2(-150.0, 0.0)), area, 0);
    assert_eq!(l.min.x, 0.0);
    // 寸法の数字: 見える部分の中へ。区間が見えなければそのまま
    assert_eq!(along_in(-200.0, 100.0, area.range(0), 10.0), 5.0);
    assert_eq!(along_in(-400.0, -200.0, area.range(0), 10.0), -300.0);
    // 斜めの寸法線: ずらす量を詰める
    let n = v2(1.0, 1.0).normalized();
    let t = fit_along(v2(10.0, 10.0), n, 200.0, area);
    let p = v2(10.0, 10.0) + n * t;
    assert!(area.contains(p) && (p.y - 50.0).abs() < 1e-3);
    // 横向きの n で、点が縦に外れていればそのまま
    assert_eq!(fit_along(v2(10.0, 80.0), V2::X, 200.0, area), 200.0);
    assert_eq!(fit_along(v2(10.0, 10.0), V2::X, 200.0, area), 90.0);
}

/// 近い 2 枚の名前: 図の端へ寄せて同じ行に来ても、もう一方の行へずらす（図の外へは出さない）
#[test]
fn close_labels_do_not_stack() {
    let area = Rect2::from_min_max(v2(0.0, 0.0), v2(200.0, 100.0));
    let a = rect(40.0, 0.0, 60.0, 12.0);
    // 上の端に寄せた 2 枚目（光軸から離す向き＝上は図の外なので、下へ 1 行）
    let b = rect(70.0, 0.0, 60.0, 12.0);
    let c = unstack(b, [a].into_iter(), -14.0, Some(area), &[1.0, -1.0]).unwrap();
    assert_eq!((c.min.x, c.min.y), (70.0, 14.0));
    assert!(!c.intersects(a));
    // 図の中なら光軸から離す向きを先に
    let a2 = a.translate(v2(0.0, 50.0));
    let c = unstack(
        b.translate(v2(0.0, 50.0)),
        [a2].into_iter(),
        -14.0,
        Some(area),
        &[1.0, -1.0],
    )
    .unwrap();
    assert_eq!(c.min.y, 36.0);
    // 重ならなければそのまま
    let far = b.translate(v2(100.0, 0.0));
    assert_eq!(
        unstack(far, [a].into_iter(), -14.0, Some(area), &[1.0, -1.0]),
        Some(far)
    );
    // 空いた所が無ければ None
    let full = [Rect2::from_min_max(v2(0.0, -200.0), v2(200.0, 300.0))];
    assert_eq!(
        unstack(far, full.into_iter(), -14.0, None, &[1.0, -1.0]),
        None
    );
}

/// 玉 2 枚と間の寸法線 1 本の図を、ツールキット無しで写し・形・当たり・塗る並びまで通す
#[test]
fn two_lenses_without_a_toolkit() {
    let lens = |z: f64, surfaces: [usize; 2]| Solid {
        mirror: false,
        surfaces,
        pts: vec![[z, -5.0], [z + 2.0, -5.0], [z + 2.0, 5.0], [z, 5.0]],
    };
    let solids = Shapes::from(vec![lens(0.0, [1, 2]), lens(10.0, [3, 4])]);
    let vertices = [
        Some([-10.0, 0.0]),
        Some([0.0, 0.0]),
        Some([2.0, 0.0]),
        Some([10.0, 0.0]),
        Some([12.0, 0.0]),
        Some([30.0, 0.0]),
    ];
    let rays = Shapes::from(vec![(1, vec![[-10.0, 0.0], [30.0, 0.0]])]);
    let plates = [("image".to_string(), 5, vec![[30.0, -5.0], [30.0, 5.0]])];
    let l = Layout2 {
        solids: &solids,
        plates: &plates,
        mechs: &[],
        rays: &rays,
        vertices: &vertices,
        axes: &AXES,
        stop: None,
        stop_semi: None,
        ends: &[],
    };
    let elem = |label: &str, span| Elem {
        kind: Kind::Other,
        span: Some(span),
        label: label.into(),
        semi: 5.0,
        ap_extent: 0.0,
        bs_size: 0.0,
        cube: false,
        ap: Vec::new(),
    };
    let elems = [elem("L1", [1, 2]), elem("L2", [3, 4])];
    let gaps = [Gap {
        cut: false,
        g: 0,
        a: [2.0, 0.0],
        b: [10.0, 0.0],
        along: [8.0, 0.0],
    }];
    let doc = Doc2 {
        elems: &elems,
        gaps: &gaps,
        gap_text: &|_| "8".into(),
        lead_semi: 1.0,
        lead_stop: false,
        lead_sel: false,
        sel: Some(1),
        also: &[],
        dim: None,
        hl_surf: None,
    };
    let r = rect(0.0, 0.0, 400.0, 300.0);
    let f = fit(&l, r, false, 0.0).unwrap();
    let xf = f.xform(V2::ZERO, 0.0);
    let mut measure = |t: &str, _: Font| v2(6.0 * t.len() as f32, 11.0);
    let sc = scene(&l, &doc, xf, r, f.inner, &mut measure);
    assert_eq!((sc.bodies.len(), sc.marks.len(), sc.dims.len()), (2, 2, 1));
    // 途中で切った寸法線: 切った端は引き出し線・矢印でなく斜めの 2 本。描く長さが無くても見える長さになる
    for len in [1e-3, 8.0] {
        let cut = [Gap {
            cut: true,
            g: 7,
            a: [-len, 0.0],
            b: [0.0, 0.0],
            along: [len, 0.0],
        }];
        let doc = Doc2 { gaps: &cut, ..doc };
        let sc = scene(&l, &doc, xf, r, f.inner, &mut measure);
        let d = &sc.dims[0];
        let (far, near) = (d.cut.unwrap(), xf.to([0.0, 0.0]).x);
        assert!(near - far.x > CUT_MIN - 0.1, "{len}: {:?}", d.seg);
        assert!(d.seg.iter().any(|p| (p.x - near).abs() < 0.1));
        assert_eq!(d.cut, d.seg.iter().copied().find(|p| p.x < near - 1.0));
    }
    // 名前は玉の上（光軸から離れる向き）、光軸の向きは +z
    assert!(sc.marks[0].label.bottom() < sc.marks[0].pos.y);
    assert_eq!(sc.axes, vec![V2::X, V2::X]);
    // カタログの行を差し込む印は、2 枚の間と、最後は像面
    let x = |z: f64| xf.to([z, 0.0]).x;
    let ends = |at: usize| sc.spots().insert_mark(at, V2::ZERO).map(|p| p.x);
    assert!((ends(1)[0] - x(6.0)).abs() < 0.01, "{:?}", ends(1));
    assert!((ends(2)[0] - x(30.0)).abs() < 0.01, "{:?}", ends(2));
    // 高さで縮尺が決まる図でも、名前は玉に重ならない（図の中へ寄せた後も）
    let low = rect(0.0, 0.0, 4000.0, 300.0);
    let f2 = fit(&l, low, false, 0.0).unwrap();
    let mut measure2 = |t: &str, _: Font| v2(6.0 * t.len() as f32, 15.0);
    let tall = f2.xform(V2::ZERO, 0.0);
    // 一覧の帯があれば、要素の名前もその下。長い名前どうしが同じ行に重なってずれても、帯に掛からない
    let long = [
        elem("Custom lens one", [1, 2]),
        elem("Custom lens two", [3, 4]),
    ];
    let names: Vec<String> = (0..16).map(|k| format!("position {k}")).collect();
    let more = |n: usize| format!("+{n} more");
    for (w, h) in [(620.0, 225.0), (400.0, 225.0), (4000.0, 300.0)] {
        let r = rect(0.0, 0.0, w, h);
        let strip = crate::legend::Legend::new(&names, r, None, &mut measure2, &more);
        let f = fit(&l, r, false, strip.height).unwrap();
        let doc = Doc2 {
            elems: &long,
            ..doc
        };
        let below = strip.below(r);
        let xf = f.xform(V2::ZERO, 0.0);
        let sc = scene(&l, &doc, xf, below, f.inner, &mut measure2);
        for m in &sc.marks {
            assert!(m.label.top() >= strip.height, "{w}x{h}: {:?}", m.label);
        }
        assert!(sc.marks[0].label.bottom() <= sc.marks[0].pos.y - sc.marks[0].r);
    }
    // 図の左右の端にある要素の長い名前も、図の中に収まる
    let wide = [elem(&"n".repeat(50), [1, 2]), elem("L2", [3, 4])];
    let wide = Doc2 {
        elems: &wide,
        ..doc
    };
    let m = &scene(&l, &wide, xf, r, f.inner, &mut measure).marks[0];
    assert!(m.pos.x - m.label.width() / 2.0 < 0.0, "{:?}", m.label);
    assert!(
        m.label.left() >= 0.0 && m.label.right() <= 400.0,
        "{:?}",
        m.label
    );
    let s2 = scene(&l, &doc, tall, low, f2.inner, &mut measure2);
    let top = |b: &Body| b.poly.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
    let glass = s2.bodies.iter().map(top).fold(f32::INFINITY, f32::min);
    for m in &s2.marks {
        assert!(m.label.bottom() <= glass, "{:?} over {glass}", m.label);
    }
    // 玉 2 の真ん中を指すと要素 1 と面 3・4
    let h = hits(&sc, r, sc.mids[1]);
    assert_eq!((h.el, h.surfs), (Some(1), Some([3, 4])));
    let style = Style2 {
        accent: Rgba::rgb(0, 0, 255),
        weak: Rgba::rgb(128, 128, 128),
        glass: Rgba::rgb(200, 220, 255),
        mirror: Rgba::rgb(220, 220, 220),
        mech_fill: Rgba::rgb(90, 90, 90),
        mech_line: Rgba::rgb(60, 60, 60),
        axis: Rgba::rgb(100, 100, 100),
        image: Rgba::rgb(0, 0, 0),
        sensor: Rgba::rgb(255, 0, 0),
        series: &|_| Rgba::rgb(0, 160, 0),
    };
    let prims = paint(&l, &elems, &sc, &h, xf, r, &style, (None, None));
    let texts: Vec<(&str, Rgba)> = prims
        .iter()
        .filter_map(|p| match p {
            Prim::Text(t) => Some((t.text.as_ref(), t.color)),
            _ => None,
        })
        .collect();
    // 選んだ要素の名前は強調の色、寸法の数字は弱い色
    assert_eq!(
        texts,
        vec![("L1", style.weak), ("L2", style.accent), ("8", style.weak)]
    );
    // 選んだ玉の縁は太く
    let outlines: Vec<f32> = prims
        .iter()
        .filter_map(|p| match p {
            Prim::Body(_, _, _, c, w) if *c == style.accent || *c == style.accent.fade(0.75) => {
                Some(*w)
            }
            _ => None,
        })
        .collect();
    assert_eq!(outlines, vec![1.0, 2.2]);
}

/// BS: キューブの半分の三角形から正方形と分ける面
#[test]
fn cube_from_half_prism() {
    let [sq, diag] = cube_of_prism(&[[16.0, -6.35], [28.7, 6.35], [16.0, 6.35]]).unwrap();
    assert_eq!(diag, vec![[16.0, -6.35], [28.7, 6.35]]);
    let has = |q: [f64; 2]| {
        sq.iter()
            .any(|p| (p[0] - q[0]).abs() < 1e-9 && (p[1] - q[1]).abs() < 1e-9)
    };
    assert!(has([28.7, -6.35]) && has([16.0, 6.35]) && sq.len() == 4);
    assert!(cube_of_prism(&[[0.0, 0.0], [2.0, 0.0], [1.0, 1.5]]).is_none());
    assert!(cube_of_prism(&[[0.0, 0.0], [1.0, 0.0]]).is_none());
}

/// BS の立体: 形を別に持つ立体（六角柱の半分、前後の面が同じ）は描き、平板の BS の立体（前後の面が別）は
/// これまでどおり描かない
#[test]
fn hex_bs_halves_are_drawn_but_not_plate_bs() {
    let quad = |z: f64, surfaces: [usize; 2]| Solid {
        mirror: false,
        surfaces,
        pts: vec![[z, -5.0], [z + 4.0, -5.0], [z + 6.0, 5.0], [z, 7.0]],
    };
    // 要素 0: 平板の BS（面 1–2）、要素 1: 六角柱の BS（面 3–4、半分 2 つは面 3 に置いた形）
    let solids = Shapes::from(vec![
        quad(0.0, [1, 2]),
        quad(10.0, [3, 3]),
        quad(11.0, [3, 3]),
    ]);
    let vertices = [
        Some([-10.0, 0.0]),
        Some([0.0, 0.0]),
        Some([2.0, 0.0]),
        Some([10.0, 0.0]),
        Some([16.0, 0.0]),
        Some([30.0, 0.0]),
    ];
    let l = Layout2 {
        solids: &solids,
        plates: &[],
        mechs: &[],
        rays: &Shapes::default(),
        vertices: &vertices,
        axes: &AXES,
        stop: None,
        stop_semi: None,
        ends: &[],
    };
    let elem = |label: &str, span| Elem {
        kind: Kind::Splitter,
        span: Some(span),
        label: label.into(),
        semi: 5.0,
        ap_extent: 0.0,
        bs_size: 6.0,
        cube: false,
        ap: Vec::new(),
    };
    let elems = [elem("BS1", [1, 2]), elem("BS2", [3, 4])];
    let doc = Doc2 {
        elems: &elems,
        gaps: &[],
        gap_text: &|_| String::new(),
        lead_semi: 1.0,
        lead_stop: false,
        lead_sel: false,
        sel: None,
        also: &[],
        dim: None,
        hl_surf: None,
    };
    let r = rect(0.0, 0.0, 400.0, 300.0);
    let f = fit(&l, r, false, 0.0).unwrap();
    let xf = f.xform(V2::ZERO, 0.0);
    let mut measure = |t: &str, _: Font| v2(6.0 * t.len() as f32, 11.0);
    let sc = scene(&l, &doc, xf, r, f.inner, &mut measure);
    let ks: Vec<Option<usize>> = sc.bodies.iter().map(|b| b.k).collect();
    assert_eq!(ks, [Some(1), Some(1)]);
    assert!(sc.cubes.is_empty());
}

/// 分ける面が図に斜めのキューブ（XZ の図）: 半分 2 つの外形は同じ四角なので 1 つだけ描き、中を押すと選ばれる。
/// 往復で 2 回目に通る分（要素の面の外）も重ねない。
/// 平板の BS は描かない
#[test]
fn a_cube_seen_through_its_split_face_is_one_square() {
    let a = vec![[0.0, -5.0], [10.0, -5.0], [10.0, 5.0], [0.0, 5.0]];
    let mut b = a.clone();
    b.reverse();
    let half = |surfaces, pts| Solid {
        mirror: false,
        surfaces,
        pts,
    };
    let solids = Shapes::from(vec![
        half([1, 2], a.clone()),
        half([2, 3], b),
        half([5, 6], a),
    ]);
    let vertices = [0.0, 0.0, 5.0, 10.0].map(|z| Some([z, 0.0]));
    let l = Layout2 {
        solids: &solids,
        plates: &[],
        mechs: &[],
        rays: &Shapes::default(),
        vertices: &vertices,
        axes: &AXES,
        stop: None,
        stop_semi: None,
        ends: &[],
    };
    let r = rect(0.0, 0.0, 400.0, 300.0);
    let f = fit(&l, r, false, 0.0).unwrap();
    let xf = f.xform(V2::ZERO, 0.0);
    let draw = |cube| {
        let elems = [Elem {
            kind: Kind::Splitter,
            span: Some([1, 3]),
            label: "BS".into(),
            semi: 5.0,
            ap_extent: 0.0,
            bs_size: 10.0,
            cube,
            ap: Vec::new(),
        }];
        let doc = Doc2 {
            elems: &elems,
            gaps: &[],
            gap_text: &|_| String::new(),
            lead_semi: 1.0,
            lead_stop: false,
            lead_sel: false,
            sel: None,
            also: &[],
            dim: None,
            hl_surf: None,
        };
        let mut measure = |t: &str, _: Font| v2(6.0 * t.len() as f32, 11.0);
        scene(&l, &doc, xf, r, f.inner, &mut measure)
    };
    let sc = draw(true);
    assert_eq!((sc.bodies.len(), sc.cubes.len()), (1, 0));
    assert_eq!(hits(&sc, r, Some(xf.to([1.0, 4.0]))).el, Some(0));
    assert!(draw(false).bodies.iter().all(|b| b.k.is_none()));
}

/// 画面の点から図の座標へ戻す（傾けた系でも図の座標はそのまま、拡大・移動の後も）
#[test]
fn a_screen_point_goes_back_to_the_figure() {
    let xf = Xform {
        center: v2(320.0, 200.0),
        cz: 12.5,
        cy: -3.0,
        s: 7.25,
    };
    for p in [[0.0, 0.0], [31.0, 8.0], [-4.5, -20.0]] {
        let q = xf.from(xf.to(p));
        assert!(
            (q[0] - p[0]).abs() < 1e-4 && (q[1] - p[1]).abs() < 1e-4,
            "{q:?}"
        );
    }
}

/// クロスラインは指した点を通って図の端から端まで。字は縮尺の右、狭い図では縮尺の上で、どちらも図の中に収まる
#[test]
fn the_crosshair_passes_through_the_pointer() {
    let xf = Xform {
        center: v2(320.0, 200.0),
        cz: 0.0,
        cy: 0.0,
        s: 7.25,
    };
    let look = CursorLook {
        ink: Rgba::hex(0),
        weak: Rgba::hex(0x808080),
        back: Rgba::hex(0xffffff),
    };
    let min = v2(10.0, 20.0);
    let place = |w: f32, at: V2| {
        let rect = Rect2::from_min_size(min, v2(w, 400.0));
        let size = v2(120.0, 14.0);
        let p = cursor(xf, rect, at, "z 1".into(), look, &mut |_, _| size);
        let (Prim::Seg(h, ..), Prim::Seg(v, ..)) = (&p[0], &p[1]) else {
            panic!("{p:?}");
        };
        assert_eq!((h[0].x, h[1].x), (rect.left(), rect.right()));
        assert_eq!((v[0].y, v[1].y), (rect.top(), rect.bottom()));
        assert!(h[0].y == h[1].y && (h[0].y - at.y).abs() <= 0.5, "{h:?}");
        assert!(v[0].x == v[1].x && (v[0].x - at.x).abs() <= 0.5, "{v:?}");
        let o = xf.to([0.0, 0.0]);
        assert!(matches!(p[2], Prim::Ring(c, ..) if c == o), "{p:?}");
        let Some(Prim::Text(t)) = p.last() else {
            panic!("{p:?}");
        };
        assert!(rect.contains(t.pos) && rect.contains(t.pos + size));
        t.pos
    };
    let wide = place(800.0, v2(100.3, 77.8));
    let narrow = place(260.0, v2(100.0, 77.0));
    assert!(
        wide.x > narrow.x && wide.y > narrow.y,
        "{wide:?} {narrow:?}"
    );
}

/// 重ねた図の一覧の分を空けると、玉も光線もその下に入る（空けなければ今までどおり）
#[test]
fn the_figure_goes_under_the_legend() {
    let solids = Shapes::from(vec![Solid {
        mirror: false,
        surfaces: [1, 2],
        pts: vec![[0.0, -5.0], [4.0, -5.0], [6.0, 5.0], [0.0, 7.0]],
    }]);
    let rays = Shapes::from(vec![(1, vec![[-5.0, 12.0], [6.0, -12.0]])]);
    let l = Layout2 {
        solids: &solids,
        plates: &[],
        mechs: &[],
        rays: &rays,
        vertices: &[],
        axes: &AXES,
        stop: None,
        stop_semi: None,
        ends: &[],
    };
    for (w, h) in [(640.0, 560.0), (400.0, 200.0), (300.0, 100.0)] {
        let r = rect(10.0, 20.0, w, h);
        let highest = |top: f32| {
            let xf = fit(&l, r, false, top).unwrap().xform(V2::ZERO, 0.0);
            let pts = solids[0].pts.iter().chain(&rays[0].1);
            pts.map(|&p| xf.to(p).y).fold(f32::MAX, f32::min)
        };
        assert!(highest(40.0) >= r.top() + 40.0 - 0.01, "{w}x{h}");
        assert!(highest(0.0) < r.top() + 40.0, "{w}x{h}");
    }
}

/// 折り曲げた後ろの玉との間に差し込む印も、2 つの真ん中を結ぶ線の上で、端と端の間に出る（BS の光軸は入ってくる向き）
#[test]
fn the_insert_mark_stays_on_a_folded_path() {
    let solid = |x: [f64; 2], y: [f64; 2], surfaces| Solid {
        mirror: false,
        surfaces,
        pts: vec![[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]],
    };
    // 右へ入って、キューブの中心で下へ曲がり、下の玉へ
    let solids = Shapes::from(vec![
        solid([-5.0, 5.0], [-5.0, 5.0], [1, 1]),
        solid([-5.0, 5.0], [-24.0, -20.0], [2, 3]),
    ]);
    let vertices = [[-20.0, 0.0], [-5.0, 0.0], [0.0, -20.0], [0.0, -24.0]].map(Some);
    let down = Some(([0.0, -1.0, 0.0], 1.0));
    let axes = [AXES[0], down, down, down];
    let l = Layout2 {
        solids: &solids,
        plates: &[],
        mechs: &[],
        rays: &Shapes::default(),
        vertices: &vertices,
        axes: &axes,
        stop: None,
        stop_semi: None,
        ends: &[],
    };
    let elem = |kind, span| Elem {
        kind,
        span: Some(span),
        label: String::new(),
        semi: 5.0,
        ap_extent: 0.0,
        bs_size: 10.0,
        cube: false,
        ap: Vec::new(),
    };
    let elems = [elem(Kind::Splitter, [1, 1]), elem(Kind::Other, [2, 3])];
    let doc = Doc2 {
        elems: &elems,
        gaps: &[],
        gap_text: &|_| String::new(),
        lead_semi: 1.0,
        lead_stop: false,
        lead_sel: false,
        sel: None,
        also: &[],
        dim: None,
        hl_surf: None,
    };
    let r = rect(0.0, 0.0, 400.0, 300.0);
    let f = fit(&l, r, false, 0.0).unwrap();
    let xf = f.xform(V2::ZERO, 0.0);
    let mut measure = |t: &str, _: Font| v2(6.0 * t.len() as f32, 11.0);
    let sc = scene(&l, &doc, xf, r, f.inner, &mut measure);
    assert_eq!(sc.axes[0], V2::X);
    let [a, b] = sc.spots().insert_mark(1, V2::ZERO);
    let (mid, want) = (a + (b - a) / 2.0, xf.to([0.0, -12.5]));
    assert!((mid - want).length() < 0.01, "{mid:?} {want:?}");
    // 最後の印は像面への向きに垂直（BS の光軸は入ってくる向きなので、それで引くと斜めか光線に平行になる）
    let s = Spots {
        mids: &[Some(v2(0.0, 0.0))],
        axes: &[V2::X],
        reach: &[[5.0; 2]],
        image: Some(v2(0.0, 100.0)),
    };
    assert_eq!(
        s.insert_mark(1, V2::ZERO),
        [v2(-40.0, 100.0), v2(40.0, 100.0)]
    );
}

/// カタログの行を落とす番号は、一番近い要素の真ん中より光軸の先なら後ろ、手前なら前（折り曲げた所は光軸の向きで）
#[test]
fn a_dropped_part_goes_before_or_after_the_nearest_element() {
    // 0 番は図に出ない、1 番は右向き、2 番は折り曲げた後の下向き
    let mids = [None, Some(v2(100.0, 50.0)), Some(v2(200.0, 100.0))];
    let axes = [v2(1.0, 0.0), v2(1.0, 0.0), v2(0.0, 1.0)];
    let s = Spots {
        mids: &mids,
        axes: &axes,
        reach: &[[0.0; 2], [20.0, 30.0], [30.0, 40.0]],
        image: None,
    };
    assert_eq!(s.nearest(v2(90.0, 0.0)), Some((1, v2(100.0, 50.0))));
    for (q, at) in [
        (v2(90.0, 60.0), 1),
        (v2(110.0, 60.0), 2),
        (v2(260.0, 90.0), 2),
        (v2(140.0, 120.0), 3),
    ] {
        assert_eq!(s.insert_at(q, 3), at, "{q:?}");
    }
    // 印は前後の端の間で、差し込む所の光軸に垂直。並びの端は要素の外（厚い玉の中に出さない）
    assert_eq!(
        s.insert_mark(2, V2::ZERO),
        [v2(110.0, 75.0), v2(190.0, 75.0)]
    );
    assert_eq!(
        s.insert_mark(3, V2::ZERO),
        [v2(160.0, 164.0), v2(240.0, 164.0)]
    );
    // 像面が図にあれば、最後は像面（足した要素が入る所）。途中の番号は変わらない
    let there = Spots {
        image: Some(v2(200.0, 300.0)),
        ..s
    };
    assert_eq!(
        there.insert_mark(3, V2::ZERO),
        [v2(160.0, 300.0), v2(240.0, 300.0)]
    );
    assert_eq!(there.insert_mark(2, V2::ZERO), s.insert_mark(2, V2::ZERO));
    // 要素の無い図は並びの最後
    let none = Spots {
        mids: &[],
        axes: &[],
        reach: &[],
        image: None,
    };
    assert_eq!(none.insert_at(v2(1.0, 1.0), 0), 0);
    assert_eq!(none.insert_mark(0, v2(50.0, 60.0))[0].x, 50.0);
}
