//! 組み直しを待たせた値の行き先: 待つ間に玉の向き・品・状態が変わったら別の面に入れず、断ったら待たせた保存もやめる

use super::turn_rows::{change, type_cell};
use super::*;
use lens_data::Col;
use lensbench_gui_model::state_table::{Face, Item, McEdit};

/// 待たせた組み直しを進めて片付くまで待ち、次の変更の組み直しはまた待たせる
fn settle(h: &mut Harness<'static, App>) {
    h.state_mut().c.d.hold_build = false;
    super::settle(h);
    h.state_mut().c.d.hold_build = true;
}

/// 絞り・玉 K（r 50/80）・玉 L の系を開き、組み直しを待たせる（[`settle`] まで組まない）
fn open_with(name: &str, extra: &[Value], states: Value) -> Harness<'static, App> {
    let lens = |id: &str| {
        json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": 50, "t": 3, "medium": "N-BK7", "semi": 10}, {"radius": 80, "semi": 10}]}})
    };
    let air = || json!({"type": "air", "t": 5.0});
    let mut blocks = vec![json!({"type": "stop", "semi": 5.0}), air()];
    blocks.extend([lens("K"), air(), lens("L"), air()]);
    for b in extra {
        blocks.extend([b.clone(), air()]);
    }
    let mut p = json!({
        "format": "lensbench-project", "format_version": 2, "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.5876}], "primary": 1,
        "aperture": {"type": "epd", "value": 5.0},
        "fields": {"type": "angle", "points": [[0.0, 0.0]]},
        "blocks": blocks,
    });
    if states != json!([]) {
        p["states"] = states;
    }
    let f = temp(name);
    std::fs::write(&f, p.to_string()).unwrap();
    let r = root();
    let mut h = harness_quiet(Args {
        open: Some(f),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    assert!(!h.state().c.d.status.error, "{}", h.state().c.d.status.text);
    h
}

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("lb_held_{name}_{}.json", std::process::id()))
}

/// 要素 id の最初の面
fn first(h: &Harness<'static, App>, id: &str) -> usize {
    let b = &h.state().c.d.sys.elem_blocks;
    b.iter()
        .find(|b| b.0 == id)
        .unwrap_or_else(|| panic!("{b:?}"))
        .1[0][0]
}

fn radii(h: &Harness<'static, App>) -> Vec<f64> {
    h.state().c.d.sys.ld_rows.iter().map(|x| x.r).collect()
}

fn block<'a>(v: &'a mut Value, id: &str) -> &'a mut Value {
    let bs = v["blocks"].as_array_mut().unwrap();
    bs.iter_mut().find(|b| b["id"] == id).unwrap()
}

fn pick(h: &mut Harness<'static, App>, state: &str) {
    let c = &mut h.state_mut().c;
    c.d.p
        .states
        .pending
        .push(McEdit::Current(Some(state.into())));
    c.apply_mc_edits();
}

/// 断って、理由を下の行に残したか
fn refused(h: &Harness<'static, App>, why: &str) {
    let st = &h.state().c.d.status;
    assert!(st.error && st.text.contains(why), "{}", st.text);
}

/// ユーザーカタログの品（取り込み）: 待つ間に裏返す・別の品にすると断り、ほかの玉の値だけなら入る
#[test]
fn a_value_typed_on_an_item_that_is_turned_or_replaced_is_refused() {
    let _g = serial();
    let item = |a: f64, b: f64| {
        json!({"glass_catalogs": ["SCHOTT"], "blocks": [{"type": "lens", "source": {"surfaces": [
            {"radius": a, "t": 3, "medium": "N-BK7", "semi": 10}, {"radius": b, "semi": 10}]}}]})
    };
    let cat = temp("items");
    let items = json!({"items": {"M": item(51.0, 81.0), "N": item(33.0, 44.0)}});
    std::fs::write(&cat, items.to_string()).unwrap();
    let source = |n: &str| json!({"user": {"path": cat, "item": n}});
    let m = json!({"type": "import", "id": "M", "source": source("M")});
    for what in ["turned", "replaced", "others"] {
        let mut h = open_with("item", std::slice::from_ref(&m), json!([]));
        let j = first(&h, "M");
        assert_eq!(radii(&h)[j], 51.0);
        change(&mut h, |v| match what {
            "turned" => block(v, "M")["reversed"] = json!(true),
            "replaced" => block(v, "M")["source"] = source("N"),
            _ => block(v, "K")["source"]["surfaces"][0]["radius"] = json!(55.0),
        });
        type_cell(&mut h, j, Col::R, 60.0);
        settle(&mut h);
        if what == "others" {
            assert!(radii(&h).contains(&60.0), "{what}: {:?}", radii(&h));
        } else {
            refused(&h, "removed or renumbered");
            assert!(!radii(&h).contains(&60.0), "{what}: {:?}", radii(&h));
        }
    }
}

/// 待つ間に状態を替えたら断る（状態で裏返る玉の、別の面に入れない）
#[test]
fn a_value_typed_before_the_state_is_switched_is_refused() {
    let _g = serial();
    let states = json!([{"name": "fwd"}, {"name": "back", "set": {"K": {"reversed": true}}}]);
    let mut h = open_with("state", &[], states);
    pick(&mut h, "fwd");
    h.state_mut().c.build_doc();
    settle(&mut h);
    let j = first(&h, "K");
    pick(&mut h, "back");
    assert_eq!(radii(&h)[j], 50.0);
    type_cell(&mut h, j, Col::R, 60.0);
    settle(&mut h);
    refused(&h, "state was switched");
    assert!(
        !radii(&h).iter().any(|r| r.abs() == 60.0),
        "{:?}",
        radii(&h)
    );
}

/// 今の状態の値を変えて玉が裏返っても断る
#[test]
fn a_value_typed_before_the_state_turns_the_lens_is_refused() {
    let _g = serial();
    let mut h = open_with("turn", &[], json!([{"name": "one"}]));
    pick(&mut h, "one");
    h.state_mut().c.build_doc();
    settle(&mut h);
    let j = first(&h, "K");
    change(&mut h, |v| {
        v["states"][0]["set"] = json!({"K": {"reversed": true}});
    });
    type_cell(&mut h, j, Col::R, 60.0);
    settle(&mut h);
    refused(&h, "removed or renumbered");
    assert!(
        !radii(&h).iter().any(|r| r.abs() == 60.0),
        "{:?}",
        radii(&h)
    );
}

/// 待たせた値を断ったら、それを待っていた保存もしない（「保存しました」で断りが隠れる）
#[test]
fn a_save_that_waits_for_a_refused_value_is_dropped() {
    let _g = serial();
    let mut h = open_with("save", &[], json!([]));
    let j = first(&h, "K");
    change(&mut h, |v| {
        v["blocks"]
            .as_array_mut()
            .unwrap()
            .retain(|b| b["id"] != "K");
    });
    type_cell(&mut h, j, Col::R, 60.0);
    let out = temp("out");
    let _ = std::fs::remove_file(&out);
    h.state_mut().c.save_to(out.clone(), true);
    settle(&mut h);
    refused(&h, "removed or renumbered");
    assert!(!out.exists() && h.state().c.d.save_later.is_none());
}

/// 組めない系で待たせた状態の表の編集は、理由を出してやめる（直した後に突然当たらない）。それを待つ保存もしない
#[test]
fn a_state_edit_that_waits_for_a_failed_build_is_dropped() {
    let _g = serial();
    let mut h = open_with("mc", &[], json!([{"name": "one"}, {"name": "two"}]));
    let glass = |h: &mut Harness<'static, App>, g: &str| {
        change(h, |v| {
            block(v, "K")["source"]["surfaces"][0]["medium"] = json!(g);
        });
    };
    glass(&mut h, "NO-SUCH-GLASS");
    let face = Face {
        id: "K".into(),
        surf: 0,
        field: "r".into(),
        idx: None,
    };
    h.state_mut().c.vary_by_state(Item::Face(face));
    assert_eq!(h.state().c.d.p.states.pending.len(), 1);
    let out = temp("mc_out");
    let _ = std::fs::remove_file(&out);
    h.state_mut().c.save_to(out.clone(), true);
    settle(&mut h);
    refused(&h, "NO-SUCH-GLASS");
    assert!(h.state().c.d.p.states.pending.is_empty());
    assert!(!out.exists());
    let states = |h: &Harness<'static, App>| h.state().c.d.doc.truth_ref().states.clone();
    let was = states(&h);
    glass(&mut h, "N-BK7");
    h.state_mut().c.build_doc();
    settle(&mut h);
    assert_eq!(states(&h), was);
}

/// 名前を変えた直後・待つ間に変えたときも、打った値は打った面に入る。前の名前をほかの玉が継いでいても取り違えない
#[test]
fn a_value_typed_around_a_rename_goes_to_the_same_lens() {
    let _g = serial();
    let rename = |h: &mut Harness<'static, App>, a: &str, b: &str| {
        let c = &mut h.state_mut().c;
        let ops = lensbench_docedit::elem_doc::rename_ops(c.d.doc.truth_ref(), a, b).unwrap();
        c.apply_doc_ops(&ops).unwrap();
    };
    let radius = |h: &mut Harness<'static, App>, id: &str| {
        let mut v = h.state_mut().c.d.doc.project();
        block(&mut v, id)["source"]["surfaces"][0]["radius"].clone()
    };
    for what in [
        "renamed",
        "taken over",
        "typed first",
        "typed, then taken over",
    ] {
        let mut h = open_with("rename", &[], json!([]));
        let j = first(&h, "K");
        let first = what.starts_with("typed");
        if first {
            // 表が古い間に打つ
            change(&mut h, |v| {
                block(v, "L")["source"]["surfaces"][0]["radius"] = json!(55.0);
            });
            type_cell(&mut h, j, Col::R, 60.0);
        }
        rename(&mut h, "K", "X");
        let took = what.ends_with("taken over");
        if took {
            rename(&mut h, "L", "K");
        }
        if !first {
            type_cell(&mut h, j, Col::R, 60.0);
        }
        settle(&mut h);
        h.state_mut().c.build_doc();
        settle(&mut h);
        let st = &h.state().c.d.status;
        assert!(!st.error, "{what}: {}", st.text);
        assert_eq!(radii(&h)[j], 60.0, "{what}: {:?}", radii(&h));
        assert_eq!(radius(&mut h, "X"), 60.0, "{what}");
        let other = if first { 55.0 } else { 50.0 };
        assert_eq!(
            radius(&mut h, if took { "K" } else { "L" }),
            other,
            "{what}"
        );
    }
}

/// 待たせた状態の表の編集も、名前を変えた玉に付いて行く
#[test]
fn a_waiting_state_edit_follows_a_rename() {
    let _g = serial();
    let mut h = open_with("mc_rename", &[], json!([{"name": "one"}]));
    change(&mut h, |v| {
        block(v, "L")["source"]["surfaces"][0]["radius"] = json!(55.0);
    });
    let face = Face {
        id: "K".into(),
        surf: 0,
        field: "r".into(),
        idx: None,
    };
    h.state_mut().c.vary_by_state(Item::Face(face));
    assert_eq!(h.state().c.d.p.states.pending.len(), 1);
    for (a, b) in [("K", "X"), ("L", "K")] {
        let c = &mut h.state_mut().c;
        let ops = lensbench_docedit::elem_doc::rename_ops(c.d.doc.truth_ref(), a, b).unwrap();
        c.apply_doc_ops(&ops).unwrap();
    }
    settle(&mut h);
    let states = serde_json::to_string(&h.state().c.d.doc.truth_ref().states).unwrap();
    assert!(
        states.contains("\"X\"") && !states.contains("\"K\""),
        "{states}"
    );
}

/// 一緒に送った変更で組み直しても、残した理由は日本語の画面では日本語のまま（計算の側の理由は英語で来る）
#[test]
fn a_refusal_shown_again_after_the_build_stays_translated() {
    let _g = serial();
    let mut h = open_with("refusal_lang", &[], json!([]));
    i18n::set(i18n::Lang::Ja);
    let why = "the surface is not on the first forward pass of its block";
    let said = lensbench_core::i18n::tr(why);
    assert_ne!(said, why, "the message has no translation");
    change(&mut h, |v| {
        block(v, "K")["source"]["surfaces"][0]["radius"] = json!(55.0)
    });
    h.state_mut().c.do_ld(lens_data::Act::Refused(why.into()));
    settle(&mut h);
    let st = h.state().c.d.status.clone();
    i18n::set(i18n::Lang::En);
    assert!(radii(&h).contains(&55.0), "{:?}", radii(&h));
    assert_eq!((st.error, st.text), (true, said.to_string()));
}
