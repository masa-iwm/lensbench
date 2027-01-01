//! 実行（最適化・ズーム軌跡・フォーカスカーブ・熱の構成）の結果の型。serve はこの型を JSON にし、GUI・CLI・Python は同じ型で読む
//! （鍵の綴りをコンパイラが見る。JSON の鍵の並びはフィールドの並び）。差し替え探索の結果は [`crate::swap`] の
//! [`SwapReply`](crate::swap::SwapReply)、公差は [`crate::tolerance::ToleranceReport`]
use std::collections::BTreeMap;

use lensbench_project::motions::Motion;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// マルチコンフィグの表の行
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ConfigRow {
    /// パラメータの名前（set と同じ: `3.t`・`G1.shift` など）
    pub param: String,
    /// 構成ごとの値（NaN は JSON の null）
    #[serde(deserialize_with = "nan_for_null")]
    pub values: Vec<f64>,
    /// 材料の行（`N.material`）の材料の名前。values はこの番号（0 始まり）。ほかの行は空で、省く
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    pub picks: Vec<ConfigPick>,
}

impl ConfigRow {
    /// 系 s のマルチコンフィグの表の行（表が無ければ空）
    pub fn of(s: &lensbench_core::System) -> Vec<ConfigRow> {
        let Some(c) = s.configs() else {
            return Vec::new();
        };
        (c.rows.iter())
            .map(|r| ConfigRow {
                param: s.param_name(r.param),
                values: r.values.clone(),
                names: r.names.clone(),
                picks: r.picks.clone(),
            })
            .collect()
    }
}

/// 構成のピックアップ（core の型をそのまま）
pub use lensbench_core::configs::ConfigPick;

/// serde_json は NaN を null に書くので、読むときは null を NaN に戻す
fn nan_for_null<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<f64>, D::Error> {
    let v = Vec::<Option<f64>>::deserialize(d)?;
    Ok(v.into_iter().map(|x| x.unwrap_or(f64::NAN)).collect())
}

fn nan_for_null_1<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.unwrap_or(f64::NAN))
}

/// 最適化（optimize）の結果
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OptimizeView {
    /// 変数の名前
    pub names: Vec<String>,
    /// 変数の初めの値・最適化した値
    #[serde(deserialize_with = "nan_for_null")]
    pub x0: Vec<f64>,
    #[serde(deserialize_with = "nan_for_null")]
    pub x: Vec<f64>,
    /// 変数の初めの値を、`own` と同じ書き方にしたもの
    #[serde(deserialize_with = "nan_for_null")]
    pub own0: Vec<f64>,
    /// 最適化した値を、名前の指す面・空気だけの値にしたもの（光の進む向きで書き、合わさったほかの間隔を除く。プロジェクトの
    /// その項目に書ける値で、x と違い、どの状態の値かによらない）
    #[serde(deserialize_with = "nan_for_null")]
    pub own: Vec<f64>,
    /// 変数の効く構成の番号（渡した構成の順で 1 から。すべての構成なら null）。構成で初めの値が違う変数は、値の同じ構成ごとに
    /// 分かれて、同じ名前で並ぶ
    pub configs: Vec<Option<Vec<usize>>>,
    /// 読み込んだ系の構成に効く変数か（外して空気で残した玉の厚さは、玉が無いので false）
    pub applicable: Vec<bool>,
    /// 読み込んだ系に当てたか
    pub applied: bool,
    /// スポットの大きさの単位（ふつうは mm、アフォーカルは角度の単位。状態で違えば空）
    #[serde(default)]
    pub spot_unit: String,
    #[serde(deserialize_with = "nan_for_null_1")]
    pub merit0: f64,
    #[serde(deserialize_with = "nan_for_null_1")]
    pub merit: f64,
    /// 反復ごとの評価関数の値（初期値を含む）
    #[serde(deserialize_with = "nan_for_null")]
    pub history: Vec<f64>,
    pub iterations: usize,
    pub evals: usize,
    /// 止まった理由（converged・small_step・no_progress・max_iter・jacobian_failed・cancelled）
    pub stop: String,
    /// 項ごとの値（既定の評価関数の項が先）
    pub terms: Vec<TermValue>,
    pub notes: Vec<String>,
    /// 大域の探索（starts が 2 以上）の結果
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub global_search: Option<GlobalView>,
    /// Hammer（hammer）の結果
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hammer: Option<HammerView>,
    /// ガラスの置き換え（glass）の結果
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glass: Option<GlassView>,
    /// どの面を非球面にするかの探索（best_asphere）の結果
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best_asphere: Option<AsphereView>,
}

/// どの面を非球面にするかの探索の結果（[`OptimizeView::best_asphere`]）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AsphereView {
    /// 球面のままの評価関数
    #[serde(deserialize_with = "nan_for_null_1")]
    pub base_merit: f64,
    /// 候補の面
    pub surfaces: Vec<usize>,
    /// (面, 段) ごとの結果（評価関数の良い順。追跡できなかったものは後ろで merit は null、note に理由）
    pub tries: Vec<AsphereTryView>,
}

/// (面, 段) の結果
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AsphereTryView {
    pub surface: usize,
    /// 段（0 は円錐係数だけ、L は r⁴ から L 個の偶数次の係数まで）
    pub level: usize,
    #[serde(deserialize_with = "nan_for_null_1")]
    pub merit: f64,
    /// 足した変数の名前（"5.k"・"5.a4" …）と最適化の後の値
    pub added: Vec<(String, f64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl AsphereView {
    /// 探索の結果から
    pub fn from_result(a: &lensbench_optim::AsphereResult) -> AsphereView {
        AsphereView {
            base_merit: a.base_merit,
            surfaces: a.surfaces.clone(),
            tries: a
                .tries
                .iter()
                .map(|t| AsphereTryView {
                    surface: t.surface,
                    level: t.level,
                    merit: t.merit,
                    added: t.added.clone(),
                    note: t.note.clone(),
                })
                .collect(),
        }
    }
}

/// 大域の探索の結果（[`OptimizeView::global_search`]）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GlobalView {
    /// 回した始点の数・追跡できずに捨てた数
    pub ran: usize,
    pub failed: usize,
    /// 止めたので始めなかった始点の数（ran・failed のどちらにも数えない）
    #[serde(default)]
    pub skipped: usize,
    /// 最良の解の始点の番号（0 は今の値）
    pub best_start: usize,
    /// 残した解（評価関数の良い順。x は変数の並び）
    pub solutions: Vec<SolutionView>,
}

/// Hammer の結果（[`OptimizeView::hammer`]）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HammerView {
    /// 終えた回りの数
    pub rounds: usize,
    /// 回した試しの数（今の値からの試し 0 を含む）・追跡できずに捨てた数
    pub tried: usize,
    pub failed: usize,
    /// 今の解を入れ替えた回りの数・最良の解へ戻った数
    pub accepted: usize,
    pub restarts: usize,
    /// 最良の解の試しの番号（0 は今の値から）
    pub best_trial: usize,
    /// 最良の評価関数の値の移り（試し 0 と終えた回りごと）
    #[serde(deserialize_with = "nan_for_null")]
    pub history: Vec<f64>,
    /// 止まった理由（rounds・time・cancelled・no_vars）
    pub end: String,
    /// 経過 [s]
    #[serde(deserialize_with = "nan_for_null_1")]
    pub elapsed: f64,
    /// 残した解（評価関数の良い順。start は試しの番号、x は変数の並び）
    pub solutions: Vec<SolutionView>,
}

impl HammerView {
    /// Hammer の結果から
    pub fn from_result(h: &lensbench_optim::HammerResult) -> HammerView {
        HammerView {
            rounds: h.rounds,
            tried: h.tried,
            failed: h.failed,
            accepted: h.accepted,
            restarts: h.restarts,
            best_trial: h.best_trial,
            history: h.history.clone(),
            end: h.end.as_str().to_string(),
            elapsed: h.elapsed,
            solutions: h
                .solutions
                .iter()
                .map(|s| SolutionView {
                    start: s.start,
                    merit: s.merit,
                    x: s.x.clone(),
                })
                .collect(),
        }
    }
}

/// 大域の探索で残した解
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SolutionView {
    pub start: usize,
    #[serde(deserialize_with = "nan_for_null_1")]
    pub merit: f64,
    #[serde(deserialize_with = "nan_for_null")]
    pub x: Vec<f64>,
}

/// ガラスの置き換えの結果（[`OptimizeView::glass`]）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GlassView {
    /// 置き換えた面（置き換えた順）
    pub changes: Vec<GlassChangeView>,
    /// 置き換える面ごとの最後の材料 (面, 名前)。マルチコンフィグでは最初の構成の材料
    pub materials: Vec<(usize, String)>,
    /// 最後の材料が構成で違う面の、構成ごとの材料 (面, 名前の並び)。無ければ省く
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub config_materials: Vec<(usize, Vec<String>)>,
    /// 置き換えで 0 にした、変数でない屈折率のずれ・分散の変化 (名前 "5.dn" など, 前の値)。無ければ省く
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reset: Vec<(String, f64)>,
    /// 評価した候補の数
    pub tried: usize,
    /// 置き換える前（最適化の後）の評価関数の値
    #[serde(deserialize_with = "nan_for_null_1")]
    pub merit_before: f64,
}

/// 1 つの面の置き換え
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GlassChangeView {
    pub surface: usize,
    pub from: String,
    pub to: String,
    #[serde(deserialize_with = "nan_for_null_1")]
    pub target_nd: f64,
    #[serde(deserialize_with = "nan_for_null_1")]
    pub target_vd: f64,
    #[serde(deserialize_with = "nan_for_null_1")]
    pub nd: f64,
    #[serde(deserialize_with = "nan_for_null_1")]
    pub vd: f64,
    #[serde(deserialize_with = "nan_for_null_1")]
    pub merit: f64,
    /// 置き換えた構成（問題に渡した構成の順で 1 から。面の材料が構成で違うときの組）。すべての構成なら省く
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configs: Option<Vec<usize>>,
}

impl GlassView {
    /// 置き換えの記録から
    pub fn from_run(g: &crate::dls_spec::GlassRun) -> GlassView {
        GlassView {
            changes: g
                .changes
                .iter()
                .map(|c| GlassChangeView {
                    surface: c.surface,
                    from: c.from.clone(),
                    to: c.to.clone(),
                    target_nd: c.target_nd,
                    target_vd: c.target_vd,
                    nd: c.nd,
                    vd: c.vd,
                    merit: c.merit,
                    configs: c
                        .configs
                        .as_ref()
                        .map(|v| v.iter().map(|k| k + 1).collect()),
                })
                .collect(),
            materials: g.materials.clone(),
            config_materials: g.config_materials.clone(),
            reset: g.reset.clone(),
            tried: g.tried,
            merit_before: g.merit_before,
        }
    }
}

impl GlobalView {
    /// 大域の探索の結果から
    pub fn from_result(g: &lensbench_optim::GlobalResult) -> GlobalView {
        GlobalView {
            ran: g.ran,
            failed: g.failed,
            skipped: g.skipped,
            best_start: g.best_start,
            solutions: g
                .solutions
                .iter()
                .map(|s| SolutionView {
                    start: s.start,
                    merit: s.merit,
                    x: s.x.clone(),
                })
                .collect(),
        }
    }
}

/// 評価関数の項の値（最適化の前と後）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TermValue {
    /// 既定の評価関数の項か
    pub default: bool,
    #[serde(deserialize_with = "nan_for_null_1")]
    pub value0: f64,
    #[serde(deserialize_with = "nan_for_null_1")]
    pub value: f64,
    /// 値の意味（目標のある項は量そのもの quantity、ない項は √Σr² の rms）
    pub value_kind: String,
    /// 評価関数への寄与 [%]（最適化の前・後。重みを掛けた残差の 2 乗の和の割合、OpticStudio の % Contrib）
    #[serde(default)]
    pub contrib0: f64,
    #[serde(default)]
    pub contrib: f64,
    /// 瞳の光線を並べる項の、最適化の後の光線の数
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rays: Option<RayCount>,
}

/// 項の光線の数（全部・蹴られた・止まった）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RayCount {
    pub total: usize,
    pub vignetted: usize,
    pub stopped: usize,
}

/// ズーム軌跡（zoom）の結果。点ごとの変数の値は点の `vars` の名前の鍵（[`ZoomPoint::extra`]）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ZoomView {
    /// 近軸量（efl・pmag）
    pub quantity: String,
    /// 像の評価関数（spot・wavefront）
    pub merit_kind: String,
    /// スポットの大きさの単位（ふつうは mm、アフォーカルは角度の単位。状態で違えば空）
    #[serde(default)]
    pub spot_unit: String,
    /// 解いたパラメータの名前
    pub vars: Vec<String>,
    pub path: Vec<ZoomPoint>,
    pub warnings: Vec<String>,
    /// 読み込んだ後の変更を当てなかった説明（serve）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

/// ズーム軌跡の点
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ZoomPoint {
    /// 状態の間の位置（k 番目の状態は k、1 始まり。間は k + 割合）
    pub pos: f64,
    /// 状態の名前（間の点は None）
    pub state: Option<String>,
    pub target: Option<f64>,
    /// 像の評価関数の値（NaN は null）
    #[serde(deserialize_with = "nan_for_null_1")]
    pub merit: f64,
    /// 止まった理由（解けなかった点は failed）
    pub stop: String,
    /// 解けなかった理由
    pub error: Option<String>,
    pub iterations: usize,
    /// 変数（[`ZoomView::vars`] の並び）の値を、名前の指す面・空気だけの値にしたもの（[`OptimizeView::own`] と同じ書き方）
    #[serde(deserialize_with = "nan_for_null")]
    pub own: Vec<f64>,
    /// 近軸量（`quantity` の名前の鍵）と変数の値（変数の名前の鍵。面の表の値）
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

/// フォーカスカーブ（focus_curve）の結果
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FocusView {
    /// 作った動き（`motions` に入れる形）
    pub motion: Motion,
    /// 動かす量（`vars` と `linked` の順）
    pub moved: Vec<String>,
    /// ズームの動きの名前（無ければ null）
    pub zoom: Option<String>,
    /// ズームの位置ごとのカーブ（ズームの動きが無ければ 1 つ）
    pub curves: Vec<FocusCurve>,
    /// スポットの大きさの単位（ふつうは mm、アフォーカルは角度の単位。状態で違えば空）
    #[serde(default)]
    pub spot_unit: String,
    /// 同じ物体距離での、群の移動のズームによる違いの最大 [mm]（量ごと。ズームの動きがあるときだけ）
    pub zoom_spread: BTreeMap<String, f64>,
    /// 解けないので表から外した物体距離の数
    pub skipped: usize,
    /// 注意
    pub notes: Vec<String>,
}

/// 1 つのズームの位置のカーブ
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FocusCurve {
    /// ズームの位置（ズームの動きが無ければ null）
    pub zoom: Option<f64>,
    /// 遠い方からの点
    pub points: Vec<FocusPoint>,
}

/// 表の点か、点の真ん中
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FocusPoint {
    /// 物体距離 [mm]（null は無限遠）
    pub at: Option<f64>,
    /// 表の点（false は点の真ん中の、補間の確かめ）
    pub in_table: bool,
    /// 動かす量の値（`moved` の順）
    pub values: Vec<f64>,
    /// 近軸倍率（物体が無限遠なら null）
    pub pmag: Option<f64>,
    /// 焦点距離 [mm]（決まらなければ null）
    pub efl: Option<f64>,
    /// カーブの初めの点の最大の視野と同じ近軸像高を見る、物体側の半画角 [deg]
    pub half_angle: Option<f64>,
    /// ブリージング: 同じ画角の物の像の大きさ（近軸）の、カーブの初めの点との比 − 1
    pub breathing: Option<f64>,
    /// 全長（面 1 から像面）[mm]
    pub total_track: Option<f64>,
    /// 軸上の実効 F 値（実光線）
    pub wfno: Option<f64>,
    /// 最大の視野の周辺光量の、軸上に対する比（表の点だけ。軸外の視野が無ければ null）
    pub illumination: Option<f64>,
    /// 像の評価関数の値（評価できなければ null）
    pub merit: Option<f64>,
    /// 像が一番よくなる像面までのずれ [mm]（正は後ろ。測れなければ null）
    pub defocus: Option<f64>,
}

/// 熱の構成（thermal）の結果。構成 1 が今の系で、2 から与えた温度の順
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ThermalView {
    pub configs: Vec<ThermalPoint>,
    /// 使った鏡筒の線膨張係数 [1e-6/°C]（指定しなければ null で、空気の間隔は伸びない）
    #[serde(default)]
    pub housing_tce: Option<f64>,
    /// マルチコンフィグの表（構成ごとの温度・気圧・曲率・厚さなど）
    pub rows: Vec<ConfigRow>,
    pub warnings: Vec<String>,
}

/// 熱の構成の 1 つの構成（主波長）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ThermalPoint {
    /// 温度 [°C]
    pub temperature: f64,
    /// 気圧 [atm]
    pub pressure: f64,
    /// 焦点距離（アフォーカルなら null）
    #[serde(deserialize_with = "nan_for_null_1")]
    pub efl: f64,
    /// 作動 F 値（実光線から。系のまとめ [`lensbench_core::report::system_data`] の `wfno` と同じ値。アフォーカルなら null）
    #[serde(deserialize_with = "nan_for_null_1")]
    pub wfno: f64,
    /// 像面から近軸の像までの距離（像面の局所 z。像が無限遠なら null）
    #[serde(deserialize_with = "nan_for_null_1")]
    pub focus: f64,
}
