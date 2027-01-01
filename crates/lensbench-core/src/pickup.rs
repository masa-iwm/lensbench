//! ピックアップ（.zmx の曲率・厚さ・円錐係数・パラメータなどのピックアップ）: 量の種類、面の値の出し入れ、解決。

use crate::error::Result;
// ピックアップする量はパラメータと同じ量の型（ピックアップに使えるのは Kind::is_pick）
use crate::form::{asph_parm_base, asph_parm_last};
use crate::param::{Kind, Param};
use crate::surface::{After, SurfType, Surface, Tilt};
use crate::system::System;
use crate::units::UnitKind;
use crate::{invalid, notimpl};

impl Kind {
    /// .zmx のピックアップの列のコード（0 = 同じ列、1 = 半径、2 = 厚さ、3 = 円錐、4 = 半直径、5 + k = パラメータ k。
    /// OpticStudio 2026 R1.01 で実測）から、元の量。先と同じ列なら None
    pub fn from_column(code: i64, dst: Kind) -> Option<Option<Kind>> {
        let k = match code {
            0 => return Some(None),
            1 => Kind::Radius,
            2 => Kind::Thick,
            3 => Kind::Conic,
            4 => Kind::Semi,
            c if (5..=5 + 255).contains(&c) => Kind::Parm((c - 5) as u8),
            _ => return None,
        };
        let same = k == dst || (k == Kind::Radius && dst == Kind::Curv);
        Some(if same { None } else { Some(k) })
    }

    /// .zmx のピックアップの列のコード（[`Kind::from_column`] の逆）。列にならない量は None
    pub fn column(self) -> Option<i64> {
        Some(match self {
            Kind::Curv | Kind::Radius => 1,
            Kind::Thick => 2,
            Kind::Conic => 3,
            Kind::Semi => 4,
            Kind::Parm(k) => 5 + k as i64,
            _ => return None,
        })
    }
}

/// ピックアップ: 面 dst の量 what = scale × 面 src の量 from（None なら what）+ offset。
///
/// 曲率は OpticStudio と同じく特別で（2026 R1.01 で実測）、同じ列（曲率・半径）からなら c = scale × c元、
/// 別の列の値 v からなら元の値を半径とみなして c = scale / v（オフセットなし）。ほかの量が半径の列から取るときは
/// 半径の値 R を使う（v = scale × R + offset）
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
pub struct Pickup {
    /// 値を決める面の番号
    pub dst: usize,
    /// 元の面の番号
    pub src: usize,
    /// 決める量
    pub what: Kind,
    /// 倍率
    pub scale: f64,
    /// 足す値
    pub offset: f64,
    /// 元の量（別の列からのピックアップ）。None は what と同じ
    #[serde(default)]
    pub from: Option<Kind>,
}

impl Pickup {
    /// 同じ量どうしのピックアップ
    pub fn new(dst: usize, src: usize, what: Kind, scale: f64, offset: f64) -> Pickup {
        Pickup {
            dst,
            src,
            what,
            scale,
            offset,
            from: None,
        }
    }

    /// 元の量
    pub fn source(&self) -> Kind {
        self.from.unwrap_or(self.what)
    }

    /// 元の面 a から求めた、先の量の値（元の面にその量がなければ None）
    pub fn value(&self, a: &Surface) -> Option<f64> {
        self.value_from(a, pick_get(a, self.source())?)
    }

    /// 元の面 a の元の量が v のときの、先の量の値
    fn value_from(&self, a: &Surface, v: f64) -> Option<f64> {
        let from = self.source();
        if self.what == Kind::Curv && !matches!(from, Kind::Curv | Kind::Radius) {
            return Some(if v == 0.0 || !v.is_finite() {
                0.0
            } else {
                self.scale / v
            });
        }
        if self.what == Kind::Curv && from == Kind::Radius {
            return Some(self.scale * a.c);
        }
        Some(self.scale * v + self.offset)
    }

    /// 元の量（[`pick_kind`] の言い方: 半径は曲率）が x のとき、d(先の量)/dx
    fn slope(&self, a: &Surface) -> f64 {
        let from = self.source();
        if self.what == Kind::Curv && !matches!(from, Kind::Curv | Kind::Radius) {
            let v = pick_get(a, from).unwrap_or(0.0);
            return if v == 0.0 { 0.0 } else { -self.scale / (v * v) };
        }
        if from == Kind::Radius && self.what != Kind::Curv {
            // R = 1/c: dR/dc = −1/c²
            return if a.c == 0.0 {
                0.0
            } else {
                -self.scale / (a.c * a.c)
            };
        }
        self.scale
    }

    /// 系 s の元の面から求めた、先の量の値。機械半径は元の面の表示の値（[`System::mech_radius`]、自動の値も。
    /// OpticStudio 2026 R1.01 で、機械半径のピックアップは元の面の表示の値 × 倍率）。先が元と同じ玉にあるときは、先の面の
    /// 固定した値（このピックアップで決まる値）を元の玉の半径に数えない（数えると倍率 1 で元を下げても追従せず、倍率が 1 を
    /// 超えると収まらない）
    pub fn value_in(&self, s: &System) -> Option<f64> {
        if self.source() == Kind::MechSemi {
            return (self.src < s.surfaces.len() && self.dst < s.surfaces.len())
                .then(|| self.scale * s.mech_radius_but(self.src, Some(self.dst)) + self.offset);
        }
        let a = s.surfaces.get(self.src)?;
        self.value_from(a, s.pick_value(self.src, self.source())?)
    }

    /// 系 s でこのピックアップの関係がいまの値で成り立っているか（相対 1e-12。面がないか量がなければ false）
    pub fn holds(&self, s: &System) -> bool {
        match (self.value_in(s), s.pick_value(self.dst, self.what)) {
            (Some(v), Some(y)) => v == y || (v - y).abs() <= 1e-12 * (1.0 + v.abs().max(y.abs())),
            _ => false,
        }
    }
}

/// 量 what を書くと、面 d の x の向きの断面が y と分かれるか（バイコーニックの PARM 1・2。同じ値でも、ピックアップの
/// 先は断面を持つ。y だけが後で動いても x は元の面に従い、微分も x のパラメータで表せる）
fn splits_x(d: &Surface, what: Kind) -> bool {
    d.typ() == SurfType::BiconicXy && d.x_section().is_none() && matches!(what, Kind::Parm(1 | 2))
}

/// パラメータ Kind::Asph（a2・a4…）を持てる面か（偶数次非球面・Binary 1・2 と自由曲面）
#[doc(hidden)]
pub fn takes_asph(d: &Surface) -> bool {
    matches!(
        d.typ(),
        SurfType::EvenAsph | SurfType::Binary1 | SurfType::Binary2
    ) || (d.typ() != SurfType::BiconicXy && d.shape().is_freeform())
}

/// 面タイプのパラメータ i（.zmx の PARM の番号）の値。この面タイプで値を持たない番号は None（[`Surface::parm`]）
pub fn surf_parm(d: &Surface, i: u8) -> Option<f64> {
    d.parm(i)
}

#[doc(hidden)]
pub fn pick_get(d: &Surface, what: Kind) -> Option<f64> {
    match what {
        Kind::Curv => Some(d.c),
        Kind::Thick => Some(d.t),
        Kind::Conic => Some(d.k),
        Kind::Parm(i) => surf_parm(d, i),
        Kind::Dn => Some(d.dn),
        Kind::Disp => Some(d.disp),
        // 平面の半径は 1e10（OpticStudio が平面を R = 1e10 として扱うのに合わせる）。曲率への写しは半径を通らず
        // 曲率から（[`Pickup::value`]）なので平面は平面のまま。これが効くのは半径を別の列（厚さなど）へ写す
        // ときだけで、∞ にすると先の値が無限大になる。面の値の表示（[`System::surface_fields`] の r）は ∞、
        // パラメータ r（[`System::get_param`]）は書くときと同じく 0 が平面
        Kind::Radius => Some(if d.c == 0.0 { 1e10 } else { 1.0 / d.c }),
        Kind::Semi => Some(d.semi),
        // 機械半径は固定の値（自動なら None）。元の面の値は玉の半径（[`Pickup::value_in`]）
        Kind::MechSemi => d.mech_semi,
        // 膜は名前を写すだけ（[`System::pick_names`]）。数の値は無いので一定の 0
        Kind::Coating => Some(0.0),
        Kind::Before(i) => Some(d.before.map(|t| t.d[i as usize]).unwrap_or(0.0)),
        // Zernike の項の係数（Zernike の項を持つ面だけ。往復でたどる同じ面のつなぎに使う。.zmx には書かない）
        Kind::Zern(n) => d.zern().map(|z| {
            z.coef
                .get((n as usize).wrapping_sub(1))
                .copied()
                .unwrap_or(0.0)
        }),
        Kind::Phase(_) => d.phase_param(what),
        Kind::Xy(k) => (d.xy()).map(|p| p.coef().get(k as usize).copied().unwrap_or(0.0)),
        // 面の誤差の値（往復でたどる同じ面のつなぎに使う）
        Kind::ErrSize => d.figure_error.as_ref()?.size().map(|s| s.value),
        Kind::ErrScale => (d.figure_error.as_ref())
            .filter(|e| e.size().is_none())
            .map(|e| e.scale()),
        Kind::ErrAngle => d.figure_error.as_ref().map(|e| e.angle()),
        Kind::ErrTerm(n) => (d.figure_error.as_ref())
            .filter(|e| e.added().is_some())
            .map(|e| e.added_term(n as usize)),
        Kind::After(i) => match d.after {
            After::Tilt(t) => Some(t.d[i as usize]),
            // 面の後の変換がない = 値が 0
            After::None => Some(0.0),
            After::Reverse => None,
        },
        // ピックアップの量でない種類
        _ => None,
    }
}

#[doc(hidden)]
pub fn pick_set(d: &mut Surface, what: Kind, v: f64) -> bool {
    match what {
        Kind::Curv => d.c = v,
        Kind::Thick => d.t = v,
        Kind::Conic => d.k = v,
        Kind::Parm(i) => return d.set_parm(i, v),
        Kind::Zern(n) if n >= 1 => {
            let Some(z) = d.zern_mut().and_then(|z| z.as_mut()) else {
                return false;
            };
            let i = n as usize - 1;
            if z.coef.get(i).copied().unwrap_or(0.0) == v {
                return true;
            }
            let z = std::sync::Arc::make_mut(z);
            if z.coef.len() <= i {
                z.coef.resize(i + 1, 0.0);
            }
            z.coef[i] = v;
            z.rebuild();
        }
        Kind::Xy(k) => {
            let Some(p) = d.xy_mut().and_then(|p| p.as_mut()) else {
                return false;
            };
            if p.coef().get(k as usize).copied().unwrap_or(0.0) != v {
                std::sync::Arc::make_mut(p).set(k as usize, v);
            }
        }
        Kind::Phase(_) => return d.set_phase_param(what, v),
        Kind::ErrSize | Kind::ErrScale | Kind::ErrAngle | Kind::ErrTerm(_) => {
            if pick_get(d, what) == Some(v) {
                return true;
            }
            let Some(e) = &mut d.figure_error else {
                return false;
            };
            let e = std::sync::Arc::make_mut(e);
            return match what {
                Kind::ErrSize => e.set_size(v).is_ok(),
                Kind::ErrScale => e.set_scale(v).is_ok(),
                Kind::ErrTerm(n) => e.set_added_term(n as usize, v).is_ok(),
                _ => {
                    e.set_angle(v);
                    true
                }
            };
        }
        Kind::Dn => d.dn = v,
        Kind::Disp => d.disp = v,
        Kind::Semi => {
            d.semi = v;
            if let crate::surface::Aperture::Floating { semi } = &mut d.ap {
                *semi = v;
            }
        }
        Kind::MechSemi => d.mech_semi = Some(v),
        Kind::After(i) => match &mut d.after {
            After::Tilt(t) => t.d[i as usize] = v,
            // 元の面に前の傾き偏心がない（値 0）。後で元に値が入ったら作る（反転なら順序も逆。前の傾き偏心を
            // パラメータで作ると順序 0 なので、反転は 1）
            After::None if v == 0.0 => {}
            After::None => {
                let mut t = Tilt {
                    d: [0.0; 5],
                    order: 0,
                };
                t.d[i as usize] = v;
                d.after = After::Tilt(t);
            }
            After::Reverse => return false,
        },
        Kind::Before(i) => {
            if d.is_coord_break() {
                return false;
            }
            match &mut d.before {
                Some(t) => t.d[i as usize] = v,
                // 元の値が 0 のうちは作らない（後で元に値が入ったら作る）
                None if v == 0.0 => {}
                // パラメータで値を入れるとき（System::set_params）と同じく、前の傾き偏心を作り、
                // 面の後がなければ「前を戻す」にする（その面だけが動く）
                None => {
                    let mut t = Tilt {
                        d: [0.0; 5],
                        order: 0,
                    };
                    t.d[i as usize] = v;
                    d.before = Some(t);
                    if d.after == After::None {
                        d.after = After::Reverse;
                    }
                }
            }
        }
        Kind::Radius => return false,
        Kind::Coating => {}
        _ => return false,
    }
    true
}

/// パラメータ p が動かす、ピックアップの量（なければ None）
#[doc(hidden)]
pub fn pick_kind(d: &Surface, kind: Kind) -> Option<Kind> {
    match kind {
        Kind::Curv | Kind::Radius => Some(Kind::Curv),
        Kind::Thick => Some(Kind::Thick),
        Kind::Conic => Some(Kind::Conic),
        Kind::Dn => Some(Kind::Dn),
        Kind::Disp => Some(Kind::Disp),
        Kind::Asph(i) if takes_asph(d) => asph_parm_base(d.typ()).map(|b| Kind::Parm(i + b as u8)),
        Kind::Zern(n) if d.zern().is_some() => Some(Kind::Zern(n)),
        // x の向きの断面は OpticStudio の Biconic の PARM 1（半径）・2（円錐係数）
        Kind::CurvX | Kind::RadiusX if d.x_section().is_some() => Some(Kind::Parm(1)),
        Kind::ConicX if d.x_section().is_some() => Some(Kind::Parm(2)),
        Kind::Xy(k) if d.xy().is_some() => Some(Kind::Xy(k)),
        // 溝の密度は回折格子の PARM 1、次数は PARM 2（Binary 1・2 は PARM 0）
        Kind::Lines | Kind::Order | Kind::Phase(_) => {
            d.phase_param(kind)?;
            Some(match kind {
                Kind::Lines => Kind::Parm(1),
                Kind::Order if d.typ() == SurfType::Grating => Kind::Parm(2),
                Kind::Order => Kind::Parm(0),
                k => k,
            })
        }
        Kind::ErrSize | Kind::ErrScale | Kind::ErrAngle | Kind::ErrTerm(_) => Some(kind),
        k if d.is_coord_break() => k.tilt_index().map(|i| Kind::Parm(i as u8 + 1)),
        k => k.tilt_index().map(|i| Kind::Before(i as u8)),
    }
}

/// ピックアップの量を、面 d のパラメータの種類に戻す（Param で表せなければ None）
pub fn kind_of_pick(d: &Surface, what: Kind) -> Option<Kind> {
    match what {
        // 半径はピックアップの元にだけなる（パラメータ r は曲率のピックアップを動かす）
        Kind::Radius => None,
        w @ (Kind::Curv
        | Kind::Thick
        | Kind::Conic
        | Kind::Dn
        | Kind::Disp
        | Kind::Zern(_)
        | Kind::Xy(_)
        | Kind::Phase(_)
        | Kind::ErrSize
        | Kind::ErrScale
        | Kind::ErrAngle
        | Kind::ErrTerm(_)) => Some(w),
        Kind::Before(i) => [Kind::Dx, Kind::Dy, Kind::Tx, Kind::Ty, Kind::Tz]
            .get(i as usize)
            .copied(),
        Kind::Parm(i) => match d.typ() {
            SurfType::BiconicXy if d.x_section().is_some() => match i {
                1 => Some(Kind::RadiusX),
                2 => Some(Kind::ConicX),
                _ => None,
            },
            SurfType::Grating => match i {
                1 => Some(Kind::Lines),
                2 => Some(Kind::Order),
                _ => None,
            },
            SurfType::Binary1 | SurfType::Binary2 if i == 0 => Some(Kind::Order),
            t if takes_asph(d)
                && asph_parm_base(t)
                    .is_some_and(|b| (b..=asph_parm_last(t)).contains(&(i as usize))) =>
            {
                Some(Kind::Asph(i - asph_parm_base(t).unwrap_or(1) as u8))
            }
            SurfType::CoordBrk => [Kind::Dx, Kind::Dy, Kind::Tx, Kind::Ty, Kind::Tz]
                .get((i as usize).wrapping_sub(1))
                .copied(),
            _ => None,
        },
        // ピックアップの量でない種類
        _ => None,
    }
}

impl System {
    /// 面 j のピックアップの量の値。厚さは後ろの間隔（[`crate::system::Prescription::gap_thickness`]）
    pub fn pick_value(&self, j: usize, what: Kind) -> Option<f64> {
        let d = self.surfaces.get(j)?;
        match what {
            Kind::Thick => Some(self.gap_thickness(j)),
            _ => pick_get(d, what),
        }
    }

    /// パラメータ p がピックアップ先ならそのピックアップ
    pub fn pickup_of(&self, p: Param) -> Option<Pickup> {
        let j = p.surface()?;
        let what = pick_kind(self.surfaces.get(j)?, p.kind)?;
        self.pickups
            .iter()
            .find(|q| q.dst == j && q.what == what)
            .copied()
    }

    /// モデルガラスの値を変えた後、材料のピックアップの先へ写す。値を直接変えた面（表の行で先の面だけを変えるなど）はそのまま
    pub(crate) fn pick_model_glass(&mut self, changes: &[(Param, f64)]) -> Result<()> {
        let own: Vec<(usize, crate::material::Material)> = (changes.iter())
            .filter(|(p, _)| p.kind.is_model_glass())
            .map(|(p, _)| (p.index(), self.surfaces[p.index()].mat.clone()))
            .collect();
        if own.is_empty() || !self.pickups.iter().any(|q| q.what == Kind::Dn) {
            return Ok(());
        }
        self.pick_names()?;
        for (j, m) in own {
            self.rx_mut().surfaces[j].mat = m;
        }
        Ok(())
    }

    /// パラメータ p の値が、ソルブかピックアップで決まるか（値を書いても効かない）。群の移動は、前の間隔が決まっていれば
    /// 前の要素から離れない（その間隔の元が同じ移動で動くなら追従する。元も決まっていれば動かない）。後の間隔のソルブは、像面を合わせるふつうの使い方
    pub fn is_held(&self, p: Param) -> bool {
        let solved = |j: usize, k: Kind| {
            (self.solves.iter()).any(|q| q.surf == j && q.kind.param_kind() == k)
        };
        if let (Some(u), Kind::Unit(UnitKind::Shift)) = (p.unit_index(), p.kind) {
            if self.shift_is_rigid(u) {
                return false;
            }
            let spans = &self.units[u].spans;
            let own = |j: usize| spans.iter().any(|s| s[0] == j + 1 || s[1] == j);
            return spans.iter().any(|s| {
                let j = s[0] - 1;
                let gap = self.pickup_of(Param::new(j, Kind::Thick));
                let still = |g: Pickup| {
                    let src = self.pickup_of(Param::new(g.src, Kind::Thick));
                    !own(g.src) || solved(g.src, Kind::Thick) || src.is_some()
                };
                solved(j, Kind::Thick) || gap.is_some_and(still)
            });
        }
        let Some(j) = p.surface() else {
            return false;
        };
        let k = match p.kind {
            Kind::Radius => Kind::Curv,
            // モデルガラスの数は、材料（dn）のピックアップで決まる
            k if k.is_model_glass() => Kind::Dn,
            k => k,
        };
        solved(j, k) || self.pickup_of(Param::new(j, k)).is_some()
    }

    /// 名前のピックアップを写す: 材料（[`Kind::Dn`] のピックアップは元の面の材料・鏡も一緒に追従する。
    /// OpticStudio の材料のピックアップ）と膜（[`Kind::Coating`]）。連なっていてもよい。屈折率は後で材料から作る
    pub(crate) fn pick_names(&mut self) -> Result<()> {
        let ns = self.surfaces.len();
        for _ in 0..=ns {
            let mut changed = false;
            for i in 0..self.pickups.len() {
                let q = self.pickups[i];
                if q.src >= ns || q.dst >= ns {
                    invalid!("no pickup surface (from {}, to {})", q.src, q.dst);
                }
                match q.what {
                    Kind::Dn => {
                        let a = &self.surfaces[q.src];
                        let mat = a.mat.clone();
                        let d = &mut self.rx_mut().surfaces[q.dst];
                        if d.is_coord_break() || (mat.is_mirror() && q.dst == 0) || d.mat == mat {
                            continue;
                        }
                        d.mat = mat;
                        changed = true;
                    }
                    Kind::Coating => {
                        let coat = self.surfaces[q.src].coat.clone();
                        let d = &mut self.rx_mut().surfaces[q.dst];
                        if d.coat != coat {
                            d.coat = coat;
                            changed = true;
                        }
                    }
                    _ => {}
                }
            }
            if !changed {
                return Ok(());
            }
        }
        invalid!("material or coating pickups don't converge (a loop?)")
    }

    /// ピックアップを解決する（元の面が後ろにあっても、連なっていてもよい）。循環して収まらなければエラー
    pub(crate) fn resolve_pickups(&mut self) -> Result<()> {
        let ns = self.surfaces.len();
        for q in &self.pickups {
            if q.src >= ns || q.dst >= ns {
                invalid!("no pickup surface (from {}, to {})", q.src, q.dst);
            }
        }
        for _ in 0..=ns {
            let mut changed = false;
            for i in 0..self.pickups.len() {
                let q = self.pickups[i];
                let Some(v) = q.value_in(self) else {
                    invalid!("surface {} {:?} can't be picked up", q.src, q.source());
                };
                let before = self.pick_value(q.dst, q.what);
                if before != Some(v) && q.what == Kind::Thick {
                    self.rx_mut().set_gap_thickness(q.dst, v);
                    changed = true;
                } else if before != Some(v) || splits_x(&self.surfaces[q.dst], q.what) {
                    let d = &mut self.rx_mut().surfaces[q.dst];
                    let created = matches!(q.what, Kind::After(_)) && d.after == After::None;
                    let made_before = matches!(q.what, Kind::Before(_)) && d.before.is_none();
                    let after_was = d.after;
                    let ok = pick_set(d, q.what, v);
                    // 前の傾き偏心を作ったとき、同じ面の後もピックアップの先なら「前を戻す」にしない（後はそのピックアップで決まる）
                    if made_before
                        && after_was == After::None
                        && self
                            .pickups
                            .iter()
                            .any(|k| k.dst == q.dst && matches!(k.what, Kind::After(_)))
                    {
                        self.rx_mut().surfaces[q.dst].after = After::None;
                    }
                    if created {
                        // 作ったばかりの面の後の変換の順序は元の面の前のもの（反転なら逆）
                        let o = self.surfaces[q.src].before.map(|b| b.order).unwrap_or(0);
                        if let After::Tilt(t) = &mut self.rx_mut().surfaces[q.dst].after {
                            t.order = if q.scale < 0.0 { 1 - o.min(1) } else { o };
                        }
                    }
                    let d = &mut self.rx_mut().surfaces[q.dst];
                    if !ok {
                        invalid!("surface {} {:?} can't take a pickup", q.dst, q.what);
                    }
                    // 書くと丸まる量（トロイダルの回転半径、整数の値）もあるので、書いた後の値で比べる
                    changed |= pick_get(d, q.what) != before;
                }
            }
            if !changed {
                return Ok(());
            }
        }
        invalid!("pickups don't converge (a loop?)")
    }

    /// パラメータ p を動かしたときに一緒に動くパラメータと、その倍率 d(先)/d(p)（p 自身を含む。同じパラメータが
    /// 2 回出たら倍率は和）。
    /// ピックアップ先の量が Param で表せない（トロイダルのパラメータなど）なら未対応
    pub(crate) fn pickup_chain(&self, p: Param) -> Result<Vec<(Param, f64)>> {
        if p.kind.is_unit() && !self.is_rigid_motion(p) {
            // 面のパラメータの組合せ（それぞれのピックアップの先も）
            let mut out = Vec::new();
            for (q, f) in self.unit_linear(p)? {
                for (r, g) in self.pickup_chain(q)? {
                    out.push((r, f * g));
                }
            }
            return Ok(out);
        }
        let mut out = vec![(p, 1.0)];
        if p.kind.is_global()
            || p.kind.is_unit()
            || (self.pickups.is_empty() && self.place_returns.is_empty())
        {
            return Ok(out);
        }
        // 半径を変えたときの曲率の変化 dc/dR = −c²
        let first = match p.kind {
            Kind::Radius => {
                let c = self.surfaces[p.index()].c;
                (Param::new(p.index(), Kind::Curv), -c * c)
            }
            // x の向きの曲率のピックアップは半径を写す（OpticStudio の PARM 1）
            Kind::CurvX => {
                let j = p.index();
                let r = self.get_param(Param::new(j, Kind::RadiusX))?;
                // 平らな所の半径は 0 と書くので、写す先の動きを表せない
                if r == 0.0
                    && (self.pickups.iter()).any(|k| k.src == j && k.source() == Kind::Parm(1))
                {
                    notimpl!(
                        "derivative of a pickup of the X radius of surface {j} while X is flat"
                    );
                }
                (Param::new(p.index(), Kind::RadiusX), -r * r)
            }
            _ => (p, 1.0),
        };
        let mut stack = vec![first];
        let mut depth = 0;
        while let Some((q, f)) = stack.pop() {
            depth += 1;
            if depth > 64 * self.surfaces.len() {
                invalid!("pickups go round in a loop");
            }
            // 偏心・傾けた範囲の中の厚さは、範囲の戻りも動かす（戻りの分はピックアップが見ないので、その先は無い）
            if q.kind == Kind::Thick {
                let ret = self.place_return_slopes(q.index());
                out.extend(ret.into_iter().map(|(r, k)| (r, f * k)));
            }
            // モデルガラスの値は材料のピックアップの先でも同じ値（材料ごと写す）
            if q.kind.is_model_glass() {
                for pk in (self.pickups.iter()).filter(|k| k.src == q.index() && k.what == Kind::Dn)
                {
                    let r = (Param::new(pk.dst, q.kind), f);
                    out.push(r);
                    stack.push(r);
                }
                continue;
            }
            let a = &self.surfaces[q.index()];
            let Some(what) = pick_kind(a, q.kind) else {
                continue;
            };
            // x の断面を別に持たないバイコーニックは、y の値が PARM 1（x の半径）・2（x の円錐係数）の元にもなる
            let x_too = match what {
                _ if a.typ() != SurfType::BiconicXy || a.x_section().is_some() => None,
                Kind::Curv => Some(Kind::Parm(1)),
                Kind::Conic => Some(Kind::Parm(2)),
                _ => None,
            };
            for pk in self.pickups.iter().filter(|k| k.src == q.index()) {
                let from = match pk.source() {
                    Kind::Radius => Kind::Curv,
                    w => w,
                };
                let f = match from {
                    w if w == what => f,
                    Kind::Parm(1) if x_too == Some(from) && a.c == 0.0 => notimpl!(
                        "derivative of a pickup of the X radius of surface {} while X is flat",
                        pk.src
                    ),
                    // 半径の変化 dR/dc = −1/c²
                    Kind::Parm(1) if x_too == Some(from) => -f / (a.c * a.c),
                    w if x_too == Some(w) => f,
                    _ => continue,
                };
                let d = &self.surfaces[pk.dst];
                let Some(kind) = kind_of_pick(d, pk.what) else {
                    let (dst, what) = (pk.dst, pk.what);
                    notimpl!("derivative of surface {dst} {what:?} (a pickup target)");
                };
                // 溝の密度の p1 は 本/µm、パラメータ lines は 本/mm
                let per_parm = |k: Kind| if k == Kind::Lines { 1e-3 } else { 1.0 };
                let slope = pk.slope(&self.surfaces[pk.src]) * per_parm(q.kind) / per_parm(kind);
                let r = (Param::new(pk.dst, kind), f * slope);
                out.push(r);
                stack.push(r);
            }
        }
        Ok(out)
    }
}

/// ピックアップの量の名前: c（曲率）・r（半径）・t（厚さ）・k（円錐係数）・p1〜（面タイプのパラメータ）・
/// dn・disp（材料も一緒に追従）・semi・mech（機械半径）・coating（膜の名前）・before0〜4・after0〜4（傾き偏心の値 dx dy tx ty tz）
pub fn pick_kind_parse(s: &str) -> Result<Kind> {
    match Kind::parse(s) {
        Ok(k) if k.is_pick() => Ok(k),
        _ => {
            let s = s.trim();
            invalid!(
                "pickup quantity {s} (c r t k p1.. x<i>y<j> phx<i>y<j> dn disp semi mech coating before0..4 after0..4)"
            )
        }
    }
}

/// ピックアップの量の名前（[`pick_kind_parse`] の逆、[`Kind::name`]）
pub fn pick_kind_name(k: Kind) -> String {
    k.name()
}
