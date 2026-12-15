//! 試験の期待値（`tests/data/expect/<名前>.txt`）。文書の操作の結果を 1 行ずつ（場合の名前と、結果の文書の JSON の
//! 指紋）書き、ファイルと比べる。期待値は、組合せに当てて書き出した文書（前の当て方）と同じだった結果から作った。
//! 作り直すのは `LB_UPDATE_EXPECT=1`（違いを読んでから）

use lensbench_project::Project;
use std::path::{Path, PathBuf};

pub(super) fn root() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// 開いた文書（[`lensbench_docedit::doc_open::open`]）。開けなければ None
pub(super) fn open_file(f: &Path) -> Option<Project> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(f).ok()?).ok()?;
    lensbench_docedit::doc_open::open(&v, f.parent()?).ok()
}

/// フォルダ dirs（リポジトリの根から）の .json と、足すファイル extra の、名前（拡張子の無いファイル名）と開いた文書。
/// 名前の順。開けないものは飛ばす
pub(super) fn docs(dirs: &[&str], extra: &[&str]) -> Vec<(String, Project)> {
    let root = root();
    let mut files: Vec<PathBuf> = dirs
        .iter()
        .flat_map(|d| std::fs::read_dir(root.join(d)).unwrap())
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    files.extend(extra.iter().map(|f| root.join(f)));
    files
        .into_iter()
        .filter_map(|f| {
            let name = f.file_stem()?.to_string_lossy().into_owned();
            Some((name, open_file(&f)?))
        })
        .collect()
}

/// 例題と合成の系（`tests/data/doc_edit`、相対パスは例題の場所から）
pub(super) fn with_synthetic() -> Vec<(String, Project)> {
    let ex = root().join("examples/projects");
    let syn = root().join("crates/lensbench-docedit/tests/data/doc_edit");
    let mut files: Vec<PathBuf> = [&ex, &syn]
        .iter()
        .flat_map(|d| std::fs::read_dir(d).unwrap())
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort_by_key(|f| f.file_stem().map(|s| s.to_os_string()));
    files
        .into_iter()
        .filter_map(|f| {
            let v: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&f).ok()?).ok()?;
            let p = lensbench_docedit::doc_open::open(&v, &ex).ok()?;
            Some((f.file_stem()?.to_string_lossy().into_owned(), p))
        })
        .collect()
}

/// 値の指紋（JSON の文字の FNV-1a 64）。開くと相対パスは絶対になるので、リポジトリの根を `ROOT` に、区切りを `/` に
/// そろえてから（置いた場所・OS に依らない）
pub(super) fn digest<T: serde::Serialize>(v: &T) -> String {
    let at = serde_json::to_string(&root().display().to_string()).unwrap();
    let s = serde_json::to_string(v)
        .unwrap()
        .replace(at.trim_matches('"'), "ROOT")
        .replace("\\\\", "/");
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// 文書の操作の結果の指紋（断ったら `refused`）
pub(super) fn outcome(r: &Result<Project, String>) -> String {
    match r {
        Ok(p) => digest(p),
        Err(_) => "refused".into(),
    }
}

/// 期待値の行を集めてファイルと比べる
pub(super) struct Expect {
    name: &'static str,
    got: String,
}

impl Expect {
    pub(super) fn new(name: &'static str) -> Expect {
        Expect {
            name,
            got: String::new(),
        }
    }

    /// 1 行（場合の名前と結果）
    pub(super) fn line(&mut self, case: impl std::fmt::Display, result: impl std::fmt::Display) {
        self.got.push_str(&format!("{case}: {result}\n"));
    }

    /// 行の数
    pub(super) fn len(&self) -> usize {
        self.got.lines().count()
    }

    /// ファイルと同じか（`LB_UPDATE_EXPECT=1` なら書く）。違えば違う最初の行を出して落とす
    pub(super) fn check(self) {
        let f = root().join(format!(
            "crates/lensbench-docedit/tests/data/expect/{}.txt",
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

/// ブロックの要素（欄の写し）
pub(super) fn pick(b: &lensbench_project::Block) -> lensbench_docedit::combo::Block {
    lensbench_docedit::combo_from::block_of(&serde_json::to_value(b).unwrap()).unwrap()
}

/// 基本の経路の要素の id（入り切りで切った要素は空。組合せの `span_ids` と同じ）と要素
pub(super) fn chain(p: &Project) -> Vec<(String, lensbench_docedit::combo::Block)> {
    lensbench_project::rows::rows(p)
        .into_iter()
        .map(|r| {
            let id = if r.on() { r.id.clone() } else { String::new() };
            (id, pick(&r.block))
        })
        .collect()
}

/// 群の id（入れ子も、文書の並びの順）
pub(super) fn group_names(p: &Project) -> Vec<String> {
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
