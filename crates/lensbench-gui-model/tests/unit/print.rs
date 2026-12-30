//! 印刷のページの中身と、一時フォルダの後片付け

use lensbench_docedit::conditions::Conds;
use lensbench_gui_model::print::*;
use serde_json::json;

/// 画像は Base64 で埋める
#[test]
fn the_image_is_embedded() {
    let of = |b: &[u8]| {
        let d = PrintDoc {
            png: Some(b.to_vec()),
            ..PrintDoc::default()
        };
        let h = d.html();
        let (_, h) = h.split_once("base64,").unwrap();
        h.split_once('"').unwrap().0.to_owned()
    };
    assert_eq!(of(b""), "");
    assert_eq!(of(b"f"), "Zg==");
    assert_eq!(of(b"fo"), "Zm8=");
    assert_eq!(of(b"foo"), "Zm9v");
    assert_eq!(of(b"foobar"), "Zm9vYmFy");
}

/// 見出し: 系の名前とファイル・視野と波長（選べる解析だけ）・設定
#[test]
fn the_head_names_the_system_and_the_settings() {
    let head = |cmd: &str, name: &str, file: Option<&str>, set: &[String]| {
        let conds = Conds {
            field: 2,
            wave: 0,
            image: None,
        };
        let file = file.map(str::to_owned);
        let d = PrintDoc::new(
            cmd,
            Of {
                name,
                file,
                conds,
                positions: Vec::new(),
            },
            set,
        );
        let mut l = d.lines;
        assert_eq!(l.pop().unwrap().0, "lensbench");
        l.into_iter()
            .map(|(k, v)| format!("{k}: {v}"))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        head("spot", "Relay", Some("a.zmx"), &["rings = 5".into()]),
        [
            "System: Relay (a.zmx)",
            "Field / wavelength: Field 2 · Polychromatic",
            "Settings: rings = 5"
        ]
    );
    assert_eq!(head("cardinal", "", Some("a.zmx"), &[])[0], "System: a.zmx");
    assert_eq!(head("cardinal", "Relay", None, &[])[0], "System: Relay");
    assert_eq!(head("cardinal", "", None, &[])[0], "Settings: (default)");
}

/// 見出し・画像・表が入り、文字は書き換える。開くと印刷の窓を出す
#[test]
fn html_has_the_parts() {
    let mut d = PrintDoc {
        title: "Spot <1>".into(),
        lines: vec![("System".into(), "a&b".into())],
        png: Some(vec![1, 2, 3]),
        ..PrintDoc::default()
    };
    d.set_tables(
        "spot",
        &json!({"warnings": ["capped at n<max"], "fields": [{"x": 1.0}, {"x": 2.0}]}),
    );
    let h = d.html();
    assert!(h.contains("<title>Spot &lt;1&gt;</title>"));
    assert!(h.contains("<td>a&amp;b</td>"));
    assert!(h.contains("data:image/png;base64,AQID"));
    assert!(h.contains("<p>⚠ capped at n&lt;max</p>"));
    assert!(h.contains("<td>1</td>"));
    assert!(h.contains("window.print()"));
}

/// 表は画面の表と同じ名前・単位・丸めで、画面では省く 41 個目からの表も入る。元の鍵と注意の文は表に出さない
#[test]
fn tables_are_the_ones_on_the_screen() {
    let v = json!({
        "unit": "mm",
        "warnings": ["a warning"],
        "rms_x": 0.0012345678901,
        "fields": [{"rms_x": 0.0012345678901, "rays": 12}, {"rms_x": 0.002, "rays": 13}],
    });
    let mut d = PrintDoc::default();
    d.set_tables("spot", &v);
    let h = d.html();
    let shown = lensbench_gui_model::results::sheet::Sheets::new("spot", &v);
    let mut n = 0;
    for s in &shown.sheets {
        for c in &s.cols {
            assert!(h.contains(&format!("<th>{}</th>", c.name)), "{}", c.name);
            assert_ne!(c.name, "rms_x");
        }
        for r in 0..s.rows.len() {
            assert!(h.contains(&format!("<td>{}</td>", s.text(r, 1))));
            n += 1;
        }
    }
    assert_eq!(n, 3);
    assert!(!h.contains("0.0012345678901") && !h.contains("<td>rms_x</td>"));
    assert_eq!(h.matches("a warning").count(), 1);

    let many: serde_json::Map<_, _> = (0..45)
        .map(|k| (format!("t{k}"), json!([{"a": k, "b": 1}, {"a": k, "b": 2}])))
        .collect();
    d.set_tables("spot", &many.into());
    assert_eq!(d.html().matches("<h2>").count(), 45);
}

/// 1 日より前に書いた印刷の HTML だけを消す
#[test]
fn prune_removes_old_html_only() {
    let d = std::env::temp_dir().join(format!("lb-print-prune-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let (h, t) = (d.join("spot-1.html"), d.join("note.txt"));
    std::fs::write(&h, "x").unwrap();
    std::fs::write(&t, "x").unwrap();
    let now = std::time::SystemTime::now();
    prune(&d, now);
    assert!(h.exists() && t.exists());
    prune(&d, now + KEEP + std::time::Duration::from_secs(60));
    assert!(!h.exists() && t.exists());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn file_urls() {
    assert_eq!(
        file_url(std::path::Path::new("/tmp/a.html")),
        "file:///tmp/a.html"
    );
}
