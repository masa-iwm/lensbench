//! `lensbench_core::error` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::error::*;

#[test]
fn prefixes_round_trip() {
    for e in [
        Error::Invalid("x".into()),
        Error::Io("y".into()),
        Error::NotImplemented("z".into()),
    ] {
        assert_eq!(parse_display(&e.to_string()), Some(e));
    }
    assert_eq!(strip_invalid("不正: a"), "a");
    assert_eq!(strip_invalid("invalid: a"), "a");
    assert_eq!(parse_display("a"), None);
}

/// 注意に入れる文は表示の言語によらず英語（「invalid: 」は外す。ほかの種類の前置きは残す）
#[test]
fn warning_text_is_english() {
    let e = Error::Invalid("x".into()).with_code(code::ALL_VIGNETTED);
    assert_eq!(e.english(), "invalid: x");
    assert_eq!(e.warning_text(), "x");
    assert_eq!(Error::Io("y".into()).warning_text(), "I/O: y");
    assert_eq!(Error::Cancelled.warning_text(), "cancelled");
}

#[test]
fn io_errors_keep_the_kind() {
    let nf = std::io::Error::from(std::io::ErrorKind::NotFound);
    let e = Error::io_at("a.zmx")(nf);
    assert_eq!((e.kind(), e.code()), ("io", code::FILE_NOT_FOUND));
    assert!(
        e.message().unwrap_or_default().starts_with("a.zmx: "),
        "{e}"
    );
    let e = Error::from(std::io::Error::other("x"));
    assert_eq!((e.kind(), e.code()), ("io", "io"));
}

#[test]
fn codes_keep_kind_and_text() {
    let e = Error::Invalid("x".into()).with_code(code::GLASS_NOT_FOUND);
    assert_eq!((e.kind(), e.code()), ("invalid", "glass.not_found"));
    assert_eq!(e.to_string(), Error::Invalid("x".into()).to_string());
    let e = e.at("surface 3");
    assert_eq!(e.code(), "glass.not_found");
    assert_eq!(e.message(), Some("surface 3: x"));
    assert_eq!(Error::Io("y".into()).code(), "io");
    assert_eq!(
        Error::Cancelled.with_code(code::BAD_ARGUMENT).base(),
        &Error::Cancelled
    );
    assert_eq!(
        Error::from("invalid: z".to_string()),
        Error::Invalid("z".into())
    );
}
