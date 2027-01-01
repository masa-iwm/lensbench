//! 品とガラスの一覧の行（serve の `lenses`・`glasses` の答えを読んだもの）

use std::borrow::Cow;
use std::sync::Arc;

use lensbench_catalog::spec::{SpecFilter, REST_KEYS};
use lensbench_core::text::fmt_num;
use lensbench_gui_base::i18n::{tr, trf};
use serde_json::Value;

use super::cols::list_num;
use crate::lens_data::GlassChoice;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct GlassRow {
    pub name: String,
    pub catalog: String,
    pub nd: f64,
    pub vd: f64,
    /// ΔPgF（カタログに値が無ければ 0）
    pub dpgf: f64,
    pub range: Option<[f64; 2]>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LensRow {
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
    /// 非球面の面がある（円錐係数だけの面も）
    pub aspheric: bool,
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
    /// 行の残りの欄（[`REST_KEYS`]）。使うときに読む
    pub rest: Rest,
}

/// 一覧の行の残りの欄（製品ページ・出典・カメラの中身など）。JSON の文のまま持ち、初めて使うときに読む
/// （数万品の欄を全部読むと、一覧を出すのに何秒もかかる）
#[derive(Debug, Clone, Default)]
pub struct Rest {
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
    pub fn new(text: String) -> Rest {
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
    pub(super) fn parse(&self) -> Value {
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
pub fn spec_text(name: &str, v: &Value) -> String {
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
    pub fn url(&self) -> &str {
        self.rest["url"].as_str().unwrap_or_default()
    }
    /// BS の中身（serve の `splitter`: form・size・glass・ratio・ar など）
    pub fn splitter(&self) -> Option<&Value> {
        Some(&self.rest["splitter"]).filter(|v| v.is_object())
    }
    /// 最初の玉の前・後ろの面の曲率 [1/mm]（カタログに無ければ None）
    pub(super) fn curv(&self) -> Option<[f64; 2]> {
        match self.rest["curv"].as_array()?.as_slice() {
            [a, b] => Some([a.as_f64()?, b.as_f64()?]),
            _ => None,
        }
    }
    /// serve の行の欄 name（仕様の条件が引く。`rest` の欄はここで読む）
    fn field(&self, name: &str) -> Option<Cow<'_, Value>> {
        if REST_KEYS.contains(&name) {
            return self.rest.peek(name).map(Cow::Owned);
        }
        self.raw.get(name).map(Cow::Borrowed)
    }
    /// 仕様の条件に合うか
    pub(super) fn meets(&self, f: &SpecFilter) -> bool {
        f.matches_by(|k| self.field(k))
    }
    /// 未完の品（厚さ・径が足りず、補うまで配置できない）か
    pub fn is_incomplete(&self) -> bool {
        self.raw["incomplete"] == true
    }
    /// 未完の品の足りない値の名前（thickness・diameter）
    pub fn missing(&self) -> Vec<String> {
        self.raw["missing"]
            .as_array()
            .map(|a| a.iter().map(s).collect())
            .unwrap_or_default()
    }
    /// 足りない値の表示名（「厚さ・径」）
    pub fn missing_text(&self) -> String {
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
    pub fn assumed(&self, names: &[&str]) -> bool {
        names
            .iter()
            .any(|n| self.raw["specs"][format!("{n}_source")] == "assumed")
    }
    /// 文書に置けるか（誤りの品・未完の品・ブロックでない品は置けない）
    pub fn placeable(&self) -> bool {
        self.error.is_none() && !self.is_incomplete() && !self.is_device()
    }
    /// カメラ・光源・ステージの品（ブロックでなく、検出器のセンサ・光源・範囲が引く）か
    pub fn is_device(&self) -> bool {
        matches!(
            self.kind,
            RowKind::Camera | RowKind::Source | RowKind::Stage
        )
    }
    /// 仕様（名前と値）
    pub fn specs(&self) -> Vec<(&str, &Value)> {
        self.raw["specs"]
            .as_object()
            .map(|m| m.iter().map(|(k, v)| (k.as_str(), v)).collect())
            .unwrap_or_default()
    }
    /// 表の「仕様」の列: 種類ごとに要の仕様を先に、ほかは後ろ
    pub fn spec_summary(&self) -> String {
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
        let mut out = super::devices::spec_limit(&specs);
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
        out.join(tr(", "))
    }
}

/// カタログの品の種類
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RowKind {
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

pub(super) fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

impl GlassRow {
    /// カタログを付けた名前（`名前@カタログ`）
    pub fn full(&self) -> String {
        lensbench_core::glass::qualified(&self.name, &self.catalog)
    }

    /// 名前とカタログ
    pub fn title(&self) -> String {
        format!("{} ({})", self.name, self.catalog)
    }

    /// nd・νd と使える波長（1 行）
    pub fn values(&self) -> String {
        format!(
            "nd {}, νd {}{}",
            num_or_dash(self.nd, |x| fmt_num((x * 1e5).round() / 1e5)),
            num_or_dash(self.vd, |x| fmt_num((x * 1e2).round() / 1e2)),
            self.range
                .map(|r| trf(", wavelength {}–{} µm", &[&fmt_num(r[0]), &fmt_num(r[1])]))
                .unwrap_or_default()
        )
    }

    /// 一覧の nd・νd・使える波長のマス
    pub fn cells(&self) -> [String; 3] {
        [
            list_num((self.nd * 1e5).round() / 1e5),
            list_num((self.vd * 1e2).round() / 1e2),
            self.range
                .map(|r| format!("{}–{}", fmt_num(r[0]), fmt_num(r[1])))
                .unwrap_or_default(),
        ]
    }

    /// ガラスの欄の候補
    pub fn choice(&self) -> GlassChoice {
        GlassChoice {
            name: self.name.clone(),
            desc: format!(
                "{}  nd {}  νd {}",
                self.catalog,
                num_or_dash(self.nd, |x| format!("{x:.5}")),
                num_or_dash(self.vd, |x| format!("{x:.2}")),
            ),
            catalog: self.catalog.clone(),
            nums: [self.nd, self.vd, self.dpgf],
        }
    }
}

/// 計算できない値（d 線が使える波長の外で、分散式が解けないガラスなど）は「—」
fn num_or_dash(x: f64, text: impl Fn(f64) -> String) -> String {
    if x.is_finite() {
        text(x)
    } else {
        "—".into()
    }
}

/// serve の `glasses` の結果
pub fn parse_glasses(v: &Value) -> Vec<GlassRow> {
    v["glasses"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|g| GlassRow {
                    name: s(&g["name"]),
                    catalog: s(&g["catalog"]),
                    nd: f(&g["nd"]),
                    vd: f(&g["vd"]),
                    dpgf: g["dpgf"].as_f64().unwrap_or(0.0),
                    range: g["range_um"]
                        .as_array()
                        .filter(|r| r.len() == 2)
                        .map(|r| [f(&r[0]), f(&r[1])]),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// serve の `lenses` の結果（行を分けたもの、engine の `split_rows`）。行の中身は写さずに移す
pub fn parse_lenses(mut v: Value) -> Vec<LensRow> {
    let files: Vec<Arc<str>> = v["catalogs"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).map(Arc::from).collect())
        .unwrap_or_default();
    let Value::Array(rows) = v["lenses"].take() else {
        return Vec::new();
    };
    // 何万行もあるので並列に（画面のスレッドで呼ばれる）
    let mut rows: Vec<(Value, Option<LensRow>)> = rows.into_iter().map(|l| (l, None)).collect();
    lensbench_core::par::for_each_chunk_mut(&mut rows, 256, |_, part| {
        for (l, row) in part {
            *row = Some(lens_row(l.take(), &files));
        }
    });
    rows.into_iter().filter_map(|(_, row)| row).collect()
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
        aspheric: l["aspheric"] == true,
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
pub(super) fn fits_hold(hold: f64, max: f64, d: f64) -> bool {
    lensbench_catalog::spec::fits_range(hold, max, d)
}

/// 挟むホルダー（径を選ばず上下から挟む）の入る径の上限。径の決まった部品は 0
pub(super) fn hold_max(r: &LensRow) -> f64 {
    r.raw["mech"]["holds"]["max_diameter"]
        .as_f64()
        .filter(|m| hold_diameter(r).is_some_and(|h| *m > h))
        .unwrap_or(0.0)
}

/// 機構部品の保持径
pub(super) fn hold_diameter(r: &LensRow) -> Option<f64> {
    (r.kind == RowKind::Mech)
        .then(|| r.raw["mech"]["holds"]["diameter"].as_f64())
        .flatten()
        .filter(|h| *h > 0.0)
}
