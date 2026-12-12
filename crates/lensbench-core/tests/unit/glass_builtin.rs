//! `lensbench_core::glass::builtin` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use std::path::PathBuf;

use lensbench_core::glass::builtin::*;

/// 同梱の AGF は読めて、基準の系のガラス（N-BK7・F2・N-SK16・N-LAK9・S-FSL5）を含む
#[test]
fn gux01_builtin_catalogs_parse_and_cover_common_glasses() {
    for (f, t) in FILES {
        let g = lensbench_core::glass::parse_agf(t, f.trim_end_matches(".AGF")).unwrap();
        assert!(g.len() > 100, "{f}: {}", g.len());
    }
    let s = catalog("schott").unwrap();
    let o = catalog("OHARA").unwrap();
    for n in ["N-BK7", "F2", "N-SK16", "N-LAK9"] {
        assert!(s.contains_key(n), "{n}");
    }
    assert!(o.contains_key("S-FSL5"));
    assert!(catalog("HOYA").is_none());
    let n = s["N-BK7"].index(0.5875618, 20.0, 1.0, false);
    assert!((n - 1.5168).abs() < 2e-5, "{n}");
}

/// フォルダに無いカタログだけ同梱から取り、取ったガラスを知らせる
#[test]
fn cli31_fallback_and_note() {
    let none = [PathBuf::from("/lensbench-no-such-glass-dir")];
    let names = vec!["SCHOTT".to_string(), "OHARA".to_string()];
    let (g, missing) = lensbench_core::glass::load_catalogs_shared(&names, &none);
    assert!(missing.is_empty(), "{missing:?}");
    assert!(g.contains_key("N-BK7") && g.contains_key("S-FSL5"));
    let (_, missing) = lensbench_core::glass::load_catalogs_shared(&["HOYA".into()], &none);
    assert_eq!(missing, ["HOYA"]);
    assert_eq!(used_catalogs(&names, &none), names);
    assert_eq!(
        used_glasses(&["N-BK7", "AIR", "n-bk7", ""], &names, &none),
        ["N-BK7"]
    );
    let t = note(&["S-FSL5"], &names, &none).unwrap();
    assert!(t.contains("S-FSL5") && t.contains("--glass-dir"), "{t}");
    assert!(note(&["AIR"], &names, &none).is_none());
    // フォルダにある SCHOTT は同梱のものではない
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/glass");
    if dir.join("SCHOTT.AGF").is_file() || dir.join("schott.agf").is_file() {
        assert!(used_glasses(&["N-BK7"], &names, &[dir]).is_empty());
    }
}

/// 同梱のカタログの ΔPgF（ED の 4 番目）は分散式から出した値と合う: PgF = (n_g − n_F) / (n_F − n_C) からメーカーの
/// 正常線（SCHOTT 0.6438 − 0.001682 νd、OHARA 0.6415 − 0.001618 νd）を引いた値と 0.0035 以内。元データの桁の誤り
/// （SF6G05 の 0.108）と θgF そのものの値（L-BAL43 の 0.5415）は、生成のときに分散式の値へ置き換えている
#[test]
fn builtin_dpgf_matches_the_dispersion_formula() {
    let (g, f, d, c) = (0.435835, 0.486134, 0.5875618, 0.656273);
    let mut n_checked = 0;
    for (cat, a, b) in [("SCHOTT", 0.6438, 0.001682), ("OHARA", 0.6415, 0.001618)] {
        let gs = catalog(cat).unwrap();
        for (name, gl) in gs.iter() {
            let Some(p) = gl.props else { continue };
            let (ng, nf, nd, nc) = (gl.n_cat(g), gl.n_cat(f), gl.n_cat(d), gl.n_cat(c));
            let vd = (nd - 1.0) / (nf - nc);
            let want = (ng - nf) / (nf - nc) - (a - b * vd);
            assert!(
                (p.dpgf - want).abs() <= 0.0035,
                "{cat} {name}: ΔPgF {} vs {want} from the formula",
                p.dpgf
            );
            n_checked += 1;
        }
    }
    assert!(n_checked > 300, "{n_checked}");
    let s = catalog("SCHOTT").unwrap();
    let o = catalog("OHARA").unwrap();
    let dp = |g: &lensbench_core::glass::Glass| g.props.unwrap().dpgf;
    assert!(
        (dp(&s["SF6G05"]) - 0.0108).abs() < 1e-4,
        "{}",
        dp(&s["SF6G05"])
    );
    assert!(
        (dp(&o["L-BAL43"]) + 0.0033).abs() < 1e-4,
        "{}",
        dp(&o["L-BAL43"])
    );
}
