//! 品の一覧の列と、マスの字

use lensbench_core::text::fmt_num;
use lensbench_gui_base::i18n::tr;
use lensbench_gui_base::parts::LensSort;

use super::rows::{LensRow, RowKind};
use super::{category_label, incomplete_text};

/// カタログレンズの一覧の列。狭いパネルでは左の列しか見えないので、品を選ぶ値（型番・焦点距離・外径）を先に置く
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LensCol {
    Part,
    Efl,
    Diameter,
    Vendor,
    Thickness,
    Glass,
    Spec,
}

impl LensCol {
    pub const ALL: [LensCol; 7] = [
        LensCol::Part,
        LensCol::Efl,
        LensCol::Diameter,
        LensCol::Vendor,
        LensCol::Thickness,
        LensCol::Glass,
        LensCol::Spec,
    ];

    /// 設定に書く名前
    pub fn key(self) -> &'static str {
        match self {
            LensCol::Vendor => "vendor",
            LensCol::Part => "part",
            LensCol::Efl => "efl",
            LensCol::Diameter => "diameter",
            LensCol::Thickness => "thickness",
            LensCol::Glass => "glass",
            LensCol::Spec => "spec",
        }
    }

    /// 見出し
    pub fn label(self) -> &'static str {
        match self {
            LensCol::Vendor => tr("Vendor"),
            LensCol::Part => tr("Part"),
            LensCol::Efl => tr("Focal length"),
            LensCol::Diameter => tr("Dia."),
            LensCol::Thickness => tr("Thickness"),
            LensCol::Glass => tr("Glass"),
            LensCol::Spec => tr("Specs"),
        }
    }

    /// 見出しを押すと並べる順（並べない列は None）
    pub fn sort(self) -> Option<LensSort> {
        match self {
            LensCol::Vendor => Some(LensSort::Vendor),
            LensCol::Part => Some(LensSort::Part),
            LensCol::Efl => Some(LensSort::Efl),
            LensCol::Diameter => Some(LensSort::Diameter),
            LensCol::Thickness => Some(LensSort::Thickness),
            LensCol::Glass | LensCol::Spec => None,
        }
    }

    /// 列の幅の初め
    pub fn width(self) -> f32 {
        match self {
            LensCol::Vendor => 90.0,
            LensCol::Part => 120.0,
            LensCol::Efl => 70.0,
            LensCol::Diameter | LensCol::Thickness => 60.0,
            LensCol::Glass => 130.0,
            LensCol::Spec => 220.0,
        }
    }

    /// 並べる列 cols の幅の初め。幅 room（列の間は gap）に直径まで入らなければ、メーカー・焦点距離・直径・品番の順に
    /// 詰める
    pub fn widths(cols: &[LensCol], room: f32, gap: f32) -> Vec<f32> {
        let mut w: Vec<f32> = cols.iter().map(|c| c.width()).collect();
        let at = |x: LensCol| cols.iter().position(|c| *c == x);
        if let Some(n) = at(LensCol::Diameter).or(at(LensCol::Efl)) {
            let least = [
                (LensCol::Vendor, 60.0),
                (LensCol::Efl, 56.0),
                (LensCol::Diameter, 48.0),
                (LensCol::Part, 80.0),
            ];
            for (c, min) in least {
                let over = w[..=n].iter().sum::<f32>() + gap * (n + 1) as f32 - room;
                if let Some(k) = at(c).filter(|k| *k <= n) {
                    w[k] -= over.clamp(0.0, w[k] - min);
                }
            }
        }
        w
    }

    /// 品 r のマス
    pub fn cell(self, r: &LensRow) -> LensCell {
        match self {
            LensCol::Vendor => LensCell::text(r.vendor.clone()),
            LensCol::Part => LensCell::text(r.part.clone()),
            LensCol::Efl => LensCell::number(r.efl, false),
            LensCol::Diameter => {
                LensCell::number(r.diameter, r.assumed(&["diameter", "clear_aperture"]))
            }
            LensCol::Thickness => LensCell::number(r.thickness, r.assumed(&["thickness"])),
            LensCol::Glass => glass_cell(r),
            LensCol::Spec => LensCell::text(r.spec_summary()),
        }
    }
}

/// マスの字の色
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Warn,
    Error,
}

/// 品の一覧のマス
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LensCell {
    pub text: String,
    pub tone: Tone,
    /// 右に寄せる（数）
    pub right: bool,
}

impl LensCell {
    fn text(text: String) -> LensCell {
        LensCell {
            text,
            tone: Tone::Plain,
            right: false,
        }
    }

    /// 数。見積りの値（仕様の `<名前>_source` が assumed）は「≈」を付けて注意の色にする
    fn number(x: f64, assumed: bool) -> LensCell {
        let (text, tone) = if !x.is_finite() {
            ("—".to_string(), Tone::Plain)
        } else if assumed {
            (format!("≈ {}", list_num(x)), Tone::Warn)
        } else {
            (list_num(x), Tone::Plain)
        };
        LensCell {
            text,
            tone,
            right: true,
        }
    }
}

/// 一覧の数の字（小数 3 桁まで）
pub fn list_num(x: f64) -> String {
    if x.is_finite() {
        fmt_num((x * 1e3).round() / 1e3)
    } else {
        "—".into()
    }
}

/// ガラスの列のマス: 置けない理由か、種類とガラス
fn glass_cell(r: &LensRow) -> LensCell {
    let glasses = r.glasses.join(" / ");
    let (text, tone) = if let Some(e) = &r.error {
        (lensbench_core::i18n::tr(e), Tone::Error)
    } else if r.is_incomplete() {
        (incomplete_text(r), Tone::Warn)
    } else if r.kind == RowKind::Splitter {
        (format!("BS {glasses}"), Tone::Plain)
    } else if r.mirror.is_some() {
        (tr("Mirror").to_string(), Tone::Plain)
    } else {
        let kind = category_label(&r.category).filter(|_| r.category != "lens");
        let t = match kind {
            Some(n) if glasses.is_empty() => n.to_string(),
            Some(n) => format!("{n} {glasses}"),
            None => glasses,
        };
        (t, Tone::Plain)
    };
    LensCell {
        tone,
        ..LensCell::text(text)
    }
}

/// 一覧に出す列（型番は必ず出す）
pub fn shown_cols(hide: &[String]) -> Vec<LensCol> {
    LensCol::ALL
        .into_iter()
        .filter(|c| *c == LensCol::Part || !hide.iter().any(|h| h == c.key()))
        .collect()
}

/// 列 c を一覧に出す・隠す（on）。hide は隠す列の名前（設定に書く並び）
pub fn show_col(hide: &mut Vec<String>, c: LensCol, on: bool) {
    hide.retain(|h| h != c.key());
    if !on {
        hide.push(c.key().to_string());
    }
}
