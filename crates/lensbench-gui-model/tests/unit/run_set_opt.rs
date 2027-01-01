//! 最適化の設定と JSON の行き来

use lensbench_gui_base::i18n::tr;
use lensbench_gui_model::run_set::opt::*;
use serde_json::{json, Value};

/// 設定の欄に書く（GUI で打つのと同じ文字）
fn put(p: &mut OptSet, kv: &[(&str, &str)]) {
    for (k, v) in kv {
        p.set.insert(k.to_string(), v.to_string());
    }
}

/// 欄の無い鍵の値は、表を通して保存しても読んだ形のまま（数に見える文字列も文字列のまま）
#[test]
fn columnless_keys_keep_their_json_type() {
    let v = json!([{"type": "paraxial", "q": "efl", "min": 1.0,
        "note": "3", "flag": true, "n": 3, "list": [1, 2], "text": "abc", "quoted": "\"x\""}]);
    let rows = term_rows(&v).unwrap();
    let back = term_json(&rows[0]).unwrap();
    for k in ["note", "flag", "n", "list", "text", "quoted"] {
        assert_eq!(back[k], v[0][k], "{k}");
    }
}

/// DLS の設定（QR・勾配・境界・止まった光線）は既定と違うときだけ保存し、読み戻せる
#[test]
fn dls_settings_round_trip() {
    let mut p = OptSet::new();
    let v = p.params().unwrap();
    for k in ["qr", "gtol", "active_set", "stopped_as_vignetted"] {
        assert!(v.get(k).is_none(), "{k}");
    }
    put(
        &mut p,
        &[
            ("qr", "true"),
            ("active_set", "true"),
            ("stopped_as_vignetted", "true"),
            ("gtol", "1e-6"),
        ],
    );
    let v = p.params().unwrap();
    let d: lensbench_design::dls_spec::OptimizeParams = serde_json::from_value(v.clone()).unwrap();
    assert!(d.qr && d.active_set && d.stopped_as_vignetted);
    assert_eq!(d.gtol, 1e-6);
    let mut q = OptSet::new();
    q.set_params(&v).unwrap();
    for k in ["qr", "active_set", "stopped_as_vignetted"] {
        assert_eq!(q.val(k), json!(true), "{k}");
    }
    assert_eq!(q.val("gtol"), json!(1e-6));
    assert_eq!(q.params().unwrap(), v);
}

/// 範囲の境界だけの項（semi・each の thickness）も欄から min・max を書ける
#[test]
fn bound_fields() {
    let mut t = TermRow::new("semi");
    t.set("max", "5");
    assert_eq!(
        term_json(&t).unwrap(),
        json!({"type": "semi", "surf": 1, "max": 5.0})
    );
    let mut t = TermRow::new("thickness");
    t.set("each", "air");
    t.set("min", "0.5");
    assert_eq!(
        term_json(&t).unwrap(),
        json!({"type": "thickness", "surf": 1, "each": "air", "min": 0.5})
    );
}

/// アフォーカルのスポットは角度の単位のままで、1000 倍しない。状態で単位が違えば単位なし
#[test]
fn an_afocal_spot_keeps_its_angle_unit() {
    let p = OptSet::default();
    for u in ["urad", "mrad", "rad", "arcsec", "arcmin", "deg"] {
        assert_eq!(merit_unit(&p, u), (1.0, u));
        assert_eq!(image_unit("spot", u), (1.0, u));
        assert_eq!(image_unit("wavefront", u), (1.0, tr("waves")));
    }
    assert_eq!(merit_unit(&p, ""), (1.0, ""));
}

/// 評価関数の単位は項が同じ単位のときだけ（スポットは µm、波面は波、混ざると無し）
#[test]
fn gux20_merit_unit() {
    let mut p = OptSet::default();
    assert_eq!(merit_unit(&p, "mm"), (1000.0, "µm"));
    p.terms.push(TermRow::new("centroid"));
    assert_eq!(merit_unit(&p, "mm").1, "µm");
    p.terms.push(TermRow::new("wavefront"));
    assert_eq!(merit_unit(&p, "mm").1, "");
    put(&mut p, &[("merit", "none")]);
    p.terms.retain(|t| t.ty == "wavefront");
    assert_eq!(merit_unit(&p, "mm").1, tr("waves"));
    p.terms.clear();
    assert_eq!(merit_unit(&p, "mm").1, "");
}

#[test]
fn params_round_trip() {
    let mut p = OptSet::new();
    p.vars.push(VarRow {
        name: "7.t".into(),
        lo: "0.5".into(),
        hi: "".into(),
        configs: "1, 2".into(),
    });
    let mut t = TermRow::new("ray");
    t.set("field", "0, 0.5");
    t.weight = "2".into();
    p.terms.push(t);
    let mut q = TermRow::new("paraxial");
    q.set("target", "50");
    p.terms.push(q);
    let mut z = TermRow::new("zplm");
    z.set("macro", "lbEval");
    z.set("data", "3");
    z.set("macro_dirs", "C:\\a, b; /c");
    p.terms.push(z);
    let mut z = TermRow::new("zplm");
    z.set("macro", "7");
    p.terms.push(z);
    let mut g = TermRow::new("plugin");
    g.set("args", r#"{"f": 60, "passes": 1}"#);
    g.set("target", "0.001");
    p.terms.push(g);
    put(&mut p, &[("configs", "1, 2"), ("merit", "none")]);
    let v = p.params().unwrap();
    assert_eq!(
        v["vars"][0],
        json!({"name": "7.t", "lo": 0.5, "configs": [1, 2]})
    );
    assert_eq!(
        v["terms"][0],
        json!({"type": "ray", "field": [0.0, 0.5], "py": 1.0, "q": "y", "target": 0.0, "weight": 2.0})
    );
    assert_eq!(
        v["terms"][1],
        json!({"type": "paraxial", "q": "efl", "target": 50.0})
    );
    assert_eq!(
        v["terms"][2],
        json!({"type": "zplm", "macro": "lbEval", "data": 3, "macro_dirs": ["C:\\a, b", "/c"]})
    );
    assert_eq!(
        v["terms"][3],
        json!({"type": "zplm", "macro": 7, "data": 0})
    );
    assert_eq!(v["configs"], json!([1, 2]));
    // 項の JSON は CLI と同じ読み方で読める
    let mut back = OptSet::new();
    back.set_params(&v).unwrap();
    assert_eq!(back.params().unwrap(), v);
    // 間違い
    let mut bad = OptSet::new();
    let mut t = TermRow::new("paraxial");
    t.set("target", "abc");
    bad.terms.push(t);
    assert!(bad.params().is_err());
    let mut bad = OptSet::new();
    let mut t = TermRow::new("plugin");
    t.set("args", "[1, 2]");
    bad.terms.push(t);
    assert!(bad.params().is_err());
}

#[test]
fn combo_edits() {
    assert_eq!(combo_edit(&[], "7.t", 2.0).unwrap(), (7, "t", json!(2.0)));
    assert_eq!(combo_edit(&[], "3.c", 0.02).unwrap(), (3, "r", json!(50.0)));
    assert_eq!(combo_edit(&[], "3.c", 0.0).unwrap(), (3, "r", json!(0.0)));
    assert!(combo_edit(&[], "lens1.tx", 1.0).is_err());
    assert!(combo_edit(&[], "3.dx", 1.0).is_err());
    // 傾けた玉の後ろの面: 変数の値は後ろの間隔、行の厚さは戻りの分も入る
    let rows = [lensbench_gui_model::lens_data::Row {
        t: 20.015,
        t_return: 0.015,
        ..Default::default()
    }];
    let near = |v: f64, w: f64| assert!((v - w).abs() < 1e-12, "{v} {w}");
    near(sheets::var_value(&rows, "0.t").unwrap(), 20.0);
    near(
        combo_edit(&rows, "0.t", 18.0).unwrap().2.as_f64().unwrap(),
        18.015,
    );
}

/// 面の値にならない値が混ざれば要素の値は計算の口に任せ、物体面・像面の値だけは面の値として書く
#[test]
fn object_and_image_values_stay_surface_values() {
    use lensbench_gui_model::run_set::opt::combo_edits;
    let rows: Vec<_> = (0..4)
        .map(|_| lensbench_gui_model::lens_data::Row::default())
        .collect();
    let v = |l: &[(&str, f64)]| -> Vec<(String, f64)> {
        l.iter().map(|(n, x)| (n.to_string(), *x)).collect()
    };
    let (edits, rest) = combo_edits(&rows, &v(&[("0.t", 480.0), ("1.r", 50.0)]));
    assert_eq!(edits, [(0, "t", json!(480.0)), (1, "r", json!(50.0))]);
    assert!(rest.is_empty());
    let all = v(&[("0.t", 480.0), ("1.r", 50.0), ("1.a4", 1e-6), ("3.c", 0.02)]);
    let (edits, rest) = combo_edits(&rows, &all);
    assert_eq!(edits, [(0, "t", json!(480.0)), (3, "r", json!(50.0))]);
    assert_eq!(rest, v(&[("1.r", 50.0), ("1.a4", 1e-6)]));
}

/// 大域の探索（始点が 2 以上のときだけ）とガラスの置き換えの設定を保存し、読み戻せる。設定の型として読める
#[test]
fn search_settings_round_trip() {
    let mut p = OptSet::new();
    let v = p.params().unwrap();
    for k in ["starts", "seed", "keep", "spread", "hammer", "glass"] {
        assert!(v.get(k).is_none(), "{k}");
    }
    // Hammer だけ: 種・解の数は書き、始点は書かない。既定の欄は省く
    let mut h = OptSet::new();
    put(
        &mut h,
        &[
            ("hammer", "true"),
            ("hammer.rounds", "0"),
            ("hammer.seconds", "30"),
        ],
    );
    let v = h.params().unwrap();
    assert!(v.get("starts").is_none());
    assert_eq!(v["hammer"], json!({"rounds": 0, "seconds": 30.0}));
    let d: lensbench_design::dls_spec::OptimizeParams = serde_json::from_value(v.clone()).unwrap();
    let dh = d.hammer.unwrap();
    assert_eq!((dh.rounds, dh.seconds, dh.batch), (0, 30.0, 16));
    let mut q = OptSet::new();
    q.set_params(&v).unwrap();
    assert!(q.on("hammer"));
    assert_eq!(q.params().unwrap(), v);
    // 項目がみな既定でも、入れた組は書く
    let mut h = OptSet::new();
    put(&mut h, &[("hammer", "true")]);
    assert_eq!(h.params().unwrap()["hammer"], json!({}));
    // 切った組の項目は書かない
    put(&mut h, &[("hammer", ""), ("hammer.rounds", "3")]);
    assert!(h.params().unwrap().get("hammer").is_none());
    put(
        &mut p,
        &[
            ("starts", "12"),
            ("seed", "7"),
            ("keep", "3"),
            ("glass", "true"),
        ],
    );
    // 面が無ければ誤り
    assert!(p.params().is_err());
    put(
        &mut p,
        &[
            ("glass.surfaces", "1, 3,6"),
            ("glass.catalogs", "SCHOTT, OHARA"),
            ("glass.candidates", "5"),
        ],
    );
    let v = p.params().unwrap();
    let d: lensbench_design::dls_spec::OptimizeParams = serde_json::from_value(v.clone()).unwrap();
    assert_eq!((d.starts, d.seed, d.keep), (12, 7, 3));
    let g = d.glass.unwrap();
    assert_eq!(json!(g.surfaces), json!([1, 3, 6]));
    assert_eq!(g.catalogs, vec!["SCHOTT", "OHARA"]);
    assert_eq!((g.candidates, g.passes), (5, 2));
    let mut q = OptSet::new();
    q.set_params(&v).unwrap();
    assert_eq!(
        q.set.get("glass.surfaces").map(String::as_str),
        Some("1, 3, 6")
    );
    assert_eq!(q.params().unwrap(), v);
    // 数でない・下限より小さい値は誤り
    put(&mut p, &[("glass.candidates", "0")]);
    assert!(p.params().is_err());
    put(&mut p, &[("glass.candidates", "x")]);
    assert!(p.params().is_err());
}

/// ガラスの置き換えの候補の絞り込みと近さの刻みを保存し、読み戻せる。数でない上限は誤り
#[test]
fn glass_filter_settings_round_trip() {
    let mut p = OptSet::new();
    put(&mut p, &[("glass", "true"), ("glass.surfaces", "3")]);
    let v = p.params().unwrap();
    for k in [
        "max_cost",
        "max_cr",
        "status",
        "exclude",
        "nd_step",
        "dpgf_step",
    ] {
        assert!(v["glass"].get(k).is_none(), "{k}");
    }
    put(
        &mut p,
        &[
            ("glass.max_cost", "2.5"),
            ("glass.max_cr", "2"),
            ("glass.max_pr", "3"),
            ("glass.status", "standard, preferred"),
            ("glass.exclude", "N-LASF9, F2@OHARA"),
            ("glass.nd_step", "0.02"),
            ("glass.dpgf_step", "0.005"),
        ],
    );
    let v = p.params().unwrap();
    let d: lensbench_design::dls_spec::OptimizeParams = serde_json::from_value(v.clone()).unwrap();
    let g = d.glass.unwrap();
    assert_eq!(
        (g.max_cost, g.max_cr, g.max_fr, g.max_pr),
        (Some(2.5), Some(2.0), None, Some(3.0))
    );
    assert_eq!(g.status, vec!["standard", "preferred"]);
    assert_eq!(g.exclude, vec!["N-LASF9", "F2@OHARA"]);
    assert_eq!(
        (g.nd_step, g.vd_step, g.dpgf_step),
        (0.02, 1.0, Some(0.005))
    );
    let mut q = OptSet::new();
    q.set_params(&v).unwrap();
    assert_eq!(q.params().unwrap(), v);
    put(&mut p, &[("glass.max_cost", "x")]);
    assert!(p.params().is_err());
    // 知らない状態・0 以下の刻みは誤り
    put(&mut p, &[("glass.max_cost", ""), ("glass.status", "gold")]);
    assert!(p.params().is_err());
    put(&mut p, &[("glass.status", ""), ("glass.nd_step", "0")]);
    assert!(p.params().is_err());
}

/// 保存した設定の読み込み: 状態の名前は大文字小文字を問わず選択肢の綴りに。読めない値は欄に残して走らせる前に止める。
/// 切った組の誤った値は止めない。構成の名前は空白を含んでよい（カンマだけで区切る）
#[test]
fn loading_keeps_bad_values_and_skips_off_sections() {
    let mut q = OptSet::new();
    q.set_params(&json!({"glass": {"surfaces": [3], "status": ["Standard"]}, "iters": 0}))
        .unwrap();
    assert_eq!(
        q.set.get("glass.status").map(String::as_str),
        Some("standard")
    );
    assert_eq!(q.set.get("iters").map(String::as_str), Some("0"));
    assert!(q.params().is_err());
    let mut p = OptSet::new();
    put(&mut p, &[("glass.max_cost", "x"), ("spread", "0")]);
    assert!(p.params().is_err());
    put(&mut p, &[("spread", "")]);
    assert!(p.params().is_ok());
    put(&mut p, &[("configs", "Zoom 1, 2")]);
    assert_eq!(p.params().unwrap()["configs"], json!(["Zoom 1", 2]));
}

/// 欄の型・既定・下限は設定の型のスキーマから（GUI に既定値を書かない）
#[test]
fn fields_from_schema() {
    // 欄の名前はどれもスキーマにある（無ければ specs が panic する）
    use lensbench_gui_model::run_set::{swap, tol};
    assert_eq!(swap::DESC.specs().len(), swap::FIELDS.len());
    assert_eq!(tol::DESC.specs().len(), tol::FIELDS.len());
    let s = DESC.specs();
    let f = |n: &str| {
        s.iter()
            .find(|x| x.name == n)
            .unwrap_or_else(|| panic!("{n}"))
    };
    let d = lensbench_design::dls_spec::OptimizeParams::default();
    assert_eq!(
        (f("iters").ty.as_str(), f("iters").default.clone()),
        ("count", json!(d.iters))
    );
    assert_eq!(f("jac").ty, "choice");
    assert_eq!(f("jac").choices, ["auto", "fd", "forward"]);
    assert_eq!(f("merit").choices.len(), f("merit").choice_labels.len());
    assert_eq!(
        f("reference").choices.len(),
        f("reference").choice_labels.len()
    );
    assert_eq!(f("hammer").ty, "flag");
    assert_eq!(f("hammer").default, json!(false));
    let h = lensbench_design::dls_spec::HammerParams::default();
    assert_eq!(f("hammer.batch").default, json!(h.batch));
    assert_eq!(f("hammer.batch").min, Some(1.0));
    assert_eq!(f("best_asphere.terms").max, Some(7.0));
    assert_eq!(f("glass.surfaces").ty, "keys");
    assert_eq!(f("glass.catalogs").ty, "str");
    assert!(f("glass.catalogs").repeat);
    assert_eq!(f("glass.dpgf_step").ty, "num");
    assert!(f("glass.nd_step").min_excl);
    // 説明は訳の鍵のまま持つ（描くときに今の言語へ訳す）
    assert_eq!(
        f("qr").tip,
        FIELDS.iter().find(|x| x.name == "qr").map(|x| x.tip)
    );
    assert!(f("qr").doc.is_empty());
    // 欄の名前はみな別
    let mut names: Vec<&str> = s.iter().map(|x| x.name.as_str()).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), s.len());
}

#[test]
fn term_keys_survive_round_trip() {
    // 欄のある鍵と、欄の無い鍵（将来の鍵）が、表を通して読み書きしても元の JSON に戻る
    let terms = json!([
        {"type": "thickness", "surf": 2, "edge": true, "axis": "-x", "clear": true, "min": 1.0},
        {"type": "distortion", "wave": 2, "reference": 1, "field": 3, "abcd": [99.0, 0.0, 0.0, 99.0], "component": "y", "target": 0.0, "weight": 1.0},
        {"type": "distortion", "wave": 2, "reference": 2, "coef": "d", "target": 98.0},
        {"type": "distortion", "projection": "theta", "target": 0.0},
        {"type": "distortion", "projection": {"poly": [-0.05]}, "target": 0.0},
        {"type": "distortion", "projection": {"table": {"theta_deg": [0.0, 20.0], "ratio": [0.0, 0.35]}}, "target": 0.0},
        {"type": "coupling", "wave": 1, "na_source": 0.1, "na_receiver": 0.12, "na_max": 0.3, "clip_stop": true, "target": 1.0},
        {"type": "zplm", "macro": 7, "data": 0, "default_dirs": false},
        {"type": "paraxial", "q": "efl", "target": 50.0, "x_int": 3, "x_flag": true, "x_list": [1, 2], "x_obj": {"a": 1}, "x_text": "abc"}
    ]);
    let rows = term_rows(&terms).unwrap();
    for r in &rows[..8] {
        for (k, _) in &r.vals {
            assert!(keys(&r.ty).iter().any(|(a, _)| a == k), "{} {k}", r.ty);
        }
    }
    assert_eq!(Value::Array(terms_json(&rows).unwrap()), terms);
}

/// 並べる状態の欄を書き換えると、変数・項の状態の番号が同じ名前の状態に付いて行く
#[test]
fn state_numbers_follow_the_listed_states() {
    let all: Vec<String> = ["wide", "mid", "tele"].map(String::from).into();
    let mut p = OptSet::new();
    p.vars.push(VarRow {
        name: "G2.shift".into(),
        configs: "1, 3".into(),
        ..Default::default()
    });
    p.terms = vec![TermRow::new("spot"), TermRow::new("spot")];
    p.terms[1].config = "2".into();
    p.terms.push(TermRow::new("spread"));
    p.terms[2].set("term", r#"{"config":3,"type":"spot"}"#);
    // 1 字ずつ打っても、打ち終わりの並びだけで決まる
    let put = |p: &mut OptSet, text: &str| {
        let was = p.states().to_string();
        p.set.insert("configs".into(), text.into());
        p.follow_states(&was, &all);
    };
    let seen = |p: &OptSet| {
        let t = |k: usize| p.terms[k].config.clone();
        (
            p.vars[0].configs.clone(),
            t(0),
            t(1),
            p.terms[2].get("term").to_string(),
        )
    };
    p.set.insert("configs".into(), "all".into());
    let first = seen(&p);
    let typed = |p: &mut OptSet, text: &str| {
        put(p, "");
        for n in 1..=text.len() {
            put(p, &text[..n]);
        }
    };
    typed(&mut p, "tele, wide, mid");
    let term = |n: &str| format!(r#"{{"config":{n},"type":"spot"}}"#);
    assert_eq!(seen(&p), ("2, 1".into(), "2".into(), "3".into(), term("1")));
    // 外した状態を指す番号には印を付け、戻すと外れる
    typed(&mut p, "wide, tele");
    assert_eq!(seen(&p), ("1, 2".into(), "".into(), "2?".into(), term("2")));
    // 印の付いた番号のまま送るので、回すと断られる
    assert_eq!(p.params().unwrap()["terms"][1]["config"], "2?");
    typed(&mut p, "all");
    assert_eq!(seen(&p), first);
    // 途中で番号を書き直したら、そこからの並びで付いて行く
    typed(&mut p, "tele, wide");
    p.vars[0].configs = "1".into();
    typed(&mut p, "wide, tele");
    assert_eq!(p.vars[0].configs, "2");
}

/// 空の欄から打ち始めた並びにも付いて行き、1 つだけの状態を別の 1 つに替えたときは番号を保つ
#[test]
fn state_numbers_follow_a_list_typed_from_empty() {
    let all: Vec<String> = ["wide", "mid", "tele", "tele2"].map(String::from).into();
    let new = |n: &str| {
        let mut p = OptSet::new();
        p.terms = vec![TermRow::new("spot"), TermRow::new("spot")];
        p.terms[1].config = n.into();
        p
    };
    let put = |p: &mut OptSet, text: &str| {
        let was = p.states().to_string();
        p.set.insert("configs".into(), text.into());
        p.follow_states(&was, &all);
    };
    // 今の欄を後ろから 1 字ずつ、残す字数まで消して、続きを打つ
    let edit = |p: &mut OptSet, keep: usize, more: &str| {
        let now = p.states().to_string();
        for n in (keep..now.len()).rev() {
            put(p, &now[..n]);
        }
        let now = now[..keep].to_string();
        for n in 1..=more.len() {
            put(p, &format!("{now}{}", &more[..n]));
        }
    };
    let seen = |p: &OptSet| [0, 1].map(|k| p.terms[k].config.clone());
    let mut p = new("2");
    edit(&mut p, 0, "wide, tele");
    assert_eq!(seen(&p), ["", "2"]);
    edit(&mut p, 0, "tele, wide");
    assert_eq!(seen(&p), ["2", "1"]);
    // 打ち間違えて直しても、名前の頭がほかの状態の名前と同じ（tele と tele2）でも
    let mut p = new("2");
    edit(&mut p, 0, "wode");
    edit(&mut p, 1, "ide, tek");
    edit(&mut p, 8, "le2");
    assert_eq!(
        (p.states(), seen(&p)),
        ("wide, tele2", ["", "2"].map(String::from))
    );
    edit(&mut p, 0, "tele2, wide");
    assert_eq!(seen(&p), ["2", "1"]);
    // 1 つだけの状態を替える。後から足した状態は、替えた後の状態の隣に付く
    let mut p = new("1");
    for s in ["tele", "wide", "mid"] {
        edit(&mut p, 0, s);
        assert_eq!(seen(&p), ["", "1"], "{s}");
    }
    edit(&mut p, 3, ", wide");
    assert_eq!(seen(&p), ["", "1"]);
    edit(&mut p, 0, "wide, mid");
    assert_eq!(seen(&p), ["2", "2"]);
    // 2 つから外した状態を指していれば、印を付ける
    let mut p = new("2");
    put(&mut p, "wide, tele");
    edit(&mut p, 4, "");
    assert_eq!(seen(&p), ["", "2?"]);
}

/// 変数の欄の字はコンマで分けるが、今の系にある名前は、コンマが入っていても分けない
#[test]
fn typed_names_keep_the_commas_of_element_names() {
    let known = ["レンズ1、2:0.r", "L1, 右:0.r", "L1, 右.tx"];
    let of = |t: &str| typed_vars(t, |n| known.contains(&n));
    assert_eq!(of(" L1, 右:0.r "), ["L1, 右:0.r"]);
    assert_eq!(
        of("3.t, レンズ1、2:0.r、L1, 右.tx，4.t"),
        ["3.t", "レンズ1、2:0.r", "L1, 右.tx", "4.t"]
    );
    // 無い名前は、例のとおりに分ける
    assert_eq!(of("3.t,, 4.t、"), ["3.t", "4.t"]);
    assert!(of(" , ").is_empty());
}
