//! `lensbench_core::i18n` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::i18n::*;

/// 計算のクレートの訳の表（プログラムでは lensbench_lang::register が足す）
const JA: &str = include_str!("../../../lensbench-lang/lang/ja.tsv");

/// 訳の表を 1 度だけ足す（ソースの中の試験だったときは試験のビルドだけ最初から入れていた）
pub(crate) fn ja() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| add_table(JA));
}

fn entry(en: &'static str, ja: &'static str) -> Entry {
    Entry {
        en: pieces(en),
        ja: pieces(ja),
    }
}

#[test]
fn templates_match_and_fill() {
    let e = entry(
        "glass {name} is not in the catalogs (surface {s})",
        "ガラス {name} がカタログにありません（面 {s}）",
    );
    let v = matches(&e.en, "glass N-SK16 is not in the catalogs (surface 1)").unwrap();
    assert_eq!(fill(&e, v), "ガラス N-SK16 がカタログにありません（面 1）");
    // repeated {} in order, reordered in Japanese by name is not possible, but order is kept
    let e = entry("{} must be at most {}", "{} は {} 以下に");
    let v = matches(&e.en, "rings must be at most 50").unwrap();
    assert_eq!(fill(&e, v), "rings は 50 以下に");
    assert!(matches(&e.en, "nothing").is_none());
}

/// 型の引き方（頭の文字で絞る）は、表の全部の型を 1 つずつ当てて選ぶのと同じ答え
#[test]
fn lookup_agrees_with_trying_every_template() {
    ja();
    let all: Vec<Entry> = JA
        .split_inclusive('\n')
        .scan(false, |items, l| {
            if l.starts_with('#') {
                *items = l.starts_with("# items");
            }
            Some((*items, l.trim_end_matches(['\n', '\r'])))
        })
        .filter(|(items, l)| !items && !l.starts_with('#'))
        .filter_map(|(_, l)| l.split_once('\t'))
        .map(|(en, ja)| entry(en, ja))
        .collect();
    let literal = |e: &Entry| -> usize {
        let len = |p: &Piece| match p {
            Piece::Text(t) => t.len(),
            Piece::Slot(_) => 0,
        };
        e.en.iter().map(len).sum()
    };
    let slow = |s: &str| {
        all.iter()
            .filter_map(|e| Some((literal(e), e, matches(&e.en, s)?)))
            .max_by_key(|(n, _, _)| *n)
            .map(|(_, e, v)| fill(e, v))
    };
    let mut texts: Vec<String> = ["", "Field", "surface", "面 3", "no such text (3)", "()"]
        .map(String::from)
        .to_vec();
    // 型そのもの（図の文字は穴のある英語のまま引く）と、穴を埋めた文・途中で切れた文
    for (k, e) in all.iter().enumerate() {
        let with = |v: &str| -> String {
            let part = |p: &Piece| match p {
                Piece::Text(t) => t.to_string(),
                Piece::Slot(s) if v.is_empty() => s.to_string(),
                Piece::Slot(_) => v.to_string(),
            };
            e.en.iter().map(part).collect()
        };
        texts.push(with(""));
        if k % 4 == 0 {
            let s = with("surface 3");
            texts.push(s.chars().take(s.chars().count() / 2).collect());
            texts.push(s);
        }
    }
    let mut hits = 0;
    for s in &texts {
        // 表に合う型が無い文は「: 」などで分けて訳すので、合う文だけ比べ、無い文は分けられないものが英語のままか見る
        match slow(s) {
            Some(want) => {
                hits += 1;
                assert_eq!(translate(s), want, "{s}");
            }
            None if !s.contains(": ") && !s.contains(". ") => assert_eq!(translate(s), *s),
            None => {}
        }
    }
    assert!(hits > all.len(), "{hits}");
}

#[test]
fn every_line_has_the_same_slots() {
    check_table(JA).unwrap_or_else(|e| panic!("lang/ja.tsv {e}"));
    assert!(check_table("a {} b {:.3}\tA {:.3} B {}").is_err());
    assert!(check_table("a {}{}\tA {}{}").is_err());
    assert!(check_table("a\tA\nb\tB\na\tA").is_err());
}

#[test]
fn docs_translate_only_whole_lines() {
    ja();
    // 表に行の無い英語の説明は誤りの文の型（`surface {}` など）で崩さない
    assert_eq!(translate_doc("surface tilt"), "surface tilt");
    assert_eq!(
        translate_doc("Number of quadrature points\nno such line [mm]"),
        "求積の点の数\nno such line [mm]"
    );
    assert_eq!(
        translate_doc("Propagation distance [mm]"),
        "伝搬の距離 [mm]"
    );
}

#[test]
fn tolerance_item_names() {
    ja();
    assert_eq!(translate_item("L1 group decenter x"), "L1 群の偏心x");
    assert_eq!(translate_item("L1 decenter x"), "L1 偏心x");
    assert_eq!(translate_item("lens 2 thickness 3"), "lens 2 厚み3");
    assert_eq!(translate_item("L1 R2"), "L1 R2");
    // 項目名の型は誤りの文の経路では使わない（先頭が何でも当たるので）
    assert_eq!(translate("no such glass index 3"), "no such glass index 3");
}

#[test]
fn notes_of_several_sentences() {
    ja();
    assert_eq!(
        translate("the seat is the mount end (not known from the STEP). inner thread SM1 (for elements of diameter 25.4 mm)"),
        "座の位置はマウントの端（STEP から分かりません）。内側のねじ SM1（入る光学素子の径 25.4 mm）"
    );
    // フィルタホイールをハウジングの穴へ回して測った注記（ホイールの数は数だけの枠で当てる）
    assert_eq!(
        translate("the seat is the lip of the wheel hole. the optical axis is the bore of the housing, with 2 wheel(s) of 12 holes fitting the element turned by up to 6.91° about the axis of the largest circle so that a hole lies on it"),
        "座の位置はホイールの穴の縁。光軸はハウジングの穴の軸にしました（ホイール 2 輪を、光学素子に合う 12 個の穴の 1 つがそこに来るように、最大の円の軸のまわりに最大 6.91° 回しました）"
    );
    assert_eq!(translate("the bore fitting the element is off the axis by at most 0.5 mm (a pocket shifted toward the set screw), so it is read on the axis and the element is placed on the axis"), "光学素子に合う穴は光軸から 0.5 mm 以内ずれている（止めねじの側へずらした座ぐり）ので、光軸と同じ軸の穴に読み、光学素子は光軸に置きました");
    assert_eq!(translate("the element goes into the pocket of the rear plate from the back, and its front rests on the lip in front of the pocket"), "光学素子は後ろの板の座ぐりに後ろから入り、前の面が座ぐりの前の縁に当たります");
    // 訳の無い文が混ざれば英語のまま
    let s = "the seat is the mount end (not known from the STEP). no such sentence";
    assert_eq!(translate(s), s);
    assert_eq!(
        translate("outer diameter: catalog 30 mm, STEP 40.64 mm (difference 10.64 mm)"),
        "外径: カタログ 30 mm、STEP 40.64 mm（差 10.64 mm）"
    );
}

#[test]
fn swap_progress_eta_in_seconds() {
    ja();
    assert!(translate("screening 3/10 (5 s left)").ends_with("3/10（残り 5 秒）"));
}

#[test]
fn surface_label_coating_is_translated() {
    ja();
    assert_eq!(
        translate("surface 3(STANDARD, N-BK7, coating AR, 「L1」)"),
        "面 3(STANDARD, N-BK7, コーティング AR, 「L1」)"
    );
    assert_eq!(translate("surface 2(STANDARD)"), "面 2(STANDARD)");
}

#[test]
fn kinds_are_translated() {
    ja();
    assert_eq!(translate("cancelled"), "中断しました");
    assert_eq!(
        translate("surface 3: cancelled"),
        "面 3: 中断しました",
        "context parts are translated one by one"
    );
    // 埋めた値は訳さない（入れ子の誤り {e} だけ訳す）
    assert_eq!(
        translate("surface 3.zmx: no such file"),
        "surface 3.zmx: ファイルがありません"
    );
    assert_eq!(translate("set 2: surface 3"), "組 2: 面 3");
    // 表の行。短い型の「surface {}」より長い型が勝つ
    assert_eq!(
        translate("surface 3 can't be written (1 to 9)"),
        "面 3 は書けません（1〜9）"
    );
    // 注意の行: 「注意: 」を付け、中の文も訳す
    assert_eq!(
        translate("warning: removed multi-configuration row 3.t"),
        "注意: 状態の表の行 3.t を外しました"
    );
    // 札（{what}）も訳す: 「state 2」→「状態 2」
    assert!(translate(
        "state 2: 7.t differs from the loaded system (1, loaded system 2), so set is not applied"
    )
    .starts_with("状態 2: 7.t は"));
    assert_eq!(
        translate("lensbench run: a.py (Python: python3, threads 4)"),
        "lensbench run: a.py（Python: python3、スレッド 4）"
    );
    // 空の一覧の括弧「()」は空の欄に当てる
    assert_eq!(
        translate("no state nosuch ()"),
        "状態 nosuch はありません（）"
    );
    assert_eq!(
        translate("set 3: no wavelength 2 (1 to 1)"),
        "組 3: 波長 2 はありません（1〜1）"
    );
    assert_eq!(
        translate("the ray stopped (wavelength 1, pupil (0.000, 1.000), surface 4)"),
        "光線が止まりました（波長 1、瞳 (0.000, 1.000)、面 4）"
    );
    // ラベルの欄 {what} に 2 語以上の句
    assert_eq!(
        translate("surface 3: Grid Sag grid columns 1 (an integer 2 to 16000000)"),
        "面 3: Grid Sag のグリッドの列の数 1（2〜16000000 の整数）"
    );
    assert_eq!(
        translate("number of zmx configurations MNUM 1.5 (an integer 1 to 1000)"),
        "zmx のコンフィグの数 MNUM 1.5（1〜1000 の整数）"
    );
    assert_eq!(
        translate(
            "coating table AR: incidence angle 95.0000 deg is outside the table range 0 to 89"
        ),
        "コーティングの表 AR: 入射角 95.0000 deg が表の範囲 0〜89 の外"
    );
}

#[test]
fn catalog_device_messages() {
    ja();
    for (en, want) in [
        (
            "source sld (LB:SLD-840): the spectrum is a Gaussian from the specified center and width (no measured spectrum)",
            "光源 sld（LB:SLD-840）: スペクトルは仕様の中心と幅からのガウス形です（測ったスペクトルはありません）",
        ),
        (
            "source sld (LB:SLD-840): power_w 0.03 W is more than the item's maximum 0.02 W",
            "光源 sld（LB:SLD-840）: power_w 0.03 W が品の最大 0.02 W を超えています",
        ),
        (
            "EDMUND_OPTICS 86-980: clear_aperture 9.5 mm is an estimate, not a vendor value",
            "EDMUND_OPTICS 86-980: clear_aperture 9.5 mm はメーカーの値でなく見積りです",
        ),
        (
            "source sld: spectrum comes from the catalog item LB:SLD-840 (leave out spectrum, or copy the item and leave out catalog)",
            "光源 sld: spectrum はカタログの品 LB:SLD-840 から取ります（spectrum を省くか、品を写して catalog を外してください）",
        ),
        (
            "LB:CAM-X: no such item in the registered catalogs",
            "LB:CAM-X: 登録したカタログにその品がありません",
        ),
    ] {
        assert_eq!(translate(en), want);
    }
}
