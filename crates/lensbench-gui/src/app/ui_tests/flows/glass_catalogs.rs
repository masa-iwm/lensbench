//! 文書のガラスカタログに無いガラスを、面の表と右の設定の欄に入れる

use super::*;

/// 文書のガラスカタログ（SCHOTT）に無いガラスを平板に入れる: 手入力・候補・貼り付け・右の設定の欄のどれでも
/// `名前@カタログ` で入って組める。同じ名前が複数のカタログにあれば候補で選んだ方。文書のガラスカタログと、ほかの面の
/// ガラスは変わらない
#[test]
fn flow_glass_outside_the_catalogs_of_the_document() {
    let v = json!({
        "format": "lensbench-project", "format_version": 2, "name": "plate",
        "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [
            {"type": "lens", "id": "L1", "source": {"surfaces": [
                {"radius": 100, "semi": 12.7, "t": 4, "medium": "N-BK7"},
                {"radius": -100, "semi": 12.7}]}},
            {"type": "air", "t": 10},
            {"type": "lens", "id": "P1", "source": {"surfaces": [
                {"semi": 12.7, "t": 3, "medium": "N-LAK9"}, {"semi": 12.7}]}},
            {"type": "air", "t": 80}
        ]
    });
    let dir = std::env::temp_dir().join(format!("lb-flow-glass-{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&dir).unwrap();
    let f = dir.join("plate.json");
    lensbench_core::vfs::write(&f, v.to_string()).unwrap();
    // 分散式 1（Schott）の定数だけのガラス: nd² = a0
    let agf = |c: &str, glasses: &[(&str, f64)]| {
        let mut t = format!("CC {c}\n");
        for (n, nd) in glasses {
            let a0 = nd * nd;
            t += &format!("NM {n} 1 0 {nd} 60 0 1\nCD {a0:.9E} 0 0 0 0 0\nLD 0.3 2.5\n");
        }
        lensbench_core::vfs::write(dir.join(format!("{c}.AGF")), t).unwrap();
    };
    // SCHOTT より名前の順が先のカタログに、文書で使っている N-BK7 と同じ名前のガラス
    agf("AAA", &[("DUP", 1.6), ("N-BK7", 1.9)]);
    agf("ZZZ", &[("DUP", 1.7)]);
    let mut a = open("examples/projects/P6_states_focus_group.json");
    a.open = Some(f);
    a.glass_dirs.push(dir.to_string_lossy().into_owned());
    let mut d = Drive::new("glass outside the catalogs", a);
    d.settle_rest();
    if !d.app().c.browser.loaded {
        d.h.state_mut().c.refresh_catalog();
    }
    d.settle_rest();
    let j = (d.app().c.d.sys.ld_rows.iter())
        .position(|r| r.material == "N-LAK9")
        .unwrap();
    let l1 = d.block_of("L1");
    let start = d.app().c.d.doc.mark_ref();
    let check = |d: &mut Drive, how: &str, want: &str| {
        d.settle();
        d.settle_rest();
        let c = &d.app().c;
        let what = format!("{how}: {}", c.d.status.text);
        let p = c.d.doc.truth_ref();
        assert_eq!(p.glass_catalogs, ["SCHOTT"], "{what}");
        assert_eq!(
            d.block_of("P1")["source"]["surfaces"][0]["medium"],
            want,
            "{what}"
        );
        assert_eq!(c.d.sys.ld_rows[j].material, want, "{what}");
        assert_eq!(d.block_of("L1"), l1, "{what}");
        assert!(c.rows_current() && !c.d.status.error, "{what}");
        // 1 回の Ctrl+Z で戻る
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        d.settle();
        d.settle_rest();
        assert!(d.app().c.d.doc.is_at(&start), "{how}: undo");
    };
    let cell = |d: &mut Drive| {
        let c = format!("Surface {j} Material");
        d.press_where("the material cell", move |l| l == c);
    };
    for (typed, want) in [
        ("S-FSL5", "S-FSL5@OHARA"),
        ("s-fsl5@ohara", "S-FSL5@OHARA"),
        // 同じ名前が 2 つのカタログ: 一覧の先の方
        ("DUP", "DUP@AAA"),
        // 文書のカタログにあるガラスは名前だけ（同じ名前のほかのカタログのガラスにならない）
        ("N-BK7", "N-BK7"),
    ] {
        cell(&mut d);
        d.type_cell(typed);
        check(&mut d, &format!("typed {typed}"), want);
    }
    // 候補の 2 つ目を選ぶ
    for (typed, want) in [("DUP", "DUP@ZZZ"), ("N-BK7", "N-BK7@AAA")] {
        cell(&mut d);
        d.h.event(egui::Event::Text(typed.into()));
        d.h.run_steps(2);
        d.h.key_press(egui::Key::ArrowDown);
        d.h.run_steps(2);
        d.h.key_press(egui::Key::Enter);
        check(&mut d, &format!("chosen {typed}"), want);
    }
    for (text, want) in [
        ("S-FSL5", "S-FSL5@OHARA"),
        ("DUP@ZZZ", "DUP@ZZZ"),
        ("N-BK7@SCHOTT", "N-BK7"),
    ] {
        cell(&mut d);
        d.h.event(egui::Event::Paste(text.into()));
        check(&mut d, &format!("pasted {text}"), want);
    }
    d.select_element("P1");
    d.settle();
    d.type_into("Glass", 0, "S-FSL5");
    check(&mut d, "the glass field", "S-FSL5@OHARA");
    // 打ち終えて欄を離れる前に組んでも、「ガラスが見つかりません」にならない
    let field: Match =
        std::rc::Rc::new(|l: &str, r| l == "Glass" && r == egui::accesskit::Role::TextInput);
    let r = d.target("the glass field", field, |v| (!v.is_empty()).then_some(0));
    d.click_at(r.center());
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    d.h.run_steps(1);
    d.h.event(egui::Event::Text("DUP".into()));
    d.settle();
    d.settle_rest();
    let c = &d.app().c;
    assert!(
        c.d.missing_glass.is_none() && !c.d.status.error,
        "{}",
        c.d.status.text
    );
    // 続けて打つ字は、打った字の後に付く
    d.h.event(egui::Event::Text("@ZZZ".into()));
    d.h.run_steps(1);
    d.h.key_press(egui::Key::Enter);
    d.settle();
    d.settle_rest();
    let now = d.block_of("P1")["source"]["surfaces"][0]["medium"].clone();
    assert_eq!(now, "DUP@ZZZ", "{}", d.app().c.d.status.text);
    assert!(!d.app().c.d.status.error, "{}", d.app().c.d.status.text);
}
