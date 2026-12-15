//! 試験の期待値（`tests/data/expect/<名前>.txt`）。GUI の編集の結果を 1 行ずつ（場合の名前と、結果の文書の JSON の
//! 指紋）書き、ファイルと比べる。期待値は、組合せに当てて書き出した文書（前の当て方）と同じだった結果から作った。
//! 作り直すのは `LB_UPDATE_EXPECT=1`（違いを読んでから）。形は lensbench-docedit の試験の期待値と同じ

use std::path::PathBuf;

/// リポジトリの根（public/）
pub(crate) fn root() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// 値の指紋（JSON の文字の FNV-1a 64。lensbench-docedit の試験の `expect.rs` と同じ形で、片方を変えたら両方）。
/// 置いた場所・OS に依らない: 開くと相対パスは絶対になるので、リポジトリの根を
/// `ROOT` に、区切りを `/` にそろえ、実数は 10 桁に丸める（`exp`・`powf` などは OS の数学ライブラリで末尾の桁が違い、
/// 追跡で求めた値は Windows と Linux で同じビットにならない）。値が Debug の文字（`format!("{:?}")`）なら、その中の
/// パスは Debug で 1 度、JSON でもう 1 度エスケープされている（Windows の `\` は `\\\\` になる）ので、その形もそろえる
pub(crate) fn digest<T: serde::Serialize>(v: &T) -> String {
    let mut v = serde_json::to_value(v).unwrap();
    round10(&mut v);
    let s = norm(serde_json::to_string(&v).unwrap(), &roots());
    fnv(&s)
}

fn fnv(s: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// 文書の中に出る根の形（長いものから）: 組んだままの `…/crates/lensbench-gui/../..`、Windows の
/// `std::path::absolute`（`..` と区切りを整える。読み込みが膜ファイルなどのパスを絶対にする形）、canonicalize
/// （Windows は `\\?\` が付く）とその `\\?\` を外した形
fn roots() -> Vec<String> {
    let raw = root();
    let mut roots = vec![raw.display().to_string()];
    if let Ok(a) = std::path::absolute(&raw) {
        roots.push(a.display().to_string());
    }
    if let Ok(c) = raw.canonicalize() {
        let c = c.display().to_string();
        if let Some(d) = c.strip_prefix(r"\\?\") {
            roots.push(d.to_string());
        }
        roots.push(c);
    }
    roots.sort_by_key(|r| std::cmp::Reverse(r.len()));
    roots.dedup();
    roots
}

/// 実数を 10 桁に（±0 と 1e-12 より小さい値は 0）
fn round10(v: &mut serde_json::Value) {
    use serde_json::Value;
    match v {
        Value::Number(n) if n.is_f64() => {
            if let Some(x) = n.as_f64().filter(|x| x.is_finite()) {
                let r: f64 = format!("{x:.9e}").parse().unwrap_or(x);
                // 0 のはずの値（sin(π) など）は OS で 1e-16 ほどの違う値になり、相対の丸めでは揃わないので 0 に。
                // 文書の値で 1e-12 より小さいのは非球面の高次の係数くらいで、今の試験の系には無い
                // 0 のはずの値（sin(π) など）は OS で 1e-16 ほどの違う値になり、相対の丸めでは揃わないので 0 に。
                // 文書の値で 1e-12 より小さいのは非球面の高次の係数くらいで、今の試験の系には無い
                *v = serde_json::json!(if r.abs() < 1e-12 { 0.0 } else { r });
            }
        }
        Value::Array(a) => a.iter_mut().for_each(round10),
        Value::Object(o) => o.values_mut().for_each(round10),
        _ => {}
    }
}

/// 値 v の指紋を、JSON の項目の順に依らずに（項目を名前の順に並べてから。書く順だけが違う文書を同じにする）
pub(crate) fn digest_sorted<T: serde::Serialize>(v: &T) -> String {
    fn sorted(v: serde_json::Value) -> serde_json::Value {
        match v {
            serde_json::Value::Object(m) => {
                let mut kv: Vec<(String, serde_json::Value)> = m.into_iter().collect();
                kv.sort_by(|a, b| a.0.cmp(&b.0));
                serde_json::Value::Object(kv.into_iter().map(|(k, v)| (k, sorted(v))).collect())
            }
            serde_json::Value::Array(a) => {
                serde_json::Value::Array(a.into_iter().map(sorted).collect())
            }
            x => x,
        }
    }
    digest(&sorted(serde_json::to_value(v).unwrap()))
}

/// JSON の文字 s の中の根 roots を `ROOT` に、区切りを `/` に（`名前/../` は畳む）
fn norm(mut s: String, roots: &[String]) -> String {
    for r in roots {
        let json = serde_json::to_string(r).unwrap();
        let debug = serde_json::to_string(&format!("{r:?}")).unwrap();
        // 長い形（Debug の後に JSON）から
        for at in [&debug[3..debug.len() - 3], json.trim_matches('"')] {
            s = s.replace(at, "ROOT");
        }
    }
    fold_dots(s.replace("\\\\\\\\", "/").replace("\\\\", "/"))
}

/// パスの `名前/../` と `/./` を畳む（Windows の `std::path::absolute` は畳み、Linux は畳まないので、開いた文書の
/// 絶対パスが OS で違う）。名前は英数字と `_-.+` だけの区切りの間（JSON の文字の境や空白を越えない）
fn fold_dots(s: String) -> String {
    let mut s = s.replace("/./", "/");
    let mut from = 0;
    while let Some(i) = s[from..].find("/../").map(|i| i + from) {
        let j = s[..i].rfind('/').map_or(0, |j| j + 1);
        let seg = &s[j..i];
        let name = !seg.is_empty()
            && seg != ".."
            && seg != "."
            && seg
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_-.+".contains(c));
        if j > 0 && name {
            s.replace_range(j..i + 4, "");
            from = j - 1;
        } else {
            from = i + 1;
        }
    }
    s
}

/// 結果の指紋（断ったら `refused`）
pub(crate) fn outcome<T: serde::Serialize, E>(r: &Result<T, E>) -> String {
    match r {
        Ok(p) => digest(p),
        Err(_) => "refused".into(),
    }
}

/// 期待値の行を集めてファイルと比べる
pub(crate) struct Expect {
    name: &'static str,
    got: String,
    /// まとめている行（鍵・場合と結果の行・場合の数）
    part: Option<(String, String, usize)>,
}

impl Expect {
    pub(crate) fn new(name: &'static str) -> Expect {
        Expect {
            name,
            got: String::new(),
            part: None,
        }
    }

    /// 1 行（場合の名前と結果）
    pub(crate) fn line(&mut self, case: impl std::fmt::Display, result: impl std::fmt::Display) {
        self.flush();
        self.got.push_str(&format!("{case}: {result}\n"));
    }

    /// 続けて同じ鍵 key の場合を 1 行にまとめる（場合が多くて期待値のファイルが大きくなるとき）。行は
    /// 「鍵 (場合の数): 場合の名前と結果の行の指紋」
    pub(crate) fn part(
        &mut self,
        key: impl std::fmt::Display,
        case: impl std::fmt::Display,
        result: impl std::fmt::Display,
    ) {
        let key = key.to_string();
        if self.part.as_ref().is_some_and(|(k, ..)| *k != key) {
            self.flush();
        }
        let p = self.part.get_or_insert_with(|| (key, String::new(), 0));
        p.1.push_str(&format!("{case}: {result}\n"));
        p.2 += 1;
    }

    fn flush(&mut self) {
        if let Some((k, text, n)) = self.part.take() {
            self.got
                .push_str(&format!("{k} ({n}): {}\n", digest(&text)));
        }
    }

    /// ファイルと同じか（`LB_UPDATE_EXPECT=1` なら書く）。違えば違う最初の行を出して落とす
    pub(crate) fn check(mut self) {
        self.flush();
        let f = root().join(format!(
            "crates/lensbench-gui/tests/data/expect/{}.txt",
            self.name
        ));
        if std::env::var_os("LB_UPDATE_EXPECT").is_some() {
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(&f, &self.got).unwrap();
            return;
        }
        // Windows の autocrlf で改行が CRLF になっていても同じ
        let want = std::fs::read_to_string(&f)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        if self.got != want {
            let at = self.got.lines().zip(want.lines()).position(|(a, b)| a != b);
            let line = |s: &str, i: Option<usize>| {
                i.and_then(|i| s.lines().nth(i)).unwrap_or("").to_string()
            };
            panic!(
                "{} differs from the expected values ({} / {} lines; first: {:?} / {:?}). Read the change, then LB_UPDATE_EXPECT=1",
                f.display(),
                self.got.lines().count(),
                want.lines().count(),
                line(&self.got, at),
                line(&want, at),
            );
        }
    }
}

/// 群の id（入れ子・BS の口の先も、文書の並びの順）
pub(crate) fn group_ids(p: &lensbench_project::Project) -> Vec<String> {
    fn walk(bs: &[lensbench_project::Block], out: &mut Vec<String>) {
        for b in bs {
            match b {
                lensbench_project::Block::Group { id, blocks, .. } => {
                    out.push(id.clone());
                    walk(blocks, out);
                }
                lensbench_project::Block::Splitter { spec, .. } => {
                    for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        walk(l, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&p.blocks, &mut out);
    out
}

/// Windows の形の根（`\` の区切り）も、JSON の値の中と Debug の文字の中の両方で `ROOT` と `/` になる
#[test]
fn windows_paths_are_normalized() {
    let roots = ["C:\\w\\lb".to_string()];
    let file = "C:\\w\\lb\\examples\\a.zmx";
    let plain = norm(serde_json::to_string(&file).unwrap(), &roots);
    assert_eq!(plain, "\"ROOT/examples/a.zmx\"");
    let debug = norm(
        serde_json::to_string(&format!("{:?}", [file])).unwrap(),
        &roots,
    );
    assert_eq!(debug, "\"[\\\"ROOT/examples/a.zmx\\\"]\"");
}

/// Linux の畳まない絶対パス（`…/examples/projects/../../tests/…`）と、Windows の `std::path::absolute` が畳んだ
/// パスは同じ形になる。JSON の文字の境と `..` の続きは越えない
#[test]
fn dot_segments_fold_like_windows() {
    let linux = norm(
        serde_json::to_string("/w/lb/examples/projects/../../tests/a.zmx").unwrap(),
        &["/w/lb".to_string()],
    );
    let windows = norm(
        serde_json::to_string("C:\\w\\lb\\tests\\a.zmx").unwrap(),
        &["C:\\w\\lb".to_string()],
    );
    assert_eq!(linux, "\"ROOT/tests/a.zmx\"");
    assert_eq!(windows, linux);
    assert_eq!(fold_dots("\"../../a\"".into()), "\"../../a\"");
    assert_eq!(fold_dots("\"x/./y/../../z\"".into()), "\"x/../z\"");
}
