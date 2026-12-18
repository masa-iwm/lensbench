//! `lensbench_analysis::plugin_config` と flatten された `Analysis::Params` の検査

use lensbench_analysis::plugin_config::*;
use lensbench_analysis::{Analyses, Analysis, Cx, Meta};
use lensbench_core::plugin::{Config, ParamType, Value};
use lensbench_core::{Result, System};
use lensbench_formats::zmx::{self, LoadOptions};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
struct Inner {
    /// Gain factor [dB]
    gain: f64,
    /// Offset sign
    seed: i32,
    /// Optional threshold
    threshold: Option<f64>,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            gain: 1.5,
            seed: -2,
            threshold: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
struct Outer {
    #[serde(flatten)]
    inner: Inner,
    /// Pitch (x, y) [mm]
    ///
    /// Details omitted
    pitch: [f64; 2],
    /// Enable mode
    enabled: bool,
}

impl Default for Outer {
    fn default() -> Self {
        Self {
            inner: Inner::default(),
            pitch: [0.1, 0.2],
            enabled: true,
        }
    }
}

#[test]
fn doc_and_unit() {
    assert_eq!(
        doc_unit("Pitch (x, y) [mm] (image plane)\n\nDetails"),
        ("Pitch (x, y) (image plane)".to_string(), "mm".to_string())
    );
    assert_eq!(doc_unit("Count"), ("Count".to_string(), String::new()));
}

#[test]
fn flattened_params_and_config_roundtrip() {
    let ps = params_of::<Outer>();
    let find = |n: &str| ps.iter().find(|p| p.name == n).unwrap();
    assert_eq!(find("gain").unit, "dB");
    assert_eq!(find("gain").default, Some(Value::Num(1.5)));
    assert_eq!(find("seed").ty, ParamType::Num);
    assert_eq!(find("threshold").default, None);
    assert_eq!(find("pitch").ty, ParamType::Nums { len: Some(2) });
    assert_eq!(find("pitch").unit, "mm");
    assert!(find("pitch")
        .doc
        .contains("one value is used for both x and y"));

    let mut cfg = Config::new();
    cfg.insert("gain".into(), Value::Num(3.0));
    cfg.insert("seed".into(), Value::Num(-5.0));
    cfg.insert("pitch".into(), Value::Num(0.5));
    cfg.insert("threshold".into(), Value::Str("none".into()));
    cfg.insert("extra".into(), Value::Bool(true));

    let (o, rest) = take::<Outer>(&cfg).unwrap();
    assert_eq!(o.inner.gain, 3.0);
    assert_eq!(o.inner.seed, -5);
    assert_eq!(o.inner.threshold, None);
    assert_eq!(o.pitch, [0.5, 0.5]);
    assert_eq!(rest.get("extra"), Some(&Value::Bool(true)));

    assert!(from_config::<Outer>(&cfg)
        .unwrap_err()
        .to_string()
        .contains("extra"));
    let mut bad_seed = Config::new();
    bad_seed.insert("seed".into(), Value::Num(1.5));
    assert!(from_config::<Outer>(&bad_seed).is_err());

    let mut obj = Map::new();
    obj.insert("gain".into(), json!(4.0));
    obj.insert("extra".into(), json!(1));
    let sub: Outer = from_json_subset(&obj).unwrap();
    assert_eq!(sub.inner.gain, 4.0);
    assert!(from_json_object::<Outer>(&obj).is_err());
}

struct FlatAnalysis;

impl Analysis for FlatAnalysis {
    type Params = Outer;
    type Output = serde_json::Value;

    fn meta(&self) -> Meta {
        Meta {
            name: "flat-test",
            about: "test flattened analysis",
            help: "",
        }
    }

    fn run(&self, _cx: &Cx<'_>, p: &Outer) -> Result<serde_json::Value> {
        Ok(json!({ "gain": p.inner.gain, "enabled": p.enabled }))
    }
}

fn load_a0() -> System {
    let root = crate::common::root();
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap()
}

#[test]
fn flattened_analysis_params_and_unknown_field_rejected() {
    let mut reg = Analyses::default();
    reg.add(FlatAnalysis);
    let a = reg.get("flat-test").unwrap();
    let names: Vec<String> = a.params().into_iter().map(|p| p.name).collect();
    assert!(names.contains(&"gain".to_string()), "{names:?}");
    assert!(names.contains(&"pitch".to_string()), "{names:?}");

    let sys = load_a0();
    let cx = Cx::new(&sys);
    let out = a.run_json(&cx, &json!({ "gain": 2.5 })).unwrap();
    assert_eq!(out["gain"], json!(2.5));

    let err = a
        .run_json(&cx, &json!({ "bogus": 1 }))
        .unwrap_err()
        .to_string();
    assert!(err.contains("unknown field"), "{err}");
}

#[test]
fn partially_documented_enum_choices() {
    #[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    enum Kind {
        #[default]
        Alpha,
        /// Documented variant forces schemars oneOf with mixed enum + const
        Beta,
    }

    #[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
    #[serde(default)]
    struct Cfg {
        /// Select kind
        kind: Kind,
    }

    let ps = params_of::<Cfg>();
    assert_eq!(ps.len(), 1);
    assert_eq!(ps[0].name, "kind");
    assert_eq!(
        ps[0].ty,
        ParamType::Choice(vec!["alpha".into(), "beta".into()])
    );
    let mut cfg = Config::new();
    cfg.insert("kind".into(), Value::Str("beta".into()));
    assert_eq!(from_config::<Cfg>(&cfg).unwrap().kind, Kind::Beta);
}
