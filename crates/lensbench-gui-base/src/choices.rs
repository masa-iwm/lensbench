//! 候補の一覧を打った文字で絞る決まり（名前の欄の補完・表の候補の列・パラメータの補完で共通）

/// 候補（名前と説明）
pub trait Named {
    fn name(&self) -> &str;
    fn desc(&self) -> &str {
        ""
    }
}

impl Named for String {
    fn name(&self) -> &str {
        self
    }
}

impl Named for (String, String) {
    fn name(&self) -> &str {
        &self.0
    }
    fn desc(&self) -> &str {
        &self.1
    }
}

/// 候補の並べ方: 前方一致なら Some(true)、名前か説明の部分一致なら Some(false)、合わなければ None。
/// 名前・説明・打った文字は同じ大小（小文字か大文字）に揃えて渡す（補完つきの欄で共通）
pub fn match_rank(name: &str, desc: &str, q: &str) -> Option<bool> {
    if name.starts_with(q) {
        Some(true)
    } else if name.contains(q) || desc.contains(q) {
        Some(false)
    } else {
        None
    }
}

/// 候補を打った文字で絞る（完全一致、`名前@カタログ` の名前の完全一致、前方一致、部分一致の順。説明にも当てる。大文字・小文字は区別しない）
pub fn by_name<T: Named>(items: &[T], text: &str) -> Vec<(String, String)> {
    let q = text.trim().to_uppercase();
    let (mut exact, mut same, mut head, mut rest) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for it in items {
        let u = it.name().to_uppercase();
        let base = u.split_once('@').map(|x| x.0);
        let pair = || (it.name().to_string(), it.desc().to_string());
        match match_rank(&u, &it.desc().to_uppercase(), &q) {
            Some(true) if u == q => exact.push(pair()),
            Some(true) if base == Some(&q) => same.push(pair()),
            Some(true) => head.push(pair()),
            Some(false) => rest.push(pair()),
            None => {}
        }
    }
    exact.extend(same);
    exact.extend(head);
    exact.extend(rest);
    exact
}

/// 打った文字で絞った候補（説明と同じもの、名前か説明の前方一致を先に。説明はマルチコンフィグの表の OpticStudio の演算子名など）
pub fn filter_items(items: &[(String, String)], q: &str) -> Vec<(String, String)> {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return items.to_vec();
    }
    let mut head = Vec::new();
    let mut rest = Vec::new();
    for it in items {
        let desc = it.1.to_lowercase();
        match match_rank(&it.0.to_lowercase(), &desc, &q) {
            Some(true) => head.push(it.clone()),
            Some(false) if desc.starts_with(&q) => head.push(it.clone()),
            Some(false) => rest.push(it.clone()),
            None => {}
        }
    }
    // 説明（演算子名）と打った文字が同じ候補を一番前に（APER を打てば Aperture type より APER）
    head.sort_by_key(|it| it.1.to_lowercase() != q);
    head.extend(rest);
    head
}

/// 打った文字 q に続く候補（大小を問わない前方一致で q より長い最初の候補）。q と同じ名前の候補があれば補わない
pub fn completion(items: &[(String, String)], q: &str) -> Option<String> {
    let ql = q.to_lowercase();
    if ql.trim().is_empty() || items.iter().any(|x| x.0.to_lowercase() == ql) {
        return None;
    }
    items
        .iter()
        .map(|x| &x.0)
        .find(|x| x.chars().count() > q.chars().count() && x.to_lowercase().starts_with(&ql))
        .cloned()
}

/// 候補の一覧を出さずに決める名前: 打った文字 q（続く候補で補う）と同じ名前の候補。無ければ、候補に無い文字を書ける欄
/// （free）は打った文字、ほかは絞った候補の最初（一覧を出して Enter で決めたときと同じ）
pub fn settle(items: &[(String, String)], free: bool, q: &str) -> String {
    let text = completion(items, q).unwrap_or_else(|| q.to_string());
    let same = |x: &&(String, String)| x.0.eq_ignore_ascii_case(text.trim());
    if let Some(x) = items.iter().find(same) {
        return x.0.clone();
    }
    let first = || filter_items(items, q).into_iter().next();
    let name = if free { None } else { first() };
    name.map_or(text, |x| x.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_rank_orders() {
        assert_eq!(match_rank("n-bk7", "schott", "n-b"), Some(true));
        assert_eq!(match_rank("n-bk7", "schott", "bk"), Some(false));
        assert_eq!(match_rank("n-bk7", "schott", "sch"), Some(false));
        assert_eq!(match_rank("n-bk7", "schott", "zz"), None);
    }

    #[test]
    fn filter_puts_prefix_first() {
        let items: Vec<(String, String)> = ["trax", "x", "tanx"]
            .iter()
            .map(|s| (s.to_string(), String::new()))
            .collect();
        let f = filter_items(&items, "t");
        assert_eq!(f[0].0, "trax");
        assert_eq!(f[1].0, "tanx");
        assert_eq!(f.len(), 2);
    }

    #[test]
    fn names_put_the_exact_match_first() {
        let names = ["F2HT", "MGF2", "F2", "SF2"].map(String::from);
        let f: Vec<String> = by_name(&names, " f2 ").into_iter().map(|x| x.0).collect();
        assert_eq!(f, ["F2", "F2HT", "MGF2", "SF2"]);
        assert_eq!(by_name(&names, "").len(), 4);
    }

    #[test]
    fn typed_names_settle_as_enter_does() {
        let items: Vec<(String, String)> = ["lens1", "lens10", "trax"]
            .map(|s| (s.to_string(), String::new()))
            .into();
        assert_eq!(settle(&items, false, "TR"), "trax");
        assert_eq!(settle(&items, false, "LENS1"), "lens1");
        assert_eq!(settle(&items, false, "ens10"), "lens10");
        assert_eq!(settle(&items, false, "zz"), "zz");
        assert_eq!(settle(&items, true, "ens10"), "ens10");
        assert_eq!(settle(&items, true, "tr"), "trax");
    }
}
