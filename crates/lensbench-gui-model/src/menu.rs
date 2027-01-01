//! 上の帯のメニューの中身。項目は 1 つの表（[`rows`]）から作り、メニューもパレット（[`palette`]）も左の区画の一覧
//! （[`space_rows`]）も同じ行を読む。項目を足すときは表に 1 行足すと全部に出る。
//!
//! 画面は、今の様子を [`Host`] で答え、押した行の操作 [`Cmd`] を当てる。まだ無い操作のある画面は [`prune`] で行を除く

use std::path::PathBuf;

use lensbench_docedit::board::{BoardSet, Compare, Space};
use lensbench_docedit::runs::RunKind;
use lensbench_docedit::tree::What;
use lensbench_gui_base::colors::Mode;
use lensbench_gui_base::frame::{Area, View};
use lensbench_gui_base::i18n::{tr, Lang};

use crate::add::Add;
use crate::node::NodeAct;
use crate::panel::Panel;
use crate::plane::ViewPlane;
use crate::sections::Sec;

mod host;
pub mod palette;
mod rows;
mod space;

pub use host::{Host, OpenDoc};
pub use rows::{can_save, card_groups, doc_rows, recent_label, record_started, rows, run_kinds};
pub use space::{area_title, space_rows, space_tip, view_name};

/// 上の帯のメニュー（並びの順）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    File,
    Edit,
    Add,
    System,
    Analyses,
    Run,
    View,
    Help,
}

impl Menu {
    pub const ALL: [Menu; 8] = [
        Menu::File,
        Menu::Edit,
        Menu::Add,
        Menu::System,
        Menu::Analyses,
        Menu::Run,
        Menu::View,
        Menu::Help,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Menu::File => tr("File"),
            Menu::Edit => tr("Edit"),
            Menu::Add => tr("Add"),
            Menu::System => tr("System"),
            Menu::Analyses => tr("Analyses"),
            Menu::Run => tr("Run"),
            Menu::View => tr("View"),
            Menu::Help => tr("Help"),
        }
    }

    /// パレットの行の頭にメニューの名前を付けるか（項目の名前だけでは何をするか分からないメニュー）
    pub fn named(self) -> bool {
        matches!(
            self,
            Menu::Add | Menu::System | Menu::Analyses | Menu::Run | Menu::Help
        )
    }
}

/// 書き出す物
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Export {
    /// .zmx（状態が 2 つ以上あれば、全部の状態を構成として）
    Zmx,
    /// 今の状態だけの .zmx
    ZmxState,
    /// 系のレポート（HTML）
    Report,
    /// 系のまとめ（Excel のブック）
    Excel,
    /// 要素の図面（ISO 10110）
    Drawings,
    /// 図（書き出す窓を開く）
    Layout,
}

/// 行を押したときの操作
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    /// 今のタブを空の文書に
    New,
    /// ファイルを選んで開く（今のタブが空でなければ新しいタブに）
    Open,
    /// ファイルを選んで今のタブに開く
    OpenHere,
    /// ほかのファイルを、今の文書の状態として足す（ファイルを選ぶ）
    AddStates,
    /// 処方の表の文字から新しい文書を作る窓
    FromTable,
    /// ファイルを開く（最近のファイル・見本）
    OpenFile(PathBuf),
    NewTab,
    /// 今のタブを閉じる
    CloseTab,
    CloseAll,
    /// 次（true は前）のタブ
    CycleTab(bool),
    /// 開いている文書のタブへ
    GoTab(u64),
    /// 最近のファイルの一覧を空にする
    ClearRecent,
    Reload,
    /// 保存（true は名前を付けて保存）
    Save(bool),
    /// 今の系を控えに残す名前を聞く
    Keep,
    Export(Export),
    /// カタログのフォルダの窓
    Folders,
    /// アプリを終える
    #[cfg(not(target_arch = "wasm32"))]
    Quit,
    /// 元に戻す（true）・やり直す、段の数
    Undo(bool, usize),
    /// 履歴の引き出しを開く・閉じる
    History,
    /// 選んでいる物への操作
    Picked(NodeAct),
    /// 操作の記録を始める・やめて保存する
    Record,
    /// 操作の記録を保存せずにやめる
    DropRecord,
    /// 記録した操作のファイルを選んで流し直す
    Replay,
    /// 物を並びに足す
    Add(Add),
    /// システムの設定の節
    Section(Sec),
    /// パネルを表に出す（無ければ足す）
    Show(Panel),
    /// 像面を近軸の焦点へ
    FocusImage(crate::refocus::Refocus),
    /// 今の文書をこの名前の控えに戻す
    RestoreKeep(String),
    /// 解析のカードを足す
    Card(String),
    /// 開いている解析を全部計算し直す
    Recompute,
    /// 比較の基準
    Compare(Compare),
    /// カードの組に置き換える
    UseSet(BoardSet),
    /// 今のカードを組にする名前を聞く
    SaveSet,
    /// 今の種類の実行を始める・止める
    RunToggle,
    /// 今の設定で回す
    RunStart(RunKind),
    /// 履歴の実行を見る
    RunShow(u64),
    /// ワークスペースを替える
    Space(Space),
    /// 図の表示面
    Plane(ViewPlane),
    /// 図の「表示の設定」を開く
    DisplaySettings,
    /// 区画を一時的に枠いっぱいに広げる・戻す
    Zoom(Area),
    /// 小さい画面で中央に出すもの
    View(View),
    /// 選んだ物のプロパティ
    Properties,
    /// 区画をたたむ（true）・開く（false）
    Fold(Area, bool),
    /// 区画の大きさを全部既定に
    ResetAreas,
    /// 区画を別の窓に出す（true）・本体に戻す（false）
    Away(Area, bool),
    Theme(Mode),
    /// 決まったアクセント色（番号）
    Accent(usize),
    Lang(Lang),
    /// OS のタイトルバーを使う
    #[cfg(not(target_arch = "wasm32"))]
    OsTitlebar(bool),
    /// 計測を表示する
    ShowTimings(bool),
    /// マニュアルのページをブラウザで開く
    Manual(&'static str),
    /// キーの一覧
    Keys,
    /// 木の物を選ぶ・状態を替える
    Reveal(What),
    /// パラメータを「システム」の「パラメータ」に出す
    ShowParam(String),
    SetParam(String, f64),
    /// カタログの品（メーカー・品番）を、選んでいる物の後ろに足す
    AddPart(String, String),
}

impl Cmd {
    /// 今の文書を捨てる・閉じる操作（パレットでは、何も打っていないとき最後に置く）
    pub fn danger(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if *self == Cmd::Quit {
            return true;
        }
        matches!(
            self,
            Cmd::New | Cmd::Reload | Cmd::ClearRecent | Cmd::CloseTab | Cmd::CloseAll
        )
    }
}

/// メニューの 1 行
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Item(Box<Entry>),
    Sub(String, Vec<Row>),
    /// 小さい見出し
    Head(&'static str),
    Sep,
    /// 項目でない欄（画面が描く。パレットには出ない）
    Own(Own),
}

/// メニューの項目
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub label: String,
    /// 説明（無ければ空）
    pub tip: String,
    /// パレットで引く英語の語
    pub words: String,
    pub on: bool,
    pub mark: Mark,
    pub cmd: Cmd,
}

/// 項目の印
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    None,
    /// 入・切（選んでもメニューを閉じない）
    Check(bool),
    /// どれか 1 つ（選んでもメニューを閉じない）
    Radio(bool),
    /// 一覧の今の物（選ぶとそこへ移り、メニューを閉じる）
    Here(bool),
}

impl Mark {
    /// 印が付いているか（印の無い項目は None）
    pub fn state(self) -> Option<bool> {
        match self {
            Mark::None => None,
            Mark::Check(v) | Mark::Radio(v) | Mark::Here(v) => Some(v),
        }
    }

    /// 選んでもメニューを閉じない（続けて切り替えられるチェックだけ。1 つを選ぶ物は、選んだら閉じる）
    pub fn stays(self) -> bool {
        matches!(self, Mark::Check(_))
    }
}

/// 項目でない欄
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    /// 元に戻す・やり直す段の一覧
    History,
    Accent,
    /// 解析に使うメモリの上限
    Memory,
    /// 別の窓の一覧
    Windows,
    /// Google Drive・OneDrive で開く・保存する
    #[cfg(target_arch = "wasm32")]
    Cloud,
    /// ブラウザに残したファイルを消す
    #[cfg(target_arch = "wasm32")]
    Kept,
    Version,
}

/// 項目 1 つ。words はパレットで引く英語の語
fn item(label: impl Into<String>, words: &str, cmd: Cmd) -> Entry {
    Entry {
        label: label.into(),
        tip: String::new(),
        words: words.into(),
        on: true,
        mark: Mark::None,
        cmd,
    }
}

impl Entry {
    fn tip(mut self, t: impl Into<String>) -> Entry {
        self.tip = t.into();
        self
    }

    fn on(mut self, on: bool) -> Entry {
        self.on = on;
        self
    }

    fn check(mut self, v: bool) -> Entry {
        self.mark = Mark::Check(v);
        self
    }

    fn radio(mut self, v: bool) -> Entry {
        self.mark = Mark::Radio(v);
        self
    }

    fn here(mut self, v: bool) -> Entry {
        self.mark = Mark::Here(v);
        self
    }
}

impl From<Entry> for Row {
    fn from(e: Entry) -> Row {
        Row::Item(Box::new(e))
    }
}

/// パネルを表に出す項目
fn panel(p: Panel) -> Entry {
    let (title, words) = p.names();
    let title = if title.is_empty() { "" } else { tr(title) };
    let mut words = words.to_string();
    // 焦点距離で絞る・焦点距離を動かすパネル
    if matches!(p, Panel::Catalog | Panel::Run(RunKind::Zoom)) {
        words += &rows::focal_words();
    }
    item(title, &words, Cmd::Show(p))
}

/// 画面にある操作 `has` と欄 `own` だけを残す。空になった下のメニュー・見出し、続く区切り・端の区切りも除く
pub fn prune(rows: Vec<Row>, has: &dyn Fn(&Cmd) -> bool, own: &[Own]) -> Vec<Row> {
    // 元から見出しだけの一覧（最近のファイルの「(なし)」）
    if let [Row::Head(_)] = rows[..] {
        return rows;
    }
    let mut out: Vec<Row> = Vec::new();
    // 次に残す行の前に置く、区切りと見出し
    let (mut sep, mut head) = (false, None);
    for r in rows {
        let keep = match r {
            Row::Sep => {
                (sep, head) = (true, None);
                continue;
            }
            Row::Head(t) => {
                head = Some(t);
                continue;
            }
            Row::Item(e) => has(&e.cmd).then_some(Row::Item(e)),
            Row::Sub(name, v) => {
                let v = prune(v, has, own);
                (!v.is_empty()).then_some(Row::Sub(name, v))
            }
            Row::Own(o) => own.contains(&o).then_some(Row::Own(o)),
        };
        if let Some(r) = keep {
            if std::mem::take(&mut sep) && !out.is_empty() {
                out.push(Row::Sep);
            }
            out.extend(head.take().map(Row::Head));
            out.push(r);
        }
    }
    out
}
