//! 構造の木: 木で選ぶと図・表・右の設定が従い、図で選ぶと木が従う。群・状態・光束・機構部品・経路の外の要素、キーだけの操作

use super::*;
use crate::app::settings_ui::Shown;
use lensbench_docedit::elem::MechExt;
use lensbench_docedit::selection::Pick;

const P5: &str = "examples/projects/P5_triplet_blocks.json";
const P16: &str = "examples/projects/P16_twyman_green.json";
const P17: &str = "examples/projects/P17_zoom_three_groups.json";
const P19: &str = "examples/projects/P19_tube_cage.json";
const P20: &str = "examples/projects/P20_mach_zehnder.json";

/// 木の行 name（読み上げの名前の全部か、説明の前まで）
fn row(name: &str) -> Match {
    let (name, head) = (name.to_owned(), format!("{name} — "));
    std::rc::Rc::new(move |l: &str, r| {
        r == egui::accesskit::Role::TreeItem && (l == name || l.starts_with(&head))
    })
}

impl Drive {
    fn tree_row(&mut self, name: &str) -> egui::Rect {
        self.target(&format!("tree row {name:?}"), row(name), |v| {
            (!v.is_empty()).then_some(0)
        })
    }

    pub(super) fn press_row(&mut self, name: &str) {
        let r = self.tree_row(name);
        self.click_at(r.center());
        // 次に押す行がダブルクリックに数えられないよう間を空ける
        self.h.run_steps(8);
    }

    pub(super) fn open_row(&mut self, name: &str) {
        let p = self.tree_row(name).center();
        self.double_click_at(p);
    }

    /// 最初の機構部品を選ぶ
    pub(super) fn pick_first_part(&mut self) {
        let name = self.app().c.d.doc.truth_ref().mechanics[0].name.clone();
        self.press_row(&name);
    }

    fn row_shown(&self, name: &str) -> bool {
        !self.rects(&row(name)).is_empty()
    }

    fn elem(&self) -> Option<&str> {
        self.app().c.d.p.sel.elem()
    }

    /// 木の今の行の名前
    fn cursor(&self) -> Option<String> {
        let t = &self.app().c.d.p.tree;
        t.cursor().map(|k| t.tree().nodes[k].name.clone())
    }

    pub(super) fn key(&mut self, k: egui::Key) {
        self.h.key_press(k);
        self.settle();
    }
}

/// 木で要素を選ぶ → 図・表・右の設定がその要素に。図で選ぶ → 木の行が従う。ダブルクリックで表の面、システムの行で選択を外す
#[test]
fn flow_structure_selects_everywhere() {
    let mut d = Drive::quiet("structure", open(P5));
    let ids = d.app().c.d.doc.view().ids();
    let (a, b) = (ids[0].clone(), ids[1].clone());
    d.press_row(&b);
    assert_eq!(d.elem(), Some(b.as_str()));
    assert_eq!(d.app().c.d.p.combo_view.sel(), Some(1));
    assert_eq!(d.app().c.settings_shown(), Shown::Element);
    assert_eq!(d.app().c.d.p.ld.sel.as_deref(), Some(b.as_str()));
    d.select_element(&a);
    d.go_to(crate::layout::Area::Structure);
    assert_eq!(d.cursor().as_deref(), Some(a.as_str()));
    // キーだけで: 木の中の行を押した後は矢印で次の要素、Enter で表の面、Esc で外す
    d.press_row(&a);
    d.key(egui::Key::ArrowDown);
    assert_eq!(d.elem(), Some(b.as_str()));
    d.key(egui::Key::Escape);
    assert!(d.app().c.d.p.sel.is_empty());
    assert_eq!(d.cursor().as_deref(), Some(b.as_str()));
    // 見出しを閉じると要素の行が隠れ、図で選ぶと開く
    d.press("Collapse Elements");
    assert!(!d.row_shown(&a));
    d.select_element(&a);
    d.go_to(crate::layout::Area::Structure);
    assert!(d.row_shown(&a));
    d.press_row("System");
    assert!(d.app().c.d.p.sel.is_empty());
    assert_eq!(d.app().c.settings_shown(), Shown::System);
    // Delete で消すと木からも消える
    d.press_row(&b);
    d.key(egui::Key::Delete);
    assert!(!d.app().c.d.doc.view().ids().contains(&b));
    assert!(!d.row_shown(&b));
    // 消した後も近くの行から続けられる
    assert_eq!(d.cursor().as_deref(), Some(ids[2].as_str()));
}

/// 「面を見る」の要素の行へ、ツリーもレンズデータの表も途中を見せずに 1 回で飛ぶ
#[test]
fn flow_the_selected_row_shows_at_once() {
    let mut d = Drive::quiet("scroll at once", open(P17));
    d.side_by_side();
    d.h.set_size(egui::vec2(1366.0, 600.0));
    // 試験の口は動きを切ってから画面を作る。egui の既定に戻して、アプリの見た目を当て直す
    d.h.ctx
        .all_styles_mut(|s| s.scroll_animation = Default::default());
    d.h.state_mut().c.msgs.push(Msg::Accent(1));
    d.settle();
    let ids = d.app().c.d.doc.view().ids();
    let (first, last) = (ids[0].clone(), ids[ids.len() - 1].clone());
    // 画面の 1 フレーム（1/60 秒）ずつ進める。試験の 1 フレームは 0.25 秒で、動きの途中が見えない
    let frame = |d: &mut Drive| {
        let t = d.h.ctx.input(|i| i.time);
        d.h.input_mut().time = Some(t + 1.0 / 60.0);
        d.h.step();
    };
    // ツリーと表の、要素の名前の場所
    let places = |d: &Drive, id: &str| {
        use lensbench_gui_base::frame::{Area, Shown};
        let areas = d.app().areas_ui.placed.as_ref().expect("placed");
        let (Shown::Open(w), Shown::Open(h)) = (areas.get(Area::Structure), areas.get(Area::Table))
        else {
            panic!("the tree and the table are not open");
        };
        // ツリーは左の端、表は下の端の区画
        let (mut tree, mut table) = (Vec::new(), Vec::new());
        for c in &d.h.output().shapes {
            each_text(&c.shape, &mut |t| {
                // ツリーの行は名前の後ろに種類が続く
                let s = t.galley.text();
                if !(s == id || s.starts_with(&format!("{id}  "))) || !c.clip_rect.contains(t.pos) {
                } else if t.pos.x < w {
                    tree.push(t.pos);
                } else if t.pos.y > 600.0 - h {
                    table.push(t.pos);
                }
            });
        }
        [tree, table]
    };
    for id in [&last, &first, &last] {
        assert!(
            places(&d, id).iter().any(|x| x.is_empty()),
            "{id} is in view"
        );
        let k = ids.iter().position(|x| x == id).unwrap();
        let open = crate::combo::Act::Open(k);
        d.h.state_mut().c.msgs.push(Msg::Combo(open));
        // 選びが両方に届くのに 3・4 フレーム（0.07 秒）。egui の既定の動きは 0.1 秒以上かかる
        (0..4).for_each(|_| frame(&mut d));
        let soon = places(&d, id);
        assert!(soon.iter().all(|x| !x.is_empty()), "{id}: {soon:?}");
        d.h.input_mut().time = None;
        d.settle();
        assert_eq!(places(&d, id), soon, "{id} moved later");
    }
}

/// Shift+F10 で開いた欄からロックし、Esc では欄だけ閉じて選択は残る。欄の「面を見る」で表がその要素の面に来る
#[test]
fn flow_structure_keyboard_menu() {
    let mut d = Drive::quiet("structure menu", open(P5));
    let id = d.app().c.d.doc.view().ids()[1].clone();
    d.press_row(&id);
    let menu = |d: &mut Drive| {
        d.h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
        d.settle();
    };
    menu(&mut d);
    d.expect(
        "Show the surfaces in the lens data",
        "Shift+F10 opens the menu",
    );
    d.key(egui::Key::Escape);
    assert!(!d.shown("Show the surfaces in the lens data"));
    assert_eq!(d.elem(), Some(id.as_str()));
    let was = d.app().c.d.doc.gui_view().is_locked(&id);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
    d.settle();
    assert_ne!(d.app().c.d.doc.gui_view().is_locked(&id), was);
    menu(&mut d);
    d.press("Show the surfaces in the lens data");
    assert!(!d.shown("Show the surfaces in the lens data"));
    assert_eq!(d.elem(), Some(id.as_str()));
}

/// 中身だけのロック（カタログの玉の既定）では、R と「グローバル座標に置く」が効き、面の欄は止まる。「位置も」ロックすると
/// どちらも止まる
#[test]
fn flow_structure_locked_element_turns() {
    let mut d = Drive::quiet("locked reverse", open(P5));
    let id = d.ids()[0].clone();
    d.press_row(&id);
    let lock = |d: &mut Drive, place: bool| {
        let mut v = d.app().c.d.doc.gui_view().clone();
        v.set_lock(&id, true, place);
        d.h.state_mut().c.apply_doc_view(&[], v).unwrap();
        d.settle();
    };
    let reversed = |d: &Drive| d.app().c.d.doc.view().reversed(0);
    let was = reversed(&d);
    lock(&mut d, false);
    d.key(egui::Key::R);
    assert_ne!(reversed(&d), was);
    d.press("Place in global coordinates");
    d.settle();
    assert!(d.block_of(&id)["at"].is_object(), "{}", d.block_of(&id));
    d.press("Place in global coordinates");
    d.settle();
    let kept = d.block_of(&id);
    assert!(kept["at"].is_null(), "{kept}");
    lock(&mut d, true);
    d.press_row(&id);
    d.key(egui::Key::R);
    d.press("Place in global coordinates");
    d.settle();
    assert_eq!(d.block_of(&id), kept);
}

/// 光が往復する玉はグローバル座標に置けない: 画面の言葉で断り、カードの結果に前のシステムの物の印が付く。戻すと印は消える
#[test]
fn flow_a_lens_on_the_way_back_stays_in_the_row() {
    let dir = std::env::temp_dir().join(format!("lb_way_back_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("back.json");
    let doc = json!({
        "wavelengths": [{"um": 0.5876}], "glass_catalogs": ["SCHOTT"],
        "aperture": {"type": "epd", "value": 6}, "fields": {"points": [[0, 0]]},
        "blocks": [
            {"type": "stop", "id": "S"}, {"type": "air", "t": 5},
            {"type": "lens", "id": "L1", "source": {"surfaces": [
                {"radius": 40, "t": 4, "medium": "N-BK7", "semi": 6}, {"radius": -60, "semi": 6}]}},
            {"type": "air", "t": 5},
            {"type": "mirror", "id": "M", "back": true, "surface": {"radius": 0, "semi": 6}}
        ]
    });
    std::fs::write(&file, doc.to_string()).unwrap();
    let mut d = Drive::quiet("way back", open(file.to_str().unwrap()));
    d.add_analysis("Spot");
    let marked = |d: &mut Drive| {
        d.go_to(crate::layout::Area::Results);
        let t = "Result before the last change (the system can't be built now)";
        d.texts().iter().any(|x| x == t)
    };
    assert!(!d.app().c.d.status.error, "{}", d.app().c.d.status.text);
    assert!(!marked(&mut d));
    d.press_row("L1");
    d.press("Place in global coordinates");
    d.settle();
    let said = d.app().c.d.status.text.clone();
    assert!(said.contains("placed in global coordinates"), "{said}");
    assert!(!said.contains("configs"), "{said}");
    assert!(
        marked(&mut d),
        "the old result is not marked: {:?}",
        d.texts()
    );
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert!(!marked(&mut d), "the mark stays");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 群を選ぶ → 右は群の欄、図は群の要素を目立たせる。機構部品を選ぶと要素の選択は外れる
#[test]
fn flow_structure_groups_and_parts() {
    let mut d = Drive::quiet("structure group", open(P17));
    d.press_row("G2");
    assert_eq!(d.app().c.d.p.sel.group(), Some("G2"));
    assert_eq!(d.app().c.settings_shown(), Shown::Group);
    assert!(!d.app().c.d.p.combo_view.group.is_empty());
    d.go_to(crate::layout::Area::Settings);
    let head = by().predicate(|n| n.value().is_some_and(|v| v == "Group G2"));
    assert!(
        d.h.query_all(head).next().is_some(),
        "the settings are not headed by the group"
    );
    // 状態の行を押すと計算する状態が変わる
    d.press_row("State tele");
    assert_eq!(d.app().c.d.doc.gui_view().state.as_deref(), Some("tele"));
    drop(d);
    let mut d = Drive::quiet("structure part", open(P19));
    d.press_row("L1");
    d.press_row("tube");
    assert_eq!(d.app().c.d.p.sel.mech(), Some("tube"));
    assert_eq!(d.elem(), None);
}

/// 今の経路の外の要素: 押しただけでは何も変わらず、ダブルクリックで通る状態に替えて選ぶ
#[test]
fn flow_structure_reaches_other_arm() {
    let mut d = Drive::quiet("structure arm", open(P16));
    d.press_row("State test arm");
    d.press_row("M_REF");
    assert_eq!(d.elem(), None);
    assert_eq!(
        d.app().c.d.doc.gui_view().state.as_deref(),
        Some("test arm")
    );
    d.open_row("M_REF");
    assert_eq!(
        d.app().c.d.doc.gui_view().state.as_deref(),
        Some("reference arm")
    );
    assert_eq!(d.elem(), Some("M_REF"));
    drop(d);
    // 光束: 押すと選び、ダブルクリックで計算する光束に
    let mut d = Drive::quiet("structure beam", open(P20));
    d.press_row("Beam arm R");
    assert_eq!(d.app().c.d.p.sel.pick(), &Pick::Beam("arm R".into()));
    d.open_row("Beam arm R");
    assert_eq!(d.app().c.d.doc.gui_view().beam.as_deref(), Some("arm R"));
}

/// 木で選んだ要素の後ろにカタログの玉が入り、木で入れ替え・複製・裏返し・外すができる。どれも 1 段で元に戻る
#[test]
fn flow_structure_edits_the_order() {
    let mut args = open(P5);
    args.lens_dirs = vec![root().join("examples/lenses").display().to_string()];
    let mut d = Drive::quiet("structure edit", args);
    let ids0 = d.ids();
    // 一覧は見える行だけを描くので、検索で絞る
    d.type_into("Part, vendor, glass", 0, "PCX-100");
    d.press_row(&ids0[0]);
    let r = d.find("LB PCX-100", Some(egui::accesskit::Role::Row));
    d.click_at(egui::pos2(r.left() + 30.0, r.center().y));
    let add = d.find_last("➕ Add");
    d.click_at(add.center());
    let added = d.ids();
    assert_eq!(added.len(), ids0.len() + 1);
    assert_eq!(added[1], "PCX-100", "{added:?}");
    assert_eq!(d.elem(), Some("PCX-100"));
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert_eq!(d.ids(), ids0);
    // 前後の入れ替え（Alt+↓）。選んだまま
    let b = ids0[1].clone();
    d.press_row(&b);
    d.h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowDown);
    d.settle();
    assert_eq!(d.ids()[2], b);
    assert_eq!(d.elem(), Some(b.as_str()));
    d.h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowUp);
    d.settle();
    assert_eq!(d.ids(), ids0);
    // 複製（Ctrl+D）: すぐ後ろに同じ中身。写しが選ばれる
    let last = ids0.last().unwrap().clone();
    d.press_row(&last);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::D);
    d.settle();
    let now = d.ids();
    assert_eq!(now.len(), ids0.len() + 1);
    let copy = now.last().unwrap().clone();
    assert_eq!(d.elem(), Some(copy.as_str()));
    let body = |id: &str| {
        let mut v = d.block_of(id);
        v.as_object_mut().unwrap().remove("id");
        v
    };
    assert_eq!(body(&copy), body(&last));
    // 裏返す（R）・外す（Delete）
    let was = d.app().c.d.doc.view().reversed(now.len() - 1);
    d.key(egui::Key::R);
    assert_ne!(d.app().c.d.doc.view().reversed(now.len() - 1), was);
    d.key(egui::Key::Delete);
    assert_eq!(d.ids(), ids0);
}

/// カタログの品の反転: 見本 P5 の後ろにユーザーカタログのメニスカスの品と偏光子の品を置く → R・右クリック・プロパティの欄の
/// どれでもメニスカスが反転し、面の並びが裏返る。偏光子は反転できず、理由がプロパティと状態の行に出る
#[test]
fn flow_structure_reverses_a_catalog_item() {
    let mut d = Drive::quiet("reverse item", open(P5));
    let dir = std::env::temp_dir().join(format!("lb-gui-reverse-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("cat.json");
    let cat = json!({"items": {
        "MENISCUS": {"glass_catalogs": ["SCHOTT"], "blocks": [{"type": "lens", "source": {"surfaces": [
            {"radius": 50, "t": 3, "medium": "N-BK7", "semi": 10}, {"radius": 80, "semi": 10}]}}]},
        "POLARIZER": {"blocks": [{"type": "surfaces", "surfaces": [
            {"action": {"polarizer": {}}, "semi": 10}]}]},
    }});
    std::fs::write(&file, cat.to_string()).unwrap();
    for part in ["MENISCUS", "POLARIZER"] {
        let pick = crate::combo::Block::new_user_item(&file.display().to_string(), part);
        let edit = lensbench_docedit::fig_edit::FigEdit::Insert {
            at: d.app().c.d.doc.view().len(),
            pick: Box::new(pick),
            air: 5.0,
            split: false,
            lock: false,
        };
        (d.h.state_mut().c.d.doc).apply_cat(lensbench_gui_model::catalog::CatEdit::Fig {
            edits: vec![edit],
            refocus: false,
        });
        d.settle();
    }
    // 文書の向きと、系の品の 2 面の曲率
    let faces = |d: &Drive| {
        let id = "MENISCUS";
        let sys = &d.app().c.d.sys;
        let span = sys
            .elem_blocks
            .iter()
            .find(|b| b.0 == id)
            .expect("a block")
            .1[0];
        let c = |i: usize| 1.0 / sys.ld_rows[span[0] + i].r;
        (d.block_of(id)["reversed"] == json!(true), c(0), c(1))
    };
    let (rev, a, b) = faces(&d);
    assert!(!rev && a != -b, "{a} {b}");
    let (plain, turned) = ((false, a, b), (true, -b, -a));
    d.press_row("MENISCUS");
    d.key(egui::Key::R);
    assert_eq!(faces(&d), turned);
    // 同じ名前の表の行ではなく木の行、同じ文言のチェックではなくメニューの項目
    let row = d.tree_row("MENISCUS").center();
    d.right_click_at(row);
    d.press_role("Reverse", egui::accesskit::Role::Button);
    assert_eq!(faces(&d), plain);
    d.press_role("Reverse", egui::accesskit::Role::CheckBox);
    assert_eq!(faces(&d), turned);
    assert!(!d.app().c.d.status.error);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert_eq!(faces(&d), plain);
    d.press_row("POLARIZER");
    let why = "This item can't be reversed: it has a surfaces block (only lenses, plates and air can be reversed)";
    let was = d.block_of("POLARIZER");
    d.key(egui::Key::R);
    assert_eq!(d.block_of("POLARIZER"), was);
    assert!(d.app().c.d.status.error && d.app().c.d.status.text.ends_with(why));
    d.go_to(crate::layout::Area::Settings);
    let note = egui_kittest::kittest::by().predicate(move |n| n.value().is_some_and(|v| v == why));
    assert!(d.h.query_all(note).next().is_some());
}

/// 群の反転: 見本 P6 の群の行を右クリックで反転すると、中の玉の順と向きが逆になり、R でもう一度反転すると元の並び。
/// 元に戻すは 1 段。中の玉を「位置も」ロックすると、反転せず理由が出る
#[test]
fn flow_structure_reverses_a_group() {
    let mut d = Drive::quiet(
        "reverse group",
        open("examples/projects/P6_states_focus_group.json"),
    );
    let inner = |d: &Drive| -> Vec<(String, bool)> {
        let v = d.block_of("front");
        (v["blocks"].as_array().unwrap().iter())
            .filter(|b| b["type"] == "lens")
            .map(|b| {
                let id = b["id"].as_str().unwrap_or_default().to_string();
                (id, b["reversed"] == json!(true))
            })
            .collect()
    };
    let of = |id: &str, on: bool| (id.to_string(), on);
    let plain = vec![of("L1", false), of("L2", false)];
    let turned = vec![of("L2", true), of("L1", true)];
    assert_eq!(inner(&d), plain);
    d.right_click("front — Group");
    d.press("Reverse");
    assert_eq!(inner(&d), turned);
    assert!(!d.app().c.d.status.error, "{}", d.app().c.d.status.text);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert_eq!(inner(&d), plain);
    d.press_row("front");
    d.key(egui::Key::R);
    assert_eq!(inner(&d), turned);
    d.key(egui::Key::R);
    assert_eq!(inner(&d), plain);
    (d.h.state_mut().c.d.doc).edit_view(|v| v.set_lock("L2", true, true));
    d.settle();
    d.press_row("front");
    d.key(egui::Key::R);
    assert_eq!(inner(&d), plain);
    assert!(d.app().c.d.status.error);
}

/// 高さ 600 の窓: 木・検索・一覧の 3 行・「追加」がどれも窓の中にあり、送らずに木で選んだ要素の後ろへ足せる
#[test]
fn flow_parts_add_in_a_low_window() {
    let mut args = open(P5);
    args.lens_dirs = vec![root().join("examples/lenses").display().to_string()];
    let mut d = Drive::quiet("low window", args);
    d.h.set_size(egui::vec2(1280.0, 600.0));
    d.settle();
    let ids0 = d.ids();
    d.press_row(&ids0[1]);
    let row = d.find("LB BCX-50", Some(egui::accesskit::Role::Row));
    d.click_at(egui::pos2(row.left() + 30.0, row.center().y));
    let add = d.find_last("➕ Add");
    let seen = (d.h.query_all_by_label_contains("LB "))
        .filter(|x| x.accesskit_node().role() == egui::accesskit::Role::Row)
        .filter_map(|x| x.accesskit_node().bounding_box())
        .filter(|r| r.y1 as f32 <= add.top())
        .count();
    assert!(seen >= 3, "{seen}");
    assert!(add.bottom() < 600.0);
    let q = d.find(
        "Part, vendor, glass",
        Some(egui::accesskit::Role::TextInput),
    );
    assert!(q.bottom() < row.top());
    // たたんだ 1 行は、押すと区画いっぱいに開いて差し替え・仕様に届き、もう一度押すと一覧に戻る
    assert!(!d.shown(&format!("⇄ Replace {}", ids0[1])));
    d.press("Show the details of LB BCX-50");
    let b = d.find(&format!("⇄ Replace {}", ids0[1]), None);
    assert!(b.bottom() < 600.0 && !d.shown("LB BCC-32"));
    d.press("Hide the details of LB BCX-50");
    d.find("LB BCC-32", Some(egui::accesskit::Role::Row));
    // 足すのは Enter でも
    let row = d.find("LB BCX-50", Some(egui::accesskit::Role::Row));
    d.click_at(egui::pos2(row.left() + 30.0, row.center().y));
    d.key(egui::Key::Enter);
    assert_eq!(d.ids().len(), ids0.len() + 1);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert_eq!(d.ids(), ids0);
    d.press_row(&ids0[1]);
    let add = d.find_last("➕ Add");
    d.click_at(add.center());
    let now = d.ids();
    assert_eq!(now.len(), ids0.len() + 1);
    assert_eq!(now[2], "BCX-50", "{now:?}");
    assert_eq!(d.elem(), Some("BCX-50"));
}

/// 足した品を一覧の別の品に差し替えると、差し替えた玉が選ばれたままで、続けて別の品に差し替えられる（直す前は選びが外れた）。
/// 元に戻す・やり直すの後も
#[test]
fn flow_replace_an_element_again_and_again() {
    let mut args = open(P5);
    args.lens_dirs = vec![root().join("examples/lenses").display().to_string()];
    let mut d = Drive::quiet("replace again", args);
    let at = d.ids()[1].clone();
    d.press_row(&at);
    let pick = |d: &mut Drive, part: &str| {
        let row = d.find(&format!("LB {part}"), Some(egui::accesskit::Role::Row));
        d.click_at(egui::pos2(row.left() + 30.0, row.center().y));
    };
    pick(&mut d, "BCX-50");
    let add = d.find_last("➕ Add");
    d.click_at(add.center());
    let ids = d.ids();
    let mut was = "BCX-50";
    for part in ["BCC-32", "MEN-75"] {
        assert_eq!(d.elem(), Some(was));
        pick(&mut d, part);
        if !d.shown(&format!("⇄ Replace {was}")) {
            d.press(&format!("Show the details of LB {part}"));
        }
        d.press(&format!("⇄ Replace {was}"));
        was = part;
    }
    assert_eq!((d.ids().len(), d.elem()), (ids.len(), Some("MEN-75")));
    for (key, part) in [
        (egui::Key::Z, "BCC-32"),
        (egui::Key::Z, "BCX-50"),
        (egui::Key::Y, "BCC-32"),
    ] {
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, key);
        d.settle();
        assert_eq!(d.elem(), Some(part));
    }
}

/// 部品の名前を打ち、Enter を押さずにほかの所を押しても、打った名前が入る（木の要素・別の部品・システム、図、表）
#[test]
fn flow_structure_part_name_is_kept_when_leaving() {
    let mut d = Drive::quiet("part name", open(P19));
    let has = |d: &Drive, n: &str| {
        let t = d.app().c.d.doc.truth_ref();
        t.mechanics.iter().any(|m| m.name == n)
    };
    let mut name = "tube".to_string();
    for (k, to) in ["L1", "cage", "System", "figure", "table"]
        .iter()
        .enumerate()
    {
        d.press_row(&name);
        let r = d.find("Name", Some(egui::accesskit::Role::TextInput));
        d.click_at(r.center());
        d.key(egui::Key::End);
        d.h.event(egui::Event::Text(k.to_string()));
        d.settle();
        name.push_str(&k.to_string());
        assert!(!has(&d, &name), "{to}: written while typing");
        match *to {
            "figure" => d.select_element("L1"),
            "table" => d.press("Surface 2 Thickness"),
            row => d.press_row(row),
        }
        assert!(has(&d, &name), "{to}: {name} is lost");
    }
}

/// 機構部品: 木で選ぶと右の設定が部品の欄になり、名前を変えても選んだまま。Delete で外れる
#[test]
fn flow_structure_part_settings() {
    let mut d = Drive::quiet("part settings", open(P19));
    let n = d.app().c.d.doc.truth_ref().mechanics.len();
    d.press_row("tube");
    assert_eq!(d.app().c.settings_shown(), Shown::Mech);
    d.type_into("Name", 0, "barrel");
    assert_eq!(d.app().c.d.p.sel.mech(), Some("barrel"));
    assert_eq!(d.app().c.settings_shown(), Shown::Mech);
    // ほかの部品と同じ名前は受けず、選んだまま
    let other = (d.app().c.d.doc.truth_ref().mechanics.iter())
        .map(|m| m.name.clone())
        .find(|n| n != "barrel")
        .unwrap();
    d.type_into("Name", 0, &other);
    assert!(d.app().c.d.status.error, "{other}");
    assert_eq!(d.app().c.d.p.sel.mech(), Some("barrel"));
    // 打っている途中でほかの名前と重なっても、欄は開いたまま
    d.type_into("Name", 0, &format!("{other}2"));
    assert_eq!(d.app().c.d.p.sel.mech(), Some(&*format!("{other}2")));
    d.press_role("Name", egui::accesskit::Role::TextInput);
    d.key(egui::Key::End);
    d.key(egui::Key::Backspace);
    assert_eq!(d.app().c.settings_shown(), Shown::Mech);
    d.type_into("Name", 0, "barrel");
    assert_eq!(d.app().c.d.p.sel.mech(), Some("barrel"));
    // 要素を選び直すと要素の欄に
    d.press_row("L1");
    assert_eq!(d.app().c.settings_shown(), Shown::Element);
    d.press_row("barrel");
    d.key(egui::Key::Delete);
    assert_eq!(d.app().c.d.doc.truth_ref().mechanics.len(), n - 1);
    assert_eq!(d.app().c.settings_shown(), Shown::System);
    // 文書の名前はシステムの設定に
    d.press_row("System");
    d.type_into("Name", 0, "renamed");
    assert_eq!(d.app().c.d.doc.name(), "renamed");
}

/// ガラスの欄の「カタログで探す…」→ 下の表の区画のガラスで選んで「使う」→ 欄に入る。要素を選び直すと行き先も替わる
#[test]
fn flow_glass_from_the_catalog_panel() {
    let mut args = open(P19);
    args.glass_dirs = vec![root().join("tests/glass").display().to_string()];
    let mut d = Drive::quiet("glass panel", args);
    let glass = |d: &Drive| d.block_of("L1")["source"]["surfaces"][0]["medium"].clone();
    d.press_row("L1");
    let was = glass(&d);
    assert_eq!(was, "N-BK7");
    // 1 つ目の欄は後ろの間隔の媒質（置き方の節）、2 つ目が玉のガラス（面の節）
    let r = d.nth_rect("Search the glass catalog…", 1);
    d.click_at(r.center());
    d.h.run_steps(8);
    let pick = |d: &mut Drive, name: &str| {
        let r = d.find(name, Some(egui::accesskit::Role::Row));
        d.click_at(egui::pos2(r.left() + 30.0, r.center().y));
    };
    d.type_into("Glass name", 0, "LAK");
    let (cat, name) = {
        let b = &d.app().c.browser;
        let g = (b.list.glasses.iter())
            .find(|g| g.name == "N-LAK9")
            .expect("N-LAK9");
        (g.catalog.clone(), g.name.clone())
    };
    pick(&mut d, &format!("{cat} {name}"));
    assert_eq!(glass(&d), was);
    d.press("Use for L1");
    assert_eq!(glass(&d), serde_json::json!(name));
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert_eq!(glass(&d), was);
    // 後ろの間隔の媒質の欄から探すと、玉のガラスでなくそこへ入る。行のダブルクリックで入れる
    let r = d.nth_rect("Search the glass catalog…", 0);
    d.click_at(r.center());
    d.h.run_steps(8);
    d.expect("Use for the medium after L1", "no target");
    let r = d.find(&format!("{cat} {name}"), Some(egui::accesskit::Role::Row));
    d.double_click_at(egui::pos2(r.left() + 30.0, r.center().y));
    assert_eq!(glass(&d), was);
    let doc = serde_json::to_value(d.app().c.d.doc.project_now()).unwrap();
    let last = doc["blocks"].as_array().unwrap().last().unwrap();
    assert_eq!(last["medium"], name.as_str(), "{last}");
    d.expect("Use for the medium after L1", "no target");
    // 選び直すと、行き先は玉のガラスの欄に戻る
    d.press_row("System");
    d.press_row("L1");
    // 面の詳細を出しているとき・何も選んでいないときは、欄が無いので行き先も無い
    d.expect("Use for L1", "no target");
    let face = lensbench_docedit::selection::Face {
        elem: Some("L1".into()),
        k: 0,
    };
    let sel = &mut d.h.state_mut().c.d.p.sel;
    sel.set_face(Some(face));
    sel.show_face();
    d.settle();
    assert!(!d.shown("Use for L1"));
    d.press_row("System");
    assert!(!d.shown("Use for L1"));
}

/// 玉のガラスの欄が無い物（カタログのレンズ）では、ガラスの一覧に行き先が無く、行をダブルクリックしても何も変わらない。
/// 後ろの媒質の欄の「カタログで探す…」から開いたときだけ、そこに入る
#[test]
fn flow_glass_panel_leaves_the_air_after_a_catalog_lens() {
    let mut args = open("examples/projects/P8_catalog_two.json");
    args.glass_dirs = vec![root().join("tests/glass").display().to_string()];
    args.lens_dirs = vec![root().join("examples/lenses").display().to_string()];
    let mut d = Drive::quiet("glass panel, catalog lens", args);
    let blocks =
        |d: &Drive| serde_json::to_value(d.app().c.d.doc.project_now()).unwrap()["blocks"].clone();
    let row = |d: &mut Drive| {
        let b = &d.app().c.browser;
        let g = b.list.glasses.iter().find(|g| g.name == "N-LAK9").unwrap();
        let r = d.find(
            &format!("{} {}", g.catalog, g.name),
            Some(egui::accesskit::Role::Row),
        );
        egui::pos2(r.left() + 30.0, r.center().y)
    };
    d.press_row("PCX-100");
    let was = blocks(&d);
    let ctx = d.h.ctx.clone();
    let open = crate::app::Msg::FocusKind(crate::layout::Kind::Glasses);
    d.h.state_mut().dispatch(&ctx, open);
    d.settle();
    d.type_into("Glass name", 0, "LAK9");
    let p = row(&mut d);
    d.double_click_at(p);
    assert_eq!(blocks(&d), was);
    assert!(!d.labels().iter().any(|l| l.starts_with("Use for")));
    d.press("Search the glass catalog…");
    let p = row(&mut d);
    d.double_click_at(p);
    assert_ne!(blocks(&d), was);
    assert!(blocks(&d).to_string().contains(r#""medium":"N-LAK9""#));
}

/// カタログの行を木・図へ引きずって足す: 要素の行 → その後ろ、「要素」の見出し → 一番前、機構部品は落とした要素に置く。
/// 選んだ要素に合う部品の札、Enter で足す
#[test]
fn flow_drag_parts_to_the_tree_and_figure() {
    let mut args = open(P19);
    args.lens_dirs = ["LB", "LBP"]
        .map(|v| root().join("examples/lenses").join(v).display().to_string())
        .to_vec();
    let mut d = Drive::quiet("drag parts", args);
    // 1 区画ずつの画面では、重ねた構造の区画から図へ落とせる所が限られる
    d.side_by_side();
    let ids0 = d.ids();
    assert_eq!(ids0, ["stop", "L1"]);
    let part = |d: &mut Drive, name: &str| {
        let r = d.find(&format!("LB {name}"), Some(egui::accesskit::Role::Row));
        egui::pos2(r.left() + 30.0, r.center().y)
    };
    let undo = |d: &mut Drive| {
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        d.settle();
    };
    d.type_into("Part, vendor, glass", 0, "BCX-50");
    let from = part(&mut d, "BCX-50");
    for (row, at) in [("stop", 1), ("Elements", 0), ("System", 2)] {
        let to = d.tree_row(row).center();
        d.drag(from, to);
        assert_eq!(
            d.ids().iter().position(|x| x == "BCX-50"),
            Some(at),
            "{row}"
        );
        undo(&mut d);
        if at == 2 {
            // 最後に足したときは、像面を近軸の焦点へ動かすのが別の 1 段
            undo(&mut d);
        }
        assert_eq!(d.ids(), ids0, "{row}");
    }
    // 機構部品の行には落とせない
    let to = d.tree_row("tube").center();
    d.drag(from, to);
    assert_eq!(d.ids(), ids0);

    // 選んだ要素に合う部品だけを出し、木と図へ引きずって置く
    d.press_row("L1");
    d.type_into("Part, vendor, glass", 0, " ");
    d.press("Fits L1");
    assert!(!d.shown("LB BCX-50"));
    let n0 = d.app().c.d.doc.truth_ref().mechanics.len();
    let from = part(&mut d, "TUBE-25-30");
    let to = d.tree_row("stop").center();
    d.drag(from, to);
    let last = |d: &Drive| {
        d.app()
            .c
            .d
            .doc
            .truth_ref()
            .mechanics
            .last()
            .unwrap()
            .clone()
    };
    assert_eq!(d.app().c.d.doc.truth_ref().mechanics.len(), n0 + 1);
    assert_eq!(last(&d).at(), "stop");
    undo(&mut d);
    let from = part(&mut d, "TUBE-25-30");
    let to = d.app().c.d.p.combo_view.mid(1).expect("L1 in the figure");
    d.drag(from, to);
    assert_eq!(d.app().c.d.doc.truth_ref().mechanics.len(), n0 + 1);
    assert_eq!(last(&d).at(), "L1");
    undo(&mut d);
    // Enter で、選んだ行を足す
    let at = part(&mut d, "TUBE-25-30");
    d.click_at(at);
    d.key(egui::Key::Enter);
    assert_eq!(d.app().c.d.doc.truth_ref().mechanics.len(), n0 + 1);
}

/// カタログの行を面の表の上へ引きずると、差し込みの線は玉の最後の面の下に出る（玉の面の間には入らない）
#[test]
fn flow_the_drop_line_is_below_the_whole_lens() {
    let mut args = open(P19);
    args.lens_dirs = vec![root().join("examples/lenses").display().to_string()];
    let mut d = Drive::quiet("drop line", args);
    d.side_by_side();
    d.type_into("Part, vendor, glass", 0, "BCX-50");
    let r = d.find("LB BCX-50", Some(egui::accesskit::Role::Row));
    let from = egui::pos2(r.left() + 30.0, r.center().y);
    let spans = {
        let s = &d.app().c.d;
        let v = s.doc.view();
        let at = crate::lens_data::elem_spans(
            &v.span_ids(),
            &s.sys.elem_blocks,
            v.lead_stop,
            &s.sys.ld_rows,
        );
        at[1].expect("faces of L1")
    };
    assert!(spans[1] > spans[0]);
    let cell = |d: &mut Drive, j: usize| {
        let l = format!("Surface {j} Thickness");
        d.target(
            &l.clone(),
            std::rc::Rc::new(move |x: &str, _| x == l),
            |v| (!v.is_empty()).then_some(0),
        )
    };
    let (a, b) = (cell(&mut d, spans[0]), cell(&mut d, spans[1]));
    let img = d.app().c.d.sys.ld_rows.len() - 1;
    let img = cell(&mut d, img).center();
    let press = |pressed, pos| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::default(),
    };
    d.h.hover_at(from);
    d.h.run_steps(1);
    d.h.event(press(true, from));
    d.h.run_steps(1);
    // 像面の行の上でも、線は最後の玉の下（図の像面と同じく、並びの最後に入る）
    let mut at = from;
    for to in [a.center(), img] {
        for k in 1..=8 {
            d.h.hover_at(at + (to - at) * (k as f32 / 8.0));
            d.h.run_steps(1);
        }
        at = to;
        let lines: Vec<f32> = (d.h.output().shapes.iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::LineSegment { points, stroke } if stroke.width == 2.5 => {
                    Some(points[0].y)
                }
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 1, "{to:?}: {lines:?}");
        assert!(
            (lines[0] - b.bottom()).abs() < 4.0,
            "{lines:?} {to:?} {b:?}"
        );
    }
    d.h.event(press(false, img));
    d.settle();
    assert_eq!(d.ids(), ["stop", "L1", "BCX-50"]);
}

/// 並びの最後の要素の複製・カタログからの追加は、続く像面合わせまで元に戻す 1 段（Ctrl+Z 1 回で前の文書、Ctrl+Y で戻る）
#[test]
fn flow_undo_add_with_refocus_in_one_step() {
    let mut args = open(P5);
    args.lens_dirs = vec![root().join("examples/lenses").display().to_string()];
    let mut d = Drive::quiet("refocus undo", args);
    let before = d.app().c.d.doc.truth_ref().clone();
    let last = d.ids().last().unwrap().clone();
    for from_catalog in [false, true] {
        d.press_row(&last);
        if from_catalog {
            let row = d.find("LB BCX-50", Some(egui::accesskit::Role::Row));
            d.click_at(egui::pos2(row.left() + 30.0, row.center().y));
            // 上の「追加」メニューでなく、カタログのボタン
            let add = d.find_last("➕ Add");
            d.click_at(add.center());
        } else {
            d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::D);
            d.settle();
        }
        let after = d.app().c.d.doc.truth_ref().clone();
        assert!(after != before, "{from_catalog}: {:?}", d.app().c.s.space);
        assert_eq!(d.app().c.undo_list(true).len(), 1, "{from_catalog}");
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        d.settle();
        assert!(*d.app().c.d.doc.truth_ref() == before, "{from_catalog}");
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Y);
        d.settle();
        assert!(*d.app().c.d.doc.truth_ref() == after, "{from_catalog}");
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        d.settle();
        assert!(*d.app().c.d.doc.truth_ref() == before, "{from_catalog}");
    }
    // 像面が動く前に戻しても元の文書のまま（後から像面を動かさない）
    d.press_row(&last);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::D);
    d.h.step();
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert!(*d.app().c.d.doc.truth_ref() == before);
    assert!(d.app().c.undo_list(true).is_empty());
}

/// 要素を足して組み直しを待つ間に「像面まで」を決めたら、組み直しても決めた値のまま（近軸の焦点へ動かさない）。
/// 決めなければ、更新で焦点へ動く
#[test]
fn flow_a_typed_image_gap_is_kept_by_the_update() {
    use lens_data::Col;
    let gap = |d: &Drive| d.app().c.d.doc.view().rows.last().unwrap().after;
    for way in ["none", "settings", "table"] {
        let mut d = Drive::quiet("image gap", open(P5));
        d.h.state_mut().c.d.hold_build = true;
        let last = d.ids().last().unwrap().clone();
        d.press_row(&last);
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::D);
        d.settle();
        assert!(d.app().c.d.doc.refocus.is_some(), "{way}");
        let was = gap(&d);
        match way {
            "settings" => d.type_into("To image", 0, "12"),
            "table" => {
                let j = d.app().c.d.sys.ld_rows.len() - 2;
                super::super::turn_rows::type_cell(&mut d.h, j, Col::T, 12.0);
                d.settle();
            }
            _ => {}
        }
        d.h.state_mut().c.d.hold_build = false;
        d.settle_rest();
        let t = gap(&d);
        assert!(d.app().c.d.doc.refocus.is_none(), "{way}");
        match way {
            "none" => assert!(t != was && t != 12.0, "{was} {t}"),
            // 更新する前の表の最後の行は、足す前の最後の要素の後ろの間隔（今は 2 つの要素の間）。打った値はそこに入る
            "table" => {
                let v = d.app().c.d.doc.view();
                assert_eq!(v.rows[v.rows.len() - 2].after, 12.0);
            }
            _ => assert_eq!(t, 12.0, "{way}"),
        }
    }
}

/// 空の文書に開口、絞りの順で足すと、自動の絞りは足した絞りに入れ替わる（絞りは 1 つ、系も組める）。続けて最後の間隔に
/// 600 と打ってミラーを足すと、その間隔が 5 mm に変わったことを下の行に出す
#[test]
fn flow_an_added_stop_replaces_the_automatic_one() {
    use lensbench_docedit::elem::ElemKind;
    use lensbench_gui_model::add::Add;
    let mut d = Drive::quiet("add a stop", Args::default());
    let add = |d: &mut Drive, k: ElemKind| {
        d.press("Add to the system");
        d.press_role(&Add::Element(k).label(), egui::accesskit::Role::Button);
        d.settle_rest();
    };
    let status = |d: &Drive| d.app().test_state()["status"].as_str().unwrap().to_owned();
    for k in [ElemKind::Aperture, ElemKind::Stop] {
        add(&mut d, k);
        assert_eq!(
            d.app().test_state()["status_error"],
            false,
            "{}",
            status(&d)
        );
    }
    let stops = |d: &Drive| {
        let b = &d.app().c.d.doc.truth_ref().blocks;
        b.iter().filter(|b| b.is_stop()).count()
    };
    assert_eq!((stops(&d), d.ids().len()), (1, 2), "{:?}", d.ids());
    assert!(d.app().c.d.sys.summary.is_some(), "{}", status(&d));
    d.type_into("To image", 0, "600");
    d.settle_rest();
    add(&mut d, ElemKind::Mirror);
    let v = d.app().c.d.doc.view();
    assert_eq!((v.len(), v.rows[1].after), (3, 5.0));
    let note = "The gap before the added element is 5 mm (was 600 mm)";
    assert!(status(&d).contains(note), "{}", status(&d));
}

/// ツリーの行を選んだまま Ctrl+D を続けても、複製は 1 つずつの段（Ctrl+Z 1 回で 1 つ戻る）
#[test]
fn flow_repeated_duplicates_are_separate_steps() {
    let mut d = Drive::quiet("duplicate thrice", open(P5));
    let ids = d.ids();
    for id in [&ids[0], ids.last().unwrap()] {
        d.press_row(id);
        for k in 1..=3 {
            d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::D);
            d.settle();
            assert_eq!(d.ids().len(), ids.len() + k, "{id}");
            assert_eq!(d.app().c.undo_list(true).len(), k, "{id}");
        }
        for k in (0..3).rev() {
            d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
            d.settle();
            assert_eq!(d.ids().len(), ids.len() + k, "{id}");
        }
    }
}

/// P16 の基本の経路を帯・状態の表で変えても、2 本の腕の経路は変わらない（両方が同じ経路になると、縞が一様になる）。
/// 経路の外の要素を 1 回押すと、選べない理由と見える状態が下の行に出る
#[test]
fn flow_base_path_keeps_the_arms() {
    use lensbench_gui_model::state_table::{Item, McEdit, Val};
    let mut d = Drive::new("base path", open(P16));
    let arms = |d: &Drive| {
        let p = d.app().c.d.doc.truth_ref();
        ["test arm", "reference arm"].map(|n| p.with_state(n).unwrap().path)
    };
    let was = arms(&d);
    assert_eq!(was, [Some("TR".into()), Some("RT".into())]);
    d.press_row("M_REF");
    assert_eq!(d.elem(), None);
    let said = d.app().c.d.status.text.clone();
    assert!(
        said.contains("M_REF") && said.contains("reference arm"),
        "{said}"
    );
    d.choose("Path", 0, "RT");
    assert_eq!(d.app().c.d.doc.truth_ref().path.as_deref(), Some("RT"));
    assert_eq!(arms(&d), was);
    d.press_row("M_REF");
    assert_eq!(d.elem(), Some("M_REF"));
    // 状態の表の基本の欄から
    let e = McEdit::Set(Item::Path, None, Val::Text("TR".into()));
    d.h.state_mut().c.d.p.states.pending.push(e);
    d.h.state_mut().c.apply_mc_edits();
    d.settle();
    assert_eq!(arms(&d), was);
}

impl Drive {
    /// レンズデータの表のブロック名 `name`（図の札ではなく、一番下のもの）
    fn block_at(&mut self, name: &str) -> egui::Pos2 {
        let want = name.to_owned();
        let f: Match =
            std::rc::Rc::new(move |l: &str, r| r == egui::accesskit::Role::Button && l == want);
        let r = self.target(&format!("block {name:?}"), f, |v| {
            (0..v.len()).max_by(|&a, &b| v[a].top().total_cmp(&v[b].top()))
        });
        r.center()
    }

    fn click_with(&mut self, p: egui::Pos2, m: egui::Modifiers) {
        self.h.hover_at(p);
        self.h.event(egui::Event::ModifiersChanged(m));
        self.h.run_steps(1);
        for pressed in [true, false] {
            self.h.event(egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: m,
            });
        }
        self.h.run_steps(1);
        self.h
            .event(egui::Event::ModifiersChanged(Default::default()));
        self.settle();
        self.h.run_steps(8);
    }

    fn rows_picked(&self) -> Vec<usize> {
        let ld = &self.app().c.d.p.ld;
        let Some((a, _)) = ld.cur else {
            return Vec::new();
        };
        let b = ld.anchor().unwrap_or(a);
        (a.min(b)..=a.max(b)).collect()
    }
}

/// 表のブロックの列: 名前・空き・続きの行のどこを押しても、そのブロックの行だけを選ぶ（前にいた行は残らない）。Shift で
/// 続くブロックまで。右の設定はブロックの欄。名前は外の群から並ぶ
#[test]
fn flow_structure_block_column() {
    let mut d = Drive::quiet("block column", open(P17));
    // 押す所を先に測るので、行を送らずに全部見える画面で
    d.wide();
    d.press("Lens Data");
    let ld = &d.app().c.d.sys.ld_blocks;
    let path = lensbench_gui_model::lens_data::path_to(ld, "L1").unwrap();
    assert_eq!(path, ["G2", "L1"]);
    let (g, l) = (d.block_at("G2"), d.block_at("L1"));
    assert!(g.x < l.x && (g.y - l.y).abs() < 1.0, "{g} {l}");
    // 面のセルを選んだ後に名前を押す
    let far = d.block_at("G1");
    d.click_with(far + egui::vec2(260.0, 20.0), Default::default());
    assert_eq!(d.rows_picked(), [3]);
    assert!(matches!(d.app().c.settings_shown(), Shown::Surface(3)));
    d.click_with(l, Default::default());
    assert_eq!(d.rows_picked(), [4, 5]);
    assert_eq!(d.elem(), Some("L1"));
    assert_eq!(d.app().c.settings_shown(), Shown::Element);
    // 続きの行の「│」のあたり
    d.click_with(far + egui::vec2(0.0, 20.0), Default::default());
    assert_eq!(d.rows_picked(), [2, 3]);
    assert_eq!(d.elem(), Some("G1"));
    // Shift はブロックの単位で、起点は最初に押したブロック
    d.click_with(l, egui::Modifiers::SHIFT);
    assert_eq!(d.rows_picked(), [2, 3, 4, 5]);
    d.click_with(far, egui::Modifiers::SHIFT);
    assert_eq!(d.rows_picked(), [2, 3]);
    // 矢印は最初の行から続く
    d.key(egui::Key::ArrowDown);
    assert_eq!(d.rows_picked(), [3]);
}

/// 名前を変える: 表の F2・ダブルクリック、木の F2。使えない名前は理由が出て変わらない。状態・変数の参照が付いて行き、
/// 選びも残り、Ctrl+Z 1 回で戻る
#[test]
fn flow_structure_rename() {
    let mut d = Drive::quiet("rename", open(P17));
    d.press("Lens Data");
    let start = d.app().c.d.doc.truth_ref().clone();
    let g = d.block_at("G2");
    d.click_with(g, Default::default());
    d.key(egui::Key::F2);
    d.expect("Rename G2", "F2 opens the name");
    // 全部を選んであるので、打つと置き換わる
    d.type_cell("G3");
    let t = d.texts();
    assert!(t.iter().any(|t| t == "G3 is already used"), "{t:?}");
    assert!(*d.app().c.d.doc.truth_ref() == start);
    d.type_enter("front");
    assert!(!d.shown("Rename G2"));
    assert_eq!(d.app().c.d.p.sel.group(), Some("front"));
    let t = d.app().c.d.doc.truth_ref();
    assert!(t.states.iter().any(|s| s.set.contains_key("front")));
    assert!(t.states.iter().all(|s| !s.set.contains_key("G2")));
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert!(*d.app().c.d.doc.truth_ref() == start);
    // 名前のダブルクリックと、木の F2
    let l = d.block_at("L1");
    d.double_click_at(l);
    d.expect("Rename L1", "a double click opens the name");
    d.key(egui::Key::Escape);
    assert!(!d.shown("Rename L1"));
    d.press_row("L1");
    d.key(egui::Key::F2);
    d.expect("Rename L1", "F2 in the tree opens the name");
    d.type_enter("eye");
    assert_eq!(d.elem(), Some("eye"));
    assert!(d.row_shown("eye") && !d.row_shown("L1"));
}

fn button(d: &mut Drive, p: egui::Pos2, pressed: bool, modifiers: egui::Modifiers) {
    d.h.event(egui::Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    });
}

impl Drive {
    /// 木の行 name をつかんで、行 to の上から frac の所まで引く（まだ離さない）
    fn carry(&mut self, name: &str, to: &str, frac: f32) -> egui::Pos2 {
        let from = self.tree_row(name).center();
        let r = self.tree_row(to);
        let to = egui::pos2(r.center().x, r.top() + r.height() * frac);
        self.h.hover_at(from);
        self.h.run_steps(1);
        button(self, from, true, Default::default());
        self.h.run_steps(1);
        for k in 1..=8 {
            self.h.hover_at(from + (to - from) * (k as f32 / 8.0));
            self.h.run_steps(1);
        }
        self.h.run_steps(1);
        to
    }

    fn drop_row(&mut self, name: &str, to: &str, frac: f32) {
        let p = self.carry(name, to, frac);
        button(self, p, false, Default::default());
        self.settle();
        self.h.run_steps(8);
    }

    /// 修飾キーを押しながら行を押す
    fn press_row_with(&mut self, name: &str, m: egui::Modifiers) {
        let p = self.tree_row(name).center();
        self.h.hover_at(p);
        self.h.event(egui::Event::ModifiersChanged(m));
        self.h.run_steps(1);
        for on in [true, false] {
            button(self, p, on, m);
        }
        self.h.run_steps(1);
        self.h
            .event(egui::Event::ModifiersChanged(Default::default()));
        self.settle();
        self.h.run_steps(8);
    }

    fn right_click_row(&mut self, name: &str) {
        let p = self.tree_row(name).center();
        self.right_click_at(p);
    }

    fn undo(&mut self) {
        self.h
            .key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        self.settle();
    }

    fn path_of(&self, id: &str) -> Vec<String> {
        let blocks = &self.app().c.d.doc.truth_ref().blocks;
        lensbench_docedit::elem_doc::group_path(blocks, id).unwrap()
    }
}

/// 行を引いて並べ替える・群に入れる・出す。離すまで文書は変わらず、Esc でやめ、Ctrl+Z 1 回で戻る。落とせない所は理由を出す
#[test]
fn flow_structure_drag_rows() {
    let mut d = Drive::quiet("drag rows", open(P5));
    let ids = d.ids();
    let start = d.app().c.d.doc.truth_ref().clone();
    let [a, b, c] = [0, 1, 3].map(|k| ids[k].clone());
    // Esc でやめる（選びは残る）
    d.press_row(&a);
    let p = d.carry(&a, &c, 0.8);
    assert!(d
        .app()
        .c
        .d
        .p
        .tree
        .lift
        .as_ref()
        .is_some_and(|l| l.shown().is_some()));
    assert!(*d.app().c.d.doc.truth_ref() == start);
    d.h.key_press(egui::Key::Escape);
    d.h.run_steps(2);
    assert!(d.app().c.d.p.tree.lift.is_none());
    button(&mut d, p, false, Default::default());
    d.settle();
    d.h.run_steps(8);
    assert!(*d.app().c.d.doc.truth_ref() == start);
    assert_eq!(d.elem(), Some(a.as_str()));
    // 並べ替え: 1 段で戻る
    d.drop_row(&a, &c, 0.8);
    assert_eq!(
        d.ids(),
        [&ids[1], &ids[2], &ids[3], &ids[0]].map(String::clone)
    );
    assert_eq!(d.app().c.undo_list(true).len(), 1);
    assert_eq!(d.elem(), Some(a.as_str()));
    d.undo();
    assert!(*d.app().c.d.doc.truth_ref() == start);
    // Ctrl+クリックで 2 つ選び、Ctrl+G で群に。群の行には、その群を選んだ欄が出る
    d.press_row(&a);
    d.press_row_with(&b, egui::Modifiers::COMMAND);
    assert_eq!(d.app().c.d.p.tree.marked(), [a.clone(), b.clone()]);
    let command = egui::Modifiers::COMMAND;
    d.h.key_press_modifiers(command, egui::Key::G);
    d.settle();
    assert_eq!(d.app().c.d.p.sel.group(), Some("G1"));
    assert_eq!(
        (d.path_of(&a), d.path_of(&b)),
        (vec!["G1".into()], vec!["G1".into()])
    );
    // 群の行の真ん中に落とすと中へ、群の上の端に落とすと外へ
    d.drop_row(&c, "G1", 0.5);
    assert_eq!(d.path_of(&c), ["G1"]);
    d.drop_row(&c, "G1", 0.1);
    assert!(d.path_of(&c).is_empty());
    assert_eq!(d.ids()[0], c);
    // 群を自分の中へは落とせず、理由が出る
    d.drop_row("G1", &b, 0.8);
    assert_eq!(d.app().c.d.status.text, "G1 can't be moved into itself");
    assert_eq!(d.ids()[0], c);
    // 解く
    d.press_row("G1");
    d.h.key_press_modifiers(command | egui::Modifiers::SHIFT, egui::Key::G);
    d.settle();
    assert!(!d.row_shown("G1") && d.path_of(&a).is_empty());
}

/// Shift+クリック・Shift+↓ で続く行を選び、まとめて動かす・外す。ふつうに押すと 1 つに戻る
#[test]
fn flow_structure_several_rows() {
    let mut d = Drive::quiet("several rows", open(P5));
    let ids = d.ids();
    let start = d.app().c.d.doc.truth_ref().clone();
    d.press_row(&ids[0]);
    d.press_row_with(&ids[1], egui::Modifiers::SHIFT);
    assert_eq!(d.app().c.d.p.tree.marked(), ids[..2]);
    d.drop_row(&ids[1], &ids[3], 0.8);
    assert_eq!(d.ids(), [2, 3, 0, 1].map(|k| ids[k].clone()));
    d.undo();
    assert!(*d.app().c.d.doc.truth_ref() == start);
    d.press_row(&ids[0]);
    assert!(d.app().c.d.p.tree.marked().is_empty());
    d.h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowDown);
    d.settle();
    assert_eq!(d.app().c.d.p.tree.marked(), ids[..2]);
    // 1 つずつの操作は断る
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::D);
    d.settle();
    assert!(
        d.app().c.d.status.text.contains("select one"),
        "{}",
        d.app().c.d.status.text
    );
    d.key(egui::Key::Delete);
    assert_eq!(d.ids(), ids[2..]);
    d.undo();
    assert!(*d.app().c.d.doc.truth_ref() == start);
}

/// 群の最後の中身を外へ引くと、空になった群と一緒に、状態の表にあった群の移動も消える。何が消えたかを出し、Ctrl+Z で戻る
#[test]
fn flow_structure_an_emptied_group_says_what_went() {
    const P17: &str = "examples/projects/P17_zoom_three_groups.json";
    let mut d = Drive::quiet("emptied group", open(P17));
    let start = d.app().c.d.doc.truth_ref().clone();
    let first = d.ids()[0].clone();
    let inner = d.ids().into_iter().find(|id| d.path_of(id) == ["G2"]);
    d.drop_row(&inner.unwrap(), &first, 0.8);
    assert!(!d.row_shown("G2"));
    let states = &d.app().c.d.doc.truth_ref().states;
    assert!(states.iter().all(|s| !s.set.contains_key("G2")));
    let text = d.app().c.d.status.text.clone();
    assert!(
        text.contains("Groups removed with their settings: G2 (role zoom, shift in 3 states)"),
        "{text}"
    );
    d.undo();
    assert!(*d.app().c.d.doc.truth_ref() == start);
}

/// 木で選び集めた 2 つのレンズを右クリックで 1 つの面の並びにまとめ、面の表の右クリックで同じ所で分ける。系の面は変わらず、
/// どちらも 1 段で元に戻る
#[test]
fn flow_elements_are_merged_and_split() {
    let dir = std::env::temp_dir().join(format!("lb-flow-merge-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("two.json");
    let lens = |id: &str, r: f64| {
        json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": r, "t": 3, "medium": "N-BK7", "semi": 6}, {"radius": -r, "semi": 6}]}})
    };
    let air = |t: f64| json!({"type": "air", "t": t});
    let doc = json!({
        "wavelengths": [{"um": 0.5876}], "glass_catalogs": ["SCHOTT"],
        "aperture": {"type": "epd", "value": 5}, "fields": {"points": [[0, 0]]},
        "blocks": [lens("L1", 80.0), air(7.0), lens("L2", 60.0), air(40.0)]
    });
    std::fs::write(&file, doc.to_string()).unwrap();
    let mut d = Drive::quiet("merge and split", open(&file.display().to_string()));
    let start = d.app().c.d.doc.truth_ref().clone();
    let faces = |d: &Drive| -> Vec<(f64, f64, String)> {
        let rows = &d.app().c.d.sys.ld_rows;
        rows.iter()
            .map(|r| (r.r, r.t, r.material.clone()))
            .collect()
    };
    let was = faces(&d);
    d.press_row("L1");
    d.press_row_with("L2", egui::Modifiers::COMMAND);
    d.right_click_row("L2");
    d.press("Merge into one element");
    assert_eq!(d.ids(), ["L1"]);
    assert_eq!(d.elem(), Some("L1"));
    assert_eq!(d.block_of("L1")["surfaces"].as_array().unwrap().len(), 4);
    assert_eq!(faces(&d), was);
    assert_eq!(d.app().c.undo_list(true).len(), 1);
    let j = d.app().c.d.sys.elem_blocks[0].1[0][0];
    d.right_click(&format!("Surface {} Radius", j + 1));
    d.press("Split the element after this surface");
    assert_eq!(d.ids().len(), 2);
    assert_eq!(d.block_of("L1")["surfaces"].as_array().unwrap().len(), 2);
    assert_eq!(faces(&d), was);
    d.undo();
    assert_eq!(d.ids(), ["L1"]);
    d.undo();
    assert!(*d.app().c.d.doc.truth_ref() == start);
}

/// 状態の行の右クリック: 「名前の変更…」で、その状態だけを指す設定ごと名前が変わり、「外す」で消える。元に戻せる
#[test]
fn flow_structure_state_menu() {
    let mut d = Drive::quiet("state menu", open(P17));
    let names = |d: &Drive| -> Vec<String> {
        let p = d.app().c.d.doc.truth_ref();
        p.states.iter().map(|s| s.name.clone()).collect()
    };
    let was = names(&d);
    d.right_click_row("State tele");
    d.press("Rename…");
    d.expect("Rename tele", "the name did not open");
    // 使っている名前は断る
    d.type_cell(&was[0]);
    let want = format!("There is already a state named {}", was[0]);
    assert!(d.texts().contains(&want), "{:?}", d.texts());
    d.type_enter("long end");
    assert!(
        names(&d).contains(&"long end".to_string()) && !names(&d).contains(&"tele".to_string())
    );
    d.undo();
    assert_eq!(names(&d), was);
    d.right_click_row("State tele");
    d.press("Remove");
    assert_eq!(names(&d).len(), was.len() - 1);
    assert!(!names(&d).contains(&"tele".to_string()));
    d.undo();
    assert_eq!(names(&d), was);
}

/// インポートした .zmx の要素を、面の表の右クリックで空気の所で 2 つに分ける。系の面は変わらず、1 段で元に戻る
#[test]
fn flow_an_import_is_split() {
    let dir = std::env::temp_dir().join(format!("lb-flow-split-import-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/projects/P0");
    std::fs::copy(format!("{root}/expanded.zmx"), dir.join("a.zmx")).unwrap();
    let file = dir.join("p.json");
    let doc = json!({
        "wavelengths": [{"um": 0.5876}], "glass_catalogs": ["SCHOTT"],
        "aperture": {"type": "epd", "value": 5}, "fields": {"points": [[0, 0]]},
        "blocks": [{"type": "import", "id": "Z", "stop": 0,
            "source": {"file": {"path": "a.zmx"}}}]
    });
    std::fs::write(&file, doc.to_string()).unwrap();
    let mut d = Drive::quiet("split import", open(&file.display().to_string()));
    let start = d.app().c.d.doc.truth_ref().clone();
    let faces = |d: &Drive| -> Vec<(f64, f64, String)> {
        let rows = &d.app().c.d.sys.ld_rows;
        rows.iter()
            .map(|r| (r.r, r.t, r.material.clone()))
            .collect()
    };
    let was = faces(&d);
    d.press_row("Z");
    let j = d.app().c.d.sys.elem_blocks[0].1[0][0];
    d.right_click(&format!("Surface {} Radius", j + 2));
    d.press("Split the element after this surface");
    assert_eq!(d.ids().len(), 2, "{}", d.app().c.d.status.text);
    assert_eq!(d.block_of("Z")["source"]["file"]["to"], 3);
    assert_eq!(faces(&d), was);
    d.undo();
    assert!(*d.app().c.d.doc.truth_ref() == start);
}
