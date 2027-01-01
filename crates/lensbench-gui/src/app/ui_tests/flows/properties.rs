//! プロパティの欄の型: 節の開け閉めは物を選び直しても残る。見出しの「…」は木の右クリックと同じ操作

use super::*;
use lensbench_docedit::selection::Pick;

const P5: &str = "examples/projects/P5_triplet_blocks.json";
const MORE: &str = "More for the selected item";

/// 節「置き方」をたたむと、別の要素を選んでもたたんだまま。もう一度押すと開く
#[test]
fn flow_property_sections_stay_folded() {
    let mut d = Drive::quiet("property sections", open(P5));
    let ids = d.view_ids();
    d.select_element(&ids[0]);
    d.expect("Gap after", "the section is open");
    d.press("Placement");
    d.h.run_steps(8);
    assert!(!d.shown("Gap after"), "[property sections] not folded");
    d.select_element(&ids[1]);
    d.h.run_steps(8);
    assert!(!d.shown("Gap after"), "[property sections] opened again");
    d.press("Placement");
    d.h.run_steps(8);
    d.expect("Gap after", "not opened");
}

/// 見出しの「…」: 要素の複製・保存・差し替え・削除（1 段の編集で元に戻る）。何も選んでいなければ出ない
#[test]
fn flow_property_more_menu() {
    let mut d = Drive::quiet("property menu", open(P5));
    assert!(!d.shown(MORE));
    let ids = d.view_ids();
    d.select_element(&ids[1]);
    d.press(MORE);
    d.press("Duplicate");
    assert_eq!(d.view_ids().len(), ids.len() + 1);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert_eq!(d.view_ids(), ids);
    d.select_element(&ids[1]);
    d.press(MORE);
    d.press("Replace from the catalog…");
    assert!(
        d.app().c.d.status.text.starts_with("Choose a part"),
        "nothing tells what to do: {:?}",
        d.app().c.d.status.text
    );
    assert!(d.app().c.d.p.sel.elem() == Some(ids[1].as_str()));
    assert!(
        d.app().c.d.lay.areas.single_of(&Kind::Catalog).is_some(),
        "[property menu] no Parts panel"
    );
    d.press(MORE);
    d.press("Remove");
    assert_eq!(d.view_ids().len(), ids.len() - 1);
    assert!(!matches!(d.app().c.d.p.sel.pick(), Pick::Element(id) if *id == ids[1]));
    assert_eq!(d.app().test_state()["status_error"], false);
}

/// 群の「使う」を外すと中の要素が系から外れ、前の要素の「後ろの間隔」の下に次の面までの内訳が出る。状態を
/// 選んでいればその状態だけ、「OFF のとき」を空気にすると長さが残る
#[test]
fn flow_group_on_off() {
    use lensbench_gui_model::state_table::McEdit;
    let mut d = Drive::quiet(
        "group on off",
        open("examples/projects/P17_zoom_three_groups.json"),
    );
    let c = &mut d.h.state_mut().c;
    let mid = McEdit::Current(Some("mid".into()));
    c.d.p.states.pending.push(mid);
    assert!(c.apply_mc_edits());
    d.settle();
    let len = |d: &Drive| -> (usize, f64) {
        let r = &d.app().c.d.sys.ld_rows;
        (
            r.len(),
            r.iter().map(|x| x.t).filter(|t| t.is_finite()).sum(),
        )
    };
    // 説明の字は読み上げの値にある
    let told = |d: &mut Drive, t: &str| {
        d.go_to(lensbench_gui_base::frame::Area::Settings);
        d.settle();
        let at = (d.h).query_all(by().predicate(|n| n.value().is_some_and(|v| v == t)));
        assert!(at.count() > 0, "{t}");
    };
    let was = len(&d);
    d.select_element("G1");
    told(&mut d, "To the next surface: 42 mm");
    told(&mut d, "• Shift of group G2: 2 mm");
    let pick = |d: &mut Drive| {
        d.h.state_mut().c.d.p.sel.choose(Pick::Group("G2".into()));
        d.go_to(lensbench_gui_base::frame::Area::Settings);
        d.settle();
    };
    pick(&mut d);
    d.press("ON");
    d.settle();
    assert_eq!(d.app().test_state()["status_error"], false);
    let p = d.h.state_mut().c.d.doc.project();
    assert_eq!(p["states"][1]["set"]["G2"]["on"], false);
    assert_eq!(p["states"][0]["set"]["G2"].get("on"), None);
    let off = len(&d);
    assert_eq!(off.0, was.0 - 2);
    assert!((off.1 - (was.1 - 2.0)).abs() < 1e-9, "{off:?} {was:?}");
    d.select_element("G1");
    told(&mut d, "To the next surface: 66 mm");
    pick(&mut d);
    d.choose("When OFF", 0, "OFF leaves air");
    d.settle();
    let air = len(&d);
    assert!(
        air.0 == off.0 && (air.1 - was.1).abs() < 1e-9,
        "{air:?} {was:?}"
    );
}

impl Drive {
    /// プロパティの区画で、途中で折れた字と右で切れた字（小さい字の説明は折り返してよいので見ない。戻す印は見る）
    pub(super) fn folded(&self) -> Vec<String> {
        let ctx = &self.h.ctx;
        let small = egui::TextStyle::Small.resolve(&ctx.global_style()).size;
        let left = {
            let p = self.app().areas_ui.placed.as_ref().expect("placed");
            ctx.content_rect().right() - p.settings.extent()
        };
        let mut out = Vec::new();
        for c in &self.h.output().shapes {
            each_text(&c.shape, &mut |t| {
                let g = &t.galley;
                let r = t.visual_bounding_rect();
                let note = g
                    .job
                    .sections
                    .iter()
                    .all(|s| s.format.font_id.size <= small)
                    && g.text() != "↺";
                let cut = r.right() > c.clip_rect.right() + 0.5;
                // 小さい字は、文（表の見出しより長い字）が右で切れるのだけを見る。折り返すのはよい
                if note && !(cut && r.width() > 150.0)
                    || r.left() < left
                    || !c.clip_rect.intersects(r)
                {
                    return;
                }
                // 書いた字の長い文字の欄は、欄の中で送れる
                let field = c.clip_rect.width() > 120.0 && c.clip_rect.height() < 30.0;
                if note || g.rows.len() > 1 || g.elided || (cut && !field) {
                    out.push(g.text().to_string());
                }
            });
        }
        out
    }

    /// プロパティの区画を頭から終わりまで送りながら、折れた字を集める
    pub(super) fn folded_all(&mut self) -> Vec<String> {
        let size = self.h.ctx.content_rect();
        let p = egui::pos2(size.right() - 60.0, size.center().y);
        self.wheel(p, egui::vec2(0.0, 1e5));
        let mut out = self.folded();
        for _ in 0..12 {
            self.wheel(p, egui::vec2(0.0, -400.0));
            out.extend(self.folded());
        }
        out.sort();
        out.dedup();
        out
    }
}

/// 実行の設定: 既定の大きさの窓（1280×820）で、どの種類でも、入切の組を全部開いても、名前と値が途中で折れず、
/// 右で切れない（日本語・英語）
#[test]
fn flow_run_settings_do_not_fold() {
    let mut d = Drive::quiet(
        "run folds",
        open("examples/projects/P6_states_focus_group.json"),
    );
    d.h.set_size(egui::vec2(1280.0, 820.0));
    let p = &mut d.h.state_mut().c.d.p;
    for k in ["hammer", "best_asphere", "glass"] {
        p.opt.set.insert(k.into(), "true".into());
    }
    for k in ["radial", "inverse"] {
        p.tol.set.insert(k.into(), "true".into());
    }
    // メーカーごとの表は横に送るほど広い。それでもほかの行は見えている幅に収まる（表の見出しは小さい字なので見ない）
    p.tol.set.insert("catalog".into(), "true".into());
    p.tol.catalog_tols = vec![lensbench_gui_model::run_set::tol::catalog::VendorTol::default()];
    // 変えた欄には戻す印も付く
    for (k, v) in [("reference", "chief"), ("wedge_face", "back")] {
        p.tol.set.insert(k.into(), v.into());
    }
    let mut bad = Vec::new();
    for lang in [i18n::Lang::En, i18n::Lang::Ja] {
        i18n::set(lang);
        for k in lensbench_gui_model::menu::run_kinds() {
            d.h.state_mut().c.msgs.push(Msg::FocusKind(Kind::Run(k)));
            d.settle();
            // 迷光の角度の長い既定の並びは、欄の中では終わりを「…」に（全部は名前の説明に出る）
            // メーカーごとの表の空の升（—）は横に送って見る
            let long = |t: &String| !t.starts_with("0.0, 1.0, 2.0, 5.0, 10.0") && t != "—";
            bad.extend(
                d.folded_all()
                    .into_iter()
                    .filter(long)
                    .map(|t| format!("{k:?}: {t}")),
            );
        }
    }
    // 広い窓の公差も（表の幅で横に送る欄になる大きさ）
    d.h.state_mut()
        .c
        .msgs
        .push(Msg::FocusKind(Kind::Run(RunKind::Tolerance)));
    d.h.set_size(egui::vec2(1600.0, 1000.0));
    for lang in [i18n::Lang::En, i18n::Lang::Ja] {
        i18n::set(lang);
        d.settle();
        bad.extend(d.folded_all().into_iter().map(|t| format!("wide: {t}")));
    }
    i18n::set(i18n::Lang::En);
    assert!(bad.is_empty(), "[run folds] {bad:#?}");
}

/// システム・要素・面の欄も、同じ大きさの窓で折れず、右で切れない（日本語・英語）
#[test]
fn flow_object_fields_do_not_fold() {
    use lensbench_gui_model::add::Add;
    let mut d = Drive::quiet("object folds", open(P5));
    d.h.set_size(egui::vec2(1280.0, 820.0));
    d.settle();
    let mut bad = Vec::new();
    let mut look = |d: &mut Drive, what: String| {
        for lang in [i18n::Lang::En, i18n::Lang::Ja] {
            i18n::set(lang);
            d.settle();
            bad.extend(d.folded_all().into_iter().map(|t| format!("{what}: {t}")));
        }
        i18n::set(i18n::Lang::En);
        d.settle();
    };
    look(&mut d, "System".into());
    for row in [1, 2] {
        d.press(&format!("Surface {row} Thickness"));
        d.h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::Enter);
        d.settle();
        assert_eq!(
            d.app().c.settings_shown(),
            crate::app::settings_ui::Shown::Surface(row)
        );
        look(&mut d, format!("Surface {row}"));
    }
    for (a, _) in Add::ALL {
        if matches!(a, Add::File(_)) {
            continue;
        }
        d.press("Add to the system");
        d.press_role(&a.label(), egui::accesskit::Role::Button);
        d.settle();
        look(&mut d, format!("{a:?}"));
    }
    // 欄の多いシステム: 自動の絞り・有限の物体・条件で定める視野・アフォーカル
    drop(d);
    let mut d = Drive::quiet("object folds", open(P5));
    d.h.set_size(egui::vec2(1280.0, 820.0));
    let doc = &mut d.h.state_mut().c.d.doc;
    doc.edit_truth(|p| {
        let mut v = serde_json::to_value(&*p).unwrap();
        let blocks = v["blocks"].as_array_mut().unwrap();
        blocks.retain(|b| b["type"] != "stop");
        blocks.insert(0, serde_json::json!({"type": "stop", "semi": 5.0}));
        blocks.insert(1, serde_json::json!({"type": "air", "t": 5.0}));
        v["object_distance"] = 100.0.into();
        v["telecentric"] = true.into();
        v["afocal"] = true.into();
        v["afocal_unit"] = "arc_seconds".into();
        v["fields"] = serde_json::json!({"type": "solve", "points": [[0.0, 0.0]]});
        *p = serde_json::from_value(v).unwrap();
    });
    let p = d.app().c.d.doc.project_now();
    d.h.state_mut().c.build_combo(p);
    d.settle();
    d.expect(
        "Make the stop an element",
        "the stop is before the first element",
    );
    d.choose("Condition", 0, "Direction cosines: difference");
    d.settle();
    d.expect("Surface 2", "the condition of the fields");
    look(&mut d, "System with more".into());
    drop(d);
    // 分岐したビームスプリッターの口の先の並び
    for (file, id) in [("P21_dispersion_balance", "BS1"), ("P26_arm_stops", "BS")] {
        let mut d = Drive::quiet(
            "object folds",
            open(&format!("examples/projects/{file}.json")),
        );
        d.h.set_size(egui::vec2(1280.0, 820.0));
        d.settle();
        d.select_element(id);
        d.settle();
        d.expect(
            "Elements beyond ports (branch)",
            "the ports of the splitter",
        );
        look(&mut d, format!("{file} {id}"));
    }
    // 題の行の長い名前は幅に合わせて終わりを「…」にし、注意（⚠）の文は折り返す
    let free = [" · ", ": Surface finish on", ": ⚠ "];
    bad.retain(|t| !free.iter().any(|x| t.contains(x)));
    assert!(bad.is_empty(), "[object folds] {bad:#?}");
}

/// 数の欄を押して、字を変えずに Enter か Tab で離れるだけなら、見せている丸めた値を書かない。続けて Tab で通り過ぎる欄
/// （後ろの間隔の媒質など）にも、最初の候補を入れない
#[test]
fn flow_number_fields_keep_every_digit() {
    let mut d = Drive::quiet("number fields", open(P5));
    let ids = d.view_ids();
    d.select_element(&ids[0]);
    let x = 12.3456789012;
    d.type_into("Gap after", 0, &x.to_string());
    let was = d.h.state_mut().c.d.doc.truth();
    assert_eq!(d.app().c.d.doc.view().air(0), Some(x));
    for (key, n) in [
        (egui::Key::Enter, 1),
        (egui::Key::Tab, 1),
        (egui::Key::Tab, 12),
    ] {
        let r = d.find("Gap after", Some(egui::accesskit::Role::SpinButton));
        d.click_at(r.center());
        for _ in 0..n {
            d.h.key_press(key);
            d.settle();
        }
        let now = d.h.state_mut().c.d.doc.truth();
        let ops = lensbench_project::doc_ops::diff(&was, &now).unwrap();
        assert!(ops.is_empty(), "{key:?} × {n} changed the value: {ops:?}");
    }
}

/// 状態の表のセルで視野の種類を替えると、値も同じ光になるように換算する（状態ごとの焦点距離で。元に戻すは 1 段）。一緒に貼った
/// 値は、換算した値でなく貼った値になる
#[test]
fn flow_the_type_cells_of_the_states_convert_the_values() {
    use lensbench_gui_model::state_table::{Item, McEdit, SysQ, Val};
    let p17 = "examples/projects/P17_zoom_three_groups.json";
    let mut d = Drive::new("types in the table of states", open(p17));
    let set =
        |it: SysQ, st: Option<&str>, v: Val| McEdit::Set(Item::Sys(it), st.map(Into::into), v);
    let kind = |st: Option<&str>, i: usize| set(SysQ::FieldType, st, Val::Choice(i, &[]));
    let put = |d: &mut Drive, e: Vec<McEdit>| {
        let c = &mut d.h.state_mut().c;
        c.d.p.states.pending.extend(e);
        assert!(c.apply_mc_edits());
        d.settle();
    };
    let fields = |d: &Drive, st: &str| {
        let p = d.app().c.d.doc.truth_ref().with_state(st).unwrap();
        let most = p.fields.points.iter().map(|p| p[1]).fold(0.0, f64::max);
        (serde_json::json!(p.fields.kind), most)
    };
    let was = fields(&d, "tele");
    assert_eq!(was.0, "angle");
    let steps = d.app().c.undo_list(true).len();
    // 2 つの状態を角度から実像高に
    put(&mut d, vec![kind(Some("wide"), 3), kind(Some("tele"), 3)]);
    let (w, t) = (fields(&d, "wide"), fields(&d, "tele"));
    assert_eq!((&w.0, &t.0), (&"real_image_height".into(), &t.0));
    assert_eq!(fields(&d, "mid"), was);
    assert!((w.1 - was.1).abs() > 0.1 && t.1 > 1.2 * w.1, "{w:?} {t:?}");
    assert_eq!(d.app().c.undo_list(true).len(), steps + 1);
    d.press("Undo");
    d.settle();
    assert_eq!(
        (fields(&d, "wide"), fields(&d, "tele")),
        (was.clone(), was.clone())
    );
    // 基本の種類は、同じ種類を使う全部の状態で換算する。一緒に貼った値はそのまま
    let y = set(SysQ::FieldY(1), Some("mid"), Val::Num(0.25));
    put(&mut d, vec![kind(None, 3), y]);
    let (a, b) = (fields(&d, "wide"), fields(&d, "tele"));
    assert!(
        (a.1 - w.1).abs() < 1e-6 && (b.1 - t.1).abs() < 1e-6,
        "{a:?} {b:?}"
    );
    let mid = d.app().c.d.doc.truth_ref().with_state("mid").unwrap();
    assert_eq!(mid.fields.points[1][1], 0.25);
    assert_eq!(d.app().c.undo_list(true).len(), steps + 1);
}

/// 右の欄にレンズの群が出ていても（システムの設定を描いていなくても）、状態の表で替えた種類を換算する。組み直しを待つ間に
/// 文書を変えたら、前の文書の換算は当てずに知らせる
#[test]
fn flow_the_type_cells_convert_while_a_group_is_selected() {
    use lensbench_gui_model::state_table::{Item, McEdit, SysQ, Val};
    let p17 = "examples/projects/P17_zoom_three_groups.json";
    let mut d = Drive::new("types while a group is selected", open(p17));
    let ask = |d: &mut Drive, st: &str| {
        let it = Item::Sys(SysQ::FieldType);
        let c = &mut d.h.state_mut().c;
        let e = McEdit::Set(it, Some(st.into()), Val::Choice(3, &[]));
        c.d.p.states.pending.push(e);
        assert!(c.apply_mc_edits());
    };
    let kind = |d: &Drive, st: &str| {
        let p = d.app().c.d.doc.truth_ref().with_state(st).unwrap();
        serde_json::json!(p.fields.kind)
    };
    d.select_element("G1");
    d.settle();
    ask(&mut d, "tele");
    d.settle();
    assert_eq!(kind(&d, "tele"), "real_image_height");
    assert!(!d.app().c.d.p.sys_tables.kinds.req.busy);

    // 自動で組み直さない設定で、組んでいない変更があるとき: 先に組んでから換算する
    d.h.state_mut().c.d.hold_build = true;
    let rename = |d: &mut Drive, name: &str| {
        let op = serde_json::json!({"op": "set_project", "fields": {"name": name}});
        let c = &mut d.h.state_mut().c;
        c.apply_doc_ops(&[serde_json::from_value(op).unwrap()])
            .unwrap();
    };
    let stop_down = |d: &mut Drive, by: f64| {
        let doc = &mut d.h.state_mut().c.d.doc;
        doc.edit_truth(|p| p.aperture.value *= by);
    };
    stop_down(&mut d, 0.9);
    d.settle();
    ask(&mut d, "wide");
    d.settle();
    assert_eq!(kind(&d, "wide"), "real_image_height");

    // 送る前に文書が変わった
    ask(&mut d, "mid");
    rename(&mut d, "renamed");
    d.settle();
    assert_eq!(kind(&d, "mid"), "angle");
    assert_eq!(d.app().c.d.doc.name(), "renamed");
    assert!(!d.app().c.d.p.sys_tables.kinds.req.busy);
}
