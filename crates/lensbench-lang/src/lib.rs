//! The Japanese translation table of the messages of the computing crates (`lang/ja.tsv`, the format of
//! [`lensbench_core::i18n`]).
//!
//! The table lives outside `lensbench-core` so that adding a line rebuilds only this crate and the entry
//! points, not every crate that depends on the core. The entry points (CLI, GUI and its Web version,
//! Python) call [`register`] at start-up. A program that uses the computing crates directly calls it too,
//! otherwise the messages stay in English.

use std::sync::Once;

/// The table: `English template<TAB>Japanese template` per line
pub const JA: &str = include_str!("../lang/ja.tsv");

/// Add [`JA`] to the translation tables ([`lensbench_core::i18n::add_table`]). Calling it again does nothing
pub fn register() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| lensbench_core::i18n::add_table(JA));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every line has the same `{…}` in English and Japanese (the rules of [`lensbench_core::i18n::check_table`])
    #[test]
    fn every_line_has_the_same_slots() {
        lensbench_core::i18n::check_table(JA).unwrap_or_else(|e| panic!("lang/ja.tsv {e}"));
    }

    /// Every text of the figure descriptions (`Text::new("…")`・`Text::with("…", …)` of lensbench-analysis) has
    /// a line, and the slots are filled in the Japanese
    #[test]
    fn figure_texts_are_translated() {
        let keys: std::collections::HashSet<&str> = JA
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split_once('\t').map(|x| x.0))
            .collect();
        let src = [
            include_str!("../../lensbench-analysis/src/defs/figs.rs"),
            include_str!("../../lensbench-analysis/src/defs/bokeh.rs"),
            include_str!("../../lensbench-analysis/src/defs/color.rs"),
            include_str!("../../lensbench-analysis/src/defs/correction.rs"),
            include_str!("../../lensbench-analysis/src/defs/mtfs.rs"),
            include_str!("../../lensbench-analysis/src/figure.rs"),
            include_str!("../../lensbench-analysis/src/figure/overlay.rs"),
            include_str!("../../lensbench-analysis/src/defs/figs_map.rs"),
            include_str!("../../lensbench-analysis/src/defs/figs_pol.rs"),
            include_str!("../../lensbench-engine/src/defs/figs.rs"),
            include_str!("../../lensbench-engine/src/defs/universal.rs"),
            include_str!("../../lensbench-engine/src/defs/summary.rs"),
        ];
        let mut n = 0;
        for s in src {
            for pat in ["Text::new(", "Text::with(", "Text::of("] {
                for (i, _) in s.match_indices(pat) {
                    let rest = s[i + pat.len()..].trim_start();
                    let Some(rest) = rest.strip_prefix('"') else {
                        continue;
                    };
                    let k = &rest[..rest.find('"').expect("closing quote")];
                    if k == "{}" {
                        continue;
                    }
                    assert!(
                        keys.contains(k),
                        "lang/ja.tsv has no line for the figure text {k:?}"
                    );
                    n += 1;
                }
            }
        }
        assert!(n > 50, "only {n} figure texts found");
        register();
        assert_eq!(
            lensbench_core::i18n::translate("Field {} tangential").replace("{}", "2"),
            "視野 2 タンジェンシャル"
        );
    }

    #[test]
    fn registered_messages_are_translated() {
        register();
        register();
        assert_eq!(lensbench_core::i18n::translate("cancelled"), "中断しました");
        // 射影方式の付いた像高の名前（レポート）
        for p in lensbench_core::projection::Projection::NAMED {
            let en = p.image_height_name();
            assert_ne!(lensbench_core::i18n::translate(en), en);
        }
        // The reason at the end of a warning is a message too, also one with a colon
        let en = "the intensity ratio of 2 of 6 ghosts could not be computed: not supported: surface 1(STANDARD, N-BK7, coating X): coating X (interface X|AIR|N-BK7): not in the coating file, and no measured table or model (an encrypted coating?)";
        assert_eq!(
            lensbench_core::i18n::translate(en),
            "6 本のゴーストのうち 2 本は強度比を求められません: 未対応: 面 1(STANDARD, N-BK7, coating X): コーティング X（境界 X|AIR|N-BK7）: コーティングファイルになく、実測表もモデルもありません（暗号化されたコーティング？）"
        );
    }

    /// A JSON example in a message (`{"block": id}`) is literal text, not a slot, so the whole message is translated
    #[test]
    fn messages_with_a_json_example_are_translated() {
        register();
        let tr = lensbench_core::i18n::translate;
        assert_eq!(
            tr(
                r#"medium "1.5": write a number (index) or {"n": …, "v": …} (a model glass), not a string"#
            ),
            r#"媒質 "1.5": 文字列ではなく、数（屈折率）か {"n": …, "v": …}（モデルガラス）で書いてください"#
        );
        assert_eq!(
            tr(r#"a number or {"$f": "inf"} is needed"#),
            r#"数か {"$f": "inf"} が必要です"#
        );
        assert_eq!(
            tr(r#"{"$f": "x"} (inf, -inf, nan)"#),
            r#"{"$f": "x"}（inf・-inf・nan）"#
        );
    }

    /// A long message is not taken by a line with little literal text (which left it in English)
    #[test]
    fn long_messages_have_their_own_lines() {
        register();
        for m in [
            "the power budget is only for project files (.json)",
            "variable L1.1.t: block L1 is passed more than once, so its thickness can't be a variable",
            "OpticStudio needs a field number for the reference",
            "term 2: the Airy factor goes only with the circle",
            "source S1: the system wavelength weights are all zero",
        ] {
            let ja = lensbench_core::i18n::translate(m);
            let left = ["the ", "is ", "needs", "only", "are "];
            assert!(!left.iter().any(|w| ja.contains(w)), "{ja}");
        }
    }

    /// A lens without a name gets its own line, so no English is left in the Japanese one
    #[test]
    fn unnamed_lens_edge_note_is_all_japanese() {
        register();
        let tail = "between faces 1 and 2 isn't made (not coaxial or not a round aperture)";
        let ja = lensbench_core::i18n::translate(&format!("scene: the edge of a lens {tail}"));
        assert!(ja.starts_with("場面: レンズの面 1 と 2"), "{ja}");
        let ja = lensbench_core::i18n::translate(&format!("scene: the edge of L1 {tail}"));
        assert!(ja.starts_with("場面: L1 の面 1 と 2"), "{ja}");
    }
    /// A warning headed by its field (rms-map, full-field-aberration, transmission) is all Japanese: the head's
    /// numbers don't take the words after them, and the text after the head goes through the table
    #[test]
    fn field_headed_warnings_are_all_japanese() {
        register();
        let tr = lensbench_core::i18n::translate;
        let nv = "no valid rays (all vignetted)";
        assert_eq!(
            tr(&format!("normalized field (0, 0.5): {nv}")),
            "正規化視野 (0, 0.5): 有効な光線がありません（すべてケラレました）"
        );
        // カメラの補正の注意（正規化視野の値）
        assert_eq!(
            tr(&format!("field 0.5: {nv}")),
            "視野 0.5: 有効な光線がありません（すべてケラレました）"
        );
        assert_eq!(tr("field 0.5"), "視野 0.5");
        assert_eq!(
            tr(&format!("field (-1, 0.25): MTF: {nv}")),
            "視野 (-1, 0.25): MTF: 有効な光線がありません（すべてケラレました）"
        );
        assert_eq!(
            tr("field 3, wavelength 1: the chief ray doesn't reach the image"),
            "視野 3、波長 1: 主光線が像面に届きません"
        );
        // 頭に「MTF: 」の付く文と、光線エイミングの案内の 2 文
        let aim = "Ray aiming is off; for a wide field, try turning it on";
        for (e, ja) in [
            (
                "MTF: the chief ray doesn't reach the image (the pupil size can't be set)",
                "MTF: 主光線が像面に届きません（瞳の大きさを決められません）",
            ),
            (
                "image simulation: the chief ray doesn't reach the image (geometric PSF)",
                "イメージシミュレーション: 主光線が像面に届きません（幾何 PSF）",
            ),
            (
                "the chief ray (wavelength 1) doesn't reach the image (surface 12, missed); no OPD reference",
                "主光線（波長 1）が像面に届きません（面 12 に当たりません）。OPD の基準が決められません",
            ),
        ] {
            assert_eq!(
                tr(&format!("field 2: {e}. {aim}")),
                format!("視野 2: {ja}。光線エイミングがオフです。広い視野では、オンにすると届くことがあります")
            );
        }
        assert_eq!(
            tr(&format!("wavelength 2, field 3: {nv}")),
            "波長 2、視野 3: 有効な光線がありません（すべてケラレました）"
        );
    }

    /// The note of a sweep names its worst point, which is translated too
    #[test]
    fn sweep_grid_notes_are_all_japanese() {
        register();
        let tr = lensbench_core::i18n::translate;
        let cut = |at: &str| {
            format!("Huygens PSF: at 3 of the 9 points the image grid does not cover the PSF; it holds the least light, 7.2 %, at {at} (increase the image grid or spacing)")
        };
        for (at, ja) in [
            ("normalized field (0, 0.5)", "正規化視野 (0, 0.5)"),
            ("normalized field 0.5", "正規化視野 0.5"),
        ] {
            assert_eq!(
                tr(&cut(at)),
                format!("Huygens PSF: 9 点のうち 3 点で、像のグリッドが PSF を覆えていません。入った光量がいちばん少ないのは {ja} で、全体の 7.2 %（像のグリッド・間隔を増やしてください）")
            );
        }
        assert_eq!(
            tr(&format!("field 2: {}", cut("shift -0.1"))),
            "視野 2: Huygens PSF: 9 点のうち 3 点で、像のグリッドが PSF を覆えていません。入った光量がいちばん少ないのは ずらし -0.1 で、全体の 7.2 %（像のグリッド・間隔を増やしてください）"
        );
        assert_eq!(
            tr("Huygens PSF: at 1 of the 9 points the phase changes by more than π/2 between neighboring pupil samples (up to 2.10 rad at field 1, pupil grid 32); the value there depends on the pupil grid (increase the pupil grid)"),
            "Huygens PSF: 9 点のうち 1 点で、瞳の隣り合う標本の位相差が π/2 を超えます（最大は 視野 1 の 2.10 rad、瞳のグリッド 32）。その点の値は瞳のグリッドで変わります（瞳のグリッドを増やしてください）"
        );
    }
}
