//! 道具（焦点合わせ・最適化の玉と群の動き）の編集が文書の操作で当たり、前の当て方（組合せに当てて文書にする）と
//! 同じ文書になる

use super::*;

/// 像面を近軸の焦点に合わせる（像面までの空気）は文書の操作で当たり、前の当て方（組合せの像面までの空気）と同じ
/// 文書になる
#[test]
fn image_gap_goes_through_document_ops() {
    let _g = serial();
    let r = root();
    let mut n = 0;
    for (f, state) in [
        ("P3_fold", None),
        ("P5_triplet_blocks", None),
        ("P6_states_focus_group", None),
        ("P6_states_focus_group", Some("near")),
        ("P7_zmx_groups", None),
        ("P8_catalog_two", None),
        ("P11_flat_double_pass", None),
        ("P17_zoom_three_groups", None),
        ("P20_mach_zehnder", None),
    ] {
        let mut h = harness(Args {
            open: Some(r.join(format!("examples/projects/{f}.json"))),
            glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
            lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
            ..Args::default()
        });
        settle(&mut h);
        if let Some(s) = state {
            h.state_mut().c.d.doc.combo_mut().state = Some(s.into());
            h.run_steps(1);
            settle(&mut h);
        }
        let core = &mut h.state_mut().c;
        let t = core.d.doc.truth().expect("truth");
        let mut c = core.d.doc.combo().clone();
        {
            let Some(mut g) = c.image_gap() else {
                continue;
            };
            *g = 123.25;
        }
        c.freeze_ids();
        c.follow_base_edits(&t);
        let mut old = serde_json::to_value(crate::app::doc_file::doc_of(&c).unwrap()).unwrap();
        core.set_image_gap(123.25).expect(f);
        let mut new = serde_json::to_value(core.d.doc.truth().expect("truth")).unwrap();
        for v in [&mut old, &mut new] {
            v.as_object_mut().unwrap().remove("gui");
        }
        assert_eq!(old, new, "{f} {state:?}");
        n += 1;
    }
    assert!(n > 6, "{n}");
}

/// 最適化の玉・群の動きは文書の操作で当たり、組合せの要素・群の置き方に足したときと同じ文書になる。元に戻すと前の
/// 文書に戻る
#[test]
fn motions_go_through_document_ops() {
    let _g = serial();
    let r = root();
    let mut n = 0;
    for f in [
        "P5_triplet_blocks",
        "P6_states_focus_group",
        "P17_zoom_three_groups",
    ] {
        let mut h = harness(Args {
            open: Some(r.join(format!("examples/projects/{f}.json"))),
            glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
            lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
            ..Args::default()
        });
        settle(&mut h);
        let core = &mut h.state_mut().c;
        let t0 = core.d.doc.truth().expect("truth");
        let c0 = core.d.doc.combo().clone();
        let mut names: Vec<String> = c0.ids_all().into_iter().map(|(_, id)| id).collect();
        names.extend(c0.groups().iter().map(|g| g.name.clone()));
        for id in names {
            let d = [0.1, -0.2, 0.5, 0.0, 1.0];
            // 前の当て方: 組合せの要素・群の置き方に足す
            let mut c = c0.clone();
            let old = match c.ids_all().into_iter().find(|(_, x)| *x == id) {
                Some((l, _)) => {
                    let p = c.get(&l).unwrap();
                    let ok = p.has_state_place()
                        && p.kind() != combo::ElemKind::Mirror
                        && !c.has_state_place_values(&l);
                    let o = p.base_place();
                    let base = lensbench_project::Place {
                        decenter: o.decenter,
                        tilt: o.tilt,
                        ..Default::default()
                    };
                    let new = base.moved_by(d).filter(|_| ok);
                    new.map(|new| {
                        c.get_mut(&l).unwrap().set_base_place(combo::StatePlace {
                            decenter: new.decenter,
                            tilt: new.tilt,
                        })
                    })
                }
                None => {
                    let g = c.groups().iter().position(|g| g.name == id).unwrap();
                    let ok =
                        c.state_item_count(&id, "decenter") + c.state_item_count(&id, "tilt") == 0;
                    let new = c.groups()[g].place.moved_by(d).filter(|_| ok);
                    new.map(|new| c.group_at_mut(g).unwrap().place = new)
                }
            };
            let vals: Vec<(String, f64)> =
                ["decenter/0", "decenter/1", "tilt/0", "tilt/1", "tilt/2"]
                    .iter()
                    .zip(d)
                    .map(|(k, x)| (format!("{id}.{k}"), x))
                    .collect();
            let got = core.apply_motions(&vals);
            match (old, got) {
                (Some(()), Ok((_, undo))) => {
                    c.freeze_ids();
                    c.follow_base_edits(&t0);
                    let mut a =
                        serde_json::to_value(crate::app::doc_file::doc_of(&c).unwrap()).unwrap();
                    let mut b = serde_json::to_value(core.d.doc.truth().unwrap()).unwrap();
                    for v in [&mut a, &mut b] {
                        v.as_object_mut().unwrap().remove("gui");
                    }
                    assert_eq!(a, b, "{f} {id}");
                    core.undo_motions(&undo);
                    assert_eq!(core.d.doc.truth().unwrap(), t0, "{f} {id} undo");
                    n += 1;
                }
                (None, Err(_)) => {}
                (a, b) => panic!("{f} {id}: {a:?} / {b:?}"),
            }
        }
    }
    assert!(n > 5, "{n}");
}
