//! 表のセル（面の番号・ブロック・値・書き換え中）と行の残り（table.rs から分けた）

use super::*;
use lensbench_gui_base::num::{Pull, Step};
use lensbench_gui_base::sheet::RANGE;
use lensbench_gui_kit::widgets::mark::{triangle, Dir};
use lensbench_gui_model::lens_data::type_footer;

/// 面の番号のセルの応答（クリックは呼ぶ側が見る）。ドラッグは続く行を選ぶ（Shift+クリックと同じ選び。広げるのは
/// [`row_end`]）
fn num_response(
    ui: &mut Ui,
    st: &mut LensData,
    v: &View,
    out: &mut Out,
    j: usize,
) -> egui::Response {
    let id = ui.scope_id().with("ld_num");
    let resp = ui.interact(ui.max_rect(), id, Sense::click_and_drag());
    if lensbench_gui_kit::widgets::sheet::pressed_in(ui, ui.max_rect()) {
        st.press = Some(j);
        // 先に描いた行で始まった範囲
        if st.drag_rows && !v.shift_down {
            st.anchor = Some(j);
        }
    }
    if resp.drag_started_by(egui::PointerButton::Primary) {
        out.clicked_any = true;
        let from = st.origin();
        let from = from.filter(|_| v.shift_down).or(st.press).unwrap_or(j);
        let col = st.cur.map_or(Col::R, |x| x.1);
        click_to(st, j, col, false, false);
        st.anchor = Some(from);
        st.drag_rows = true;
    }
    resp
}

/// 面の番号の列（たたんだブロックの行は面の範囲）
pub(super) fn num_cell(ui: &mut Ui, st: &mut LensData, c: &Ctx, v: &View, out: &mut Out, j: usize) {
    let r = &c.rows[j];
    let fold = v.folded(j);
    if let Some((i, a)) = fold {
        let resp = num_response(ui, st, v, out, j);
        let nums = if a == j {
            j.to_string()
        } else {
            format!("{a}–{j}")
        };
        ui.label(RichText::new(nums).monospace().color(v.weak));
        if resp.clicked() || resp.secondary_clicked() {
            out.clicked_any = true;
            let col = st.cur.map_or(Col::R, |x| x.1);
            click_to(st, j, col, v.shift_down, false);
            st.whole = Some(j);
            out.select(st, c, i);
        }
        if resp.double_clicked() {
            out.fx.toggle = Some(c.blocks[i].name.clone());
        }
        lensbench_gui_kit::widgets::menu::context_menu(&resp, |ui| {
            out.fx.merge(block_menu(ui, c, i, Some(false)));
        });
        return;
    }
    let t = if j == 0 {
        "OBJ".to_string()
    } else if j == v.last {
        "IMA".to_string()
    } else if r.stop {
        format!("STO {j}")
    } else {
        j.to_string()
    };
    let mut rt = RichText::new(t).monospace();
    if r.ignore {
        rt = rt.strikethrough().color(v.weak);
    }
    // セル全体で受ける（文字の外の空いたところでも右クリック・クリックが効く）
    let resp = num_response(ui, st, v, out, j);
    ui.label(rt);
    let resp = if r.ignore {
        resp.on_hover_text(tr("This surface is ignored (rays skip it)"))
    } else {
        resp.on_hover_text(tr(
            "Right-click or Shift+F10 for stop, ignore, insert, delete; double-click for details",
        ))
    };
    if resp.clicked() || resp.secondary_clicked() {
        out.clicked_any = true;
        let col = st.cur.map_or(Col::R, |x| x.1);
        let keep = resp.secondary_clicked() && v.selected.contains(&j);
        click_to(st, j, col, v.shift_down, keep);
        st.whole = Some(j);
    }
    if resp.double_clicked() {
        out.fx.detail = true;
    }
    lensbench_gui_kit::widgets::menu::context_form(&resp, |ui| {
        let m = v.row_menu(ui, &mut st.menu, c, j);
        if out.fx.merge(m) {
            ui.close();
        }
    });
}

/// ブロックの列（字下げと ▶・▼ のブロック名）
pub(super) fn block_cell(
    ui: &mut Ui,
    st: &mut LensData,
    c: &Ctx,
    v: &View,
    out: &mut Out,
    j: usize,
) {
    let fold = v.folded(j);
    let blk = v.child_of(j);
    // セル全体（ブロック名の外）: 行を選ぶ・右クリックで行の欄（面の番号の列と同じ）。
    // ブロック名は後に足すので、名前の上はブロックの操作が勝つ
    let cell = ui.interact(
        ui.max_rect(),
        ui.scope_id().with("ld_blk_cell"),
        Sense::click(),
    );
    let head = cell.clicked().then_some(blk).flatten();
    if let Some(i) = head {
        // 続きの行・空きを押しても、その行のブロックを選ぶ
        click_block(st, c, v, out, i, j);
    } else if cell.clicked() || cell.secondary_clicked() {
        out.clicked_any = true;
        let col = st.cur.map_or(Col::R, |x| x.1);
        let keep = cell.secondary_clicked() && v.selected.contains(&j);
        click_to(st, j, col, v.shift_down, keep);
        st.whole = Some(j);
    }
    lensbench_gui_kit::widgets::menu::context_form(&cell, |ui| {
        let m = match fold {
            Some((i, _)) => block_menu(ui, c, i, Some(false)),
            None => v.row_menu(ui, &mut st.menu, c, j),
        };
        if out.fx.merge(m) {
            ui.close();
        }
    });
    let (depth, heads) = v
        .line(j)
        .map_or((0, Vec::new()), |l| (l.depth, l.heads.clone()));
    // 字下げと印は 1 行に、間を詰めて並べる（折れて行が ROW_H より高くなると、表が最後の行まで送れない。horizontal は
    // 中身の高さに合わせて伸びるので使わない）
    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        // 字下げ（開いたブロックの中）
        for _ in 0..depth.saturating_sub(heads.len()) {
            ui.label(RichText::new("│").color(v.weak));
        }
        // この行から始まる開いたブロック（▼）と、たたんだブロック（▶）
        let mut marks: Vec<(usize, bool)> = heads.iter().map(|&i| (i, true)).collect();
        if let (Some(_), Some(i)) = (fold, blk) {
            marks.push((i, false));
        }
        for (i, opened) in marks {
            let b = &c.blocks[i];
            let lk = block_locked(c.blocks, c.locked, i);
            let mark = match (v.fold, opened) {
                (false, _) => "",
                (true, true) => "▼ ",
                (true, false) => "▶ ",
            };
            let text = format!("{mark}{}{}", b.name, if lk { " ■" } else { "" });
            let hint = match (v.fold, opened) {
                (false, _) => tr("Click to select the block, double-click to rename"),
                (true, true) => tr("Click to collapse"),
                (true, false) => tr("Click to expand"),
            };
            let r = ui
                .add(
                    egui::Label::new(RichText::new(&text).color(v.accent).strong())
                        .sense(Sense::click()),
                )
                .on_hover_text(hint);
            // 押せるので、読み上げの名前を持つボタンにする
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text.as_str()));
            // 名前の右クリック: ブロックの欄
            lensbench_gui_kit::widgets::menu::context_menu(&r, |ui| {
                out.fx.merge(block_menu(ui, c, i, v.fold.then_some(opened)));
            });
            if r.clicked() {
                click_block(st, c, v, out, i, j);
            }
            if v.fold && r.clicked() {
                out.fx.toggle = Some(b.name.clone());
                // 開いたら最初の面から
                if let (Some((_, a)), false) = (fold, v.shift_down) {
                    st.cur = Some((a, st.cur.map_or(Col::R, |x| x.1)));
                    st.whole = Some(a);
                }
            }
            if !v.fold && r.double_clicked() {
                out.acts.push(Act::Rename(b.name.clone()));
            }
        }
    });
}

/// 値の列のセル: たたんだブロックの行・書き換え中・ふつうのセル
pub(super) fn cell(
    ui: &mut Ui,
    st: &mut LensData,
    c: &Ctx,
    v: &View,
    out: &mut Out,
    j: usize,
    col: Col,
) {
    if let (Some((i, a)), false) = (v.folded(j), col == Col::T) {
        fold_cell(ui, st, c, v, out, j, col, i, a);
        return;
    }
    if let Some(e) = st.edit.as_mut().filter(|e| e.j == j && e.col == col) {
        edit_cell(ui, e, c, v, out, j, col);
        return;
    }
    value_cell(ui, st, c, v, out, j, col);
}

/// たたんだブロックの行のセル: 厚さ（ブロックの後の間隔）だけ見せて変えられる。ほかはダブルクリックで開く
#[allow(clippy::too_many_arguments)]
fn fold_cell(
    ui: &mut Ui,
    st: &mut LensData,
    c: &Ctx,
    v: &View,
    out: &mut Out,
    j: usize,
    col: Col,
    i: usize,
    a: usize,
) {
    let text = match col {
        Col::Comment => trf(
            "{} surfaces",
            &[&c.blocks[i]
                .surfs
                .iter()
                .filter(|&&x| a <= x && x <= j)
                .count()],
        ),
        _ => String::new(),
    };
    let resp = ui.interact(
        ui.max_rect(),
        ui.scope_id().with("ld_fold_cell"),
        Sense::click(),
    );
    ui.add(egui::Label::new(RichText::new(text).color(v.weak)).truncate());
    if st.cur == Some((j, col)) {
        ui.painter().rect_stroke(
            ui.max_rect(),
            2.0,
            egui::Stroke::new(1.5_f32, v.accent),
            egui::StrokeKind::Inside,
        );
    }
    if resp.clicked() || resp.double_clicked() || resp.secondary_clicked() {
        out.clicked_any = true;
        click_to(st, j, col, v.shift_down, false);
        out.select(st, c, i);
    }
    lensbench_gui_kit::widgets::menu::context_menu(&resp, |ui| {
        out.fx.merge(block_menu(ui, c, i, Some(false)));
    });
    if resp.double_clicked() {
        out.fx.toggle = Some(c.blocks[i].name.clone());
    }
}

/// 書き換え中のセル（入力欄。種類・ガラスは入力できるドロップダウン）
fn edit_cell(ui: &mut Ui, e: &mut Editing, c: &Ctx, v: &View, out: &mut Out, j: usize, col: Col) {
    out.edit_drawn = true;
    let r = &c.rows[j];
    let was = col.edit_text(r);
    // Tab で欄の外へフォーカスを移さない（Tab・↑↓ は決めて隣のセルへ。種類・ガラスの ↑↓ は候補を選ぶ）
    let (resp, keys) = lensbench_gui_kit::widgets::cell::input(
        ui,
        (&col.header(None), &was),
        &mut e.text,
        &mut e.focused,
        e.select_all,
        col.numeric(),
        e.error.as_deref(),
    );
    if e.error.is_some() && resp.changed() {
        e.error = None;
    }
    let (up, down, enter_k, esc) = (keys.up, keys.down, keys.enter, keys.esc);
    // Ctrl+Enter: 選んだ行全部に（[`Out::fill`]）
    let fill_key = ui.input(|i| i.modifiers.command);
    let mv = keys.nav(!col.has_list());
    e.leave.drawn(&resp, e.text.clone());
    if col.has_list() {
        // 種類・ガラス・膜: 入力できるドロップダウン。開いたときは全部の候補から今の値を選び、
        // 打ち始めたら絞る（↑↓ で選び Enter、クリックでも）
        if resp.changed() {
            // Ctrl+Z で書き換える前の字に戻ったら、打つ前と同じ（候補を当てない）
            e.filtered = e.text != was;
            e.moved = false;
            e.pick = 0;
            e.scroll = true;
        }
        let names = if col == Col::Coating {
            c.coats
        } else {
            c.glasses
        };
        let fresh = e.choices.as_ref().is_some_and(|x| {
            x.0 == e.text && x.1 == e.filtered && x.2 == names.len() && x.3 == c.rows.len()
        });
        if !fresh {
            let used = used_names(c.rows, col);
            let m = list_choices(col, names, &used, &e.text, e.filtered);
            e.choices = Some((
                e.text.clone(),
                e.filtered,
                names.len(),
                c.rows.len(),
                std::sync::Arc::new(m),
            ));
            // 候補が変わった（開いた後にガラスカタログが届いたなど）: 打っても選んでもいなければ、今の値を選び直す
            // （前の候補での位置のままだと、同じ位置の別のガラスが選ばれる）
            if !e.filtered && !e.moved {
                e.scroll = true;
            }
        }
        let m = e.choices.as_ref().map(|x| x.4.clone()).unwrap_or_default();
        if !e.filtered && !e.moved && e.scroll {
            let now = col.edit_text(r);
            e.pick = m
                .iter()
                .position(|x| x.0.eq_ignore_ascii_case(&now))
                .unwrap_or(0);
        }
        if e.pick >= m.len() {
            e.pick = 0;
        }
        if up && e.pick > 0 {
            e.pick -= 1;
            e.moved = true;
            e.scroll = true;
        }
        if down && e.pick + 1 < m.len() {
            e.pick += 1;
            e.moved = true;
            e.scroll = true;
        }
        let scroll_to = std::mem::take(&mut e.scroll).then_some(e.pick);
        let empty = if col == Col::Type {
            tr("No matching surface type")
        } else if col == Col::Coating {
            tr("No matching coating (any name can be written: a coating in a coating file, a coating model or a registered coating catalog)")
        } else if c.glasses.is_empty() && !c.glasses_loaded {
            tr("Loading glass catalogs… (type a name or a model glass such as 1.5,60 and press Enter)")
        } else {
            tr("No matching glass (names not in the catalogs are refused; write a model glass as nd,νd like 1.5,60)")
        };
        let shown = lensbench_gui_kit::widgets::choices::Choices {
            scroll_to,
            min_width: if col == Col::Type { 220.0 } else { 300.0 },
            empty: Some(empty),
            footer: match (col == Col::Material)
                .then(|| glass_footer(m.len()))
                .or_else(|| (col == Col::Type).then(type_footer))
            {
                Some(t) if v.in_range(j) => Some(format!("{t}\n{}", tr(RANGE))),
                None if v.in_range(j) => Some(tr(RANGE).into()),
                t => t,
            },
            ..lensbench_gui_kit::widgets::choices::Choices::new(&m, e.pick)
        }
        .show(ui, resp.id.with("choices"), resp.rect);
        let chosen = shown.clicked.and_then(|k| m.get(k)).map(|x| x.0.clone());
        let hover = shown.hovered;
        // ↑↓ で選んだ候補か、打った文字で決まる候補（[`takes_choice`]）
        let pick = m.get(e.pick).map(|x| x.0.clone()).filter(|x| {
            e.moved
                || (!e.filtered && x.eq_ignore_ascii_case(&e.text))
                || ((col != Col::Type || e.filtered) && takes_choice(col, x, &e.text))
        });
        // 打って絞った・↑↓ で選んだときだけ候補を当てる
        let leave = match &pick {
            Some(p) if e.filtered || e.moved => p.clone(),
            _ => e.text.clone(),
        };
        e.leave.drawn(&resp, leave.clone());
        if esc {
            out.cancel = true;
        } else if let Some(t) = chosen {
            out.commit = Some((j, col, t));
            out.fill = true;
        } else if enter_k || mv.is_some() {
            out.commit = Some((j, col, pick.unwrap_or(e.text.clone())));
            out.after = mv;
            // 候補から選んだ値は、選んだ行全部に。打ったガラス・膜の名前は Ctrl+Enter のときだけ
            let picked = e.moved || e.filtered && col == Col::Type;
            out.fill = enter_k && (fill_key || picked);
        } else if resp.lost_focus() && !hover && !e.list_hover {
            out.commit = Some((j, col, leave));
        }
        e.list_hover = hover;
    } else if esc {
        out.cancel = true;
    } else if mv.is_some() || resp.lost_focus() || (enter_k && fill_key) {
        // Ctrl+Enter は 1 行の入力欄のフォーカスを外さないので、ここで決める
        out.commit = Some((j, col, e.text.clone()));
        out.after = mv;
        out.fill = enter_k && fill_key;
    }
    if out.commit.is_some() && (out.after.is_some() || out.fill) {
        resp.surrender_focus();
    }
}

/// 列 col のセルの右端の欄（S・P・…）の幅
const EXTRA_W: f32 = 14.0;

/// 列 col のセルに `text` を切らずに出す幅（字体と右端の欄は [`value_cell`] と同じ）
pub(super) fn width_of(ui: &Ui, text: &str, col: Col) -> f32 {
    let style = match col.numeric() {
        true => egui::TextStyle::Monospace,
        false => egui::TextStyle::Body,
    };
    let extra = match col.has_extra("") {
        true => EXTRA_W + ui.spacing().item_spacing.x,
        false => 0.0,
    };
    // 幅の丸めで切れないように 1 点の余り
    lensbench_gui_kit::widgets::fields::text_width(ui, RichText::new(text), style).ceil()
        + extra
        + 1.0
}

/// ふつうのセル（値・▾・[…]・今のセルの枠・右クリックの欄）
fn value_cell(
    ui: &mut Ui,
    st: &mut LensData,
    c: &Ctx,
    v: &View,
    out: &mut Out,
    j: usize,
    col: Col,
) {
    let r = &c.rows[j];
    let blk = v.child_of(j);
    let is_cur = st.cur == Some((j, col));
    let ro = v.cell_ro(c, j, col);
    // Alt+ドラッグで数を増減（共通の表と同じ量、[`Pull`]）。離したときに 1 回で決める
    let dd = egui::Id::unique(("ld_num_drag", j, format!("{col:?}")));
    let drag = ui.data(|d| d.get_temp::<Pull>(dd));
    let text = match drag {
        Some(p) => crate::json_view::fmt_num(p.value()),
        None => col.text(r),
    };
    // ほとんどの面は標準の面なので、種類は標準でないときだけ見せる（読み上げ・書き換えの字はそのまま）
    let plain = col == Col::Type && text == "STANDARD";
    let mut rt = RichText::new(if plain { "" } else { &text });
    if col.numeric() {
        rt = rt.monospace();
    }
    if col == Col::Type {
        rt = rt.small();
    }
    if ro.is_some() || r.ignore {
        rt = rt.color(v.weak);
    }
    let layout = if col.numeric() {
        egui::Layout::right_to_left(egui::Align::Center)
    } else {
        egui::Layout::left_to_right(egui::Align::Center)
    };
    let solved = col.decided(r);
    // セル全体でクリックを受ける（文字の外の空いたところでも、このセルを選ぶ）。文字のラベルは
    // クリックを取らない（取ると、文字の上と外で選ばれるセルが変わる）
    let cell_rect = ui.max_rect();
    let draggable = col.numeric() && ro.is_none();
    let sense = if draggable {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let resp = ui.interact(cell_rect, ui.scope_id().with("ld_cell"), sense);
    num_drag(
        ui,
        &resp,
        dd,
        draggable.then(|| lensbench_gui_model::lens_data::step(j, &r.typ, col)),
        &text,
        drag,
    );
    if let (true, Some(p)) = (resp.drag_stopped(), drag) {
        let x = p.value();
        out.acts
            .extend(commit_act(r, j, col, &crate::json_view::fmt_num(x)));
        ui.data_mut(|d| d.remove::<Pull>(dd));
    }
    // AccessKit の木に名前（面の番号と列）と値を出す（読み上げ・画面の試験がセルを文言で探せる）
    resp.widget_info(|| {
        let mut w = egui::WidgetInfo::labeled(
            egui::Role::Button,
            ro.is_none(),
            trf("Surface {} {}", &[&j, &col.header(Some(&r.typ))]),
        );
        w.current_text_value = Some(text.clone());
        w
    });
    let hover = ui.rect_contains_pointer(cell_rect);
    let mut extra_at: Option<egui::Pos2> = None;
    let mut drop_open = false;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        // 種類・ガラスのドロップダウンの ▾（全部の候補から今の値を選んで開く）
        if col.has_list() && ro.is_none() && (is_cur || hover) {
            let (rect, b) = ui.allocate_exact_size(egui::vec2(12.0, ROW_H - 4.0), Sense::click());
            if b.hovered() {
                ui.painter()
                    .rect_filled(rect, 2.0, ui.visuals().widgets.hovered.bg_fill);
            }
            triangle(ui.painter(), rect.center(), 7.0, Dir::Down, v.weak);
            if b.on_hover_text(tr("Choose from the list (type to filter)"))
                .clicked()
            {
                drop_open = true;
            }
        }
        // セルの右端の [...]: ソルブ・ピックアップ（とガラスの追加設定）の欄を開く。
        // ソルブ・ピックアップがあれば S・P（OpticStudio のセルの右の小さな欄のように）
        if col.has_extra(&r.typ) {
            let show = solved.is_some() || is_cur || hover;
            let can = ro.is_none() && show;
            let (rect, b) = ui.allocate_exact_size(
                egui::vec2(EXTRA_W, ROW_H - 4.0),
                if can { Sense::click() } else { Sense::hover() },
            );
            if show {
                let (glyph, color) = match &solved {
                    Some((ch, _)) => (ch.to_string(), v.accent),
                    None => ("…".to_string(), v.weak),
                };
                if can && b.hovered() {
                    ui.painter()
                        .rect_filled(rect, 2.0, ui.visuals().widgets.hovered.bg_fill);
                }
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    glyph,
                    egui::FontId::proportional(11.0),
                    color,
                );
            }
            let b = match (&solved, can) {
                (Some((_, why)), _) => b.on_hover_text(why.as_str()),
                (None, true) if col == Col::Material => {
                    b.on_hover_text(tr("Pickup, index offset, dispersion, birefringence"))
                }
                (None, true) => b.on_hover_text(tr("Solve / pickup")),
                _ => b,
            };
            if b.clicked() {
                extra_at = Some(rect.left_bottom());
            }
        }
        ui.with_layout(layout, |ui| {
            ui.add(egui::Label::new(rt).truncate());
        });
    });
    if drop_open {
        out.clicked_any = true;
        // 選んだ行の中の ▼ は範囲を残す（候補から選んだ値を、選んだ行全部に）
        open_in(st, v, j, col);
        out.start = Some((j, col, None));
    }
    if let Some(pos) = extra_at {
        out.clicked_any = true;
        open_in(st, v, j, col);
        st.kbd_menu = Some((j, col, pos, true));
        st.kbd_fresh = true;
    }
    if is_cur {
        out.cur_pos = Some(ui.max_rect().left_bottom());
        out.cur_rect = Some(ui.max_rect());
        if st.hscroll {
            out.hscroll_to = Some(ui.max_rect());
            st.hscroll = false;
        }
        ui.painter().rect_stroke(
            ui.max_rect(),
            2.0,
            egui::Stroke::new(1.5_f32, v.accent),
            egui::StrokeKind::Inside,
        );
    }
    // 組合せの要素の面の上書き: 左上の小さな三角（表計算のメモの印のように）
    let over = (c.overridden)(j, col);
    if over {
        let rc = ui.max_rect();
        let w = 6.0;
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                rc.left_top(),
                rc.left_top() + egui::vec2(w, 0.0),
                rc.left_top() + egui::vec2(0.0, w),
            ],
            lensbench_gui_kit::theme::warn(ui.visuals()),
            egui::Stroke::NONE,
        ));
    }
    let over_why = || tr("Overridden in this system (right-click to remove)");
    let resp = match (&ro, &solved) {
        (Some(why), _) => resp.on_hover_text(why),
        (None, Some((_, why))) if over => resp.on_hover_text(format!("{why}\n{}", over_why())),
        (None, Some((_, why))) => resp.on_hover_text(why),
        (None, None) if over => resp.on_hover_text(over_why()),
        _ => resp,
    };
    // 直接指定の材料は短い桁で見せるので、全部の桁はここに
    let resp = match mat_full(&r.material).filter(|_| col == Col::Material) {
        Some(all) => resp.on_hover_text(all),
        None => resp,
    };
    if resp.clicked() || resp.double_clicked() || resp.secondary_clicked() {
        out.clicked_any = true;
        // 範囲を選んでいる行の右クリックは範囲を残す（今のセルも動かさない）
        let keep = resp.secondary_clicked() && v.in_range(j);
        click_to(st, j, col, v.shift_down, keep);
        match blk {
            Some(i) => out.select(st, c, i),
            None => out.unselect(st),
        }
    }
    if resp.double_clicked() {
        match &ro {
            Some(why) => out.acts.push(Act::Refused(why.clone())),
            None => out.start = Some((j, col, None)),
        }
    }
    lensbench_gui_kit::widgets::menu::context_form(&resp, |ui| {
        if ro.is_none() {
            out.fx.acts.extend(override_item(ui, c, j, col));
            let of = (c.macros, &v.var_names(c, j, col)[..]);
            let a = cell_menu(ui, &mut st.menu, j, col, r, v.bire_of(j), of);
            // 選んだ行が複数なら、[…] で変えた値は選んだ行全部に
            out.fx.acts.extend(v.spread(c, j, col, a));
        }
        let m = v.row_menu(ui, &mut st.menu, c, j);
        if out.fx.merge(m) {
            ui.close();
        }
    });
}

/// 行の残り（セルの文字の外のクリック・カタログの行を落とす）。カタログの行がこの行の上にあれば true
pub(super) fn row_end(
    rr: &egui::Response,
    st: &mut LensData,
    c: &Ctx,
    v: &View,
    out: &mut Out,
    j: usize,
) -> bool {
    let fold = v.folded(j);
    let blk = v.child_of(j);
    // 面の番号からのドラッグ: ポインタの高さの行まで選ぶ
    if let Some((k, col)) = st.cur.filter(|x| st.drag_rows && x.0 != j) {
        let y = rr.ctx.input(|i| i.pointer.interact_pos()).map(|p| p.y);
        if y.is_some_and(|y| rr.rect.y_range().contains(y)) && v.line(k).is_some() {
            st.cur = Some((j, col));
            st.picked = true;
        }
    }
    let mut over = false;
    // カタログの行を落とす: 行の下の線に差し込む（たたんだブロックの行はブロックの後、像面の行は図と同じく並びの最後）
    if c.rows.len() > 1
        && egui::DragAndDrop::payload::<crate::combo::DropPart>(&rr.ctx)
            .is_some_and(|p| p.0.kind != lensbench_gui_model::catalog::RowKind::Mech)
        && rr
            .ctx
            .pointer_hover_pos()
            .is_some_and(|q| rr.rect.contains(q))
    {
        over = true;
        if rr.ctx.input(|i| i.pointer.any_released()) {
            let p = egui::DragAndDrop::take_payload::<crate::combo::DropPart>(&rr.ctx);
            if let Some((pick, air, lock)) = p.and_then(|p| p.block()) {
                out.acts.push(Act::DropPick {
                    after: j.min(c.rows.len() - 2),
                    pick: Box::new(pick),
                    air,
                    lock,
                });
            }
        }
    }
    if rr.clicked() || rr.double_clicked() {
        out.clicked_any = true;
        let col = st.cur.map_or(Col::R, |x| x.1);
        click_to(st, j, col, v.shift_down, false);
        st.edit = None;
        match blk {
            Some(i) => out.select(st, c, i),
            None => out.unselect(st),
        }
        if let (true, Some((i, _))) = (rr.double_clicked(), fold) {
            out.fx.toggle = Some(c.blocks[i].name.clone());
        }
    }
    over
}

/// 数のセル（on は刻みの種類）の Alt+ドラッグ: 引いた量を egui の一時の記憶に置く
fn num_drag(
    ui: &Ui,
    resp: &egui::Response,
    dd: egui::Id,
    on: Option<Step>,
    text: &str,
    drag: Option<Pull>,
) {
    let alt = ui.input(|i| i.modifiers.alt);
    let Some(step) = on else { return };
    if drag.is_some() || (alt && resp.hovered()) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    if alt && resp.drag_started() {
        if let Ok(x) = text.trim().parse::<f64>() {
            ui.data_mut(|d| d.insert_temp(dd, Pull::new(x, step)));
        }
    } else if let (Some(mut p), true) = (drag, resp.dragged()) {
        lensbench_gui_kit::widgets::num::pull_by(ui, &mut p, resp.drag_delta().x);
        ui.data_mut(|d| d.insert_temp(dd, p));
    }
}

/// セルの ▼・[…] を押した: 選んだ行の中なら、行の範囲を残して列だけ移る
fn open_in(st: &mut LensData, v: &View, j: usize, col: Col) {
    let ranged = v.in_range(j);
    click_to(st, j, col, false, ranged);
    if let (Some(cur), true) = (st.cur.as_mut(), ranged) {
        cur.1 = col;
    }
}

/// 行 j に出ているブロック i を選ぶ: 今のセルはその最初の行に、選んだ行はブロックの全部の行に。Shift なら、前に押した
/// ブロック（セルを選んでいれば、その行のブロック）からここまで
fn click_block(st: &mut LensData, c: &Ctx, v: &View, out: &mut Out, i: usize, j: usize) {
    let (mut a, mut b) = v.block_rows(c, i, j);
    let name = c.blocks[i].name.clone();
    let from = st.block_now().cloned().or_else(|| {
        let k = st.cur?.0;
        Some((k, c.blocks[v.child_of(k)?].name.clone()))
    });
    let from = from.filter(|_| v.shift_down);
    if let Some((k, n)) = &from {
        if let Some(i) = c.blocks.iter().position(|b| b.name == *n) {
            let (x, y) = v.block_rows(c, i, *k);
            (a, b) = (a.min(x), b.max(y));
        }
    }
    st.ins_at = None;
    st.anchor = Some(b);
    st.cur = Some((a, st.cur.map_or(Col::R, |x| x.1)));
    st.whole = Some(a);
    st.by_block = Some(from.unwrap_or((j, name.clone())));
    st.sel = Some(name.clone());
    out.clicked_any = true;
    out.acts.push(Act::Block(name));
}

/// セルを選ぶ（Shift は範囲を広げる、keep は範囲を残す＝範囲の中の右クリック）
fn click_to(st: &mut LensData, j: usize, col: Col, shift: bool, keep: bool) {
    st.ins_at = None;
    st.whole = None;
    if shift {
        st.anchor = st.origin().or(Some(j));
    } else if !keep {
        st.anchor = None;
    }
    if !keep {
        st.cur = Some((j, col));
        st.picked = true;
    }
}
