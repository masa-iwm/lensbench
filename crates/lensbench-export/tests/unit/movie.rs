//! `lensbench_export::movie` の試験

use lensbench_core::param::{Kind, Param};
use lensbench_export::d2::{Background, Options2D};
use lensbench_export::movie;
use lensbench_export::scene::{self, Scene};
use std::path::Path;

type Image = (usize, usize, Vec<[u8; 3]>);

fn png(p: &Path) -> Image {
    let f = std::io::BufReader::new(std::fs::File::open(p).unwrap());
    let mut r = png::Decoder::new(f).read_info().unwrap();
    let mut b = vec![0; r.output_buffer_size().unwrap()];
    let i = r.next_frame(&mut b).unwrap();
    let px = b[..i.buffer_size()].as_chunks::<3>().0.to_vec();
    (i.width as usize, i.height as usize, px)
}

/// GIF を規格のとおりに読む（重ねる前のコマを残す書き方だけ）。1 コマの時間 [0.01 秒] と、重ねた後のコマ
fn gif(p: &Path) -> (u16, Vec<Image>) {
    let b = std::fs::read(p).unwrap();
    let word = |i: usize| usize::from(u16::from_le_bytes([b[i], b[i + 1]]));
    assert_eq!(&b[..6], b"GIF89a");
    let (w, h) = (word(6), word(8));
    let table = b[13..13 + 768].as_chunks::<3>().0;
    let mut i = 13 + 768;
    let mut now = vec![[0; 3]; w * h];
    let (mut delay, mut out) = (0, Vec::new());
    loop {
        // 部品の中身（255 バイトまでの塊の並び）と、その次の場所
        let blocks = |mut i: usize| {
            let mut v = Vec::new();
            while b[i] != 0 {
                v.extend(&b[i + 1..=i + usize::from(b[i])]);
                i += 1 + usize::from(b[i]);
            }
            (v, i + 1)
        };
        match b[i] {
            0x21 => {
                if b[i + 1] == 0xf9 {
                    delay = word(i + 4) as u16;
                }
                i = blocks(i + 2).1;
            }
            0x2c => {
                let [x, y, dx, dy] = [1, 3, 5, 7].map(|k| word(i + k));
                let (data, next) = blocks(i + 11);
                let px = weezl::decode::Decoder::new(weezl::BitOrder::Lsb, b[i + 10])
                    .decode(&data)
                    .unwrap();
                assert_eq!(px.len(), dx * dy);
                for (k, c) in px.iter().enumerate() {
                    now[(y + k / dx) * w + x + k % dx] = table[usize::from(*c)];
                }
                out.push((w, h, now.clone()));
                i = next;
            }
            0x3b => return (delay, out),
            x => panic!("{x:#x}"),
        }
    }
}

/// GIF は連番の PNG と同じ絵で行って戻る。全部のコマの大きさと縮尺が同じ
#[test]
fn a_gif_plays_the_same_images_there_and_back() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let mut s =
        lensbench_formats::zmx::load(format!("{root}/tests/aim_wide/W2/system.zmx").as_ref())
            .unwrap();
    let mut frame = |t: f64| -> (Scene, String) {
        let n = s.image() - 1;
        let to = s.surfaces[n].t + t;
        s.set_param(Param::new(n, Kind::Thick), to).unwrap();
        (
            scene::build(&s, &Default::default()).unwrap(),
            format!("focus: {t} mm"),
        )
    };
    let frames = [frame(0.0), frame(5.0), frame(5.0), frame(3.0)];
    let dir = std::env::temp_dir().join(format!("lb-movie-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let o = Options2D {
        width: 400,
        ..Default::default()
    };
    let write = |name: &str| movie::write(&dir.join(name), &frames, &o, 12.5).unwrap();
    let files = write("a.png");
    assert_eq!(
        files,
        [1, 2, 3, 4].map(|i| dir.join(format!("a_00{i}.png")))
    );
    let want: Vec<Image> = files.iter().map(|p| png(p)).collect();
    assert_eq!(write("a.gif"), [dir.join("a.gif")]);
    let (delay, got) = gif(&dir.join("a.gif"));
    assert_eq!((delay, got.len()), (8, 6));
    for (g, k) in got.iter().zip([0, 1, 2, 3, 2, 1]) {
        let w = &want[k];
        assert_eq!((g.0, g.1, w.0), (w.0, w.1, 400));
        // 色の表は 256 色。地の白はそのままで、線の縁の細かい色だけがずれる
        let far: Vec<u8> = (g.2.iter().zip(&w.2))
            .map(|(a, b)| (0..3).map(|k| a[k].abs_diff(b[k])).max().unwrap())
            .collect();
        assert!(*far.iter().max().unwrap() <= 40);
        let edge = far.iter().filter(|x| **x > 20).count();
        assert!(100 * edge < far.len(), "{edge} / {}", far.len());
        let white = |x: &[u8; 3]| *x == [255; 3];
        assert!((g.2.iter().zip(&w.2)).all(|(a, b)| !white(b) || white(a)));
    }
    // レンズの左の端は動かず、位置の字だけが違う行がある
    let left =
        |i: &Image| (0..i.0).find(|x| (0..i.1 * 9 / 10).any(|y| i.2[y * i.0 + x] != [255; 3]));
    assert_eq!(left(&want[0]), left(&want[3]));
    assert_ne!(want[0].2, want[1].2);
    let e = movie::write(&dir.join("a.svg"), &frames, &o, 10.0).unwrap_err();
    assert!(e.to_string().contains("gif or png"), "{e}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 透明な背景は連番の PNG に効き、白の上に重ねると白で書いた物と同じ。半透明を持てない GIF は、いつも白い地
#[test]
fn a_transparent_background_is_for_the_images_and_a_gif_stays_white() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let s = lensbench_formats::zmx::load(format!("{root}/tests/aim_wide/W2/system.zmx").as_ref())
        .unwrap();
    let frame = |t: &str| {
        let sc = scene::build(&s, &Default::default()).unwrap();
        (sc, t.to_string())
    };
    let frames = [frame("focus: 0 mm"), frame("focus: 1 mm")];
    let dir = std::env::temp_dir().join(format!("lb-movie-clear-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, background| {
        let o = Options2D {
            width: 400,
            background,
            ..Default::default()
        };
        movie::write(&dir.join(name), &frames, &o, 10.0).unwrap()
    };
    let white = write("w.png", Background::White);
    let clear = write("t.png", Background::Transparent);
    for (w, t) in white.iter().zip(&clear) {
        let f = std::io::BufReader::new(std::fs::File::open(t).unwrap());
        let mut r = png::Decoder::new(f).read_info().unwrap();
        let mut b = vec![0; r.output_buffer_size().unwrap()];
        let i = r.next_frame(&mut b).unwrap();
        assert_eq!(i.color_type, png::ColorType::Rgba);
        let px = b[..i.buffer_size()].as_chunks::<4>().0;
        assert!(px.iter().any(|p| p[3] == 0));
        let (_, _, w) = png(w);
        assert_eq!(w.len(), px.len());
        for (w, p) in w.iter().zip(px) {
            let a = f64::from(p[3]) / 255.0;
            for k in 0..3 {
                let over = f64::from(p[k]) * a + 255.0 * (1.0 - a);
                assert!((over - f64::from(w[k])).abs() <= 1.0, "{p:?} {w:?}");
            }
        }
    }
    let gif = |b| std::fs::read(&write("a.gif", b)[0]).unwrap();
    assert!(gif(Background::White) == gif(Background::Transparent));
    std::fs::remove_dir_all(&dir).unwrap();
}
