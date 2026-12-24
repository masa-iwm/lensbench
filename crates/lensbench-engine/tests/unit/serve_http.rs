//! `lensbench_engine::serve::http` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_engine::serve::http::*;

#[test]
fn handshake_accept() {
    // RFC 6455 の例
    let k = "dGhlIHNhbXBsZSBub25jZQ==258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
    assert_eq!(base64(&sha1(k.as_bytes())), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    assert_eq!(base64(b"ab"), "YWI=");
    assert_eq!(base64(b"a"), "YQ==");
}

#[test]
fn frames_roundtrip() {
    let mut out = Vec::new();
    write_frame(&mut out, 0x2, &vec![7u8; 70000]).unwrap();
    assert_eq!(out[1], 127);
    assert_eq!(out.len(), 10 + 70000);
    // ブラウザの形（マスクつき・2 つに分けたテキスト）
    let masked = |op: u8, fin: bool, d: &[u8]| {
        let mask = [1u8, 2, 3, 4];
        let mut f = vec![if fin { 0x80 } else { 0 } | op, 0x80 | d.len() as u8];
        f.extend(mask);
        f.extend(d.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        f
    };
    let mut b = masked(0x1, false, b"{\"a\":");
    b.extend(masked(0x9, true, b"p"));
    b.extend(masked(0x0, true, b"1}"));
    let mut r = std::io::Cursor::new(b);
    assert!(matches!(read_frame(&mut r).unwrap(), In::Text(t) if t == "{\"a\":1}"));
    // マスクの無いものは閉じる
    let mut r = std::io::Cursor::new(vec![0x81, 0x01, b'x']);
    assert!(matches!(read_frame(&mut r).unwrap(), In::Close));
}

#[test]
fn hosts_and_files() {
    assert!(host_ok("127.0.0.1:7011", false));
    assert!(host_ok("localhost:7011", false));
    assert!(host_ok("[::1]:7011", false));
    assert!(!host_ok("evil.example:7011", false));
    assert!(host_ok("evil.example:7011", true));
    let d = std::env::temp_dir();
    assert!(static_file(&d, "/../etc/passwd").is_none());
    assert!(static_file(&d, "/.hidden").is_none());
    assert!(static_file(&d, "/a//b").is_none());
    // Windows のドライブ・UNC・区切りの \\ は置き場の外を指せるので断る
    assert!(static_file(&d, "/C:/Windows/win.ini").is_none());
    assert!(static_file(&d, "/C:").is_none());
    assert!(static_file(&d, "/a\\..\\b").is_none());
    assert!(static_file(&d, "/%2e%2e/x").is_none());
    for dev in [
        "CON",
        "nul",
        "con.txt",
        "a/Com1.js",
        "LPT9.html",
        "aux.tar.gz",
    ] {
        assert!(windows_device(dev.rsplit('/').next().unwrap()), "{dev}");
        assert!(static_file(&d, &format!("/{dev}")).is_none(), "{dev}");
    }
    for ok in ["console.js", "com10.js", "index.html", "lpt.css", "COM.js"] {
        assert!(!windows_device(ok), "{ok}");
    }
}

/// HEAD の答えは本体を送らず、Content-Length は本体の長さ
#[test]
fn head_sends_the_length_without_the_body() {
    let mut out = Vec::new();
    send(&mut out, 200, "text/plain", b"hello", false).unwrap();
    let t = String::from_utf8(out).unwrap();
    assert!(t.contains("Content-Length: 5\r\n"), "{t}");
    assert!(t.ends_with("\r\n\r\n"), "{t}");
    let mut out = Vec::new();
    send(&mut out, 200, "text/plain", b"hello", true).unwrap();
    assert!(String::from_utf8(out).unwrap().ends_with("\r\n\r\nhello"));
}

/// 改行の来ない長い行は、上限で切って誤りにする（来るだけ溜めない）
#[test]
fn head_without_newline_is_cut() {
    let mut r = std::io::BufReader::new(std::io::repeat(b'a'));
    assert!(read_head(&mut r).is_err());
    let mut r =
        std::io::Cursor::new(b"GET /x?panel=1 HTTP/1.1\r\nHost: localhost\r\n\r\n".to_vec());
    assert!(read_head(&mut r).unwrap().is_some());
}

/// 接続の数の上限: いっぱいなら断り、閉じた分だけまた受ける
#[test]
fn connections_are_limited() {
    use lensbench_engine::serve::{Slots, MAX_CONNECTIONS};
    static S: Slots = Slots::new();
    let mut v: Vec<_> = (0..MAX_CONNECTIONS).map(|_| S.take().unwrap()).collect();
    assert!(S.take().is_none() && S.take().is_none());
    v.pop();
    assert!(S.take().is_some());
}
