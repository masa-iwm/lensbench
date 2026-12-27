//! 別の窓: 区画・表のタブ・カードを出す → 中で値を変える → 本体に反映 → × で戻す。窓にタブを足す・窓の一覧

use super::*;
use crate::app::windows::WinKey;
use crate::layout::Area;

const A0: &str = "tests/refs/A0/system.zmx";
const P6: &str = "examples/projects/P6_states_focus_group.json";

fn wins(d: &Drive) -> usize {
    d.app().c.d.lay.wins.len()
}

/// 帯の視野 2 の名前
fn field2(d: &Drive) -> String {
    format!("Field 2 {}", d.app().c.field_labels()[1])
}

/// 区画の窓（結果）: 中の札で条件を変えると帯とカードが変わる。計算中と誤りの印が窓に出る。× で戻す
#[test]
fn flow_window_of_an_area_changes_the_conditions() {
    let mut d = Drive::new("window area", open(A0));
    d.press("Open Results in a separate window");
    // 窓を作れない環境の、本体の中の窓でもカードが見える高さがある
    let window = d.h.ctx.memory(|m| {
        (m.layer_ids().filter(|l| l.order == egui::Order::Middle))
            .filter_map(|l| m.area_rect(l.id))
            .map(|r| r.height())
            .fold(0.0, f32::max)
    });
    assert!(window > 400.0, "the window is {window} high");
    // 0 番目は本体の帯
    let f = field2(&d);
    d.choose("Field", 1, &f);
    assert_eq!(d.app().c.d.ses.conds.field, 2);
    assert_eq!(d.expect_result("mtf")["field"], 2);
    // 返事を待っているカードと誤ったカード
    let id = d.card_id("mtf");
    let r = d.h.state_mut().c.d.results.get_mut(&id).unwrap();
    r.since = Some(web_time::Instant::now() - std::time::Duration::from_secs(1));
    r.error = Some("no light reaches the image".into());
    d.h.run_steps(2);
    d.expect("Computing…", "the window shows that a card is computing");
    d.expect(
        "Analyses that failed (click for the list)",
        "the window counts the errors",
    );
    let r = d.h.state_mut().c.d.results.get_mut(&id).unwrap();
    (r.since, r.error) = (None, None);
    d.h.run_steps(2);
    assert!(!d.shown("Computing…"));
    d.press("Close window");
    assert!(!d.app().c.s.frame.is_away(Area::Results));
}

/// 表のタブ 1 枚の窓: 中のセルを直すと文書が変わり、× で元の並びに戻る
#[test]
fn flow_window_of_a_table_edits_the_document() {
    let mut d = Drive::quiet("window table", open(P6));
    let before = d.app().c.d.doc.mark_ref();
    d.press("Open Tables in a separate window");
    d.press_role("States", egui::accesskit::Role::Button);
    assert_eq!(wins(&d), 1);
    d.press_where("row 1 of far", |l| l == "Row 1 far");
    d.type_cell("0.55");
    assert!(!d.app().c.d.doc.is_at(&before), "the edit did not land");
    d.press("Close window");
    assert_eq!(wins(&d), 0);
    assert!(d
        .app()
        .pane_of(|k| matches!(k, Kind::MultiConfig))
        .is_some());
}

/// カードの窓: 中の札で条件を変えるとカードが変わる。2 枚目を同じ窓のタブに足し、タブの × で 1 枚だけ、窓の × で
/// 残りが元の並びに戻る
#[test]
fn flow_window_of_cards_holds_tabs() {
    let mut d = Drive::new("window cards", open(A0));
    let order =
        |d: &Drive| -> Vec<u64> { d.app().c.d.lay.areas.cards.iter().map(|p| p.id).collect() };
    let first = order(&d);
    let (spot, mtf) = (d.card_id("spot"), d.card_id("mtf"));
    d.h.state_mut().c.msgs.push(Msg::ToWindow(mtf, None));
    d.settle();
    let f = field2(&d);
    d.choose("Field", 1, &f);
    assert_eq!(d.app().c.d.ses.conds.field, 2);
    assert_eq!(d.expect_result("mtf")["field"], 2);

    let win = d.app().c.d.lay.wins[0].id;
    d.h.state_mut().c.msgs.push(Msg::ToWindow(spot, Some(win)));
    d.settle();
    assert_eq!(wins(&d), 1, "the second card joined the window");
    assert_eq!(d.app().c.d.lay.wins[0].front().map(|p| p.id), Some(spot));
    // 選んだパネルの窓が前に出て、そのタブが表に
    d.h.state_mut().c.msgs.push(Msg::Focus(mtf));
    d.settle();
    assert_eq!(d.app().c.d.lay.wins[0].front().map(|p| p.id), Some(mtf));
    // 作業の保存に残る
    let s = ron::to_string(&d.app().c.d.lay).expect("layout");
    let back: crate::layout::Layout = ron::from_str(&s).expect("layout");
    assert_eq!(back.wins[0].tabs.len(), 2);

    let name = crate::layout::analysis_label("mtf");
    d.press(&format!("Move {name} back to the main window"));
    assert_eq!(wins(&d), 1);
    assert!(order(&d).contains(&mtf) && !order(&d).contains(&spot));
    d.press("Close window");
    assert_eq!(wins(&d), 0);
    assert_eq!(order(&d), first);
}

/// カードの題と表のタブを窓の外まで引いて離すと別の窓に出る。途中の Esc でやめ、押したまま動かし続けても出ない。
/// 別の窓の中のタブも同じ
#[test]
fn flow_a_tab_is_pulled_out_and_stopped_with_esc() {
    let mut d = Drive::new("window drag", open(A0));
    // 本体の中に描く窓が、次に引くタブに重ならない広さで
    d.wide();
    let (spot, mtf) = (d.card_id("spot"), d.card_id("mtf"));
    // 前に出した窓の頭に重ならない所で離す
    let out = |y: f32| egui::pos2(-60.0, y);
    let card = crate::layout::analysis_label("spot");
    let tab = Some(egui::accesskit::Role::Tab);
    for (n, (label, role)) in [(&*card, None), ("States", tab)].into_iter().enumerate() {
        let out = out(200.0 + 200.0 * n as f32);
        let from = d.find(label, role).center();
        d.drag_and_hold(from, out);
        d.h.key_press(egui::Key::Escape);
        d.h.run_steps(2);
        d.h.hover_at(out - egui::vec2(20.0, 0.0));
        d.h.run_steps(2);
        d.release(out);
        assert_eq!(wins(&d), n, "{label}: Esc stops it");
        let from = d.find(label, role).center();
        d.drag(from, out);
        assert_eq!(wins(&d), n + 1, "{label}: pulled out");
    }
    let win = d.app().c.d.lay.wins[0].id;
    d.h.state_mut().c.msgs.push(Msg::ToWindow(mtf, Some(win)));
    d.settle();
    assert_eq!(d.app().c.d.lay.wins[0].tabs.len(), 2);
    // 窓を作れない環境の窓は本体の中なので、本体の外まで
    let from = d.find_last(&card).center();
    d.drag(from, out(600.0));
    let l = &d.app().c.d.lay.wins;
    assert_eq!(l.len(), 3);
    assert!(l.iter().any(|w| w.tabs.len() == 1 && w.has(spot)));
    assert!(l.iter().any(|w| w.id == win && !w.has(spot) && w.has(mtf)));
    // 別の窓から別の窓へ。空いた窓は閉じる
    d.h.state_mut().c.msgs.push(Msg::ToWindow(spot, Some(win)));
    d.settle();
    assert_eq!(wins(&d), 2);
    assert_eq!(d.app().c.d.lay.wins[0].front().map(|p| p.id), Some(spot));
}

/// 開いた印刷のページの中身（まだなら None）
fn printed(d: &Drive) -> Option<String> {
    let out = d.h.output();
    out.platform_output.commands.iter().find_map(|c| match c {
        egui::OutputCommand::OpenUrl(_) => {
            let t = &d.app().c.d.status.text;
            let path = t.strip_prefix("Opened the print page ")?;
            std::fs::read_to_string(path).ok()
        }
        _ => None,
    })
}

fn ask_print(d: &mut Drive, id: u64, cmd: &str) {
    d.h.state_mut().c.print_shot = Some(PrintShot {
        id,
        cmd: cmd.into(),
        doc: Default::default(),
        asked: false,
        passes: 0,
    });
}

/// 暗いテーマでも、図は明るいテーマの色の SVG で刷る。画面の写しを待たないので、別の窓のカードでも同じページになる
#[test]
fn flow_a_figure_is_printed_in_light_colors() {
    let mut d = Drive::new("print", open(A0));
    d.go_to(crate::layout::Area::Results);
    let id = d.card_id("mtf");
    assert!(d.h.ctx.global_style().visuals.dark_mode);
    let page = |d: &mut Drive| {
        ask_print(d, id, "mtf");
        d.h.run_steps(1);
        assert!(d.app().c.print_shot.is_none(), "[print] still waiting");
        printed(d).expect("[print] a page")
    };
    let main = page(&mut d);
    let style = |dark| lensbench_gui_base::colors::style_plot(dark).ink;
    let hex = |c: lensbench_draw::color::Rgba| {
        lensbench_draw::svg::write(&[lensbench_draw::plot::stroke(
            vec![Default::default(); 2],
            lensbench_analysis::figure::Stroke::Solid,
            c,
            1.0,
        )])
        .split('#')
        .nth(1)
        .map(|t| format!("#{}", &t[..6]))
        .expect("a color")
    };
    assert!(main.contains("<svg") && !main.contains("<img"));
    assert!(main.contains(&hex(style(false))) && !main.contains(&hex(style(true))));
    d.h.state_mut().c.msgs.push(Msg::ToWindow(id, None));
    d.settle();
    assert_eq!(wins(&d), 1);
    let svg = |t: &str| t.split("<svg").nth(1).map(str::to_owned);
    assert_eq!(svg(&page(&mut d)), svg(&main));
    // 画面に無い図は断る
    ask_print(&mut d, u64::MAX, "mtf");
    d.settle();
    assert!(d.app().c.print_shot.is_none());
    let s = &d.app().c.d.status;
    assert_eq!(s.text, "The figure is not on the screen");
}

/// 図の記述の無い図（スポット）は、写しが届くまで明るいテーマで描き、届いたら画像で刷って元のテーマに戻る。
/// 写しが届かなければやめて戻る
#[test]
fn flow_a_spot_diagram_is_printed_from_the_screen() {
    let mut d = Drive::new("print spot", open(A0));
    d.go_to(crate::layout::Area::Results);
    let id = d.card_id("spot");
    let paper = d.h.ctx.style_of(egui::Theme::Light).visuals.window_fill();
    let light = |d: &Drive| {
        let r = d.app().c.fig_rects[&id];
        let on = |s: &egui::epaint::ClippedShape| match &s.shape {
            egui::Shape::Rect(x) => x.fill == paper && x.rect.contains(r.center()),
            _ => false,
        };
        d.h.output().shapes.iter().any(on)
    };
    assert!(!light(&d));
    ask_print(&mut d, id, "spot");
    d.h.run_steps(3);
    assert!(light(&d) && d.app().c.print_shot.is_some());
    let size = d.h.ctx.content_rect().size() * d.h.ctx.pixels_per_point();
    let size = [size.x.round() as usize, size.y.round() as usize];
    let img = egui::ColorImage::filled(size, egui::Color32::RED);
    lensbench_gui_kit::image_util::put_screenshot(&d.h.ctx, img.into());
    let page = (0..3).find_map(|_| {
        d.h.step();
        printed(&d)
    });
    assert!(page.is_some_and(|p| p.contains("<img") && !p.contains("<svg")));
    d.h.step();
    assert!(!light(&d) && d.app().c.print_shot.is_none());
    ask_print(&mut d, id, "spot");
    d.h.run_steps(usize::from(PrintShot::LATE) + 5);
    assert!(!light(&d) && d.app().c.print_shot.is_none());
    let s = &d.app().c.d.status;
    assert_eq!(s.text, "The figure is not on the screen");
}

/// カード 3 枚をどの順に出し、どの順に戻しても、元の並びになる（1 枚ずつの窓・1 つの窓のタブ・全部戻す）
#[test]
fn flow_window_cards_come_back_in_order() {
    let mut d = Drive::new("window order", open(A0));
    let order =
        |d: &Drive| -> Vec<u64> { d.app().c.d.lay.areas.cards.iter().map(|p| p.id).collect() };
    let send = |d: &mut Drive, m: Msg| {
        d.h.state_mut().c.msgs.push(m);
        d.settle();
    };
    let ids = order(&d);
    let perms = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    for out in perms {
        for one in [false, true] {
            // None は「全部メインウィンドウに戻す」
            for back in perms.iter().map(Some).chain([None]) {
                for k in out {
                    let w = d.app().c.d.lay.wins.first().map(|w| w.id);
                    send(&mut d, Msg::ToWindow(ids[k], w.filter(|_| one)));
                }
                match back {
                    Some(b) => b.iter().for_each(|&k| send(&mut d, Msg::TabBack(ids[k]))),
                    None => send(&mut d, Msg::CloseWindow(None)),
                }
                assert_eq!(wins(&d), 0);
                assert_eq!(order(&d), ids, "out {out:?}, one {one}, back {back:?}");
            }
        }
    }
}

/// 「表示」の別の窓の一覧: 名前で前に出し、全部を一度に戻す。同じ種類を次に出すと最後の大きさで開く
#[test]
fn flow_window_list_moves_everything_back() {
    let mut d = Drive::new("window list", open(A0));
    d.menu(&["View"]);
    assert!(!d.shown("Move all back to the main window"));
    d.h.key_press(egui::Key::Escape);
    d.settle();
    d.press("Open Properties in a separate window");
    let spot = d.card_id("spot");
    d.h.state_mut().c.msgs.push(Msg::ToWindow(spot, None));
    d.settle();
    let list: Vec<WinKey> = d.app().window_list().into_iter().map(|w| w.0).collect();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0], WinKey::Area(Area::Settings));
    d.menu(&["View", "Move all back to the main window"]);
    assert!(d.app().window_list().is_empty());
    assert!(d.app().c.s.frame.away.is_empty() && wins(&d) == 0);

    let size = [500.0, 333.0];
    let place = crate::layout::WinPlace {
        pos: Some([40.0, 50.0]),
        size,
    };
    let mem = &mut d.h.state_mut().c.s.frame.pane_windows;
    mem.insert("card".into(), place);
    let mtf = d.card_id("mtf");
    for id in [spot, mtf] {
        d.h.state_mut().c.msgs.push(Msg::ToWindow(id, None));
        d.settle();
    }
    let w = &d.app().c.d.lay.wins;
    assert_eq!(w[0].place, place);
    assert_eq!(w[1].place.size, size);
    assert_ne!(
        w[1].place.pos, place.pos,
        "the second window is not on top of the first"
    );
}

/// 実行の表は種類ごとに 1 枚: 「変数」を別の窓に出しているとき、「変数」を選べば窓が前に出て、「メリットファンクション」を
/// 選べば本体にタブが足される
#[test]
fn flow_window_of_a_run_table_leaves_the_others() {
    use lensbench_docedit::runs::RunTable;
    let mut d = Drive::new("window run table", open(P6));
    let vars = Kind::RunTable(RunTable::Variables);
    let merit = Kind::RunTable(RunTable::Merit);
    let send = |d: &mut Drive, m: Msg| {
        d.h.state_mut().c.msgs.push(m);
        d.settle();
    };
    let tables = |d: &Drive, k: &Kind| {
        (d.app()
            .c
            .d
            .lay
            .areas
            .panes(Area::Table)
            .filter(|p| p.kind == *k))
        .count()
    };
    send(&mut d, Msg::FocusKind(vars.clone()));
    let id = (d.app().c.d.lay.areas.panes(Area::Table))
        .find(|p| p.kind == vars)
        .expect("the table of the variables")
        .id;
    send(&mut d, Msg::ToWindow(id, None));
    send(&mut d, Msg::FocusKind(vars.clone()));
    assert_eq!((wins(&d), tables(&d, &vars)), (1, 0));
    send(&mut d, Msg::FocusKind(merit.clone()));
    assert_eq!((wins(&d), tables(&d, &merit)), (1, 1));
}
