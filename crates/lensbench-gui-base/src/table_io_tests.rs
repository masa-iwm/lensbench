use super::*;

/// 名前・数・変えられない列の表（.1 なら行を足せる、.2 が名前の列）
struct T(Vec<[String; 3]>, bool, Option<usize>);

impl T {
    fn new(rows: &[(&str, &str)]) -> T {
        T(
            rows.iter()
                .map(|(a, b)| [a.to_string(), b.to_string(), format!("ro-{a}")])
                .collect(),
            false,
            Some(0),
        )
    }
}

impl Grid for T {
    fn rows(&self) -> usize {
        self.0.len()
    }
    fn cols(&self) -> usize {
        3
    }
    fn col_name(&self, c: usize) -> String {
        ["Name", "Value", "Note"][c].into()
    }
    fn text(&self, r: usize, c: usize) -> String {
        self.0[r][c].clone()
    }
    fn check(&self, _r: usize, c: usize, text: &str) -> Result<String, String> {
        match c {
            1 if text.parse::<f64>().is_err() => Err("not a number".into()),
            2 => Err("fixed".into()),
            _ => Ok(text.to_string()),
        }
    }
    fn key_col(&self) -> Option<usize> {
        self.2
    }
    fn can_add(&self) -> bool {
        self.1
    }
    fn locked(&self, _r: usize, c: usize) -> bool {
        c == 2
    }
}

#[test]
fn write_read_round_trip() {
    let rows = vec![
        vec!["a".to_string(), "1.25".into(), "x\ty".into()],
        vec!["say \"hi\"".into(), "two\nlines".into(), String::new()],
        vec!["c,d".into(), String::new(), "e".into()],
    ];
    for sep in [Sep::Tab, Sep::Comma] {
        let t = write(&rows, sep);
        assert_eq!(read(&t, sep), rows, "{sep:?}: {t}");
    }
    // 表計算からの写しは CRLF で最後に改行がある
    assert_eq!(
        read("a\tb\r\nc\td\r\n", Sep::Tab),
        vec![vec!["a", "b"], vec!["c", "d"]]
    );
    assert_eq!(read("\u{feff}x,y\n", Sep::Comma), vec![vec!["x", "y"]]);
    assert!(read("", Sep::Tab).is_empty());
}

#[test]
fn full_digits() {
    for x in [0.1 + 0.2, 1.0 / 3.0, 1e-9, 123456789.123, -0.0] {
        assert_eq!(full(x).parse::<f64>().unwrap(), x);
    }
}

#[test]
fn copy_with_headers_adds_key() {
    let t = T::new(&[("a", "1"), ("b", "2")]);
    assert_eq!(
        copy(&t, 0..=1, 1..=1, true, Sep::Tab),
        "Name\tValue\na\t1\nb\t2"
    );
    assert_eq!(copy(&t, 0..=0, 1..=2, false, Sep::Tab), "1\tro-a");
}

/// 表まるごとを見出しつきで写して貼り戻すと何も書かない（変えられない列も誤りにしない）
#[test]
fn round_trip_writes_nothing() {
    let t = T::new(&[("a", "1.5"), ("b", "2")]);
    let s = copy(&t, 0..=1, 0..=2, true, Sep::Tab);
    let p = plan(&t, &s, (0, 0), None);
    assert!(p.by_name);
    assert_eq!(p.writes, vec![]);
    assert_eq!(p.problems, vec![]);
    // 数は字が違っても値が同じなら書かない（表計算が 2 を 2.0 にしても）
    let p = plan(&t, "Name\tValue\nb\t2.0\n", (0, 0), None);
    assert_eq!(p.writes, vec![]);
}

/// 表計算を通って桁が丸まっただけの値は書かない。見せる桁の中で変えた値と、1 つだけ貼る値は書く
#[test]
fn values_rounded_by_a_spreadsheet_are_kept() {
    for (x, shown) in [
        ("23.6123456789012", "23.61234568"),
        ("-23.6123456789012", "-23.61234568"),
        ("0.0123456789012", "0.012345679"),
        ("0.000123456789", "0.000123457"),
        ("1.23456789e-7", "1.23457E-07"),
        ("23.6000000000001", "23.6"),
        ("12345678901.5", "12345678902"),
        ("123456789012", "1.23457E+11"),
        // ちょうど半分（2 進の値はわずかに下にある）と、桁の上がる値
        ("-0.00002345675", "-2.34568E-05"),
        ("25.123456785", "25.12345679"),
        ("9.99999999999", "10"),
        ("0.00000999999999", "0.00001"),
    ] {
        assert!(unchanged(x, shown), "{x} {shown}");
        let g = T::new(&[("a", x), ("b", "2")]);
        let back = |v: &str| plan(&g, &format!("Name\tValue\na\t{v}\nb\t2"), (0, 0), None);
        assert_eq!(back(shown).writes, [], "{x}");
        assert_eq!(back("23.61").writes, [(0, 1, "23.61".to_string())]);
        // 今のセルに 1 つだけ
        let one = plan(&g, shown, (0, 1), None);
        assert_eq!(one.writes, [(0, 1, shown.to_string())]);
    }
    assert!(!unchanged("23.6123456789012", "23.6123457"));
    // 見せる桁の 1 つ隣
    assert!(!unchanged("23.6123456789012", "23.61234569"));
    assert!(!unchanged("1.23456789e-7", "1.23456E-07") && !unchanged("0", "1e-9"));
    assert!(!unchanged("1.5", "") && !unchanged("", "0") && !unchanged("inf", "1"));
}

/// 見出しつきは行を名前で、列を見出しで合わせる（並びが違っても）
#[test]
fn by_name() {
    let mut t = T::new(&[("a", "1"), ("b", "2")]);
    let p = plan(&t, "Value\tName\n9\tb\n", (0, 0), None);
    assert_eq!(p.writes, vec![(1, 1, "9".to_string())]);
    // 無い名前は行を足せる表なら足す、足せなければ一覧に
    let p = plan(&t, "Name\tValue\nc\t3\n", (0, 0), None);
    assert_eq!(p.writes, vec![]);
    assert_eq!(p.problems.len(), 1);
    assert_eq!((p.problems[0].line, p.problems[0].value.as_str()), (2, "c"));
    t.1 = true;
    let p = plan(&t, "Name\tValue\nc\t3\n", (0, 0), None);
    assert_eq!(
        p.writes,
        vec![(2, 0, "c".to_string()), (2, 1, "3".to_string())]
    );
}

/// 貼る前に、読めない値・変えられない欄・無い列を一覧にする（ほかは書く）
#[test]
fn problems_listed() {
    let t = T::new(&[("a", "1"), ("b", "2")]);
    let p = plan(
        &t,
        "Name\tValue\tNote\tMemo\na\tx\tnew\t\nb\t5\tro-b\t\n",
        (0, 0),
        None,
    );
    assert_eq!(p.writes, vec![(1, 1, "5".to_string())]);
    let got: Vec<(usize, &str, &str)> = p
        .problems
        .iter()
        .map(|q| (q.line, q.col.as_str(), q.value.as_str()))
        .collect();
    assert_eq!(
        got,
        vec![(1, "", "Memo"), (2, "Value", "x"), (2, "Note", "new")]
    );
}

/// 見出しなしは選んだ範囲の左上から。1 つの値は範囲を埋める
#[test]
fn positional_and_fill() {
    let t = T::new(&[("a", "1"), ("b", "2"), ("c", "3")]);
    let p = plan(&t, "7\n8\n", (1, 1), None);
    assert_eq!(p.writes, vec![(1, 1, "7".into()), (2, 1, "8".into())]);
    let p = plan(&t, "4\n", (0, 1), Some((0..=2, 1..=2)));
    assert_eq!(
        p.writes,
        vec![(0, 1, "4".into()), (1, 1, "4".into()), (2, 1, "4".into())]
    );
    assert!(p.problems.is_empty());
    // 範囲を埋める値が読めなければ一覧に（変えられない列は黙って飛ばす）
    let p = plan(&t, "x\n", (0, 1), Some((0..=1, 1..=2)));
    assert!(p.writes.is_empty());
    assert_eq!(p.problems.len(), 2, "{p:?}");
    // 表の下にはみ出す行は、足せない表なら一覧に
    let p = plan(&t, "7\n8\n", (2, 1), None);
    assert_eq!(p.writes, vec![(2, 1, "7".into())]);
    assert_eq!(p.problems.len(), 1);
}

/// CSV のファイルに書いて読み戻すと、見出しつきの貼り付けとして何も書かない
#[test]
fn csv_file_round_trip() {
    let t = T::new(&[("a,1", "1.5"), ("b", "2")]);
    let f = csv_file(&t);
    assert!(f.starts_with('\u{feff}'));
    assert_eq!(read(&f, Sep::Comma)[1][0], "a,1");
    let p = plan(&t, &csv_to_tsv(&f), (0, 0), None);
    assert!(p.by_name);
    assert_eq!((p.writes.len(), p.problems.len()), (0, 0), "{p:?}");
}

/// Excel の既定の CSV（Shift_JIS）も読む。UTF-8 と読めるものは UTF-8、どちらでも読めないものは誤り
#[test]
fn csv_in_shift_jis() {
    // 「名前,コメント(μm)\r\nレンズ①,表\r\n」（「①」は CP932 の拡張、「表」の 2 バイト目は `\`）
    let sjis = b"\x96\xbc\x91\x4f,\x83\x52\x83\x81\x83\x93\x83\x67(\x83\xca\x6d)\r\n\
        \x83\x8c\x83\x93\x83\x59\x87\x40,\x95\x5c\r\n";
    let text = "名前,コメント(\u{3bc}m)\r\nレンズ①,表\r\n";
    assert_eq!(decode_csv(sjis.to_vec()).as_deref(), Ok(text));
    assert_eq!(decode_csv(text.into()).as_deref(), Ok(text));
    let bom = format!("\u{feff}{text}");
    assert_eq!(decode_csv(bom.clone().into()), Ok(bom));
    // 両方に読める並びは UTF-8
    assert_eq!(decode_csv(vec![0xc2, 0xb5]).as_deref(), Ok("µ"));
    // UTF-16（Unicode テキスト）、途中で壊れた UTF-8（BOM つき）
    assert!(decode_csv(vec![0xff, 0xfe, 0x41, 0x00]).is_err());
    assert!(decode_csv(vec![0xef, 0xbb, 0xbf, 0x83, 0x8c]).is_err());
    // 見出しの「µ」は、表計算が「μ」にして保存しても同じ列
    let names = ["Name".to_string(), "Comment (µm)".to_string()];
    let first = ["Name".to_string(), "Comment (\u{3bc}m)".to_string()];
    assert_eq!(header_columns(&names, &first), Some(vec![Some(0), Some(1)]));
}

/// 名前の列の無い表に、表計算で行を消した見出しつきの字を貼る: どの行の値か決められないので何も書かない（直す前は上に詰めて
/// 別の行に入った）。足せる表は多い行を足す
#[test]
fn rows_cut_in_a_spreadsheet_are_refused() {
    let mut t = T::new(&[("a", "1"), ("b", "2"), ("c", "3")]);
    t.2 = None;
    let run = |t: &T, text: &str| {
        let p = plan(t, text, (1, 1), None);
        assert_eq!(p.problems, vec![], "{text:?}");
        assert!(
            p.refused.is_none() || p.writes.is_empty(),
            "{text:?}: {p:?}"
        );
        (p.refused.is_some(), p.writes)
    };
    let five = |r: usize| (r, 1, "5".to_string());
    for add in [false, true] {
        t.1 = add;
        // 真ん中の行を消した
        assert_eq!(run(&t, "Name\tValue\r\na\t1\r\nc\t3\r\n"), (true, vec![]));
        // 行の数が合えば上から。中身だけ消した行は飛ばし、下の空の行は数えない
        let text = "Name\tValue\r\n\t\r\nb\t5\r\nc\t3\r\n\t\r\n";
        assert_eq!(run(&t, text), (false, vec![five(1)]));
    }
    let more = "Name\tValue\na\t1\nb\t2\nc\t3\n\t\nd\t5\n";
    let new = vec![(3, 0, "d".to_string()), five(3)];
    assert_eq!(run(&t, more), (false, new));
    t.1 = false;
    assert_eq!(run(&t, more), (true, vec![]));
    // 名前の列のある表でも、その列を写していなければ同じ
    t.2 = Some(0);
    assert_eq!(run(&t, "Value\tNote\n1\tro-a\n3\tro-c\n"), (true, vec![]));
    assert_eq!(run(&t, "Name\tValue\nc\t5\n"), (false, vec![five(2)]));
}

/// 1 列だけの見出しつきの字: 見出しを値にしない（直す前は見出しが値の行になり、残りが 1 行ずれた）
#[test]
fn one_column_with_its_heading() {
    let mut t = T::new(&[("a", "1"), ("b", "2"), ("c", "3")]);
    for key in [None, Some(0)] {
        t.2 = key;
        let run = |text: &str, sel| plan(&t, text, (1, 0), sel);
        let p = run("Value\r\n1\r\n5\r\n3\r\n", None);
        assert_eq!(p.writes, vec![(1, 1, "5".to_string())]);
        assert!(p.problems.is_empty() && p.refused.is_none(), "{p:?}");
        // 行を消した字。終わりの改行は行の終わりで、空の行ではない
        for text in ["Value\r\n1\r\n3\r\n", "Value\n1\n3\n", "Value\n1\n3"] {
            let p = run(text, None);
            assert!(p.writes.is_empty() && p.refused.is_some(), "{text:?} {p:?}");
        }
        // 空にした値は、終わりの行でも空を書く
        let p = run("Value\r\n1\r\n2\r\n\r\n", None);
        assert_eq!((p.refused, p.writes.len()), (None, 0));
        assert_eq!(p.problems.len(), 1, "the empty value is checked");
        // 1 行だけの字は値
        let p = run("Value\r\n", Some((0..=1, 0..=0)));
        let name = |r| (r, 0, "Value".to_string());
        assert_eq!(p.writes, vec![name(0), name(1)]);
    }
    // 名前の列だけなら、行を名前で合わせる
    let p = plan(&t, "Name\nc\n", (0, 0), None);
    assert!(p.writes.is_empty() && p.refused.is_none(), "{p:?}");
}

/// 1 列の字は、終わりの空の行も写しと CSV の行き来で残る
#[test]
fn trailing_empty_rows_of_one_column() {
    let col = |v: &[&str]| v.iter().map(|s| vec![s.to_string()]).collect::<Vec<_>>();
    let names = ["H".to_string(), "K".to_string()];
    for rows in [col(&["H", "1", ""]), col(&["H", "", ""]), col(&["H", "1"])] {
        let csv = write(&rows, Sep::Comma) + "\n";
        for text in [write(&rows, Sep::Tab), csv_to_tsv(&csv)] {
            let mut lines = read(&text, Sep::Tab);
            assert_eq!(
                one_column(&names, &text, &mut lines, rows.len() - 1),
                Some(vec![Some(0)]),
                "{text:?}"
            );
            assert_eq!(lines, rows, "{text:?}");
        }
    }
}
