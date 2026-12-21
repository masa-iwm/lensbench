//! 図の操作の決まりの試験（ツールキット無し）。入力を [`Input`] で作り、[`read`] の結果と、それを 2D・3D・
//! ガラスマップ・スポット図に当てた見え方を確かめる

use super::*;
use crate::glass_map::MapView;
use crate::spot::SpotView;
use crate::view2d::Zoom2;
use crate::view3d::Nav3;

const RECT: Rect2 = Rect2::from_min_max(v2(0.0, 0.0), v2(400.0, 300.0));

fn hover(p: V2) -> Input {
    Input {
        rect: RECT,
        hovered: true,
        hover: Some(p),
        zoom_delta: 1.0,
        zoom_delta_2d: V2::splat(1.0),
        mods: Mods {
            none: true,
            ..Mods::default()
        },
        ..Input::default()
    }
}

fn keys(f: impl FnOnce(&mut Keys)) -> Input {
    let mut i = hover(v2(10.0, 10.0));
    i.keys.active = true;
    f(&mut i.keys);
    i
}

fn read1(i: &Input, opts: NavOpts) -> PanZoom {
    read(i, &mut BoxZoom::default(), opts).pz
}

/// 右下の道具は図が狭いと出さず、＋・－は図の中心で ZOOM_STEP 倍、全体は全体表示
#[test]
fn tools_zoom_at_the_center() {
    assert!(tool_rects(Rect2::from_min_size(V2::ZERO, v2(100.0, 30.0)), false).is_empty());
    let t = tool_rects(RECT, false);
    assert_eq!(t.len(), 4);
    assert_eq!(t[3].1.max, v2(392.0, 292.0));
    let mut i = hover(v2(5.0, 5.0));
    i.tool = Some(Tool::In);
    let pz = read1(&i, NavOpts::FIGURE);
    assert_eq!((pz.zoom, pz.at), (ZOOM_STEP, Some(v2(200.0, 150.0))));
    i.tool = Some(Tool::Fit);
    assert!(read1(&i, NavOpts::FIGURE).reset);
}

/// 囲んで拡大: 道具を押してから囲む・Ctrl で囲む。離した所で囲んだ枠を図いっぱいに。Esc で止めると何もしない
#[test]
fn box_zoom_by_tool_ctrl_and_escape() {
    let mut st = BoxZoom::default();
    let mut i = hover(v2(5.0, 5.0));
    i.tool = Some(Tool::Area);
    read(&i, &mut st, NavOpts::FIGURE);
    assert!(st.armed && st.tools_shown(false, false));
    // 押して囲む
    let mut i = hover(v2(100.0, 100.0));
    i.drag_started = true;
    i.press_origin = Some(v2(90.0, 80.0));
    i.pointer = Some(v2(100.0, 100.0));
    i.drag.primary = true;
    i.drag.any = true;
    let r = read(&i, &mut st, NavOpts::FIGURE);
    assert!(r.crosshair && !r.pz.changes());
    assert_eq!(st.drag, Some((v2(90.0, 80.0), v2(100.0, 100.0))));
    i.drag_started = false;
    i.pointer = Some(v2(190.0, 140.0));
    // 囲んでいる間は左ドラッグでも動かさない
    i.drag_delta = v2(5.0, 5.0);
    let r = read(
        &i,
        &mut st,
        NavOpts {
            left_pans: true,
            ..NavOpts::FIGURE
        },
    );
    assert_eq!(r.pz.pan, V2::ZERO);
    assert_eq!(
        st.shown_box(),
        Some(Rect2::from_two_pos(v2(90.0, 80.0), v2(190.0, 140.0)))
    );
    // 離す: 100×60 の枠を 400×300 へ（4 倍と 5 倍の小さい方）
    i.drag = Drag::default();
    let pz = read(&i, &mut st, NavOpts::FIGURE).pz;
    assert_eq!(st, BoxZoom::default());
    assert_eq!(pz.zoom, 4.0);
    assert_eq!(pz.pan, v2(200.0, 150.0) - v2(140.0, 110.0));
    assert!(pz.area.is_some());
    // Ctrl＋ドラッグで囲み、途中で Esc: 離しても何もしない
    let mut i = hover(v2(100.0, 100.0));
    i.mods = Mods {
        command: true,
        ..Mods::default()
    };
    i.drag_started = true;
    i.pointer = Some(v2(100.0, 100.0));
    i.drag.primary = true;
    read(&i, &mut st, NavOpts::FIGURE);
    i.drag_started = false;
    i.escape = true;
    i.pointer = Some(v2(300.0, 250.0));
    read(&i, &mut st, NavOpts::FIGURE);
    assert!(st.cancelled && st.shown_box().is_none());
    i.escape = false;
    i.drag = Drag::default();
    let pz = read(&i, &mut st, NavOpts::FIGURE).pz;
    assert_eq!(pz, PanZoom::NONE);
    // 小さすぎる枠は拡大しない
    assert!(zoom_to_box(RECT, Rect2::from_min_size(V2::ZERO, v2(3.0, 50.0))).is_none());
}

/// 移動のドラッグ: 中ドラッグ・Space＋左・left_pans の左・2 本指。ほかの図の左ドラッグは移動しない
#[test]
fn drags_that_pan() {
    let d = |f: fn(&mut Drag)| {
        let mut i = hover(v2(50.0, 50.0));
        i.drag.any = true;
        f(&mut i.drag);
        i.drag_delta = v2(3.0, -2.0);
        i
    };
    let fig = NavOpts::FIGURE;
    let left = NavOpts {
        left_pans: true,
        ..fig
    };
    assert_eq!(read1(&d(|d| d.middle = true), fig).pan, v2(3.0, -2.0));
    assert_eq!(read1(&d(|d| d.primary = true), fig).pan, V2::ZERO);
    assert_eq!(read1(&d(|d| d.primary = true), left).pan, v2(3.0, -2.0));
    let space = |d: &mut Drag| {
        d.primary = true;
        d.space = true;
    };
    assert_eq!(read1(&d(space), fig).pan, v2(3.0, -2.0));
    // 2 本指は指の中心の動きで、拡大は指の中心で
    let mut i = d(|d| d.multi_touch = true);
    i.multi = Some((v2(60.0, 60.0), v2(7.0, 1.0)));
    i.zoom_delta = 1.5;
    i.zoom_delta_2d = V2::splat(1.5);
    let pz = read1(&i, fig);
    assert_eq!(
        (pz.pan, pz.zoom, pz.at),
        (v2(7.0, 1.0), 1.5, Some(v2(60.0, 60.0)))
    );
    assert!(pans(i.drag, false, false));
    assert!(!pans(d(|d| d.primary = true).drag, true, true));
}

/// キー: ＋・－・0・F・Home・Backspace・Alt＋←→・矢印。選んでいる間（keys が false）は Home だけ
#[test]
fn keys_zoom_fit_back_and_pan() {
    let fig = NavOpts::FIGURE;
    let pz = read1(&keys(|k| k.plus = true), fig);
    assert_eq!((pz.zoom, pz.at), (ZOOM_STEP, Some(RECT.center())));
    assert_eq!(read1(&keys(|k| k.minus = true), fig).zoom, 1.0 / ZOOM_STEP);
    assert!(read1(&keys(|k| k.fit = true), fig).reset);
    assert!(read1(&keys(|k| k.backspace = true), fig).back);
    // 地図と同じく中身を逆へ、見えている幅の 1 割
    let pz = read1(&keys(|k| k.arrows = [true, false, false, true]), fig);
    assert_eq!(pz.pan, v2(40.0, -30.0));
    let no_arrows = NavOpts {
        arrows: false,
        ..fig
    };
    assert_eq!(
        read1(&keys(|k| k.arrows[0] = true), no_arrows).pan,
        V2::ZERO
    );
    let mut alt = keys(|k| k.arrows = [true, false, false, false]);
    alt.mods = Mods {
        alt: true,
        ..Mods::default()
    };
    let pz = read1(&alt, fig);
    assert!(pz.back && pz.pan == V2::ZERO);
    alt.keys.arrows = [false, true, false, false];
    assert!(read1(&alt, fig).forward);
    // 選んでいる間
    let sel = NavOpts { keys: false, ..fig };
    assert_eq!(read1(&keys(|k| k.plus = true), sel), PanZoom::NONE);
    assert!(read1(&keys(|k| k.home = true), sel).reset);
    // 図がキーを受けないとき
    let mut i = keys(|k| k.home = true);
    i.keys.active = false;
    assert_eq!(read1(&i, fig), PanZoom::NONE);
}

/// ホイール: Ctrl＋ホイール（ピンチ）はポインタの所で拡大し外へ渡さない。素のホイールは、パネルいっぱいの図では
/// 拡大、スクロールの中の図ではスクロールに残して案内を出す
#[test]
fn wheel_zooms_or_scrolls() {
    let p = v2(120.0, 80.0);
    let mut i = hover(p);
    i.zoom_delta = 1.2;
    i.zoom_delta_2d = v2(1.2, 1.0);
    let r = read(&i, &mut BoxZoom::default(), NavOpts::FIGURE);
    assert!(r.eat_scroll && !r.hint);
    assert_eq!(
        (r.pz.zoom, r.pz.zoom_xy, r.pz.at),
        (1.2, v2(1.2, 1.0), Some(p))
    );
    let mut i = hover(p);
    i.scroll = v2(0.0, 50.0);
    let r = read(&i, &mut BoxZoom::default(), NavOpts::FIGURE);
    assert!(r.hint && !r.eat_scroll && r.pz == PanZoom::NONE);
    let full = NavOpts {
        full: true,
        ..NavOpts::FIGURE
    };
    let r = read(&i, &mut BoxZoom::default(), full);
    assert!(r.eat_scroll);
    assert!((r.pz.zoom - 0.25f32.exp()).abs() < 1e-6 && r.pz.at == Some(p));
    // 図の外ではホイールを読まない
    i.hover = None;
    let r = read(&i, &mut BoxZoom::default(), full);
    assert!(!r.eat_scroll && r.pz == PanZoom::NONE);
}

/// 戻る・進む: 続けた操作（0.5 秒の内）は 1 つにまとめ、新しい操作で進む先を消す
#[test]
fn history_groups_and_swaps() {
    let mut h = History::default();
    let mut view = 0;
    let pan = PanZoom {
        pan: v2(1.0, 0.0),
        ..PanZoom::NONE
    };
    let back = PanZoom {
        back: true,
        ..PanZoom::NONE
    };
    let fwd = PanZoom {
        forward: true,
        ..PanZoom::NONE
    };
    for (t, v) in [(0.0, 1), (0.2, 2), (1.0, 3)] {
        assert!(!h.step(&pan, &mut view, t));
        view = v;
    }
    assert!(h.step(&back, &mut view, 2.0));
    assert_eq!(view, 2);
    assert!(h.step(&back, &mut view, 2.0));
    assert_eq!(view, 0);
    assert!(!h.step(&back, &mut view, 2.0));
    assert!(h.step(&fwd, &mut view, 2.0));
    assert_eq!(view, 2);
    h.push(&view);
    view = 9;
    assert!(!h.step(&fwd, &mut view, 2.1));
    assert!(h.step(&back, &mut view, 2.1));
    assert_eq!(view, 2);
}

/// 2D の図: 指した所の点を動かさずに拡大、囲んで拡大は描く所いっぱい、全体に戻す
#[test]
fn zoom2_keeps_point_and_fits_box() {
    let inner = Rect2::from_min_max(v2(20.0, 20.0), v2(380.0, 280.0));
    let fc = inner.center();
    let mut z = Zoom2::default();
    let world = |z: &Zoom2, q: V2| (q - (fc + z.pan)) / z.log.exp();
    let q = v2(300.0, 100.0);
    let w0 = world(&z, q);
    z.apply(
        &PanZoom {
            zoom: 2.0,
            at: Some(q),
            ..PanZoom::NONE
        },
        inner,
    );
    assert!((z.log - 2f32.ln()).abs() < 1e-6);
    assert!((world(&z, q) - w0).length() < 1e-4);
    // 囲んで拡大: 枠 (100..190, 100..145) の中心が描く所の中心へ、4 倍
    let mut z = Zoom2::default();
    let b = Rect2::from_min_max(v2(100.0, 100.0), v2(190.0, 145.0));
    let pz = zoom_to_box(RECT, b).unwrap();
    z.apply(&pz, inner);
    assert!((z.log - 4f32.ln()).abs() < 1e-6);
    let wb = (b.center() - fc) / 1.0;
    assert!((world(&z, fc) - wb).length() < 1e-3, "{z:?}");
    z.apply(
        &PanZoom {
            reset: true,
            ..PanZoom::NONE
        },
        inner,
    );
    assert_eq!(z, Zoom2::default());
}

/// 3D: 左ドラッグは回し、移動のドラッグ・Shift は動かす。＋・囲んで拡大は倍率、全体は向きも戻す
#[test]
fn nav3_from_pan_zoom() {
    let n = Nav3::from_pz(&PanZoom::NONE, Some([4.0, 0.0]), false, [false; 4]);
    assert!(n.drag.is_some() && !n.drag_pans && n.zoom.is_none());
    let panning = PanZoom {
        pan: v2(4.0, 0.0),
        ..PanZoom::NONE
    };
    let n = Nav3::from_pz(&panning, Some([4.0, 0.0]), false, [false; 4]);
    assert!(n.drag_pans && n.shift == [4.0, 0.0]);
    assert!(Nav3::from_pz(&PanZoom::NONE, Some([1.0, 0.0]), true, [false; 4]).drag_pans);
    // 囲んで拡大はドラッグの無いときの移動と倍率
    let pz = zoom_to_box(RECT, Rect2::from_min_max(v2(0.0, 0.0), v2(100.0, 75.0))).unwrap();
    let n = Nav3::from_pz(&pz, None, false, [false, true, false, false]);
    assert_eq!(
        (n.drag_pans, n.shift, n.zoom),
        (false, [150.0, 112.5], Some(4.0))
    );
    assert_eq!(n.keys, [false, true, false, false]);
    let reset = PanZoom {
        reset: true,
        ..PanZoom::NONE
    };
    assert!(Nav3::from_pz(&reset, None, false, [false; 4]).reset);
}

/// ガラスマップ: 入力から操作に直して当てる（左ドラッグで移動、素のホイールで拡大、囲んだ枠が見える範囲に）
#[test]
fn glass_map_from_input() {
    let opts = NavOpts {
        left_pans: true,
        full: true,
        ..NavOpts::FIGURE
    };
    let mut v = MapView::FULL;
    let mut i = hover(RECT.center());
    i.scroll = v2(0.0, 200.0 * 2f32.ln());
    v.apply(&read1(&i, opts), RECT);
    assert!(
        (v.vd0 - v.vd1 - 40.0).abs() < 1e-4 && (v.vd0 - 75.0).abs() < 1e-4,
        "{v:?}"
    );
    // 右へ 100 px（幅 400 px で 40）動かすと、νd は大きい方（左）へ 10
    let mut i = hover(RECT.center());
    i.drag = Drag {
        any: true,
        primary: true,
        ..Drag::default()
    };
    i.drag_delta = v2(100.0, 0.0);
    v.apply(&read1(&i, opts), RECT);
    assert!((v.vd0 - 85.0).abs() < 1e-4, "{v:?}");
    v.apply(&read1(&keys(|k| k.fit = true), opts), RECT);
    assert!(v.is_full());
}

/// スポット図: 左ドラッグで移動し、全体表示（倍率 1）では動かない
#[test]
fn spot_from_input() {
    let opts = NavOpts {
        left_pans: true,
        ..NavOpts::FIGURE
    };
    let mut i = hover(RECT.center());
    i.drag = Drag {
        any: true,
        primary: true,
        ..Drag::default()
    };
    i.drag_delta = v2(10.0, 0.0);
    let mut s = SpotView::FIT;
    s.apply(&read1(&i, opts), RECT.center(), 1.0);
    assert_eq!(s, SpotView::FIT);
    s.z = 2.0;
    s.apply(&read1(&i, opts), RECT.center(), 1.0);
    assert_eq!(s.off, v2(-5.0, 0.0));
}
