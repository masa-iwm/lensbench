//! 近軸追跡・近軸量・射出瞳・対称性

use super::*;
use crate::action::Action;
use crate::shape::Shape;

/// 近軸の追跡の断面
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    /// YZ 面（トロイダル面などは YZ 面の近軸の曲率。OpticStudio の近軸量と同じ）
    #[default]
    Y,
    /// XZ 面（トロイダル面は回転の曲率 cx、円柱面・Cylinder Fresnel は 0、自由曲面は頂点の ∂²z/∂x²）
    X,
}

/// 近軸光線の途中の状態（[`System::ptrace_resume`]）: 頂点面での高さ y、面の前の傾き u、面の前の屈折率 n
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PState {
    pub y: f64,
    pub u: f64,
    pub n: f64,
}

impl System {
    /// 面 1 の頂点面で高さ y1、物体空間の傾き u0 の近軸光線 → 各面の頂点面での高さ y と面の後の傾き u（展開した向き）
    pub fn ptrace(&self, y1: f64, u0: f64, w: usize, upto: Option<usize>) -> (Vec<f64>, Vec<f64>) {
        self.ptrace_from(1, y1, u0, w, upto)
    }

    /// 面 `from`（1 以上）の頂点面で高さ y1、面の前の傾き u0 から始める近軸光線（[`System::ptrace`] と同じ形。
    /// `from` より前の番号は NaN、物体面（番号 0）は `from` が 1 のときだけ値を持つ）。面の前の屈折率は
    /// [`System::index_before`]、`from` より前の鏡の数の偶奇を引き継ぐ
    pub fn ptrace_from(
        &self,
        from: usize,
        y1: f64,
        u0: f64,
        w: usize,
        upto: Option<usize>,
    ) -> (Vec<f64>, Vec<f64>) {
        self.ptrace_section(Section::Y, from, y1, u0, w, upto)
    }

    /// 断面 `sec` の近軸光線（[`System::ptrace_from`] と同じ形。`Section::X` では高さ・傾きは x の成分で、面の
    /// 曲率・位相の 2 階は XZ 面の値）。座標ブレーク・面の傾き偏心は、
    /// 光の進む向きが局所の z と逆になるかだけを見る（[`System::light_into`]。YZ 面と同じ）
    pub fn ptrace_section(
        &self,
        sec: Section,
        from: usize,
        y1: f64,
        u0: f64,
        w: usize,
        upto: Option<usize>,
    ) -> (Vec<f64>, Vec<f64>) {
        let sf = &self.surfaces;
        let from = from.max(1);
        let upto = upto.unwrap_or(sf.len() - 1);
        let mut y = vec![f64::NAN; sf.len()];
        let mut u = vec![f64::NAN; sf.len()];
        let n = if from == 1 {
            y[0] = y1 - u0 * if sf[0].t.is_finite() { sf[0].t } else { 0.0 };
            u[0] = u0;
            self.n(0)[w]
        } else {
            self.index_before(from, w)
        };
        let st = PState { y: y1, u: u0, n };
        self.ptrace_resume(sec, from, st, w, upto, false, &mut y, &mut u);
        (y, u)
    }

    /// 近軸光線を面 `from` の頂点面の状態 st（高さ・面の前の傾き・屈折率）から面 upto まで追い、
    /// y・u（[`System::ptrace_section`] と同じ形）に書く。戻り値は面 upto の後の状態（transfer なら upto の厚さを
    /// 進めた、次の面の頂点面での状態）。ゴーストの一覧が、展開した系を区切って追うのに使う。GRIN の媒質は
    /// from より前から続くものを見ない
    #[allow(clippy::too_many_arguments)]
    pub fn ptrace_resume(
        &self,
        sec: Section,
        from: usize,
        st: PState,
        w: usize,
        upto: usize,
        transfer: bool,
        y: &mut [f64],
        u: &mut [f64],
    ) -> PState {
        let xs = sec == Section::X;
        let sf = &self.surfaces;
        let way = self.light_way();
        let PState {
            y: mut yy,
            u: mut uu,
            mut n,
        } = st;
        let mut gmed: Option<(&crate::grin::Grin, f64)> = None;
        for j in from..=upto {
            let d = &sf[j];
            if d.ignore {
                // 無視する面は位置も厚さも持たない。直前の高さ・傾きを写して、全番号で「面 j の後」が定義されるようにする
                // （像面の直前を無視すると u[img - 1] が NaN になり、近軸量・射出瞳が壊れていた）
                y[j] = yy;
                u[j] = uu;
                continue;
            }
            y[j] = yy;
            let action = d.action();
            match action {
                _ if d.is_coord_break() => {}
                Action::Paraxial { f, .. } => uu -= yy / f,
                Action::User(u) => {
                    if let Some(u) = u {
                        uu -= yy * u.instance().paraxial_power();
                    }
                }
                Action::Jones(_) => n = self.n(j)[w],
                Action::Refract
                | Action::Reflect { .. }
                | Action::Diffract(_)
                | Action::Fresnel(_)
                | Action::Birefringent(_) => {
                    // 形の近軸の曲率（トロイダル面は YZ 面の近軸。OpticStudio と同じ）。Fresnel の屈折は
                    // 屈折の面（YZ 面）で決まる
                    let bend = match action {
                        Action::Fresnel(b) if xs => b.paraxial_curv_x(),
                        Action::Fresnel(b) => b.paraxial_curv(),
                        _ => None,
                    };
                    let c = way.into[j]
                        * bend.unwrap_or_else(|| {
                            if xs {
                                d.shape().paraxial_curv_x()
                            } else {
                                d.shape().paraxial_curv()
                            }
                        });
                    // 面の位相の 2 次の項: n′u′ に (λ/2π) ∂Φ/∂y を足す（λ はレンズの単位 mm）
                    let dphi = d.diffraction().map_or(0.0, |p| {
                        self.wave(w).mm() / (2.0 * std::f64::consts::PI)
                            * p.paraxial(d.semi, xs)
                            * yy
                    });
                    // 位相の勾配は面内の量で、進む向きによらず接線の n·k に足す（実光線の回折と同じ）
                    if d.is_mirror() {
                        uu += 2.0 * c * yy + dphi / n;
                    } else {
                        // GRIN の媒質へは頂点の屈折率で
                        // 像面は前の媒質のまま（前が GRIN なら受け渡しの後の値）
                        let n2 = if self.image_keeps_medium(j) {
                            n
                        } else {
                            d.grin()
                                .and_then(|g| g.vertex_index(self.wavelengths[w]))
                                .unwrap_or(self.n(j)[w])
                        };
                        uu = (n * uu - yy * c * (n2 - n) + dphi) / n2;
                        n = n2;
                    }
                }
            }
            u[j] = uu;
            // GRIN の媒質（座標ブレークの後ろも続く）と、その面の局所 z の今の位置
            gmed = match d.grin().filter(|_| !d.is_mirror()) {
                Some(g) => Some((g, 0.0)),
                None if d.is_coord_break() => gmed,
                None => None,
            };
            if j < upto || transfer {
                match gmed {
                    // GRIN の媒質の中は分布の近軸の受け渡し（出口の屈折率が次の面の前の屈折率）
                    Some((g, z0)) => {
                        match g.paraxial(self.wavelengths[w], yy, uu, z0, d.t, way.after[j]) {
                            Some((y2, u2, n2)) => {
                                yy = y2;
                                uu = u2;
                                n = n2;
                            }
                            None => {
                                yy = f64::NAN;
                                uu = f64::NAN;
                            }
                        }
                        gmed = Some((g, z0 + d.t));
                    }
                    None => yy += way.after[j] * d.t * uu,
                }
            }
        }
        PState { y: yy, u: uu, n }
    }

    /// 断面で屈折力の違う面（円筒・トロイダル・バイコーニックなど）のうち、その x・y の軸が光線の束の x・y の断面から
    /// 回っている最初の面の番号。断面ごとの近軸の追跡（[`System::ptrace_section`]）は面の軸のまま足すので、こういう系では
    /// x と y が混ざらず正しくない（90° 回しても、軸が入れ替わったことを見ない）
    ///
    /// 束の断面の軸は、面 1 の前の x の軸を鏡で折り返しながら運ぶ（屈折で光軸が曲がる分は、面の軸を光の向きに垂直な面へ
    /// 写すことで除く）
    pub fn turned_power(&self) -> Option<usize> {
        use crate::math::{col, cross, dot, sub};
        let along = |a: V3, k: f64, b: V3| sub(a, [k * b[0], k * b[1], k * b[2]]);
        let fr = self.frames();
        let (mut e, mut d) = (col(&fr.obj.r, 0), col(&fr.obj.r, 2));
        for (j, f) in fr.surf.iter().enumerate().take(self.image()).skip(1) {
            let (sf, Some(f)) = (&self.surfaces[j], f) else {
                continue;
            };
            if sf.ignore || sf.is_coord_break() {
                continue;
            }
            let (x, n) = (col(&f.r, 0), col(&f.r, 2));
            if self.two_powers(j) {
                let p = along(x, dot(x, d), d);
                // sin(角) = |p × e| / |p|。180° 回した面は同じ
                if crate::math::norm(cross(p, e)) > 1e-6 * crate::math::norm(p) {
                    return Some(j);
                }
            }
            if sf.is_mirror() {
                e = along(e, 2.0 * dot(e, n), n);
                d = along(d, 2.0 * dot(d, n), n);
            }
        }
        None
    }

    /// 面 j の近軸の屈折力が XZ 面と YZ 面で違うか
    fn two_powers(&self, j: usize) -> bool {
        let d = &self.surfaces[j];
        let (x, y) = match d.action() {
            Action::Fresnel(b) => (
                b.paraxial_curv_x()
                    .unwrap_or_else(|| d.shape().paraxial_curv_x()),
                b.paraxial_curv()
                    .unwrap_or_else(|| d.shape().paraxial_curv()),
            ),
            Action::Refract
            | Action::Reflect { .. }
            | Action::Diffract(_)
            | Action::Birefringent(_) => (d.shape().paraxial_curv_x(), d.shape().paraxial_curv()),
            _ => return false,
        };
        let phase = d.diffraction().is_some_and(|p| {
            crate::report::differ(p.paraxial(d.semi, true), p.paraxial(d.semi, false))
        });
        phase || crate::report::differ(x, y)
    }

    pub(super) fn stop_lin(&self) -> (f64, f64) {
        let s = self.stop();
        let a = self.ptrace(1.0, 0.0, self.primary, Some(s)).0[s];
        let b = self.ptrace(0.0, 1.0, self.primary, Some(s)).0[s];
        (a, b)
    }

    /// 主波長の近軸量
    pub fn paraxial(&self) -> &Paraxial {
        self.cache.par.get_or_init(|| self.compute_paraxial())
    }

    pub(super) fn compute_paraxial(&self) -> Paraxial {
        let sf = &self.surfaces;
        let s = self.stop();
        let t0 = sf[0].t;
        let pw = self.primary;
        let (a, b) = self.stop_lin();
        let enpp = if self.telecentric || a.abs() < 1e-300 {
            ENPP_MAX
        } else {
            let e = b / a;
            if e.abs() >= ENPP_MAX {
                ENPP_MAX
            } else {
                e
            }
        };
        let img = self.image();
        let (_, uk) = self.ptrace(1.0, 0.0, pw, None);
        let n_i = self.image_index(pw);
        // 空気中の値（像空間の屈折率をかけた角度で割る）。像面がガラスの中でも OpticStudio の EFFL は
        // R/(n−1) の形（2026 R1.01 で実測）
        let efl = if uk[img - 1] != 0.0 {
            -1.0 / (n_i * uk[img - 1])
        } else {
            f64::INFINITY
        };
        let (kind, val) = self.aperture;
        let mut u_obj: Option<f64> = None;
        let epd = match kind {
            ApertureKind::Epd => val,
            ApertureKind::FNum => efl.abs() / val,
            ApertureKind::Float => {
                let semi = sf[s].semi;
                if self.infinite() {
                    2.0 * semi / a.abs()
                } else {
                    let u = semi / (b + a * t0).abs();
                    u_obj = Some(u);
                    2.0 * u * (enpp + t0).abs()
                }
            }
            ApertureKind::Na | ApertureKind::Cone => {
                let n0 = self.n(0)[pw];
                let th = if kind == ApertureKind::Na {
                    (val / n0).asin()
                } else {
                    val.to_radians()
                };
                let u = th.tan();
                u_obj = Some(u);
                2.0 * u * (enpp + t0).abs()
            }
            ApertureKind::Pwfn => {
                if self.infinite() {
                    let (_, um) = self.ptrace(1.0, 0.0, pw, None);
                    2.0 * 1.0 / (2.0 * val * um[img - 1].abs() * n_i)
                } else {
                    let (_, um) = self.ptrace(t0, 1.0, pw, None);
                    let u = 1.0 / (2.0 * val * um[img - 1].abs() * n_i);
                    u_obj = Some(u);
                    2.0 * u * (enpp + t0).abs()
                }
            }
        };
        let (ym, um) = if self.infinite() {
            self.ptrace(epd / 2.0, 0.0, pw, None)
        } else {
            let u = *u_obj.get_or_insert(epd / 2.0 / (enpp + t0));
            self.ptrace(u * t0, u, pw, None)
        };
        let (yc, uc) = if self.infinite() {
            self.ptrace(-enpp, 1.0, pw, None)
        } else if enpp >= ENPP_MAX {
            self.ptrace(1.0, 0.0, pw, None)
        } else {
            let u0 = -1.0 / (enpp + t0);
            self.ptrace(1.0 + u0 * t0, u0, pw, None)
        };
        let (yci, uci) = (yc[img], uc[img - 1]);
        let (ymi, umi) = (ym[img], um[img - 1]);
        // 像面から近軸像面までずらした主光線の高さ（像面が近軸像面にあれば yci と同じ）
        let ycp = if umi != 0.0 {
            yci - uci * ymi / umi
        } else {
            yci
        };
        let mut expp = if uci != 0.0 {
            -yci / uci
        } else {
            f64::INFINITY
        };
        // 直径は、光の進む向きに測った位置での高さ（局所の z の符号にする前に求める）
        let expd = if expp.is_finite() {
            2.0 * (ymi + umi * expp).abs()
        } else {
            f64::INFINITY
        };
        expp *= self.light_into(img);
        Paraxial {
            enpp,
            epd,
            efl,
            expp,
            expd,
            stop: s,
            stop_radius: ym[s].abs(),
            u_obj,
            chief_image_per_unit: yci,
            chief_parimage_per_unit: ycp,
            wfno: if umi != 0.0 {
                1.0 / (2.0 * n_i * umi.abs())
            } else {
                f64::INFINITY
            },
            isfn: efl.abs() / epd,
            pmag: if !self.infinite() && umi != 0.0 {
                self.n(0)[pw] * um[0] / (n_i * umi)
            } else {
                0.0
            },
            marginal: (ym, um),
            chief: (yc, uc),
        }
    }

    /// 座標ブレークや面の傾き偏心が面を軸から動かしていなければ true。Zernike・Grid Sag・Odd Asphere・Tilted・Irregular の
    /// 面と、面の誤差のある系は回転対称とみない（瞳は実光線で求める。OpticStudio と同じ。自作の系で、近軸の瞳にすると EXPD・OPDC の
    /// OpticStudio との差が大きくなった）
    pub fn symmetric(&self) -> bool {
        self.symmetric_design()
            && !(self.surfaces.iter()).any(|d| !d.ignore && d.figure().is_some())
    }

    /// 面の誤差を除いた、設計の形の系が対称か（[`System::symmetric`]。瞳は設計の形で決める）
    pub(crate) fn symmetric_design(&self) -> bool {
        self.coaxial()
            && self
                .surfaces
                .iter()
                .all(|d| d.ignore || !d.shape().is_freeform())
    }

    /// どの面も軸から動いていないか（[`System::symmetric`] から面の形の条件を除いたもの）
    pub(crate) fn coaxial(&self) -> bool {
        for d in &self.surfaces {
            if d.ignore {
                continue;
            }
            if d.is_coord_break() && d.cb().iter().any(|&v| v != 0.0) {
                return false;
            }
            if d.before.is_some() || matches!(d.after, After::Tilt(_)) {
                return false;
            }
            // GRIN の公差の項・Gradient 9 の形の傾き、回転対称でない回折の位相
            if d.asymmetric_medium_or_phase() {
                return false;
            }
        }
        !self.units.iter().any(|u| u.moved())
    }

    /// 射出瞳の位置（像面からその局所 z に沿って。OPD の基準）。回転対称なら近軸、そうでなければ
    /// OpticStudio と同じく小さい y 視野の実主光線が軸上主光線と交わる位置（2 視野で外挿）
    pub fn exit_pupil(&self) -> f64 {
        *crate::par::get_or_make(&self.cache.expp, || {
            let mut e = self.paraxial().expp;
            if !self.symmetric_design() {
                // 補助の光線の物体指定が解けなければ射出瞳は求まらない（NaN。OPD は誤りにする）
                let Some(r0) = self.trace_novig(0.0, 0.0, &[0.0], &[0.0]) else {
                    return f64::NAN;
                };
                let (p0, k0) = (r0.rays[0].xyz, r0.rays[0].lmn);
                // GRIN の分布・形を傾けた面（G8B で OpticStudio と OPDC 5e-7 波）と、回転対称でない回折の面も同じ
                let free = self.surfaces.iter().any(|d| {
                    !d.ignore && (d.shape().is_freeform() || d.asymmetric_medium_or_phase())
                });
                let cross_z = |p1: V3, k1: V3| -> f64 {
                    if free {
                        // Zernike・Grid Sag・傾けた GRIN の面を含む系は y-z 面で交わる点（3 次元の最近点だと、
                        // 面の傾きの項で主光線が x にも振れる系でずれる。OpticStudio 26.1 の EXPP と、鏡 1 枚の
                        // Z2 で 3e-12、G3 で 8e-7 一致。OpticStudio との照合）
                        p0[2] + k0[2] * cross_yz_t(p0, k0, p1, k1)
                    } else {
                        // 傾き・偏心の系は 3 次元の最近点（C0・C1 で OpticStudio と一致）
                        closest_on_line(p0, k0, p1, k1)[2]
                    }
                };
                if self.cusp_pupil() {
                    // 頂点の尖った面がある系: OpticStudio と同じく視野 0.01° の実主光線 1 本（外挿しない。外挿すると
                    // 尖りの傾きの分が消える）。その光線の高さが絞りの後のどこかの面で近軸の主光線と逆の符号になれば
                    // （尖りで曲がって軸を横切る）、視野を 1/100 にした光線で求め直す
                    let yc = &self.paraxial().chief.0;
                    let (s, img) = (self.stop(), self.image());
                    let chief = |deg: f64| {
                        self.trace_spec(
                            ObjSpec::Dir(normalize([
                                0.0,
                                crate::quantity::Angle::from_deg(deg).tan(),
                                1.0,
                            ])),
                            &[0.0],
                            &[0.0],
                            self.primary,
                            TraceOpts::new().vig([0.0; 5]).record(),
                        )
                    };
                    let mut r1 = chief(CUSP_FIELD_DEG);
                    let flipped = r1
                        .rec
                        .iter()
                        .any(|q| q.surf > s && q.surf < img && q.xyz[0][1] * yc[q.surf] < 0.0);
                    if flipped {
                        r1 = chief(CUSP_FIELD_DEG / 100.0);
                    }
                    e = cross_z(r1.rays[0].xyz, r1.rays[0].lmn);
                } else {
                    let mut z = [0.0; 2];
                    for (i, h) in [2e-4, 1e-4].iter().enumerate() {
                        let r1 = if self.on_axis_only() {
                            // 視野が軸上だけの系は正規化視野が軸上に潰れる（object_spec）ので、最大視野 10（度・mm）の
                            // 系と同じ小さい値（視野の単位で 2e-3・1e-3）の主光線にする。以前は 2 本とも軸上の主光線に
                            // なり、交点が 0/0 で NaN、OPD の基準が黙って平面に落ちていた。C0 で最大視野を 0.5〜50 に
                            // した外挿は 47.4273〜47.4292（小さいほど丸めで揺れ、5 以上で 47.42734〜47.42754）
                            match self.object_spec_abs(0.0, *h * ON_AXIS_PUPIL_FIELD) {
                                Ok(spec) => self.trace_spec(
                                    spec,
                                    &[0.0],
                                    &[0.0],
                                    self.primary,
                                    TraceOpts::new().vig([0.0; 5]),
                                ),
                                Err(_) => {
                                    z[i] = f64::NAN;
                                    continue;
                                }
                            }
                        } else {
                            match self.trace_novig(0.0, *h, &[0.0], &[0.0]) {
                                Some(t) => t,
                                None => {
                                    z[i] = f64::NAN;
                                    continue;
                                }
                            }
                        };
                        z[i] = cross_z(r1.rays[0].xyz, r1.rays[0].lmn);
                    }
                    e = (4.0 * z[1] - z[0]) / 3.0;
                }
            }
            e
        })
    }

    /// r の 1 次の項（β1、頂点が尖る）がある Odd Asphere の面を含む、無限遠物体・角度の視野の系なら true。
    /// OpticStudio 2026 R1.01 はこの系の瞳を、視野 0.01° の実主光線 1 本と、軸上の視野の +y 側だけの瞳座標 1e-3 の
    /// 光線 1 本で求める（尖りの傾き β1 がそのまま瞳の位置・径に効く。β1 = ±1e-3・1e-5、入射瞳径 10・20、
    /// 最大視野 2・5・10° の自作の系で EXPP・EXPD が 1e-5 mm 一致。OpticStudio との照合）。
    /// 外挿や ±両側の光線で求める極限の値とは違う
    pub(crate) fn cusp_pupil(&self) -> bool {
        self.infinite()
            && self.field_type == FieldType::Angle
            && self.surfaces.iter().any(|d| {
                !d.ignore
                    && matches!(d.nominal(), Shape::OddAsphere { b, .. } if b.first().is_some_and(|&b1| b1 != 0.0))
            })
    }

    /// 瞳の算出用: ケラレ係数を掛けずに主波長で追う（瞳は系の性質で、視野のケラレ係数とは無関係）
    /// 物体指定が解けない（実像高の視野で補助の光線が求まらないなど）なら None
    pub(super) fn trace_novig(&self, hx: f64, hy: f64, px: &[f64], py: &[f64]) -> Option<Trace> {
        let spec = self.object_spec(hx, hy).ok()?;
        let mut t = self.trace_spec(
            spec,
            px,
            py,
            self.primary,
            TraceOpts::new().vig([0.0; 5]).hxy((hx, hy)),
        );
        t.hx_hy = (hx, hy);
        Some(t)
    }

    /// 射出瞳径（OpticStudio の EXPD）
    pub fn exit_pupil_diameter(&self) -> f64 {
        *crate::par::get_or_make(&self.cache.expd, || {
            let e = self.exit_pupil();
            if e.is_nan() {
                return f64::NAN;
            }
            if (self.aiming == Aiming::Off && self.symmetric_design()) || !e.is_finite() {
                self.paraxial().expd
            } else {
                // 頂点の尖った面がある系は OpticStudio と同じく +y 側の瞳座標 1e-3 の光線だけ（[`System::cusp_pupil`]）
                let cusp = self.cusp_pupil();
                let dl = if cusp { 1e-3 } else { 1e-4 };
                let Some(r) = self.trace_novig(0.0, 0.0, &[0.0, 0.0, 0.0], &[0.0, dl, -dl]) else {
                    return f64::NAN;
                };
                let p: Vec<V3> = r.rays.iter().map(|x| x.xyz).collect();
                let k: Vec<V3> = r.rays.iter().map(|x| x.lmn).collect();
                let c = k[0];
                let cc = add(p[0], scale(c, (e - p[0][2]) / c[2]));
                let q: Vec<V3> = (0..3)
                    .map(|i| add(p[i], scale(k[i], dot(sub(cc, p[i]), c) / dot(k[i], c))))
                    .collect();
                if cusp {
                    2.0 * norm(sub(q[1], q[0])) / dl
                } else {
                    norm(sub(q[1], q[2])) / dl
                }
            }
        })
    }

    /// 理想レンズ j の近軸の物体距離（局所 z、進行方向に。無限大は平行光）
    pub fn lens_conjugate(&self, j: usize) -> f64 {
        self.cache.conj.get_or_init(|| {
            let (ym, um) = &self.paraxial().marginal;
            (0..self.surfaces.len())
                .map(|j| {
                    let prev = (0..j)
                        .rev()
                        .find(|&i| !self.surfaces[i].ignore)
                        .unwrap_or(0);
                    let u_in = um[prev];
                    if u_in.abs() > 1e-15 * ym[j].abs().max(1.0) {
                        -ym[j] / u_in
                    } else {
                        f64::INFINITY
                    }
                })
                .collect()
        })[j]
    }

    // ---------------------------------------------------------------------------------- 視野
}
