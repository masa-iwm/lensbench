//! 状態の表の窓の様子（[`View`]）: 表の中身を作り、表で貯めた操作を編集にする

use super::sheet::{Act, Row};
use super::*;
use lensbench_project::doc_ops::DocOp;
use lensbench_project::motions::MotionRole;
use lensbench_project::Project;

/// 表の表示の設定
#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    /// 状態で変えていない値の行も出す
    pub all: bool,
    /// 足した行（どの状態も基本と同じ値の系の値の行も出す。保存はしない）
    pub pinned: Vec<Item>,
    /// 名前を変えている構成（元の名前・新しい名前）
    pub renaming: Option<(String, String)>,
    /// 名前を変えられなかった理由（次に名前を変えるか構成を足すまで出す）
    pub rename_err: Option<String>,
    /// 面の値の基本の値（今の系から読めたとき覚えておく。今の状態が上書きしているときに使う）
    pub base_cache: HashMap<Face, Value>,
    /// 今の系の値が今の文書のものか（組み直しの途中は前の文書・状態のものなので、base_cache に覚えない）
    pub fresh: bool,
    /// 今のセルを動かした行の要素・群（文書の選択にする。当てる側が取り出す）
    pub picked: Option<Pick>,
    /// 描いた後に当てる編集（[`McEdit`]。当てる側が取り出す）
    pub pending: Vec<McEdit>,
    /// 次に描くとき今のセルにして見せる行（プロパティの印・面の表から足した行）
    pub show: Option<Item>,
    /// 状態から作る動きの間の点を解かず、補間だけにする
    pub interpolate: bool,
    /// 状態から作る動きの間の点で、解く量が動かす要素の間隔の下限 [mm]
    pub min_gap: f64,
    /// 動きに使わない状態
    pub unused: Vec<String>,
    /// 状態から作るよう頼まれた動きの役（頼む側が取り出す）
    pub make: Option<MotionRole>,
}

/// 状態 from の新しい名前 to が使えない理由（使えれば None）。states は今の状態の名前
fn state_name_error(states: &[String], from: &str, to: &str) -> Option<String> {
    if to.is_empty() {
        Some(tr("The state name is empty").into())
    } else if to != from && states.iter().any(|s| s == to) {
        Some(trf("There is already a state named {}", &[&to]))
    } else {
        None
    }
}

/// 状態 from の名前を to に変える操作（使えない名前は理由）
pub fn rename_state_ops(p: &Project, from: &str, to: &str) -> Result<Vec<DocOp>, String> {
    let states: Vec<String> = p.states.iter().map(|s| s.name.clone()).collect();
    if !states.iter().any(|s| s == from) {
        return Err(trf("No state {}", &[&from]));
    }
    let to = to.trim();
    match state_name_error(&states, from, to) {
        Some(e) => Err(e),
        None if to == from => Ok(Vec::new()),
        None => Ok(vec![DocOp::RenameState {
            state: from.into(),
            to: to.into(),
        }]),
    }
}

impl View {
    /// 状態 name を動きに使うかを替える
    pub fn toggle_used(&mut self, name: &str) {
        match self.unused.iter().position(|n| n == name) {
            Some(i) => drop(self.unused.remove(i)),
            None => self.unused.push(name.to_string()),
        }
    }

    /// 状態を足す: 今の状態を写してその右に（今の状態が無ければ基本の値で最後に）
    pub fn add_state(&mut self, c: &dyn McRead) {
        let from = current(c);
        self.pending.push(McEdit::AddState {
            name: next_config_name(c),
            after: from.clone(),
            from,
        });
    }

    /// 行 it を足す（足せない行はそのまま）
    pub fn add_row(&mut self, c: &dyn McRead, it: Item) {
        if !row_addable(c, &it) {
            return;
        }
        if !self.pinned.contains(&it) {
            self.pinned.push(it.clone());
        }
        self.pending.push(McEdit::AddRow(it));
    }

    /// コメントの行を足す
    pub fn add_comment(&mut self) {
        self.pending.push(McEdit::AddComment);
    }

    /// 打った名前（[`View::renaming`]）に決める。使えない名前は理由を [`View::rename_err`] に
    pub fn rename(&mut self, c: &dyn McRead) {
        let Some((from, to)) = self.renaming.take() else {
            return;
        };
        let to = to.trim().to_string();
        if let Some(e) = state_name_error(&c.states(), &from, &to) {
            self.rename_err = Some(e);
        } else if to != from {
            self.pending.push(McEdit::RenameState(from, to));
        }
    }

    /// 表の中身。面の行の基本の値を覚え、[`View::show`] の行を今のセルにして見せる
    pub fn sheet<'a>(&'a mut self, src: Source<'a>, parts: Parts<'a>) -> McSheet<'a> {
        let c = src.read;
        let states = c.states();
        let cur = current(c);
        let mut rows = items(c, self.all, &self.pinned);
        // 今の状態が上書きしていないときの今の系の値を覚える
        for it in &rows {
            if let Item::Face(f) = it {
                let key = Face {
                    idx: None,
                    ..f.clone()
                };
                let own = cur.as_deref().is_some_and(|n| c.own(it, n));
                if !own && self.fresh {
                    if let Some(v) = (src.now)(&key) {
                        self.base_cache.insert(key, v);
                    }
                }
            }
        }
        // 行の並び（右クリック・Ctrl+Shift+↑↓ で入れ替えた順。見え方の `mc_order` に保存し、元に戻すの対象）
        picks::sort_rows(&c.order(), &mut rows);
        let more = states.iter().any(|n| c.has_more(n));
        let cols: Vec<Option<String>> = std::iter::once(None)
            .chain(states.into_iter().map(Some))
            .collect();
        // 足した行を今の状態の列で見せる
        let aim = (self.show.take())
            .and_then(|it| rows.iter().position(|x| *x == it))
            .map(|r| (r, cols.iter().position(|n| *n == cur).unwrap_or(0) + 1));
        let mut rows: Vec<Row> = rows.into_iter().map(Row::It).collect();
        if more {
            rows.push(Row::More);
        }
        McSheet {
            src,
            rows,
            cols,
            cache: &self.base_cache,
            parts,
            acts: Default::default(),
            aim,
        }
    }

    /// 表で貯めた操作を編集（[`View::pending`]）にする
    pub fn apply(&mut self, c: &dyn McRead, done: Done) {
        let Done { mut rows, acts } = done;
        let mut head = None;
        for a in acts {
            match a {
                Act::Head(h) => head = Some(h),
                Act::Current(s) => self.pending.push(McEdit::Current(s)),
                Act::Clear(i, n) => self.pending.push(McEdit::Clear(rows[i].clone(), n)),
                Act::Set(i, st, v) => self.pending.push(McEdit::Set(rows[i].clone(), st, v)),
                Act::Pick(i, n, a) => self.pending.push(McEdit::Pick(rows[i].clone(), n, a)),
                Act::Remove(r) => {
                    let sel: Vec<Item> = r.filter_map(|i| rows.get(i).cloned()).collect();
                    self.pinned.retain(|x| !sel.contains(x));
                    // コメント行は見え方（番号で指す）、ほかは文書の値
                    let (cm, sel): (Vec<Item>, Vec<Item>) = sel
                        .into_iter()
                        .partition(|it| matches!(it, Item::Comment(_)));
                    if !sel.is_empty() {
                        self.pending.push(McEdit::RemoveRows(sel));
                    }
                    let ks: Vec<usize> = cm
                        .iter()
                        .filter_map(|it| match it {
                            Item::Comment(k) => Some(*k),
                            _ => None,
                        })
                        .collect();
                    if !ks.is_empty() {
                        self.pending.push(McEdit::RemoveComments(ks));
                    }
                }
                Act::Add(Some(it)) => self.add_row(c, it),
                Act::Add(None) => self.add_comment(),
                Act::Swap(a) => {
                    // 並べた順は見え方に持つ（保存し、元に戻すの対象）
                    if a + 1 < rows.len() {
                        rows.swap(a, a + 1);
                        self.pending.push(McEdit::Order(rows.clone()));
                    }
                }
            }
        }
        match head {
            Some(HeadAct::Copy(n)) => self.pending.push(McEdit::AddState {
                name: free_state_name(c, &n),
                from: Some(n.clone()),
                after: Some(n),
            }),
            Some(HeadAct::NewBase(n)) => self.pending.push(McEdit::AddState {
                name: next_config_name(c),
                from: None,
                after: Some(n),
            }),
            Some(HeadAct::WithPicks(n)) => self.pending.push(McEdit::WithPicks(n, rows)),
            Some(HeadAct::Move(n, d)) => self.pending.push(McEdit::MoveState(n, d)),
            Some(HeadAct::Remove(n)) => self.pending.push(McEdit::RemoveState(n)),
            Some(HeadAct::Rename(n)) => {
                self.renaming = Some((n.clone(), n));
                self.rename_err = None;
            }
            None => {}
        }
    }
}

/// 値 it を状態ごとに変える印（プロパティの値の横）の読み上げの名前と、もう表に行があるか。`pinned` は足した行。
/// 印を出さない値（文書に無い要素・ロックした要素の面）は None
pub fn row_mark(c: &dyn McRead, pinned: &[Item], it: &Item) -> Option<(String, bool)> {
    if it.id().is_some_and(|id| !c.has(id)) || !row_addable(c, it) {
        return None;
    }
    // 状態が無ければ表に行は無い（足したのを元に戻した後）
    let states = c.states();
    let on = states.iter().any(|n| c.own(it, n)) || !states.is_empty() && pinned.contains(it);
    Some((it.label(c), on))
}

/// 状態がまだ無い文書か（印を押してすぐ 2 つの状態を作らず、項目を出して確かめる）
pub fn stateless(c: &dyn McRead) -> bool {
    c.states().is_empty()
}

/// 今の状態（文書に無い名前は None）
fn current(c: &dyn McRead) -> Option<String> {
    let states = c.states();
    c.active().filter(|n| states.contains(n))
}

/// 「?」の説明
pub fn about() -> String {
    [
        tr("Each column is a state: a set of values that differ from the base. Each row is a value that some state changes. The colored column is the current state, the one the figure and the analyses show."),
        tr("The easiest way to add a row is the mark next to a value in the properties. \"+ Row\" adds one from a list."),
        tr("Double-click a column header to make it the current state; right-click it to copy, insert, move, rename or delete. Right-click a cell to use the base value or to pick up another state or row. Empty a cell (Delete) to use the base value. To delete rows, select them with the row numbers and press Delete."),
    ]
    .join("\n\n")
}
