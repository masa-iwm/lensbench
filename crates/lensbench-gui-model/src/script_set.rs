//! スクリプトの設定（Python・フォルダー・選んだスクリプト・引数）と、スクリプトの頭にある引数の記述の読み方

use serde::{Deserialize, Serialize};

/// スクリプトの設定（アプリの設定に持ち、どの文書でも同じ）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScriptSet {
    /// Python の起こし方（例 `py -3`、`C:\Python312\python.exe`）。空なら Windows は `py -3`・`python`、ほかは
    /// `python3`・`python` の順に探す
    pub python: String,
    /// スクリプトのフォルダー（流すのはここの .py だけ）
    pub folder: String,
    /// 選んでいるスクリプト（フォルダーの中の名前）
    pub script: String,
    /// スクリプトに渡す引数（空白で区切る。空白を含む引数は "…" で囲む）
    pub args: String,
}

impl ScriptSet {
    /// フォルダー（前後の空白と引用符を外す）
    pub fn folder(&self) -> &str {
        self.folder.trim().trim_matches('"')
    }

    /// 選んでいるスクリプトのパス（選んでいなければ None）
    pub fn path(&self) -> Option<std::path::PathBuf> {
        let ok = !self.folder().is_empty() && !self.script.is_empty();
        ok.then(|| std::path::Path::new(self.folder()).join(&self.script))
    }
}

/// 引数の文字列を空白で区切る（"…" の中の空白は区切らない）
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut any) = (false, false);
    for ch in s.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(cur);
    }
    out
}

/// スクリプトの頭の引数の記述 1 つ（`# lensbench-arg: --name 既定値  説明`）か、環境変数の記述
/// （`# lensbench-env: NAME 既定値  説明`）
#[derive(Debug, Clone, PartialEq)]
pub struct ArgSpec {
    /// 引数の名前か環境変数の名前
    pub flag: String,
    /// 環境変数（false は引数）
    pub env: bool,
    pub default: String,
    pub help: String,
}

/// スクリプトの頭（最初の 60 行）から引数の記述を読む。既定値は `"…"` で囲めば空白を含められ、説明は 2 つ以上の空白の後
pub fn arg_specs(text: &str) -> Vec<ArgSpec> {
    text.lines()
        .take(60)
        .filter_map(|l| {
            let rest = l.trim_start().strip_prefix('#')?.trim_start();
            let (env, rest) = match rest.strip_prefix("lensbench-arg:") {
                Some(r) => (false, r),
                None => (true, rest.strip_prefix("lensbench-env:")?),
            };
            let rest = rest.trim();
            let (spec, help) = match rest.find("  ") {
                Some(i) => (&rest[..i], rest[i..].trim()),
                None => (rest, ""),
            };
            let mut parts = split_args(spec).into_iter();
            let flag = parts.next()?;
            Some(ArgSpec {
                flag,
                env,
                default: parts.collect::<Vec<_>>().join(" "),
                help: help.to_string(),
            })
        })
        .collect()
}

/// Python の起こし方の候補（設定の文字列、空なら OS ごとの既定の並び）。ファイルとしてあれば空白を含んでもそのまま
pub fn python_candidates(set: &str) -> Vec<Vec<String>> {
    let set = set.trim();
    if set.is_empty() {
        return if cfg!(windows) {
            vec![vec!["py".into(), "-3".into()], vec!["python".into()]]
        } else {
            vec![vec!["python3".into()], vec!["python".into()]]
        };
    }
    let unq = set.trim_matches('"');
    if std::path::Path::new(unq).is_file() {
        return vec![vec![unq.to_string()]];
    }
    vec![split_args(set)]
}
