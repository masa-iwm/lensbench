//! 面のデータ（OpticStudio のレンズデータエディタの 1 行に当たる）。
//!
//! 種類ごとの値は種類の枝 [`Form`] の中に、曲率・円錐係数・非球面の係数のような共通の値は面に持つ。共通の値の
//! 種類ごとの意味（`asph` が何の係数かなど）は形の見方 [`Surface::shape`]（[`crate::shape`]）と働きの見方
//! [`Surface::action`]（[`crate::action`]）で分ける。形・働きに依る計算はこの 2 つを通す

pub use crate::form::{Form, JONES_IDENTITY};
pub use crate::material::Material;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
pub enum SurfType {
    Standard,
    EvenAsph,
    CoordBrk,
    Jones,
    Paraxial,
    /// トロイダル面: YZ 面の曲線（c・k・asph を y で）を Y 軸に平行な軸の周りに回した面。
    /// x 方向の曲率は `cx`（回転半径の逆数、0 なら円柱面）
    Toroidal,
    /// Zernike Standard Sag（基準の面 c・k・asph ＋ Noll の順の Zernike の項、[`crate::freeform`]）
    ZernikeStd,
    /// Zernike Fringe Sag（Fringe の順の 37 項まで）
    ZernikeFringe,
    /// Grid Sag（基準の面 ＋ 格子の補間）
    GridSag,
    /// Fresnel（OpticStudio の FRESNELS）: 交点は頂点の平面、屈折は偶数次非球面（c・k・asph）の傾きで
    Fresnel,
    /// Cylinder Fresnel（CFRESNEL）: 交点は基板（c・k・asph、y だけの関数）、屈折は [`CylFresnel`] の面（y だけ）の傾きで
    CylFresnel,
    /// Binary Optic 2（BINARY_2）: 形は偶数次非球面、位相 [`Binary2`] で光路長と方向が変わる
    Binary2,
    /// Binary Optic 1（BINARY_1）: 形は偶数次非球面、位相は x・y の多項式 [`crate::diffract::Binary1`]
    Binary1,
    /// 回折格子（DGRATING）: 形は標準面、溝は局所 x に平行 [`crate::diffract::Grating`]
    Grating,
    /// Gradium（GRINSUR8）: 形は標準面、面の後ろは軸方向の屈折率分布 [`crate::grin`]
    Gradium,
    /// Gradient 9（GRINSUR9）: 形は標準面 + x tan α + y tan β、面の後ろは径方向の屈折率分布
    Gradient9,
    /// Gradient 5（GRINSUR5）: 形は標準面、面の後ろは径方向と軸方向の多項式の屈折率分布
    Gradient5,
    /// Odd Asphere（ODDASPHE）: 標準面（c・k）+ Σ β_i r^i（i = 1..8、`asph` に β_1..β_8）
    OddAsph,
    /// Tilted（TILTSURF）: 平面 z = x tan α + y tan β（`asph` に tan α・tan β）。局所座標は傾けない
    TiltSurf,
    /// Irregular（IRREGULA）: 偏心・傾けた標準面（c・k）に Zs ρ⁴ + Za ρ_y² + Zc ρ² ρ_y（ρ は半直径で正規化、
    /// 角度で回した座標）。`asph` に [偏心 x, 偏心 y, 傾き x°, 傾き y°, Zs, Za, Zc, 角度°]（[`crate::freeform`]）
    Irregular,
    /// 利用者定義の面（[`crate::usersurf`]）: 形は頂点の平面、曲げ方と位相は登録のモデル（`Surface::user`）
    User,
    /// 利用者定義の形の面（[`crate::usershape`]）: 形は二次曲面（c・k）＋登録のモデルの矢高（`Surface::user_shape`）、
    /// 働きはふつうの屈折・反射
    UserShape,
    /// バイコーニック + XY 多項式（[`crate::biconic`]）: x・y の向きで曲率と円錐係数を変えられる面 + Σ a_ij (x/N)^i (y/N)^j。
    /// y の向きは c・k、x の向きと項は `Surface::x_section`・`Surface::xy`
    BiconicXy,
}

/// Binary 2 の位相 Φ = order · Σ coef[i] ρ^{2(i+1)}（ρ = r / norm、係数の単位は rad）
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct Binary2 {
    /// 回折次数 M
    pub order: f64,
    /// 正規化半径
    pub norm: f64,
    /// 係数の並び [rad]（i 番目は ρ^{2(i+1)} の係数）
    pub coef: Vec<f64>,
}

impl Binary2 {
    /// 位相 [rad] と (∂Φ/∂x, ∂Φ/∂y)
    pub fn phase(&self, x: f64, y: f64) -> (f64, f64, f64) {
        let inv = 1.0 / (self.norm * self.norm);
        let p2 = (x * x + y * y) * inv;
        // Σ a_i p^i と d/dp
        let (mut f, mut df, mut pw) = (0.0, 0.0, 1.0);
        for (i, &a) in self.coef.iter().enumerate() {
            let e = (i + 1) as f64;
            df += a * e * pw;
            pw *= p2;
            f += a * pw;
        }
        let g = self.order * df * 2.0 * inv;
        (self.order * f, g * x, g * y)
    }
}

/// Cylinder Fresnel の屈折に使う面: z = c y² / (1 + √(1 − (1 + k) c² y²)) + Σ coef[i] y^{2(i+1)}
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct CylFresnel {
    /// 曲率 [1/mm]
    pub c: f64,
    /// 円錐係数
    pub k: f64,
    /// 偶数次の係数の並び（i 番目は y^{2(i+1)} の係数）
    pub coef: Vec<f64>,
}

/// 傾き・偏心（dx dy tx ty tz [deg]）と順序（0: 偏心→X→Y→Z、1: Z→Y→X→偏心）
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
pub struct Tilt {
    pub d: [f64; 5],
    pub order: u8,
}

#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
pub enum After {
    None,
    /// 「前」の変換を戻す
    Reverse,
    Tilt(Tilt),
}

#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
pub enum Aperture {
    None,
    /// 最小・最大半径、偏心 x y。最小の半径の穴は開口の中心から (hdx, hdy) ずらせる（軸外の穴、穴の中心は
    /// (dx + hdx, dy + hdy)）
    Circular {
        min: f64,
        max: f64,
        dx: f64,
        dy: f64,
        #[serde(default, skip_serializing_if = "is_zero")]
        hdx: f64,
        #[serde(default, skip_serializing_if = "is_zero")]
        hdy: f64,
    },
    /// x・y の半幅、偏心
    Rect {
        hx: f64,
        hy: f64,
        dx: f64,
        dy: f64,
    },
    /// 自動の半径（既定では切らない）
    Floating {
        semi: f64,
    },
    /// 楕円（x・y の半軸、偏心）
    Ellipse {
        hx: f64,
        hy: f64,
        dx: f64,
        dy: f64,
    },
    /// 円形遮蔽（最小〜最大半径の間を遮る）
    Obsc {
        min: f64,
        max: f64,
        dx: f64,
        dy: f64,
    },
    /// スパイダー（.zmx の SPID）: 中心（偏心 dx dy）から外へ無限に伸びる幅 width（全幅）の腕 arms 本を遮る。
    /// 腕は 360° を等分し、最初の腕は +x の向き
    Spider {
        width: f64,
        arms: u32,
        dx: f64,
        dy: f64,
    },
}

/// 面の値（処方）。`==` は値の比較（NaN は等しくない、−0 と 0 は等しい）
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct Surface {
    /// 面の種類と、種類ごとの値（[`Form`]）。serde では面の表の中に平たく（`typ`・`cb` など）
    #[serde(flatten)]
    pub form: Form,
    pub ignore: bool,
    /// 次の面までの厚さ [mm]（物体面は無限遠なら inf）
    pub t: f64,
    pub comment: String,
    /// 面の後ろの媒質（鏡・座標ブレークの媒質なしも）
    pub mat: Material,
    pub coat: String,
    pub stop: bool,
    /// 半直径 [mm]。`semi_auto` なら光線から求めた値（[`crate::System::update_semi`]）
    pub semi: f64,
    /// 半直径を光線から求める（OpticStudio の Automatic、.zmx の DIAM … 0、系ファイルの "semi": "auto"）
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub semi_auto: bool,
    pub c: f64,
    pub k: f64,
    pub before: Option<Tilt>,
    pub after: After,
    pub ap: Aperture,
    /// 媒質の屈折率のずれ（全波長に足す）。[`crate::param`] で変える
    pub dn: f64,
    /// 媒質の分散の相対変化: n = n0(λ) + dn + disp·(n0(λ) − n0(主波長))
    pub disp: f64,
    /// ガラスの d 線の屈折率のずれ（OpticStudio の TIND）。ガラスの nd・vd・ΔPgF のモデルガラスの式で、nd を
    /// このぶん変えた差を波長ごとに n0(λ) に足す（ガラスかモデルガラスの面だけ。dn・disp はその後にかける）
    #[serde(default, skip_serializing_if = "is_zero")]
    pub dnd: f64,
    /// ガラスのアッベ数のずれ（OpticStudio の TABB）。[`Surface::dnd`] と同じくモデルガラスの式の差を足す
    #[serde(default, skip_serializing_if = "is_zero")]
    pub dvd: f64,
    /// 屈折面での反射（ゴーストの経路、lensbench-analysis の ghost）。材料を鏡にして立て、光線は鏡として曲げ、
    /// 偏光の係数は入射側の媒質と反対側の媒質 [`Reflect::mat`] の境界（膜込み）の反射にする
    pub reflect: Option<Reflect>,
    /// Jones 面（[`SurfType::Jones`]）を波長ごとに作る偏光子・波長板。あれば偏光の追跡は `jones` でなく
    /// これを各波長で使う（`jones` は設計波長 `wl0` の値で、.zmx の JONESMAT に書く）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retarder: Option<Retarder>,
    /// 複屈折材の板の入口・出口（OpticStudio の Birefringent In / Out）。形は標準面のまま
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bire: Option<Bire>,
    /// 面の熱膨張係数 [1e-6/°C]（OpticStudio のレンズデータの TCE の列、.zmx の TCED。空気の面の機構の膨張に使う値で、
    /// 光線追跡には効かない。ガラスの面の TCE はカタログの値）
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tce: f64,
    /// 固定した機械半径（OpticStudio の Mech Semi-Dia、.zmx の MEMA の固定）。None は自動。玉の半径
    /// （[`System::lens_radius`](crate::system::System::lens_radius)）はガラスでつながる面の、これとクリア半径 + チップゾーンの最大
    /// （自動より小さい値は使わない。OpticStudio 26.1 と同じ）。光線追跡には効かない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mech_semi: Option<f64>,
    /// 座標の戻り（OpticStudio の Coordinate Return、座標ブレークだけ）: 座標ブレークの傾き・偏心（と厚さ）を、前の面 surf の
    /// 座標系に戻るように求める（[`crate::coord_return`]）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coord_return: Option<crate::coord_return::CoordReturn>,
    /// チップゾーン（OpticStudio の Chip Zone、.zmx の OEMA）: 面の形をクリア半径からこの幅だけ外へ延ばし、その外を平らにする。
    /// 光線追跡には効かない
    #[serde(default, skip_serializing_if = "is_zero")]
    pub chip_zone: f64,
    /// 半径で変わる光学濃度（アポダイズ ND など、[`crate::density`]）。透過を数える追跡（偏光追跡）で光線の振幅に掛ける
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density: Option<crate::density::RadialOd>,
    /// 面の誤差（[`crate::figure`]）: どの種類の面でも、元の形の矢高に足す。近軸の量には入れない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub figure_error: Option<std::sync::Arc<crate::figure::FigureError>>,
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

/// 偏光子・波長板の Jones 行列の元: 軸（`axis_deg`、x から y へ）の向きの振幅透過 `tx`、直交する向き `ty`、
/// 軸の向きを速い軸とする遅延 φ = 2π·(`order` + `retardance`)·`wl0`/λ（ゼロ次は order 0）。
/// 行列は R(−θ)·diag(tx·e^{+iφ/2}, ty·e^{−iφ/2})·R(θ)（遅い軸が位相 −。OpticStudio の伝播の位相 e^{−i2πnd/λ}・
/// 厚さのある結晶板（[`Bire`]）と同じ向き）。
/// `plates` があれば（複屈折材の板）遅延は板ごとの Δn(λ)·d/λ で、行列は板の行列の積（光の通る順）
#[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema, Debug, Clone, PartialEq)]
pub struct Retarder {
    /// 軸の向き [deg]（x から y へ）
    pub axis_deg: f64,
    /// 軸の向きの振幅透過
    pub tx: f64,
    /// 軸に直交する向きの振幅透過
    pub ty: f64,
    /// 設計波長での遅延 [波長]（λ/4 板は 0.25、偏光子は 0）
    pub retardance: f64,
    /// 多次の波長板の整数の次数（遅延は order + retardance 波長）
    pub order: u32,
    /// 設計波長 [µm]
    pub wl0: f64,
    /// 複屈折材の板（空なら理想の遅延 order + retardance）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plates: Vec<Plate>,
}

/// 波長板の複屈折材の板 1 枚: 常光の屈折率はガラス `material`、異常光は `material`-E（OpticStudio の
/// 複屈折材の名前の約束）。板の光学軸は板の面内で、速い軸の向きは `axis_deg`（波長板の `axis_deg` からの角度）。
/// 遅延は φ(λ) = 2π·s·(ne − no)(λ)·d/λ（s は設計波長での ne − no の符号で、設計波長で速い軸が `axis_deg` になる）。
/// 斜めに入る光での遅延の変化は見ない（垂直入射の値）
#[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema, Debug, Clone, PartialEq)]
pub struct Plate {
    /// 常光の屈折率のガラスの名前（異常光は 名前-E）
    pub material: String,
    /// 厚さ [mm]
    pub thickness: f64,
    /// 速い軸の向き [deg]（波長板の axis_deg からの角度）
    pub axis_deg: f64,
    /// 常光・異常光のガラス（[`Retarder::resolve`] で引く）
    #[serde(default)]
    pub o: Option<crate::glass::Glass>,
    /// 異常光のガラス
    #[serde(default)]
    pub e: Option<crate::glass::Glass>,
}

impl Plate {
    /// 波長 `wl` [µm] の ne − no（ガラスを引いていなければ 0）
    pub fn dn(&self, wl: f64) -> f64 {
        match (&self.o, &self.e) {
            (Some(o), Some(e)) => e.n_cat(wl) - o.n_cat(wl),
            _ => 0.0,
        }
    }
}

/// 軸 `axis_deg` の向きの振幅 a、直交する向き b の Jones 行列
fn axis_matrix(
    a: num_complex::Complex64,
    b: num_complex::Complex64,
    axis_deg: f64,
) -> [num_complex::Complex64; 4] {
    let (s, c) = axis_deg.to_radians().sin_cos();
    // R(θ) = [[c, s], [−s, c]] で軸の座標へ、diag(a, b)、R(−θ) で戻す
    [
        a * c * c + b * s * s,
        (a - b) * c * s,
        (a - b) * c * s,
        a * s * s + b * c * c,
    ]
}

fn mul2(
    m: &[num_complex::Complex64; 4],
    n: &[num_complex::Complex64; 4],
) -> [num_complex::Complex64; 4] {
    [
        m[0] * n[0] + m[1] * n[2],
        m[0] * n[1] + m[1] * n[3],
        m[2] * n[0] + m[3] * n[2],
        m[2] * n[1] + m[3] * n[3],
    ]
}

impl Retarder {
    /// 板の常光・異常光のガラスを `glasses` から引く。厚さ 0 の板（1 枚だけのとき）は、設計波長の遅延
    /// order + retardance から厚さを決める
    pub fn resolve(
        &mut self,
        glasses: &std::collections::HashMap<String, crate::glass::Glass>,
    ) -> crate::Result<()> {
        let n = self.plates.len();
        for p in &mut self.plates {
            let ename = format!("{}-E", p.material);
            let (Some(o), Some(e)) = (glasses.get(&p.material), glasses.get(&ename)) else {
                return Err(format!(
                    "birefringent material {}: the ordinary glass {} or extraordinary glass {ename} is not in the catalogs",
                    p.material, p.material
                ).into());
            };
            p.o = Some(o.clone());
            p.e = Some(e.clone());
            let dn = p.dn(self.wl0);
            if !(dn.is_finite() && dn != 0.0) {
                return Err(format!(
                    "ne − no of birefringent material {} at the design wavelength {} µm is {dn}",
                    p.material, self.wl0
                )
                .into());
            }
            if p.thickness == 0.0 {
                if n != 1 {
                    return Err(
                        "write a thickness for each plate of a waveplate with 2 or more plates"
                            .into(),
                    );
                }
                // d [mm] = (order + retardance)·λ0 / |Δn(λ0)|
                p.thickness = (self.order as f64 + self.retardance) * self.wl0 * 1e-3 / dn.abs();
            }
            if !(p.thickness > 0.0 && p.thickness.is_finite()) {
                return Err(format!(
                    "birefringent material {} plate thickness {}",
                    p.material, p.thickness
                )
                .into());
            }
        }
        Ok(())
    }

    /// 設計波長での板ごとの遅延 [波長]（速い軸から見た遅い軸の遅れ）
    pub fn plate_retardance(&self, wl: f64) -> Vec<f64> {
        self.plates
            .iter()
            .map(|p| p.dn(self.wl0).signum() * p.dn(wl) * p.thickness * 1e3 / wl)
            .collect()
    }

    /// 波長 `wl` [µm] の Jones 行列 [A, B, C, D]（Ex' = A·Ex + B·Ey、Ey' = C·Ex + D·Ey）
    pub fn jones_at(&self, wl: f64) -> [num_complex::Complex64; 4] {
        use num_complex::Complex64 as C;
        if !self.plates.is_empty() {
            let tau = 2.0 * std::f64::consts::PI;
            let mut m = axis_matrix(C::new(self.tx, 0.0), C::new(self.ty, 0.0), self.axis_deg);
            for (p, r) in self.plates.iter().zip(self.plate_retardance(wl)) {
                let q = axis_matrix(
                    C::from_polar(1.0, tau * r / 2.0),
                    C::from_polar(1.0, -tau * r / 2.0),
                    self.axis_deg + p.axis_deg,
                );
                m = mul2(&q, &m);
            }
            return m;
        }
        let phi = if self.retardance == 0.0 && self.order == 0 {
            0.0
        } else {
            2.0 * std::f64::consts::PI * (self.order as f64 + self.retardance) * self.wl0 / wl
        };
        axis_matrix(
            C::from_polar(self.tx, phi / 2.0),
            C::from_polar(self.ty, -phi / 2.0),
            self.axis_deg,
        )
    }
    /// 波長 `wl` の行列を面の `jones`（[Ar, Ai, Br, Bi, Cr, Ci, Dr, Di]）の並びで
    pub fn jones8(&self, wl: f64) -> [f64; 8] {
        let m = self.jones_at(wl);
        [
            m[0].re, m[0].im, m[1].re, m[1].im, m[2].re, m[2].im, m[3].re, m[3].im,
        ]
    }
}

/// 複屈折材の板（OpticStudio の Birefringent In / Out の組）。入口の面の後の媒質（`mat`）が常光の材料、
/// `mat`-E が異常光の材料。Mode 0・2 は光線が常光の道を進み（屈折率 no）、出口の面で、板の中の光線の向き k と
/// 結晶軸 a から決まる異常光の成分（a の k に垂直な向き）に、常光の成分に対して
/// exp(−i·2π·(n(θ) − no)·L/λ) の位相を付ける（OpticStudio の Mode 2、波長板モード）。
/// n(θ) = 1/√(cos²θ/no² + sin²θ/ne²)、θ は k と a の角、L は板の中の光線の長さ。Mode 0 は常光の成分だけを通す。
/// Mode 1・3 は光線が異常光の道を進む（入口・出口で波面法線の向きの屈折率 n(θ) で屈折し、板の中は
/// エネルギーの向きへ walk-off して進み、光路長は異常光で数える）。Mode 1 は異常光の成分だけを通し、Mode 3 は
/// 常光の成分に異常光に対する位相を付ける（[`crate::trace`] の uniaxial）
#[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema, Debug, Clone, PartialEq)]
pub enum Bire {
    In {
        /// 0: 常光の成分だけ、1: 異常光の道で異常光の成分だけ、2: 常光の道で両方の位相（波長板）、
        /// 3: 異常光の道で両方の位相
        mode: u8,
        /// 結晶軸の向き（入口の面の局所座標、規格化しなくてよい）
        axis: [f64; 3],
        /// 異常光の屈折率（波長ごと）
        #[serde(default)]
        ne: Vec<f64>,
    },
    Out,
}

impl Bire {
    /// 異常光の材料の名前（OpticStudio の約束）
    pub fn e_name(mat: &str) -> String {
        format!("{}-E", mat.trim())
    }
}

/// 屈折面での反射の、反対側（光が入らない側）の媒質
#[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema, Debug, Clone, PartialEq)]
pub struct Reflect {
    /// 媒質の名前（空気は "AIR"）
    pub mat: String,
    /// 屈折率（波長ごと）
    pub n: Vec<f64>,
}

impl Default for Surface {
    fn default() -> Self {
        Surface {
            form: Form::Standard,
            ignore: false,
            t: 0.0,
            comment: String::new(),
            mat: Material::Air,
            coat: String::new(),
            stop: false,
            semi: 0.0,
            semi_auto: false,
            c: 0.0,
            k: 0.0,
            before: None,
            after: After::None,
            ap: Aperture::None,
            dn: 0.0,
            disp: 0.0,
            dnd: 0.0,
            dvd: 0.0,
            reflect: None,
            retarder: None,
            bire: None,
            tce: 0.0,
            mech_semi: None,
            coord_return: None,
            chip_zone: 0.0,
            density: None,
            figure_error: None,
        }
    }
}

/// 面ごとに、前後で媒質が変わる面か（玉の縁でける浮動開口を付ける面。.zmx の読込・プロジェクトの展開で同じ規則）。
/// ガラスと空気・別のガラスの境（ガラスの名前は大文字小文字を区別しない）は true、空気どうし・同じガラスどうしは false。
/// 座標ブレーク（媒質を持たない面）は false で、後ろの媒質は前のまま（OpticStudio 2026 R1.01 の読込の実測と同じ）。
/// 鏡は前の媒質がガラスなら true（裏面鏡）
pub fn medium_edges(surfaces: &[Surface]) -> Vec<bool> {
    edges_of(surfaces.iter())
}

/// [`medium_edges`] を、一部の面だけの並びで（面を選んで渡す）
pub(crate) fn edges_of<'a>(surfaces: impl Iterator<Item = &'a Surface>) -> Vec<bool> {
    let same = |a: &Material, b: &Material| match (a, b) {
        (Material::Glass(x), Material::Glass(y)) => x.eq_ignore_ascii_case(y),
        _ => a == b,
    };
    let mut before = Material::Air;
    let mut out = Vec::with_capacity(surfaces.size_hint().0);
    for (k, d) in surfaces.enumerate() {
        let after = match &d.mat {
            Material::Mirror | Material::Inherit => before.clone(),
            m => m.clone(),
        };
        out.push(
            k > 0
                && match &d.mat {
                    Material::Mirror => !before.is_air(),
                    Material::Inherit => false,
                    _ => !same(&before, &after),
                },
        );
        before = after;
    }
    out
}

impl Surface {
    /// 「前」の変換が座標を動かす
    pub fn moves_before(&self) -> bool {
        self.before.is_some_and(|t| t.d != [0.0; 5])
    }

    /// 「後」の変換で、次の面へ渡す座標がこの面の座標から（z の間隔のほかに）動く
    pub fn moves_after(&self) -> bool {
        match self.after {
            After::None => false,
            After::Reverse => self.moves_before(),
            After::Tilt(t) => t.d != [0.0; 5],
        }
    }

    /// クリア半径の外に平らな輪を持てる面か（標準面・回転対称な非球面・Binary 1・2。複屈折の面と、偏心した円形の開口の面は除く）。自由曲面・回折格子などは自分の縁で
    /// 終わり、機械半径を玉のほかの面にそろえない（OpticStudio と同じ。[`System::mech_radius`](crate::system::System::mech_radius)）
    pub fn has_flat_rim(&self) -> bool {
        let centred =
            !matches!(self.ap, Aperture::Circular { dx, dy, .. } if dx != 0.0 || dy != 0.0);
        centred
            && self.bire.is_none()
            && matches!(
                self.typ(),
                SurfType::Standard
                    | SurfType::EvenAsph
                    | SurfType::OddAsph
                    | SurfType::Binary1
                    | SurfType::Binary2
                    | SurfType::Gradium
                    | SurfType::Gradient5
            )
    }

    /// 頂点から半径 r までのうち、面のある半径（r まで面があれば r のまま、球の半径の外など面の無い所があれば、面がある所の
    /// 終わり）。OpticStudio も、そこから先を縁の高さのまま平らとみる
    pub fn formed_to(&self, r: f64) -> f64 {
        let sh = self.nominal();
        let there = |r: f64| {
            (0..8).all(|i| {
                let (y, x) = (std::f64::consts::FRAC_PI_4 * f64::from(i)).sin_cos();
                sh.sag(r * x, r * y).0.is_finite()
            })
        };
        if !r.is_finite() || there(r) || !there(0.0) {
            return r;
        }
        // 面のある最大の半径（2 分法で丸めまで）。縁の上の点を組み直した丸めで外へ出ないよう、わずかに内へ寄せる
        let (mut lo, mut hi) = (0.0, r);
        loop {
            let m = 0.5 * (lo + hi);
            if m <= lo || m >= hi {
                return lo * (1.0 - 1e-15);
            }
            if there(m) {
                lo = m;
            } else {
                hi = m;
            }
        }
    }

    /// 鏡（材料が [`Material::Mirror`]）
    pub fn is_mirror(&self) -> bool {
        self.mat.is_mirror()
    }

    pub fn has_asph(&self) -> bool {
        self.asph().iter().any(|&a| a != 0.0)
    }
}
