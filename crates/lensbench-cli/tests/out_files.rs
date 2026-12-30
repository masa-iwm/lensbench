//! システムの書き出し先: 形式は拡張子で決まり、読んでいるファイルを別の形で上書きしない。書けなければ成功と言わない

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const P17: &str = "examples/projects/P17_zoom_three_groups.json";
const A0: &str = "tests/refs/A0/system.zmx";
const C0: &str = "tests/refs/C0/system.zmx";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn command(args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_lensbench"));
    c.current_dir(root())
        .args(args)
        .env("LENSBENCH_GLASSCAT", root().join("tests/glass"));
    c
}

fn run(args: &[&str]) -> Output {
    command(args).output().unwrap()
}

/// 終了コードと標準エラー
fn code(o: &Output) -> (i32, String) {
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    (o.status.code().unwrap(), err)
}

/// 試験の間だけあるフォルダ
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("lb-out-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn at(&self, name: &str) -> String {
        self.0.join(name).display().to_string()
    }

    /// `from` の写し
    fn copy(&self, name: &str, from: &str) -> String {
        std::fs::copy(root().join(from), self.0.join(name)).unwrap();
        self.at(name)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 読んでいるプロジェクトを書き出し先にすると、計算の前に断り、ファイルは変わらない（直す前は .zmx やシステムの
/// ファイルに変わって、ブロック・状態・光束が失われた）
#[test]
fn a_project_is_not_overwritten_by_its_own_output() {
    let d = Dir::new("own");
    let p = &d.copy("p.json", P17)[..];
    // 書き方の違う同じパス
    let other = d.0.join(".").join("p.json").display().to_string();
    let before = std::fs::read(p).unwrap();
    let optimize = ["optimize", p, "--var", "1.c", "--iters", "1"];
    let cases: &[&[&str]] = &[
        &[&optimize[..], &["--out", p]].concat(),
        &[&optimize[..], &["--out", &other]].concat(),
        &[&optimize[..], &["--save", p]].concat(),
        &["tolerance", p, "--trials", "1", "--out", p],
        &["tolerance", p, "--trials", "1", "--results", p],
        &["tolerance", p, "--trials", "1", "--comp-csv", p],
        &["convert", p, "--out", p],
        &["make-thermal", p, "--temps", "40", "--out", p],
        &["zmx", p, "--out", p],
        &["elements", p, "--out", p],
        &["layout", p, "--out", p],
        &["report", p, "--out", p],
        &["drawing", p, "--out", p],
        &["spot", p, "--save", p],
    ];
    for c in cases {
        let (n, err) = code(&run(c));
        assert_eq!(n, 2, "{c:?}: {err}");
        assert!(std::fs::read(p).unwrap() == before, "{c:?} changed it");
    }
}

/// 結果を .zmx の上にも書かない。同じ形式のままの書き直しはできる
#[test]
fn a_zmx_is_rewritten_only_as_a_zmx() {
    let d = Dir::new("zmx");
    let z = &d.copy("a.zmx", A0)[..];
    let before = std::fs::read(z).unwrap();
    for c in [
        &["spot", z, "--save", z][..],
        &["zmx-beams", z, "--out", z],
        &["merge-states", z, C0, "--out", z],
    ] {
        let (n, err) = code(&run(c));
        assert!(
            n == 2 && err.contains("is the file being read"),
            "{c:?}: {err}"
        );
        assert!(std::fs::read(z).unwrap() == before, "{c:?} changed it");
    }
    let (n, err) = code(&run(&[
        "optimize", z, "--var", "1.c", "--iters", "1", "--out", z,
    ]));
    assert_eq!(n, 0, "{err}");
    let (n, err) = code(&run(&["info", z]));
    assert_eq!(n, 0, "{err}");
}

/// optimize・tolerance の --out も .json ならシステムファイル（直す前の optimize は .json にも .zmx の中身を書いた）。
/// ほかの拡張子は断る
#[test]
fn the_extension_chooses_the_format() {
    let d = Dir::new("ext");
    let optimize = ["optimize", A0, "--var", "1.c", "--iters", "2"];
    let tolerance = ["tolerance", C0, "--trials", "2"];
    let convert = ["convert", A0];
    let thermal = ["make-thermal", A0, "--temps", "40"];
    for (k, c) in [&optimize[..], &tolerance, &convert, &thermal]
        .iter()
        .enumerate()
    {
        let json = &d.at(&format!("{k}.json"))[..];
        let (n, err) = code(&run(&[c, &["--out", json][..]].concat()));
        assert_eq!(n, 0, "{c:?}: {err}");
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(json).unwrap()).unwrap();
        assert_eq!(v["format"], "lensbench-system", "{c:?}");
        let (n, err) = code(&run(&["info", json]));
        assert_eq!(n, 0, "{c:?}: {err}");
        let txt = &d.at(&format!("{k}.txt"))[..];
        let (n, err) = code(&run(&[c, &["--out", txt][..]].concat()));
        assert!(n == 2 && err.contains(".json or .zmx"), "{c:?}: {err}");
        assert!(!Path::new(txt).exists(), "{c:?}");
    }
    // 同じ最適化なら、どちらの形式でも同じシステム
    let (j, z) = (d.at("0.json"), d.at("0.zmx"));
    let (n, err) = code(&run(&[&optimize[..], &["--out", &z]].concat()));
    assert_eq!(n, 0, "{err}");
    let efl = |f: &str| -> f64 {
        let o = run(&["info", f, "--json"]);
        let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
        v["effl"].as_f64().unwrap()
    };
    assert!((efl(&j) - efl(&z)).abs() < 1e-9 && efl(&j) != efl(A0));
}

/// serve の save・write も、読み込んだプロジェクトの上には書かない
#[test]
fn serve_keeps_the_loaded_project() {
    use serde_json::json;
    let d = Dir::new("serve");
    let p = d.copy("p.json", P17);
    let before = std::fs::read(&p).unwrap();
    let sv = lensbench_engine::Session::new();
    let call = |m: &str, v: serde_json::Value| sv.call(m, &v, None).map(|_| ());
    call("load", json!({ "file": p })).unwrap();
    for m in ["save", "write"] {
        let e = call(m, json!({ "path": p })).unwrap_err();
        assert!(format!("{e:?}").contains("being read"), "{m}: {e:?}");
        assert!(std::fs::read(&p).unwrap() == before, "{m} changed it");
    }
    call("save", json!({ "path": d.at("s.json") })).unwrap();
    call("write", json!({ "path": d.at("s.zmx") })).unwrap();
}

/// 標準出力に書けない（空きが無い）と、切れた結果を成功と言わない。JSON でも表でも、結果の後に print する口でも
#[cfg(target_os = "linux")]
#[test]
fn an_output_that_can_not_be_written_fails() {
    for c in [
        &["info", A0, "--json"][..],
        &["info", A0],
        &["version"],
        &["plugins", "--json"],
        &["help", "--json"],
        &["verify", "tests/verify/a0_zernike.verify.json"],
    ] {
        let full = std::fs::File::options().write(true).open("/dev/full");
        let o = command(c).stdout(full.unwrap()).output().unwrap();
        let (n, err) = code(&o);
        assert_eq!(n, 3, "{c:?}: {err}");
        assert!(err.contains("the output can't be written"), "{c:?}: {err}");
        assert!(!err.contains("panicked"), "{c:?}: {err}");
    }
}
