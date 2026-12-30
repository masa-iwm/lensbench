//! 解析の約束: 解析ごとに「設定の型（serde ＋ スキーマ）→ 結果の型（serde）」を 1 回だけ書き、登録簿に並べる。
//!
//! CLI の引数・serve の `analyze`・GUI の設定欄・ドキュメントは、どれもここ（[`DynAnalysis::params`] と
//! [`DynAnalysis::run_json`]）から作る。既定値は設定の型の `Default` だけに書く。
//!
//! 名前は CLI のサブコマンドと同じ（`mtf-focus` のようにハイフン）。設定の鍵は下線（`max_freq`）で、CLI の旗は
//! 下線をハイフンにしたもの（`--max-freq`）。視野・波長の番号は 1 始まり。

use std::borrow::Cow;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use crate::figure::{Figure, FigureCx};
use lensbench_core::mem::Load;
use lensbench_core::system::ImageAt;
use lensbench_core::{Error, Result, System};
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{Map, Value};

/// 解析の名前と説明
#[derive(Debug, Clone, Copy)]
pub struct Meta {
    /// 名前（CLI のサブコマンド・serve の `cmd`）
    pub name: &'static str,
    /// 1 行の説明（`--help` の一覧）
    pub about: &'static str,
    /// 長い説明（`<名前> --help`。空なら about だけ）
    pub help: &'static str,
}

/// 解析に渡す入力（系など）
pub struct Cx<'a> {
    /// 解析する系（状態・構成・経路を当てたもの）
    pub system: &'a System,
    /// 系の読み方（別の構成・状態の系、状態・経路の一覧）。系だけを渡すとき（Python・試験）は None
    pub source: Option<&'a dyn Source>,
}

impl<'a> Cx<'a> {
    /// 系だけの入力
    pub fn new(system: &'a System) -> Cx<'a> {
        Cx {
            system,
            source: None,
        }
    }

    /// 系の読み方（無ければ誤り）
    pub fn source(&self) -> Result<&'a dyn Source> {
        self.source.ok_or_else(|| {
            Error::Invalid("this analysis needs the system file (how to read it)".into())
        })
    }
}

/// 別に読む系の選び方（[`Source::load`]）
#[derive(Debug, Clone, Default)]
pub struct Variant {
    /// 光束: .zmx は構成の番号（1 始まり）、プロジェクトは状態の名前。None で読み込んだ系と同じ構成・状態
    pub beam: Option<String>,
    /// 追跡する波長 [µm] に置き換えて読む（主波長は先頭。.zmx とプロジェクト）
    pub wavelengths: Option<Vec<f64>>,
    /// ビームスプリッターの経路（プロジェクトだけ。None で読み込んだ系と同じ経路、光束が自分の経路を持てばそれ）
    pub path: Option<String>,
    /// 状態そのものを読む: 当ててある動きのうち、その状態の値を置き換えるもの（ズームと、その状態の印のある動き）を外す。
    /// 絞りと、状態と関わらないフォーカスの位置は当てたまま
    pub as_state: bool,
    /// 動きの名前と、その動きだけを今の位置から移す先（None は無限遠。プロジェクトだけ）
    pub motion: Option<(String, Option<f64>)>,
}

/// プロジェクトの系の面とブロックの対応（[`Source::block_map`]、光量の通し計算の行）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlockMap {
    /// 面ごとの、面を足したいちばん内の id のあるブロックの id と、鏡の `back` で復路にたどった面か。物体面・像面・
    /// id の無いブロックの面は None
    pub owners: Vec<Option<(String, bool)>>,
    /// 像面に置いた検出器のブロックの JSON（プロジェクトの最後のブロックか、経路が終わる BS の口の先の並びの最後）
    pub detector: Option<serde_json::Value>,
    /// 検出器のカタログのカメラの参照を値に置き換えたときの、品の値の出どころの注意
    pub notes: Vec<String>,
}

/// 系の読み方（CLI はコマンドラインの引数、serve は load で選んだもの）。干渉の 2 つの光束・系の一覧の解析が使う
pub trait Source {
    /// プロジェクトファイル（光束・状態を名前で選ぶ）か。.zmx・系ファイルなら false
    fn is_project(&self) -> bool;
    /// プロジェクトファイルの状態の名前（.zmx・系ファイルなら空）
    fn states(&self) -> Result<Vec<String>>;
    /// プロジェクトファイルの光束の名前（状態の名前と同じ所で選べる。光束なし・.zmx・系ファイルなら空）
    fn beams(&self) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
    /// 選んだ状態
    fn state(&self) -> Option<String>;
    /// ビームスプリッターの経路の一覧（BS なし・.zmx なら空）
    fn paths(&self) -> Result<Vec<String>>;
    /// 選んだ経路
    fn path(&self) -> Option<String>;
    /// 別の読み方（光束・追跡する波長）で読んだ系。serve では読み込んだ後の変更（set・edit）も当て、当てなかった変更は notes に書く
    fn load(&self, v: &Variant, notes: &mut Vec<String>) -> Result<System>;
    /// 別の光束（.zmx は構成の番号、プロジェクトは状態の名前）で読んだ系（[`Source::load`]）
    fn variant(&self, beam: &str, notes: &mut Vec<String>) -> Result<System> {
        self.load(
            &Variant {
                beam: Some(beam.to_string()),
                ..Default::default()
            },
            notes,
        )
    }
    /// 別の読み方 v の系の面ごとの、プロジェクトの玉（`lens` ブロック）の面の書き方（光束の `turn` の JSON、復路の面は
    /// 往路の面と同じ書き方。玉でない・id の無いブロックの面・物体面・像面は None）。.zmx・系ファイルなら None
    fn lens_faces(&self, _v: &Variant) -> Result<Option<Vec<Option<serde_json::Value>>>> {
        Ok(None)
    }
    /// プロジェクトに光束 beam（`beams` の 1 行の JSON。名前は重ならないもの）を足し、その光束で読んだ系と
    /// [`Source::lens_faces`] の面の書き方。serve では読み込んだ後の変更も当てる。プロジェクトでなければ None
    fn load_extra_beam(
        &self,
        _beam: &serde_json::Value,
        _notes: &mut Vec<String>,
    ) -> Result<Option<(System, Vec<Option<serde_json::Value>>)>> {
        Ok(None)
    }
    /// プロジェクトに置いた品（部品表の元）: 別の読み方 v（光束・状態）で置いた品の並び（lensbench-project の
    /// `bom::Item` の JSON に、メーカーのカタログの製品ページを足したもの）と、その読み方の系（[`Source::load`] と同じ。
    /// serve では読み込んだ後の変更も当てる）。.zmx・系ファイルなら None
    fn bom_items(
        &self,
        _v: &Variant,
        _notes: &mut Vec<String>,
    ) -> Result<Option<(Vec<serde_json::Value>, System)>> {
        Ok(None)
    }
    /// 別の読み方 v の系の面ごとの、面を足したいちばん内の id のあるブロック（[`BlockMap`]）。.zmx・系ファイルなら None
    fn block_map(&self, _v: &Variant) -> Result<Option<BlockMap>> {
        Ok(None)
    }
    /// 別の読み方 v の像面に置いた検出器のブロックの JSON と注意（[`BlockMap::detector`] と [`BlockMap::notes`]）。
    /// 面とブロックの対応 `owners` が要らない解析はこちらを使う（既定は [`Self::block_map`]）
    #[allow(clippy::type_complexity)]
    fn detector_block(
        &self,
        v: &Variant,
    ) -> Result<Option<(Option<serde_json::Value>, Vec<String>)>> {
        Ok(self.block_map(v)?.map(|m| (m.detector, m.notes)))
    }
    /// プロジェクトファイルの JSON の文字列（状態は当てない。.zmx・系ファイルなら None）
    fn project_text(&self) -> Result<Option<String>>;
    /// [`Source::project_text`] の、カメラ・光源のカタログの参照を品の値に置き換えたもの（品の値の出どころの注意は
    /// notes へ）。センサ・光源を読む解析はこちらを読む。既定は置き換えない
    fn project_devices(&self, _notes: &mut Vec<String>) -> Result<Option<String>> {
        self.project_text()
    }
    /// 系を読むときに与えたガラスのカタログのフォルダ（既定のフォルダは含まない）
    fn glass_dirs(&self) -> &[std::path::PathBuf] {
        &[]
    }
    /// 読んだ系に当ててある動き（ズーム・フォーカス）の位置（名前と位置、None は無限遠。絞りは含まない）。プロジェクトの文書を
    /// 直に読む解析が、系と同じ位置の値を見るのに使う
    fn motions(&self) -> Result<Vec<(String, Option<f64>)>> {
        Ok(Vec::new())
    }
    /// 系を絞ってある F 値（絞りの位置）。当てていなければ None
    fn iris(&self) -> Result<Option<f64>> {
        Ok(None)
    }
    /// 選んだ状態が開口を書き換えているとき、状態を当てない系の F 値。書き換えていなければ None
    fn f_number_without_state(&self) -> Result<Option<f64>> {
        Ok(None)
    }
    /// 系の hash（系ファイルの形の。結果・書き出しの provenance に刻む）
    fn system_hash(&self, s: &System) -> Result<String>;
}

/// 解析の定義
pub trait Analysis: Send + Sync + 'static {
    /// 設定。既定値は `Default` に書く（ほかには書かない）
    type Params: DeserializeOwned + Serialize + JsonSchema + Default;
    /// 結果（同じプロセスの呼び手へは型のまま渡す: [`DynAnalysis::run_typed`]）
    type Output: Serialize + JsonSchema + Send + Sync + 'static;
    fn meta(&self) -> Meta;
    fn run(&self, cx: &Cx<'_>, p: &Self::Params) -> Result<Self::Output>;
    /// 設定の点の数（格子の一辺・光線の本数・掃引の点の数）で大きくなる配列の見積もり。計算の前に和をメモリの予算と
    /// 比べ、超えるなら計算せずに誤り（符号 `resource.memory`）にする。同じ大きさの計算を並べて回す分（視野・波長）も
    /// 数える。点の数の設定を足したら、ここにも足す（大きさを自分で確かめる・上限のある設定は書かなくてよい）
    fn memory(&self, _cx: &Cx<'_>, _p: &Self::Params) -> Vec<Load> {
        Vec::new()
    }
    /// 結果の JSON（serve・CLI の `--json` と保存の元）。既定は serde の写し。像の点ごとの表のように大きい結果は、
    /// 写しが 1 スレッドで計算より長くかかることがあるので、表を塊に分けて並列に写してよい（値は同じに）
    fn to_json(&self, out: &Self::Output) -> Result<Value> {
        serde_json::to_value(out)
            .map_err(|e| Error::Invalid(format!("results of {}: {e}", self.meta().name)))
    }
    /// 結果を書き出す（拡張子で形式を自分で決める解析だけ。None なら呼び手が結果の JSON か表で書く）
    fn save(&self, _out: &Self::Output, _path: &Path) -> Option<Result<Saved>> {
        None
    }
    /// 結果を作らずに解析しながら書き出す（大きな表を全部はメモリに持たない解析だけ）。書き出すときは
    /// [`Analysis::run`]・[`Analysis::save`] の代わりにこれを先に呼ぶ。None なら run してから save
    fn run_to_file(&self, _cx: &Cx<'_>, _p: &Self::Params, _path: &Path) -> Option<Result<Saved>> {
        None
    }
    /// 結果の図の記述（[`crate::figure`]）。GUI・レポート・CLI の `--plot` はこれを描く。None なら図なし
    fn figure(&self, _out: &Self::Output, _fx: &FigureCx) -> Option<Figure> {
        None
    }
    /// 図の記述を作る解析か（[`Analysis::figure`] を書いた解析は true。CLI の `--plot`・GUI の図の見方を出すか）
    fn has_figure(&self) -> bool {
        false
    }
    /// 結果の JSON を結果の型に読む（JSON だけの結果、Web 版・serve の結果からも図を作るため）。図を作る解析は
    /// [`read_json`] で書く。None なら JSON の結果からは図を作らない
    fn read_output(&self, _v: &Value) -> Option<Self::Output> {
        None
    }
    /// JSON の結果の図の記述。既定は [`Analysis::read_output`] で読んで [`Analysis::figure`]。JSON から結果の型を
    /// 作れない解析（書き出し用の場を持つ POP など）は JSON から直に作る
    fn figure_json(&self, v: &Value, fx: &FigureCx) -> Option<Figure> {
        self.figure(&self.read_output(v)?, fx)
    }
    /// 図に要る設定を足す（波面の格子など。利用者が与えた鍵はそのまま）。図を描く呼び手（GUI・`--plot`・
    /// レポート）が解析の前に呼ぶ
    fn figure_params(&self, _p: &mut serde_json::Map<String, Value>) {}
    /// 解析が自動で決める横軸の結果の鍵（MTF の周波数など）と、相手を今の横軸で計算し直す引数。比べる相手との差
    /// （[`crate::compare::merge`]）は、ここに挙げた鍵だけを横軸とみなし、違えば相手を今の横軸で読んで引く
    fn axes(&self) -> &'static [crate::compare::AxisKey] {
        &[]
    }
    /// 視野の単位で大きさを書く設定の鍵（像で視野を決めた系では、`image_at` と一緒に使えない）
    fn field_sizes(&self) -> &'static [&'static str] {
        &[]
    }
    /// 像面で決まる解析か。true なら共通の設定 `image_at`（途中の面を像面にする。[`crate::image_at`]）を受ける
    fn at_image(&self) -> bool {
        false
    }
}

/// 設定 params で解析し、結果の JSON に図の記述（`figure`、図の無い解析・読めない結果は null）を足す。
/// 図に要る設定（[`DynAnalysis::figure_params`]）も足す（params に有る鍵はそのまま）。serve の analyze・
/// Python の `analyze(..., figure=True)` が使う
pub fn run_with_figure(def: &dyn DynAnalysis, cx: &Cx<'_>, params: &Value) -> Result<Value> {
    let mut m = match params {
        Value::Null => Map::new(),
        Value::Object(m) => m.clone(),
        _ => return def.run_json(cx, params),
    };
    def.figure_params(&mut m);
    let t = def.run_typed(cx, &Value::Object(m))?;
    let f = def.figure(&t, &FigureCx::of(cx.system));
    let mut v = t.to_json()?;
    let f = match f {
        Some(f) => serde_json::to_value(f)
            .map_err(|e| Error::Invalid(format!("figure of {}: {e}", def.meta().name)))?,
        None => Value::Null,
    };
    // 結果はどの解析もオブジェクト（そうでない拡張の結果には足さない）
    if let Value::Object(o) = &mut v {
        o.insert("figure".into(), f);
    }
    Ok(v)
}

/// 結果の JSON v（オブジェクト）の `warnings` の頭に、解析の外の注意 w（系の設定が光源・カメラに合っていない
/// など）を足す（同じ文はもう有れば足さない。`warnings` が無ければ作る）。オブジェクトでない結果には足さない
pub fn add_warnings(v: &mut Value, w: &[String]) {
    let Value::Object(o) = v else { return };
    if w.is_empty() {
        return;
    }
    let had: Vec<Value> = match o.remove("warnings") {
        Some(Value::Array(a)) => a,
        Some(Value::Null) | None => Vec::new(),
        Some(x) => vec![x],
    };
    let mut out: Vec<Value> = w
        .iter()
        .filter(|s| !had.iter().any(|h| h.as_str() == Some(s.as_str())))
        .map(|s| Value::from(s.clone()))
        .collect();
    out.extend(had);
    o.insert("warnings".into(), Value::Array(out));
}

/// 結果の JSON を型 T に読む（[`Analysis::read_output`] の中身）
pub fn read_json<T: DeserializeOwned>(v: &Value) -> Option<T> {
    <T as serde::Deserialize>::deserialize(v).ok()
}

/// [`DynAnalysis::run_save`] の呼び手が書くもの
#[derive(Debug, Clone, PartialEq)]
pub enum ToSave {
    /// 書かない（書き終えた、または save なし）
    Nothing,
    /// 返した結果をそのまま書く（大きな結果を写さない）
    Result,
    /// この値を書く（返した結果は written を足したもの）
    Value(Value),
}

impl ToSave {
    /// 書く値（返した結果 out のとき out）。None なら書かない
    pub fn value<'a>(&'a self, out: &'a Value) -> Option<&'a Value> {
        match self {
            ToSave::Nothing => None,
            ToSave::Result => Some(out),
            ToSave::Value(v) => Some(v),
        }
    }
}

/// 解析が自分で決めた書き出し（[`Analysis::save`]）
pub enum Saved {
    /// 呼び手がこの値を JSON で書く（結果は書いた値に written を足したもの）
    Json(Value),
    /// 解析が書いた。この値を結果にする
    Written(Value),
}

/// 設定の項目の型（GUI の欄・CLI の旗の受け方）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamTy {
    /// 0 以上の整数
    Count,
    /// 整数
    Int,
    /// 実数
    Num,
    /// 旗（真偽）
    Flag,
    /// 文字列
    Str,
    /// 決まった文字列のどれか（[`Param::choices`]）
    Choice,
    /// 数の並び（CLI はカンマ区切り）
    Nums,
    /// ファイルのパス
    Path,
    /// ファイルのパスの並び（CLI は旗を繰り返す）
    Paths,
    /// JSON のオブジェクト（センサの設定など。スキーマの `x-kind = "json"`。CLI は JSON の文字列、GUI は項目の欄）
    Json,
    /// 面（[`lensbench_core::SurfSel`]、スキーマの `x-kind = "surface"`）: 番号か名前。数字だけなら番号の数で渡す
    Surface,
    /// 面の並び（[`lensbench_core::SurfList`]、スキーマの `x-kind = "surfaces"`）: 番号か名前のカンマ区切り
    Surfaces,
}

impl ParamTy {
    /// GUI・ドキュメントの型の名前（プラグインの設定の項目と同じ書き方）
    pub fn as_str(self) -> &'static str {
        match self {
            ParamTy::Count => "count",
            ParamTy::Int => "int",
            ParamTy::Num => "num",
            ParamTy::Flag => "flag",
            ParamTy::Str => "str",
            ParamTy::Choice => "choice",
            ParamTy::Nums => "nums",
            ParamTy::Path => "path",
            ParamTy::Paths => "path",
            ParamTy::Json => "json",
            ParamTy::Surface => "surface",
            ParamTy::Surfaces => "surfaces",
        }
    }
}

/// 設定の 1 項目（スキーマから作る）
#[derive(Debug, Clone)]
pub struct Param {
    /// 鍵（下線。CLI の旗は下線をハイフンに）
    pub name: String,
    pub ty: ParamTy,
    /// 既定値（`Default` の値。省けるものは null）
    pub default: Value,
    /// 省いてよい（値が null になる）
    pub optional: bool,
    /// 説明（スキーマの description）
    pub doc: String,
    /// 単位（スキーマの `x-unit`）
    pub unit: String,
    /// 選べる値（[`ParamTy::Choice`]）
    pub choices: Vec<String>,
    /// 数の下限
    pub min: Option<f64>,
    /// 並びの長さが決まっていれば（中心の "x,y" など）
    pub len: Option<usize>,
    /// 書き出すファイル・フォルダのパス（スキーマの `x-write`。serve は書いてよい場所かを確かめる）
    pub write: bool,
}

impl Param {
    /// 省けない（数の並びで、既定が空で null にもできないもの。スルーフォーカスの周波数など）
    pub fn required(&self) -> bool {
        self.ty == ParamTy::Nums && !self.optional && self.default == Value::Array(Vec::new())
    }

    /// GUI の設定欄・serve の `analysis_args` の形（`{"name","type","default","unit","doc",...}`）
    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("name".into(), Value::from(self.name.clone()));
        o.insert("type".into(), Value::from(self.ty.as_str()));
        o.insert("default".into(), self.default.clone());
        o.insert("unit".into(), Value::from(self.unit.clone()));
        o.insert("doc".into(), Value::from(self.doc.clone()));
        if !self.choices.is_empty() {
            o.insert("choices".into(), Value::from(self.choices.clone()));
        }
        if let Some(n) = self.len {
            o.insert("len".into(), Value::from(n));
        }
        if let Some(m) = self.min {
            o.insert("min".into(), Value::from(m));
        }
        if self.ty == ParamTy::Paths {
            o.insert("repeat".into(), Value::Bool(true));
        }
        if self.required() {
            o.insert("required".into(), Value::Bool(true));
        }
        Value::Object(o)
    }
}

/// 型を消した解析（登録簿に並べる形）
pub trait DynAnalysis: Send + Sync {
    fn meta(&self) -> Meta;
    /// 設定の JSON スキーマ
    fn params_schema(&self) -> Value;
    /// 結果の JSON スキーマ
    fn output_schema(&self) -> Value;
    /// 設定の項目（スキーマと既定値から）
    fn params(&self) -> Vec<Param>;
    /// 設定を読めるか確かめる（知らない鍵・型違いは誤り）。呼び手が要求の誤りと解析の誤りを分けるのに使う
    fn check_params(&self, params: &Value) -> Result<()>;
    /// 設定 params で大きくなる配列の見積もり（[`Analysis::memory`]）
    fn memory_loads(&self, _cx: &Cx<'_>, _params: &Value) -> Result<Vec<Load>> {
        Ok(Vec::new())
    }
    /// 設定（JSON のオブジェクト。省いた鍵は既定値、知らない鍵は誤り）で解析し、結果を JSON で返す
    fn run_json(&self, cx: &Cx<'_>, params: &Value) -> Result<Value> {
        Ok(self.run_save(cx, params, None)?.0)
    }
    /// [`DynAnalysis::run_json`] と同じに解析し、save があれば解析が決めた形で書き出す。
    /// 返す組の 2 つ目は呼び手が書くもの（[`ToSave`]）
    fn run_save(&self, cx: &Cx<'_>, params: &Value, save: Option<&Path>)
        -> Result<(Value, ToSave)>;
    /// [`DynAnalysis::run_json`] と同じに解析し、結果を型のまま返す（同じプロセスの呼び手が JSON を通さずに読む）。
    /// 既定は JSON の結果（[`Typed::json`]）
    fn run_typed(&self, cx: &Cx<'_>, params: &Value) -> Result<Typed> {
        Ok(Typed::json(self.meta().name, self.run_json(cx, params)?))
    }
    /// 結果（型のまま、または JSON の結果）の図の記述（[`Analysis::figure`]）。図の無い解析・読めない結果は None
    fn figure(&self, _out: &Typed, _fx: &FigureCx) -> Option<Figure> {
        None
    }
    /// 図の記述を作る解析か（[`Analysis::has_figure`]）
    fn has_figure(&self) -> bool {
        false
    }
    /// 図に要る設定を足す（[`Analysis::figure_params`]）
    fn figure_params(&self, _p: &mut serde_json::Map<String, Value>) {}
    /// 横軸の鍵（[`Analysis::axes`]）
    fn axes(&self) -> &'static [crate::compare::AxisKey] {
        &[]
    }
    /// 像面で決まる解析か（[`Analysis::at_image`]）
    fn at_image(&self) -> bool {
        false
    }
    /// 視野の単位で大きさを書く設定の鍵（[`Analysis::field_sizes`]）
    fn field_sizes(&self) -> &'static [&'static str] {
        &[]
    }
}

/// 型のままの解析の結果（[`DynAnalysis::run_typed`]）。同じプロセスの呼び手は [`Typed::get`] で結果の型
/// （[`Analysis::Output`]）を引き、要求を運ぶ道は [`Typed::to_json`] で JSON に書く。形の決まっていない解析
/// （型を消した拡張など）は JSON の値そのもの（`get::<Value>()`）
#[derive(Clone)]
pub struct Typed {
    name: &'static str,
    value: Arc<dyn std::any::Any + Send + Sync>,
    json: fn(&(dyn std::any::Any + Send + Sync), &str) -> Result<Value>,
    /// 解析の外から足す注意（JSON の `warnings` の頭に入れる。[`add_warnings`]）
    warnings: Vec<String>,
}

impl Typed {
    /// 解析 name の結果 v
    pub fn new<T: Serialize + Send + Sync + 'static>(name: &'static str, v: T) -> Typed {
        Typed {
            name,
            value: Arc::new(v),
            json: |x, name| {
                let v = x
                    .downcast_ref::<T>()
                    .expect("the value has the type it was made with");
                serde_json::to_value(v)
                    .map_err(|e| Error::Invalid(format!("results of {name}: {e}")))
            },
            warnings: Vec::new(),
        }
    }

    /// 解析の外の注意 w を足した結果（JSON の `warnings` の頭に入る。型のままの結果は変えない）
    pub fn with_warnings(mut self, w: Vec<String>) -> Typed {
        self.warnings.extend(w);
        self
    }

    /// 解析の外から足した注意（[`Typed::with_warnings`]）
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// JSON の結果
    pub fn json(name: &'static str, v: Value) -> Typed {
        Typed::new(name, v)
    }

    /// 解析の名前
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// 結果が型 T なら、その値
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.value.downcast_ref::<T>()
    }

    /// 結果が型 T なら、その値を分けて持つ（写さない）
    pub fn get_arc<T: Send + Sync + 'static>(&self) -> Option<Arc<T>> {
        self.value.clone().downcast::<T>().ok()
    }

    /// 結果の JSON（serve の analyze の result と同じ）
    pub fn to_json(&self) -> Result<Value> {
        let mut v = (self.json)(&*self.value, self.name)?;
        add_warnings(&mut v, &self.warnings);
        Ok(v)
    }
}

impl std::fmt::Debug for Typed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Typed")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// 同じ解析の、JSON で同じ結果か
impl PartialEq for Typed {
    fn eq(&self, o: &Typed) -> bool {
        self.name == o.name
            && self.warnings == o.warnings
            && (Arc::ptr_eq(&self.value, &o.value)
                || matches!((self.to_json(), o.to_json()), (Ok(a), Ok(b)) if a == b))
    }
}

struct Erased<A: Analysis> {
    inner: A,
    param_keys: OnceLock<Vec<String>>,
}

impl<A: Analysis> Erased<A> {
    /// メモリの見積もり（[`Analysis::memory`]）を確かめてから解析する
    fn run_checked(&self, cx: &Cx<'_>, p: &A::Params) -> Result<A::Output> {
        lensbench_core::mem::need_all(&self.inner.memory(cx, p))?;
        self.inner.run(cx, p)
    }

    fn param_keys(&self) -> &[String] {
        self.param_keys.get_or_init(|| {
            crate::plugin_config::object_keys_from_schema(&schema_of::<A::Params>())
        })
    }

    fn parse(&self, params: &Value) -> Result<A::Params> {
        let parsed = match params {
            Value::Null => Ok(A::Params::default()),
            v => serde_json::from_value(v.clone()).map_err(|e| {
                Error::Invalid(format!("settings of {}: {e}", self.inner.meta().name))
            }),
        }?;
        if let Value::Object(m) = params {
            if !m.is_empty() {
                let keys = self.param_keys();
                if !keys.is_empty() {
                    for k in m.keys() {
                        if !keys.iter().any(|x| x == k) {
                            return Err(Error::Invalid(format!(
                                "settings of {}: unknown field `{k}`",
                                self.inner.meta().name
                            )));
                        }
                    }
                }
            }
        }
        Ok(parsed)
    }
}

fn schema_of<T: JsonSchema>() -> Value {
    let g = schemars::generate::SchemaSettings::draft2020_12()
        .with(|s| s.inline_subschemas = true)
        .into_generator();
    g.into_root_schema_for::<T>().to_value()
}

impl<A: Analysis> DynAnalysis for Erased<A> {
    fn meta(&self) -> Meta {
        self.inner.meta()
    }
    fn params_schema(&self) -> Value {
        let mut s = schema_of::<A::Params>();
        if self.inner.at_image() {
            crate::image_at::add_schema(&mut s, schema_of::<ImageAt>());
        }
        s
    }
    fn output_schema(&self) -> Value {
        schema_of::<A::Output>()
    }
    fn params(&self) -> Vec<Param> {
        let defaults = serde_json::to_value(A::Params::default()).unwrap_or(Value::Null);
        params_of(&schema_of::<A::Params>(), &defaults)
    }
    fn check_params(&self, params: &Value) -> Result<()> {
        let (_, params) = self.split(params)?;
        self.parse(&params).map(|_| ())
    }
    fn memory_loads(&self, cx: &Cx<'_>, params: &Value) -> Result<Vec<Load>> {
        let (_, params) = self.split(params)?;
        Ok(self.inner.memory(cx, &self.parse(&params)?))
    }
    fn run_typed(&self, cx: &Cx<'_>, params: &Value) -> Result<Typed> {
        let (at, params) = self.split(params)?;
        let p = self.parse(&params)?;
        let sizes = self.given_sizes(&params);
        let one = |cx: &Cx<'_>| {
            Ok(Typed::new(
                self.inner.meta().name,
                self.run_checked(cx, &p)?,
            ))
        };
        match at {
            None => one(cx),
            Some(at) => {
                let (t, notes) = crate::image_at::with(cx, &at, &sizes, one)?;
                Ok(t.with_warnings(notes))
            }
        }
    }
    fn at_image(&self) -> bool {
        self.inner.at_image()
    }
    fn field_sizes(&self) -> &'static [&'static str] {
        self.inner.field_sizes()
    }
    fn has_figure(&self) -> bool {
        self.inner.has_figure()
    }
    fn figure_params(&self, p: &mut serde_json::Map<String, Value>) {
        self.inner.figure_params(p)
    }
    fn axes(&self) -> &'static [crate::compare::AxisKey] {
        self.inner.axes()
    }
    fn figure(&self, out: &Typed, fx: &FigureCx) -> Option<Figure> {
        match out.get::<A::Output>() {
            Some(o) => self.inner.figure(o, fx),
            None => self.inner.figure_json(out.get::<Value>()?, fx),
        }
    }
    fn run_save(
        &self,
        cx: &Cx<'_>,
        params: &Value,
        save: Option<&Path>,
    ) -> Result<(Value, ToSave)> {
        let (at, params) = self.split(params)?;
        let p = self.parse(&params)?;
        let sizes = self.given_sizes(&params);
        let Some(at) = at else {
            return self.run_plain(cx, &p, save);
        };
        let (mut r, notes) =
            crate::image_at::with(cx, &at, &sizes, |cx| self.run_plain(cx, &p, save))?;
        add_warnings(&mut r.0, &notes);
        if let ToSave::Value(v) = &mut r.1 {
            add_warnings(v, &notes);
        }
        Ok(r)
    }
}

impl<A: Analysis> Erased<A> {
    /// 設定から、共通の設定 `image_at` を分ける
    fn split<'v>(&self, params: &'v Value) -> Result<(Option<ImageAt>, Cow<'v, Value>)> {
        crate::image_at::split(self.inner.meta().name, self.inner.at_image(), params)
    }

    /// 設定 params で与えた、視野の単位の設定
    fn given_sizes(&self, params: &Value) -> Vec<&'static str> {
        let given = |k: &&str| params.get(*k).is_some_and(|v| !v.is_null());
        (self.inner.field_sizes().iter().copied())
            .filter(given)
            .collect()
    }

    /// [`DynAnalysis::run_save`] の、系を決めた後
    fn run_plain(
        &self,
        cx: &Cx<'_>,
        p: &A::Params,
        save: Option<&Path>,
    ) -> Result<(Value, ToSave)> {
        if let Some(path) = save {
            match self.inner.run_to_file(cx, p, path).transpose()? {
                Some(Saved::Written(v)) => return Ok((v, ToSave::Nothing)),
                Some(Saved::Json(v)) => {
                    let mut r = v.clone();
                    r["written"] = Value::from(path.display().to_string());
                    return Ok((r, ToSave::Value(v)));
                }
                None => {}
            }
        }
        let out = self.run_checked(cx, p)?;
        let json = |o: &A::Output| self.inner.to_json(o);
        match save {
            None => Ok((json(&out)?, ToSave::Nothing)),
            Some(path) => match self.inner.save(&out, path).transpose()? {
                Some(Saved::Written(v)) => Ok((v, ToSave::Nothing)),
                Some(Saved::Json(v)) => {
                    let mut r = v.clone();
                    r["written"] = Value::from(path.display().to_string());
                    Ok((r, ToSave::Value(v)))
                }
                // 結果の型を JSON にしたら型の結果は捨てる（大きな表を 2 つ持たない）
                None => {
                    let v = json(&out)?;
                    drop(out);
                    Ok((v, ToSave::Result))
                }
            },
        }
    }
}

/// 型の名前（null を除いたもの）
fn types(s: &Value) -> Vec<&str> {
    match s.get("type") {
        Some(Value::String(t)) => vec![t.as_str()],
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(Value::as_str)
            .filter(|t| *t != "null")
            .collect(),
        _ => Vec::new(),
    }
}

fn nullable(s: &Value) -> bool {
    let in_type = match s.get("type") {
        Some(Value::Array(a)) => a.iter().any(|t| t == "null"),
        _ => false,
    };
    let null = Value::from("null");
    in_type
        || s.get("anyOf")
            .and_then(Value::as_array)
            .is_some_and(|a| a.iter().any(|x| x.get("type") == Some(&null)))
}

/// 選べる文字列（`enum`、または説明つきの `oneOf` の `const`）
fn choices(s: &Value) -> Vec<String> {
    if let Some(Value::Array(e)) = s.get("enum") {
        return e
            .iter()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect();
    }
    for k in ["oneOf", "anyOf"] {
        if let Some(Value::Array(a)) = s.get(k) {
            let c: Vec<String> = a
                .iter()
                .flat_map(|x| {
                    x.get("const")
                        .and_then(Value::as_str)
                        .map(|c| vec![c.to_string()])
                        .unwrap_or_else(|| choices(x))
                })
                .collect();
            if !c.is_empty() {
                return c;
            }
        }
    }
    Vec::new()
}

/// 設定のスキーマを項目の並びにする（`inline_subschemas` で作ったスキーマ）
pub fn params_of(schema: &Value, defaults: &Value) -> Vec<Param> {
    let Some(Value::Object(props)) = schema.get("properties") else {
        return Vec::new();
    };
    props
        .iter()
        .map(|(name, s)| {
            let t = types(s);
            let ch = choices(s);
            let ext = |k: &str| s.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            // 省ける面・面の並び（Option）は anyOf の中に x-kind がある
            let of = s.get("anyOf").and_then(Value::as_array);
            let kinds: Vec<&str> = (std::iter::once(s).chain(of.into_iter().flatten()))
                .filter_map(|x| x.get("x-kind").and_then(Value::as_str))
                .collect();
            let item_ty = s.get("items").map(types).unwrap_or_default();
            let ty = if kinds.contains(&"surface") {
                ParamTy::Surface
            } else if kinds.contains(&"surfaces") {
                ParamTy::Surfaces
            } else if ext("x-kind") == "json" {
                ParamTy::Json
            } else if ext("x-kind") == "path" {
                if t.contains(&"array") {
                    ParamTy::Paths
                } else {
                    ParamTy::Path
                }
            } else if !ch.is_empty() {
                ParamTy::Choice
            } else if t.contains(&"boolean") {
                ParamTy::Flag
            } else if t.contains(&"integer") {
                if s.get("minimum")
                    .and_then(Value::as_f64)
                    .is_some_and(|m| m >= 0.0)
                {
                    ParamTy::Count
                } else {
                    ParamTy::Int
                }
            } else if t.contains(&"number") {
                ParamTy::Num
            } else if t.contains(&"array")
                && item_ty.iter().any(|x| *x == "number" || *x == "integer")
            {
                ParamTy::Nums
            } else {
                ParamTy::Str
            };
            let len = match (s.get("minItems"), s.get("maxItems")) {
                (Some(a), Some(b)) if a == b => a.as_u64().map(|n| n as usize),
                _ => None,
            };
            // 0 で結果が空になる数（リング数・格子の一辺など）は x-min で下限を書く
            let min = s.get("x-min").and_then(Value::as_f64);
            Param {
                name: name.clone(),
                ty,
                default: defaults.get(name).cloned().unwrap_or(Value::Null),
                optional: nullable(s),
                doc: ext("description"),
                unit: ext("x-unit"),
                choices: ch,
                min,
                len,
                write: s.get("x-write").and_then(Value::as_bool).unwrap_or(false),
            }
        })
        .collect()
}

/// 解析の登録簿
#[derive(Clone, Default)]
pub struct Analyses {
    list: Vec<Arc<dyn DynAnalysis>>,
}

impl Analyses {
    /// 同梱の解析（[`crate::defs`]）
    pub fn builtin() -> &'static Analyses {
        static B: OnceLock<Analyses> = OnceLock::new();
        B.get_or_init(|| {
            let mut a = Analyses::default();
            crate::defs::register(&mut a);
            a
        })
    }

    /// 解析を足す（同じ名前があれば置き換える）
    pub fn add<A: Analysis>(&mut self, a: A) {
        let name = a.meta().name;
        self.list.retain(|x| x.meta().name != name);
        self.list.push(Arc::new(Erased {
            inner: a,
            param_keys: OnceLock::new(),
        }));
    }

    /// 型を消した解析を足す（同じ名前があれば置き換える）
    pub fn add_dyn(&mut self, a: Arc<dyn DynAnalysis>) {
        let name = a.meta().name;
        self.list.retain(|x| x.meta().name != name);
        self.list.push(a);
    }

    pub fn get(&self, name: &str) -> Option<&Arc<dyn DynAnalysis>> {
        self.list.iter().find(|a| a.meta().name == name)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Arc<dyn DynAnalysis>> {
        self.list.iter()
    }
}
