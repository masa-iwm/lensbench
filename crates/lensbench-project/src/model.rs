//! プロジェクトファイルの形（ブロック・面・状態・環境）と状態の当て方

use super::*;
pub use crate::polarizer::{PlateSpec, PolarizerSpec, WaveplateSpec};
use lensbench_core::error::{code, Error};
use lensbench_core::system::{GlassTemplate, InputPolarization};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Wave {
    /// 波長 [µm]
    pub um: f64,
    /// 重み（省略は 1）
    #[serde(
        default = "wave_weight",
        skip_serializing_if = "crate::defaults::is_one"
    )]
    pub weight: f64,
}

impl Wave {
    /// 重み 1 の波長 um [µm]
    pub fn um(um: f64) -> Wave {
        Wave { um, weight: 1.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApertureSpec {
    /// 開口の種類
    #[serde(rename = "type")]
    pub kind: ApertureKind,
    /// 開口の値（種類の単位: 入射瞳径 mm・F 値・NA など）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub value: f64,
}

/// 視野の種類（core の [`FieldKind`]）
pub use lensbench_core::system::FieldKind;

/// 条件で定める視野の条件。面はブロックの面か物体面・像面（[`SurfAt`]）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
#[serde(tag = "cond", rename_all = "snake_case")]
pub enum FieldSolveSpec {
    /// 面 surface での主光線の位置 = 視野の値
    Position {
        /// 面（ブロックの面か物体面・像面）
        surface: SurfAt,
    },
    /// 面 s1・s2 での主光線の方向余弦 (l, m) の和 = 視野の値（法線入射で戻るなら 0）
    DirSum {
        /// 1 つ目の面
        s1: SurfAt,
        /// 2 つ目の面
        s2: SurfAt,
    },
    /// 差（s1 − s2）= 視野の値
    DirDiff {
        /// 引かれる側の面
        s1: SurfAt,
        /// 引く側の面
        s2: SurfAt,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FieldsSpec {
    /// 視野の種類（省略は angle）
    #[serde(rename = "type", default)]
    pub kind: FieldKind,
    /// 視野の (x, y)
    pub points: Vec<[f64; 2]>,
    /// 視野ごとの重み（省略は 1）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub weights: Vec<f64>,
    /// type = solve のときの条件
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solve: Option<FieldSolveSpec>,
    /// 視野の正規化（瞳・視野の座標の 1 を何にとるか。.zmx の FTYP の 6 番目）
    #[serde(default, skip_serializing_if = "is_radial")]
    pub norm: FieldNorm,
    /// 視野ごとのケラレ係数 [VDX, VDY, VCX, VCY, VAN]（.zmx の VDXN〜VANN、VAN は度）。省略した視野は 0
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vignetting: Vec<[f64; 5]>,
}

fn is_radial(n: &FieldNorm) -> bool {
    *n == FieldNorm::Radial
}

impl Default for FieldsSpec {
    fn default() -> Self {
        FieldsSpec {
            kind: FieldKind::Angle,
            points: vec![[0.0, 0.0]],
            weights: Vec::new(),
            solve: None,
            norm: FieldNorm::Radial,
            vignetting: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OffMode {
    /// 長さごと除く
    #[default]
    Collapse,
    /// 同じ長さの空気で残す
    Air,
}

/// ブロックの置き方（ON/OFF、偏心・傾き）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct Place {
    /// 系に入れるか（false で外す。外し方は `off`）
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub on: bool,
    /// `on` が false のときの外し方: `collapse` は長さごと除き、`air` は同じ長さの空気で残す
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub off: OffMode,
    /// 偏心 [mm]
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub decenter: [f64; 2],
    /// 傾き x・y・z [deg]（前面の頂点のまわり、x → y → z の順）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub tilt: [f64; 3],
}

impl Default for Place {
    fn default() -> Self {
        Place {
            on: true,
            off: OffMode::Collapse,
            decenter: [0.0; 2],
            tilt: [0.0; 3],
        }
    }
}

impl Place {
    pub(crate) fn moved(&self) -> bool {
        self.decenter
            .iter()
            .chain(self.tilt.iter())
            .any(|v| *v != 0.0)
    }
}

/// 複屈折材の板の入口・出口の面。`{"in": {"axis": [x, y, z]}}` か `"out"`
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BireSpec {
    In {
        /// 2: 波長板（常光の道で、常光・異常光の両方の位相）、0: 常光の成分だけ、1: 異常光の道で異常光の成分だけ、3: 異常光の道で両方の位相（異常光の道は walk-off して進む）。OpticStudio の Mode
        #[serde(default = "two_u8")]
        mode: u8,
        /// 結晶軸の向き（面の局所座標）
        axis: [f64; 3],
    },
    Out,
}

pub(crate) fn two_u8() -> u8 {
    2
}

/// 面の半直径: 数 [mm] か "auto"（全視野・全波長の主光線と瞳の縁の光線から求める）
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Semi {
    Value(f64),
    Auto(AutoWord),
}

/// [`Semi::Auto`] の綴り "auto"
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum AutoWord {
    Auto,
}

impl Default for Semi {
    fn default() -> Self {
        Semi::Value(0.0)
    }
}

impl From<f64> for Semi {
    fn from(v: f64) -> Self {
        Semi::Value(v)
    }
}

impl Semi {
    pub const AUTO: Semi = Semi::Auto(AutoWord::Auto);

    /// 数の値（自動なら 0。系を作ると光線から求める）
    pub fn value(self) -> f64 {
        match self {
            Semi::Value(v) => v,
            Semi::Auto(_) => 0.0,
        }
    }

    pub fn is_auto(self) -> bool {
        matches!(self, Semi::Auto(_))
    }

    /// 面の半直径（自動ならその印）
    pub fn of(d: &Surface) -> Semi {
        if d.semi_auto {
            Semi::AUTO
        } else {
            Semi::Value(d.semi)
        }
    }
}

/// 面の開口（偏心 dx・dy は省略で 0）
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SurfAperture {
    /// 円（最小・最大半径）。最小の半径は穴で、穴の中を通る光線は止まる（順次の追跡。非順次の追跡では素通り）
    Circular {
        /// 最小の半径 [mm]（穴の半径。省略は 0）
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        min: f64,
        /// 最大の半径 [mm]
        max: f64,
        /// 偏心 x [mm]
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        dx: f64,
        /// 偏心 y [mm]
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        dy: f64,
        /// 穴の中心の、円の中心からのずれ x [mm]（軸外の穴。省略は 0）
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        hole_dx: f64,
        /// 穴の中心の、円の中心からのずれ y [mm]（省略は 0）
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        hole_dy: f64,
    },
    /// 矩形（x・y の半幅）
    Rect {
        /// x の半幅 [mm]
        hx: f64,
        /// y の半幅 [mm]
        hy: f64,
        /// 偏心 x [mm]
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        dx: f64,
        /// 偏心 y [mm]
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        dy: f64,
    },
    /// 楕円（x・y の半軸）
    Ellipse {
        /// x の半軸 [mm]
        hx: f64,
        /// y の半軸 [mm]
        hy: f64,
        /// 偏心 x [mm]
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        dx: f64,
        /// 偏心 y [mm]
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        dy: f64,
    },
    /// 円形の遮蔽（最小〜最大半径の間を遮る）
    Obscuration {
        /// 遮る範囲の最小の半径 [mm]（省略は 0）
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        min: f64,
        /// 遮る範囲の最大の半径 [mm]
        max: f64,
        /// 偏心 x [mm]
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        dx: f64,
        /// 偏心 y [mm]
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        dy: f64,
    },
    /// スパイダー（中心から外へ伸びる幅 width の腕 arms 本を遮る。最初の腕は +x、360° を等分）
    Spider {
        /// 腕の幅 [mm]
        width: f64,
        /// 腕の数
        arms: u32,
        /// 偏心 x [mm]
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        dx: f64,
        /// 偏心 y [mm]
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        dy: f64,
    },
    /// 浮動開口（半径は面の半直径。違うときだけ semi）
    Floating {
        /// 半径 [mm]（省略は面の半直径）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        semi: Option<f64>,
    },
}

/// 玉の出どころ。JSON は鍵 1 つで種類を書く: `{"surfaces": […]}`・`{"catalog": {"vendor", "part"}}`・
/// `{"file": {"path", "lens", "config"}}`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(into = "LensSourceRepr", from = "LensSourceRepr")]
pub enum LensSource {
    /// .zmx の k 番目の玉（玉だけを数える、1 始まり）。lensbench の系の .json でもよい
    Zmx {
        zmx: String,
        lens: usize,
        /// .zmx・システムの .json のマルチコンフィグの番号（1 始まり）
        config: usize,
    },
    /// レンズカタログ（メーカーと型番）
    Catalog { vendor: String, part: String },
    /// 面を直接
    Surfaces { surfaces: Vec<SurfSpec> },
}

/// [`LensSource`] の JSON の形
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum LensSourceRepr {
    /// 面を直接並べる
    Surfaces(Vec<SurfSpec>),
    /// レンズカタログの玉（メーカーと型番）
    Catalog(crate::PartRef),
    /// ファイル（.zmx・系の .json）の玉
    File(FileLens),
}

/// ファイル（.zmx・系の .json）の玉
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FileLens {
    /// ファイルのパス
    path: String,
    /// 玉だけを数えた番号（1 始まり）
    #[serde(default = "one", skip_serializing_if = "crate::defaults::is_first")]
    lens: usize,
    /// マルチコンフィグの番号（1 始まり）
    #[serde(default = "one", skip_serializing_if = "crate::defaults::is_first")]
    config: usize,
}

impl From<LensSourceRepr> for LensSource {
    fn from(r: LensSourceRepr) -> Self {
        match r {
            LensSourceRepr::Surfaces(surfaces) => LensSource::Surfaces { surfaces },
            LensSourceRepr::Catalog(c) => LensSource::Catalog {
                vendor: c.vendor,
                part: c.part,
            },
            LensSourceRepr::File(f) => LensSource::Zmx {
                zmx: f.path,
                lens: f.lens,
                config: f.config,
            },
        }
    }
}

impl From<LensSource> for LensSourceRepr {
    fn from(s: LensSource) -> Self {
        match s {
            LensSource::Surfaces { surfaces } => LensSourceRepr::Surfaces(surfaces),
            LensSource::Catalog { vendor, part } => {
                LensSourceRepr::Catalog(crate::PartRef { vendor, part })
            }
            LensSource::Zmx { zmx, lens, config } => LensSourceRepr::File(FileLens {
                path: zmx,
                lens,
                config,
            }),
        }
    }
}

impl JsonSchema for LensSource {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "LensSource".into()
    }
    fn json_schema(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
        LensSourceRepr::json_schema(g)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(remote = "Self", tag = "type", rename_all = "snake_case")]
pub enum Block {
    Lens {
        /// ブロックの id（状態の `set`・面のピックアップ・`join` などから指す名前、プロジェクトの中で重ならない）。省略は無名で、指せない
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        id: String,
        /// 玉の中身: 面を直接並べる（`surfaces`）・レンズカタログの品（`catalog`）・ファイルの玉（`file`）
        source: LensSource,
        /// 玉を裏返して置く（面の並びを逆にする）
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        reversed: bool,
        /// 玉の縁（縁の輪と円柱）の仕上げ（非順次の追跡だけ）。反射率を書くと縁は光を通さない（塗った縁）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        edge: Option<crate::finish::Finishing>,
        /// 大域の座標に置く（[`crate::At`]。`o` は玉の最初の面の頂点、`tilt` は玉の軸の傾き。省くと、ブロックの並びで前の
        /// ブロックの後に置く）。前のブロックから座標ブレークで移し（前の air の長さは位置に効かない）、後ろのブロックは
        /// 玉の軸の上に続く。偏心・傾きとは一緒に書けない
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<crate::At>,
        #[serde(flatten)]
        place: Place,
        #[serde(flatten)]
        faces: FaceMods,
    },
    Air {
        /// ブロックの id（状態の `set`・面のピックアップ・`join` などから指す名前、プロジェクトの中で重ならない）。省略は無名で、指せない
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        id: String,
        /// 間隔 [mm]（光の進む向きが正）
        t: f64,
        /// 間隔を満たす媒質（液浸の油・水など、ガラスの名前か屈折率の数）。省略は空気。最後の間隔なら像空間の媒質
        #[serde(default, skip_serializing_if = "Option::is_none")]
        medium: Option<MediumSpec>,
    },
    /// 絞り（空気中のダミー面）
    Stop {
        /// ブロックの id（状態の `set`・面のピックアップ・`join` などから指す名前、プロジェクトの中で重ならない）。省略は無名で、指せない
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        id: String,
        /// 絞りの面の半直径 [mm]（数だけで、面の `semi` と違い "auto" は書けない。省略は 0）。光線は切らない（切るのは `aperture`）
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        semi: f64,
        /// 絞りの面の開口（面の `aperture` と同じ形。省略なら開口なし: 絞りの径は semi だけで、絞りの外へ打った光線は切らない）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        aperture: Option<SurfAperture>,
        /// 開口の外の板の散乱（非順次の追跡だけ）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scatter: Option<lensbench_core::scatter::Scatter>,
        /// 開口の外の板の反射率（0〜1、省略で 0 = 黒。非順次の追跡だけ）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reflectance: Option<f64>,
        #[serde(flatten)]
        place: Place,
        #[serde(flatten)]
        faces: FaceMods,
    },
    /// 鏡。面は `surface`（[`SurfSpec`]。働きを書かなければ反射、厚さ・媒質は書けない）
    Mirror {
        /// ブロックの id（状態の `set`・面のピックアップ・`join` などから指す名前、プロジェクトの中で重ならない）。省略は無名で、指せない
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        id: String,
        /// 折り曲げの角 x・y [deg]。鏡の前後で同じ角だけ回し、光軸が反射した向きに従う（後ろは回す順を逆にして、
        /// 2 軸でも後の軸が反射した光軸に乗る）。`back` では書けない（鏡の傾きは置き方の `tilt`）
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        fold: [f64; 2],
        /// 軸外の鏡（軸外放物面鏡など）: 親の面の頂点から切り出しの中心までの x・y [mm]。`surface` は親の面で、入る光軸は
        /// 切り出しの中心を通り親の軸に平行。出る光軸は切り出しの中心で反射した主光線（向きは面から決まる）。開口は中心
        /// `off_axis`・半径 `semi` の円（`aperture` を書けば、その偏心は切り出しの中心から）。`fold`・`back`、面の
        /// `before`・`after` とは一緒に書けない。置き方の偏心・傾きは切り出しの中心のまわりの取り付けのずれ。
        /// カタログの鏡（`source`）では品の鏡のブロックの値と同じにする（違えば誤り）
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        off_axis: [f64; 2],
        /// 鏡の面（曲率・形・半直径・開口・膜など）。`source` があれば書けない
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        surface: Box<SurfSpec>,
        /// カタログの鏡: 面は品から引く（変えるのは `surface_edits`）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<crate::PartSource>,
        /// 往路を戻る: 鏡より前のブロックを、逆の順・逆の向きにたどる（群の中の鏡なら、群の前のブロックも）
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        back: bool,
        /// 大域の座標に置く（[`crate::At`]。`o` は鏡の頂点、`tilt` は鏡の軸（来る光が進む向きが z）の傾き）。前のブロックから
        /// 座標ブレークで移し、後ろのブロックは来た光軸を鏡で反射した軸の上に続く（`fold` と同じ）。`fold`・`off_axis`・
        /// `back`・偏心・傾きとは一緒に書けない
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<crate::At>,
        /// 置き方。偏心・傾きは鏡だけを動かす取り付けのずれで、光軸は `fold` の向きのまま（鏡の頂点のまわり）
        #[serde(flatten)]
        place: Place,
        #[serde(flatten)]
        faces: FaceMods,
    },
    /// 面の並び（玉に分けない）。間に空気のある玉・平板も 1 つに並べられる。最後の面の後は空気、鏡は書けない
    Surfaces {
        /// ブロックの id（状態の `set`・面のピックアップ・`join` などから指す名前、プロジェクトの中で重ならない）。省略は無名で、指せない
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        id: String,
        /// 面（前から順に。最後の面の厚さが次のブロックまでの間隔）
        surfaces: Vec<SurfSpec>,
        #[serde(flatten)]
        place: Place,
        #[serde(flatten)]
        faces: FaceMods,
    },
    /// 取り込み: .zmx・lensbench の系（`source.file`）か、ユーザーカタログの項目（`source.user`、群と同じに入れる）
    Import {
        /// ブロックの id（状態の `set`・面のピックアップ・`join` などから指す名前、プロジェクトの中で重ならない）。省略は無名で、指せない
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        id: String,
        source: ImportSource,
        /// 玉モードの群（.zmx の面の範囲。`source.file` の .zmx だけ）
        #[serde(default, skip_serializing_if = "crate::defaults::is_empty")]
        groups: Vec<ZmxGroup>,
        /// 取り込んだ中のブロックの値を変える（中のブロックの id → 変える値。状態の `set` と同じ形で、中の取り込みの
        /// 中は道 `U/L2`）。取り込んだプロジェクト（.json）とカタログの品だけ。状態の `set` の `T/L2` もここに足して当てる
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        set: BTreeMap<String, Map<String, Value>>,
        /// カタログの品を裏返して置く（玉のブロックの `reversed` と同じ。玉が複数なら、間の空気ごと順を逆にする。面の番号は
        /// 置いた向きで前から数える）。中身が玉（平板も）と空気だけの品に書ける。ファイルの取り込みには書けない
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        reversed: bool,
        #[serde(flatten)]
        place: Place,
        #[serde(flatten)]
        faces: FaceMods,
    },
    /// ビームスプリッター（[`SplitterSpec`]）。id が要る
    Splitter {
        /// ブロックの id（状態の `set`・面のピックアップ・`join` などから指す名前、プロジェクトの中で重ならない）。省略は無名で、指せない
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        id: String,
        /// カタログの BS: 中身（形・寸法・ガラス・膜・分岐比）は品から引き、ブロックには使い方（angle・arm・ports・at）
        /// だけを書く
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<crate::PartSource>,
        #[serde(flatten)]
        spec: SplitterSpec,
        #[serde(flatten)]
        place: Place,
    },
    /// プリズム（直角プリズム・ダハ・コーナーキューブ・ナイフエッジの直角プリズムミラー、[`crate::prism::PrismSpec`]）
    Prism {
        /// ブロックの id（状態の `set`・面のピックアップ・`join` などから指す名前、プロジェクトの中で重ならない）。省略は無名で、指せない
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        id: String,
        /// カタログのプリズム: 形（種類・寸法・ガラス・膜）は品から引き、ブロックには使い方（mode・roll・rotate・offset・order・clip）
        /// と置き方だけを書く
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<crate::PartSource>,
        #[serde(flatten)]
        spec: crate::prism::PrismSpec,
        /// 置き方。偏心・傾きはプリズムだけを動かす取り付けのずれで、後ろの光軸はずれの無い形のまま
        #[serde(flatten)]
        place: Place,
    },
    Group {
        /// ブロックの id（状態の `set`・面のピックアップ・`join` などから指す名前、プロジェクトの中で重ならない）。省略は無名で、指せない
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        id: String,
        /// 群の名前（表示だけ）
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        name: String,
        /// 群の役割（ズーム・フォーカス・固定。表示と既定の変数の組だけに使う）
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        role: Option<Role>,
        /// 群の移動 [mm]（光の進む向きが正）。前の間隔に足し、後の間隔から引く
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        shift: f64,
        /// 群の中のブロック（前から順に）
        blocks: Vec<Block>,
        #[serde(flatten)]
        place: Place,
        #[serde(flatten)]
        faces: FaceMods,
    },
    /// 合流: 別の所（BS の別の腕など）に置いた BS `splitter` へ、口 `port` から入る（マッハツェンダー・リング）。
    /// BS の位置はその BS を書いた所で決まり、ここから BS までの間は置いた位置へ座標ブレークで移す（距離は書かない）。
    /// 並びの最後に置く。BS を通った後は、出た口の分岐へ進む（分岐の無い BS で、1 回目に出た口へ出れば BS の後の
    /// ブロックへ続く。ほかの口へ出ればシステムはそこで終わる）
    Join {
        /// ブロックの id（状態の `set`・面のピックアップ・`join` などから指す名前、プロジェクトの中で重ならない）。省略は無名で、指せない
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        id: String,
        /// 入る BS の id
        splitter: String,
        /// 入る口（a・b・c・d）
        port: JoinPort,
    },
    /// プリズムをもう 1 度通る: 前に置いたプリズムのブロック `prism`（id）の面へ座標ブレークで移って通り、出口の軸に
    /// 続く（プリズムの位置・ずれはそのブロックを書いた所で決まる。間の空気の長さは位置に効かない）。`order` を
    /// 省くと今の光軸が通る順（[`crate::prism`]）
    Pass {
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        id: String,
        /// 通るプリズムのブロックの id
        prism: String,
        /// 反射面の順（面の名前を当たる順に）。省くと今の光軸が通る順
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        order: String,
    },
    /// 検出器（登録した種類、[`DetectorBlock`]）。`"type"` は種類の名前（このクレートの組み込みの名前でないもの）。
    /// 読み書きは下の Deserialize・Serialize の実装で、スキーマは [`crate::schema`] が足す
    #[serde(skip)]
    Detector(DetectorBlock),
}

/// 組み込みのブロックの `"type"`（[`Block`] の検出器以外の種類）。これ以外の名前は検出器（[`detectors`]）
pub const BUILTIN_BLOCKS: [&str; 11] = [
    "lens", "air", "stop", "mirror", "surfaces", "import", "splitter", "prism", "pass", "group",
    "join",
];

/// ブロックの id
pub(crate) fn block_id(b: &Block) -> &str {
    match b {
        Block::Lens { id, .. }
        | Block::Air { id, .. }
        | Block::Stop { id, .. }
        | Block::Mirror { id, .. }
        | Block::Surfaces { id, .. }
        | Block::Import { id, .. }
        | Block::Detector(DetectorBlock { id, .. })
        | Block::Splitter { id, .. }
        | Block::Prism { id, .. }
        | Block::Join { id, .. }
        | Block::Pass { id, .. }
        | Block::Group { id, .. } => id,
    }
}

/// 合流の口（BS の口 A・B・C・D、[`Block::Join`]）
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum JoinPort {
    A,
    B,
    C,
    D,
}

impl JoinPort {
    /// 口の番号（A 0・B 1・C 2・D 3）
    pub fn index(self) -> usize {
        match self {
            JoinPort::A => 0,
            JoinPort::B => 1,
            JoinPort::C => 2,
            JoinPort::D => 3,
        }
    }
}

/// 検出器のブロック（[`Block::Detector`]）。`"type"` は登録した種類（[`detectors`]）、ほかの項目は種類ごと
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, JsonSchema)]
pub struct DetectorBlock {
    /// 種類（[`detectors::register`] で登録した名前）
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub id: String,
    /// 種類ごとの項目
    #[serde(flatten)]
    pub params: Map<String, Value>,
}

impl DetectorBlock {
    /// 項目を種類の登録で確かめる（登録していない種類は誤り）
    pub fn check(&self) -> lensbench_core::Result<()> {
        let k = detectors::get(&self.kind).ok_or_else(|| {
            if OLD_BLOCK_TYPES.contains(&self.kind.as_str()) {
                let hint = OLD_FORMAT_HINT;
                format!("unknown block type {:?} ({hint})", self.kind)
            } else {
                detectors::unknown(&self.kind, &BUILTIN_BLOCKS)
            }
        })?;
        let err = |e: &dyn std::fmt::Display| format!("{} {}: {e}", self.kind, self.id);
        // カタログの参照のセンサは形だけを確かめ、値は解析が読むとき（カタログを引ける所）に確かめる
        if let Some(r) = self
            .params
            .get("sensor")
            .and_then(crate::device_ref::sensor_ref)
        {
            r.map_err(|e| err(&e))?;
            let mut m = self.params.clone();
            m.insert("sensor".into(), crate::device_ref::placeholder_sensor());
            return Ok((k.check)(&m).map_err(|e| err(&e))?);
        }
        Ok((k.check)(&self.params).map_err(|e| err(&e))?)
    }
}

impl<'de> Deserialize<'de> for Block {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let v = Value::deserialize(d)?;
        match v.get("type").and_then(Value::as_str) {
            Some(t) if !BUILTIN_BLOCKS.contains(&t) => serde_json::from_value(v)
                .map(Block::Detector)
                .map_err(D::Error::custom),
            _ => Block::deserialize(v).map_err(D::Error::custom),
        }
    }
}

impl Serialize for Block {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Block::Detector(d) => d.serialize(s),
            b => Block::serialize(b, s),
        }
    }
}

/// 検出器のブロックの種類・項目を確かめる（群の中・BS の口の先も。置き場所は展開で確かめる）
pub(crate) fn check_detectors(blocks: &[Block]) -> lensbench_core::Result<()> {
    for b in blocks {
        match b {
            Block::Detector(d) => d.check()?,
            Block::Group { blocks, .. } => check_detectors(blocks)?,
            Block::Splitter { spec, .. } => {
                for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    check_detectors(l)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// BS の口の先で、往路を戻る鏡（`back`）の後にブロックが無いか確かめる（群の中も並びの順に見る）。戻る鏡で
/// 光は BS へ戻るので、後のブロックはどの経路でも通らない。置き方の `on` によらない（状態で変わるので）
pub(crate) fn check_branches(blocks: &[Block]) -> lensbench_core::Result<()> {
    /// 並びを群の中まで順にたどり、口の先なら戻る鏡の後を探す（mirror は見つけた戻る鏡の id）
    fn walk<'b>(
        blocks: &'b [Block],
        port: bool,
        mirror: &mut Option<&'b str>,
    ) -> lensbench_core::Result<()> {
        for b in blocks {
            if let Some(m) = mirror {
                return Err(format!(
                    "mirror {m} goes back in a BS branch, so it must be the last block of the branch"
                )
                .into());
            }
            match b {
                Block::Mirror { id, back: true, .. } if port => *mirror = Some(id.as_str()),
                Block::Group { blocks, .. } => walk(blocks, port, mirror)?,
                Block::Splitter { spec, .. } => {
                    for list in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        walk(list, true, &mut None)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    walk(blocks, false, &mut None)
}

/// 群の役割
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Zoom,
    Focus,
    Fixed,
}

/// .zmx の取り込みの中の群（玉モード）: 面 from〜to に始まる玉・鏡・面と、その間の空気
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct ZmxGroup {
    /// 群の id（状態の `set` などから指す名前）。省略は無名
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub id: String,
    /// 群の名前（表示だけ）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub name: String,
    /// 群の役割（ズーム・フォーカス・固定）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub role: Option<Role>,
    /// 群の最初の面（.zmx の面の番号）。この面に始まる玉・鏡・面から
    pub from: usize,
    /// 群の最後の面（.zmx の面の番号）。この面に始まる玉・鏡・面まで
    pub to: usize,
    /// 群の移動 [mm]。前の間隔の値（.zmx の厚さの向き）に足し、後の間隔から引く
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub shift: f64,
    #[serde(flatten)]
    pub place: Place,
    #[serde(flatten)]
    pub faces: FaceMods,
}

/// 状態（マルチコンフィグに当たる）: 値の変更の組
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, JsonSchema)]
pub struct State {
    /// 状態の名前
    pub name: String,
    /// ブロックの id → 変える値（ブロックの JSON の項目名と値）。群・.zmx の中の群も id で指す
    #[serde(default, deserialize_with = "crate::surface_edit::read_state_set")]
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub set: BTreeMap<String, Map<String, Value>>,
    /// 系の値（物体距離・開口・視野など、プロジェクトの JSON の項目名と値）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub system: Map<String, Value>,
    /// マルチコンフィグのピックアップ（[`crate::state_picks::StatePick`]。`set`・`system` の後に当てる）
    #[serde(default, skip_serializing_if = "crate::defaults::is_empty")]
    pub picks: Vec<crate::state_picks::StatePick>,
}

/// 前の版の書式のファイルを読めないときの案内。変換（`project upgrade`）は v0.21.0 にだけあり、プロジェクト・
/// ユーザーカタログ・システムファイルを一度で今の書式に書き換える
pub const OLD_FORMAT_HINT: &str = "if it was written before v0.21.0, convert it once with `lensbench project upgrade <file>` of lensbench v0.21.0";

/// 前の版の書式のブロックの種類（版 1 の取り込み。今は `import`）
const OLD_BLOCK_TYPES: [&str; 2] = ["zmx", "user"];

/// プロジェクトファイルの形式の印（[`Project::format`]）
pub const PROJECT_FORMAT: &str = "lensbench-project";
/// プロジェクトファイルの形式の版。これより新しい版のファイルは読まない（知らない項目を落として黙って計算しないよう）
pub const PROJECT_FORMAT_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Project {
    /// 形式の印 "lensbench-project"。書くときはいつも付ける（省略したファイルは今の版として読む）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// 形式の版（今は 2）。読める版より新しい・古い（版 1）なら誤り
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format_version: Option<u32>,
    /// 系の名前
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub name: String,
    /// 使うガラスカタログの名前の並び（省略は ["SCHOTT"]）
    #[serde(default = "default_catalogs")]
    pub glass_catalogs: Vec<String>,
    /// 膜（名前 → フィルタの透過特性・表）。面の `coat` に名前を書いて使う。ユーザーカタログの同じ名前より優先
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub coatings: BTreeMap<String, filter::CoatSpec>,
    /// 膜ファイル（OpticStudio の COATING.DAT の形）。面の `coat` の名前を、`coatings` に無ければこのファイルで引く。
    /// 相対パスはプロジェクトのフォルダから、そこに無ければ材料の検索フォルダから。取り込んだ .zmx の膜ファイルより優先
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coating_file: Option<String>,
    /// 膜の実測表・モデルのファイル（LBCT・LBCM など、位相つき）。相対パスはプロジェクトのフォルダから。並びの後のものが勝つ
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub coating_tables: Vec<String>,
    /// ZPL のマクロ（名前 `name` と文 `source`、.ZPL の中身）。ブロックの `surface_ops` の `add_solve` で種類
    /// `macro_curv`・`macro_thick` の `param` にこの並びの番号（0 始まり）を書いて使う。マクロのファイルは読まない
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub macros: Vec<lensbench_core::zpl_solve::Macro>,
    /// 波長の並び
    pub wavelengths: Vec<Wave>,
    /// 主波長の番号（1 始まり）
    #[serde(default = "one")]
    pub primary: usize,
    /// 系の開口
    pub aperture: ApertureSpec,
    /// 視野
    #[serde(default)]
    pub fields: FieldsSpec,
    /// 物体面から最初のブロックまで [mm]（省略で無限遠）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub object_distance: Option<f64>,
    /// 光線エイミング（省略はなし）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub aiming: Aiming,
    /// 物体側テレセントリック（物体距離が有限のときだけ）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub telecentric: bool,
    /// 像空間をアフォーカルにする
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub afocal: bool,
    /// アフォーカルの像空間の角度の単位（既定はミリラジアン）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub afocal_unit: AfocalUnit,
    /// 浮動開口（半直径を固定した面）の外の光線をけるか（既定はける。OpticStudio と同じ）
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub floating_clip: bool,
    /// 機構部品（`mechanics`）の穴の外に出た光線を、解析の光線追跡でもけるか（既定はける。false ならけられは
    /// 機構のケラレの解析だけで見て、レイアウト図では切られる点から後ろを薄く描く）
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub mech_clip: bool,
    /// 瞳の振幅の分布（`"uniform"`・`{"gaussian": G}`・`"cosine_cubed"`。省略は一様）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub apodization: lensbench_core::pupil::Apodization,
    /// OPD の基準（.zmx の ROPD。省略は 2: 出射瞳の参照球）
    #[serde(default = "two_i64", skip_serializing_if = "is_two_i64")]
    pub ropd: i64,
    /// 光線エイミングの瞳のずれ・圧縮（.zmx の PUSH と RAIM の 10 番目。追跡には効かない）。省略は全部 0
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub aim_pupil: lensbench_core::system::AimPupil,
    /// 系の入射偏光（.zmx の POLS。膜・偏光を入れる解析の入射の偏光）。省略は偏光なし
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub input_pol: InputPolarization,
    /// ガラス置換のテンプレート（OpticStudio の Glass Substitution Template、.zmx の GSTD）。最適化のガラスの置き換えの候補を絞る
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub glass_template: GlassTemplate,
    /// 定義した視野以外の点のケラレ係数の求め方（`"continuous"`・`"opticstudio"`。省略は連続）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vig_interp: Option<lensbench_core::system::VigInterp>,
    /// 射影方式: 画角 θ と理想の像高の関係（`"tan"`（f tan θ、省略の値）・`"theta"`（f θ）・`"sin"`・`"equisolid"`・
    /// `"stereographic"`・`{"poly": [c₁, …]}`・`{"table": {"theta_deg": […], "ratio": […]}}`）。視野の近軸像高が従う。状態では変えられない
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub projection: lensbench_core::projection::Projection,
    /// ブロックの並び（光の通る順）
    pub blocks: Vec<Block>,
    /// 状態の並び（マルチコンフィグに当たる）
    #[serde(default, skip_serializing_if = "crate::defaults::is_empty")]
    pub states: Vec<State>,
    /// ビームスプリッターの経路（BS を通る順の T・R）。省略で各 BS の arm。状態の system でも変えられる
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// 光束の組（名前つきの経路）。光束の名前は状態の名前の代わりに使え、光束の状態を当てて経路を選んだ系になる
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub beams: Vec<Beam>,
    /// 光源（パワー・スペクトル・出方）。光束の `source` が id で選ぶ（光量の通し計算 `power-budget`）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<crate::light::LightSource>,
    /// 当てた光束の `turn`（[`Beam::turn`]、折り返す順）。[`Project::with_state`] で光束から写す（ファイルには書かない）
    #[serde(skip)]
    #[schemars(skip)]
    pub turn: Vec<crate::beams::TurnFace>,
    /// 機構部品（チューブ・ケージ板・マウント）。光線の追跡は変えず、ケラレの確認（`mech-check`）と描画に使う
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mechanics: Vec<MechPlacement>,
    /// 部品表（`bom`）の利用者の欄: 品ごとの価格・通貨・納期・メモ。同じ品は 1 か所に書けば全部の行に出る。展開には使わない
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<PartInfo>,
    /// ボタンで光源・カメラに合わせた印（合わせたときの引数）。合わせた値は系の普通の値で、品や値が変わって
    /// 合わなくなったら注意を出すために、同じ引数で合わせ直した値と比べる（serve の `fit_check`）。展開には使わない
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fitted: Vec<crate::fit_mark::FitMark>,
    /// カタログに無いガラスの代わりのモデルガラス（使っている間は serve の `notices` が注意を出す。展開には使わない）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub glass_stand_ins: Vec<crate::notices::GlassStandIn>,
    /// 動かす量（状態が `set` する値）の範囲（[`crate::ranges::Range`]）。展開には使わず、範囲の確かめ（`range-check`）と
    /// 最適化・ズームの変数の既定の範囲に使う
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ranges: Vec<crate::ranges::Range>,
    /// 動き（[`crate::motions::Motion`]）: ズーム・フォーカスの位置の表。位置を選んで読むと、状態を当てた後の値に当てる
    /// （[`Project::with_motions`]）。位置を選ばなければ使わない
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub motions: Vec<crate::motions::Motion>,
    /// 大域座標の基準の面（.zmx の GLRS。書き出し・3D の座標の原点）。ブロックの面 `{"block": id, "surface": i}`
    /// （座標ブレークは `"coordbrk": true`）か、物体面 `"object"`・像面 `"image"`。省略で面 1
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glrs: Option<SurfAt>,
    /// 温度・気圧（ガラスの屈折率の計算）。省略で 20 °C・1 atm・屈折率を補正する
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub environment: Environment,
    /// 像面（省略は平面で傾きなし）。玉の面と同じ面の書き方（`SurfSpec`）で、形・面の前の傾き偏心・開口などを書く。
    /// 厚さ・媒質・絞りの印は書けない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<Box<crate::sysfile_v2::Row>>,
    /// 物体面の形・開口・物体空間の媒質（省略は平面で開口なし・空気）。`image` と同じ面の行で、厚さは
    /// `object_distance`。`medium` は物体空間の媒質（液浸など）。厚さ・絞りの印・傾き偏心は書けない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<Box<crate::sysfile_v2::Row>>,
    /// 設計の設定（最適化・公差・差し替え探索・ズーム）。展開には使わない
    #[serde(default, skip_serializing_if = "Design::is_empty")]
    pub design: Design,
    /// GUI の見え方（組合せの表・窓など）を残す欄。展開には使わない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gui: Option<Value>,
    /// 状態の面の欄のピックアップ（展開が当てる、[`crate::state_picks`]）。読み書きしない
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) pending_picks: Option<std::sync::Arc<crate::state_picks::PendingPicks>>,
    /// `pending_picks` の値を求めたもの（書いた順。展開が面の上書きの後に当てる）。読み書きしない
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) picked: Vec<crate::state_picks::PickedFace>,
}

/// 部品表の利用者の欄 1 つ（[`Project::parts`]）。カタログの品は `part`（と `vendor`）で、特注の品と置いた所ごとの値は `at`
/// （部品表の置いた所: ブロックの id か機構部品の名前）で指す。両方に当たる品は `at` の方を使う
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PartInfo {
    /// メーカー（カタログの品。省略はどのメーカーの同じ型番にも当たる。大文字小文字は問わない）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub vendor: String,
    /// 型番（カタログの品。大文字小文字は問わない）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub part: String,
    /// 置いた所（部品表の `at`）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub at: String,
    /// 1 つの価格（`currency` の単位）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<f64>,
    /// 通貨（`JPY`・`USD` など。合計は通貨ごと）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub currency: String,
    /// 納期（自由な文字。例 `2 weeks`・`在庫`）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub lead_time: String,
    /// メモ
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// 系の環境（[`Project::environment`]・システムファイルの `system.environment`）。.zmx の ENVD（温度・気圧・
/// 屈折率の補正）と同じ
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Environment {
    /// 温度 [°C]
    #[serde(default = "env_t", skip_serializing_if = "is_env_t")]
    pub temperature_c: f64,
    /// 気圧 [atm]
    #[serde(default = "env_p", skip_serializing_if = "is_env_p")]
    pub pressure_atm: f64,
    /// ガラスの屈折率を温度・気圧で補正する（OpticStudio の Adjust Index Data To Environment。既定は補正する:
    /// 基準温度が 20 °C でないガラスは 20 °C でも値が変わる。OpticStudio の既定は補正しない）
    #[serde(
        default = "crate::defaults::yes",
        skip_serializing_if = "crate::defaults::is_yes"
    )]
    pub adjust_index: bool,
}

fn is_env_t(v: &f64) -> bool {
    v.to_bits() == env_t().to_bits() && !crate::defaults::in_schema()
}
fn is_env_p(v: &f64) -> bool {
    v.to_bits() == env_p().to_bits() && !crate::defaults::in_schema()
}

pub(crate) fn env_t() -> f64 {
    20.0
}
pub(crate) fn env_p() -> f64 {
    1.0
}

impl Default for Environment {
    fn default() -> Self {
        Environment {
            temperature_c: env_t(),
            pressure_atm: env_p(),
            adjust_index: true,
        }
    }
}

impl Environment {
    pub fn is_default(&self) -> bool {
        *self == Environment::default()
    }
}

/// ブロックの面の上書き・絞り・ソルブ・ピックアップ（GUI の面の表で変えたもの）。ブロックと .zmx の取り込みの群が持ち、
/// 展開の最後に当てる（上書きの後に操作）。状態で外したブロックのものは当てない
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct FaceMods {
    /// このブロックの面 i（座標ブレークを除いて 0 から、[`SurfaceEdit`] と同じ数え方）を絞りにする。玉の前面は 0。
    /// 中身（.zmx・カタログ）の絞りは使わない。系の絞り（絞りのブロックと `stop`）はちょうど 1 つ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<usize>,
    /// 面の値の上書き
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surface_edits: Vec<SurfaceEdit>,
    /// 面のソルブ・ピックアップ。serve の `edit` の `add_solve`・`add_pickup`・`remove_solve`・
    /// `remove_pickup` と同じ形で、`surface`・`dst` の番号はこのブロックの面（[`SurfaceEdit`] と同じ数え方）。
    /// `src`・`other` はブロックの面 `{"block": id, "surface": i}` だけ（系の面の番号・名前は誤り）。
    /// 往復するブロックは往路の面を指す
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surface_ops: Vec<SurfaceOp>,
    /// 展開の中での番号（1 始まり、0 は無し。[`SurfOrigin::mods`]）。展開がプロジェクトの写しに付ける
    /// （BS の腕などブロックを写して進んでも同じブロックとわかるように）。読み書きしない
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) site: usize,
    /// 状態が書いた `stop`。展開は経路に状態の絞りがあれば、経路のほかのブロックの `stop` を使わない。読み書きしない
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) state_stop: bool,
}

impl PartialEq for FaceMods {
    fn eq(&self, o: &Self) -> bool {
        self.stop == o.stop
            && self.surface_edits == o.surface_edits
            && self.surface_ops == o.surface_ops
    }
}

impl FaceMods {
    pub fn is_empty(&self) -> bool {
        self.stop.is_none() && self.surface_edits.is_empty() && self.surface_ops.is_empty()
    }
}

impl Block {
    /// ブロックの面の上書き・操作（持てる種類だけ）
    pub fn faces(&self) -> Option<&FaceMods> {
        match self {
            Block::Lens { faces, .. }
            | Block::Stop { faces, .. }
            | Block::Mirror { faces, .. }
            | Block::Surfaces { faces, .. }
            | Block::Import { faces, .. }
            | Block::Group { faces, .. } => Some(faces),
            _ => None,
        }
    }
    pub fn faces_mut(&mut self) -> Option<&mut FaceMods> {
        match self {
            Block::Lens { faces, .. }
            | Block::Stop { faces, .. }
            | Block::Mirror { faces, .. }
            | Block::Surfaces { faces, .. }
            | Block::Import { faces, .. }
            | Block::Group { faces, .. } => Some(faces),
            _ => None,
        }
    }
}

pub use crate::surface_edit::{SurfaceEdit, SurfaceEditRepr};

impl Project {
    /// プロジェクトファイルを読む（相対パスの基準は [`Env::for_file`]）
    pub fn load(path: &std::path::Path) -> lensbench_core::Result<Project> {
        let txt = lensbench_core::vfs::read_to_string(path)
            .map_err(lensbench_core::Error::io_at(path.display()))?;
        Project::from_json(&txt).map_err(|e| format!("{}: {e}", path.display()).into())
    }

    pub fn from_json(txt: &str) -> lensbench_core::Result<Project> {
        let v: Value = serde_json::from_str(txt).map_err(|e| format!("project file: {e}"))?;
        let ver = v.get("format_version").and_then(Value::as_u64);
        let hint = OLD_FORMAT_HINT;
        if ver.is_some_and(|n| n < PROJECT_FORMAT_VERSION as u64) {
            return Err(format!(
                "project file: format version {} is no longer read ({hint})",
                ver.unwrap_or(1)
            )
            .into());
        }
        // 版を書いていないファイル（版 1）と、版 2 の綴りが決まる前に書いたファイルは前の綴りを持つ（知らない項目や型の
        // 誤りになる）。どちらも v0.21.0 の変換で直る
        let p: Project =
            serde_json::from_value(v.clone()).map_err(|e| format!("project file: {e} ({hint})"))?;
        // "$schema" はエディタの検査用（docs/schema）
        let unknown: Vec<String> = unknown_keys::<Project>(&v, &p)
            .into_iter()
            .filter(|k| k != "$schema")
            .collect();
        if !unknown.is_empty() {
            return Err(format!(
                "project file: unknown key {} (check the spelling; {hint})",
                unknown.join(", ")
            )
            .into());
        }
        if let Some(f) = p.format.as_deref().filter(|f| *f != PROJECT_FORMAT) {
            return Err(
                format!("project file: format {f} (a project file is {PROJECT_FORMAT})").into(),
            );
        }
        if let Some(n) = p.format_version.filter(|&n| n > PROJECT_FORMAT_VERSION) {
            return Err(format!(
                "project file: format version {n} is newer than this lensbench reads ({PROJECT_FORMAT_VERSION}); update lensbench"
            )
            .into());
        }
        p.validate()?;
        Ok(p)
    }

    /// プロジェクトの JSON（形式の印と版、先頭に `$schema` をいつも付ける）
    pub fn to_json(&self) -> String {
        let mut p = self.clone();
        p.format = Some(PROJECT_FORMAT.into());
        p.format_version = Some(PROJECT_FORMAT_VERSION);
        let txt = serde_json::to_string_pretty(&p).expect("JSON of plain data");
        crate::schema::stamp_text(&txt, "project")
    }

    pub fn state_names(&self) -> Vec<&str> {
        self.states.iter().map(|s| s.name.as_str()).collect()
    }

    /// 状態 name の変更を当てたプロジェクト（状態の一覧は残す）。name が光束の名前なら、光束の状態を当て、経路を
    /// 光束の経路にする。`状態+光束` なら、状態を当ててから光束の経路・折り返しにする（光束が状態を持つなら誤り）
    pub fn with_state(&self, name: &str) -> lensbench_core::Result<Project> {
        if self.beam(name).is_none() && !self.states.iter().any(|s| s.name == name) {
            if let Some((st, bm)) = name.split_once('+') {
                let (st, bm) = (st.trim(), bm.trim());
                let b = self.beam(bm).ok_or_else(|| {
                    Error::Invalid(format!("{name}: no beam {bm} (write STATE+BEAM)"))
                        .with_code(code::STATE_NOT_FOUND)
                })?;
                if let Some(own) = &b.state {
                    return Err(format!(
                        "{name}: beam {bm} has its own state {own}, so another state can't be added"
                    )
                    .into());
                }
                let mut p = self.state_only(st)?;
                if b.path.is_some() {
                    p.path = b.path.clone();
                }
                p.turn = b.turn.clone();
                return Ok(p);
            }
        }
        if let Some(b) = self.beam(name) {
            let mut p = match &b.state {
                Some(st) => self
                    .state_only(st)
                    .map_err(|e| format!("beam {name}: {e}"))?,
                None => self.clone(),
            };
            if b.path.is_some() {
                p.path = b.path.clone();
            }
            p.turn = b.turn.clone();
            return Ok(p);
        }
        self.state_only(name)
    }

    /// 名前 name（状態・光束・`状態+光束`）の系に当たる状態（[`Project::with_state`] と同じ引き方）。状態の無い光束なら None
    pub fn state_of(&self, name: &str) -> Option<&State> {
        let find = |n: &str| self.states.iter().find(|s| s.name == n);
        match (self.beam(name), find(name), name.split_once('+')) {
            (Some(b), _, _) => find(b.state.as_deref()?),
            (None, Some(s), _) => Some(s),
            (None, None, Some((st, _))) => find(st.trim()),
            (None, None, None) => None,
        }
    }

    /// 状態 name（光束は引かない）の変更を当てたプロジェクト（[`Project::with_state`]）
    pub(crate) fn state_only(&self, name: &str) -> lensbench_core::Result<Project> {
        let st: Vec<&State> = self.states.iter().filter(|s| s.name == name).collect();
        let st = match st.as_slice() {
            [s] => *s,
            [] if self.states.is_empty() && !self.beams.is_empty() => {
                return Err(Error::Invalid(format!(
                    "no state or beam {name} (beams: {})",
                    self.beam_names().join(", ")
                ))
                .with_code(code::STATE_NOT_FOUND))
            }
            [] if !self.beams.is_empty() => {
                return Err(Error::Invalid(format!(
                    "no state or beam {name} (states: {}; beams: {})",
                    self.state_names().join(", "),
                    self.beam_names().join(", ")
                ))
                .with_code(code::STATE_NOT_FOUND))
            }
            [] if self.states.is_empty() => {
                return Err(
                    Error::Invalid(format!("no state {name} (the project has no states)"))
                        .with_code(code::STATE_NOT_FOUND),
                )
            }
            [] => {
                return Err(Error::Invalid(format!(
                    "no state {name} ({})",
                    self.state_names().join(", ")
                ))
                .with_code(code::STATE_NOT_FOUND))
            }
            _ => return Err(format!("two or more states named {name}").into()),
        };
        let mut p = self.state_values(st)?;
        self.apply_picks(&mut p, st)?;
        Ok(p)
    }
}

/// 状態で変えられないブロックの項目
pub(crate) const STATE_FIXED: [&str; 4] = ["type", "id", "blocks", "groups"];

/// id を持つブロック・群（.zmx の取り込みの群も）
pub(crate) enum NodeMut<'x> {
    Block(&'x mut Block),
    ZmxGroup(&'x mut ZmxGroup),
}

/// 取り込みのブロックの .zmx のフォルダ（.zmx を読むときと同じく、ガラスのカタログを探す先に足す）
pub(crate) fn zmx_dirs(blocks: &[Block], base: &Path, out: &mut Vec<PathBuf>) {
    for b in blocks {
        if let Some(f) = b.import_file() {
            if let Some(d) = base.join(&f.path).parent() {
                if !out.iter().any(|x| x == d) {
                    out.push(d.to_path_buf());
                }
            }
        }
        for k in kids(b) {
            zmx_dirs(k, base, out);
        }
    }
}

/// 子のブロックの並び（群・BS の枝）
pub(crate) fn kids(b: &Block) -> Vec<&Vec<Block>> {
    match b {
        Block::Group { blocks, .. } => vec![blocks],
        Block::Splitter { spec, .. } => vec![&spec.ports.b, &spec.ports.c, &spec.ports.d],
        _ => Vec::new(),
    }
}

/// id のブロック・群の数（[`block_pointers`] と同じ所を探す）
pub(crate) fn count_id(blocks: &[Block], id: &str) -> usize {
    if id.is_empty() {
        return 0;
    }
    let mut n = 0;
    for b in blocks {
        n += usize::from(block_id(b) == id);
        if let Block::Import { groups, .. } = b {
            n += groups.iter().filter(|g| g.id == id).count();
        }
        n += kids(b).into_iter().map(|k| count_id(k, id)).sum::<usize>();
    }
    n
}

/// id のブロック・群（[`count_id`] と同じ順で最初のもの）
pub(crate) fn find_node_mut<'x>(blocks: &'x mut [Block], id: &str) -> Option<NodeMut<'x>> {
    if id.is_empty() {
        return None;
    }
    for b in blocks {
        if block_id(b) == id {
            return Some(NodeMut::Block(b));
        }
        match b {
            Block::Import { groups, .. } => {
                if let Some(g) = groups.iter_mut().find(|g| g.id == id) {
                    return Some(NodeMut::ZmxGroup(g));
                }
            }
            Block::Group { blocks, .. } => {
                if let Some(x) = find_node_mut(blocks, id) {
                    return Some(x);
                }
            }
            Block::Splitter { spec, .. } => {
                for k in [&mut spec.ports.b, &mut spec.ports.c, &mut spec.ports.d] {
                    if let Some(x) = find_node_mut(k, id) {
                        return Some(x);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// プロジェクトの JSON（`project["blocks"]`）で、id のブロック・群の JSON ポインタ（`/blocks/2/blocks/0` の形）。
/// 入れ子のブロック・群も探す。id が空なら空
pub fn block_pointers(blocks: &Value, id: &str) -> Vec<String> {
    let mut out = Vec::new();
    if !id.is_empty() {
        find_id(blocks, "/blocks", id, &mut out);
    }
    out
}

/// id のブロック（群・BS の枝の中も、[`block_pointers`] と同じ順で最初のもの）
pub fn find_block_mut<'x>(blocks: &'x mut [Block], id: &str) -> Option<&'x mut Block> {
    if id.is_empty() {
        return None;
    }
    for b in blocks {
        if block_id(b) == id {
            return Some(b);
        }
        let kids: Vec<&mut Vec<Block>> = match b {
            Block::Group { blocks, .. } => vec![blocks],
            Block::Splitter { spec, .. } => {
                vec![&mut spec.ports.b, &mut spec.ports.c, &mut spec.ports.d]
            }
            _ => Vec::new(),
        };
        for k in kids {
            if let Some(x) = find_block_mut(k, id) {
                return Some(x);
            }
        }
    }
    None
}

/// id が name の項目（blocks・groups の中）の JSON ポインタを集める
pub(crate) fn find_id(v: &Value, path: &str, id: &str, out: &mut Vec<String>) {
    let Some(a) = v.as_array() else { return };
    for (i, x) in a.iter().enumerate() {
        let p = format!("{path}/{i}");
        if x.get("id").and_then(Value::as_str) == Some(id) {
            out.push(p.clone());
        }
        for key in ["/blocks", "/groups", "/ports/b", "/ports/c", "/ports/d"] {
            if let Some(y) = x.pointer(key) {
                find_id(y, &format!("{p}{key}"), id, out);
            }
        }
    }
}

/// 読んだ JSON のうち、型に読まれずに捨てられたキーの場所（`blocks/3/reversd` の形）。
/// `#[serde(flatten)]`・untagged の型には `deny_unknown_fields` を付けられないので、読んだ値を書き戻した JSON と
/// 比べて、書き戻しに無いキーを探す。書き戻しで省かれる既定値（`"on": true` など）と区別するため、そのキーの値を
/// 型に合わない値に替えて読み直し、読めて結果が変わらなければ「捨てられた」とする
pub fn unknown_keys<T: serde::de::DeserializeOwned + Serialize>(
    input: &Value,
    parsed: &T,
) -> Vec<String> {
    fn walk(i: &Value, o: &Value, path: &mut Vec<String>, miss: &mut Vec<Vec<String>>) {
        match (i, o) {
            (Value::Object(a), Value::Object(b)) => {
                for (k, x) in a {
                    path.push(k.clone());
                    match b.get(k) {
                        Some(y) => walk(x, y, path, miss),
                        None => miss.push(path.clone()),
                    }
                    path.pop();
                }
            }
            (Value::Array(a), Value::Array(b)) => {
                for (n, (x, y)) in a.iter().zip(b).enumerate() {
                    path.push(n.to_string());
                    walk(x, y, path, miss);
                    path.pop();
                }
            }
            _ => {}
        }
    }
    let Ok(out) = serde_json::to_value(parsed) else {
        return Vec::new();
    };
    let mut miss = Vec::new();
    walk(input, &out, &mut Vec::new(), &mut miss);
    // 読まれないキーは、どんな値に替えても読めて同じになる。中身がすべて既定の構造体（書き出しで省くもの）は
    // 知らないキーだけの表としても読めてしまうので、型の違う値（文字列）でも試す
    let ignored = |p: &[String], junk: Value| {
        let mut probe = input.clone();
        let mut at = &mut probe;
        for k in p {
            at = match at {
                Value::Object(m) => m.get_mut(k).expect("walk で見たキー"),
                Value::Array(a) => &mut a[k.parse::<usize>().expect("添字")],
                _ => unreachable!(),
            };
        }
        *at = junk;
        serde_json::from_value::<T>(probe)
            .ok()
            .and_then(|t| serde_json::to_value(t).ok())
            .is_some_and(|v| v == out)
    };
    fn at<'a>(v: &'a Value, p: &[String]) -> Option<&'a Value> {
        p.iter().try_fold(v, |v, k| match v {
            Value::Object(m) => m.get(k),
            Value::Array(a) => a.get(k.parse::<usize>().ok()?),
            _ => None,
        })
    }
    // 読むキーが書き出しに無い（既定なので省いた）ときは、中のキーを同じように調べる（既定の欄の中の綴りの違い）
    fn check(
        p: Vec<String>,
        input: &Value,
        ignored: &dyn Fn(&[String], Value) -> bool,
        found: &mut Vec<Vec<String>>,
    ) {
        if ignored(&p, serde_json::json!({ "\u{1}lensbench_probe": [true] }))
            && ignored(&p, Value::from("\u{1}lensbench_probe"))
        {
            found.push(p);
        } else if let Some(Value::Object(m)) = at(input, &p) {
            for k in m.keys() {
                let mut c = p.clone();
                c.push(k.clone());
                check(c, input, ignored, found);
            }
        }
    }
    let mut found = Vec::new();
    for p in miss {
        check(p, input, &ignored, &mut found);
    }
    found.into_iter().map(|p| p.join("/")).collect()
}

fn two_i64() -> i64 {
    2
}

fn is_two_i64(v: &i64) -> bool {
    *v == 2 && !crate::defaults::in_schema()
}
