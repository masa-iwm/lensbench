//! 系を玉（レンズ）・鏡・座標ブレーク・その他の面と、空気間隔に分ける（zmx の玉モード）。
//!
//! - 玉: 空気から入り、空気へ出るまでの面の連なり（貼り合わせも 1 玉。中に鏡があれば裏面鏡などの 1 玉）。
//!   最後の面の後の厚さは玉に含めず、続く空気間隔にする。
//! - 鏡: 前後とも空気の鏡面。
//! - 座標ブレーク、空気中のその他の面（ダミー面、理想レンズ、Jones 面など）は 1 面ずつ。
//! - 物体面と像面は分けない。物体面の厚さは系に残す。
//!
//! [`assemble`] は分けた並びを面の列に戻す。並び替え・反転・差し替えをした並びでもよい。
//! 組み直した系はピックアップ（[`crate::pickup::Pickup`]）・玉・群（[`crate::units`]）を引き継がない（玉は作り直す）。

use crate::action::Action;
use crate::error::Result;
use crate::invalid;
use crate::surface::{Aperture, Surface};
use crate::system::{Section, System};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Lens,
    Mirror,
    CoordBreak,
    /// 空気中の、上のどれでもない面
    Surface,
    /// 空気間隔（直前の要素の最後の面の厚さ）
    Air,
}

#[derive(Debug, Clone)]
pub struct Element {
    pub kind: Kind,
    /// 元の系での面番号（組み直した並びでは参考）
    pub from: usize,
    /// 面（玉なら最後の面の厚さは 0）。空気間隔は空
    pub surfaces: Vec<Surface>,
    /// 面の後の媒質の屈折率（面ごと・波長ごと、[`split`] で分けた系の値）。系から分けていない玉は空
    /// （[`Element::efl`] は 1 とみなす）
    pub n: Vec<Vec<f64>>,
    /// 系の波長 [µm]（`n` の波長の並び）。空なら [`Element::abcd`] は Binary 2 の位相の屈折力と GRIN の媒質の
    /// 屈折力を入れない
    pub um: Vec<f64>,
    /// 空気間隔の厚さ [mm]
    pub t: f64,
    /// 反転してあるか
    pub reversed: bool,
}

impl Element {
    pub fn air(t: f64) -> Element {
        Element {
            kind: Kind::Air,
            from: 0,
            surfaces: Vec::new(),
            n: Vec::new(),
            um: Vec::new(),
            t,
            reversed: false,
        }
    }

    /// 玉の材料の名前（面の後の媒質、最後の空気を除く）
    pub fn materials(&self) -> Vec<String> {
        let n = self.surfaces.len();
        self.surfaces[..n.saturating_sub(1)]
            .iter()
            .map(|s| s.mat.name())
            .collect()
    }

    /// 玉の中心厚の合計 [mm]
    pub fn length(&self) -> f64 {
        self.surfaces.iter().map(|s| s.t).sum()
    }

    /// 前後を空気とした玉だけの近軸の焦点距離（波長 w）。無限大なら inf、鏡を含む玉は NaN
    pub fn efl(&self, w: usize) -> f64 {
        self.efl_in(w, Section::Y)
    }

    /// XZ 面の焦点距離（[`Self::efl`] は YZ 面。2 つの断面で同じなら None）
    pub fn efl_x(&self, w: usize) -> Option<f64> {
        let x = self.efl_in(w, Section::X);
        crate::report::differ(1.0 / x, 1.0 / self.efl(w))
            .then_some(x)
            .filter(|v| !v.is_nan())
    }

    fn efl_in(&self, w: usize, sec: Section) -> f64 {
        let Some(m) = self.abcd_in(w, sec) else {
            return f64::NAN;
        };
        if m[1][0] == 0.0 {
            f64::INFINITY
        } else {
            -1.0 / m[1][0]
        }
    }

    /// 前後を空気とした玉の、前面の頂点から後面の頂点までの近軸の行列（波長 w、[y; n u] に掛ける）。鏡を含む玉は None
    pub fn abcd(&self, w: usize) -> Option<[[f64; 2]; 2]> {
        self.abcd_in(w, Section::Y)
    }

    fn abcd_in(&self, w: usize, sec: Section) -> Option<[[f64; 2]; 2]> {
        let xs = sec == Section::X;
        if self.surfaces.iter().any(|s| s.is_mirror()) {
            return None;
        }
        // [y; n u] の行列
        let mut m = [[1.0, 0.0], [0.0, 1.0]];
        let mut n0 = 1.0;
        let last = self.surfaces.len() - 1;
        for (i, s) in self.surfaces.iter().enumerate() {
            let curv = || match xs {
                true => s.shape().paraxial_curv_x(),
                false => s.shape().paraxial_curv(),
            };
            let n1 = if i == last {
                1.0
            } else {
                self.n.get(i).and_then(|v| v.get(w)).copied().unwrap_or(1.0)
            };
            let p = match s.action() {
                _ if s.is_coord_break() => 0.0,
                Action::Paraxial { f, .. } => 1.0 / f,
                Action::User(u) => u.map_or(0.0, |u| u.instance().paraxial_power()),
                // Fresnel は屈折の面、ほかは形の近軸の曲率（系の近軸の追跡と同じ）
                Action::Fresnel(b) => {
                    let bend = match xs {
                        true => b.paraxial_curv_x(),
                        false => b.paraxial_curv(),
                    };
                    (n1 - n0) * bend.unwrap_or_else(curv)
                }
                _ => (n1 - n0) * curv(),
            };
            // 面の位相の 2 次の項（系の近軸の追跡と同じ）: n′u′ に (λ/2π) ∂Φ/∂y を足す
            let dphi = s.diffraction().zip(self.um.get(w)).map_or(0.0, |(d, um)| {
                um * 1e-3 / (2.0 * std::f64::consts::PI) * d.paraxial(s.semi, xs)
            });
            let p = p - dphi;
            m = mul(&[[1.0, 0.0], [-p, 1.0]], &m);
            // GRIN の媒質の中は分布の近軸の受け渡し（系の近軸の追跡と同じ。入口の屈折率は頂点の値）。
            // 受け渡しは (y, u) について線形なので、基底の 2 本から [y; n u] の行列を作る
            let lam = self.um.get(w).copied();
            match (s.grin(), lam) {
                (Some(g), Some(lam)) if i < last => {
                    let a = g.paraxial(lam, 1.0, 0.0, 0.0, s.t, 1.0)?;
                    let b = g.paraxial(lam, 0.0, 1.0, 0.0, s.t, 1.0)?;
                    let ne = a.2;
                    m = mul(&[[a.0, b.0 / n1], [ne * a.1, ne * b.1 / n1]], &m);
                    n0 = ne;
                }
                _ => {
                    if i < last {
                        m = mul(&[[1.0, s.t / n1], [0.0, 1.0]], &m);
                    }
                    n0 = n1;
                }
            }
        }
        Some(m)
    }
}

fn mul(a: &[[f64; 2]; 2], b: &[[f64; 2]; 2]) -> [[f64; 2]; 2] {
    [
        [
            a[0][0] * b[0][0] + a[0][1] * b[1][0],
            a[0][0] * b[0][1] + a[0][1] * b[1][1],
        ],
        [
            a[1][0] * b[0][0] + a[1][1] * b[1][0],
            a[1][0] * b[0][1] + a[1][1] * b[1][1],
        ],
    ]
}

fn is_air_mat(m: &crate::surface::Material) -> bool {
    m.is_air()
}

/// 面 j の後の媒質が空気か（鏡・座標ブレーク・無視する面は前の媒質を引き継ぐ）
pub fn air_after(s: &System) -> Vec<bool> {
    let mut out = Vec::with_capacity(s.surfaces.len());
    let mut prev = true;
    for (j, d) in s.surfaces.iter().enumerate() {
        let a = if j == 0 {
            is_air_mat(&d.mat)
        } else if d.is_mirror() || d.is_coord_break() || d.ignore {
            prev
        } else {
            is_air_mat(&d.mat)
        };
        out.push(a);
        prev = a;
    }
    out
}

/// 面 1 から像面の手前までを要素に分ける
pub fn split(s: &System) -> Result<Vec<Element>> {
    let air = air_after(s);
    if !air[0] {
        invalid!("a system whose object space is not air is not split into lenses");
    }
    if !air[s.image() - 1] {
        invalid!("a system whose image space is not air is not split into lenses");
    }
    Ok(split_any(s))
}

/// [`split`] の、物体空間・像空間が空気でない系も分ける版（.zmx をまるごと取り込む zmx ブロック用）。物体空間の媒質は
/// 要素の外（物体面）で、最初の要素はその媒質から入る。像空間が空気でなければ、最後の要素は像面の手前の面までで、
/// その面の媒質（ガラスなど）と厚さを持ったまま像面へ出る
pub fn split_any(s: &System) -> Vec<Element> {
    let air = air_after(s);
    let ima = s.image();
    let sf = &s.surfaces;
    let mut out = Vec::new();
    let mut j = 1;
    while j < ima {
        let d = &sf[j];
        let (kind, k) = if !air[j] {
            // 空気へ出る面まで
            let mut k = j;
            while !air[k] && k + 1 < ima {
                k += 1;
            }
            (Kind::Lens, k)
        } else if d.is_coord_break() {
            (Kind::CoordBreak, j)
        } else if d.is_mirror() {
            (Kind::Mirror, j)
        } else {
            (Kind::Surface, j)
        };
        let mut v: Vec<Surface> = sf[j..=k].to_vec();
        let gap = v.last().expect("non-empty element").t;
        v.last_mut().expect("non-empty element").t = 0.0;
        out.push(Element {
            kind,
            from: j,
            surfaces: v,
            n: (j..=k).map(|i| s.n(i).to_vec()).collect(),
            um: s.wavelengths.clone(),
            t: 0.0,
            reversed: false,
        });
        if gap != 0.0 {
            out.push(Element::air(gap));
        }
        j = k + 1;
    }
    out
}

/// 面を前後反転できるか（[`Surface::flip_z`] と [`Surface::mirror_x`] で形を y 軸のまわりに 180° 回せる種類: 理想レンズ・
/// GRIN・Jones・座標ブレーク・利用者定義の面のほか全部）。薄い位相の板の遅れは光の向きによらないので、
/// 回折の面の位相は x の向きだけ裏返す（Binary 2・回折格子はそのまま）。理想レンズは前後の媒質で屈折力が変わるので、玉の中にあれば反転しない（空気中の面の並びの
/// 復路では使える）
pub fn reversible(s: &Surface) -> bool {
    use crate::surface::SurfType as T;
    matches!(
        s.typ(),
        T::Standard
            | T::EvenAsph
            | T::OddAsph
            | T::Toroidal
            | T::Fresnel
            | T::Binary1
            | T::Binary2
            | T::Grating
            | T::ZernikeStd
            | T::ZernikeFringe
            | T::GridSag
            | T::CylFresnel
            | T::TiltSurf
            | T::Irregular
            | T::Gradium
            | T::Gradient9
            | T::Gradient5
            | T::UserShape
            | T::BiconicXy
    )
}

/// 玉を前後反転する（y 軸のまわりに 180° 回した向き: 形は [`Surface::flip_z`] と [`Surface::mirror_x`]、開口の
/// x の偏心の符号が反転）
pub fn reverse(e: &Element) -> Result<Element> {
    reverse_with(e, true)
}

/// 同じ玉を鏡の後の座標（z を逆に向けた座標、厚さが負）で、光が戻る順に書く（復路）: 面の順を逆にし、形は
/// [`Surface::flip_z`] だけ（x はそのまま、開口も動かさない）。鏡の後に面を足すときの裏返しと合わせて、往路と同じ形になる。
/// z 軸まわりの回転だけの座標ブレークは逆の回転に、Jones 面の行列は転置にする（相反性: 同じ x・y の基底で逆向きに
/// 通る行列は転置）。面の前の偏心・傾き（後ろで戻すもの）はそのまま
pub fn reverse_folded(e: &Element) -> Result<Element> {
    reverse_with(e, false)
}

fn reverse_with(e: &Element, mirror: bool) -> Result<Element> {
    if e.kind != Kind::Lens {
        invalid!("only a lens can be reversed");
    }
    // 復路では z 軸まわりの回転だけの座標ブレークを通せる
    let z_rotation = |s: &Surface| s.is_coord_break() && s.cb()[..4].iter().all(|&x| x == 0.0);
    if e.surfaces
        .iter()
        .any(|s| s.is_mirror() || (s.is_coord_break() && (mirror || !z_rotation(s))))
    {
        notimpl_rev()?;
    }
    // 復路では、面の前の偏心・傾き（後ろで戻す）の面を通せる。面の座標は往路と同じなので、偏心・傾きはそのまま
    let wrapped =
        |s: &Surface| s.before.is_some() && matches!(s.after, crate::surface::After::Reverse);
    if e.surfaces.iter().any(|s| {
        (s.before.is_some() || !matches!(s.after, crate::surface::After::None))
            && (mirror || !wrapped(s))
    }) {
        invalid!("a lens with surface tilts or decenters is not reversed");
    }
    let n = e.surfaces.len();
    let mut v = Vec::with_capacity(n);
    let mut nv = Vec::with_capacity(n);
    for i in 0..n {
        let mut s = e.surfaces[n - 1 - i].clone();
        if matches!(s.action(), Action::Jones(_)) && mirror {
            invalid!("a lens with a Jones surface is not reversed");
        }
        if let Some((cb, _)) = s.cb_mut() {
            cb[4] = -cb[4];
        }
        if let Some(j) = s.jones_mut() {
            j.swap(2, 4);
            j.swap(3, 5);
        }
        // 利用者定義の面はモデルが裏返しに対応すれば反転できる（対応しなければ flip_z・mirror_x の誤り）
        let passes = matches!(
            s.typ(),
            crate::surface::SurfType::CoordBrk | crate::surface::SurfType::Jones
        ) && !mirror;
        if !reversible(&s) && s.typ() != crate::surface::SurfType::User && !passes {
            invalid!("a lens with a paraxial surface is not reversed");
        }
        if s.bire.is_some() {
            invalid!("a lens with a birefringent plate is not reversed");
        }
        s.flip_z()?;
        if mirror {
            s.mirror_x()?;
            // 格子は映したので、元の .DAT とは違う
            if let Some(f) = s.grid_file_mut() {
                f.clear();
            }
        }
        if mirror {
            s.ap = match s.ap {
                Aperture::Circular {
                    min,
                    max,
                    dx,
                    dy,
                    hdx,
                    hdy,
                } => Aperture::Circular {
                    min,
                    max,
                    dx: -dx,
                    dy,
                    hdx: -hdx,
                    hdy,
                },
                Aperture::Rect { hx, hy, dx, dy } => Aperture::Rect {
                    hx,
                    hy,
                    dx: -dx,
                    dy,
                },
                Aperture::Ellipse { hx, hy, dx, dy } => Aperture::Ellipse {
                    hx,
                    hy,
                    dx: -dx,
                    dy,
                },
                Aperture::Obsc { min, max, dx, dy } => Aperture::Obsc {
                    min,
                    max,
                    dx: -dx,
                    dy,
                },
                // x を反転すると腕の向き θ は π − θ になる。偶数本なら同じ並び、奇数本は最初の腕が −x になり表せない
                Aperture::Spider {
                    width,
                    arms,
                    dx,
                    dy,
                } => {
                    if arms % 2 == 1 {
                        invalid!(
                        "a lens with a spider aperture of an odd number of arms is not reversed"
                    );
                    }
                    Aperture::Spider {
                        width,
                        arms,
                        dx: -dx,
                        dy,
                    }
                }
                a => a,
            };
        }
        // 面の後の媒質と厚さは、反転前の 1 つ前の面の後のもの。屈折率分布も媒質なので、1 つ前の面から移す
        move_grin(&mut s, e, n, i, mirror)?;
        // 座標ブレーク（媒質なし）は媒質を持たないまま、ほかの面は座標ブレークを飛ばした前の面の媒質
        let inherit = s.mat == crate::material::Material::Inherit;
        let medium = (0..n - 1 - i)
            .rev()
            .find(|&k| e.surfaces[k].mat != crate::material::Material::Inherit)
            .unwrap_or(n - 1);
        s.t = if i + 1 < n {
            e.surfaces[n - 2 - i].t
        } else {
            0.0
        };
        // 屈折率・分散のずれ（dn・disp・dnd・dvd）は媒質のものなので、媒質と一緒に移す
        if !inherit {
            let q = &e.surfaces[medium];
            s.mat = q.mat.clone();
            (s.dn, s.disp, s.dnd, s.dvd) = (q.dn, q.disp, q.dnd, q.dvd);
        }
        // GRIN の媒質は頂点の屈折率（分布の原点を移したので、元の面の値と違う）
        match (s.grin(), e.n.get(medium)) {
            (Some(g), Some(nm)) if e.um.len() == nm.len() => {
                nv.push(
                    e.um.iter()
                        .zip(nm)
                        .map(|(&l, &n)| g.vertex_index(l).unwrap_or(n))
                        .collect(),
                );
            }
            (_, nm) => nv.extend(nm.cloned()),
        }
        v.push(s);
    }
    Ok(Element {
        surfaces: v,
        n: nv,
        reversed: !e.reversed,
        ..e.clone()
    })
}

/// 反転した玉の i 番目の面 s（元の n − 1 − i 番目、裏返し済み）に、後ろの媒質の屈折率分布を移す。媒質は元の
/// 1 つ前の面 q の後ろにあったもの: q の局所座標で裏返し、q の厚さだけずらして s の局所座標に置く。形の傾き
/// （Gradient 9 の tan）は面の形なので s のものを残す
fn move_grin(s: &mut Surface, e: &Element, n: usize, i: usize, mirror: bool) -> Result<()> {
    use crate::grin::GrinKind;
    use crate::surface::SurfType as T;
    let unresolved = |q: &Surface| {
        matches!(q.typ(), T::Gradium | T::Gradient9 | T::Gradient5) && q.grin().is_none()
    };
    let medium = if i + 1 < n {
        let q = &e.surfaces[n - 2 - i];
        if unresolved(q) {
            invalid!("a lens with a GRIN surface without a profile is not reversed");
        }
        q.grin().map(|g| {
            let mut g = g.clone();
            g.flip_z();
            if mirror {
                g.mirror_x();
            }
            match &mut g.kind {
                // 分布は z′ + Δz で決まる: q の局所座標 z は s の局所座標 z − t
                GrinKind::Gradium { dz, .. } => *dz -= q.t,
                GrinKind::Grad5 { coef, .. } => coef.shift(-q.t),
                GrinKind::Grad9 { .. } => {}
            }
            g
        })
    } else {
        let last = &e.surfaces[n - 1];
        if last.grin().is_some() || unresolved(last) {
            invalid!("a lens with a GRIN medium after its last surface is not reversed");
        }
        None
    };
    if unresolved(s) {
        invalid!("a lens with a GRIN surface without a profile is not reversed");
    }
    // 面の形の傾き（裏返し済み）。Tilted は平面なので、曲率・コーニックは形に効かない
    let (tan, plane) = match (s.typ(), s.grin().map(|g| &g.kind)) {
        (T::TiltSurf, _) => ([s.asph()[0], s.asph()[1]], true),
        (_, Some(GrinKind::Grad9 { tan, .. })) => (*tan, false),
        _ => ([0.0; 2], false),
    };
    let tilted = tan != [0.0; 2];
    match medium {
        Some(mut g) => {
            if !matches!(
                s.typ(),
                T::Standard | T::Gradium | T::Gradient9 | T::Gradient5 | T::TiltSurf
            ) {
                invalid!(
                    "a lens whose GRIN medium ends at a surface other than a standard or tilted one is not reversed"
                );
            }
            match &mut g.kind {
                GrinKind::Grad9 { tan: t, .. } => *t = tan,
                GrinKind::Gradium { .. } | GrinKind::Grad5 { .. } if tilted => {
                    invalid!("a lens whose Gradium or Gradient 5 medium ends at a tilted surface is not reversed")
                }
                GrinKind::Gradium { .. } | GrinKind::Grad5 { .. } => {}
            }
            if plane {
                s.c = 0.0;
                s.k = 0.0;
            }
            s.set_type(g.surf_type());
            *s.grin_mut().expect("GRIN surface") = Some(std::sync::Arc::new(g));
        }
        None if s.grin().is_some() => {
            if let Some(g) = s.grin_mut() {
                *g = None;
            }
            if !tilted {
                s.set_type(T::Standard);
            } else if s.c == 0.0 {
                // 傾けた平面は Tilted で書ける
                s.set_type(T::TiltSurf);
                s.set_asph(tan.to_vec());
            } else {
                invalid!(
                    "a lens with a tilted curved Gradient 9 surface after a homogeneous medium is not reversed"
                );
            }
        }
        None => {}
    }
    Ok(())
}

fn notimpl_rev() -> Result<()> {
    crate::notimpl!("reversing a lens with a mirror or coordinate break")
}

/// 要素の並びを面の列に戻した系（物体面・像面と系のデータは base のもの）
pub fn assemble(base: &System, els: &[Element]) -> Result<System> {
    let mut sf: Vec<Surface> = vec![base.surfaces[0].clone()];
    for e in els {
        match e.kind {
            Kind::Air => {
                let last = sf.last_mut().expect("non-empty element");
                last.t += e.t;
            }
            _ => sf.extend(e.surfaces.iter().cloned()),
        }
    }
    sf.push(base.surfaces[base.image()].clone());
    let mut s = base.clone();
    s.rx_mut().surfaces = sf;
    // 面の番号が変わるので、ピックアップ・厚さのソルブは引き継がない（値はそのまま）
    s.rx_mut().place_returns = Default::default();
    s.rx_mut().pickups.clear();
    s.rx_mut().solves.clear();
    s.rx_mut().units.clear();
    if !s.surfaces.iter().any(|d| d.stop) {
        invalid!("the rebuilt system has no stop");
    }
    s.changed()?;
    s.rx_mut().units = s.lens_units();
    Ok(s)
}
