//! 2D のレイアウトのカーソルの座標と、グローバル座標の基準の面の選び

use super::*;
use egui::accesskit::Role;

const P5: &str = "examples/projects/P5_triplet_blocks.json";

impl Drive {
    /// 図の点 p にポインタを置いたときに出る座標の字
    fn readout(&mut self, p: egui::Pos2) -> Option<String> {
        self.h.hover_at(p);
        self.h.run_steps(2);
        let text = |s: &egui::epaint::ClippedShape| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        };
        let mut all = self.h.output().shapes.iter().filter_map(text);
        all.find(|t| t.ends_with(" mm") && t.contains("z ") && t.contains("  "))
    }

    /// プリスクリプションのグローバルの頂点
    fn global(&self) -> Vec<(usize, [f64; 3])> {
        let r = self
            .result("prescription")
            .unwrap_or_else(|| panic!("[{}] no card", self.flow));
        let v = r.1.unwrap_or_else(|| panic!("[{}] {:?}", self.flow, r.2));
        let num = |g: &Value, k: usize| g["vertex"][k].as_f64().unwrap();
        (v["global"].as_array().unwrap().iter())
            .map(|g| {
                let j = g["surf"].as_u64().unwrap() as usize;
                (j, [num(g, 0), num(g, 1), num(g, 2)])
            })
            .collect()
    }

    /// 図に見えている全部の頂点で、読んだ座標がプリスクリプションの頂点（z と、縦の軸 v の成分）と合う。見た頂点の数を返す
    fn compare_vertices(&mut self, v: usize) -> usize {
        self.look_for(|d| {
            d.app()
                .c
                .d
                .p
                .combo_view
                .surf_pos
                .iter()
                .any(Option::is_some)
        });
        let global = self.global();
        let at = self.app().c.d.p.combo_view.surf_pos.clone();
        let screen = self.h.ctx.content_rect();
        let mut n = 0;
        for (j, g) in global {
            let Some(p) = at.get(j).copied().flatten() else {
                continue;
            };
            // 図の外（遠い物体面など）では何も出ない
            let Some(t) = screen.contains(p).then(|| self.readout(p)).flatten() else {
                continue;
            };
            let axis = ["x", "y"][v];
            let w: Vec<&str> = t.split_whitespace().collect();
            assert_eq!((w[0], w[2], w[4]), ("z", axis, "mm"), "{t}");
            let digits = w[1].split_once('.').map_or(0, |x| x.1.len() as i32);
            let tol = 0.51 * 10f64.powi(-digits) + 1e-3;
            let (z, y): (f64, f64) = (w[1].parse().unwrap(), w[3].parse().unwrap());
            assert!(
                (z - g[2]).abs() < tol && (y - g[v]).abs() < tol,
                "[{}] S{j}: {t:?}, prescription {g:?}",
                self.flow
            );
            n += 1;
        }
        n
    }

    /// システムのプロパティの「グローバル座標の基準の面」を、始まりが item の行に変える
    fn choose_reference(&mut self, item: &'static str) {
        let r = self.find("Global reference surface", Some(Role::ComboBox));
        self.click_at(r.center());
        self.press_where(item, move |l| l.starts_with(item));
        self.settle();
    }
}

/// 直線の系・傾けたレンズ・折れた系・球面ミラーで折れた系・BS のある系で、頂点を指すと出る座標が
/// プリスクリプションのグローバルの頂点と合う（YZ と XZ）。図の外では出ない
#[test]
fn flow_cursor_coordinates() {
    for f in [
        "P5_triplet_blocks",
        "P1_tilted",
        "P3_fold",
        "P13_spherical_fold",
        "P16_twyman_green",
    ] {
        let mut args = open(&format!("examples/projects/{f}.json"));
        args.lens_dirs = vec![root().join("examples/lenses").display().to_string()];
        let mut d = Drive::new(f, args);
        d.wide();
        d.add_analysis("Prescription data");
        assert!(d.compare_vertices(1) >= 3, "[cursor] {f}: too few vertices");
        d.press("XZ");
        assert!(d.compare_vertices(0) >= 3, "[cursor] {f}: too few vertices");
        assert_eq!(d.readout(egui::pos2(2.0, 2.0)), None, "[cursor] {f}");
    }
}

/// 基準の面を選び直すと、カーソルの座標・プリスクリプション・3D・書き出した DXF の原点が一緒に変わる。
/// 元に戻すと戻り、.zmx と同じ `glrs` として文書に残る
#[test]
fn flow_global_reference_surface() {
    let mut d = Drive::new("global reference", open(P5));
    d.wide();
    // 傾けていない要素（傾けた要素なら系の全体が回って見える）
    let id = d.view_ids().pop().unwrap();
    let dir = std::env::temp_dir().join(format!("lb-flow-glrs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // DXF の z（横）の一番左と、3D の場面の真ん中
    let origins = |d: &mut Drive, name: &str| -> (f64, f64) {
        d.figure_more("Export the layout…");
        d.press("DXF (2D)");
        let out = dir.join(format!("{name}.dxf"));
        crate::files::answer_next(Some(out.clone()));
        d.press_near("Export…", "Export the layout");
        d.settle();
        let text = std::fs::read_to_string(&out).unwrap();
        let l: Vec<&str> = text.lines().map(str::trim).collect();
        let from = l.iter().position(|x| *x == "ENTITIES").unwrap();
        let x = l[from..].windows(2).filter(|w| w[0] == "10");
        let left = x.map(|w| w[1].parse::<f64>().unwrap());
        let left = left.fold(f64::MAX, f64::min);
        d.press("3D");
        let sc = d.app().c.d.layout_data.as_ref().unwrap().data.d3.clone();
        let mid = f64::from(sc.expect("3D").center[2]);
        d.press("YZ");
        (left, mid)
    };
    d.add_analysis("Prescription data");
    let (was, before) = (d.global(), origins(&mut d, "before"));
    assert_eq!(was[0], (1, [0.0; 3]), "[global reference] surface 1");
    assert!(d.app().c.d.doc.truth_ref().glrs.is_none());

    d.press_role("System", Role::Button);
    let item: &'static str = Box::leak(format!("{id} surface 1 (S").into_boxed_str());
    d.choose_reference(item);
    let at = d.app().c.d.doc.truth_ref().glrs.clone().expect("glrs");
    assert_eq!(at.text(), format!("{id}:0"));
    let (now, after) = (d.global(), origins(&mut d, "after"));
    let zero = now.iter().find(|g| g.1 == [0.0; 3]).expect("the origin").0;
    let dz = was.iter().find(|g| g.0 == zero).unwrap().1[2];
    assert!(dz > 1.0, "[global reference] {was:?} {now:?}");
    assert!(
        (before.0 - after.0 - dz).abs() < 1e-3,
        "{before:?} {after:?}"
    );
    assert!(
        (before.1 - after.1 - dz).abs() < 1e-2,
        "{before:?} {after:?}"
    );
    assert!(d.compare_vertices(1) >= 3);

    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert!(d.app().c.d.doc.truth_ref().glrs.is_none());
    assert_eq!(d.global(), was);
    assert_eq!(d.app().test_state()["status_error"], false);
    let _ = std::fs::remove_dir_all(dir);
}

/// 基準の面の選びは、狭い窓でも要素の ID が長くても、プロパティの欄の見えている右端までに収まる
#[test]
fn flow_global_reference_fits_the_panel() {
    let mut d = Drive::new("global reference width", open(P5));
    d.h.set_size(egui::vec2(1280.0, 820.0));
    d.press_role("System", Role::Button);
    let long = "a-front-group-with-a-very-long-name-that-does-not-fit-in-the-panel";
    let last = d.view_ids().pop().unwrap();
    for (id, at) in [
        ("", None),
        (last.as_str(), Some(last.as_str())),
        (last.as_str(), Some(long)),
    ] {
        d.h.state_mut().c.d.doc.edit_truth(|p| {
            if at == Some(long) {
                let t = serde_json::to_string(p).unwrap();
                let t = t.replace(&format!("\"{id}\""), &format!("\"{long}\""));
                *p = serde_json::from_str(&t).unwrap();
            }
            p.glrs = at.map(|b| lensbench_project::SurfAt::parse(&format!("{b}:0")).unwrap());
        });
        d.settle();
        let r = d.find("Global reference surface", Some(Role::ComboBox));
        let panel = d.find("Open Properties in a separate window", None);
        assert!(r.right() <= panel.right() + 24.0, "{at:?}: {r:?} {panel:?}");
        assert!(r.width() > 60.0, "{at:?}: {r:?}");
    }
}

/// 「展開」の図でも、読みと印の原点は基準の面の頂点。折った系（P3）でミラーの後ろのレンズを基準にすると、レンズの頂点が
/// 0, 0 で、ほかの頂点は光軸に沿った距離だけ離れて一直線に並ぶ
#[test]
fn flow_unfolded_coordinates_start_at_the_reference() {
    let mut d = Drive::new("unfolded", open("examples/projects/P3_fold.json"));
    d.press("Unfolded");
    for (at, name) in [
        (None, "surface 1"),
        (Some("L:0"), "L:0"),
        (Some("L:1"), "L:1"),
    ] {
        d.h.state_mut().c.d.doc.edit_truth(|p| {
            p.glrs = at.map(|t| lensbench_project::SurfAt::parse(t).unwrap());
        });
        d.settle();
        let pos = d.app().c.d.p.combo_view.surf_pos.clone();
        let mut read = Vec::new();
        for p in pos.into_iter().flatten() {
            let t = d.readout(p).expect("a readout");
            let w: Vec<&str> = t.split_whitespace().collect();
            assert_eq!((w[0], w[1], w[3]), ("Unfolded", "z", "y"), "{t}");
            let n = |k: usize| w[k].parse::<f64>().unwrap();
            read.push([n(2), n(4)]);
        }
        // 絞り・ミラー（座標ブレーク 2 つ）・レンズの前後・像面
        let z: Vec<f64> = read.iter().map(|q| q[0].abs()).collect();
        let shift = match name {
            "surface 1" => 0.0,
            "L:0" => 30.0,
            _ => 34.0,
        };
        let want = [0.0, 10.0, 10.0, 10.0, 30.0, 34.0, 94.0].map(|x: f64| (x - shift).abs());
        assert_eq!(z.len(), want.len(), "[unfolded] {name}: {read:?}");
        for (q, w) in read.iter().zip(want) {
            let ok = (q[0].abs() - w).abs() < 0.11 && q[1].abs() < 0.11;
            assert!(ok, "[unfolded] {name}: {read:?} {want:?}");
        }
    }
}

/// クロスラインは指した点を通って図の端から端まで。表示の設定で切ると、座標・原点の印と一緒に消え、設定は次に開いたときも残る
#[test]
fn flow_crosshair_can_be_hidden() {
    let mut d = Drive::new("crosshair", open(P5));
    let fig = d.app().c.d.p.combo_view.fig_rect.unwrap();
    // 図の幅・高さいっぱいの細い線 [横, 縦] の場所
    let cross = |d: &Drive| {
        let (mut h, mut v) = (Vec::new(), Vec::new());
        for s in &d.h.output().shapes {
            if let egui::Shape::LineSegment { points: [a, b], .. } = &s.shape {
                let same = |p: f32, q: f32| (p - q).abs() < 1.0;
                if a.y == b.y && same(a.x, fig.left()) && same(b.x, fig.right()) {
                    h.push(a.y);
                }
                if a.x == b.x && same(a.y, fig.top()) && same(b.y, fig.bottom()) {
                    v.push(a.x);
                }
            }
        }
        [h, v]
    };
    let rings = |d: &Drive| {
        let ring = |s: &&egui::epaint::ClippedShape| matches!(&s.shape, egui::Shape::Circle(c) if c.radius == 3.5);
        d.h.output().shapes.iter().filter(ring).count()
    };
    let p = fig.center() + egui::vec2(37.0, -21.0);
    let away = egui::pos2(2.0, 2.0);
    assert_eq!(d.readout(away), None);
    let (none, plain) = (cross(&d), rings(&d));
    assert!(none.iter().all(Vec::is_empty), "{none:?}");
    let shown = |d: &mut Drive| {
        assert!(d.readout(p).is_some());
        let [h, v] = cross(d);
        assert!(h.len() == 1 && (h[0] - p.y).abs() <= 0.5, "{h:?} {p:?}");
        assert!(v.len() == 1 && (v[0] - p.x).abs() <= 0.5, "{v:?} {p:?}");
        assert_eq!(rings(d), plain + 1);
    };
    shown(&mut d);

    // ドラッグ（中ボタンで図を移す）の間は出さない
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Middle,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    d.h.event(button(p, true));
    d.h.run_steps(1);
    let q = p + egui::vec2(20.0, 10.0);
    assert_eq!(d.readout(q), None);
    assert_eq!(cross(&d), none);
    d.h.event(button(q, false));
    d.h.run_steps(2);

    let toggle = |d: &mut Drive| {
        d.press("Display settings");
        d.press("Cursor coordinates and crosshair");
        d.h.key_press(egui::Key::Escape);
        d.settle();
    };
    toggle(&mut d);
    assert_eq!(d.readout(p), None);
    assert_eq!((cross(&d), rings(&d)), (none, plain));
    let kept = serde_json::to_string(&d.app().c.s).unwrap();
    let kept: crate::app::Settings = serde_json::from_str(&kept).unwrap();
    assert!(!kept.rays.show2.cursor && kept.rays.show2.names);
    toggle(&mut d);
    shown(&mut d);
}

/// 図の画像のコピーを頼んでから写しが届くまでは、何フレーム遅れても、指していてもクロスラインを出さない。届いたら戻る
#[test]
fn flow_crosshair_stays_out_of_a_late_copy() {
    let mut d = Drive::new("late copy", open(P5));
    let p = d.app().c.d.p.combo_view.fig_rect.unwrap().center();
    assert!(d.readout(p).is_some());
    d.press("More for the layout");
    d.press("Figure as image");
    for i in 0..5 {
        let at = p + egui::vec2(i as f32 * 3.0, 0.0);
        assert_eq!(d.readout(at), None, "[late copy] {i}");
    }
    assert!(d.app().c.shot.is_some(), "[late copy] already copied");
    let size = d.h.ctx.content_rect().size() * d.h.ctx.pixels_per_point();
    let size = [size.x.round() as usize, size.y.round() as usize];
    let img = egui::ColorImage::filled(size, egui::Color32::RED);
    lensbench_gui_kit::image_util::put_screenshot(&d.h.ctx, img.into());
    d.h.run_steps(2);
    assert!(d.app().c.shot.is_none());
    assert!(d.readout(p).is_some());
}
