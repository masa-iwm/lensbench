//! 面の表（OpticStudio の Lens Data のような表）と、ブロック（玉・群）の階層・ロック。
//!
//! 表は serve の `surface`（全部の面と、玉・群の面の範囲 `units`）から作る。ブロックは玉・群の面の範囲の入れ子で
//! 木にする（読込で作った玉 lens1 … は、名前のあるブロックの中にあれば出さない）。見せ方は 2 つ（[`Show`]）:
//! 「面」は全部の面を並べ、「ブロック」は玉・群を 1 行にたたんで、その場で開いて（▶/▼）中の面を変える。
//!
//! 値の変更は [`Act::Edit`] で GUI に返す（開いた系は serve の `edit`、組合せの系は組合せの要素の値と面の上書き）。
//! ロックしたブロック（と、その中のブロック）の面は変えられない。

mod bar;
mod cell_menu;
mod group_menu;
mod prefs;
mod table;
use cell_menu::{cell_menu, override_item};

use std::collections::BTreeSet;

pub(crate) use table::{surface_settings, ui};

use egui::{RichText, Ui};
use serde_json::{json, Map, Value};

use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::links::Clip;
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::key_turn::KeyTurn;
pub(crate) use lensbench_gui_model::lens_data::*;
use lensbench_gui_model::run_set::opt::make_vars;

/// 写した表の列の名前（パラメータは番号の名前）
#[cfg(test)]
pub(crate) fn col_name(col: Col) -> String {
    col.header(None)
}

/// 候補の一覧の覚え（打った文字、絞るか、ガラスの数、行の数、候補）
type ChoiceCache = (
    String,
    bool,
    usize,
    usize,
    std::sync::Arc<Vec<(String, String)>>,
);

thread_local! {
    /// 最後にコピーした行のソルブ・ピックアップ（同じアプリの中で同じ字を貼るときに付ける。タブ・窓をまたいでも）
    static CLIP: std::cell::RefCell<Option<Clip>> = const { std::cell::RefCell::new(None) };
}

/// 行をコピーする字（[`copy_text`]）。ソルブ・ピックアップは覚えておく
fn copy_rows(rows: &[Row], sel: &[usize], cols: &[Col], headers: bool) -> String {
    let (text, clip) = copy_text(rows, sel, cols, headers);
    CLIP.set(clip);
    text
}

/// 覚えておいたソルブ・ピックアップ
fn copied() -> Option<Clip> {
    CLIP.with_borrow(Clone::clone)
}

/// 書き換え中のセル
#[derive(Debug, Clone)]
struct Editing {
    j: usize,
    col: Col,
    text: String,
    /// 入力欄にフォーカスを渡したか
    focused: bool,
    /// 最初に全部を選ぶ（Enter・F2・ダブルクリック）。打った文字から始めたときは後ろにカーソル
    select_all: bool,
    /// 種類の候補の選んでいる番号
    pick: usize,
    /// 種類の候補の上にポインタがあった（クリックで入力欄のフォーカスが外れても決めない）
    list_hover: bool,
    /// 候補を打った文字で絞る（打ち始めたら。開いたときは全部の候補から今の値を選ぶ）
    filtered: bool,
    /// 候補を ↑↓ で選んだ（ガラスは選ばなければ打った文字のまま決める）
    moved: bool,
    /// 決められなかった理由（欄を閉じずに赤枠で出す。Esc で取り消し）
    error: Option<String>,
    /// 候補の一覧（打った文字・絞るか・ガラスの数・行の数が変わったときだけ作り直す。毎フレーム全ガラスを
    /// 写さない）
    choices: Option<ChoiceCache>,
    /// 選んでいる候補まで一覧を送る
    scroll: bool,
    /// 欄のフォーカスが外れたら決める文字（描いたフレームごとに置く。行が送られて描かれなくなったら、これで決める）
    leave: lensbench_gui_kit::widgets::cell::Leave,
}

/// セルの右クリックの欄の入力
#[derive(Debug, Clone, Default)]
struct CellMenu {
    /// ソルブの種類・値・param・別の面
    kind: String,
    /// ソルブの種類の一覧を欄の中に開いているか（別の小窓にすると、選んだときに親の欄が閉じて一覧だけ残る）
    kind_open: bool,
    val: String,
    param: String,
    other: String,
    /// マクロのソルブで選んだマクロの名前
    macro_name: String,
    /// ピックアップの元の面・倍率・オフセット
    src: String,
    scale: String,
    offset: String,
    /// ガラスの追加設定の dn・disp の入力（cell の面・列が変わったら今の値から）
    dn: String,
    disp: String,
    cell: Option<(usize, Col)>,
    /// 面・玉・群のピックアップの元（面の番号・「a-b」・ブロックの名前）と向き
    rp_src: String,
    rp_mode: RangePick,
    /// 群にするときの名前
    group_name: String,
}

/// 行の右クリックの欄で選んだこと
#[derive(Default)]
struct RowMenu {
    acts: Vec<Act>,
    insert: bool,
    /// 前に挿入（Insert）
    insert_before: bool,
    delete: bool,
    /// 面・ブロックの写しを後ろに足す
    duplicate: bool,
    detail: bool,
    /// 開く・たたむブロック
    toggle: Option<String>,
    /// 貼り付け（false は上書き、true は面を挿入して）
    paste: Option<bool>,
}

impl RowMenu {
    /// 右クリックの欄（4 か所）の結果をこのフレームの操作に足す。何か選んだら true
    fn merge(&mut self, m: RowMenu) -> bool {
        let any = !m.acts.is_empty()
            || m.insert
            || m.delete
            || m.duplicate
            || m.detail
            || m.toggle.is_some()
            || m.paste.is_some();
        self.acts.extend(m.acts);
        self.insert |= m.insert;
        self.insert_before |= m.insert_before;
        if m.paste.is_some() {
            self.paste = m.paste;
        }
        if m.toggle.is_some() {
            self.toggle = m.toggle;
        }
        self.delete |= m.delete;
        self.duplicate |= m.duplicate;
        self.detail |= m.detail;
        any
    }
}

impl LensData {
    /// 足した面が表の at と違う行に入るとき（組合せの系で前の絞りの前に足すと絞りの後に入る）、今のセルを移す先を直す
    pub(crate) fn insert_lands_at(&mut self, row: usize) {
        if let Some((at, _)) = self.ins_at.as_mut() {
            *at = row;
        }
    }

    /// ブロックの列を押して選んでいるなら、範囲の起点のブロック（押した行と名前）
    fn block_now(&self) -> Option<&(usize, String)> {
        self.by_block.as_ref().filter(|_| self.whole.is_some())
    }

    /// 範囲選択の起点の行
    #[cfg(test)]
    pub(crate) fn anchor(&self) -> Option<usize> {
        self.anchor
    }

    /// 表の全部の行を選んだままか（試験の筋書きが見る）
    #[cfg(test)]
    pub(crate) fn all_rows(&self) -> bool {
        self.is_all()
    }

    /// 表の全部の行を選んだままか
    fn is_all(&self) -> bool {
        self.anchor.is_some() && self.all.is_some() && self.all == self.cur.map(|x| x.0)
    }

    /// Shift で広げる範囲の起点の行（全部を選んだ後は今の行から）
    fn origin(&self) -> Option<usize> {
        self.anchor
            .filter(|_| !self.is_all())
            .or(self.cur.map(|x| x.0))
    }

    /// 選んだ行（keys は表に出ている行）
    fn picked_rows(&self, keys: &[usize]) -> Vec<usize> {
        if self.is_all() {
            keys.to_vec()
        } else {
            selection(keys, self.anchor, self.cur.map(|x| x.0))
        }
    }

    /// 頼みが通った: 消す前の選びを忘れる（残すと、後で別の頼みが断られたときに古い選びへ戻る）
    pub(crate) fn rows_taken(&mut self) {
        self.deleted = None;
    }

    /// 面を足す・消す頼みが断られた: 今のセルを移す先を忘れ（残すと、次に面の数が変わったとき別の面へ飛ぶ）、消す前の
    /// 選びに戻す
    pub(crate) fn rows_refused(&mut self) {
        self.ins_at = None;
        if let Some(was) = self.deleted.take() {
            (self.anchor, self.cur, self.all) = was;
        }
    }
}

/// 行の右クリックの欄: 絞り・無視・面の挿入・削除・面や玉・群のピックアップ・詳細設定
#[allow(clippy::too_many_arguments)]
fn row_menu(
    ui: &mut Ui,
    cm: &mut CellMenu,
    j: usize,
    r: &Row,
    locked: Option<&str>,
    last: usize,
    span: Option<[usize; 2]>,
    rows: &[Row],
    blocks: &[Block],
    groups: &[(String, Option<String>)],
) -> RowMenu {
    let mut m = RowMenu::default();
    let edge = j == 0 || j == last;
    if let Some(why) = locked {
        ui.label(RichText::new(why).color(ui.visuals().warn_fg_color));
    }
    ui.add_enabled_ui(!edge && locked.is_none(), |ui| {
        if r.stop {
            // 外すと前の絞り・絞りの要素に戻る
            if ui.button(tr("Remove stop")).clicked() {
                m.acts
                    .push(Act::Ops(vec![json!({ "op": "unset_stop", "surface": j })]));
            }
        } else if ui.button(tr("Make this surface the stop")).clicked() {
            m.acts
                .push(Act::Ops(vec![json!({ "op": "set_stop", "surface": j })]));
        }
        let mut ig = r.ignore;
        if ui.checkbox(&mut ig, tr("Ignore this surface")).changed() {
            let mut fields = Map::new();
            fields.insert("ignore".into(), json!(ig));
            m.acts.push(Act::Fields { j, fields });
        }
    });
    ui.separator();
    m.insert_before = ui.button(tr("Insert surface before (Insert)")).clicked();
    m.insert = ui.button(tr("Insert surface after (Alt+Insert)")).clicked();
    if ui.button(tr("Paste (overwrite, Ctrl+V)")).clicked() {
        m.paste = Some(false);
    }
    m.insert |= m.insert_before;
    m.duplicate = ui
        .add_enabled(
            !edge && locked.is_none(),
            egui::Button::new(tr("Duplicate this surface (Ctrl+D)")),
        )
        .clicked();
    m.delete = ui
        .add_enabled(!edge, egui::Button::new(tr("Delete this surface (Delete)")))
        .clicked();
    let (name, split) = split_item(j);
    let split_ui = ui.add_enabled(!edge && locked.is_none(), egui::Button::new(name));
    if split_ui.clicked() {
        m.acts.push(split);
    }
    ui.separator();
    group_menu::group_menu(ui, cm, &mut m, j, span, blocks, groups);
    // 面・玉・群としてのピックアップ（選んだ範囲の面を、別の面・範囲・ブロックから。反転・戻りの向きも）
    ui.separator();
    let span = span.unwrap_or([j, j]);
    let dst: Vec<usize> = (span[0]..=span[1]).collect();
    ui.label(
        RichText::new(if dst.len() == 1 {
            trf("Pick up surface {} as a surface", &[&j])
        } else {
            trf(
                "Pick up surfaces {}–{} as a lens/group",
                &[&span[0], &span[1]],
            )
        })
        .strong(),
    );
    ui.add_enabled_ui(locked.is_none(), |ui| {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut cm.rp_src)
                    .hint_text(tr("Source: surface, 3-5 or block"))
                    .desired_width(150.0),
            );
            if ui.button(tr("Pickups")).clicked() {
                let r = range_src(&cm.rp_src, blocks, dst.len())
                    .and_then(|src| range_pick_ops(rows, &dst, &src, cm.rp_mode));
                m.acts.push(match r {
                    Ok(ops) => Act::Ops(ops),
                    Err(e) => Act::Refused(e),
                });
            }
        });
        ui.horizontal(|ui| {
            for (v, l, h) in [
                (RangePick::Same, tr("Same"), tr("Same values as the source")),
                (
                    RangePick::Flip,
                    tr("Reverse"),
                    tr("Turned-around lens: reverse surface order, negate curvature and aspheric terms (thickness unchanged)"),
                ),
                (
                    RangePick::Return,
                    tr("Return"),
                    tr("Return pass after a mirror (double pass): reverse surface order, keep curvature, negate thickness"),
                ),
            ] {
                ui.selectable_value(&mut cm.rp_mode, v, l).on_hover_text(h);
            }
        });
    });
    ui.separator();
    m.detail = ui
        .button(tr("Details (aperture, tilt/decenter, shape data)"))
        .clicked();
    if !m.acts.is_empty() || m.insert || m.delete || m.duplicate || m.detail {
        ui.close();
    }
    m
}

/// 選び（範囲選択の起点の行・今のセル）
type Selected = (Option<usize>, Option<(usize, Col)>, Option<usize>);

/// 表の状態
#[derive(Debug, Clone, Default)]
pub(crate) struct LensData {
    /// 膜の列の候補（書き換え始めたときに serve の coatings の available から作る。[`Ctx::coats`] に渡す）
    pub coats: std::sync::Arc<Vec<GlassChoice>>,
    /// 右クリックの貼り付けを頼んだ（Some(true) は面を挿入して）。次の Paste で使う
    paste_insert: Option<bool>,
    /// 貼り付けを頼んだ画面の回（届かなければ数回で忘れる。次の Ctrl+V が挿入にならない）
    paste_asked: u64,
    /// 選んだブロック
    pub sel: Option<String>,
    /// 選んだ印を付ける面の範囲（図で選んだ要素のうち、表のブロックで選べないもの: BS・先頭に自動で置く絞り）
    pub hl: Vec<[usize; 2]>,
    /// 今のセル（面、列）
    pub cur: Option<(usize, Col)>,
    /// 今のセルを押した・キーで動かした（同じ面の選び直しでも右の設定を面の詳細にする。パネルの側が受けて消す）
    pub picked: bool,
    /// 書き換え中のセル
    edit: Option<Editing>,
    /// セルの右クリックの欄（ソルブ・ピックアップの入力）
    menu: CellMenu,
    /// 右の設定が面の詳細を出している（「面」の見せ方で、ブロック全体でなく選んだ面だけを目立たせる）
    pub on_face: bool,
    /// 足した面（面の数が変わったら今のセルをそこへ。面の数）
    ins_at: Option<(usize, usize)>,
    /// 今のセルを横にも見える所へスクロールする（キーで列を動かしたとき）
    hscroll: bool,
    /// 範囲選択の起点の行（None は今のセルの行だけ）
    anchor: Option<usize>,
    /// 表の全部を選んだときの今の行（Ctrl+A は今のセルを動かさない）。`cur` が移れば効かない（[`LensData::is_all`]）
    all: Option<usize>,
    /// 面の番号・ブロックの列を押して、行の全部を選んだ（Ctrl+C は行を写す。ほかのセルに移ると消える）
    whole: Option<usize>,
    /// ブロックの列を押して選んだ、範囲の起点のブロック（押した行と名前。`whole` が消えると効かない）
    by_block: Option<(usize, String)>,
    /// 面の番号の列のドラッグで行を選んでいる途中（選び始めた行は anchor）
    drag_rows: bool,
    /// 番号の列で最後に押した行（ドラッグを始めた所。速いドラッグの応答は、動いた先の行に来る）
    press: Option<usize>,
    /// 消すよう頼む前の選び（起点の行・今のセル・全部を選んだ行。断られたら戻す）
    deleted: Option<Selected>,
    /// キーボード（Shift+F10）・セルの [...] で開いたセルの欄（面、列、出す所、セルの欄だけか）
    kbd_menu: Option<(usize, Col, egui::Pos2, bool)>,
    /// 欄を開いたフレーム（開いたクリックで「外のクリック」として閉じない）
    kbd_fresh: bool,
    /// 面の詳細を右の設定に出すよう頼まれた（ダブルクリック・Enter・右クリックの「詳細」。パネルの側が受けて消す）
    pub show_settings: bool,
    /// 今のセルがたたんだブロックの行か（右の設定は面でなくブロックの要素の欄を出す）
    pub cur_folded: bool,
    /// キーを表で使う（表をクリックした後）
    active: KeyTurn,
    /// 今のセルの範囲（最後に描いたとき）
    cell_rect: Option<egui::Rect>,
    /// 選んだ面の設定の欄
    pub insp: crate::surf_edit::Inspector,
    /// 「ブロック」の見せ方で開いたブロック
    pub open: BTreeSet<String>,
    /// 次に描くとき、このブロックを見える所へ送る（木・図の「面を見る」）
    pub reveal: Option<String>,
    /// 最後に見える所へスクロールした面（選んだ面が変わったときだけスクロールし、手で動かせるように）
    scrolled: Option<usize>,
}

/// 表を描くときに渡すもの
pub(crate) struct Ctx<'a> {
    pub rows: &'a [Row],
    /// 系が今の文書のもので、当てるのを待っている値も無い（面の値を読み直してよい）
    pub built: bool,
    pub blocks: &'a [Block],
    /// 組合せの要素ごとの面の範囲（最初・最後）
    pub spans: &'a [Option<[usize; 2]>],
    /// ロックしたブロックの名前
    pub locked: &'a BTreeSet<String>,
    /// 面 j の列 c を表で変えられない理由（ロック以外）
    pub read_only: &'a dyn Fn(usize, Col) -> Option<String>,
    /// 面・列のソルブ・ピックアップの字（空も）が、ほかの行・要素から作られたものか（復路の行・座標ブレークの行）。
    /// 置く・外すのは元の行・要素に
    pub derived: &'a dyn Fn(usize, Col, &str) -> bool,
    /// ソルブ・ピックアップを置けない面か
    pub bare: &'a dyn Fn(usize) -> bool,
    /// 面 j の列 c に組合せの要素の面の上書きがある（カタログの玉・取り込み。セルに印、右クリックで外す）
    pub overridden: &'a dyn Fn(usize, Col) -> bool,
    /// 表についての注意（帯の「?」に出す）
    pub note: Option<&'a str>,
    /// ガラスの候補（GUI のガラスカタログ）
    pub glasses: &'a [GlassChoice],
    /// ガラスカタログを読み終えた（候補が空でも）
    pub glasses_loaded: bool,
    /// 膜の候補（系で使える膜の名前と由来。serve の coatings の available）
    pub coats: &'a [GlassChoice],
    /// 群（表のブロックのうち、群にした・解除できるもの）の名前と、解除で消える役割・移動の説明
    pub groups: &'a [(String, Option<String>)],
    /// プロジェクトの ZPL マクロの名前（マクロのソルブで選ぶ）
    pub macros: &'a [String],
}

impl Ctx<'_> {
    /// 面 j の列 col を変えられない理由（パラメータの無い列・ロック・ほか）
    fn cell_ro(&self, j: usize, col: Col) -> Option<String> {
        cell_ro(self.rows, self.blocks, self.locked, self.read_only, j, col)
    }
}

impl LensData {
    /// 系が変わった（別のファイル）: 選択・開いたブロックを戻す
    pub(crate) fn reset(&mut self) {
        *self = LensData::default();
    }

    /// 今のセル（試験の筋書きが見る）
    #[cfg(test)]
    pub(crate) fn cur_cell(&self) -> Option<(usize, Col)> {
        self.cur
    }
}

#[cfg(test)]
#[path = "lens_data_tests.rs"]
mod tests;
