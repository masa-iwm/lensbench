//! 評価関数の項（[`Term`]・[`TermKind`]）と、項の量の種類
use super::*;
use crate::pupil::quad_len;

/// MTF の向き
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MtfDir {
    Tan,
    Sag,
    /// 子午・球欠の 2 つの残差
    Both,
    /// 子午と球欠の平均（1 つの残差。OpticStudio の MTFA・MSWA・GMTA・MTHA）
    Avg,
}

/// MTF の求め方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MtfKind {
    /// 回折 MTF（瞳の自己相関、[`lensbench_analysis::analysis::mtf`]）
    #[default]
    Diffraction,
    /// 矩形波の縞の応答。回折 MTF の奇数倍の周波数の級数 (4/π) Σ (−1)^k M((2k+1)ν)/(2k+1)（Coltman）を遮断周波数まで
    /// （OpticStudio の MSWT・MSWS・MSWA）
    SquareWave,
    /// 幾何 MTF（[`lensbench_analysis::psf::geometric_mtf`]、n は瞳の求積の点の数の目安で既定 32）。diff_limit なら
    /// 回折限界の MTF をかける（OpticStudio の GMTT・GMTS・GMTA）
    Geometric { diff_limit: bool },
    /// 像面の上の Huygens PSF の MTF（[`lensbench_analysis::huygens::huygens_mtf`]、n は瞳の格子、像の格子と間隔は既定。
    /// OpticStudio の MTHT・MTHS・MTHA）
    Huygens,
}

/// スポット・波面の項の瞳のガウス求積の点の置き方（r² に Gauss-Legendre の rings 本の輪 × 等間隔の腕）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Quad {
    /// 腕 4 rings + 2 本（[`lensbench_analysis::analysis::pupil_gauss`]。少ない rings でも角度の求積が収束に近い）
    #[default]
    Lensbench,
    /// OpticStudio 26.1 の RSCE・RSCH・RWCE・RWCH と同じ: 腕 2 rings 本を 90° 回して置く
    /// （[`lensbench_analysis::analysis::pupil_gauss_os`]。.zmx から読んだ行の項）
    OpticStudio,
    /// 腕を与えた数だけ 0° から等間隔に置く（腕の角度 a·360°/arms）。OpticStudio の評価関数の Wizard の
    /// ガウス求積（GQ）と同じ
    Arms(usize),
    /// 輪を使わず、瞳を n × n の正方の格子に分けた升の中心のうち瞳の中の点を等しい重みで（OpticStudio の評価関数の
    /// Wizard の Rectangular Array と同じ）
    Grid(usize),
}

/// 厚みの項で面ごとに比べるとき（OpticStudio の範囲の境界 MNCT・MXCT・MNCA・MNEG など）: medium の面だけを数え、
/// 下限なら残差 −Σmax(0, target − x_i)、上限（upper）なら Σmax(0, x_i − target)。値（残差 + target）は OpticStudio の Value と同じ
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Each {
    pub medium: Medium,
    pub upper: bool,
}

/// 厚みの境界が数える面の後ろの媒質
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Medium {
    /// すべての面（MNCT など）
    #[default]
    All,
    /// 空気（自分の媒質のない座標ブレーク・鏡も。MNCA など）
    Air,
    /// 空気でない自分の媒質のある面（ガラスなど。MNCG など）
    Glass,
}

/// 縁の厚みを測る向き（面の局所座標。OpticStudio の ETVA・ETGT・ETLT の Code 0〜3）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EdgeAxis {
    /// +y（Code 0）
    #[default]
    PosY,
    /// +x（Code 1）
    PosX,
    /// −y（Code 2）
    NegY,
    /// −x（Code 3）
    NegX,
}

impl EdgeAxis {
    /// 向きの単位ベクトル (x, y)
    pub fn unit(self) -> (f64, f64) {
        match self {
            Self::PosY => (0.0, 1.0),
            Self::PosX => (1.0, 0.0),
            Self::NegY => (0.0, -1.0),
            Self::NegX => (-1.0, 0.0),
        }
    }
}

/// 計算の項の演算
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalcOp {
    /// 和（1 つ以上）
    Sum,
    /// a − b
    Diff,
    /// 積（1 つ以上）
    Prod,
    /// a / b（b = 0 は誤り）
    Div,
    /// |a|
    Abs,
    /// √|a|（OpticStudio の SQRT と同じく負の値も絶対値の根）
    Sqrt,
    /// 1 / a（a = 0 は誤り）
    Reci,
    /// 最大・最小（1 つ以上）
    Max,
    Min,
    /// √(Σ a²)（1 つ以上）
    Qsum,
    /// 三角関数（角度はラジアン。asin・acos の定義域の外は誤り）
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
}

impl CalcOp {
    /// 項の JSON の名前
    pub fn name(self) -> &'static str {
        match self {
            CalcOp::Sum => "sum",
            CalcOp::Diff => "diff",
            CalcOp::Prod => "prod",
            CalcOp::Div => "div",
            CalcOp::Abs => "abs",
            CalcOp::Sqrt => "sqrt",
            CalcOp::Reci => "reci",
            CalcOp::Max => "max",
            CalcOp::Min => "min",
            CalcOp::Qsum => "qsum",
            CalcOp::Sin => "sin",
            CalcOp::Cos => "cos",
            CalcOp::Tan => "tan",
            CalcOp::Asin => "asin",
            CalcOp::Acos => "acos",
            CalcOp::Atan => "atan",
        }
    }

    /// 引数の値 v に当てた値（引数の数は [`CalcOp::arity`] のとおりとする）
    pub fn apply(self, v: &[f64]) -> Result<f64> {
        Ok(match self {
            CalcOp::Sum => v.iter().sum(),
            CalcOp::Diff => v[0] - v[1],
            CalcOp::Prod => v.iter().product(),
            CalcOp::Div | CalcOp::Reci => {
                let (a, b) = if self == CalcOp::Div {
                    (v[0], v[1])
                } else {
                    (1.0, v[0])
                };
                if b == 0.0 {
                    invalid!("division by zero in a calc term");
                }
                a / b
            }
            CalcOp::Abs => v[0].abs(),
            CalcOp::Sqrt => v[0].abs().sqrt(),
            CalcOp::Max => v.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            CalcOp::Min => v.iter().copied().fold(f64::INFINITY, f64::min),
            CalcOp::Qsum => v.iter().map(|a| a * a).sum::<f64>().sqrt(),
            CalcOp::Sin => v[0].sin(),
            CalcOp::Cos => v[0].cos(),
            CalcOp::Tan => v[0].tan(),
            CalcOp::Asin | CalcOp::Acos if !(-1.0..=1.0).contains(&v[0]) => {
                invalid!(
                    "{} of {} (outside -1 to 1) in a calc term",
                    self.name(),
                    v[0]
                );
            }
            CalcOp::Asin => v[0].asin(),
            CalcOp::Acos => v[0].acos(),
            CalcOp::Atan => v[0].atan(),
        })
    }

    /// 引数の数（下限, 上限）
    pub fn arity(self) -> (usize, usize) {
        match self {
            CalcOp::Sum | CalcOp::Prod | CalcOp::Max | CalcOp::Min | CalcOp::Qsum => {
                (1, usize::MAX)
            }
            CalcOp::Diff | CalcOp::Div => (2, 2),
            _ => (1, 1),
        }
    }
}

/// 計算の項の引数
#[derive(Debug, Clone, PartialEq)]
pub enum CalcArg {
    /// 1 つの値の項の値（項と同じ構成で）
    Term(Box<TermKind>),
    Const(f64),
}

/// スポットの項が測る向き
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpotAxis {
    /// x と y（スポットの半径）
    #[default]
    Both,
    /// x だけ
    X,
    /// y だけ
    Y,
}

/// 包囲エネルギーの光量の分布の求め方（[`TermKind::Energy`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnergyMethod {
    /// 幾何: 瞳の n × n の格子（既定 256）の光線の像面の点。airy なら円の割合に波長ごとのエアリー像の円の割合をかける
    /// （[`lensbench_analysis::energy::AiryEnergy`]。円の形だけ、OpticStudio の GENC・GENF の No Diff Lim 0）
    Geometric { airy: bool },
    /// 像面の上の FFT の回折 PSF（n は瞳の格子、[`lensbench_analysis::psf::psf`]）
    Fft,
    /// 像面の上の Huygens PSF（n は瞳の格子、[`lensbench_analysis::huygens::huygens_psf`]）
    Huygens,
}

/// 包囲エネルギーの項で求める量
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EnergyQ {
    /// 光量の割合（0〜1）を含む形の大きさ（半径・半幅）[mm]
    Size(f64),
    /// 大きさ [mm] の形の中の光量の割合
    Fraction(f64),
}

/// 項の種類
#[derive(Debug, Clone, PartialEq)]
pub enum TermKind {
    /// RMS スポット半径 [レンズ単位]。wave None なら重みのある全波長。quad は瞳の求積の点の置き方、axis は測る向き
    Spot {
        field: FieldSel,
        wave: Option<usize>,
        rings: usize,
        reference: RmsRef,
        quad: Quad,
        axis: SpotAxis,
    },
    /// RMS 波面収差 [波]。wave None なら重みのある全波長（波長ごとの分散を波長の重みで平均）
    Wavefront {
        field: FieldSel,
        wave: Option<usize>,
        rings: usize,
        reference: RmsRef,
        quad: Quad,
    },
    /// 周波数 freq [cycles/mm] の MTF − target（n は瞳の標本数、kind は求め方 [`MtfKind`]）
    Mtf {
        field: FieldSel,
        wave: Option<usize>,
        n: Option<usize>,
        freq: f64,
        dir: MtfDir,
        kind: MtfKind,
        target: f64,
    },
    /// 近軸量 − target（[`System::paraxial`]）。ズーム軌跡の焦点距離・倍率の条件。wave（0 始まり）は efl・pimh だけに
    /// 書け、その波長を主波長にした系の値（OpticStudio の EFFL・PIMH の Wave）。None は主波長
    Paraxial {
        q: ParaxQ,
        wave: Option<usize>,
        target: f64,
    },
    /// 像面の光束の重心の x（`y` が false）か y − target [レンズ単位]。光線・重みはスポットの項と同じ（ガウス求積、
    /// rings、wave None なら重みのある全波長）。けられた光線は除く。鏡で像点を合わせる補償など
    Centroid {
        field: FieldSel,
        wave: Option<usize>,
        rings: usize,
        y: bool,
        target: f64,
    },
    /// 1 本の実光線の量 − target。視野 field・正規化瞳座標 (px, py)・波長 wave（None なら主波長）の光線を
    /// 面 surf（None なら像面）まで追い、その面の局所座標での値（[`RayQ`]）。光線が止まると評価できない
    Ray {
        field: FieldSel,
        wave: Option<usize>,
        px: f64,
        py: f64,
        surf: Option<usize>,
        q: RayQ,
        target: f64,
    },
    /// 1 本の近軸光線の面 surf での量 − target（q は x・y・z・l・m・n・r・nl・nm・nn・tanx・tany。OpticStudio の
    /// PARX〜PATY）。微分は差分
    ParaxRay {
        field: FieldSel,
        wave: Option<usize>,
        px: f64,
        py: f64,
        surf: usize,
        q: RayQ,
        target: f64,
    },
    /// 1 本の光線の面 surf から to までの量 − target（微分は差分）。q は opth（面の間の光路長、OpticStudio の PLEN）か、
    /// aoi・aoe（面ごとの入射角・射出角 [度] を target と比べ、はみ出しの和 + target。upper は上限か。MXRI・MNRI・
    /// MXRE・MNRE）
    RayPath {
        field: FieldSel,
        wave: Option<usize>,
        px: f64,
        py: f64,
        surf: usize,
        to: usize,
        q: RayQ,
        upper: Option<bool>,
        target: f64,
    },
    /// 1 本の光線の OPD [波] − target（[`lensbench_analysis::analysis::opd`]、参照球の中心は主波長の主光線。OpticStudio の OPDC）
    Opd {
        field: FieldSel,
        wave: Option<usize>,
        px: f64,
        py: f64,
        target: f64,
    },
    /// Zernike 係数 [波] − target（[`lensbench_analysis::analysis::zernike`]、自波長の主光線基準、格子 n × n）。term は 1 始まり。
    /// fit は当てはめる項の数（term 以上。None は term と 37 の大きい方）
    Zernike {
        field: FieldSel,
        wave: Option<usize>,
        kind: ZernKind,
        term: usize,
        fit: Option<usize>,
        n: usize,
        target: f64,
    },
    /// 包囲エネルギー（[`lensbench_analysis::energy`]）の量 q − target。形 shape・中心 center、光量の分布は method、
    /// wave None なら重みのある全波長（OpticStudio の GENC・GENF・DENC・DENF）
    Energy {
        field: FieldSel,
        wave: Option<usize>,
        n: Option<usize>,
        method: EnergyMethod,
        shape: lensbench_analysis::energy::EnergyShape,
        center: lensbench_analysis::energy::EnergyCenter,
        q: EnergyQ,
        target: f64,
    },
    /// 1 つの値の項 term の、問題のすべての構成での値の最大 − 最小 − target（term の目標は使わない。OpticStudio の ZTHI は
    /// 厚みの項の広がりの max）。微分は差分（変数ごとにすべての構成の系をずらす）
    Spread { term: Box<TermKind>, target: f64 },
    /// 1 つの値の項 term の、構成 a の値 − 構成 b の値 − target（0 始まり。光束の間の光路長の差など。term の目標は使わない）。
    /// 微分は差分（変数ごとにすべての構成の系をずらす）
    Diff {
        a: usize,
        b: usize,
        term: Box<TermKind>,
        target: f64,
    },
    /// 系のパラメータ（[`System::get_param`]、面の厚み・曲率・マルチコンフィグの値など）の値 − target。項の構成の系で求めるので、
    /// マルチコンフィグの値は構成ごとの項になる（OpticStudio の MCOV・MCOG・MCOL）。微分は差分
    Param {
        param: lensbench_core::param::Param,
        target: f64,
    },
    /// ストレール比 − target（[`lensbench_analysis::energy::strehl`]、wave None なら重みのある全波長、n は瞳の格子で None は
    /// 自動。OpticStudio の STRH）
    Strehl {
        field: FieldSel,
        wave: Option<usize>,
        n: Option<usize>,
        target: f64,
    },
    /// 視野 field の像点の照度の量 − target（[`lensbench_analysis::illum`]、波長 wave、None は主波長、n は瞳の縁の点の数）。
    /// relative なら軸上の像点に対する相対照度、でなければ実効 F ナンバー（OpticStudio の RELI・EFNO）
    Illum {
        field: FieldSel,
        wave: Option<usize>,
        n: Option<usize>,
        relative: bool,
        target: f64,
    },
    /// 単一モードファイバへの結合効率（偏光なし）− target（[`lensbench_analysis::fiber::fiber_coupling`]、有限物体の系）
    Coupling {
        wave: Option<usize>,
        opts: FiberOpts,
        target: f64,
    },
    /// 面 surf から to までの中心の厚みの和 [レンズ単位] − target（surf == to なら 1 面の厚み。OpticStudio の CTVA・TTHI）。
    /// edge が Some(z) なら縁の厚み（面 i と i + 1 の矢高を、それぞれの面の形が終わる半径（円形の開口の半径かクリア半径 + チップゾーン）× z
    /// の高さで。OpticStudio の ETVA の Mode 0）。clear なら矢高をクリア半径 × z で測る（ETVA の Mode 1）。axis は矢高を
    /// 測る向き（面の局所座標、ETVA の Code）。each なら面ごとの厚みを target と比べたはみ出しの和（[`Each`]）。面の番号は System の面の番号（物体面 0）
    Thickness {
        surf: usize,
        to: usize,
        target: f64,
        edge: Option<f64>,
        clear: bool,
        axis: EdgeAxis,
        each: Option<Each>,
    },
    /// 要素の間の、面 from の後から面 to の前までの、縁（半径 semi）まで見たいちばん狭い間隔 [mm] − target
    /// （[`System::narrowest`]、光の進む向きが正）。微分は差分
    Clearance {
        from: usize,
        to: usize,
        semi: f64,
        target: f64,
    },
    /// 面 surf の量 − target（[`SurfQ`]。(x, y) は矢高・厚みを測る点 [レンズ単位]）。微分は差分
    Surface {
        surf: usize,
        q: SurfQ,
        x: f64,
        y: f64,
        /// 波長（power・ynip・index だけ。None は主波長）
        wave: Option<usize>,
        target: f64,
    },
    /// 面 from から to（1 始まり、to は像面の手前まで）の近軸の系の基点・焦点距離 − target（[`CardQ`]、波長 wave、
    /// None は主波長）。微分は差分
    Cardinal {
        from: usize,
        to: usize,
        q: CardQ,
        wave: Option<usize>,
        target: f64,
    },
    /// 視野 field・正規化瞳 (px, py)・中心波長 wave（None は主波長）の光線の分散の量 − target（[`DispQ`]、
    /// [`lensbench_core::dispersion`]）。微分は差分
    Dispersion {
        field: FieldSel,
        wave: Option<usize>,
        px: f64,
        py: f64,
        q: DispQ,
        target: f64,
    },
    /// 視野 field・波長 wave（None は主波長）の実光線の F ナンバー − target（tan は瞳の y の縁、sag は x の縁の光線。
    /// OpticStudio の TFNO・SFNO）。微分は差分
    FNum {
        field: FieldSel,
        wave: Option<usize>,
        sag: bool,
        target: f64,
    },
    /// 面 surf（0 は全部の面の和）のザイデル収差係数 [波] − target（[`SeidelQ`]、波長 wave、None は主波長。
    /// OpticStudio の SPHA・COMA・ASTI・FCUR・DIST（面の寄与））。微分は差分
    Seidel {
        surf: usize,
        q: SeidelQ,
        wave: Option<usize>,
        target: f64,
    },
    /// 主光線の実光線の歪曲 − target（absolute なら長さ [レンズ単位]、でなければ予測の像高に対する %）。微分は差分。
    /// [`DistMode::At`] は視野 field（None は正規化視野 (0, 1)）の、基準の視野 reference（None は軸上、近軸主光線の倍率）
    /// からの一般の歪曲（[`lensbench_core::seidel::distortion_at`]。OpticStudio の DIST の Surf 0 と Absolute、DISG）。
    /// [`DistMode::Max`] は軸上から field までの絶対値の最大（DIMX）、[`DistMode::FTheta`] は校正した f-θ 歪曲（DISC）、
    /// [`DistMode::Coef`] は基準の視野でのグリッド歪曲の A〜D（ABCD）。abcd を与えると基準での J の代わりに使い、
    /// component で動径・x・y を選ぶ（DISA）
    Distortion {
        wave: Option<usize>,
        absolute: bool,
        field: Option<FieldSel>,
        reference: Option<FieldSel>,
        mode: DistMode,
        /// 予測の像高の射影方式（None は系の設定。[`DistMode::FTheta`] では使わない）
        projection: Option<lensbench_core::projection::Projection>,
        abcd: Option<[f64; 4]>,
        component: lensbench_core::seidel::DistComp,
        target: f64,
    },
    /// 軸上の光線（zone 0 は近軸周辺光線、ほかは正規化瞳座標 (0, zone) の実光線）が光軸を横切る点の、像面からの距離
    /// [レンズ単位] − target（波長 wave、None は主波長。OpticStudio の LONA）。wave2 があればその波長の距離との差
    /// （wave2 − wave、AXCL）。微分は差分
    Longitudinal {
        wave: Option<usize>,
        wave2: Option<usize>,
        zone: f64,
        target: f64,
    },
    /// 最大の視野の近軸主光線の像面での高さの、波長 wave2 と wave（None は主波長）の差 [レンズ単位] − target
    /// （OpticStudio の LACL）。微分は差分
    LateralColor {
        wave: Option<usize>,
        wave2: usize,
        target: f64,
    },
    /// 面 surf から to までの量 q（半直径 [`SurfQ::Semi`] か、面の後のガラスの nd・νd・ΔPgF・価格・熱膨張係数）を面ごとに
    /// target と比べ、はみ出しを足した値 − target（upper なら上限、でなければ下限。値は target ± Σ はみ出し。ガラスの量は
    /// ガラスの面だけ。OpticStudio の MXSD・MNSD・MNIN・MXIN・MNAB・MXAB・MNPD・MXPD）。微分は差分
    SurfEach {
        q: SurfQ,
        surf: usize,
        to: usize,
        upper: bool,
        target: f64,
    },
    /// 面 surf の形の量 − target（[`ShapeQ`]: 傾けた向きの矢高・最適球・断面の局所の曲率。OpticStudio の TSAG・BFSD）。微分は差分
    Shape { surf: usize, q: ShapeQ, target: f64 },
    /// 面 surf から to までの要素の体積 [cm³]（mass ならガラスの要素だけの質量 [g]、密度はカタログ）− target。面 i の要素は
    /// 面 i と i + 1 の間（空気の間も含む）。外径は 2 面の半径の大きい方（clear なら縁の半径（円形の開口の半径かクリア半径）、でなければ玉の半径
    /// [`SurfQ::MechDiam`] の半分）で、面は縁の外で縁の高さのまま平ら。面の局所座標で数値積分（OpticStudio の
    /// VOLU・TMAS）。微分は差分
    Volume {
        surf: usize,
        to: usize,
        mass: bool,
        clear: bool,
        /// 面 surf から to + 1 を包む最小の円柱（頂点の間の厚みの和 × π 半径の最大²、OpticStudio の CVOL）
        cylinder: bool,
        target: f64,
    },
    /// 計算の項: 引数（1 つの値の項の値か定数）の op − target（OpticStudio の SUMM・OSUM・DIFF・PROD・DIVI・ABSO・SQRT・RECI、
    /// CONS は定数の引数）。引数の項の target は使わない（値そのもの）。微分は差分
    Calc {
        op: CalcOp,
        args: Vec<CalcArg>,
        target: f64,
    },
    /// 利用者の項（残差はそのまま。目標との差は利用者の関数の中でとる）
    User(UserTermRef),
}

/// 歪曲の項の種類（[`TermKind::Distortion`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DistMode {
    /// 視野 1 つの歪曲
    #[default]
    At,
    /// 軸上から視野までの絶対値の最大
    Max,
    /// 校正した f-θ 歪曲（y の向きの視野の全体）
    FTheta,
    /// 基準の視野でのグリッド歪曲の係数（0〜3 が A〜D）
    Coef(usize),
}

/// 光線の量（[`TermKind::Ray`]）。面の局所座標
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RayQ {
    X,
    Y,
    Z,
    /// 方向余弦
    L,
    M,
    N,
    /// 主波長の主光線（瞳の中心）からの x・y のずれと、その長さ（同じ面。OpticStudio の TRAX・TRAY・TRAR）
    TraX,
    TraY,
    TraR,
    /// 像面での方向余弦の、主波長の主光線との差 l − l_c・m − m_c と √((l − l_c)² + (m − m_c)²)（OpticStudio の ANAX・ANAY・ANAR）
    AnaX,
    AnaY,
    AnaR,
    /// 面での x・y の、正規化瞳座標 px・py での微分（中心差分。OpticStudio の DXDX・DXDY・DYDX・DYDY）
    DxDx,
    DxDy,
    DyDx,
    DyDy,
    /// 主光線の近くの光線の焦点の、面からの z の距離 [レンズ単位]。正規化瞳座標を y（fcgt）・x（fcgs）の向きに ±0.001
    /// ずらした 2 本の光線が最も近づく点（OpticStudio の FCGT・FCGS。px・py は使わない）
    FcgT,
    FcgS,
    /// 光路長 [レンズ単位]（OpticStudio の OPTH）。無限遠物体では、同じ波長の主光線が面 1 を通る点を通り光線に垂直な
    /// 面から測る（OpticStudio 26.1 の実測どおり）。有限物体では物点から
    Opth,
    /// 大域の交点・面の後の方向余弦（OpticStudio の RAGX〜RAGC）
    Gx,
    Gy,
    Gz,
    Gl,
    Gm,
    Gn,
    /// 局所の交点の √(x² + y²)（REAR）
    R,
    /// 面の後の方向と局所の z 軸の角 [rad]（RANG）
    Ang,
    /// 面の後の方向の x・y の傾き l/n・m/n（RETX・RETY）
    TanX,
    TanY,
    /// 交点での面の法線（局所、−z 寄りの向き。RENA〜RENC）
    Nl,
    Nm,
    Nn,
    /// 入射角・射出角 [度]（RAID・RAED）と、その cos（RAIN・RAEN）
    Aoi,
    Aoe,
    CosI,
    CosE,
}

impl RayQ {
    /// 面ごとの記録から求める量
    pub fn recorded(&self) -> bool {
        !matches!(
            self,
            RayQ::X
                | RayQ::Y
                | RayQ::Z
                | RayQ::L
                | RayQ::M
                | RayQ::N
                | RayQ::TraX
                | RayQ::TraY
                | RayQ::TraR
                | RayQ::AnaX
                | RayQ::AnaY
                | RayQ::AnaR
                | RayQ::DxDx
                | RayQ::DxDy
                | RayQ::DyDx
                | RayQ::DyDy
                | RayQ::FcgT
                | RayQ::FcgS
                | RayQ::Opth
        )
    }
    /// 微分を差分で求める量
    pub fn by_diff(&self) -> bool {
        matches!(
            self,
            RayQ::Z
                | RayQ::Opth
                | RayQ::AnaX
                | RayQ::AnaY
                | RayQ::AnaR
                | RayQ::DxDx
                | RayQ::DxDy
                | RayQ::DyDx
                | RayQ::DyDy
                | RayQ::FcgT
                | RayQ::FcgS
        ) || self.recorded()
    }
    pub fn parse(s: &str) -> Result<RayQ> {
        Ok(match s.trim().to_ascii_lowercase().as_str() {
            "x" | "reax" => RayQ::X,
            "y" | "reay" => RayQ::Y,
            "z" | "reaz" => RayQ::Z,
            "l" | "reaa" => RayQ::L,
            "m" | "reab" => RayQ::M,
            "n" | "reac" => RayQ::N,
            "trax" => RayQ::TraX,
            "tray" => RayQ::TraY,
            "trar" => RayQ::TraR,
            "anax" => RayQ::AnaX,
            "anay" => RayQ::AnaY,
            "anar" => RayQ::AnaR,
            "dxdx" => RayQ::DxDx,
            "dxdy" => RayQ::DxDy,
            "dydx" => RayQ::DyDx,
            "dydy" => RayQ::DyDy,
            "fcgt" => RayQ::FcgT,
            "fcgs" => RayQ::FcgS,
            "opth" => RayQ::Opth,
            "gx" => RayQ::Gx,
            "gy" => RayQ::Gy,
            "gz" => RayQ::Gz,
            "gl" => RayQ::Gl,
            "gm" => RayQ::Gm,
            "gn" => RayQ::Gn,
            "r" => RayQ::R,
            "ang" => RayQ::Ang,
            "tanx" => RayQ::TanX,
            "tany" => RayQ::TanY,
            "nl" => RayQ::Nl,
            "nm" => RayQ::Nm,
            "nn" => RayQ::Nn,
            "aoi" => RayQ::Aoi,
            "aoe" => RayQ::Aoe,
            "cosi" => RayQ::CosI,
            "cose" => RayQ::CosE,
            _ => invalid!(
                "ray quantity {s} (x, y, z, l, m, n, trax, tray, trar, anax, anay, anar, dxdx, dxdy, dydx, dydy, fcgt, fcgs, opth, gx, gy, gz, gl, gm, gn, r, ang, tanx, tany, nl, nm, nn, aoi, aoe, cosi, cose)"
            ),
        })
    }
    pub fn name(&self) -> &'static str {
        match self {
            RayQ::X => "x",
            RayQ::Y => "y",
            RayQ::Z => "z",
            RayQ::L => "l",
            RayQ::M => "m",
            RayQ::N => "n",
            RayQ::TraX => "trax",
            RayQ::TraY => "tray",
            RayQ::TraR => "trar",
            RayQ::AnaX => "anax",
            RayQ::AnaY => "anay",
            RayQ::AnaR => "anar",
            RayQ::DxDx => "dxdx",
            RayQ::DxDy => "dxdy",
            RayQ::DyDx => "dydx",
            RayQ::DyDy => "dydy",
            RayQ::FcgT => "fcgt",
            RayQ::FcgS => "fcgs",
            RayQ::Opth => "opth",
            RayQ::Gx => "gx",
            RayQ::Gy => "gy",
            RayQ::Gz => "gz",
            RayQ::Gl => "gl",
            RayQ::Gm => "gm",
            RayQ::Gn => "gn",
            RayQ::R => "r",
            RayQ::Ang => "ang",
            RayQ::TanX => "tanx",
            RayQ::TanY => "tany",
            RayQ::Nl => "nl",
            RayQ::Nm => "nm",
            RayQ::Nn => "nn",
            RayQ::Aoi => "aoi",
            RayQ::Aoe => "aoe",
            RayQ::CosI => "cosi",
            RayQ::CosE => "cose",
        }
    }
}

/// 近軸量など系全体の量（[`TermKind::Paraxial`]）。値は [`lensbench_core::report::system_data`]（OpticStudio の
/// System Data と同じ定義、名前は OpticStudio の演算子に合わせる）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParaxQ {
    /// 有効焦点距離 [レンズ単位]（EFFL）
    Efl,
    /// 近軸倍率（有限物体、PMAG）
    Pmag,
    /// 入射瞳の位置（ENPP）
    Enpp,
    /// 入射瞳径（EPDI）
    Epd,
    /// 射出瞳の位置（EXPP）
    Expp,
    /// 射出瞳径（EXPD）
    Expd,
    /// 実効 F ナンバー（実光線、WFNO）
    Wfno,
    /// 近軸の実効 F ナンバー（PWFN）
    Pwfn,
    /// 像空間 F ナンバー（ISFN）
    Isfn,
    /// 近軸像高（PIMH）
    Pimh,
    /// 全長（面 1 から像面の手前の面まで、TOTR）
    Totr,
    /// 物体空間の NA（OBSN）
    Obsn,
    /// 像空間の NA（ISNA）
    Isna,
    /// 角倍率: 像空間と物体空間の近軸主光線の傾きの比（AMAG）
    Amag,
    /// ラグランジュ不変量: 絞りの後の n · 近軸主光線の傾き · 近軸周辺光線の高さ（LINV）
    Linv,
    /// ペッツバール和の曲率 −n′ Σ (n′ − n) c / (n n′) [1/レンズ単位]（PETC）と、その逆数の半径（PETZ）
    Petc,
    Petz,
    /// 波長 [µm]（WLEN。`wave` の波長、既定は主波長）
    Wlen,
}

impl ParaxQ {
    pub const ALL: [ParaxQ; 18] = [
        ParaxQ::Efl,
        ParaxQ::Pmag,
        ParaxQ::Enpp,
        ParaxQ::Epd,
        ParaxQ::Expp,
        ParaxQ::Expd,
        ParaxQ::Wfno,
        ParaxQ::Pwfn,
        ParaxQ::Isfn,
        ParaxQ::Pimh,
        ParaxQ::Totr,
        ParaxQ::Obsn,
        ParaxQ::Isna,
        ParaxQ::Amag,
        ParaxQ::Linv,
        ParaxQ::Petc,
        ParaxQ::Petz,
        ParaxQ::Wlen,
    ];
    pub fn parse(s: &str) -> Result<ParaxQ> {
        let t = s.trim().to_ascii_lowercase();
        Ok(match t.as_str() {
            "effl" => ParaxQ::Efl,
            "mag" => ParaxQ::Pmag,
            "epdi" => ParaxQ::Epd,
            _ => match ParaxQ::ALL.iter().find(|q| q.name() == t) {
                Some(q) => *q,
                None => invalid!("paraxial {s} ({})", ParaxQ::ALL.map(|q| q.name()).join(",")),
            },
        })
    }
    pub fn name(&self) -> &'static str {
        match self {
            ParaxQ::Efl => "efl",
            ParaxQ::Pmag => "pmag",
            ParaxQ::Enpp => "enpp",
            ParaxQ::Epd => "epd",
            ParaxQ::Expp => "expp",
            ParaxQ::Expd => "expd",
            ParaxQ::Wfno => "wfno",
            ParaxQ::Pwfn => "pwfn",
            ParaxQ::Isfn => "isfn",
            ParaxQ::Pimh => "pimh",
            ParaxQ::Totr => "totr",
            ParaxQ::Obsn => "obsn",
            ParaxQ::Isna => "isna",
            ParaxQ::Amag => "amag",
            ParaxQ::Linv => "linv",
            ParaxQ::Petc => "petc",
            ParaxQ::Petz => "petz",
            ParaxQ::Wlen => "wlen",
        }
    }
    /// 波長 wave（0 始まり、None は主波長）を主波長にした系の値。主波長を変えた系を作れなければ NaN
    pub fn value_at(&self, s: &System, wave: Option<usize>) -> f64 {
        if let Some(v) = self.at_wave(s, wave.unwrap_or(s.primary)) {
            return v;
        }
        match wave {
            Some(w) if w != s.primary => {
                let mut d = s.clone();
                match d.edit_raw(|rx| {
                    rx.primary = w;
                    Ok(())
                }) {
                    Ok(()) => self.value(&d),
                    Err(_) => f64::NAN,
                }
            }
            _ => self.value(s),
        }
    }
    /// 波長を選べる量（efl・pimh・amag・linv・petc・petz・wlen。OpticStudio の Wave）
    pub fn has_wave(&self) -> bool {
        matches!(
            self,
            ParaxQ::Efl
                | ParaxQ::Pimh
                | ParaxQ::Amag
                | ParaxQ::Linv
                | ParaxQ::Petc
                | ParaxQ::Petz
                | ParaxQ::Wlen
        )
    }
    /// 波長 w で近軸光線を追って求める量（主波長の入射瞳・EPD のまま。OpticStudio 26.1 の実測どおり）
    fn at_wave(&self, s: &System, w: usize) -> Option<f64> {
        let p = s.paraxial();
        let img = s.image();
        // 近軸主光線（物体空間の傾き 1、または有限物体で高さ 1）は p.chief と同じ打ち出しを波長 w で
        let chief = || {
            let (y0, u0) = (p.chief.0[1], p.chief.1[0]);
            s.ptrace(y0, u0, w, None)
        };
        Some(match self {
            ParaxQ::Wlen => s.wavelengths[w],
            ParaxQ::Amag => {
                let (_, uc) = chief();
                uc[img - 1] / p.chief.1[0]
            }
            // ミラーの後の符号・ペッツバール和のミラーの項は OpticStudio で確かめていないので、ミラーのある系は値を持たない
            ParaxQ::Linv if mirror_in(s, 1, s.stop()) => f64::NAN,
            ParaxQ::Petc | ParaxQ::Petz if mirror_in(s, 1, img - 1) => f64::NAN,
            ParaxQ::Linv => {
                // 主光線は最大の視野へ（傾き・高さは視野に比例）
                let (y0, u0) = (p.marginal.0[1], p.marginal.1[0]);
                let (ym, _) = s.ptrace(y0, u0, w, None);
                let (_, uc) = chief();
                let st = s.stop();
                s.n(st)[w] * uc[st] * ym[st] * lensbench_core::seidel::chief_scale(s)
            }
            ParaxQ::Petc | ParaxQ::Petz => {
                let mut sum = 0.0;
                for j in 1..img {
                    let f = &s.surfaces[j];
                    if f.ignore || f.is_coord_break() {
                        continue;
                    }
                    let (n1, n2) = (s.index_before(j, w), s.n(j)[w]);
                    sum += (n2 - n1) * f.shape().paraxial_curv() / (n1 * n2);
                }
                let c = -s.image_index(w) * sum;
                if *self == ParaxQ::Petc {
                    c
                } else {
                    1.0 / c
                }
            }
            _ => return None,
        })
    }
    /// 系の値
    pub fn value(&self, s: &System) -> f64 {
        let p = s.paraxial();
        match self {
            ParaxQ::Efl => return p.efl,
            ParaxQ::Pmag => return p.pmag,
            ParaxQ::Enpp => return p.enpp,
            ParaxQ::Epd => return p.epd,
            ParaxQ::Expp => return p.expp,
            ParaxQ::Pwfn => return p.wfno,
            ParaxQ::Isfn => return p.isfn,
            _ => {}
        }
        let d = lensbench_core::report::system_data(s);
        match self {
            ParaxQ::Expd => d.expd,
            ParaxQ::Wfno => d.wfno,
            ParaxQ::Pimh => d.pimh,
            ParaxQ::Totr => d.totr,
            ParaxQ::Obsn => d.obsn,
            ParaxQ::Isna => d.isna,
            _ => unreachable!(),
        }
    }
}

/// 利用者が定義する項（OpticStudio の UDOP 相当）。Python の関数などを包む
pub trait UserTerm: Send + Sync {
    /// 名前（表示用）
    fn name(&self) -> &str;
    /// 残差の数（系によらず一定）
    fn rows(&self) -> usize;
    /// 系の並びの残差をまとめて求める（系ごとに rows 個）。差分のヤコビアンでは、ずらした系をすべて 1 回で渡す
    fn eval(&self, systems: &[&System]) -> Result<Vec<Vec<f64>>>;
    /// 残差の偏微分（行優先 [残差][params]）。None なら差分にする。有限でない微分のあるパラメータも差分にする
    fn grad(&self, _s: &System, _params: &[Param]) -> Result<Option<Vec<f64>>> {
        Ok(None)
    }
}

/// [`UserTerm`] の共有の参照（同じ物を指すとき等しい）
#[derive(Clone)]
pub struct UserTermRef(pub Arc<dyn UserTerm>);

impl std::fmt::Debug for UserTermRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "UserTerm({}, {} 行)", self.0.name(), self.0.rows())
    }
}

impl PartialEq for UserTermRef {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

impl UserTermRef {
    /// 系の並びを評価し、行数を確かめる
    pub(crate) fn eval_checked(&self, systems: &[&System]) -> Result<Vec<Vec<f64>>> {
        let v = self.0.eval(systems)?;
        if v.len() != systems.len() {
            invalid!(
                "user term {}: {} results for {} systems",
                self.0.name(),
                systems.len(),
                v.len()
            );
        }
        for r in &v {
            if r.len() != self.0.rows() {
                invalid!(
                    "user term {}: {} residuals (expected {})",
                    self.0.name(),
                    r.len(),
                    self.0.rows()
                );
            }
            if r.iter().any(|x| !x.is_finite()) {
                invalid!("user term {}: non-finite residual", self.0.name());
            }
        }
        Ok(v)
    }
}

/// 面の形の量（[`TermKind::Shape`]）。長さはレンズ単位
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShapeQ {
    /// 面の局所座標の点 p から、x・y・z 軸まわりに tilt [deg] 回した z 軸の向きに面まで測った距離（面が向きの前なら正）。
    /// flat なら面を、クリア半径の外で縁の矢高のまま平らにする（玉の半径がクリア半径より大きい面だけ。OpticStudio の
    /// TSAG の Mode 0）
    Tsag {
        p: [f64; 3],
        tilt: [f64; 3],
        flat: bool,
    },
    /// 半径 rmin から rmax（rmax 0 はクリア半径）の y の向きの断面に当てはめた、削る体積が最小の最適球の量
    Bfs { data: BfsData, rmin: f64, rmax: f64 },
    /// 半径 rmin から rmax（rmax 0 はクリア半径）の y の向きの断面の局所の曲率 κ = z'' / (1 + z'²)^(3/2) の量
    /// （非球面の作りやすさ: 変曲点の有無など）
    Curv {
        data: CurvData,
        rmin: f64,
        rmax: f64,
    },
}

/// 断面の局所の曲率の量（[`ShapeQ::Curv`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurvData {
    /// 最小 [1/レンズ単位]
    Min,
    /// 最大
    Max,
    /// 変曲点の印: min κ·sgn（sgn は |κ| の最も大きい所の κ の符号）。0 以上なら範囲の中で曲率の符号が変わらない
    /// （変曲点が無い）。`min: 0` の片側の条件で変曲点を避ける
    Inflection,
}

impl CurvData {
    pub const ALL: [CurvData; 3] = [CurvData::Min, CurvData::Max, CurvData::Inflection];
    pub fn name(self) -> &'static str {
        match self {
            CurvData::Min => "min",
            CurvData::Max => "max",
            CurvData::Inflection => "inflection",
        }
    }
    pub fn parse(s: &str) -> Option<CurvData> {
        CurvData::ALL.into_iter().find(|d| d.name() == s)
    }
}

/// 最適球（BFS）の量。球は面の空気の側（面の後がガラスなら前、でなければ後）に置き、面との差（削る深さ）は 0 以上
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BfsData {
    /// 曲率 [1/レンズ単位]
    Curv,
    /// 曲率半径
    Radius,
    /// 球の頂点の、面の頂点からの z
    Vertex,
    /// 削る深さの最大
    Depth,
    /// 削る体積 [レンズ単位³]
    Volume,
    /// 面と球の傾き dz/dr の差の絶対値の最大
    Slope,
    /// 削る深さの RMS（面積の重み）
    DepthRms,
    /// 傾きの差の RMS（面積の重み）
    SlopeRms,
}

impl BfsData {
    pub const ALL: [BfsData; 8] = [
        BfsData::Curv,
        BfsData::Radius,
        BfsData::Vertex,
        BfsData::Depth,
        BfsData::Volume,
        BfsData::Slope,
        BfsData::DepthRms,
        BfsData::SlopeRms,
    ];
    pub fn name(self) -> &'static str {
        match self {
            BfsData::Curv => "curv",
            BfsData::Radius => "radius",
            BfsData::Vertex => "vertex",
            BfsData::Depth => "depth",
            BfsData::Volume => "volume",
            BfsData::Slope => "slope",
            BfsData::DepthRms => "depth_rms",
            BfsData::SlopeRms => "slope_rms",
        }
    }
    pub fn parse(s: &str) -> Option<BfsData> {
        BfsData::ALL.into_iter().find(|d| d.name() == s)
    }
}

impl TermKind {
    /// 1 つの値と目標の差を残差にする項の目標
    pub fn target(&self) -> Option<f64> {
        match self {
            TermKind::Mtf { dir, target, .. } if *dir != MtfDir::Both => Some(*target),
            TermKind::Paraxial { target, .. }
            | TermKind::Ray { target, .. }
            | TermKind::RayPath { target, .. }
            | TermKind::ParaxRay { target, .. }
            | TermKind::Centroid { target, .. }
            | TermKind::Opd { target, .. }
            | TermKind::Zernike { target, .. }
            | TermKind::Coupling { target, .. }
            | TermKind::Thickness { target, .. }
            | TermKind::Clearance { target, .. }
            | TermKind::Surface { target, .. }
            | TermKind::Cardinal { target, .. }
            | TermKind::Dispersion { target, .. }
            | TermKind::FNum { target, .. }
            | TermKind::Seidel { target, .. }
            | TermKind::Distortion { target, .. }
            | TermKind::Longitudinal { target, .. }
            | TermKind::LateralColor { target, .. }
            | TermKind::SurfEach { target, .. }
            | TermKind::Volume { target, .. }
            | TermKind::Shape { target, .. }
            | TermKind::Energy { target, .. }
            | TermKind::Strehl { target, .. }
            | TermKind::Param { target, .. }
            | TermKind::Spread { target, .. }
            | TermKind::Diff { target, .. }
            | TermKind::Illum { target, .. }
            | TermKind::Calc { target, .. } => Some(*target),
            _ => None,
        }
    }
}

/// 目標の向き（目標のある項だけ。[`TermKind`] の target）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Side {
    /// 値 = 目標（残差は 値 − 目標）
    #[default]
    Eq,
    /// 値 ≥ 目標（下回ったときだけ 値 − 目標、ほかは 0）
    Min,
    /// 値 ≤ 目標（上回ったときだけ 値 − 目標、ほかは 0）
    Max,
}

impl Side {
    /// 片側の条件を満たしていれば残差（とその行のヤコビアン）を 0 にする
    pub(crate) fn active(self, r: f64) -> bool {
        match self {
            Side::Eq => true,
            Side::Min => r < 0.0,
            Side::Max => r > 0.0,
        }
    }
}

/// 評価関数の項
#[derive(Debug, Clone, PartialEq)]
pub struct Term {
    /// 構成の番号（[`Problem::configs`]）
    pub config: usize,
    pub weight: f64,
    pub kind: TermKind,
    /// 目標の向き（[`Side::Min`]・[`Side::Max`] は目標のある項だけ）
    pub side: Side,
}

impl Term {
    /// 片側の条件の項で、条件を満たしている残差を 0 にする（j はその項の行のヤコビアン）
    pub(crate) fn clamp(&self, r: &mut [f64], j: Option<&mut Vec<f64>>) {
        if self.side == Side::Eq || r.len() != 1 || self.side.active(r[0]) {
            return;
        }
        r[0] = 0.0;
        if let Some(j) = j {
            j.iter_mut().for_each(|v| *v = 0.0);
        }
    }
}

/// 項の値（[`Problem::term_values`]）。値の意味は項の種類で違う
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TermValue {
    /// 目標のある項（MTF・近軸量・光線・OPD・Zernike・結合効率・重心）: 量そのもの
    Quantity(f64),
    /// 目標のない項（スポット・波面・利用者の項）: 残差の √Σr²（スポット・波面では RMS そのもの）
    Rms(f64),
}

impl TermValue {
    /// 数の値
    pub fn value(self) -> f64 {
        match self {
            TermValue::Quantity(v) | TermValue::Rms(v) => v,
        }
    }
    /// 出力用の種類の名前（`quantity`・`rms`）
    pub fn kind_name(self) -> &'static str {
        match self {
            TermValue::Quantity(_) => "quantity",
            TermValue::Rms(_) => "rms",
        }
    }
}

/// 項の光線の数（[`Problem::ray_counts`]）。波長ごとの瞳の光線を足したもの
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RayCounts {
    /// 追跡した光線
    pub total: usize,
    /// 開口でけられた光線（評価関数から除く）
    pub vignetted: usize,
    /// 追跡が止まった光線（全反射・面に届かない）
    pub stopped: usize,
}

impl Problem {
    /// 変数 q を値 x から少し（目安の大きさの 1e-4）動かすと、評価関数が小さくなるか（up なら増える向き、でなければ減る向き。
    /// 範囲は見ない）。効かない変数・追跡できない値では false
    pub fn gains(&self, x: &[f64], q: usize, up: bool) -> bool {
        let h = 1e-4 * x[q].abs().max(typical_of(self.vars[q].param.kind));
        let mut to = x.to_vec();
        to[q] += if up { h } else { -h };
        // 1e-9 は評価関数の丸めの雑音より大きい
        matches!((self.merit(x), self.merit(&to)), (Ok(a), Ok(b)) if b < a * (1.0 - 1e-9))
    }

    /// 残差から評価関数の値
    pub fn merit_of(&self, r: &[f64]) -> f64 {
        let ws = self.weight_sum();
        let ss: f64 = r.iter().map(|v| v * v).sum();
        if ws > 0.0 {
            (ss / ws).sqrt()
        } else {
            ss.sqrt()
        }
    }

    fn weight_sum(&self) -> f64 {
        self.norm
            .unwrap_or_else(|| self.terms.iter().map(|t| t.weight).sum())
    }

    /// 瞳の光線を並べる項（スポット・波面・重心）の光線の数（けられた・止まった光線。ほかの項は None）。
    /// 評価関数は光線がけられる・戻るたびに跳ぶので、開口の縁で最適化が振れるときの目安に
    pub fn ray_counts(&self, x: &[f64]) -> Result<Vec<Option<RayCounts>>> {
        let sys = self.systems(x)?;
        map_maybe_par(&self.terms, |t| {
            let (field, wave, rings, quad) = match &t.kind {
                TermKind::Spot {
                    field,
                    wave,
                    rings,
                    quad,
                    ..
                }
                | TermKind::Wavefront {
                    field,
                    wave,
                    rings,
                    quad,
                    ..
                } => (*field, *wave, *rings, *quad),
                TermKind::Centroid {
                    field, wave, rings, ..
                } => (*field, *wave, *rings, Quad::Lensbench),
                _ => return Ok(None),
            };
            let s = &sys[t.config];
            let pg = crate::pupil::apodized_gauss(s, field, rings, quad, false)?.0;
            let mut c = RayCounts::default();
            for w in waves(s, wave) {
                let tr = s.try_trace(field, &pg.0, &pg.1, Some(w), None, false)?;
                c.total += tr.rays.len();
                c.stopped += tr.rays.iter().filter(|r| r.status.surf().is_some()).count();
                c.vignetted += tr
                    .rays
                    .iter()
                    .filter(|r| r.status.is_ok() && r.vig != 0)
                    .count();
            }
            Ok(Some(c))
        })
    }
}

/// 項の残差（重みを掛ける前）から項の値
pub(super) fn term_value(k: &TermKind, r: &[f64]) -> TermValue {
    match k.target() {
        Some(target) => TermValue::Quantity(r[0] + target),
        None => TermValue::Rms(r.iter().map(|v| v * v).sum::<f64>().sqrt()),
    }
}

/// 項の残差の数
pub(super) fn term_rows(s: &System, k: &TermKind) -> usize {
    match k {
        TermKind::Spot {
            wave, rings, quad, ..
        } => 2 * waves(s, *wave).len() * quad_len(*rings, *quad),
        TermKind::Wavefront {
            wave, rings, quad, ..
        } => waves(s, *wave).len() * quad_len(*rings, *quad),
        TermKind::Mtf { dir, .. } => {
            if *dir == MtfDir::Both {
                2
            } else {
                1
            }
        }
        TermKind::Paraxial { .. }
        | TermKind::Ray { .. }
        | TermKind::RayPath { .. }
        | TermKind::ParaxRay { .. }
        | TermKind::Centroid { .. }
        | TermKind::Opd { .. }
        | TermKind::Zernike { .. }
        | TermKind::Coupling { .. }
        | TermKind::Thickness { .. }
        | TermKind::Clearance { .. }
        | TermKind::Surface { .. }
        | TermKind::Cardinal { .. }
        | TermKind::Dispersion { .. }
        | TermKind::FNum { .. }
        | TermKind::Seidel { .. }
        | TermKind::Distortion { .. }
        | TermKind::Longitudinal { .. }
        | TermKind::LateralColor { .. }
        | TermKind::SurfEach { .. }
        | TermKind::Volume { .. }
        | TermKind::Shape { .. }
        | TermKind::Energy { .. }
        | TermKind::Strehl { .. }
        | TermKind::Param { .. }
        | TermKind::Spread { .. }
        | TermKind::Diff { .. }
        | TermKind::Illum { .. }
        | TermKind::Calc { .. } => 1,
        TermKind::User(u) => u.0.rows(),
    }
}

/// 面 a から b までにミラーがあるか（無視する面を除く）
pub(super) fn mirror_in(s: &System, a: usize, b: usize) -> bool {
    s.surfaces
        .get(a..=b)
        .unwrap_or(&[])
        .iter()
        .any(|f| !f.ignore && f.is_mirror())
}
