use super::*;

/// 名前・数・変えられない列の表（.1 なら行を足せる）
struct T(Vec<[String; 3]>, bool);

impl T {
    fn new(rows: &[(&str, &str)]) -> T {
        T(
            rows.iter()
                .map(|(a, b)| [a.to_string(), b.to_string(), format!("ro-{a}")])
                .collect(),
            false,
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
        Some(0)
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
