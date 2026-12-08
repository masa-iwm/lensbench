// ビルドの身元（コミット・未コミットの変更・プロファイル・対象）を、組み立ての補助（build.rs）から JSON の文字列にして
// rustc の環境変数 LENSBENCH_BUILD_INFO に渡す。lensbench-py と lensbench-cli の build.rs が include! する（クレートではない）。
// 読む側は lensbench_core::build_info。
//
// コミットは LENSBENCH_BUILD_COMMIT があればその値（git の無い所で組むとき。未コミットの変更は「不明」）、無ければ
// build.rs のある作業フォルダの git の HEAD（非公開リポジトリで組めば非公開のコミット）。git も無ければ不明（null）。
// 組み直しの条件: HEAD・指す ref、と組まれるソース（作業フォルダの crates・public/crates・py の各クレートの src・lang・
// Cargo.toml・build.rs と Cargo.lock）。ソースを見るのは
// 未コミットの変更の印を古いままにしないため（HEAD だけ見ると、コミットの後に手で変えて組み直した版が「変更なし」になる）。
// ソースが変わればどのみちこのクレートは組み直しになるので、余計に組み直すのは試験に関わらない所（GUI など）を変えたときだけ。

fn build_info_git(dir: &std::path::Path, args: &[&str]) -> Option<String> {
    let o = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn build_info_json() -> String {
    let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let git = |a: &[&str]| build_info_git(&manifest, a);
    println!("cargo:rerun-if-env-changed=LENSBENCH_BUILD_COMMIT");
    let given = std::env::var("LENSBENCH_BUILD_COMMIT").ok().filter(|s| !s.is_empty());
    let (commit, dirty) = match given {
        Some(c) => (Some(c), None),
        None => {
            let c = git(&["rev-parse", "HEAD"]);
            let d = c.as_ref().map(|_| {
                git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty())
            });
            (c, d)
        }
    };
    if let (Some(dir), Some(top)) = (git(&["rev-parse", "--absolute-git-dir"]), git(&["rev-parse", "--show-toplevel"])) {
        let dir = std::path::Path::new(&dir);
        // 無いファイルを挙げると毎回組み直しになる（packed-refs は無いことがあり、ref は packed-refs に入っていることがある）
        let mut watch = vec![dir.join("HEAD"), dir.join("packed-refs")];
        if let Some(r) = git(&["symbolic-ref", "-q", "HEAD"]) {
            watch.push(dir.join(r));
        }
        // クレートごとに組まれる中身（src・lang・Cargo.toml・build.rs）だけを見る。フォルダを丸ごと見ると、試験の
        // __pycache__ や wheel の前に py/ へ写す .py でも組み直しになる
        let top = std::path::Path::new(&top);
        let mut crates = vec![top.join("py")];
        for d in ["crates", "public/crates"] {
            if let Ok(rd) = std::fs::read_dir(top.join(d)) {
                let mut v: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
                v.sort();
                crates.extend(v);
            }
        }
        for c in &crates {
            for f in ["src", "lang", "Cargo.toml", "build.rs"] {
                watch.push(c.join(f));
            }
        }
        watch.push(top.join("Cargo.lock"));
        watch.push(top.join("public/Cargo.lock"));
        for p in watch.iter().filter(|p| p.exists()) {
            println!("cargo:rerun-if-changed={}", p.display());
        }
    }
    // プロファイルは target/<プロファイル>/build/<クレート>/out の <プロファイル>（PROFILE は release・debug の 2 つしか無い）
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap_or_default());
    let profile = out
        .ancestors()
        .skip_while(|p| p.file_name().is_none_or(|n| n != "build"))
        .nth(1)
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned());
    // target-cpu は RUSTFLAGS（-C target-cpu=…）で決めたときだけ（無ければ対象の既定）
    let flags = std::env::var("CARGO_ENCODED_RUSTFLAGS").unwrap_or_default();
    let flags: Vec<&str> = flags.split('\u{1f}').collect();
    let mut cpu = None;
    for (i, f) in flags.iter().enumerate() {
        let v = f.strip_prefix("-C").map(str::trim_start).unwrap_or(f);
        let v = if v.is_empty() { flags.get(i + 1).copied().unwrap_or_default() } else { v };
        if let Some(c) = v.strip_prefix("target-cpu=") {
            cpu = Some(c.to_string());
        }
    }
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let rustc = std::process::Command::new(rustc)
        .arg("-V")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let s = |v: Option<String>| v.map_or("null".to_string(), |x| format!("{x:?}"));
    format!(
        "{{\"commit\":{},\"dirty\":{},\"profile\":{},\"target\":{},\"target_cpu\":{},\"rustc\":{}}}",
        s(commit),
        dirty.map_or("null".to_string(), |d| d.to_string()),
        s(profile),
        s(std::env::var("TARGET").ok()),
        s(cpu),
        s(rustc),
    )
}

fn emit_build_info() {
    println!("cargo:rustc-env=LENSBENCH_BUILD_INFO={}", build_info_json());
}
