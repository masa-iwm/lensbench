//! 日本語のフォント。exe を小さく保つため同梱せず、OS のフォントを起動時に読む（無ければ欧文だけで動く）。
//! Web 版はページがフォントを読み込んで [`WEB_FONT`] に置く。

use std::sync::Arc;

use ab_glyph::Font;
use egui::emath::GuiRounding as _;
use egui::{FontData, FontDefinitions, FontFamily};

/// Web 版: ページが読み込んだ日本語のフォントを置く場所（lensbench_core::vfs の置き場）
pub const WEB_FONT: &str = "/lensbench/fonts/jp.ttf";

/// 探すフォント（ファイル、.ttc の中の番号）。先に見つかったものを使う
const CANDIDATES: &[(&str, u32)] = &[
    // Web 版
    #[cfg(target_arch = "wasm32")]
    (WEB_FONT, 0),
    // Windows
    (r"C:\Windows\Fonts\YuGothM.ttc", 0),
    (r"C:\Windows\Fonts\meiryo.ttc", 0),
    (r"C:\Windows\Fonts\msgothic.ttc", 0),
    // Linux（CI・Linux で開くとき）
    ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 0),
    ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 0),
    (
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
        0,
    ),
    ("/usr/share/fonts/truetype/fonts-japanese-gothic.ttf", 0),
    ("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc", 0),
    // macOS
    ("/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc", 0),
];

/// 日本語のフォントを足す。読めたファイルを返す
pub fn install(ctx: &egui::Context) -> Option<String> {
    let windir = std::env::var("WINDIR").ok();
    let mut found = None;
    // LENSBENCH_GUI_FONT で好きなフォント（.ttf・.otf・.ttc の最初）を選べる
    if let Some(p) = std::env::var_os("LENSBENCH_GUI_FONT") {
        if let Ok(bytes) = lensbench_core::vfs::read(&p) {
            found = Some((p.to_string_lossy().into_owned(), bytes, 0));
        }
    }
    for (path, index) in CANDIDATES {
        // Windows のフォルダが C: でないときにも探す
        let p = match (&windir, path.strip_prefix(r"C:\Windows")) {
            (Some(w), Some(rest)) => format!("{w}{rest}"),
            _ => path.to_string(),
        };
        if found.is_some() {
            break;
        }
        if let Ok(bytes) = lensbench_core::vfs::read(&p) {
            found = Some((p, bytes, *index));
        }
    }
    let (path, bytes, index) = found?;
    // LENSBENCH_GUI_FONT_Y で縦位置を手で決められる（字の大きさに対する割合、正で下へ）
    let shift = std::env::var("LENSBENCH_GUI_FONT_Y")
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .or_else(|| center_tweak(&bytes, index))
        .unwrap_or(0.0);
    let mut data = FontData::from_owned(bytes);
    data.index = index;
    let mut fonts = with_japanese(data, shift);
    arrange(&mut fonts, true);
    if let Ok(mut d) = DEFS.lock() {
        *d = Some(fonts.clone());
    }
    ctx.set_fonts(fonts);
    Some(path)
}

/// 入れたフォント（言語を変えたときに並べ直す）
static DEFS: std::sync::Mutex<Option<FontDefinitions>> = std::sync::Mutex::new(None);

/// 日本語のフォント。欧文が先頭の行では縦にずらさない
const JA: &str = "ja";
/// 日本語のフォントが先頭の行で使う、下へずらしたフォントの名前の終わり
const SHIFTED: &str = "+ja";

/// 既定のフォントに日本語のフォントを足し、どのフォントにも shift だけ下へずらした版（中身は共有）を作る。
///
/// egui は 1 行の字を、どのフォントの字も先頭のフォントのベースラインに置く。日本語のフォントが先頭の行では、
/// 日本語だけでなく、ほかのフォントから来る記号（⚙ ☰ ↺ など）も同じだけずらさないと、記号だけ上に残る
fn with_japanese(ja: FontData, shift: f32) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(JA.into(), Arc::new(ja));
    let moved: Vec<_> = (fonts.font_data.iter())
        .map(|(name, d)| {
            let mut d = FontData::clone(d);
            // ずらす割合は縮めた後の字の大きさに対するもの
            d.tweak.y_offset_factor += shift / d.tweak.scale;
            (format!("{name}{SHIFTED}"), Arc::new(d))
        })
        .collect();
    fonts.font_data.extend(moved);
    fonts
}

/// 文章のフォントの順を今の言語に合わせる: 日本語は日本語のフォントを先に、英語は欧文のフォントを先に
/// （日本語のフォントの英字は字間が広く、英語の文が切れ・折り返しやすい）。日本語のフォントが無ければ何もしない
pub fn follow_lang(ctx: &egui::Context) {
    let Some(mut fonts) = DEFS.lock().ok().and_then(|d| d.clone()) else {
        return;
    };
    arrange(&mut fonts, lensbench_gui_base::i18n::is_ja());
    ctx.set_fonts(fonts);
}

/// フォントの並び。文章は、ja なら日本語のフォントを先に（欧文・全角の括弧も同じフォントで並べ、高さを揃える。
/// 記号は欧文のフォントに残る）、英語なら欧文を先に。等幅はいつも欧文の等幅を先に、足りない字だけ日本語。
/// 文章の最後には欧文の等幅も置く（「e⁻」「θ₊」の上付き・下付きの符号は、文章のどのフォントにも無いことがある）
fn arrange(fonts: &mut FontDefinitions, ja: bool) {
    fonts.families = FontDefinitions::default().families;
    let mono = fonts.families[&FontFamily::Monospace].first().cloned();
    for (family, names) in &mut fonts.families {
        if *family == FontFamily::Proportional {
            names.extend(mono.clone());
        }
        if ja && *family == FontFamily::Proportional {
            names.insert(0, JA.into());
            for n in names {
                n.push_str(SHIFTED);
            }
        } else {
            names.push(JA.into());
        }
    }
}

/// 記号 `sym` がフォントに無ければ代わりの字 `alt`（豆腐 □ を出さない）
pub fn glyph_or<'a>(ui: &egui::Ui, sym: &'a str, alt: &'a str) -> &'a str {
    let id = egui::FontId::proportional(16.0);
    if ui.fonts_mut(|f| f.has_glyphs(&id, sym)) {
        sym
    } else {
        alt
    }
}

/// 1 行の字の上端から、字の見える部分の真ん中までの高さ（大文字で測る。漢字の真ん中もほぼ同じ高さ）。
///
/// 自前で描く行で、字を印や枠と縦にそろえるのに使う。行の箱の真ん中にそろえると、フォントの寸法と画素への丸めで
/// 字が 1〜2 px ずれることがある（[`center_tweak`] は全角の字面を寸法から見積もるだけ）
pub fn middle(ui: &egui::Ui, font: &egui::FontId) -> f32 {
    ink_middle(ui, font, "H")
}

/// 字 `c` を 1 行に組んだときの、上端から見える部分の真ん中までの高さ
fn ink_middle(ui: &egui::Ui, font: &egui::FontId, c: &str) -> f32 {
    let white = egui::Color32::WHITE;
    let g = ui.fonts_mut(|f| f.layout_no_wrap(c.to_string(), font.clone(), white));
    match g.rows.first().and_then(|r| r.glyphs.first()) {
        Some(gl) if gl.uv_rect.size.y > 0.0 => {
            // egui は字を行の中で画素に丸めて置く。丸めた後で測る（測った後にもう一度丸めると 1 px ずれる）
            let ppp = ui.pixels_per_point();
            let top = (gl.pos.y + gl.uv_rect.offset.y).round_to_pixels(ppp);
            top + gl.uv_rect.size.y / 2.0
        }
        _ => g.size().y / 2.0,
    }
}

/// 文字の縦位置の補正（字の大きさに対する割合、正で下へ）。
///
/// egui は行の高さをフォントの ascent・descent・line gap で決め、字を行の上から ascent の所に置く。游ゴシックなど
/// line gap の大きいフォントでは字が行の上に寄って見えるので、全角の字面（ベースラインの下 0.12 em から
/// 上 0.88 em）が行の真ん中に来るようにずらす。egui の字の大きさは em
pub fn center_tweak(bytes: &[u8], index: u32) -> Option<f32> {
    let f = ab_glyph::FontRef::try_from_slice_and_index(bytes, index).ok()?;
    let upm = f.units_per_em().filter(|u| *u > 0.0)?;
    let (asc, desc, gap) = (
        f.ascent_unscaled() / upm,
        f.descent_unscaled() / upm,
        f.line_gap_unscaled() / upm,
    );
    let y = (asc - desc + gap) / 2.0 - (asc - 0.38);
    // 壊れた寸法のフォントで大きくずらさない
    y.is_finite().then(|| y.clamp(-0.5, 0.5))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 行間を行の下に持つフォント（游ゴシックと同じ形）。欧文のフォントの hhea の lineGap を 0.5 em にしたもの
    fn gap_font() -> Vec<u8> {
        let d = FontDefinitions::default();
        let mut b = (*d.font_data["Ubuntu-Light"].font).as_ref().to_vec();
        let u16_at = |b: &[u8], i: usize| u16::from_be_bytes([b[i], b[i + 1]]);
        let table = |b: &[u8], tag: &[u8]| {
            let n = usize::from(u16_at(b, 4));
            let rec = (0..n).map(|k| 12 + 16 * k).find(|&r| &b[r..r + 4] == tag);
            let r = rec.unwrap();
            u32::from_be_bytes(b[r + 8..r + 12].try_into().unwrap()) as usize
        };
        let upm = u16_at(&b, table(&b, b"head") + 18);
        let hhea = table(&b, b"hhea");
        b[hhea + 8..hhea + 10].copy_from_slice(&(upm / 2).to_be_bytes());
        b
    }

    /// 字 `c` の見える部分の中心が、行の真ん中からどれだけ下か（字の大きさに対する割合）
    fn off_center(fonts: &FontDefinitions, family: &FontFamily, c: char) -> f32 {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts.clone());
        let mut off = f32::NAN;
        let _ = ctx.run_ui(Default::default(), |ui| {
            let size = 100.0;
            let id = egui::FontId::new(size, family.clone());
            assert!(
                ui.fonts_mut(|f| f.has_glyphs(&id, &c.to_string())),
                "no {c}"
            );
            let line = c.to_string();
            let h = ui.fonts_mut(|f| {
                let g = f.layout_no_wrap(line.clone(), id.clone(), egui::Color32::WHITE);
                g.size().y
            });
            let mid = ink_middle(ui, &id, &line);
            off = (mid - h / 2.0) / size;
        });
        off
    }

    /// 画面に出す上付き・下付きの符号は、日本語のフォントに無くても文章の字で描ける（どちらの言語の並びでも）
    #[test]
    fn signs_above_and_below_the_line_have_a_glyph() {
        let mut fonts = with_japanese(FontData::from_owned(gap_font()), 0.0);
        for ja in [true, false] {
            arrange(&mut fonts, ja);
            for c in ['⁻', '₊', '₋', '⁴', '¹'] {
                off_center(&fonts, &FontFamily::Proportional, c);
            }
        }
    }

    /// 日本語のフォントが先頭の行でも、記号が日本語の字と同じだけ下がって行の真ん中に来る。
    /// 欧文が先頭の行（英語の文章・等幅）は、日本語のフォントを足す前と同じ高さ
    #[test]
    fn symbols_stay_in_the_middle_of_the_row() {
        let ja = gap_font();
        let shift = center_tweak(&ja, 0).unwrap();
        assert!(shift > 0.15, "{shift}");
        let mut fonts = with_japanese(FontData::from_owned(ja), shift);
        let plain = FontDefinitions::default();
        let (prop, mono) = (FontFamily::Proportional, FontFamily::Monospace);
        arrange(&mut fonts, true);
        for c in ['⚙', '☰', '↺', '📌', '▶', '✖'] {
            let y = off_center(&fonts, &prop, c);
            assert!(y.abs() < 0.12, "{c}: {y}");
            assert_eq!(off_center(&fonts, &mono, c), off_center(&plain, &mono, c));
        }
        arrange(&mut fonts, false);
        for c in ['⚙', '☰', 'x'] {
            assert_eq!(off_center(&fonts, &prop, c), off_center(&plain, &prop, c));
        }
    }

    /// 字を真ん中にそろえる高さは、フォントの縦の補正が合っていなくても、見える字の真ん中を指す
    #[test]
    fn middle_follows_the_glyphs() {
        let mid = |shift: f32| {
            let mut fonts = with_japanese(FontData::from_owned(gap_font()), shift);
            arrange(&mut fonts, true);
            let ctx = egui::Context::default();
            ctx.set_fonts(fonts);
            let mut y = f32::NAN;
            let _ = ctx.run_ui(Default::default(), |ui| {
                y = ink_middle(ui, &egui::FontId::proportional(20.0), "H");
            });
            y
        };
        let d = mid(0.35) - mid(0.25);
        assert!((d - 2.0).abs() < 0.1, "{d}");
    }

    /// 日本語は日本語のフォントを先に、英語と等幅は欧文を先に
    #[test]
    fn arrange_puts_japanese_first_or_last() {
        let mut f = with_japanese(FontData::from_owned(gap_font()), 0.2);
        let (prop, mono) = (FontFamily::Proportional, FontFamily::Monospace);
        for ja in [true, false, true] {
            arrange(&mut f, ja);
            let first = if ja { "ja+ja" } else { "Ubuntu-Light" };
            assert_eq!(f.families[&prop][0], first);
            assert_eq!(f.families[&mono][0], "Hack");
            assert_eq!(f.families[&mono].last().unwrap(), "ja");
            for n in f.families.values().flatten() {
                assert!(f.font_data.contains_key(n), "{n}");
            }
        }
    }

    /// 無い記号は代わりの字に、ある記号はそのまま
    #[test]
    fn gux29_glyph_or_falls_back_for_missing_symbols() {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(Default::default(), |root| {
            egui::CentralPanel::default().show(root, |ui| {
                assert_eq!(glyph_or(ui, "A", "<"), "A");
                assert_eq!(glyph_or(ui, "\u{E000}", "<"), "<");
            });
        });
    }

    /// 手元にある日本語フォントで確かめる（無ければ何もしない）
    #[test]
    fn tweak_of_installed_fonts() {
        for (p, i) in CANDIDATES {
            let Ok(b) = lensbench_core::vfs::read(p) else {
                continue;
            };
            let y = center_tweak(&b, *i).unwrap();
            let f = ab_glyph::FontRef::try_from_slice_and_index(&b, *i).unwrap();
            println!(
                "{p}: {y:.3}（ascent {} descent {} line gap {} em {:?}）",
                f.ascent_unscaled(),
                f.descent_unscaled(),
                f.line_gap_unscaled(),
                f.units_per_em()
            );
            assert!(y.abs() < 0.5, "{p} {y}");
        }
    }
}
