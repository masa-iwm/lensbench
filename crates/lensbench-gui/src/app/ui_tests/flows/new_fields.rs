//! 組合せの合流・グローバル座標に置く BS・光束の折り返しの並び、系の設定のガラス置換テンプレート

use super::*;

/// 見本 P20（マッハツェンダー）: 反射の腕の端に BS2 の口 D へ入る合流、BS2 はグローバル座標に置いてある
const P20: &str = "examples/projects/P20_mach_zehnder.json";

impl Drive {
    /// 組合せの図で、今の経路の要素 id をポインタで押して選ぶ
    pub(super) fn select_element(&mut self, id: &str) {
        let ids = self.app().c.d.doc.view().ids();
        let k = ids
            .iter()
            .position(|x| x == id)
            .unwrap_or_else(|| panic!("[{}] {id} is not on the path: {ids:?}", self.flow));
        self.go_to(crate::layout::Area::Figure);
        let p = self
            .app()
            .c
            .d
            .p
            .combo_view
            .mid(k)
            .unwrap_or_else(|| panic!("[{}] {id} is not drawn in the figure", self.flow));
        self.click_at(p);
        assert_eq!(
            self.app().c.d.p.combo_view.sel(),
            Some(k),
            "[{}] {id} was not selected",
            self.flow
        );
    }

    /// 文言 anchor の部品（行の札）と同じ高さで一番近い label の部品を押す（行ごとに同じ名前のボタンがあるとき）
    pub(super) fn press_in_row(&mut self, label: &str, anchor: &str) {
        let a = self.find(anchor, None);
        let r = self.target(
            &format!("{label:?} in the row of {anchor:?}"),
            named(label, None),
            |v| {
                (0..v.len())
                    .filter(|&i| v[i].center().x > a.left())
                    .min_by(|&x, &y| {
                        let d = |i: usize| {
                            (v[i].center().y - a.center().y).abs() * 100.0
                                + (v[i].center().x - a.center().x).abs()
                        };
                        d(x).total_cmp(&d(y))
                    })
            },
        );
        self.click_at(r.center());
    }

    /// 要素 id のブロック（基本の値）
    pub(super) fn block_of(&self, id: &str) -> serde_json::Value {
        let t = self.app().c.d.doc.truth_ref();
        lensbench_docedit::doc_edit::pick_in(t, id)
            .expect("element")
            .block_json()
    }
}

/// 合流: 経路を RT にして図の合流を押す → 入る BS と口の一覧で変える → 合流の要素に入る。元の値に戻すと元の系
#[test]
fn flow_combo_join() {
    let mut d = Drive::new("join", open(P20));
    let before = d.app().c.d.doc.project_now();
    d.choose("Path", 0, "RT");
    assert_eq!(
        d.app().c.d.doc.truth_ref().path.as_deref(),
        Some("RT"),
        "[join] the path was not set"
    );
    d.select_element("B1");
    d.choose("Port", 0, "A");
    assert_eq!(d.block_of("B1")["port"], "a", "[join] {}", d.block_of("B1"));
    d.choose("Join BS", 0, "BS1");
    assert_eq!(
        d.block_of("B1")["splitter"],
        "BS1",
        "[join] {}",
        d.block_of("B1")
    );
    d.expect("Port", "the fields went away after choosing in a list");
    d.choose("Join BS", 0, "BS2");
    d.choose("Port", 0, "D");
    d.choose("Path", 0, "Default");
    assert_eq!(d.app().c.d.doc.project_now(), before, "[join] not back");
}

/// 合流を足す: BS1 の反射の腕の合流を ✖ で外し、腕の「＋」のメニューの「Join a BS」で足し直す
#[test]
fn flow_combo_join_add() {
    let mut d = Drive::new("join add", open(P20));
    d.select_element("BS1");
    // BS1 の反射の腕（口 C の先）の要素
    let arm = |d: &Drive| {
        let t = d.app().c.d.doc.truth_ref();
        let b = serde_json::to_value(
            lensbench_project::doc_ops::find_block(&t.blocks, "BS1").expect("BS1"),
        )
        .unwrap();
        b["ports"]["c"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|x| x["type"] != "air")
            .cloned()
            .collect::<Vec<_>>()
    };
    assert!(
        arm(&d).last().is_some_and(|b| b["type"] == "join"),
        "[join add] {:?}",
        arm(&d).len()
    );
    d.press("Remove Join BS2 port D");
    assert!(
        !arm(&d).iter().any(|b| b["type"] == "join"),
        "[join add] the join was not removed"
    );
    d.press("Add Beyond port C (reflected)");
    d.press("Join a BS");
    let a = arm(&d);
    assert!(
        a.last()
            .is_some_and(|b| b["type"] == "join" && b["splitter"] == "BS1"),
        "[join add] the join was not added: {a:?}"
    );
}

/// グローバル座標に置く: 図の BS2 を押す → 切ると `at` が消える → 入れ直すと今の置き方の `at` → 原点 z を打つ
#[test]
fn flow_combo_bs_global() {
    let mut d = Drive::new("bs global", open(P20));
    d.select_element("BS2");
    let o = |d: &Drive| -> Option<Vec<f64>> {
        d.block_of("BS2")["at"]["o"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x.as_f64()).collect())
    };
    let was = o(&d).expect("BS2 is placed in global coordinates in the sample");
    d.press("Place in global coordinates");
    assert_eq!(o(&d), None, "[bs global] at was not removed");
    d.press("Place in global coordinates");
    d.settle();
    let now = o(&d).expect("[bs global] at was not written again");
    assert!(
        now.iter().zip(&was).all(|(a, b)| (a - b).abs() < 1e-6),
        "[bs global] {now:?} != {was:?}"
    );
    d.type_into("Origin z", 0, "90");
    assert_eq!(
        o(&d).map(|v| v[2]),
        Some(90.0),
        "[bs global] {}",
        d.block_of("BS2")
    );
}

/// 鏡をグローバル座標に置く: 図の M1（折り曲げた鏡）を押す → 入れると今の置き方の `at` で `fold` が外れ、鏡は同じ所 →
/// 切ると `at` が消える
#[test]
fn flow_combo_mirror_global() {
    let mut d = Drive::new("mirror global", open(P20));
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let frames = |d: &Drive| {
        let env = lensbench_project::Env::in_dir(
            &root.join("examples/projects"),
            &[root.join("tests/glass")],
            None,
        );
        lensbench_project::block_frames(d.app().c.d.doc.truth_ref(), &env, None).unwrap()["M1"]
    };
    let was = frames(&d);
    d.select_element("M1");
    assert!(
        d.block_of("M1")["at"].is_null(),
        "[mirror global] M1 has no at in the sample"
    );
    d.press("Place in global coordinates");
    d.settle();
    let b = d.block_of("M1");
    let o: Vec<f64> = b["at"]["o"].as_array().map_or(Vec::new(), |a| {
        a.iter().filter_map(|x| x.as_f64()).collect()
    });
    assert_eq!(o.len(), 3, "[mirror global] at was not written: {b}");
    assert!(
        b["fold"].is_null(),
        "[mirror global] fold was not removed: {b}"
    );
    let now = frames(&d);
    assert!(
        (0..3).all(|i| (now.o[i] - was.o[i]).abs() < 1e-6 && (now.tilt[i] - was.tilt[i]).abs() < 1e-6),
        "[mirror global] M1 moved: {was:?} {now:?}"
    );
    d.press("Place in global coordinates");
    assert!(
        d.block_of("M1")["at"].is_null(),
        "[mirror global] at was not removed"
    );
}

/// 光束の折り返し: 光束を足す → 折り返す玉を選ぶ → 「+」で次の折り返し → 2 つ目の玉を選ぶ
#[test]
fn flow_combo_beam_turns() {
    let mut d = Drive::new("beam turns", open("examples/projects/P18_swap_two.json"));
    let lenses = lensbench_docedit::beam_doc::lens_ids(d.app().c.d.doc.truth_ref());
    assert!(lenses.len() >= 2, "{lenses:?}");
    d.add_thing("Beam");
    d.choose("Turn back at", 0, &lenses[1]);
    let turn = |d: &Drive| d.app().c.d.doc.truth_ref().beams[0].turn.clone();
    assert_eq!(turn(&d).len(), 1, "[beam turns] the turn was not set");
    d.press_in_row("+", "Turn back at");
    assert_eq!(
        turn(&d).len(),
        2,
        "[beam turns] the second turn was not added"
    );
    d.choose("Turn 2 at", 0, &lenses[0]);
    let t = turn(&d);
    assert_eq!(
        (t[0].block.as_str(), t[1].block.as_str()),
        (lenses[1].as_str(), lenses[0].as_str()),
        "[beam turns] {t:?}"
    );
    d.expect("Beam name", "the beam settings are gone");
}

/// ガラス置換のテンプレート: タブ「定義」で選ぶ → 使う → 相対価格の上限を打つ → 系の設定に入る
#[test]
fn flow_glass_template() {
    let mut d = Drive::new(
        "glass template",
        open("examples/projects/P6_states_focus_group.json"),
    );
    d.menu(&["System", "Definitions"]);
    d.press("Glass substitution template");
    d.press("Use the template");
    d.type_into("Max", 0, "2.5");
    let g = d.app().c.d.doc.truth_ref().glass_template;
    assert!(
        g.enabled && g.check[0] && g.max[0] == 2.5,
        "[glass template] {g:?}"
    );
    // システムの設定には、使っている印とタブを開くボタンだけが残る
    d.menu(&["System", "Aperture and stop"]);
    d.expect("Open the definitions", "no button to the definitions");
}

/// ZPL マクロ: 系の設定の見出しを開く → 文の欄を押して書き換える → 組合せに入る（誤りの行の表示は sysset::macros の試験）
#[test]
fn flow_zpl_macros() {
    let mut d = Drive::new(
        "zpl macros",
        open("examples/projects/P6_states_focus_group.json"),
    );
    // 見本にマクロのソルブは無いので、組合せにマクロを 1 つ置いてから（欄はマクロがあるときだけ出る）
    d.h.state_mut().c.d.doc.edit_truth(|p| {
        p.macros = vec![lensbench_core::zpl_solve::Macro::unparsed(
            "M1",
            "x = 1\nSOLVERETURN x",
        )]
    });
    d.h.run_steps(2);
    d.menu(&["System", "Aperture and stop"]);
    d.press("ZPL macros (1)");
    // 文の欄は複数行の欄（Ctrl+A で全部を選んで打ち替える）
    let r = d.find("1. M1", Some(egui::accesskit::Role::MultilineTextInput));
    d.click_at(r.center());
    d.type_enter("SOLVERETURN (");
    let src = d.app().c.d.doc.truth_ref().macros[0]
        .source
        .as_str()
        .to_string();
    assert!(src.starts_with("SOLVERETURN ("), "[zpl macros] {src:?}");
    d.expect("ZPL macros (1)", "the section closed");
}

/// 系の表の膜を写す: タブ「定義」の「システムの表から写す」で系の表の膜を読む → 先頭（BP550、
/// 帯域フィルタで定義）を上書きすると表の種類になる。写した表は「写し済み」で押せない
#[test]
fn flow_copy_system_table_coating() {
    let mut d = Drive::new(
        "copy table coating",
        open("tests/filter_os/curve_table.json"),
    );
    d.menu(&["System", "Definitions"]);
    d.press("Copy from the system's tables");
    d.settle();
    d.expect("Copied", "the table coating TB is not marked as copied");
    let x = d.nth_rect("Overwrite", 0);
    d.click_at(x.center());
    let c = &d.app().c.d.doc.truth_ref().coatings;
    assert!(
        matches!(&c["BP550"], lensbench_project::filter::CoatSpec::Table { rows, .. } if !rows.is_empty()),
        "[copy table coating] {:?}",
        c["BP550"]
    );
    d.expect("Copied", "the list closed after copying");
}

/// コーティングの定義: タブ「定義」で足す → 名前を打って Enter で変える → 種類を変える → 使われている名前は断る → 消す
#[test]
fn flow_coating_definitions() {
    let mut d = Drive::new(
        "coating definitions",
        open("examples/projects/P6_states_focus_group.json"),
    );
    let names = |d: &Drive| -> Vec<String> {
        let p = d.app().c.d.doc.truth_ref();
        p.coatings.keys().cloned().collect()
    };
    d.menu(&["System", "Definitions"]);
    d.press("＋ Add coating");
    d.press("＋ Add coating");
    assert_eq!(names(&d), ["FILTER1", "FILTER2"], "[coating definitions]");
    d.press("FILTER1");
    d.type_into("Coating name", 0, "BP");
    assert_eq!(names(&d), ["BP", "FILTER2"], "[coating definitions]");
    // 名前を変えた物を選んだまま、種類を変えられる
    d.choose("Type", 0, "Bandpass");
    let c = &d.app().c.d.doc.truth_ref().coatings;
    let bp = matches!(
        &c["BP"],
        lensbench_project::filter::CoatSpec::Bandpass { .. }
    );
    assert!(bp, "[coating definitions] {c:?}");
    d.type_into("Coating name", 0, "FILTER2");
    assert_eq!(names(&d), ["BP", "FILTER2"], "[coating definitions]");
    d.press("Delete this coating");
    assert_eq!(names(&d), ["FILTER2"], "[coating definitions]");
    d.expect("Edge [nm]", "the remaining coating is not shown");
}

/// 膜の無い BS の分け方を「膜」に: 見本 P20 の BS を図で選ぶ → 膜を選ぶ → 名前の欄が出て、名前が無い間は同じ分岐比で計算する →
/// 名前を書くと膜になる → 名前を消しても欄は残る
#[test]
fn flow_bs_split_by_coating() {
    let mut d = Drive::new("bs split by coating", open(P20));
    d.select_element("BS1");
    let ratio = d.block_of("BS1")["ratio"].clone();
    d.choose("Split", 0, "Coating");
    d.settle();
    let b = d.block_of("BS1");
    assert_eq!((&b["coat"], &b["ratio"]), (&json!(""), &ratio), "{b}");
    d.type_into("no coating", 0, "I.s=0.3,p=0.4");
    d.settle();
    let b = d.block_of("BS1");
    assert_eq!(b["coat"], "I.s=0.3,p=0.4", "{b}");
    assert!(b.get("ratio").is_none(), "{b}");
    assert_eq!(d.app().test_state()["status_error"], false);
    d.type_into("no coating", 0, "");
    d.settle();
    assert_eq!(d.block_of("BS1")["coat"], "");
    d.expect("no coating", "the coating field is gone");
}

/// カタログの BS をカタログから外す: 見本 P5 の後ろにカタログの BS（LBP の BS-127）を置く → 図で選ぶ →
/// 「カタログから外す」→ 出どころが消え、BS の欄は前と同じ値、系は誤りなく組み直る。元に戻すで出どころが戻る
#[test]
fn flow_catalog_bs_detach() {
    let mut d = Drive::new(
        "catalog bs detach",
        open("examples/projects/P5_triplet_blocks.json"),
    );
    let cat = root().join("examples/lenses/LBP/parts.json");
    let u = lensbench_project::UserRef {
        path: cat.display().to_string(),
        item: "BS-127".into(),
    };
    let p = crate::combo::Block::catalog_splitter(lensbench_project::PartSource::User(u));
    let bs0 = p.bs();
    {
        let n = d.app().c.d.doc.view().len();
        d.h.state_mut()
            .c
            .d
            .doc
            .apply_cat(lensbench_gui_model::catalog::CatEdit::Fig {
                edits: vec![lensbench_docedit::fig_edit::FigEdit::Insert {
                    at: n,
                    pick: Box::new(p),
                    air: 10.0,
                    split: false,
                    lock: false,
                }],
                refocus: false,
            });
    }
    d.settle();
    let ids = d.app().c.d.doc.view().ids();
    let id = ids.last().cloned().expect("ids");
    d.select_element(&id);
    let k = ids.len() - 1;
    let gen = d.app().c.d.sys_gen;
    d.press("Detach from catalog");
    d.settle();
    let el = |d: &Drive| d.app().c.d.doc.picks()[k].clone();
    assert!(
        el(&d).splitter_source().is_none(),
        "{}",
        el(&d).block_json()
    );
    assert_eq!(el(&d).bs(), bs0);
    assert_eq!(el(&d).block_json()["size"], 12.7, "{}", el(&d).block_json());
    assert_eq!(
        d.app().test_state()["status_error"],
        false,
        "{}",
        d.app().test_state()
    );
    assert!(d.app().c.d.sys_gen > gen, "[catalog bs detach] not rebuilt");
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert!(el(&d).splitter_source().is_some());
}

/// プリズムの要素: 見本 P5 の後ろに「追加」と同じ既定のプリズム（直角プリズム）を置く → 図で選ぶ → 種類を
/// コーナーキューブ・ダハに替える。替えた種類で書けない項目は消え（ダハはガラスなし）、系は誤りなく組み直る
#[test]
fn flow_prism_fields() {
    let mut d = Drive::new(
        "prism fields",
        open("examples/projects/P5_triplet_blocks.json"),
    );
    {
        let p = crate::combo::Block::new(crate::combo::ElemKind::Prism);
        let n = d.app().c.d.doc.view().len();
        d.h.state_mut()
            .c
            .d
            .doc
            .apply_cat(lensbench_gui_model::catalog::CatEdit::Fig {
                edits: vec![lensbench_docedit::fig_edit::FigEdit::Insert {
                    at: n,
                    pick: Box::new(p),
                    air: 10.0,
                    split: false,
                    lock: false,
                }],
                refocus: false,
            });
    }
    d.settle();
    let ids = d.app().c.d.doc.view().ids();
    let id = ids.last().cloned().expect("ids");
    d.select_element(&id);
    let k = ids.len() - 1;
    let el = |d: &Drive| d.app().c.d.doc.picks()[k].block_json();
    assert_eq!(el(&d)["glass"], "N-BK7", "{}", el(&d));
    let gen = d.app().c.d.sys_gen;
    d.choose("Prism kind", 0, "Corner cube");
    assert_eq!(el(&d)["kind"], "corner_cube", "{}", el(&d));
    assert_eq!(el(&d)["glass"], "N-BK7", "{}", el(&d));
    let ok = |d: &Drive| {
        assert_eq!(
            d.app().test_state()["status_error"],
            false,
            "{}",
            d.app().test_state()
        );
    };
    ok(&d);
    assert!(d.app().c.d.sys_gen > gen, "[prism fields] not rebuilt");
    d.choose("Prism kind", 0, "Roof (hollow)");
    assert_eq!(el(&d)["kind"], "roof", "{}", el(&d));
    assert!(el(&d).get("glass").is_none(), "{}", el(&d));
    ok(&d);
}

/// プリズムの形の置き方: 見本 P5 の後ろに既定の直角プリズムを置く → 図で選ぶ → 形の置き方の欄（ロール・回転 x・y・
/// オフセット、光軸が従う）の回転 x に 10 を入れると `rotate` に書かれ、系は誤りなく組み直る
#[test]
fn flow_prism_rotate() {
    let mut d = Drive::new(
        "prism rotate",
        open("examples/projects/P5_triplet_blocks.json"),
    );
    {
        let p = crate::combo::Block::new(crate::combo::ElemKind::Prism);
        let n = d.app().c.d.doc.view().len();
        d.h.state_mut()
            .c
            .d
            .doc
            .apply_cat(lensbench_gui_model::catalog::CatEdit::Fig {
                edits: vec![lensbench_docedit::fig_edit::FigEdit::Insert {
                    at: n,
                    pick: Box::new(p),
                    air: 10.0,
                    split: false,
                    lock: false,
                }],
                refocus: false,
            });
    }
    d.settle();
    let ids = d.app().c.d.doc.view().ids();
    let id = ids.last().cloned().expect("ids");
    d.select_element(&id);
    let k = ids.len() - 1;
    d.expect("Rotate x", "the prism has axis-following rotation fields");
    let gen = d.app().c.d.sys_gen;
    d.type_into("Rotate x", 0, "10");
    let el = d.app().c.d.doc.picks()[k].block_json();
    assert_eq!(el["rotate"], serde_json::json!([10.0, 0.0]), "{el}");
    assert_eq!(
        d.app().test_state()["status_error"],
        false,
        "{}",
        d.app().test_state()
    );
    assert!(d.app().c.d.sys_gen > gen, "[prism rotate] not rebuilt");
}

/// カタログのプリズムをカタログから外す: 見本 P5 の後ろにカタログの直角プリズム（LBP の RAP-10）を置く → 図で
/// 選ぶ →「カタログから外す」→ 出どころが消え、品の形（脚 10 mm・N-BK7）がブロックに写る。元に戻すで出どころが戻る
#[test]
fn flow_catalog_prism_detach() {
    let mut d = Drive::new(
        "catalog prism detach",
        open("examples/projects/P5_triplet_blocks.json"),
    );
    let cat = root().join("examples/lenses/LBP/parts.json");
    let u = lensbench_project::UserRef {
        path: cat.display().to_string(),
        item: "RAP-10".into(),
    };
    let p = crate::combo::Block::catalog_prism(lensbench_project::PartSource::User(u));
    let s0 = p.prism().expect("prism");
    assert_eq!((s0.size, s0.glass.as_str()), (10.0, "N-BK7"));
    {
        let n = d.app().c.d.doc.view().len();
        d.h.state_mut()
            .c
            .d
            .doc
            .apply_cat(lensbench_gui_model::catalog::CatEdit::Fig {
                edits: vec![lensbench_docedit::fig_edit::FigEdit::Insert {
                    at: n,
                    pick: Box::new(p),
                    air: 10.0,
                    split: false,
                    lock: false,
                }],
                refocus: false,
            });
    }
    d.settle();
    let ids = d.app().c.d.doc.view().ids();
    let id = ids.last().cloned().expect("ids");
    d.select_element(&id);
    let k = ids.len() - 1;
    d.press("Detach from catalog");
    d.settle();
    let el = |d: &Drive| d.app().c.d.doc.picks()[k].clone();
    assert!(el(&d).prism_source().is_none(), "{}", el(&d).block_json());
    assert_eq!(el(&d).prism(), Some(s0));
    assert_eq!(el(&d).block_json()["size"], 10.0, "{}", el(&d).block_json());
    assert_eq!(
        d.app().test_state()["status_error"],
        false,
        "{}",
        d.app().test_state()
    );
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert!(el(&d).prism_source().is_some());
}

/// カタログのナイフエッジを置く: 見本 P5 の後ろに LBP の KEM-10 を足す → 稜をずらした offset が書かれ、系が誤りなく
/// 組み直る（offset が無いと光軸が稜に当たって誤りになる）
#[test]
fn flow_catalog_knife_edge() {
    let mut d = Drive::new(
        "catalog knife edge",
        open("examples/projects/P5_triplet_blocks.json"),
    );
    let cat = root().join("examples/lenses/LBP/parts.json");
    let u = lensbench_project::UserRef {
        path: cat.display().to_string(),
        item: "KEM-10".into(),
    };
    let p = crate::combo::Block::catalog_prism(lensbench_project::PartSource::User(u));
    let gen = d.app().c.d.sys_gen;
    {
        let n = d.app().c.d.doc.view().len();
        d.h.state_mut()
            .c
            .d
            .doc
            .apply_cat(lensbench_gui_model::catalog::CatEdit::Fig {
                edits: vec![lensbench_docedit::fig_edit::FigEdit::Insert {
                    at: n,
                    pick: Box::new(p),
                    air: 10.0,
                    split: false,
                    lock: false,
                }],
                refocus: false,
            });
    }
    d.settle();
    let k = d.app().c.d.doc.view().len() - 1;
    let el = d.app().c.d.doc.picks()[k].block_json();
    assert!(el["offset"][1].as_f64().is_some_and(|y| y < 0.0), "{el}");
    assert_eq!(
        d.app().test_state()["status_error"],
        false,
        "{}",
        d.app().test_state()
    );
    assert!(d.app().c.d.sys_gen > gen, "[knife edge] not rebuilt");
}

/// 軸外の鏡: 見本 P3 の折り曲げの鏡を図で選ぶ → R・コーニック・軸外 y を入れる → 軸外放物面鏡になり、fold は消えて系が
/// 誤りなく組み直る
#[test]
fn flow_off_axis_mirror() {
    let mut d = Drive::new("off-axis mirror", open("examples/projects/P3_fold.json"));
    let view = d.app().c.d.doc.view();
    let k = (0..view.len())
        .find(|&k| view.kind(k) == crate::combo::ElemKind::Mirror)
        .expect("mirror");
    let id = view.ids()[k].clone();
    d.select_element(&id);
    let gen = d.app().c.d.sys_gen;
    d.type_into("R", 0, "-50.8");
    d.type_into("Conic", 0, "-1");
    d.type_into("Off-axis y", 0, "50.8");
    let b = d.app().c.d.doc.picks()[k].block_json();
    assert_eq!(b["off_axis"], serde_json::json!([0.0, 50.8]), "{b}");
    assert!(b.get("fold").is_none(), "{b}");
    assert_eq!(b["surface"]["conic"], -1.0, "{b}");
    assert_eq!(
        d.app().test_state()["status_error"],
        false,
        "{}",
        d.app().test_state()
    );
    assert!(d.app().c.d.sys_gen > gen, "[off-axis mirror] not rebuilt");
}

/// 空の文書から両腕の干渉計（トワイマン・グリーン）を組む: BS を足す → 分岐をオン → ポート B と C の「＋」から
/// 往路を戻るミラー → どちらの腕の経路でも光が口 D へ戻る。分岐をオフにすると、消えた C の腕を知らせ、元に戻すと戻る
#[test]
fn flow_twyman_green_from_an_empty_document() {
    use lensbench_gui_model::add::Add;
    use lensbench_project::Block;
    let mut d = Drive::quiet("twyman-green", Args::default());
    d.h.set_size(egui::vec2(1280.0, 820.0));
    d.settle();
    d.press("Add to the system");
    let bs = Add::Element(lensbench_docedit::elem::ElemKind::Splitter).label();
    d.press_role(&bs, egui::accesskit::Role::Button);
    d.settle();
    let id = d.app().c.d.doc.view().ids().last().unwrap().clone();
    d.select_element(&id);
    d.press("Elements beyond ports (branch)");
    d.settle();
    for port in ["Beyond port B (transmitted)", "Beyond port C (reflected)"] {
        d.press(&format!("Add {port}"));
        d.press_role("Mirror", egui::accesskit::Role::Button);
        d.settle();
        assert_eq!(
            d.app().test_state()["status_error"],
            false,
            "[twyman-green] {port}: {}",
            d.app().test_state()["status"]
        );
    }
    let arms = |d: &Drive| -> [Vec<String>; 2] {
        let t = d.app().c.d.doc.truth_ref();
        let spec = (t.blocks.iter())
            .find_map(|b| match b {
                Block::Splitter { spec, .. } => Some(spec),
                _ => None,
            })
            .expect("splitter");
        [&spec.ports.b, &spec.ports.c].map(|l| {
            assert!(
                l.is_empty() || matches!(l.last(), Some(Block::Mirror { back: true, .. })),
                "[twyman-green] {l:?}"
            );
            (l.iter().map(|b| b.id().to_string()))
                .filter(|x| !x.is_empty())
                .collect()
        })
    };
    // 光を戻すミラーで終わった枝には足せない: ＋ の代わりに終わりだと書く（D にはまだ足せる）
    let ends = d
        .texts()
        .iter()
        .filter(|t| *t == "Ends at a mirror")
        .count();
    assert_eq!(ends, 2, "[twyman-green] {:?}", d.texts());
    assert!(!d.shown("Add Beyond port B (transmitted)"));
    let [b, c] = arms(&d);
    assert_eq!((b.len(), c.len()), (1, 1), "[twyman-green] {b:?} {c:?}");
    for (path, m) in [("TR", &b[0]), ("RT", &c[0])] {
        d.choose("Path", 0, path);
        d.settle();
        let s = d.app().test_state();
        assert_eq!(s["status_error"], false, "[twyman-green] {path}: {s}");
        assert!(
            d.app().c.d.doc.view().ids().contains(m),
            "[twyman-green] {path} does not reach {m}"
        );
    }
    d.choose("Path", 0, "TR");
    d.select_element(&id);
    let mark = d.app().c.d.doc.mark_ref();
    d.press("Elements beyond ports (branch)");
    d.settle();
    let s = d.app().test_state();
    let text = s["status"].as_str().unwrap();
    assert!(
        text.contains("beyond the other ports were removed") && text.contains(&c[0]),
        "[twyman-green] {text}"
    );
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert!(d.app().c.d.doc.is_at(&mark), "[twyman-green] undo");
}
