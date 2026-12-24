//! アプリ版に同梱する見本（例題の組合せ・プロジェクトとそのレンズ、tests/refs の系、公開用ガラス）。
//! 一覧は build.rs が作る。開くときに設定の隣（無ければ一時フォルダ）の `samples` に書き出して開く。
//! Web 版は lensbench-web が同じものを置き場に入れて `Args::samples` で渡すので、ここは空

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

include!(concat!(env!("OUT_DIR"), "/samples.rs"));

static BASE: OnceLock<PathBuf> = OnceLock::new();

/// 起動時に 1 回: 書き出す先 `base/samples`（base は設定のフォルダ。無ければ一時フォルダ）
pub(crate) fn install(base: Option<PathBuf>) {
    let d = base
        .unwrap_or_else(|| std::env::temp_dir().join("lensbench"))
        .join("samples");
    let _ = BASE.set(d);
}

fn base() -> PathBuf {
    BASE.get()
        .cloned()
        .unwrap_or_else(|| std::env::temp_dir().join("lensbench").join("samples"))
}

/// 見本の一覧（書き出した先のパス）。並びは Web 版と同じ: 組合せ・プロジェクト・tests/refs の系
pub(crate) fn list() -> Vec<String> {
    list_in(&base())
}

fn list_in(base: &Path) -> Vec<String> {
    FILES
        .iter()
        .map(|f| f.0)
        .filter(|p| {
            ((p.starts_with("examples/combos/") || p.starts_with("examples/projects/"))
                && p.ends_with(".json"))
                || p.ends_with("/system.zmx")
        })
        .map(|p| base.join(p).display().to_string())
        .collect()
}

/// 見本の全ファイルを書き出す（中身が同じなら書かない）。書けたら (ガラスのフォルダ, レンズのカタログのフォルダ)
pub(crate) fn extract() -> Result<(String, Vec<String>), String> {
    extract_to(&base())
}

fn extract_to(base: &Path) -> Result<(String, Vec<String>), String> {
    for (rel, b) in FILES {
        let p = base.join(rel);
        if std::fs::read(&p).is_ok_and(|x| x == *b) {
            continue;
        }
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        std::fs::write(&p, b).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    Ok((
        base.join("tests/glass").display().to_string(),
        lens_dirs(base),
    ))
}

/// 見本のレンズカタログのフォルダ。.zmx はメーカーのフォルダの親でまとめて読めるが、.json のカタログ（カメラ・光源・
/// 機構部品・ステージ）は置いてあるフォルダしか読まれないので、それも並べる
fn lens_dirs(base: &Path) -> Vec<String> {
    let all = Path::new("examples/lenses");
    let mut v = vec![all];
    let json = FILES.iter().map(|(p, _)| Path::new(p));
    let json = json.filter(|p| p.extension() == Some("json".as_ref()));
    for d in json.filter_map(Path::parent) {
        if d.parent() == Some(all) && !v.contains(&d) {
            v.push(d);
        }
    }
    v.iter()
        .map(|d| base.join(d).display().to_string())
        .collect()
}

/// このパスが同梱の見本か（開く前に書き出す）。利用者が書き出し先の `samples` に置いた自分のファイルは見本でない
/// （見本のフォルダを設定に足すと、カタログの一覧を全部読み直すことになる）
pub(crate) fn is_sample(f: &str) -> bool {
    is_sample_in(Path::new(f), &base())
}

fn is_sample_in(f: &Path, base: &Path) -> bool {
    f.strip_prefix(base)
        .is_ok_and(|r| FILES.iter().any(|(p, _)| Path::new(p) == r))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_bundled_and_extract() {
        let d = std::env::temp_dir().join(format!("lb-samples-{}", std::process::id()));
        let l = list_in(&d);
        // 組合せ・プロジェクト・Cooke トリプレット（A0）が入っている
        assert!(l.iter().any(|f| f.contains("examples/combos/")), "{l:?}");
        assert!(
            l.iter().any(|f| f.ends_with("P8_catalog_two.json")),
            "{l:?}"
        );
        assert!(l.iter().any(|f| f.ends_with("A0/system.zmx")), "{l:?}");
        assert!(l.iter().all(|f| is_sample_in(Path::new(f), &d)));
        assert!(!is_sample_in(&d.join("mine.json"), &d));
        assert!(!is_sample_in(&d.join("examples/projects/mine.json"), &d));
        let (g, lens) = extract_to(&d).unwrap();
        assert!(Path::new(&g).join("SCHOTT.AGF").is_file());
        assert!(lens.iter().all(|d| Path::new(d).is_dir()));
        // カメラ・光源・機構部品・ステージの .json も登録したフォルダから読める
        let dirs: Vec<PathBuf> = lens.iter().map(PathBuf::from).collect();
        let json = lensbench_project::catalog_json_files(&dirs);
        for n in ["devices.json", "parts.json", "stages.json"] {
            assert!(json.iter().any(|p| p.ends_with(n)), "{n}: {json:?}");
        }
        assert!(l.iter().all(|f| Path::new(f).is_file()));
        // 2 回目は書かずに通る
        extract_to(&d).unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }
}
