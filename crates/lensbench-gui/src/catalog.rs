//! カタログブラウザ: ガラスとカタログレンズを探し、絞り込み、レンズを組み合わせて系にする。
//!
//! 一覧は serve の `glasses`・`lenses` で取る。組み合わせたレンズはプロジェクトファイル（ブロックで組む系、
//! `"type": "lens"` の `source` に vendor・part）にして `load` で読む。系の中の面を直す編集は
//! 系の編集の上に作る。

use egui::{RichText, Sense, Ui};
use egui_extras::{Column, Size, StripBuilder, TableBuilder};
use lensbench_docedit::elem::prelude::*;
use lensbench_gui_base::colors;
pub(crate) use lensbench_gui_base::parts::{
    FitFilter, FitMode, LensFilter, LensSort, Parts, Range, Sign,
};
use lensbench_gui_kit::theme;
use serde_json::{json, Value};
mod detail;
pub(crate) mod devices;
mod filter;
mod item_ui;
mod map_view;
mod mech_dims;
pub(crate) mod mech_rows;
mod pick;
pub(crate) use pick::pick_from;
mod replace;
mod tables;
use detail::{dim_cell, num_cell, row_detail};
pub(crate) use filter::CATEGORIES;
pub(crate) use map_view::MapView;

use std::borrow::Cow;
use std::sync::Arc;

use filter::range_ui;
pub(crate) use filter::{filter_glasses, filter_lenses};

use crate::draw_egui as de;
use crate::json_view::fmt_num;
use lensbench_gui_base::i18n::{n_, tr, trf};

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct GlassRow {
    pub name: String,
    pub catalog: String,
    pub nd: f64,
    pub vd: f64,
    pub range: Option<[f64; 2]>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct LensRow {
    pub vendor: String,
    pub part: String,
    pub efl: f64,
    pub diameter: f64,
    pub thickness: f64,
    pub glasses: Vec<String>,
    pub error: Option<String>,
    /// 玉の無い鏡（曲率半径・コーニック。0 は平面）
    pub mirror: Option<(f64, f64)>,
    /// ガラスの枚数（貼り合わせは 2 枚以上、鏡は 0）
    pub pieces: usize,
    /// 品の種類
    pub kind: RowKind,
    /// lensbench 形式のカタログの品: カタログのファイル（絶対パス。同じカタログの行で分け合う）
    pub source: Option<Arc<str>>,
    /// 鏡・BS の膜の名前
    pub coat: String,
    /// 品の種類（serve の `category`: lens・mirror・splitter・polarizer・waveplate・window・filter・prism・other）
    pub category: String,
    /// 説明
    pub description: String,
    /// serve の行のうち、一覧の表・絞り込みに要る欄（仕様 `specs`・タグ `tags`・機構部品 `mech` など）
    pub raw: Value,
    /// 行の残りの欄（[`lensbench_engine::REST_KEYS`]）。使うときに読む
    pub rest: Rest,
}

/// 一覧の行の残りの欄（製品ページ・出典・カメラの中身など）。JSON の文のまま持ち、初めて使うときに読む
/// （数万品の欄を全部読むと、一覧を出すのに何秒もかかる）
#[derive(Debug, Clone, Default)]
pub(crate) struct Rest {
    text: Box<str>,
    read: std::sync::OnceLock<Box<Value>>,
}

impl PartialEq for Rest {
    fn eq(&self, o: &Rest) -> bool {
        self.text == o.text
    }
}

impl From<Value> for Rest {
    fn from(v: Value) -> Rest {
        Rest::new(v.to_string())
    }
}

impl Rest {
    fn new(text: String) -> Rest {
        Rest {
            text: text.into(),
            read: Default::default(),
        }
    }
    /// 欄 name の値（覚えない）。文に名前が無い行は読まない（絞り込みが数万行を通して見る。`qe` はカメラだけが持つ）
    fn peek(&self, name: &str) -> Option<Value> {
        if !self.text.contains(&format!("\"{name}\":")) {
            return None;
        }
        self.parse().as_object_mut()?.swap_remove(name)
    }
    /// 読んで覚えずに返す（全部の行を通して見る所用。覚えると一覧の大きさが戻る）
    fn parse(&self) -> Value {
        serde_json::from_str(&self.text).unwrap_or_default()
    }
}

/// 欄（無ければ null）
impl std::ops::Index<&str> for Rest {
    type Output = Value;
    fn index(&self, k: &str) -> &Value {
        &self.read.get_or_init(|| Box::new(self.parse()))[k]
    }
}

/// 仕様の値を短く（範囲は a–b、単位つき）
pub(crate) fn spec_text(name: &str, v: &Value) -> String {
    let unit = lensbench_catalog::spec::spec_unit(name);
    let n = |x: &Value| match x {
        Value::Number(_) => fmt_num(x.as_f64().unwrap_or(f64::NAN)),
        Value::String(t) => t.clone(),
        o => o.to_string(),
    };
    let body = match v {
        Value::Array(a) if a.len() == 2 && a.iter().all(Value::is_number) => {
            format!("{}–{}", n(&a[0]), n(&a[1]))
        }
        Value::Array(a) => a.iter().map(n).collect::<Vec<_>>().join(", "),
        o => n(o),
    };
    if unit.is_empty() || !v.is_number() && !v.is_array() {
        body
    } else {
        format!("{body} {unit}")
    }
}

impl LensRow {
    /// 製品ページ（無ければ空）
    pub(crate) fn url(&self) -> &str {
        self.rest["url"].as_str().unwrap_or_default()
    }
    /// BS の中身（serve の `splitter`: form・size・glass・ratio・ar など）
    pub(crate) fn splitter(&self) -> Option<&Value> {
        Some(&self.rest["splitter"]).filter(|v| v.is_object())
    }
    /// 最初の玉の前・後ろの面の曲率 [1/mm]（カタログに無ければ None）
    fn curv(&self) -> Option<[f64; 2]> {
        match self.rest["curv"].as_array()?.as_slice() {
            [a, b] => Some([a.as_f64()?, b.as_f64()?]),
            _ => None,
        }
    }
    /// serve の行の欄 name（仕様の条件が引く。`rest` の欄はここで読む）
    fn field(&self, name: &str) -> Option<Cow<'_, Value>> {
        if lensbench_engine::REST_KEYS.contains(&name) {
            return self.rest.peek(name).map(Cow::Owned);
        }
        self.raw.get(name).map(Cow::Borrowed)
    }
    /// 仕様の条件に合うか
    fn meets(&self, f: &lensbench_catalog::spec::SpecFilter) -> bool {
        f.matches_by(|k| self.field(k))
    }
    /// 仕様（名前と値）
    /// 未完の品（厚さ・径が足りず、補うまで配置できない）か
    pub(crate) fn is_incomplete(&self) -> bool {
        self.raw["incomplete"] == true
    }
    /// 未完の品の足りない値の名前（thickness・diameter）
    pub(crate) fn missing(&self) -> Vec<String> {
        self.raw["missing"]
            .as_array()
            .map(|a| a.iter().map(s).collect())
            .unwrap_or_default()
    }
    /// 足りない値の表示名（「厚さ・径」）
    pub(crate) fn missing_text(&self) -> String {
        self.missing()
            .iter()
            .map(|m| match m.as_str() {
                "thickness" => tr("Thickness"),
                "diameter" => tr("Dia."),
                x => x,
            })
            .collect::<Vec<_>>()
            .join(tr(", "))
    }
    /// 仕様 names のどれかの出どころが見積り（`<名前>_source` が assumed）か
    pub(crate) fn assumed(&self, names: &[&str]) -> bool {
        names
            .iter()
            .any(|n| self.raw["specs"][format!("{n}_source")] == "assumed")
    }
    /// 置けない理由（誤り・未完の品）
    pub(crate) fn placeable(&self) -> bool {
        self.error.is_none() && !self.is_incomplete() && !self.is_device()
    }
    /// カメラ・光源・ステージの品（ブロックでなく、検出器のセンサ・光源・範囲が引く）か
    pub(crate) fn is_device(&self) -> bool {
        matches!(
            self.kind,
            RowKind::Camera | RowKind::Source | RowKind::Stage
        )
    }
    pub(crate) fn specs(&self) -> Vec<(&str, &Value)> {
        self.raw["specs"]
            .as_object()
            .map(|m| m.iter().map(|(k, v)| (k.as_str(), v)).collect())
            .unwrap_or_default()
    }
    /// 表の「仕様」の列: 種類ごとに要の仕様を先に、ほかは後ろ
    pub(crate) fn spec_summary(&self) -> String {
        let first: &[&str] = match self.category.as_str() {
            "splitter" => &[
                "split_ratio",
                "extinction_ratio",
                "wavelength_nm",
                "coating",
            ],
            "mirror" => &["coating", "reflectance", "wavelength_nm", "flatness"],
            "polarizer" => &["extinction_ratio", "wavelength_nm", "transmittance"],
            "waveplate" => &["retardance", "wavelength_nm", "order"],
            "window" => &["material", "wavelength_nm", "coating", "wedge"],
            "prism" => &["material", "coating", "deviation", "wavelength_nm"],
            "camera" => &[
                "sensor_model",
                "pixel_um",
                "pixels",
                "filter",
                "qe_peak",
                "interface",
            ],
            "source" => &["class", "wavelength_nm", "fwhm_nm", "power_mw", "fiber"],
            _ => &["coating", "wavelength_nm"],
        };
        let specs = self.specs();
        let mut out = devices::spec_limit(&specs);
        for k in first {
            if let Some((_, v)) = specs.iter().find(|(n, _)| n == k) {
                out.push(spec_text(k, v));
            }
        }
        for (k, v) in &specs {
            if !first.contains(k) && !matches!(*k, "diameter" | "thickness" | "efl") {
                out.push(format!("{k} {}", spec_text(k, v)));
            }
        }
        out.join(lensbench_gui_base::i18n::tr(", "))
    }
}

/// カタログの品の種類
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum RowKind {
    #[default]
    Lens,
    Mirror,
    Splitter,
    /// プリズム（直角プリズム・ダハ・コーナーキューブ・ナイフエッジ）
    Prism,
    /// 機構部品（チューブ・ケージ板など）。組合せの「機構部品」に足す
    Mech,
    /// カメラ（検出器のセンサに入れる）
    Camera,
    /// 光源（プロジェクトの光源に足す）
    Source,
    /// ステージ（置かない。プロジェクトの範囲 `ranges` が品を引く）
    Stage,
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

/// serve の `glasses` の結果
pub(crate) fn parse_glasses(v: &Value) -> Vec<GlassRow> {
    v["glasses"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|g| GlassRow {
                    name: s(&g["name"]),
                    catalog: s(&g["catalog"]),
                    nd: f(&g["nd"]),
                    vd: f(&g["vd"]),
                    range: g["range_um"]
                        .as_array()
                        .filter(|r| r.len() == 2)
                        .map(|r| [f(&r[0]), f(&r[1])]),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// serve の `lenses` の結果（行を分けたもの。[`lensbench_engine::split_rows`]）。行の中身は写さずに移す
pub(crate) fn parse_lenses(mut v: Value) -> Vec<LensRow> {
    let files: Vec<Arc<str>> = v["catalogs"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).map(Arc::from).collect())
        .unwrap_or_default();
    let Value::Array(rows) = v["lenses"].take() else {
        return Vec::new();
    };
    rows.into_iter().map(|l| lens_row(l, &files)).collect()
}

/// 分けていない `lenses` の結果から（試験用）
#[cfg(test)]
pub(crate) fn parse_full(v: &Value) -> Vec<LensRow> {
    parse_lenses(lensbench_engine::split_rows(v.clone()))
}

fn lens_row(mut l: Value, files: &[Arc<str>]) -> LensRow {
    let mut take = |k: &str| l.as_object_mut().and_then(|m| m.swap_remove(k));
    let rest = match take("rest") {
        Some(Value::String(t)) => Rest::new(t),
        _ => Rest::default(),
    };
    let source = take("catalog")
        .and_then(|i| i.as_u64())
        .and_then(|i| files.get(i as usize).cloned());
    LensRow {
        vendor: s(&l["vendor"]),
        part: s(&l["part"]),
        efl: f(&l["efl"]),
        diameter: f(&l["diameter"]),
        thickness: f(&l["thickness"]),
        glasses: l["glasses"]
            .as_array()
            .map(|g| g.iter().map(s).collect())
            .unwrap_or_default(),
        error: l["error"].as_str().map(str::to_string),
        pieces: l["pieces"].as_u64().unwrap_or(0) as usize,
        mirror: (l["mirror"] == true && l["radius"].is_number()).then(|| {
            (
                l["radius"].as_f64().unwrap_or(0.0),
                l["conic"].as_f64().unwrap_or(0.0),
            )
        }),
        kind: match l["kind"].as_str() {
            Some("splitter") => RowKind::Splitter,
            Some("mirror") => RowKind::Mirror,
            Some("prism") => RowKind::Prism,
            Some("mech") => RowKind::Mech,
            Some("camera") => RowKind::Camera,
            Some("source") => RowKind::Source,
            Some("stage") => RowKind::Stage,
            _ if l["mirror"] == true && l["radius"].is_number() => RowKind::Mirror,
            _ => RowKind::Lens,
        },
        source,
        coat: s(&l["coat"]),
        category: l["category"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| lensbench_catalog::spec::row_category(&l).to_string()),
        description: s(&l["description"]),
        raw: l,
        rest,
    }
}

/// 保持径 `hold`（挟むホルダーは上限 `max`）の機構部品に、径 `d` の素子が入るか（[`lensbench_catalog::spec::fits_row`] と同じ幅）
fn fits_hold(hold: f64, max: f64, d: f64) -> bool {
    lensbench_catalog::spec::fits_range(hold, max, d)
}

/// 挟むホルダー（径を選ばず上下から挟む）の入る径の上限。径の決まった部品は 0
fn hold_max(r: &LensRow) -> f64 {
    r.raw["mech"]["holds"]["max_diameter"]
        .as_f64()
        .filter(|m| hold_diameter(r).is_some_and(|h| *m > h))
        .unwrap_or(0.0)
}

/// 機構部品の保持径
fn hold_diameter(r: &LensRow) -> Option<f64> {
    (r.kind == RowKind::Mech)
        .then(|| r.raw["mech"]["holds"]["diameter"].as_f64())
        .flatten()
        .filter(|h| *h > 0.0)
}

/// 一覧にある品の種類（種類の選択肢。[`Browser::lens_meta`] で一覧が変わったときだけ作る）
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct KindChoices {
    /// 光学素子の種類・機構部品の種類（[`CATEGORIES`] の順）
    pub optics: Vec<&'static str>,
    pub mech: Vec<&'static str>,
    /// 機構部品があるか
    pub has_mech: bool,
}

impl KindChoices {
    fn of(rows: &[LensRow]) -> Self {
        let kinds = |mech: bool| {
            CATEGORIES
                .iter()
                .map(|(k, _)| *k)
                .filter(|k| {
                    rows.iter()
                        .any(|l| l.category == *k && (l.kind == RowKind::Mech) == mech)
                })
                .collect()
        };
        KindChoices {
            optics: kinds(false),
            mech: kinds(true),
            has_mech: rows.iter().any(|l| l.kind == RowKind::Mech),
        }
    }
}

/// 仕様の条件を読む（読めない条件は誤りの文に）
pub(crate) fn parse_spec_filters(
    q: &str,
) -> Result<Vec<lensbench_catalog::spec::SpecFilter>, String> {
    q.split_whitespace()
        .map(lensbench_catalog::spec::SpecFilter::parse)
        .collect()
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct GlassFilter {
    pub text: String,
    pub catalog: String,
    pub nd: Range,
    pub vd: Range,
}

use crate::combo::Block;
pub(crate) use crate::combo_doc::ComboDoc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Tab {
    #[default]
    Lenses,
    Glasses,
}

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
    pub edits: Vec<crate::combo_doc::CatEdit>,
    pub tab: Tab,
    pub glasses: Vec<GlassRow>,
    pub lenses: Vec<LensRow>,
    pub glass_q: GlassFilter,
    /// 部品の絞り込み・並べ方・選んだ品・好み（egui に依らない）
    pub parts: Parts,
    pub glass_sel: Option<usize>,
    /// 一覧の表のキー操作（↑↓・PageUp/PageDown・Home/End で選ぶ）
    pub lens_nav: lensbench_gui_kit::widgets::pick_rows::PickRows,
    pub glass_nav: lensbench_gui_kit::widgets::pick_rows::PickRows,

    /// ガラスマップの見えている範囲
    pub glass_view: MapView,
    /// 一覧を一度でも読んだか
    pub loaded: bool,
    /// 読み込み中の一覧（頼んで返事を待っている。0 件と見分ける）
    pub lenses_pending: bool,
    pub glasses_pending: bool,
    /// 最後に受け取った品の一覧を行にした時間 [ms]
    pub rows_ms: f64,
    /// 選んだ玉の断面（行の番号と serve の layout）
    pub preview: Option<(usize, crate::combo::LayoutData)>,
    /// 補う窓で開く未完の品（足そうとした行）
    pub fill_req: Option<LensRow>,
    /// 品の STEP の取得（選んだ品の 1 件だけ）
    pub cad: crate::cad_fetch::CadFetcher,
    /// 一覧の絞り込み・並べ替えの結果（条件と一覧が変わったときだけ作り直す）。
    /// 何万件のカタログで毎フレーム作り直すと 1 フレームが遅くなり、egui がポインタの動きを
    /// 見落としてツールチップが出なくなる（クリックの後、動いた時刻が更新されない）
    pub cache: ListCache,
    /// 一覧の側で起きた GUI への頼み（差し替えの知らせなど。[`Browser::ui`] が返す）
    pub pending: Option<Action>,
    /// 一覧のカメラ・光源の品（検出器のセンサ・光源の欄が選ぶ。[`devices::share`]）
    pub devices: Arc<devices::Devices>,
}

/// 一覧の版（入れ替えた回数、件数）
type ListKey = (u64, usize);
/// 条件・並べ方と、その結果の行の番号
type LensIdx = (ListKey, LensFilter, LensSort, bool, Arc<[usize]>);

/// [`Browser`] の一覧から作るもの。`gen` は一覧を入れ替えた回数（[`Browser::set_lenses`]）。
/// 毎フレーム渡すので中身は Arc（複製しない）
#[derive(Default)]
pub(crate) struct ListCache {
    lens_gen: u64,
    glass_gen: u64,
    /// メーカー・品の種類の選択肢
    lens_meta: Option<(ListKey, Arc<[String]>, Arc<KindChoices>)>,
    lens_idx: Option<LensIdx>,
    /// 選んだ行と対応する品（素子なら入る機構部品、機構部品なら入る素子。行の番号）
    lens_fit: Option<(ListKey, usize, Arc<[usize]>)>,
    glass_meta: Option<(ListKey, Arc<[String]>)>,
    glass_idx: Option<(ListKey, GlassFilter, Arc<[usize]>)>,
    /// 選んだ行の写し（毎フレーム LensRow を複製しない）
    lens_picked: Option<(ListKey, usize, Arc<LensRow>)>,
}

/// カタログレンズの一覧の列
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LensCol {
    Vendor,
    Part,
    Efl,
    Diameter,
    Thickness,
    Glass,
    Spec,
}

impl LensCol {
    pub(crate) const ALL: [LensCol; 7] = [
        LensCol::Vendor,
        LensCol::Part,
        LensCol::Efl,
        LensCol::Diameter,
        LensCol::Thickness,
        LensCol::Glass,
        LensCol::Spec,
    ];

    /// 設定に書く名前
    pub(crate) fn key(self) -> &'static str {
        match self {
            LensCol::Vendor => "vendor",
            LensCol::Part => "part",
            LensCol::Efl => "efl",
            LensCol::Diameter => "diameter",
            LensCol::Thickness => "thickness",
            LensCol::Glass => "glass",
            LensCol::Spec => "spec",
        }
    }

    fn label(self) -> &'static str {
        match self {
            LensCol::Vendor => tr("Vendor"),
            LensCol::Part => tr("Part"),
            LensCol::Efl => tr("Focal length"),
            LensCol::Diameter => tr("Dia."),
            LensCol::Thickness => tr("Thickness"),
            LensCol::Glass => tr("Glass"),
            LensCol::Spec => tr("Specs"),
        }
    }

    fn sort(self) -> Option<LensSort> {
        match self {
            LensCol::Vendor => Some(LensSort::Vendor),
            LensCol::Part => Some(LensSort::Part),
            LensCol::Efl => Some(LensSort::Efl),
            LensCol::Diameter => Some(LensSort::Diameter),
            LensCol::Thickness => Some(LensSort::Thickness),
            LensCol::Glass | LensCol::Spec => None,
        }
    }

    /// 列の幅（初め・最小）
    fn column(self) -> Column {
        let c = match self {
            LensCol::Vendor => Column::initial(110.0),
            LensCol::Part => Column::initial(120.0),
            LensCol::Efl => Column::initial(70.0),
            LensCol::Diameter | LensCol::Thickness => Column::initial(60.0),
            LensCol::Glass => Column::initial(130.0),
            LensCol::Spec => Column::initial(220.0),
        };
        c.at_least(36.0).clip(true)
    }
}

/// 一覧に出す列（型番は必ず出す）
pub(crate) fn shown_cols(hide: &[String]) -> Vec<LensCol> {
    LensCol::ALL
        .into_iter()
        .filter(|c| *c == LensCol::Part || !hide.iter().any(|h| h == c.key()))
        .collect()
}

/// プレビューで向きを変える負の単レンズか（貼り合わせ・多枚玉は無限共役を前側に想定した設計が多いので今の向き）
fn negative_singlet(r: &LensRow) -> bool {
    r.kind == RowKind::Lens
        && r.mirror.is_none()
        && r.pieces == 1
        && r.efl.is_finite()
        && r.efl < -1e-3
}

/// 負の単レンズの断面: 玉を反転するか（曲率の強い面＝無限共役の側を後ろへ）と、前側焦点の位置（前の面の頂点から後ろへ [mm]）。
/// ガラスの屈折率は分からないので 1.55 とみた厚肉の近軸の式（向きの分かる図にするだけ）。曲率が無ければ主点を玉の中ほどとみる
fn negative_preview_focus(efl: f64, t: f64, curv: Option<[f64; 2]>) -> (bool, f64) {
    let Some([c1, c2]) = curv else {
        return (false, efl.abs() + 0.5 * t);
    };
    // 前の面の方が強く曲がっていれば反転（反転すると面の順と曲率の符号が入れ替わる）
    let reversed = c1.abs() > c2.abs() + 1e-9;
    let c_back = if reversed { -c1 } else { c2 };
    let n = 1.55;
    let phi = 1.0 / efl;
    let phi2 = (1.0 - n) * c_back;
    // 前側焦点: 頂点から z_F = -(1 - (t/n)·φ2)/φ（φ < 0 なので後ろ）
    let z = -(1.0 - t / n * phi2) / phi;
    (
        reversed,
        if z.is_finite() && z > 0.0 {
            z
        } else {
            efl.abs() + 0.5 * t
        },
    )
}

/// カタログの玉 1 枚の断面を見るためのプロジェクト（玉の径の 6 割の平行光、像面は焦点距離の所）
pub(crate) fn preview_project(r: &LensRow) -> serde_json::Value {
    // 機構部品: 絞りの後に部品を置き、外径の 45 % の平行光を通す
    if r.kind == RowKind::Mech {
        // diameter は外径。光束は外径の 45 %（内径を少しはみ出すと切れて見える）
        let outer = if r.diameter.is_finite() && r.diameter > 0.0 {
            r.diameter
        } else {
            10.0
        };
        let len = if r.thickness.is_finite() {
            r.thickness.max(1.0)
        } else {
            10.0
        };
        let mut v = json!({
            "name": format!("{} {}", r.vendor, r.part),
            "wavelengths": [{"um": 0.5876}],
            "aperture": {"type": "epd", "value": outer * 0.45},
            "fields": {"type": "angle", "points": [[0, 0]]},
            "blocks": [{"type": "stop"}, {"type": "air", "t": len + 10.0}],
        });
        if let Some(src) = &r.source {
            v["mechanics"] = json!([{ "source": {"user": {"path": **src, "item": r.part}}, "offset": [0, 0, 5] }]);
        }
        return v;
    }
    let (mut p, ..) = pick_from(r);
    let mut air = if r.efl.is_finite() && r.efl.abs() > 1e-3 {
        r.efl.abs()
    } else {
        20.0
    };
    if negative_singlet(r) {
        // 負の単レンズ: 無限共役の側（曲率の強い面）を後ろに向け、絞りは前。前側焦点（玉の後ろ）へ集まる光を
        // 入れて（物体は負の距離）、平行光で出す
        let f = r.efl.abs();
        let t = if r.thickness.is_finite() {
            r.thickness.max(0.0)
        } else {
            0.0
        };
        let (reversed, z) = negative_preview_focus(r.efl, t, r.curv());
        p.set_reversed(reversed != p.reversed());
        let stop_gap = 2.0;
        return one_elem_doc(r, &p, stop_gap, f, Some(-(stop_gap + z)));
    }
    // 傾けた素子（45° の鏡など）は光軸方向にも広がるので、絞りを素子の手前の端より前に置き、
    // 像面も素子の端より外に置く（絞りが素子に重なり、光線が絞りより前で折れて見えるのを避ける）
    // 平板・理想面の BS は分ける面が傾いている（既定 45°）。表の面がブロックの始まりにあり、径の分だけ前後へ広がる
    let plate = r.splitter().and_then(|s| s["form"].as_str());
    let a = if p.kind() == crate::combo::ElemKind::Splitter && plate.is_some_and(detail::tilted) {
        p.split_angle()
    } else {
        [0, 1].map(|i| p.base_place().tilt[i])
    };
    let tilt = a[0].abs().max(a[1].abs()).min(89.0).to_radians();
    let half = match p.drawn_semi() {
        s if s.is_finite() && s > 0.0 => s,
        _ if r.diameter.is_finite() => r.diameter / 2.0,
        _ => 0.0,
    };
    let stop_gap = 2.0 + half * tilt.sin();
    if tilt > 0.0 {
        air = air.max(half * tilt.cos() + 10.0);
    }
    one_elem_doc(r, &p, stop_gap, air, None)
}

/// 要素 p を 1 つ置く文書（新しい文書の系の値で、入射瞳径は玉の径の 6 割。前の絞りから stop_gap、要素の後の空気は
/// air、物体距離は obj）
fn one_elem_doc(r: &LensRow, p: &Block, stop_gap: f64, air: f64, obj: Option<f64>) -> Value {
    use lensbench_project::Block;
    let mut q = lensbench_docedit::doc_open::empty();
    q.name = format!("{} {}", r.vendor, r.part);
    let d = (r.diameter * 0.6).max(0.5);
    q.aperture.value = d;
    q.object_distance = obj;
    let id = lensbench_docedit::fig_edit::new_id(&q, p);
    let air_block = |t| Block::Air {
        id: String::new(),
        t,
        medium: None,
    };
    q.blocks = vec![
        Block::Stop {
            id: String::new(),
            semi: d / 2.0,
            aperture: None,
            scatter: None,
            reflectance: None,
            place: Default::default(),
            faces: Default::default(),
        },
        air_block(stop_gap),
        p.out_block(&id),
        air_block(air),
    ];
    serde_json::to_value(q).unwrap_or_default()
}

/// 機構部品の置く要素・保持する要素の id が今の要素に無いか（空は面 1・保持なしで、無いとは言わない）
fn stale_id(id: &str, ids: &[String]) -> bool {
    !id.is_empty() && !ids.iter().any(|x| x == id)
}

/// 一覧の 1 マス
fn lens_cell(ui: &mut Ui, c: LensCol, r: &LensRow) {
    // 切れた文字はマウスを載せると全体が出る（egui の Label が切ったときに出す）
    let text = |ui: &mut Ui, t: &str| {
        ui.label(t);
    };
    match c {
        LensCol::Vendor => text(ui, &r.vendor),
        LensCol::Part => text(ui, &r.part),
        LensCol::Efl => num_cell(ui, r.efl),
        LensCol::Diameter => dim_cell(ui, r.diameter, r.assumed(&["diameter", "clear_aperture"])),
        LensCol::Thickness => dim_cell(ui, r.thickness, r.assumed(&["thickness"])),
        LensCol::Glass => {
            if let Some(e) = &r.error {
                ui.colored_label(theme::error(ui.visuals()), lensbench_core::i18n::tr(e))
                    .on_hover_text(e);
            } else if r.is_incomplete() {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    trf("⚠ Incomplete ({})", &[&r.missing_text()]),
                )
                .on_hover_text(tr("Double-click to complete it from the product page"));
            } else if r.kind == RowKind::Splitter {
                text(ui, &format!("BS {}", r.glasses.join(" / ")));
            } else if r.mirror.is_some() {
                ui.label(tr("Mirror"));
            } else {
                let k = CATEGORIES
                    .iter()
                    .find(|(c, _)| *c == r.category && !matches!(*c, "lens"));
                let t = match k {
                    Some((_, n)) if r.glasses.is_empty() => tr(n).to_string(),
                    Some((_, n)) => format!("{} {}", tr(n), r.glasses.join(" / ")),
                    None => r.glasses.join(" / "),
                };
                text(ui, &t);
            }
        }
        LensCol::Spec => {
            let t = r.spec_summary();
            if !t.is_empty() {
                ui.label(&t).on_hover_ui(|ui| {
                    ui.strong(format!("{} {}", r.vendor, r.part));
                    item_ui::spec_table(ui, r);
                });
            }
        }
    }
}

impl Browser {
    /// カタログレンズの一覧を入れ替える（絞り込みの結果を作り直させる）
    /// 一覧を入れ替える。選んでいた品は (メーカー, 型番) で探し直す（無ければ外す）
    pub(crate) fn set_lenses(&mut self, v: Vec<LensRow>) {
        let key = self
            .parts
            .sel
            .and_then(|i| self.lenses.get(i))
            .map(|r| (r.vendor.clone(), r.part.clone()));
        self.parts.sel =
            key.and_then(|(vd, pt)| v.iter().position(|r| r.vendor == vd && r.part == pt));
        self.devices = Arc::new(devices::Devices::of(&v, true));
        self.lenses = v;
        self.cache.lens_gen += 1;
    }

    /// ガラスの一覧を入れ替える
    /// 一覧を入れ替える。選んでいたガラスは (カタログ, 名前) で探し直す
    pub(crate) fn set_glasses(&mut self, v: Vec<GlassRow>) {
        let key = self
            .glass_sel
            .and_then(|i| self.glasses.get(i))
            .map(|g| (g.catalog.clone(), g.name.clone()));
        self.glass_sel =
            key.and_then(|(c, n)| v.iter().position(|g| g.catalog == c && g.name == n));
        self.glasses = v;
        self.cache.glass_gen += 1;
    }

    /// 選んだ行（一覧か選択が変わったときだけ写す）
    fn lens_picked(&mut self) -> Option<Arc<LensRow>> {
        let i = self.parts.sel?;
        let key = self.lens_key();
        if let Some((k, j, r)) = &self.cache.lens_picked {
            if *k == key && *j == i {
                return Some(r.clone());
            }
        }
        let r = Arc::new(self.lenses.get(i)?.clone());
        self.cache.lens_picked = Some((key, i, r.clone()));
        Some(r)
    }

    fn lens_key(&self) -> ListKey {
        (self.cache.lens_gen, self.lenses.len())
    }

    fn glass_key(&self) -> ListKey {
        (self.cache.glass_gen, self.glasses.len())
    }

    /// メーカーと、一覧にある品の種類（選択肢）
    fn lens_meta(&mut self) -> (Arc<[String]>, Arc<KindChoices>) {
        let key = self.lens_key();
        if self.cache.lens_meta.as_ref().is_none_or(|c| c.0 != key) {
            let mut vendors: Vec<String> = self.lenses.iter().map(|l| l.vendor.clone()).collect();
            vendors.sort();
            vendors.dedup();
            self.cache.lens_meta =
                Some((key, vendors.into(), Arc::new(KindChoices::of(&self.lenses))));
        }
        let c = self.cache.lens_meta.as_ref().unwrap();
        (c.1.clone(), c.2.clone())
    }

    /// 絞り込んで並べた行の番号
    fn lens_idx(&mut self) -> Arc<[usize]> {
        let key = self.lens_key();
        let hit = self.cache.lens_idx.as_ref().is_some_and(|c| {
            c.0 == key
                && c.1 == self.parts.filter
                && c.2 == self.parts.sort
                && c.3 == self.parts.desc
        });
        if !hit {
            let idx = filter_lenses(
                &self.lenses,
                &self.parts.filter,
                self.parts.sort,
                self.parts.desc,
            );
            self.cache.lens_idx = Some((
                key,
                self.parts.filter.clone(),
                self.parts.sort,
                self.parts.desc,
                idx.into(),
            ));
        }
        self.cache.lens_idx.as_ref().unwrap().4.clone()
    }

    /// 行 `sel`（品 `r`）と対応する品の行: 機構部品なら保持径に入る素子、素子ならその径が入る機構部品
    fn lens_fit(&mut self, sel: usize, r: &LensRow) -> Arc<[usize]> {
        let key = self.lens_key();
        if self
            .cache
            .lens_fit
            .as_ref()
            .is_none_or(|c| c.0 != key || c.1 != sel)
        {
            let rows = &self.lenses;
            let fit = if r.kind == RowKind::Mech {
                let max = hold_max(r);
                match hold_diameter(r) {
                    Some(h) => (0..rows.len())
                        .filter(|&i| {
                            let l = &rows[i];
                            l.kind != RowKind::Mech
                                && l.diameter.is_finite()
                                && fits_hold(h, max, l.diameter)
                        })
                        .collect(),
                    None => Vec::new(),
                }
            } else {
                (0..rows.len())
                    .filter(|&i| {
                        let m = &rows[i];
                        m.kind == RowKind::Mech
                            && lensbench_catalog::spec::fits_row(&m.raw, r.diameter)
                    })
                    .collect()
            };
            self.cache.lens_fit = Some((key, sel, fit.into()));
        }
        self.cache.lens_fit.as_ref().unwrap().2.clone()
    }

    fn glass_cats(&mut self) -> Arc<[String]> {
        let key = self.glass_key();
        if self.cache.glass_meta.as_ref().is_none_or(|c| c.0 != key) {
            let mut cats: Vec<String> = self.glasses.iter().map(|g| g.catalog.clone()).collect();
            cats.sort();
            cats.dedup();
            self.cache.glass_meta = Some((key, cats.into()));
        }
        self.cache.glass_meta.as_ref().unwrap().1.clone()
    }

    fn glass_idx(&mut self) -> Arc<[usize]> {
        let key = self.glass_key();
        let hit = self
            .cache
            .glass_idx
            .as_ref()
            .is_some_and(|c| c.0 == key && c.1 == self.glass_q);
        if !hit {
            let idx = filter_glasses(&self.glasses, &self.glass_q);
            self.cache.glass_idx = Some((key, self.glass_q.clone(), idx.into()));
        }
        self.cache.glass_idx.as_ref().unwrap().2.clone()
    }

    pub(crate) fn ui(
        &mut self,
        ui: &mut Ui,
        doc: &ComboDoc,
        n_glass_dirs: usize,
        n_lens_dirs: usize,
    ) -> Option<Action> {
        let mut act = None;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.tab, Tab::Lenses, tr("Parts"));
            ui.selectable_value(&mut self.tab, Tab::Glasses, tr("Glasses"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                act = self.more_menu(ui, (n_glass_dirs, n_lens_dirs));
            });
        });
        match self.tab {
            Tab::Lenses => act = act.or(self.parts_ui(ui, doc, n_lens_dirs)),
            Tab::Glasses => {
                if self.glasses_pending {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr("Loading glass catalogs"));
                    });
                } else if n_glass_dirs == 0 && self.glasses.is_empty() {
                    ui.label(tr("Add glass catalog (.AGF) folders with \"Catalog folders…\" in the \"…\" menu (LENSBENCH_GLASSCAT is also used)."));
                }
                self.glass_ui(ui);
            }
        }
        act
    }

    fn glass_ui(&mut self, ui: &mut Ui) {
        let cats = self.glass_cats();
        let q = &mut self.glass_q;
        ui.horizontal_wrapped(|ui| {
            let lbl = ui.label(tr("Search"));
            ui.add(
                egui::TextEdit::singleline(&mut q.text)
                    .hint_text(tr("Glass name"))
                    .desired_width(140.0),
            )
            .labelled_by(lbl.id);
            egui::ComboBox::from_id_salt("glass_cat")
                .selected_text(if q.catalog.is_empty() {
                    tr("All catalogs")
                } else {
                    &q.catalog
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut q.catalog, String::new(), tr("All catalogs"));
                    for v in cats.iter() {
                        ui.selectable_value(&mut q.catalog, v.clone(), v);
                    }
                })
                .response
                .accessible_name(tr("Glass catalog"));
        });
        ui.horizontal_wrapped(|ui| {
            range_ui(ui, "nd", &mut q.nd, (1.5, 1.8));
            ui.separator();
            range_ui(ui, "νd", &mut q.vd, (30.0, 60.0));
        });
        let idx = self.glass_idx();
        let picked = self.glass_sel.and_then(|i| self.glasses.get(i));
        // 1 行に収め、長ければ横にスクロール（右の組合せ・図に重ならない）
        egui::ScrollArea::horizontal()
            .id_salt("glass_detail")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(24.0);
                    ui.label(trf("{} / {} glasses", &[&idx.len(), &self.glasses.len()]));
                    ui.separator();
                    let Some(g) = picked else {
                        ui.weak(tr(
                            "nd and νd come from the dispersion formula at the catalog temperature. Click a row or a point on the map to select",
                        ));
                        return;
                    };
                    ui.label(RichText::new(format!("{} ({})", g.name, g.catalog)).strong());
                    ui.label(format!(
                        "nd {}, νd {}{}",
                        fmt_num((g.nd * 1e5).round() / 1e5),
                        fmt_num((g.vd * 1e2).round() / 1e2),
                        g.range
                            .map(|r| trf(", wavelength {}–{} µm", &[&fmt_num(r[0]), &fmt_num(r[1])]))
                            .unwrap_or_default()
                    ));
                    if ui.button(tr("Copy name")).clicked() {
                        ui.ctx().copy_text(g.name.clone());
                    }
                });
            });
        ui.separator();
        // 左に表、右にガラスマップ（狭ければ下に）
        let w = ui.available_width();
        let wide = w >= 640.0;
        // 一覧の最低の高さは、低い区画ではパネルの高さの 6 割まで（下の硝材マップがパネルの外へ押し出されない）
        let low = (0.6 * ui.available_height()).max(0.0);
        let builder = StripBuilder::new(ui).size(Size::remainder().at_least(160f32.min(low)));
        let builder = if wide {
            builder.size(Size::exact((w * 0.4).clamp(240.0, 420.0)))
        } else {
            builder.size(Size::relative(0.45))
        };
        let mut cells = |mut strip: egui_extras::Strip| {
            strip.cell(|ui| self.glass_table(ui, &idx));
            strip.cell(|ui| {
                if let Some(i) = glass_map(
                    ui,
                    &mut self.glass_view,
                    &self.glasses,
                    &idx,
                    self.glass_sel,
                ) {
                    self.glass_sel = Some(i);
                }
            });
        };
        if wide {
            builder.horizontal(&mut cells);
        } else {
            builder.vertical(cells);
        }
    }
}

/// ガラスマップ（横 νd（右ほど小さい）、縦 nd）。クリックした点に一番近いガラスを返す。
/// ホイールで拡大・縮小、ドラッグで移動、ダブルクリック・Home で全体表示
fn glass_map(
    ui: &mut Ui,
    view: &mut MapView,
    rows: &[GlassRow],
    idx: &[usize],
    sel: Option<usize>,
) -> Option<usize> {
    let size = egui::vec2(
        ui.available_width(),
        ui.available_width().min(ui.available_height()) * 0.8,
    );
    let (resp, painter) = ui.allocate_painter(size, Sense::click_and_drag());
    lensbench_gui_kit::widgets::name_figure(&resp, || trf("Glass map ({} glasses)", &[&idx.len()]));
    let rect = lensbench_draw::glass_map::plot_rect(de::rect2(resp.rect));
    // 操作（描く前に範囲を決める）。操作はほかの図と同じ（widgets::pan_zoom）。左ドラッグでも移動する
    map_view::navigate(view, ui, &resp, de::rect(rect));
    let vis = ui.visuals();
    painter.rect_filled(resp.rect, 2.0, vis.extreme_bg_color);
    let style = lensbench_draw::glass_map::Style {
        axis: de::rgba(vis.weak_text_color()),
        dot: de::rgba(vis.selection.bg_fill),
        highlight: colors::highlight(vis.dark_mode),
    };
    de::paint2(
        &painter,
        view.axes(rect, style.axis, tr("Double-click for full view")),
    );
    let pts = || idx.iter().map(|&i| (rows[i].vd, rows[i].nd));
    let sel = sel.and_then(|i| rows.get(i)).map(|g| (g.vd, g.nd));
    // 点は軸の内側だけに描く
    de::paint2(
        &painter.with_clip_rect(de::rect(rect.expand(3.0))),
        view.points(rect, pts(), sel, style),
    );
    lensbench_gui_kit::widgets::paint_zoom_tools(ui, &resp);
    let near = |p: egui::Pos2| view.near(rect, pts(), de::v(p)).map(|k| idx[k]);
    if let Some(p) = resp.hover_pos() {
        if !resp.dragged() {
            if let Some(i) = near(p) {
                let g = &rows[i];
                resp.clone().on_hover_text(format!(
                    "{} ({})\nnd {:.5}, νd {:.2}",
                    g.name, g.catalog, g.nd, g.vd
                ));
            }
        }
    }
    if resp.clicked() {
        return resp.interact_pointer_pos().and_then(near);
    }
    None
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod preview_tilt_tests;
#[cfg(test)]
mod sel_tests;
#[cfg(test)]
mod serve_tests;
#[cfg(test)]
mod ui_tests;

/// 機構部品が保持する要素の径（試験用。カタログの一覧なし）
#[cfg(test)]
pub(crate) fn held_diameters_for_tests(p: &lensbench_project::Project) -> Vec<Option<f64>> {
    (p.mechanics.iter())
        .map(|m| mech_rows::held_diameter(p, m, &[]))
        .collect()
}
