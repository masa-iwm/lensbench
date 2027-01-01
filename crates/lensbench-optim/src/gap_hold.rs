//! 動く要素の間隔の下限を、最適化で守る。
//!
//! まず下限を考えずに解き、守れていればそれを答えにする（下限の無いときと同じ答えになる）。割れば初めから解き直す。1 つの変数だけで
//! 決まる間隔は、その変数の範囲に直す。2 つ以上の変数で決まる間隔は、割った物だけ間隔 = 下限の項（[`TermKind::Clearance`]）を足し、
//! ぴったり合うまで項の目標をずらす（拡大ラグランジュ法）。項が間隔を狭める向きに引いていれば、下限に触れなくても解けるので外す。
//! 片側の項（[`crate::Side::Min`]）では、触れる・離れるのたびに傾きが跳んで減衰最小二乗が進まなくなる。

use crate::{Problem, Term, TermKind};
use lensbench_core::param::{Kind, Param};
use lensbench_core::{Result, System};

/// 間隔の下限の許し [mm]。下限に触れる間隔は、下限からこの 2 倍まで広い所で解けたとする
pub const GAP_TOL: f64 = 1e-6;

/// 下限に触れる間隔があるときに、1 点を解き直す回数の上限
pub const GAP_TRIES: usize = 30;

/// 項の重みの初め（ほかの項の重みの合計に対する比）と、その上限
const WEIGHT: f64 = 10.0;
const WEIGHT_MAX: f64 = 1e7;

/// 変数の動きに対する間隔の変わり方を測るときの、変数の動き
const STEP: f64 = 1e-3;

/// 1 つの間隔の項を外す回数の上限。力がほとんど無い所で、丸めで付け外しを繰り返さないように
const FREED_MAX: usize = 3;

/// 下限を付ける間隔 1 つ
#[derive(Debug, Clone)]
struct Held {
    from: usize,
    to: usize,
    /// 前後の面の、見た系の中で一番大きい半直径。像面の前は 0（像面は大きさが決まっていない）
    semis: [f64; 2],
    min: f64,
    /// この間隔を変える変数が 1 つだけなら、その番号。下限は変数の範囲で守る
    alone: Option<usize>,
    /// 下限を守らせるか（項を足すか、変数の範囲を狭める）
    on: bool,
    weight: f64,
    /// 項の目標をずらした量
    shift: f64,
    /// 前の解き直しで残った量
    last: f64,
    /// 項を外した回数
    freed: usize,
}

/// 解いた後にすること（[`GapHold::update`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// 下限を守って解けた
    Done,
    /// 解いた所から解き直す
    Again,
    /// 下限に合わせる間隔が増えたので、初めから解き直す
    Restart,
}

/// 動く間隔と、その下限
#[derive(Debug, Clone, Default)]
pub struct GapHold {
    all: Vec<Held>,
}

impl GapHold {
    /// 系 s の量を（問題の変数の順に）1 つずつ動かした系 moved で変わる間隔の、下限 min。縁は、同じ間隔のある系 wide の一番大きい半直径まで見る。
    /// 像面の前は、s で像面が要素より手前にあれば（虚像なら）見ない
    pub fn new(s: &System, moved: &[System], wide: &[System], min: f64) -> GapHold {
        let image = s.image();
        let all = (s.changed_gaps(moved).into_iter())
            .filter(|&(from, to)| {
                let t = s.narrowest(from, to, 0.0);
                t.is_finite() && (to != image || t >= 0.0)
            })
            .map(|(from, to)| {
                let t = s.narrowest(from, to, 0.0);
                let moves = |m: &System| (m.narrowest(from, to, 0.0) - t).abs() > 1e-9;
                let mut by = (0..moved.len()).filter(|&i| moves(&moved[i]));
                let alone = by.next().filter(|_| by.next().is_none());
                let mut g = Held {
                    from,
                    to,
                    semis: [0.0; 2],
                    min,
                    alone,
                    on: false,
                    weight: WEIGHT,
                    shift: 0.0,
                    last: f64::INFINITY,
                    freed: 0,
                };
                g.widen(s);
                g
            })
            .collect();
        let mut hold = GapHold { all };
        hold.widen(wide);
        hold
    }

    /// 縁を、同じ間隔のある系 wide の一番大きい半直径まで広げる
    pub fn widen(&mut self, wide: &[System]) {
        for w in wide {
            let gaps = w.air_gaps();
            for g in &mut self.all {
                if gaps.iter().any(|x| (x.0, x.1) == (g.from, g.to)) {
                    g.widen(w);
                }
            }
        }
    }

    /// p が像面の前の間隔なら、像面が要素より前に来てもよいとして、そこは見ない（負の下限を書いた変数など）
    pub fn let_behind(&mut self, s: &System, p: Param) {
        let image = s.image();
        if p.kind == Kind::Thick {
            (self.all).retain(|g| g.to != image || !(g.from..g.to).contains(&p.index()));
        }
    }

    /// 系 s ですでに下限を割っている間隔の下限を、s での間隔まで下げる
    pub fn relax(&mut self, s: &System) {
        for g in &mut self.all {
            let t = s.narrowest(g.from, g.to, g.semi());
            if t < g.min {
                g.min = t - GAP_TOL;
            }
        }
    }

    /// 問題 p に、下限を守らせる変数の範囲と項を足す。評価関数の値には入れない
    pub fn add(&self, p: &mut Problem) -> Result<()> {
        self.narrow(p)?;
        let sum: f64 = p.terms.iter().map(|t| t.weight).sum();
        let on = || self.all.iter().filter(|g| g.on && g.alone.is_none());
        if on().next().is_none() {
            return Ok(());
        }
        p.norm = p.norm.or(Some(sum));
        p.terms.extend(on().map(|g| Term {
            config: 0,
            weight: g.weight * sum,
            side: Default::default(),
            kind: TermKind::Clearance {
                from: g.from,
                to: g.to,
                semi: g.semi(),
                target: g.min + GAP_TOL + g.shift,
            },
        }));
        Ok(())
    }

    /// 1 つの変数だけで決まる間隔の下限を、問題 p の変数の範囲に直す。もとの範囲と合わなければ、もとの範囲の端の手前
    /// まで（幅を 0 にすると微分が測れない）
    fn narrow(&self, p: &mut Problem) -> Result<()> {
        let on = || (self.all.iter()).filter_map(|g| g.alone.filter(|_| g.on).map(|i| (g, i)));
        if on().next().is_none() {
            return Ok(());
        }
        let x = p.x0()?;
        for (g, i) in on() {
            let at = |d: f64| -> Result<f64> {
                let mut x = x.clone();
                x[i] += d;
                Ok(p.systems(&x)?[0].narrowest(g.from, g.to, g.semi()))
            };
            let rate = (at(STEP)? - at(-STEP)?) / (2.0 * STEP);
            let end = x[i] + (g.min + GAP_TOL - at(0.0)?) / rate;
            let v = &mut p.vars[i];
            if rate > 0.0 {
                v.lo = v.lo.max(end.min(v.hi - STEP));
            } else {
                v.hi = v.hi.min(end.max(v.lo + STEP));
            }
        }
        Ok(())
    }

    /// 解いた系 s の間隔を見て、項を直す
    pub fn update(&mut self, s: &System) -> Next {
        let mut next = Next::Done;
        // 項が間隔を狭める向きに引いている（外せば広がる）間隔のうち、一番強い物: (番号, 力)
        let mut pull: Option<(usize, f64)> = None;
        for (i, g) in self.all.iter_mut().enumerate() {
            let before = g.semis;
            g.widen(s);
            let t = s.narrowest(g.from, g.to, g.semi());
            if g.on && g.alone.is_some() {
                // 縁が広がった分は範囲を直して解き直す。変数のもとの範囲と合わなければ、解き直しても縮まらない
                let miss = g.min - t;
                if miss > GAP_TOL && (g.semis != before || miss < 0.5 * g.last) {
                    g.last = miss;
                    if next == Next::Done {
                        next = Next::Again;
                    }
                }
                continue;
            }
            if !g.on {
                if t < g.min - GAP_TOL {
                    (g.on, g.shift, g.last) = (true, 0.0, f64::INFINITY);
                    next = Next::Restart;
                }
                continue;
            }
            let miss = g.min + GAP_TOL - t;
            if miss.abs() <= GAP_TOL {
                let force = g.weight * (g.shift + miss);
                if force < 0.0 && g.freed < FREED_MAX && pull.is_none_or(|p| force < p.1) {
                    pull = Some((i, force));
                }
                continue;
            }
            if next == Next::Done {
                next = Next::Again;
            }
            g.shift += miss;
            // ほかの項が強く引くと近づき方が遅いので、項を重くする（ずらした量と重みの積は、かかっている力なので変えない）
            if miss.abs() > 0.25 * g.last && g.weight < WEIGHT_MAX {
                g.weight *= 10.0;
                g.shift /= 10.0;
            }
            g.last = miss.abs();
        }
        if next == Next::Restart {
            // 範囲は、触れない間隔に付けても解を変えない
            (self.all.iter_mut().filter(|g| g.alone.is_some())).for_each(|g| g.on = true);
        }
        if let (Next::Done, Some((i, _))) = (next, pull) {
            self.all[i].on = false;
            self.all[i].freed += 1;
            next = Next::Again;
        }
        next
    }

    /// 下限に合わせている間隔があるか
    pub fn is_on(&self) -> bool {
        self.all.iter().any(|g| g.on)
    }

    /// 系 s で、下限にいちばん足りない間隔（前の面, 間隔）。足りない分がどれも tol 以下なら None
    pub fn short(&self, s: &System, tol: f64) -> Option<(usize, f64)> {
        (self.all.iter())
            .map(|g| (g, s.narrowest(g.from, g.to, g.semi())))
            .filter(|(g, t)| *t < g.min - tol)
            .max_by(|a, b| (a.0.min - a.1).total_cmp(&(b.0.min - b.1)))
            .map(|(g, t)| (g.from, t))
    }

    /// 系 s で下限に触れている（余りが near 以下の）間隔の、系 moved（量を 1 つずつ step 動かした系）での変わり方（1 あたり）
    pub fn touching(&self, s: &System, near: f64, moved: &[System], step: f64) -> Vec<Vec<f64>> {
        (self.all.iter())
            .map(|g| (g, s.narrowest(g.from, g.to, g.semi())))
            .filter(|(g, t)| *t <= g.min + near)
            .map(|(g, t)| {
                let of = |m: &System| (m.narrowest(g.from, g.to, g.semi()) - t) / step;
                moved.iter().map(of).collect()
            })
            .collect()
    }
}

impl Held {
    /// 縁を、系 s の半直径まで広げる（自動の半直径は位置で変わる）
    fn widen(&mut self, s: &System) {
        if self.to != s.image() {
            for (r, j) in self.semis.iter_mut().zip([self.from, self.to]) {
                let own = s.surfaces[j].semi;
                if own.is_finite() {
                    *r = r.max(own);
                }
            }
        }
    }

    /// 縁まで見る半径（面ごとの一番大きい半直径の、小さい方。`motion-check` と同じ）
    fn semi(&self) -> f64 {
        self.semis[0].min(self.semis[1])
    }
}
