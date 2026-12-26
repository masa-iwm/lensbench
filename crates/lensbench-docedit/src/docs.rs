//! 開いている文書の並び（タブ）の決まり: 足す所、次・前、閉じた後に見せる文書、最近のファイル、タブと窓の題、
//! 閉じる前に聞く文。番号 `id` は画面が文書ごとに付ける

use crate::i18n::{tr, trf};

/// 最近のファイルに残す数
pub const RECENT_MAX: usize = 10;

/// 開いた・保存したファイルを最近のファイルの先頭に（Web 版の仮のファイルは次に開けないので入れない）
pub fn remember(recent: &mut Vec<String>, file: &str) {
    if file.starts_with("/downloads/") {
        return;
    }
    recent.retain(|x| x != file);
    recent.insert(0, file.to_string());
    recent.truncate(RECENT_MAX);
}

/// 新しいタブを入れる所（今の文書 `cur` の後ろ）
pub fn place(order: &[u64], cur: u64) -> usize {
    order
        .iter()
        .position(|&i| i == cur)
        .map_or(order.len(), |k| k + 1)
}

/// 文書 `id` の次・前（`back`）のタブ。端は回る。1 つしか無ければ None。今の文書を閉じた後は、前のタブを見せる
pub fn beside(order: &[u64], id: u64, back: bool) -> Option<u64> {
    let n = order.len();
    let k = order.iter().position(|&i| i == id)?;
    (n > 1).then(|| order[if back { k + n - 1 } else { k + 1 } % n])
}

/// タブの字（保存していない変更があれば印）
pub fn tab_text(name: &str, dirty: bool) -> String {
    if dirty {
        format!("● {name}")
    } else {
        name.to_string()
    }
}

/// 縮めたタブの名前の長さ（半角の字の数。全角の字は 2）と、そのうち頭に残す分
const SHORT: usize = 30;
const SHORT_HEAD: usize = 10;

/// 長い名前を、頭と終わりを残して縮める（続きのファイルの名前は終わりの方が違うことが多い）
pub fn short_name(name: &str) -> String {
    let wide = |c: char| if c.is_ascii() { 1 } else { 2 };
    if name.chars().map(wide).sum::<usize>() <= SHORT {
        return name.to_string();
    }
    let within = |cs: &mut dyn Iterator<Item = char>, room: usize| -> Vec<char> {
        let mut used = 0;
        cs.take_while(|&c| {
            used += wide(c);
            used <= room
        })
        .collect()
    };
    let head = within(&mut name.chars(), SHORT_HEAD);
    let mut tail = within(&mut name.chars().rev(), SHORT - SHORT_HEAD - 1);
    tail.reverse();
    head.into_iter().chain(['…']).chain(tail).collect()
}

/// タブに出す名前。`room` に全部が並べばそのまま、並ばなければ長い名前を縮める（[`short_name`]）。`width` は、名前が
/// その字のときのタブ 1 つの幅
pub fn tab_names(names: Vec<String>, room: f32, width: impl Fn(&str) -> f32) -> Vec<String> {
    if names.iter().map(|n| width(n)).sum::<f32>() <= room {
        return names;
    }
    names.iter().map(|n| short_name(n)).collect()
}

/// 窓の題。`name` は文書のファイルの名前（ファイルが無ければ None）
pub fn window_title(name: Option<&str>, dirty: bool) -> String {
    match name {
        Some(n) => format!("lensbench — {}", tab_text(n, dirty)),
        None if dirty => format!("lensbench — {}", tab_text(tr("(unsaved)"), true)),
        None => "lensbench".into(),
    }
}

/// 閉じる前に、保存していない変更をどうするか聞く文
#[derive(Debug, Clone, PartialEq)]
pub struct CloseAsk {
    pub text: String,
    /// 文の下に並べる文書の名前（1 枚を閉じるときは文に入れるので無い）
    pub names: Vec<String>,
    /// 「保存して閉じる」のボタン
    pub save: &'static str,
}

/// 複数のファイル（`n` 個）を一度に開くときに聞く文: 題と本文
pub fn ask_merge(n: usize) -> (String, String) {
    (
        trf("Open {} files", &[&n]),
        tr("Are these files the same lens at different positions (zoom, focus)? They can go into one document, with one state per file").into(),
    )
}

/// [`ask_merge`] の答えのボタン: 1 つの文書の状態に、それぞれのタブに
pub fn merge_choices() -> [&'static str; 2] {
    [tr("One document with states"), tr("Separate tabs")]
}

/// 文書 `name` の 1 枚を閉じる
pub fn ask_one(name: &str) -> CloseAsk {
    CloseAsk {
        text: trf("{} has unsaved changes. Save before closing it?", &[&name]),
        names: Vec::new(),
        save: tr("Save and close"),
    }
}

/// まとめて（すべて・ほかを）閉じる・アプリを終える。`names` は保存していない文書
pub fn ask_many(names: Vec<String>) -> CloseAsk {
    CloseAsk {
        text: tr("These documents have unsaved changes. Save before closing them?").into(),
        save: if names.len() == 1 {
            tr("Save and close")
        } else {
            tr("Save all and close")
        },
        names,
    }
}
