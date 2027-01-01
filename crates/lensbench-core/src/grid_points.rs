//! [`GridSag`](crate::freeform::GridSag) の点の、ファイルと文書での書き方。点は多いので（201 × 201 で 4 万点）、数の並びでなく
//! 1 つの文字列（Base64）に詰めて書く。文書の編集は JSON の値を何度も写して比べるので、数の並びのままだと点の数だけ待つ。
//! 手で書く・ほかの道具から作るときのために、数の並びでも読める

use crate::b64;
use schemars::JsonSchema;
use serde::de::{Error, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serializer};

/// 点ごとの 4 つの数（f64・リトルエンディアン）
pub(crate) fn write_points<S: Serializer>(z: &[[f64; 4]], s: S) -> Result<S::Ok, S::Error> {
    let mut b = Vec::with_capacity(z.len() * 32);
    (z.iter().flatten()).for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
    s.serialize_str(&b64::encode(&b))
}

/// 点ごとの 1 ビット（点 k はバイト k / 8 の下から k % 8 番目）
pub(crate) fn write_marks<S: Serializer>(m: &[bool], s: S) -> Result<S::Ok, S::Error> {
    let byte = |c: &[bool]| (c.iter().enumerate()).fold(0u8, |b, (k, x)| b | u8::from(*x) << k);
    let b: Vec<u8> = m.chunks(8).map(byte).collect();
    s.serialize_str(&b64::encode(&b))
}

/// 印のある点が無いか
pub(crate) fn no_marks(m: &[bool]) -> bool {
    !m.contains(&true)
}

/// 点ごとの 4 つの数（書き出すのは Base64、数の並びでも読む）
#[derive(JsonSchema)]
#[schemars(untagged)]
#[allow(dead_code)] // スキーマだけに使う
pub(crate) enum PointsSchema {
    /// 点ごとの 4 つの数（f64・リトルエンディアン）を並べた Base64
    Packed(String),
    /// 点ごとの 4 つの数
    Rows(Vec<[f64; 4]>),
}

/// 点ごとの真偽（書き出すのは Base64、真偽の並びでも読む）
#[derive(JsonSchema)]
#[schemars(untagged)]
#[allow(dead_code)] // スキーマだけに使う
pub(crate) enum MarksSchema {
    /// 点ごとの 1 ビット（点 k はバイト k / 8 の下から k % 8 番目）の Base64
    Packed(String),
    /// 点ごとの真偽
    Flags(Vec<bool>),
}

/// 詰めた文字列か並びを読む
struct Packed<T, F>(F, std::marker::PhantomData<T>);

impl<'de, T: Deserialize<'de>, F: Fn(&str) -> Option<Vec<T>>> Visitor<'de> for Packed<T, F> {
    type Value = Vec<T>;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a Base64 string or an array with one item per grid point")
    }

    fn visit_str<E: Error>(self, s: &str) -> Result<Vec<T>, E> {
        (self.0)(s).ok_or_else(|| E::custom("the packed grid points can't be read"))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Vec<T>, A::Error> {
        let mut out = Vec::new();
        while let Some(x) = a.next_element()? {
            out.push(x);
        }
        Ok(out)
    }
}

pub(crate) fn read_points<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<[f64; 4]>, D::Error> {
    let of = |s: &str| {
        let b = b64::decode(s)?;
        let (nums, rest) = b.as_chunks::<8>();
        let (points, more) = nums.as_chunks::<4>();
        let whole = rest.is_empty() && more.is_empty();
        whole.then(|| points.iter().map(|p| p.map(f64::from_le_bytes)).collect())
    };
    d.deserialize_any(Packed(of, std::marker::PhantomData))
}

/// 詰めた印はバイトの切りのよい数まで読む（[`trim_marks`] で点の数に切る）
pub(crate) fn read_marks<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<bool>, D::Error> {
    let of = |s: &str| {
        let bits = |b: u8| (0..8).map(move |k| b >> k & 1 == 1);
        Some(b64::decode(s)?.into_iter().flat_map(bits).collect())
    };
    d.deserialize_any(Packed(of, std::marker::PhantomData))
}

/// 読んだ印 m を点の数 n に合わせる: 書いていなければ印なし、詰めた印の余りのビット（0 のもの）は捨てる
pub(crate) fn trim_marks(mut m: Vec<bool>, n: usize) -> Vec<bool> {
    if m.is_empty() {
        return vec![false; n];
    }
    if m.len() == n.next_multiple_of(8) && no_marks(&m[n..]) {
        m.truncate(n);
    }
    m
}
