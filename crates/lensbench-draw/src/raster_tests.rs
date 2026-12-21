//! raster の試験（raster.rs から分けた）
use super::*;

/// 行 0 が +y の 3×3 の波面
fn wave() -> Grid {
    let n = f64::NAN;
    Grid {
        w: 3,
        h: 3,
        v: vec![n, 0.5, n, 0.0, 0.25, 0.0, n, 0.0, n],
        extent: [-1.5, 1.5, -1.5, 1.5],
    }
}

#[test]
fn reads_values_and_range() {
    let g = wave();
    assert_eq!(g.at(0.0, 1.0), Some(0.5));
    assert_eq!(g.at(-1.0, 1.0), None);
    assert_eq!(g.at(2.0, 0.0), None);
    assert_eq!(g.range(), Some((0.0, 0.5)));
}

#[test]
fn bottom_rows_are_flipped_to_the_top() {
    let g = Grid::from_bottom_rows(2, 2, &[1.0, 2.0, 3.0, 4.0], [0.0, 2.0, 0.0, 2.0]);
    let g = g.as_ref().map(|g| g.v.clone());
    assert_eq!(g, Some(vec![3.0, 4.0, 1.0, 2.0]));
    assert!(Grid::from_bottom_rows(2, 2, &[1.0], [0.0; 4]).is_none());
    assert!(Grid::from_bottom_rows(0, 0, &[], [0.0; 4]).is_none());
}

#[test]
fn fringes_follow_the_wavefront() {
    let g = wave();
    let ig = g.interferogram(1.0, 0.0, 0.0);
    // W = 0.25 波 → cos(π/2) = 0 → 0.5、W = 0.5 → 0
    assert!((ig.v[4] - 0.5).abs() < 1e-12);
    assert!(ig.v[1].abs() < 1e-12);
    assert!(ig.v[0].is_nan());
    let up = g.upsample(2);
    assert_eq!((up.w, up.h), (6, 6));
    assert!(up.v.iter().any(|x| x.is_finite()));
    assert_eq!(g.upsample(1).w, 3);
}

#[test]
fn log_shows_decades_below_the_peak() {
    let g = Grid {
        w: 3,
        h: 1,
        v: vec![100.0, 0.0, 1e-9],
        extent: [0.0, 3.0, 0.0, 1.0],
    };
    let (lg, lo, hi) = g.log10(6.0);
    assert_eq!((lo, hi), (-4.0, 2.0));
    assert!((lg.v[0] - 2.0).abs() < 1e-12);
    assert!((lg.v[1] + 4.0).abs() < 1e-12 && (lg.v[2] + 4.0).abs() < 1e-12);
    // 正の値が無ければピークは 1
    let z = Grid {
        v: vec![0.0; 3],
        ..g
    };
    assert_eq!(z.log10(6.0).2, 0.0);
}

#[test]
fn pixels_map_values_to_colors() {
    let g = wave();
    let px = g.pixels(0.0, 0.5, |t| {
        let u = (t * 255.0).round() as u8;
        [u, u, u]
    });
    assert_eq!(px.len(), 9);
    assert_eq!(px[0], Rgba::default());
    assert_eq!(px[1], Rgba::rgb(255, 255, 255));
    assert_eq!(px[3], Rgba::rgb(0, 0, 0));
    // 範囲が潰れていても割らない
    let flat = g.pixels(1.0, 1.0, |t| [(t * 100.0) as u8, 0, 0]);
    assert_eq!(flat[1], Rgba::rgb(0, 0, 0));
    assert_eq!(
        unmultiplied(&[[255, 128, 0, 128], [1, 2, 3, 255]]),
        vec![Rgba([128, 64, 0, 128]), Rgba::rgb(1, 2, 3)]
    );
}

#[test]
fn key_changes_with_values_and_range() {
    let g = wave();
    let k = g.key(0.0, 1.0, 3);
    assert_eq!(k, wave().key(0.0, 1.0, 3));
    assert_ne!(k, g.key(0.0, 2.0, 3));
    assert_ne!(k, g.key(0.0, 1.0, 4));
    let mut h = wave();
    h.v[4] = 0.3;
    assert_ne!(k, h.key(0.0, 1.0, 3));
}

#[test]
fn colorbar_stacks_bands_from_the_bottom() {
    let r = Rect2::from_two_pos(v2(10.0, 0.0), v2(22.0, 64.0));
    let p = colorbar(r, |t| [(t * 255.0) as u8, 0, 0]);
    assert_eq!(p.len(), COLORBAR_STEPS);
    let Prim::Fill(b0, c0) = &p[0] else {
        panic!("not a fill")
    };
    assert_eq!(
        (b0.top(), b0.bottom(), b0.left(), b0.right()),
        (62.0, 64.0, 10.0, 22.0)
    );
    assert_eq!(c0.r(), 3);
    let Prim::Fill(b1, _) = &p[COLORBAR_STEPS - 1] else {
        panic!("not a fill")
    };
    assert_eq!(b1.top(), 0.0);
}
