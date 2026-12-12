//! 組合せの木（分岐・場所）。値と操作は lensbench-combo、ここは画面の欄

use crate::i18n::tr;
pub(crate) use lensbench_combo::combo_tree::*;

/// 系の設定の、最初の要素の前の空気の欄（開いたプロジェクトの先頭の空気を持つときだけ）
pub(crate) fn lead_air_row(ui: &mut egui::Ui, c: &mut impl lensbench_combo::sys_parts::SysHead) {
    if c.lead_stop() {
        return;
    }
    let Some(mut t) = c.front_air() else {
        return;
    };
    ui.label(tr("Air before the first element"));
    ui.horizontal(|ui| {
        ui.add(crate::widgets::Num::new(&mut t).max_decimals(4).suffix(" mm"))
            .on_hover_text(tr(
                "Air between the object and the first element (a returning mirror also passes it on the way back)",
            ));
        c.set_front_air(Some(t));
        if ui.small_button(tr("Remove")).clicked() {
            c.set_front_air(None);
        }
    });
    ui.end_row();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combo::{Combo, ElemKind, Pick};
    use lensbench_combo::sys_parts::SysParts;
    use serde_json::json;

    fn twyman() -> Combo {
        let mut c = Combo::twyman_green();
        c.set_air_after(0, ElemKind::Stop.new_air());
        c
    }

    #[test]
    fn chain_follows_the_path() {
        let mut c = twyman();
        let locs = |c: &Combo| c.chain().into_iter().map(|s| s.loc).collect::<Vec<_>>();
        // 既定（T）: 透過の腕へ、戻って透過で A（D へは出ない）
        assert_eq!(
            locs(&c),
            vec![vec![0], vec![1], vec![1, 0, 0], vec![1, 0, 1]]
        );
        c.set_path("R");
        assert_eq!(locs(&c), vec![vec![0], vec![1], vec![1, 1, 0]]);
        // TR: 透過の腕で戻り、反射で D へ（D は空なので要素は増えない）
        c.elem_mut(1).ports_mut()[2]
            .elem_list_mut()
            .push(Pick::new(ElemKind::Lens));
        c.set_path("TR");
        let ch = c.chain();
        assert_eq!(ch.last().unwrap().loc, vec![1, 2, 0]);
        assert_eq!(ch.last().unwrap().before, Some(Gap::Lead(vec![1], 2)));
        // BS の後の間隔は今の経路の口の先の最初の空気
        assert_eq!(ch[1].after, Some(Gap::Lead(vec![1], 0)));
        assert_eq!(ch[2].before, Some(Gap::Lead(vec![1], 0)));
        // 往路を戻る鏡の後は間隔なし
        assert_eq!(ch[3].after, None);
    }

    #[test]
    fn project_has_branches() {
        let mut c = twyman();
        c.set_path("TR");
        let v = c.project();
        let b = &v["blocks"];
        assert_eq!(v["path"], "TR");
        // 前の絞りは無い（絞りの要素がある）
        assert_eq!(b[0]["type"], "stop");
        assert_eq!(b[2]["type"], "splitter");
        assert_eq!(
            b.as_array().unwrap().len(),
            3,
            "分岐のある BS の後に空気は無い"
        );
        let bs = &b[2];
        assert_eq!(bs["ports"]["b"][0], json!({ "type": "air", "t": 30.0 }));
        assert_eq!(bs["ports"]["b"][1]["type"], "lens");
        assert_eq!(bs["ports"]["b"][3]["type"], "mirror");
        assert_eq!(bs["ports"]["b"][3]["back"], true);
        assert_eq!(
            bs["ports"]["b"].as_array().unwrap().len(),
            4,
            "戻る鏡の後に空気は無い"
        );
        assert_eq!(bs["ports"]["c"][0]["t"], 75.0);
        assert_eq!(bs["ports"]["d"], json!([{ "type": "air", "t": 50.0 }]));
        // id は木の全部で重ならない
        let ids: Vec<String> = c.ids_all().into_iter().map(|x| x.1).collect();
        assert_eq!(ids, ["STO1", "BS1", "L1", "M1", "M2"]);
    }

    #[test]
    fn branching_moves_the_rest() {
        let mut c = Combo::with_elems(vec![
            Pick::new(ElemKind::Splitter),
            Pick::new(ElemKind::Lens),
            Pick::new(ElemKind::Plate),
        ]);
        c.set_air_after(0, 12.0);
        c.set_branched(&[0], true);
        assert_eq!(c.elems().len(), 1);
        assert_eq!(c.lead_air(&[0], 0), Some(12.0));
        assert_eq!(c.elems()[0].ports()[0].elems().len(), 2);
        assert_eq!(c.len(), 3);
        // 借用のビューは経路と同じ並び
        let v = c.chain_view();
        assert_eq!(v.elems.len(), v.steps.len());
        for (s, p) in v.steps.iter().zip(&v.elems) {
            assert!(std::ptr::eq(*p, c.get(&s.loc).unwrap()));
        }
        // id は木の全部で重ならない
        let ids: std::collections::BTreeSet<String> =
            c.ids_all().into_iter().map(|x| x.1).collect();
        assert_eq!(ids.len(), c.all().len());
        c.set_branched(&[0], false);
        assert_eq!(c.elems().len(), 3);
        assert_eq!(c.air_after(0), 12.0);
        // 分岐のある BS の後に要素があれば（並べ替えなど）、既定の口の先へ
        c.set_branched(&[0], true);
        c.elem_mut(0).edit_bs(|b| b.arm_r = true);
        c.push_elem(Pick::new(ElemKind::Stop));
        c.normalize();
        assert_eq!(c.elems().len(), 1);
        assert_eq!(c.elems()[0].ports()[1].elems()[0].kind(), ElemKind::Stop);
    }

    /// 組合せから作ったプロジェクトを serve で読み、図の要素の範囲を当てる
    #[test]
    fn builds_through_serve() {
        use crate::combo::{BsForm, BsSplit, LayoutData};
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let glass = root.join("tests/glass").display().to_string();
        let dir = std::env::temp_dir().join(format!("lensbench-tree-{}", std::process::id()));
        lensbench_core::vfs::create_dir_all(&dir).unwrap();
        let f = dir.join("combo.json");
        let build = |c: &Combo| {
            lensbench_core::vfs::write(&f, c.project().to_string()).unwrap();
            let load = json!({ "file": f.display().to_string(), "glass_dirs": [glass] });
            lensbench_engine::Session::new().preview_layout(&load, &json!({}))
        };
        let mut c = twyman();
        c.sys.object_distance = Some(100.0);
        c.set_fields(&[0.0, 0.5].map(crate::sysset::FieldPt::y));
        c.sys.fields.kind = crate::sysset::FieldKind::ObjectHeight;
        c.sys.aperture = lensbench_project::ApertureSpec {
            kind: crate::sysset::ApertureKind::Na,
            value: 0.02,
        };
        for path in ["", "T", "R", "TR", "RT", "RR"] {
            c.set_path(path);
            let v = build(&c).unwrap_or_else(|e| panic!("{path}: {e:?}"));
            let d = LayoutData::parse(&v);
            let spans = d.spans_for(&c.ids(), c.lead_stop());
            // 経路に沿った要素は全部図の面に当たり、前から順に並ぶ（戻りの面は当てない）
            assert!(
                spans.iter().all(Option::is_some),
                "{path}: {spans:?} {:?} {:?}",
                c.ids(),
                d.blocks
            );
            let starts: Vec<usize> = spans.iter().map(|s| s.unwrap()[0]).collect();
            assert!(starts.windows(2).all(|w| w[0] < w[1]), "{path}: {spans:?}");
        }
        // BS の形・分け方・膜・くさび
        let mut c = Combo::default();
        let bs = Pick::new(ElemKind::Splitter);
        c.push_elem_air(bs, 20.0);
        c.push_elem(Pick::new(ElemKind::Lens));
        for form in [BsForm::Cube, BsForm::Plate, BsForm::Ideal] {
            for split in [BsSplit::Ratio, BsSplit::Coat, BsSplit::Pbs] {
                c.elem_mut(0).edit_bs(|b| {
                    b.form = form;
                    b.size = if form == BsForm::Plate { 2.0 } else { 12.7 };
                    b.split = Some(split);
                    b.coat = "I.s=0.3,p=0.4".into();
                    b.wedge = [0.5, 0.0];
                    b.bs_angle = [40.0, 3.0];
                    b.ar = "I.s=1,p=1".into();
                    b.faces.insert("b".into(), "I.s=1,p=1".into());
                    b.faces.insert("back".into(), "I.s=1,p=1".into());
                });
                let b = &c.project()["blocks"][2];
                match split {
                    BsSplit::Ratio => assert_eq!(b["ratio"], 0.5),
                    BsSplit::Coat => assert_eq!(b["coat"], "I.s=0.3,p=0.4"),
                    BsSplit::Pbs => assert_eq!(b["pbs"], json!({ "tp": 1.0 })),
                }
                for arm in [false, true] {
                    c.elem_mut(0).edit_bs(|b| b.arm_r = arm);
                    let r = build(&c);
                    assert!(r.is_ok(), "{form:?} {split:?} {arm}: {:?}", r.err());
                }
            }
        }
        let b = &c.project()["blocks"][2];
        assert_eq!(b["form"], "ideal");
        assert_eq!(b["angle"], json!([40.0, 3.0]));
        // 形ごとの項目はブロックに書くので、形を変えたらその形の値を入れ直す
        c.elem_mut(0).edit_bs(|b| {
            b.form = BsForm::Plate;
            b.wedge = [0.5, 0.0];
            b.faces.insert("back".into(), "I.s=1,p=1".into());
        });
        let b = &c.project()["blocks"][2];
        assert_eq!(b["wedge"], json!([0.5, 0.0]));
        // 面ごとの膜は形の面だけ
        assert_eq!(b["faces"], json!({ "back": "I.s=1,p=1" }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 差し替え探索の空気の id（dk）: 最上位の要素の後の空気だけ。分岐のある BS（最上位の最後）の後には無い
    #[test]
    fn swap_gaps_with_branches() {
        let c = Combo::twyman_green();
        let (p, cands) = crate::swap_panel::combo_project(&c);
        let ids: Vec<&str> = cands.gaps.iter().map(|g| g.0.as_str()).collect();
        assert_eq!(ids, ["d1"]);
        assert_eq!(
            p["blocks"][1],
            json!({ "type": "air", "t": 20.0, "id": "d1" })
        );
        assert_eq!(p["blocks"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn insert_into_branch() {
        let mut c = twyman();
        // 経路の最後（戻る鏡）の後ろではなく、鏡の前に足す
        let n = c.len();
        let k = c.insert_chain(n, Pick::new(ElemKind::Plate), crate::combo::NEW_AIR);
        assert_eq!(c.chain()[k].loc, vec![1, 0, 1]);
        assert_eq!(c.chain()[k + 1].loc, vec![1, 0, 2]);
        // BS の直後（今の経路の口の先の頭）に、間の空気を半分ずつ
        let mut c = twyman();
        let k = c.insert_chain(2, Pick::new(ElemKind::Plate), crate::combo::NEW_AIR);
        assert_eq!(c.chain()[k].loc, vec![1, 0, 0]);
        assert_eq!(c.lead_air(&[1], 0), Some(15.0));
        assert_eq!(c.air_at(&[1, 0, 0], None), 15.0);
        // 空の口の先へ: 経路の最後の BS の後
        let mut c = Combo::default();
        c.push_elem(Pick::new(ElemKind::Splitter));
        c.set_branched(&[0], true);
        c.set_path("R");
        let k = c.insert_chain(1, Pick::new(ElemKind::Lens), crate::combo::NEW_AIR);
        assert_eq!(c.chain()[k].loc, vec![0, 1, 0]);
        // 外す・入れ替え
        c.remove_chain(k);
        assert!(c.elems()[0].ports()[1].elems().is_empty());
    }
}
