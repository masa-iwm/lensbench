//! GUI の計算は serve と同じ口（[`lensbench_engine`] の `Session`）だけを通る、の確かめ。
//!
//! 画面のソース（試験を除く）が計算のクレートから使う物を 1 つずつ下の表で分ける。表に無い物を使うと落ちる
//! （計算を呼ぶなら serve の method にして下書きか本体の Worker で頼む。型・決まりだけなら表に足して分けを書く）。
//! 使わなくなった行も落ちる（表を今の使い方に保つ）。
//!
//! 分け:
//! - 口: serve と同じ口（`lensbench_engine` の `Session`）と、口に渡す型・返る型
//! - 型: 結果・設定・文書の値の型と、その読み書き（計算しない）
//! - 決まり: 入力の読み・名前・単位・合う合わないの判定・結果の書き出し。CLI・serve と同じ関数で、系を読まず光線を追わない
//! - 結果を並べる: 別々の文書（別の Session）の結果を合わせる。1 つの口の中ではできないので画面の側で行う
//! - 場の設定: 同じプロセスの計算の場の設定（キャッシュの場所・共有の置き場）。起動時と設定を変えたとき
//! - 枠: 下回りのもの（ファイルの置き場・言葉と訳・数の書き方・中断の印・拡張・メモリ）
//! - Web 版の置き場: 画面が共有の置き場から取った STEP をキャッシュに入れる（取るのは画面、測るのは `cad_step`）
//!
//! 文書の層（`lensbench_project`・`lensbench_docedit`）、描き手（`lensbench_draw`）、言葉（`lensbench_lang`）、
//! 部品（`lensbench_gui_base`・`lensbench_gui_kit`）、画面の中身（`lensbench_gui_model`）と計算の回し方
//! （`lensbench_gui_run`）は丸ごと使ってよい。この 2 つのクレートのソースも、画面と同じ表で確かめる。口のクレート
//! （`lensbench_engine`）は中に計算も持つので、丸ごとは通さない。

use std::collections::BTreeSet;
use std::path::Path;

/// 丸ごと使ってよいクレート
const LAYERS: &[&str] = &[
    "project",
    "docedit",
    "draw",
    "lang",
    "gui_base",
    "gui_model",
    "gui_run",
    "gui_kit",
    "gui",
    "browser",
];

/// 計算のクレートと口のクレートから使う物（道の頭。[`under`]）と分け
const USES: &[(&str, &str)] = &[
    // lensbench_engine: serve と同じ口（`Session` と、頼む型・答えの型・文書の番号・外のプロセスの口）
    ("lensbench_engine::Session", "口"),
    ("lensbench_engine::CallError", "口"),
    ("lensbench_engine::Request", "口"),
    ("lensbench_engine::Answer", "口"),
    ("lensbench_engine::Arrays", "口"),
    ("lensbench_engine::Layout3d", "口"),
    ("lensbench_engine::AnalyzeReq", "口"),
    ("lensbench_engine::BrowseReq", "口"),
    ("lensbench_engine::CatalogFillReq", "口"),
    ("lensbench_engine::DrawingReq", "口"),
    ("lensbench_engine::GetReq", "口"),
    ("lensbench_engine::LayoutReq", "口"),
    ("lensbench_engine::LayoutExportReq", "口"),
    ("lensbench_engine::LoadReq", "口"),
    ("lensbench_engine::LoadStep", "口"),
    ("lensbench_engine::LoadHistory", "口"),
    ("lensbench_engine::ReportReq", "口"),
    ("lensbench_engine::GuiErr", "口"),
    ("lensbench_engine::layout::NoteSel", "口"),
    ("lensbench_engine::layout::Pick", "口"),
    ("lensbench_engine::layout::View", "口"),
    ("lensbench_engine::global", "口"),
    ("lensbench_engine::session::global", "口"),
    ("lensbench_engine::serve::docs::DEFAULT_DOC", "口"),
    ("lensbench_engine::serve::docs::table", "口"),
    ("lensbench_engine::serve::gui::SCRIPT_PIPE", "口"),
    ("lensbench_engine::serve::gui::exit", "口"),
    ("lensbench_engine::serve::gui::host", "口"),
    ("lensbench_engine::serve::gui::host_scripts", "口"),
    ("lensbench_engine::serve::gui::on_exit", "口"),
    ("lensbench_engine::serve::gui::script_pipe", "口"),
    // 解析・引数の表、レポートの欄と注記の決まり（計算しない）
    ("lensbench_engine::analyses", "決まり"),
    ("lensbench_engine::params::analysis_args", "決まり"),
    ("lensbench_engine::params::plugin_params", "決まり"),
    ("lensbench_engine::session::views", "決まり"),
    ("lensbench_engine::layout::default_note_digits", "決まり"),
    ("lensbench_engine::report::check_analysis", "決まり"),
    ("lensbench_engine::report::plot::plot_svg", "決まり"),
    ("lensbench_engine::Extensions", "枠"),
    ("lensbench_engine::note_panic", "枠"),
    ("lensbench_engine::set_lens_list_cache_dir", "場の設定"),
    // lensbench_analysis
    ("lensbench_analysis::Typed", "型"),
    ("lensbench_analysis::defs::SpotOut", "型"),
    ("lensbench_analysis::defs::SpotPoints", "型"),
    // 図の記述（ツールキットに依らない）と、それを作る型つきの結果の読み方
    ("lensbench_analysis::figure::", "型"),
    ("lensbench_analysis::compare::align_params", "結果を並べる"),
    ("lensbench_analysis::compare::merge", "結果を並べる"),
    ("lensbench_analysis::compare::split_key", "結果を並べる"),
    ("lensbench_analysis::compare::distinct_name", "結果を並べる"),
    // lensbench_cad
    ("lensbench_cad::set_cad_cache_dir", "場の設定"),
    ("lensbench_cad::set_store", "場の設定"),
    ("lensbench_cad::Store", "場の設定"),
    ("lensbench_cad::store", "場の設定"),
    ("lensbench_cad::has_default_store", "場の設定"),
    ("lensbench_cad::coat_remote::install", "場の設定"),
    ("lensbench_cad::cad_cache_dir", "Web 版の置き場"),
    ("lensbench_cad::cad_cache_find", "Web 版の置き場"),
    ("lensbench_cad::cad_cache_path", "Web 版の置き場"),
    ("lensbench_cad::detail::gzip", "Web 版の置き場"),
    ("lensbench_cad::detail::gunzip", "Web 版の置き場"),
    // lensbench_catalog
    ("lensbench_catalog::step::StepSize", "型"),
    // 絞り込み（serve の catalog_search の specs・fits と同じ判定を、読んだ一覧の上で）
    ("lensbench_catalog::spec::fits_row", "決まり"),
    ("lensbench_catalog::spec::fits_range", "決まり"),
    ("lensbench_catalog::spec::FIT_TOL", "決まり"),
    ("lensbench_catalog::spec::SpecFilter", "決まり"),
    ("lensbench_catalog::spec::row_category", "決まり"),
    ("lensbench_catalog::spec::spec_unit", "決まり"),
    ("lensbench_catalog::spec::REST_KEYS", "決まり"),
    // 品ページの文字から仕様の値を読む・測った値と突き合わせる（未完の品を補う窓）
    ("lensbench_catalog::fill::PageRead", "型"),
    ("lensbench_catalog::fill::FillFrom", "型"),
    ("lensbench_catalog::fill::SpecValues", "型"),
    ("lensbench_catalog::fill::SpecCmp", "型"),
    ("lensbench_catalog::fill::read_page", "決まり"),
    ("lensbench_catalog::fill::page_frame", "決まり"),
    ("lensbench_catalog::fill::spec_check", "決まり"),
    ("lensbench_catalog::fill::spec_glass_diameter", "決まり"),
    // lensbench_design
    ("lensbench_design::dls_spec::OptimizeParams", "型"),
    ("lensbench_design::dls_spec::read", "決まり"),
    ("lensbench_design::montecarlo::Dist", "型"),
    ("lensbench_design::tol_spec::TolSpec", "型"),
    ("lensbench_design::tol_report::", "型"),
    ("lensbench_design::tolerance::ToleranceReport", "型"),
    ("lensbench_design::montecarlo::LensTol", "型"),
    ("lensbench_design::tol_spec::Face", "型"),
    ("lensbench_design::tolerance::LensGeom", "型"),
    // 書いていない公差の値（組・メーカーの公差から決まる。設定とレンズの形の値だけで決まり、系は読まない）
    ("lensbench_design::tol_spec::preset", "決まり"),
    ("lensbench_design::tolerance::ALL", "決まり"),
    ("lensbench_design::tolerance::LensDefaults", "決まり"),
    ("lensbench_design::tolerance::read_spec", "決まり"),
    ("lensbench_design::views::", "型"),
    ("lensbench_design::swap::SwapSpec", "型"),
    ("lensbench_design::swap::SwapReply", "型"),
    ("lensbench_design::swap::SwapResult", "型"),
    ("lensbench_design::swap::SwapCand", "型"),
    ("lensbench_design::swap::SwapPart", "型"),
    // ガラスの近さの式（ガラスの置き換えと同じ。候補の nd・νd だけで決まり、系は読まない）
    ("lensbench_design::glass_sub::Closeness", "決まり"),
    // 近い実在のガラスの答え（解析 glass-near の出力の形）
    ("lensbench_design::glass_near::NearGlass", "型"),
    ("lensbench_design::glass_near::NearOut", "型"),
    ("lensbench_design::glass_sub::RESIST_NAMES", "決まり"),
    ("lensbench_design::glass_sub::STATUS_NAMES", "決まり"),
    // 補正の CSV（CLI の tolerance --comp-csv と同じ書き出し）
    ("lensbench_design::tolerance::compensators_csv", "決まり"),
    // 差し替え探索の結果の行を文書の操作にする（swap --write と同じ置き方。系は読まない）
    ("lensbench_design::swap::is_ideal_lens", "決まり"),
    ("lensbench_design::swap::pair_gap_var", "決まり"),
    ("lensbench_design::swap::placed_blocks", "決まり"),
    // 間隔・物体距離を基本と状態のどこに書くか（swap --write と同じ。文書だけを読む）
    ("lensbench_design::swap_write::Written", "決まり"),
    ("lensbench_design::swap_write::holds", "決まり"),
    ("lensbench_design::swap_write::follows_base", "決まり"),
    ("lensbench_design::swap_write::object_length", "決まり"),
    ("lensbench_design::swap_write::object_writes", "決まり"),
    // lensbench_core
    ("lensbench_core::pupil::Apodization", "型"),
    ("lensbench_core::system::", "型"),
    ("lensbench_core::surface::SurfType", "型"),
    ("lensbench_core::scatter::", "型"),
    ("lensbench_core::zpl_solve::Macro", "型"),
    ("lensbench_core::history::History", "型"),
    ("lensbench_core::thermal::ThermalSpec", "型"),
    ("lensbench_core::error::code", "型"),
    ("lensbench_core::glass::DIRS_HINT", "決まり"),
    ("lensbench_core::Error", "型"),
    ("lensbench_core::Result", "型"),
    ("lensbench_core::edit::surf_type_parse", "決まり"),
    ("lensbench_core::solves::", "決まり"),
    ("lensbench_core::freeform::is_freeform", "決まり"),
    // マクロの文の誤りを編集中に示す（読むだけで走らせない）
    ("lensbench_core::zpl::Program::parse", "決まり"),
    // ガラスのファイルの文字の読み方（モデルガラスに置き換えた写しを作る）
    ("lensbench_core::glass::decode_text", "決まり"),
    // 同梱のガラスの名前（同梱のカタログから取ったガラスを知らせる）
    ("lensbench_core::glass::builtin::FILES", "決まり"),
    // 材料の字の読み書き（種類と直接指定の数）
    ("lensbench_core::material::Material", "型"),
    // 文書のガラスカタログに無いガラスの名前（名前@カタログ）
    ("lensbench_core::glass::qualified", "決まり"),
    ("lensbench_core::glass::base_name", "決まり"),
    ("lensbench_core::vfs", "枠"),
    ("lensbench_core::i18n::", "枠"),
    ("lensbench_core::text::", "枠"),
    ("lensbench_core::par::", "枠"),
    ("lensbench_core::ext::", "枠"),
    ("lensbench_core::mem", "枠"),
    ("lensbench_core::LockExt", "枠"),
    ("lensbench_core::sync::LockExt", "枠"),
    ("lensbench_core::VERSION", "枠"),
    ("lensbench_core::init_from_env", "枠"),
];

/// 道 `p` が表の行 `head` の物か、その中の物か（`::` で終わる行はその中の全部。名前の途中までの一致は数えない）
fn under(p: &str, head: &str) -> bool {
    p.strip_prefix(head)
        .is_some_and(|r| head.ends_with("::") || r.is_empty() || r.starts_with("::"))
}

/// `#[cfg(test)]` の付いた項目（次の `;` か、次の `{` から対の `}` まで）を除く
fn strip_tests(s: &str) -> String {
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
fn paths(s: &str) -> Vec<String> {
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

fn sources(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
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

#[test]
fn gui_computes_only_through_the_serve_api() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&src, &mut files);
    sources(&src.join("../../lensbench-gui-model/src"), &mut files);
    sources(&src.join("../../lensbench-gui-run/src"), &mut files);
    files.sort();
    let mut bad = BTreeSet::new();
    let mut used = BTreeSet::new();
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap();
        // 行の注釈（`//`・`///`・`//!`）は道に数えない
        let code: String = text
            .lines()
            .map(|l| l.find("//").map_or(l, |i| &l[..i]))
            .collect::<Vec<_>>()
            .join("\n");
        for p in paths(&strip_tests(&code)) {
            let krate = p
                .trim_start_matches("lensbench_")
                .split("::")
                .next()
                .unwrap();
            if LAYERS.contains(&krate) {
                continue;
            }
            match USES.iter().find(|(head, _)| under(&p, head)) {
                Some((head, _)) => {
                    used.insert(*head);
                }
                None => {
                    let at = f.strip_prefix(&src).unwrap_or(f).display();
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
    let stale: Vec<&str> = USES
        .iter()
        .map(|(h, _)| *h)
        .filter(|h| !used.contains(h))
        .collect();
    assert!(stale.is_empty(), "使っていない行（表から消す）: {stale:?}");
}

/// 口のクレートの中の計算を直に呼ぶ道は表に無い
#[test]
fn engine_internals_are_not_the_api() {
    let listed = |p: &str| USES.iter().any(|(h, _)| under(p, h));
    assert!(listed("lensbench_engine::Session::with_scope"));
    for p in [
        "lensbench_engine::browse::step_size",
        "lensbench_engine::session::snapshot",
        "lensbench_engine::SessionInner",
    ] {
        assert!(!listed(p), "{p}");
    }
}

#[test]
fn paths_are_read_from_use_lists_and_calls() {
    let s = "use lensbench_design::swap::{pair_gap_var, placed_blocks as pb};\n\
             let x = lensbench_cad::detail::gzip(&b); my_lensbench_x::y();";
    assert_eq!(
        paths(s),
        [
            "lensbench_design::swap::pair_gap_var",
            "lensbench_design::swap::placed_blocks",
            "lensbench_cad::detail::gzip",
        ]
    );
    let t = "a\n#[cfg(test)]\nmod tests { fn f() { lensbench_x::y(); } }\nb\n#[cfg(test)]\nuse lensbench_z;\nc";
    assert_eq!(strip_tests(t), "a\n\nb\n\nc");
}
