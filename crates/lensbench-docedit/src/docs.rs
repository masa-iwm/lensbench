//! 開いている文書の並び（タブ）の決まり: 足す所、次・前、閉じた後に見せる文書、最近のファイル、タブと窓の題、
//! 閉じる前に聞く文。番号 `id` は画面が文書ごとに付ける

use std::path::{Path, PathBuf};

use lensbench_core::vfs;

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

/// 文書のタブの字: [`tab_text`] に、実行（最適化など）の計算中なら印を付ける
pub fn tab_label(name: &str, dirty: bool, running: bool) -> String {
    let t = tab_text(name, dirty);
    if running {
        format!("▶ {t}")
    } else {
        t
    }
}

/// 縮めたタブの名前の長さ（半角の字の数。全角の字は 2）と、そのうち頭に残す分
const SHORT: usize = 30;
const SHORT_HEAD: usize = 10;

/// 字の幅（半角の字の数）
fn wide(c: char) -> usize {
    if c.is_ascii() {
        1
    } else {
        2
    }
}

/// 幅 `room` に、頭から何字入るか
fn fits(cs: impl Iterator<Item = char>, room: usize) -> usize {
    let mut used = 0;
    let fit = |c: &char| {
        used += wide(*c);
        used <= room
    };
    cs.take_while(fit).count()
}

/// 長い名前を、頭と終わりを残して縮める（続きのファイルの名前は終わりの方が違うことが多い）
pub fn short_name(name: &str) -> String {
    if name.chars().map(wide).sum::<usize>() <= SHORT {
        return name.to_string();
    }
    let all: Vec<char> = name.chars().collect();
    let head = &all[..fits(all.iter().copied(), SHORT_HEAD)];
    let tail = fits(all.iter().rev().copied(), SHORT - SHORT_HEAD - 1);
    let tail = &all[all.len() - tail..];
    head.iter().chain(&['…']).chain(tail).collect()
}

/// タブに出す名前。`room` に全部が並べばそのまま、並ばなければ長い名前を縮める（[`short_name`]。縮めると同じに
/// なる名前は、違う所を残す）。`width` は、名前が
/// その字のときのタブ 1 つの幅
pub fn tab_names(names: Vec<String>, room: f32, width: impl Fn(&str) -> f32) -> Vec<String> {
    if names.iter().map(|n| width(n)).sum::<f32>() <= room {
        return names;
    }
    let mut short: Vec<String> = names.iter().map(|n| short_name(n)).collect();
    for i in 0..names.len() {
        // 縮めると同じになる、違う名前の組
        let same = |k: &usize| short[*k] == short[i] && names[*k] != names[i];
        let mut group: Vec<usize> = (0..names.len()).filter(same).collect();
        if group.is_empty() {
            continue;
        }
        group.push(i);
        let all: Vec<&str> = group.iter().map(|k| names[*k].as_str()).collect();
        let at = first_difference(&all);
        let told: Vec<String> = all.iter().map(|n| short_name_at(n, at)).collect();
        for (k, t) in group.into_iter().zip(told) {
            short[k] = t;
        }
    }
    short
}

/// 名前が初めて違う所（字の番号）
fn first_difference(names: &[&str]) -> usize {
    let all: Vec<Vec<char>> = names.iter().map(|n| n.chars().collect()).collect();
    let same = |k: usize| all.iter().all(|c| c.get(k) == all[0].get(k));
    (0..).take_while(|k| same(*k)).count()
}

/// 長い名前を、頭と `at` 番目の字のあたりを残して縮める
fn short_name_at(name: &str, at: usize) -> String {
    let all: Vec<char> = name.chars().collect();
    // 違う所の前も少し見せる（「その1」の「その」）
    let from = at.saturating_sub(4).min(all.len());
    let head = fits(all.iter().copied(), SHORT_HEAD);
    // 頭と違う所の間を省くほど離れていなければ、頭から続ける
    let (head, from) = if from > head { (head, from) } else { (0, 0) };
    let room = SHORT - 1 - if head > 0 { SHORT_HEAD + 1 } else { 0 };
    let to = from + fits(all[from..].iter().copied(), room);
    let mut out: String = all[..head].iter().collect();
    if head > 0 {
        out.push('…');
    }
    out.extend(&all[from..to]);
    if to < all.len() {
        out.push('…');
    }
    out
}

/// 窓の題。`name` は文書のファイルの名前（ファイルが無ければ None）
pub fn window_title(name: Option<&str>, dirty: bool) -> String {
    match name {
        Some(n) => format!("lensbench — {}", tab_text(n, dirty)),
        None if dirty => format!("lensbench — {}", tab_text(tr("(unsaved)"), true)),
        None => "lensbench".into(),
    }
}

/// 閉じる前に聞く文書: 保存していない変更があるか、実行（最適化・差し替えなど）を計算している
#[derive(Debug, Clone, PartialEq)]
pub struct Losing {
    pub name: String,
    pub dirty: bool,
    pub running: bool,
}

/// 閉じる前に、保存していない変更と計算中の実行をどうするか聞く文
#[derive(Debug, Clone, PartialEq)]
pub struct CloseAsk {
    pub title: &'static str,
    pub text: String,
    /// 文の下に並べる文書（1 枚を閉じるときは文に入れるので無い）
    pub names: Vec<String>,
    /// 「保存して閉じる」のボタン（保存する変更が無ければ無い）
    pub save: Option<&'static str>,
    /// 保存しないで（計算をやめて）閉じるボタン
    pub discard: &'static str,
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

/// [`ask_merge`] を選ばずに閉じたときの知らせ
pub fn none_opened() -> &'static str {
    tr("No files were opened")
}

pub use lensbench_project::open::same_file;

/// 開こうとしたファイル `name` がもう開いているので、そのタブを出したときの知らせ。`changed` は、開いた後にファイルが
/// 書き換わっている
pub fn already_open(name: &str, changed: bool) -> String {
    match changed {
        false => trf("{} is already open, so its tab is shown", &[&name]),
        true => trf(
            "{} is already open, so its tab is shown. The file has changed since it was opened; File > Reload reads it again",
            &[&name],
        ),
    }
}

/// 開いた後に書き換わったファイル `name` に保存するときに聞く文: 題と本文
pub fn ask_changed(name: &str) -> (&'static str, String) {
    (
        tr("The file has changed"),
        trf("{} was changed by another tab or application after it was opened here. Overwriting it discards those changes", &[&name]),
    )
}

/// [`ask_changed`] の答えのボタン: 別の名前で保存する（失う物が無いので先）、上書きする。閉じれば保存しない
pub fn changed_choices() -> [&'static str; 2] {
    [tr("Save As…"), tr("Overwrite")]
}

/// 連番の画像 `n` 枚を `to` に書くと上書きになるファイル。保存の窓が確かめるのは `to` だけなので、書く前に見る
pub fn frames_taken(to: &Path, n: usize) -> Vec<PathBuf> {
    vfs::numbered(to, n).filter(|p| vfs::exists(p)).collect()
}

/// [`frames_taken`] の `taken` があるときに聞く文: 題と本文。答えのボタンは [`changed_choices`]
pub fn ask_frames(taken: &[PathBuf]) -> (&'static str, String) {
    let first = taken.first().and_then(|p| p.file_name());
    let first = first.unwrap_or_default().to_string_lossy();
    (
        tr("Numbered images already exist"),
        trf("{} of the images to be written already exist in the folder, starting with {}. Overwriting replaces them", &[&taken.len(), &first]),
    )
}

/// 文書 `docs` を閉じる・アプリを終える前に聞く。`one` は 1 枚を閉じるとき（まとめて閉じる・終えるなら名前を並べる）
pub fn ask_close(docs: &[Losing], one: bool) -> CloseAsk {
    let dirty = docs.iter().filter(|d| d.dirty).count();
    let running = docs.iter().any(|d| d.running);
    let name = docs.first().filter(|_| one).map(|d| &d.name);
    let mut text = match (name, dirty) {
        (Some(n), 0) => trf("{} is still calculating. Closing it stops the calculation, and there will be no result.", &[n]),
        (None, 0) => tr("These documents are still calculating. Closing them stops the calculations, and there will be no results.").into(),
        (Some(n), _) => trf("{} has unsaved changes. Save before closing it?", &[n]),
        (None, _) => tr("These documents have unsaved changes. Save before closing them?").into(),
    };
    if running && dirty > 0 {
        text.push(' ');
        text.push_str(tr(
            "Either way, the calculation still running stops, and there will be no result.",
        ));
    }
    let row = |d: &Losing| {
        let t = tab_text(&d.name, d.dirty);
        match d.running {
            true => trf("{} (calculating)", &[&t]),
            false => t,
        }
    };
    CloseAsk {
        title: match dirty {
            0 => tr("Calculating"),
            _ => tr("Unsaved changes"),
        },
        text,
        names: match one {
            true => Vec::new(),
            false => docs.iter().map(row).collect(),
        },
        save: match dirty {
            0 => None,
            1 => Some(tr("Save and close")),
            _ => Some(tr("Save all and close")),
        },
        discard: match dirty {
            0 => tr("Stop and close"),
            _ => tr("Close without saving"),
        },
    }
}
