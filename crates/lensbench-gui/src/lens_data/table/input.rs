//! 表のキー・キーボードの欄・面の挿入削除と、決めたことを当てる（table.rs から分けた）

use super::*;
use lensbench_gui_kit::widgets::{mods::of_key, sheet};

/// 出ている行・列の中で、セル (j, col) から Tab（d = 1）・Shift+Tab（-1）で移る先
fn tab_to(v: &View, (j, col): (usize, Col), d: i32) -> (usize, Col) {
    let r = v.keys.iter().position(|&x| x == j).unwrap_or(0);
    let c = v.cols.iter().position(|&x| x == col).unwrap_or(0);
    let (r, c) = sheet::step(r, c, d, v.keys.len(), v.cols.len());
    (v.keys[r], v.cols[c])
}

/// キー（表をクリックした後。書き換え中は入力欄が使う）: 移動・範囲・書き換えの開始・コピー・貼り付け・挿入・削除
pub(super) fn key_input(ui: &mut Ui, st: &mut LensData, c: &Ctx, v: &View, out: &mut Out) {
    // 打った文字（Ctrl・Alt なし）。セルの書き換えをその文字から始める。選んでいる間は IME をつないでおく
    let at = out.cur_rect.unwrap_or(ui.max_rect());
    let typed = lensbench_gui_kit::widgets::cell_ime::wait(ui, st.cur.map(|_| at), true);
    // Backspace は空の入力欄から（ほかの表と同じ）。種類には空が無い
    let back = st.cur.is_some_and(|x| x.1 != Col::Type);
    let back = back && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Backspace));
    let typed = (typed || back).then(String::new);
    // Shift+F10: 今のセルの右クリックの欄をキーボードで
    if lensbench_gui_kit::widgets::menu::menu_key(ui) {
        if let Some((j, col)) = st.cur {
            let pos = out.cur_pos.unwrap_or_else(|| ui.min_rect().left_top());
            st.kbd_menu = Some((j, col, pos, false));
        }
    }
    // Insert は前に、Alt+Insert は後に。修飾キーは押したときので見る（同じフレームで離しても）。
    // Shift+Insert は Windows の貼り付け（egui も貼り付けにする）なので挿入に使わない
    let (ins_k, ins_shift, del_k) = ui.input(|i| {
        let (mut k, mut sh) = (false, false);
        for e in &i.events {
            match e {
                egui::Event::Key {
                    key: Key::Insert,
                    pressed: true,
                    modifiers,
                    ..
                } if !modifiers.shift => {
                    k = true;
                    sh |= !modifiers.alt;
                }
                _ => {}
            }
        }
        (k, sh, i.key_pressed(Key::Delete))
    });
    out.fx.insert |= ins_k;
    out.fx.insert_before |= ins_shift;
    out.fx.delete |= del_k;
    // Ctrl+D: 面・ブロックの写し
    out.fx.duplicate |= ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::D));
    // Alt+↑↓・PageUp/PageDown: 今のセルの数を増減する（共通の表と同じ刻み、widgets::num）。矢印の移動より先に取る
    if let (Some((n, m)), Some((j, col))) =
        (lensbench_gui_kit::widgets::num::take_alt_arrows(ui), st.cur)
    {
        if let Some(r) = c
            .rows
            .get(j)
            .filter(|_| col.numeric() && v.cell_ro(c, j, col).is_none())
        {
            // 見せている字は丸めてあるので、全桁の値から
            if let Ok(x) = col.edit_text(r).trim().parse::<f64>() {
                let x = lensbench_gui_base::num::nudge(
                    x,
                    lensbench_gui_kit::widgets::num::key_step(
                        m,
                        lensbench_gui_model::lens_data::step(j, &r.typ, col),
                    ) * n,
                    false,
                );
                out.acts.extend(commit_act(
                    r,
                    j,
                    col,
                    &lensbench_gui_base::text::edit_num(x),
                ));
            }
        }
    }
    let (up, down, left, right, tab, enter_k, f2, esc, ctrl, lkey) = ui.input(|i| {
        (
            i.key_pressed(Key::ArrowUp),
            i.key_pressed(Key::ArrowDown),
            i.key_pressed(Key::ArrowLeft),
            i.key_pressed(Key::ArrowRight),
            i.key_pressed(Key::Tab)
                .then_some(if of_key(i, &[Key::Tab]).shift { -1 } else { 1 }),
            i.key_pressed(Key::Enter),
            i.key_pressed(Key::F2),
            i.key_pressed(Key::Escape),
            of_key(i, &[Key::Enter]).command,
            // 文字を打つと書き換えを始めるので、ロックは Ctrl+L
            of_key(i, &[Key::L]).command && i.key_pressed(Key::L),
        )
    });
    // コピー（Ctrl+C）・切り取りはコピーだけ・貼り付け（Ctrl+V）。タブ区切りで Excel と行き来できる
    let (copy, paste) = ui.input(|i| {
        let copy = i
            .events
            .iter()
            .any(|e| matches!(e, egui::Event::Copy | egui::Event::Cut));
        let paste = i.events.iter().find_map(|e| match e {
            egui::Event::Paste(t) => Some(t.clone()),
            _ => None,
        });
        (copy, paste)
    });
    if copy {
        // 全部の行（Ctrl+A）を写すときは、たたんだブロックの中も全部の面を見出しつきで（表計算で直して貼り戻すと列を
        // 名前で合わせる）。一部の行なら、たたんだ行は除く。行を選んでいなければ今のセルだけ
        let headers = v.keys.len() > 1 && v.selected.len() == v.keys.len();
        let sel: Vec<usize> = if headers {
            (0..c.rows.len()).collect()
        } else {
            let plain = |j: &usize| v.folded(*j).is_none();
            v.selected.iter().copied().filter(plain).collect()
        };
        let cell = (st.cur).filter(|x| st.anchor.is_none() && st.whole != Some(x.0));
        if let Some((j, col)) = cell {
            if v.folded(j).is_none() || col == Col::T {
                ui.ctx().copy_text(copy_rows(c.rows, &[j], &[col], false));
            }
        } else if !sel.is_empty() {
            ui.ctx()
                .copy_text(copy_rows(c.rows, &sel, &v.cols, headers));
        }
    }
    // Ctrl+Shift+V・右クリックの「挿入して貼り付け」は面を挿入して（右クリックは次のフレームの Paste まで覚える）
    if st.paste_insert.is_some() && ui.ctx().cumulative_pass_nr() > st.paste_asked + 30 {
        st.paste_insert = None;
    }
    let insert_paste = ui.input(|i| i.modifiers.shift) || st.paste_insert == Some(true);
    if paste.is_some() {
        st.paste_insert = None;
    }
    if let (Some(_), Some(_), true) = (&paste, st.cur, insert_paste) {
        // 面を足して貼り付ける操作は組合せの系ではまだできない
        out.acts.push(Act::Refused(
            tr("Inserting surfaces and pasting is not available in a system built from elements")
                .into(),
        ));
    } else if let (Some(t), Some((j, col))) = (paste, st.cur) {
        // 貼り付け先: 範囲を選んでいれば範囲の行、なければ今の行から下へ
        let from = if v.selected.len() > 1 {
            v.selected[0]
        } else {
            j
        };
        let p0 = v.keys.iter().position(|&x| x == from).unwrap_or(0);
        let targets: Vec<usize> = if v.selected.len() > 1 {
            v.selected.clone()
        } else {
            v.keys[p0..].to_vec()
        };
        let ci = v.cols.iter().position(|&x| x == col).unwrap_or(0);
        // 貼り付けは 1 つの操作（元に戻すは 1 段）
        let clip = copied();
        let p = Paste {
            rows: c.rows,
            targets: &targets,
            ranged: v.selected.len() > 1,
            folded: &|j| v.folded(j).is_some(),
            cols: &v.cols,
            all_cols: &v.all_cols,
            ci,
            ro: &|j, col| c.cell_ro(j, col),
            clip: clip.as_ref(),
            derived: c.derived,
            bare: c.bare,
        };
        out.acts.extend(p.acts(&t));
    }
    // Ctrl+A: 表の全部の行を選ぶ（表を使っているとき。マルチコンフィグの次の構成より先に取る）。今のセルは動かさない
    // （続けて打った字は、選ぶ前にいたセルに入る）
    let all = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::A));
    if all && !v.keys.is_empty() {
        let cur = st.cur.unwrap_or((v.keys[0], Col::R));
        st.cur = Some(cur);
        st.anchor = v.keys.last().copied();
        st.all = Some(cur.0);
    }
    if !v.keys.is_empty() {
        let (j, col) = st.cur.unwrap_or((v.keys[0], Col::R));
        let pos = v.keys.iter().position(|&x| x == j).unwrap_or(0);
        let ci = v.cols.iter().position(|&x| x == col).unwrap_or(2);
        let mut moved = None;
        if up && pos > 0 {
            moved = Some((v.keys[pos - 1], col));
        } else if down && pos + 1 < v.keys.len() {
            moved = Some((v.keys[pos + 1], col));
        } else if left && ci > 0 {
            moved = Some((j, v.cols[ci - 1]));
        } else if right && ci + 1 < v.cols.len() {
            moved = Some((j, v.cols[ci + 1]));
        } else if let (Some(d), true) = (tab, st.cur.is_some()) {
            moved = Some(tab_to(v, (j, col), d));
        } else if (up || down || left || right || tab.is_some()) && st.cur.is_none() {
            moved = Some((j, col));
        }
        if let Some(m) = moved {
            // Shift+↑↓ は範囲を広げる
            let shift = ui.input(|i| of_key(i, &[Key::ArrowUp, Key::ArrowDown]).shift);
            if shift && (up || down) {
                st.anchor = st.origin().or(Some(j));
            } else if up || down || m.0 != j {
                st.anchor = None;
            }
            st.whole = None;
            st.cur = Some(m);
            st.picked = true;
            st.hscroll = left || right || tab.is_some();
            match v.child_of(m.0) {
                Some(i) => out.select(st, c, i),
                None => out.unselect(st),
            }
        }
        if let Some((j, col)) = st.cur {
            let on_block = v.folded(j).filter(|_| col != Col::T);
            if v.fold && ((ctrl && enter_k) || (enter_k && on_block.is_some())) {
                // たたんだ行は Enter で開く、開いたブロックの中の面は Ctrl+Enter でそのブロックをたたむ
                if let Some(i) = v.child_of(j) {
                    out.fx.toggle = Some(c.blocks[i].name.clone());
                }
            } else if let (true, Some((_, name))) = (f2, st.block_now()) {
                out.acts.push(Act::Rename(name.clone()));
            } else if enter_k || f2 || typed.is_some() {
                match v.cell_ro(c, j, col) {
                    Some(why) => out.acts.push(Act::Refused(why)),
                    None => out.start = Some((j, col, typed.clone())),
                }
            }
        }
    }
    if lkey {
        if let Some(s) = st.sel.clone() {
            let now = c.locked.contains(&s);
            out.acts.push(Act::Lock(s, !now));
        }
    }
    if esc {
        st.cur = None;
        st.anchor = None;
    }
}

/// キー・字と、ほかの所を押した出来事が 1 フレームに重なったとき（描画が遅い）: 押すより前に届いた分を、今のセルに当てて
/// から描く（打った字は今のセルに書く）
pub(super) fn keys_before_press(ui: &mut Ui, st: &mut LensData, c: &Ctx, v: &View, out: &mut Out) {
    let free = lensbench_gui_kit::widgets::key_turn::free(ui);
    if !(free && st.active.held() && st.edit.is_none() && st.kbd_menu.is_none()) {
        return;
    }
    let mut pre = Out::default();
    let cell = st.cell_rect;
    if !cell_ime::before_press(ui, cell, |ui| key_input(ui, st, c, v, &mut pre)) {
        return;
    }
    let start = pre.start.take().filter(|x| x.2.is_some());
    // 面を足す・消すキーは字より先に届いている。効くのは文書を組み直してからで、続けて打った字を入れる面はまだ無い
    surfaces(st, c, v, &mut pre);
    let fx = &pre.fx;
    let edited = (fx.insert || fx.duplicate || fx.delete)
        && !matches!(pre.acts.last(), Some(Act::Refused(_)));
    if let Some(((j, col, _), typed)) = start.zip(cell_ime::typed_at_once(ui)) {
        let names = if col == Col::Coating {
            c.coats
        } else {
            c.glasses
        };
        if edited {
            let why = trf(
                "{} was not entered: the surfaces were just added or deleted (type it again)",
                &[&typed],
            );
            pre.acts.push(Act::Refused(why));
        } else {
            pre.commit = Some((j, col, settle(col, names, c.rows, typed)));
        }
    }
    apply(ui, st, c, v, &mut pre);
    out.acts.append(&mut pre.acts);
}

/// キーボード（Shift+F10）・セルの [...] で開いたセルの欄（右クリックと同じ中身。Esc・外のクリックで閉じる）
pub(super) fn kbd_menu(ui: &mut Ui, st: &mut LensData, c: &Ctx, v: &View, out: &mut Out) {
    if let Some((j, col, pos, cell_only)) = st.kbd_menu {
        if j >= c.rows.len() || v.folded(j).is_some() {
            st.kbd_menu = None;
        } else {
            let r = &c.rows[j];
            let ro = v.cell_ro(c, j, col);
            let menu = &mut st.menu;
            let fresh = std::mem::take(&mut st.kbd_fresh);
            let close = lensbench_gui_kit::widgets::menu::float_menu(
                ui,
                ui.scope_id().with("ld_kbd_menu"),
                pos,
                340.0,
                fresh,
                |ui| {
                    let mut done = false;
                    if ro.is_none() {
                        if let Some(a) = override_item(ui, c, j, col) {
                            done = true;
                            out.acts.push(a);
                        }
                        let of = (c.macros, &v.var_names(c, j, col)[..]);
                        let a = cell_menu(ui, menu, j, col, r, v.bire_of(j), of);
                        done |= !a.is_empty();
                        // 選んだ行が複数なら、[…] で変えた値は選んだ行全部に
                        out.acts.extend(v.spread(c, j, col, a));
                    }
                    if !cell_only {
                        let m = v.row_menu(ui, menu, c, j);
                        done |= out.fx.merge(m);
                    }
                    done
                },
            );
            if close {
                st.kbd_menu = None;
                st.active.take();
            }
            if out.fx.detail {
                st.show_settings = true;
            }
            // キーボードの欄で選んだ操作（表の右クリックの分は上で渡した）
            out.acts.append(&mut out.fx.acts);
        }
    }
}

/// 選んだ範囲の書き出しと、面の挿入・削除
pub(super) fn surfaces(st: &mut LensData, c: &Ctx, v: &View, out: &mut Out) {
    if out.export_btn {
        match v
            .sel_span
            .map(|[a, b]| [a.max(1), b.min(v.last.saturating_sub(1))])
        {
            Some([a, b]) if a <= b => out.acts.push(Act::ExportRange([a, b])),
            _ => out.acts.push(Act::Refused(
                tr("Select the surfaces to export (not the object or image surface)").into(),
            )),
        }
    }
    // 面の挿入・削除（1 フレームに重なったら、挿入・写し・削除の順に 1 つだけ）
    let e = match &out.fx {
        fx if fx.insert && fx.insert_before => RowEdit::InsertBefore,
        fx if fx.insert => RowEdit::InsertAfter,
        fx if fx.duplicate => RowEdit::Duplicate,
        fx if fx.delete => RowEdit::Delete,
        _ => return,
    };
    // 選んでいなければ像面の前に足す
    let cur = (st.cur.map(|x| x.0)).or(out.fx.insert.then_some(v.last));
    let Some(j) = cur else { return };
    // 帯・右クリックから足した後も、続けて表のキーで直せるようにする
    st.active.take();
    let t = TableRows {
        rows: c.rows,
        blocks: c.blocks,
        locked: c.locked,
        selected: &v.selected,
        fold: &|j| v.folded(j),
    };
    let done = t.edit(j, e);
    out.acts.push(done.act);
    st.deleted = done.now.map(|_| (st.anchor, st.cur, st.all));
    if let Some(at) = done.added {
        st.ins_at = Some((at, c.rows.len()));
    }
    if let Some(row) = done.now {
        st.anchor = None;
        st.cur = Some((row, st.cur.map_or(Col::R, |x| x.1)));
    }
}

/// 決めたことを当てる: 書き換えの開始・確定、開く・たたむ、右クリックの貼り付け
pub(super) fn apply(ui: &mut Ui, st: &mut LensData, c: &Ctx, v: &View, out: &mut Out) {
    // 選んだ行の中のセルを ▼ で開いたときは、範囲の端の行を動かさない
    let to = |cur, j, col| match cur {
        Some((k, _)) if v.in_range(j) => Some((k, col)),
        _ => Some((j, col)),
    };
    if let Some((j, col, typed)) = out.start.take() {
        st.cur = to(st.cur, j, col);
        let r = &c.rows[j];
        // 打った文字から（その文字だけ）、Enter・F2・ダブルクリックは今の値（丸めない値）を全部選んで
        let (text, select_all) = match typed {
            Some(t) => (t, false),
            None => (col.edit_text(r), true),
        };
        st.edit = Some(Editing {
            j,
            col,
            text,
            focused: false,
            select_all,
            pick: 0,
            list_hover: false,
            filtered: !select_all,
            moved: false,
            scroll: true,
            error: None,
            choices: None,
            leave: Default::default(),
        });
        if col == Col::Material && c.glasses.is_empty() {
            out.acts.push(Act::NeedGlasses);
        }
        if col == Col::Coating {
            out.acts.push(Act::NeedCoatings);
        }
    }
    if let Some((j, col, text)) = out.commit.take() {
        st.active.take_if_free();
        let text = typed_text(col, text);
        let mut act = typed_act(c.rows, c.glasses, j, col, &text);
        // Ctrl+Enter か候補から選んで決めると、選んだ行全部の同じ列に同じ値（変えられない・同じ値の行は飛ばす。1 つの操作）
        let fill = std::mem::take(&mut out.fill) && v.in_range(j);
        if fill && !matches!(act, Some(Act::Refused(_))) {
            let ro = |k, col| c.cell_ro(k, col);
            let folded = |k| v.folded(k).is_some();
            out.acts.extend(v.fill(c, &col, &folded, &ro).fill(&text));
            act = None;
        }
        let refused = match &act {
            Some(Act::Refused(e)) => Some(e.clone()),
            _ => None,
        };
        if let Some(e) = refused {
            // 誤りなら欄を閉じず、打った文字を残して赤枠と理由を出す（Esc で取り消し）
            st.edit = Some(Editing {
                j,
                col,
                text,
                focused: false,
                select_all: false,
                pick: 0,
                list_hover: false,
                filtered: true,
                moved: false,
                scroll: false,
                error: Some(e),
                choices: None,
                leave: Default::default(),
            });
            st.cur = to(st.cur, j, col);
        } else {
            st.edit = None;
            if let Some(a) = act {
                out.acts.push(a);
            }
        }
        // Tab・↑↓ で決めたら隣のセルへ
        if let Some((dr, dc)) = out.after.filter(|_| st.edit.is_none()) {
            st.cur = Some(if dr == 0 {
                tab_to(v, (j, col), dc)
            } else {
                let pos = v.keys.iter().position(|&x| x == j).unwrap_or(0) as i32;
                let p = (pos + dr).clamp(0, v.keys.len() as i32 - 1) as usize;
                (v.keys[p], col)
            });
            st.hscroll = dc != 0;
        }
    }
    if let Some(name) = out.fx.toggle.take() {
        if st.open.remove(&name) {
            // たたんだブロックの中の面を選んでいたら、たたんだ行（続く面の最後）へ
            if let (Some((j, col)), Some(b)) = (st.cur, c.blocks.iter().find(|b| b.name == name)) {
                if b.surfs.contains(&j) {
                    st.cur = Some((run_end(b, j), col));
                    st.edit = None;
                }
            }
        } else if let Some(path) = path_to(c.blocks, &name) {
            // 外のブロックも開く（たたんだ外のブロックの中では見えないので）
            st.open.extend(path);
        }
        st.active.take();
    }
    // 右クリックの貼り付け: クリップボードを頼み、次のフレームの Paste で貼る
    if let Some(p) = out.fx.paste {
        st.paste_insert = Some(p);
        st.paste_asked = ui.ctx().cumulative_pass_nr();
        st.active.take();
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
    }
}

/// 「…」の CSV の保存・読み込み: 全部の面を（たたんだ行・隠した列に依らず）見出しつきで
pub(super) fn csv(st: &mut LensData, c: &Ctx, v: &View, out: &mut Out, ask: Option<bool>) {
    let id = egui::Id::unique("lens_data_csv");
    match ask {
        Some(true) => sheet::ask_file(sheet::FileReq::Save {
            text: csv_text(c.rows, &v.all_cols),
        }),
        Some(false) => sheet::ask_file(sheet::FileReq::Open { id }),
        None => {}
    }
    if let Some(text) = sheet::take_csv(id) {
        let all: Vec<usize> = (0..c.rows.len()).collect();
        let clip = copied();
        let p = Paste {
            rows: c.rows,
            targets: &all,
            ranged: false,
            folded: &|_| false,
            cols: &v.all_cols,
            all_cols: &v.all_cols,
            ci: 0,
            ro: &|j, col| c.cell_ro(j, col),
            clip: clip.as_ref(),
            derived: c.derived,
            bare: c.bare,
        };
        out.acts.extend(p.acts(&text));
        st.active.take();
    }
}
