//! 途中の面を像面にする設定（`image_at`）: 解析が別の状態・経路を読み直しても、同じように像面を置き直した系が返る

use lensbench_analysis::{Analyses, Analysis, Cx, Meta, Source, Variant};
use lensbench_core::{Result, System};
use lensbench_formats::zmx::{self, LoadOptions};
use serde_json::{json, Value};

struct File(System);

impl Source for File {
    fn is_project(&self) -> bool {
        false
    }
    fn states(&self) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
    fn state(&self) -> Option<String> {
        None
    }
    fn paths(&self) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
    fn path(&self) -> Option<String> {
        None
    }
    fn load(&self, _: &Variant, _: &mut Vec<String>) -> Result<System> {
        Ok(self.0.clone())
    }
    fn project_text(&self) -> Result<Option<String>> {
        Ok(None)
    }
    fn system_hash(&self, _: &System) -> Result<String> {
        Ok(String::new())
    }
}

/// 読んだ系と、読み直した系の面の数・像面までの距離
struct Reload;

impl Analysis for Reload {
    type Params = Value;
    type Output = Value;
    fn meta(&self) -> Meta {
        Meta {
            name: "test-reload",
            about: "",
            help: "",
        }
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, _: &Value) -> Result<Value> {
        let row = |s: &System| json!([s.surfaces.len(), s.surfaces[s.image() - 1].t]);
        let again = cx.source()?.variant("", &mut Vec::new())?;
        Ok(json!({ "own": row(cx.system), "again": row(&again) }))
    }
}

#[test]
fn a_system_read_again_has_its_image_at_the_same_surface() {
    let root = crate::common::root();
    let opt = LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s = zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap();
    let mut all = Analyses::builtin().clone();
    all.add(Reload);
    let file = File(s.clone());
    let cx = Cx {
        system: &s,
        source: Some(&file),
    };
    let p = json!({ "image_at": { "surface": 4, "offset": 1.5 } });
    let r = all
        .get("test-reload")
        .unwrap()
        .run_typed(&cx, &p)
        .unwrap()
        .to_json()
        .unwrap();
    // 物体面・仮の絞り（面 4 は絞りより前）・面 1〜4・像面
    assert_eq!(r["own"], json!([7, 1.5]));
    assert_eq!(r["again"], r["own"]);
}
