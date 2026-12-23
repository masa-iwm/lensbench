//! 表の決まりを、ツールキットを通さずに確かめる

use super::*;

/// 打って決めた字: 数の列は全角を半角にし、字の列はそのまま。最後の行の下は行を足し、空の字なら足さない
#[test]
fn typed_text_is_committed() {
    let mut t = tab(&[("a", "1")]);
    commit(&mut t, 0, 1, "ー１２。５").unwrap();
    commit(&mut t, 0, 0, "Ａ").unwrap();
    assert_eq!(t.0, [["Ａ".to_string(), "-12.5".to_string()]]);
    commit(&mut t, 1, 0, " ").unwrap();
    assert_eq!(t.0.len(), 1);
    commit(&mut t, 1, 0, "b").unwrap();
    assert_eq!(t.0[1][0], "b");
    assert!(commit(&mut t, 2, 0, "x").is_err());
    assert_eq!(t.0.len(), 2);
}

/// 名前（書けない字は `x`）・数・変えられない列。`.1` は足せる行の数の上限
struct Tab(Vec<[String; 2]>, usize);

fn tab(rows: &[(&str, &str)]) -> Tab {
    let rows: Vec<_> = rows
        .iter()
        .map(|(a, b)| [a.to_string(), b.to_string()])
        .collect();
    Tab(rows, 99)
}

impl Sheet for Tab {
    fn rows(&self) -> usize {
        self.0.len()
    }
    fn cols(&self) -> usize {
        3
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        ["Name", "Value", "Fixed"][col].into()
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        match col {
            0 => Cell::text(&self.0[row][0]),
            1 => Cell::num(&self.0[row][1]),
            _ => Cell::text("f").ro(Some("fixed".into())),
        }
    }
    fn set(&mut self, row: usize, col: usize, text: &str) -> Result<(), String> {
        if text == "x" {
            return Err("no x".into());
        }
        self.0[row][col] = text.into();
        Ok(())
    }
    fn key_col(&self) -> Option<usize> {
        Some(0)
    }
    fn insert(&mut self, at: usize) -> bool {
        let ok = self.0.len() < self.1;
        if ok {
            self.0.insert(at, Default::default());
        }
        ok
    }
    fn remove(&mut self, rows: RangeInclusive<usize>) -> Result<(), String> {
        self.0.drain(rows);
        Ok(())
    }
    fn swap(&mut self, a: usize) -> bool {
        // 「pin」の行は動かない
        let ok = self.0[a][0] != "pin" && self.0[a + 1][0] != "pin";
        if ok {
            self.0.swap(a, a + 1);
        }
        ok
    }
}

fn names(t: &Tab) -> String {
    t.0.iter()
        .map(|r| r[0].as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn a_part_is_copied_bare_and_the_whole_table_with_headings() {
    let t = tab(&[("a", "1"), ("b", "2")]);
    assert_eq!(copy(&t, (0..=1, 1..=1)).unwrap(), "1\n2");
    assert_eq!(copy(&t, (1..=1, 0..=0)).unwrap(), "b");
    let all = copy(&t, (0..=1, 0..=2)).unwrap();
    assert_eq!(all, "Name\tValue\tFixed\na\t1\tf\nb\t2\tf");
    assert_eq!(all, copy_all(&t));
    // 最後の空の行・空の表
    assert_eq!(copy(&t, (2..=2, 0..=0)), None);
    assert_eq!(copy_all(&tab(&[])), "");
    round_trip_check(&t).unwrap();
}

#[test]
fn values_are_checked_by_kind() {
    let int = Cell::int("1");
    assert_eq!(kind_check(&int, " 3 ").unwrap(), "3");
    assert!(kind_check(&int, "1.5").is_err() && kind_check(&int, "-1").is_err());
    assert!(kind_check(&Cell::num("1"), "abc").is_err());
    assert_eq!(kind_check(&Cell::boolean(false), "TRUE").unwrap(), "true");
    let items = vec![("Even".to_string(), String::new())];
    let list = |free| Cell::list("", items.clone(), free);
    assert_eq!(kind_check(&list(false), "even").unwrap(), "Even");
    assert!(kind_check(&list(false), "odd").is_err());
    assert_eq!(kind_check(&list(true), "odd").unwrap(), "odd");
}

/// 書けない値があれば聞き、待つ間に行が入れ替わっても名前の行に書く。書けない値が変わったら聞き直す
#[test]
fn a_waiting_paste_follows_the_table() {
    let mut t = tab(&[("a", "1"), ("b", "2")]);
    let text = "Name\tValue\na\tbad\nb\t5";
    let ask = |t: &Tab| match paste(t, text.into(), (0, 0), None) {
        Pasted::Ask(p) => p,
        Pasted::Write(w) => panic!("{w:?}"),
    };
    let p = ask(&t);
    assert_eq!(p.plan.problems.len(), 1);
    assert!(t.swap(0));
    let Pasted::Write(w) = p.accept(&t) else {
        panic!("asked again")
    };
    assert_eq!(write_cells(&mut t, w), (true, None));
    assert_eq!(t.0, tab(&[("b", "5"), ("a", "1")]).0);

    let p = ask(&t);
    t.0.push(["b".into(), "7".into()]);
    let Pasted::Ask(p) = p.accept(&t) else {
        panic!("wrote without asking")
    };
    assert_eq!(p.plan.problems.len(), 2);
}

#[test]
fn cells_are_written_past_the_end_only_while_rows_can_be_added() {
    let mut t = tab(&[("a", "1")]);
    t.1 = 2;
    let cells = [(1, 0, "b"), (0, 0, "x"), (2, 0, "c")].map(|(r, c, s)| (r, c, s.to_string()));
    let (changed, err) = write_cells(&mut t, cells.to_vec());
    assert_eq!((changed, err.as_deref()), (true, Some("no x")));
    assert_eq!(names(&t), "a b");
}

#[test]
fn rows_are_moved_and_duplicated() {
    let mut t = tab(&[("pin", ""), ("a", "1"), ("b", "2"), ("c", "3")]);
    assert_eq!(move_rows(&mut t, 1..=2, 5), 1);
    assert_eq!(names(&t), "pin c a b");
    // 動かない行・表の端で止まる
    assert_eq!(move_rows(&mut t, 2..=3, -9), -1);
    assert_eq!(names(&t), "pin a b c");
    let mut err = None;
    assert!(duplicate(&mut t, 1..=2, &mut err));
    assert_eq!((names(&t).as_str(), err), ("pin a b a b c", None));
    assert_eq!(t.0[3][1], "1");
    assert!(!duplicate(&mut t, 6..=6, &mut None));
    // 全部を消すときは最初の行を残す
    assert_eq!(keep_range(3, 0..=2), Ok((1, 2)));
    assert_eq!(keep_range(3, 0..=1), Ok((0, 1)));
    assert!(keep_range(1, 0..=0).is_err());
    assert!(keep_range(0, 0..=0).is_err());
}

#[test]
fn a_new_row_that_cannot_be_named_is_not_left_behind() {
    let mut t = tab(&[("a", "1")]);
    assert_eq!(t.add_row("x"), Err("no x".into()));
    assert_eq!(names(&t), "a");
    t.add_row("b").unwrap();
    assert_eq!(names(&t), "a b");
}

/// Delete は、行の全体を選んでいて行を消せる表なら行を、でなければ変えられるセルの中身を消す
#[test]
fn delete_takes_rows_or_contents() {
    let t = tab(&[("a", "1"), ("b", "2"), ("c", "3")]);
    assert_eq!(deleting(&t, (1..=2, 0..=2), true), Deleting::Rows(1..=2));
    // 変えられない列と、最後の空の行は除く
    let cells = Deleting::Cells(vec![(2, 0), (2, 1)]);
    assert_eq!(deleting(&t, (2..=3, 0..=2), false), cells);
    struct Fixed(Tab);
    impl Sheet for Fixed {
        fn rows(&self) -> usize {
            self.0.rows()
        }
        fn cols(&self) -> usize {
            self.0.cols()
        }
        fn header(&self, col: usize, cur: Option<usize>) -> String {
            self.0.header(col, cur)
        }
        fn cell(&self, row: usize, col: usize) -> Cell {
            self.0.cell(row, col)
        }
        fn set(&mut self, _: usize, _: usize, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn can_insert(&self) -> bool {
            false
        }
    }
    let mut f = Fixed(t);
    assert_eq!(deleting(&f, (2..=2, 0..=2), true), cells);
    assert!(f.remove(0..=0).is_err());
}

/// 組（候補だけ）・部品（候補に無い字も）・数・チェック・印（1 行だけ）。行 2 の組は候補が違い、行 3 の組は変えられず、
/// 行 4 には組が無い
struct Kinds(Vec<[String; 5]>);

fn kinds() -> Kinds {
    let row = ["a", "a", "1", "false", "false"].map(String::from);
    Kinds(vec![row; 5])
}

impl Kinds {
    fn col(&self, c: usize) -> Vec<&str> {
        self.0.iter().map(|r| r[c].as_str()).collect()
    }
}

impl Sheet for Kinds {
    fn rows(&self) -> usize {
        self.0.len()
    }
    fn cols(&self) -> usize {
        5
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        col.to_string()
    }
    fn single(&self, col: usize) -> bool {
        col == 4
    }
    fn cell(&self, r: usize, c: usize) -> Cell {
        let t = self.0[r][c].clone();
        let items = |x: &[&str]| x.iter().map(|x| (x.to_string(), String::new())).collect();
        match c {
            0 if r == 4 => Cell::empty(),
            0 => Cell::list(
                t,
                items(if r == 2 { &["a", "c"] } else { &["a", "b"] }),
                false,
            )
            .ro((r == 3).then(|| "locked".into())),
            1 => Cell::list(t, items(&["a", "b"]), true),
            2 => Cell::num(t),
            _ => Cell::boolean(t == "true"),
        }
    }
    fn set(&mut self, r: usize, c: usize, text: &str) -> Result<(), String> {
        self.0[r][c] = text.into();
        Ok(())
    }
}

/// 範囲に同じ値: 候補は、受けないセル・変えられないセルを飛ばして数え、ほかの列には同じ候補があるときだけ入る。
/// 行の全体を選んでいれば決めた列だけ、1 行だけを選ぶ列には広げない
#[test]
fn one_value_fills_the_range() {
    let mut t = kinds();
    let note = fill(&mut t, (0..=4, 0..=0), false, (1, 0), "b").unwrap();
    assert_eq!(t.col(0), ["b", "b", "a", "a", "a"]);
    let note = note.unwrap();
    assert!(
        note.contains('2') && note.contains(tr("Not one of the choices")),
        "{note}"
    );
    // 列をまたぐ: 同じ候補のある列にだけ
    let mut t = kinds();
    assert_eq!(fill(&mut t, (0..=1, 0..=3), false, (0, 0), "b"), Ok(None));
    assert_eq!((t.col(0)[1], t.col(1)[1], t.col(2)[1]), ("b", "b", "1"));
    assert_eq!(fill(&mut t, (0..=1, 0..=1), false, (0, 1), "z"), Ok(None));
    assert_eq!((t.col(0)[0], t.col(1)[0], t.col(1)[1]), ("b", "z", "z"));
    // 行の全体
    let mut t = kinds();
    assert_eq!(fill(&mut t, (0..=1, 0..=4), true, (0, 0), "b"), Ok(None));
    assert_eq!((t.col(0)[1], t.col(1)[1]), ("b", "a"));
    // チェック・1 行だけを選ぶ列・数
    assert_eq!(
        fill(&mut t, (0..=2, 3..=3), false, (2, 3), "true"),
        Ok(None)
    );
    assert_eq!(t.col(3), ["true", "true", "true", "false", "false"]);
    assert_eq!(
        fill(&mut t, (0..=2, 4..=4), false, (1, 4), "true"),
        Ok(None)
    );
    assert_eq!(t.col(4), ["false", "true", "false", "false", "false"]);
    assert_eq!(fill(&mut t, (0..=1, 2..=2), false, (0, 2), "７"), Ok(None));
    assert_eq!(t.col(2), ["7", "7", "1", "1", "1"]);
}
