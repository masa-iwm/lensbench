//! 構成をまたぐ変数のつなぎ方: 1 つの名前が構成で違う面の番号・光の向き・間隔の中身を指すとき、変数の値を構成ごとの
//! パラメータの値に直す決まり（[`lensbench_optim::Link`]）

use lensbench_core::param::{Kind, Param};
use lensbench_core::{Error, Result, System};
use lensbench_optim::{Link, Var};

/// 名前が構成 config で指す所
#[derive(Debug, Clone, Copy)]
pub(crate) struct Place {
    pub(crate) config: usize,
    pub(crate) param: Param,
    /// 光の向きの符号（[`System::light_sign`]）
    pub(crate) sign: f64,
    /// 同じ面の厚さに入っているほかの間隔（[`System::param_rest`]）
    rest: Option<f64>,
    /// ほかの名前の空気も同じ面の厚さに入っているか
    mixed: bool,
}

impl Place {
    /// 構成 config の系 s の、名前 name のパラメータ
    pub(crate) fn named(config: usize, s: &System, name: &str) -> Result<Place> {
        Ok(Place::read(config, s, name, s.param(name)?))
    }

    /// 構成 config の系 s で、名前 name が指すパラメータ param。面の番号で書いた名前なら、どの構成にも書いた値を
    /// そのまま当てる
    pub(crate) fn read(config: usize, s: &System, name: &str, param: Param) -> Place {
        if numbered(name) {
            return Place {
                config,
                param,
                sign: 1.0,
                rest: None,
                mixed: false,
            };
        }
        Place {
            rest: s.param_rest(name),
            mixed: s
                .names
                .iter()
                .filter(|n| n.param == param && !n.kept)
                .count()
                > 1,
            ..Place::of(config, s, param)
        }
    }

    /// 構成 config の系 s で外して空気で残した要素の中の厚さ name が入っている間隔
    pub(crate) fn kept(config: usize, s: &System, name: &str) -> Option<Place> {
        let n = s.kept_param(name)?;
        Some(Place {
            rest: n.rest,
            mixed: true,
            ..Place::of(config, s, n.param)
        })
    }

    /// 光の向きの符号を逆にした所（要素を裏から通る面の形）
    pub(crate) fn flipped(self) -> Place {
        Place {
            sign: -self.sign,
            ..self
        }
    }

    /// 構成 config の系 s のパラメータ param
    pub(crate) fn of(config: usize, s: &System, param: Param) -> Place {
        Place {
            config,
            param,
            sign: s.light_sign(param),
            rest: None,
            mixed: false,
        }
    }

    /// 名前の指す物だけの今の値（光の進む向きで書き、合わさったほかの間隔を除く）
    pub(crate) fn own(&self, configs: &[System]) -> Result<f64> {
        Ok(self.sign * self.raw(configs)? - self.rest.unwrap_or(0.0))
    }

    /// 名前の指す物だけの今の値が o と同じか。許すのは丸めの分だけで、小さい値（高次の非球面係数など）の違いも見分ける。
    /// 合わさった間隔は引き算で求めるので、引く前の大きさに対する丸めまで
    pub(crate) fn same_own(&self, o: &Place, configs: &[System]) -> Result<bool> {
        let (a, b) = (self.own(configs)?, o.own(configs)?);
        let mut size = a.abs().max(b.abs());
        for p in [self, o] {
            if let Some(r) = p.rest {
                size = size.max(r.abs()).max(p.raw(configs)?.abs());
            }
        }
        Ok((a - b).abs() <= 1e-12 * size)
    }

    fn raw(&self, configs: &[System]) -> Result<f64> {
        configs[self.config].get_param(self.param)
    }

    /// 名前の指す物だけの値（光の進む向き）で書いた範囲を、パラメータの値の範囲に
    pub(crate) fn range(&self, lo: f64, hi: f64) -> (f64, f64) {
        raw_range((self.sign, self.rest.unwrap_or(0.0)), lo, hi)
    }

    /// この所だけを動かす、範囲（名前の指す物だけの値）つきの変数。構成は 1 つだけの問題に使う
    pub(crate) fn alone(&self, lo: f64, hi: f64) -> Var {
        own_bounds(
            Var::new(self.param).owns(self.sign, self.rest.unwrap_or(0.0)),
            lo,
            hi,
        )
    }

    /// 分け合っているほかの間隔が同じか
    fn same_rest(&self, o: &Place) -> bool {
        match (self.rest, o.rest) {
            (None, None) => true,
            (Some(a), Some(b)) => (a - b).abs() <= 1e-12 * (1.0 + a.abs().max(b.abs())),
            _ => false,
        }
    }

    /// 1 つの変数の値を、そのまま両方に当ててよいか
    pub(crate) fn same(&self, o: &Place) -> bool {
        self.param == o.param && self.sign == o.sign && self.same_rest(o)
    }
}

/// 面の番号で書いた名前（`7.t`・`surf:7.t`）か
pub(crate) fn numbered(name: &str) -> bool {
    let s = name.trim();
    let s = s.strip_prefix("surf:").unwrap_or(s);
    s.split_once('.')
        .is_some_and(|(j, _)| j.trim().parse::<usize>().is_ok())
}

/// 所 at をまとめて動かす変数。値は、ほかの間隔と分け合っていない最初の構成のパラメータの値（どの構成でも分け合って
/// いれば、ほかの空気と合わさっていない最初の構成の値）で、ほかの構成には光の向きの符号と、分け合っている間隔の分を合わせて当てる。
/// 効く構成は書く
///
/// 構成で今の値が違う所（状態が間隔・群の移動を変えている）は、値をそろえずに同じだけ動かす（公差の補償子。最適化の変数は、
/// 先に値の違う構成ごとに分けてある）
pub(crate) fn var_at(configs: &[System], at: &[Place]) -> Result<Var> {
    // ほかの空気と合わさった間隔の厚さは、ほかの変数でも動くので、なるべく基準にしない
    let (first, &base) = (at.iter().enumerate())
        .min_by_key(|(_, p)| (p.mixed, p.rest.is_some()))
        .ok_or_else(|| Error::Invalid("no configurations".into()))?;
    let mut plain = vec![base.config];
    let mut links = Vec::new();
    for (k, p) in at.iter().enumerate() {
        if k == first {
            continue;
        }
        let level = p.same_own(&base, configs)?;
        // 平面の半径は 0 と書くので、同じだけ動かすと意味の違う値になる
        let flat =
            |q: &Place| Ok::<_, Error>(q.param.kind == Kind::Radius && q.raw(configs)? == 0.0);
        if !level && (flat(&base)? || flat(p)?) {
            return Err(Error::Invalid(
                "a radius variable is flat in one configuration and curved in another (vary the curvature, c)".into(),
            ));
        }
        if level && p.same(&base) && !plain.contains(&p.config) {
            plain.push(p.config);
            continue;
        }
        links.push(Link {
            config: p.config,
            param: p.param,
            scale: p.sign * base.sign,
            part: !level || p.rest.is_some() && !p.same_rest(&base),
        });
    }
    plain.sort_unstable();
    let var = Var::new(base.param)
        .in_configs(plain)
        .owns(base.sign, base.rest.unwrap_or(0.0));
    Ok(links.into_iter().fold(var, Var::link))
}

/// 名前の指す物だけの値（[`Var::own`]: 光の進む向きで書き、合わさったほかの間隔を除く）で書いた範囲を、変数の値の範囲に。
/// 面の番号で書いた名前は、変数の値そのままの範囲
fn raw_range((sign, rest): (f64, f64), lo: f64, hi: f64) -> (f64, f64) {
    let (a, b) = (sign * (lo + rest), sign * (hi + rest));
    if sign < 0.0 {
        (b, a)
    } else {
        (a, b)
    }
}

/// 変数 v に、名前の指す物だけの値で書いた範囲を付ける
pub(crate) fn own_bounds(v: Var, lo: f64, hi: f64) -> Var {
    let (lo, hi) = raw_range(v.own, lo, hi);
    v.bounds(lo, hi)
}

/// 下限の無いプロジェクトの間隔・厚さの変数 v（書いた名前 name）の下限を 0 にする。負の間隔はプロジェクトに書けない
/// （結果を入れるときに断る）ので、解にもしない。今の値が負の間隔（面だけの .zmx の取り込みにありうる）と、プロジェクトの物でない
/// 面の番号の変数（.zmx のダミー面の負の間隔など）はそのまま
pub(crate) fn floor_gap(configs: &[System], v: Var, name: &str) -> Result<Var> {
    if v.param.kind != Kind::Thick {
        return Ok(v);
    }
    let (c, p, scale) = v.source(configs.len());
    let s = &configs[c];
    let (sign, rest) = if numbered(name) {
        if !s.names.iter().any(|n| n.param == p && !n.kept) {
            return Ok(v);
        }
        (s.light_sign(p), 0.0)
    } else {
        v.own
    };
    if sign * s.get_param(p)? * scale - rest < 0.0 {
        return Ok(v);
    }
    let zero = sign * rest;
    let (lo, hi) = (v.lo, v.hi);
    Ok(if sign > 0.0 && lo == f64::NEG_INFINITY && zero <= hi {
        v.bounds(zero, hi)
    } else if sign < 0.0 && hi == f64::INFINITY && lo <= zero {
        v.bounds(lo, zero)
    } else {
        v
    })
}
