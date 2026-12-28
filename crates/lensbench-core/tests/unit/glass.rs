//! `lensbench_core::glass` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use std::path::PathBuf;

use lensbench_core::glass::*;

/// 検索パスは引数の後に既定のフォルダ（入口が決める）。core は環境変数を読まない
#[test]
fn default_dirs_follow_the_arguments() {
    let none = PathBuf::from("/lensbench-no-such-glass-dir");
    set_default_dirs(vec![none.clone()]);
    let v = catalog_dirs(&[PathBuf::from("a")]);
    set_default_dirs(Vec::new());
    assert_eq!(v, [PathBuf::from("a"), none]);
    assert_eq!(catalog_dirs(&[]), Vec::<PathBuf>::new());
}
/// 文脈で渡したフォルダはその計算だけに効き、プロセスの既定より先に使う（外には漏れない）
#[test]
fn scoped_dirs_do_not_leak() {
    let a = PathBuf::from("/lensbench-scoped-a");
    let v = with_default_dirs(vec![a.clone()], || {
        lensbench_core::par::map(&[0, 1], |_| catalog_dirs(&[PathBuf::from("x")]))
    });
    assert!(
        v.iter().all(|d| d == &[PathBuf::from("x"), a.clone()]),
        "{v:?}"
    );
    assert!(!catalog_dirs(&[]).contains(&a));
}

/// 引いたガラスカタログの名前の記録: 見つからない名前、使い回した読み込み、並列の作業のスレッドの分も入り、
/// 内側の記録は外側にも入る
#[test]
fn recorded_catalog_names() {
    let dirs = [PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/glass")];
    let load = |n: &str| load_catalogs_shared(&[n.to_string()], &dirs).1.len();
    load("OHARA");
    let (inner, all) = recording_names(|| {
        load("OHARA");
        let names = ["SCHOTT", "NOT-THERE"];
        recording_names(|| lensbench_core::par::map(&names, |n| load(n))).1
    });
    let v = |s: &std::collections::BTreeSet<String>| s.iter().cloned().collect::<Vec<_>>();
    assert_eq!(v(&inner), ["NOT-THERE", "SCHOTT"]);
    assert_eq!(v(&all), ["NOT-THERE", "OHARA", "SCHOTT"]);
}
/// 名前@カタログ と、番号を付けた 名前@カタログ#2 は、表にあるそのカタログのガラスを引く
#[test]
fn qualified_names_resolve_by_catalog() {
    let txt = "NM TESTG 2 0 1.5 60 0 1\nCD 1.0 0.006 0.2 0.02 1.0 100\nTD 0 0 0 0 0 0 20\n";
    let mut t = parse_agf(txt, "TEST").unwrap();
    let missing = resolve_qualified(&mut t, ["TESTG@TEST", "TESTG@TEST#2", "TESTG@OTHER"], &[]);
    assert_eq!(t["TESTG@TEST"], t["TESTG"]);
    assert_eq!(t["TESTG@TEST#2"], t["TESTG"]);
    assert_eq!(missing, vec!["TESTG@OTHER".to_string()]);
}
/// NM の置き換えから除く印・状態と、OD の相対価格・耐性の等級（-1 は値なし）
#[test]
fn status_and_order_data() {
    let txt = "NM A 2 0 1.5 60 1 2 0\nCD 1.0 0.006 0.2 0.02 1.0 100\nOD 1.4 2 -1 3.2 1 1\n\
               NM B 2 0 1.5 60\nCD 1.0 0.006 0.2 0.02 1.0 100\nOD -1 -1 -1 -1 -1 -1\n\
               NM C 2 0 1.5 60 0 9\nCD 1.0 0.006 0.2 0.02 1.0 100\n";
    let t = parse_agf(txt, "T").unwrap();
    let (a, b, c) = (&t["A"], &t["B"], &t["C"]);
    assert!(a.no_substitute && !b.no_substitute && !c.no_substitute);
    assert_eq!((a.status, b.status, c.status), (Some(2), None, None));
    let pa = a.props.unwrap();
    assert_eq!(pa.cost(), Some(1.4));
    assert_eq!(
        pa.resist,
        Some([Some(2.0), None, Some(3.2), Some(1.0), Some(1.0)])
    );
    let pb = b.props.unwrap();
    assert_eq!((pb.cost(), pb.resist), (None, None));
    assert!(c.props.is_none());
    // 同梱のカタログの状態の欄は使わない
    let s = builtin::catalog("SCHOTT").unwrap();
    assert!(s.values().all(|g| g.status.is_none()));
}
#[test]
fn air_index_reasonable() {
    let n = air(0.5875618, 20.0, 1.0);
    assert!((n - 1.000271).abs() < 2e-6, "{n}");
}
#[test]
fn sellmeier_fictitious() {
    // 架空のガラス（Sellmeier 1）
    let txt = "NM TESTG 2 0 1.5 60 0 1\nCD 1.0 0.006 0.2 0.02 1.0 100\nTD 0 0 0 0 0 0 20\n";
    let g = parse_agf(txt, "TEST").unwrap();
    let g = &g["TESTG"];
    let l2: f64 = 0.5875618f64.powi(2);
    let expect = (1.0 + l2 / (l2 - 0.006) + 0.2 * l2 / (l2 - 0.02) + l2 / (l2 - 100.0)).sqrt();
    assert!((g.n(0.5875618, 20.0, 1.0) - expect).abs() < 1e-15);
}
/// 文字コードの判定: UTF-16（BOM）・UTF-8（BOM の有無）・Shift_JIS・Windows-1252
#[test]
fn decode_encodings() {
    let s = "NAME 試験レンズ\nCOMM 前玉\n";
    let mut u16le = vec![0xff, 0xfe];
    u16le.extend(s.encode_utf16().flat_map(|c| c.to_le_bytes()));
    let mut u16be = vec![0xfe, 0xff];
    u16be.extend(s.encode_utf16().flat_map(|c| c.to_be_bytes()));
    let mut u8bom = vec![0xef, 0xbb, 0xbf];
    u8bom.extend(s.as_bytes());
    let (sj, _, _) = encoding_rs::SHIFT_JIS.encode(s);
    for (b, e) in [
        (u16le, TextEncoding::Utf16),
        (u16be, TextEncoding::Utf16),
        (s.as_bytes().to_vec(), TextEncoding::Utf8),
        (u8bom, TextEncoding::Utf8),
        (sj.into_owned(), TextEncoding::ShiftJis),
    ] {
        assert_eq!(decode_text_enc(&b), (s.to_string(), e));
    }
    // Latin-1 の é（0xE9）単独は Shift_JIS として読めないので Windows-1252
    assert_eq!(
        decode_text_enc(b"COMM caf\xe9\n"),
        ("COMM café\n".to_string(), TextEncoding::Windows1252)
    );
    // ° µ ±（0xB0 0xB5 0xB1）は Shift_JIS では半角カナに読めるが、全角がなければ Windows-1252
    assert_eq!(
        decode_text_enc(b"COMM 5\xb0 1\xb5m \xb10.1\n"),
        ("COMM 5° 1µm ±0.1\n".to_string(), TextEncoding::Windows1252)
    );
}
/// 未対応の分散式・数として読めない欄は読込で誤り（以前は読込を通り、追跡で panic した）
#[test]
fn bad_formula_is_error() {
    let ok = "CD 1.0 0.006 0.2 0.02 1.0 100\n";
    for nm in [
        "NM G 99 0 1.5 60\n",
        "NM G 0 0 1.5 60\n",
        "NM G abc 0 1.5 60\n",
        "NM G 2.5 0 1.5 60\n",
    ] {
        let e = parse_agf(&format!("{nm}{ok}"), "T").unwrap_err();
        assert!(
            matches!(
                e,
                lensbench_core::Error::NotImplemented(_) | lensbench_core::Error::Invalid(_)
            ),
            "{nm}: {e}"
        );
    }
    let e = parse_agf("NM G 2 0 1.5 60\nCD 1.0 x 0.2\n", "T").unwrap_err();
    assert!(e.message().unwrap_or_default().contains("line 2"), "{e}");
    // 手で組んだ未対応の式は panic せず NaN
    let mut g = parse_agf(&format!("NM G 2 0 1.5 60\n{ok}"), "T")
        .unwrap()
        .remove("G")
        .unwrap();
    g.formula = 99;
    assert!(g.n_cat(0.55).is_nan());
}

/// AGF が読めなかったときは、ガラスが無いという誤りに読めなかった理由が出る
#[test]
fn xct01_unreadable_catalog_reason_reaches_missing_glass_error() {
    let d = std::env::temp_dir().join(format!("lb-xct01-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("BADCAT.AGF"), "NM G 99 0 1.5 60\nCD 1.0 0.006 0.2\n").unwrap();
    let zmx = d.join("s.zmx");
    std::fs::write(
        &zmx,
        "MODE SEQ\nUNIT MM X W X CM MR CPMR\nENPD 10\nGCAT BADCAT\nWAVM 1 0.55 1\nSURF 0\n  TYPE STANDARD\n  DISZ INFINITY\nSURF 1\n  TYPE STANDARD\n  CURV 0.01\n  DISZ 5\n  GLAS G 0 0 1.5 60 0 0 0 0 0 0\n  STOP\nSURF 2\n  TYPE STANDARD\n  DISZ 100\nSURF 3\n  TYPE STANDARD\n",
    )
    .unwrap();
    let e = lensbench_formats::zmx::load(&zmx)
        .unwrap_err()
        .message()
        .unwrap_or_default()
        .to_string();
    let _ = std::fs::remove_dir_all(&d);
    assert!(e.contains("is not in the catalogs"), "{e}");
    assert!(
        e.contains("BADCAT") && e.contains("dispersion formula 99"),
        "{e}"
    );
    // 日本語の表示: 添え書き（{why}）まで訳す
    crate::unit::i18n::ja();
    let ja = lensbench_core::i18n::translate(e.strip_prefix("invalid: ").unwrap_or(&e));
    assert!(
        ja.contains("ガラス G（面 1）がカタログにありません"),
        "{ja}"
    );
    assert!(
        ja.contains("（見つからない・読めなかったカタログ: BADCAT"),
        "{ja}"
    );
    assert!(
        ja.ends_with("環境変数 LENSBENCH_GLASSCAT で渡してください"),
        "{ja}"
    );
}
/// 屈折率の式の整数乗は決まった掛け算の並び（2 乗と掛け算）で、f64 と Jet3 が同じビット。指数が実行時の値でも
/// 数学ライブラリの pow に替わらない（OS で最後の 1 ビットが変わらない）
#[test]
fn index_powers_are_a_fixed_multiplication_chain() {
    use lensbench_core::jet::{powi, Jet3, Re};
    for x in [0.36, 1.21, 0.360_028_741_2, 2.937_104_55, 1e-3] {
        let x2 = x * x;
        let x4 = x2 * x2;
        assert_eq!(powi(x, 0), 1.0);
        assert_eq!(powi(x, 1).to_bits(), x.to_bits());
        assert_eq!(powi(x, 2).to_bits(), x2.to_bits());
        assert_eq!(powi(x, 3).to_bits(), (x * x2).to_bits());
        assert_eq!(powi(x, 5).to_bits(), (x * x4).to_bits());
        assert_eq!(powi(x, 6).to_bits(), (x2 * x4).to_bits());
        assert_eq!(powi(x, 7).to_bits(), ((x * x2) * x4).to_bits());
        assert_eq!(powi(x, -3).to_bits(), (1.0 / (x * x2)).to_bits());
        for n in -8..=8 {
            let n = std::hint::black_box(n);
            assert_eq!(
                Re::powi(Jet3::var(x), n).v().to_bits(),
                Re::powi(x, n).to_bits(),
                "{x} to the {n}"
            );
            assert_eq!(Re::powi(x, n).to_bits(), powi(x, n).to_bits());
        }
    }
}
/// 屈折率の式を Jet3 で呼ぶと、値は f64 と同じビット、1〜3 階の微分は差分（Richardson）と合う。分散式 1〜13・
/// 温度と気圧の換算・空気・モデルガラス
#[test]
fn jet_index_matches_f64_and_differences() {
    use lensbench_core::jet::{Jet3, Re};
    let derivs = |f: &dyn Fn(f64) -> f64, x: f64| -> [f64; 3] {
        let d = |h: f64| {
            let (m2, m1, f0, p1, p2) = (f(x - 2.0 * h), f(x - h), f(x), f(x + h), f(x + 2.0 * h));
            [
                (p1 - m1) / (2.0 * h),
                (p1 - 2.0 * f0 + m1) / (h * h),
                (p2 - 2.0 * p1 + 2.0 * m1 - m2) / (2.0 * h * h * h),
            ]
        };
        let (a, b, c) = (d(0.008), d(0.004), d(0.002));
        std::array::from_fn(|i| {
            let ab = (4.0 * b[i] - a[i]) / 3.0;
            let bc = (4.0 * c[i] - b[i]) / 3.0;
            (16.0 * bc - ab) / 15.0
        })
    };
    let check = |what: &str, f: &dyn Fn(f64) -> f64, j: &dyn Fn(Jet3) -> Jet3, l: f64| {
        let v = j(Jet3::var(l));
        assert_eq!(v.v().to_bits(), f(l).to_bits(), "{what} at {l}: value");
        let want = derivs(f, l);
        for (k, (a, b)) in v.d().iter().zip(want).enumerate() {
            let tol = [1e-7, 1e-5, 1e-3][k] * b.abs().max(1e-3);
            assert!(
                (a - b).abs() < tol,
                "{what} at {l}: derivative {}: {a} vs {b}",
                k + 1
            );
        }
    };
    let c = vec![1.0, 0.01, 0.2, 0.02, 0.5, 100.0, 0.001, 0.001, 0.001, 0.001];
    for formula in 1..=13 {
        for (t, p) in [(20.0, 1.0), (35.0, 0.9)] {
            let g = Glass {
                name: "G".into(),
                catalog: "T".into(),
                formula,
                c: c.clone(),
                td: [1e-6, 1e-8, 0.0, 1e-7, 1e-10, 0.2, 20.0],
                ld: None,
                it: Vec::new(),
                props: None,
                status: None,
                no_substitute: false,
            };
            for l in [0.6, 1.1] {
                check(
                    &format!("formula {formula} t {t} p {p}"),
                    &|x| g.n(x, t, p),
                    &|x| g.n_g(x, t, p),
                    l,
                );
            }
        }
    }
    for l in [0.45, 0.8, 1.5] {
        check("air", &|x| air(x, 25.0, 0.95), &|x| air(x, 25.0, 0.95), l);
        check(
            "model",
            &|x| model_index(1.6, 40.0, 0.01, x),
            &|x| model_index_g(1.6, 40.0, 0.01, x),
            l,
        );
    }
}

/// νd = 0 のモデルガラスは分散なし: どの波長でも nd で、nd だけが効く
#[test]
fn a_model_glass_without_dispersion() {
    for l in [0.4, 0.5876, 1.55] {
        assert_eq!(model_index(1.7, 0.0, 0.01, l), 1.7);
        assert_eq!(model_index_grad(1.7, 0.0, 0.01, l), [1.0, 0.0, 0.0]);
    }
}
