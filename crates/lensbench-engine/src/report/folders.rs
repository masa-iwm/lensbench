//! 人に渡すファイルの文から、フォルダ（PC の利用者の名前が入りうる）を除く

const SEP: [char; 2] = ['/', '\\'];

/// パスの、フォルダを除いた名前（どの OS のパスでも）
pub(super) fn name(path: &str) -> &str {
    path.rsplit(SEP).next().unwrap_or(path)
}

/// 文の中の絶対パス（`C:\…`・`\\server\…`・`/…`）を、ファイルの名前に縮める。空白入りのフォルダも 1 つの名前と見る
pub(super) fn strip(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let starts = out
            .chars()
            .next_back()
            .is_none_or(|p| p.is_whitespace() || "\"'`(「『=,;:<>[{|".contains(p));
        match folders(rest).filter(|_| starts) {
            Some(n) => rest = &rest[n..],
            None => {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out
}

/// `t` が絶対パスで始まれば、最後の区切りまでの長さ（フォルダを 1 つも通らなければ None）
fn folders(t: &str) -> Option<usize> {
    let seps = |x: &str| x.len() - x.trim_start_matches(SEP).len();
    let long = if t.starts_with(r"\\?\") { 4 } else { 0 };
    let b = &t.as_bytes()[long..];
    let drive = b.first().is_some_and(u8::is_ascii_alphabetic) && b.get(1) == Some(&b':');
    let head = long + if drive { 2 } else { 0 };
    let mut at = head + seps(&t[head..]);
    if at == 0 || (drive && at == head) {
        return None;
    }
    let mut last = drive.then_some(at);
    loop {
        let rest = &t[at..];
        let Some(end) = rest.find(|c| SEP.contains(&c) || "*?\"<>|:\n".contains(c)) else {
            return last;
        };
        let (dir, n) = (&rest[..end], seps(&rest[end..]));
        // 空白で終わるのは名前の後の文
        if n == 0 || dir.trim() != dir {
            return last;
        }
        at += end + n;
        last = Some(at);
    }
}

#[cfg(test)]
mod tests {
    use super::{name, strip};

    #[test]
    fn folders_are_dropped_from_a_sentence() {
        for (text, want) in [
            (
                "image-sim: I/O: /tmp/me/no.png: No such file",
                "image-sim: I/O: no.png: No such file",
            ),
            (
                r"I/O: C:\Data\Taro Yamada\a b.png: not found",
                "I/O: a b.png: not found",
            ),
            (
                r"block I: \\?\C:\Data\me\x.zmx: I/O: C:/Data/me/x.zmx",
                "block I: x.zmx: I/O: x.zmx",
            ),
            (r"\\server\me\x.zmx", "x.zmx"),
            (
                r#"("C:\\Data\\me\\x.zmx", /data/me/y.zmx)"#,
                r#"("x.zmx", y.zmx)"#,
            ),
            ("/data/me/a.zmx and /data/me/b.zmx", "a.zmx and b.zmx"),
            ("/data/私/a.zmx", "a.zmx"),
        ] {
            assert_eq!(strip(text), want);
        }
        // パスでない斜線はそのまま
        for text in [
            "120 lines/mm, 1/2 and a / b",
            "視野/波長: x/y",
            "/",
            "C: 3",
            "",
        ] {
            assert_eq!(strip(text), text);
        }
        assert_eq!(name(r"C:\Data\me\x.zmx"), "x.zmx");
        assert_eq!(name("/data/me/x.zmx"), "x.zmx");
    }
}
