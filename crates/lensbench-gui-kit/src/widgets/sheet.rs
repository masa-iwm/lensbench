//! 表の部品（最適化の変数・評価関数の項、公差、差し替え探索、ズームなどで共通）。レンズデータの表と同じ操作にする:
//! クリックでセルを選び、矢印・Tab・Home・End で移る。打った文字・Enter・F2・ダブルクリックで書き始め、Enter で確定、
//! Tab・↑↓ で確定して隣へ、Esc でやめる。範囲を選んで打ち、Ctrl+Enter で確定すると範囲の全部に同じ値（候補から選んだ値と、チェックは、範囲を選んでいればそのまま範囲の全部に。[`sheet::fill`]）。Delete で空に（行の番号・Shift+Space で行の全体を選んでいれば行を消す）、Ctrl+C・Ctrl+V はタブ区切り（表計算と行き来できる。表まるごとは見出しつきで写し、見出しつきで貼ると行と列を名前で合わせ、書けない値は貼る前に一覧にする。[`lensbench_gui_base::table_io`]）、
//! Insert で前に行を足し、Ctrl+Shift+↑↓ で選んだ行を上下へ動かし、Ctrl+D で選んだ行の写しを下に挿入し、Ctrl+Delete で行を消す。右クリックの欄でも同じ操作ができる。
//! Shift+クリック・Shift+矢印で四角の範囲を選び、行の番号で行全体、列の見出しで列全体、左上の # か Ctrl+A で表全体を選ぶ
//! （コピー・貼り付け・Delete は範囲に効く。1 つの値を貼ると範囲を埋める）。候補のあるセルは打った文字に続く候補を補う
//! （補った部分は選んだ状態で、続けて打てば置き換わり、Backspace で消せば打った文字のまま）。
//! 数のセルは Alt+ドラッグか、セルの右端のつまみのドラッグで値を増減する（Shift で 10 倍、Ctrl で 1/10）。Alt+↑↓ でも
//! （Shift で 10、Ctrl で 0.1）。書き換え中の ←→ は文字のカーソル、↑↓ は確定して上下のセルへ。
//! 行の番号をドラッグして続く行を選び、選んだ行の番号・列の見出しをドラッグして行・列を動かす（動かせる表だけ）。最後の行の下の空の行の左端に値を書くか
//! 候補から選ぶと、その行を足す（OpticStudio のエディタと同じ。足せる表だけ）。
//!
//! 表の中身は [`Sheet`]（lensbench-gui-base）で渡し、egui に触る口は [`SheetUi`] で足す。選択・書き換え中の文字は [`SheetState`]

use std::hash::Hash;
use std::ops::RangeInclusive;

use egui::{RichText, Sense, Ui};
use egui_extras::Column;

use super::key_turn::KeyTurn;
use super::mark;

use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::num::Pull;
use lensbench_gui_base::sheet::{
    self, duplicate, move_rows, write_cells, Cell, Kind, Pending, Sheet,
};

/// 表の部品に渡す表。中身は [`Sheet`] で、右クリックの欄など egui に触る所だけをここに足す。
/// 足す物の無い表は [`Sheet`] のまま渡せる。足す表は、[`Sheet`] を包む型に付ける
pub trait SheetUi {
    fn sheet(&self) -> &dyn Sheet;
    fn sheet_mut(&mut self) -> &mut dyn Sheet;
    /// 列の見出しの応答（クリック・右クリックの欄を表の側で受ける。表の側は操作を貯めて show の後に当てる）
    fn header_ui(&self, _resp: &egui::Response, _col: usize) {}
    /// セルの右クリックの欄の頭に表の側の項目を足す
    fn cell_menu(&self, _ui: &mut Ui, _row: usize, _col: usize) {}
}

impl<S: Sheet> SheetUi for S {
    fn sheet(&self) -> &dyn Sheet {
        self
    }
    fn sheet_mut(&mut self) -> &mut dyn Sheet {
        self
    }
}

/// 今の状態の列（[`Sheet::col_active`]）の地の濃さ
const TINT: f32 = 0.14;

/// 書き換え中のセル
#[derive(Debug, Clone, Default)]
struct Edit {
    row: usize,
    col: usize,
    text: String,
    started: bool,
    select_all: bool,
    error: Option<String>,
    /// 候補の一覧で選んでいる行・打って絞ったか・↑↓ で選んだか
    pick: usize,
    filtered: bool,
    moved: bool,
    list_hover: bool,
    /// 候補の一覧を一度出した（開いた直後だけ今の値を選んで見せる）
    listed: bool,
    /// 候補で補う前に打った文字（候補の絞り込みに使う）
    query: Option<String>,
    /// 前のフレームの文字の数（増えたときだけ補う）
    prev_n: usize,
    /// 欄のフォーカスが外れたら決める文字（描いたフレームごとに置く。行が送られて描かれなくなったら、これで決める）
    leave: super::cell::Leave,
}

/// ドラッグで数を変えている途中
#[derive(Debug, Clone, Copy)]
struct Drag {
    row: usize,
    col: usize,
    pull: Pull,
}

/// 見出しのドラッグで動かしている行・列
#[derive(Debug, Clone, Copy, PartialEq)]
enum Grab {
    /// 行 lo..=hi を、掴んだ行 at が行 to に来るように動かす
    Rows {
        lo: usize,
        hi: usize,
        at: usize,
        to: usize,
    },
    /// 列 at を列 to へ
    Col { at: usize, to: usize },
}

/// 表の選択と書き換え中の文字（パネルが持つ）
#[derive(Debug, Clone, Default)]
pub struct SheetState {
    /// 今のセル（行, 列）
    cur: Option<(usize, usize)>,
    /// Shift で広げた範囲の端のセル（今のセルとの四角が選んだ範囲）
    anchor: Option<(usize, usize)>,
    /// 表の全部を選んだときの今のセル（Ctrl+A は今のセルを動かさない）。`cur` が移れば効かない（[`SheetState::is_all`]）
    all: Option<(usize, usize)>,
    edit: Option<Edit>,
    /// 表をクリックした後（キーを受ける）
    active: KeyTurn,
    /// ほかの所の操作で呼ばれた（[`SheetState::go_to`]）: 同じフレームの表の外のクリックでは番を手放さない
    called: bool,
    drag: Option<Drag>,
    /// ドラッグで範囲を選んでいる途中
    drag_sel: bool,
    /// 行の番号のドラッグで行を選んでいる途中（選び始めた行）
    drag_rows: Option<usize>,
    /// 最後に押したセル（行の番号なら列は 0）。ドラッグを始めた所はこれで決める: 押下と動きが同じフレームに届くと、
    /// ドラッグの応答は動いた先のセルに来る
    press: Option<(usize, usize)>,
    /// 行の全体を選んだ（行の番号・Shift+Space。[`SheetState::whole_rows`] で見る）
    whole: bool,
    grab: Option<Grab>,
    /// 表の下に出す一言（変えられない理由・貼り付けの誤り）
    note: Option<String>,
    /// キーで今のセルを動かした（次に描くとき、そのセルが見える所までスクロールする）
    reveal: bool,
    /// 利用者がこのフレームに表を押したか、キーで今のセルを移した（行を動かして番号が変わっただけなら含まない）
    aimed: bool,
    /// 書けない値があって、残りを書くかを聞いている貼り付け
    pending: Option<Pending>,
    /// 今のセルの範囲（最後に描いたとき）
    cell_rect: Option<egui::Rect>,
}

impl SheetState {
    /// (row, col) を今のセルにし、次に描くとき見える所へ送る
    pub fn go_to(&mut self, row: usize, col: usize) {
        self.cur = Some((row, col));
        self.anchor = None;
        self.edit = None;
        self.active.take();
        self.called = true;
        self.reveal = true;
    }
    /// 列 col の行 rows を選び、次に描くとき見える所へ送る（最初の行が今のセル）
    pub fn go_to_range(&mut self, rows: RangeInclusive<usize>, col: usize) {
        self.go_to(*rows.start(), col);
        self.anchor = Some((*rows.end(), col));
    }
    /// 選んでいる範囲（行, 列）
    fn sel(&self) -> Option<(RangeInclusive<usize>, RangeInclusive<usize>)> {
        let (r, c) = self.cur?;
        let (ar, ac) = self.anchor.unwrap_or((r, c));
        if self.is_all() {
            return Some((0..=ar, 0..=ac));
        }
        Some((ar.min(r)..=ar.max(r), ac.min(c)..=ac.max(c)))
    }
    /// 行の操作（移動・複製・削除）の行。列だけを選んだとき（全部の行・一部の列）は今の行だけ
    /// （列の見出しを押して Ctrl+Delete で全部の行を消さない）。n・m は表の行と列の数
    fn op_rows(&self, n: usize, m: usize) -> Option<RangeInclusive<usize>> {
        let (rows, cols) = self.sel()?;
        let col_only = self.multi()
            && n > 1
            && *rows.start() == 0
            && *rows.end() + 1 == n
            && !(*cols.start() == 0 && *cols.end() + 1 == m);
        if col_only {
            self.cur.map(|(r, _)| r..=r)
        } else {
            Some(rows)
        }
    }
    /// 2 つ以上のセルを選んでいるか
    fn multi(&self) -> bool {
        self.is_all() && self.anchor != Some((0, 0))
            || self.anchor.is_some() && self.anchor != self.cur
    }
    /// 行の全体を選んでいるか（m は列の数）。セルの範囲がたまたま全部の列に渡っているだけなら false
    fn whole_rows(&self, m: usize) -> bool {
        let full = |c: RangeInclusive<usize>| *c.start() == 0 && *c.end() + 1 == m;
        self.whole && self.anchor.is_some() && self.sel().is_some_and(|(_, c)| full(c))
    }
    /// 表の全部のセルを選ぶ。今のセルは動かさない（続けて打った字は、選ぶ前にいたセルに入る）
    fn select_all(&mut self, n: usize, m: usize) {
        self.whole = false;
        self.anchor = Some((n - 1, m - 1));
        self.all = self.cur;
    }
    /// 表の全部を選んだままか
    fn is_all(&self) -> bool {
        self.anchor.is_some() && self.all.is_some() && self.all == self.cur
    }
    /// Shift で広げる範囲の起点のセル（全部を選んだ後は今のセルから）
    fn origin(&self) -> Option<(usize, usize)> {
        self.anchor.filter(|_| !self.is_all()).or(self.cur)
    }
    /// (r, c) が選んだ範囲（2 つ以上）の中か
    fn in_sel(&self, r: usize, c: usize) -> bool {
        self.multi()
            && self
                .sel()
                .is_some_and(|(rs, cs)| rs.contains(&r) && cs.contains(&c))
    }
    /// 行 r0..=r の全部の列を選ぶ（r0 が None なら r だけ）
    fn select_rows(&mut self, r0: Option<usize>, r: usize, m: usize) {
        if m == 0 {
            return;
        }
        self.anchor = Some((r0.unwrap_or(r), m - 1));
        self.cur = Some((r, 0));
        self.whole = true;
    }
    /// 列 c0..=c の全部の行を選ぶ
    fn select_cols(&mut self, c0: Option<usize>, c: usize, n: usize) {
        if n == 0 {
            return;
        }
        self.whole = false;
        self.anchor = Some((n - 1, c0.unwrap_or(c)));
        self.cur = Some((0, c));
    }
    /// 選んだ範囲（試験から見る）
    pub fn selection(&self) -> Option<(RangeInclusive<usize>, RangeInclusive<usize>)> {
        self.sel()
    }
    /// セル (r, c) を選んでキーを受ける（試験から使う）
    pub fn select(&mut self, r: usize, c: usize) {
        self.cur = Some((r, c));
        self.active.take();
    }
    /// 利用者がこのフレームに押した・キーで移った行（[`show`] の後に読む。同じ行を押し直しても返す）
    pub fn aimed_row(&self) -> Option<usize> {
        self.cur.filter(|_| self.aimed).map(|c| c.0)
    }
    pub fn cur(&self) -> Option<(usize, usize)> {
        self.cur
    }
    pub fn editing(&self) -> bool {
        self.edit.is_some()
    }
    /// 書けない値があって確かめを待っている貼り付け（試験から見る）
    pub fn pending(&self) -> Option<&lensbench_gui_base::table_io::Plan> {
        self.pending.as_ref().map(|p| &p.plan)
    }
}

/// このフレームで決めたこと（描き終えてから当てる）
#[derive(Default)]
struct Out {
    /// 表の id（セルの id の元。セルの Ui の id は表ごとに分かれないので、同じ画面の 2 つの表のセルがぶつかる）
    id: Option<egui::Id>,
    clicked: bool,
    start: Option<(usize, usize, Option<String>)>,
    commit: Option<(usize, usize, String)>,
    after: Option<(i32, i32)>,
    /// 決めた字を、選んだ範囲の全部のセルに書く（Ctrl+Enter・候補から選んだ）
    fill: bool,
    /// 切り替えたチェック（範囲の中なら範囲の全部を同じに）
    tick: Option<(usize, usize, bool)>,
    cancel: bool,
    /// そのまま書く値（ドラッグ・空にする）
    set: Vec<(usize, usize, String)>,
    insert: Option<usize>,
    /// 行の範囲を上（負）・下（正）へ動かす
    shift: Option<(RangeInclusive<usize>, i32)>,
    /// 列を動かす（元, 先）
    move_col: Option<(usize, usize)>,
    /// 行・列を落とす所の線（横線の y と左端、縦線の x と上端）
    drop_h: Option<(f32, f32)>,
    drop_v: Option<(f32, f32)>,
    /// 写しを下に挿入する行の範囲
    duplicate: Option<RangeInclusive<usize>>,
    remove: Option<RangeInclusive<usize>>,
    copy: bool,
    /// 表まるごとを見出しつきで写す
    copy_all: bool,
    /// 表まるごとを CSV で保存する・CSV を開いて貼る（アプリが窓を出す）
    save_csv: bool,
    open_csv: bool,
    /// 表の見えている範囲（はみ出す文字を切る）
    view: Option<egui::Rect>,
    /// 描いた最初の行とその上端（見えていない今のセルの高さを求める）
    row_y: Option<(usize, f32)>,
    /// 今のセルの範囲（描いたとき）
    cur_rect: Option<egui::Rect>,
    /// 書き換え中のセルを描いた
    edit_drawn: bool,
    /// はみ出す文字（行の縞が後のセルで塗られるので、表を描いた後に描く）
    spill: Vec<(
        egui::Pos2,
        std::sync::Arc<egui::Galley>,
        egui::Rect,
        egui::Color32,
    )>,
    /// 左端の名前の列が横に送られて隠れた行（見出しは None）の、名前のセルの範囲
    hidden: Vec<(Option<usize>, egui::Rect)>,
}

const ROW_H: f32 = 20.0;
/// 数のセルの右端のつまみの幅
const GRIP_W: f32 = 6.0;
/// 候補のあるセルの右の ▼ の幅
const ARROW_W: f32 = 14.0;

/// 表を描く。何か書き換えたら true
pub fn show(
    ui: &mut Ui,
    id: impl Hash + std::fmt::Debug,
    st: &mut SheetState,
    su: &mut dyn SheetUi,
) -> bool {
    let id = egui::Id::unique(id);
    let early = keys_before_press(ui, st, su.sheet_mut());
    let sh = su.sheet();
    let (n, m) = (sh.rows(), sh.cols());
    // 最後の行の下の空の行（行 n。左端の列だけ）
    let ghost = sh.new_row(false);
    let nv = n + usize::from(ghost.is_some());
    // 行が減ったら選択を中へ
    if nv == 0 || m == 0 {
        st.cur = None;
        st.anchor = None;
        st.edit = None;
    } else if let Some((r, c)) = st.cur {
        let r = r.min(nv - 1);
        let all = st.is_all();
        st.cur = Some((r, if r >= n { 0 } else { c.min(m - 1) }));
        st.all = st.cur.filter(|_| all);
        st.anchor = st
            .anchor
            .filter(|_| r < n)
            .map(|(a, b)| (a.min(n - 1), b.min(m - 1)));
    }
    if st
        .edit
        .as_ref()
        .is_some_and(|e| e.col >= m || e.row > n || (e.row == n && (ghost.is_none() || e.col > 0)))
    {
        st.edit = None;
    }
    let mut out = Out {
        id: Some(id),
        ..Default::default()
    };
    if !ui.input(|i| i.pointer.primary_down()) {
        st.drag = None;
        // 離したフレームは、離した所のセルまで広げてから終える（最後の動きが同じフレームに届く）
        if !ui.input(|i| i.pointer.any_released()) {
            st.drag_sel = false;
            st.drag_rows = None;
        }
        // 見出しのドラッグを放した: 行・列を動かす
        match st.grab.take() {
            Some(Grab::Rows { lo, hi, at, to }) if to != at && hi < n => {
                let d = (to as i64 - at as i64).clamp(-(lo as i64), (n - 1 - hi) as i64);
                if d != 0 {
                    out.shift = Some((lo..=hi, d as i32));
                }
            }
            Some(Grab::Col { at, to }) if at != to && to < m => out.move_col = Some((at, to)),
            _ => {}
        }
    }
    if ui.input(|i| i.pointer.any_pressed()) {
        st.press = None;
        // 前のフレームで離したドラッグを続けない
        st.drag_sel = false;
        st.drag_rows = None;
    }
    if st.grab.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    // フォーカスは描く前に見る（Tab を押すと egui が描いている間に表の中のボタンへフォーカスを移す）
    let free = super::key_turn::free(ui);
    let inner = ui.scope(|ui| table(ui, id, st, su, ghost.as_ref(), &mut out));
    let sh = su.sheet_mut();
    // 書き換え中の行が見える所の外へ送られた: 行は描かれずフォーカスが消えるので、外を押したときと同じに決める
    if !out.edit_drawn && out.commit.is_none() {
        if let Some(e) = st.edit.as_mut().filter(|e| e.error.is_none()) {
            let t = e.leave.take(ui, &e.text, e.select_all);
            out.commit = t.map(|t| (e.row, e.col, t));
        }
    }
    // セルの painter はセルで切られるので、層の painter で描く
    let lp = ui.ctx().layer_painter(ui.layer_id());
    for (pos, g, clip, color) in out.spill.drain(..) {
        lp.with_clip_rect(clip).galley(pos, g, color);
    }
    let rect = inner.response.rect;
    // キーで動いた今のセルが見える所までパネルをスクロールする（表の中のスクロールは横だけなので、表の外で）
    if let Some(((r, _), (r0, y0))) = st
        .cur
        .zip(out.row_y)
        .filter(|_| std::mem::take(&mut st.reveal))
    {
        let t = &ui.visuals().table;
        let stride = ROW_H + t.cell_margin.sum().y + t.row_stroke.width;
        let y = y0 + (r as f32 - r0 as f32) * stride;
        // 動きながら近づけない（続けて押したとき、描いた位置と行き先がずれる）
        let to = egui::Rect::from_x_y_ranges(rect.x_range(), y..=y + stride);
        ui.scroll_to_rect_animation(to, None, egui::style::ScrollAnimation::none());
    }
    let line = egui::Stroke::new(2.0_f32, ui.visuals().selection.stroke.color);
    let lp = lp.with_clip_rect(out.view.unwrap_or(rect));
    if let Some((y, x0)) = out.drop_h {
        lp.hline(x0..=rect.right(), y, line);
    }
    if let Some((x, y0)) = out.drop_v {
        lp.vline(x, y0..=rect.bottom(), line);
    }
    let mut free = free;
    let called = std::mem::take(&mut st.called);
    st.aimed = out.clicked;
    let at = st.cur;
    if out.clicked {
        st.active.take();
        if early.is_none() {
            st.note = None;
        }
        // 表をクリックしたら、前にフォーカスを取った部品（表の中のチェック・ほかの欄）から外す。残すと表のキー・
        // 打ち込みが効かない
        if st.edit.is_none() {
            if let Some(f) = ui.memory(|mm| mm.focused()) {
                ui.memory_mut(|mm| mm.surrender_focus(f));
            }
            free = true;
        }
    } else if !called
        && ui.input(|i| i.pointer.any_click())
        && !ui
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| rect.contains(p))
    {
        st.active.release();
    }
    let mut tab = false;
    let answered = io::pending_keys(ui, st, free);
    if answered.is_none() && st.active.held() && st.edit.is_none() && free {
        let was = st.cell_rect;
        super::cell_ime::after_press(ui, was, |ui| tab = keys(ui, st, sh, &mut out));
    }
    st.cell_rect = out.cur_rect;
    if tab {
        // Tab はセルを移すのに使った（ボタンへ移ったフォーカスを外す）
        if let Some(f) = ui.memory(|mm| mm.focused()) {
            ui.memory_mut(|mm| mm.surrender_focus(f));
        }
    }
    st.aimed |= st.cur != at;
    io::take_delivered(st, sh, &mut out);
    io::request(sh, &out);
    io::pending_ui(ui, st, sh, &mut out, answered);
    let changed = apply(ui, st, sh, out) | early.unwrap_or(false);
    if st.active.held() && st.cur.is_some() {
        super::key_turn::keep_tab(ui);
    }
    // 行の全体の選びをやめた後に広げたセルの範囲を、行の選びと見ない
    st.whole = st.whole_rows(sh.cols());
    // 今のセルが移ったら、全部の選びは終わり（同じセルに戻っても戻らない）
    st.all = st.all.filter(|_| st.is_all());
    if let Some(t) = &st.note {
        ui.label(
            RichText::new(format!("⚠ {t}"))
                .small()
                .color(ui.visuals().warn_fg_color),
        );
    }
    changed
}

/// キー・字と、ほかの所を押した出来事が 1 フレームに重なったとき（描画が遅い）: 押すより前に届いた分を、今のセルに当てて
/// から描く（打った字は今のセルに書く）。当てたら Some(書き換えたか)
fn keys_before_press(ui: &mut Ui, st: &mut SheetState, sh: &mut dyn Sheet) -> Option<bool> {
    let free = super::key_turn::free(ui);
    if !(free && st.active.held() && st.edit.is_none() && st.pending.is_none()) {
        return None;
    }
    let cell = st.cell_rect;
    let (mut read, mut changed, mut start) = (false, false, None);
    // 字の前に表のキー（Delete・Insert など）があれば 2 回呼ばれる。届いた順に効くように、1 回ごとに当てる
    if !super::cell_ime::before_press(ui, cell, |ui| {
        if !std::mem::replace(&mut read, true) {
            // 表の下の知らせは、次のキーで消す（描いた後のキーと同じ）
            st.note = None;
        }
        let mut out = Out::default();
        keys(ui, st, sh, &mut out);
        start = out.start.take().filter(|x| x.2.is_some());
        changed |= apply(ui, st, sh, out);
    }) {
        return None;
    }
    let mut out = Out::default();
    if let Some(((r, c, _), typed)) = start.zip(super::cell_ime::typed_at_once(ui)) {
        let cell = if r < sh.rows() {
            Some(sh.cell(r, c))
        } else {
            sh.new_row(true)
        };
        match cell {
            Some(Cell { ro: Some(why), .. }) => st.note = Some(why).filter(|w| !w.is_empty()),
            Some(cell) if cell.kind != Kind::Bool => {
                let text = match &cell.kind {
                    Kind::List { items, free } => {
                        lensbench_gui_base::choices::settle(items, *free, &typed)
                    }
                    _ => typed,
                };
                // 書けなければ、この欄を開いたまま理由を出す（[`apply`]）
                st.edit = Some(Edit {
                    row: r,
                    col: c,
                    text: text.clone(),
                    filtered: true,
                    ..Default::default()
                });
                out.commit = Some((r, c, text));
            }
            _ => {}
        }
    }
    Some(changed | apply(ui, st, sh, out))
}

impl Out {
    fn tid(&self) -> egui::Id {
        self.id.unwrap_or(egui::Id::NULL)
    }
}

/// 表の状態を egui の一時の記憶に置いて描く（状態を持つ所の無いフォームの表）。(書き換えたか, 数をドラッグ中か)
pub fn show_temp(
    ui: &mut Ui,
    id: impl Hash + std::fmt::Debug,
    sh: &mut dyn SheetUi,
) -> (bool, bool) {
    let id = egui::Id::unique(id);
    let mut st: SheetState = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let changed = show(ui, id, &mut st, sh);
    let busy = st.drag.is_some();
    ui.data_mut(|d| d.insert_temp(id, st));
    (changed, busy)
}

fn table(
    ui: &mut Ui,
    id: egui::Id,
    st: &mut SheetState,
    su: &dyn SheetUi,
    ghost: Option<&Cell>,
    out: &mut Out,
) {
    let sh = su.sheet();
    let (n, m) = (sh.rows(), sh.cols());
    let nv = n + usize::from(ghost.is_some());
    let cur_row = st.cur.map(|x| x.0).filter(|&r| r < n);
    // 全部の列を選んだ行（行の番号を目立たせる）
    let full_rows = st
        .sel()
        .filter(|(_, cs)| st.multi() && *cs.start() == 0 && *cs.end() + 1 == m)
        .map(|x| x.0);
    let weak = crate::theme::weak_text(ui.visuals());
    let accent = ui.visuals().selection.stroke.color;
    let active = crate::theme::state(ui.visuals());
    let shift = ui.input(|i| super::mods::of_click(i).shift);
    egui::ScrollArea::horizontal()
        .id_salt(id.with("h"))
        .show(ui, |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            out.view = Some(ui.clip_rect());
            // 列の幅は最初に描いたときのまま覚えられる。幅いっぱいの表は、置く所の幅が変わったら割り当て直す（ウィンドウを
            // 広げて区画が細くなったとき、広いままの列が右へはみ出さない）
            let (room, width) = (id.with("room"), ui.available_width());
            let old = ui.data(|d| d.get_temp::<f32>(room));
            let refit = sh.stretch() && old.is_some_and(|w| (w - width).abs() > 0.5);
            ui.data_mut(|d| d.insert_temp(room, width));
            let mut tb = super::table(ui)
                .edge_margin(false)
                .id_salt(id.with("t"))
                .vscroll(false)
                .striped(true)
                .resizable(true)
                .sense(Sense::click())
                .column(Column::exact(26.0));
            for c in 0..m {
                let col = if sh.stretch() {
                    Column::remainder().at_least(sh.width(c))
                } else {
                    Column::initial(sh.width(c)).at_least(24.0)
                };
                tb = tb.column(col.clip(true));
            }
            tb = tb.column(Column::exact(26.0));
            if refit {
                tb.reset();
            }
            tb.header(ROW_H, |mut h| {
                h.col(|ui| {
                    // 左上の # で表全体を選ぶ
                    let r = ui
                        .add(
                            egui::Label::new(RichText::new("#").small().color(weak))
                                .sense(Sense::click()),
                        )
                        .on_hover_text(tr("Select all (Ctrl+A)"));
                    if r.clicked() && n > 0 && m > 0 {
                        out.clicked = true;
                        st.select_all(n, m);
                    }
                });
                for c in 0..m {
                    h.col(|ui| {
                        if c == 0 {
                            name_cell(out, sh, None, ui.max_rect());
                        }
                        // キーで動いた今の列が見える所まで横へ送る（縦は表の外で送る）
                        if st.reveal && st.cur.is_some_and(|x| x.1 == c) {
                            let still = egui::style::ScrollAnimation::none();
                            ui.scroll_to_rect_animation(ui.max_rect(), None, still);
                        }
                        // クリックは見出しのセル全体で受ける（文字の上だけでなく）
                        let t = sh.header(c, cur_row);
                        let r = ui.interact(
                            ui.max_rect(),
                            out.tid().with(("sheet_head", c)),
                            Sense::click_and_drag(),
                        );
                        let tint = sh.col_active(c).then_some(active);
                        if let Some(k) = tint {
                            ui.painter()
                                .rect_filled(ui.max_rect(), 0.0, k.gamma_multiply(TINT));
                        }
                        let ink = tint.unwrap_or(weak);
                        ui.add(
                            egui::Label::new(RichText::new(t).small().strong().color(ink))
                                .truncate(),
                        );
                        let tip = sh.header_tip(c, cur_row);
                        let r = if tip.is_empty() {
                            r
                        } else {
                            r.on_hover_text(tip)
                        };
                        // 見出しのクリックで列全体を選ぶ（Shift で前に選んだ列から）
                        if r.clicked() {
                            out.clicked = true;
                            let c0 = shift.then(|| st.origin().map(|a| a.1)).flatten();
                            st.select_cols(c0, c, n);
                        }
                        su.header_ui(&r, c);
                        // 見出しのドラッグで列を動かす
                        if r.drag_started() && sh.can_move_col(c) {
                            out.clicked = true;
                            st.grab = Some(Grab::Col { at: c, to: c });
                        }
                        col_target(ui, st, sh, out, c);
                    });
                }
                h.col(|_| {});
            })
            .body(|body| {
                body.rows(ROW_H, nv, |mut row| {
                    let r = row.index();
                    if r >= n {
                        // 最後の空の行（左端に書くと行を足す）
                        row.col(|ui| {
                            ui.label(RichText::new("+").monospace().color(weak));
                            row_target(ui, st, out, r, n);
                        });
                        if let Some(cell) = ghost {
                            row.col(|ui| ghost_ui(ui, st, sh, cell, out, n, weak, accent));
                        }
                        for _ in 1..=m {
                            row.col(|_| {});
                        }
                        return;
                    }
                    row.set_selected(full_rows.as_ref().is_some_and(|s| s.contains(&r)));
                    row.col(|ui| {
                        out.row_y.get_or_insert((r, ui.max_rect().top()));
                        let resp = ui.interact(
                            ui.max_rect(),
                            out.tid().with(("sheet_num", r)),
                            Sense::click_and_drag(),
                        );
                        ui.label(RichText::new(format!("{}", r + 1)).monospace().color(weak));
                        if pressed_in(ui, ui.max_rect()) {
                            st.press = Some((r, 0));
                            if let Some(from) = st.drag_rows.as_mut().filter(|_| !shift) {
                                *from = r;
                            }
                        }
                        // 行の番号のドラッグ: 選んだ行の番号なら、その行を動かす。でなければ、続く行を選ぶ
                        if resp.drag_started() {
                            out.clicked = true;
                            match full_rows.as_ref().filter(|s| s.contains(&r)) {
                                Some(s) if !shift && sh.rows_editable() => {
                                    st.grab = Some(Grab::Rows {
                                        lo: *s.start(),
                                        hi: *s.end(),
                                        at: r,
                                        to: r,
                                    });
                                }
                                _ => {
                                    let from = st.origin().filter(|_| shift);
                                    let from = from.or(st.press).map_or(r, |x| x.0);
                                    st.select_rows(Some(from), r, m);
                                    st.drag_rows = Some(from);
                                }
                            }
                        }
                        row_target(ui, st, out, r, n);
                        // ドラッグで選んでいる途中: ポインタの高さの行まで
                        let y = ui.input(|i| i.pointer.interact_pos()).map(|p| p.y);
                        let here = y.is_some_and(|y| ui.max_rect().y_range().contains(y));
                        if let Some(from) = st.drag_rows.filter(|_| here) {
                            st.select_rows(Some(from), r, m);
                        }
                        // 行の番号で行全体を選ぶ（Shift で前に選んだ行から。範囲の中の右クリックは範囲を残す）
                        let keep = resp.secondary_clicked()
                            && full_rows.as_ref().is_some_and(|s| s.contains(&r));
                        if (resp.clicked() || resp.secondary_clicked()) && !keep {
                            out.clicked = true;
                            let r0 = (shift && resp.clicked())
                                .then(|| st.origin().map(|a| a.0))
                                .flatten();
                            st.select_rows(r0, r, m);
                        }
                        crate::widgets::menu::context_menu(&resp, |ui| {
                            row_menu(ui, st, sh, out, r)
                        });
                    });
                    for c in 0..m {
                        row.col(|ui| {
                            if c == 0 {
                                name_cell(out, sh, Some(r), ui.max_rect());
                            }
                            cell_ui(ui, st, su, out, r, c, weak, accent, shift)
                        });
                    }
                    row.col(|ui| {
                        // 列の幅に収める（ふつうの余白だと右が切れて、そこは押せない）
                        ui.spacing_mut().button_padding.x = 2.0;
                        if sh.can_remove(r)
                            && ui.small_button("✖").on_hover_text(tr("Delete")).clicked()
                        {
                            out.clicked = true;
                            out.remove = Some(r..=r);
                        }
                    });
                });
            });
            super::scroll_gap(ui);
        });
    names_ui(ui, st, sh, out, weak);
}

/// 行の名前の列（[`Sheet::key_col`]）が左端で、横に送られて見える所の外へ出ていれば覚える
fn name_cell(out: &mut Out, sh: &dyn Sheet, row: Option<usize>, cell: egui::Rect) {
    let left = out.view.map_or(f32::NEG_INFINITY, |v| v.left());
    if sh.key_col() == Some(0) && cell.left() < left - 1.0 {
        out.hidden.push((row, cell));
    }
}

/// 隠れた行の名前を、見える所の左端に重ねて描く（右の列まで送ると、どの行の値か分からなくなる）。押すとその行の名前の
/// セルを選ぶ
fn names_ui(ui: &mut Ui, st: &mut SheetState, sh: &dyn Sheet, out: &mut Out, weak: egui::Color32) {
    let Some(view) = out.view.filter(|_| !out.hidden.is_empty()) else {
        return;
    };
    let vis = ui.visuals().clone();
    let pad = ui.spacing().item_spacing.x;
    let (small, body) = (egui::TextStyle::Small, egui::TextStyle::Body);
    for (row, cell) in std::mem::take(&mut out.hidden) {
        let w = cell.width().min(view.width() * 0.4);
        let r = egui::Rect::from_min_size(
            egui::pos2(view.left(), cell.top()),
            egui::vec2(w, cell.height()),
        );
        let (text, font, color) = match row {
            Some(k) => {
                let c = sh.cell(k, 0);
                (
                    c.shown.unwrap_or(c.text),
                    body.resolve(ui.style()),
                    vis.text_color(),
                )
            }
            None => (sh.header(0, None), small.resolve(ui.style()), weak),
        };
        let id = out.tid().with(("sheet_name", row));
        if let Some(k) = row {
            let hit = ui.interact(r, id, Sense::click());
            if hit.on_hover_text(text.as_str()).clicked() {
                out.clicked = true;
                st.reveal = true;
                click_to(st, k, 0, false, false);
            }
        }
        let p = ui.painter().with_clip_rect(view);
        p.rect_filled(r.expand2(egui::vec2(0.0, 1.0)), 0.0, vis.panel_fill);
        let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width((w - 2.0 * pad).max(8.0));
        let g = p.layout_job(job);
        let y = r.center().y - g.size().y / 2.0;
        p.galley(egui::pos2(r.left() + pad, y), g, color);
        let edge = egui::Stroke::new(1.0_f32, vis.widgets.noninteractive.bg_stroke.color);
        p.vline(r.right(), r.y_range().expand(1.0), edge);
    }
}

/// このフレームに rect の中が押された
pub fn pressed_in(ui: &Ui, rect: egui::Rect) -> bool {
    ui.input(|i| {
        let p = &i.pointer;
        p.any_pressed() && p.press_origin().is_some_and(|q| rect.contains(q))
    })
}

/// 今のセルを (r, c) に。Shift なら行の範囲を広げる。keep は範囲を残す（範囲の中の右クリック）
fn click_to(st: &mut SheetState, r: usize, c: usize, shift: bool, keep: bool) {
    if keep {
        return;
    }
    st.whole = false;
    if shift {
        st.anchor = st.origin();
    } else {
        st.anchor = None;
    }
    st.cur = Some((r, c));
}

#[allow(clippy::too_many_arguments)]
fn cell_ui(
    ui: &mut Ui,
    st: &mut SheetState,
    su: &dyn SheetUi,
    out: &mut Out,
    r: usize,
    c: usize,
    weak: egui::Color32,
    accent: egui::Color32,
    shift: bool,
) {
    let sh = su.sheet();
    let cell = sh.cell(r, c);
    if sh.col_active(c) {
        let k = crate::theme::state(ui.visuals());
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, k.gamma_multiply(TINT));
    }
    if st.edit.as_ref().is_some_and(|e| e.row == r && e.col == c) {
        edit_ui(ui, st, &sh.header(c, None), &cell, out);
        return;
    }
    let rect = ui.max_rect();
    let is_cur = st.cur == Some((r, c));
    if st.in_sel(r, c) || sh.lit(r) {
        ui.painter().rect_filled(
            rect,
            0.0,
            ui.visuals().selection.bg_fill.gamma_multiply(0.35),
        );
    }
    let drag_ok = cell.numeric() && cell.ro.is_none();
    // ドラッグは数の増減（Alt・右端のつまみ）か範囲の選択
    let resp = ui.interact(
        rect,
        out.tid().with(("sheet_cell", r, c)),
        Sense::click_and_drag(),
    );
    // 名前は外で作る（widget_info の関数は Context を握ったまま呼ばれる）
    let name = trf("Row {} {}", &[&(r + 1), &sh.header(c, Some(r))]);
    let (enabled, value) = (cell.ro.is_none(), cell.text.clone());
    // 変えられるチェックのセルは、名前をチェックに付ける（同じ名前の物が 2 つにならないように）
    let check = matches!(cell.kind, Kind::Bool) && cell.ro.is_none();
    let check_name = name.clone();
    if !check {
        resp.widget_info(move || {
            let mut w = egui::WidgetInfo::labeled(egui::Role::Button, enabled, name.clone());
            w.current_text_value = Some(value.clone());
            w
        });
    }
    let hover = resp.hovered();
    let alt = ui.input(|i| i.modifiers.alt);
    let grip = egui::Rect::from_min_max(egui::pos2(rect.right() - GRIP_W, rect.top()), rect.max);
    // 候補のあるセルの右の ▼（押すと候補の一覧を出して選ぶ）
    let pick = matches!(cell.kind, Kind::List { .. }) && cell.ro.is_none();
    let arrow = egui::Rect::from_min_max(egui::pos2(rect.right() - ARROW_W, rect.top()), rect.max);
    let on_grip = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|p| grip.contains(p));
    match &cell.kind {
        Kind::Bool if cell.ro.is_none() => {
            let mut b = cell.text == "true";
            if ui
                .checkbox(&mut b, "")
                .accessible_name(check_name)
                .changed()
            {
                out.clicked = true;
                let keep = st.in_sel(r, c);
                click_to(st, r, c, false, keep);
                out.tick = Some((r, c, b));
            }
        }
        Kind::Bool => {
            ui.label(RichText::new(if cell.text == "true" { "✔" } else { "" }).color(weak));
        }
        _ => {
            let (t, color) = if cell.text.is_empty() {
                (cell.hint.as_str(), weak)
            } else {
                (
                    cell.shown.as_deref().unwrap_or(&cell.text),
                    if cell.ro.is_some() {
                        weak
                    } else {
                        ui.visuals().text_color()
                    },
                )
            };
            let mut rt = RichText::new(t).color(color);
            if cell.numeric() {
                rt = rt.monospace();
            }
            let layout = if cell.numeric() {
                egui::Layout::right_to_left(egui::Align::Center)
            } else {
                egui::Layout::left_to_right(egui::Align::Center)
            };
            if cell.overflow {
                // 右の空のセルへはみ出して描く（表の見えている範囲で切る）
                let font = egui::TextStyle::Body.resolve(ui.style());
                let g = ui.painter().layout_no_wrap(t.to_string(), font, color);
                let pos = egui::pos2(rect.left(), rect.center().y - g.size().y / 2.0);
                let view = out.view.unwrap_or(rect);
                let clip =
                    egui::Rect::from_min_max(rect.min, egui::pos2(view.right(), rect.bottom()))
                        .intersect(view);
                out.spill.push((pos, g, clip, color));
            } else {
                ui.with_layout(layout, |ui| {
                    if cell.numeric() {
                        ui.add_space(GRIP_W - 2.0);
                    }
                    if pick {
                        ui.set_max_width((rect.width() - ARROW_W).max(0.0));
                    }
                    ui.add(egui::Label::new(rt).truncate());
                });
            }
            if pick {
                let on = hover
                    && ui
                        .input(|i| i.pointer.hover_pos())
                        .is_some_and(|p| arrow.contains(p));
                let color = if on { ui.visuals().text_color() } else { weak };
                mark::triangle(ui.painter(), arrow.center(), 7.0, mark::Dir::Down, color);
            }
        }
    }
    // 数のつまみ（今のセル・ポインタの下）と、Alt・つまみの上は左右の矢印のポインタ
    if drag_ok && (is_cur || hover) {
        let x = grip.center().x;
        for dx in [-1.5, 1.5] {
            ui.painter().vline(
                x + dx,
                grip.shrink2(egui::vec2(0.0, 5.0)).y_range(),
                egui::Stroke::new(1.0_f32, weak),
            );
        }
    }
    if drag_ok && (hover && (alt || on_grip) || st.drag.is_some_and(|d| d.row == r && d.col == c)) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    if is_cur {
        out.cur_rect = Some(rect);
        ui.painter().rect_stroke(
            rect,
            2.0,
            egui::Stroke::new(1.5_f32, accent),
            egui::StrokeKind::Inside,
        );
    } else if cell.warn {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            2.0,
            egui::Stroke::new(1.5_f32, ui.visuals().warn_fg_color),
            egui::StrokeKind::Inside,
        );
    } else if cell.mark {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            2.0,
            egui::Stroke::new(1.0_f32, accent.gamma_multiply(0.7)),
            egui::StrokeKind::Inside,
        );
    }
    if pressed_in(ui, rect) {
        st.press = Some((r, c));
        // 先に描いた行で始まった範囲
        if st.drag_sel && !shift {
            st.anchor = Some((r, c));
        }
    }
    if resp.drag_started() {
        let press = ui.input(|i| i.pointer.press_origin());
        let from_grip = press.is_some_and(|p| grip.contains(p));
        let here = st.press.is_none_or(|x| x == (r, c));
        if !(drag_ok && (alt && here || from_grip)) {
            // 範囲の選択を始める（Shift なら今の範囲から）
            out.clicked = true;
            st.whole = false;
            if !shift || st.cur.is_none() {
                st.anchor = st.press.or(Some((r, c)));
            } else {
                st.anchor = st.origin();
            }
            st.cur = Some((r, c));
            st.drag_sel = true;
        } else {
            let start = cell.text.trim().parse::<f64>().unwrap_or(0.0);
            st.drag = Some(Drag {
                row: r,
                col: c,
                pull: Pull::new(start, sh.step(r, c)),
            });
            out.clicked = true;
            click_to(st, r, c, false, false);
        }
    }
    // ドラッグで選んでいる途中: ポインタの下のセルまで広げる（ドラッグ中は他のセルに hover が来ない）
    if st.drag_sel
        && st.cur != Some((r, c))
        && ui
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| rect.contains(p))
    {
        st.cur = Some((r, c));
    }
    if let Some(d) = st.drag.as_mut().filter(|d| d.row == r && d.col == c) {
        if resp.dragged() {
            let dx = resp.drag_delta().x;
            if dx != 0.0 {
                super::num::pull_by(ui, &mut d.pull, dx);
                let v = d.pull.value();
                let int = matches!(cell.kind, Kind::Num { int: true });
                let v = if int { v.max(0.0) } else { v };
                out.set.push((r, c, lensbench_core::text::fmt_num(v)));
            }
        }
    }
    let resp = if let Some(why) = cell.ro.as_ref().filter(|w| !w.is_empty()) {
        resp.on_hover_text(why)
    } else if !cell.tip.is_empty() {
        resp.on_hover_text(&cell.tip)
    } else {
        resp
    };
    let on_arrow = pick
        && ui
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| arrow.contains(p));
    if resp.clicked() || resp.double_clicked() || resp.secondary_clicked() {
        out.clicked = true;
        // 範囲の中の右クリックと ▼ は範囲を残す（候補から選んだ値を範囲の全部に）
        let keep = (resp.secondary_clicked() || on_arrow && !shift) && st.in_sel(r, c);
        click_to(st, r, c, shift && !resp.secondary_clicked(), keep);
    }
    if resp.double_clicked() || (resp.clicked() && on_arrow) {
        out.start = Some((r, c, None));
    }
    crate::widgets::menu::context_form(&resp, |ui| {
        su.cell_menu(ui, r, c);
        if cell.ro.is_none() {
            if ui.button(tr("Edit")).clicked() {
                out.start = Some((r, c, None));
                ui.close();
            }
            if ui.button(tr("Clear")).clicked() {
                out.set.push((r, c, String::new()));
                ui.close();
            }
            ui.separator();
        }
        row_menu(ui, st, sh, out, r);
    });
}

/// 行の右クリックの欄（行の番号・セルで同じ）
fn row_menu(ui: &mut Ui, st: &SheetState, sh: &dyn Sheet, out: &mut Out, r: usize) {
    // 欄の中の入力欄に打っている間は、表がフォーカスとキーを取らない
    out.clicked |= !super::menu::typing_in(ui);
    let sel = st
        .op_rows(sh.rows(), sh.cols())
        .filter(|s| s.contains(&r))
        .unwrap_or(r..=r);
    if ui.button(tr("Copy")).on_hover_text("Ctrl+C").clicked() {
        out.copy = true;
        ui.close();
    }
    if ui
        .button(tr("Copy table with headings"))
        .on_hover_text(tr(
            "Edit in a spreadsheet and paste back: rows and columns are matched by name",
        ))
        .clicked()
    {
        out.copy_all = true;
        ui.close();
    }
    if ui.button(tr("Save table as CSV…")).clicked() {
        out.save_csv = true;
        ui.close();
    }
    if ui
        .button(tr("Load CSV…"))
        .on_hover_text(tr(
            "Rows and columns are matched by name, as when pasting with headings",
        ))
        .clicked()
    {
        out.open_csv = true;
        ui.close();
    }
    let (ins, moves) = (sh.can_insert(), sh.rows_editable());
    if ins
        && ui
            .button(tr("Insert row above"))
            .on_hover_text("Insert")
            .clicked()
    {
        out.insert = Some(r);
        ui.close();
    }
    if ins && ui.button(tr("Insert row below")).clicked() {
        out.insert = Some(r + 1);
        ui.close();
    }
    if moves
        && ui
            .add_enabled(*sel.start() > 0, egui::Button::new(tr("Move up")))
            .on_hover_text("Ctrl+Shift+↑")
            .clicked()
    {
        out.shift = Some((sel.clone(), -1));
        ui.close();
    }
    if moves
        && ui
            .add_enabled(
                *sel.end() + 1 < sh.rows(),
                egui::Button::new(tr("Move down")),
            )
            .on_hover_text("Ctrl+Shift+↓")
            .clicked()
    {
        out.shift = Some((sel.clone(), 1));
        ui.close();
    }
    if ins
        && ui
            .button(tr("Duplicate row"))
            .on_hover_text("Ctrl+D")
            .clicked()
    {
        out.duplicate = Some(sel.clone());
        ui.close();
    }
    let count = sel.end() - sel.start() + 1;
    if !sel.clone().any(|r| sh.can_remove(r)) {
        return;
    }
    let label = if count > 1 {
        trf("Delete {} rows", &[&count])
    } else {
        tr("Delete row").to_string()
    };
    if ui.button(label).on_hover_text("Ctrl+Delete").clicked() {
        out.remove = Some(sel);
        ui.close();
    }
}

/// Tab の行き先（行の端で次の行・前の行へ。表の最初・最後のセルでは止まる）
pub fn step(r: usize, c: usize, d: i32, n: usize, m: usize) -> (usize, usize) {
    let k = (r * m + c) as i64 + d as i64;
    let k = k.clamp(0, (n * m - 1) as i64) as usize;
    (k / m, k % m)
}

/// text を (r, c) に書く。fill なら、(r, c) が選んだ範囲の中のとき範囲の全部にも。書けなければ理由、書けたら知らせ
fn write_at(
    st: &SheetState,
    sh: &mut dyn Sheet,
    (r, c): (usize, usize),
    text: &str,
    fill: bool,
) -> Result<Option<String>, String> {
    let whole = st.whole_rows(sh.cols());
    match st.sel().filter(|_| fill && st.in_sel(r, c)) {
        Some(sel) => sheet::fill(sh, sel, whole, (r, c), text),
        None => sheet::commit(sh, r, c, text).map(|()| None),
    }
}

/// 決めたことを当てる
fn apply(ui: &Ui, st: &mut SheetState, sh: &mut dyn Sheet, out: Out) -> bool {
    let mut changed = false;
    if out.copy || out.copy_all {
        let t = if out.copy_all {
            Some(sheet::copy_all(sh)).filter(|t| !t.is_empty())
        } else {
            st.sel().and_then(|sel| sheet::copy(sh, sel))
        };
        if let Some(t) = t {
            ui.ctx().copy_text(t);
        }
    }
    if out.cancel {
        st.edit = None;
        st.active.take_if_free();
    }
    if let Some((r, c, t)) = out.commit {
        // 最後の空の行に書いたら行を足す（空ならやめる）
        let new = r >= sh.rows();
        match write_at(st, sh, (r, c), &t, out.fill) {
            Ok(note) => {
                changed |= !new || !t.trim().is_empty();
                st.edit = None;
                if !(out.fill && st.in_sel(r, c) || out.clicked) {
                    st.anchor = None;
                    st.cur = Some((r, c));
                }
                st.active.take_if_free();
                st.note = note;
                // 行の無い表（最後の空の行に何も書かずに確定した）は動かない
                if let Some((dr, dc)) = out.after.filter(|_| sh.rows() > 0 && sh.cols() > 0) {
                    let (n, m) = (sh.rows(), sh.cols());
                    st.cur = Some(if dr == 0 {
                        step(r, c, dc, n, m)
                    } else {
                        ((r as i64 + dr as i64).clamp(0, n as i64 - 1) as usize, c)
                    });
                    st.anchor = None;
                }
            }
            Err(e) => {
                if let Some(ed) = st.edit.as_mut() {
                    ed.error = Some(e);
                    // 欄にフォーカスを戻す（打った文字は残す）
                    ed.started = false;
                    ed.select_all = false;
                }
            }
        }
    }
    if let Some((r, c, on)) = out.tick {
        match write_at(st, sh, (r, c), &on.to_string(), true) {
            Ok(note) => {
                changed = true;
                st.note = note;
            }
            Err(why) => st.note = Some(why).filter(|w| !w.is_empty()),
        }
    }
    let (wrote, err) = write_cells(sh, out.set);
    changed |= wrote;
    if err.is_some() {
        st.note = err;
    }
    if let Some((r, c, typed)) = out.start {
        let cell = if r < sh.rows() {
            sh.cell(r, c)
        } else {
            match sh.new_row(false) {
                Some(cell) => cell,
                None => Cell::empty().ro(Some(String::new())),
            }
        };
        match cell.ro {
            Some(why) => {
                if !why.is_empty() {
                    st.note = Some(why);
                }
            }
            None => {
                // 範囲の中で書き始めたら範囲は残す（Ctrl+Enter か候補から選んで全部に同じ値。今のセルは範囲の端なので、
                // ▼ で端でないセルを開いても動かさない）
                if !st.in_sel(r, c) {
                    st.anchor = None;
                    st.cur = Some((r, c));
                }
                let select_all = typed.is_none();
                st.edit = Some(Edit {
                    row: r,
                    col: c,
                    text: typed.unwrap_or(cell.text),
                    select_all,
                    filtered: !select_all,
                    ..Default::default()
                });
            }
        }
    }
    if let Some((rows, d)) = out.shift {
        let moved = move_rows(sh, rows, d);
        if moved != 0 {
            changed = true;
            let mv = |x: usize| (x as i64 + moved) as usize;
            st.cur = st.cur.map(|(r, c)| (mv(r), c));
            st.anchor = st.anchor.map(|(r, c)| (mv(r), c));
            st.edit = None;
            st.active.take();
        }
    }
    if let Some((from, to)) = out.move_col {
        if sh.move_col(from, to) {
            changed = true;
            st.edit = None;
            st.active.take();
            st.select_cols(None, to, sh.rows());
        }
    }
    if let Some(rows) = out.duplicate {
        let mut err = None;
        if duplicate(sh, rows.clone(), &mut err) {
            changed = true;
            st.note = err;
            // 写しを選ぶ（列の範囲はそのまま）
            let n = rows.end() - rows.start() + 1;
            let (c, ac) = match (st.cur, st.anchor) {
                (Some(_), Some((_, a))) if st.is_all() => (0, a),
                (Some((_, c)), Some((_, a))) => (c, a),
                (Some((_, c)), None) => (c, c),
                _ => (0, 0),
            };
            st.anchor = Some((rows.end() + 1, ac));
            st.cur = Some((rows.end() + n, c));
            st.edit = None;
            st.active.take();
        }
    }
    if let Some(at) = out.insert {
        if sh.insert(at.min(sh.rows())) {
            changed = true;
            let c = st.cur.map_or(0, |x| x.1);
            st.cur = Some((at.min(sh.rows() - 1), c));
            st.anchor = None;
            st.active.take();
        }
    }
    if let Some(rows) = out.remove {
        if *rows.end() < sh.rows() {
            let lo = *rows.start();
            match sh.remove(rows) {
                Ok(()) => {
                    changed = true;
                    st.edit = None;
                    st.anchor = None;
                    st.cur = if sh.rows() == 0 {
                        None
                    } else {
                        st.cur.map(|(_, c)| (lo.min(sh.rows() - 1), c))
                    };
                }
                Err(why) => st.note = Some(why),
            }
            st.active.take();
        }
    }
    changed
}

#[path = "sheet_io.rs"]
mod io;
use io::paste;
pub use io::{ask_file, deliver_csv, take_csv, take_file_requests, FileReq};

#[path = "sheet_keys.rs"]
mod keys;
use keys::keys;

#[path = "sheet_edit.rs"]
mod edit;
use edit::{col_target, edit_ui, ghost_ui, row_target};

#[cfg(test)]
#[path = "sheet_tests.rs"]
mod tests;
