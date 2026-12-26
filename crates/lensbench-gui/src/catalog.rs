//! カタログブラウザ: ガラスとカタログレンズを探し、絞り込み、レンズを組み合わせて系にする。
//!
//! 一覧は serve の `glasses`・`lenses` で取る。組み合わせたレンズはプロジェクトファイル（ブロックで組む系、
//! `"type": "lens"` の `source` に vendor・part）にして `load` で読む。系の中の面を直す編集は
//! 系の編集の上に作る。

use egui::{RichText, Sense, Ui};
use egui_extras::{Column, Size, StripBuilder};
use lensbench_gui_base::colors;
use lensbench_gui_base::parts::{LensFilter, LensSort, Range, Sign};
use lensbench_gui_kit::theme;
use lensbench_gui_model::catalog::*;
pub(crate) mod devices;
mod filter;
mod glass_ui;
mod item_ui;
mod map_view;
mod mech_dims;
pub(crate) mod mech_rows;
mod replace;
mod tables;
pub(crate) use glass_ui::GlassAct;
pub(crate) use map_view::MapView;

use filter::range_ui;

use crate::draw_egui as de;
use lensbench_gui_base::i18n::{tr, trf};

/// 分けていない `lenses` の結果から（試験用）
#[cfg(test)]
pub(crate) fn parse_full(v: &serde_json::Value) -> Vec<LensRow> {
    parse_lenses(lensbench_engine::split_rows(v.clone()))
}

pub(crate) use crate::combo_doc::ComboDoc;

/// ブラウザの操作で GUI に頼むこと
#[derive(Clone, Debug)]
pub(crate) enum Action {
    /// 一覧を読み直す
    Refresh,
    /// 設定（フォルダ）を開く
    Settings,
    /// 状態の行に出す知らせ（差し替えた品など）と誤り
    Notice(String),
    Fail(String),
    /// カタログのカメラを検出器のセンサに（camera）、光源をプロジェクトの光源に入れる
    UseDevice {
        vendor: String,
        part: String,
        camera: bool,
    },
}

#[derive(Default)]
pub(crate) struct Browser {
    /// 組合せへの編集（足す・差し替える。GUI が描いた後に文書の操作で当てる）
    pub edits: Vec<CatEdit>,
    /// 品とガラスの一覧・絞り込み・選んだ行（egui に依らない）。並びと選択肢は、条件と一覧が変わったときだけ作り直す。
    /// 何万件のカタログで毎フレーム作り直すと 1 フレームが遅くなり、egui がポインタの動きを見落として
    /// ツールチップが出なくなる（クリックの後、動いた時刻が更新されない）
    pub list: List,
    /// 一覧の表のキー操作（↑↓・PageUp/PageDown・Home/End で選ぶ）
    pub lens_nav: lensbench_gui_kit::widgets::pick_rows::PickRows,
    pub glass_nav: lensbench_gui_kit::widgets::pick_rows::PickRows,

    /// ガラスマップの見えている範囲
    pub glass_view: MapView,
    /// ガラスマップの範囲を合わせてある近い順の的（変わったら、その候補が入る範囲にする）
    glass_near: Option<[f64; 3]>,
    /// 一覧を一度でも読んだか
    pub loaded: bool,
    /// 読み込み中の一覧（頼んで返事を待っている。0 件と見分ける）
    pub lenses_pending: bool,
    /// 最後に頼んだ品の一覧（一覧はアプリに 1 つで、どの文書の下書きの Worker にも頼む）
    pub lenses_asked: Option<crate::worker::Call>,
    pub glasses_pending: bool,
    /// 最後に頼んだ一覧が読めなかった理由（読めたら消える）
    pub lenses_error: Option<String>,
    pub glasses_error: Option<String>,
    /// 最後に受け取った品の一覧を行にした時間 [ms]
    pub rows_ms: f64,
    /// 選んだ玉の断面（行の番号と serve の layout）
    pub preview: Option<(usize, crate::combo::LayoutData)>,
    /// 補う窓で開く未完の品（足そうとした行）
    pub fill_req: Option<LensRow>,
    /// 品の STEP の取得（選んだ品の 1 件だけ）
    pub cad: crate::cad_fetch::CadFetcher,
    /// 一覧の側で起きた GUI への頼み（差し替えの知らせなど。[`Browser::ui`] が返す）
    pub pending: Option<Action>,
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod preview_tilt_tests;
#[cfg(test)]
mod serve_tests;
#[cfg(test)]
mod ui_tests;

/// 機構部品が保持する要素の径（試験用。カタログの一覧なし）
#[cfg(test)]
pub(crate) fn held_diameters_for_tests(p: &lensbench_project::Project) -> Vec<Option<f64>> {
    (p.mechanics.iter())
        .map(|m| held_diameter(p, m, &[]))
        .collect()
}
