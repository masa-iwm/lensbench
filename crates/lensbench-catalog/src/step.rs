//! 品の STEP を測る（以前は lensbench-project の `step_geom`・`catalog_fill` の一部）。
//!
//! - [`read_step`]・[`measure`] は品の厚さ・径・枠・機構部品の寸法を測る
//! - [`step_shell_poses`]・[`shell_poses`] は立体の殻ごとの、STEP の座標から部品の座標への置き方
//!
//! 文字の読みは lensbench-step（[`StepFile`]。書き出しへの写しと同じ表）。

#[doc(hidden)]
pub mod geom;

pub use lensbench_step::StepFile;
use serde_json::Value;

/// 測る関数の結果（誤りは core の Error）
pub(crate) type Res<T> = lensbench_core::Result<T>;

/// STEP から測った大きさ（serve の `catalog_step` の結果の形。GUI は結果を読み戻す）
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StepSize {
    /// 厚さ [mm]（円の軸の向きの長さ。円が無ければ箱の最も短い辺）
    pub thickness: f64,
    /// 径 [mm]（円の最大の直径。円が無ければ箱の残りの 2 辺 [幅, 高さ]）
    pub diameter: Value,
    /// 長さの単位の倍率（mm へ）
    pub unit_mm: f64,
    /// 測り方の説明
    pub note: String,
    /// 枠付きの品の枠（機構部品の寸法、z は枠の端から）。ガラスは `thickness`・`diameter`
    pub frame: Option<lensbench_project::MechSpec>,
    /// ガラスと枠が 1 つの立体で、ガラスの径は見えている径（本当の径は仕様表で補う。lensbench-catalog の `spec_glass_diameter`）
    pub merged: bool,
    /// ガラスの無い機構部品（チューブ・ケージ板・マウント）。厚さ・径は枠の長さ・外径で、寸法は `frame`
    pub mech: bool,
    /// 機構部品の付属の止め輪（SM1RR など）。素子に合わせて動かすので `frame` に含めない。z は枠の端から
    pub retaining_rings: Vec<RetainingRing>,
}

/// 機構部品の付属の止め輪 [mm]
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RetainingRing {
    pub z0: f64,
    pub z1: f64,
    pub inner_diameter: f64,
    pub outer_diameter: f64,
}

/// 殻の実体の番号と、STEP の座標から部品の座標 [mm] への変換（3 行 4 列 `[R | t]`）
pub type ShellPose = (u64, [[f64; 4]; 3]);

/// STEP の立体の殻（`CLOSED_SHELL` の実体の番号）ごとの、STEP の座標から部品の座標 [mm] への変換（3 行 4 列 `[R | t]`、
/// 組立の置き方ごとに 1 つ）。部品の座標は [`read_step`] で測った枠・機構部品の寸法の座標（z は枠の端から光軸の向き、
/// x は角の部品の辺に直交）。取った STEP の形を部品の簡易外形と同じ所に描くのに使う。`hold` は [`read_step`] と同じ
/// 保持径の手がかり（品の保持径を渡すと、品を作ったときと同じ光軸で置く）
pub fn step_shell_poses(text: &str, hold: Option<f64>) -> lensbench_core::Result<Vec<ShellPose>> {
    shell_poses(&StepFile::parse(text)?, hold)
}

/// 読んだ STEP の [`step_shell_poses`]（読み直さない）
pub fn shell_poses(f: &StepFile, hold: Option<f64>) -> lensbench_core::Result<Vec<ShellPose>> {
    geom::shell_poses(f, f.unit_mm(), hold)
}

/// 光軸を折る部品の、光の入る口（[`fold_shell_poses`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoldEntry {
    /// 品の入る口
    Entrance,
    /// 出る口（折るだけの部品を `reversed` で置いた）
    Exit,
    /// 素通りの軸の向こうの口（素通りもする部品を `reversed` で置いた）
    Opposite,
}

/// 光軸を折る部品（[`read_step_fold`] で測れる品）の [`shell_poses`]。部品の座標は、系に置いた入る側の部品の座標
/// （z は入る光軸の向きで、折れる点が `fold.z`、y は出る光軸の側）。`from` は光の入る口。`hold` は保持する素子の径 [mm]
pub fn fold_shell_poses(
    f: &StepFile,
    hold: f64,
    from: FoldEntry,
) -> lensbench_core::Result<Vec<ShellPose>> {
    geom::fold_shell_poses(f, f.unit_mm(), hold, from)
}

pub(crate) fn round6(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

/// STEP（AP203/AP214/AP242 の B-rep）の文字から、品の厚さ・径を測る。
///
/// 立体（`MANIFOLD_SOLID_BREP`）ごとに組立の置き方を当てて共通の座標に置き、最大の円の軸を光軸とする。
/// 光軸と同じ軸の穴（内壁の円柱の面）を持つ立体を枠、持たない立体をガラスとみなし、両方あれば
/// 厚さ・径はガラスの値で、枠は [`StepSize::frame`]（機構部品の寸法）に入れる。ガラスが無く穴のある立体だけなら機構部品（チューブ・
/// ケージ板・マウント）として全体を枠にし（[`StepSize::mech`]）、ねじ（SM05〜SM3 の内径）・ケージのロッドの間隔も読む。枠の分からない品は、
/// 径は軸に平行な円の最大の直径、厚さは頂点と円の中心の軸の向きの広がり。円が無ければ（四角い品）頂点の箱の
/// 最も短い辺を厚さ、残りを [幅, 高さ] とする。
///
/// `hold` は保持径の手がかり [mm]（品の素子径か、カタログの品の保持径）。最大の円の軸の機構部品に手がかりに合う穴
/// （素子径の 0.5 mm 下から 2.6 mm 上まで）が無ければ、手がかりに合う、その軸に平行で中心がその円の中にある内壁の円柱（軸に近い順）を光軸にして測り直し、保持径は合う穴から
/// 選ぶ（調整機構・押さえ込みの大きい穴を光軸に読む品のため）。None はいつも最大の円の軸。手がかりのある品は素子を保持する
/// 部品なので、穴の無い別の同軸の立体（キネマティックマウントのつまみ・ねじ・素子の見本）をガラスにしない（枠と 1 つの立体のガラスは残す）
pub fn read_step(text: &str, hold: Option<f64>) -> lensbench_core::Result<StepSize> {
    measure(&StepFile::parse(text)?, hold)
}

/// 光軸を折る機構部品（45°・直角のマウント）として STEP を測る。`hold` は保持する素子の径 [mm]。素子の穴が斜めで、
/// それに対して鏡映の 2 本の穴の軸（入る側と出る側）が素子の穴の軸の上で交わる形が無ければ誤り。枠は `fold` を持つ
/// （素子の表が外に出たマウントは `fold` でなく `incidence`。[`lensbench_project::FoldSpec`]: 入る側の穴は折れる点の手前、出る側の穴は折れる点の先で、それぞれの穴の半径の分を空ける）。
/// 斜めの素子の穴が無ければ、光を分けるキューブ（直交する口の軸が交わり、素子の面が 2 本の軸に 45°、`through`）として測る
pub fn read_step_fold(text: &str, hold: f64) -> lensbench_core::Result<StepSize> {
    let f = StepFile::parse(text)?;
    let k = f.unit_mm();
    let (m, ..) = geom::measure::fold::measure_fold(&f, k, round6, hold)?.ok_or_else(|| {
        lensbench_core::Error::from(format!(
            "no folding form for the element of diameter {hold} mm (an oblique bore fitting it, and two bore axes mirrored about it meeting on its axis; or, for a cube splitting the light, two perpendicular port axes meeting on a 45 deg element face)"
        ))
    })?;
    Ok(StepSize {
        thickness: m.thickness,
        diameter: m.diameter,
        unit_mm: k,
        note: m.note,
        frame: m.frame,
        merged: m.merged,
        mech: m.mech,
        retaining_rings: m.retaining_rings,
    })
}

/// 読んだ STEP の [`read_step`]（読み直さない）
pub fn measure(f: &StepFile, hold: Option<f64>) -> lensbench_core::Result<StepSize> {
    let k = f.unit_mm();
    let m = geom::measure(f, k, round6, hold)?;
    Ok(StepSize {
        thickness: m.thickness,
        diameter: m.diameter,
        unit_mm: k,
        note: m.note,
        frame: m.frame,
        merged: m.merged,
        mech: m.mech,
        retaining_rings: m.retaining_rings,
    })
}
