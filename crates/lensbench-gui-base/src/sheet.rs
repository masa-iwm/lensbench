//! 書き換える表の決まり。GUI のツールキットに依らない（表の部品は、egui なら lensbench-gui-kit の `widgets::sheet`）。
//!
//! - [`Cell`]・[`Kind`]: 1 つのセルの値の種類と見せ方
//! - [`Sheet`]: 表の中身（セルを返し、書き換えを受ける）。表ごとに 1 つ作る
//! - 行の操作（[`duplicate`]・[`move_rows`]・[`write_cells`]・[`keep_range`]）と、Delete で消すもの（[`deleting`]）
//! - 打って決めた字を書く（[`commit`]）、選んだ範囲の全部に同じ値を書く（[`fill`]）
//! - コピーと貼り付けの段取り（[`copy`]・[`copy_all`]・[`paste`]。字の読み書きは [`crate::table_io`]）

use std::ops::RangeInclusive;

use crate::i18n::{n_, tr, trf};
use crate::num::Step;

#[path = "sheet_io.rs"]
mod io;
pub use io::{
    copy, copy_all, csv_file, kind_check, paste, paste_plan, round_trip_check, Pasted, Pending,
    Range,
};

/// セルの値の種類（書き方・描き方・ドラッグ）
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Text,
    /// 数（右寄せ、ドラッグで増減。int は整数で 0 以上）
    Num {
        int: bool,
    },
    /// 候補（名前, 説明）から選ぶ。free なら候補に無い文字も書ける
    List {
        items: Vec<(String, String)>,
        free: bool,
    },
    /// true・false（チェックボックス、Space で切り替え）
    Bool,
}

/// 1 つのセル
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub text: String,
    pub kind: Kind,
    /// 変えられない理由（Some なら書き換えない）
    pub ro: Option<String>,
    /// 空のときに薄く出す文字（既定の値など）
    pub hint: String,
    /// ポインタを当てたときの説明
    pub tip: String,
    /// 出す文字が値と違うとき（候補の訳した名前など）
    pub shown: Option<String>,
    /// 枠で目立たせる（マルチコンフィグの表のその構成で変えた値など）
    pub mark: bool,
    /// 文字を右のセルへはみ出して描く（コメントの行。右のセルは空にしておく）
    pub overflow: bool,
    /// 注意の色の枠で目立たせる（動かす量の範囲の外の値など。理由は tip に）
    pub warn: bool,
}

impl Cell {
    fn of(text: impl Into<String>, kind: Kind) -> Cell {
        Cell {
            text: text.into(),
            kind,
            ro: None,
            hint: String::new(),
            tip: String::new(),
            shown: None,
            mark: false,
            overflow: false,
            warn: false,
        }
    }
    pub fn text(t: impl Into<String>) -> Cell {
        Cell::of(t, Kind::Text)
    }
    pub fn num(t: impl Into<String>) -> Cell {
        Cell::of(t, Kind::Num { int: false })
    }
    pub fn int(t: impl Into<String>) -> Cell {
        Cell::of(t, Kind::Num { int: true })
    }
    pub fn list(t: impl Into<String>, items: Vec<(String, String)>, free: bool) -> Cell {
        Cell::of(t, Kind::List { items, free })
    }
    /// 数の値: 写す・書き始める字は全桁、見せる字は短く
    pub fn value(x: f64) -> Cell {
        Cell::num(crate::table_io::full(x)).shown(lensbench_core::text::fmt_num(x))
    }
    /// 真偽。中身の文字（書く・写す）は true・false、見せる文字は「はい」「いいえ」
    pub fn boolean(b: bool) -> Cell {
        let [(yes, yes_shown), (no, no_shown)] = Cell::bool_items();
        let (text, shown) = if b { (yes, yes_shown) } else { (no, no_shown) };
        Cell::of(text, Kind::Bool).shown(shown)
    }
    /// 真偽の欄の候補（中身の文字と見せる文字）
    pub fn bool_items() -> [(&'static str, &'static str); 2] {
        [("true", tr("yes")), ("false", tr("no"))]
    }
    /// 何も無いセル（その行に無い列）
    pub fn empty() -> Cell {
        Cell {
            ro: Some(String::new()),
            ..Cell::text("")
        }
    }
    pub fn hint(mut self, h: impl Into<String>) -> Cell {
        self.hint = h.into();
        self
    }
    pub fn tip(mut self, t: impl Into<String>) -> Cell {
        self.tip = t.into();
        self
    }
    pub fn shown(mut self, t: impl Into<String>) -> Cell {
        self.shown = Some(t.into());
        self
    }
    pub fn overflow(mut self) -> Cell {
        self.overflow = true;
        self
    }
    /// 注意の枠と、その理由（ポインタを当てたときの説明）
    pub fn warn(mut self, why: impl Into<String>) -> Cell {
        self.warn = true;
        self.tip = why.into();
        self
    }
    pub fn mark(mut self, m: bool) -> Cell {
        self.mark = m;
        self
    }
    pub fn ro(mut self, why: Option<String>) -> Cell {
        self.ro = why;
        self
    }
    /// 数のセルか
    pub fn numeric(&self) -> bool {
        matches!(self.kind, Kind::Num { .. })
    }
}

/// 表の中身
pub trait Sheet {
    fn rows(&self) -> usize;
    fn cols(&self) -> usize;
    /// 列の見出し（`cur` は今の行。行の種類で見出しが変わる表がある）
    fn header(&self, col: usize, cur: Option<usize>) -> String;
    fn header_tip(&self, _col: usize, _cur: Option<usize>) -> String {
        String::new()
    }
    /// 列を表の幅いっぱいに等分して広げるか（[`Sheet::width`] は最小の幅になる）
    fn stretch(&self) -> bool {
        false
    }
    /// 今の状態の列か（見出しの字とセルの薄い地に、今の状態の色を付ける）
    fn col_active(&self, _col: usize) -> bool {
        false
    }
    /// 列の初めの幅
    fn width(&self, _col: usize) -> f32 {
        70.0
    }
    fn cell(&self, row: usize, col: usize) -> Cell;
    /// 数のセルの刻みの種類
    fn step(&self, row: usize, col: usize) -> Step {
        Step::of(self.cell(row, col).kind == Kind::Num { int: true })
    }
    /// セルを書き換える（決められなければ理由）
    fn set(&mut self, row: usize, col: usize, text: &str) -> Result<(), String>;
    /// 貼る前の確かめ: text を書けるか（書く字か理由）。既定はセルの種類で見る（[`kind_check`]）。
    /// 変えられないセル（`ro`）は表の部品の側で除くので、ここでは見なくてよい
    fn check(&self, row: usize, col: usize, text: &str) -> Result<String, String> {
        kind_check(&self.cell(row, col), text)
    }
    /// 列の名前（見出しつきで写す・貼るときに合わせる。今の状態の ▶ などの飾りを除いた見出し）
    fn col_name(&self, col: usize) -> String {
        self.header(col, None)
    }
    /// 目立たせる行か（ほかの表・図で選んだ物の行）
    fn lit(&self, _row: usize) -> bool {
        false
    }
    /// 行の名前の列（見出しつきで貼るとき、行をこの列の値で合わせる。名前の無い表は None で、上から順に当てる）
    fn key_col(&self) -> Option<usize> {
        None
    }
    /// 1 行だけを選ぶ列か（主波長など。範囲の全部に同じ値を書かない）
    fn single(&self, _col: usize) -> bool {
        false
    }
    /// 空の行を at（0..=rows）に足す。足せない表は false
    fn insert(&mut self, _at: usize) -> bool {
        false
    }
    /// 行を消す・動かすことができる表か（既定は空の行を足せる表）
    fn rows_editable(&self) -> bool {
        self.can_insert()
    }
    /// 行を消す（1 行も消せなければ、消さずに理由）
    fn remove(&mut self, _rows: RangeInclusive<usize>) -> Result<(), String> {
        Err(tr("Rows of this table cannot be deleted").into())
    }
    /// 行 a と a+1 を入れ替える（行の順を変えられない表は false）
    fn swap(&mut self, _a: usize) -> bool {
        false
    }
    /// 空の行を足せる表か（false なら右クリックの欄に行の挿入・複製を出さない）
    fn can_insert(&self) -> bool {
        true
    }
    /// 行 row を消せるか（既定は表で決まる。決まった行を並べ、足した行だけ消せる表では行ごとに。消せない行には ✖ と
    /// 右クリックの「行を削除」を出さず、Delete は書いた値を空に戻す）
    fn can_remove(&self, _row: usize) -> bool {
        self.rows_editable()
    }
    /// 列を見出しのドラッグで動かせるか
    fn can_move_col(&self, _col: usize) -> bool {
        false
    }
    /// 列 from を列 to の位置へ動かす（動かしたか）
    fn move_col(&mut self, _from: usize, _to: usize) -> bool {
        false
    }
    /// 最後の行の下の空の行の左端のセル（ここに書くと行を足す）。None なら空の行を出さない。
    /// full が false のときは描くだけ（候補は要らない）
    fn new_row(&self, _full: bool) -> Option<Cell> {
        None
    }
    /// 空の行の左端に text を書いて行を足す（既定は最後に空の行を足して左端の列に書く。書けなければ足した行を消す）
    fn add_row(&mut self, text: &str) -> Result<(), String> {
        let at = self.rows();
        if !self.insert(at) {
            return Err(String::new());
        }
        let r = self.set(at, 0, text);
        if r.is_err() {
            let _ = self.remove(at..=at);
        }
        r
    }
}

/// 打って決めた字 text を (row, col) に書く。数のセルは全角も読む（IME を ON にしたまま打った数）。
/// 最後の行の下の空の行なら行を足す（字が空なら何もしない）
pub fn commit(sh: &mut dyn Sheet, row: usize, col: usize, text: &str) -> Result<(), String> {
    let new = row >= sh.rows();
    if new && text.trim().is_empty() {
        return Ok(());
    }
    let num = if new {
        sh.new_row(false).is_some_and(|cell| cell.numeric())
    } else {
        sh.cell(row, col).numeric()
    };
    let half = num.then(|| crate::num::half_width(text));
    let text = half.as_deref().unwrap_or(text);
    if new {
        sh.add_row(text)
    } else {
        sh.set(row, col, text)
    }
}

/// 範囲を選んで候補を開いたときに、一覧の下に出す文（`tr` に渡す）
pub const RANGE: &str = n_("The value you choose goes into the whole selected range");

/// at に決めた字 text を、選んだ範囲の全部にも書く。at に書けなければ何も書かずに理由、書けたら飛ばしたセルの知らせ
/// （[`skipped`]）を返す。
///
/// - 候補・チェックのセルで決めたときは、同じ種類のセルだけに書く。同じ列なら、そのセルが受ける値を。ほかの列なら、その列の
///   候補に同じ値があるときだけ（状態が列の表では、列をまたいで効かせる）。whole（行の全体を選んでいる）なら同じ列だけ
/// - 打つセルで決めたときは、書けるセルの全部に
/// - 受けない値・変えられないセルは飛ばす。その行に無い列（理由が空の `ro`）は数えない
pub fn fill(
    sh: &mut dyn Sheet,
    (rows, cols): Range,
    whole: bool,
    at: (usize, usize),
    text: &str,
) -> Result<Option<String>, String> {
    let new = at.0 >= sh.rows();
    let kind = if new {
        Kind::Text
    } else {
        sh.cell(at.0, at.1).kind
    };
    commit(sh, at.0, at.1, text)?;
    let pick = matches!(kind, Kind::List { .. } | Kind::Bool);
    if new || pick && sh.single(at.1) {
        return Ok(None);
    }
    let (mut n, mut first) = (0, String::new());
    let mut skip = |why: String| {
        if !why.is_empty() {
            n += 1;
            if first.is_empty() {
                first = why;
            }
        }
    };
    let n_rows = sh.rows();
    for r in rows.filter(|&r| r < n_rows) {
        for c in cols.clone().filter(|&c| (r, c) != at) {
            let cell = sh.cell(r, c);
            let alike = std::mem::discriminant(&cell.kind) == std::mem::discriminant(&kind);
            let same = c == at.1;
            if pick && !same {
                let has = match &cell.kind {
                    Kind::List { items, .. } => {
                        items.iter().any(|x| x.0.eq_ignore_ascii_case(text.trim()))
                    }
                    _ => true,
                };
                if whole || !alike || !has {
                    continue;
                }
            }
            if let Some(why) = cell.ro {
                if alike {
                    skip(why);
                }
                continue;
            }
            if pick && !alike {
                skip(tr("Not one of the choices").into());
                continue;
            }
            // 候補・チェックのセルは、貼るときと同じ確かめを通した字を。今と同じ値なら書かない（状態の表では、書くと
            // その状態だけの値になる）
            let done = match cell.kind {
                Kind::List { .. } | Kind::Bool => match sh.check(r, c, text) {
                    Ok(t) if t == cell.text => Ok(()),
                    Ok(t) => sh.set(r, c, &t),
                    Err(why) => Err(why),
                },
                _ => commit(sh, r, c, text),
            };
            if let Err(why) = done {
                skip(why);
            }
        }
    }
    Ok(skipped(n, &first))
}

/// 範囲に書いたときに飛ばしたセルの数 n と最初の理由の知らせ（飛ばさなければ None）
pub fn skipped(n: usize, why: &str) -> Option<String> {
    (n > 0).then(|| trf("{} cells were not changed: {}", &[&n, &why]))
}

/// Delete で消すもの
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Deleting {
    /// 行ごと（[`Sheet::remove`]）
    Rows(RangeInclusive<usize>),
    /// 中身だけ（空を書くセル）
    Cells(Vec<(usize, usize)>),
}

/// 選んだ範囲（行, 列）で Delete を押したときに消すもの。whole は行の全体を選んでいるか（行の頭・Shift+Space で
/// 選んだとき。セルの範囲がたまたま全部の列に渡っているだけなら false）: 消せる行があれば行を、でなければ中身を消す
pub fn deleting(
    sh: &dyn Sheet,
    (rows, cols): (RangeInclusive<usize>, RangeInclusive<usize>),
    whole: bool,
) -> Deleting {
    if whole && rows.clone().any(|r| sh.can_remove(r)) {
        return Deleting::Rows(rows);
    }
    let cells = rows
        .filter(|&r| r < sh.rows())
        .flat_map(|r| cols.clone().map(move |c| (r, c)))
        .filter(|&(r, c)| sh.cell(r, c).ro.is_none());
    Deleting::Cells(cells.collect())
}

/// n 行から消す行の範囲（1 行は要る表。全部の行なら最初の行は残す）。消せる行が無ければ理由
pub fn keep_range(n: usize, rows: RangeInclusive<usize>) -> Result<(usize, usize), String> {
    let last = || tr("The last row cannot be deleted (at least 1 row is needed)").to_string();
    let hi = (*rows.end()).min(n.checked_sub(1).ok_or_else(last)?);
    let lo = match *rows.start() {
        0 if hi + 1 == n => 1,
        lo => lo,
    };
    (lo <= hi).then_some((lo, hi)).ok_or_else(last)
}

/// rows の写しを rows の下に挿入する（空の行を足して、変えられるセルを順に書く。足せない表は false）。
/// 写せなかったセルの最初の理由を err に
pub fn duplicate(
    sh: &mut dyn Sheet,
    rows: RangeInclusive<usize>,
    err: &mut Option<String>,
) -> bool {
    if *rows.end() >= sh.rows() {
        return false;
    }
    let src: Vec<Vec<(String, bool)>> = rows
        .clone()
        .map(|r| {
            (0..sh.cols())
                .map(|c| {
                    let cell = sh.cell(r, c);
                    (cell.text, cell.ro.is_none())
                })
                .collect()
        })
        .collect();
    let at = rows.end() + 1;
    for (i, row) in src.iter().enumerate() {
        if !sh.insert(at + i) {
            return i > 0;
        }
        // 左の列から（種類の列を先に書くと、その種類の欄が後の列に出る）
        for (c, (t, editable)) in row.iter().enumerate() {
            if *editable && sh.cell(at + i, c).ro.is_none() {
                if let Err(e) = sh.set(at + i, c, t) {
                    if err.is_none() && !e.is_empty() {
                        *err = Some(e);
                    }
                }
            }
        }
    }
    true
}

/// 行 rows を d 行（負は上）動かす。1 行ずつ入れ替え、表の端か、入れ替えられない行で止める。動いた行の数（負は上）
pub fn move_rows(sh: &mut dyn Sheet, rows: RangeInclusive<usize>, d: i32) -> i64 {
    let (mut lo, mut hi) = (*rows.start(), *rows.end());
    let step = i64::from(d.signum());
    let mut moved = 0;
    for _ in 0..d.unsigned_abs() {
        let ok = if d < 0 {
            lo > 0 && (lo..=hi).all(|i| sh.swap(i - 1))
        } else {
            hi + 1 < sh.rows() && (lo..=hi).rev().all(|i| sh.swap(i))
        };
        if !ok {
            break;
        }
        moved += step;
        (lo, hi) = ((lo as i64 + step) as usize, (hi as i64 + step) as usize);
    }
    moved
}

/// セル（行, 列, 字）を順に書く。行が足りなければ足す（足せない表では、その行を飛ばす）。
/// 1 つでも書けたかと、書けなかった最初の理由
pub fn write_cells(
    sh: &mut dyn Sheet,
    cells: Vec<(usize, usize, String)>,
) -> (bool, Option<String>) {
    let (mut changed, mut err) = (false, None);
    for (r, c, t) in cells {
        while r >= sh.rows() {
            if !sh.insert(sh.rows()) {
                break;
            }
        }
        if r < sh.rows() {
            match sh.set(r, c, &t) {
                Ok(()) => changed = true,
                Err(e) if !e.is_empty() && err.is_none() => err = Some(e),
                Err(_) => {}
            }
        }
    }
    (changed, err)
}

#[cfg(test)]
#[path = "sheet_tests.rs"]
mod tests;
