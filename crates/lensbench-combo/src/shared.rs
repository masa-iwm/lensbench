//! 写しの安い値（[`Shared`]）: 組合せの大きい欄（要素の並び・状態）を共有で持ち、写しは参照を増やすだけ、
//! 変えるときに共有していれば初めて中身を写す。比べるときは同じ中身を指していれば中を見ない。画面は毎フレーム
//! 組合せを写して比べるので（欄の書き換えの下書き・版の見張り）、変えていない欄の写しと比べを丸ごとしない

use std::ops::{Deref, DerefMut};
use std::sync::Arc;

/// 共有で持つ値（変えるときに写す）
#[derive(Default)]
pub struct Shared<T>(Arc<T>);

impl<T> Shared<T> {
    pub fn new(v: T) -> Self {
        Shared(Arc::new(v))
    }
}

impl<T: PartialEq> Shared<T> {
    /// 中身が other と同じなら、other と同じ中身を指す（次からの比べで中を見ない）
    pub fn unify(&mut self, other: &Self) {
        if !Arc::ptr_eq(&self.0, &other.0) && *self.0 == *other.0 {
            self.0 = Arc::clone(&other.0);
        }
    }
}

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Shared(Arc::clone(&self.0))
    }
}

impl<T> Deref for Shared<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

thread_local! {
    /// このスレッドで中身を写した回数と、中まで比べた回数（試験が毎フレームの写しと比べを見張る）
    static COUNTS: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

/// このスレッドで中身を写した回数と、中まで比べた回数
pub fn counts() -> (usize, usize) {
    COUNTS.with(std::cell::Cell::get)
}

fn bump(copy: bool) {
    COUNTS.with(|c| {
        let (a, b) = c.get();
        c.set(if copy { (a + 1, b) } else { (a, b + 1) });
    });
}

impl<T: Clone> DerefMut for Shared<T> {
    fn deref_mut(&mut self) -> &mut T {
        if Arc::strong_count(&self.0) > 1 {
            bump(true);
        }
        Arc::make_mut(&mut self.0)
    }
}

impl<T: PartialEq> PartialEq for Shared<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || {
            bump(false);
            *self.0 == *other.0
        }
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Shared<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl<T> From<T> for Shared<T> {
    fn from(v: T) -> Self {
        Shared::new(v)
    }
}

impl<'a, T> IntoIterator for &'a Shared<T>
where
    &'a T: IntoIterator,
{
    type Item = <&'a T as IntoIterator>::Item;
    type IntoIter = <&'a T as IntoIterator>::IntoIter;
    fn into_iter(self) -> Self::IntoIter {
        (&*self.0).into_iter()
    }
}

impl<'a, T: Clone + 'a> IntoIterator for &'a mut Shared<T>
where
    &'a mut T: IntoIterator,
{
    type Item = <&'a mut T as IntoIterator>::Item;
    type IntoIter = <&'a mut T as IntoIterator>::IntoIter;
    fn into_iter(self) -> Self::IntoIter {
        Arc::make_mut(&mut self.0).into_iter()
    }
}

impl<A, T: FromIterator<A>> FromIterator<A> for Shared<T> {
    fn from_iter<I: IntoIterator<Item = A>>(it: I) -> Self {
        Shared::new(it.into_iter().collect())
    }
}

impl<T: serde::Serialize> serde::Serialize for Shared<T> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

impl<'de, T: serde::Deserialize<'de>> serde::Deserialize<'de> for Shared<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        T::deserialize(d).map(Shared::new)
    }
}
