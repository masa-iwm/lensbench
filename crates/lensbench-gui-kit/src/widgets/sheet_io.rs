//! 表の部品のコピー・貼り付け（表計算との行き来）。字の読み書きと貼る段取りは [`crate::table_io`]、
//! ここは表の部品（[`Sheet`]）をその形に見せる所と、貼る前の確かめの一覧

use egui::{RichText, Ui};

use super::{Cell, Kind, Out, Sheet, SheetState};
use crate::i18n::{tr, trf};
use crate::table_io::{self, Grid, Plan};

/// 表の部品を行き来の形に
struct G<'a>(&'a dyn Sheet);

impl Grid for G<'_> {
    fn rows(&self) -> usize {
        self.0.rows()
    }
    fn cols(&self) -> usize {
        self.0.cols()
    }
    fn col_name(&self, c: usize) -> String {
        self.0.col_name(c)
    }
    fn text(&self, r: usize, c: usize) -> String {
        self.0.cell(r, c).text
    }
    fn check(&self, r: usize, c: usize, text: &str) -> Result<String, String> {
        if let Some(why) = self.0.cell(r, c).ro {
            return Err(if why.is_empty() {
                tr("This cell cannot be changed").into()
            } else {
                why
            });
        }
        self.0.check(r, c, text)
    }
    fn key_col(&self) -> Option<usize> {
        self.0.key_col()
    }
    fn can_add(&self) -> bool {
        self.0.can_insert()
    }
    fn locked(&self, r: usize, c: usize) -> bool {
        self.0.cell(r, c).ro.is_some()
    }
}

/// セルの種類で見た値の確かめ（[`Sheet::check`] の既定）。書く字（真偽は `true`・`false` に）か理由
pub fn kind_check(cell: &Cell, text: &str) -> Result<String, String> {
    let t = text.trim();
    match &cell.kind {
        Kind::Num { .. } if t.is_empty() => Ok(t.into()),
        Kind::Num { int } => match t.parse::<f64>() {
            Ok(x) if *int && (x < 0.0 || x.fract() != 0.0) => {
                Err(trf("{} must be a whole number 0 or more", &[&t]))
            }
            Ok(_) => Ok(t.into()),
            Err(_) => Err(trf("{} is not a number", &[&t])),
        },
        Kind::Bool => match t.to_ascii_lowercase().as_str() {
            "true" | "1" => Ok("true".into()),
            "false" | "0" => Ok("false".into()),
            _ => Err(trf("{} is not one of {}", &[&t, &"true, false"])),
        },
        Kind::List { items, free: false } if !t.is_empty() => items
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(t))
            .map(|(k, _)| k.clone())
            .ok_or_else(|| tr("Not one of the choices").to_string()),
        _ => Ok(t.into()),
    }
}

/// 表まるごとを選んでいるか
fn whole(st: &SheetState, sh: &dyn Sheet) -> bool {
    st.sel().is_some_and(|(rs, cs)| {
        *rs.start() == 0
            && *rs.end() + 1 >= sh.rows()
            && *cs.start() == 0
            && *cs.end() + 1 >= sh.cols()
    }) && st.multi()
}

/// 写す字（タブ区切り）。範囲を選んでいればその範囲、でなければ今のセル。表まるごと（Ctrl+A）か all なら
/// 見出しつきで、表計算で直して貼り戻すと行と列を名前で合わせる
pub(super) fn copy_text(st: &SheetState, sh: &dyn Sheet, all: bool) -> Option<String> {
    let g = G(sh);
    if all || whole(st, sh) {
        if sh.rows() == 0 || sh.cols() == 0 {
            return None;
        }
        return Some(table_io::copy(
            &g,
            0..=sh.rows() - 1,
            0..=sh.cols() - 1,
            true,
        ));
    }
    let (r, c) = st.cur.filter(|x| x.0 < sh.rows())?;
    if !st.multi() {
        return Some(table_io::copy(&g, r..=r, c..=c, false));
    }
    let (rows, cols) = st.sel()?;
    Some(table_io::copy(&g, rows, cols, false))
}

/// 表まるごとを見出しつきで写した字（Ctrl+A・Ctrl+C と同じ。表ごとの試験から使う）
pub fn table_text(sh: &dyn Sheet) -> String {
    copy_text(&SheetState::default(), sh, true).unwrap_or_default()
}

/// text をセル at から貼るときの段取り（貼り付けと同じ。表ごとの試験から使う）
pub fn paste_plan(sh: &dyn Sheet, text: &str, at: (usize, usize)) -> Plan {
    table_io::plan(&G(sh), text, at, None)
}

/// 貼り付け: 段取りを作り、書けない値が無ければすぐ書く。あれば一覧を出して、残りを書くかを聞く
pub(super) fn paste(st: &mut SheetState, sh: &dyn Sheet, out: &mut Out, text: &str) {
    let Some(at) = st.cur else { return };
    let sel = st.multi().then(|| st.sel()).flatten();
    let p = table_io::plan(&G(sh), text, at, sel.clone());
    if p.problems.is_empty() {
        out.set.extend(p.writes);
    } else {
        st.pending = Some(Pending {
            text: text.to_string(),
            at,
            sel,
            plan: p,
        });
    }
}

/// 確かめを待っている貼り付け。押したときに今の表で段取りを作り直す（待つ間に元に戻す・ほかの編集で行が
/// 変わっても、違う行に書かない）
#[derive(Debug, Clone)]
pub(super) struct Pending {
    text: String,
    at: (usize, usize),
    sel: Option<(
        std::ops::RangeInclusive<usize>,
        std::ops::RangeInclusive<usize>,
    )>,
    pub(super) plan: Plan,
}

/// 貼る前の確かめの一覧（書けない値と、残りを書く・やめる）
pub(super) fn pending_ui(ui: &mut Ui, st: &mut SheetState, sh: &dyn Sheet, out: &mut Out) {
    let Some(p) = st.pending.as_ref().map(|x| &x.plan) else {
        return;
    };
    let mut done = None;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        let warn = ui.visuals().warn_fg_color;
        ui.label(
            RichText::new(trf("{} values cannot be pasted:", &[&p.problems.len()])).color(warn),
        );
        const SHOW: usize = 8;
        for q in p.problems.iter().take(SHOW) {
            let at = if q.col.is_empty() {
                trf("Line {}", &[&q.line])
            } else {
                trf("Line {}, {}", &[&q.line, &q.col])
            };
            let v = if q.value.is_empty() {
                String::new()
            } else {
                format!(" “{}”", q.value)
            };
            ui.label(RichText::new(format!("{at}{v}: {}", q.why)).small());
        }
        if p.problems.len() > SHOW {
            ui.label(RichText::new(trf("… and {} more", &[&(p.problems.len() - SHOW)])).small());
        }
        ui.horizontal(|ui| {
            let n = p.writes.len();
            if ui
                .add_enabled(n > 0, egui::Button::new(trf("Paste the other {}", &[&n])))
                .clicked()
            {
                done = Some(true);
            }
            if ui.button(tr("Cancel")).clicked() {
                done = Some(false);
            }
        });
    });
    if let Some(ok) = done {
        if let Some(mut q) = st.pending.take().filter(|_| ok) {
            // 今の表で作り直す。書けない値が変わったら（待つ間に表が変わった）一覧を出し直す
            let p = table_io::plan(&G(sh), &q.text, q.at, q.sel.clone());
            if p.problems == q.plan.problems {
                out.set.extend(p.writes);
            } else {
                q.plan = p;
                st.pending = Some(q);
            }
        }
        st.active = true;
    }
}
