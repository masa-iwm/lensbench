//! 結果のカードの設定が指す面・パラメータ: 文書を変えても同じ物の結果を出す

use super::*;
use crate::combo::FigAct;
use crate::layout::AnaCfg;
use egui::{Key, Modifiers};
use lensbench_docedit::fig_edit::FigEdit;

const P5: &str = "examples/projects/P5_triplet_blocks.json";

fn add_card(d: &mut Drive, cmd: &str, args: &[(&str, &str)]) {
    let mut cfg = AnaCfg::new(cmd);
    for (k, v) in args {
        cfg.args.insert((*k).into(), (*v).into());
    }
    d.h.state_mut().c.msgs.push(Msg::Add(Kind::Analysis(cfg)));
    d.settle_rest();
}

/// 解析 cmd のカードの番号と設定
fn card<'a>(d: &'a Drive, cmd: &str) -> (u64, &'a AnaCfg) {
    let cards = &d.app().c.d.lay.areas.cards;
    let one = cards.iter().find_map(|p| match &p.kind {
        Kind::Analysis(a) if a.cmd == cmd => Some((p.id, a)),
        _ => None,
    });
    one.unwrap()
}

fn args(d: &Drive, cmd: &str) -> Vec<String> {
    card(d, cmd).1.args.values().cloned().collect()
}

/// 解析 cmd のカードの結果の key
fn result(d: &Drive, cmd: &str, key: &str) -> Value {
    let r = &d.app().c.d.results[&card(d, cmd).0];
    assert_eq!(r.error, None, "{cmd}");
    r.value.as_ref().unwrap()[key].clone()
}

/// 面の番号で書いたカードの設定（面のデータ・面の並び・汎用プロットの横軸と項）と、見るパラメータは、玉を並べ替えても同じ玉の
/// 面を指す。玉を消すと、別の面の結果を出さずに知らせる。元に戻すと元の面の結果に戻る
#[test]
fn flow_cards_stay_on_their_surfaces() {
    let mut d = Drive::quiet("card surfaces", open(P5));
    d.settle_rest();
    let first = d.ids()[0].clone();
    let sys = d.app().c.param_sys();
    let mine = |f: &Option<(String, usize)>| f.as_ref().is_some_and(|f| f.0 == first && f.1 == 1);
    let j = sys.faces.iter().position(mine).unwrap();
    let term = json!({"type": "surface", "surf": j, "q": "curv", "target": 0.0}).to_string();
    add_card(&mut d, "surface-data", &[("surf", &j.to_string())]);
    add_card(&mut d, "rays", &[("surface", &format!("{j}, {}", j - 1))]);
    let x = format!("{j}.t");
    let plot = [("term", term.as_str()), ("x", x.as_str()), ("x_steps", "3")];
    add_card(&mut d, "universal-plot", &plot);
    for p in [format!("{j}.r"), format!("{j}.t")] {
        d.h.state_mut().c.msgs.push(Msg::AddParam(p));
        d.settle_rest();
    }
    let (face, air) = (format!("{first}:1"), format!("{first}_air.t"));
    let fine = |d: &Drive, what: &str| {
        assert_eq!(args(d, "surface-data"), [face.as_str()], "{what}");
        assert_eq!(args(d, "rays"), [format!("{face}, {first}:0")], "{what}");
        let plot = args(d, "universal-plot");
        let term = format!("\"surf\":\"{face}\"");
        assert!(plot[0].contains(&term), "{what}: {plot:?}");
        assert_eq!(plot[1], air, "{what}");
        assert_eq!(d.app().c.d.ses.params[0], format!("{face}.r"), "{what}");
    };
    // 玉の後ろの面の屈折力（どこにあっても同じ玉の値）
    let at = |d: &Drive| result(d, "surface-data", "surf");
    let power = |d: &Drive| {
        let v = result(d, "surface-data", "situated");
        let all = v["surfaces"].as_array().unwrap();
        let one = all.iter().find(|s| s["surf"] == at(d)).unwrap();
        one["power"].as_f64().unwrap()
    };
    let radius = |d: &Drive| d.app().c.d.sys.param_vals[&format!("{face}.r")];
    fine(&d, "opened");
    let (p0, r0) = (power(&d), radius(&d));
    assert_eq!(at(&d), j);
    let c = &mut d.h.state_mut().c;
    let ops = lensbench_docedit::doc_edit::swap_ops(c.d.doc.truth_ref(), &first, 1)
        .unwrap()
        .unwrap();
    c.apply_doc_ops(&ops).unwrap();
    d.settle_rest();
    assert_ne!(at(&d), j);
    fine(&d, "moved");
    let (p, r) = (power(&d), radius(&d));
    assert!((p - p0).abs() < 1e-12 && (r - r0).abs() < 1e-12);
    // 汎用プロットは名前の無い空気も動かせる
    result(&d, "universal-plot", "values");
    // 消すと、別の面の結果にせずに知らせる
    let k = d.ids().iter().position(|x| *x == first).unwrap();
    let act = FigAct::Edit(FigEdit::Remove(k));
    d.h.state_mut().c.apply_fig(act);
    d.settle_rest();
    let lost = format!("{first}?:1");
    assert_eq!(args(&d, "surface-data"), [lost.as_str()]);
    let text = &d.app().c.d.status.text;
    let said = text.contains(&lost) && text.contains("Surface data");
    assert!(said, "{text}");
    let r = &d.app().c.d.results[&card(&d, "surface-data").0];
    let why = r.error.clone().unwrap();
    assert!(why.contains("no longer in the system"), "{why}");
    d.h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    d.settle_rest();
    fine(&d, "undone");
    assert!((power(&d) - p0).abs() < 1e-12);
}

/// 群を反転しても、カードの設定は同じ面・同じ間隔の結果を出す（項の目標の符号も合う）。元に戻すと書いたとおりに戻る
#[test]
fn flow_cards_follow_a_reversed_group() {
    let p6 = "examples/projects/P6_states_focus_group.json";
    let mut d = Drive::quiet("reversed cards", open(p6));
    d.settle_rest();
    add_card(&mut d, "surface-data", &[("surf", "L1:0")]);
    let term = |v: Value| v.to_string();
    let curv = term(json!({"type": "surface", "surf": "L1:0", "q": "curv", "target": 0.5}));
    let plot = [("term", curv.as_str()), ("x", "L1:0.t"), ("x_steps", "3")];
    add_card(&mut d, "universal-plot", &plot);
    let before = (args(&d, "surface-data"), args(&d, "universal-plot"));
    d.press_row("front");
    d.key(Key::R);
    d.settle_rest();
    assert_eq!(args(&d, "surface-data"), ["L1:1"]);
    let now = args(&d, "universal-plot");
    let read: Value = serde_json::from_str(&now[0]).unwrap();
    assert_eq!(
        (&read["surf"], &read["target"]),
        (&json!("L1:1"), &json!(-0.5))
    );
    assert_eq!(now[1], "L1:0.t");
    d.h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    d.settle_rest();
    let back = args(&d, "universal-plot");
    assert_eq!(args(&d, "surface-data"), before.0);
    let same = |s: &str| serde_json::from_str::<Value>(s).unwrap();
    assert_eq!(same(&back[0]), same(&before.1[0]));
}

/// 汎用プロットは、玉を並べ替えた直後も、並べ替える前の控えでも、同じ玉の面・空気を動かす。レポートの並びの面の番号も付いて行き、
/// 名前の無い空気を動かすプロットも載る
#[test]
fn flow_plots_and_reports_stay_on_their_surfaces() {
    let mut d = Drive::quiet("plot surfaces", open(P5));
    d.settle_rest();
    let first = d.ids()[0].clone();
    let term = json!({"type": "paraxial", "q": "efl", "target": 0.0}).to_string();
    let plot = [("term", term.as_str()), ("x", "2.c"), ("x_steps", "3")];
    add_card(&mut d, "universal-plot", &plot);
    let item = json!({"kind": "analysis", "name": "footprint", "params": {"surface": 2}});
    let set = json!({"report": {"items": [{"kind": "summary"}, item]}});
    d.h.state_mut().c.set_panels(&set);
    d.settle_rest();
    d.keep_as("start");
    d.settle_rest();
    let x = |v: &Value| v["x_now"].as_f64().unwrap();
    let c0 = x(&d.compared("universal-plot").0);
    let face = format!("{first}:1");
    for k in 0..3 {
        let c = &mut d.h.state_mut().c;
        let ops = lensbench_docedit::doc_edit::swap_ops(c.d.doc.truth_ref(), &first, 1)
            .unwrap()
            .unwrap();
        c.apply_doc_ops(&ops).unwrap();
        d.settle_rest();
        let (mine, kept) = d.compared("universal-plot");
        assert_eq!(result(&d, "universal-plot", "x_now"), mine["x_now"]);
        assert!((x(&mine) - c0).abs() < 1e-12, "move {k}: {}", x(&mine));
        assert!((x(&kept) - c0).abs() < 1e-12, "move {k}: {}", x(&kept));
        let l = d.app().c.d.p.report.as_ref().unwrap().to_value();
        assert_eq!(l["items"][1]["params"]["surface"], face.as_str(), "{l}");
    }
    let air = format!("{first}_air.t");
    let plot = [
        ("term", term.as_str()),
        ("x", air.as_str()),
        ("x_steps", "3"),
    ];
    add_card(&mut d, "universal-plot", &plot);
    let c = &mut d.h.state_mut().c;
    c.msgs
        .push(Msg::Board(crate::app::board_sets::BoardCmd::ToReport));
    d.settle_rest();
    let c = &mut d.h.state_mut().c;
    let file = std::env::temp_dir().join(format!("lb-card-report-{}.html", std::process::id()));
    let req = c.report_req(&file);
    assert!(req
        .layout
        .as_ref()
        .unwrap()
        .to_value()
        .to_string()
        .contains(&air));
    // 計算が読む一時ファイルのパスは書かない
    let work = c.d.loc.combo_path.clone().unwrap();
    let work = work.parent().unwrap().display().to_string();
    c.call(
        crate::worker::Tag::Report,
        crate::worker::Call::Report(Box::new(req)),
    );
    d.settle_rest();
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    assert!(!text.contains("no surface named"));
    assert!(!text.contains(&work), "{work}");
}

/// 系を指す引数は型から分かり、型で分からない物の表（[`lensbench_gui_model::run_set::card_refs::UNTYPED`]）は今の解析に合う
#[test]
fn surface_arguments_are_known() {
    use crate::app::card_names::args;
    use lensbench_gui_model::run_set::card_refs::{Arg, UNTYPED};
    for (cmd, key, kind) in UNTYPED {
        assert_eq!(args(cmd).get(key), Some(*kind), "{cmd} {key}");
    }
    for (cmd, key, kind) in [
        ("cardinal", "last", Arg::Face),
        ("coating-curve", "surface", Arg::Face),
        ("footprint", "surface", Arg::Face),
        ("ghost", "first", Arg::Face),
        ("pop", "surf", Arg::Face),
        ("pop", "to", Arg::Face),
        ("pop-beam", "start", Arg::Face),
        ("rays", "surface", Arg::Faces),
        ("surface-data", "surf", Arg::Face),
    ] {
        assert_eq!(args(cmd).get(key), Some(kind), "{cmd} {key}");
    }
    // 説明が面を言う字の引数は、型が面でなければここに理由を書く
    let mut left = Vec::new();
    let all = lensbench_gui_base::analyses::ANALYSES.iter().map(|a| a.0);
    for cmd in all.chain(["ghost"]) {
        for s in crate::argform::analysis_specs(cmd).iter() {
            // ほかの型は長さ・旗など（面 1 からの距離、面の上の写し方）
            let word = matches!(s.ty.as_str(), "str" | "count" | "int");
            let says = word && (s.name.contains("surf") || s.doc.contains("urface ("));
            if says && args(cmd).get(&s.name).is_none() {
                left.push(format!("{cmd} {} {}", s.name, s.ty));
            }
        }
    }
    assert_eq!(left, Vec::<String>::new());
}

/// 視野の表の行を消すと、最適化の項・カードの引数・カードに留めた視野の番号が、同じ視野に付いて行く。指していた行を消すと、
/// 別の視野の結果を出さずに知らせ、元に戻すと元の番号に戻る
#[test]
fn flow_field_numbers_stay_on_their_rows() {
    let mut d = Drive::quiet("field rows", open(P5));
    d.settle_rest();
    let term = json!({"type": "ray", "field": 3, "wave": 2, "surf": 3, "q": "y", "target": 0.0});
    let set = json!({"optimize": {"vars": ["2.t"], "terms": [term]}});
    d.h.state_mut().c.set_panels(&set);
    let mut cfg = AnaCfg::new("spot");
    cfg.pin = Some(lensbench_docedit::conditions::Conds {
        field: 3,
        wave: 0,
        image: None,
    });
    d.h.state_mut().c.msgs.push(Msg::Add(Kind::Analysis(cfg)));
    add_card(&mut d, "rays", &[("fields", "3")]);
    let now = |d: &Drive| {
        let terms = &d.app().c.panels_value()["optimize"]["terms"];
        let pin = card(d, "spot").1.pin.as_ref().unwrap().field;
        (terms[0]["field"].clone(), args(d, "rays")[0].clone(), pin)
    };
    let points = |d: &Drive| d.app().c.d.doc.truth_ref().fields.points.len();
    let cut = |d: &mut Drive, row: usize| {
        d.press(&format!("Row {row} y [°]"));
        d.h.key_press_modifiers(Modifiers::SHIFT, Key::Space);
        d.settle();
        d.h.key_press(Key::Delete);
        d.settle_rest();
    };
    let was = (json!(3), "3".to_string(), 3);
    assert_eq!(now(&d), was);
    cut(&mut d, 2);
    assert_eq!(points(&d), 3);
    assert_eq!(now(&d), (json!(2), "2".into(), 2));
    cut(&mut d, 2);
    assert_eq!(points(&d), 2);
    assert_eq!(now(&d), (json!("2?"), "2?".into(), 0));
    // カードも、印の付いたまま保存できる
    let kept = crate::app::board_doc::card_of(card(&d, "rays").1, None).unwrap();
    assert_eq!(kept.analysis.params["fields"], json!(["2?"]));
    let text = &d.app().c.d.status.text;
    assert!(text.contains("Field 2?"), "{text}");
    let r = &d.app().c.d.results[&card(&d, "rays").0];
    let why = r.error.clone().unwrap();
    assert!(why.contains("no longer in the system: Field 2?"), "{why}");
    for _ in 0..2 {
        d.h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        d.settle_rest();
    }
    assert_eq!(points(&d), 4);
    let (term, arg, _) = now(&d);
    assert_eq!((term, arg), (was.0, was.1));
}
