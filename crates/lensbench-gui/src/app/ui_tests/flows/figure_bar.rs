//! 図の上の帯（1 行）と、図から移した操作: 表示の設定・書き出しの窓・木の「＋」・群の移動・像面を近軸の焦点へ・
//! 自動で更新

use super::*;
use egui::accesskit::Role;
use lensbench_docedit::selection::Pick;

const P5: &str = "examples/projects/P5_triplet_blocks.json";
const P17: &str = "examples/projects/P17_zoom_three_groups.json";

impl Drive {
    /// 構造の木の「＋」の一覧から足す
    pub(super) fn add_thing(&mut self, what: &str) {
        self.press("Add to the system");
        self.press_role(what, Role::Button);
    }

    pub(super) fn view_ids(&self) -> Vec<String> {
        self.app().c.d.doc.view().ids()
    }

    /// 図の「…」の一覧から選ぶ
    pub(super) fn figure_more(&mut self, item: &str) {
        self.press("More for the layout");
        self.press(item);
    }

    /// 帯の部品（左の端・右の端・表示の設定）の位置
    fn bar(&mut self) -> Vec<egui::Rect> {
        [
            "YZ",
            "3D",
            "Display settings",
            "More for the layout",
            "How to use the layout",
        ]
        .map(|l| self.find(l, Some(Role::Button)))
        .to_vec()
    }
}

/// 帯は 1 行で、1600×1000 の窓で図の高さは区画（タブの下から図の下の端まで）の 8 割以上。高さ 600 の窓でも
/// 帯・木の「＋」・自動で更新が押せる
#[test]
fn flow_figure_bar_is_one_row() {
    let mut d = Drive::new("figure bar", open(P5));
    for size in [egui::vec2(1600.0, 1000.0), egui::vec2(1280.0, 600.0)] {
        d.h.set_size(size);
        d.h.run_steps(8);
        d.settle();
        let bar = d.bar();
        let y = bar[0].center().y;
        assert!(
            bar.iter().all(|r| (r.center().y - y).abs() < 4.0),
            "[figure bar] {size:?}: not one row: {bar:?}"
        );
        assert!(
            bar.windows(2).all(|w| w[0].right() <= w[1].left() + 1.0),
            "[figure bar] {size:?}: overlapping: {bar:?}"
        );
        let head = d.find("Open Layout in a separate window", None);
        let fig = *(d.app().c.fig_rects.values())
            .find(|r| r.top() > y && r.x_range().contains(bar[0].center().x))
            .expect("the figure");
        let share = fig.height() / (fig.bottom() - head.bottom());
        assert!(
            share >= 0.8,
            "[figure bar] {size:?}: {share} {fig:?} {head:?}"
        );
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        for l in ["Add to the system", "Auto update"] {
            let r = d.find(l, None);
            assert!(screen.contains_rect(r), "[figure bar] {size:?}: {l} {r:?}");
        }
    }
}

/// 表示の設定: 視野は条件の帯に従う → この図だけの視野を選ぶと帯を変えても変わらない → 「条件の帯に従う」で戻る。
/// 名前を消せて、「デフォルトに戻す」で元に戻る
#[test]
fn flow_display_settings() {
    use lensbench_engine::layout::Pick as Nums;
    let mut d = Drive::new("display settings", open(P5));
    let fields = |d: &Drive| d.app().c.layout_params().fields;
    let label = |d: &Drive, i: usize| format!("Field {i} {}", d.app().c.field_labels()[i - 1]);
    assert_eq!(fields(&d), None);
    let two = label(&d, 2);
    d.choose("Field", 0, &two);
    assert_eq!(fields(&d), Some(Nums::Present(vec![2])), "follows the bar");
    d.press("Display settings");
    d.press_in_row("1", "Follow the conditions bar");
    assert_eq!(fields(&d), Some(Nums::Present(vec![1])), "own fields");
    d.expect("Element names", "the settings closed after a click");
    d.press("Element names");
    assert!(!d.app().c.s.rays.show2.names);
    d.press("Display settings");
    assert!(!d.shown("Element names"), "the settings did not close");
    let one = label(&d, 1);
    d.choose("Field", 0, "All fields");
    d.choose("Field", 0, &one);
    d.choose("Field", 0, &two);
    assert_eq!(fields(&d), Some(Nums::Present(vec![1])), "own fields stay");
    d.press("Display settings");
    d.press("Reset to default");
    assert!(d.app().c.s.rays.is_default());
    assert_eq!(fields(&d), Some(Nums::Present(vec![2])), "follows again");
}

/// 表示の設定の「像面まで届く光線だけ」（初めは切）: 入れると 2D でも 3D でも途中で止まる光線が消え、本数が図に出る。
/// 切ると元に戻る
#[test]
fn flow_only_rays_that_reach_the_image() {
    const P19: &str = "examples/projects/P19_tube_cage.json";
    let mut d = Drive::new("whole rays", open(P19));
    let toggle = |d: &mut Drive| {
        d.press("Display settings");
        d.press("Only rays that reach the image");
        d.h.key_press(egui::Key::Escape);
        d.settle();
    };
    // 図の光線の数と、描いていない数
    let rays = |d: &Drive| {
        let fig = &d.app().c.d.layout_data.as_ref().expect("the figure").data;
        match &fig.d3 {
            Some(sc) => (sc.rays.len(), sc.hidden_rays),
            None => (fig.rays.len(), fig.hidden_rays),
        }
    };
    let said = |d: &Drive, n: usize| {
        let note = format!("Rays stopped on the way, not drawn: {n}");
        d.h.output()
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == note.as_str()))
    };
    for plane in ["YZ", "3D"] {
        d.press(plane);
        d.settle();
        let all = rays(&d);
        assert_eq!(all.1, 0, "[whole rays] {plane}");
        toggle(&mut d);
        let (n, hidden) = rays(&d);
        assert!(
            hidden > 0 && n < all.0,
            "[whole rays] {plane}: {n} {hidden}"
        );
        assert!(said(&d, hidden), "[whole rays] {plane}: no note");
        toggle(&mut d);
        assert_eq!(rays(&d), all, "[whole rays] {plane}");
        assert!(!said(&d, hidden), "[whole rays] {plane}: the note stays");
    }
}

/// 表示の設定の「光軸の上の点」（初めは切）: 入れると焦点・主点・節点・瞳などの名前か、図の外の断りが出て、図は頼み直さない。印を
/// 指すと位置が出る。切ると消える
#[test]
fn flow_points_on_the_axis() {
    let mut d = Drive::new("axis points", open(P5));
    let texts = |d: &Drive| -> Vec<(egui::Pos2, String)> {
        let out = d.h.output().shapes.iter();
        out.filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some((t.pos, t.galley.text().to_string())),
            _ => None,
        })
        .collect()
    };
    let toggle = |d: &mut Drive| {
        d.press("Display settings");
        for (name, _) in lensbench_gui_model::show2::POINTS {
            d.press(name);
        }
        d.h.key_press(egui::Key::Escape);
        d.settle();
    };
    let plain = texts(&d);
    let names = [
        "F",
        "F′",
        "H",
        "H′",
        "N",
        "N′",
        "Entrance pupil",
        "Exit pupil",
    ];
    let has = |t: &str, name: &str| {
        let rest = t.split_once(": ").map_or(t, |x| x.1);
        (rest.split(", ")).any(|w| w == name || w.starts_with(&format!("{name} ")))
    };
    let fig = |d: &Drive| (d.app().c.d.layout_data.as_ref()).map(|l| l.data.points.as_ptr());
    let was = fig(&d);
    toggle(&mut d);
    assert_eq!(fig(&d), was, "[axis points] the figure was asked again");
    let on = texts(&d);
    for name in names {
        let shown = on.iter().filter(|t| !plain.contains(t));
        assert!(
            shown.into_iter().any(|t| has(&t.1, name)),
            "[axis points] {name}: {on:?}"
        );
    }
    // 名前を指すと、位置の説明
    let (at, _) =
        (on.iter().find(|t| t.1.split(", ").any(|w| w == "F′"))).expect("F′ in the figure");
    d.h.hover_at(*at + egui::vec2(2.0, 4.0));
    d.h.run_steps(2);
    let tip = |d: &Drive| {
        texts(d)
            .iter()
            .any(|t| t.1.starts_with("F′ ") && t.1.contains("mm from the image surface"))
    };
    assert!(tip(&d), "[axis points] {:?}", texts(&d));
    toggle(&mut d);
    let off = texts(&d);
    assert!(
        !off.iter()
            .any(|t| has(&t.1, "F′") || has(&t.1, "Exit pupil")),
        "[axis points] {off:?}"
    );
}

/// 書き出しの窓: 「…」→ 窓 → 形式を選ぶ → 保存先 → ファイルができ、窓は閉じる
#[test]
fn flow_export_layout() {
    let mut d = Drive::new("export layout", open(P5));
    d.figure_more("Export the layout…");
    let dir = std::env::temp_dir().join(format!("lb-flow-export-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, ext, head) in [
        ("DXF (2D)", "dxf", "0"),
        ("STEP (3D)", "step", "ISO-10303-21"),
    ] {
        if !d.shown(name) {
            d.figure_more("Export the layout…");
        }
        d.press(name);
        let out = dir.join(format!("fig.{ext}"));
        crate::files::answer_next(Some(out.clone()));
        d.press_near("Export…", "Export the layout");
        d.settle();
        let text = std::fs::read_to_string(&out)
            .unwrap_or_else(|e| panic!("[export layout] {e}; {}", d.app().test_state()));
        assert!(
            text.trim_start().starts_with(head),
            "[export layout] {name}"
        );
        assert!(!d.shown(name), "[export layout] the window did not close");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// 動きのある文書だけ、レイアウトを動きに沿った GIF と連番の PNG に書ける
#[test]
fn flow_export_movie() {
    let mut d = Drive::new("export movie", open(P5));
    d.figure_more("Export the layout…");
    assert!(d.shown("DXF (2D)") && !d.shown("GIF (2D)"));
    // 計算の側は 1 つの画面が占めるので、先に捨てる
    drop(d);
    let mut d = super::motion::zoom("export movie");
    let dir = std::env::temp_dir().join(format!("lb-flow-movie-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let e = &mut d.h.state_mut().c.s.export;
        (e.width, e.frames) = (300, 3);
    }
    for (name, ext) in [("GIF (2D)", "gif"), ("PNG (2D)", "png")] {
        d.figure_more("Export the layout…");
        d.press(name);
        if ext == "png" {
            d.press("Numbered images along a motion");
            d.press("Transparent");
        } else {
            assert!(!d.shown("Transparent"), "a GIF is always white");
        }
        assert!(d.shown("Number of frames"), "[export movie] {name}");
        crate::files::answer_next(Some(dir.join(format!("fig.{ext}"))));
        d.press_near("Export…", "Export the layout");
        d.settle();
    }
    let mut files: Vec<_> = (std::fs::read_dir(&dir).unwrap())
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    let want = ["fig.gif", "fig_001.png", "fig_002.png", "fig_003.png"];
    assert_eq!(files, want, "{}", d.app().test_state());
    // PNG の頭の 25 バイト目は色の種類（6 が RGBA）
    let png = std::fs::read(dir.join("fig_002.png")).unwrap();
    assert_eq!(png[25], 6, "the numbered images are transparent");
    let _ = std::fs::remove_dir_all(dir);
}

/// 前の連番の画像がある所へ書き出すと、数を示して聞く。やめれば 1 枚も書かず、別の名前なら前の画像は残り、上書きなら置き換わる
#[test]
fn flow_export_movie_asks_before_overwriting() {
    let mut d = super::motion::zoom("export over images");
    let dir = std::env::temp_dir().join(format!("lb-flow-frames-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let old = |k: usize| dir.join(format!("fig_00{k}.png"));
    // 選ぶ名前 fig.png は無いので、保存の窓は聞かない
    (2..=4).for_each(|k| std::fs::write(old(k), "old").unwrap());
    {
        let e = &mut d.h.state_mut().c.s.export;
        (e.width, e.frames, e.series) = (300, 3, true);
    }
    let count = || std::fs::read_dir(&dir).unwrap().count();
    let kept = |k| std::fs::read(old(k)).unwrap() == b"old";
    let export = |d: &mut Drive| {
        d.figure_more("Export the layout…");
        d.press("PNG (2D)");
        crate::files::answer_next(Some(dir.join("fig.png")));
        d.press_near("Export…", "Export the layout");
        d.settle();
        let says = "2 of the images to be written already exist in the folder, starting with fig_002.png. Overwriting replaces them";
        d.expect("Overwrite", "asks before overwriting");
        let told = by().predicate(move |n| n.value().is_some_and(|v| v == says));
        assert!(d.h.query_all(told).next().is_some());
    };
    export(&mut d);
    d.h.key_press(egui::Key::Escape);
    d.settle();
    assert!(d.app().c.d.status.text.contains("Not exported"));
    assert!(count() == 3 && (2..=4).all(kept));
    export(&mut d);
    crate::files::answer_next(Some(dir.join("new.png")));
    d.press("Save As…");
    d.settle();
    assert!(
        count() == 6 && (2..=4).all(kept),
        "{}",
        d.app().test_state()
    );
    export(&mut d);
    d.press("Overwrite");
    d.settle();
    // 4 枚目は、書く 3 枚に入らない
    assert!(count() == 7 && !kept(2) && !kept(3) && kept(4));
    let _ = std::fs::remove_dir_all(dir);
}

/// 「機構部品を詳しい形で」を入れて書き出すと、STEP を取っていない部品の名前が下の行に出る。入れなければ出ない
#[test]
fn flow_export_names_simple_parts() {
    let mut d = Drive::new(
        "export simple parts",
        open("examples/projects/P19_tube_cage.json"),
    );
    let dir = std::env::temp_dir().join(format!("lb-flow-simple-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for detail in [false, true] {
        d.h.state_mut().c.s.rays.mech_detail = detail;
        d.figure_more("Export the layout…");
        d.press("STEP (3D)");
        crate::files::answer_next(Some(dir.join("a.step")));
        d.press_near("Export…", "Export the layout");
        d.settle();
        let t = d.app().c.d.status.text.clone();
        assert!(t.contains("a.step"), "[export simple parts] {t}");
        assert_eq!(
            t.contains("simple outline") && t.contains("tube"),
            detail,
            "[export simple parts] {t}"
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// 木の「＋」: 選んだ要素の後ろに入り、足した物が選ばれる。光束・光源も足せて、右の設定にその欄が出る
#[test]
fn flow_add_from_tree() {
    let mut d = Drive::new("add from tree", open(P5));
    let was = d.view_ids();
    d.press_row(&was[0]);
    d.add_thing("Plate");
    let now = d.view_ids();
    assert_eq!(now.len(), was.len() + 1, "[add from tree] {now:?}");
    assert_eq!((&now[0], &now[2..]), (&was[0], &was[1..]), "{now:?}");
    assert_eq!(d.app().c.d.p.combo_view.sel(), Some(1), "not selected");
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert_eq!(d.view_ids(), was, "[add from tree] undo");
    d.add_thing("Light source");
    let t = d.app().c.d.doc.truth_ref();
    assert_eq!(t.sources.len(), 1);
    let name = t.sources[0].id.clone();
    assert_eq!(d.app().c.d.p.sel.pick(), &Pick::Source(name));
    // ファイルの取り込み
    let file = root().join("examples/projects/P5_triplet_blocks.json");
    crate::files::answer_next(Some(file));
    d.press("Add to the system");
    d.press_where(".zmx lens…", |l| {
        l.starts_with(".zmx") && l.ends_with('…')
    });
    d.settle();
    assert_eq!(d.view_ids().len(), was.len() + 1, "{:?}", d.view_ids());
}

/// 群: 木で群を選ぶ → 図で群の要素を引きずると群の移動になり、Ctrl+Z 1 回で戻る
#[test]
fn flow_group_drag() {
    let mut d = Drive::new("group drag", open(P17));
    let set = |d: &Drive| serde_json::to_value(d.app().c.d.doc.truth_ref()).unwrap();
    let was = set(&d);
    d.press_row("G2");
    let k = d.app().c.d.p.combo_view.group[0];
    let from = d.app().c.d.p.combo_view.mid(k).expect("drawn");
    d.drag(from, from + egui::vec2(24.0, 0.0));
    let now = set(&d);
    assert_ne!(now, was, "[group drag] {}", d.app().test_state());
    assert_eq!(
        d.app().c.d.p.sel.group(),
        Some("G2"),
        "the group is not selected any more"
    );
    // 変わったのは群の移動だけ
    let shift = |v: &Value| -> Option<f64> {
        let b = v["blocks"].as_array()?.iter().find(|b| b["id"] == "G2")?;
        b["shift"].as_f64()
    };
    assert!(shift(&now).is_some_and(|x| x > 0.0), "{:?}", shift(&now));
    assert_eq!(
        now["blocks"].as_array().map(Vec::len),
        was["blocks"].as_array().map(Vec::len)
    );
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert_eq!(set(&d), was, "[group drag] one undo does not bring it back");
}

/// 像面を近軸の焦点へ: 最後の間隔を変える → 右の設定のボタン・「編集」のメニューのどちらでも焦点に戻る
#[test]
fn flow_image_at_paraxial_focus() {
    use lensbench_docedit::selection::Gap;
    let mut d = Drive::new("paraxial focus", open(P5));
    let last = d.view_ids().last().cloned().unwrap();
    // 寸法は字として出ていないので、選ぶのだけは直に
    let gap_sel = Msg::Pick(Pick::Gap(Gap::After(last)));
    d.h.state_mut().update(gap_sel);
    d.settle();
    let gap = |d: &Drive| {
        let v = d.app().c.d.doc.view();
        v.air(v.len() - 1).unwrap()
    };
    d.press("Image at paraxial focus");
    let focus = gap(&d);
    let id = "Gap";
    d.type_into(id, 0, "10");
    assert!((gap(&d) - 10.0).abs() < 1e-9 && (focus - 10.0).abs() > 1.0);
    d.press("Image at paraxial focus");
    assert!((gap(&d) - focus).abs() < 1e-6, "{} {focus}", gap(&d));
    d.type_into(id, 0, "10");
    d.menu(&["System", "Image at paraxial focus"]);
    assert!((gap(&d) - focus).abs() < 1e-6, "{} {focus}", gap(&d));
}

/// 波長を変えて像面が近軸の焦点から離れたら、波長の欄の下にその距離とボタンが出て、押せば合って消える
#[test]
fn flow_the_wavelengths_move_the_focus() {
    let mut d = Drive::new("defocus by wavelength", open(P5));
    d.menu(&["System", "Image at paraxial focus"]);
    d.h.state_mut().update(Msg::SystemSettings);
    d.settle();
    d.press("Go to Wavelengths");
    let said = |d: &Drive| {
        d.texts()
            .iter()
            .any(|t| t.starts_with("The paraxial focus is"))
    };
    assert!(!said(&d), "{:?}", d.texts());
    let i = d.app().c.d.doc.truth_ref().primary - 1;
    d.press(&format!("Row {} Wavelengths [µm]", i + 1));
    d.type_cell("1.55");
    d.settle_rest();
    assert!(said(&d), "{:?}", d.texts());
    d.press("Image at paraxial focus");
    assert!(!said(&d), "{:?}", d.texts());
}

/// 物体を無限遠に変えて視野の種類を角度にすると、0.5 mm の物体高は 0.5° にならず、同じ主光線の角度になって、そう書く
#[test]
fn flow_the_field_type_converts_the_values() {
    let mut d = Drive::new(
        "field type",
        open("examples/projects/P16_twyman_green.json"),
    );
    let said =
        |d: &Drive| (d.texts().iter()).any(|t| t.contains("The field values were converted"));
    let y = |d: &Drive| d.app().c.d.doc.truth_ref().fields.points[1][1];
    d.settle_rest();
    let h = &d.app().c.d.sys.info.as_ref().unwrap()["heights_per_slope"];
    let want = (0.5 / h["object"].as_f64().unwrap()).atan().to_degrees();
    d.h.state_mut().update(Msg::SystemSettings);
    d.settle();
    d.press("Go to Fields");
    d.press("Infinity");
    d.settle_rest();
    assert!(!said(&d));
    assert_eq!(y(&d), 0.5);
    d.choose("Field type", 0, "Angle");
    d.settle_rest();
    assert!((y(&d) - want).abs() < 1e-5 * want.abs(), "{} {want}", y(&d));
    assert!(said(&d), "{:?}", d.texts());
    // 1 段で元に戻り、文も消える
    d.h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    d.settle_rest();
    assert_eq!(y(&d), 0.5);
    assert!(!said(&d));
}

/// 角度を実像高に変えると、組んである系の実光線の主光線の像高になり（近軸の倍率の値ではない）、角度に戻すと元の数に戻る
#[test]
fn flow_the_real_image_height_follows_the_real_chief_ray() {
    let mut d = Drive::new("real image height", open(P5));
    d.settle_rest();
    let pts = |d: &Drive| d.app().c.d.doc.truth_ref().fields.points.clone();
    let first = pts(&d);
    let row = d.app().c.d.sys.info.as_ref().unwrap()["field_values"].clone();
    d.h.state_mut().update(Msg::SystemSettings);
    d.settle();
    d.press("Go to Fields");
    d.choose("Field type", 0, "Real image height");
    d.settle_rest();
    let now = pts(&d);
    let mut apart = false;
    for (i, p) in now.iter().enumerate() {
        let of = |k: &str| row[i][k][1].as_f64().unwrap();
        let (real, parax) = (of("real_image_height"), of("paraxial_image_height"));
        assert!((p[1] - real).abs() <= 1e-5 * real.abs(), "{p:?} {real}");
        apart |= (p[1] - parax).abs() > 1e-4 * parax.abs();
    }
    assert!(apart, "{now:?} {row}");
    assert!(d.app().c.d.sys.info.is_some());
    d.choose("Field type", 0, "Angle");
    d.settle_rest();
    assert_eq!(pts(&d), first);
}

/// 射影方式の一覧を開くと、送らなくても一番下の候補まで見える（窓 1600×860 と 1366×768）。行の高さは
/// Windows の日本語のフォントに合わせる（試験のフォントの行は低く、一覧の高さが 200 でも 7 つ入る）
#[test]
fn flow_every_projection_is_in_the_open_list() {
    let mut d = Drive::quiet("projection list", open(P5));
    d.h.state_mut().update(Msg::SystemSettings);
    d.settle();
    d.press("Go to Fields");
    d.h.ctx.all_styles_mut(|s| s.spacing.interact_size.y = 27.0);
    for size in [egui::vec2(1600.0, 860.0), egui::vec2(1366.0, 768.0)] {
        d.h.set_size(size);
        d.settle();
        let at = d.find("Projection", Some(egui::accesskit::Role::ComboBox));
        d.click_at(at.center());
        // 一覧の浮いた層がその候補を覆っているか（隠れた候補の位置は、下の層になる）
        let layer = |name: &str| {
            let v = d.rects(&named(name, None));
            assert_eq!(v.len(), 1, "{name}: {v:?}");
            let lay =
                d.h.ctx
                    .layer_id_at(v[0].center_bottom() - egui::vec2(0.0, 2.0));
            lay.unwrap_or_else(|| panic!("{name} is outside the window"))
        };
        let first = layer("f θ (equidistant)");
        assert_eq!(first.order, egui::Order::Foreground);
        assert_eq!(layer("Table"), first, "{size}: the last choice is hidden");
        d.h.key_press(egui::Key::Escape);
        d.settle();
    }
}

/// 射影方式を変えると、近軸像高の視野は同じ主光線の像高に換算されてそう書き、歪曲の図は新しい方式の歪曲になる。元に戻す
/// 1 段で方式も値も戻る
#[test]
fn flow_the_projection_converts_the_fields_and_the_distortion() {
    use lensbench_core::projection::Projection;
    let mut d = Drive::new("projection", open(P5));
    d.settle_rest();
    d.h.state_mut().update(Msg::SystemSettings);
    d.settle();
    d.press("Go to Fields");
    d.choose("Field type", 0, "Paraxial image height");
    d.settle_rest();
    let y = |d: &Drive| {
        let l = d.app().c.d.doc.truth_ref().fields.points.clone();
        l.iter().map(|p| p[1]).fold(0.0, f64::max)
    };
    let info = |d: &Drive| d.app().c.d.sys.info.clone().unwrap();
    let angles = |d: &Drive| -> Vec<f64> {
        let v = info(d)["field_values"].as_array().unwrap().clone();
        v.iter().map(|v| v["angle"][1].as_f64().unwrap()).collect()
    };
    // 像高で書いた視野には、画角も出す
    let told = |d: &Drive| d.texts().into_iter().find(|t| t.contains("Field angles: "));
    assert!(
        told(&d).is_some_and(|t| t.contains("0°, ")),
        "{:?}",
        d.texts()
    );
    let (h, chief) = (y(&d), angles(&d));
    let f = info(&d)["heights_per_slope"]["image"].as_f64().unwrap();
    d.choose("Projection", 0, "f θ (equidistant)");
    d.settle_rest();
    let said =
        |d: &Drive| (d.texts().iter()).any(|t| t.contains("The field values were converted"));
    assert!(said(&d), "{:?}", d.texts());
    assert_eq!(d.app().c.d.doc.truth_ref().projection, Projection::Theta);
    let want = f.abs() * (h / f.abs()).atan();
    assert!((y(&d) - want).abs() < 1e-5 * want, "{} {want}", y(&d));
    assert_eq!(info(&d)["projection"], "theta");
    for (a, b) in angles(&d).iter().zip(&chief) {
        assert!((a - b).abs() < 1e-4, "{a} {b}");
    }
    // 種類の名前にも方式が付く
    let kinds = by().predicate(|n| {
        n.role() == Role::ComboBox && n.value().as_deref() == Some("Ideal image height (f θ)")
    });
    assert!(d.h.query_all(kinds).next().is_some(), "{:?}", d.texts());
    d.add_analysis("Field curvature / distortion");
    d.settle_rest();
    let kind = |d: &Drive| d.result("field-curvature").unwrap().1.unwrap()["projection"].clone();
    assert_eq!(kind(&d), "theta");
    d.h.state_mut().update(Msg::SystemSettings);
    d.settle();
    d.press("Go to Fields");
    d.choose("Projection", 0, "2f sin(θ/2) (equisolid angle)");
    d.settle_rest();
    assert_eq!(kind(&d), "equisolid");
    d.h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    d.settle_rest();
    assert_eq!(kind(&d), "theta");
    assert!((y(&d) - want).abs() < 1e-5 * want, "{} {want}", y(&d));
}

/// 自分の視野を持つ状態のある系で、基本を見て射影方式を変える: 基本の視野は換算し、状態の視野は基本と同じ値の点も
/// 書いてあるまま残して、状態の名前を出す
#[test]
fn flow_the_projection_leaves_the_fields_of_a_state() {
    let file = root().join("examples/projects/P6_states_focus_group.json");
    let text = std::fs::read_to_string(file).unwrap();
    // 部品のファイルは元のプロジェクトのフォルダから
    let refs = root()
        .join("tests/refs")
        .to_string_lossy()
        .replace('\\', "/");
    let text = text.replace("../../tests/refs", &refs);
    let mut p: Value = serde_json::from_str(&text).unwrap();
    let fields =
        |y: f64| json!({"type": "paraxial_image_height", "points": [[0, 0], [0, 20], [0, y]]});
    p["fields"] = fields(30.0);
    p["states"][0]["system"]["fields"] = fields(40.0);
    let file =
        std::env::temp_dir().join(format!("lb_projection_states_{}.json", std::process::id()));
    std::fs::write(&file, p.to_string()).unwrap();
    let mut d = Drive::new("projection and states", open(file.to_str().unwrap()));
    d.settle_rest();
    std::fs::remove_file(&file).unwrap();
    d.h.state_mut().update(Msg::SystemSettings);
    d.settle();
    d.press("Go to Fields");
    let before = d.app().c.d.doc.truth_ref().clone();
    d.choose("Projection", 0, "f θ (equidistant)");
    d.settle_rest();
    let now = d.app().c.d.doc.truth_ref().clone();
    assert!(now.fields.points[1][1] < 20.0, "{:?}", now.fields);
    assert_eq!(now.states[0].system, before.states[0].system);
    let said = |t: &String| t.contains("(far)");
    assert!(d.texts().iter().any(said), "{:?}", d.texts());
}

/// 最後の要素の後ろに足すと像面が近軸の焦点へ動き、足す前の間隔と一緒に下の行で知らせる
#[test]
fn flow_adding_at_the_end_tells_the_moved_image() {
    let mut d = Drive::new("added at the end", open(P5));
    let n = d.view_ids().len();
    let v = d.app().c.d.doc.view();
    let before = v.air(n - 1).unwrap();
    let pick = lensbench_docedit::elem::Block::new(lensbench_docedit::elem::ElemKind::Lens);
    let place = lensbench_docedit::selection::Place::End;
    let (edits, refocus) = lensbench_docedit::fig_edit::add_edits(&v, place, pick, 5.0, false);
    assert!(refocus);
    d.h.state_mut()
        .c
        .apply_cat(lensbench_gui_model::catalog::CatEdit::Fig { edits, refocus });
    d.settle();
    let now = d.app().c.d.doc.view().air(n).unwrap();
    let (why, error) = d.last_status();
    let mm = |t: f64| lensbench_core::text::fmt_num((t * 1e4).round() / 1e4);
    let told = [mm(now), mm(before)]
        .iter()
        .all(|x| why.contains(x.as_str()));
    assert!(!error && told, "{why}: {before} {now}");
}

/// 状態 tele を見たまま最後に足すと、足した要素の前の間隔は全部の状態で 5 mm、像面までの間隔はどの状態でも同じ分だけ動く。
/// 元に戻すは 1 段
#[test]
fn flow_adding_at_the_end_in_a_state_changes_every_state() {
    let mut d = Drive::new("added at the end in a state", open(P17));
    d.choose("State", 0, "tele");
    let n = d.view_ids().len();
    let gaps = |d: &Drive| -> Vec<Vec<f64>> {
        let p = d.app().c.d.doc.truth_ref();
        let at = |s: &str| {
            let q = p.with_state(s).unwrap();
            let rows = lensbench_docedit::doc_view::DocView::build(&q, None, &Default::default());
            (0..rows.len()).filter_map(|k| rows.air(k)).collect()
        };
        ["wide", "mid", "tele"].map(at).to_vec()
    };
    let before = gaps(&d);
    let v = d.app().c.d.doc.view();
    let steps = d.app().c.undo_list(true).len();
    let pick = lensbench_docedit::elem::Block::new(lensbench_docedit::elem::ElemKind::Lens);
    let place = lensbench_docedit::selection::Place::End;
    let (edits, refocus) = lensbench_docedit::fig_edit::add_edits(&v, place, pick, 5.0, false);
    d.h.state_mut()
        .c
        .apply_cat(lensbench_gui_model::catalog::CatEdit::Fig { edits, refocus });
    d.settle();
    let now = gaps(&d);
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    let moved = now[2][n] - before[2][n - 1];
    for (was, now) in before.iter().zip(&now) {
        assert!(near(now[n - 1], 5.0), "{now:?}");
        assert!(near(now[n] - was[n - 1], moved), "{was:?} {now:?}");
    }
    assert!(!near(now[2][n], 5.0), "{now:?}");
    assert_eq!(d.app().c.undo_list(true).len(), steps + 1);
}

/// 像面を最小スポットへ: 近軸の焦点とは違う所へ動き、もう一度頼んでも動かず、メニューからも同じ所。元に戻す 1 段で戻る
#[test]
fn flow_image_at_smallest_spot() {
    use lensbench_docedit::selection::Gap;
    let mut d = Drive::new("smallest spot", open(P5));
    let last = d.view_ids().last().cloned().unwrap();
    d.h.state_mut()
        .update(Msg::Pick(Pick::Gap(Gap::After(last))));
    d.settle();
    let gap = |d: &Drive| {
        let v = d.app().c.d.doc.view();
        v.air(v.len() - 1).unwrap()
    };
    d.press("Image at paraxial focus");
    let paraxial = gap(&d);
    let steps = d.app().c.undo_list(true).len();
    d.press("Image at smallest spot");
    let best = gap(&d);
    assert!((best - paraxial).abs() > 1e-3, "{best} {paraxial}");
    assert_eq!(d.app().c.undo_list(true).len(), steps + 1);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert!((gap(&d) - paraxial).abs() < 1e-9, "{}", gap(&d));
    d.menu(&["System", "Image at smallest spot"]);
    assert!((gap(&d) - best).abs() < 1e-6, "{} {best}", gap(&d));
    d.press("Image at smallest spot");
    assert!((gap(&d) - best).abs() < 1e-4, "{} {best}", gap(&d));
}

/// 自動で更新: 切っても系は作り直し、結果のカードは「更新」か「計算」まで前の結果のまま古い印を付ける。入れると古い結果を
/// 計算し直し、「更新」は消える。カードの「自動」を切ったカードは、「更新」でも計算し直さない
#[test]
fn flow_auto_update() {
    let mut d = Drive::new("auto update", open(P5));
    d.add_analysis("Spot");
    d.add_analysis("RMS");
    // RMS のカードの「自動」は切っておく
    let mut ids = [0; 2];
    for p in d.h.state_mut().c.d.lay.areas.tabs_mut() {
        if let Kind::Analysis(a) = &mut p.kind {
            match a.cmd.as_str() {
                "spot" => ids[0] = p.id,
                "rms" => (ids[1], a.live) = (p.id, false),
                _ => {}
            }
        }
    }
    d.settle_rest();
    let old = "Result before the last change (press Compute or Update to compute it again)";
    // 「自動」を切ったカードは「更新」では計算し直さないので、「計算」だけを案内する
    let only = "Result before the last change (press Compute to compute it again)";
    let told = |d: &mut Drive| {
        d.go_to(crate::layout::Area::Results);
        d.texts().iter().any(|t| t == old || t == only)
    };
    let gens = |d: &Drive| ids.map(|id| d.app().c.d.results[&id].sys_gen);
    let now = |d: &Drive| d.app().c.d.sys_gen;
    assert!(!d.shown("Update") && !told(&mut d));
    d.press("Auto update");
    assert!(!d.app().c.s.auto_update && !told(&mut d));
    let id = d.view_ids()[0].clone();
    d.select_element(&id);
    let was = now(&d);
    d.type_into("Gap after", 0, "7");
    d.settle_rest();
    assert!(now(&d) > was, "[auto update] the system was not rebuilt");
    assert!(gens(&d).iter().all(|g| *g <= was), "[auto update] computed");
    assert!(told(&mut d), "[auto update] no mark");
    d.press("Update");
    d.settle_rest();
    let g = gens(&d);
    assert!(g[0] == now(&d) && g[1] <= was, "[update] {g:?}");
    let rms = |d: &Drive| d.app().c.d.results[&ids[1]].sys_gen;
    // 「計算（F5）」は変えた後の値で計算する（前は変える前の系のまま計算し、断りも出なかった）
    d.type_into("Gap after", 0, "9");
    d.settle_rest();
    assert!(gens(&d)[0] < now(&d) && told(&mut d));
    d.key(egui::Key::F5);
    d.settle_rest();
    assert_eq!(gens(&d)[0], now(&d), "[compute] an old system");
    assert!(!told(&mut d));
    // 組み直しを待つ間に頼んだ計算（カードの「計算」と F5）は、組んだ後の系の結果になる
    for (card, t) in [(true, "10"), (false, "11")] {
        d.h.state_mut().c.d.hold_build = true;
        let was = now(&d);
        d.type_into("Gap after", 0, t);
        if card {
            d.h.state_mut().c.msgs.push(Msg::Analyze(ids[0]));
            d.settle();
        } else {
            d.key(egui::Key::F5);
        }
        assert!(now(&d) == was && d.app().c.d.runs_when_built(ids[0]));
        d.h.state_mut().c.d.hold_build = false;
        d.settle_rest();
        assert!(now(&d) > was);
        assert_eq!(gens(&d)[0], now(&d), "[compute] card {card}");
        // カードの「計算」では、ほかのカードは古いまま
        assert!(ids.iter().all(|id| !d.app().c.d.runs_when_built(*id)) && told(&mut d) == card);
    }
    let was = rms(&d);
    d.type_into("Gap after", 0, "8");
    d.settle_rest();
    assert!(gens(&d)[0] < now(&d));
    d.press("Auto update");
    d.settle_rest();
    let g = gens(&d);
    assert!(g[0] == now(&d) && g[1] <= was, "[auto update] {g:?}");
    d.go_to(crate::layout::Area::Results);
    let t = d.texts();
    assert!(t.iter().any(|t| t == only) && !t.iter().any(|t| t == old));
    assert!(d.app().c.s.auto_update && !d.shown("Update"));
}

/// 時間のかかる解析のカードは、値を変えてから計算し直すまでの間、前の結果を薄くする。すぐ返る解析は薄くしない
#[test]
fn flow_a_slow_card_fades_while_it_waits() {
    let mut d = Drive::new("slow card", open(P5));
    d.add_analysis("RMS");
    d.settle_rest();
    let (id, cfg) = {
        let all = d.app().analyses();
        all.into_iter().find(|a| a.1.cmd == "rms").unwrap()
    };
    let first = d.view_ids()[0].clone();
    d.select_element(&first);
    for (ms, gap, fades) in [(2000.0, "7", true), (1.0, "9", false)] {
        let c = &mut d.h.state_mut().c;
        c.d.results.get_mut(&id).unwrap().ms = ms;
        assert!(!c.awaits(id, &cfg));
        c.d.hold_build = true;
        d.type_into("Gap after", 0, gap);
        assert_eq!(d.app().c.awaits(id, &cfg), fades, "{ms} ms");
        d.h.state_mut().c.d.hold_build = false;
        d.settle_rest();
        let c = &d.app().c;
        assert_eq!(c.d.results[&id].sys_gen, c.d.sys_gen);
    }
}

/// 視野の数の違う状態・重ねる状態・視野を減らす編集でも、図は今の系を描く（帯の視野がその系に無ければ全視野。前は要求が
/// 黙って失敗し、前の系の図が残った）
#[test]
fn flow_figure_follows_systems_with_fewer_fields() {
    let r = root();
    let mut v: Value =
        serde_json::from_str(&std::fs::read_to_string(r.join(P17)).unwrap()).unwrap();
    v["states"].as_array_mut().unwrap().push(json!({
        "name": "one",
        "set": { "G2": { "shift": 5 } },
        "system": { "fields": { "type": "angle", "points": [[0, 0]] } },
    }));
    let f = std::env::temp_dir().join(format!("lb-flow-few-fields-{}.json", std::process::id()));
    std::fs::write(&f, v.to_string()).unwrap();
    let mut d = Drive::new("fewer fields", open(&f.display().to_string()));
    let _ = std::fs::remove_file(&f);
    // 図に描いた（構成, 視野）の組と、面の頂点
    let drawn = |d: &Drive| {
        let v = d.app().c.d.layout_data.as_ref().expect("a figure").json();
        let rays: std::collections::BTreeSet<(u64, u64)> = (v["rays"].as_array().unwrap().iter())
            .map(|r| (r["cfg"].as_u64().unwrap_or(0), r["field"].as_u64().unwrap()))
            .collect();
        (rays, v["surfaces"].clone())
    };
    let (all, base) = drawn(&d);
    assert_eq!(all.len(), 3, "[fewer fields] {all:?}");
    let first = *all.first().unwrap();
    let two = format!("Field 2 {}", d.app().c.field_labels()[1]);
    d.choose("Field", 0, &two);
    let (second, _) = drawn(&d);
    assert!(second.len() == 1 && !second.contains(&first), "{second:?}");
    d.choose("State", 0, "one");
    let (one, moved) = drawn(&d);
    assert_eq!(one, [first].into(), "[fewer fields] the state is not drawn");
    assert_ne!(moved, base, "[fewer fields] the group did not move");
    d.choose("State", 0, "Base");
    assert_eq!(
        drawn(&d),
        (second.clone(), base.clone()),
        "[fewer fields] back to the base"
    );
    // 重ねる: 今の系（基本）は視野 2、状態は自分の 1 つの視野
    d.press("Display settings");
    d.press_role("one", Role::CheckBox);
    d.press_role("wide", Role::CheckBox);
    let (over, _) = drawn(&d);
    let n = |c: u64| over.iter().filter(|x| x.0 == c).count();
    assert_eq!(
        (n(0), n(1), n(2), over.len()),
        (1, 1, 1, 3),
        "[fewer fields] overlay: {over:?}"
    );
    d.press_role("one", Role::CheckBox);
    d.press_role("wide", Role::CheckBox);
    d.press("Display settings");
    assert_eq!(drawn(&d).0, second);
    // 視野を 1 つに減らす
    d.h.state_mut().c.d.doc.edit_truth(|p| {
        let mut f = serde_json::to_value(&p.fields).unwrap();
        f["points"].as_array_mut().unwrap().truncate(1);
        p.fields = serde_json::from_value(f).unwrap();
    });
    d.settle();
    assert_eq!(
        drawn(&d).0,
        [first].into(),
        "[fewer fields] after removing fields"
    );
}

/// 重ねる状態の「すべて」: 全部の状態が重なり、状態を足す・消すと図も付いて変わる（2D と 3D）。1 つ外すと残りだけ
#[test]
fn flow_overlay_all_states() {
    let mut d = Drive::new("overlay all", open(P17));
    let drawn = |d: &Drive| -> Vec<String> {
        let v = d.app().c.d.layout_data.as_ref().expect("a figure").json();
        (v["configs"].as_array().into_iter().flatten())
            .map(|x| x.as_str().unwrap_or_default().to_string())
            .collect()
    };
    let names = |d: &Drive| -> Vec<String> {
        let p = d.app().c.d.doc.truth_ref();
        p.states.iter().map(|s| s.name.clone()).collect()
    };
    let (alone, was) = (drawn(&d), names(&d));
    assert!(alone.len() <= 1 && was.len() == 3, "{alone:?} {was:?}");
    d.press("Display settings");
    d.press_role("All", Role::CheckBox);
    d.press("Display settings");
    assert_eq!(drawn(&d), was, "[overlay all]");
    let set = |d: &mut Drive, n: usize| {
        d.h.state_mut().c.d.doc.edit_truth(|p| {
            let first = p.states[0].clone();
            p.states.truncate(n);
            while p.states.len() < n {
                let mut s = first.clone();
                s.name = format!("extra{}", p.states.len());
                p.states.push(s);
            }
        });
        d.settle();
    };
    set(&mut d, 16);
    assert_eq!(drawn(&d).len(), 16);
    assert_eq!(drawn(&d), names(&d), "[overlay all] added states");
    d.press("3D");
    assert_eq!(drawn(&d).len(), 16, "[overlay all] 3D");
    set(&mut d, 2);
    assert_eq!(drawn(&d), was[..2], "[overlay all] removed states");
    d.press("YZ");
    // 重ねられる状態が無くなれば今の系だけ。足せばまた重なる
    set(&mut d, 1);
    assert_eq!(drawn(&d), alone);
    set(&mut d, 3);
    assert_eq!(drawn(&d), names(&d));
    d.press("Display settings");
    d.press_role(&was[0], Role::CheckBox);
    // 1 つずつの選びでは、今見ている系も最初に描く
    let want: Vec<String> = (["Current system".to_string()].into_iter())
        .chain(names(&d)[1..].iter().cloned())
        .collect();
    assert_eq!(drawn(&d), want, "[overlay all] one off");
    // 保存して開き直しても、重ねる選びは残る
    let dir = std::env::temp_dir().join(format!("lb-flow-overlay-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("overlaid.json");
    let c = &mut d.h.state_mut().c;
    let v = doc_save::content(&c.d.doc.mark(), &c.panels_value(), c.board_file().0, None);
    std::fs::write(&file, v.to_string()).unwrap();
    d.h.state_mut().c.msgs.push(Msg::New);
    d.settle();
    assert!(!d.app().c.d.overlay.any(), "a new document starts plain");
    d.h.state_mut().c.msgs.push(Msg::OpenFile(file));
    d.open_as_is();
    assert_eq!(drawn(&d), want, "[overlay all] reopened");
    std::fs::remove_dir_all(&dir).ok();
}

/// 3D の図の要素のダブルクリックは、向きも倍率も変えずに、その要素の面をレンズデータの表で見せる。
/// 何も無い所のダブルクリックは全体表示に戻し、Backspace で前の表示に戻れる
#[test]
fn flow_double_click_in_3d_shows_the_surfaces() {
    double_click_in_3d(super::start_size());
}

/// 1 区画ずつの小さい画面でも同じ（直す前は、プロパティの区画を出すまで表に移らなかった）
#[test]
fn flow_double_click_in_3d_on_a_small_screen() {
    double_click_in_3d(egui::vec2(1097.0, 1234.0));
}

fn double_click_in_3d(size: egui::Vec2) {
    let mut d = Drive::quiet("3d double click", open(P5));
    d.h.set_size(size);
    d.h.run_steps(8);
    d.settle();
    d.press("3D");
    d.settle();
    let fig = |d: &Drive| {
        let v = d.rects(&(std::rc::Rc::new(|l: &str, _| l == "Layout figure (3D)") as Match));
        v[0]
    };
    let r = fig(&d);
    // 図の網が画面で占める範囲（向き・倍率・位置が変われば変わる）
    let drawn = |d: &Drive| {
        let mut b = egui::Rect::NOTHING;
        for c in &d.h.output().shapes {
            match &c.shape {
                egui::Shape::Mesh(m) if r.contains_rect(c.clip_rect) => b |= m.calc_bounds(),
                _ => {}
            }
        }
        b
    };
    // 表の区画の前に出ている表
    let table = |d: &Drive| {
        let a = &d.app().c.d.lay.areas;
        a.shown(lensbench_gui_base::frame::Area::Table)
            .map(|p| p.kind.clone())
    };
    // 図の上の、要素のある点（指の形のカーソルになる所）
    let find = |d: &mut Drive| {
        for i in 1..20 {
            let at = r.min + r.size() * egui::vec2(i as f32 / 20.0, 0.5);
            d.h.hover_at(at);
            d.h.run_steps(2);
            if d.h.output().platform_output.cursor_icon == egui::CursorIcon::PointingHand {
                return at;
            }
        }
        panic!("no element in the 3D figure");
    };
    let whole = drawn(&d);
    assert!(whole.is_positive(), "nothing is drawn");
    d.h.hover_at(r.center());
    d.key(egui::Key::Plus);
    let near = drawn(&d);
    assert!(near.width() > 1.1 * whole.width(), "{whole:?} {near:?}");
    // 別の表を前に出しておく
    d.h.state_mut().c.msgs.push(Msg::FocusKind(Kind::Notices));
    d.settle();
    assert_eq!(table(&d), Some(Kind::Notices));
    // 1 区画ずつの小さい画面では、注意の一覧が図の前に出ている
    d.go_to(lensbench_gui_base::frame::Area::Figure);
    d.settle();
    let at = find(&mut d);
    d.double_click_at(at);
    assert!(d.app().c.d.p.sel.elem().is_some(), "nothing is selected");
    assert_eq!(table(&d), Some(Kind::LensData));
    d.go_to(lensbench_gui_base::frame::Area::Figure);
    d.settle();
    let same = |a: egui::Rect, b: egui::Rect| {
        (a.min - b.min).length() < 0.5 && (a.max - b.max).length() < 0.5
    };
    assert!(same(drawn(&d), near), "the view moved: {:?}", drawn(&d));
    let empty = r.min + r.size() * egui::vec2(0.5, 0.06);
    d.double_click_at(empty);
    assert!(same(drawn(&d), whole), "not the whole: {:?}", drawn(&d));
    assert_eq!(d.app().c.d.p.sel.elem(), None);
    d.key(egui::Key::Backspace);
    assert!(same(drawn(&d), near), "not back: {:?}", drawn(&d));
}

/// 3D の操作の説明は図に重ねず、「?」に出す
#[test]
fn flow_turn_hint_is_in_the_help() {
    let mut d = Drive::new("turn hint", open(P5));
    d.go_to(lensbench_gui_base::frame::Area::Figure);
    d.press("3D");
    d.settle();
    let hint = |d: &Drive| {
        let mut seen = false;
        for c in &d.h.output().shapes {
            each_text(&c.shape, &mut |t| {
                seen |= t.galley.text().starts_with("Drag to rotate");
            });
        }
        seen
    };
    assert!(!hint(&d), "the hint is over the figure");
    d.press("How to use the layout");
    assert!(hint(&d), "no hint in the help");
}

/// 言語を替えると、済んだことの知らせ（「読み込み 完了」）は前の言語のまま残らない。誤りは残る
#[test]
fn flow_status_after_the_language() {
    use lensbench_gui_base::i18n::Lang;
    let mut d = Drive::new("language", open(P5));
    let to = |d: &mut Drive, l: Lang| {
        d.h.state_mut().update(Msg::Lang(l));
        d.app().c.d.status.text.clone()
    };
    let was = d.app().c.d.status.text.clone();
    let ja = to(&mut d, Lang::Ja);
    d.h.state_mut().c.fail("failed");
    let kept = to(&mut d, Lang::En);
    assert!(was.contains("done"), "{was}");
    assert_eq!((ja.as_str(), kept.as_str()), ("", "failed"));
}

/// 言語を替えると、構造の木の行の名前（システム・群など）も、文書を変えなくてもその言語になる
#[test]
fn flow_the_tree_follows_the_language() {
    use lensbench_gui_base::i18n::Lang;
    let mut d = Drive::new("tree language", open(P5));
    let mut first = |l: Lang| {
        d.h.state_mut().update(Msg::Lang(l));
        d.app().c.d.doc.tree().nodes[0].name.clone()
    };
    let names = [Lang::En, Lang::Ja, Lang::En].map(&mut first);
    assert_eq!(names, ["System", "システム", "System"]);
}

/// 状態を多く重ねても、名前の一覧は図の上の 2 行まで。入らない分は「ほか N」にまとめ、指すと全部の名前が出る
/// （2D・3D、広い窓と小さい窓で）
#[test]
fn flow_overlay_names_stay_in_the_strip() {
    let mut d = Drive::new("overlay names", open(P17));
    d.h.state_mut().c.d.doc.edit_truth(|p| {
        let first = p.states[0].clone();
        while p.states.len() < 16 {
            let mut s = first.clone();
            s.name = format!("position {}", p.states.len());
            p.states.push(s);
        }
    });
    d.settle();
    d.press("Display settings");
    d.press_role("All", Role::CheckBox);
    d.press("Display settings");
    let names: Vec<String> = {
        let p = d.app().c.d.doc.truth_ref();
        p.states.iter().map(|s| s.name.clone()).collect()
    };
    let last = format!("+{} more", 16);
    for size in [egui::vec2(1600.0, 1000.0), egui::vec2(1024.0, 600.0)] {
        d.h.set_size(size);
        d.h.run_steps(8);
        d.settle();
        for plane in ["YZ", "3D"] {
            d.go_to(lensbench_gui_base::frame::Area::Figure);
            d.press(plane);
            d.settle();
            let bar = d.find(plane, Some(Role::Button));
            let fig = *(d.app().c.fig_rects.values())
                .find(|r| r.top() > bar.center().y && r.x_range().contains(bar.center().x))
                .expect("the figure");
            // 図の中に出ている名前（と「ほか N」）の位置
            let shown = |d: &Drive| {
                let mut out: Vec<(String, egui::Rect)> = Vec::new();
                for c in &d.h.output().shapes {
                    each_text(&c.shape, &mut |t| {
                        let s = t.galley.text();
                        let r = egui::Rect::from_min_size(t.pos, t.galley.size());
                        let ours = names.iter().any(|n| n == s) || s.ends_with(" more");
                        if ours && fig.contains(r.center()) {
                            out.push((s.to_string(), r));
                        }
                    });
                }
                out
            };
            d.h.hover_at(fig.center());
            d.h.run_steps(2);
            let few = shown(&d);
            let why = format!("[overlay names] {size:?} {plane}: {few:?}");
            assert!(few.len() > 2, "{why}");
            assert!(few.iter().all(|t| t.1.bottom() < fig.top() + 42.0), "{why}");
            assert!(few.iter().all(|t| t.1.right() <= fig.right()), "{why}");
            let more = few.iter().find(|t| t.0.ends_with(" more"));
            assert!(more.is_some() || few.len() == 16, "{why}");
            assert!(more.is_none_or(|t| t.0 != last), "{why}");
            // 要素の名前・寸法・縮尺も一覧に重ならない
            for c in &d.h.output().shapes {
                each_text(&c.shape, &mut |t| {
                    let r = egui::Rect::from_min_size(t.pos, t.galley.size());
                    let other = fig.contains(r.center()) && few.iter().all(|f| f.1 != r);
                    let hit = few.iter().find(|f| f.1.intersects(r));
                    assert!(!other || hit.is_none(), "{} {hit:?} {why}", t.galley.text());
                });
            }
            d.h.hover_at(fig.left_top() + egui::vec2(30.0, 12.0));
            d.h.run_steps(2);
            assert_eq!(shown(&d).len(), 16, "[overlay names] {size:?} {plane}");
        }
    }
}

/// 有限の物体までの寸法: 図の数字を打つと物体までの距離が変わって図が描き直され、プロパティの欄でも変えられ、元に戻る。
/// 無限遠の物体では寸法が無い。遠い物体（物体の側を描かない図）は途中で切った線
#[test]
fn flow_object_distance_dimension() {
    use lensbench_docedit::selection::OBJECT_GAP;
    let mut d = Drive::new("object distance", open(P5));
    assert_eq!(d.app().c.d.doc.view().gap(OBJECT_GAP), None);
    d.h.state_mut()
        .c
        .d
        .doc
        .edit_truth(|p| p.object_distance = Some(400.0));
    let p = d.app().c.d.doc.project_now();
    d.h.state_mut().c.build_combo(p);
    d.settle();
    let dist = |d: &Drive| d.app().c.d.doc.truth_ref().object_distance;
    let gap = |d: &Drive| d.app().c.d.doc.view().gap(OBJECT_GAP);
    // 図の数字の場所
    let num = |d: &Drive, want: &str| {
        let fig = d.app().c.d.p.combo_view.fig_rect.unwrap();
        let hit = |s: &egui::epaint::ClippedShape| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == want => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        };
        let mut all = d.h.output().shapes.iter().filter_map(hit);
        all.find(|p| fig.contains(*p))
    };
    let (was, lead) = (dist(&d), gap(&d).unwrap() - 400.0);
    let shown = |t: f64| lensbench_core::text::fmt_num(t);
    let at = num(&d, &shown(400.0 + lead)).expect("the dimension of a far object");
    d.click_at(at);
    d.type_enter("33.1");
    d.settle();
    assert!((dist(&d).unwrap() + lead - 33.1).abs() < 1e-9);
    assert!(num(&d, "33.1").is_some(), "[object distance] not redrawn");
    d.type_into("Gap", 0, "50");
    assert!((gap(&d).unwrap() - 50.0).abs() < 1e-9);
    for _ in 0..2 {
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        d.settle();
    }
    assert_eq!(dist(&d), was);
}

impl Drive {
    /// メニューの項目 `item` を押してから数フレームの間に写された画像。`screen` なら画面の写し（赤一色）も届ける
    fn copy_image(&mut self, item: &str, screen: bool) -> Option<egui::ColorImage> {
        let pos = self.find(item, None).center();
        self.h.hover_at(pos);
        self.h.step();
        for k in 0..8 {
            if k < 2 {
                self.h.event(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: k == 0,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            if screen {
                let size = self.h.ctx.content_rect().size() * self.h.ctx.pixels_per_point();
                let size = [size.x.round() as usize, size.y.round() as usize];
                let img = egui::ColorImage::filled(size, egui::Color32::RED);
                lensbench_gui_kit::image_util::put_screenshot(&self.h.ctx, img.into());
            }
            self.h.step();
            for c in &self.h.output().platform_output.commands {
                if let egui::OutputCommand::CopyImage(i) = c {
                    return Some(egui::ColorImage::clone(i));
                }
            }
        }
        None
    }
}

/// 画像の背景: 初めは画面の写し。「透明」にすると、画面の写しを待たずに、図の大きさのまま透明な地に描いた画像になり、
/// 白の上に重ねると「白」の画像と同じ。「画面の色のまま」は暗いテーマの色。右クリックと「…」のどちらの写しにも、2D・3D の
/// どちらにも効き、選びは設定に残る
#[test]
fn flow_image_background() {
    use egui::Color32;
    let mut d = Drive::new("image background", open(P5));
    let fig = d.app().c.d.p.combo_view.fig_rect.unwrap();
    let ppp = d.h.ctx.pixels_per_point();
    let size = [fig.width(), fig.height()].map(|v| (v * ppp).round());
    // 何も無い所
    let empty = fig.left_bottom() + egui::vec2(fig.width() * 0.4, -12.0);
    let more = |d: &mut Drive, screen: bool| {
        d.press("More for the layout");
        let got = d.copy_image("Figure as image", screen);
        d.settle();
        got
    };
    let shot = more(&mut d, true).expect("the screen");
    assert!(shot.pixels().iter().all(|p| *p == Color32::RED));
    let choose = |d: &mut Drive, from: &str, to: &str| {
        d.press("More for the layout");
        d.press(&format!("Image background: {from}"));
        d.press(to);
        d.h.key_press(egui::Key::Escape);
        d.h.key_press(egui::Key::Escape);
        d.settle();
    };
    let clear = |i: &egui::ColorImage| i.pixels().iter().filter(|p| p.a() == 0).count();
    let near = |a: &egui::ColorImage, b: &egui::ColorImage| {
        (a.pixels().iter().zip(b.pixels())).all(|(a, b)| {
            let p = a.to_array().into_iter().zip(b.to_array());
            p.into_iter().all(|(a, b)| a.abs_diff(b) <= 1)
        })
    };
    let mut now = "As on screen";
    for plane in ["YZ", "3D"] {
        d.press(plane);
        d.settle();
        let mut got = Vec::new();
        for to in ["White", "Transparent", "Transparent, screen colors"] {
            choose(&mut d, now, to);
            now = to;
            let a = more(&mut d, false).unwrap_or_else(|| panic!("{plane} {to}"));
            assert_eq!(a.resolution().map(|v| v as f32), size, "{plane} {to}");
            d.right_click_at(empty);
            let b = d.copy_image("Copy image", false);
            d.settle();
            let b = b.unwrap_or_else(|| panic!("{plane} {to}: menu"));
            assert!(
                a.pixels() == b.pixels(),
                "{plane} {to}: the two copies differ"
            );
            got.push(a);
        }
        let [white, light, screen] = &got[..] else {
            unreachable!()
        };
        if let Ok(dir) = std::env::var("LB_TEST_IMAGES") {
            for (n, i) in ["white", "clear", "screen"].iter().zip(&got) {
                let b = lensbench_gui_kit::image_util::png_bytes(i).unwrap();
                std::fs::write(format!("{dir}/{plane}-{n}.png"), b).unwrap();
            }
        }
        assert!(white.pixels().iter().all(|p| p.a() == 255));
        assert_eq!(white.pixels()[0], Color32::WHITE);
        for i in [light, screen] {
            assert!(clear(i) * 3 > i.pixels().len(), "{plane}: {}", clear(i));
        }
        let mut over = light.clone();
        for p in over.pixels_mut() {
            *p = Color32::WHITE.blend(*p);
        }
        assert!(near(&over, white), "{plane}: not the same over white");
        assert!(!near(light, screen), "{plane}: the theme is not used");
        assert!(d.app().c.shot.is_none());
    }
    let kept = serde_json::to_string(&d.app().c.s).unwrap();
    let kept: crate::app::Settings = serde_json::from_str(&kept).unwrap();
    assert_eq!(kept.image_back.label(), now);
    // 画面のとおりへ戻すと、また画面の写し
    choose(&mut d, now, "As on screen");
    assert!(more(&mut d, true).is_some_and(|i| i.pixels()[0] == Color32::RED));
}

/// 書き出しの窓の背景: SVG・PNG にだけ出て、選んだ物が頼みに入る
#[test]
fn flow_export_background() {
    let mut d = Drive::new("export background", open(P5));
    d.figure_more("Export the layout…");
    d.press("DXF (2D)");
    assert!(!d.shown("Transparent"), "DXF has no background");
    d.press("PNG (2D)");
    d.press("Transparent");
    let s = &d.app().c.s.export;
    assert!(s.req(Default::default(), "a.png".into()).transparent);
    d.press("White");
    assert!(!d.app().c.s.export.transparent);
}
