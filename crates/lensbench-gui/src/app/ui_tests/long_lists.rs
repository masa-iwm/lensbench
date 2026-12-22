//! メニュー・一覧の送り

use super::*;

/// 試験の窓の高さ
const WIN_H: f64 = flows::SIZE.y as f64;

/// 見本の一覧・パネルを足す一覧は窓の下を超える分を送って選べる（低い窓で下の項目が選べなかった）
#[test]
fn long_menus_scroll_to_the_last_item() {
    let _g = serial();
    let mut h = harness(Args::default());
    h.state_mut().c.samples = (0..80).map(|i| format!("/s/S{i:02}_sample.zmx")).collect();
    h.run_steps(2);
    h.get_by_label("File").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Samples").hover();
    h.run_steps(4);
    let bottom = |h: &Harness<'static, App>, l: &str| {
        h.query_by_label(l)
            .and_then(|n| n.accesskit_node().bounding_box())
            .map(|b| b.y1)
    };
    // 送る前: 最初の項目は窓の中、最後の項目は窓の中に無い
    assert!(bottom(&h, "S00_sample").is_some_and(|y| y <= WIN_H));
    assert!(!bottom(&h, "S79_sample").is_some_and(|y| y <= WIN_H));
    let at = h
        .get_by_label("S00_sample")
        .accesskit_node()
        .bounding_box()
        .unwrap();
    h.event(egui::Event::PointerMoved(egui::pos2(
        (at.x0 + at.x1) as f32 / 2.0,
        (at.y0 + at.y1) as f32 / 2.0,
    )));
    for _ in 0..40 {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -200.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(2);
    }
    h.run_steps(10);
    let y = bottom(&h, "S79_sample");
    assert!(y.is_some_and(|y| y <= WIN_H), "{y:?}");
}

/// 窓が低くても、どのパネルも下の方まで送って届く（Web 版で窓に入らないパネルの下が操作できなかった）
#[test]
fn every_panel_scrolls_to_its_bottom_in_a_low_window() {
    let _g = serial();
    let mut h = harness(a0());
    settle(&mut h);
    let kinds: Vec<Kind> = crate::layout::TOOLS
        .iter()
        .map(|t| t.kind.clone())
        .chain(
            ["spot", "mtf"]
                .iter()
                .map(|a| Kind::Analysis(AnaCfg::new(a))),
        )
        .collect();
    const H: f32 = 360.0;
    h.set_size(egui::vec2(1000.0, H));
    let mut bad = Vec::new();
    for k in kinds {
        let name = Pane {
            id: 0,
            kind: k.clone(),
        }
        .title();
        let layout = k == Kind::Layout;
        // パネルの区画だけ開いて広げる（ほかはたたむ。細い区画では横に送る帯がホイールを取る）
        let area = k.area();
        let f = &mut h.state_mut().c.s.frame;
        for a in crate::layout::Area::ALL {
            f.fold(a, a != area);
        }
        f.set(area, 560.0);
        h.state_mut().c.d.lay.areas = crate::layout::Areas::one(Pane { id: 999, kind: k });
        settle(&mut h);
        h.run_steps(6);
        // レイアウトは設定を開いて縦に長くする
        if layout {
            click(&mut h, "Rays and export settings");
            h.run_steps(6);
        }
        // 窓の下にある名前の付いた部品で、いちばん下のもの（名前が 1 つだけのもの。✖ などは並ぶ）
        let lowest = |h: &Harness<'static, App>| {
            let all: Vec<_> = h
                .root()
                .children_recursive()
                .filter_map(|n| {
                    let a = n.accesskit_node();
                    Some((a.label()?, a.bounding_box()?))
                })
                .collect();
            let once = |l: &String| all.iter().filter(|(m, _)| m == l).count() == 1;
            all.iter()
                .filter(|(l, b)| b.y0 > H as f64 && once(l))
                .max_by(|a, b| a.1.y0.total_cmp(&b.1.y0))
                .map(|(l, b)| (l.clone(), b.x0 as f32))
        };
        let Some((last, x0)) = lowest(&h) else {
            continue;
        };
        // その部品の列の左の端か左の余白の上でホイールを回す（中の表・図の送りに取られない所。カタログの一覧と
        // 組合せのように左右に並んだ列は、列ごとに送る。余白が区画の境のつかむ所に近いときは端で、細い区画で横に
        // 送る帯がその高さにあるときや、中の一覧が別に送るときは下の方で）
        let mut seen = false;
        'at: for y in [H / 2.0, H - 40.0, H - 70.0, H - 100.0] {
            for x in [x0 + 2.0, (x0 - 4.0).max(20.0)] {
                h.event(egui::Event::PointerMoved(egui::pos2(x, y)));
                for _ in 0..60 {
                    h.event(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -200.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                        modifiers: egui::Modifiers::NONE,
                    });
                    h.run_steps(1);
                }
                h.run_steps(10);
                // 設定の欄の名前は、見出しと欄（読み上げの名前）の 2 つの部品に付く。同じ行なのでどちらかが見えればよい
                seen = h
                    .query_all_by_label(&last)
                    .filter_map(|n| n.accesskit_node().bounding_box())
                    .any(|b| b.y1 <= H as f64 + 1.0);
                if seen {
                    break 'at;
                }
            }
        }
        if !seen {
            bad.push(format!("{name}: {last}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// 窓が低くても、上の帯のどのメニューも最後の項目まで送って届く（Web 版で窓の下を超えた項目が選べなかった）
#[test]
fn every_top_menu_scrolls_to_its_last_item_in_a_low_window() {
    let _g = serial();
    let mut h = harness(a0());
    settle(&mut h);
    const H: f32 = 260.0;
    h.set_size(egui::vec2(1000.0, H));
    h.run_steps(4);
    let mut bad = Vec::new();
    let labels = |h: &Harness<'static, App>| -> std::collections::HashSet<String> {
        h.root()
            .children_recursive()
            .filter_map(|n| n.accesskit_node().label())
            .collect()
    };
    for m in ["File", "Edit", "Panels", "Workspace", "View", "Help"] {
        // メニューの項目は開いて新しく出た部品
        let before = labels(&h);
        h.get_by_label(m).click_accesskit();
        h.run_steps(4);
        let items: Vec<(String, _)> = h
            .root()
            .children_recursive()
            .filter_map(|n| {
                let a = n.accesskit_node();
                Some((a.label()?, a.bounding_box()?))
            })
            .filter(|(l, _)| !before.contains(l))
            .collect();
        let Some(top) = items
            .iter()
            .map(|x| x.1)
            .min_by(|a, b| a.y0.total_cmp(&b.y0))
        else {
            continue;
        };
        let lowest = h
            .root()
            .children_recursive()
            .filter_map(|n| {
                let a = n.accesskit_node();
                Some((a.label()?, a.bounding_box()?))
            })
            .filter(|(l, b)| b.y0 > H as f64 && !before.contains(l))
            .max_by(|a, b| a.1.y0.total_cmp(&b.1.y0))
            .map(|(l, _)| l);
        if let Some(last) = lowest {
            // メニューの最初の項目の上でホイールを回す
            h.event(egui::Event::PointerMoved(egui::pos2(
                (top.x0 + 10.0) as f32,
                ((top.y0 + top.y1) / 2.0) as f32,
            )));
            for _ in 0..40 {
                h.event(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -200.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: egui::Modifiers::NONE,
                });
                h.run_steps(1);
            }
            h.run_steps(6);
            let seen = h
                .query_by_label(&last)
                .and_then(|n| n.accesskit_node().bounding_box())
                .is_some_and(|b| b.y1 <= H as f64 + 1.0);
            if !seen {
                bad.push(format!("{m}: {last}"));
            }
        }
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
