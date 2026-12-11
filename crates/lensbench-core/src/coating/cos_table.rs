//! 膜の層の並びの境界の係数の、入射角の余弦に対する表（偏光追跡の光線ごとの評価用）
//!
//! 層の特性行列は層の数だけ複素の行列を掛けるので、多層膜を全部の面に付けた系の偏光追跡が層の数に比例して
//! 重くなる。境界（層・両側の媒質・波長）ごとに、薄膜の係数（透過の t か反射の r、s・p）と、透過の位相の約束の
//! 層の項 Σ d_j Re(β² / q_j) を cos θ の区分 5 次式の表にして、光線では表を引く。位相の残り（膜の外側の媒質の
//! 項・鏡の位相）は光線ごとにそのまま計算する（[`stack_coef`] と同じ式）。
//!
//! 表は cos θ の [0, 1] を [`NB`] 個の区間に分け、光線が初めて来た区間だけ作る（偏光追跡の光線はふつう一部の
//! 角度にしか来ない）。区間の中は、どの区分でも 5 次式の値が節の間の 3 点で正確な値と [`TOL`] 以内で合うまで
//! 等分の数を倍にする。
//! [`MAX_DEPTH`] まで割っても合わない所（全反射の境の平方根の振舞いなど）と、値が有限でない所は正確に計算する。
//! 膜の設計・合わせ込み（coat-design・coat-fit）と膜の解析は表を使わない（[`Iface`] の正確な計算のまま）。

use super::*;
use std::sync::{Arc, Mutex, OnceLock};

/// cos θ の [0, 1] の区間の数
const NB: usize = 64;
/// 多項式と正確な値の差の許容（係数の実部・虚部と位相の層の項 [µm] の絶対値）
const TOL: f64 = 1e-12;
/// 区間を割る深さの上限（幅 1 / (NB · 2^MAX_DEPTH) ≈ 1.5e-5）
const MAX_DEPTH: u32 = 10;

/// 区間 1 つの表: 区間を 2^depth 等分した区分ごとの、値（係数 s・p の実部・虚部、位相の層の項）の 5 次式の係数
/// （区分の中の位置 u ∈ [0, 1] の冪の昇順）。None は正確に計算する区分
#[derive(Debug)]
struct Base {
    x0: f64,
    /// 区分の数 / 区間の幅
    inv_h: f64,
    segs: Box<[Option<[[f64; P]; 5]>]>,
}

/// 層の並びの境界 1 つの表（[`Coatings::stack_table`] が境界の中身ごとに 1 つ作り、面・追跡の間で共有する）
#[derive(Debug)]
pub struct CosTable {
    base: Vec<OnceLock<Base>>,
    /// 層の厚さの和 [µm]
    d: f64,
}

/// 表の鍵: 層の並びの境界を決める値のビット（層の屈折率・厚さ、基板、外側の媒質、前の媒質、波長、向きと約束）
type TabKey = Vec<u64>;

/// [`Coatings`] に持つ表の置き場（写すと共有する。鍵は境界の中身なので、膜を書き換えた写しでも混ざらない）
#[derive(Clone, Default)]
pub struct CosTables(Arc<Mutex<HashMap<TabKey, Arc<CosTable>>>>);

impl std::fmt::Debug for CosTables {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CosTables")
    }
}

impl Coatings {
    /// 境界 f の表（層の並びの境界だけ。ほかは None）。同じ中身の境界は同じ表
    pub fn stack_table(&self, f: &Iface) -> Option<Arc<CosTable>> {
        let Kind::Stack {
            layers,
            ns,
            n_out,
            layer_phase,
            front,
        } = &f.kind
        else {
            return None;
        };
        if layers.is_empty() {
            return None;
        }
        let mut key: TabKey = vec![
            f.n1.to_bits(),
            f.wl.to_bits(),
            ns.re.to_bits(),
            ns.im.to_bits(),
            n_out.to_bits(),
            u64::from(*layer_phase) | (u64::from(*front) << 1) | (u64::from(f.mirror) << 2),
        ];
        for (n, d) in layers {
            key.extend([n.re.to_bits(), n.im.to_bits(), d.to_bits()]);
        }
        let mut m = self.cos_tables.0.lock().unwrap_or_else(|e| e.into_inner());
        Some(
            m.entry(key)
                .or_insert_with(|| {
                    Arc::new(CosTable {
                        base: (0..NB).map(|_| OnceLock::new()).collect(),
                        d: layers.iter().map(|l| l.1).sum(),
                    })
                })
                .clone(),
        )
    }
}

/// 表にする値: 薄膜の係数（鏡・反射は r、透過は t の s・p）の実部・虚部と、透過の位相の層の項。
/// 有限でなければ None
fn sample(f: &Iface, c0: f64) -> Option<[f64; 5]> {
    let Kind::Stack {
        layers,
        ns,
        layer_phase,
        ..
    } = &f.kind
    else {
        return None;
    };
    let s0 = ((1.0 - c0) * (1.0 + c0)).sqrt();
    let (rs, rp, ts, tp) = stack_sc(f.n1, layers, *ns, f.wl, s0, c0);
    let (a, b) = if f.mirror { (rs, rp) } else { (ts, tp) };
    let mut lp = 0.0;
    if !f.mirror && *layer_phase {
        lp = layer_phase_sum(layers, f.n1 * s0);
    }
    let v = [a.re, a.im, b.re, b.im, lp];
    v.iter().all(|x| x.is_finite()).then_some(v)
}

/// 透過の位相の約束の層の項 Σ d_j Re(β² / q_j)（[`stack_coef`] と同じ式）
fn layer_phase_sum(layers: &[(C64, f64)], b: f64) -> f64 {
    let mut s = 0.0;
    for &(n, dj) in layers {
        let q = C64::new(n.re * n.re - b * b, 0.0).sqrt();
        s += dj * (C64::new(b * b, 0.0) / q).re;
    }
    s
}

/// 区分の多項式の節の数（5 次）
const P: usize = 6;

/// 節 u_j = j / (P − 1) の値から冪の係数を出す行列（Vandermonde の逆）
fn inv_vandermonde() -> &'static [[f64; P]; P] {
    static M: OnceLock<[[f64; P]; P]> = OnceLock::new();
    M.get_or_init(|| {
        // [V | I] を Gauss-Jordan で [I | V⁻¹] に
        let mut a = [[0.0; 2 * P]; P];
        for (j, row) in a.iter_mut().enumerate() {
            let u = j as f64 / (P - 1) as f64;
            for i in 0..P {
                row[i] = crate::jet::powi(u, i as i32);
            }
            row[P + j] = 1.0;
        }
        for c in 0..P {
            let piv = (c..P)
                .max_by(|&x, &y| a[x][c].abs().total_cmp(&a[y][c].abs()))
                .unwrap_or(c);
            a.swap(c, piv);
            let d = a[c][c];
            for v in a[c].iter_mut() {
                *v /= d;
            }
            for r in 0..P {
                if r != c {
                    let f = a[r][c];
                    let rc = a[c];
                    for (v, w) in a[r].iter_mut().zip(rc) {
                        *v -= f * w;
                    }
                }
            }
        }
        // 係数 i = Σ_j V⁻¹[i][j] y_j
        std::array::from_fn(|i| std::array::from_fn(|j| a[i][P + j]))
    })
}

#[inline]
fn horner(c: &[f64; P], u: f64) -> f64 {
    let mut v = c[P - 1];
    for k in (0..P - 1).rev() {
        v = v * u + c[k];
    }
    v
}

/// [x0, x0 + h) の 5 次式（等間隔の 6 点を通る）。両端と中央の節の間の 3 点で正確な値と TOL 以内で合わなければ None
fn fit(f: &Iface, x0: f64, h: f64) -> Option<[[f64; P]; 5]> {
    let at = |u: f64| sample(f, x0 + h * u);
    let step = 1.0 / (P - 1) as f64;
    let mut ys = [[0.0; 5]; P];
    for (j, y) in ys.iter_mut().enumerate() {
        *y = at(j as f64 * step)?;
    }
    let m = inv_vandermonde();
    let c: [[f64; P]; 5] =
        std::array::from_fn(|k| std::array::from_fn(|i| (0..P).map(|j| m[i][j] * ys[j][k]).sum()));
    for j in [0, (P - 2) / 2, P - 2] {
        let u = (j as f64 + 0.5) * step;
        let y = at(u)?;
        if (0..5).any(|k| (horner(&c[k], u) - y[k]).abs() > TOL) {
            return None;
        }
    }
    Some(c)
}

/// 区間 [x0, x0 + w) の表: 全部の区分が合うまで等分の数を倍にする（光線では区分を割り算で引けるよう等分のまま）。
/// MAX_DEPTH でも合わない区分は正確に計算する
fn build(f: &Iface, x0: f64, w: f64) -> Base {
    let mut depth = 0;
    loop {
        let n = 1usize << depth;
        let h = w / n as f64;
        let segs: Vec<_> = (0..n).map(|k| fit(f, x0 + k as f64 * h, h)).collect();
        if depth == MAX_DEPTH || segs.iter().all(Option::is_some) {
            return Base {
                x0,
                inv_h: n as f64 / w,
                segs: segs.into_boxed_slice(),
            };
        }
        depth += 1;
    }
}

impl CosTable {
    /// [`Iface::eval_cos`] を表から（f は表を作った境界）。表の値と正確な値の差は係数で [`TOL`] 程度
    pub fn eval(&self, f: &Iface, c0: f64) -> Result<[C64; 2]> {
        let Kind::Stack {
            n_out,
            layer_phase,
            front,
            ..
        } = &f.kind
        else {
            return f.eval_cos(c0);
        };
        let c0 = c0.clamp(0.0, 1.0);
        let i = ((c0 * NB as f64) as usize).min(NB - 1);
        let bs = self.base[i].get_or_init(|| {
            let w = 1.0 / NB as f64;
            build(f, i as f64 * w, w)
        });
        let t = (c0 - bs.x0) * bs.inv_h;
        let k = (t.max(0.0) as usize).min(bs.segs.len() - 1);
        let Some(c) = &bs.segs[k] else {
            return f.eval_cos(c0);
        };
        let u = t - k as f64;
        let v: [f64; 5] = std::array::from_fn(|q| horner(&c[q], u));
        let (a, b) = (C64::new(v[0], v[1]), C64::new(v[2], v[3]));
        // 位相の残り（[`stack_coef`] と同じ式）
        let kk = 2.0 * PI / f.wl;
        let d = self.d;
        let s0 = ((1.0 - c0) * (1.0 + c0)).sqrt();
        if f.mirror {
            let ph = if *front {
                C64::new(0.0, 2.0 * kk * f.n1 * c0 * d).exp()
            } else {
                C64::new(1.0, 0.0)
            };
            Ok([a * ph, b * ph])
        } else {
            let bb = f.n1 * s0;
            let co = (1.0 - (bb / n_out) * (bb / n_out)).max(0.0).sqrt();
            if co == 0.0 {
                return f.eval_cos(c0);
            }
            let mut ph = d * n_out / co;
            if *layer_phase {
                ph -= v[4];
            }
            let ph = C64::new(0.0, kk * ph).exp();
            Ok([a * ph, b * ph])
        }
    }
}
