use super::*;
use lensbench_analysis::figure::{Axis, Key, Overlay, Row, Text as T, Tick};

/// 字は 1 字 6×12 点とみる
fn m(t: &str, _: Font) -> V2 {
    v2(6.0 * t.chars().count() as f32, 12.0)
}

fn fig(panels: Vec<Panel>, columns: usize) -> Figure {
    Figure {
        views: vec![View {
            columns,
            panels,
            ..View::default()
        }],
        ..Figure::default()
    }
}

fn line(name: &str, pts: &[[f64; 2]]) -> Series {
    Series::new(T::raw(name), Tone::Index(0), pts.to_vec())
}

fn curve() -> Figure {
    let mut p = Panel::new(Axis::default(), Axis::default());
    p.series = vec![
        line("T", &[[0.0, 1.0], [100.0, 0.0]]),
        line("S", &[[0.0, 1.0], [100.0, 0.5]]),
    ];
    p.legend = true;
    p.cursor = Cursor::X;
    fig(vec![p], 1)
}

fn texts(p: &[Prim]) -> Vec<String> {
    p.iter()
        .filter_map(|p| match p {
            Prim::Text(t) => Some(t.text.to_string()),
            _ => None,
        })
        .collect()
}

fn plot<'a>(fig: &'a Figure, look: &'a Look) -> Plot<'a> {
    let style = Style {
        ink: Rgba::hex(0),
        weak: Rgba::hex(0x808080),
        back: Rgba::hex(0xFFFFFF),
        series: &|i| Rgba::hex(i as u32 + 1),
        wave: &|_| Rgba::hex(0xFF0000),
        intensity: "Intensity",
    };
    Plot { fig, look, style }
}

fn drawn(f: &Figure, look: &Look, zoom: &Zoom) -> Drawn {
    plot(f, look).draw(zoom, v2(400.0, 300.0), &mut m)
}

/// 線の図: 目盛り・凡例・線が枠の中に入る
#[test]
fn a_curve_fills_its_frame() {
    let d = drawn(&curve(), &Look::default(), &Zoom::new());
    let g = d.graphs[0];
    assert_eq!((g.x, g.y), ([0.0, 100.0], [0.0, 1.0]));
    let t = texts(&d.prims);
    for s in ["0", "100", "1.0", "0.4", "T", "S"] {
        assert!(t.iter().any(|x| x == s), "{s} in {t:?}");
    }
    let r = g.rect.expand(0.1);
    let long = d.prims.iter().filter_map(|p| match p {
        Prim::Line(l, _, w) if *w == 1.5 => Some(l),
        _ => None,
    });
    assert_eq!(
        long.inspect(|l| assert!(l.iter().all(|p| r.contains(*p))))
            .count(),
        2
    );
}

/// 拡大: 点の下の値は動かず、戻すと最初の範囲。はみ出す線は枠で切る
#[test]
fn zoom_keeps_the_point_under_the_pointer() {
    let (f, look, mut z) = (curve(), Look::default(), Zoom::new());
    let d = drawn(&f, &look, &z);
    let p = d.graphs[0].at([25.0, 0.75]);
    let k = PanZoom {
        zoom: 2.0,
        zoom_xy: V2::splat(2.0),
        at: Some(p),
        ..PanZoom::NONE
    };
    plot(&f, &look).navigate(&d, &mut z, &k, Some(p));
    let e = drawn(&f, &look, &z);
    let g = e.graphs[0];
    let v = g.value(p);
    assert!(
        (v[0] - 25.0).abs() < 1e-3 && (v[1] - 0.75).abs() < 1e-5,
        "{v:?}"
    );
    assert!((g.x[1] - g.x[0] - 50.0).abs() < 1e-3, "{g:?}");
    let r = g.rect.expand(0.1);
    for q in &e.prims {
        if let Prim::Line(l, _, 1.5) = q {
            assert!(l.iter().all(|p| r.contains(*p)));
        }
    }
    plot(&f, &look).navigate(
        &e,
        &mut z,
        &PanZoom {
            reset: true,
            ..PanZoom::NONE
        },
        Some(p),
    );
    assert!(z.is_empty());
}

/// カーソルの値: 曲線ごとの値、色の図は画素の値
#[test]
fn the_pointer_reads_values() {
    let (f, look) = (curve(), Look::default());
    let d = drawn(&f, &look, &Zoom::new());
    let size = v2(400.0, 300.0);
    let t = texts(&plot(&f, &look).readout(&d, d.graphs[0].at([50.0, 0.2]), size, &mut m));
    assert!(
        t.iter().any(|x| x == "T 0.5") && t.iter().any(|x| x == "S 0.75"),
        "{t:?}"
    );
    assert!(plot(&f, &look)
        .readout(&d, v2(-5.0, 0.0), size, &mut m)
        .is_empty());

    let im = Image {
        range: [0.0, 4.0],
        ..Image::from_rows(&[0.0, 1.0], &[0.0, 1.0], &[vec![1.0, 2.0], vec![3.0, 4.0]]).unwrap()
    };
    let f = fig(vec![Panel::image(Axis::default(), Axis::default(), im)], 1);
    let d = drawn(&f, &look, &Zoom::new());
    assert_eq!(
        (d.images.len(), d.images[0].part),
        (1, [0.0, 0.0, 1.0, 1.0])
    );
    // 縦横の縮尺がそろう
    let r = d.images[0].rect;
    assert!((r.width() - r.height()).abs() < 0.1, "{r:?}");
    let t = texts(&plot(&f, &look).readout(&d, d.graphs[0].at([1.0, 0.0]), size, &mut m));
    assert!(t.iter().any(|x| x.trim() == "2"), "{t:?}");
    // 右半分だけに拡大すると、画像も右半分だけを置く
    let half = Zoom::from([(0, [0.5, 1.5, -0.5, 1.5])]);
    assert_eq!(drawn(&f, &look, &half).images[0].part, [0.5, 0.0, 0.5, 1.0]);
}

/// 名前の目盛りの軸では、番号でなくいちばん近い目盛りの名前と、そこの値を読む
#[test]
fn the_pointer_reads_named_ticks() {
    let ticks = ["F/2", "F/4", "F/8"].iter().enumerate();
    let ticks = ticks.map(|(k, t)| Tick {
        at: k as f64,
        label: T::raw(*t),
        ..Default::default()
    });
    let axis = Axis::default().ticks(ticks.collect());
    let mut p = Panel::new(axis, Axis::default());
    p.series = vec![line("best", &[[0.0, 0.0], [1.0, 0.5], [2.0, 0.7]])];
    let (f, look) = (fig(vec![p], 1), Look::default());
    let d = drawn(&f, &look, &Zoom::new());
    let at = d.graphs[0].at([1.2, 0.3]);
    let t = texts(&plot(&f, &look).readout(&d, at, v2(400.0, 300.0), &mut m));
    assert!(t.iter().any(|x| x == "F/4"), "{t:?}");
    assert!(t.iter().any(|x| x == "best 0.5"), "{t:?}");
}

/// 長い題は「·」で 2 行に、字の列は幅で折り、入らない分は … に
#[test]
fn long_words_wrap() {
    assert_eq!(wrap("one two three", 48.0, 3, &mut m), ["one two", "three"]);
    assert_eq!(wrap("abcdefghij", 30.0, 1, &mut m), ["abcd…"]);
    assert_eq!(wrap("あいうえお", 18.0, 2, &mut m), ["あいう", "えお"]);
    let mut p = Panel::new(Axis::default(), Axis::default());
    p.title = Some(T::raw("Field 1 (0, 0) · RMS 1.234 µm"));
    assert_eq!(title(&p, 100.0, &mut m), ["Field 1 (0, 0)", "RMS 1.234 µm"]);
}

/// 重なる点の雲は、見分けられる数だけ塗る
#[test]
fn a_cloud_paints_each_place_once() {
    let mut p = Panel::new(Axis::default(), Axis::default());
    let pts = (0..5000)
        .map(|i| [(i % 10) as f64, (i % 7) as f64])
        .collect();
    p.series = vec![Series::new(T::raw(""), Tone::Index(0), pts).dots()];
    let d = drawn(&fig(vec![p], 1), &Look::default(), &Zoom::new());
    assert_eq!(
        d.prims
            .iter()
            .filter(|p| matches!(p, Prim::Fill(..)))
            .count(),
        70
    );
}

/// 重ねた比べる相手の点は × で、今の点（四角）と形で見分けられる。凡例も ×
#[test]
fn points_of_the_other_result_are_crosses() {
    let pts: Vec<_> = (0..400)
        .map(|i| [(i % 20) as f64, (i / 20) as f64])
        .collect();
    let mut p = Panel::new(Axis::default(), Axis::default());
    p.series = vec![Series::new(T::raw("a"), Tone::Index(0), pts).dots()];
    p.legend = true;
    let now = fig(vec![p], 1);
    // （四角、×）の数。× は斜めの線 2 本
    let count = |f: &Figure| {
        let d = drawn(f, &Look::default(), &Zoom::new());
        let slanted = |p: &&Prim| matches!(p, Prim::Line(q, _, _) if q.len() == 2 && q[0].x != q[1].x && q[0].y != q[1].y);
        let squares = d.prims.iter().filter(|p| matches!(p, Prim::Fill(..)));
        (squares.count(), d.prims.iter().filter(slanted).count() / 2)
    };
    assert_eq!(count(&now), (400, 0));
    let mut both = now.overlay(&now, &Overlay::Other(T::raw("kept")));
    // 凡例の四角 1 つと × 1 つが増える
    let (squares, crosses) = count(&both);
    assert_eq!(squares, 401);
    assert!(crosses > 100, "{crosses}");
    // 見方が凡例を持つ図（スポット）でも、相手の名前の見本は ×
    let mut keyed = now.clone();
    keyed.views[0].key = vec![Key::tone(Tone::Index(0), T::raw("0.55 µm"))];
    both = keyed.overlay(&keyed, &Overlay::Other(T::raw("kept")));
    let k = both.views[0].key.last().unwrap();
    assert!(k.cross && k.stroke.is_none() && k.label == T::raw("kept"));
}

/// 縦に並ぶ同じ軸のグラフは、横軸の名前をいちばん下にだけ出す
#[test]
fn stacked_graphs_share_the_name_of_the_axis() {
    let mut p = curve().views[0].panels[0].clone();
    p.x.label = T::raw("mm");
    let t = |cols: usize, m: &mut dyn FnMut(&str, Font) -> V2| {
        let f = fig(vec![p.clone(); 4], cols);
        let d = plot(&f, &Look::default()).draw(&Zoom::new(), v2(400.0, 600.0), m);
        texts(&d.prims).iter().filter(|t| *t == "mm").count()
    };
    assert_eq!((t(2, &mut m), t(1, &mut m)), (2, 1));
}

/// 狭いカードでは列を減らし、足りない高さはカードの中で送る。表は行の数だけの高さ
#[test]
fn narrow_cards_stack_and_scroll() {
    let p = curve().views[0].panels[0].clone();
    let f = fig(vec![p; 4], 4);
    let look = Look::default();
    let left = |w: f32| {
        let d = plot(&f, &look).draw(&Zoom::new(), v2(w, 700.0), &mut m);
        d.graphs
            .iter()
            .map(|g| g.rect.left() as i32)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    };
    assert_eq!((left(700.0), left(330.0), left(200.0)), (4, 2, 1));
    assert_eq!(plot(&f, &look).needed(700.0, 300.0, &mut m), 300.0);
    assert!(plot(&f, &look).needed(200.0, 300.0, &mut m) > 480.0);
    let row = |i: usize| Row {
        label: T::raw(format!("r{i}")),
        value: T::raw("1"),
        more: vec![],
    };
    let f = fig(vec![Panel::rows((0..100).map(row).collect())], 1);
    assert!(is_table(&f.views[0]) && plot(&f, &look).needed(300.0, 300.0, &mut m) > 1500.0);
}

/// 1 字だけの狭い列や空の列があっても、右の列まで描く。残りの幅が無くなったら、そこから右は描かない
#[test]
fn a_narrow_column_does_not_end_the_table() {
    let row = |i: usize| Row {
        label: T::raw(format!("{i}")),
        value: T::raw(""),
        more: vec![T::raw(format!("key{i}")), T::raw("table")],
    };
    let mut p = Panel::rows((1..4).map(row).collect());
    p.head = ["面", "", "境界", "種類"].map(T::raw).to_vec();
    let f = fig(vec![p], 1);
    let at = |w: f32| {
        texts(
            &plot(&f, &Look::default())
                .draw(&Zoom::new(), v2(w, 300.0), &mut m)
                .prims,
        )
    };
    let t = at(400.0);
    for s in ["面", "境界", "種類", "1", "key1", "3", "key3", "table"] {
        assert!(t.iter().any(|x| x == s), "{s} in {t:?}");
    }
    let t = at(50.0);
    assert!(
        t.iter().any(|x| x == "3") && !t.iter().any(|x| x == "種類"),
        "{t:?}"
    );
}

/// 凡例で隠した系列は、線・カーソルの値・縦軸の範囲から消え、凡例には薄く残って戻せる
#[test]
fn a_hidden_curve_leaves_the_graph_but_not_the_legend() {
    let mut f = curve();
    f.views[0].panels[0].series[1].points = vec![[0.0, 0.0], [100.0, 40.0]];
    let mut look = Look::default();
    let d = drawn(&f, &look, &Zoom::new());
    assert_eq!(d.graphs[0].y, [0.0, 40.0]);
    let name = d.toggles[1].1.clone();
    assert_eq!((d.toggles.len(), name.as_str()), (2, "S"));
    look.hidden.insert(name);
    let d = drawn(&f, &look, &Zoom::new());
    assert_eq!((d.graphs[0].y, d.toggles.len()), ([0.0, 1.0], 2));
    let t =
        texts(&plot(&f, &look).readout(&d, d.graphs[0].at([50.0, 0.2]), v2(400.0, 300.0), &mut m));
    assert!(
        t.iter().any(|x| x == "T 0.5") && !t.iter().any(|x| x.starts_with("S ")),
        "{t:?}"
    );
}

/// 前の結果の線は、今の結果の横軸の終わりで切る。写す点に前の結果は入らない
#[test]
fn the_previous_curve_ends_with_the_present_one() {
    let mut f = curve();
    let mut old = line("old", &[[0.0, 1.0], [80.0, 0.5], [95.0, 0.4]]);
    old.layer = Layer::Prev;
    let p = &mut f.views[0].panels[0];
    p.series = vec![line("T, a", &[[0.0, 1.0], [85.0, 0.0]]), old];
    let look = Look::default();
    let d = drawn(&f, &look, &Zoom::new());
    let g = d.graphs[0];
    let end = d.prims.iter().find_map(|p| match p {
        Prim::Line(l, _, 1.0) if l.len() == 2 => l.last().copied(),
        _ => None,
    });
    let want = g.at([80.0, 0.5]);
    assert!(
        end.is_some_and(|e| (e.x - want.x).abs() < 0.1),
        "{end:?} {want:?}"
    );
    let csv = plot(&f, &look).csv(0);
    assert_eq!(
        csv.as_deref(),
        Some("series,x,y\n\"T, a\",0,1\n\"T, a\",85,0\n")
    );
}

/// 注意の文が多い図は、最初の文だけを図の上に出し、残りは図の下へ送る（図が文に押し出されない）
#[test]
fn many_notes_go_below_the_graph() {
    let mut f = curve();
    f.notes = (0..12).map(|i| T::raw(format!("note {i}"))).collect();
    let look = Look::default();
    let p = plot(&f, &look);
    let h = p.needed(400.0, 300.0, &mut m);
    assert_eq!(h, 300.0 + GAP + 11.0 * LINE);
    let d = p.draw(&Zoom::new(), v2(400.0, h), &mut m);
    let y = |s: &str| {
        let hit = d.prims.iter().find_map(|p| match p {
            Prim::Text(t) if t.text == s => Some(t.pos.y),
            _ => None,
        });
        hit.unwrap_or_else(|| panic!("{s}"))
    };
    let g = d.graphs[0].rect;
    assert!(y("note 0") < g.top() && g.bottom() < y("note 1") && g.bottom() < 300.0);
    assert!(y("note 11") + LINE <= h + 0.1);
    // カードの下の端（300）に 1 行目の字の上だけが見えない
    assert!(y("note 1") >= 300.0 + 6.0);
    // 送らなくても見える所に、続きがあると書く（紙には全部が出るので書かない）
    let more = y("▼ Scroll down for 11 more lines");
    assert!(g.bottom() < more && more + LINE <= 300.0 + 0.1);
    let paper = Look {
        full_legend: true,
        ..Look::default()
    };
    let d = plot(&f, &paper).draw(&Zoom::new(), v2(400.0, h), &mut m);
    assert!(!texts(&d.prims).iter().any(|t| t.contains("Scroll")));
    f.notes.truncate(3);
    assert_eq!(plot(&f, &look).needed(400.0, 300.0, &mut m), 300.0);
}

/// 棒の札（名前と値）は、端の棒を指しても図の中に収まる
#[test]
fn a_bar_label_stays_inside_the_figure() {
    use lensbench_analysis::figure::Bars;
    let mut p = Panel::new(Axis::default(), Axis::default());
    p.bars = vec![Bars {
        name: T::raw("Field 1"),
        tone: Tone::Field(1),
        bars: (1..=9).map(|i| [i as f64, 0.1 * i as f64 - 0.5]).collect(),
        width: 0.8,
        labels: (1..=9).map(|i| T::raw(format!("Z{i}"))).collect(),
    }];
    let (f, look) = (fig(vec![p], 1), Look::default());
    let d = drawn(&f, &look, &Zoom::new());
    let size = v2(400.0, 300.0);
    for (x, name) in [(1.0, "Z1 Field 1"), (9.0, "Z9 Field 1")] {
        let r = d.graphs[0].rect;
        for y in [r.top() + 1.0, r.bottom() - 1.0] {
            let at = v2(d.graphs[0].at([x, 0.0]).x, y);
            let out = plot(&f, &look).readout(&d, at, size, &mut m);
            assert!(texts(&out).iter().any(|t| t == name), "{:?}", texts(&out));
            let Some(Prim::Fill(b, _)) = out.first() else {
                panic!("no back")
            };
            assert!(b.left() >= 0.0 && b.top() >= 0.0, "{b:?}");
            assert!(b.right() <= size.x && b.bottom() <= size.y, "{b:?}");
        }
    }
}

/// 長い注意の文も全文を出す: 1 つだけで長ければ、上には初めの 2 行、全文は図の下に
#[test]
fn a_long_note_is_shown_in_full() {
    let mut f = curve();
    let words: Vec<String> = (0..60).map(|i| format!("word{i}")).collect();
    f.notes = vec![T::raw(words.join(" "))];
    let look = Look::default();
    let p = plot(&f, &look);
    let h = p.needed(400.0, 300.0, &mut m);
    let d = p.draw(&Zoom::new(), v2(400.0, h), &mut m);
    let g = d.graphs[0].rect;
    let (mut above, mut below) = (Vec::new(), Vec::new());
    for p in &d.prims {
        if let Prim::Text(t) = p {
            if t.text.contains("word") {
                let to = if t.pos.y < g.top() {
                    &mut above
                } else {
                    &mut below
                };
                to.push(t.text.to_string());
                assert!(t.pos.y + LINE <= h + 0.1);
            }
        }
    }
    assert_eq!(above.len(), 2);
    assert!(above[1].ends_with('…'));
    assert_eq!(below.join(" "), words.join(" "));
}

/// 目盛りの上の拡大は枠の端を中心にする。画面の座標から移す丸めで端の少し外に出ても、その値は動かない
#[test]
fn zoom_on_the_ticks_keeps_the_value_under_the_pointer() {
    let panel = || curve().views.remove(0).panels.remove(0);
    let f = fig((0..6).map(|_| panel()).collect(), 3);
    let look = Look::default();
    let p = plot(&f, &look);
    for i in 0..200 {
        // 画面での図の左上と大きさ
        let off = v2(1100.0 + i as f32, 150.0 + (i % 37) as f32);
        let size = v2(620.0 + (i % 53) as f32, 640.0 + (i % 41) as f32);
        let d = p.draw(&Zoom::new(), size, &mut m);
        for g in &d.graphs {
            let r = g.rect.translate(off);
            let o = g.outer.translate(off).min - g.outer.min;
            let on_x = v2(r.left() + r.width() * 0.2, r.bottom()) - o;
            let on_y = v2(r.left(), r.top() + r.height() * 0.2) - o;
            for (at, zoom_xy) in [(on_x, v2(2.0, 1.0)), (on_y, v2(1.0, 2.0))] {
                let mut z = Zoom::new();
                let pz = PanZoom {
                    zoom_xy,
                    at: Some(at),
                    ..PanZoom::NONE
                };
                p.navigate(&d, &mut z, &pz, Some(g.rect.center()));
                let [x0, x1, y0, y1] = z[&g.panel];
                let now = Graph {
                    x: [x0, x1],
                    y: [y0, y1],
                    ..*g
                };
                let (a, b) = (g.value(at), now.value(at));
                assert!((a[0] - b[0]).abs() < 0.1, "{a:?} {b:?}");
                assert!((a[1] - b[1]).abs() < 1e-3, "{a:?} {b:?}");
            }
        }
    }
}

/// 凡例で隠した棒は、指しても値を出さない
#[test]
fn a_hidden_bar_has_no_readout() {
    use lensbench_analysis::figure::Bars;
    let mut p = Panel::new(Axis::default(), Axis::default());
    let bar = |n: &str, x: f64| Bars {
        name: T::raw(n),
        tone: Tone::Index(0),
        bars: vec![[x, 1.0]],
        width: 0.4,
        labels: Vec::new(),
    };
    p.bars = vec![bar("A", 0.0), bar("B", 1.0)];
    p.legend = true;
    let f = fig(vec![p], 1);
    let read = |hidden: &[&str]| {
        let look = Look {
            hidden: hidden.iter().map(|s| s.to_string()).collect(),
            ..Look::default()
        };
        // 隠すと横軸の範囲が変わるので、範囲を決めて同じ所を指す
        let zoom = Zoom::from([(0, [-1.0, 2.0, 0.0, 1.0])]);
        let d = drawn(&f, &look, &zoom);
        let at = d.graphs[0].at([0.0, 0.5]);
        texts(&plot(&f, &look).readout(&d, at, v2(400.0, 300.0), &mut m))
    };
    assert!(read(&[]).contains(&"A".to_owned()));
    assert!(!read(&["A"]).contains(&"A".to_owned()));
}

/// 縮尺をそろえる図の縦軸の名前は、横長でも縦長でも目盛りの字と重ならない
#[test]
fn the_name_of_the_axis_is_clear_of_the_ticks() {
    let look = Look::default();
    let mut sides = 0;
    for ratio in [0.2, 0.4, 0.6, 0.8, 1.0, 1.3, 2.0, 4.0] {
        let h = 10.0 * ratio;
        let mut p = Panel::new(
            Axis::new(T::raw("z")).range(0.0, 10.0),
            Axis::new(T::raw("y [mm]")).range(-h, h),
        );
        p.equal = true;
        p.series = vec![line("a", &[[0.0, -h], [10.0, h]])];
        let f = fig(vec![p], 1);
        for size in [v2(640.0, 360.0), v2(300.0, 300.0), v2(400.0, 200.0)] {
            let d = plot(&f, &look).draw(&Zoom::new(), size, &mut m);
            let boxes: Vec<(String, Rect2)> = (d.prims.iter())
                .filter_map(|p| match p {
                    Prim::Text(t) => {
                        let r = crate::geom::anchor(t.align, t.pos, m(&t.text, t.font));
                        Some((t.text.to_string(), r))
                    }
                    _ => None,
                })
                .collect();
            let name = boxes.iter().find(|b| b.0 == "y [mm]").unwrap().1;
            for (t, r) in boxes.iter().filter(|b| b.0 != "y [mm]") {
                assert!(!name.intersects(*r), "{ratio} {size:?}: {t} {r:?} {name:?}");
            }
            sides += usize::from(name.bottom() > d.graphs[0].rect.top());
        }
    }
    assert!(sides > 0, "never beside the frame");
}

/// 凡例を省かない図（画像）は、画面なら「+N」に省く行の分だけ下へ伸びる。グラフは画面と同じか少し大きく、名前が全部出る
#[test]
fn a_full_legend_grows_the_figure_not_shrinks_the_graph() {
    let name = |i: usize| format!("a long series name {i}");
    let mut p = Panel::new(Axis::default(), Axis::default());
    p.series = (0..40)
        .map(|i| line(&name(i), &[[0.0, 0.0], [1.0, i as f64]]))
        .collect();
    let f = fig(vec![p], 1);
    let at = |full_legend: bool| {
        let look = Look {
            full_legend,
            ..Look::default()
        };
        let p = plot(&f, &look);
        let h = p.needed(400.0, 300.0, &mut m);
        let d = p.draw(&Zoom::new(), v2(400.0, h), &mut m);
        (h, d.graphs[0].rect.height(), texts(&d.prims))
    };
    let (h, screen, said) = at(false);
    assert_eq!(h, 300.0);
    assert!(said.iter().any(|t| t.starts_with('+')));
    let (h, graph, said) = at(true);
    assert!(h > 300.0 && graph >= screen, "{h} {graph} {screen}");
    assert!(!said.iter().any(|t| t.starts_with('+')));
    assert!((0..40).all(|i| said.iter().any(|t| *t == name(i))));
}

/// 紙の高さは、縮尺をそろえた横長の図では幅を使い切る分だけ
#[test]
fn a_wide_graph_leaves_no_gap_on_paper() {
    let mut p = Panel::new(
        Axis::new(T::raw("z")).range(0.0, 100.0),
        Axis::new(T::raw("y")).range(-10.0, 10.0),
    );
    p.equal = true;
    let look = Look {
        full_legend: true,
        ..Look::default()
    };
    let f = fig(vec![p], 1);
    let h = plot(&f, &look).page_height(640.0, 360.0, &mut m);
    let d = plot(&f, &look).draw(&Zoom::new(), v2(640.0, h), &mut m);
    let r = d.graphs[0].rect;
    assert!(r.width() > 590.0, "{r:?}");
    assert!(h - r.bottom() < 60.0, "{h} {r:?}");
}

/// 重ねた前の結果は、凡例に 1 つだけ出る（今の線の名前が 1 つの図でも）。隠しても項目は残り、線は消える
#[test]
fn the_result_before_the_change_is_in_the_legend_once() {
    let hide = Look {
        hidden: ["Before".to_string()].into_iter().collect(),
        ..Look::default()
    };
    let count = |f: &Figure, look: &Look| {
        let t = texts(&drawn(f, look, &Zoom::new()).prims);
        t.iter().filter(|t| *t == "Before").count()
    };
    for now in [1, 2] {
        let mut f = curve();
        let all = &mut f.views[0].panels[0].series;
        all.truncate(now);
        let mut before = all.clone();
        assert_eq!(count(&f, &Look::default()), 0);
        for s in &mut before {
            s.layer = Layer::Prev;
            s.name = T::raw("Before");
        }
        f.views[0].panels[0].series.extend(before);
        assert_eq!(count(&f, &Look::default()), 1, "{now}");
        assert_eq!(count(&f, &hide), 1, "{now}");
        let prims = |look: &Look| drawn(&f, look, &Zoom::new()).prims.len();
        assert!(prims(&hide) < prims(&Look::default()));
    }
}

/// 値が大きく下がっても、今の曲線が枠いっぱいに見える（前の結果は枠で切れる）。少しの違いなら前の結果も全部入る
#[test]
fn the_previous_curve_does_not_flatten_the_present_one() {
    let top = |now: f64| {
        let mut f = curve();
        let mut old = line("old", &[[0.0, 1.0], [100.0, 0.0]]);
        old.layer = Layer::Prev;
        f.views[0].panels[0].series = vec![line("T", &[[0.0, now], [100.0, 0.0]]), old];
        drawn(&f, &Look::default(), &Zoom::new()).graphs[0].y[1]
    };
    assert!(top(0.01) < 0.02, "{}", top(0.01));
    assert!(top(0.5) >= 1.0, "{}", top(0.5));
}

/// グラフと表を持つ見方では、表はグラフの下の行に出る
#[test]
fn a_table_goes_below_the_graphs() {
    let mut f = curve();
    let g = f.views[0].panels[0].clone();
    let t = Panel {
        table: vec![Row::new(T::raw("RMS"), T::raw("1 µm"))],
        ..Panel::default()
    };
    f.views[0].panels = vec![g.clone(), g, t];
    f.views[0].columns = 3;
    let look = Look::default();
    let d = drawn(&f, &look, &Zoom::new());
    let bottom = d.graphs.iter().map(|g| g.rect.bottom()).fold(0.0, f32::max);
    let y = d.prims.iter().find_map(|p| match p {
        Prim::Text(t) if t.text == "1 µm" => Some(t.pos.y),
        _ => None,
    });
    assert_eq!(d.graphs.len(), 2);
    assert!(y.is_some_and(|y| y > bottom), "{y:?} {bottom}");
}

/// 1 点だけの線（周波数を 1 つだけ指定した MTF）は印で見える。実線は塗った円、破線は輪
#[test]
fn a_curve_of_one_point_is_a_mark() {
    let mut f = curve();
    let p = &mut f.views[0].panels[0];
    p.legend = false;
    for s in &mut p.series {
        s.points.truncate(1);
    }
    p.series[1].stroke = Stroke::Dashed;
    let d = drawn(&f, &Look::default(), &Zoom::new());
    let of = |k: fn(&Prim) -> bool| d.prims.iter().filter(|p| k(p)).count();
    assert_eq!(of(|p| matches!(p, Prim::Dot(..))), 1);
    assert_eq!(of(|p| matches!(p, Prim::Ring(..))), 1);
}
/// 対数の軸: 点は log10 でも、目盛りとカーソルは元の値で出す。狭い範囲でも目盛りが 2 つは出る
#[test]
fn a_log_axis_shows_the_values_themselves() {
    for (r, want) in [
        ([-2.0, 1.0], vec!["0.01", "0.1", "1", "10"]),
        ([0.9, 2.1], vec!["10", "20", "50", "100"]),
        ([-9.0, 0.0], vec!["1e-8", "1e-6", "1e-4", "0.01", "1"]),
    ] {
        let t: Vec<String> = log_ticks(r, 5.0).into_iter().map(|t| t.1).collect();
        assert_eq!(t, want, "{r:?}");
    }
    let narrow = log_ticks([1.30, 1.32], 5.0);
    assert!(narrow.len() >= 2, "{narrow:?}");
    for (at, t) in &narrow {
        assert!(
            (10f64.powf(*at) - t.parse::<f64>().unwrap()).abs() < 1e-9,
            "{t}"
        );
    }
    let mut p = Panel::new(Axis::default(), Axis::default().log());
    p.series = vec![line("M", &[[0.0, 2.0], [10.0, 2.0], [20.0, 0.0]])];
    p.cursor = Cursor::X;
    let f = fig(vec![p], 1);
    let look = Look::default();
    let d = drawn(&f, &look, &Zoom::new());
    let t = texts(&d.prims);
    assert!(
        t.iter().any(|x| x == "100") && t.iter().any(|x| x == "1"),
        "{t:?}"
    );
    let g = &d.graphs[0];
    let on = g.at([2.0, 1.0]);
    let t = texts(&plot(&f, &look).readout(&d, on, v2(400.0, 300.0), &mut m));
    assert!(t.iter().any(|x| x == "M 100"), "{t:?}");
}
