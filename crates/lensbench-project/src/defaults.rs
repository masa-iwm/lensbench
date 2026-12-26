//! serde の既定値（項目を省いたときの値）

pub(crate) fn yes() -> bool {
    true
}

pub(crate) fn is_yes(b: &bool) -> bool {
    *b && !in_schema()
}

pub(crate) fn one() -> usize {
    1
}

pub(crate) fn is_first(n: &usize) -> bool {
    *n == 1 && !in_schema()
}

pub(crate) fn default_catalogs() -> Vec<String> {
    vec!["SCHOTT".into()]
}

pub(crate) fn wave_weight() -> f64 {
    1.0
}

pub(crate) fn one_f64() -> f64 {
    1.0
}

pub(crate) fn is_one(x: &f64) -> bool {
    *x == 1.0 && !in_schema()
}

/// +0 なら書かない（−0 は書く。読み直して符号までビット一致させる）
pub(crate) fn is_pos_zero(x: &f64) -> bool {
    x.to_bits() == 0 && !in_schema()
}

/// 既定の値なら書かない（`skip_serializing_if`。読むときの既定と同じ値は省く）
pub(crate) fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default() && !in_schema()
}

thread_local! {
    static SCHEMA: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 既定の値も書く間か。schemars は `skip_serializing_if` が既定の値で真になると `default` を書かないので、
/// スキーマを作る間は省かない（スキーマには既定を載せる）。状態のピックアップが項目の値を読むときも
pub(crate) fn in_schema() -> bool {
    SCHEMA.with(|c| c.get())
}

/// `f` の間、既定の値も省かない扱いにする（スキーマを作るとき、値を全部読むとき）
pub(crate) fn writing_defaults<R>(f: impl FnOnce() -> R) -> R {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            SCHEMA.with(|c| c.set(self.0));
        }
    }
    let _r = Reset(SCHEMA.with(|c| c.replace(true)));
    f()
}

/// 省いた既定の値も書いた JSON（状態の `set`・`system` に、相手が省いた値をそのまま書くとき）
pub fn value_with_defaults(x: &impl serde::Serialize) -> Result<serde_json::Value, String> {
    writing_defaults(|| serde_json::to_value(x)).map_err(|e| e.to_string())
}

/// 空の並びなら書かない（要素の型が比べられないとき。スキーマには既定の `[]` を載せる）
pub(crate) fn is_empty<T>(v: &[T]) -> bool {
    v.is_empty() && !in_schema()
}
