//! `lensbench_export::image` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_export::image::*;

#[test]
fn png_channels_read_back() {
    let dir = std::env::temp_dir().join(format!("lb_png_{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&dir).unwrap();
    let f = dir.join("c.png");
    let ch = vec![
        vec![0.0, 0.5, 1.0, 2.0],
        vec![1.0, 0.0, 0.25, 0.0],
        vec![0.0; 4],
    ];
    write_png16_channels(&f, 2, 2, &ch).unwrap();
    let (w, h, back) = read_png(&f).unwrap();
    assert_eq!((w, h, back.len()), (2, 2, 3));
    assert!((back[0][1] - 0.5).abs() < 1e-4 && back[0][3] == 1.0 && back[1][2] > 0.24);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tiff_reads_back() {
    let dir = std::env::temp_dir().join(format!("lb_img_{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&dir).unwrap();
    let grid = vec![0.0, 1.0, 2.0, f64::NAN, 4.0, 5.0];
    let u = to_u16(&grid, 3, 2, Some((0.0, 5.0)));
    // 行 0 = 上 = 格子の最後の行
    assert_eq!(u, vec![0, 52428, 65535, 0, 13107, 26214]);
    let p = dir.join("a.tif");
    write_tiff(&p, 3, 2, Some(&u), None, "{\"a\": \"µ\"}", "lensbench").unwrap();
    let (v, nx, ny) = read_tiff(&p).unwrap();
    assert_eq!((nx, ny), (3, 2));
    assert_eq!(v, u.iter().map(|&x| x as f64).collect::<Vec<_>>());
    let f: Vec<f32> = vec![1.5, f32::NAN, -2.0, 3.0];
    let p2 = dir.join("b.tif");
    write_tiff(&p2, 2, 2, None, Some(&f), "{}", "lensbench").unwrap();
    let (v2, _, _) = read_tiff(&p2).unwrap();
    assert_eq!(v2[0], 1.5);
    assert!(v2[1].is_nan());
    write_png16(&dir.join("c.png"), 3, 2, &u).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
