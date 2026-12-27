use std::rc::Rc;

use lensbench_docedit::board::{BoardSet, Compare, Space};
use lensbench_docedit::runs::RunKind;
use lensbench_docedit::tree::Tree;
use lensbench_gui_base::colors::Mode;
use lensbench_gui_base::frame::{Area, Frame, Tier};
use lensbench_gui_base::i18n::Lang;

use crate::node::NodeItem;
use crate::plane::ViewPlane;

/// 開いている文書 1 つ
#[derive(Clone, Debug, PartialEq)]
pub struct OpenDoc {
    pub id: u64,
    /// タブの字（縮めない名前。保存していない変更があれば印も）
    pub text: String,
    /// 今の文書
    pub now: bool,
}

/// メニューの行を作るのに要る、画面の今の様子。行を作るときに要る物だけを聞く。初めからある答えは、その機能を持たない
/// 画面の答え
pub trait Host {
    /// 計算できる系がある
    fn has_system(&self) -> bool;
    /// 文書に要素が 1 つも無い
    fn is_empty(&self) -> bool;
    /// 新しい文書のまま（要素も変えた設定も、保存したファイルも無い）
    fn is_new(&self) -> bool;
    /// 文書の状態の数
    fn state_count(&self) -> usize {
        0
    }
    /// 開いた（か、組んで書いた）系のファイルがある
    fn has_file(&self) -> bool;
    /// 要素から組んだ文書か（計算できる系が無くても、系の設定を変えられる）
    fn has_combination(&self) -> bool {
        !self.is_empty()
    }
    /// 像面を近軸の焦点へ動かせる
    fn can_refocus(&self) -> bool {
        self.has_file() && !self.is_empty()
    }
    /// 保存で書き戻すクラウドの名前
    fn save_to(&self) -> Option<String> {
        None
    }
    /// 見本のファイル
    fn samples(&self) -> Vec<String>;
    /// 最近のファイル（一覧を持たない画面は None）
    fn recent(&self) -> Option<Vec<String>>;

    /// 元に戻す（true）・やり直す段がある
    fn can_undo(&self, back: bool) -> bool;
    /// 選んでいる物への操作（[`crate::node::acts`]。選んでいなければ [`crate::node::no_acts`]）
    fn picked_acts(&self) -> Vec<NodeItem>;
    /// 操作を記録している
    fn recording(&self) -> bool {
        false
    }

    /// 解析の一覧（拡張の解析も。サブコマンドの名前、画面の名前の鍵）
    fn analyses(&self) -> Vec<(&'static str, &'static str)> {
        crate::ext::analysis_names()
    }
    /// ボードの比較の基準
    fn compare(&self) -> Compare;
    /// 比べられる、開いているほかの文書（番号と名前）
    fn docs(&self) -> Vec<(u64, String)> {
        Vec::new()
    }
    /// 控えの名前
    fn keeps(&self) -> Vec<String>;
    /// 文書に合うカードの組（空の文書なら None）
    fn fitting_set(&self) -> Option<BoardSet>;
    /// 保存したカードの組
    fn sets(&self) -> Vec<BoardSet>;

    /// 今の実行の種類
    fn run_kind(&self) -> RunKind {
        RunKind::Optimize
    }
    /// 今の種類の実行が回っている
    fn run_busy(&self) -> bool {
        false
    }
    /// 右の設定に実行の設定が出ている
    fn run_shown(&self) -> bool {
        false
    }
    /// 実行の履歴（古い順）
    fn runs(&self) -> Vec<(RunKind, u64)> {
        Vec::new()
    }

    fn space(&self) -> Space {
        Space::Build
    }
    fn plane(&self) -> ViewPlane;
    /// 窓の幅の段
    fn tier(&self) -> Tier {
        Tier::Wide
    }
    fn frame(&self) -> Frame;
    /// 区画が本体に見えている（1 区画ずつの段）
    fn in_main(&self, _: Area) -> bool {
        false
    }
    /// 枠いっぱいに広げている区画
    fn zoomed(&self) -> Option<Area> {
        None
    }
    fn mode(&self) -> Mode;
    fn lang(&self) -> Lang;
    fn os_titlebar(&self) -> bool {
        false
    }
    fn show_timings(&self) -> bool {
        false
    }

    /// 構造の木
    fn tree(&self) -> Rc<Tree>;
    /// 開いている文書（タブの順）
    fn open_docs(&self) -> Vec<OpenDoc>;
}
