//! レイアウト図の当たり判定とクリック・ドラッグ・キーの試験

use super::*;
use serde_json::{json, Value};

/// 図を画面無しで回す。文書（玉 2 枚、絞りから 5 mm・10 mm・20 mm）と、serve の layout の結果
struct Fig {
    ctx: egui::Context,
    w: TestWin,
    view: View,
    d: LayoutData,
    t: f64,
    /// 画面の大きさ
    size: egui::Vec2,
    /// 最後のフレームの縮尺（画素 / mm）と図の内側
    fit: Option<(f64, Rect)>,
}

/// 1 フレームの後の画面の上の形（寸法の数字の位置を知るため）
struct Shot {
    sc: d2::Scene,
    /// 図の矩形
    rect: lensbench_draw::geom::Rect2,
}

impl Fig {
    fn new() -> Fig {
        Fig::of(lens_doc(2.0, 5.0, &[10.0, 20.0]))
    }

    fn of(p: lensbench_project::Project) -> Fig {
        Fig::of_with(p, json!({}))
    }

    /// 図の設定 opts（serve の layout の引数、例 `{"unfold": true}`）で
    fn of_with(p: lensbench_project::Project, opts: serde_json::Value) -> Fig {
        Fig::try_of(p, opts).unwrap()
    }

    /// 組めない系（手元に無いカタログの品など）は Err
    fn try_of(p: lensbench_project::Project, opts: serde_json::Value) -> Result<Fig, String> {
        let mut proj = serde_json::to_value(&p).unwrap();
        proj["glass_catalogs"] = json!(["SCHOTT"]);
        // 試験はスレッドで並べて回るので、ファイルは呼ぶたびに別の名前
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let f =
            std::env::temp_dir().join(format!("lensbench-figtest-{}-{n}.json", std::process::id()));
        lensbench_core::vfs::write(&f, proj.to_string()).unwrap();
        let gd = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/glass");
        let v = lensbench_engine::Session::new().preview_layout(
            &json!({ "file": f.display().to_string(), "glass_dirs": [gd.display().to_string()] }),
            &opts,
        );
        lensbench_core::vfs::remove_file(&f).ok();
        let v = v.map_err(|e| e.message)?;
        let mut w = TestWin::new(p);
        w.set_inside(&lensbench_draw::blocks::block_inside(&v));
        let mut f = Fig {
            ctx: egui::Context::default(),
            w,
            view: View::default(),
            d: LayoutData::parse(&v),
            t: 0.0,
            size: egui::vec2(900.0, 500.0),
            fit: None,
        };
        f.frame(Vec::new());
        Ok(f)
    }

    /// 1 フレーム回す（図と、レイアウトのパネルと同じく図のキー）
    fn frame(&mut self, events: Vec<egui::Event>) -> Shot {
        self.t += 0.05;
        let modifiers = events
            .iter()
            .find_map(|e| match e {
                egui::Event::Key { modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or_default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.t),
            // egui 0.37 から修飾キーは RawInput の欄でなく出来事で渡す
            events: std::iter::once(egui::Event::ModifiersChanged(modifiers))
                .chain(events)
                .collect(),
            ..Default::default()
        };
        let (tw, view, d) = (&mut self.w, &mut self.view, &self.d);
        let mut shot = None;
        let mut fit = None;
        let _ = self.ctx.run_ui(raw, |root| {
            egui::CentralPanel::default().show(root, |ui| {
                let (rect, resp) =
                    ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
                let accent = Color32::from_rgb(10, 120, 250);
                // レイアウトのパネル（combo::ui）と同じく、図にフォーカスがあるときだけ図のキー
                if resp.clicked() || resp.drag_started() {
                    resp.request_focus();
                }
                let focused = resp.has_focus();
                figure(ui, rect, &resp, Some(tw.win()), d, view, accent);
                if focused {
                    ui.memory_mut(|m| {
                        m.set_focus_lock_filter(
                            resp.id,
                            egui::EventFilter {
                                tab: false,
                                horizontal_arrows: true,
                                vertical_arrows: true,
                                escape: true,
                            },
                        )
                    });
                    keys(ui, tw.win(), view);
                    // 呼ぶ側（`Core::apply_fig`）の代わりに、キーの編集を文書に当てる
                    tw.take(view);
                }
                // 呼ぶ側（`Core::apply_fig`）の代わりに、図・キーの編集を文書に当てる
                tw.take(view);
                let painter = ui.painter_at(rect);
                let w = &*tw;
                let (xf, inner) =
                    xform(ui, rect, &resp, w.win().rows.is_empty(), d, view, 0.0).unwrap();
                fit = Some((xf.s, inner));
                shot = Some(Shot {
                    rect: de::rect2(rect),
                    sc: scene(
                        &painter,
                        rect,
                        inner,
                        xf,
                        w.win().lead_semi(),
                        w.win().rows,
                        d,
                        view,
                        accent,
                    )
                    .0,
                });
            });
        });
        self.fit = fit;
        shot.unwrap()
    }

    /// クリック（前のクリックと続けてダブルクリックにならないよう間をあける）
    fn click(&mut self, p: Pos2) {
        self.t += 1.0;
        self.frame(vec![egui::Event::PointerMoved(p)]);
        self.frame(button(p, true));
        self.frame(button(p, false));
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        self.frame(vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
    }

    fn mid(&self, k: usize) -> Pos2 {
        self.view.mids[k].unwrap()
    }

    fn dim_text(&mut self, g: usize) -> Pos2 {
        let sh = self.frame(Vec::new());
        de::pos(sh.sc.dims.iter().find(|d| d.g == g).unwrap().text.center())
    }

    /// 寸法線の上で数字から離れた所（線の 1/4）
    fn dim_line(&mut self, g: usize) -> Pos2 {
        let sh = self.frame(Vec::new());
        let d = sh.sc.dims.iter().find(|d| d.g == g).unwrap();
        let p = d.seg[0] + (d.seg[1] - d.seg[0]) / 4.0;
        assert!(!d.text.expand(4.0).contains(p));
        de::pos(p)
    }
}

fn button(pos: Pos2, pressed: bool) -> Vec<egui::Event> {
    vec![egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }]
}

fn close(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-9)
}

/// クリックで要素・寸法を選ぶ、ダブルクリックで面の表を開く、何も無い所で外す
#[test]
fn click_selects_and_double_click_opens() {
    let mut f = Fig::new();
    let m1 = f.mid(1);
    f.click(m1);
    assert_eq!((f.view.sel, f.view.dim), (Some(1), None));
    // 寸法線（数字の外）は選ぶだけ
    let on_line = f.dim_line(0);
    f.click(on_line);
    assert_eq!(
        (f.view.sel, f.view.dim, f.view.edit.is_none()),
        (None, Some(0), true)
    );
    f.click(Pos2::new(5.0, 5.0));
    assert_eq!((f.view.sel, f.view.dim), (None, None));
    // ダブルクリック
    let m0 = f.mid(0);
    f.click(m0);
    f.frame(button(m0, true));
    f.frame(button(m0, false));
    assert_eq!((f.view.sel, f.view.open), (Some(0), Some(0)));
}

/// 先頭に自動で置く絞り（厚さの無い、要素でない絞り）もクリックで選べ、要素を選ぶと外れる
#[test]
fn click_selects_lead_stop() {
    let mut f = Fig::new();
    let sh = f.frame(Vec::new());
    assert!(sh.sc.lead);
    let (c, n, r) = sh.sc.stop.unwrap();
    // 面の線の上（光軸の上と、絞りの縁の短い線の上）
    for p in [c, c + n * (r + 7.0)] {
        f.click(Pos2::new(5.0, 5.0));
        assert!(!f.view.lead());
        f.click(de::pos(p));
        assert!(f.view.lead() && f.view.sel.is_none(), "{p:?}");
        assert!(f.frame(Vec::new()).sc.lead_sel);
    }
    let m0 = f.mid(0);
    f.click(m0);
    assert!(!f.view.lead() && f.view.sel == Some(0));
    // 絞りを要素にした後は、絞りの要素として選ぶ
    f.w.apply(FigAct::Edit(FigEdit::MakeStop)).unwrap();
    assert!(!f.frame(Vec::new()).sc.lead);
}

/// 寸法の数字をクリックして打ち、Enter で決める。数でない字は欄を残し、Esc でやめる。負の値も入る
#[test]
fn dim_number_edit() {
    let mut f = Fig::new();
    let num = f.dim_text(0);
    f.click(num);
    assert_eq!(f.view.edit.as_ref().map(|e| e.0), Some(0));
    f.frame(Vec::new());
    f.frame(vec![egui::Event::Text("12.5".into())]);
    f.key(Key::Enter, Modifiers::NONE);
    f.frame(Vec::new());
    assert!(f.view.edit.is_none());
    assert!(close(f.w.gap(0), 12.5));
    // 数でない字: 欄が残り、値は変えない
    let num = f.dim_text(0);
    f.click(num);
    f.frame(Vec::new());
    f.frame(vec![egui::Event::Text("-1x".into())]);
    f.key(Key::Enter, Modifiers::NONE);
    f.frame(Vec::new());
    assert!(f.view.edit.is_some());
    assert!(close(f.w.gap(0), 12.5));
    f.key(Key::Escape, Modifiers::NONE);
    f.frame(Vec::new());
    f.frame(Vec::new());
    assert!(f.view.edit.is_none());
    assert!(close(f.w.gap(0), 12.5));
    let num = f.dim_text(0);
    f.click(num);
    f.frame(Vec::new());
    f.frame(vec![egui::Event::Text("-1".into())]);
    f.key(Key::Enter, Modifiers::NONE);
    f.frame(Vec::new());
    assert!(f.view.edit.is_none());
    assert!(close(f.w.gap(0), -1.0));
}

/// 要素を光軸に沿ってドラッグすると前の間隔が増え後の間隔が減る（合計は変わらない）
#[test]
fn drag_moves_along_axis() {
    let mut f = Fig::new();
    let (g0, g1) = (f.w.gap(STOP_GAP).unwrap(), f.w.gap(0).unwrap());
    let p = f.mid(0);
    f.frame(vec![egui::Event::PointerMoved(p)]);
    f.frame(button(p, true));
    for x in [10.0, 20.0, 30.0] {
        f.frame(vec![egui::Event::PointerMoved(p + egui::vec2(x, 0.0))]);
    }
    f.frame(button(p + egui::vec2(30.0, 0.0), false));
    assert_eq!(f.view.sel, Some(0));
    let (a, b) = (f.w.gap(STOP_GAP).unwrap(), f.w.gap(0).unwrap());
    assert!(a > g0 + 0.1, "{g0} → {a}");
    assert!(((a - g0) + (b - g1)).abs() < 1e-9, "{a} {b}");
    assert!(f.view.drag0.is_none());
}

/// 寸法の数字のドラッグでその間隔だけ増減する（表のセルの Alt+ドラッグと同じ決まり）。要素は動かさない
#[test]
fn drag_dim_number_changes_gap() {
    let mut f = Fig::new();
    let v = f.w.gap(0).unwrap();
    let g = f.w.gap(STOP_GAP).unwrap();
    let p = f.dim_text(0);
    f.frame(vec![egui::Event::PointerMoved(p)]);
    f.frame(button(p, true));
    for x in [10.0, 20.0, 30.0] {
        f.frame(vec![egui::Event::PointerMoved(p + egui::vec2(x, 0.0))]);
    }
    f.frame(button(p + egui::vec2(30.0, 0.0), false));
    // 1 点で 0.01 mm
    let want = ((v + 0.3) * 100.0).round() / 100.0;
    assert!(close(f.w.gap(0), want), "{v} → {:?} ({want})", f.w.gap(0));
    assert!(want > v);
    assert_eq!(
        (
            f.w.gap(STOP_GAP).unwrap(),
            f.view.dim,
            f.view.edit.is_none()
        ),
        (g, Some(0), true)
    );
}

/// 図のキー: [ ] で選ぶ、矢印で動かす（刻みは表と同じ: 0.1、Shift 1、Ctrl 0.01）、↑ で偏心 0.01・Shift+↑ で傾き 0.1、
/// 寸法は ← → で変える・Enter で書き換え、Ctrl+L・R・Delete
#[test]
fn figure_keys() {
    let mut f = Fig::new();
    let none = Modifiers::NONE;
    // 図にフォーカスが無いとキーは効かない
    f.key(Key::CloseBracket, none);
    assert_eq!(f.view.sel, None);
    f.click(Pos2::new(5.0, 5.0));
    f.key(Key::CloseBracket, none);
    assert_eq!(f.view.sel, Some(0));
    f.key(Key::CloseBracket, none);
    f.key(Key::CloseBracket, none);
    assert_eq!(f.view.sel, Some(0));
    f.key(Key::OpenBracket, none);
    assert_eq!(f.view.sel, Some(1));
    let g0 = f.w.gap(0).unwrap();
    f.key(Key::ArrowRight, none);
    assert!(close(f.w.gap(0), g0 + 0.1));
    // 刻みは表と同じ: 素で 0.1、Shift で 1、Ctrl で 0.01
    f.key(Key::ArrowLeft, Modifiers::COMMAND);
    assert!(close(f.w.gap(0), g0 + 0.09));
    f.key(Key::ArrowRight, Modifiers::SHIFT);
    assert!(close(f.w.gap(0), g0 + 1.09));
    f.key(Key::ArrowUp, none);
    assert!((f.w.item("L2", "decenter")[1].as_f64().unwrap() - 0.01).abs() < 1e-9);
    f.key(Key::ArrowUp, Modifiers::SHIFT);
    assert!((f.w.item("L2", "tilt")[0].as_f64().unwrap() - 0.1).abs() < 1e-9);
    f.key(Key::R, none);
    assert!(f.w.item("L2", "reversed") == json!(true));
    // 中身だけのロックなら裏返せて、「位置も」ロックすると裏返さない
    f.key(Key::L, Modifiers::COMMAND);
    assert!(f.w.v.is_locked("L2"));
    f.key(Key::R, none);
    assert!(f.w.item("L2", "reversed") != json!(true));
    let place = |f: &mut Fig, on: bool| {
        let mut v = f.w.v.clone();
        v.set_lock("L2", true, on);
        f.w = TestWin::with_view(f.w.p.clone(), v);
    };
    place(&mut f, true);
    f.key(Key::R, none);
    assert!(f.w.item("L2", "reversed") != json!(true));
    place(&mut f, false);
    f.key(Key::L, Modifiers::COMMAND);
    f.key(Key::Escape, none);
    assert_eq!(f.view.sel, None);
    // 寸法: 線をクリックして選び、→ で広げる、Enter でその場の書き換え
    let on_line = f.dim_line(1);
    f.click(on_line);
    assert_eq!(f.view.dim, Some(1));
    let v = f.w.gap(1).unwrap();
    f.key(Key::ArrowRight, none);
    assert!(close(f.w.gap(1), v + 0.1));
    // PageUp/PageDown は矢印の 10 倍
    f.key(Key::PageUp, Modifiers::SHIFT);
    assert!(close(f.w.gap(1), v + 10.1));
    f.key(Key::PageDown, none);
    assert!(close(f.w.gap(1), v + 9.1));
    // 1 つの画面に 2 回来たキーは 2 回分（積んだ値から足す）
    let right = egui::Event::Key {
        key: Key::ArrowRight,
        physical_key: None,
        pressed: true,
        repeat: true,
        modifiers: none,
    };
    f.frame(vec![right.clone(), right]);
    assert!(close(f.w.gap(1), v + 9.3));
    f.key(Key::Enter, none);
    assert_eq!(f.view.edit.as_ref().map(|e| e.0), Some(1));
    f.frame(Vec::new());
    f.key(Key::Escape, none);
    f.frame(Vec::new());
    assert!(f.view.edit.is_none());
    // 寸法を選んで数を打てば、その字から書き換えが始まる（表のセルと同じ）
    f.frame(vec![egui::Event::Text("7".into())]);
    assert_eq!(
        f.view.edit.as_ref().map(|e| (e.0, e.1.as_str())),
        Some((1, "7"))
    );
    f.frame(Vec::new());
    f.key(Key::Escape, none);
    f.frame(Vec::new());
    assert!(f.view.edit.is_none());
    // 図にフォーカスを戻して Delete で外す
    f.click(Pos2::new(5.0, 5.0));
    f.key(Key::CloseBracket, none);
    f.key(Key::Delete, none);
    assert_eq!((f.w.win().len(), f.view.sel), (1, None));
}

/// 鏡で光軸を縦へ折った後の要素も、図を横へ動かして要素が少しはみ出たとき名前と寸法線が図の中に残る
/// （光軸が横の要素で、図を縦へ動かしたときと同じ）。全部図の外へ出たら寄せない
#[test]
fn folded_labels_follow_view() {
    let blocks = vec![
        json!({"type": "stop", "semi": 2.0}),
        json!({"type": "air", "t": 5.0}),
        test_lens("L1"),
        json!({"type": "air", "t": 10.0}),
        Block::new(ElemKind::Mirror).block("M1"),
        json!({"type": "air", "t": 15.0}),
        test_lens("L2"),
        json!({"type": "air", "t": 20.0}),
    ];
    let c = test_doc(json!({"type": "epd", "value": 4.0}), blocks);
    let mut f = Fig::of(c);
    let sh = f.frame(Vec::new());
    // 折った後の玉の光軸は縦
    assert!(sh.sc.axes[2].y.abs() > 0.9, "{:?}", sh.sc.axes);
    let area = f.ctx.content_rect();
    let m = sh.sc.marks.iter().find(|m| m.k == 2).unwrap();
    let (x, r) = (m.pos.x, m.r);
    let xs = area.x_range();
    // 玉の真ん中が図の左・右の端の少し外（玉の縁は見えている）
    for dx in [area.left() - r / 2.0 - x, area.right() + r / 2.0 - x] {
        f.view.zoom.pan = lensbench_draw::geom::v2(dx, 0.0);
        let sh = f.frame(Vec::new());
        let m = sh.sc.marks.iter().find(|m| m.k == 2).unwrap();
        assert!(
            xs.contains(m.label.min.x) && xs.contains(m.label.max.x),
            "{dx}: {:?}",
            m.label
        );
        // 縦の寸法線（鏡から玉まで）も図の中
        let d = sh.sc.dims.iter().find(|d| d.g == 1).unwrap();
        assert!(xs.contains(d.seg[0].x), "{dx}: {:?}", d.seg);
        assert!(xs.contains(d.text.max.x), "{dx}: {:?}", d.text);
    }
    // 全部図の外: 名前は寄せず、寸法線は描かない
    for dx in [-3000.0, 3000.0] {
        f.view.zoom.pan = lensbench_draw::geom::v2(dx, 0.0);
        let sh = f.frame(Vec::new());
        let m = sh.sc.marks.iter().find(|m| m.k == 2).unwrap();
        assert!(!de::rect(m.label).intersects(area), "{dx}: {:?}", m.label);
        assert!(sh.sc.dims.iter().all(|d| d.g != 1), "{dx}");
    }
    // 光軸が横の要素も同じ: 図を縦へ大きく動かすと先頭の玉の名前は寄せない
    f.view.zoom.pan = lensbench_draw::geom::v2(0.0, 3000.0);
    let sh = f.frame(Vec::new());
    let m = sh.sc.marks.iter().find(|m| m.k == 0).unwrap();
    assert!(!de::rect(m.label).intersects(area), "{:?}", m.label);
}

/// 機構部品の壁をクリックすると部品を選び（要素の選択は外れる）、図の右下の説明に品番・種類と寸法・置いた所が出る。
/// 要素・何も無い所をクリックすると外れる
#[test]
fn click_selects_mechanical_part() {
    // 説明の文言を英語で比べる（言語はプロセスで 1 つ）
    let _g = crate::serve_lock();
    crate::i18n::set(lensbench_gui_base::i18n::Lang::En);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("P19_tube_cage.json")).unwrap())
            .unwrap();
    let mut f = Fig::of(lensbench_docedit::doc_open::open(&v, &dir).unwrap());
    let sh = f.frame(Vec::new());
    let names: Vec<&str> = sh.sc.mechs.iter().map(|m| m.0.as_str()).collect();
    assert_eq!(names, ["tube", "cage"]);
    // 壁の真ん中（要素に重ならない所）
    let wall = |name: &str| {
        let polys = &sh.sc.mechs.iter().find(|m| m.0 == name).unwrap().1;
        polys
            .iter()
            .map(|p| {
                let n = p.len() as f32;
                lensbench_draw::geom::v2(
                    p.iter().map(|q| q.x).sum::<f32>() / n,
                    p.iter().map(|q| q.y).sum::<f32>() / n,
                )
            })
            .find(|&q| {
                let h = d2::hits(&sh.sc, sh.rect, Some(q));
                h.el.is_none() && h.mech.as_deref() == Some(name)
            })
            .map(de::pos)
            .unwrap()
    };
    let (tube, cage) = (wall("tube"), wall("cage"));
    let m1 = f.mid(0);
    f.click(m1);
    assert_eq!(f.view.sel, Some(0));
    f.click(tube);
    assert_eq!(super::mech::selected(&f.ctx).as_deref(), Some("tube"));
    assert_eq!(f.view.sel, None);
    f.click(cage);
    assert_eq!(super::mech::selected(&f.ctx).as_deref(), Some("cage"));
    let card = super::mech::card(&f.w.p.mechanics[1]);
    assert_eq!(card[0], "cage  CP-30");
    assert!(
        card.iter()
            .any(|l| l.starts_with("Cage plate: length 8 mm")),
        "{card:?}"
    );
    assert!(
        card.iter().any(|l| l == "At L1 surface 1, z 25 mm"),
        "{card:?}"
    );
    let tube_card = super::mech::card(&f.w.p.mechanics[0]);
    assert!(tube_card.iter().any(|l| l == "Holds L1"), "{tube_card:?}");
    assert!(
        tube_card
            .iter()
            .any(|l| l == "Holding diameter 25.4 mm, seat at z 0 mm"),
        "{tube_card:?}"
    );
    f.click(m1);
    assert_eq!((super::mech::selected(&f.ctx), f.view.sel), (None, Some(0)));
    f.click(cage);
    f.click(Pos2::new(5.0, 5.0));
    assert_eq!(super::mech::selected(&f.ctx), None);
}

/// 凹面のある玉（P17 の真ん中の両凹 G2）の塗り: 三角形がどれも断面の中で、面積の和が断面の面積（
/// convex_polygon の扇では縁の角から凹面へ張った三角形が面の外を塗っていた）
#[test]
fn concave_body_fill_stays_inside() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let v = lensbench_engine::Session::new().preview_layout(
        &json!({
            "file": root.join("examples/projects/P17_zoom_three_groups.json").display().to_string(),
            "glass_dirs": [root.join("tests/glass").display().to_string()],
        }),
        &json!({}),
    )
    .unwrap();
    let d = LayoutData::parse(&v);
    use lensbench_draw::geom::{v2, V2};
    use lensbench_draw::poly::{inside, triangulate};
    let area = |p: &[V2]| {
        let n = p.len();
        (0..n)
            .map(|i| p[i].x * p[(i + 1) % n].y - p[(i + 1) % n].x * p[i].y)
            .sum::<f32>()
            .abs()
            / 2.0
    };
    let mut concave = 0;
    for sd in &d.solids {
        // mm を 10 倍して画面の点に見立てる
        let poly: Vec<V2> = sd
            .pts
            .iter()
            .map(|q| v2(10.0 * q[0] as f32, 10.0 * q[1] as f32))
            .collect();
        let tris = triangulate(&poly);
        let mut sum = 0.0;
        for t in &tris {
            let tri = [poly[t[0]], poly[t[1]], poly[t[2]]];
            let g = v2(
                (tri[0].x + tri[1].x + tri[2].x) / 3.0,
                (tri[0].y + tri[1].y + tri[2].y) / 3.0,
            );
            assert!(inside(&poly, g), "{:?} {t:?}", sd.surfaces);
            sum += area(&tri);
        }
        let a = area(&poly);
        assert!((sum - a).abs() < 1e-3 * a, "{:?} {sum} {a}", sd.surfaces);
        // 扇（先頭の点から）で塗ると面積の和が断面より大きくなる玉を数える
        let fan: f32 = (1..poly.len() - 1)
            .map(|w| area(&[poly[0], poly[w], poly[w + 1]]))
            .sum();
        if fan > a * 1.001 {
            concave += 1;
        }
    }
    assert!(concave >= 1, "P17 に凹面のある玉が無い");
}

/// 低い図（窓が小さいときのレイアウトのパネル）でも、縮尺は図の大きさに合う（余白と寸法線の分で内側が無くなり、
/// 縮尺が極端に小さくなっていた）
#[test]
fn low_figure_keeps_a_sensible_scale() {
    let mut f = Fig::new();
    let (s_big, in_big) = f.fit.unwrap();
    f.size = egui::vec2(900.0, 70.0);
    f.frame(Vec::new());
    let (s, inner) = f.fit.unwrap();
    assert!(inner.height() >= 20.0, "{inner:?}");
    // 高さに合わせた縮尺（どちらも高さで決まるので、内側の高さに比例）
    let want = s_big * f64::from(inner.height() / in_big.height());
    assert!(s > 0.0 && (s - want).abs() < 0.05 * want, "{s} vs {want}");
}

/// 図は行（今の状態を当てたブロック）から描く: 要素の半径・開口の広がり・BS の大きさ・間隔の値と、描く間隔が
/// 期待値（[`crate::expect`]、組合せの要素と経路から読んだものと同じだった値から作った）と同じ（見本のプロジェクトの
/// 全部の状態で）
#[test]
fn figure_reads_rows_like_the_elements() {
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut files: Vec<_> = ["examples/projects", "tests/splitter"]
        .iter()
        .flat_map(|d| std::fs::read_dir(root.join(d)).unwrap())
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    let mut n = 0;
    let mut ex = crate::expect::Expect::new("figure_rows");
    for f in files {
        let dir = f.parent().unwrap().to_path_buf();
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        let Ok(p) = lensbench_docedit::doc_open::open(&v, &dir) else {
            continue;
        };
        let gv = lensbench_docedit::doc::Doc::of_file(&v)
            .map(|m| m.view)
            .unwrap_or_default();
        let states: Vec<Option<String>> = std::iter::once(None)
            .chain(p.states.iter().map(|s| Some(s.name.clone())))
            .collect();
        for st in states {
            let mut gv = gv.clone();
            gv.state = st.clone();
            let dv = DocView::build(&p, st.as_deref(), &gv);
            let mut got = format!("{} {}", dv.len(), dv.lead_stop);
            for k in 0..dv.len() {
                let b = &dv.rows[k].block;
                let skip = df::skips_gap(&dv, k);
                let g = (!skip).then(|| df::gap_of(&dv, k));
                got += &format!(
                    "|{:?} {:?} {:?} {skip} {g:?}",
                    b.drawn_semi(),
                    b.ap_extent(),
                    b.bs()
                );
            }
            if dv.lead_stop {
                got += &format!("|{}", df::gap_of(&dv, STOP_GAP));
            }
            let name = f
                .strip_prefix(&root)
                .unwrap()
                .display()
                .to_string()
                .replace('\\', "/");
            ex.line(format_args!("{name} {st:?}"), crate::expect::digest(&got));
            n += 1;
        }
    }
    assert!(n >= 25, "{n}");
    ex.check();
}

/// プリズムの前後の寸法線は、光軸がプリズムに入る点・出る点から引く（面の頂点は頂点にあり、空気 10 の線が頂点まで
/// 延びていた）。`offset` で戻りの光軸が横にずれても、展開した図でも、横の寸法線のまま
#[test]
fn prism_dims_run_from_the_ports() {
    for (offset, unfold) in [(0.0, false), (2.0, false), (0.0, true), (2.0, true)] {
        let blocks = vec![
            json!({"type": "stop", "semi": 2.0}),
            json!({"type": "air", "t": 5.0}),
            test_lens("L1"),
            json!({"type": "air", "t": 10.0}),
            json!({"type": "prism", "id": "P1", "kind": "corner_cube", "size": 15.2, "offset": [0.0, offset]}),
            json!({"type": "air", "t": 12.0}),
        ];
        let c = test_doc(json!({"type": "epd", "value": 4.0}), blocks);
        let mut f = Fig::of_with(c, json!({ "unfold": unfold }));
        let sh = f.frame(Vec::new());
        let seg = |g: usize| sh.sc.dims.iter().find(|d| d.g == g).unwrap().seg;
        let (a, b) = (seg(0), seg(1));
        for s in [a, b] {
            assert!((s[0].y - s[1].y).abs() < 0.5, "{offset} {unfold}: {s:?}");
        }
        let (la, lb) = ((a[1].x - a[0].x).abs(), (b[1].x - b[0].x).abs());
        assert!(
            (la / lb - 10.0 / 12.0).abs() < 1e-3,
            "{offset} {unfold}: {la} {lb}"
        );
    }
}

/// 偏心・チルトした要素の前後でも、寸法線は光軸に平行で、長さは空気の厚さ（要素の頂点どうしを結んで傾いていた）。
/// 折り返した後（縦・斜め）、xz 面、展開した図でも。偏心した要素の後の鏡の名前の向き（光軸の向き）も傾かない
#[test]
fn dims_stay_parallel_to_the_axis_around_a_moved_lens() {
    let moved = |id: &str, dec: [f64; 2], tilt: [f64; 3]| {
        let mut b = test_lens(id);
        b["decenter"] = json!(dec);
        b["tilt"] = json!(tilt);
        b
    };
    // 折り曲げの角 [deg] と、折った後の光軸の画面の上の向き（横からの角の絶対値 [deg]）
    for (fold, after) in [(45.0, 90.0), (30.0, 60.0)] {
        for (dec, tilt) in [([3.0, 4.0], [0.0; 3]), ([3.0, 4.0], [5.0, 5.0, 0.0])] {
            for opts in [
                json!({}),
                json!({ "plane": "xz" }),
                json!({ "unfold": true }),
            ] {
                let mut m = Block::new(ElemKind::Mirror).block("M1");
                m["fold"] = json!([fold, 0.0]);
                let blocks = vec![
                    json!({"type": "stop", "semi": 2.0}),
                    json!({"type": "air", "t": 12.0}),
                    moved("L1", dec, tilt),
                    json!({"type": "air", "t": 20.0}),
                    m,
                    json!({"type": "air", "t": 16.0}),
                    moved("L2", dec, tilt),
                    json!({"type": "air", "t": 24.0}),
                ];
                let c = test_doc(json!({"type": "epd", "value": 4.0}), blocks);
                let mut f = Fig::of_with(c, opts.clone());
                let sh = f.frame(Vec::new());
                let s = f.fit.unwrap().0 as f32;
                let what = format!("fold {fold} {dec:?} {tilt:?} {opts}");
                let xz = opts["plane"] == "xz";
                let flat = xz || opts["unfold"] == true;
                assert!(sh.sc.axes[1].y.abs() < 1e-3, "{what}: {:?}", sh.sc.axes);
                for (g, t) in [(STOP_GAP, 12.0), (0, 20.0), (1, 16.0), (2, 24.0)] {
                    let d = sh.sc.dims.iter().find(|d| d.g == g).unwrap();
                    let v = d.seg[1] - d.seg[0];
                    let folded = g == 1 || g == 2;
                    let want = if folded && !flat { after } else { 0.0_f32 };
                    // xz 面では、折った後の光軸は短く見える
                    let short = if folded && xz {
                        f32::cos(f32::to_radians(after))
                    } else {
                        1.0
                    };
                    let len = v.length() / s;
                    // チルトしたレンズの後ろの頂点は、光軸の上の戻りの点から 0.02 mm ほどずれる
                    assert!((len - t * short).abs() < 0.05, "{what} {g}: {len}");
                    if len > 1.0 {
                        let ang = v.y.abs().atan2(v.x.abs()).to_degrees();
                        assert!((ang - want).abs() < 0.1, "{what} {g}: {ang}");
                    }
                }
            }
        }
    }
}

/// 部品 → 要素 → 同じ部品と押すと、また部品が選ばれる（要素を押したときに部品の選びが残って、外れていた）
#[test]
fn click3_picks_the_part_again_after_an_element() {
    use crate::view3d::Click3;
    let mut v = View::default();
    let tube = || Click3::Mech("tube".into());
    let a = click3(&mut v, None, tube());
    assert_eq!(a.as_deref(), Some("tube"));
    let b = click3(&mut v, a.as_deref(), Click3::El(1));
    assert_eq!((b.as_deref(), v.sel()), (None, Some(1)));
    let c = click3(&mut v, b.as_deref(), tube());
    assert_eq!(c.as_deref(), Some("tube"));
    // 続けてもう一度押すと外す。何も無い所でも外れる
    assert_eq!(click3(&mut v, c.as_deref(), tube()), None);
    assert_eq!(click3(&mut v, c.as_deref(), Click3::Empty), None);
    assert_eq!(v.sel(), None);
}

/// 要素の真ん中を押すとその要素: 折り返す系・傾けた要素・理想レンズ・群を含む見本を、名前が隣の玉の上まで寄る小さい図でも
#[test]
fn the_middle_of_every_element_is_that_element() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let gd = root.join("tests/glass").display().to_string();
    let mut seen = 0;
    for name in [
        "P1_tilted",
        "P3_fold",
        "P4_double_pass",
        "P6_states_focus_group",
        "P7_zmx_groups",
        "P16_twyman_green",
        "P19_tube_cage",
        "P20_mach_zehnder",
        "P21_dispersion_balance",
        "P22_swap_ideal_pair",
        "P25_delay_line",
        "P26_arm_stops",
        "P27_power_budget",
    ] {
        let file = root.join(format!("examples/projects/{name}.json"));
        let p = lensbench_project::Project::load(&file).unwrap();
        for opts in [json!({}), json!({"plane": "xz"}), json!({"unfold": true})] {
            let src = json!({ "file": file.display().to_string(), "glass_dirs": [gd] });
            let v = lensbench_engine::Session::new().preview_layout(&src, &opts);
            let v = v.unwrap();
            for (w, h) in [
                (900.0, 500.0),
                (400.0, 300.0),
                (300.0, 160.0),
                (500.0, 100.0),
            ] {
                let mut f = Fig {
                    ctx: egui::Context::default(),
                    w: TestWin::new(p.clone()),
                    view: View::default(),
                    d: LayoutData::parse(&v),
                    t: 0.0,
                    size: egui::vec2(w, h),
                    fit: None,
                };
                let sh = f.frame(Vec::new());
                // キューブの BS は、どの向きの図でも形が 1 つ出る
                for m in sh.sc.marks.iter().filter(|m| m.kind == d2::Kind::Splitter) {
                    let n = sh.sc.cubes.iter().filter(|c| c.k == m.k).count()
                        + sh.sc.bodies.iter().filter(|b| b.k == Some(m.k)).count();
                    assert_eq!(n, 1, "{name} {opts}: {}", m.k);
                }
                // 往復で 2 回通るキューブも、持ち主の無い形を重ねない（四角でも、その半分の三角形でも）
                for c in sh.sc.marks.iter().filter(|m| m.kind == d2::Kind::Splitter) {
                    let cube = sh.sc.cubes.iter().find(|q| q.k == c.k).map(|q| &q.sq);
                    let body = sh.sc.bodies.iter().find(|b| b.k == Some(c.k));
                    let Some(own) = cube.or(body.map(|b| &b.poly)) else {
                        continue;
                    };
                    let over = |b: &&d2::Body| {
                        b.k.is_none()
                            && b.poly
                                .iter()
                                .all(|p| own.iter().any(|q| (*p - *q).length() < 0.01))
                    };
                    assert_eq!(sh.sc.bodies.iter().filter(over).count(), 0, "{name} {opts}");
                }
                for m in &sh.sc.marks {
                    let el = d2::hits(&sh.sc, sh.rect, Some(m.pos)).el;
                    // 図の面に垂直に折った腕では、真ん中が同じ点に重なる要素がある
                    let got = sh.sc.marks.iter().find(|x| Some(x.k) == el);
                    assert!(
                        got.is_some_and(|x| x.k == m.k || (x.pos - m.pos).length() < 0.5),
                        "{name} {opts} {w}x{h}: {} {:?} at {:?} -> {:?}",
                        m.k,
                        m.kind,
                        m.pos,
                        got.map(|x| (x.k, x.pos))
                    );
                    seen += 1;
                }
            }
        }
    }
    assert!(seen > 300, "{seen}");
}

/// 寸法の数字を開いて字を変えずに決めたら、丸めた数字を書かない
#[test]
fn dim_left_as_shown_keeps_every_digit() {
    let mut f = Fig::of(lens_doc(2.0, 5.0, &[10.123456789, 20.0]));
    let num = f.dim_text(0);
    f.click(num);
    assert_eq!(f.view.edit.as_ref().map(|e| e.1.as_str()), Some("10.1235"));
    f.frame(Vec::new());
    f.key(Key::Enter, Modifiers::NONE);
    f.frame(Vec::new());
    assert!(f.view.edit.is_none());
    assert_eq!(f.w.gap(0), Some(10.123456789));
    // 打ってから Ctrl+Z で戻したときも同じ
    let num = f.dim_text(0);
    f.click(num);
    f.frame(Vec::new());
    f.frame(vec![egui::Event::Text("27".into())]);
    f.key(Key::Z, Modifiers::COMMAND);
    f.frame(Vec::new());
    assert_eq!(f.view.edit.as_ref().map(|e| e.1.as_str()), Some("10.1235"));
    f.key(Key::Enter, Modifiers::NONE);
    f.frame(Vec::new());
    assert_eq!(f.w.gap(0), Some(10.123456789));
    // 日本語入力の変換をとりやめたときも同じ
    let num = f.dim_text(0);
    f.click(num);
    f.frame(Vec::new());
    for t in ["２", "２７", ""] {
        f.frame(vec![egui::Event::Ime(egui::ImeEvent::Preedit {
            text: t.into(),
            active_range_chars: None,
        })]);
    }
    assert_eq!(f.view.edit.as_ref().map(|e| e.1.as_str()), Some("10.1235"));
    f.key(Key::Enter, Modifiers::NONE);
    f.frame(Vec::new());
    assert_eq!(f.w.gap(0), Some(10.123456789));
    // 打ってから変換をとりやめ、続けて打つと、前に打った字の続きに入る
    let num = f.dim_text(0);
    f.click(num);
    f.frame(Vec::new());
    f.frame(vec![egui::Event::Text("2".into())]);
    for t in ["２", ""] {
        f.frame(vec![egui::Event::Ime(egui::ImeEvent::Preedit {
            text: t.into(),
            active_range_chars: None,
        })]);
    }
    f.frame(vec![egui::Event::Text("7".into())]);
    f.key(Key::Enter, Modifiers::NONE);
    f.frame(Vec::new());
    assert_eq!(f.w.gap(0), Some(27.0));
    // 見せている数と同じ字でも、打ったら書く
    let num = f.dim_text(0);
    f.click(num);
    f.frame(Vec::new());
    f.frame(vec![egui::Event::Text("10.1235".into())]);
    f.key(Key::Enter, Modifiers::NONE);
    f.frame(Vec::new());
    assert_eq!(f.w.gap(0), Some(10.1235));
}

/// 有限の物体までの寸法線: 近い物体では物体面から最初の面まで（先頭に絞りがあれば絞り、無ければ玉）。遠い物体・虚物体は
/// 途中で切った線で本当の数。数を打つと物体距離が変わる（虚物体は負の数）。無限遠では出ない
#[test]
fn a_finite_object_gets_a_dimension() {
    let sys = |lead: bool, dist: Option<f64>| {
        let mut blocks = vec![
            json!({"type": "air", "t": 3.1}),
            test_lens("L1"),
            json!({"type": "air", "t": 50.0}),
        ];
        if lead {
            blocks.insert(0, json!({"type": "stop", "semi": 2.0}));
        } else {
            blocks[1]["stop"] = json!(0);
        }
        let mut p = test_doc(json!({"type": "epd", "value": 4.0}), blocks);
        p.object_distance = dist;
        p
    };
    let dim = |f: &mut Fig| {
        let sh = f.frame(Vec::new());
        sh.sc.dims.iter().find(|d| d.g == OBJECT_GAP).cloned()
    };
    for lead in [false, true] {
        assert!(dim(&mut Fig::of(sys(lead, None))).is_none());
        let front = if lead { 0.0 } else { 3.1 };
        for (dist, cut) in [(30.0, false), (4000.0, true), (-30.0, true)] {
            let mut f = Fig::of(sys(lead, Some(dist)));
            let d = dim(&mut f).unwrap_or_else(|| panic!("{lead} {dist}"));
            assert_eq!(d.cut.is_some(), cut, "{lead} {dist}");
            assert_eq!(d.num, lensbench_core::text::fmt_num(dist + front));
            let sc = f.frame(Vec::new()).sc;
            // 右の端は最初の面、切っていなければ長さが値と合う
            let right = d.seg[0].x.max(d.seg[1].x);
            let first = match lead {
                true => sc.stop.unwrap().0.x,
                false => sc.mids[0].unwrap().x,
            };
            assert!(
                right <= first + 1.0 && first - right < 30.0,
                "{lead} {dist}"
            );
            let s = f.fit.unwrap().0 as f32;
            let len = (d.seg[1] - d.seg[0]).length();
            if !cut {
                assert!((len / s - (dist + front) as f32).abs() < 0.05, "{len} {s}");
            }
            // 数を打つ
            let num = f.dim_text(OBJECT_GAP);
            f.click(num);
            f.frame(Vec::new());
            f.frame(vec![egui::Event::Text("-25.5".into())]);
            f.key(Key::Enter, Modifiers::NONE);
            f.frame(Vec::new());
            assert!(close(f.w.p.object_distance, -25.5 - front), "{lead} {dist}");
            // 矢印は 0 をまたがない
            let mut p = f.w.p.clone();
            p.object_distance = Some(0.05 - front);
            f.w = TestWin::new(p);
            f.key(Key::ArrowLeft, Modifiers::NONE);
            f.frame(Vec::new());
            assert!(close(f.w.gap(OBJECT_GAP), 0.0), "{:?}", f.w.gap(OBJECT_GAP));
        }
    }
}

/// 先頭に絞りがあるのに、系の絞りはレンズの面（群の中も）の系でも、先頭の絞りまでと、そこから最初の要素までの寸法線の長さは
/// 数と同じ（系の絞りの面まで引いて、30 の線が 40 mm になっていた）。0 の距離は切った線にしない
#[test]
fn the_front_dimensions_end_at_the_leading_stop() {
    let air = |t: f64| json!({"type": "air", "t": t});
    let lens = |stop: usize| {
        let mut b = test_lens("L1");
        b["stop"] = json!(stop);
        b
    };
    let lead = json!({"type": "stop", "semi": 2.0});
    let group = |more: serde_json::Value| {
        let mut g = json!({"type": "group", "id": "G", "blocks": [air(1.0), lens(0)]});
        g.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        g
    };
    for (name, blocks, front) in [
        ("face 0", vec![lead.clone(), air(6.0), lens(0)], Some(6.0)),
        ("face 1", vec![lead, air(6.0), lens(1)], Some(6.0)),
        ("group", vec![air(3.0), group(json!({}))], Some(1.0)),
        (
            "tilted group",
            vec![air(3.0), group(json!({"shift": 2.0, "tilt": [5, 0, 0]}))],
            // 傾いた群の中の空気は光軸に沿うと少し短い
            None,
        ),
    ] {
        for dist in [30.0, 0.0] {
            let mut b = blocks.clone();
            b.push(air(50.0));
            let mut p = test_doc(json!({"type": "epd", "value": 4.0}), b);
            assert!(lensbench_project::rows::lead_stop(&p), "{name}");
            p.object_distance = Some(dist);
            let mut f = Fig::of(p);
            let sh = f.frame(Vec::new());
            let s = f.fit.unwrap().0 as f32;
            let gaps = [Some((OBJECT_GAP, dist)), front.map(|t| (STOP_GAP, t))];
            for (g, want) in gaps.into_iter().flatten() {
                let d = sh.sc.dims.iter().find(|d| d.g == g).unwrap();
                let len = (d.seg[1] - d.seg[0]).length() / s;
                assert!((len - want as f32).abs() < 0.05, "{name} {dist}: {len}");
                assert!(d.cut.is_none(), "{name} {dist}");
            }
        }
    }
}

/// 寸法の数は線の長さと同じ: 見本の全部の状態で（ズームの状態で群が動くと、数は動く前の空気の値のままだった）
#[test]
fn dimensions_say_the_length_of_their_lines() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let (mut n, mut bad) = (0, Vec::new());
    for e in std::fs::read_dir(&dir).unwrap() {
        let path = e.unwrap().path();
        let Some(name) = path.to_str().filter(|s| s.ends_with(".json")) else {
            continue;
        };
        let v = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let p = lensbench_docedit::doc_open::open(&v, &dir).unwrap();
        let states = p.state_names().into_iter().map(Some);
        for st in std::iter::once(None).chain(states) {
            let p = match &st {
                Some(st) => p.with_state(st).unwrap(),
                None => p.clone(),
            };
            // カタログの品のある見本は飛ばす
            let Ok(mut f) = Fig::try_of(p, json!({})) else {
                continue;
            };
            let sh = f.frame(Vec::new());
            let Some((s, ..)) = f.fit else { continue };
            for d in sh.sc.dims.iter().filter(|d| d.cut.is_none()) {
                let len = f64::from((d.seg[1] - d.seg[0]).length()) / s;
                let num: f64 = d.num.parse().unwrap();
                n += 1;
                if (len - num).abs() > 0.01 {
                    bad.push(format!("{name} {st:?} {}: {num} {len}", d.g));
                }
            }
        }
    }
    assert!(bad.is_empty() && n > 100, "{n} {bad:#?}");
}

/// 最後の面の後ろに 7 mm ある .zmx（玉 1 枚）
const TAIL_ZMX: &str = "MODE SEQ
UNIT MM X W X CM MR CPMM
ENPD 4
FTYP 0 0 1 1 0 0 0
WAVM 1 0.5876 1
PWAV 1
XFLN 0
YFLN 0
SURF 0
  TYPE STANDARD
  CURV 0
  DISZ INFINITY
SURF 1
  STOP
  TYPE STANDARD
  CURV 0.02
  DISZ 4
  GLAS N-BK7 0 0 1.5168 64.17
  DIAM 5 1
SURF 2
  TYPE STANDARD
  CURV -0.02
  DISZ 7
  DIAM 5 1
SURF 3
  TYPE STANDARD
  CURV 0
  DISZ 0
";

/// インポートの中の最後の面に厚みがあると、後ろの寸法の数はその分も入れた線の長さ（空気だけの値だった）。数を変えると
/// 厚みは残して空気が変わり、厚みより短くはできない。傾けた・鏡の後・群の中・カタログの品・プロジェクトの取り込みでも
#[test]
fn a_dimension_after_an_import_counts_the_length_inside_it() {
    let dir = std::env::temp_dir().join(format!("lensbench-figtail-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let put = |name: &str, s: &str| {
        let f = dir.join(name);
        std::fs::write(&f, s).unwrap();
        f.display().to_string()
    };
    let with = |mut b: serde_json::Value, k: &str, v: serde_json::Value| {
        b[k] = v;
        b
    };
    let zmx = put("tail.zmx", TAIL_ZMX);
    let face = json!({"type": "surfaces", "id": "S", "surfaces": [{"t": 7.0}]});
    let item =
        json!({"items": {"L": {"glass_catalogs": ["SCHOTT"], "blocks": [test_lens("N"), face]}}});
    let cat = put("cat.json", &item.to_string());
    let inner = json!({
        "format": "lensbench-project", "format_version": 2, "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 4.0},
        "fields": {"type": "angle", "points": [[0.0, 0.0]]},
        "blocks": [with(test_lens("N"), "stop", json!(0)), {"type": "air", "t": 7.0}],
    });
    let project = put("inner.json", &inner.to_string());
    let import = |source: serde_json::Value| json!({"type": "import", "id": "I", "source": source});
    let file = || import(json!({"file": {"path": zmx}}));
    let air = |t: f64| json!({"type": "air", "t": t});
    let fold = with(
        Block::new(ElemKind::Mirror).block("M1"),
        "fold",
        json!([45.0, 0.0]),
    );
    let group =
        |b: serde_json::Value| json!({"type": "group", "id": "G", "shift": 1.5, "blocks": [b]});
    // (並びの頭, インポートの行の番号, 線の長さのうち空気でない分)
    let cases = vec![
        ("plain", vec![file()], 0, 7.0),
        (
            "item",
            vec![import(json!({"user": {"path": cat, "item": "L"}}))],
            0,
            7.0,
        ),
        (
            "project",
            vec![import(json!({"file": {"path": project}}))],
            0,
            7.0,
        ),
        (
            "decentered",
            vec![with(file(), "decenter", json!([0.0, 1.0]))],
            0,
            7.0,
        ),
        (
            "tilted",
            vec![with(file(), "tilt", json!([5.0, 0.0, 0.0]))],
            0,
            7.0,
        ),
        ("mirror", vec![fold, air(30.0), file()], 1, 7.0),
        ("group", vec![group(file())], 0, 5.5),
    ];
    for (name, head, k, rest) in cases {
        let mut blocks = vec![json!({"type": "stop", "semi": 2.0}), air(3.0)];
        blocks.extend(head);
        blocks.extend([air(20.0), test_lens("L9"), air(40.0)]);
        let mut f = Fig::of(test_doc(json!({"type": "epd", "value": 4.0}), blocks));
        let sh = f.frame(Vec::new());
        let s = f.fit.unwrap().0;
        for d in sh.sc.dims.iter().filter(|d| d.cut.is_none()) {
            let len = f64::from((d.seg[1] - d.seg[0]).length()) / s;
            let num: f64 = d.num.parse().unwrap();
            // 傾けた要素の最後の頂点は、光軸の上の戻りの点から少しずれる
            let tol = if name == "tilted" { 0.05 } else { 0.01 };
            assert!((len - num).abs() < tol, "{name} {}: {num} {len}", d.g);
        }
        let gap = f.w.gap(k).unwrap();
        assert!((gap - 20.0 - rest).abs() < 1e-9, "{name} {gap}");
        // 数を変えると空気が変わる
        let mut v = View::default();
        v.gap_to(f.w.win(), k, 30.0);
        f.w.take(&mut v);
        let (gap, air) = (f.w.gap(k).unwrap(), f.w.win().rows.gap_after(k).unwrap());
        assert!((gap - 30.0).abs() < 1e-9, "{name} {gap}");
        assert!((air - (30.0 - rest)).abs() < 1e-9, "{name} {air}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// カタログの品の並びが空気で始まると、手前の寸法の数はその分も入れた線の長さ（中の空気の分だけ短かった）。数を変えると
/// 中の空気は残して外の空気が変わる。前が玉・前の絞り・有限の物体のとき、反転・偏心・群の中・ミラーの後・品が続くときも
#[test]
fn a_dimension_before_an_import_counts_the_length_inside_it() {
    let f_item =
        std::env::temp_dir().join(format!("lensbench-fighead-{}.json", std::process::id()));
    let air = |t: f64| json!({"type": "air", "t": t});
    let item = json!({"items": {"L": {"glass_catalogs": ["SCHOTT"],
        "blocks": [air(4.0), test_lens("N"), air(7.0)]}}});
    std::fs::write(&f_item, item.to_string()).unwrap();
    let import = |id: &str, more: serde_json::Value| {
        let mut b = json!({"type": "import", "id": id,
            "source": {"user": {"path": f_item.display().to_string(), "item": "L"}}});
        for (k, v) in more.as_object().unwrap() {
            b[k] = v.clone();
        }
        b
    };
    let one = |more: serde_json::Value| vec![import("I", more)];
    let group = json!({"type": "group", "id": "G", "shift": 1.5, "blocks": one(json!({}))});
    let fold = || {
        let mut b = Block::new(ElemKind::Mirror).block("M1");
        b["fold"] = json!([45.0, 0.0]);
        b
    };
    let before = || test_lens("L0");
    // (前の要素, 品の並び, 手前の寸法のうち空気でない分)
    let cases = [
        ("plain", Some(before()), one(json!({})), 4.0),
        (
            "reversed",
            Some(before()),
            one(json!({"reversed": true})),
            4.0,
        ),
        // 置き方の座標ブレークは品の空気の前にあり、線もそこまで
        (
            "decentered",
            Some(before()),
            one(json!({"decenter": [0.0, 1.0]})),
            0.0,
        ),
        ("group", Some(before()), vec![group], 5.5),
        ("mirror", Some(fold()), one(json!({})), 4.0),
        ("two", Some(import("H", json!({}))), one(json!({})), 11.0),
        ("stop", None, one(json!({})), 4.0),
    ];
    for (name, head, item, rest) in cases {
        let mut blocks = vec![json!({"type": "stop", "semi": 2.0}), air(3.0)];
        let g = if head.is_some() { 0 } else { STOP_GAP };
        blocks.extend(head);
        if g != STOP_GAP {
            blocks.push(air(20.0));
        }
        blocks.extend(item);
        blocks.extend([air(20.0), test_lens("L9"), air(40.0)]);
        let mut f = Fig::of(test_doc(json!({"type": "epd", "value": 4.0}), blocks));
        check_lines(name, &mut f);
        let gap = f.w.gap(g).unwrap();
        let outer = if g == STOP_GAP { 3.0 } else { 20.0 };
        assert!((gap - outer - rest).abs() < 1e-9, "{name} {gap}");
        let mut v = View::default();
        v.gap_to(f.w.win(), g, 30.0);
        f.w.take(&mut v);
        let rows = f.w.win().rows;
        let air = if g == STOP_GAP {
            rows.stop_gap()
        } else {
            rows.gap_after(g)
        };
        assert!((f.w.gap(g).unwrap() - 30.0).abs() < 1e-9, "{name}");
        assert!(
            (air.unwrap() - (30.0 - rest)).abs() < 1e-9,
            "{name} {air:?}"
        );
    }
    // 有限の物体から: 変えるのは物体距離
    let mut p = test_doc(json!({"type": "epd", "value": 4.0}), vec![before()]);
    let mut last = test_lens("L9");
    last["stop"] = json!(0);
    let blocks = json!([air(3.0), one(json!({}))[0], air(20.0), last, air(40.0)]);
    p.blocks = serde_json::from_value(blocks).unwrap();
    p.object_distance = Some(50.0);
    let mut f = Fig::of(p);
    check_lines("object", &mut f);
    assert_eq!(f.w.gap(OBJECT_GAP), Some(57.0));
    let mut v = View::default();
    v.gap_to(f.w.win(), OBJECT_GAP, 60.0);
    f.w.take(&mut v);
    assert_eq!(f.w.gap(OBJECT_GAP), Some(60.0));
    assert_eq!(f.w.win().p.object_distance, Some(53.0));
    std::fs::remove_file(&f_item).ok();
}

/// 図の切っていない寸法の数がどれも線の長さと同じ
fn check_lines(name: &str, f: &mut Fig) {
    let sh = f.frame(Vec::new());
    let s = f.fit.unwrap().0;
    let dims: Vec<_> = sh.sc.dims.iter().filter(|d| d.cut.is_none()).collect();
    assert!(!dims.is_empty(), "{name}");
    for d in dims {
        let len = f64::from((d.seg[1] - d.seg[0]).length()) / s;
        let num: f64 = d.num.parse().unwrap();
        assert!((len - num).abs() < 0.01, "{name} {}: {num} {len}", d.g);
    }
}

/// 要素の多い系: 出す名前と寸法の数字はどれも重ならない。拡大すると出てくる。出していない物も、選べば出る（重なる隣が隠れる）
#[test]
fn a_crowded_figure_hides_colliding_text() {
    let mut f = Fig::of(lens_doc(2.0, 5.0, &[3.125; 160]));
    let count = |sc: &d2::Scene| {
        let mut shown: Vec<_> = (sc.marks.iter().filter(|m| !m.tight).map(|m| m.label))
            .chain(sc.dims.iter().filter(|d| !d.tight).map(|d| d.text))
            .collect();
        let n = shown.len();
        while let Some(a) = shown.pop() {
            assert!(shown.iter().all(|b| !a.intersects(*b)), "{a:?}");
        }
        n
    };
    let sc = f.frame(Vec::new()).sc;
    let all = sc.marks.len() + sc.dims.len();
    let n = count(&sc);
    assert!(n > 10 && n < all, "{n} / {all}");
    // 出していない数字は、線を押して選ぶと出て、もう一度押すと直せる
    let d = sc.dims.iter().find(|d| d.tight).unwrap();
    let g = d.g;
    let mid = d.seg[0] + (d.seg[1] - d.seg[0]) / 2.0;
    f.click(de::pos(mid + lensbench_draw::geom::v2(0.0, 3.0)));
    assert_eq!(f.view.dim, Some(g));
    let num = f.dim_text(g);
    f.click(num);
    assert!(f.view.edit.is_some());
    // 拡大: 中ほどの要素の名前と数字が全部出る
    let mut f = Fig::of(lens_doc(2.0, 5.0, &[3.125; 160]));
    f.view.zoom.log = 3.0;
    let sh = f.frame(Vec::new());
    count(&sh.sc);
    let seen = |r: lensbench_draw::geom::Rect2| r.intersects(sh.rect);
    assert!((sh.sc.marks.iter()).all(|m| !m.tight || !seen(m.label)));
    assert!((sh.sc.dims.iter()).all(|d| !d.tight || !seen(d.text)));
}
