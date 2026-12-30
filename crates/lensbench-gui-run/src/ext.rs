//! 拡張の表に、解析・検出器の見せ方を足す口。見せ方の型と引く関数は [`lensbench_gui_model::ext`]。
//!
//! 外のクレートは [`GuiExtensions`] で `lensbench_engine::Extensions` に見せ方を足し、計算の登録と同じ値 1 つを GUI の
//! 入口に渡す。

pub use lensbench_gui_model::ext::{Analysis, Detector, GuiExt, ObjectArg};

/// `lensbench_engine::Extensions` に GUI の見せ方を足す（表の欄に入れる。install・ext のときに足す）
pub trait GuiExtensions {
    /// 解析の見せ方（同じ cmd は置き換える）
    fn gui_analysis(self, a: Analysis) -> Self;
    /// 検出器の欄（同じ kind は置き換える）
    fn gui_detector(self, d: Detector) -> Self;
    /// 画面の文字の訳（英語, 日本語）。`tr` で引く（同梱の表に無いものだけ使う）
    fn gui_translations(self, pairs: &'static [(&'static str, &'static str)]) -> Self;
}

impl GuiExtensions for lensbench_engine::Extensions {
    fn gui_analysis(self, a: Analysis) -> Self {
        self.with_ext(move |e| e.slot_mut::<GuiExt>().add_analysis(a))
    }
    fn gui_detector(self, d: Detector) -> Self {
        self.with_ext(move |e| e.slot_mut::<GuiExt>().add_detector(d))
    }
    fn gui_translations(self, pairs: &'static [(&'static str, &'static str)]) -> Self {
        self.on_install(move || lensbench_gui_base::i18n::add(pairs))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use lensbench_engine::params::{analysis_args, plugin_params};
    use lensbench_gui_base::argform::{analysis_specs, flatten};
    use lensbench_gui_model::ext;
    use serde_json::json;

    use super::*;

    #[test]
    fn registered_analysis_is_listed_and_drawn() {
        let a = Analysis::new("toy-camera", "Toy camera")
            .select(true)
            .object(
            ObjectArg::new("sensor", "Sensor", || {
                let f = |n: &str| json!({"name": n, "type": "num", "default": 1.0, "unit": "", "doc": ""});
                vec![f("c"), f("a.b")]
            })
            .groups(&[("a.", "A"), ("z.", "Z")])
            .file_name("s.json"),
        );
        lensbench_engine::Extensions::new()
            .gui_analysis(a)
            .gui_translations(&[("Toy camera", "試しのカメラ")])
            .install()
            .unwrap();
        assert!(ext::analyses().iter().any(|a| a.0 == "toy-camera"));
        assert!(ext::takes_sel("toy-camera"));
        let o = ext::get("toy-camera").unwrap().object.unwrap();
        let f = o.fields(None, plugin_params);
        // 組の順、どれにも合わない項目は最後、項目の無い組は出ない
        assert_eq!(o.grouped(&f), [("A", vec![1]), ("", vec![0])]);
        assert_eq!(
            ext::object_json(&f, &BTreeMap::new(), true).unwrap(),
            json!({"a": {"b": 1.0}, "c": 1.0})
        );
        let v = [("a.b".to_string(), "2.5".to_string())].into();
        assert_eq!(
            ext::object_json(&f, &v, false).unwrap(),
            json!({"a": {"b": 2.5}})
        );
    }

    /// 像面で決まる解析と視野の単位の設定の一覧は、計算の側の登録簿と同じ
    #[test]
    fn at_image_lists_match_the_registry() {
        use lensbench_gui_base::analyses::{field_sizes, ANALYSES};
        let reg = lensbench_engine::analyses();
        for (cmd, _, _) in ANALYSES {
            let Some(a) = reg.get(cmd) else { continue };
            assert_eq!(ext::takes(cmd).image, a.at_image(), "{cmd}");
            assert_eq!(field_sizes(cmd), a.field_sizes(), "{cmd}");
        }
    }

    /// specs_from: 欄の項目は引数で選んだプラグインの設定。無いプラグイン・空の引数（既定の無い解析）なら new の specs
    #[test]
    fn object_fields_from_the_chosen_plugin() {
        let o = ObjectArg::new("cfg", "Settings", Vec::new).specs_from("analysis");
        assert_eq!(o.chosen_plugin(&[], |_| None), None);
        let given = |n: &str| (n == "analysis").then(|| " geo_mtf ".to_string());
        let p = o.chosen_plugin(&[], given);
        assert_eq!(p.as_deref(), Some("geo_mtf"));
        let f = o.fields(p.as_deref(), plugin_params);
        assert!(f.iter().any(|s| s.name == "freqs"), "{f:?}");
        assert!(o.fields(Some("no-such-plugin"), plugin_params).is_empty());
        // 欄が空なら、解析の引数の既定のプラグイン
        let args = analysis_specs("spot", analysis_args("spot").unwrap());
        let s = args.iter().find(|s| !s.default_text().is_empty()).unwrap();
        let from = ObjectArg::new("cfg", "Settings", Vec::new)
            .specs_from(Box::leak(s.name.clone().into_boxed_str()));
        assert_eq!(
            from.chosen_plugin(&args, |_| Some(" ".into())),
            Some(s.default_text())
        );
        // specs_from の無い欄は選んだプラグインに依らない
        let plain = ObjectArg::new("cfg", "Settings", Vec::new);
        assert_eq!(plain.chosen_plugin(&args, given), None);
        assert!(plain.fields(Some("geo_mtf"), plugin_params).is_empty());
    }

    #[test]
    fn detector_block_goes_last() {
        use lensbench_docedit::sys_parts::SysHead;
        let o = ObjectArg::new("", "テストの検出器", || {
            vec![
                json!({"name": "grid.pitch", "type": "num", "default": 0.15, "unit": "mm", "doc": ""}),
                json!({"name": "detector.bits", "type": "int", "default": 12, "unit": "", "doc": ""}),
            ]
        })
        .groups(&[("grid.", "Grid")])
        .file_name("d.json");
        lensbench_engine::Extensions::new()
            .gui_detector(Detector::new("testdet", o))
            .install()
            .unwrap();
        let f = ext::detector("testdet").unwrap().fields();
        assert!(!ext::takes_sensor("testdet") && ext::takes_sensor("camera"));
        // 欄の文字をブロックの項目に（読めない値は誤り）
        let mut vals = BTreeMap::from([("grid.pitch".to_string(), "0.3".to_string())]);
        let v = ext::object_json(&f, &vals, false).unwrap();
        let p = serde_json::from_value(json!({"wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 5.0}, "fields": {"type": "angle", "points": [[0, 0]]}, "blocks": []})).unwrap();
        let mut c = lensbench_docedit::sys_doc::SysDoc::new(&p, None, &Default::default());
        let mut d = lensbench_docedit::elem::new_detector("testdet");
        d.params = v.as_object().unwrap().clone();
        c.set_detector(Some(d.clone()));
        let p = serde_json::to_value(c.doc()).unwrap();
        let last = p["blocks"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(last, json!({"type": "testdet", "grid": {"pitch": 0.3}}));
        assert_eq!(flatten(&json!(d.params)), vals);
        vals.insert("detector.bits".into(), "x".into());
        assert!(ext::object_json(&f, &vals, false).is_err());
    }
}
