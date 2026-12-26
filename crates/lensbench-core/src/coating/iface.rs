//! 境界の係数の用意（[`Coatings::prepare`]）と評価（[`Iface`]）

use super::*;

impl Coatings {
    /// 境界 key の波長 wl [µm] での係数を用意する（n1・n2 は前後の屈折率、鏡では n2 は使わない）
    ///
    /// 屈折面での反射（鍵 `膜|入射側|反対側|R`、ゴーストの経路）は鏡と同じ約束（p = s × k を反射の後で反転）の r を返す。
    /// n2 は反対側の媒質の屈折率。膜の向き（基板の側）は透過と同じく、反対側が空気でなければ反対側が基板、空気なら
    /// 入射側が基板。位相は基板の面を面の頂点に置いた値（膜の側から入るときは鏡と同じく exp(2 i k n1 cosθ1 Σ d_j)
    /// を掛け、基板の側から入るときは掛けない）。暗号化された膜は特性行列モデルの M から r を求める（透過の実測表
    /// だけでは求められない）
    pub fn prepare(&self, sys: &System, key: &str, wl: f64, n1: f64, n2: f64) -> Result<Iface> {
        let k = IfaceKey::parse(key);
        let coat = k.coat;
        let reflect = k.is_reflect();
        let to_mirror = k.after == After::Mirror;
        let mirror = to_mirror || reflect;
        let kind = match self.resolve(&k, key) {
            CoatKind::Table => {
                let tab = &self.file.table[coat];
                let angs: Vec<f64> = tab.iter().map(|a| a.0).collect();
                let mut vals: [Vec<f64>; 8] = Default::default();
                for (a, rows) in tab {
                    if rows.is_empty() {
                        invalid!("coating table {coat} has no row for angle {a}");
                    }
                    let xs: Vec<f64> = rows.iter().map(|r| r[0]).collect();
                    for c in 0..8 {
                        let mut ys: Vec<f64> = rows.iter().map(|r| r[c + 1]).collect();
                        if c >= 4 {
                            unwrap_deg(&mut ys);
                        }
                        vals[c].push(interp(wl, &xs, &ys));
                    }
                }
                let step = self.table_normal == TableNormal::OpticStudio;
                if !step && angs[0] == 0.0 {
                    // 段差なし: 0° の行の s を p で置き換えて補間する
                    for c in [0, 2, 4, 6] {
                        vals[c][0] = vals[c + 1][0];
                    }
                }
                // 位相（度）は ±180° の折り返しをほどいてから補間する（+179° と −179° の間を 0° にしない）
                for v in &mut vals[4..] {
                    unwrap_deg(v);
                }
                Kind::Table {
                    name: coat.to_string(),
                    step,
                    xc: angs.iter().map(|a| -a.to_radians().cos()).collect(),
                    angs,
                    vals: Box::new(vals),
                    out: (!mirror && n1 > n2 && n2 > 0.0).then_some(n1 / n2),
                }
            }
            CoatKind::Bare => Kind::Fresnel {
                ns: if to_mirror {
                    MIRROR_N
                } else {
                    C64::new(n2, 0.0)
                },
            },
            CoatKind::Ideal => {
                // I.xx: 透過率 .xx。I.s=Ts,p=Tp: s・p で別の透過率（理想の偏光ビームスプリッター）。
                // 反射（鏡・屈折面での反射）は −√(1 − T)
                let [ts, tp] = ideal_t(coat)?;
                let v = |t: f64| C64::new(if mirror { -(1.0 - t).sqrt() } else { t.sqrt() }, 0.0);
                Kind::Ideal([v(ts), v(tp)])
            }
            CoatKind::Stack => {
                let ls = &self.file.coat[coat];
                let wl_ref = sys.wavelengths[sys.primary];
                let mut layers = Vec::with_capacity(ls.len());
                for l in ls {
                    let n = self.mat_n(sys, &l.mat, wl)?;
                    let d = if l.absolute {
                        l.d
                    } else {
                        l.d * wl_ref / self.mat_n(sys, &l.mat, wl_ref)?.re
                    };
                    layers.push((n, d));
                }
                // OpticStudio の約束（COATING.DAT の膜で、空気・ガラスどうし・両向き・鏡を偏光追跡と照合）:
                // - 層は膜の外側（基板と反対側）から順。透過で後ろの媒質が空気なら、基板は前の媒質（層を逆に通る）
                // - 鏡の基板は最後の層の材料（半無限）。最後の層より上だけが薄膜
                // - 係数に位相 exp(i k Σ d_j (n_o / cos_o − β² / q_j)) が掛かる（n_o・cos_o は膜の外側の媒質、
                //   β = n1 sinθ1、q_j = sqrt(Re(n_j)² − β²)）。鏡では exp(2 i k n1 cosθ1 Σ d_j)
                if to_mirror {
                    let ns = match layers.pop() {
                        Some((n, _)) => n,
                        None => MIRROR_N,
                    };
                    Kind::Stack {
                        layers,
                        ns,
                        n_out: n1,
                        layer_phase: true,
                        front: true,
                    }
                } else if reflect {
                    // 反対側が空気なら基板は入射側（層を逆に、基板の側から入る）
                    let front = !k.after_is_air();
                    if !front {
                        layers.reverse();
                    }
                    Kind::Stack {
                        layers,
                        ns: C64::new(n2, 0.0),
                        n_out: n1,
                        layer_phase: false,
                        front,
                    }
                } else {
                    if k.after_is_air() {
                        layers.reverse();
                    }
                    Kind::Stack {
                        layers,
                        ns: C64::new(n2, 0.0),
                        n_out: if k.after_is_air() { n2 } else { n1 },
                        layer_phase: self.phase == PhaseConvention::OpticStudio,
                        front: false,
                    }
                }
            }
            // モデル（なければ理由を返す）: 暗号化された膜
            CoatKind::Model | CoatKind::Missing => {
                if reflect && !self.models.contains_key(coat) {
                    notimpl!("coating {coat} (interface {key}): reflection coefficients need a characteristic matrix model (a measured table is transmission only)");
                }
                return match self.models.get(coat) {
                    Some(md) => Ok(Iface {
                        kind: prepare_model(
                            coat,
                            md,
                            to_mirror,
                            reflect,
                            k.after_is_air(),
                            wl,
                            n2,
                            self.phase,
                        )?,
                        mirror,
                        n1,
                        wl,
                    }),
                    None => match self.unfetched.get(coat) {
                        Some(why) => notimpl!(
                            "coating {coat} (interface {key}): its model can't be fetched ({why}). Connect to the network, wait a minute and load the system again, or give the surface another coating (for example I.995 for 99.5 % transmission)"
                        ),
                        None => notimpl!(
                        "coating {coat} (interface {key}): not in the coating file, and no measured table or model (an encrypted coating?)"
                        ),
                    },
                };
            }
            CoatKind::User => {
                let path = if to_mirror {
                    crate::usercoating::CoatPath::Mirror
                } else if reflect {
                    crate::usercoating::CoatPath::Reflect
                } else {
                    crate::usercoating::CoatPath::Transmit
                };
                Kind::User {
                    name: coat.to_string(),
                    model: self.user[coat].clone(),
                    path,
                    n2: if to_mirror { f64::NAN } else { n2 },
                    // 膜は空気の側に付いているとみなす（層の並びの膜と同じ）
                    from_substrate: !to_mirror && k.after_is_air(),
                }
            }
            CoatKind::Measured => {
                let m = &self.measured[key];
                let Some(w) = m.wavelengths.iter().position(|&v| (v - wl).abs() <= 1e-9) else {
                    let have = &m.wavelengths;
                    notimpl!("measured coating table {key} has no wavelength {wl} µm (the table has {have:?})");
                };
                // 屈折角の余弦のスプライン（0 付近で角度に偶、全反射の平方根の振舞いもこれに線形）。鏡では入射角の余弦
                let r = if mirror { 1.0 } else { n1 / n2 };
                let mut xs = Vec::new();
                let mut ys: [Vec<f64>; 4] = Default::default();
                for (a, v) in m.angles_deg.iter().zip(&m.data[w]) {
                    if !(v[0].re.is_finite() && v[0].im.is_finite()) {
                        continue;
                    }
                    xs.push(xcos(r, a.to_radians()));
                    ys[0].push(v[0].re);
                    ys[1].push(v[0].im);
                    ys[2].push(v[1].re);
                    ys[3].push(v[1].im);
                }
                let sp = [0, 1, 2, 3].map(|c| Spline::not_a_knot(&xs, &ys[c]));
                let sp = match sp {
                    [Some(a), Some(b), Some(c), Some(d)] => [a, b, c, d],
                    _ => invalid!("measured coating table {key}: too few points to interpolate"),
                };
                Kind::Measured {
                    key: key.to_string(),
                    r,
                    max_deg: *m.angles_deg.last().expect("angles checked when reading"),
                    cmax: m
                        .angles_deg
                        .last()
                        .expect("angles checked when reading")
                        .to_radians()
                        .cos(),
                    sp: Box::new(sp),
                }
            }
        };
        Ok(Iface {
            kind,
            mirror,
            n1,
            wl,
        })
    }
}

/// 実測表の横軸: −cos(屈折角)（増加）
#[doc(hidden)]
pub fn xcos(r: f64, th: f64) -> f64 {
    xcos_s(r, th.sin())
}

/// [`xcos`] を入射角の sin で
pub(in crate::coating) fn xcos_s(r: f64, s0: f64) -> f64 {
    let s = r * s0;
    -(1.0 - s * s).max(0.0).sqrt()
}

/// 理想膜の名前から (s, p) の強度透過率: `I.xx`（s・p 共通、`I.98` は 0.98）、`I.s=Ts,p=Tp`（s・p で別）
pub(crate) fn ideal_t(coat: &str) -> Result<[f64; 2]> {
    let bad = || Error::Invalid(format!("ideal coating {coat} (I.xx or I.s=Ts,p=Tp)"));
    let rest = coat.strip_prefix("I.").ok_or_else(bad)?;
    let v = if rest.contains('=') {
        let (mut ts, mut tp) = (None, None);
        for part in rest.split(',') {
            let (k, x) = part.split_once('=').ok_or_else(bad)?;
            let x: f64 = x.trim().parse().map_err(|_| bad())?;
            match k.trim() {
                "s" => ts = Some(x),
                "p" => tp = Some(x),
                _ => return Err(bad()),
            }
        }
        [ts.ok_or_else(bad)?, tp.ok_or_else(bad)?]
    } else {
        let t: f64 = coat[1..].parse().map_err(|_| bad())?;
        [t, t]
    };
    if v.iter().any(|t| !(0.0..=1.0).contains(t)) {
        return Err(bad());
    }
    Ok(v)
}

#[derive(Debug, Clone)]
#[doc(hidden)]
pub enum Kind {
    Fresnel {
        ns: C64,
    },
    /// 理想膜の (s, p) の係数
    Ideal([C64; 2]),
    Stack {
        layers: Vec<(C64, f64)>,
        ns: C64,
        /// 膜の外側（基板と反対側）の媒質の屈折率（位相の約束に使う）
        n_out: f64,
        /// 透過で層ごとの位相を含める（[`PhaseConvention::OpticStudio`]）
        layer_phase: bool,
        /// 反射で、膜の側から入る（位相 exp(2 i k n1 cosθ1 Σ d_j) を掛ける。基板が頂点にある）
        front: bool,
    },
    Table {
        name: String,
        /// 垂直入射（1 − cosθ < TABLE_NORMAL）だけ s に p を使う（[`TableNormal::OpticStudio`]）
        step: bool,
        angs: Vec<f64>,
        /// −cos(角度)（補間の横軸、増加）
        xc: Vec<f64>,
        /// 量ごと（Rs Rp Ts Tp と位相）の角度に対する値
        vals: Box<[Vec<f64>; 8]>,
        /// 透過で屈折率の高い側から入るとき n1 / n2（表の角度は屈折率の低い側の角度で引く。OpticStudio と同じ）
        out: Option<f64>,
    },
    Measured {
        key: String,
        r: f64,
        max_deg: f64,
        /// cos(max_deg)
        cmax: f64,
        sp: Box<[Spline; 4]>,
    },
    /// モデルの透過: β² の補間（偏光ごとに M̃ の実部・虚部 8 本と ψ）
    Model {
        name: String,
        /// 層ごとの位相（ψ）を含める（[`PhaseConvention::OpticStudio`]）
        layer_phase: bool,
        /// 屈折面での反射 r を返す（M から。ψ は打ち消し合うので使わない）
        reflect: bool,
        reverse: bool,
        n2: f64,
        d: f64,
        bmax: f64,
        b2: (f64, f64),
        sp: Box<BetaInterp>,
    },
    /// 係数を計算で返す利用者の膜
    User {
        name: String,
        model: std::sync::Arc<dyn crate::usercoating::CoatingModel>,
        path: crate::usercoating::CoatPath,
        /// 反対側の媒質の屈折率（鏡は NaN）
        n2: f64,
        from_substrate: bool,
    },
    /// モデルの鏡: 基準の媒質での r（この波長、β² の点ごと、偏光ごと）。β² の有理関数で補間する
    /// （高い β では導波の共鳴で、β 方向にも鋭く変わる）
    ModelMirror {
        name: String,
        n_ref: f64,
        d: f64,
        b2: Vec<f64>,
        r: Box<[Vec<C64>; 2]>,
        /// β² 方向の分岐点（膜の外の媒質で全反射が始まる β²）。補間の点はこれをまたがない
        branch: Option<Box<Branch>>,
        /// 値が決まらない β² の区間（両端を含む）。ここでは notimpl
        band: Option<(f64, f64)>,
    },
}

/// モデルの透過の β² 方向の補間（ある波長で、偏光ごとに M̃ の実部・虚部 8 本と ψ）
#[derive(Debug, Clone)]
#[doc(hidden)]
pub enum BetaInterp {
    /// 従来（[`CoatModel::order`] が 0）: not-a-knot スプライン。ψ は BMAX までの節
    Spline(Box<[[Spline; 9]; 2]>),
    /// 近い p 点の β² の多項式。ψ は BMAX までの npsi 点だけで
    Local {
        b2: Vec<f64>,
        v: [Vec<[f64; 9]>; 2],
        npsi: usize,
        p: usize,
    },
}

impl BetaInterp {
    /// β² = x での偏光ごとの M̃（M00 M10 M01 M11）。psi なら ψ も（BMAX の内側だけで呼ぶ）
    #[doc(hidden)]
    pub(super) fn eval(&self, x: f64, psi: bool) -> [([C64; 4], f64); 2] {
        match self {
            BetaInterp::Spline(sp) => {
                // 18 本のスプラインは同じ β² の節（ψ はその前の部分）なので、区間は 1 回だけ探す
                let i = sp[0][0].locate(x);
                std::array::from_fn(|pol| {
                    let s = &sp[pol];
                    let m = std::array::from_fn(|c| {
                        C64::new(s[2 * c].eval_at(i, x), s[2 * c + 1].eval_at(i, x))
                    });
                    (m, if psi { s[8].eval_at(i, x) } else { 0.0 })
                })
            }
            BetaInterp::Local { b2, v, npsi, p } => {
                let (i, w) = local_weights(b2, b2.len(), *p, x);
                let pw = psi.then(|| local_weights(b2, *npsi, *p, x));
                std::array::from_fn(|pol| {
                    let vv = &v[pol];
                    let sum = |c: usize| -> f64 {
                        w.iter().enumerate().map(|(a, wa)| wa * vv[i + a][c]).sum()
                    };
                    let m = std::array::from_fn(|c| C64::new(sum(2 * c), sum(2 * c + 1)));
                    let ps = pw.as_ref().map_or(0.0, |(i, w)| {
                        w.iter().enumerate().map(|(a, wa)| wa * vv[i + a][8]).sum()
                    });
                    (m, ps)
                })
            }
        }
    }
}

impl CoatModel {
    /// このモデルだけで境界 key（`膜|前|後`、鏡は後が `MIRROR`）の波長 wl [µm] の係数を用意する。
    /// 系も膜ファイルも使わない（モデルと OpticStudio の実測表を比べる道具用）。n1・n2 は前後の屈折率
    pub fn iface(
        &self,
        key: &str,
        wl: f64,
        n1: f64,
        n2: f64,
        phase: PhaseConvention,
    ) -> Result<Iface> {
        let k = IfaceKey::parse(key);
        let to_mirror = k.after == After::Mirror;
        let reflect = k.is_reflect();
        Ok(Iface {
            kind: prepare_model(
                k.coat,
                self,
                to_mirror,
                reflect,
                k.after_is_air(),
                wl,
                n2,
                phase,
            )?,
            mirror: to_mirror || reflect,
            n1,
            wl,
        })
    }
}

/// 膜のモデルを波長 wl で用意する
#[allow(clippy::too_many_arguments)]
#[doc(hidden)]
pub fn prepare_model(
    name: &str,
    md: &CoatModel,
    mirror: bool,
    reflect: bool,
    reverse: bool,
    wl: f64,
    n2: f64,
    phase: PhaseConvention,
) -> Result<Kind> {
    let range = |b: &[f64]| (b[0] * b[0], b[b.len() - 1] * b[b.len() - 1]);
    if mirror {
        let Some(m) = &md.mirror else {
            notimpl!("coating model {name} has no mirror data");
        };
        let Some((s0, e0)) = wave_segment(&m.wavelengths, wl, &md.kinks) else {
            let why = out_of_waves(&m.wavelengths, wl);
            notimpl!("coating model {name} (mirror): wavelength {wl} µm {why}");
        };
        // 波数の昇順に並べた点で補間する（波長は昇順なので逆順）
        let xs: Vec<f64> = (s0..e0).rev().map(|i| 1.0 / m.wavelengths[i]).collect();
        let b2: Vec<f64> = m.betas.iter().map(|b| b * b).collect();
        let brb = m.branches(&b2);
        let brs: Vec<Option<f64>> = brb.iter().map(|v| v.map(|v| v.xb)).collect();
        // 分岐点の位置は波長の滑らかな関数（基板の屈折率の 2 乗）なので、近い 4 点の 1/λ の 3 次式で補間する
        // （区間のどの波長にもあるときだけ使う）
        let branch = if brs[s0..e0].iter().all(Option::is_some) {
            let bx: Vec<f64> = (s0..e0).rev().map(|i| brs[i].unwrap_or(0.0)).collect();
            // どの波長でも同じ（分散のない媒質。格子の点に寄せたときなど）なら、補間の丸めで動かさない
            if bx.iter().all(|&v| v == bx[0]) {
                Some(bx[0])
            } else {
                let n = xs.len().min(4);
                let i = xs
                    .partition_point(|&x| x < 1.0 / wl)
                    .saturating_sub(n / 2)
                    .min(xs.len() - n);
                let q = 1.0 / wl;
                Some(
                    (i..i + n)
                        .map(|a| {
                            let w: f64 = (i..i + n)
                                .filter(|&c| c != a)
                                .map(|c| (q - xs[c]) / (xs[a] - xs[c]))
                                .product();
                            w * bx[a]
                        })
                        .sum::<f64>(),
                )
            }
        } else {
            None
        };
        let branch = branch.map(|xb| Box::new(Branch::new(&b2, xb)));
        // 補間に使いそうな波長（近い RATIONAL_N 点と、その両側に 2 点ずつ）で分岐点が点 j の β² の両側にあるなら、
        // β² を固定すると波長の補間が分岐点をまたぐ。その点は、各波長の表を分岐点からの β² の差 u = β² − xb で
        // 揃えてから波長で補間する。ほかの点は β² を固定して補間する（測った点で値が厳密に合う）
        // rational_at が選ぶ波長の点（端では内側へ寄せる）と、その両側 2 点
        let (w0, w1) = {
            let n = xs.len();
            let m = RATIONAL_N.min(n - n % 2).max(n.min(4));
            let st = xs
                .partition_point(|&x| x < 1.0 / wl)
                .saturating_sub(m / 2)
                .min(n - m);
            // xs の k 番目は波長の e0 − 1 − k 番目
            (
                (e0 - (st + m)).saturating_sub(2).max(s0),
                (e0 - st + 2).min(e0),
            )
        };
        // 分岐点が測った点の間にある波長では、そのそば（全反射の手前の最後の点 k − 1 から、全反射の 2 点目 k + 1 まで）は
        // r が急に変わるのに測った点が足りず、値が r のわずかな違いで大きく変わり、OpticStudio とも合わない
        // （細かく測った OpticStudio の値と 2.6e-2 違った。この範囲を外すと 8e-6 以下）。
        // 補間に使う波長のその範囲を合わせた区間では notimpl にする（測った点の上にある分岐点は除く）
        let band = if let Some(bb) = &branch {
            // この波長の分岐点（補間した位置）のまわりも。測った点の上に分岐点のある波長だけで補間すると、
            // 間の波長の分岐点は測った点の間にあり、そのそばで同じように値が決まらない（2.05 側の鏡で 7e-3）
            let kq = b2.partition_point(|&x| x < bb.xb).clamp(1, b2.len() - 1);
            let own = (b2[kq] - bb.xb > MIRROR_BRANCH_SNAP * (b2[kq] - b2[kq - 1]))
                .then(|| (b2[kq - 1], b2[(kq + 1).min(b2.len() - 1)]));
            (w0..w1)
                .filter_map(|w| brb[w].filter(|v| !v.on_grid))
                .map(|v| (b2[v.k - 1], b2[(v.k + 1).min(b2.len() - 1)]))
                .chain(own)
                .reduce(|a, c| (a.0.min(c.0), a.1.max(c.1)))
        } else {
            partial_branch_band(&b2, &m.r[w0..w1], &brb[w0..w1])
        };
        let near = |j: usize| {
            branch.is_some() && {
                let above = |w: usize| brs[w].is_some_and(|xb| xb > b2[j]);
                let a = above(w0);
                (w0..w1).any(|w| above(w) != a)
            }
        };
        let side: Vec<Option<Branch>> = (s0..e0)
            .map(|i| {
                brs[i]
                    .filter(|_| branch.is_some())
                    .map(|xb| Branch::new(&b2, xb))
            })
            .collect();
        let mut r: [Vec<C64>; 2] = [Vec::new(), Vec::new()];
        for (pol, rp) in r.iter_mut().enumerate() {
            *rp = (0..m.betas.len())
                .map(|j| {
                    if near(j) {
                        let u = b2[j] - branch.as_ref().map_or(0.0, |bb| bb.xb);
                        rational_at(&xs, 0, xs.len(), 1.0 / wl, &|k| {
                            let w = e0 - 1 - k;
                            let bk = side[w - s0].as_ref().expect("分岐点");
                            bk.eval(bk.xb + u, &|jj| m.r[w][jj][pol])
                        })
                    } else {
                        rational_at(&xs, 0, xs.len(), 1.0 / wl, &|k| m.r[e0 - 1 - k][j][pol])
                    }
                })
                .collect();
        }
        return Ok(Kind::ModelMirror {
            name: name.to_string(),
            n_ref: m.n_ref,
            d: m.d,
            b2,
            r: Box::new(r),
            branch,
            band,
        });
    }
    if !md.has_transmit() {
        notimpl!("coating model {name} has no transmission data");
    }
    let p = if md.order == 0 { 4 } else { md.order };
    let Some((i, w)) = wave_weights(&md.wavelengths, wl, &md.kinks, p) else {
        let why = out_of_waves(&md.wavelengths, wl);
        notimpl!("coating model {name}: wavelength {wl} µm {why}");
    };
    let b2: Vec<f64> = md.betas.iter().map(|b| b * b).collect();
    // ψ は BMAX までの点だけで（その先は層の屈折率で発散する）
    let npsi = md.betas.partition_point(|&b| b <= md.bmax + 1e-12);
    if npsi < 4 {
        invalid!("coating model {name}: too few β points up to BMAX (4 or more)");
    }
    // 波長で補間した、β の点ごと・偏光ごとの 9 つの値（M̃ の実部・虚部と ψ）
    let vals: [Vec<[f64; 9]>; 2] = std::array::from_fn(|pol| {
        (0..md.betas.len())
            .map(|j| {
                std::array::from_fn(|c| {
                    w.iter()
                        .enumerate()
                        .map(|(a, wa)| {
                            let k = i + a;
                            wa * if c == 8 {
                                md.psi[k][j][pol]
                            } else {
                                let z = md.m[k][j][pol][c / 2];
                                if c % 2 == 0 {
                                    z.re
                                } else {
                                    z.im
                                }
                            }
                        })
                        .sum()
                })
            })
            .collect()
    });
    let sp = if md.order == 0 {
        let mut sp: Vec<[Spline; 9]> = Vec::new();
        for v in &vals {
            let mut s: Vec<Spline> = Vec::new();
            for c in 0..9 {
                let m = if c == 8 { npsi } else { b2.len() };
                let ys: Vec<f64> = v[..m].iter().map(|x| x[c]).collect();
                s.push(beta_spline(name, &b2[..m], &ys)?);
            }
            sp.push(s.try_into().expect("9 splines"));
        }
        BetaInterp::Spline(Box::new(sp.try_into().expect("2 sides")))
    } else {
        BetaInterp::Local {
            b2,
            v: vals,
            npsi,
            p: md.order,
        }
    };
    Ok(Kind::Model {
        name: name.to_string(),
        layer_phase: phase == PhaseConvention::OpticStudio,
        reflect,
        reverse,
        n2,
        d: md.d,
        bmax: md.bmax,
        b2: range(&md.betas),
        sp: Box::new(sp),
    })
}

/// ある波長で用意した境界の係数
#[derive(Debug, Clone)]
pub struct Iface {
    pub kind: Kind,
    pub mirror: bool,
    pub n1: f64,
    pub wl: f64,
}

impl Iface {
    /// 入射角の cos（0〜1）での (s, p)。屈折率が実数の境界（膜なし）は角度を経由せず実数で計算する
    /// （偏光追跡の面ごとの処理で、acos・複素数の計算を省く）。ほかは [`Self::eval`] と同じ
    pub fn eval_cos(&self, c0: f64) -> Result<[C64; 2]> {
        if let Kind::Fresnel { ns } = &self.kind {
            if ns.im == 0.0 && self.n1 > 0.0 {
                let (n0, ns) = (self.n1, ns.re);
                let s0 = ((1.0 - c0) * (1.0 + c0)).max(0.0).sqrt();
                let q = n0 * s0 / ns;
                let cc = 1.0 - q * q;
                if cc >= 0.0 && c0 > 0.0 {
                    let cs = cc.sqrt();
                    // s: η = n cosθ、p: η = n / cosθ（stack と同じ約束、パワー規格化）
                    let rt = |e0: f64, es: f64| {
                        let r = (e0 - es) / (e0 + es);
                        let t = 2.0 * e0 / (e0 + es) * (es / e0).sqrt();
                        (r, t)
                    };
                    let (rs, ts) = rt(n0 * c0, ns * cs);
                    let (rp, tp) = rt(n0 / c0, ns / cs);
                    return Ok(if self.mirror {
                        [C64::new(rs, 0.0), C64::new(rp, 0.0)]
                    } else {
                        [C64::new(ts, 0.0), C64::new(tp, 0.0)]
                    });
                }
            }
        }
        let c0 = c0.clamp(0.0, 1.0);
        self.eval_sc(((1.0 - c0) * (1.0 + c0)).sqrt(), c0)
    }

    /// 複屈折材の板の境界で、板の側の屈折率を `n` に置き換えた [`Self::eval_cos`]（異常光の成分の係数）。
    /// `entering` = true は板へ入る面（後ろの媒質が板）、false は板から出る面（前の媒質が板）。
    /// 屈折率で決まる係数（膜なし・膜ファイルの層）だけ置き換え、理想膜・実測表・表・モデル・鏡は [`Self::eval_cos`] と同じ
    pub fn eval_cos_crystal(&self, c0: f64, entering: bool, n: f64) -> Result<[C64; 2]> {
        if entering {
            self.eval_cos_media(c0, None, Some(n))
        } else {
            self.eval_cos_media(c0, Some(n), None)
        }
    }

    /// 前の媒質の屈折率を `n1`、後ろの媒質の屈折率を `n2` に置き換えた [`Self::eval_cos`]（None は置き換えない）。
    /// 複屈折材の板の境界と、板どうしの貼り合わせの境界（前の板の o・e → 次の板の o・e）に使う。
    /// 置き換えるのは [`Self::eval_cos_crystal`] と同じく屈折率で決まる係数だけ
    pub fn eval_cos_media(&self, c0: f64, n1: Option<f64>, n2: Option<f64>) -> Result<[C64; 2]> {
        if self.mirror {
            return self.eval_cos(c0);
        }
        match &self.kind {
            Kind::Fresnel { ns } => {
                // 膜なしの境界はヒープを持たないので、置き換えた境界を作って同じ計算に通す
                let f = Iface {
                    kind: Kind::Fresnel {
                        ns: n2.map_or(*ns, |n| C64::new(n, 0.0)),
                    },
                    mirror: false,
                    n1: n1.unwrap_or(self.n1),
                    wl: self.wl,
                };
                f.eval_cos(c0)
            }
            Kind::Stack {
                layers,
                ns,
                n_out,
                layer_phase,
                front,
            } => {
                // n_out（位相の約束の外側の媒質）が板なら、それも置き換える（判定は置き換える前の値で）
                let (out_is_2, out_is_1) = (ns.im == 0.0 && *n_out == ns.re, *n_out == self.n1);
                let mut m = StackMedia {
                    n1: self.n1,
                    ns: *ns,
                    n_out: *n_out,
                };
                if let Some(n) = n2 {
                    if out_is_2 {
                        m.n_out = n;
                    }
                    m.ns = C64::new(n, 0.0);
                }
                if let Some(n) = n1 {
                    if out_is_1 {
                        m.n_out = n;
                    }
                    m.n1 = n;
                }
                // eval_cos と同じ cos の丸め
                let c0 = c0.clamp(0.0, 1.0);
                let s0 = ((1.0 - c0) * (1.0 + c0)).sqrt();
                stack_coef(m, layers, *layer_phase, *front, false, self.wl, s0, c0)
            }
            _ => self.eval_cos(c0),
        }
    }

    /// 膜の解析（OpticStudio の Coating の解析）の約束の係数 [r_s, r_p, t_s, t_p]: 薄膜の特性行列の r =
    /// (η₀B − C)/(η₀B + C)・t = 2η₀/(η₀B + C)（パワー規格化）をそのまま。位相の基準は膜の外側（入射側）の面で、
    /// 偏光追跡の係数（[`Self::eval`]）が掛ける位相（鏡・反射の exp(2 i k n₁ cosθ Σd)、透過の層の位相の項）は掛けない。
    /// 鏡は最後の層（膜なしは OpticStudio の金属）を基板とした透過も返す。理想膜は透過の位相 0、反射は入射側の
    /// 屈折率が反対側 n2 より低ければ π（OpticStudio の IDEAL の約束）。
    /// 層の分からない膜（TABLE・実測表・モデル・利用者の膜）は None（偏光追跡の係数を使う）
    pub fn film(&self, theta: f64, n2: f64) -> Option<[C64; 4]> {
        let (s0, c0) = theta.sin_cos();
        match &self.kind {
            Kind::Fresnel { ns } => {
                let (rs, rp, ts, tp) = stack_sc(self.n1, &[], *ns, self.wl, s0, c0);
                Some([rs, rp, ts, tp])
            }
            Kind::Stack { layers, ns, .. } => {
                let (rs, rp, ts, tp) = stack_sc(self.n1, layers, *ns, self.wl, s0, c0);
                Some([rs, rp, ts, tp])
            }
            Kind::Ideal(v) => {
                // 透過の Iface は √T、鏡・反射の Iface は −√(1 − T) を持つ
                let (t, r) = if self.mirror {
                    (
                        v.map(|z| (1.0 - z.norm_sqr()).max(0.0).sqrt()),
                        v.map(|z| z.norm()),
                    )
                } else {
                    (
                        v.map(|z| z.norm()),
                        v.map(|z| (1.0 - z.norm_sqr()).max(0.0).sqrt()),
                    )
                };
                let sign = if self.mirror || self.n1 < n2 {
                    -1.0
                } else {
                    1.0
                };
                Some([
                    C64::new(sign * r[0], 0.0),
                    C64::new(sign * r[1], 0.0),
                    C64::new(t[0], 0.0),
                    C64::new(t[1], 0.0),
                ])
            }
            _ => None,
        }
    }

    /// 屈折面の反射の振幅 (s, p) を OpticStudio の偏光の追跡の表（Polarization Ray Trace の Ray Amplitude Reflection）の
    /// 約束で: 膜の層の反射に、位相の基準を膜の外側（空気の側）の面に置く位相 exp(2 i k n_out cosθ_out Σd) をかける
    /// （外側から入る光は鏡の膜と同じ。基板の側から入る光も外側の媒質の角度で）。膜なしの境界は Fresnel の r、層の
    /// 分からない膜・鏡の境界は None
    pub fn ray_reflect(&self, c0: f64) -> Option<[C64; 2]> {
        if self.mirror {
            return None;
        }
        let c0 = c0.clamp(0.0, 1.0);
        let s0 = ((1.0 - c0) * (1.0 + c0)).sqrt();
        match &self.kind {
            Kind::Fresnel { ns } => {
                let (rs, rp, _, _) = stack_sc(self.n1, &[], *ns, self.wl, s0, c0);
                Some([rs, rp])
            }
            Kind::Stack {
                layers, ns, n_out, ..
            } => {
                let (rs, rp, _, _) = stack_sc(self.n1, layers, *ns, self.wl, s0, c0);
                let b = self.n1 * s0;
                let co = (1.0 - (b / n_out) * (b / n_out)).max(0.0).sqrt();
                let d: f64 = layers.iter().map(|l| l.1).sum();
                let ph =
                    C64::new(0.0, 2.0 * std::f64::consts::TAU / self.wl * n_out * co * d).exp();
                Some([rs * ph, rp * ph])
            }
            _ => None,
        }
    }

    /// 入射角 theta [rad] での (s, p): 透過、鏡では反射
    pub fn eval(&self, theta: f64) -> Result<[C64; 2]> {
        let (s0, c0) = theta.sin_cos();
        self.eval_sc(s0, c0)
    }

    /// 入射角の sin・cos での (s, p)（角度を経由しない）
    fn eval_sc(&self, s0: f64, c0: f64) -> Result<[C64; 2]> {
        let mirror = self.mirror;
        Ok(match &self.kind {
            Kind::Ideal(v) => *v,
            Kind::Fresnel { ns } => {
                let (rs, rp, ts, tp) = stack_sc(self.n1, &[], *ns, self.wl, s0, c0);
                if mirror {
                    [rs, rp]
                } else {
                    [ts, tp]
                }
            }
            Kind::Stack {
                layers,
                ns,
                n_out,
                layer_phase,
                front,
            } => {
                let m = StackMedia {
                    n1: self.n1,
                    ns: *ns,
                    n_out: *n_out,
                };
                stack_coef(m, layers, *layer_phase, *front, mirror, self.wl, s0, c0)?
            }
            Kind::Table {
                name,
                step,
                angs,
                xc,
                vals,
                out,
            } => {
                // 屈折率の高い側から入る透過（ガラス → 空気など）は、出る側（低い側）の屈折角で表を引く
                // （OpticStudio と同じ。tests/filter_os の裏面の膜で照合）
                let c0 = match out {
                    Some(r) => {
                        let so = r * s0;
                        ((1.0 - so) * (1.0 + so)).max(0.0).sqrt()
                    }
                    None => c0,
                };
                // 角度ではなく cosθ について線形（OpticStudio と同じ。偏光追跡で照合）
                let x = -c0;
                // 範囲の検査: 横軸 −cosθ が表の範囲の中なら角度も中（外れそうなときだけ角度にして調べる）
                if !(x >= xc[0] && x <= xc[xc.len() - 1]) {
                    let deg = c0.clamp(-1.0, 1.0).acos().to_degrees();
                    let (lo, hi) = (angs[0], *angs.last().expect("angles checked when reading"));
                    if deg.is_finite() && (deg > hi + 1e-9 || deg < lo - 1e-9) {
                        let what = if out.is_some() {
                            "exit refraction angle"
                        } else {
                            "incidence angle"
                        };
                        notimpl!("coating table {name}: {what} {deg:.4} deg is outside the table range {lo} to {hi}");
                    }
                }
                let v = |k: usize| interp(x, xc, &vals[k]);
                let (a, b) = if mirror { (0, 4) } else { (2, 6) };
                let p = C64::from_polar(v(a + 1).sqrt(), v(b + 1).to_radians());
                // 垂直入射では s・p の区別がないので p の値を使う。OpticStudio と同じく、ごく小さい角度
                // （1 − cosθ < TABLE_NORMAL）だけを垂直入射とみなす（その外は表の s に段差で戻る）
                if *step && 1.0 - c0 < TABLE_NORMAL {
                    return Ok([p, p]);
                }
                [C64::from_polar(v(a).sqrt(), v(b).to_radians()), p]
            }
            Kind::User {
                name,
                model,
                path,
                n2,
                from_substrate,
            } => {
                use crate::usercoating::{CoatInput, CoatPath};
                let x = CoatInput::new(self.wl, self.n1, *n2, c0, *path, *from_substrate);
                let c = model.coefs(&x).map_err(|e| match e {
                    Error::Invalid(m) => Error::Invalid(format!("coating {name}: {m}")),
                    Error::NotImplemented(m) => {
                        Error::NotImplemented(format!("coating {name}: {m}"))
                    }
                    e => e,
                })?;
                match path {
                    CoatPath::Transmit => [c.ts, c.tp],
                    _ => [c.rs, c.rp],
                }
            }
            Kind::Measured {
                key,
                r,
                max_deg,
                cmax,
                sp,
            } => {
                // 範囲の検査: cosθ が表の最大角の cos より十分大きければ範囲内（境目の近くだけ角度にして調べる）
                if !(c0 > cmax + 1e-12) {
                    let deg = c0.clamp(-1.0, 1.0).acos().to_degrees();
                    if deg.is_finite() && deg > max_deg + 1e-12_f64.to_degrees() {
                        notimpl!(
                            "coating {key}: incidence angle {deg:.4} deg is outside the measured table range (0 to {max_deg} deg)"
                        );
                    }
                }
                let x = xcos_s(*r, s0);
                // 4 本のスプラインは同じ節なので、区間は 1 回だけ探す
                let i = sp[0].locate(x);
                [
                    C64::new(sp[0].eval_at(i, x), sp[1].eval_at(i, x)),
                    C64::new(sp[2].eval_at(i, x), sp[3].eval_at(i, x)),
                ]
            }
            Kind::Model {
                name,
                layer_phase,
                reflect,
                reverse,
                n2,
                d,
                bmax,
                b2,
                sp,
            } => {
                let b = self.n1 * s0;
                let x = b * b;
                if *reflect {
                    if x < b2.0 - 1e-12 || x > b2.1 + 1e-12 {
                        let top = b2.1.sqrt();
                        notimpl!("coating model {name} (reflection): β = {b:.4} is outside the model range (β ≤ {top:.4})");
                    }
                    let k = 2.0 * PI / self.wl;
                    let ph = if *reverse {
                        C64::new(1.0, 0.0)
                    } else {
                        C64::new(0.0, 2.0 * k * self.n1 * c0 * d).exp()
                    };
                    let mut out = [C64::new(0.0, 0.0); 2];
                    let mv = sp.eval(x, false);
                    for (pol, o) in out.iter_mut().enumerate() {
                        let m = mv[pol].0;
                        let (m00, m10, m01, m11) = if *reverse {
                            (m[3], m[1], m[2], m[0])
                        } else {
                            (m[0], m[1], m[2], m[3])
                        };
                        let e1 = admittance(self.n1, b, pol);
                        let e2 = admittance_ev(*n2, b, pol);
                        let (bb, cc) = (m00 + m01 * e2, m10 + m11 * e2);
                        *o = (e1 * bb - cc) / (e1 * bb + cc) * ph;
                    }
                    return Ok(out);
                }
                if (*layer_phase && b > bmax + 1e-12) || x < b2.0 - 1e-12 || x > b2.1 + 1e-12 {
                    let top = b2.1.sqrt();
                    notimpl!("coating model {name}: β = {b:.4} is outside the model range (β ≤ {top:.4}, BMAX {bmax})");
                }
                if n2 * n2 <= x {
                    // 後ろの媒質で全反射（光線の追跡ではその前に止まる）
                    return Ok([C64::new(0.0, 0.0); 2]);
                }
                let n_out = if *reverse { *n2 } else { self.n1 };
                let co = (1.0 - x / (n_out * n_out)).max(0.0).sqrt();
                if co == 0.0 {
                    notimpl!("coating transmission: total reflection in the outer medium n = {n_out} (β = {b})");
                }
                let k = 2.0 * PI / self.wl;
                let ph = C64::new(0.0, k * d * n_out / co).exp();
                let mut out = [C64::new(0.0, 0.0); 2];
                let mv = sp.eval(x, *layer_phase);
                for (pol, o) in out.iter_mut().enumerate() {
                    let g = if *layer_phase {
                        C64::new(0.0, k * mv[pol].1).exp()
                    } else {
                        C64::new(1.0, 0.0)
                    };
                    let m: [C64; 4] = std::array::from_fn(|c| g * mv[pol].0[c]);
                    let (m00, m10, m01, m11) = if *reverse {
                        (m[3], m[1], m[2], m[0])
                    } else {
                        (m[0], m[1], m[2], m[3])
                    };
                    let e1 = admittance(self.n1, b, pol);
                    let e2 = admittance(*n2, b, pol);
                    let tp = e1 * 2.0 / (e1 * m00 + m10 + e1 * e2 * m01 + e2 * m11);
                    *o = tp * (e2 / e1).sqrt() * ph;
                }
                out
            }
            Kind::ModelMirror {
                name,
                n_ref,
                d,
                b2,
                r: rr,
                branch,
                band,
            } => {
                let b = self.n1 * s0;
                let x = b * b;
                let (lo, hi) = (b2[0], b2[b2.len() - 1]);
                if x < lo - 1e-12 || x > hi + 1e-12 {
                    let top = hi.sqrt();
                    notimpl!("coating model {name} (mirror): β = {b:.4} is outside the model range (β ≤ {top:.4})");
                }
                if let Some((a, c)) = band {
                    if *a <= x && x <= *c {
                        let (lo, hi) = (a.sqrt(), c.sqrt());
                        notimpl!("coating model {name} (mirror): β = {b:.5} is near where the outer medium turns to total reflection (β {lo:.5} to {hi:.5}); too few measured points to set the value");
                    }
                }
                let k = 2.0 * PI / self.wl;
                let ph = C64::new(0.0, 2.0 * k * self.n1 * c0 * d).exp();
                let mut out = [C64::new(0.0, 0.0); 2];
                for (pol, o) in out.iter_mut().enumerate() {
                    let r = match branch.as_deref() {
                        Some(bb) => bb.eval(x, &|j| rr[pol][j]),
                        None => rational_at(b2, 0, b2.len(), x, &|j| rr[pol][j]),
                    };
                    let one = C64::new(1.0, 0.0);
                    let y = admittance(*n_ref, b, pol) * (one - r) / (one + r);
                    let e0 = admittance(self.n1, b, pol);
                    *o = (e0 - y) / (e0 + y) * ph;
                }
                out
            }
        })
    }
}

/// 補間に使う波長の一部にだけ鏡の分岐点（[`mirror_branch`]）があり、ほかの波長では一番大きい β まで全反射にならない
/// （分岐点が測った β の範囲より上にある。層の屈折率が波長で変わり、範囲の上端を横切る）とき、notimpl にする β² の範囲。
/// 分岐点のある波長の、全反射の手前の最後の点から上端まで。そこでは波長の補間が分岐点をまたぎ、両側を揃える
/// 分岐点の位置もそろわないので値が決まらない（OpticStudio とガラス側の鏡で 3e-2 違った）
fn partial_branch_band(
    b2: &[f64],
    r: &[Vec<[C64; 2]>],
    brb: &[Option<MirrorBranch>],
) -> Option<(f64, f64)> {
    let n = b2.len();
    let dev = |rw: &Vec<[C64; 2]>, j: usize| {
        rw[j]
            .iter()
            .map(|v| (v.norm() - 1.0).abs())
            .fold(0.0, f64::max)
    };
    // 波長ごとの分岐点の手前の点。見つかった分岐点か、上端に近すぎて mirror_branch が見ない分岐点（上端の点まで
    // |r| = 1 が続き、その手前で |r| が 1 からはっきり離れている）か、上端のすぐ上の分岐点。上端でも |r| が 1 から離れている
    // （分岐点が範囲のずっと上）は None、
    // 全部 |r| = 1 に近い（分岐点の無い鏡）はこの帯を作らない
    let mut lo: Option<f64> = None;
    for (rw, b) in r.iter().zip(brb) {
        let edge = match b {
            Some(v) => Some(v.k - 1),
            None => {
                let kt = (0..n)
                    .rev()
                    .find(|&j| !(dev(rw, j) < MIRROR_TIR_TOL))
                    .map_or(0, |j| j + 1);
                if kt == n {
                    let lossy = rw[n.saturating_sub(6)..]
                        .iter()
                        .flatten()
                        .any(|v| (v.norm() - 1.0).abs() >= MIRROR_BRANCH_MIN_DEV);
                    if !lossy {
                        return None;
                    }
                    // 分岐点が上端のすぐ上（2 刻み以内）にあるか。分岐点の手前では 1 − |r| が sqrt(xb − β²) で 0 に向かうので、
                    // 上端の 2 点の (1 − |r|)² を β² で直線に外挿して 0 になる所を分岐点とみる。上端の点のすぐ外の sqrt の曲がりで、
                    // 最後の刻みの補間が 2e-3 ずれた
                    let (h, d1, d2) = (b2[n - 1] - b2[n - 2], dev(rw, n - 1), dev(rw, n - 2));
                    let slope = (d1 * d1 - d2 * d2) / h;
                    (d1 < d2 && slope < 0.0 && -d1 * d1 / slope < 2.0 * h).then_some(n - 1)
                    // 8 は分岐点として扱うのに要る両側 4 点に余裕を見たもの。それより長い全反射の続きは分岐点として見つかる
                } else if kt >= 1 && n - kt < 8 && dev(rw, kt - 1) >= MIRROR_BRANCH_MIN_DEV {
                    Some(kt - 1)
                } else {
                    return None;
                }
            }
        };
        if let Some(e) = edge {
            // その 2 点下から。分岐点に揃えずに補間するので、すぐ下でも分岐点の sqrt の曲がりで 1e-4 ほどずれる
            let e = e.saturating_sub(2);
            lo = Some(lo.map_or(b2[e], |l: f64| l.min(b2[e])));
        }
    }
    lo.map(|l| (l, b2[n - 1]))
}
