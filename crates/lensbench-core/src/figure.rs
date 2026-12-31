//! 面の誤差（[`FigureError`]）: 面の種類とは別に持つ矢高の誤差。どの種類の面でも、元の形（[`Surface::nominal`]）の矢高に足す。
//!
//! - 中身は Zernike の項・格子（測ったデータ）・その和。矢高 [mm] で足すので、屈折の (n′ − n)・反射の 2 倍・入射角・波長・
//!   往復は、光線の追跡でそのまま正しく入る
//! - 大きさは、書いた値に掛ける倍率（`scale`）か、円の中の PV・RMS（`size`）で決める。`size` があれば中身は形（比）だけを決める
//! - `added` は、大きさ・倍率・角度によらずそのまま足す Zernike の項（公差の不規則性はここに入れる。測った誤差のある面にも
//!   重ねられる）
//! - 頂点のまわりに `angle` だけ回せる。`on` が false なら、値を残したまま効かない
//! - **近軸の量（焦点距離・近軸像面・ソルブ・瞳の位置）には入れない**。設計の形のままで、実光線だけが誤差を見る。測ったデータの
//!   細かい凹凸の頂点の曲率が、焦点距離や瞳を乱さない

use std::sync::Arc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::freeform::{zern_nm, GridSag, ZernSag};
use crate::shape::Shape;
use crate::surface::{SurfType, Surface};

/// [`Surface::is_sag_only`] の面のコメントの頭の印（ファイルのコメントには入らない制御文字）
pub const SAG_ONLY: char = '\u{1}';

/// 大きさの測り方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Measure {
    /// 最大と最小の差
    Pv,
    /// 平均からの二乗平均の平方根
    Rms,
}

/// 大きさの単位（面の矢高の量。波面の量ではない）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SizeUnit {
    /// µm
    #[default]
    Um,
    /// 測った波長 λ
    Wave,
    /// 縞（λ/2）
    Fringe,
}

/// 誤差の大きさ
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Size {
    pub measure: Measure,
    /// 大きさ（単位は `unit`、0 以上）
    pub value: f64,
    #[serde(default)]
    pub unit: SizeUnit,
    /// 測った波長 [µm]（`wave`・`fringe` で要る）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wavelength: Option<f64>,
    /// 測る円の半径 [mm]（中心は Zernike の項の中心、格子だけなら格子の中心）。省けば Zernike の正規化半径、
    /// 格子だけなら格子に内接する円
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
}

impl Size {
    /// 大きさ 1 の長さ [mm]
    pub fn unit_mm(&self) -> Result<f64, String> {
        let wl = || {
            self.wavelength
                .filter(|w| *w > 0.0 && w.is_finite())
                .ok_or("the size of a figure error in waves or fringes needs its wavelength [µm]")
        };
        Ok(match self.unit {
            SizeUnit::Um => 1e-3,
            SizeUnit::Wave => wl()? * 1e-3,
            SizeUnit::Fringe => wl()? * 0.5e-3,
        })
    }
}

/// 面の誤差（モジュールの説明）。値を変えるときは [`FigureError::set_size`] などを通す（掛ける数を前もって求めてある）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "Data", into = "Data")]
#[schemars(with = "Data")]
pub struct FigureError {
    zern: Option<Arc<ZernSag>>,
    grid: Option<ErrorGrid>,
    added: Option<Arc<ZernSag>>,
    size: Option<Size>,
    scale: f64,
    angle: f64,
    on: bool,
    /// `size` の 1 単位のために中身に掛ける数（`size` が無ければ 1）
    per_unit: f64,
    /// 中身に掛ける数
    gain: f64,
    /// 角度の (sin, cos)
    sc: (f64, f64),
}

/// 面の誤差の格子（Grid Sag の面の `grid` と同じ形）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ErrorGrid {
    /// 格子の点の値
    pub data: Arc<GridSag>,
    /// 格子の .DAT のファイル名
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
}

/// [`FigureError`] の書き出し・読み直しの形
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "FigureError")]
#[serde(deny_unknown_fields)]
pub struct Data {
    /// Zernike の項（係数は mm）
    #[serde(rename = "zernike", default, skip_serializing_if = "Option::is_none")]
    pub zern: Option<Arc<ZernSag>>,
    /// 格子（測ったデータ）。Zernike の項もあれば和
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<ErrorGrid>,
    /// 大きさ・倍率・角度によらず、そのまま足す Zernike の項（係数は mm）。公差の不規則性が入る
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added: Option<Arc<ZernSag>>,
    /// 大きさ（あれば、中身は形だけを決める）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Size>,
    /// 中身に掛ける倍率（`size` とは一緒に使えない）
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub scale: f64,
    /// 頂点のまわりに回す角度 [deg]（x から y へ）
    #[serde(default, skip_serializing_if = "is_zero")]
    pub angle: f64,
    /// false なら効かない
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub on: bool,
}

fn one() -> f64 {
    1.0
}
fn is_one(v: &f64) -> bool {
    *v == 1.0
}
fn is_zero(v: &f64) -> bool {
    *v == 0.0
}
fn yes() -> bool {
    true
}
fn is_yes(v: &bool) -> bool {
    *v
}

impl TryFrom<Data> for FigureError {
    type Error = String;
    fn try_from(d: Data) -> Result<FigureError, String> {
        FigureError::new(d)
    }
}

impl From<FigureError> for Data {
    fn from(e: FigureError) -> Data {
        Data {
            zern: e.zern,
            grid: e.grid,
            added: e.added,
            size: e.size,
            scale: e.scale,
            angle: e.angle,
            on: e.on,
        }
    }
}

impl FigureError {
    pub fn new(d: Data) -> Result<FigureError, String> {
        if d.zern.is_none() && d.grid.is_none() && d.added.is_none() {
            return Err("a figure error needs Zernike terms or a grid".into());
        }
        for z in [&d.zern, &d.added].into_iter().flatten() {
            if !(z.norm > 0.0 && z.norm.is_finite()) {
                return Err(format!(
                    "the normalization radius of a figure error must be positive ({})",
                    z.norm
                ));
            }
            if z.coef.iter().any(|a| !a.is_finite()) {
                return Err("a figure error has a Zernike coefficient that isn't finite".into());
            }
        }
        if let Some(g) = d.grid.as_ref().map(|g| &g.data) {
            let n = g.nx.checked_mul(g.ny);
            if g.nx < 2 || g.ny < 2 || n != Some(g.z.len()) || n != Some(g.nodata.len()) {
                return Err(format!(
                    "the grid of a figure error is {} × {} with {} points",
                    g.nx,
                    g.ny,
                    g.z.len()
                ));
            }
            if !(g.dx > 0.0 && g.dy > 0.0 && g.dx.is_finite() && g.dy.is_finite()) {
                return Err("the grid spacing of a figure error must be positive".into());
            }
        }
        if !(d.scale.is_finite() && d.angle.is_finite()) {
            return Err("the scale and the angle of a figure error must be finite".into());
        }
        let mut e = FigureError {
            zern: d.zern,
            grid: d.grid,
            added: d.added,
            size: d.size,
            scale: d.scale,
            angle: d.angle,
            on: d.on,
            per_unit: 1.0,
            gain: 1.0,
            sc: (0.0, 1.0),
        };
        if let Some(s) = e.size {
            if e.scale != 1.0 {
                return Err("a figure error takes either a size or a scale, not both".into());
            }
            check_size(s.value)?;
            if s.radius.is_some_and(|r| !(r > 0.0 && r.is_finite())) {
                return Err("the radius where a figure error is measured must be positive".into());
            }
            let unit = s.unit_mm()?;
            let own = e.measure(s.measure, s.radius);
            if !(own > 0.0 && own.is_finite()) {
                return Err(
                    "a figure error that is flat where it is measured can't be given a size".into(),
                );
            }
            e.per_unit = unit / own;
        }
        e.update();
        Ok(e)
    }

    fn update(&mut self) {
        self.gain = self.size.map_or(self.scale, |s| s.value * self.per_unit);
        self.sc = self.angle.to_radians().sin_cos();
    }

    pub fn data(&self) -> Data {
        self.clone().into()
    }

    pub fn zern(&self) -> Option<&ZernSag> {
        self.zern.as_deref()
    }

    pub fn grid(&self) -> Option<&GridSag> {
        self.grid.as_ref().map(|g| &*g.data)
    }

    /// そのまま足す Zernike の項
    pub fn added(&self) -> Option<&ZernSag> {
        self.added.as_deref()
    }

    /// そのまま足す項 n（1 から）の係数 [mm]
    pub fn added_term(&self, n: usize) -> f64 {
        let at = |z: &ZernSag| z.coef.get(n.checked_sub(1)?).copied();
        self.added().and_then(at).unwrap_or(0.0)
    }

    /// そのまま足す項 n（1 から）の係数 [mm] を変える（項の並びがあるとき）
    pub fn set_added_term(&mut self, n: usize, v: f64) -> Result<(), String> {
        let z = self
            .added
            .as_mut()
            .ok_or("this figure error has no added terms")?;
        if !(1..=ZernSag::max_terms(z.fringe)).contains(&n) {
            return Err(format!("Zernike term {n} is over the limit"));
        }
        let z = Arc::make_mut(z);
        if z.coef.len() < n {
            z.coef.resize(n, 0.0);
        }
        if z.coef[n - 1] != v {
            z.coef[n - 1] = v;
            z.rebuild();
        }
        Ok(())
    }

    /// 円（中心 at・半径 r）の中の項の並び（Standard の順、係数 0）を、そのまま足す項に持たせた誤差。もう `added` があれば、
    /// その形を同じ円の項で書き直して残す
    pub fn with_added(now: Option<&FigureError>, at: [f64; 2], r: f64) -> Result<Self, String> {
        let mut d = match now {
            Some(e) => e.data(),
            None => Data {
                zern: None,
                grid: None,
                added: None,
                size: None,
                scale: 1.0,
                angle: 0.0,
                on: true,
            },
        };
        let same = |z: &ZernSag| !z.fringe && z.extrapolate && z.norm == r && [z.dx, z.dy] == at;
        d.added = Some(match d.added {
            Some(z) if same(&z) => z,
            z => {
                let coef = z.map_or(Vec::new(), |z| standard_terms(&z, at, r));
                let mut z = ZernSag::new(false, r, coef, true);
                [z.dx, z.dy] = at;
                Arc::new(z)
            }
        });
        FigureError::new(d)
    }

    pub fn size(&self) -> Option<&Size> {
        self.size.as_ref()
    }

    pub fn scale(&self) -> f64 {
        self.scale
    }

    pub fn angle(&self) -> f64 {
        self.angle
    }

    pub fn on(&self) -> bool {
        self.on
    }

    /// 中身（[`FigureError::measure`] で測る、書いた値）に掛ける数
    pub fn gain(&self) -> f64 {
        self.gain
    }

    /// 中身に掛ける数と、角度の (sin, cos)（光線の組の版で使う）
    pub(crate) fn pre(&self) -> (f64, (f64, f64)) {
        (self.gain, self.sc)
    }

    /// 大きさの値だけを変える（[`FigureError::size`] があるとき）
    pub fn set_size(&mut self, v: f64) -> Result<(), String> {
        let s = self
            .size
            .as_mut()
            .ok_or("this figure error has a scale, not a size")?;
        check_size(v)?;
        s.value = v;
        self.update();
        Ok(())
    }

    /// 倍率を変える（[`FigureError::size`] が無いとき）
    pub fn set_scale(&mut self, v: f64) -> Result<(), String> {
        if self.size.is_some() {
            return Err("this figure error has a size, not a scale".into());
        }
        self.scale = v;
        self.update();
        Ok(())
    }

    pub fn set_angle(&mut self, deg: f64) {
        self.angle = deg;
        self.update();
    }

    pub fn set_on(&mut self, on: bool) {
        self.on = on;
    }

    /// 回す前の座標の、書いた値のままの矢高と勾配。値のない点は NaN
    fn raw(&self, x: f64, y: f64) -> (f64, f64, f64) {
        let mut v = self.zern.as_ref().map_or((0.0, 0.0, 0.0), |z| z.eval(x, y));
        if let Some(g) = self.grid() {
            let nan = (f64::NAN, f64::NAN, f64::NAN);
            let (a, ax, ay) = g.eval(x, y).unwrap_or(nan);
            v = (v.0 + a, v.1 + ax, v.2 + ay);
        }
        v
    }

    /// 回した後の座標の、大きさを掛ける前の矢高と勾配
    fn turned(&self, x: f64, y: f64) -> (f64, f64, f64) {
        self.turned_by(self.sc, x, y)
    }

    /// [`FigureError::turned`] を、角度の (sin, cos) を与えて
    fn turned_by(&self, (s, c): (f64, f64), x: f64, y: f64) -> (f64, f64, f64) {
        let (z, u, v) = self.raw(x * c + y * s, y * c - x * s);
        (z, u * c - v * s, u * s + v * c)
    }

    /// 大きさの付く中身（`added` を除く）の矢高 [mm] と勾配
    fn sized(&self, x: f64, y: f64) -> (f64, f64, f64) {
        let (z, zx, zy) = self.turned(x, y);
        (z * self.gain, zx * self.gain, zy * self.gain)
    }

    /// 面の局所座標 (x, y) での誤差の矢高 [mm] と勾配（`on` によらない）。値のない点は NaN
    pub fn eval(&self, x: f64, y: f64) -> (f64, f64, f64) {
        let a = self.sized(x, y);
        let Some(z) = &self.added else { return a };
        let b = z.eval(x, y);
        (a.0 + b.0, a.1 + b.1, a.2 + b.2)
    }

    /// 誤差の矢高と勾配の、大きさ・倍率・角度 [deg] による微分。持たない値なら None
    pub(crate) fn deriv(&self, kind: crate::param::Kind, x: f64, y: f64) -> Option<[f64; 3]> {
        use crate::param::Kind;
        let by = |g: f64| {
            let (z, zx, zy) = self.turned(x, y);
            [z * g, zx * g, zy * g]
        };
        match kind {
            Kind::ErrSize if self.size.is_some() => Some(by(self.per_unit)),
            Kind::ErrScale if self.size.is_none() => Some(by(1.0)),
            Kind::ErrTerm(n) => self.added.as_ref().map(|z| z.term(n as usize, x, y).into()),
            Kind::ErrAngle => {
                // E(q)、q = Rᵀ p なので ∂E/∂θ = q_y E_u − q_x E_v = y E_x − x E_y。勾配の微分は角度の中心差分
                let (_, zx, zy) = self.sized(x, y);
                let deg = 1f64.to_radians();
                const H: f64 = 1e-3;
                let at = |d: f64| {
                    let (_, zx, zy) = self.turned_by((self.angle + d).to_radians().sin_cos(), x, y);
                    (zx * self.gain, zy * self.gain)
                };
                let (a, b) = (at(H), at(-H));
                Some([
                    (y * zx - x * zy) * deg,
                    (a.0 - b.0) / (2.0 * H),
                    (a.1 - b.1) / (2.0 * H),
                ])
            }
            _ => None,
        }
    }

    /// 面を z について裏返す（z → −z）。大きさ・倍率・角度はそのまま、中身の符号を変える
    pub fn negate(&mut self) {
        for z in [&mut self.zern, &mut self.added].into_iter().flatten() {
            Arc::make_mut(z).negate();
        }
        if let Some(g) = &mut self.grid {
            Arc::make_mut(&mut g.data).negate();
        }
    }

    /// 面を x について裏返す（z(x, y) → z(−x, y)）: 中身を映し、角度の符号を変える
    pub fn mirror_x(&mut self) {
        for z in [&mut self.zern, &mut self.added].into_iter().flatten() {
            Arc::make_mut(z).mirror_x();
        }
        if let Some(g) = &mut self.grid {
            Arc::make_mut(&mut g.data).mirror_x();
        }
        self.set_angle(-self.angle);
    }

    /// 頂点から r までの正方形の中の、格子の矢高の範囲（0 を含む。格子が無ければ 0）
    pub fn grid_range(&self, r: f64) -> [f64; 2] {
        let [a, b] = self.grid().map_or([0.0; 2], |g| g.range(r, r));
        let (a, b) = (a * self.gain, b * self.gain);
        [a.min(b), a.max(b)]
    }

    /// 大きさ・倍率・角度を、項の係数と格子の値に入れた中身（`on` によらない）
    pub fn parts(&self) -> Parts {
        let mut zern = Vec::new();
        if let Some(z) = &self.zern {
            let mut z = ZernSag::clone(z);
            z.coef.iter_mut().for_each(|a| *a *= self.gain);
            z.turn(self.angle);
            zern.push(z);
        }
        zern.extend(self.added.as_deref().cloned());
        let grid = self.grid.as_ref().map(|g| {
            let mut d = GridSag::clone(&g.data);
            d.z.iter_mut().flatten().for_each(|v| *v *= self.gain);
            d.cells = Default::default();
            ErrorGrid {
                data: Arc::new(d),
                file: g.file.clone(),
            }
        });
        Parts {
            zern,
            grid,
            grid_angle: self.angle,
        }
    }

    /// 測る円の (中心, 半径)
    fn circle(&self, radius: Option<f64>) -> ([f64; 2], f64) {
        let (at, r) = match (&self.zern, self.grid()) {
            (Some(z), _) => ([z.dx, z.dy], z.norm),
            (None, Some(g)) => (
                [g.xdec, g.ydec],
                0.5 * ((g.nx - 1) as f64 * g.dx).min((g.ny - 1) as f64 * g.dy),
            ),
            (None, None) => ([0.0; 2], 0.0),
        };
        (at, radius.unwrap_or(r))
    }

    /// 書いた値のままの中身の、円の中の PV か RMS [mm]（平均を除く。円は [`Size::radius`] の説明）。格子があれば円の中の
    /// 格子の点（値のある点）で、Zernike だけなら円の中の極座標の点で測る
    pub fn measure(&self, m: Measure, radius: Option<f64>) -> f64 {
        let (at, r) = self.circle(radius);
        let mut acc = Acc::default();
        if let Some(g) = self.grid() {
            for iy in 0..g.ny {
                for ix in 0..g.nx {
                    let k = iy * g.nx + ix;
                    let x = g.xdec + (ix as f64 - 0.5 * (g.nx - 1) as f64) * g.dx;
                    let y = g.ydec + (iy as f64 - 0.5 * (g.ny - 1) as f64) * g.dy;
                    if g.nodata[k] || (x - at[0]).hypot(y - at[1]) > r * (1.0 + 1e-12) {
                        continue;
                    }
                    let z = self.zern.as_ref().map_or(0.0, |z| z.eval(x, y).0);
                    acc.add(z + g.z[k][0], 1.0);
                }
            }
            return acc.get(m);
        }
        let Some(z) = &self.zern else { return 0.0 };
        let live = |f: fn(u32, u32) -> u32| {
            let of = |(i, _)| {
                let (n, m, _) = zern_nm(i + 1, z.fringe);
                f(n, m)
            };
            let on = z.coef.iter().enumerate().filter(|(_, a)| **a != 0.0);
            on.map(of).max().unwrap_or(0) as usize
        };
        let (nmax, mmax) = (live(|n, _| n), live(|_, m| m));
        let f = |rho: f64, th: f64| {
            let (s, c) = th.sin_cos();
            z.eval(at[0] + rho * c, at[1] + rho * s).0
        };
        let turn = std::f64::consts::TAU;
        match m {
            Measure::Rms => {
                // 角度は等間隔、半径は r² のガウス・ルジャンドル求積。項の 2 乗まで厳密（1 周 2 m + 1 点、r² の次数 n）
                let na = 2 * mmax + 2;
                for (x, w) in gauss_nodes(nmax + 2) {
                    let rho = r * (0.5 * (x + 1.0)).sqrt();
                    for i in 0..na {
                        acc.add(f(rho, turn * i as f64 / na as f64), w);
                    }
                }
                acc.get(m)
            }
            Measure::Pv => {
                let (nr, na) = (16 + 8 * nmax, 1.max(48 * mmax));
                let (mut hi, mut lo) = ((f(0.0, 0.0), 0.0, 0.0), (f(0.0, 0.0), 0.0, 0.0));
                for i in 1..=nr {
                    let rho = r * i as f64 / nr as f64;
                    for k in 0..na {
                        let th = turn * k as f64 / na as f64;
                        let v = f(rho, th);
                        if v > hi.0 {
                            hi = (v, rho, th);
                        }
                        if v < lo.0 {
                            lo = (v, rho, th);
                        }
                    }
                }
                // いちばん高い・低い点のまわりを、刻みを半分にしながら詰める
                let polish = |start: (f64, f64, f64), sg: f64| {
                    let mut b = start;
                    let (mut hr, mut ha) = (r / nr as f64, turn / na as f64);
                    for _ in 0..40 {
                        let here = b;
                        for (dr, da) in [(hr, 0.0), (-hr, 0.0), (0.0, ha), (0.0, -ha)] {
                            let (rho, th) = ((here.1 + dr).clamp(0.0, r), here.2 + da);
                            let v = f(rho, th);
                            if sg * v > sg * b.0 {
                                b = (v, rho, th);
                            }
                        }
                        if b == here {
                            hr *= 0.5;
                            ha *= 0.5;
                        }
                    }
                    b.0
                };
                polish(hi, 1.0) - polish(lo, -1.0)
            }
        }
    }
}

/// [`FigureError::parts`]
#[derive(Debug, Clone)]
pub struct Parts {
    /// Zernike の項の並び（足して 1 つの矢高）
    pub zern: Vec<ZernSag>,
    pub grid: Option<ErrorGrid>,
    /// 格子を頂点のまわりに回す角度 [deg]
    pub grid_angle: f64,
}

/// 外挿する項の並び zs の和を、最初の並びの円の 1 つの並びで書いたもの（円と順が同じなら係数を足すだけ、違えば Standard の項）
pub fn sum_of_terms(zs: &[ZernSag]) -> Option<ZernSag> {
    let a = zs.first()?;
    let alike =
        |z: &ZernSag| z.fringe == a.fringe && z.norm == a.norm && [z.dx, z.dy] == [a.dx, a.dy];
    let add = |to: &mut Vec<f64>, v: &[f64]| {
        to.resize(to.len().max(v.len()), 0.0);
        to.iter_mut().zip(v).for_each(|(x, y)| *x += y);
    };
    let mut coef = Vec::new();
    if zs.iter().all(alike) {
        zs.iter().for_each(|z| add(&mut coef, &z.coef));
        return Some(a.clone().with_coef(coef));
    }
    for z in zs {
        if !z.fringe
            && alike(&ZernSag {
                fringe: a.fringe,
                ..z.clone()
            })
        {
            add(&mut coef, &z.coef);
        } else {
            add(&mut coef, &standard_terms(z, [a.dx, a.dy], a.norm));
        }
    }
    let unit = ZernSag {
        fringe: false,
        extrapolate: true,
        ..a.clone()
    };
    Some(unit.with_coef(coef))
}

/// 次数 n までの多項式の矢高 f(x, y) を、円（中心 at・半径 r）の Standard の項で書いたもの
pub fn terms_of_polynomial(f: impl Fn(f64, f64) -> f64, n: usize, at: [f64; 2], r: f64) -> ZernSag {
    let mut z = ZernSag::new(false, r, polynomial_terms(f, n, at, r), true);
    [z.dx, z.dy] = at;
    z
}

/// 項 z の形を、円（中心 at・半径 r）の中の Standard の項の係数で書いたもの（多項式なので、円の外でも同じ形）
fn standard_terms(z: &ZernSag, at: [f64; 2], r: f64) -> Vec<f64> {
    let degrees = (z.coef.iter().enumerate())
        .filter(|(_, a)| **a != 0.0)
        .map(|(i, _)| zern_nm(i + 1, z.fringe).0 as usize);
    let Some(n) = degrees.max() else {
        return Vec::new();
    };
    // 正規化半径の外の点も、同じ多項式で
    let mut z = z.clone();
    z.extrapolate = true;
    polynomial_terms(|x, y| z.eval(x, y).0, n, at, r)
}

fn polynomial_terms(f: impl Fn(f64, f64) -> f64, n: usize, at: [f64; 2], r: f64) -> Vec<f64> {
    let mut unit = ZernSag::new(false, r, Vec::new(), true);
    [unit.dx, unit.dy] = at;
    // Standard の項は円の中の平均で正規直交なので、積の平均が係数。求積は次数 2n まで厳密
    let mut coef = vec![0.0; (n + 1) * (n + 2) / 2];
    let na = 2 * n + 2;
    for (x, w) in gauss_nodes(n + 2) {
        let rho = r * (0.5 * (x + 1.0)).sqrt();
        for i in 0..na {
            let (s, c) = (std::f64::consts::TAU * i as f64 / na as f64).sin_cos();
            let (x, y) = (at[0] + rho * c, at[1] + rho * s);
            let v = f(x, y) * w * 0.5 / na as f64;
            for (k, a) in coef.iter_mut().enumerate() {
                *a += v * unit.term(k + 1, x, y).0;
            }
        }
    }
    let top = coef.iter().fold(0.0, |m: f64, a| m.max(a.abs()));
    for a in &mut coef {
        if a.abs() < 1e-13 * top {
            *a = 0.0;
        }
    }
    coef
}

fn check_size(v: f64) -> Result<(), String> {
    if v >= 0.0 && v.is_finite() {
        return Ok(());
    }
    Err(format!(
        "the size of a figure error must be 0 or more ({v})"
    ))
}

/// 重みつきの平均・分散・最大・最小
#[derive(Default)]
struct Acc {
    w: f64,
    mean: f64,
    s2: f64,
    range: Option<(f64, f64)>,
}

impl Acc {
    fn add(&mut self, v: f64, w: f64) {
        self.w += w;
        let d = v - self.mean;
        self.mean += d * w / self.w;
        self.s2 += w * d * (v - self.mean);
        let (lo, hi) = self.range.unwrap_or((v, v));
        self.range = Some((lo.min(v), hi.max(v)));
    }

    fn get(&self, m: Measure) -> f64 {
        match m {
            Measure::Pv => self.range.map_or(0.0, |(lo, hi)| hi - lo),
            Measure::Rms if self.w > 0.0 => (self.s2 / self.w).max(0.0).sqrt(),
            Measure::Rms => 0.0,
        }
    }
}

/// −1〜1 のガウス・ルジャンドル求積の点と重み
fn gauss_nodes(n: usize) -> Vec<(f64, f64)> {
    (0..n)
        .map(|i| {
            let mut x = (std::f64::consts::PI * (i as f64 + 0.75) / (n as f64 + 0.5)).cos();
            let mut dp = 1.0;
            for _ in 0..100 {
                let (mut p0, mut p1) = (1.0, x);
                for k in 2..=n {
                    let k = k as f64;
                    (p0, p1) = (p1, ((2.0 * k - 1.0) * x * p1 - (k - 1.0) * p0) / k);
                }
                dp = n as f64 * (x * p1 - p0) / (x * x - 1.0);
                let dx = p1 / dp;
                x -= dx;
                if dx.abs() < 1e-15 {
                    break;
                }
            }
            (x, 2.0 / ((1.0 - x * x) * dp * dp))
        })
        .collect()
}

/// 誤差を足した形（[`Shape::Figured`]）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Figured<'a> {
    pub d: &'a Surface,
    pub e: &'a FigureError,
}

impl<'a> Figured<'a> {
    /// 誤差を足す前の形
    pub fn nominal(&self) -> Shape<'a> {
        self.d.nominal()
    }

    pub(crate) fn sag(&self, x: f64, y: f64) -> (f64, f64, f64) {
        let (a, b) = (self.nominal().sag(x, y), self.e.eval(x, y));
        (a.0 + b.0, a.1 + b.1, a.2 + b.2)
    }
}

impl Surface {
    /// 効いている面の誤差（`on` が false なら None）
    pub fn figure(&self) -> Option<&FigureError> {
        self.figure_error.as_deref().filter(|e| e.on)
    }

    /// 誤差の値 kind を変えられるか（誤差があり、大きさ・倍率のうち持っているほう）
    pub(crate) fn check_figure_param(&self, kind: crate::param::Kind) -> Result<(), String> {
        use crate::param::Kind;
        let Some(e) = &self.figure_error else {
            return Err(format!("no figure error on this surface ({})", kind.name()));
        };
        match kind {
            Kind::ErrSize if e.size.is_none() => {
                Err("the figure error has no size (use errscale)".into())
            }
            Kind::ErrScale if e.size.is_some() => {
                Err("the figure error has a size (use errsize)".into())
            }
            Kind::ErrTerm(n) => match &e.added {
                None => Err(format!(
                    "the figure error has no added terms ({})",
                    kind.name()
                )),
                Some(z) if !(1..=ZernSag::max_terms(z.fringe)).contains(&(n as usize)) => {
                    Err(format!("Zernike term {n} is over the limit"))
                }
                Some(_) => Ok(()),
            },
            _ if kind.is_figure_error() => Ok(()),
            _ => Err(format!("{} isn't a value of a figure error", kind.name())),
        }
    }

    /// .zmx に書く途中の系の、次の面に矢高を足すだけの面（OpticStudio の Composite）か。光線はこの面で曲がらない
    /// （前と同じ媒質）。材料とコメントの頭の [`SAG_ONLY`] で見分ける
    pub fn is_sag_only(&self) -> bool {
        self.mat == crate::surface::Material::Inherit && self.comment.starts_with(SAG_ONLY)
    }

    /// この種類の面に誤差を足せるか。実際の面の形で光を曲げる面だけ（座標ブレーク・理想レンズ・Jones・利用者定義の働きの面は形を
    /// 持たず、Fresnel は溝の傾きで曲げる）
    pub fn takes_figure_error(&self) -> bool {
        self.typ().takes_figure_error()
    }
}

impl SurfType {
    /// [`Surface::takes_figure_error`] の、種類だけで決まる条件
    pub fn takes_figure_error(self) -> bool {
        !matches!(
            self,
            SurfType::CoordBrk
                | SurfType::Paraxial
                | SurfType::Jones
                | SurfType::User
                | SurfType::Fresnel
                | SurfType::CylFresnel
        )
    }
}
