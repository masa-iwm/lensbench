//! 画面のソースが計算のクレートから使う物を拾って、表と比べる道具（[`super`] と、Native Shell の画面の同じ検査が使う）

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// 道 `p` が表の行 `head` の物か、その中の物か（`::` で終わる行はその中の全部。名前の途中までの一致は数えない）
pub(super) fn under(p: &str, head: &str) -> bool {
    p.strip_prefix(head)
        .is_some_and(|r| head.ends_with("::") || r.is_empty() || r.starts_with("::"))
}

/// `#[cfg(test)]` の付いた項目（次の `;` か、次の `{` から対の `}` まで）を除く
pub(super) fn strip_tests(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("#[cfg(test)]") {
        out.push_str(&rest[..i]);
        let after = &rest[i..];
        let (semi, brace) = (after.find(';'), after.find('{'));
        let end = match (semi, brace) {
            (Some(a), Some(b)) if a < b => a + 1,
            (_, Some(b)) => {
                let mut depth = 0usize;
                let mut end = after.len();
                for (k, c) in after[b..].char_indices() {
                    match c {
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                end = b + k + 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                end
            }
            (Some(a), None) => a + 1,
            (None, None) => after.len(),
        };
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// 文字の中の `lensbench_<クレート>::…` の道（`::{a, b}` は 1 つずつに開く。入れ子の `{}` は頭だけ）。`#[cfg(test)]` の
/// `use lensbench_z;` のような `::` の無い名前は数えない
pub(super) fn paths(s: &str) -> Vec<String> {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(k) = s[at..].find("lensbench_") {
        let i = at + k;
        at = i + 1;
        if i > 0 && s[..i].chars().next_back().is_some_and(ident) {
            continue;
        }
        let mut j = i;
        while let Some(c) = s[j..].chars().next().filter(|c| ident(*c)) {
            j += c.len_utf8();
        }
        let mut base = s[i..j].to_string();
        loop {
            let r = &s[j..];
            if let Some(r2) = r.strip_prefix("::{") {
                let close = r2.find('}').unwrap_or(r2.len());
                for it in r2[..close].split(',') {
                    let name: String = it.trim().chars().take_while(|c| ident(*c)).collect();
                    if !name.is_empty() {
                        out.push(format!("{base}::{name}"));
                    }
                }
                base.clear();
                break;
            }
            let Some(r2) = r.strip_prefix("::") else {
                break;
            };
            let n: usize = r2
                .chars()
                .take_while(|c| ident(*c))
                .map(char::len_utf8)
                .sum();
            if n == 0 {
                break;
            }
            base.push_str("::");
            base.push_str(&r2[..n]);
            j += 2 + n;
        }
        // `::` の無い名前は道でない（文字の中の名前・ファイル名）
        if base.contains("::") {
            out.push(base);
        }
    }
    out
}

pub(super) fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if p.is_dir() {
            if name != "ui_tests" {
                sources(&p, out);
            }
        } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
            out.push(p);
        }
    }
}

/// 解析の定義（`lensbench_engine::analyses` の中身）を回す関数の名前。定義は画面にも渡る（名前・軸・図の見方を読む）ので、
/// 道でなく呼ぶ関数で見る。定義の型（registry.rs の `DynAnalysis`）の、計算の文脈 `Cx` を受け取る関数
pub(super) fn running_methods(registry: &str) -> Vec<String> {
    let body = registry
        .split_once("pub trait DynAnalysis")
        .and_then(|(_, r)| r.split_once("\n}"))
        .expect("trait DynAnalysis")
        .0;
    let names: Vec<String> = body
        .split("\n    fn ")
        .skip(1)
        .filter(|f| f.split("->").next().is_some_and(|a| a.contains("Cx<")))
        .filter_map(|f| f.split_once('(').map(|x| x.0.to_string()))
        .collect();
    assert!(names.len() >= 3, "{names:?}");
    names
}

/// ソース 1 つの中の、計算のクレートの道（丸ごと使ってよいクレート layers のほか）と、`running` の関数の呼び出し
pub(super) fn uses(text: &str, layers: &[&str], running: &[String]) -> (Vec<String>, Vec<String>) {
    // 行の注釈（`//`・`///`・`//!`）は数えない
    let code: String = text
        .lines()
        .map(|l| l.find("//").map_or(l, |i| &l[..i]))
        .collect::<Vec<_>>()
        .join("\n");
    let code = strip_tests(&code);
    let ps = paths(&code)
        .into_iter()
        .filter(|p| {
            let krate = p.trim_start_matches("lensbench_").split("::").next();
            !krate.is_some_and(|k| layers.contains(&k))
        })
        .collect();
    let calls = running
        .iter()
        .filter(|m| {
            [".", "::"]
                .iter()
                .any(|d| code.contains(&format!("{d}{m}(")))
        })
        .cloned()
        .collect();
    (ps, calls)
}

/// dirs の下のソース（試験を除く）を表 `table`（道の頭と分け）と比べる。表に無い物・解析を回す呼び出しと、使っていない行で落ちる
pub(super) fn check(dirs: &[PathBuf], table: &[(&str, &str)], layers: &[&str], registry: &str) {
    let running = running_methods(registry);
    let mut files = Vec::new();
    dirs.iter().for_each(|d| sources(d, &mut files));
    files.sort();
    let (mut bad, mut used) = (BTreeSet::new(), BTreeSet::new());
    for f in &files {
        let at = f.display();
        let (ps, calls) = uses(&std::fs::read_to_string(f).unwrap(), layers, &running);
        bad.extend(calls.iter().map(|m| format!("解析を回す {m}（{at}）")));
        for p in ps {
            match table.iter().find(|(head, _)| under(&p, head)) {
                Some((head, _)) => {
                    used.insert(*head);
                }
                None => {
                    bad.insert(format!("{p}（{at}）"));
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "計算のクレートを serve の口を通さずに使っている（口へ寄せるか、型・決まりなら表に分けを書く）:\n{}",
        bad.into_iter().collect::<Vec<_>>().join("\n")
    );
    let heads = table.iter().map(|(h, _)| *h);
    let stale: Vec<&str> = heads.filter(|h| !used.contains(h)).collect();
    assert!(stale.is_empty(), "使っていない行（表から消す）: {stale:?}");
}
