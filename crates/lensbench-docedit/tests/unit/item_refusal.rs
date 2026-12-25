//! カタログの品を反転できない理由（[`lensbench_docedit::elem_doc::reverse_refusal`]）

use lensbench_docedit::elem_doc::{can_reverse, reverse_refusal};
use lensbench_project::Project;
use serde_json::json;

/// 品の中の品が反転できないときも、置く前に理由が分かる（自分を取り込む品でも止まる）
#[test]
fn an_item_with_an_item_that_cannot_be_reversed_says_why() {
    let dir = std::env::temp_dir().join(format!("lb-item-refusal-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let nest = |item: &str| {
        let source = json!({"user": {"path": "cat.json", "item": item}});
        json!({"blocks": [{"type": "import", "source": source}]})
    };
    let lens = json!({"type": "lens", "source": {"surfaces": [{"radius": 50, "t": 3, "medium": "N-BK7"}, {}]}});
    let cat = json!({"items": {
        "M": {"blocks": [{"type": "mirror"}]}, "NEST": nest("M"), "DEEP": nest("NEST"),
        "L": {"blocks": [lens]}, "FINE": nest("L"), "LOOP": nest("LOOP"),
    }});
    let file = dir.join("cat.json");
    std::fs::write(&file, cat.to_string()).unwrap();
    for (item, refused) in [
        ("M", true),
        ("NEST", true),
        ("DEEP", true),
        ("FINE", false),
        ("LOOP", false),
    ] {
        let path = file.display().to_string();
        let source = json!({"user": {"path": path, "item": item}});
        let blocks = json!([{"type": "import", "id": "T", "source": source}]);
        let p = json!({"wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
            "fields": {"type": "angle", "points": [[0, 0]]}, "blocks": blocks});
        let p = Project::from_json(&p.to_string()).unwrap();
        let why = reverse_refusal(&p, None, "T");
        assert_eq!(why.is_some(), refused, "{item}: {why:?}");
        assert_eq!(can_reverse(&p, None, "T"), !refused, "{item}");
        assert!(why.is_none_or(|e| e.contains("it has a mirror block")));
    }
}
