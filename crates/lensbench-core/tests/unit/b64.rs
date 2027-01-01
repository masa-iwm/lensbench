//! `lensbench_core::b64` の試験

use lensbench_core::b64::{decode, encode};

/// RFC 4648 の例と、行き来
#[test]
fn matches_rfc4648() {
    for (b, s) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(encode(b.as_bytes()), s);
        assert_eq!(decode(s).as_deref(), Some(b.as_bytes()), "{s}");
    }
    let all: Vec<u8> = (0..=255).collect();
    for n in 250..=256 {
        assert_eq!(decode(&encode(&all[..n])).unwrap(), &all[..n]);
    }
}

/// 長さ・字・詰め物・余りのビットの違う物は読まない
#[test]
fn broken_text_is_refused() {
    for s in [
        "Z", "Zg", "Zg=", "Zm9", "Zm9v=", "====", "Z===", "Zh==", "Zm9=", "Zm-v", "Zm 9v",
        "Zg==Zg==", "Zm9vé",
    ] {
        assert_eq!(decode(s), None, "{s}");
    }
}
