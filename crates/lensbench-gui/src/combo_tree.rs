//! 組合せの木（分岐・場所）。値と操作は lensbench-docedit、ここは画面の欄

use lensbench_gui_base::i18n::tr;
use lensbench_gui_base::num::Step;
use lensbench_gui_kit::widgets::fields;

/// 系の設定の、最初の要素の前の空気の欄（開いたプロジェクトの先頭の空気を持つときだけ）
pub(crate) fn lead_air_row(ui: &mut egui::Ui, c: &mut impl lensbench_docedit::sys_parts::SysHead) {
    if c.lead_stop() {
        return;
    }
    let Some(mut t) = c.front_air() else {
        return;
    };
    fields::row(ui, tr("Air before the first element"), |ui, _| {
        ui.add(lensbench_gui_kit::widgets::Num::new(&mut t).step(Step::Gap).max_decimals(4).suffix(" mm"))
            .on_hover_text(tr(
                "Air between the object and the first element (a returning mirror also passes it on the way back)",
            ));
        // 変えたときだけ書く（書く口は文書の写しを複製する）
        if c.front_air() != Some(t) {
            c.set_front_air(Some(t));
        }
        if ui.small_button(tr("Remove")).clicked() {
            c.set_front_air(None);
        }
    });
}

#[cfg(test)]
mod tests {
    use crate::combo::{Block, BsForm, BsSplit, ElemKind};
    use lensbench_docedit::elem::prelude::*;
    use serde_json::{json, Value};

    /// BS の形・分け方・膜・くさびはブロックに書き、どれも serve で系になる。形を変えたらその形の値を入れ直す
    #[test]
    fn builds_through_serve() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let glass = root.join("tests/glass").display().to_string();
        let dir = std::env::temp_dir().join(format!("lensbench-tree-{}", std::process::id()));
        lensbench_core::vfs::create_dir_all(&dir).unwrap();
        let f = dir.join("combo.json");
        // 前の絞り・BS・玉の文書
        let doc = |bs: &Block| -> Value {
            let blocks = vec![
                json!({"type": "stop", "semi": 2.5}),
                json!({"type": "air", "t": 5.0}),
                bs.block("BS1"),
                json!({"type": "air", "t": 20.0}),
                crate::combo::test_lens("L1"),
                json!({"type": "air", "t": 5.0}),
            ];
            serde_json::to_value(crate::combo::test_doc(
                json!({"type": "epd", "value": 5.0}),
                blocks,
            ))
            .unwrap()
        };
        let build = |v: &Value| {
            lensbench_core::vfs::write(&f, v.to_string()).unwrap();
            let load = json!({ "file": f.display().to_string(), "glass_dirs": [glass] });
            lensbench_engine::Session::new().preview_layout(&load, &json!({}))
        };
        let mut bs = Block::new(ElemKind::Splitter);
        for form in [BsForm::Hex, BsForm::Cube, BsForm::Plate, BsForm::Ideal] {
            for split in [BsSplit::Ratio, BsSplit::Coat, BsSplit::Pbs] {
                bs.edit_bs(|b| {
                    b.form = form;
                    b.size = if form == BsForm::Plate { 2.0 } else { 12.7 };
                    b.split = Some(split);
                    b.coat = "I.s=0.3,p=0.4".into();
                    b.wedge = [0.5, 0.0];
                    // 六角柱は 1 軸のチルトで 45° より大きい
                    b.bs_angle = if form == BsForm::Hex {
                        [56.25, 0.0]
                    } else {
                        [40.0, 3.0]
                    };
                    b.ar = "I.s=1,p=1".into();
                    b.faces.insert("b".into(), "I.s=1,p=1".into());
                    b.faces.insert("back".into(), "I.s=1,p=1".into());
                });
                let b = &doc(&bs)["blocks"][2];
                match split {
                    BsSplit::Ratio => assert_eq!(b["ratio"], 0.5),
                    BsSplit::Coat => assert_eq!(b["coat"], "I.s=0.3,p=0.4"),
                    BsSplit::Pbs => assert_eq!(b["pbs"], json!({ "tp": 1.0 })),
                }
                for arm in [false, true] {
                    bs.edit_bs(|b| b.arm_r = arm);
                    let r = build(&doc(&bs));
                    assert!(r.is_ok(), "{form:?} {split:?} {arm}: {:?}", r.err());
                }
                // 六角柱の反射を逆向きに: チルトの符号だけが変わる
                if form == BsForm::Hex {
                    bs.edit_bs(|b| b.bs_flip = true);
                    assert_eq!(doc(&bs)["blocks"][2]["angle"], json!([-56.25, 0.0]));
                    let r = build(&doc(&bs));
                    assert!(r.is_ok(), "hex flipped {split:?}: {:?}", r.err());
                    bs.edit_bs(|b| b.bs_flip = false);
                }
            }
        }
        let b = &doc(&bs)["blocks"][2];
        assert_eq!(b["form"], "ideal");
        assert_eq!(b["angle"], json!([40.0, 3.0]));
        // 形ごとの項目はブロックに書くので、形を変えたらその形の値を入れ直す
        bs.edit_bs(|b| {
            b.form = BsForm::Plate;
            b.wedge = [0.5, 0.0];
            b.faces.insert("back".into(), "I.s=1,p=1".into());
        });
        let b = &doc(&bs)["blocks"][2];
        assert_eq!(b["wedge"], json!([0.5, 0.0]));
        // 面ごとの膜は形の面だけ
        assert_eq!(b["faces"], json!({ "back": "I.s=1,p=1" }));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
