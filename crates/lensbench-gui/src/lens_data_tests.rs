//! lens_data の試験（lens_data.rs から分けた）
use super::*;

/// 表を egui の画面で回す: 1 フレームずつ入力（events）を渡し、出た Act を集める（画面の振る舞いの試験）
fn drive(st: &mut LensData, rows: &[Row], frames: Vec<Vec<egui::Event>>) -> Vec<Act> {
    drive_with(st, rows, &[], &BTreeSet::new(), frames)
}

/// [`drive`]。ブロック（玉・群）とロックを渡す
fn drive_with(
    st: &mut LensData,
    rows: &[Row],
    blocks: &[Block],
    locked: &BTreeSet<String>,
    frames: Vec<Vec<egui::Event>>,
) -> Vec<Act> {
    let frames = frames.into_iter().map(|e| (e, &[][..])).collect();
    drive_glasses(st, rows, blocks, locked, frames)
}

/// [`drive_with`]。フレームごとにガラスカタログ（空なら読み込み中）を渡す
fn drive_glasses(
    st: &mut LensData,
    rows: &[Row],
    blocks: &[Block],
    locked: &BTreeSet<String>,
    frames: Vec<(Vec<egui::Event>, &[GlassChoice])>,
) -> Vec<Act> {
    let pf = &mut LensTable::default();
    drive_table(st, pf, rows, blocks, locked, frames)
}

/// [`drive_glasses`]。見せ方の好みも渡す
fn drive_table(
    st: &mut LensData,
    pf: &mut LensTable,
    rows: &[Row],
    blocks: &[Block],
    locked: &BTreeSet<String>,
    frames: Vec<(Vec<egui::Event>, &[GlassChoice])>,
) -> Vec<Act> {
    let ctx = egui::Context::default();
    let mut acts = Vec::new();
    for (events, glasses) in frames {
        let c = plain_ctx(rows, blocks, locked, glasses);
        // 修飾キーは押しているキーのもの（表は i.modifiers を見る）
        let modifiers = events
            .iter()
            .find_map(|e| match e {
                egui::Event::Key { modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or_default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 700.0),
            )),
            // egui 0.37 から修飾キーは RawInput の欄でなく出来事で渡す
            events: std::iter::once(egui::Event::ModifiersChanged(modifiers))
                .chain(events)
                .collect(),
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |root| {
            egui::CentralPanel::default().show(root, |u| {
                acts.extend(super::ui(u, st, pf, &c));
            });
        });
    }
    acts
}

/// 組合せの印・上書き・群の無い表の材料
fn plain_ctx<'a>(
    rows: &'a [Row],
    blocks: &'a [Block],
    locked: &'a BTreeSet<String>,
    glasses: &'a [GlassChoice],
) -> Ctx<'a> {
    Ctx {
        rows,
        built: true,
        blocks,
        spans: &[],
        locked,
        read_only: &|_, _| None,
        derived: &|_, _, _| false,
        bare: &|_| false,
        overridden: &|_, _| false,
        note: None,
        glasses,
        glasses_loaded: true,
        coats: glasses,
        groups: &[],
        macros: &[],
    }
}

fn key(k: egui::Key) -> egui::Event {
    egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

fn sample_rows() -> Vec<Row> {
    (0..5)
        .map(|j| Row {
            typ: "STANDARD".into(),
            stop: j == 1,
            t: 1.0 + j as f64,
            ..Default::default()
        })
        .collect()
}

#[test]
fn ui_typing_in_a_cell_then_enter_edits_it() {
    let rows = sample_rows();
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::T)),
        ..Default::default()
    };
    let mut frames = vec![vec![egui::Event::Text("7".into())]];
    frames.extend((0..3).map(|_| Vec::new()));
    frames.push(vec![key(egui::Key::Enter)]);
    frames.push(Vec::new());
    let acts = drive(&mut st, &rows, frames);
    assert!(
        acts.iter().any(|a| matches!(a,
            Act::Edit { j: 2, col: Col::T, value } if value.as_f64() == Some(7.0))),
        "{acts:?}"
    );
    assert!(st.edit.is_none(), "書き換えを閉じる");
}

#[test]
fn ui_paste_and_delete_keys() {
    let rows = sample_rows();
    // 貼り付け: 今のセルから下へ
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::T)),
        ..Default::default()
    };
    let acts = drive(
        &mut st,
        &rows,
        vec![vec![egui::Event::Paste("5\n6".into())]],
    );
    // 複数の行への貼り付けは 1 つの操作（元に戻すは 1 段）
    let [Act::Batch(inner)] = acts.as_slice() else {
        panic!("{acts:?}")
    };
    let edits: Vec<(usize, Option<f64>)> = inner
        .iter()
        .filter_map(|a| match a {
            Act::Fields { j, fields } => Some((*j, fields.get("t").and_then(Value::as_f64))),
            _ => None,
        })
        .collect();
    assert_eq!(edits, [(2, Some(5.0)), (3, Some(6.0))], "{acts:?}");
    // 物体面だけを Delete で消すのは断る（絞りの面は文書に当てるときに断る。flow_lens_data_delete_whole_lens）
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((0, Col::T)),
        ..Default::default()
    };
    let acts = drive(
        &mut st,
        &rows,
        vec![vec![key(egui::Key::Delete)], Vec::new()],
    );
    assert!(
        acts.iter().any(|a| matches!(a, Act::Refused(_))),
        "{acts:?}"
    );
}

fn key_mod(k: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

/// 6 面（0〜5）の表と、面 2〜3 の玉 L1
fn rows_and_lens() -> (Vec<Row>, Vec<Block>) {
    let rows: Vec<Row> = (0..6)
        .map(|j| Row {
            typ: "STANDARD".into(),
            stop: j == 1,
            t: 1.0 + j as f64,
            ..Default::default()
        })
        .collect();
    let blocks = vec![Block {
        name: "L1".into(),
        surfs: vec![2, 3],
        parent: None,
    }];
    (rows, blocks)
}

#[test]
fn ui_arrow_keys_move_the_cell_and_select_the_block() {
    let rows = sample_rows();
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::T)),
        ..Default::default()
    };
    drive(
        &mut st,
        &rows,
        vec![vec![key(egui::Key::ArrowDown)], Vec::new()],
    );
    assert_eq!(st.cur, Some((3, Col::T)));
    drive(
        &mut st,
        &rows,
        vec![vec![key(egui::Key::ArrowLeft)], Vec::new()],
    );
    assert_eq!(st.cur, Some((3, Col::R)), "厚さの左は曲率半径");
    drive(
        &mut st,
        &rows,
        vec![vec![key(egui::Key::Escape)], Vec::new()],
    );
    assert_eq!(st.cur, None, "Esc で選びをやめる");
    // ブロックの中の面へ動くと、ブロックを選ぶ
    let (rows, blocks) = rows_and_lens();
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((1, Col::T)),
        ..Default::default()
    };
    let acts = drive_with(
        &mut st,
        &rows,
        &blocks,
        &BTreeSet::new(),
        vec![Vec::new(), vec![key(egui::Key::ArrowDown)], Vec::new()],
    );
    assert_eq!(st.cur, Some((2, Col::T)));
    assert!(
        acts.iter()
            .any(|a| matches!(a, Act::Select(Some(n)) if n == "L1")),
        "{acts:?}"
    );
    // ブロックの外の面へ動くと、ブロックの選びを外す
    let mut st = LensData {
        active: KeyTurn::taken(),
        sel: Some("L1".into()),
        cur: Some((3, Col::T)),
        ..Default::default()
    };
    let acts = drive_with(
        &mut st,
        &rows,
        &blocks,
        &BTreeSet::new(),
        vec![Vec::new(), vec![key(egui::Key::ArrowDown)], Vec::new()],
    );
    assert_eq!(st.cur, Some((4, Col::T)));
    assert_eq!(st.sel, None);
    assert!(
        acts.iter().any(|a| matches!(a, Act::Select(None))),
        "{acts:?}"
    );
}

#[test]
fn ui_shift_arrows_select_a_range_and_delete_removes_it_at_once() {
    let rows = sample_rows();
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::T)),
        ..Default::default()
    };
    let shift = egui::Modifiers::SHIFT;
    let acts = drive(
        &mut st,
        &rows,
        vec![
            vec![key_mod(egui::Key::ArrowDown, shift)],
            Vec::new(),
            vec![key(egui::Key::Delete)],
            Vec::new(),
        ],
    );
    let ops: Vec<&Value> = acts
        .iter()
        .filter_map(|a| match a {
            Act::Ops(v) => Some(v),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(
        ops,
        [&json!({ "op": "delete_surfaces", "surfaces": [2, 3] })],
        "{acts:?}"
    );
}

#[test]
fn ui_insert_key_adds_a_surface_after_and_alt_insert_before() {
    let rows = sample_rows();
    let ops_of = |acts: &[Act]| -> Vec<Value> {
        acts.iter()
            .filter_map(|a| match a {
                Act::Ops(v) => Some(v.clone()),
                _ => None,
            })
            .flatten()
            .collect()
    };
    // Insert は前に（OpticStudio と同じ）
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::T)),
        ..Default::default()
    };
    let acts = drive(
        &mut st,
        &rows,
        vec![vec![key(egui::Key::Insert)], Vec::new()],
    );
    assert_eq!(
        ops_of(&acts),
        [json!({ "op": "insert_surface", "at": 2, "surface": {}, "after": false })],
        "{acts:?}"
    );
    // Alt+Insert は後に
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::T)),
        ..Default::default()
    };
    let acts = drive(
        &mut st,
        &rows,
        vec![
            vec![key_mod(egui::Key::Insert, egui::Modifiers::ALT)],
            Vec::new(),
        ],
    );
    assert_eq!(
        ops_of(&acts),
        [json!({ "op": "insert_surface", "at": 3, "surface": {}, "after": true })],
        "{acts:?}"
    );
}

#[test]
fn ui_escape_cancels_editing_without_an_edit() {
    let rows = sample_rows();
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::T)),
        ..Default::default()
    };
    let mut frames = vec![vec![egui::Event::Text("9".into())]];
    frames.extend((0..3).map(|_| Vec::new()));
    frames.push(vec![key(egui::Key::Escape)]);
    frames.push(Vec::new());
    let acts = drive(&mut st, &rows, frames);
    assert!(st.edit.is_none(), "Esc で書き換えを閉じる");
    assert!(
        !acts.iter().any(|a| matches!(a, Act::Edit { .. })),
        "{acts:?}"
    );
}

#[test]
fn ui_locked_block_refuses_typing_but_ctrl_l_unlocks() {
    let (rows, blocks) = rows_and_lens();
    let locked: BTreeSet<String> = ["L1".to_string()].into();
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::R)),
        sel: Some("L1".into()),
        ..Default::default()
    };
    let acts = drive_with(
        &mut st,
        &rows,
        &blocks,
        &locked,
        vec![Vec::new(), vec![egui::Event::Text("5".into())], Vec::new()],
    );
    assert!(
        acts.iter().any(|a| matches!(a, Act::Refused(_))),
        "ロックしたブロックの面は打てない: {acts:?}"
    );
    assert!(st.edit.is_none());
    let acts = drive_with(
        &mut st,
        &rows,
        &blocks,
        &locked,
        vec![
            vec![key_mod(egui::Key::L, egui::Modifiers::COMMAND)],
            Vec::new(),
        ],
    );
    assert!(
        acts.iter()
            .any(|a| matches!(a, Act::Lock(n, false) if n == "L1")),
        "{acts:?}"
    );
}

/// 「ブロック」の見せ方で 1 フレームずつ回す（[`drive_with`]）
fn drive_blocks(st: &mut LensData, frames: Vec<Vec<egui::Event>>) -> Vec<Act> {
    let (rows, blocks) = rows_and_lens();
    let mut pf = LensTable {
        show: Show::Blocks,
        ..Default::default()
    };
    let frames = frames.into_iter().map(|e| (e, &[][..])).collect();
    drive_table(st, &mut pf, &rows, &blocks, &BTreeSet::new(), frames)
}

#[test]
fn ui_enter_on_a_folded_block_opens_it_and_ctrl_enter_folds_it_again() {
    // たたんだ L1 の行（鍵は最後の面 3）で Enter → 開く
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((3, Col::R)),
        ..Default::default()
    };
    drive_blocks(&mut st, vec![vec![key(egui::Key::Enter)], Vec::new()]);
    assert!(st.open.contains("L1"), "Enter で開く");
    // 開いた L1 の中の面で Ctrl+Enter → たたむ（今のセルはたたんだ行へ）
    st.cur = Some((2, Col::R));
    let fold = key_mod(egui::Key::Enter, egui::Modifiers::COMMAND);
    drive_blocks(&mut st, vec![vec![fold], Vec::new()]);
    assert!(!st.open.contains("L1"), "Ctrl+Enter でたたむ");
    assert_eq!(st.cur.map(|x| x.0), Some(3));
}

/// たたんだ行の Delete・Ctrl+D は要素ごと、面の行の Ctrl+D は面の写し
#[test]
fn ui_block_rows_delete_and_duplicate_the_element() {
    let dup = || key_mod(egui::Key::D, egui::Modifiers::COMMAND);
    let at = |j| LensData {
        active: KeyTurn::taken(),
        cur: Some((j, Col::R)),
        ..Default::default()
    };
    let acts = drive_blocks(&mut at(3), vec![vec![dup()], vec![key(egui::Key::Delete)]]);
    assert!(acts.contains(&Act::Duplicate("L1".into())), "{acts:?}");
    assert!(acts.contains(&Act::Remove("L1".into())), "{acts:?}");
    let (rows, blocks) = rows_and_lens();
    let none = BTreeSet::new();
    let acts = drive_with(&mut at(2), &rows, &blocks, &none, vec![vec![dup()]]);
    let op = json!({ "op": "duplicate_surface", "surface": 2 });
    assert!(acts.contains(&Act::Ops(vec![op])), "{acts:?}");
}

/// ロックしたブロックの中には足せないが、前後には足せる
#[test]
fn ui_insert_is_refused_only_inside_a_locked_block() {
    let (rows, blocks) = rows_and_lens();
    let locked: BTreeSet<String> = ["L1".to_string()].into();
    let after = |j| {
        let mut st = LensData {
            active: KeyTurn::taken(),
            cur: Some((j, Col::R)),
            ..Default::default()
        };
        let k = key_mod(egui::Key::Insert, egui::Modifiers::ALT);
        let acts = drive_with(&mut st, &rows, &blocks, &locked, vec![vec![k]]);
        acts.iter().any(|a| matches!(a, Act::Ops(_)))
    };
    assert!(after(1), "L1 の前");
    assert!(!after(2), "L1 の中");
    assert!(after(3), "L1 の後");
}

/// 隠した列は出さず、矢印でも飛ばす。隠した列のセルは曲率半径に移る。見出しつきの貼り付けは隠した列にも入る
#[test]
fn ui_hidden_columns_are_skipped_but_pasted_by_name() {
    let rows = sample_rows();
    let mut pf = LensTable {
        hide: vec!["material".into(), "coating".into(), "r".into()],
        ..Default::default()
    };
    let cols = pf.cols(0);
    assert!(!cols.contains(&Col::Material) && !cols.contains(&Col::Coating));
    assert!(cols.contains(&Col::R), "曲率半径は隠せない");
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::Material)),
        ..Default::default()
    };
    let none = BTreeSet::new();
    let mut go = |st: &mut LensData, e: Vec<egui::Event>| {
        let frames = vec![(Vec::new(), &[][..]), (e, &[][..])];
        drive_table(st, &mut pf, &rows, &[], &none, frames)
    };
    go(&mut st, Vec::new());
    assert_eq!(st.cur, Some((2, Col::R)));
    go(&mut st, vec![key(egui::Key::ArrowRight)]);
    go(&mut st, vec![key(egui::Key::ArrowRight)]);
    assert_eq!(st.cur, Some((2, Col::Semi)));
    let mut t = format!("{}\t{}\n", tr("Material"), tr("Thickness"));
    for (j, r) in rows.iter().enumerate() {
        let glass = if j == 1 { "N-BK7" } else { &r.material };
        t += &format!("{glass}\t{}\n", Col::T.edit_text(r));
    }
    let acts = go(&mut st, vec![egui::Event::Paste(t)]);
    let Some(Act::Fields { j: 1, fields }) = acts.first() else {
        panic!("{acts:?}")
    };
    assert_eq!(fields["material"], json!("N-BK7"));
}

/// 覚えた列の幅で出し、境を引かなければ書き換えない
#[test]
fn ui_column_widths_come_from_the_preferences() {
    let rows = sample_rows();
    let widths = |w: Option<f32>| {
        let mut pf = LensTable::default();
        pf.widths.extend(w.map(|w| ("comment".to_string(), w)));
        let was = pf.clone();
        let mut st = LensData::default();
        let frames = (0..4).map(|_| (Vec::new(), &[][..])).collect();
        drive_table(&mut st, &mut pf, &rows, &[], &BTreeSet::new(), frames);
        assert_eq!(pf, was);
    };
    widths(None);
    widths(Some(163.0));
}

/// 長いブロック名で広がった列と、今のセルの面で変わったパラメータの見出しは、利用者の幅として覚えない
#[test]
fn ui_content_does_not_set_column_widths() {
    let (rows, mut blocks) = rows_and_lens();
    blocks[0].name = "A quite long catalog lens name #2".into();
    for show in [Show::Surfaces, Show::Blocks] {
        let mut pf = LensTable {
            show,
            ..Default::default()
        };
        let mut st = LensData::default();
        let frames = (0..6).map(|_| (Vec::new(), &[][..])).collect();
        drive_table(&mut st, &mut pf, &rows, &blocks, &BTreeSet::new(), frames);
        assert!(pf.widths.is_empty(), "{show:?}: {:?}", pf.widths);
    }
    let mut rows = sample_rows();
    rows[2].typ = "EVENASPH".into();
    rows[2].asph = vec![0.0; 8];
    let mut pf = LensTable::default();
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((1, Col::R)),
        ..Default::default()
    };
    let mut frames: Vec<(Vec<egui::Event>, &[GlassChoice])> = Vec::new();
    for ev in [
        vec![],
        vec![],
        vec![key(egui::Key::ArrowDown)],
        vec![],
        vec![],
    ] {
        frames.push((ev, &[][..]));
    }
    drive_table(&mut st, &mut pf, &rows, &[], &BTreeSet::new(), frames);
    assert_eq!(st.cur.map(|c| c.0), Some(2));
    assert!(pf.widths.is_empty(), "{:?}", pf.widths);
}

/// 既定の幅で、係数の指数と自動の径の「(Auto)」が切れない（描いた字で見る。直す前は「1.23457e…」。残りの幅になる最後の列も、
/// 今のセルも）
#[test]
fn ui_coefficients_and_automatic_radii_are_not_cut() {
    let _g = crate::english();
    let mut rows = sample_rows();
    rows[2].typ = "EVENASPH".into();
    rows[2].asph = vec![-1.234567e-10; 8];
    for r in &mut rows {
        (r.semi, r.mech) = (10.512345, 12.712345);
        (r.semi_auto, r.mech_auto) = (true, true);
    }
    let ctx = egui::Context::default();
    let mut st = LensData {
        cur: Some((2, Col::Par(1))),
        ..Default::default()
    };
    let mut cells = Vec::new();
    for _ in 0..4 {
        let input = egui::RawInput {
            // 全部の列が画面に入る幅
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(2600.0, 700.0),
            )),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |root| {
            egui::CentralPanel::default().show(root, |u| {
                let locked = BTreeSet::new();
                let c = plain_ctx(&rows, &[], &locked, &[]);
                super::ui(u, &mut st, &mut LensTable::default(), &c);
            });
        });
        let texts = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some((t.galley.text().to_string(), t.galley.elided)),
            _ => None,
        });
        cells = texts.collect();
    }
    for (want, n) in [
        ("-1.23457e-10", 8),
        ("10.512345 (Auto)", rows.len()),
        ("12.712345 (Auto)", rows.len()),
    ] {
        let l: Vec<_> = cells.iter().filter(|c| c.0 == want).collect();
        assert!(l.len() == n && l.iter().all(|c| !c.1), "{want}: {l:?}");
    }
}

fn glass(n: &str) -> GlassChoice {
    GlassChoice {
        name: n.into(),
        ..Default::default()
    }
}

#[test]
fn ui_material_list_selects_the_current_glass_after_the_catalog_arrives() {
    // 開いたときはカタログがまだ無い（使っているガラスと鏡だけ）。届いた後も今の値（F2）を選ぶ
    let mut rows = sample_rows();
    rows[1].material = "N-SK16".into();
    rows[2].material = "F2".into();
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::Material)),
        ..Default::default()
    };
    let g = [glass("MGF2"), glass("QUARTZ"), glass("F2"), glass("N-SK16")];
    let mut frames: Vec<(Vec<egui::Event>, &[GlassChoice])> =
        vec![(vec![key(egui::Key::F2)], &[]), (Vec::new(), &[])];
    frames.extend((0..3).map(|_| (Vec::new(), &g[..])));
    let acts = drive_glasses(&mut st, &rows, &[], &BTreeSet::new(), frames);
    assert!(
        acts.iter().any(|a| matches!(a, Act::NeedGlasses)),
        "{acts:?}"
    );
    let e = st.edit.as_ref().expect("書き換え中");
    let m = e.choices.as_ref().unwrap().4.clone();
    assert_eq!(m[e.pick].0, "F2", "{m:?}");
}

/// 膜の列も候補の一覧で選べる（書き換え始めると膜の候補を頼む）。打った名前は前方一致の別の膜に替えずにそのまま、
/// ↓ で選べば候補
#[test]
fn ui_coating_column_offers_choices_but_keeps_typed_names() {
    let rows = sample_rows();
    let c = [glass("AR_V"), glass("BBAR")];
    let run = |frames: Vec<Vec<egui::Event>>| {
        let mut st = LensData {
            active: KeyTurn::taken(),
            cur: Some((1, Col::Coating)),
            ..Default::default()
        };
        let frames = frames.into_iter().map(|e| (e, &c[..])).collect();
        let acts = drive_glasses(&mut st, &rows, &[], &BTreeSet::new(), frames);
        (st, acts)
    };
    let (st, acts) = run(vec![vec![key(egui::Key::F2)], Vec::new(), Vec::new()]);
    assert!(
        acts.iter().any(|a| matches!(a, Act::NeedCoatings)),
        "{acts:?}"
    );
    let e = st.edit.as_ref().expect("書き換え中");
    let m = e.choices.as_ref().unwrap().4.clone();
    assert!(m.iter().any(|x| x.0 == "BBAR"), "{m:?}");
    // 打った「AR」は AR_V に替えない
    let (_, acts) = run(vec![
        vec![egui::Event::Text("AR".into())],
        Vec::new(),
        vec![key(egui::Key::Enter)],
        Vec::new(),
    ]);
    assert!(
        acts.iter().any(|a| matches!(a,
            Act::Edit { j: 1, col: Col::Coating, value } if value == "AR")),
        "{acts:?}"
    );
    // ↓ で選んだ候補
    let (_, acts) = run(vec![
        vec![egui::Event::Text("AR".into())],
        Vec::new(),
        vec![key(egui::Key::ArrowDown)],
        Vec::new(),
        vec![key(egui::Key::Enter)],
        Vec::new(),
    ]);
    assert!(
        acts.iter().any(|a| matches!(a,
            Act::Edit { j: 1, col: Col::Coating, value } if value == "AR_V" || value == "BBAR")),
        "{acts:?}"
    );
}

/// Alt+↑↓・PageUp/PageDown で今のセルの数を増減する（共通の表と同じ刻み: 0.1、Shift 1、Ctrl 0.01、
/// PageUp/PageDown は 10 倍）。今のセルは動かない
#[test]
fn ui_alt_arrows_and_page_keys_nudge_a_number() {
    let rows = sample_rows();
    let t = |frames: Vec<Vec<egui::Event>>| {
        let mut st = LensData {
            active: KeyTurn::taken(),
            cur: Some((2, Col::T)),
            ..Default::default()
        };
        let acts = drive(&mut st, &rows, frames);
        let v = acts.iter().find_map(|a| match a {
            Act::Edit {
                j: 2,
                col: Col::T,
                value,
            } => value.as_f64(),
            _ => None,
        });
        (v, st.cur)
    };
    let alt = egui::Modifiers::ALT;
    let shift = egui::Modifiers::SHIFT;
    let at = Some((2, Col::T));
    assert_eq!(
        t(vec![vec![key_mod(egui::Key::ArrowUp, alt)]]),
        (Some(3.1), at)
    );
    assert_eq!(
        t(vec![vec![key_mod(egui::Key::ArrowDown, alt | shift)]]),
        (Some(2.0), at)
    );
    assert_eq!(t(vec![vec![key(egui::Key::PageUp)]]), (Some(4.0), at));
    let ctrl = egui::Modifiers::COMMAND;
    assert_eq!(
        t(vec![vec![key_mod(egui::Key::PageDown, ctrl)]]),
        (Some(2.9), at)
    );
}

/// 行を選んで候補から選ぶと、選んだ行の全部に入る。変えられない行・たたんだブロックの行は飛ばして知らせる。打った
/// コーティングの名前は今の行だけ
#[test]
fn ui_a_choice_goes_into_the_selected_rows() {
    let rows = sample_rows();
    let c = [glass("AR_V"), glass("BBAR")];
    let run = |col: Col, frames: Vec<Vec<egui::Event>>| {
        let mut st = LensData {
            active: KeyTurn::taken(),
            cur: Some((3, col)),
            anchor: Some(1),
            ..Default::default()
        };
        let frames = frames.into_iter().map(|e| (e, &c[..])).collect();
        drive_glasses(&mut st, &rows, &[], &BTreeSet::new(), frames)
    };
    // 欄がキーボードを受けるまで 2 フレーム待つ
    let typed = |t: &str| vec![vec![egui::Event::Text(t.into())], Vec::new(), Vec::new()];
    let enter = || vec![vec![key(egui::Key::Enter)], Vec::new()];
    let edited = |acts: &[Act]| {
        let mut out = Vec::new();
        for a in acts {
            let v = match a {
                Act::Batch(v) => v.clone(),
                a => vec![a.clone()],
            };
            out.extend(v.iter().filter_map(|a| match a {
                Act::Edit { j, value, .. } => Some((*j, value.to_string())),
                Act::Fields { j, fields } => Some((*j, json!(fields).to_string())),
                _ => None,
            }));
        }
        out
    };
    let acts = run(Col::Type, [typed("EVEN"), enter()].concat());
    let got = edited(&acts);
    assert_eq!(
        got.iter().map(|x| x.0).collect::<Vec<_>>(),
        [1, 2, 3],
        "{acts:?}"
    );
    assert!(got.iter().all(|x| x.1.contains("EVENASPH")), "{got:?}");
    assert_eq!(
        acts.iter().filter(|a| matches!(a, Act::Batch(_))).count(),
        1
    );
    let down = vec![vec![key(egui::Key::ArrowDown)], Vec::new()];
    let acts = run(Col::Coating, [typed("AR"), down, enter()].concat());
    assert_eq!(edited(&acts).len(), 3, "{acts:?}");
    let acts = run(Col::Coating, [typed("AR"), enter()].concat());
    assert_eq!(edited(&acts).len(), 1, "{acts:?}");
    // 打った名前は Ctrl+Enter で全部に。Ctrl を離したのが同じフレームに届いても（描画が遅いとき）
    let ctrl = key_mod(egui::Key::Enter, egui::Modifiers::COMMAND);
    let released = egui::Event::ModifiersChanged(egui::Modifiers::NONE);
    for press in [vec![ctrl.clone()], vec![ctrl, released]] {
        for (col, text) in [(Col::Coating, "AR"), (Col::T, "7")] {
            let acts = run(col, [typed(text), vec![press.clone(), Vec::new()]].concat());
            assert_eq!(edited(&acts).len(), 3, "{press:?} {acts:?}");
        }
    }
}

/// 表のキーの Shift・Ctrl は押したときの物（離したのが同じフレームに届いても）
#[test]
fn ui_modifiers_released_in_the_same_frame_still_count() {
    let rows = sample_rows();
    let quick = |k, m| {
        let released = egui::Event::ModifiersChanged(egui::Modifiers::NONE);
        vec![vec![key_mod(k, m), released], Vec::new()]
    };
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((3, Col::T)),
        ..Default::default()
    };
    drive(
        &mut st,
        &rows,
        quick(egui::Key::ArrowUp, egui::Modifiers::SHIFT),
    );
    assert_eq!((st.cur, st.anchor), (Some((2, Col::T)), Some(3)));
    drive(
        &mut st,
        &rows,
        quick(egui::Key::Tab, egui::Modifiers::SHIFT),
    );
    assert_eq!(st.cur, Some((2, Col::R)));
}

/// Backspace は空の入力欄を開く: Esc で元のまま、続けて打てばその字、膜は Enter で消える。種類のセルでは何もしない
#[test]
fn ui_backspace_starts_from_an_empty_cell() {
    let mut rows = sample_rows();
    rows[2].coating = "AR".into();
    let back = || vec![vec![key(egui::Key::Backspace)], Vec::new(), Vec::new()];
    let enter = || vec![vec![key(egui::Key::Enter)], Vec::new()];
    let run = |col: Col, frames: Vec<Vec<egui::Event>>| {
        let mut st = LensData {
            active: KeyTurn::taken(),
            cur: Some((2, col)),
            ..Default::default()
        };
        let acts = drive(&mut st, &rows, frames);
        let edits: Vec<_> = (acts.into_iter())
            .filter_map(|a| match a {
                Act::Edit { j, value, .. } => Some((j, value)),
                _ => None,
            })
            .collect();
        (edits, st.edit.is_some())
    };
    let seven = vec![vec![egui::Event::Text("7".into())], Vec::new()];
    let got = run(Col::T, [back(), seven, enter()].concat());
    assert_eq!(got, (vec![(2, json!(7.0))], false));
    let got = run(Col::Coating, [back(), enter()].concat());
    assert_eq!(got, (vec![(2, json!(""))], false));
    let esc = vec![vec![key(egui::Key::Escape)], Vec::new()];
    assert_eq!(run(Col::Coating, [back(), esc].concat()), (vec![], false));
    assert_eq!(run(Col::Type, back()), (vec![], false));
}
