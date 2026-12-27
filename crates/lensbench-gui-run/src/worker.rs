//! 計算を GUI の外のスレッドで回す。要求は serve と同じ method・params（[`lensbench_engine::call_arrays`]）。
//!
//! 要求は 1 本のスレッドで順に処理する。最適化・公差・差し替え探索・ズーム軌跡（[`Tag::long`]）だけは別のスレッドで回し、
//! その間も面の表・レイアウト・解析を止めない（serve は始めたときの系で回す）。
//! 1 つの要求に複数の呼び出しをまとめられる（スポット図の視野・波長ごとの trace など）。終わると GUI を描き直させる。
//!
//! ブラウザ（wasm）にはスレッドが無いので、Web Worker の中の別の wasm のインスタンスで回す（[`remote`]）。
//! 系（serve の状態）はそちらにあり、ファイルの置き場（[`lensbench_core::vfs`]）は要求・結果と一緒に互いに写す。
//! 中断はできない（系が変われば、古い解析の結果は捨てる）。最適化などの進み具合・停止も Web では効かない。

use lensbench_core::LockExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use web_time::Instant;

use lensbench_core::par::CancelToken;
use lensbench_docedit::runs::RunKind;
use serde_json::{Map, Value};

pub use lensbench_engine::{AnalyzeReq, Answer, Arrays, GetReq, LayoutReq, Request as Call};

mod add_states;
mod doc_peek;
#[cfg(test)]
mod tag_tests;
use add_states::{add_states, open_merged};
use doc_peek::doc_peek;

/// 要求の目的（結果をどこに入れるか）。u64 はパネルの番号
#[derive(Debug, Clone, PartialEq)]
pub enum Tag {
    Load,
    /// 絞りの位置を当てる（serve の motion_at。文書は変えない）
    MotionAt,
    /// 動きの両端の位置の図（頼んだ番号、どちらの端か）
    LayoutEnd(u64, usize),
    Info,
    Analyze(u64),
    /// 比べる相手の文書で回す、ほかの文書のパネルの解析（パネルの番号と、パネルを持つ文書の番号）
    Compare(u64, u64),
    Glasses,
    Lenses,
    Get,
    /// 見るパラメータの get を束ねた要求（返事は 1 つずつ Get として受ける。途中の誤りで止まっても分かるように別の印）
    Gets,
    Write,
    /// 組合せのレイアウト図
    Layout,
    /// 組合せのレイアウト図を、ファイルから読んで下書きの worker で（serve の系を変えない）
    Preview,
    /// レイアウトをファイルに書き出す（serve の layout_export）
    LayoutExport,
    /// 系のレポート（HTML）を書き出す（serve の report）
    Report,
    /// 要素の図面（ISO 10110）を書き出す（serve の drawing）
    Drawing,
    /// カタログの玉の断面（行の番号）
    LensPreview(usize),
    /// 像面を近軸の焦点へ（軸上の細い光線）
    Focus,
    /// 面の表（全部の面の値と玉・群）
    Surfaces,
    /// 組合せの面の表のソルブ・ピックアップを要素のブロックへ書き戻す（serve の write_back）
    WriteBack,
    /// 選んだ面の範囲を系ファイルに書き出す（serve の save_range）
    SaveRange,
    /// 面の設定（serve の surface_data、面の番号）
    SurfData(usize),
    /// レイアウト図に重ねられる構成（serve の configs）
    Configs,
    /// ユーザーカタログの保存・一覧・変更
    UserCatalog(CatOp),
    /// 未完のカタログ品を補って保存（serve の catalog_fill）
    CatalogFill,
    /// 最適化（serve の optimize）
    Optimize,
    /// 差し替え探索（serve の swap）
    Swap,
    /// モンテカルロ公差（serve の tolerance）
    Tolerance,
    /// ズーム軌跡（serve の zoom）
    Zoom,
    /// ズーム軌跡の「状態から入れる」（serve の zoom_from_states）
    ZoomFromStates,
    /// 状態から動きを作る（serve の motion_from_states）
    MotionFromStates,
    /// フォーカスカーブ（serve の focus_curve）
    FocusCurve,
    /// 熱の構成（serve の thermal）
    Thermal,
    /// 実行のパネルで回す解析（serve の analyze。[`RunKind::is_analysis`] の種類）
    RunAnalysis(RunKind),
    /// 系を変えた後の表の読み直し（面の表と要約を 1 つの要求で。[`Done::split`] で分ける）
    Refresh,
    /// カタログのフォルダの様子（下書きの folders。AGF の名前・見つからないフォルダ）
    Folders,
    /// 品の STEP を取って簡易外形と照らす（serve の cad_step。Web 版は置き場から取ってキャッシュに入れた後）
    CadStep,
    /// 選んだ STEP のファイルを測る（serve の catalog_step、未完の品を補う窓）
    CatalogStep,
    /// 開くプロジェクトの .json の gui・blocks を見る（下書きの doc_peek）
    OpenDoc,
    /// 今の文書にほかのファイルを状態として足す操作を作る（下書きの add_states）
    AddStates,
    /// Web 版: 解析のパネルを出した別の窓に写す系を書き出す（serve の save。別の窓はそれを読んで自分で計算する）
    PopupDoc,
    /// レンズデータの膜の列の候補（serve の analyze の coatings の available）
    Coatings,
    /// 選んだ機構部品の札のケラレと収まり（serve の analyze の mech-check）
    MechCheck,
    /// ガラスの一覧の近い候補の値（serve の analyze の glass-near）
    GlassNear,
    /// モデルガラスをまとめて替える一覧（同じ解析）
    GlassSwaps,
    /// serve の外から変わった場の文書を追う（serve の doc_get。Web 版は serve が同じプロセスに無いので使わない）
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Follow,
    /// 組合せの元に戻す・やり直す（serve の undo・redo。段は serve の 1 本、画面の Core::undo）
    Undo,
    /// 系の設定の「光源から」: 光源のスペクトル × QE の波長と重み（serve の waves_from_source）
    SourceWaves,
    /// 系の設定の「開口を光源から」: ファイバーの光源の NA とアポダイゼーション（serve の aperture_from_source）
    SourceAperture,
    /// 系の設定の「カメラに合わせる」: カバーガラスとフランジバック（serve の fit_camera）
    FitCamera,
    /// 系の設定の、ボタンで合わせた値が今の光源・カメラに合っているか（serve の fit_check）
    FitCheck,
    /// 文書の注意の一覧（serve の notices）
    Notices,
}

/// ユーザーカタログへの操作
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatOp {
    /// 読み込んだ組合せを項目として保存する
    Add,
    /// 一覧
    Items,
    /// 項目の改名・削除
    Edit,
}

impl Tag {
    /// 実行の種類 k の計算を頼む印（serve に頼まないスクリプトは None）
    pub fn of_run(k: RunKind) -> Option<Tag> {
        Some(match k {
            RunKind::Optimize => Tag::Optimize,
            RunKind::Swap => Tag::Swap,
            RunKind::Zoom => Tag::Zoom,
            RunKind::FocusCurve => Tag::FocusCurve,
            RunKind::Tolerance => Tag::Tolerance,
            RunKind::Thermal => Tag::Thermal,
            RunKind::Nsc | RunKind::Pst | RunKind::Ghost => Tag::RunAnalysis(k),
            RunKind::Script => return None,
        })
    }

    /// この印の実行の種類（実行のパネルの計算でなければ None。カードの解析 [`Tag::Analyze`] も None）
    pub fn run_kind(&self) -> Option<RunKind> {
        RunKind::ALL
            .into_iter()
            .find(|k| Tag::of_run(*k).as_ref() == Some(self))
    }

    /// serve の method（呼び出しを束ねる [`Tag::Refresh`] だけは None）
    pub fn method(&self) -> Option<&'static str> {
        Some(match self {
            Tag::Load => "load",
            Tag::Info
            | Tag::Analyze(_)
            | Tag::RunAnalysis(_)
            | Tag::Compare(..)
            | Tag::Coatings
            | Tag::MechCheck
            | Tag::GlassNear
            | Tag::GlassSwaps
            | Tag::Focus => "analyze",
            Tag::Glasses => "glasses",
            Tag::Lenses => "lenses",
            Tag::Get | Tag::Gets => "get",
            Tag::Write => "write",
            Tag::Layout => "layout",
            Tag::Preview | Tag::LensPreview(_) => "preview",
            Tag::LayoutExport => "layout_export",
            Tag::Report => "report",
            Tag::Drawing => "drawing",
            Tag::Surfaces => "surface",
            Tag::WriteBack => "write_back",
            Tag::SaveRange => "save_range",
            Tag::SurfData(_) => "surface_data",
            Tag::Configs => "configs",
            Tag::UserCatalog(CatOp::Add) => "catalog_add",
            Tag::UserCatalog(CatOp::Items) => "catalog_items",
            Tag::UserCatalog(CatOp::Edit) => "catalog_edit",
            Tag::CatalogFill => "catalog_fill",
            Tag::Optimize => "optimize",
            Tag::Swap => "swap",
            Tag::Tolerance => "tolerance",
            Tag::Zoom => "zoom",
            Tag::ZoomFromStates => "zoom_from_states",
            Tag::MotionFromStates => "motion_from_states",
            Tag::FocusCurve => "focus_curve",
            Tag::Thermal => "thermal",
            Tag::Folders => "folders",
            Tag::CadStep => "cad_step",
            Tag::CatalogStep => "catalog_step",
            Tag::OpenDoc => "doc_peek",
            Tag::AddStates => "add_states",
            Tag::PopupDoc => "save",
            Tag::Follow => "doc_get",
            Tag::Undo => "undo",
            Tag::SourceWaves => "waves_from_source",
            Tag::SourceAperture => "aperture_from_source",
            Tag::FitCamera => "fit_camera",
            Tag::FitCheck => "fit_check",
            Tag::Notices => "notices",
            Tag::MotionAt => "motion_at",
            Tag::LayoutEnd(..) => "layout",
            Tag::Refresh => return None,
        })
    }

    /// 解析と、合わせた値の確かめ・注意の一覧（系が変われば、待っている分は捨ててよい。値の送信を待たせない）
    pub fn skippable(&self) -> bool {
        matches!(
            self,
            Tag::Analyze(_) | Tag::Compare(..) | Tag::FitCheck | Tag::Notices
        )
    }

    /// 利用者の操作でなく、画面が自分で頼む要求（解析・一覧・表の読み直し）。うまくいっても下の行の文を
    /// 上書きしない（「元に戻した」が続く解析の完了で消えない）
    pub fn quiet(&self) -> bool {
        matches!(
            self,
            Tag::Info
                | Tag::MotionAt
                | Tag::LayoutEnd(..)
                | Tag::FitCheck
                | Tag::Notices
                | Tag::Follow
                | Tag::Analyze(_)
                | Tag::Compare(..)
                | Tag::Glasses
                | Tag::Lenses
                | Tag::Get
                | Tag::Gets
                | Tag::Layout
                | Tag::Preview
                | Tag::LensPreview(_)
                | Tag::Surfaces
                | Tag::SurfData(_)
                | Tag::Configs
                | Tag::Coatings
                | Tag::MechCheck
                | Tag::GlassNear
                | Tag::GlassSwaps
                | Tag::Refresh
                | Tag::Folders
                | Tag::PopupDoc
        )
    }

    /// [`Tag::Refresh`] の呼び出しの結果の行き先
    pub fn of_refresh(method: &str) -> Tag {
        match method {
            "surface" => Tag::Surfaces,
            _ => Tag::Info,
        }
    }

    /// 系を変えた後に読み直す表（[`Tag::Refresh`] の呼び出し、面の表と要約）。途中の誤りで止まれば残りは 1 つずつ頼み直す
    pub fn refresh_calls() -> Vec<Call> {
        vec![
            Call::Surfaces,
            Call::Analyze(Box::new(AnalyzeReq::new("info", Map::new()))),
        ]
    }

    /// この印の method の呼び出し: serve の JSON の params（パネルの設定など）を型の要求に読む。読めなければ
    /// JSON のまま渡し、計算の側が serve と同じ誤りを返す（画面は誤りを同じ道で受ける）
    pub fn call(&self, params: Value) -> Call {
        let m = self.method().unwrap_or_default();
        Call::from_json(m, &params).unwrap_or_else(|_| Call::json(m, params))
    }

    /// 長い計算（ネイティブは別のスレッドで回し、[`Worker::busy_core`]・[`Worker::busy_short`] に数えない）。
    /// カタログの Worker の `cad_step`（配布元から大きい STEP を取る）とカタログの一覧（控えが無いと数秒かかる）も、
    /// 図の下書きとファイルを開くのを待たせない
    pub fn long(&self) -> bool {
        matches!(
            self,
            Tag::Optimize
                | Tag::Swap
                | Tag::Tolerance
                | Tag::Zoom
                | Tag::FocusCurve
                | Tag::Thermal
                | Tag::RunAnalysis(_)
                | Tag::CadStep
                | Tag::Lenses
        )
    }

    /// 文書によらない、カタログと品の要求。文書の下書きと分けて、アプリに 1 つの Worker（[`Worker::catalog`]）で回す
    pub fn catalog(&self) -> bool {
        matches!(
            self,
            Tag::Glasses
                | Tag::Lenses
                | Tag::LensPreview(_)
                | Tag::Folders
                | Tag::UserCatalog(_)
                | Tag::CatalogFill
                | Tag::CadStep
                | Tag::CatalogStep
        )
    }

    /// serve の系を変える要求（出す前に、待っている・回っている解析をやめる）
    pub fn changes_system(&self) -> bool {
        matches!(self, Tag::Load | Tag::Undo | Tag::MotionAt)
    }
}

struct Job {
    tag: Tag,
    calls: Vec<Call>,
    /// 出したときの世代（[`Worker::drop_queued`] より前に出した解析は回さない）
    gen: u64,
    /// 実行のパネルの計算の番号（[`run_queue::RunQueue`]）
    run: Option<u64>,
    /// この要求だけを取り下げる印（[`Worker::withdraw`]。比べる相手の解析だけが持つ）
    own: Option<CancelToken>,
}

impl Job {
    /// 取り下げられた
    fn withdrawn(&self) -> bool {
        self.own.as_ref().is_some_and(CancelToken::is_cancelled)
    }

    /// 回さずに終わらせる
    fn skip(self) -> Done {
        Done {
            tag: self.tag,
            replies: Vec::new(),
            ms: 0.0,
            skipped: true,
            gen: self.gen,
        }
    }
}

/// 呼び出しの誤り: 文と、計算の側の誤りの符号（`lensbench_core::error::code` の値か種類の名前、
/// 無ければ None）。画面は符号で案内を選ぶ
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CallErr {
    pub message: String,
    pub code: Option<String>,
}

impl CallErr {
    /// 符号 c の誤り
    pub fn coded(message: impl Into<String>, code: impl Into<String>) -> CallErr {
        CallErr {
            message: message.into(),
            code: Some(code.into()),
        }
    }

    /// 符号が c か
    pub fn is(&self, c: &str) -> bool {
        self.code.as_deref() == Some(c)
    }
}

impl std::fmt::Display for CallErr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::ops::Deref for CallErr {
    type Target = str;
    fn deref(&self) -> &str {
        &self.message
    }
}

impl From<String> for CallErr {
    fn from(message: String) -> Self {
        CallErr {
            message,
            code: None,
        }
    }
}

impl From<&str> for CallErr {
    fn from(m: &str) -> Self {
        m.to_string().into()
    }
}

impl From<lensbench_core::Error> for CallErr {
    fn from(e: lensbench_core::Error) -> Self {
        CallErr::coded(
            e.message()
                .map(str::to_string)
                .unwrap_or_else(|| e.to_string()),
            e.code(),
        )
    }
}

impl From<lensbench_engine::CallError> for CallErr {
    fn from(e: lensbench_engine::CallError) -> Self {
        CallErr {
            message: e.message,
            code: e.data_code,
        }
    }
}

/// 1 つの呼び出しの結果
pub struct Reply {
    pub method: String,
    /// 呼び出し（型の要求か、型を付けていない method の JSON）
    pub call: Call,
    pub result: Result<(Value, Arrays), CallErr>,
    /// 型の決まった答え（同じプロセスの計算から。そのとき result の値は null。Web 版で型のまま届くのは 3D のレイアウト図だけ）
    pub typed: Option<Answer>,
}

impl Reply {
    /// 型を付けていない呼び出しの JSON の params（型の呼び出しは null）
    pub fn params(&self) -> &Value {
        json_params(&self.call)
    }
}

/// カタログの一覧（`lenses`）の最後の返事にかかった時間 [ms] と大きさ（Web 版。ほかは null）。
/// 名前は docs/web.md の `lenses_ms` の説明のとおり
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn list_ms() -> Value {
    #[cfg(target_arch = "wasm32")]
    return remote::LIST_MS.with(|m| m.borrow().clone());
    #[cfg(not(target_arch = "wasm32"))]
    Value::Null
}

/// 型を付けていない呼び出しの JSON の params（型の呼び出しは null）
pub fn json_params(c: &Call) -> &Value {
    static NULL: Value = Value::Null;
    match c {
        Call::Json { params, .. } => params,
        _ => &NULL,
    }
}

/// 型を付けていない呼び出しの JSON の params を取り出す（型の呼び出しは null）
pub fn into_params(c: Call) -> Value {
    match c {
        Call::Json { params, .. } => params,
        // 解析は serve の params の形（cmd と設定）に
        Call::Analyze(r) => {
            let mut m = r.args;
            m.insert("cmd".into(), Value::from(r.cmd));
            Value::Object(m)
        }
        _ => Value::Null,
    }
}

/// load で読むファイル
pub fn load_file(c: &Call) -> Option<&std::path::Path> {
    match c {
        Call::Load(l) => Some(&l.file),
        _ => None,
    }
}

/// get の 1 つのパラメータの名前
pub fn get_param(c: &Call) -> Option<&str> {
    match c {
        Call::Get(GetReq::One(p)) => Some(p),
        _ => None,
    }
}

pub struct Done {
    pub tag: Tag,
    pub replies: Vec<Reply>,
    pub ms: f64,
    /// 回さずに捨てた、または系が変わる前に出した解析の結果なので捨てた（replies は空）
    pub skipped: bool,
    /// 出したときの世代
    gen: u64,
}

impl Done {
    /// 出したときの計算の世代（[`Worker::gen`]）
    pub fn gen(&self) -> u64 {
        self.gen
    }

    /// 最初の呼び出しの method・params・結果（1 つだけの要求のとき）
    pub fn first(&self) -> (&str, &Value, Result<&Value, &CallErr>) {
        let r = &self.replies[0];
        (&r.method, r.params(), r.result.as_ref().map(|x| &x.0))
    }

    /// 最初の呼び出しと結果を取り出す（深い複製をしない）。エラーなら結果は null。
    /// 取り出した後の replies[0] の呼び出しは中身の無いもの、結果の値は null（method と配列は残る）。
    pub fn take_first(&mut self) -> (Call, Value) {
        let empty = || Call::json("", Value::Null);
        let r = &mut self.replies[0];
        let v = match &mut r.result {
            Ok((v, _)) => v.take(),
            Err(_) => Value::Null,
        };
        (std::mem::replace(&mut r.call, empty()), v)
    }

    /// 最初の呼び出しの型の答えを取り出す（無ければ None。そのときは [`Done::take_first`] の JSON を読む）
    pub fn take_typed(&mut self) -> Option<Answer> {
        self.replies.first_mut().and_then(|r| r.typed.take())
    }

    /// 返事ごとに同じ tag の Done に分ける（束ねた get）
    pub fn split_same(self) -> Vec<Done> {
        let (tag, ms, gen) = (self.tag, self.ms, self.gen);
        self.replies
            .into_iter()
            .map(|r| Done {
                tag: tag.clone(),
                replies: vec![r],
                ms,
                skipped: false,
                gen,
            })
            .collect()
    }

    /// 返事ごとの結果に分ける（[`Tag::Refresh`]: surface → Surfaces、analyze → Info）
    pub fn split(self) -> Vec<Done> {
        let (ms, gen) = (self.ms, self.gen);
        self.replies
            .into_iter()
            .map(|r| Done {
                tag: Tag::of_refresh(&r.method),
                replies: vec![r],
                ms,
                skipped: false,
                gen,
            })
            .collect()
    }

    /// 最初のエラー
    pub fn error(&self) -> Option<(&str, &CallErr)> {
        self.replies
            .iter()
            .find_map(|r| r.result.as_ref().err().map(|e| (r.method.as_str(), e)))
    }
}

/// 計算の場（serve の場。GUI の入口で作って Worker に渡す）
pub type Engine = Arc<lensbench_engine::Session>;

/// 1 つの呼び出し（場・呼び出し・スレッド数）
type CallFn =
    fn(&lensbench_engine::Session, &Call, Option<usize>) -> Result<(Answer, Arrays), CallErr>;

/// 答えを JSON の結果と型の答えに分ける（型の答えなら JSON の値は null）
#[cfg(not(target_arch = "wasm32"))]
fn split_answer(
    r: Result<(Answer, Arrays), CallErr>,
) -> (Result<(Value, Arrays), CallErr>, Option<Answer>) {
    match r {
        Ok((Answer::Json(v), a)) => (Ok((v, a)), None),
        // 文のままの JSON（前もって作ったカタログの一覧）は読んで渡す
        Ok((t @ Answer::Text(_), a)) => (t.into_json().map(|v| (v, a)).map_err(Into::into), None),
        // 解析の結果は、図が型を読むまで JSON も添える
        Ok((Answer::Analysis(t), a)) => match t.to_json() {
            Ok(v) => (Ok((v, a)), Some(Answer::Analysis(t))),
            Err(e) => (Err(e.into()), None),
        },
        Ok((t, a)) => (Ok((Value::Null, a)), Some(t)),
        Err(e) => (Err(e), None),
    }
}

/// 何を受ける Worker か（Web Worker の中でも同じ呼び出しを使う）
#[derive(Clone, Copy)]
pub enum Kind {
    /// serve と同じ要求（系はプロセスに 1 つ）
    Main,
    /// 下書き（[`Worker::preview`]）
    Preview,
    /// カタログ（[`Worker::catalog`]。Web 版は下書きと同じ Web Worker で回す）
    Catalog,
    /// テスト用の呼び出し
    #[cfg(test)]
    Test(CallFn),
}

impl Kind {
    fn call(self) -> CallFn {
        match self {
            Kind::Main => main_call,
            Kind::Preview | Kind::Catalog => preview_call,
            #[cfg(test)]
            Kind::Test(f) => f,
        }
    }

    /// Web Worker へ渡す番号（`entry::init`）。言語の位 `LANG_JA` は足さない
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    fn code(self) -> u8 {
        match self {
            Kind::Preview | Kind::Catalog => 1,
            _ => 0,
        }
    }

    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    fn from_code(c: u8) -> Kind {
        if c == 1 {
            Kind::Preview
        } else {
            Kind::Main
        }
    }
}

fn main_call(
    sess: &lensbench_engine::Session,
    c: &Call,
    t: Option<usize>,
) -> Result<(Answer, Arrays), CallErr> {
    match c {
        // 型を付けていない method は JSON の口で（params を写さない）
        Call::Json { method, params } => sess.call_answer(method, params, t),
        c => sess.request(c.clone(), t),
    }
    .map_err(Into::into)
}

fn preview_call(
    sess: &lensbench_engine::Session,
    c: &Call,
    t: Option<usize>,
) -> Result<(Answer, Arrays), CallErr> {
    match c {
        Call::Json { method, params } => {
            preview_json(method, params, t).map(|(v, a)| (Answer::Json(v), a))
        }
        // 組合せの図の下書き（系をファイルから読む。読み込んだ系は変えない）
        Call::Preview { load, layout } => sess
            .preview(load, layout)
            .map(|a| (a, Vec::new()))
            .map_err(Into::into),
        // カタログの一覧・ユーザーカタログの一覧と変更（読み込んだ系は要らない）
        c @ (Call::Glasses(_)
        | Call::Lenses(_)
        | Call::CatalogSearch(_)
        | Call::CatalogItems { .. }
        | Call::CatalogEdit(_)
        | Call::CatalogFill(_)
        | Call::CadStep(_)
        | Call::CatalogStep(_)) => sess
            .catalog_answer(c)
            .map(|a| (a, Vec::new()))
            .map_err(Into::into),
        c => Err(format!("{} is not available for drafts", c.method()).into()),
    }
}

fn preview_json(m: &str, p: &Value, _: Option<usize>) -> Result<(Value, Arrays), CallErr> {
    match m {
        // カタログのフォルダの様子（Web 版の画面はメーカーのデータを持たないので、こちらで調べる）
        "folders" => Ok((folders(p), Vec::new())),
        // 開くファイルが組合せを同梱しているか（画面のスレッドで丸ごと読まない）
        "doc_peek" if p["also"].is_array() => Ok((open_merged(p), Vec::new())),
        "add_states" => add_states(p).map(|v| (v, Vec::new())).map_err(Into::into),
        "doc_peek" => doc_peek(p).map(|v| (v, Vec::new())).map_err(Into::into),
        _ => Err(format!("{m} is not available for drafts").into()),
    }
}

/// `folders` {glass_dirs, lens_dirs}: {agf: ガラスのフォルダの AGF の名前, missing: 見つからないフォルダ}
fn folders(p: &Value) -> Value {
    let list = |k: &str| -> Vec<String> {
        p[k].as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    };
    let (glass, lens) = (list("glass_dirs"), list("lens_dirs"));
    let missing: Vec<&String> = glass
        .iter()
        .chain(&lens)
        .filter(|d| !lensbench_core::vfs::is_dir(d))
        .collect();
    serde_json::json!({ "agf": agf_names(&glass), "missing": missing })
}

/// フォルダの並びにある AGF の名前（拡張子なし、重なりは前のもの、名前の順）
pub fn agf_names(dirs: &[String]) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for d in dirs {
        let Ok(rd) = lensbench_core::vfs::read_dir(d) else {
            continue;
        };
        for p in rd {
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("agf")) {
                if let Some(n) = p.file_stem().and_then(|x| x.to_str()) {
                    if !v.iter().any(|x| x.eq_ignore_ascii_case(n)) {
                        v.push(n.to_string());
                    }
                }
            }
        }
    }
    v.sort_by_key(|x| x.to_ascii_uppercase());
    v
}

#[test]
fn folders_of_test_glass() {
    let d = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/glass").to_string();
    let v = folders(&serde_json::json!({
        "glass_dirs": [d.clone(), d],
        "lens_dirs": ["/no/such/dir"],
    }));
    let agf: Vec<&str> = v["agf"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(agf.contains(&"SCHOTT"), "{v}");
    let mut w = agf.clone();
    w.dedup();
    assert_eq!(agf, w);
    assert_eq!(v["missing"], serde_json::json!(["/no/such/dir"]));
}

/// 試験用: 返事を受け取らずに待たせる（読み込み中の画面を時間に頼らずに見る）
#[cfg(any(test, feature = "testing"))]
#[derive(Clone, Copy, PartialEq)]
pub enum Hold {
    Nothing,
    /// 本体の計算だけ（下書きは届く）
    Main,
    /// 下書きだけ（本体の計算は届く）
    Draft,
    All,
}

#[cfg(any(test, feature = "testing"))]
pub static HOLD: Mutex<Hold> = Mutex::new(Hold::Nothing);

pub struct Worker {
    #[cfg(any(test, feature = "testing"))]
    draft: bool,
    tx: Sender<Job>,
    /// 長い要求のスレッド（ネイティブの本体の Worker だけ。無ければ tx）
    tx_long: Option<Sender<Job>>,
    /// カタログの一覧のスレッド（下書きの Worker。品の STEP の取得と互いに待たせない）
    tx_list: Option<Sender<Job>>,
    rx: Receiver<Done>,
    /// 出して、まだ結果を受け取っていない要求の数
    pending: usize,
    /// そのうち解析でないもの（系の読み込み・レイアウトなど。長い要求は除く）
    pending_core: usize,
    /// そのうち長い要求
    pending_long: usize,
    /// 系の読み込みなどを待っている間に出された長い要求（別のスレッドで回るので、先に出した系の変更が
    /// 終わるまで渡さない。渡すと前の系で計算してしまう）
    held: Vec<Job>,
    /// 結果を待っている比べる相手の解析と、その取り下げの印（出した順）
    own: Vec<(Tag, CancelToken)>,
    gen: Arc<AtomicU64>,
    /// 回している解析の中断の印（[`CancelToken`]。解析でない要求・下書きの Worker では None）。
    /// 印は要求ごとに作るので、最適化などの中の解析や別の Worker の計算は止めない
    running: Arc<Mutex<Option<CancelToken>>>,
    /// 実行のパネルの計算の順番待ち
    runs: run_queue::RunQueue,
    /// 長い要求のスレッドの解析の進み具合の番号（[`progress::watch`]。解析のパネルの番号・ほかの文書と重ならない）
    #[cfg(not(target_arch = "wasm32"))]
    long_id: u64,
    /// Web 版: 計算の Web Worker に中断を頼むか。下書きの Worker は使わない
    #[cfg(target_arch = "wasm32")]
    cancels: bool,
    #[cfg(target_arch = "wasm32")]
    remote: remote::Remote,
    /// Web 版: 結果の口（画面が自分で取る一覧 [`page_list`]）
    #[cfg(target_arch = "wasm32")]
    done: Sender<Done>,
    /// 計算の場（ネイティブ。Web 版は計算の Web Worker の中の場）
    #[cfg(not(target_arch = "wasm32"))]
    engine: Engine,
}

/// 1 つの要求を回す（計算のスレッドで）
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
struct Runner {
    call: CallFn,
    engine: Engine,
    threads: Option<usize>,
    cancels: bool,
    /// 今の世代
    cur: Arc<AtomicU64>,
    /// 回している要求の中断の印（スレッドごとに別）
    run_flag: Arc<Mutex<Option<CancelToken>>>,
    /// 実行のパネルの計算の順番待ち
    runs: run_queue::RunQueue,
    /// 長い要求の解析の進み具合の番号（[`Worker::long_id`]）
    long_id: u64,
}

#[cfg(not(target_arch = "wasm32"))]
impl Runner {
    fn run(&self, j: Job) -> Done {
        // この要求の中断の印を置いてから、世代を確かめる（この後に系が変われば印が立つ）。実行のパネルの計算は
        // 系が変わっても続け、利用者が止めたときだけ立つ（[`Worker::stop_run`]。そこまでの結果を返す種類は場の口で止める）
        let run = j.tag.run_kind().is_some_and(|k| !k.keeps_partial());
        let cancels = self.cancels && j.tag.skippable() || run;
        let token = (j.own.clone()).or_else(|| cancels.then(CancelToken::new));
        *self.run_flag.lock_ok() = token.clone();
        if j.withdrawn() || j.tag.skippable() && j.gen != self.cur.load(Ordering::Relaxed) {
            return j.skip();
        }
        // 待っている間に止めた実行は始めない
        if j.run.is_some_and(|n| !self.runs.begin(n, token.clone())) {
            return j.skip();
        }
        let t0 = Instant::now();
        let mut replies = Vec::with_capacity(j.calls.len());
        // 解析は進み具合を結果のパネルに出す（[`progress::analysis`]）
        let ana = match j.tag {
            Tag::Analyze(id) => Some(id),
            Tag::RunAnalysis(_) => Some(self.long_id),
            _ => None,
        };
        for call in j.calls {
            let (result, typed) =
                split_answer(lensbench_core::par::with_cancel(token.as_ref(), || {
                    let f = || (self.call)(&self.engine, &call, self.threads);
                    match ana {
                        Some(id) => progress::watch(Some(id), f),
                        None => f(),
                    }
                }));
            let failed = result.is_err();
            replies.push(Reply {
                method: call.method().to_string(),
                call,
                result,
                typed,
            });
            if failed {
                break;
            }
        }
        let ms = t0.elapsed().as_secs_f64() * 1e3;
        *self.run_flag.lock_ok() = None;
        if j.run.is_some() {
            self.runs.end();
        }
        Done {
            tag: j.tag,
            replies,
            ms,
            skipped: false,
            gen: j.gen,
        }
    }
}

impl Worker {
    /// `repaint` は結果が出たときに呼ぶ（GUI を描き直させる）
    /// `doc` は GUI の文書の番号（Web 版は計算の Web Worker を文書で分け合い、場を文書ごとに持つ）
    pub fn new(
        engine: (Engine, u64),
        threads: Option<usize>,
        repaint: impl Fn() + Send + Sync + 'static,
    ) -> Worker {
        Self::with_call(engine, threads, repaint, true, Kind::Main)
    }

    /// 計算の場（ネイティブ）
    #[cfg(not(target_arch = "wasm32"))]
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// 文書のレイアウト図の下書きとファイルを開く前の下調べ用（`preview`・`doc_peek`・`add_states`。serve の系・順番待ちとは
    /// 別に回すので、解析を回している間も図が出る）
    pub fn preview(engine: (Engine, u64), repaint: impl Fn() + Send + Sync + 'static) -> Worker {
        Self::with_call(engine, None, repaint, false, Kind::Preview)
    }

    /// カタログの一覧と品の要求用（[`Tag::catalog`]）。アプリに 1 つで、頼んだときの文書を閉じても返事が届く
    pub fn catalog(engine: Engine, repaint: impl Fn() + Send + Sync + 'static) -> Worker {
        // 文書の番号（0 から順に付く）と重ならない番号
        let doc = u64::from(u32::MAX);
        Self::with_call((engine, doc), None, repaint, false, Kind::Catalog)
    }

    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
    fn with_call(
        (engine, doc): (Engine, u64),
        threads: Option<usize>,
        repaint: impl Fn() + Send + Sync + 'static,
        cancels: bool,
        kind: Kind,
    ) -> Worker {
        // 文書の番号は Web 版の分け合う Web Worker で使う（ネイティブは場 engine が文書ごと）
        #[cfg(not(target_arch = "wasm32"))]
        let _ = doc;
        #[cfg(any(test, feature = "testing"))]
        let is_draft = !matches!(kind, Kind::Main);
        let (tx, jobs) = channel::<Job>();
        let (done, rx) = channel::<Done>();
        let gen = Arc::new(AtomicU64::new(0));
        let running = Arc::new(Mutex::new(None));
        let runs = run_queue::RunQueue::default();
        #[cfg(not(target_arch = "wasm32"))]
        let long_id = {
            // 上の半分から（解析のパネルの番号は 1 から）
            static NEXT: AtomicU64 = AtomicU64::new(1 << 63);
            NEXT.fetch_add(1, Ordering::Relaxed)
        };
        #[cfg(not(target_arch = "wasm32"))]
        let runner = Runner {
            call: kind.call(),
            engine: engine.clone(),
            threads,
            cancels,
            cur: gen.clone(),
            run_flag: running.clone(),
            runs: runs.clone(),
            long_id,
        };
        // ネイティブは別のスレッドで順に回す（本体の Worker は長い要求のスレッドも）
        #[cfg(not(target_arch = "wasm32"))]
        let (tx_long, tx_list) = {
            let repaint: Arc<dyn Fn() + Send + Sync> = Arc::new(repaint);
            let spawn = |name: &str, jobs: Receiver<Job>, runner: Runner| {
                let (done, repaint) = (done.clone(), repaint.clone());
                std::thread::Builder::new()
                    .name(name.into())
                    .spawn(move || {
                        // 組合せの系はメモリの作業フォルダから読む（work_fs）
                        crate::work_fs::with(|| {
                            for j in jobs {
                                let d = runner.run(j);
                                let skipped = d.skipped;
                                if done.send(d).is_err() {
                                    break;
                                }
                                if !skipped {
                                    repaint();
                                }
                            }
                        })
                    })
                    .expect("cannot start the computation thread");
            };
            // 長い要求のスレッドは本体の Worker と、カタログの Worker（品の STEP の取得）に
            let lane = |name: &str| {
                let (tx, jobs) = channel::<Job>();
                // 長い要求は系が変わっても止めない（止めるのは stop）
                let r = Runner {
                    cancels: false,
                    run_flag: Arc::default(),
                    ..runner.clone()
                };
                spawn(name, jobs, r);
                tx
            };
            let catalog = !matches!(kind, Kind::Main | Kind::Preview);
            let long = (cancels || catalog).then(|| lane("lensbench-worker-long"));
            let list = catalog.then(|| lane("lensbench-worker-list"));
            spawn("lensbench-worker", jobs, runner);
            (long, list)
        };
        #[cfg(target_arch = "wasm32")]
        let (tx_long, tx_list) = (None, None);
        // ブラウザ（wasm）: Web Worker の中で回す（同じ種類の Worker は文書で分け合う）
        #[cfg(target_arch = "wasm32")]
        let remote = remote::Remote::new(
            kind,
            doc,
            threads,
            (jobs, done.clone(), gen.clone(), runs.clone()),
            Box::new(repaint),
        );
        Worker {
            #[cfg(any(test, feature = "testing"))]
            draft: is_draft,
            tx,
            tx_long,
            tx_list,
            rx,
            pending: 0,
            pending_core: 0,
            pending_long: 0,
            held: Vec::new(),
            own: Vec::new(),
            gen,
            running,
            runs,
            #[cfg(not(target_arch = "wasm32"))]
            long_id,
            #[cfg(target_arch = "wasm32")]
            cancels,
            #[cfg(target_arch = "wasm32")]
            remote,
            #[cfg(target_arch = "wasm32")]
            done,
            #[cfg(not(target_arch = "wasm32"))]
            engine,
        }
    }

    /// 1 つの呼び出し
    pub fn send(&mut self, tag: Tag, call: Call) {
        self.send_batch(tag, vec![call]);
    }

    /// 複数の呼び出しを 1 つの要求として順に（途中でエラーになればそこで止める）
    pub fn send_batch(&mut self, tag: Tag, calls: Vec<Call>) {
        if calls.is_empty() {
            return;
        }
        let long = tag.long();
        let core = !tag.skippable() && !long;
        // 系を変えるなら、それより前に出した解析は要らない（待っている分は捨て、回っている分はやめる）
        if tag.changes_system() {
            self.drop_queued();
        }
        let gen = self.gen.load(Ordering::Relaxed);
        let run = tag.run_kind().map(|k| self.runs.push(k));
        let own = matches!(tag, Tag::Compare(..)).then(CancelToken::new);
        if let Some(t) = &own {
            self.own.push((tag.clone(), t.clone()));
        }
        let job = Job {
            tag,
            calls,
            gen,
            run,
            own,
        };
        if long && self.tx_long.is_some() && (self.pending_core > 0 || !self.held.is_empty()) {
            self.held.push(job);
            self.pending += 1;
            self.pending_long += 1;
            return;
        }
        // ブラウザ: 前もって作った一覧のままで足りる要求は、画面が自分で取る
        #[cfg(target_arch = "wasm32")]
        let job = match page_list::ask(job, &self.done, &self.tx, self.remote.repaint()) {
            Ok(()) => {
                self.pending += 1;
                self.pending_core += core as usize;
                self.pending_long += long as usize;
                return;
            }
            Err(j) => j,
        };
        if self.lane(&job.tag).send(job).is_ok() {
            self.pending += 1;
            self.pending_core += core as usize;
            self.pending_long += long as usize;
            // ブラウザ: 要求を Web Worker に渡すのは次のフレームの pump。入力の無いまま（ファイルを落とした
            // だけなど）だと次のフレームが来ず、要求が渡らないまま止まっていた（起動確認で見つけた）
            #[cfg(target_arch = "wasm32")]
            self.remote.wake();
        }
    }

    /// 要求を回すスレッドの順番待ち（Web 版は 1 本だけ）
    fn lane(&self, tag: &Tag) -> &Sender<Job> {
        match tag {
            Tag::Lenses => self.tx_list.as_ref(),
            t if t.long() => self.tx_long.as_ref(),
            _ => None,
        }
        .unwrap_or(&self.tx)
    }

    /// 待たせた長い要求を、系の変更が終わったら渡す（渡せなかった分は数えない）
    fn release_held(&mut self) {
        if self.pending_core > 0 || self.held.is_empty() {
            return;
        }
        for job in std::mem::take(&mut self.held) {
            if self.lane(&job.tag).send(job).is_err() {
                self.pending -= 1;
                self.pending_long -= 1;
            }
        }
    }

    /// 終わった要求（無ければ None）
    pub fn poll(&mut self) -> Option<Done> {
        self.release_held();
        #[cfg(any(test, feature = "testing"))]
        {
            let h = *HOLD.lock().unwrap_or_else(|e| e.into_inner());
            let held = if self.draft { Hold::Draft } else { Hold::Main };
            if h == Hold::All || h == held {
                return None;
            }
        }
        // wasm: Web Worker の結果を受け取り、空いていれば次の要求を渡す
        #[cfg(target_arch = "wasm32")]
        self.remote.pump(self.gen.load(Ordering::Relaxed));
        let mut d = self.rx.try_recv().ok()?;
        self.pending -= 1;
        if d.tag.long() {
            self.pending_long -= 1;
        } else if !d.tag.skippable() {
            self.pending_core -= 1;
        } else if d.gen != self.gen.load(Ordering::Relaxed) {
            // 回している間に系が変わった（古い系の結果、または中断した）
            d.skipped = true;
            d.replies.clear();
        }
        // 取り下げた要求の結果も捨てる（同じ印の要求は出した順に終わる）
        if let Some(i) = self.own.iter().position(|x| x.0 == d.tag) {
            if self.own.remove(i).1.is_cancelled() {
                d.skipped = true;
                d.replies.clear();
            }
        }
        Some(d)
    }

    /// 今の計算の世代（系を変える要求を出すたび・[`Worker::drop_queued`] で増える）
    pub fn gen(&self) -> u64 {
        self.gen.load(Ordering::Relaxed)
    }

    /// 何か待っている（長い要求も）
    pub fn busy(&self) -> bool {
        self.pending > 0
    }

    /// 待っている要求の数（下の行の「計算中（n）」）
    pub fn pending(&self) -> usize {
        self.pending
    }

    /// 長い要求（最適化など）のほかに待っている
    pub fn busy_short(&self) -> bool {
        self.pending > self.pending_long
    }

    /// 解析でない要求（系の読み込み・レイアウトなど）を待っている
    pub fn busy_core(&self) -> bool {
        self.pending_core > 0
    }

    /// 実行のパネルの計算 k を止める（ほかの種類の実行・カードの解析は止めない）。待っている実行は始めずに取り下げる
    pub fn stop_run(&self, k: RunKind) -> run_queue::Stop {
        let r = self.runs.stop(k);
        if r == run_queue::Stop::Asked {
            progress::stop(self, k);
        }
        r
    }

    /// 長い要求のスレッドの解析の進み具合の番号
    #[cfg(not(target_arch = "wasm32"))]
    pub fn long_id(&self) -> u64 {
        self.long_id
    }

    /// 比べる相手の解析（[`Tag::Compare`]）のうち f に当てはまるものを取り下げる: 待っていれば回さず、回していれば
    /// 途中でやめるよう頼む。結果は捨てた扱い（[`Done::skipped`]）で届く。ほかの解析は止めない
    pub fn withdraw(&self, f: impl Fn(&Tag) -> bool) {
        let mut any = false;
        for (_, t) in (self.own.iter()).filter(|x| !x.1.is_cancelled() && f(&x.0)) {
            t.cancel();
            any = true;
        }
        // Web 版: 回している要求なら、計算の Web Worker の見張りに頼む
        #[cfg(target_arch = "wasm32")]
        if any {
            self.remote.cancel_withdrawn();
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = any;
    }

    /// 待っている解析を捨て、回している解析には途中でやめるよう頼む（結果は [`Worker::poll`] で捨てる）。
    /// 系を変える要求（[`Tag::changes_system`]）を出すときは自動で呼ぶ
    pub fn drop_queued(&self) {
        let r = self.running.lock_ok();
        self.gen.fetch_add(1, Ordering::Relaxed);
        if let Some(t) = r.as_ref() {
            t.cancel();
        }
        // Web 版: 計算の Web Worker の見張りに頼む（スレッドありの版だけ）
        #[cfg(target_arch = "wasm32")]
        if self.cancels {
            self.remote.cancel_running();
        }
    }
}

/// 最適化・公差・差し替え探索・解析の進み具合と停止
pub mod progress;
pub mod run_queue;

/// Worker に渡す番号の上の位: 誤りの文を日本語で（[`lensbench_core::i18n`]）
#[cfg(target_arch = "wasm32")]
const LANG_JA: u8 = 0x80;

/// Web Worker の中（計算の側）。lensbench-web の `worker_init`・`worker_call` から呼ぶ。
/// 共通の計算の場（home）は入口が持ち、呼ぶたびに渡す
#[cfg(target_arch = "wasm32")]
pub mod entry {
    use super::*;
    use crate::wire::{Body, Request, Response};
    use lensbench_core::vfs::sync;
    use std::cell::Cell;

    thread_local! {
        static KIND: Cell<u8> = const { Cell::new(0) };
    }

    /// 何を受けるか（[`Kind::code`]、上の位 [`LANG_JA`] は誤りの文の言語）
    pub fn init(code: u8) {
        crate::panics::install();
        tell_panics();
        // 誤りの文の訳の表（この Web Worker の wasm は画面と別のメモリ）
        lensbench_lang::register();
        lensbench_core::i18n::set_lang(if code & LANG_JA != 0 {
            lensbench_core::i18n::Lang::Ja
        } else {
            lensbench_core::i18n::Lang::En
        });
        KIND.with(|k| k.set(code & !LANG_JA));
    }

    thread_local! {
        /// 計算の Web Worker のスレッドか（[`init`] を呼んだスレッド。rayon のスレッドは別）
        static COMPUTE: Cell<bool> = const { Cell::new(false) };
    }

    /// panic の文を画面に渡す（`{error: "panic: …"}`）。この後 Web Worker は止まり、画面は文を添えて「計算が止まった」と
    /// 出す（渡さないと wasm の「unreachable」しか届かない）。rayon のスレッドの panic は渡さない（親が画面でない）
    fn tell_panics() {
        COMPUTE.with(|c| c.set(true));
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            prev(info);
            if !COMPUTE.with(Cell::get) {
                return;
            }
            let g = js_sys::global();
            let msg = js_sys::Object::new();
            let t = format!("panic: {}", crate::panics::text(info));
            let _ = js_sys::Reflect::set(&msg, &"error".into(), &t.into());
            if let Some(f) = js_sys::Reflect::get(&g, &"postMessage".into())
                .ok()
                .and_then(|f| wasm_bindgen::JsCast::dyn_into::<js_sys::Function>(f).ok())
            {
                let _ = f.call1(&g, &msg);
            }
        }));
    }

    /// 回している要求の番号（0 は無し）・その要求の中断の印・文書。計算のスレッドと見張りのスレッド（[`cancel`]・
    /// [`stop`]、スレッドありの版だけ。メモリを共有する）で、この鍵を取って「回している要求だけを止める」を確かにする
    #[allow(clippy::type_complexity)]
    static CUR: std::sync::Mutex<(u32, Option<CancelToken>, u64)> =
        std::sync::Mutex::new((0, None, 0));

    fn cur() -> std::sync::MutexGuard<'static, (u32, Option<CancelToken>, u64)> {
        CUR.lock_ok()
    }

    /// 文書 0 のほかの、文書ごとの計算の場（初めての要求で作る。文書 0 は入口が渡す共通の場 home）。
    /// 計算の Web Worker は GUI の文書で分け合う（wasm のメモリを文書の数だけ持たない）
    static DOCS: std::sync::Mutex<Vec<(u64, Engine)>> = std::sync::Mutex::new(Vec::new());

    /// 文書 doc の計算の場
    fn engine(home: &Engine, doc: u64) -> Engine {
        if let Some(e) = existing(home, doc) {
            return e;
        }
        let e = Arc::new(lensbench_engine::Session::with_scope(
            home.files().clone(),
            home.scope().clone(),
        ));
        DOCS.lock_ok().push((doc, e.clone()));
        e
    }

    /// 文書 doc の場があれば（作らない。見張りが訊く文書は閉じたばかりのことがある）
    fn existing(home: &Engine, doc: u64) -> Option<Engine> {
        if doc == 0 {
            return Some(home.clone());
        }
        DOCS.lock_ok()
            .iter()
            .find(|x| x.0 == doc)
            .map(|x| x.1.clone())
    }

    /// 閉じた文書の場を捨てる（共通の場は残る）
    fn close(docs: &[u64]) {
        DOCS.lock_ok().retain(|x| !docs.contains(&x.0));
    }

    /// 見張りのスレッドから: 要求 id を回していれば、解析に途中でやめるよう頼む
    pub fn cancel(id: u32) {
        let c = cur();
        if c.0 == id && id != 0 {
            if let Some(t) = &c.1 {
                t.cancel();
            }
        }
    }

    /// 見張りのスレッドから: 要求 id を回していれば、最適化（what = "optimize"）・公差（"tolerance"）・
    /// 差し替え探索（"swap"）を止める（そこまでの結果を返す）。止めるのはその要求の文書の場のものだけ
    pub fn stop(home: &Engine, id: u32, what: &str) {
        let c = cur();
        if c.0 != id || id == 0 {
            return;
        }
        let Some(e) = existing(home, c.2) else {
            return;
        };
        match what {
            "optimize" => e.optimize_cancel(),
            "tolerance" => e.tolerance_cancel(),
            "swap" => e.swap_cancel(),
            // 実行のパネルの解析
            _ => {
                if let Some(t) = &c.1 {
                    t.cancel();
                }
            }
        }
    }

    /// 見張りのスレッドから: 回している要求の文書の、最適化・公差・差し替え探索の進み具合（[`super::progress`] の形の
    /// JSON に、どの要求かの "id" とどの文書かの "doc"）
    pub fn progress(home: &Engine) -> String {
        let (id, doc) = {
            let c = cur();
            (c.0, c.2)
        };
        let e = existing(home, doc);
        let e = e.as_deref();
        serde_json::json!({
            "id": id,
            "doc": doc,
            "optimize": e.and_then(|e| e.optimize_progress()),
            "tolerance": e.and_then(|e| e.tolerance_progress()),
            "swap": e.and_then(|e| e.swap_progress()),
            "analysis": super::progress::analysis_here(),
        })
        .to_string()
    }

    /// 同梱の束を取りに行った時間・展開して置き場に入れた時間 [ms]（[`set_boot`]）
    static BOOT: std::sync::Mutex<[f64; 2]> = std::sync::Mutex::new([0.0; 2]);

    /// 始まったときに同梱の束にかかった時間 [ms]（取りに行く、展開して置き場に入れる）を残す。返事に付けて画面に渡す
    pub fn set_boot(ms: [f64; 2]) {
        *BOOT.lock_ok() = ms;
    }

    fn boot() -> [f64; 2] {
        *BOOT.lock_ok()
    }

    /// 要求（[`Request`] のバイト列）を回して、結果（[`Response`]）を返す
    pub fn call(home: &Engine, b: &[u8]) -> Vec<u8> {
        let q = match Request::decode(b) {
            Ok(q) => q,
            Err(e) => {
                return Response {
                    id: 0,
                    results: vec![Err(e.into())],
                    ms: 0.0,
                    boot: boot(),
                    files: Vec::new(),
                }
                .encode()
            }
        };
        let main = KIND.with(Cell::get) == Kind::Main.code();
        close(&q.close);
        let e = engine(home, q.doc);
        // この要求の中断の印（見張りは番号が合うときだけ印を立てる）
        let token = main.then(CancelToken::new);
        if main {
            *cur() = (q.id, token.clone(), q.doc);
        }
        // 画面の側で変わったファイルを当ててから回す（当てた分は返さない）
        for (p, b) in q.files {
            sync::apply(&p, b);
        }
        let seq = sync::seq();
        let call = Kind::from_code(KIND.with(Cell::get)).call();
        let t0 = Instant::now();
        let mut results = Vec::with_capacity(q.calls.len());
        for c in &q.calls {
            // Web Worker の外へは JSON で渡す（3D のレイアウト図だけ型のバイト列、[`Body`]）
            // 主の Worker の要求は解析の進み具合を見張りへ出す（[`super::progress::watch`]）
            let r = lensbench_core::par::with_cancel(token.as_ref(), || {
                let f = || call(&e, c, q.threads);
                if main {
                    super::progress::watch(None, f)
                } else {
                    f()
                }
            })
            .and_then(|(a, arrays)| Ok((Body::of(a)?, arrays)));
            let failed = r.is_err();
            results.push(r);
            if failed {
                break;
            }
        }
        let ms = t0.elapsed().as_secs_f64() * 1e3;
        if main {
            *cur() = (0, None, 0);
        }
        let files = sync::changes_since(seq)
            .into_iter()
            .map(|(p, b, _)| (p, b))
            .collect();
        Response {
            id: q.id,
            results,
            ms,
            boot: boot(),
            files,
        }
        .encode()
    }
}

/// 画面の側: 置き場のこの版より後の変更を、計算の Web Worker に渡す（それまでは Worker も持っている見本）。
/// 起動の前に 1 回（画面の `start_web`）
#[cfg(target_arch = "wasm32")]
pub fn set_sync_base(seq: u64) {
    remote::BASE.with(|b| b.set(Some(seq)));
}

#[cfg(target_arch = "wasm32")]
pub mod page_list;
/// 画面の側: Web Worker（`worker.js`、中は同じ wasm）に要求を 1 つずつ渡す。同じ種類（[`Kind`]）の Worker は
/// GUI の文書で 1 つの Web Worker を分け合い、文書ごとの要求の列から順番に渡す（中は文書ごとに場を持つ、
/// [`super::entry`]。Web Worker を文書ごとに増やすと wasm のメモリが文書の数だけ要る）
#[cfg(target_arch = "wasm32")]
mod remote;

#[cfg(test)]
#[path = "worker_tests.rs"]
mod tests;
