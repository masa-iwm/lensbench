//! 試験の期待値（`tests/data/expect/<名前>.txt`）。GUI の編集の結果を 1 行ずつ（場合の名前と、結果の文書の JSON の
//! 指紋）書き、ファイルと比べる。期待値は、組合せに当てて書き出した文書（前の当て方）と同じだった結果から作った。
//! 作り直すのは `LB_UPDATE_EXPECT=1`（違いを読んでから）。形は lensbench-docedit の試験の期待値と同じ

use std::path::PathBuf;

/// リポジトリの根（public/）
pub(crate) fn root() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// 値の指紋（JSON の文字の FNV-1a 64）。開くと相対パスは絶対になるので、リポジトリの根を `ROOT` に、区切りを `/` に
/// そろえてから（置いた場所・OS に依らない）。値が Debug の文字（`format!("{:?}")`）なら、その中のパスは Debug で
/// 1 度、JSON でもう 1 度エスケープされている（Windows の `\` は `\\\\` になる）ので、その形もそろえる
pub(crate) fn digest<T: serde::Serialize>(v: &T) -> String {
    let raw = root();
    let mut roots = vec![raw.display().to_string()];
    if let Ok(c) = raw.canonicalize() {
        roots.push(c.display().to_string());
    }
    let s = norm(serde_json::to_string(v).unwrap(), &roots);
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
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

/// JSON の文字 s の中の根 roots を `ROOT` に、区切りを `/` に
fn norm(mut s: String, roots: &[String]) -> String {
    for r in roots {
        let json = serde_json::to_string(r).unwrap();
        let debug = serde_json::to_string(&format!("{r:?}")).unwrap();
        // 長い形（Debug の後に JSON）から
        for at in [&debug[3..debug.len() - 3], json.trim_matches('"')] {
            s = s.replace(at, "ROOT");
        }
    }
    s.replace("\\\\\\\\", "/").replace("\\\\", "/")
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
