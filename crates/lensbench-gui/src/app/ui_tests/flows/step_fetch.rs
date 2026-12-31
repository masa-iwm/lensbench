//! カタログの品の STEP を取る・測る筋書き（頼んだ返事が画面の待ちの表示を終わらせる）

use super::*;
use crate::cad_fetch::CadState;

const STEP: &[u8] = include_bytes!("../../../../../lensbench-cad/tests/data/folding_mount.stp");
const FETCH: &str = "📥 Fetch detailed shape (STEP)";
/// つながらない所（取りに行く品は必ず失敗する）
const NOWHERE: &str = "http://127.0.0.1:9";

/// 「詳しい形状（STEP）を取得」: キャッシュにある品は STEP の場所と食い違いが、取れない品は理由が届いて、どちらも
/// 「取得しています」が消える。未完の品を補う窓で選んだ STEP の測りも、結果が窓に入って「測っています」が消える
#[test]
fn flow_fetching_a_step_ends() {
    let dir = std::env::temp_dir().join(format!("lb-flow-step-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mech = json!({ "bores": [{ "z0": 0, "z1": 30, "diameter": 23.0 }], "length": 30, "outer_diameter": 30.5 });
    let item = |n: &str| {
        json!({ "kind": "tube", "mech": mech, "specs": {},
            "cad": { "step": format!("{NOWHERE}/{n}.step") } })
    };
    let cat = dir.join("steps.json");
    let items = json!({ "STEP-OK": item("ok"), "STEP-NG": item("ng") });
    let v = json!({ "version": 1, "vendor": "LB", "items": items });
    std::fs::write(&cat, v.to_string()).unwrap();
    // 取れる品は、取ったあとのキャッシュを置いておく（外へ取りに行かない）
    lensbench_cad::set_cad_cache_dir(dir.join("cad"));
    let cache = lensbench_cad::cad_cache_dir();
    std::fs::create_dir_all(&cache).unwrap();
    let kept = lensbench_cad::cad_cache_path(&cache, "STEP-OK", &format!("{NOWHERE}/ok.step"));
    std::fs::write(&kept, lensbench_cad::detail::gzip(STEP)).unwrap();

    let mut args = open("examples/projects/P5_triplet_blocks.json");
    args.lens_dirs = vec![cat.display().to_string()];
    let mut d = Drive::quiet("fetching a STEP", args);
    d.settle();
    d.settle_rest();
    // 結果の行はカタログの欄の下の端より下に出ることがあるので、値は品の状態で見る
    let mut fetch = |name: &str| {
        devices::pick_row(&mut d, &format!("LB {name}"));
        d.press(FETCH);
        d.settle();
        let l = d.labels();
        let waiting = l.iter().any(|x| x.starts_with("Fetching the STEP"));
        assert!(!waiting && d.shown(FETCH), "[{name}] {l:?}");
        let state = &d.app().c.browser.cad.state;
        let of = state.iter().find(|(k, _)| k.1 == name);
        of.unwrap_or_else(|| panic!("[{name}] not asked")).1.clone()
    };
    match fetch("STEP-OK") {
        CadState::Done(v) => {
            assert_eq!(v["path"], kept.display().to_string(), "{v}");
            assert!(v["notes"].as_array().is_some_and(|n| !n.is_empty()), "{v}");
        }
        s => panic!("[STEP-OK] {s:?}"),
    }
    match fetch("STEP-NG") {
        CadState::Failed(e) => assert!(!e.is_empty()),
        s => panic!("[STEP-NG] {s:?}"),
    }

    // 未完の品を補う窓
    let step = dir.join("part.step");
    std::fs::write(&step, STEP).unwrap();
    let row = json!({ "vendor": "V", "part": "F-1", "incomplete": true, "missing": ["thickness"],
        "url": "", "specs": { "diameter": 25 }, "source": { "catalog": "/x/V.json", "item": "F-1" } });
    let row = lensbench_gui_model::catalog::parse_lenses(json!({ "lenses": [row] })).remove(0);
    let file = step.display().to_string();
    let fill = &mut d.h.state_mut().c.p.fill;
    fill.start(row);
    fill.draft.as_mut().unwrap().take_step(file.clone());
    d.settle();
    let draft = d.app().c.p.fill.draft.as_ref().unwrap();
    assert_eq!(draft.step_wait, None, "[fill] still measuring");
    assert_eq!(draft.step.as_ref().map(|s| &s.0), Some(&file), "[fill]");
    std::fs::remove_dir_all(&dir).ok();
}
