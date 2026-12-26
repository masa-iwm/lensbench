//! 系のまとめ（レポートと Excel のブック）の並びを直す決まり: 節の名前・足せる節・動かす・解析の設定の字・ファイルの字

use lensbench_gui_base::i18n::tr;
use lensbench_project::report_layout::{ReportItem, ReportLayout};
use serde_json::{Map, Value};

use crate::ext::analysis_label;

/// 同梱の並び
pub fn builtin() -> ReportLayout {
    ReportLayout::with_analyses(&[])
}

/// 並びの JSON を読む。`check` は、解析がレポートに載せられるか（載せられなければ理由）
pub fn parse(
    v: &Value,
    check: impl Fn(&str) -> Result<(), String>,
) -> Result<ReportLayout, String> {
    let l = ReportLayout::from_value(v)?;
    for it in &l.items {
        if let ReportItem::Analysis(a) = it {
            check(&a.name)?;
        }
    }
    Ok(l)
}

/// 並びのファイル（JSON、末尾に改行）
pub fn file_text(l: &ReportLayout) -> String {
    serde_json::to_string_pretty(&l.to_value()).unwrap_or_default() + "\n"
}

/// 項目の名前（今の言語。節の見出しと同じ言葉）
pub fn item_label(it: &ReportItem) -> String {
    let en = match it {
        ReportItem::Summary => "System summary",
        ReportItem::States => "States",
        ReportItem::Layout { .. } => "Layout",
        ReportItem::Surfaces => "Surfaces",
        ReportItem::Lenses => "Lenses",
        ReportItem::Parts => "Parts list",
        ReportItem::Cardinal => "Cardinal points",
        ReportItem::Analysis(a) => return analysis_label(&a.name),
    };
    tr(en).to_string()
}

/// 足せる節（解析のほか。同じ節は 1 つだけ載るので、並びにある節は足せない）
pub fn fixed_items() -> [ReportItem; 7] {
    [
        ReportItem::Summary,
        ReportItem::States,
        ReportItem::Layout {
            labels: false,
            dims: false,
        },
        ReportItem::Surfaces,
        ReportItem::Lenses,
        ReportItem::Parts,
        ReportItem::Cardinal,
    ]
}

/// 解析のほかの節 it が、もう並び l にあるか（同じ節は 1 つだけ載る）
pub fn has_section(l: &ReportLayout, it: &ReportItem) -> bool {
    let kind = std::mem::discriminant(it);
    l.items.iter().any(|x| std::mem::discriminant(x) == kind)
}

/// 解析の設定の欄の字（空の設定は空の字）
pub fn params_text(m: &Map<String, Value>) -> String {
    if m.is_empty() {
        String::new()
    } else {
        Value::Object(m.clone()).to_string()
    }
}

/// 解析の設定の欄を読む（空は既定の設定）
pub fn read_params(t: &str) -> Result<Map<String, Value>, String> {
    if t.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(t) {
        Ok(Value::Object(m)) => Ok(m),
        Ok(_) => Err(tr("The settings must be a JSON object").to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// 並びの 1 行への操作
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Up(usize),
    Down(usize),
    Remove(usize),
}

impl Op {
    /// 並び v の行を動かす・外す（端を越える・無い行なら何もしない）
    pub fn apply<T>(self, v: &mut Vec<T>) {
        let n = v.len();
        match self {
            Op::Up(i) if i > 0 && i < n => v.swap(i - 1, i),
            Op::Down(i) if i + 1 < n => v.swap(i, i + 1),
            Op::Remove(i) if i < n => {
                v.remove(i);
            }
            _ => {}
        }
    }
}
