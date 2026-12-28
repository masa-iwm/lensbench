//! カタログに無いガラスで開けなかった系を、モデルガラスで代用して開く

use lensbench_core::catalog::DIRS_HINT as LENS_DIRS;
use lensbench_core::glass::DIRS_HINT as GLASS_DIRS;
use lensbench_gui_base::i18n::{is_ja, tr};
use lensbench_project::notices::GlassStandIn;
use lensbench_project::MediumSpec;

/// 計算の側の誤りの文を今の言語にし、CLI・serve・Python のカタログのフォルダの渡し方を、画面で足す所に替える
pub fn screen_words(e: &str) -> String {
    let glasses = tr("(add glass catalogs in File > Catalog folders…)");
    let lenses = tr("(add lens catalogs in File > Catalog folders…)");
    let gap = if is_ja() { "" } else { " " };
    [(GLASS_DIRS, glasses), (LENS_DIRS, lenses)]
        .into_iter()
        .fold(lensbench_core::i18n::tr(e), |t, (hint, here)| {
            t.replace(&*lensbench_core::i18n::tr(hint), &format!("{gap}{here}"))
        })
        .replace(
            "（カタログを追加: add_glasses・add_glass_catalogs）",
            glasses,
        )
        .replace(
            " (add catalogs: add_glasses, add_glass_catalogs)",
            &format!(" {glasses}"),
        )
}

/// エラーの文から、カタログに無いガラスの名前（「ガラス N-SK16（面 1）がカタログにありません」、英語の表示では
/// "glass N-SK16 (surface 1) is not in the catalogs"・"no glass XYZ9 (…)" など）
fn missing_glass_name(e: &str) -> Option<String> {
    let word = "ガラス ";
    if let Some(i) = e.find(word) {
        let rest = &e[i + word.len()..];
        let end = rest.find(['（', ' ', '）'])?;
        let tail = &rest[end..];
        return [
            "がカタログにありません",
            "がありません",
            "がカタログにない",
            "がない",
        ]
        .iter()
        .any(|t| tail.contains(t))
        .then(|| rest[..end].to_string());
    }
    // 「glass 名前 (surface 1) is not in the catalogs」は終わりの句の手前から探す（前置きのファイル名に
    // glass があっても取り違えない）。「no glass 名前 (…)」は no glass の後
    let (i, len) = match e.find(" is not in the catalogs") {
        Some(k) => (e[..k].rfind("glass ")?, "glass ".len()),
        None => (e.find("no glass ")?, "no glass ".len()),
    };
    let rest = &e[i + len..];
    let end = rest.find([' ', '(', ')']).unwrap_or(rest.len());
    (end > 0).then(|| rest[..end].to_string())
}

/// 開けなかった系の誤り（文 e と符号 code）から、カタログに無いガラスの名前（符号が別の種類なら None）
pub fn missing_glass_of(e: &str, code: Option<&str>) -> Option<String> {
    if code.is_some_and(|c| c != lensbench_core::error::code::GLASS_NOT_FOUND) {
        return None;
    }
    missing_glass_name(e)
}

/// .zmx の GLAS の行のうち names のガラスを、行にある nd・νd のモデルガラス（___BLANK、ソルブ 1）に替える。
/// 替えたガラスと入れたモデルガラス（同じ組は 1 つ。nd が無い行は替えない）
pub fn model_glass_zmx(text: &str, names: &[String]) -> (String, Vec<GlassStandIn>) {
    let mut done: Vec<GlassStandIn> = Vec::new();
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let t: Vec<&str> = line.split_whitespace().collect();
        let hit = t.first() == Some(&"GLAS")
            && t.get(1)
                .is_some_and(|n| names.iter().any(|x| x.eq_ignore_ascii_case(n)))
            && t.get(2) != Some(&"2")
            && t.get(4)
                .and_then(|x| x.parse::<f64>().ok())
                .is_some_and(|nd| nd > 1.0);
        if hit {
            let mut u: Vec<String> = t.iter().map(|x| x.to_string()).collect();
            let num = |k: usize| t.get(k).and_then(|x| x.parse().ok()).unwrap_or(0.0);
            let (nd, vd, dpgf) = (num(4), num(5), num(6));
            let g = GlassStandIn {
                glass: u[1].clone(),
                medium: MediumSpec::from_text(&format!("{nd},{vd},{dpgf}")),
            };
            if !done.contains(&g) {
                done.push(g);
            }
            u[1] = "___BLANK".into();
            u[2] = "1".into();
            let indent = &line[..line.len() - line.trim_start().len()];
            out.push_str(indent);
            out.push_str(&u.join(" "));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    (out, done)
}
