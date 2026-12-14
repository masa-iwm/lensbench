//! 組合せの保存の形（文書モデル段階 4）: ファイルはブロック本体が元。`gui` の欄には見る状態
//! （`gui.view`: ロックした要素・今の状態・多重構成の表の見え方）とパネルの設定だけを残し、開くときは
//! ブロックから組合せを作る

use super::*;

/// 開くプロジェクトの JSON v（相対パスは base から）の文書の写し: 文書の形（[`lensbench_combo::doc_open::open`]）と、
/// ファイルの見え方 gui（`gui` の欄、無ければ v の `gui`）。読めない・組合せで書けなかった形なら誤り
pub(crate) fn opened(
    v: &Value,
    base: &Path,
    gui: Option<&Value>,
) -> Result<crate::combo_doc::DocMark, String> {
    let truth = lensbench_combo::doc_open::open(v, base)?;
    let view = gui
        .or_else(|| v.get("gui"))
        .and_then(|g| g.get("view"))
        .and_then(Value::as_object)
        .map(crate::gui_view::GuiView::from_map)
        .unwrap_or_default();
    Ok(crate::combo_doc::DocMark {
        truth: Some(truth),
        view,
        raw: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// プロジェクトの状態のピックアップ（states[].picks）は、ほかの要素の行を元にするものも含めて、画面の文書の
    /// 正（serve・操作の記録が読む）にそのまま入る
    #[test]
    fn state_picks_stay_in_the_document() {
        let picks = json!([
            {"to": {"block": "L1", "item": "decenter/1"}, "from": "A", "scale": 2.0},
            {"to": {"block": "L1", "surface": 1, "field": "radius"}, "offset": 0.5},
            {"to": {"system": "wavelengths/0/um"}, "from": "A"},
            {"to": {"system": "fields/weights/0"}, "from": "A"},
            {"to": {"block": "L2", "surface": 1, "field": "radius"}, "src": {"block": "L1", "surface": 1, "field": "radius"}},
            {"to": {"system": "wavelengths/1/um"}, "src": {"block": "L1", "item": "decenter/0"}}
        ]);
        let mut v = serde_json::to_value(crate::combo::lens_doc(2.5, 5.0, &[5.0, 5.0])).unwrap();
        v["states"] = json!([{"name": "A"}, {"name": "B", "picks": picks}]);
        let mut cd = crate::combo_doc::ComboDoc::of_json(&v, std::path::Path::new(""));
        let t = serde_json::to_value(cd.truth().unwrap()).unwrap();
        let b = t["states"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == "B")
            .unwrap();
        let mut got: Vec<String> = b["picks"]
            .as_array()
            .unwrap()
            .iter()
            .map(Value::to_string)
            .collect();
        let mut want: Vec<String> = picks
            .as_array()
            .unwrap()
            .iter()
            .map(Value::to_string)
            .collect();
        got.sort();
        want.sort();
        assert_eq!(got, want, "{t}");
    }
}
