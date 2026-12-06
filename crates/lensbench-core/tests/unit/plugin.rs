//! `lensbench_core::plugin` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::coating::C64;
use lensbench_core::Result;
use std::sync::Arc;

use lensbench_core::plugin::*;

/// 入力 x を k 倍して和も返す、試験用のプラグイン
struct Scale;
struct ScaleInst(f64);

impl Plugin for Scale {
    fn name(&self) -> &str {
        "scale"
    }
    fn kind(&self) -> Kind {
        Kind::Analysis
    }
    fn prepare(&self, config: &Config) -> Result<Box<dyn Instance>> {
        let mut r = ConfigReader::new(config);
        let k = r.num("k", 1.0)?;
        r.finish()?;
        Ok(Box::new(ScaleInst(k)))
    }
}

impl Instance for ScaleInst {
    fn run(&self, _ctx: &Context<'_>, inputs: &Arrays) -> Result<Arrays> {
        let mut r = ArrayReader::new(inputs);
        let (s, x) = r.f64("x")?;
        r.finish()?;
        let y: Vec<f64> = x.iter().map(|v| v * self.0).collect();
        let sum = y.iter().sum();
        Ok(Arrays::from([
            ("y".into(), Array::f64(s.to_vec(), y)?),
            ("sum".into(), Array::scalar(sum)),
        ]))
    }
}

fn input(x: Vec<f64>) -> Arrays {
    Arrays::from([("x".into(), Array::f64(vec![x.len()], x).unwrap())])
}

#[test]
fn registry_and_run() {
    let mut reg = Registry::new();
    reg.register(Arc::new(Scale));
    assert_eq!(reg.list(), vec![("scale".to_string(), Kind::Analysis)]);
    let inst = reg
        .prepare("scale", &Config::from([("k".into(), Value::Num(2.0))]))
        .unwrap();
    let out = inst
        .run(&Context::default(), &input(vec![1.0, 2.5]))
        .unwrap();
    assert_eq!(out["y"].as_f64().unwrap(), &[2.0, 5.0]);
    assert_eq!(out["sum"].shape, Vec::<usize>::new());
    assert!(reg.get("none").is_err());
    assert!(reg.unregister("scale") && reg.list().is_empty());
}

#[test]
fn rejects_unknown_and_wrong_types() {
    let p = Scale;
    assert!(p
        .prepare(&Config::from([("kk".into(), Value::Num(2.0))]))
        .is_err());
    assert!(p
        .prepare(&Config::from([("k".into(), Value::Str("a".into()))]))
        .is_err());
    let inst = p.prepare(&Config::new()).unwrap();
    let mut a = input(vec![1.0]);
    a.insert("z".into(), Array::scalar(0.0));
    assert!(inst.run(&Context::default(), &a).is_err());
    let a = Arrays::from([(
        "x".into(),
        Array::c64(vec![1], vec![C64::new(1.0, 0.0)]).unwrap(),
    )]);
    assert!(inst.run(&Context::default(), &a).is_err());
    assert!(Array::f64(vec![2, 2], vec![0.0; 3]).is_err());
    assert!(Kind::parse("x").is_err() && Kind::parse("detector").unwrap() == Kind::Detector);
}

/// 出力の説明の文から型・形・単位を取り出す
#[test]
fn output_spec_from_doc() {
    let o = OutputSpec::from_doc("w", "OPD (n, n) [波]、外は NaN");
    assert_eq!(
        (
            o.dtype.as_str(),
            o.shape.as_str(),
            o.unit.as_str(),
            o.doc.as_str()
        ),
        ("float64", "(n, n)", "波", "OPD、外は NaN")
    );
    let o = OutputSpec::from_doc("c", "complex128 (4, n)（spectral）");
    assert_eq!(
        (o.dtype.as_str(), o.shape.as_str(), o.doc.as_str()),
        ("complex128", "(4, n)", "（spectral）")
    );
    let o = OutputSpec::from_doc("z4", "scalar mm");
    assert_eq!((o.shape.as_str(), o.doc.as_str()), ("()", "mm"));
    let o = OutputSpec::from_doc("index", "番号 (i, j) (n, 2)");
    assert_eq!(
        (o.shape.as_str(), o.doc.as_str()),
        ("(n, 2)", "番号 (i, j)")
    );
    let o = OutputSpec::from_doc("used", "復元に使ったか (n,) bool");
    assert_eq!((o.dtype.as_str(), o.shape.as_str()), ("bool", "(n,)"));
    let o = OutputSpec::from_doc("pilot", "(ax, ay, curv)");
    assert_eq!(o.shape, "(ax, ay, curv)");
}

/// 真偽は true・false か 0・1、整数の欄に NaN を書くと「省略」でなく誤り
#[test]
fn flags_and_counts() {
    let c = Config::from([
        ("a".into(), Value::Bool(true)),
        ("b".into(), Value::Num(0.0)),
        ("n".into(), Value::Num(f64::NAN)),
    ]);
    let mut r = ConfigReader::new(&c);
    assert!(r.flag("a", false).unwrap());
    assert!(!r.flag("b", true).unwrap());
    assert!(r.flag("z", true).unwrap());
    assert!(r.opt_count("n").is_err());
    assert!(r.opt_num("n").is_err());
    assert_eq!(r.opt_count("m").unwrap(), None);
    r.finish().unwrap();
}

#[test]
fn run_many_is_ordered_and_thread_independent() {
    let inst = Scale.prepare(&Config::new()).unwrap();
    let inputs: Vec<Arrays> = (0..40).map(|i| input(vec![i as f64; 3])).collect();
    let a = lensbench_core::with_threads(Some(1), || {
        run_many(inst.as_ref(), &Context::default(), &inputs)
    });
    let b = lensbench_core::with_threads(Some(4), || {
        run_many(inst.as_ref(), &Context::default(), &inputs)
    });
    assert_eq!(a, b);
    assert_eq!(a[7].as_ref().unwrap()["sum"].as_f64().unwrap(), &[21.0]);
}
