//! コマンドパレット（Ctrl+K）の行の絞り込みと並び。

/// 最近実行した行を覚える数
pub const RECENT_MAX: usize = 5;

/// パレットの 1 行
#[derive(Clone, Debug, PartialEq)]
pub struct Item<C> {
    pub label: String,
    /// 探すときにも見る別名（英語名・キー）
    pub hint: String,
    pub cmd: C,
    /// 今の系・組合せを捨てる操作（新規・読み直す）。何も打っていないときは一覧の最後に置く
    pub danger: bool,
}

/// 何も打っていないときの並び: 最近使った操作 → ほか → 捨てる操作（Enter で新規が走らない）
pub fn order<'a, C>(items: &'a [Item<C>], query: &str, recent: &[String]) -> Vec<&'a Item<C>> {
    let mut hits: Vec<&Item<C>> = items
        .iter()
        .filter(|i| matches(query, &i.label, &i.hint))
        .collect();
    if query.trim().is_empty() {
        let rank = |i: &Item<C>| -> (usize, usize) {
            match recent.iter().position(|r| r == &i.label) {
                Some(k) if !i.danger => (0, k),
                _ if i.danger => (2, 0),
                _ => (1, 0),
            }
        };
        hits.sort_by_key(|i| rank(i));
    }
    hits
}

/// 空白で区切った語がすべて含まれる（大文字・小文字を区別しない）
pub fn matches(q: &str, label: &str, hint: &str) -> bool {
    let hay = format!("{label} {hint}").to_lowercase();
    q.split_whitespace()
        .all(|w| hay.contains(&w.to_lowercase()))
}

/// 実行した行の名前を、最近の一覧の先頭に
pub fn used(recent: &mut Vec<String>, label: String) {
    recent.retain(|x| *x != label);
    recent.insert(0, label);
    recent.truncate(RECENT_MAX);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 何も打っていないときは、最近使った操作が先頭、捨てる操作（新規）は最後
    #[test]
    fn empty_query_puts_danger_last() {
        let it = |l: &str, danger: bool| Item {
            label: l.into(),
            hint: String::new(),
            cmd: l.to_string(),
            danger,
        };
        let items = vec![it("New", true), it("Expand", false), it("Save", false)];
        let names = |q: &str, recent: &[&str]| -> Vec<String> {
            let recent: Vec<String> = recent.iter().map(|r| r.to_string()).collect();
            let hits = order(&items, q, &recent);
            hits.into_iter().map(|i| i.label.clone()).collect()
        };
        assert_eq!(names("", &[]), ["Expand", "Save", "New"]);
        assert_eq!(names("", &["Save", "New"]), ["Save", "Expand", "New"]);
        // 打ったときは一覧の順のまま
        assert_eq!(names("Ne", &[]), ["New"]);
    }

    #[test]
    fn query() {
        assert!(matches("spot", "スポットを足す", "add spot"));
        assert!(matches("ス 足", "スポットを足す", ""));
        assert!(!matches("mtf", "スポットを足す", "add spot"));
        assert!(matches("", "x", ""));
    }

    /// 同じ行をもう一度使っても 1 つだけ、覚える数まで
    #[test]
    fn used_rows_are_newest_first() {
        let mut r = Vec::new();
        for l in ["a", "b", "c", "a", "d", "e", "f"] {
            used(&mut r, l.into());
        }
        assert_eq!(r, ["f", "e", "d", "a", "c"]);
    }
}
