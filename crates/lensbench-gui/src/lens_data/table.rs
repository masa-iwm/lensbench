//! 面の表を描く（[`ui`]）。1 つの関数だった描画・キー・編集の確定・メニューを、表の段（[`View`]・[`Out`]）と
//! セル・キー・確定・詳細設定の関数に分けた（lens_data.rs から分けた）

use std::collections::HashMap;

use egui::{Color32, Key, RichText, Sense, Ui};
use egui_extras::Column;

mod cells;
mod input;

use super::bar::{bar_ui, block_menu};
use super::prefs::columns_menu;
use super::*;
use cells::{block_cell, cell, num_cell, row_end};
use input::{apply, csv, kbd_menu, key_input, keys_before_press, surfaces};
use lensbench_gui_kit::widgets::key_turn;
use lensbench_gui_kit::widgets::{cell_ime, fields};

/// このフレームの表（行・列・選択など、描く前に一度だけ求めるもの）
struct View {
    lines: Vec<Line>,
    /// 面 → 行（行ごとに何度も引くので表にする）
    line_ix: HashMap<usize, usize>,
    /// 行の鍵の面
    keys: Vec<usize>,
    /// 出している列
    cols: Vec<Col>,
    /// 全部の列（見出しつきの貼り付けは、隠した列にも名前で当てる）
    all_cols: Vec<Col>,
    /// 選んだ行（Shift+クリック・Shift+↑↓ で範囲。コピー・貼り付け・削除・玉や群を作る）
    selected: Vec<usize>,
    /// 選んだ行の面の範囲（たたんだ行はブロックの最初の面から）
    sel_span: Option<[usize; 2]>,
    sel_block: Option<String>,
    /// 像面の番号
    last: usize,
    /// 「ブロック」の見せ方（たたむ・開く）
    fold: bool,
    weak: Color32,
    accent: Color32,
    shift_down: bool,
    /// 面の複屈折の値（ガラスの追加設定。serve の surface_data で読む）
    bire: Option<(usize, Value)>,
    cur_typ: Option<String>,
}

const ROW_H: f32 = 20.0;

/// 列の並びの見分け（パラメータの列の数・言語・隠した列・覚えた幅が無いか）
type ColLook = (u8, bool, Vec<String>, bool);

/// 列の幅を覚えるために、前のフレームから持ち越すもの
#[derive(Clone)]
struct SeenCols {
    look: ColLook,
    widths: Vec<f32>,
    /// 利用者が境を引いた（ダブルクリックした）列と、あと何フレームその列の変化を利用者のものとするか
    held: Option<(usize, u8)>,
}

/// 利用者が境を触っている列。表の部品（egui_extras）が境に付ける id で見る（`flow_lens_data_column_width` が確かめる）
fn held_col(ui: &Ui, table: egui::Id, n: usize) -> Option<usize> {
    let id = table.with("resize_column");
    (0..n).find(|&i| {
        let r = ui.ctx().read_response(id.with(i));
        r.is_some_and(|r| r.dragged() || r.drag_stopped() || r.double_clicked())
    })
}

impl View {
    fn line(&self, j: usize) -> Option<&Line> {
        self.line_ix.get(&j).map(|&i| &self.lines[i])
    }

    fn folded(&self, j: usize) -> Option<(usize, usize)> {
        self.line(j).and_then(|l| l.fold)
    }

    /// 行 j が、2 行以上選んだ範囲の中か
    fn in_range(&self, j: usize) -> bool {
        self.selected.len() > 1 && self.selected.contains(&j)
    }

    /// 面 j の行の属するブロック（選ぶ・開くブロック）
    fn child_of(&self, j: usize) -> Option<usize> {
        self.line(j).and_then(|l| l.blk)
    }

    /// 行 j のまわりで、ブロック i の面が続く行（最初と最後の鍵）
    fn block_rows(&self, c: &Ctx, i: usize, j: usize) -> (usize, usize) {
        let of = |k: &&usize| c.blocks[i].surfs.contains(k);
        let at = self.keys.iter().position(|&k| k == j).unwrap_or(0);
        let first = self.keys[..=at].iter().rev().take_while(of).last();
        let last = self.keys[at..].iter().take_while(of).last();
        (*first.unwrap_or(&j), *last.unwrap_or(&j))
    }

    fn bire_of(&self, j: usize) -> Option<&Value> {
        self.bire.as_ref().filter(|b| b.0 == j).map(|b| &b.1)
    }

    /// 面 j の列 col を変えられない理由（ロック・組合せ・その面タイプに無いパラメータ）
    fn cell_ro(&self, c: &Ctx, j: usize, col: Col) -> Option<String> {
        // たたんだブロックの行で変えられるのは、後の間隔だけ（ほかの列は、見えていない最後の面の値になる）
        if self.folded(j).is_some() && col != Col::T {
            return Some(tr("Open the block to change its surfaces").into());
        }
        c.cell_ro(j, col)
    }

    /// 面 j の列 col の右クリックで最適化の変数にする値（選んだ行の全部）
    fn var_names(&self, c: &Ctx, j: usize, col: Col) -> Vec<Vec<String>> {
        var_names(c.rows, (j, col), &self.selected, &|k, col| {
            self.cell_ro(c, k, col)
        })
    }

    /// 今の列 col を、選んだ行にまとめて書く
    fn fill<'a>(
        &'a self,
        c: &'a Ctx,
        col: &'a Col,
        folded: &'a dyn Fn(usize) -> bool,
        ro: &'a dyn Fn(usize, Col) -> Option<String>,
    ) -> Paste<'a> {
        Paste {
            rows: c.rows,
            targets: &self.selected,
            ranged: false,
            folded,
            cols: std::slice::from_ref(col),
            all_cols: &self.all_cols,
            ci: 0,
            ro,
            clip: None,
            derived: c.derived,
            bare: c.bare,
        }
    }

    /// 面 j のセル（列 col）の欄で決めた操作を、選んだ行が複数なら選んだ行全部に
    fn spread(&self, c: &Ctx, j: usize, col: Col, acts: Vec<Act>) -> Vec<Act> {
        if !self.in_range(j) {
            return acts;
        }
        let ro = |k, col| self.cell_ro(c, k, col);
        let folded = |k| self.folded(k).is_some();
        let mut out = Vec::new();
        for a in fan_out(acts, j, &self.selected, &ro) {
            match a {
                Act::Ops(ops) => out.extend(self.fill(c, &col, &folded, &ro).fill_ops(j, ops)),
                a => out.push(a),
            }
        }
        out
    }

    /// 面 j の行の右クリックの欄（面の番号・ブロックの列・セル・キーボードの 4 か所で同じ）
    fn row_menu(&self, ui: &mut Ui, menu: &mut CellMenu, c: &Ctx, j: usize) -> RowMenu {
        let row_ro = locked_at(c.blocks, c.locked, j)
            .map(|n| trf("The contents of {} are locked (surfaces and glass)", &[&n]));
        row_menu(
            ui,
            menu,
            j,
            &c.rows[j],
            row_ro.as_deref(),
            self.last,
            self.sel_span,
            c.rows,
            c.blocks,
            c.groups,
        )
    }
}

/// このフレームで決めたこと（セル・キー・メニューから。描き終えてから当てる）
#[derive(Default)]
struct Out {
    acts: Vec<Act>,
    /// 右クリックの欄・帯・キーで決めた操作（足す・消す・貼る・詳細設定）
    fx: RowMenu,
    /// 今のセルの範囲（描いたとき）
    cur_rect: Option<egui::Rect>,
    /// 書き換えを始めるセル（面、列、打った文字。None は今の値を全部選んで）
    start: Option<(usize, Col, Option<String>)>,
    /// 決めた書き換え（面、列、文字）と、その後に今のセルを動かす向き（行、列）
    commit: Option<(usize, Col, String)>,
    after: Option<(i32, i32)>,
    cancel: bool,
    /// Ctrl+Enter か候補から選んで決めた: 選んだ行全部に
    fill: bool,
    clicked_any: bool,
    /// 書き換え中のセルを描いた
    edit_drawn: bool,
    cur_pos: Option<egui::Pos2>,
    /// 横に見える所へスクロールする今のセル（表の中の縦のスクロールは横の行き先を捨てるので、外の横のスクロールで）
    hscroll_to: Option<egui::Rect>,
    export_btn: bool,
}

impl Out {
    /// ブロック i を選ぶ（変わったときだけ知らせる）
    fn select(&mut self, st: &mut LensData, c: &Ctx, i: usize) {
        if st.sel.as_deref() != Some(c.blocks[i].name.as_str()) {
            st.sel = Some(c.blocks[i].name.clone());
            self.acts.push(Act::Select(st.sel.clone()));
        }
    }

    /// ブロックを選ばない（ブロックの外の面を選んだとき。選んでいたときだけ知らせる）
    fn unselect(&mut self, st: &mut LensData) {
        if st.sel.take().is_some() {
            self.acts.push(Act::Select(None));
        }
    }
}

/// 表のパネルを描く: 上に 1 行の帯、下に表
pub(crate) fn ui(ui: &mut Ui, st: &mut LensData, pf: &mut LensTable, c: &Ctx) -> Vec<Act> {
    let mut out = Out::default();
    let weak = theme::weak_text(ui.visuals());
    let accent = ui.visuals().selection.stroke.color;
    if st
        .sel
        .as_ref()
        .is_some_and(|s| !c.blocks.iter().any(|b| &b.name == s))
    {
        st.sel = None;
    }
    // 離したフレームは、離した所の行まで広げてから終える
    st.drag_rows &= ui.input(|i| i.pointer.primary_down() || i.pointer.any_released());
    if ui.input(|i| i.pointer.any_pressed()) {
        st.press = None;
        // 前のフレームで離したドラッグを続けない
        st.drag_rows = false;
    }
    let bar = bar_ui(ui, st, pf, c);
    out.export_btn = bar.export;
    out.fx = bar.fx;
    ui.add_space(2.0);
    // 消えたブロックは開いた組から外す
    st.open.retain(|n| c.blocks.iter().any(|b| &b.name == n));
    // 木・図の「面を見る」: たたんだ外のブロックを開いて見えるように
    if let Some(path) = st.reveal.as_ref().and_then(|n| path_to(c.blocks, n)) {
        st.open.extend(path);
    }
    let fold = pf.show == Show::Blocks;
    let lines = row_lines(st, fold, c);
    let keys: Vec<usize> = lines.iter().map(|l| l.key).collect();
    let line_ix: HashMap<usize, usize> =
        lines.iter().enumerate().map(|(i, l)| (l.key, i)).collect();
    // 面を足した後は、新しい面の表が届いたら今のセルを足した面へ（届くまでは今のセルを動かさない）
    if let Some((at, n)) = st.ins_at {
        if c.rows.len() != n {
            st.ins_at = None;
            st.cur = Some((at, st.cur.map_or(Col::R, |x| x.1)));
            st.anchor = None;
        }
    }
    // 今のセルが見えない面（たたんだブロックの中）なら、それを含むたたんだ行へ
    if let (Some((j, col)), None) = (st.cur, st.ins_at) {
        let vis = visible_key(&lines, c.blocks, j);
        if vis != Some(j) {
            let all = st.is_all();
            st.cur = vis.map(|k| (k, col));
            st.all = vis.filter(|_| all);
            st.edit = None;
        }
    }

    let bire = st
        .insp
        .data
        .as_ref()
        .map(|(dj, v)| (*dj, v["data"]["bire"].clone()));
    // 今の行が移ったら、全部の選びは終わり（同じ行に戻っても戻らない）
    st.all = st.all.filter(|_| st.is_all());
    let selected = st.picked_rows(&keys);
    // パラメータの列は系の面タイプの最大の数（OpticStudio の Par 1〜）
    let npar = c.rows.iter().map(|r| par_count(&r.typ)).max().unwrap_or(0);
    let cols = pf.cols(npar);
    // 隠した列のセルは選んでおかない
    if let Some((j, col)) = st.cur {
        if !cols.contains(&col) {
            st.cur = Some((j, Col::R));
            st.edit = None;
        }
    }
    let mut v = View {
        lines,
        line_ix,
        keys,
        cols,
        all_cols: Col::all(npar),
        selected,
        sel_span: None,
        sel_block: st.sel.clone(),
        last: c.rows.len().saturating_sub(1),
        fold,
        weak,
        accent,
        shift_down: ui.input(|i| i.modifiers.shift),
        bire,
        cur_typ: st
            .cur
            .and_then(|(j, _)| c.rows.get(j))
            .map(|r| r.typ.clone()),
    };
    v.sel_span = {
        let lo = v
            .selected
            .iter()
            .map(|&j| v.folded(j).map_or(j, |(_, a)| a))
            .min();
        let hi = v.selected.iter().copied().max();
        lo.zip(hi).map(|(a, b)| [a, b])
    };
    if let Some((j, Col::Material)) = st.cur {
        if j < c.rows.len() && v.bire_of(j).is_none() && st.insp.asked != Some(j) {
            st.insp.asked = Some(j);
            out.acts.push(Act::NeedData(j));
        }
    }
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let mut top = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("lens_data_full")
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    top.set_clip_rect(rect.intersect(top.clip_rect()));
    keys_before_press(ui, st, c, &v, &mut out);
    table(&mut top, st, pf, c, &v, npar, &mut out);
    if out.cancel {
        st.edit = None;
        st.active.take_if_free();
    }
    if !out.fx.acts.is_empty() {
        st.active.take();
    }
    out.acts.append(&mut out.fx.acts);
    if out.fx.detail {
        st.show_settings = true;
    }
    if out.clicked_any {
        st.active.take();
    } else if ui.input(|i| i.pointer.any_click()) && !ui.ui_contains_pointer() {
        st.active.release();
    }
    // キー（表をクリックした後。書き換え中は入力欄が使う）
    if st.active.held() && st.edit.is_none() && st.kbd_menu.is_none() && key_turn::free(ui) {
        let was = st.cell_rect;
        cell_ime::after_press(ui, was, |ui| key_input(ui, st, c, &v, &mut out));
    }
    st.cell_rect = out.cur_rect;
    kbd_menu(ui, st, c, &v, &mut out);
    surfaces(st, c, &v, &mut out);
    // 書き換え中の行が見える所の外へ送られた: 行は描かれずフォーカスが消えるので、外を押したときと同じに決める
    if !out.edit_drawn && out.commit.is_none() {
        if let Some(e) = st.edit.as_mut().filter(|e| e.error.is_none()) {
            let t = e.leave.take(ui, &e.text, e.select_all);
            out.commit = t.map(|t| (e.j, e.col, t));
        }
    }
    csv(st, c, &v, &mut out, bar.csv);
    apply(ui, st, c, &v, &mut out);
    st.cur_folded = st.cur.is_some_and(|(j, _)| v.folded(j).is_some());
    if st.active.held() && st.cur.is_some() {
        key_turn::keep_tab(ui);
    }
    out.acts
}

/// 表（見出しと行）。横に流す ScrollArea の中
#[allow(clippy::too_many_arguments)]
fn table(
    top: &mut Ui,
    st: &mut LensData,
    pf: &mut LensTable,
    c: &Ctx,
    v: &View,
    npar: u8,
    out: &mut Out,
) {
    let cols = &v.cols;
    let cur_typ = v.cur_typ.as_deref();
    // 幅が足りなければ横に流す（見出しと横のスクロールバーの分を引く）
    let gap = {
        let s = top.spacing().scroll;
        s.bar_width + s.bar_inner_margin + s.bar_outer_margin + 2.0
    };
    let table_h = (top.available_height() - 22.0 - gap).max(20.0);
    egui::ScrollArea::horizontal()
        .id_salt("lens_data_h")
        .show(top, |ui| {
            // 文字を選べるラベルはクリックを取ってしまう（セルの空き・行のクリックが行に届かない）
            ui.style_mut().interaction.selectable_labels = false;
            // 面の列の幅は見出しが入る幅から（英語の「Surface」が切れない）
            let surf_w =
                ui.fonts_mut(|f| {
                    f.layout_no_wrap(
                        tr("Surface").into(),
                        egui::TextStyle::Body.resolve(ui.style()),
                        egui::Color32::WHITE,
                    )
                })
                .size()
                .x + 2.0 * ui.spacing().item_spacing.x
                    + 4.0;
            // 小さい係数の指数と、自動の径の「(自動)」が切れない幅
            let par_w = cells::width_of(ui, "-8.88888e-88", Col::Par(1));
            let auto = format!("88.888888 ({})", tr("Auto"));
            let auto_w = cells::width_of(ui, &auto, Col::Semi);
            // 列の並びが変わったら、覚えた幅から決め直す
            let look = (
                npar,
                lensbench_gui_base::i18n::is_ja(),
                pf.hide.clone(),
                pf.widths.is_empty(),
            );
            let seen_id = egui::Id::unique("lens_data_widths");
            let seen: Option<SeenCols> = ui.data(|d| d.get_temp(seen_id));
            let seen = seen.filter(|s| s.look == look);
            let table_id = ui.scope_id().with(egui::IdSalt::new("lens_data"));
            let mut table = lensbench_gui_kit::widgets::table(ui)
                .edge_margin(false)
                .id_salt("lens_data")
                .max_scroll_height(table_h)
                // 低いパネルでも表は自分の矩形に収める（既定の 200 だと矩形の下へはみ出し、最後の行が下の帯に隠れる）
                .min_scrolled_height(0.0)
                .auto_shrink([false, true])
                .striped(true)
                .resizable(true)
                .sense(Sense::click())
                .column(Column::initial(pf.width("surface", surf_w.max(40.0))).at_least(30.0))
                .column(Column::initial(pf.width("block", 70.0)).at_least(30.0));
            if seen.is_none() {
                table.reset();
            }
            for (n, &col) in cols.iter().enumerate() {
                table = table.column(if n + 1 == cols.len() {
                    // 残りの幅が無くても、最後の係数の指数は切れない
                    Column::remainder().at_least(match col {
                        Col::Par(_) => par_w,
                        Col::Semi | Col::Mech => auto_w,
                        _ => 50.0,
                    })
                } else {
                    let usual = match col {
                        Col::Type => 70.0,
                        Col::Par(_) => par_w,
                        Col::Semi | Col::Mech => auto_w,
                        // 平らな面の「Infinity」が切れない幅
                        c if c.numeric() => 92.0,
                        // 直接指定の「1.85150, 40.78」と一覧の「▾」が並んで切れない幅
                        Col::Material => 130.0,
                        _ => 90.0,
                    };
                    Column::initial(pf.width(&col.key(), usual)).at_least(40.0)
                });
            }
            let cur = st.cur.map(|x| x.0);
            if cur != st.scrolled {
                if let Some(pos) = cur.and_then(|j| v.keys.iter().position(|&x| x == j)) {
                    table = table.scroll_to_row(pos, None);
                }
                st.scrolled = cur;
            }
            // 「面を見る」のブロックの最初の行（表のブロックの無い要素は印を付けた面）
            if let Some(name) = st.reveal.take() {
                let block = c.blocks.iter().find(|b| b.name == name);
                let first = block
                    .and_then(|b| b.surfs.first().copied())
                    .or(st.hl.first().map(|r| r[0]));
                let line = first.and_then(|j| visible_key(&v.lines, c.blocks, j));
                if let Some(pos) = line.and_then(|k| v.keys.iter().position(|&x| x == k)) {
                    table = table.scroll_to_row(pos, Some(egui::Align::Center));
                }
            }
            let mut widths = Vec::with_capacity(cols.len() + 2);
            // カタログの行がその上にある行（見えている行の番号）と矩形
            let mut over = None;
            let body = table
                .header(22.0, |mut h| {
                    // 見出しは折り返さない（2 行に折れて行に重ならない）
                    let mut head = |t: &str, hint: Option<String>| {
                        h.col(|ui| {
                            // 列の幅（`col` が返す矩形は字の範囲なので使わない）
                            widths.push(ui.max_rect().width());
                            let r = ui.add(
                                egui::Label::new(RichText::new(t).strong())
                                    .sense(Sense::click())
                                    .truncate(),
                            );
                            lensbench_gui_kit::widgets::menu::context_menu(&r, |ui| {
                                columns_menu(ui, pf)
                            });
                            if let Some(hint) = hint {
                                r.on_hover_text(hint);
                            }
                        });
                    };
                    head(tr("Surface"), None);
                    head(tr("Blocks"), None);
                    for &col in cols {
                        let t = col.header(cur_typ);
                        let hint = match col {
                            Col::Par(i) => Some(trf("Par {}: {}", &[&i, &t])),
                            _ => None,
                        };
                        head(&t, hint);
                    }
                })
                .body(|body| {
                    body.rows(ROW_H, v.keys.len(), |mut row| {
                        let j = v.keys[row.index()];
                        // 「面」の見せ方で面を選んだら、選んだ行だけを目立たせる
                        let whole = v.fold || !st.on_face;
                        let in_sel = whole
                            && v.child_of(j)
                                .is_some_and(|i| in_block(c.blocks, i, v.sel_block.as_deref()));
                        let in_hl = whole && st.hl.iter().any(|r| r[0] <= j && j <= r[1]);
                        row.set_selected(in_sel || in_hl || v.selected.contains(&j));
                        row.col(|ui| num_cell(ui, st, c, v, out, j));
                        row.col(|ui| block_cell(ui, st, c, v, out, j));
                        for &col in &v.cols {
                            row.col(|ui| cell(ui, st, c, v, out, j, col));
                        }
                        let r = row.response();
                        if row_end(&r, st, c, v, out, j) {
                            over = Some((row.index(), r.rect));
                        }
                    });
                });
            if let Some((i, r)) = over {
                // 1 つの要素の面の間には入らないので、線は要素の最後の面の下に（下に隠れていれば表の下の端）
                let after = v.keys[i].min(c.rows.len() - 2);
                let k = visible_key(&v.lines, c.blocks, insert_line(c.spans, after));
                let k = k.and_then(|k| v.keys.iter().position(|&x| x == k));
                let rows = k.map_or(0.0, |k| k as f32 - i as f32);
                let y = r.bottom() + rows * (ROW_H + ui.spacing().item_spacing.y);
                let color = ui.visuals().selection.stroke.color;
                ui.painter().hline(
                    r.x_range(),
                    y.min(body.inner_rect.bottom()),
                    egui::Stroke::new(2.5_f32, color),
                );
            }
            // 境を引いて変えた幅を覚える（最後の列は残りの幅なので覚えない）。長い名前などの中身で広がった幅は、
            // 利用者が決めたものではないので覚えない。幅は次のフレームに出るので、離した後も少し見る
            let old = seen.filter(|s| s.widths.len() == widths.len());
            let held = match held_col(ui, table_id, widths.len() - 1) {
                Some(i) => Some((i, 2)),
                None => (old.as_ref().and_then(|s| s.held))
                    .and_then(|(i, k)| Some((i, k.checked_sub(1)?))),
            };
            if let (Some(old), Some((i, _))) = (&old, held) {
                if (old.widths[i] - widths[i]).abs() > 0.5 {
                    let name = match i {
                        0 => "surface".to_string(),
                        1 => "block".to_string(),
                        _ => cols[i - 2].key(),
                    };
                    pf.widths.insert(name, widths[i]);
                }
            }
            let look = (look.0, look.1, look.2, pf.widths.is_empty());
            let seen = SeenCols { look, widths, held };
            ui.data_mut(|d| d.insert_temp(seen_id, seen));
            if let Some(r) = out.hscroll_to {
                // 縦は表が scroll_to_row で合わせるので、横だけ（縦の範囲は今の見える所）
                let vis = ui.clip_rect();
                ui.scroll_to_rect(
                    egui::Rect::from_x_y_ranges(r.x_range(), vis.y_range()),
                    None,
                );
            }
            // 横のスクロールバーが最後の行に重ならない（上の table_h でこの分を引いてある）
            lensbench_gui_kit::widgets::scroll_gap(ui);
        });
}

/// 表の行: 「面」は全部の面、「ブロック」（`fold`）は玉・群を 1 行にたたみ（OpticStudio の Black Box のように）、開いた
/// ブロックの中の面をその場に並べる
fn row_lines(st: &LensData, fold: bool, c: &Ctx) -> Vec<Line> {
    let surfs: Vec<usize> = (0..c.rows.len()).collect();
    let is_open = |i: usize| !fold || st.open.contains(&c.blocks[i].name);
    lines_of(c.blocks, None, &surfs, &is_open, 0)
}

/// 右の設定の面 j の材料の節。選んだ行 sel の、変えられる行に効く
fn material_settings(ui: &mut Ui, c: &Ctx, j: usize, sel: &[usize]) -> Vec<Act> {
    let r = &c.rows[j];
    let fixed = |k: usize| {
        let picked = Col::Material.solved(&c.rows[k]).map(|s| s.1);
        picked.or_else(|| c.cell_ro(k, Col::Material))
    };
    let mut t = r.material.clone();
    let mut num = None;
    let mut acts = Vec::new();
    fields::section(ui, "surf-material", tr("Material"), true, |ui| {
        let why = fixed(j);
        if let Some(why) = &why {
            fields::note(ui, why);
        }
        ui.add_enabled_ui(why.is_none(), |ui| {
            let look = crate::glass_edit::Look {
                place: MatPlace::Face,
                name: tr("Glass"),
                kind: tr("Material type"),
                hint: "",
                empty: tr("Air"),
            };
            let mark = |ui: &mut Ui| crate::state_table::mark::face(ui, "material");
            // モデルガラスの数ごとの印（状態ごとの値・最適化の変数）
            let mut num_mark = |ui: &mut Ui, n: &MatNum| {
                let Some(field) = n.field(&r.material) else {
                    return;
                };
                crate::state_table::mark::face(ui, field);
                let names = vec![format!("{j}.{field}")];
                let tip = make_vars(&names);
                let b = ui.small_button("V").on_hover_text(&tip);
                let b = b.accessible_name(&tip);
                if b.clicked() {
                    acts.push(Act::OptVar(names));
                }
            };
            num = crate::glass_edit::material(ui, &mut t, &look, mark, &mut num_mark);
        });
    });
    if t == r.material {
        return acts;
    }
    let sel: Vec<usize> = (sel.iter().copied())
        .filter(|&k| k == j || !c.rows[k].is_cb() && fixed(k).is_none())
        .collect();
    acts.extend(material_acts(c.rows, j, &t, num, &sel));
    acts
}

/// 右の設定の、選んだ面の詳細（開口・傾き偏心・形のデータ・全項目）。表で何行か選んでいれば、変えた値は選んだ行
/// 全部に（変えられない行は飛ばす）
pub(crate) fn surface_settings(
    ui: &mut Ui,
    st: &mut LensData,
    pf: &LensTable,
    c: &Ctx,
) -> Vec<Act> {
    let mut acts = Vec::new();
    let Some(j) = st.cur.map(|x| x.0).filter(|&j| j < c.rows.len()) else {
        return acts;
    };
    if st.insp.data.as_ref().is_none_or(|d| d.0 != j) && st.insp.asked != Some(j) {
        st.insp.asked = Some(j);
        acts.push(Act::NeedData(j));
    }
    let ro = locked_at(c.blocks, c.locked, j)
        .map(|n| trf("The contents of {} are locked (surfaces and glass)", &[&n]))
        .or_else(|| (c.read_only)(j, Col::R));
    // 表と同じ選び（表を閉じている間に行が変わっても、今の行の並びから作る）
    let keys: Vec<usize> = row_lines(st, pf.show == Show::Blocks, c)
        .iter()
        .map(|l| l.key)
        .collect();
    let mut sel = st.picked_rows(&keys);
    if !sel.contains(&j) {
        sel = vec![j];
    }
    if sel.len() > 1 && ro.is_none() {
        ui.label(
            RichText::new(trf(
                "Changes here apply to all {} selected surfaces",
                &[&sel.len()],
            ))
            .small()
            .color(ui.visuals().warn_fg_color),
        );
    }
    let cell_ro = |k: usize, col: Col| c.cell_ro(k, col);
    if !c.rows[j].is_cb() {
        acts.extend(batch(material_settings(ui, c, j, &sel)));
    }
    let a = crate::surf_edit::ui(ui, &mut st.insp, j, ro);
    acts.extend(fan_out(a, j, &sel, &cell_ro));
    acts
}
