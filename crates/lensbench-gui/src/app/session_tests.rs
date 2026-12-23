//! 作業の保存（[`Session`]）の試験

use super::*;

/// 好みと開いていた様子は別の値: 好みに組合せ・並びが入らず、Session は読み直して同じ
#[test]
fn gar17_settings_and_session_are_separate() {
    let mut ses = Session {
        params: vec!["1.t".into()],
        view_plane: ViewPlane::Xz,
        ..Session::default()
    };
    let mut d = crate::combo_doc::ComboDoc::default();
    d.put_doc(
        crate::combo::lens_doc(2.5, 2.0, &[5.0]),
        &Default::default(),
    )
    .unwrap();
    ses.combo = d.mark_ref();
    let t = ron::to_string(&ses).unwrap();
    let back: Session = ron::from_str(&t).unwrap();
    assert_eq!(back.combo.file(), ses.combo.file());
    assert!(back.combo.project == ses.combo.project);
    assert_eq!(back.params, ses.params);
    assert_eq!(back.view_plane, ViewPlane::Xz);
    let st = ron::to_string(&Settings::default()).unwrap();
    for k in [
        "combo",
        "layout:",
        "lay:",
        "area_tabs",
        "params",
        "panels",
        "locked",
    ] {
        assert!(!st.contains(k), "{k} in {st}");
    }
}

/// ポータブルの作業の保存の相対パス: 文書の .zmx の取り込みと機構部品のカタログのパスを写し、戻す
#[test]
fn session_paths_round_trip() {
    let r = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    for f in ["P7_zmx_groups", "P19_tube_cage"] {
        let mut v: Value =
            serde_json::from_str(&std::fs::read_to_string(r.join(format!("{f}.json"))).unwrap())
                .unwrap();
        // フォルダの印で始まる名前は写さない
        v["coating_tables"] = serde_json::json!(["%coat/table.csv"]);
        let mut ses = Session {
            combo: lensbench_docedit::doc::Doc::of_file(&v).unwrap(),
            ..Session::default()
        };
        let before = ses.combo.file().to_string();
        assert!(before.contains("\"../"), "{f}");
        ses.map_combo_paths(&|p: &str| format!("/base/{p}"));
        let moved = ses.combo.file().to_string();
        assert!(
            !moved.contains("\"../") && moved.contains("/base/../"),
            "{f}"
        );
        assert!(moved.contains("\"%coat/table.csv\""), "{f}");
        ses.map_combo_paths(&|p: &str| p.trim_start_matches("/base/").to_string());
        assert_eq!(ses.combo.file().to_string(), before, "{f}");
    }
}

/// 前の版の設定（好みと様子が 1 つの値）を Session として読める（一度だけの読み替え）
#[test]
fn gar17_old_settings_read_as_session() {
    let ses = Session {
        params: vec!["G1.shift".into()],
        view_plane: ViewPlane::Xz,
        ..Session::default()
    };
    // 前の版の形: 好みの欄と様子の欄が同じ構造体に並ぶ（eframe は RON の構造体で書く）
    let a = ron::to_string(&Settings::default()).unwrap();
    let b = ron::to_string(&ses).unwrap();
    let old = format!("({},{})", &a[1..a.len() - 1], &b[1..b.len() - 1]);
    let back: Session = ron::from_str(&old).unwrap();
    assert_eq!(back.params, ses.params);
    assert_eq!(back.view_plane, ViewPlane::Xz);
}
