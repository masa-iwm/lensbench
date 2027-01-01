//! 系: 面と系のデータ（波長、視野、絞り、光線エイミング）、近軸量、光線の生成。
//!
//! 流儀は OpticStudio に合わせる（レンズ単位 mm、波長 µm、角度 deg）。
//! - 近軸量: 主波長の y-nu 追跡（展開した軸に沿う。傾き・偏心・座標ブレークは入らず、鏡で向きが反転）
//! - 絞り: 入射瞳径、像側 F 値、物体側 NA、絞り径、近軸作動 F 値、物体側コーン角、物体側テレセントリック
//! - 視野: 角度（方向正接）、物体高、近軸像高、実像高。正規化は半径か矩形。定義済み視野のケラレ係数
//! - 瞳座標: エイミングなしは近軸入射瞳面、エイミングありは絞り面の (px, py)×絞り半径
//! - 無限遠物体の光線は面 1 の頂点を通り視野方向に垂直な面から出る（光路長はそこから数える）

use crate::aim::{aim_lanes, AimFit, AimSol, AimStart};
use crate::batch;
use crate::coating::{self, Coatings, C64};
use crate::error::{Error, Result};
use crate::glass::Glass;
use crate::interp2d::interp_weights;
use crate::math::*;
use crate::projection::Projection;
use crate::surface::{After, Bire, Material, Surface};
use crate::trace::{self, CryKind, PolKind, PolSurf, RayOut, RayStatus, RecEntry, CV3};
use crate::LockExt;
use crate::{invalid, notimpl, par::scoped};
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

/// 入射瞳の位置の上限（これより遠ければ無限遠、物体側テレセントリック）
pub const ENPP_MAX: f64 = 1e10;

/// 視野の解の鍵: 条件・解く波長・目標値のビット
type CondKey = (FieldCond, usize, u64, u64);

/// 実光線エイミングのしまい場所の鍵（物体の向き・点のビットと波長）
type AimKey = ([u64; 3], usize);

#[derive(Debug, Default)]
struct Cache {
    frames: OnceLock<Frames>,
    par: OnceLock<Paraxial>,
    expp: OnceLock<f64>,
    expd: OnceLock<f64>,
    rs: OnceLock<(f64, f64)>,
    /// 実像高・条件で定める視野の解（field_cond.rs）。解けなかったことも覚える
    realh: Mutex<HashMap<CondKey, Result<ObjSpec>>>,
    /// 実光線エイミングの初期値の当てはめ（鍵は物体と波長、aiming.rs。解けなければ None）
    aim_fits: Mutex<HashMap<AimKey, Arc<aiming::AimSeeds>>>,
    /// 絞りの中心に光が届かない視野の、エイミングの基準の光線（鍵は物体と波長。無ければ None）
    aim_pivots: Mutex<HashMap<AimKey, Option<aiming::Pivot>>>,
    /// 実光線エイミングで、絞りの円の格子の解から継続法で解けなかった光線（鍵は物体・波長・正規化した絞りの座標のビット）
    aim_seed_fail: Mutex<std::collections::HashSet<(AimKey, u64, u64)>>,
    /// 理想レンズの物体距離（面ごと。追跡の内側で読むのでロックなし）
    conj: OnceLock<Vec<f64>>,
    /// 面ごとの交点・法線の求め方（追跡の内側の分岐を前計算）。面の形で決まるので、[`Keep`] でも引き継がない
    kinds: OnceLock<Vec<crate::shape::SurfKind>>,
    /// 面ごとの空間の進む向き（[`crate::light_way`]、追跡の内側で光線ごとに作らないため）。面の並びで決まる
    light: OnceLock<crate::light_way::LightWay>,
    /// 追跡の面ごとの準備（[`crate::batch::Plan`]。鍵は (波長, 最後の面, Floating 開口でけるか)。系の座標系で追う分だけ）
    plans: crate::batch::PlanCache,
    /// 像面だけをずらした系の追跡の共有の表（[`crate::focus`]。changed() で外れる）
    pub(crate) focus: Option<crate::focus::FocusShift>,
    /// 瞳の格子の光線と OPD（[`crate::pupil::PupilFunction::trace`]）
    pupils: crate::pupil::PupilCache,
}

/// これ以上の本数で並列に追う
const PAR_MIN_RAYS: usize = 512;
/// 並列のときの 1 タスクあたりの最少本数
const PAR_CHUNK: usize = 256;
/// 実光線エイミングで当てはめの初期値を使う本数（格子の光線を解く分より得になる目安）
const AIM_FIT_MIN: usize = 1024;
/// 頂点の尖った面がある系の瞳を求める主光線の視野 [°]（[`System::cusp_pupil`]）
const CUSP_FIELD_DEG: f64 = 0.01;

/// 系の文書: 利用者が書く値（面・波長・視野・開口・ピックアップ・ソルブ・マルチコンフィグなど）。
/// [`System`] はこれを [`Arc`] で持ち、書き換えは [`System::edit`] を通す（直した後に座標系・近軸量などを作り直す）
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct Prescription {
    pub surfaces: Vec<Surface>,
    pub wavelengths: Vec<f64>,
    pub weights: Vec<f64>,
    pub primary: usize,
    pub fields: Vec<Field>,
    pub field_type: FieldType,
    pub field_norm: FieldNorm,
    pub aperture: (ApertureKind, f64),
    pub telecentric: bool,
    pub aiming: Aiming,
    // 系で使えるガラス（読んだカタログ全体）。系の写し（with_params など）で共有し、変えるときは Arc::make_mut で写す
    pub glasses: Arc<HashMap<String, Glass>>,
    pub temperature: f64,
    pub pressure: f64,
    pub glrs: usize,
    pub ropd: i64,
    /// 瞳のアポダイゼーション（.zmx の GFAC。PSF・MTF の瞳関数の振幅と、スポット・重心・RMS 波面・幾何 MTF・最適化の
    /// RMS の項の光線の重み（スポットは強度、波面の RMS は振幅）。Zernike の当てはめには入れない。[`crate::pupil::Apodization`]）
    #[serde(default, skip_serializing_if = "crate::pupil::Apodization::is_uniform")]
    pub apodization: crate::pupil::Apodization,
    /// 光線エイミングの瞳のずれ・圧縮（OpticStudio の Pupil Shift・Pupil Compress、.zmx の PUSH と RAIM の 10 番目）。
    /// OpticStudio ではエイミングの初めの値で、エイミングなしでは使わず、エイミングありでも収まった光線は変わらない
    /// （2026 R1.01 で実測）。lensbench の追跡も使わず、読み書き・マルチコンフィグの行のために持つ
    #[serde(default, skip_serializing_if = "AimPupil::is_default")]
    pub aim_pupil: AimPupil,
    /// 系の入射偏光（.zmx の POLS）。膜・偏光を入れる解析（MTF・PSF・相対照度の `polarization`）の入射の偏光。既定は偏光なし
    #[serde(default, skip_serializing_if = "InputPolarization::is_default")]
    pub input_pol: InputPolarization,
    /// ガラス置換のテンプレート（.zmx の GSTD）。既定は使わない
    #[serde(default, skip_serializing_if = "GlassTemplate::is_default")]
    pub glass_template: GlassTemplate,
    /// 像空間がアフォーカル（.zmx の FTYP の 7 番目）。波面収差・Zernike・OPD を、射出瞳の位置で主光線に
    /// 垂直な平面（平面波）を基準に測る。スポット・MTF・PSF は角度（[`System::image_point`]、単位は
    /// [`System::afocal_unit`]）で出す
    #[serde(default)]
    pub afocal: bool,
    /// アフォーカル像空間の角度の単位（.zmx の UNIT の値の 6 番目）
    #[serde(default)]
    pub afocal_unit: AfocalUnit,
    /// 定義した視野以外の点のケラレ係数の求め方（既定は連続、OpticStudio と照合するときは OpticStudio）
    #[serde(default)]
    pub vig_interp: VigInterp,
    /// 射影方式: 視野の近軸像高の値と主光線の向きの対応（無限遠の物体は物体側の画角、有限の物体は入射瞳の中心から見た画角に
    /// 当てる）。f は近軸の倍率（[`Paraxial::chief_parimage_per_unit`]）
    #[serde(default, skip_serializing_if = "Projection::is_tan")]
    pub projection: Projection,
    /// 浮動開口（半直径を固定した面・.zmx の FLAP）の外の光線をけるか（既定はける。OpticStudio は半直径を固定した面を
    /// 浮動開口にしてける）。光線エイミングの追跡は開口を見ない
    #[serde(
        default = "crate::configs::yes",
        skip_serializing_if = "crate::configs::is_yes"
    )]
    pub floating_clip: bool,
    /// 機構部品（[`System::mechanics`]）の穴の外に出た光線をけるか（既定はける。OpticStudio には機構部品が無いので、
    /// .zmx には穴の両端の円形開口の面にして書く）。光線エイミングの追跡は見ない
    #[serde(
        default = "crate::configs::yes",
        skip_serializing_if = "crate::configs::is_yes"
    )]
    pub mech_clip: bool,
    /// 実像高・条件で定める視野を解く波長（None で主波長）。単色の RMS の掃引で OpticStudio に合わせるとき
    /// だけ使う（lensbench-analysis の `sweep::RmsOpts::field_wave`）
    #[serde(skip)]
    pub field_wave: Option<usize>,
    pub coating_file: Option<PathBuf>,
    /// 膜ファイルの外で定めた TABLE 膜（名前 → 表。プロジェクト・カタログのフィルタの透過特性）。
    /// 膜ファイルの同じ名前より優先する
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub coat_tables: HashMap<String, crate::coating::Table>,
    /// 膜の実測表・モデルのファイル（LBCT・LBCM・拡張の形式、[`crate::coating::Coatings::load_file`]）。
    /// [`crate::coating::Coatings::for_system`] が膜ファイル・その隣の自動の表の後に、この順に読む（後のものが勝つ）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub coating_tables: Vec<PathBuf>,
    pub name: String,
    pub adjust_index: bool,
    /// ピックアップ（.zmx の PZUP・PPAR・PKUP・曲率のピックアップ）。パラメータを変えると解決し直す（[`crate::param`]）
    pub pickups: Vec<crate::pickup::Pickup>,
    /// 厚さのソルブ（.zmx の MAZH）。パラメータを変えると解き直す（[`crate::param`]）
    pub solves: Vec<crate::solves::Solve>,
    /// ソルブが呼ぶ ZPL のマクロ（[`crate::solves::SolveKind::MacroCurv`]・`MacroThick` の番号で引く）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub macros: Vec<crate::zpl_solve::Macro>,
    /// 面タイプのパラメータの ZPL マクロのソルブ
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub macro_parms: Vec<crate::zpl_solve::MacroParm>,
    /// マクロのソルブを外して保存された値で固定した理由（マクロがない・対応していない命令など）と、
    /// 解き直しでマクロがエラーになって値を変えなかったこと（[`System::macro_warnings`]）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub macro_notes: Vec<String>,
    /// ファイルから読んだときの注意（.zmx の読まずに飛ばした行・既定と違う設定など）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub import_notes: Vec<String>,
    /// 玉・群（[`crate::units`]）。剛体の動きは座標系にかける
    #[serde(default)]
    pub units: Vec<crate::units::Unit>,
    /// 名前で引けるパラメータ（プロジェクトの空気・絞りなどのブロックの id で `L.t`・`FP.semi`）。[`System::param`]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<crate::param::ParamName>,
    /// 面の名前（プロジェクトの展開が付けるブロックの面 `L1:0`・`L1:0:back`・`L1:0:p1`・`T/L2:1`）。
    /// [`Prescription::find_surface`] が番号の次に引く。1 つの面に名前がいくつあってもよい
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surface_names: Vec<SurfName>,
    /// 外して空気で残した BS のブロックの名前（`B`・`T/B`）。残した空気は BS の中の厚さとつながっていないので、BS のある構成と
    /// 一緒に中の厚さを変数にできない。文書から組むたびに付けるので、ファイルには書かない
    #[serde(skip)]
    pub air_splitters: Vec<String>,
    /// 厚さがプロジェクトの間隔か要素の中の厚さの面（名前の無い物も。取り込んだファイルの中の面は入れない）。
    /// 負にできない厚さなので、面の番号で書いた変数の下限の既定を決めるのに使う。
    /// 文書から組むたびに付けるので、ファイルには書かない
    #[serde(skip)]
    pub block_gaps: Vec<usize>,
    /// 機構部品（[`crate::mech`]）。[`System::mech_clip`] なら光線の追跡で穴の外の光線をける。切ならケラレの確認と
    /// 描画だけに使う
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mechanics: Vec<crate::mech::MechPart>,
    /// 順次の面の並びでは形の決まらない立体（プリズム）の描く形（[`crate::mech::DrawnSolid`]）。描画・書き出しだけに使う
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub solids: Vec<crate::mech::DrawnSolid>,
    /// 互いに直交する平面鏡の組（`clip` を立てないダハ・コーナーキューブ・直角プリズム（retro）の反射面の番号）。追跡は
    /// 1 つの順で面の延長の上を通るが、出る光線は順によらない。描画は光線ごとに本当に当たる順で描き直し、機構部品は
    /// 組の面を保持径で切らない（[`crate::mech::Landing`]）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mirror_sets: Vec<Vec<usize>>,
    /// 光軸がブロックに入る点・出る点が面の頂点に無いブロック（プリズム）の、その点（[`crate::mech::Port`]）。描画だけが使う
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ports: Vec<crate::mech::Port>,
    /// 面・玉の縁・機構部品の仕上げ（散乱・光を通さない面の反射率。非順次の追跡だけが使う）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub finishes: Vec<crate::scatter::Finish>,
    /// マルチコンフィグの表（[`crate::edit`]）。None なら構成は 1 つ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configs: Option<crate::configs::Configs>,
    /// 偏心・傾けて置いた範囲の戻り（中の厚さに従う座標ブレーク、[`crate::place_return`]）
    #[serde(
        default,
        skip_serializing_if = "crate::place_return::PlaceReturns::is_empty"
    )]
    pub place_returns: crate::place_return::PlaceReturns,
}

/// 系: 文書（[`Prescription`]、[`Arc`] で共有）と、そこから作る追跡の準備（座標系・近軸量・追跡の表などのキャッシュ）。
/// 欄は書き換えられない（読むのは `Deref` で文書の欄、直すのは [`System::edit`]）。複製は文書を共有するので軽い
#[derive(Debug)]
pub struct System {
    rx: Arc<Prescription>,
    /// 文書から求めた媒質の屈折率（[`crate::media::Media`]）
    media: Arc<crate::media::Media>,
    cache: Cache,
    /// まとめた編集（[`System::batch`]）の中か
    pub(crate) batch: Batch,
    /// 光線エイミングを解く系: 絞りより前の面で切った系（[`System::image_at`]）の、絞りまである元の系。物体の座標系と入射瞳の
    /// 面は同じ。光線が変わる編集をしたら外れ、仮の絞りの面を狙う
    aim_by: Option<Arc<System>>,
}

/// まとめた編集（[`System::batch`]）の中か
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Batch {
    /// 外: 編集のたびに複製し、自動の半直径も求め直す
    #[default]
    Off,
    /// 中: 編集は系をそのまま直し（失敗した系は batch が捨てる）、自動の半直径は追跡に効かなければ最後に 1 回
    On,
    /// 中で、自動の半直径の求め直しが残っている
    SemiPending,
}

impl std::ops::Deref for System {
    type Target = Prescription;
    fn deref(&self) -> &Prescription {
        &self.rx
    }
}

impl Clone for System {
    fn clone(&self) -> Self {
        self.clone_keep(Keep::default())
    }
}

/// 面の名前（[`Prescription::surface_names`]）
#[derive(
    Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
pub struct SurfName {
    /// 名前（`L1:0`・`L1:0:back` など）
    pub name: String,
    /// 面の番号
    pub surface: usize,
}

/// 解析・操作に渡す面: 番号か、名前（ブロックの面 `L1:0`・`L1:0:back`・`T/L2:1`、面のコメント。数字だけの文字は番号）。
/// [`Prescription::find_surface`] で番号にする
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum SurfSel {
    /// 番号
    Index(usize),
    /// 名前
    Name(String),
}

impl SurfSel {
    /// 系の面の番号
    pub fn index(&self, s: &Prescription) -> Result<usize> {
        match self {
            SurfSel::Index(j) => s.find_surface(&j.to_string()),
            SurfSel::Name(t) => s.find_surface(t),
        }
    }
}

impl From<usize> for SurfSel {
    fn from(j: usize) -> Self {
        SurfSel::Index(j)
    }
}

/// 書いた字から（数字だけなら番号、ほかは名前）
impl From<&str> for SurfSel {
    fn from(t: &str) -> Self {
        let t = t.trim();
        t.parse()
            .map_or_else(|_| SurfSel::Name(t.to_string()), SurfSel::Index)
    }
}

impl std::fmt::Display for SurfSel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SurfSel::Index(j) => write!(f, "{j}"),
            SurfSel::Name(t) => f.write_str(t),
        }
    }
}

impl schemars::JsonSchema for SurfSel {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "SurfSel".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "description": "Surface: a number, or a name (a block surface such as L1:0, L1:0:back or T/L2:1, or a surface comment)",
            "x-kind": "surface",
            "anyOf": [
                {"type": "integer", "minimum": 0},
                {"type": "string"}
            ]
        })
    }
}

/// 面の並び（[`SurfSel`] の配列、またはカンマで区切った文字 `3,L1:0:back`。コマンド行の値は文字で来る）
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize)]
#[serde(transparent)]
pub struct SurfList(pub Vec<SurfSel>);

impl SurfList {
    /// 系の面の番号
    pub fn indices(&self, s: &Prescription) -> Result<Vec<usize>> {
        self.0.iter().map(|x| x.index(s)).collect()
    }
}

impl<'de> serde::Deserialize<'de> for SurfList {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum Raw {
            List(Vec<SurfSel>),
            Text(String),
        }
        Ok(SurfList(match Raw::deserialize(d)? {
            Raw::List(v) => v,
            Raw::Text(t) => t
                .split(',')
                .map(str::trim)
                .filter(|x| !x.is_empty())
                .map(SurfSel::from)
                .collect(),
        }))
    }
}

impl schemars::JsonSchema for SurfList {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "SurfList".into()
    }
    fn json_schema(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let one = g.subschema_for::<SurfSel>();
        schemars::json_schema!({
            "description": "Surfaces: an array of numbers or names, or the same separated by commas",
            "x-kind": "surfaces",
            "anyOf": [
                {"type": "array", "items": one},
                {"type": "string"}
            ]
        })
    }
}

impl Prescription {
    /// 面を番号か、面の名前（[`Prescription::surface_names`]、プロジェクトのブロックの面 `L1:0`。大文字小文字を区別する）か、
    /// 物体面・像面の `object`・`image` か、コメント（前後の空白と大文字小文字は区別しない）で探す。コメントが複数の面にあれば不正
    pub fn find_surface(&self, target: &str) -> Result<usize> {
        let t = target.trim();
        if let Ok(j) = t.parse::<usize>() {
            if j >= self.surfaces.len() {
                let last = self.surfaces.len() - 1;
                invalid!("surface {j} (surfaces are 0 to {last})");
            }
            return Ok(j);
        }
        let named = self.surface_names.iter().find(|n| n.name == t);
        if let Some(n) = named.filter(|n| n.surface < self.surfaces.len()) {
            return Ok(n.surface);
        }
        match t {
            "object" => return Ok(0),
            "image" => return Ok(self.surfaces.len() - 1),
            _ => {}
        }
        let hits: Vec<usize> = (0..self.surfaces.len())
            .filter(|&j| self.surfaces[j].comment.trim().eq_ignore_ascii_case(t))
            .collect();
        match hits.as_slice() {
            [j] => Ok(*j),
            [] => invalid!("no surface named {t}"),
            _ => invalid!("several surfaces are named {t} ({hits:?}); use the number"),
        }
    }

    /// 面 j の名前（[`Prescription::surface_names`]）。群の中の要素の面のように名前が 2 つ以上あれば、いちばん内側のブロックの
    /// 名前（外側の群の番号は、群の中の並べ替えで動く）
    pub fn surface_name(&self, j: usize) -> Option<&str> {
        let mut own = self.surface_names.iter().rev();
        own.find(|n| n.surface == j).map(|n| n.name.as_str())
    }

    /// 分散式の有効範囲（AGF の LD 行）の外の波長で屈折率を求めている材料の警告（面の番号・材料・波長・範囲）。
    /// lensbench は式をそのまま延ばして計算する（OpticStudio は範囲外ではエラーにして屈折率を 1.0 にする）
    pub fn dispersion_warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (k, d) in self.surfaces.iter().enumerate() {
            if d.ignore {
                continue;
            }
            let Some(g) = d.mat.glass().and_then(|m| self.glasses.get(m)) else {
                continue;
            };
            let Some([lo, hi]) = g.ld else {
                continue;
            };
            for &l in &self.wavelengths {
                if (l < lo || l > hi) && seen.insert((d.mat.name(), l.to_bits())) {
                    out.push(format!(
                        "surface {k} material {} ({}): wavelength {l} µm is outside the dispersion formula range {lo} to {hi} µm (the formula is extended)",
                        d.mat, g.catalog
                    ));
                }
            }
        }
        out
    }

    pub fn stop(&self) -> usize {
        self.surfaces.iter().position(|d| d.stop).unwrap_or(0)
    }

    /// エラーに添える面の名札: 「面 j(種類, 材料, 膜 名前, 「コメント」)」。空の項は省く
    pub fn surf_label(&self, j: usize) -> String {
        let Some(d) = self.surfaces.get(j) else {
            return format!("surface {j}");
        };
        let mut what = crate::edit::surf_type_name(d.typ()).to_string();
        if !matches!(d.mat, Material::Air | Material::Inherit) {
            what = format!("{what}, {}", d.mat);
        }
        if !d.coat.is_empty() {
            what = format!("{what}, coating {}", d.coat);
        }
        if !d.comment.is_empty() {
            what = format!("{what}, 「{}」", d.comment);
        }
        format!("surface {j}({what})")
    }

    pub fn image(&self) -> usize {
        self.surfaces.len() - 1
    }

    pub fn infinite(&self) -> bool {
        !self.surfaces[0].t.is_finite()
    }

    /// 像面での光線の点。ふつうは像面の局所座標 (x, y) [mm]。アフォーカル像空間では向きの角度
    /// (atan(l/n), atan(m/n)) を [`System::afocal_unit`] の単位で（OpticStudio のスポットと同じ定義）
    pub fn image_point(&self, xyz: [f64; 3], lmn: [f64; 3]) -> (f64, f64) {
        if self.afocal {
            let u = self.afocal_unit.radians();
            ((lmn[0] / lmn[2]).atan() / u, (lmn[1] / lmn[2]).atan() / u)
        } else {
            (xyz[0], xyz[1])
        }
    }

    /// 像面の点・周波数の単位の名前: ふつうは mm、アフォーカル像空間では角度の単位
    pub fn image_unit(&self) -> &'static str {
        if self.afocal {
            self.afocal_unit.label()
        } else {
            "mm"
        }
    }

    /// 系を作る: 面の値の確かめ、材料からの屈折率、ピックアップの解決、厚さのソルブ、系の確かめ、自動の半直径
    /// （[`System::edit`] と同じ後始末）
    pub fn build(self) -> Result<System> {
        let mut s = System::from_rx(self)?;
        s.refresh()?;
        Ok(s)
    }

    /// 値をそのまま置いて系を作る（ピックアップ・ソルブ・屈折率・自動の半直径は求め直さない）。系は確かめる
    pub fn build_raw(self) -> Result<System> {
        let s = System::from_rx(self)?;
        s.check()?;
        Ok(s)
    }
}

impl System {
    /// 系 all のどれでも同じ [`Prescription::image_unit`]（違うものがあるか、系が無ければ空）。いくつもの系から作った値に添える
    pub fn common_image_unit<'a>(all: impl IntoIterator<Item = &'a System>) -> String {
        let mut units = all.into_iter().map(|s| s.image_unit());
        let first = units.next().unwrap_or_default();
        if units.all(|u| u == first) {
            first.into()
        } else {
            String::new()
        }
    }

    /// 確かめずに作る（読み込みの途中・確かめた系の写しから）
    pub(crate) fn from_rx(rx: Prescription) -> Result<System> {
        let media = Arc::new(crate::media::resolve(&rx)?);
        Ok(System {
            rx: Arc::new(rx),
            media,
            cache: Cache::default(),
            batch: Batch::Off,
            aim_by: None,
        })
    }

    /// 媒質の屈折率を文書から作り直す（材料・波長・温度・dn・disp などを変えた後）
    pub(crate) fn resolve_media(&mut self) -> Result<()> {
        self.media = Arc::new(crate::media::resolve(&self.rx)?);
        Ok(())
    }

    /// 面 j の後の媒質の屈折率（波長ごと、dn・disp 込み。鏡・座標ブレーク・像面は前の媒質）
    pub fn n(&self, j: usize) -> &[f64] {
        &self.media.n[j]
    }

    /// 屈折率のずれ（dn・disp）をかける前の媒質の屈折率（面 j の後、波長 w）
    pub fn base_index(&self, j: usize, w: usize) -> f64 {
        self.media.base[j][w]
    }

    /// 面 j の直前の媒質の屈折率
    pub fn index_before(&self, j: usize, w: usize) -> f64 {
        let mut n = self.media.n[0][w];
        for (k, d) in self.surfaces.iter().enumerate().take(j.max(1)).skip(1) {
            if !d.ignore && !d.is_coord_break() {
                n = self.media.n[k][w];
            }
        }
        n
    }

    /// 面ごとの後の媒質の屈折率を、系の波長でない波長 lams [µm] で（[`System::n`] と同じ規則: dn・disp 込み、
    /// 鏡・座標ブレークは前の媒質）。並びは `[面][lams の番号]`
    pub fn n_at(&self, lams: &[f64]) -> Result<Vec<Vec<f64>>> {
        // 系の波長の後ろに足して作る（主波長の番号は変えない: disp の基準と相対膜厚の基準波長）
        let mut p = (*self.rx).clone();
        let k = p.wavelengths.len();
        p.wavelengths.extend_from_slice(lams);
        let m = crate::media::resolve(&p)?;
        Ok(m.n.into_iter().map(|v| v[k..].to_vec()).collect())
    }

    /// 像空間（像面の前）の媒質の屈折率。像面の光線の方向はこの媒質の中の向き
    pub fn image_index(&self, w: usize) -> f64 {
        self.index_before(self.image(), w)
    }
}

impl serde::Serialize for System {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        self.rx.serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for System {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<System, D::Error> {
        let p = Prescription::deserialize(d)?;
        System::from_rx(p).map_err(serde::de::Error::custom)
    }
}

impl schemars::JsonSchema for System {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        Prescription::schema_name()
    }
    fn json_schema(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
        Prescription::json_schema(g)
    }
}

/// 複製・変更のときに残してよいキャッシュ（変えたパラメータが影響しないもの）
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Keep {
    /// 面の座標系（厚さ・傾き・偏心・座標ブレーク・無視を変えていない）
    pub frames: bool,
    /// 近軸量（傾き・偏心・座標ブレークだけを変えた）
    pub paraxial: bool,
}

impl System {
    /// キャッシュのうち keep の分を引き継いで複製する
    pub(crate) fn clone_keep(&self, keep: Keep) -> System {
        let cache = Cache::default();
        if keep.frames {
            if let Some(f) = self.cache.frames.get() {
                let _ = cache.frames.set(f.clone());
            }
        }
        if keep.paraxial {
            if let Some(p) = self.cache.par.get() {
                let _ = cache.par.set(p.clone());
            }
            if let Some(c) = self.cache.conj.get() {
                let _ = cache.conj.set(c.clone());
            }
        }
        System {
            rx: self.rx.clone(),
            media: self.media.clone(),
            cache,
            batch: self.batch,
            aim_by: self.aim_by.clone(),
        }
    }

    /// 文書を書き換える（共有していれば写す）。キャッシュは捨てないので、書き換えた後に
    /// `changed` か `refresh` を呼ぶ（[`Keep`] で残す分を選んだときを除く）
    pub(crate) fn rx_mut(&mut self) -> &mut Prescription {
        Arc::make_mut(&mut self.rx)
    }

    /// ケラレ係数（VDX・VDY・VCX・VCY・VAN）を 0 にした複製。係数は座標系・近軸量に効かないのでキャッシュは残す
    /// （視野の掃引: OpticStudio の MTF vs Field・RMS vs Field は係数を使わない）
    pub fn without_vignetting(&self) -> System {
        let mut c = self.clone();
        for f in c.rx_mut().fields.iter_mut() {
            (f.vdx, f.vdy, f.vcx, f.vcy, f.van) = (0.0, 0.0, 0.0, 0.0, 0.0);
        }
        c
    }

    /// 文書
    pub fn prescription(&self) -> &Prescription {
        &self.rx
    }

    /// 文書を取り出す（共有していなければ写さない）
    pub fn into_prescription(self) -> Prescription {
        Arc::try_unwrap(self.rx).unwrap_or_else(|a| (*a).clone())
    }
}

/// 視野が軸上だけの系で、射出瞳を求める補助の主光線に使う最大視野の代わりの値（視野の単位）
const ON_AXIS_PUPIL_FIELD: f64 = 10.0;

impl System {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        surfaces: Vec<Surface>,
        wavelengths: Vec<f64>,
        weights: Vec<f64>,
        primary: usize,
        fields: Vec<Field>,
        field_type: FieldType,
        field_norm: FieldNorm,
        aperture: (ApertureKind, f64),
        telecentric: bool,
        aiming: Aiming,
        glasses: impl Into<Arc<HashMap<String, Glass>>>,
    ) -> Result<System> {
        let s = Prescription {
            surfaces,
            wavelengths,
            weights,
            primary,
            fields: if fields.is_empty() {
                vec![Field::xy(0.0, 0.0)]
            } else {
                fields
            },
            field_type,
            field_norm,
            aperture,
            telecentric,
            aiming,
            glasses: glasses.into(),
            temperature: 20.0,
            pressure: 1.0,
            glrs: 1,
            ropd: 2,
            apodization: crate::pupil::Apodization::Uniform,
            aim_pupil: AimPupil::default(),
            input_pol: InputPolarization::default(),
            glass_template: GlassTemplate::default(),
            afocal: false,
            afocal_unit: AfocalUnit::Milliradians,
            vig_interp: VigInterp::Continuous,
            projection: Projection::Tan,
            floating_clip: true,
            mech_clip: true,
            field_wave: None,
            coating_file: None,
            coat_tables: HashMap::new(),
            coating_tables: Vec::new(),
            name: String::new(),
            adjust_index: true,
            pickups: Vec::new(),
            solves: Vec::new(),
            macros: Vec::new(),
            macro_parms: Vec::new(),
            macro_notes: Vec::new(),
            import_notes: Vec::new(),
            units: Vec::new(),
            names: Vec::new(),
            surface_names: Vec::new(),
            air_splitters: Vec::new(),
            block_gaps: Vec::new(),
            mechanics: Vec::new(),
            solids: Vec::new(),
            mirror_sets: Vec::new(),
            ports: Vec::new(),
            finishes: Vec::new(),
            configs: None,
            place_returns: Default::default(),
        }
        .build_raw()?;
        Ok(s)
    }

    pub fn check(&self) -> Result<()> {
        let sf = &self.surfaces;
        if sf.len() < 3 {
            invalid!("too few surfaces ({})", sf.len());
        }
        if self.telecentric && !sf[0].t.is_finite() {
            notimpl!("object-space telecentric with an object at infinity");
        }
        if self.telecentric && self.aiming != Aiming::Off {
            notimpl!("ray aiming with object-space telecentric");
        }
        self.projection.check()?;
        if self.telecentric && !self.projection.is_tan() {
            invalid!(
                "projection {} with object-space telecentric: there is no field angle (only f tan θ can be used)",
                self.projection.formula()
            );
        }
        if !sf[0].t.is_finite() && self.field_type == FieldType::ObjH {
            invalid!("object height field with an object at infinity");
        }
        if self.telecentric && !matches!(self.aperture.0, ApertureKind::Na | ApertureKind::Cone) {
            invalid!("object-space telecentric needs an object-space NA or cone angle aperture");
        }
        // 物体側の開きが 90° 以上になる開口は、縁の光線が無い（入射瞳径が NaN か負になる）
        let v = self.aperture.1;
        match self.aperture.0 {
            ApertureKind::Na => {
                let n = self.n(0)[self.primary];
                if !(v / n.abs()).is_finite() || (v / n).abs() >= 1.0 {
                    invalid!(
                        "object-space NA {v} must be less than the index of the object space ({n})"
                    );
                }
            }
            ApertureKind::Cone if !v.is_finite() || v.abs() >= 90.0 => {
                invalid!("object cone angle {v}° must be less than 90°");
            }
            _ => {}
        }
        // Jones の面は頂点の平面だけ（曲率の残った面の交点・法線は決まらない）
        if let Some(j) = sf
            .iter()
            .position(|d| d.typ() == crate::surface::SurfType::Jones && d.c != 0.0)
        {
            notimpl!("Jones matrix surface {j} on a curved surface");
        }
        // モデルの無い USERSHAPE の面は二次曲面として追うことになるので、組み立てで止める
        if let Some(j) = sf.iter().position(|d| {
            d.typ() == crate::surface::SurfType::UserShape && d.user_shape().is_none() && !d.ignore
        }) {
            invalid!("user-defined shape (surface {j}) has no model (shape)");
        }
        if let Some((j, d)) = sf.iter().enumerate().find(|(_, d)| {
            !(d.chip_zone >= 0.0 && d.chip_zone.is_finite())
                || d.mech_semi.is_some_and(|m| !(m >= 0.0 && m.is_finite()))
        }) {
            invalid!(
                "surface {j}: mechanical semi-diameter {:?}, chip zone {}",
                d.mech_semi,
                d.chip_zone
            );
        }
        for (j, d) in sf.iter().enumerate() {
            if let Some(t) = &d.density {
                if d.is_coord_break() {
                    invalid!("surface {j}: a coordinate break has no optical density");
                }
                if let Err(e) = t.check() {
                    invalid!("surface {j}: {e}");
                }
            }
        }
        if let Some((j, d)) = (sf.iter().enumerate())
            .find(|(_, d)| d.figure_error.is_some() && !d.takes_figure_error())
        {
            invalid!(
                "surface {j}: a figure error can't be added to this surface type ({:?})",
                d.typ()
            );
        }
        let st = self.stop();
        if st == 0 || st >= sf.len() - 1 {
            invalid!("stop surface {st}");
        }
        // GRIN の媒質の次の面（座標ブレークは通して、その次）は交点を求められる面タイプに限る
        for (j, d) in sf.iter().enumerate() {
            if d.ignore || d.is_mirror() || d.grin().is_none() {
                continue;
            }
            if let Some((k, e)) = sf
                .iter()
                .enumerate()
                .skip(j + 1)
                .find(|(_, e)| !e.ignore && !e.is_coord_break())
            {
                if !crate::grin::next_ok(e) {
                    let typ = e.typ();
                    notimpl!("surface {k} ({typ:?}) after the GRIN medium of surface {j}");
                }
            }
        }
        Ok(())
    }

    /// キャッシュを捨てる（系のデータの確かめはしない）
    pub(crate) fn invalidate_frames(&mut self) {
        self.cache = Cache::default();
    }

    /// 像面だけをずらした系の追跡に共有の表を使う（lensbench-analysis の `sweep::defocus_shared`）
    #[doc(hidden)]
    pub fn set_focus(&mut self, f: crate::focus::FocusShift) {
        self.cache.focus = Some(f);
        self.cache.pupils.clear();
    }

    /// 瞳の格子の光線と OPD のしまい場所
    pub(crate) fn pupil_cache(&self) -> &crate::pupil::PupilCache {
        &self.cache.pupils
    }

    /// 文書を書き換えたあとに呼ぶ（座標系・近軸量などのキャッシュを捨てて系を確かめる）
    pub(crate) fn changed(&mut self) -> Result<()> {
        if self.surfaces.iter().any(|d| d.coord_return.is_some()) {
            crate::coord_return::resolve(self.rx_mut())?;
        }
        if !self.place_returns.is_empty() {
            crate::place_return::resolve(self.rx_mut())?;
        }
        self.cache = Cache::default();
        self.resolve_media()?;
        if self.aim_by.as_ref().is_some_and(|g| !self.aims_like(g)) {
            self.aim_by = None;
        }
        self.check()
    }

    /// 面ごとの交点・法線の求め方（[`crate::shape::surf_kind`]）
    pub(crate) fn surf_kinds(&self) -> &[crate::shape::SurfKind] {
        self.cache
            .kinds
            .get_or_init(|| self.surfaces.iter().map(crate::shape::surf_kind).collect())
    }

    /// 追跡の面ごとの準備のキャッシュ（[`crate::batch::Plan::new`]）
    pub(crate) fn plan_cache(&self) -> &crate::batch::PlanCache {
        &self.cache.plans
    }

    /// 面ごとの光の進む向き（[`crate::light_way`]）
    pub(crate) fn light_way(&self) -> &crate::light_way::LightWay {
        self.cache
            .light
            .get_or_init(|| crate::light_way::light_way(self))
    }

    pub fn frames(&self) -> &Frames {
        self.cache.frames.get_or_init(|| frames(self))
    }

    // ---------------------------------------------------------------------------------- 近軸

    /// 面 1..=last にある、異常光の道で追跡する板（複屈折材の Mode 1・3）の最初の入口の面。解析的な微分は
    /// 板の中を表の屈折率の等方な媒質として扱うので、この板を通る光線では断る
    pub(crate) fn extraordinary_entry(&self, last: usize) -> Option<usize> {
        (1..=last.min(self.surfaces.len().saturating_sub(1))).find(|&j| {
            let d = &self.surfaces[j];
            !d.ignore && matches!(d.bire, Some(crate::surface::Bire::In { mode: 1 | 3, .. }))
        })
    }

    /// 光線を追跡できる系か（[`System::validate`] と [`System::check_crystals`]）。光線の追跡の入口
    /// （[`System::try_trace`]・[`System::try_trace_into`]・偏光など）がこれで断る
    pub fn check_traceable(&self) -> Result<()> {
        self.validate()?;
        self.check_crystals()
    }

    /// 追跡できるか: 複屈折材の板の Mode 1・3（異常光の道）の中に、鏡・GRIN の媒質・屈折する面があると追跡しない
    /// （板の中は光線ごとの異常光の状態で進め、面での屈折・反射は入口と出口だけ扱う）
    pub fn check_crystals(&self) -> Result<()> {
        for (j, d) in self.surfaces.iter().enumerate() {
            let Some(crate::surface::Bire::In {
                mode: mode @ (1 | 3),
                ..
            }) = &d.bire
            else {
                continue;
            };
            if d.ignore || d.is_mirror() {
                if d.is_mirror() {
                    notimpl!(
                        "{}: a mirror at the entrance of a birefringent plate Mode {mode} can't be traced",
                        self.surf_label(j)
                    );
                }
                continue;
            }
            for (k, e) in self.surfaces.iter().enumerate().skip(j + 1) {
                if e.ignore {
                    continue;
                }
                if matches!(e.bire, Some(crate::surface::Bire::Out)) {
                    if e.is_mirror() {
                        notimpl!(
                            "{}: a mirror at the exit of a birefringent plate Mode {mode} can't be traced",
                            self.surf_label(k)
                        );
                    }
                    break;
                }
                let refracts = !e.is_coord_break() && e.mat != d.mat;
                if e.is_mirror() || e.grin().is_some() || refracts || e.bire.is_some() {
                    notimpl!(
                        "{}: a mirror, GRIN medium or refracting surface inside the birefringent plate Mode {mode} of {} can't be traced",
                        self.surf_label(k),
                        self.surf_label(j)
                    );
                }
            }
        }
        Ok(())
    }

    /// 未対応の項目がないかを確かめる（理想レンズの媒質など。プロジェクトは読むときに、ほかは追跡の入口で）
    pub fn validate(&self) -> Result<()> {
        for (j, d) in self.surfaces.iter().enumerate() {
            let action = d.action();
            if matches!(action, crate::action::Action::User(_)) && !d.ignore {
                if d.user().is_none() {
                    invalid!("user-defined surface (surface {j}) has no model (user)");
                }
                let w = self.primary;
                let (nb, na) = (self.index_before(j, w), self.n(j)[w]);
                if nb != 1.0 || na != 1.0 || d.is_mirror() {
                    notimpl!("user-defined surface in a medium other than air or on a mirror (surface {j}: {nb} → {na})");
                }
            }
            if let (crate::action::Action::Paraxial { .. }, false) = (action, d.ignore) {
                let w = self.primary;
                let (nb, na) = (self.index_before(j, w), self.n(j)[w]);
                if nb != 1.0 || na != 1.0 {
                    notimpl!("paraxial lens in a medium other than air (surface {j}: {nb} → {na})");
                }
                // 物体を無限遠に結像する（コリメータ）は断らない: 理想レンズの位相は出る光を平行光として求め
                // （trace::paraxial）、OPD の基準は実レンズのコリメータと同じ RefSurface::of で決まる
            }
        }
        if self.surfaces[0].before.is_some() || self.surfaces[0].after != After::None {
            notimpl!("tilt or decenter of the object surface");
        }
        Ok(())
    }
}

mod aiming;
mod pupil_spread;
pub use pupil_spread::PupilSpread;
mod field;
pub use field::angle_dir;
pub use field_kinds::{dir_angles, tidy_fields, FieldValues};
mod clearance;
#[doc(hidden)]
pub mod launch;
#[doc(hidden)]
pub mod near;
mod negative_thickness;
pub use negative_thickness::ElementPlace;
#[doc(hidden)]
pub mod paraxial;
pub use paraxial::Section;
#[doc(hidden)]
pub mod pol;
pub use pol::{PolBasis, PolIn};
#[doc(hidden)]
pub mod raybuf;
#[doc(hidden)]
pub mod rays;
#[doc(hidden)]
pub mod types;
use launch::StartGeom;
use near::{GapGrids, NearGrid};
pub use raybuf::{Cols, RayBuf};
use raybuf::{Done, Dst};
pub use rays::*;
pub use types::*;

mod frame_calc;
pub use frame_calc::{apply_cb, axes, frames, step_frame};

mod aperture_kinds;
mod image_at;
pub use image_at::{ImageAt, ImageOffset, ImagePlane, NEARLY_COLLIMATED};
mod field_cond;
mod field_kinds;
