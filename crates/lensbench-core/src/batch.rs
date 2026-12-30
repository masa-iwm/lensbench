//! 実光線の追跡のカーネル（1 本ずつと、[`L`] 本ずつまとめた SIMD の両方）。
//!
//! カーネル（[`kernel`]）は光線の組の型 [`lanes::Lanes`] についてジェネリックに 1 本だけ書き、
//! 幅 1（[`lanes::One`]、1 本ずつの追跡）と幅 L（[`lanes::Wide`]、まとめ追跡）に展開する。
//! 光線の間で値を混ぜず、分岐は光線ごとの選択に置き換えるだけなので、結果は幅によらず光線ごとに
//! 同じビット（FMA などの融合はしない。`tests/batch.rs` で確かめる）。光線の組は入力の順に L 本ずつに
//! 固定するので、スレッド数にもよらない。
//!
//! 光線が面に当たらない・全反射するとその面で止まり（err = 面番号、以後 NaN）、開口の外に出た光線は
//! 先へ進む（vig = 最初の面）。OpticStudio のバッチ追跡と同じ扱い。
//!
//! ネイティブでは組は光線の配列で、演算は素直なループ（コンパイラのベクトル化に任せる）。x86_64 では AVX2 が
//! あれば 4 本を 1 命令で計算する版を実行時に選ぶ（AVX2 は演算の結果を変えない。FMA は有効にしない）。
//! wasm ＋ simd128 では f64x2 の命令を名指しする（LLVM が wasm ではこのループをベクトル化しないため）。
//! トロイダル面・自由曲面・理想レンズ・Fresnel・Binary 2・GRIN の媒質・利用者定義の面・複屈折材の板・開口の
//! 際どい判定など、まれな・重い処理はその面だけ `#[inline(never)]` の関数や光線ごとのスカラーで行う（系全体は組のまま）。

use crate::action::Act;
use crate::math::*;
use crate::shape::SurfKind;
use crate::surface::Surface;
use crate::system::{Frame, Frames, Rel, System};
use crate::trace::{RayOut, RecEntry, RecSink};
use crate::LockExt;
use std::sync::{Arc, Mutex};

/// 1 回にまとめて追う光線の数（AVX2 の 4 本 × 4。多いほど面ごとの準備の手間が薄まる）。
/// wasm は 8 本（f64x2 × 4）: 16 本では値の組がレジスタに載らず、読み書きが増えて遅い
#[cfg(not(target_arch = "wasm32"))]
pub const L: usize = 16;
#[cfg(target_arch = "wasm32")]
pub const L: usize = 8;

/// n 本の追跡をまとめて追うか（少ない本数は 1 本ずつの方が速い）。まとめ追跡は
/// [`crate::par::with_batch`] で切れる（結果は同じビットなので、切り分け・比較のためだけに使う）
pub(crate) fn use_for(n: usize) -> bool {
    n >= L / 4 && crate::par::batch_enabled()
}

mod cold;
mod cold_freeform;
#[doc(hidden)]
pub mod kernel;
#[doc(hidden)]
pub mod lanes;
#[doc(hidden)]
pub mod pol;

pub(crate) use pol::PolLanes;

/// 前の面からこの面の局所座標への移り方
#[derive(Clone, Copy)]
enum Move {
    /// 大域座標から（最初の面）
    First,
    Shift(f64),
    Rel(Rel),
}

/// 偶数次非球面のサグの係数（[`trace::sag`] と同じ順に足す）
#[derive(Clone)]
struct Sag {
    c: f64,
    /// (1 + k) c c
    kcc: f64,
    /// (指数, a, 指数·a)。0 の係数は除く
    terms: Vec<(i32, f64, f64)>,
}

impl Sag {
    /// 円錐の部分だけ（係数なし）
    pub(crate) fn cone(c: f64, k: f64) -> Sag {
        Sag {
            c,
            kcc: (1.0 + k) * c * c,
            terms: Vec::new(),
        }
    }

    fn new(d: &Surface) -> Sag {
        Sag {
            c: d.c,
            kcc: (1.0 + d.k) * d.c * d.c,
            terms: d
                .asph()
                .iter()
                .enumerate()
                .filter(|(_, &a)| a != 0.0)
                .map(|(i, &a)| {
                    let i = (i + 1) as i32;
                    (i, a, i as f64 * a)
                })
                .collect(),
        }
    }
}

/// 面との交点を、光線の上で面を挟む区間を探して求め直す光線（[`cold_freeform::isect_search`]）
#[derive(Clone, Copy, PartialEq, Eq)]
enum Search {
    Never,
    /// 係数の項で曲がる面: 基準の二次曲面に当たらない光線（面そのものには当たることがある）、ニュートン法で
    /// 求まらなかった光線、光が面から出ていく側の交点に落ちた光線（入る側の交点が無ければそのまま）
    Missed,
    /// 初めに当たる、基準の曲率もほぼ 0 の面: Missed の光線に加えて、頂点面にほぼ沿う光線と 90° を超える視野の光線も（初めの点が交点から遠く、出ていく側の根に落ちる）
    Steep,
}

/// GRIN の媒質の中を進む面（媒質の始まりの面 gj の局所座標で進め、この面との交点で止める）
#[derive(Clone, Copy)]
struct GrinIn {
    /// 媒質の始まりの面
    gj: usize,
    /// 面 gj の局所座標 → この面の局所座標（回転 rr、移動 tt）
    rr: M3,
    tt: V3,
    /// 直前の面が座標ブレークのとき、その局所座標 → 面 gj の局所座標
    back: Option<(M3, V3)>,
    /// 進める長さの上限
    max_len: f64,
}

/// 面ごとの準備（光線によらない量）
#[derive(Clone)]
struct Step {
    j: usize,
    f: Frame,
    mv: Move,
    /// 面の屈折率の表の値（GRIN の媒質の始まりの面は交点で求め直す。鏡・座標ブレークは前の値を引き継ぐ）
    n_tab: f64,
    /// この面の前後の屈折率がどの光線でも同じなら (前, 後)。GRIN の媒質が絡む面は None（光線ごと）
    n_uniform: Option<(f64, f64)>,
    kind: SurfKind,
    sag: Sag,
    /// (1 + k)（交点の二次方程式）と c (1 + k)（法線）
    k1: f64,
    ck1: f64,
    /// 交点を、光線の上で面を挟む区間から探す光線
    search: Search,
    /// 系の初めの面（物体からの光が、90° を超える向きから来ることがある）
    first: bool,
    /// 理想レンズの物体側の共役距離
    conj: f64,
    /// この面に向かう空間の進む向き（[`System::light_into`]）
    sig: f64,
    /// この面の前が GRIN の媒質
    grin: Option<GrinIn>,
    /// この面の後ろから GRIN の媒質（屈折率は交点で求める）
    grin_eval: bool,
    /// 前の媒質のまま光線を曲げない像面（前が GRIN なら屈折率は光線ごとの値を引き継ぐ）
    keeps: bool,
    /// 異常光の道（複屈折材の板の Mode 1・3）の入口・中・出口
    ext: ExtStep,
    /// Irregular の面の形（傾きの行列と項の角度の三角関数を前もって。光線の組ごとに作り直さない）
    irr: Option<crate::shape::Irregular>,
}

/// 異常光の道を進む板（複屈折材の板の Mode 1・3）での面の役目。板の中では光線の向きと波面法線が違い、
/// 屈折率も向きで変わるので、光線ごとの状態（[`kernel`] の ExtLane）で進める
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ExtStep {
    None,
    /// 入口: 結晶軸（入口の面の局所座標、単位）、常光・異常光の屈折率
    In {
        axis: V3,
        no: f64,
        ne: f64,
    },
    /// 板の中の面（屈折しない）
    Inside,
    /// 出口
    Out,
}

/// 面の後ろの屈折率が前の値を引き継ぐか（座標ブレーク、鏡。理想レンズ・利用者定義の面の鏡は表の値）
pub(crate) fn takes_prev(d: &Surface) -> bool {
    d.is_coord_break() || d.is_mirror() && !d.action().is_ideal()
}

/// 面 1..=last の追跡の準備（波長 w）。光線によらない量を先に求めておく
pub struct Plan<'a> {
    sys: &'a System,
    lam: f64,
    /// 面 1 の前の屈折率
    n_first: f64,
    /// Floating 開口でけるか（開口は追跡のたびに面から読む。自動の半直径は changed() なしで変わる）
    floating_clip: bool,
    /// Floating 開口でけらない面（面の番号ごと。空なら無い。[`Plan::without_floating_at`]）
    float_open: Vec<bool>,
    steps: Arc<[Step]>,
    /// 異常光の道を進む板がある（光線ごとの板の状態を持つ）
    ext_any: bool,
    /// Fresnel・Cylinder Fresnel の面の光路長の基準点（面の番号ごとの局所座標 (x, y)。空か範囲外なら頂点）。
    /// 追跡ごとに違う（同じ視野・波長の主光線の交点）ので、面ごとの準備とは別に持つ（[`Plan::with_fresnel_ref`]）
    fres_ref: Vec<[f64; 2]>,
    /// 光路長を求める（false なら Fresnel の面の光路長の積分を省き、光路長は使えない。[`Plan::without_opl`]）
    opl: bool,
    /// 光線をける機構部品。空なら見ない（[`Plan::with_mech`]）
    pub(crate) mech: MechSet,
    /// 光線が物体から始まる（false は途中の面から。[`Plan::new_range`]）
    from_object: bool,
}

/// 光線をける機構部品（大域座標の部品の原点・列が軸の回転、穴）を、軸の向きごとに軸上の範囲の順に並べたもの。
/// 部品の穴は軸の方向の範囲 [z0, z1] の外では光線をけらないので、面と面の間の線分の軸上の範囲と重なる部品だけを
/// 調べればよい（部品の数によらず、区間ごとに 0〜数個）
#[derive(Default)]
pub(crate) struct MechSet {
    pub(crate) parts: Vec<MechBody>,
    /// 部品ごとの一番細い穴の半径の 2 乗（少し内側に）。線分の両端がこの内側なら穴の外に出ない
    pub(crate) inner2: Vec<f64>,
    /// 部品の回転が単位行列（部品の座標は大域座標のずらしだけ）
    pub(crate) plain: Vec<bool>,
    pub(crate) groups: Vec<MechGroup>,
    /// 部品が保持する素子の範囲（面の順）
    pub(crate) lands: Vec<crate::mech::Landing>,
    /// 物体から最初の面までの区間（途中の面から始める追跡では見ない）
    pub(crate) lead: Option<crate::mech::Lead>,
}

/// 光線をける機構部品 1 つ
pub(crate) struct MechBody {
    /// 大域座標の原点
    pub(crate) o: V3,
    /// 列が軸の回転
    pub(crate) m: M3,
    /// 光線を切る壁（[`crate::mech::MechPart::walls`]）
    pub(crate) bores: Vec<crate::mech::Bore>,
    pub(crate) outline: crate::mech::Outline,
}

/// 軸の向きが同じ部品: 軸上の範囲 (下, 上, 部品の番号) を下の順に
pub(crate) struct MechGroup {
    pub(crate) axis: V3,
    pub(crate) items: Vec<(f64, f64, usize)>,
    /// 範囲の長さの最大
    pub(crate) span: f64,
}

impl MechSet {
    fn new(parts: Vec<MechBody>, lands: Vec<crate::mech::Landing>) -> MechSet {
        let mut groups: Vec<MechGroup> = Vec::new();
        for (k, MechBody { o, m, bores, .. }) in parts.iter().enumerate() {
            // 部品の座標の z は 軸・(p − o)（mtv の 3 つ目）
            let axis = col(m, 2);
            let z = dot(axis, *o);
            let lo = bores
                .iter()
                .map(|b| b.z0.min(b.z1))
                .fold(f64::INFINITY, f64::min);
            let hi = bores
                .iter()
                .map(|b| b.z0.max(b.z1))
                .fold(f64::NEG_INFINITY, f64::max);
            // 丸めの違い（a·p − a·o と a·(p − o)）の分だけ広げる（広げても判定は segment_clipped で行う）
            let pad = 1e-9 * (1.0 + z.abs() + lo.abs().max(hi.abs()) + norm(*o));
            let it = (z + lo - pad, z + hi + pad, k);
            match groups.iter_mut().find(|g| g.axis == axis) {
                Some(g) => g.items.push(it),
                None => groups.push(MechGroup {
                    axis,
                    items: vec![it],
                    span: 0.0,
                }),
            }
        }
        for g in &mut groups {
            g.items.sort_by(|a, b| a.0.total_cmp(&b.0));
            g.span = g.items.iter().map(|it| it.1 - it.0).fold(0.0, f64::max);
        }
        let inner2 = parts
            .iter()
            .map(|p| {
                let r = p
                    .bores
                    .iter()
                    .map(|b| b.radius)
                    .fold(f64::INFINITY, f64::min);
                // 閉じた壁があれば、軸の上の光線も見る
                if r > 0.0 {
                    r * r * (1.0 - 1e-9)
                } else {
                    -1.0
                }
            })
            .collect();
        let plain = parts.iter().map(|p| p.m == I3).collect();
        MechSet {
            parts,
            inner2,
            plain,
            groups,
            lands,
            lead: None,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.parts.is_empty() && self.lands.is_empty()
    }
}

impl MechGroup {
    /// 軸上の範囲 [lo, hi] と重なり得る部品 (部品の範囲の下, 上, 番号)。hint は前の呼び出しの範囲の端の
    /// 位置（面の順に進むと近いので、二分探索より手前から歩くほうが速い。値は二分探索と同じ）
    #[inline(always)]
    pub(crate) fn overlapping(
        &self,
        lo: f64,
        hi: f64,
        hint: &mut [usize; 2],
    ) -> impl Iterator<Item = (f64, f64, usize)> + '_ {
        let x = lo - self.span;
        let a = seek(&self.items, hint[0], |v| v < x);
        let b = seek(&self.items, hint[1], |v| v <= hi);
        *hint = [a, b];
        self.items[a..b.max(a)]
            .iter()
            .filter(move |it| it.1 >= lo)
            .copied()
    }
}

/// 下の端で並んだ items のうち below(下の端) が真の個数（partition_point と同じ値）を、位置 h から歩いて
/// 求める（遠ければ二分探索）
#[inline(always)]
fn seek(items: &[(f64, f64, usize)], h: usize, below: impl Fn(f64) -> bool) -> usize {
    const WALK: usize = 8;
    let n = items.len();
    let mut i = h.min(n);
    if i < n && below(items[i].0) {
        for _ in 0..WALK {
            i += 1;
            if i == n || !below(items[i].0) {
                return i;
            }
        }
    } else {
        for _ in 0..WALK {
            if i == 0 || below(items[i - 1].0) {
                return i;
            }
            i -= 1;
        }
    }
    items.partition_point(|it| below(it.0))
}

/// 系に持つ追跡の準備（(波長, 最後の面, Floating 開口でけるか), 面ごとの準備）の並び
#[derive(Default)]
pub(crate) struct PlanCache(Mutex<Vec<(PlanKey, Arc<[Step]>)>>);

/// (波長, 最後の面, Floating 開口でけるか)
type PlanKey = (usize, usize, bool);

impl std::fmt::Debug for PlanCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PlanCache({})", self.0.lock_ok().len())
    }
}

impl<'a> Plan<'a> {
    /// 面 1 から last まで（物体面は通らない）。fr が系の座標系なら、準備を系に持って使い回す
    /// （系を変えると changed() でキャッシュごと外れる）
    pub fn new(
        sys: &'a System,
        fr: &Frames,
        w: usize,
        last: usize,
        floating_clip: bool,
    ) -> Plan<'a> {
        let key = (w, last, floating_clip);
        let shared = std::ptr::eq(fr, sys.frames());
        let cached = shared
            .then(|| {
                let c = sys.plan_cache().0.lock_ok();
                c.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone())
            })
            .flatten();
        let steps = cached.unwrap_or_else(|| {
            let v: Arc<[Step]> = Self::steps(sys, fr, w, last).into();
            if shared {
                sys.plan_cache().0.lock_ok().push((key, v.clone()));
            }
            v
        });
        Plan {
            sys,
            lam: sys.wavelengths[w],
            n_first: sys.index_before(1, w),
            floating_clip,
            float_open: Vec::new(),
            ext_any: steps.iter().any(|s| s.ext != ExtStep::None),
            steps,
            fres_ref: Vec::new(),
            opl: true,
            mech: MechSet::default(),
            from_object: true,
        }
    }

    /// 面 from から last まで（面 from の前の媒質から入る光線。from より前の面は通らない）。物理光学の伝搬で
    /// 面ごとの位相を求めるのに使う（[`System::trace_from`]）。GRIN の媒質・異常光の板の中からは始められない
    pub(crate) fn new_range(
        sys: &'a System,
        w: usize,
        from: usize,
        last: usize,
        floating_clip: bool,
    ) -> Result<Plan<'a>, crate::Error> {
        // 面ごとの準備はそれより前の面だけで決まるので、像面までの準備（系に持つ）から切り出す
        let mut p = Plan::new(sys, sys.frames(), w, sys.image(), floating_clip);
        let mut steps: Vec<Step> = p
            .steps
            .iter()
            .filter(|s| s.j >= from && s.j <= last)
            .cloned()
            .collect();
        if let Some(st) = steps.first_mut() {
            if st.grin.is_some() || matches!(st.ext, ExtStep::Inside | ExtStep::Out) {
                return Err(crate::Error::NotImplemented(format!(
                    "tracing from surface {from} inside a gradient-index or birefringent medium"
                )));
            }
            st.mv = Move::First;
        }
        p.steps = steps.into();
        p.n_first = sys.index_before(from, w);
        p.from_object = from == 1;
        Ok(p)
    }

    /// 系の機構部品の壁に当たった光線をける（面と面の間の線分を [`crate::mech::segment_clipped`] で見る。
    /// 物体から始まる追跡では、最初の面までの区間も。[`crate::mech::Lead`]）。座標の決まらない部品は飛ばす
    pub(crate) fn with_mech(mut self, fr: &Frames) -> Self {
        let parts = &self.sys.mechanics;
        let at: Vec<_> = parts.iter().map(|p| p.frame_in(fr).ok()).collect();
        let lands = crate::mech::landings(self.sys, parts, &at);
        self.mech = MechSet::new(
            self.sys
                .mechanics
                .iter()
                .map(|p| (p, p.walls()))
                .filter(|(_, walls)| !walls.is_empty())
                .filter_map(|(p, walls)| {
                    p.frame_in(fr).ok().map(|(o, m)| MechBody {
                        o,
                        m,
                        bores: walls,
                        outline: p.outline(),
                    })
                })
                .collect(),
            lands,
        );
        let placed = parts.iter().zip(&at);
        self.mech.lead = self.from_object.then(|| {
            crate::mech::Lead::new(
                self.sys,
                placed.filter_map(|(p, f)| f.as_ref().map(|f| (p, f))),
            )
        });
        self
    }

    /// Fresnel の面の光路長の基準点を与える（面の番号ごと）
    pub(crate) fn with_fresnel_ref(mut self, r: Vec<[f64; 2]>) -> Self {
        self.fres_ref = r;
        self
    }

    /// 光路長を使わない追跡（位置・方向だけ）: Fresnel の面の光路長の積分を省く。光路長の値は使えない
    pub(crate) fn without_opl(mut self) -> Self {
        self.opl = false;
        self
    }

    /// open（面の番号ごと）が真の面の Floating 開口ではけらない（自動の半直径を求める追跡で、これから決める半径の面）
    pub(crate) fn without_floating_at(mut self, open: &[bool]) -> Self {
        self.float_open = open.to_vec();
        self
    }

    /// 面 j の Fresnel の基準点
    #[inline]
    pub(crate) fn fresnel_ref(&self, j: usize) -> [f64; 2] {
        self.fres_ref.get(j).copied().unwrap_or([0.0; 2])
    }

    fn steps(sys: &System, fr: &Frames, w: usize, last: usize) -> Vec<Step> {
        let mut steps: Vec<Step> = Vec::with_capacity(last);
        let sigs = &sys.light_way().into;
        let kinds = sys.surf_kinds();
        let mut nprev = sys.index_before(1, w);
        // 前の面の後ろの媒質の屈折率が光線ごとに変わるか（GRIN）
        let mut nprev_var = false;
        // GRIN の媒質の始まりの面（座標ブレークを挟んで続く）
        let mut grin_from: Option<usize> = None;
        // 直前の面
        let mut prev: Option<usize> = None;
        // 異常光の道の板の中
        let mut in_ext = false;
        for j in 1..=last {
            let d = &sys.surfaces[j];
            if d.ignore {
                continue;
            }
            // 座標系の無い面（無限遠の物体面）は通らない
            let Some(f) = fr.surf[j] else { continue };
            let grin = grin_from.take().map(|gj| {
                let fg = fr.surf[gj].expect("frame of a traced surface");
                let rr = mm(&transpose(&f.r), &fg.r);
                let tt = mtv(&f.r, sub(fg.o, f.o));
                let pj = prev.unwrap_or(gj);
                let back = (pj != gj).then(|| {
                    let fp = fr.surf[pj].expect("frame of a traced surface");
                    (mm(&transpose(&fg.r), &fp.r), mtv(&fg.r, sub(fp.o, fg.o)))
                });
                GrinIn {
                    gj,
                    rr,
                    tt,
                    back,
                    max_len: 100.0 + 100.0 * sys.surfaces[gj].t.abs(),
                }
            });
            let mv = match (steps.is_empty(), fr.rel[j]) {
                (
                    false,
                    Some(Rel {
                        shift: Some(dz), ..
                    }),
                ) => Move::Shift(dz),
                (false, Some(q)) => Move::Rel(q),
                _ => Move::First,
            };
            // 像面は前の媒質のまま（像空間の媒質。[`crate::media::resolve`]）
            let keeps = sys.image_keeps_medium(j);
            let grin_eval = d.grin().is_some() && !d.is_mirror() && !keeps;
            // GRIN の媒質の中の面は前の屈折率が光線ごと（交点の値）
            let n_var_before = nprev_var || grin.is_some();
            let n_tab = sys.n(j)[w];
            let nn = if takes_prev(d) || keeps { nprev } else { n_tab };
            let n_var_after = grin_eval || (n_var_before && (takes_prev(d) || keeps));
            let ext = match &d.bire {
                Some(crate::surface::Bire::In {
                    mode: 1 | 3,
                    axis,
                    ne,
                }) => {
                    in_ext = true;
                    ExtStep::In {
                        axis: normalize(*axis),
                        no: n_tab,
                        // 異常光の屈折率が無ければ（読込で埋める）光線は入口で止まる
                        ne: ne.get(w).copied().unwrap_or(f64::NAN),
                    }
                }
                Some(crate::surface::Bire::Out) if in_ext => {
                    in_ext = false;
                    ExtStep::Out
                }
                _ if in_ext => ExtStep::Inside,
                _ => ExtStep::None,
            };
            steps.push(Step {
                j,
                f,
                mv,
                n_tab,
                // 異常光の道の面は光線ごとの屈折率で
                n_uniform: (!n_var_before && !n_var_after && ext == ExtStep::None)
                    .then_some((nprev, nn)),
                kind: kinds[j],
                sag: Sag::new(d),
                k1: 1.0 + d.k,
                ck1: d.c * (1.0 + d.k),
                sig: sigs[j],
                first: matches!(mv, Move::First),
                search: match (kinds[j].isect, d.shape()) {
                    // GRIN の媒質から来た光線はもう面の上
                    _ if grin.is_some() => Search::Never,
                    // 二次曲面の式だけで求まる面（x の円だけのトロイダル面も）
                    (crate::shape::Isect::Plane | crate::shape::Isect::Std { asph: false }, _) => {
                        Search::Never
                    }
                    (_, crate::shape::Shape::Toroid { a, .. }) if a.iter().all(|&v| v == 0.0) => {
                        Search::Never
                    }
                    _ if matches!(mv, Move::First)
                        && d.c.abs() < crate::tol::FLAT_BASE_C
                        && (d.x_section()).is_none_or(|x| x.c.abs() < crate::tol::FLAT_BASE_C) =>
                    {
                        Search::Steep
                    }
                    _ => Search::Missed,
                },
                conj: if kinds[j].act == Act::Paraxial {
                    sys.lens_conjugate(j)
                } else {
                    0.0
                },
                grin,
                grin_eval,
                keeps,
                ext,
                irr: match d.nominal() {
                    crate::shape::Shape::Irregular(ir) => Some(ir),
                    _ => None,
                },
            });
            // 座標ブレークの後ろも同じ GRIN の媒質
            if let Some(g) = steps.last().expect("at least one step").grin {
                if d.is_coord_break() {
                    grin_from = Some(g.gj);
                }
            }
            if grin_eval {
                grin_from = Some(j);
            }
            nprev = nn;
            nprev_var = n_var_after;
            prev = Some(j);
        }
        steps
    }

    /// 追う面ごと（面の順）に、光線の向きを変えない面か（座標ブレーク、前後の媒質が同じ面）
    pub(crate) fn straight(&self) -> impl Iterator<Item = bool> + '_ {
        self.steps.iter().map(|st| {
            let d = &self.sys.surfaces[st.j];
            match st.kind.act {
                Act::CoordBrk => true,
                Act::Bend | Act::Jones => {
                    !d.is_mirror()
                        && st.ext == ExtStep::None
                        && (st.kind.act == Act::Jones || st.n_uniform.is_some_and(|(a, b)| a == b))
                        && !d.user_shape().is_some_and(|u| u.has_phase())
                }
                Act::Paraxial | Act::User | Act::Diffract => false,
            }
        })
    }

    /// 追う面が 1 つもない
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }
}

/// 面ごとの記録を光線ごとに受け取る（lane は組の中の番号、k は無視しない面の通し番号）
pub(crate) trait LaneSink {
    fn put(&mut self, lane: usize, k: usize, e: RecEntry);
    /// 無視しない面の通し番号 k の記録を受け取るか（受け取らない面は記録の値を作らない。既定は全面）
    fn wants(&self, _k: usize) -> bool {
        true
    }
}

/// 1 本の追跡の記録を [`RecSink`] へ
struct OneSink<'r>(&'r mut dyn RecSink);
impl LaneSink for OneSink<'_> {
    #[inline]
    fn put(&mut self, _: usize, k: usize, e: RecEntry) {
        self.0.put(k, e);
    }
    #[inline]
    fn wants(&self, k: usize) -> bool {
        self.0.wants(k)
    }
}

#[inline(never)]
fn run_one(
    plan: &Plan,
    p: V3,
    k: V3,
    rec: Option<&mut dyn RecSink>,
    pol: Option<&mut PolLanes<1>>,
) -> RayOut {
    let mut sink = rec.map(OneSink);
    kernel::run::<lanes::One, 1, false>(
        plan,
        &[p],
        &[k],
        sink.as_mut().map(|s| s as &mut dyn LaneSink),
        pol,
    )[0]
}

/// 1 本の光線（大域の位置 p・方向 k、光路長 0）を plan のとおりに追跡する。rec には無視しない面ごとに
/// 1 つずつ（面 1..=last の順に）書く
pub(crate) fn trace_one(plan: &Plan, p: V3, k: V3, rec: Option<&mut dyn RecSink>) -> RayOut {
    run_one(plan, p, k, rec, None)
}

/// [`trace_one`] の記録なし
pub(crate) fn trace_one_plain(plan: &Plan, p: V3, k: V3) -> RayOut {
    run_one(plan, p, k, None, None)
}

/// [`trace_one`] に偏光を加えたもの（電場 pol.e を面ごとに更新する。pol は 1 本分）
pub(crate) fn trace_one_pol(
    plan: &Plan,
    p: V3,
    k: V3,
    rec: Option<&mut dyn RecSink>,
    pol: &mut PolLanes<1>,
) -> RayOut {
    run_one(plan, p, k, rec, Some(pol))
}

/// L 本の光線（大域の位置 p・方向 k、光路長 0）を plan のとおりに追跡する。
/// 結果は光線ごとに [`trace_one`] と同じビット
pub(crate) fn trace_lanes(
    plan: &Plan,
    p: &[V3; L],
    k: &[V3; L],
    rec: Option<&mut dyn LaneSink>,
) -> [RayOut; L] {
    dispatch(plan, p, k, rec, None)
}

/// [`trace_lanes`] に偏光を加えたもの（電場 pol.e を面ごとに更新する）。結果は光線ごとに
/// [`trace_one_pol`] と同じビット
pub(crate) fn trace_lanes_pol(
    plan: &Plan,
    p: &[V3; L],
    k: &[V3; L],
    rec: Option<&mut dyn LaneSink>,
    pol: &mut PolLanes<L>,
) -> [RayOut; L] {
    dispatch(plan, p, k, rec, Some(pol))
}

#[inline(always)]
fn dispatch(
    plan: &Plan,
    p: &[V3; L],
    k: &[V3; L],
    rec: Option<&mut dyn LaneSink>,
    pol: Option<&mut PolLanes<L>>,
) -> [RayOut; L] {
    // 組の演算は四則・平方根・比較だけで、浮動小数の積和をまとめる（FMA にする）ことはコンパイラがしないので、
    // どの命令の版でも結果は同じビット（AVX2 の版はクラウドの Xeon で追跡が 5 % ほど速い）。
    // x86_64 は AVX2+FMA 版と SSE2 基準版の 2 通りを選び、AVX1 のみの CPU は同じビットの基準版で追う
    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
        {
            // 安全: AVX2・FMA があることを上で確かめた
            return unsafe { run_avx2(plan, p, k, rec, pol) };
        }
    }
    run_baseline(plan, p, k, rec, pol)
}

#[inline(never)]
fn run_baseline(
    plan: &Plan,
    p: &[V3; L],
    k: &[V3; L],
    rec: Option<&mut dyn LaneSink>,
    pol: Option<&mut PolLanes<L>>,
) -> [RayOut; L] {
    kernel::run::<lanes::Wide, L, false>(plan, p, k, rec, pol)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline(never)]
unsafe fn run_avx2(
    plan: &Plan,
    p: &[V3; L],
    k: &[V3; L],
    rec: Option<&mut dyn LaneSink>,
    pol: Option<&mut PolLanes<L>>,
) -> [RayOut; L] {
    kernel::run::<lanes::Wide, L, true>(plan, p, k, rec, pol)
}
