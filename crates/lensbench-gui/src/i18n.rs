//! GUI の言語の設定: 訳の表（`lensbench-gui-base/lang/`）を渡し、言語を選ぶ。引く口（`tr`・`trf`）は
//! [`lensbench_gui_base::i18n`]。日本語の訳語は OpticStudio の日本語版で広く使われる言い回し（カタカナ語を含む）に合わせる。

pub(crate) use kit::Lang;
use lensbench_gui_base::i18n as kit;

const JA: &str = include_str!("../../lensbench-gui-base/lang/ja.tsv");

/// 言語を選ぶ（Auto は OS の言語。日本語でなければ英語）。組合せのクレートの文言もこの表で訳す
pub(crate) fn set(l: Lang) {
    kit::set_table(JA);
    kit::set(l);
    lensbench_docedit::i18n::install(kit::tr, kit::each);
}

/// 訳の穴: `{}` の数と、`{N}` の番号の並び
#[cfg(test)]
fn slots(t: &str) -> (usize, Vec<usize>) {
    let mut seq = 0;
    let mut pos = Vec::new();
    let mut rest = t;
    while let Some(i) = rest.find('{') {
        let after = &rest[i + 1..];
        let Some(close) = after.find('}') else { break };
        let inner = &after[..close];
        if inner.is_empty() {
            seq += 1;
        } else if let Ok(k) = inner.parse::<usize>() {
            pos.push(k);
        }
        rest = &after[close + 1..];
    }
    (seq, pos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lensbench_core::text::fill;
    use lensbench_gui_base::i18n::{table, trf};

    /// ソースの tr("…")・trf("…") の文字列（1 行に書いたもの）
    fn keys_in_source() -> Vec<String> {
        // src の下を全部（app/ などの下のフォルダも）
        let mut files = Vec::new();
        // 組合せのクレート（lensbench-docedit）の文言もこの表で訳す
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut dirs = vec![
            root.join("src"),
            root.join("../lensbench-gui-base/src"),
            root.join("../lensbench-gui-model/src"),
            root.join("../lensbench-gui-run/src"),
            root.join("../lensbench-gui-kit/src"),
            root.join("../lensbench-docedit/src"),
        ];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    files.push(p);
                }
            }
        }
        let mut keys = Vec::new();
        for path in files {
            // この表の説明（コメント）は除く
            if path.ends_with("i18n.rs") {
                continue;
            }
            let src = lensbench_core::vfs::read_to_string(path).unwrap();
            for pat in ["tr(", "trf(", "n_("] {
                let mut s = src.as_str();
                while let Some(i) = s.find(pat) {
                    // 識別子の途中（str( など）は除く
                    let before = s[..i].chars().last();
                    s = &s[i + pat.len()..];
                    if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    // 引数（括弧の対まで）の中の文字列を全部拾う。rustfmt で折り返した trf(\n "…") と
                    // tr(if c { "…" } else { "…" }) も。trf の 2 つ目からの引数は表示する値なので、
                    // 文字列で始まる呼び出しは初めの文字列だけ
                    let first_only = s.trim_start().starts_with('"');
                    let mut depth = 1;
                    let mut chars = s.chars().peekable();
                    while let Some(c) = chars.next() {
                        match c {
                            '(' => depth += 1,
                            ')' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            '\'' => {
                                // 文字（'"' など）。寿命の印 'a は 1 字で閉じないので読み飛ばさない
                                let mut look = chars.clone();
                                let c1 = look.next();
                                let c2 = look.next();
                                if c1 == Some('\\') {
                                    while chars.next().is_some_and(|x| x != '\'') {}
                                } else if c2 == Some('\'') {
                                    chars.next();
                                    chars.next();
                                }
                            }
                            '"' => {
                                let mut k = String::new();
                                while let Some(c) = chars.next() {
                                    match c {
                                        '"' => break,
                                        '\\' => match chars.next() {
                                            Some('n') => k.push('\n'),
                                            Some('t') => k.push('\t'),
                                            // 行の終わりの \ は次の行の頭の空白ごと読み飛ばす
                                            Some('\n') => {
                                                while chars
                                                    .peek()
                                                    .is_some_and(|c| c.is_whitespace())
                                                {
                                                    chars.next();
                                                }
                                            }
                                            Some(x) => k.push(x),
                                            None => {}
                                        },
                                        _ => k.push(c),
                                    }
                                }
                                keys.push(k);
                                if first_only {
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        // 解析の名前の表（tr で引く）
        keys.extend(
            lensbench_gui_base::analyses::ANALYSES
                .iter()
                .map(|a| a.1.to_string()),
        );
        keys.extend(crate::layout::TOOLS.iter().map(|t| t.title.to_string()));
        keys.extend(crate::layout_rays::LABELS.iter().map(|a| a.to_string()));
        keys.extend(
            lensbench_gui_model::definitions::KINDS
                .iter()
                .map(|a| a.1.to_string()),
        );
        keys.extend(
            lensbench_gui_model::run_set::tol::catalog::FIELDS
                .iter()
                .map(|a| a.1.to_string()),
        );
        keys.extend(
            [
                lensbench_gui_model::run_set::opt::FIELDS,
                lensbench_gui_model::run_set::swap::FIELDS,
                lensbench_gui_model::run_set::tol::FIELDS,
            ]
            .into_iter()
            .flat_map(lensbench_gui_model::run_set::desc::tr_keys)
            .map(str::to_string),
        );
        keys.sort();
        keys.dedup();
        keys
    }

    #[test]
    fn all_keys_translated() {
        let t = table(JA);
        // 衝突の印が残っていない（表の読み方は TAB の無い行を読み飛ばすので、ここで見る）
        for l in JA.lines() {
            assert!(
                !(l.starts_with("<<<<<<<") || l.starts_with(">>>>>>>") || l == "======="),
                "lang/ja.tsv に衝突の印: {l}"
            );
        }
        // 同じ英語の行が 2 つ無い（取り込みの merge=union で重なりやすい）
        let mut seen = std::collections::HashSet::new();
        for l in JA.lines().filter(|l| !l.starts_with('#')) {
            if let Some((en, _)) = l.split_once('\t') {
                assert!(seen.insert(en), "lang/ja.tsv に同じ英語の行が 2 つ: {en}");
            }
        }
        let keys = keys_in_source();
        assert!(keys.len() > 50, "{}", keys.len());
        let missing: Vec<&String> = keys
            .iter()
            .filter(|k| !t.contains_key(k.as_str()))
            .collect();
        assert!(missing.is_empty(), "lang/ja.tsv に無い: {missing:#?}");
        // 計算の側が鍵を持つ名前
        use lensbench_core::projection::{Projection, ProjectionTable};
        let table = ProjectionTable::new(&[[0.0, 0.0], [90.0, 1.0]]).unwrap();
        let more = [Projection::Poly(vec![]), Projection::Table(table)];
        for p in Projection::NAMED.iter().chain(&more) {
            assert!(t.contains_key(p.image_height_name()), "{p:?}");
        }
        // 鍵の英語に日本語の文字が無い（訳し忘れの日本語を鍵にしない）
        for k in &keys {
            assert!(
                !k.chars()
                    .any(|c| matches!(c, '\u{3040}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}')),
                "鍵が日本語: {k}"
            );
        }
        // 表の訳の穴は英語と同じ数。`{N}` で書くなら `{}` と混ぜず、0…n−1 を 1 つずつ
        for (k, v) in &t {
            let n = k.matches("{}").count();
            assert!(slots(k).1.is_empty(), "鍵は {{}} だけ: {k}");
            match slots(v) {
                (m, p) if p.is_empty() => assert_eq!(n, m, "{k}"),
                (0, mut p) => {
                    p.sort();
                    assert_eq!(p, (0..n).collect::<Vec<_>>(), "{k}");
                }
                _ => panic!("訳で {{}} と {{N}} を混ぜている: {k}"),
            }
        }
    }

    #[test]
    fn format() {
        let _g = crate::serve_lock();
        set(Lang::Ja);
        let s = trf("{} / {} lenses", &[&3, &5]);
        set(Lang::En);
        assert_eq!(s, "3 / 5 枚");
        assert_eq!(trf("{} / {} lenses", &[&3, &5]), "3 / 5 lenses");
    }

    /// 訳は `{N}` で引数の順を入れ替えられる。穴でない波括弧はそのまま
    #[test]
    fn positional_slots() {
        assert_eq!(fill("{1} の {0}", &[&"a", &"b"]), "b の a");
        assert_eq!(fill("{} と {}", &[&1, &2]), "1 と 2");
        assert_eq!(fill("{x} {", &[&1]), "{x} {");
        assert_eq!(fill("{2}", &[&1]), "");
        assert_eq!(slots("{1} の {0}"), (0, vec![1, 0]));
    }
}
