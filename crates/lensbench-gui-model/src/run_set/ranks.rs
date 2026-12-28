//! 並べる状態の欄を書き換えたとき、変数・項の「状態」（並びの中の番号）を、同じ名前の状態に付いて行かせる。並びから
//! 外した状態を指す番号には印 [`GONE`] を付ける（回すと断られ、戻すと外れる）。
//!
//! 欄は 1 字ごとに変わるので、書き換えを始めたときの並びと番号を覚え（[`Ranks`]）、いつもそこから付け直す。
//! 番号の指す状態がまだ決まっていない所（空の欄から打ち始めたとき、打ち間違えて無い名前になった所）は、並びに名前が
//! 入ったときに決める

use lensbench_project::row_refs::Configs;

use super::follow::GONE;
use super::opt::{OptSet, TermRow, VarRow};
use super::rows;
use super::swap::SwapSet;

/// 書き換えを始めたときの並びと番号。設定の中身ではないので、比べるときは数えない
#[derive(Clone, Debug, Default)]
pub struct Ranks {
    /// 番号が指す状態の名前の並び（始めたときの並び。決まっていなかった所は後から入る）
    states: Vec<String>,
    /// 空の欄から打ち始めて、まだ後ろに書き足しているだけ
    typing: bool,
    /// 後から入れた最後の所。続けて書き足している間は、名前もそのまま伸びる（tele の後の tele2）
    filled: Option<usize>,
    /// そのときの番号の字
    first: Vec<String>,
    /// 最後に付け直した後の並びの欄と番号。違っていれば、ほかの所で変わったので始め直す
    list: String,
    last: Vec<String>,
}

impl PartialEq for Ranks {
    fn eq(&self, _: &Ranks) -> bool {
        true
    }
}

/// 並びの欄 list が並べる状態の名前。all は文書の状態
fn listed(list: &str, all: &[String]) -> Vec<String> {
    match Configs::text(list) {
        Configs::One => Vec::new(),
        Configs::All => all.to_vec(),
        Configs::Named(v) => v.into_iter().map(str::to_owned).collect(),
    }
}

fn numbers(vars: &mut [VarRow], terms: &mut [TermRow]) -> Vec<String> {
    let mut out = Vec::new();
    rows::ranks(vars, terms, &mut |s| {
        out.push(s.to_string());
        None
    });
    out
}

/// 名前 s の状態があるか（打っている途中の字でないか）。差し替え探索は、ある状態だけを選ぶので all を渡さない
fn known(s: &str, all: &[String]) -> bool {
    all.is_empty() || all.iter().any(|x| x == s) || s.parse::<usize>().is_ok()
}

impl Ranks {
    /// 並びが new になったので、番号の指す状態を決める。added は後ろに書き足しただけか
    fn name(&mut self, new: &[String], added: bool, all: &[String]) {
        self.typing &= added;
        // 1 つだけの状態を別の 1 つに替えたときは、その状態で同じ変数・項を使う
        let swapped = matches!((&self.states[..], new), ([_], [x]) if known(x, all));
        if self.typing || swapped {
            (self.states, self.filled) = (new.to_vec(), None);
            return;
        }
        self.filled = self.filled.filter(|i| added && i + 1 == new.len());
        if let Some(i) = self.filled {
            self.states[i] = new[i].clone();
        }
        for (i, x) in new.iter().enumerate() {
            if !known(x, all) || self.states.contains(x) {
                continue;
            }
            let n = self.states.len();
            match self.states.get_mut(i) {
                Some(s) if !known(s, all) => *s = x.clone(),
                None if i == n => self.states.push(x.clone()),
                _ => continue,
            }
            self.filled = Some(i);
        }
    }

    /// 並びの欄が before から after に変わった
    fn follow(
        &mut self,
        (vars, terms): (&mut [VarRow], &mut [TermRow]),
        (before, after): (&str, &str),
        all: &[String],
    ) {
        let now = numbers(vars, terms);
        if self.list != before || self.last != now {
            self.states = listed(before, all);
            self.typing = self.states.is_empty();
            self.filled = None;
            self.first = now;
        }
        let new = listed(after, all);
        self.name(&new, after.starts_with(before), all);
        let to = |s: &str| -> String {
            // 項の欄の空は 1 番目のこと。1 番目に戻れば空に戻す
            let s = if s.is_empty() { "1" } else { s };
            let n = s.parse::<usize>().ok();
            let old = n.and_then(|n| self.states.get(n.checked_sub(1)?));
            match old {
                // 並べていない間と、指す状態が決まっていない所は、始めたときの番号のまま。1 つだけの状態を打ち直す途中も
                _ if self.states.len() == 1 && new.len() == 1 => s.to_string(),
                Some(old) if !new.is_empty() && known(old, all) => {
                    match new.iter().position(|x| x == old) {
                        Some(i) => (i + 1).to_string(),
                        None => format!("{s}{GONE}"),
                    }
                }
                _ => s.to_string(),
            }
        };
        let mut next = self.first.iter().map(|s| match (s.as_str(), to(s)) {
            ("", n) if n == "1" => String::new(),
            (_, n) => n,
        });
        rows::ranks(vars, terms, &mut |_| next.next());
        self.list = after.to_string();
        self.last = numbers(vars, terms);
    }
}

impl OptSet {
    /// 並べる状態の欄を before から書き換えた後に呼ぶ。all は文書の状態の名前
    pub fn follow_states(&mut self, before: &str, all: &[String]) {
        let after = self.states().to_string();
        if after != before {
            let rows = (&mut self.vars[..], &mut self.terms[..]);
            self.ranks.follow(rows, (before, &after), all);
        }
    }
}

impl SwapSet {
    /// 一緒に評価する状態を before から変えた後に呼ぶ
    pub(super) fn follow_states(&mut self, before: &[String]) {
        let (before, after) = (before.join(","), self.states.join(","));
        let rows = (&mut [][..], &mut self.terms[..]);
        self.ranks.follow(rows, (&before, &after), &[]);
        // 打っている途中の字が無いので、1 つだけにした状態をどの番号も指していれば、そこから始め直す
        let r = &mut self.ranks;
        if self.states.len() == 1 && r.last.iter().all(|s| !s.ends_with(GONE)) {
            (r.states, r.first, r.filled) = (self.states.clone(), r.last.clone(), None);
        }
    }
}
