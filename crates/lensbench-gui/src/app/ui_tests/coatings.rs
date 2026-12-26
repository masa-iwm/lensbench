//! 系の膜: レンズデータの膜の列の候補と、プロジェクトの膜ファイルの引き方

use super::*;

/// レンズデータの膜の列の候補: 書き換え始めると serve の coatings の available（系で使える膜と由来）を頼み、表の候補にする
#[test]
fn coating_column_gets_the_coatings_of_the_system() {
    let _g = serial();
    let r = root();
    let mut h = harness(Args {
        open: Some(r.join("tests/filter_os/bp_nd.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    });
    assert!(h.state().c.d.p.ld.coats.is_empty());
    h.state_mut()
        .c
        .msgs
        .push(Msg::LensData(lens_data::Act::NeedCoatings));
    settle(&mut h);
    let coats = h.state().c.d.p.ld.coats.clone();
    for c in ["BP550", "ND05"] {
        assert!(
            coats
                .iter()
                .any(|x| x.name == c && x.desc == "system settings"),
            "{coats:?}"
        );
    }
    // 系の膜ファイルが読めない（coatings が誤り）: 前の系の候補を残さない
    let bad = std::env::temp_dir().join(format!("lb_gui_bad_coat_{}", std::process::id()));
    std::fs::create_dir_all(&bad).unwrap();
    let cof = bad.join("NO_SUCH.DAT").to_string_lossy().into_owned();
    h.state_mut()
        .c
        .d
        .doc
        .edit_truth(|p| p.coating_file = Some(cof));
    let p = h.state().c.d.doc.project_now();
    h.state_mut().c.build_combo(p);
    settle(&mut h);
    h.state_mut()
        .c
        .msgs
        .push(Msg::LensData(lens_data::Act::NeedCoatings));
    settle(&mut h);
    std::fs::remove_dir_all(&bad).ok();
    assert!(
        h.state().c.d.p.ld.coats.is_empty(),
        "{:?}",
        h.state().c.d.p.ld.coats
    );
}

/// プロジェクトの隣の膜ファイルを相対パスの `coating_file` で書いたプロジェクトも、膜を引ける（組合せは作業用の
/// フォルダで系を作る。直す前は作業用のフォルダからの相対になり、膜ファイルが無いと止まっていた）
#[test]
fn a_relative_coating_file_is_read_from_the_project_folder() {
    let _g = serial();
    let r = root();
    let dir = std::env::temp_dir().join(format!("lb_gui_rel_coat_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(r.join("tests/splitter/LBBS.DAT"), dir.join("LBBS.DAT")).unwrap();
    let f = dir.join("p.json");
    std::fs::write(
        &f,
        r#"{"glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.55}],
  "aperture": {"type": "epd", "value": 4}, "fields": {"type": "angle", "points": [[0, 0]]},
  "coating_file": "LBBS.DAT",
  "blocks": [{"type": "stop", "semi": 2}, {"type": "air", "t": 5},
    {"type": "lens", "id": "L", "source": {"surfaces": [
      {"radius": 40, "t": 4, "medium": "N-BK7", "semi": 5, "coating": "BS3"}, {"radius": -60, "semi": 5}]}},
    {"type": "air", "t": 40}]}"#,
    )
    .unwrap();
    let mut h = harness(Args {
        open: Some(f),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    });
    h.state_mut()
        .c
        .msgs
        .push(Msg::LensData(lens_data::Act::NeedCoatings));
    settle(&mut h);
    // 保存すると、文書が絶対パスで持つ膜ファイルも、プロジェクトのフォルダからの相対パスで書く（前は絶対パス）
    let saved = dir.join("q.json");
    h.state_mut().c.save_to(saved.clone(), true);
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&saved).unwrap()).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(v["coating_file"], "LBBS.DAT");
    let coats = &h.state().c.d.p.ld.coats;
    assert!(
        ["AR2", "BS3"]
            .iter()
            .all(|c| coats.iter().any(|x| x.name == *c)),
        "{coats:?}"
    );
}
