//! 実行の設定の元に戻すの段の試験

use lensbench_gui_model::run_set::names::Sys;
use lensbench_gui_model::run_set::refs::Refs;
use lensbench_gui_model::run_set::sets::{SetMuts, SetsRef};
use lensbench_gui_model::run_set::{opt::OptSet, swap::SwapSet, thermal::ThermalSet, tol::TolSet};
use lensbench_gui_model::undo::sets::SetHist;
use lensbench_project::{FocusSaved, ZoomSaved, ZoomVarRow};
use serde_json::json;

/// 画面の設定の代わり
#[derive(Default)]
struct Panels {
    opt: OptSet,
    swap: SwapSet,
    zoom: ZoomSaved,
    focus: FocusSaved,
    tol: TolSet,
    thermal: ThermalSet,
}

impl Panels {
    fn refs(&self) -> SetsRef<'_> {
        SetsRef {
            opt: &self.opt,
            swap: &self.swap,
            zoom: &self.zoom,
            focus: &self.focus,
            tol: &self.tol,
            thermal: &self.thermal,
        }
    }

    fn muts(&mut self) -> SetMuts<'_> {
        SetMuts {
            opt: &mut self.opt,
            swap: &mut self.swap,
            zoom: &mut self.zoom,
            focus: &mut self.focus,
            tol: &mut self.tol,
            thermal: &mut self.thermal,
        }
    }
}

/// 区切ったところで 1 段になり、前後の設定に戻る・進む。続けて変えたらやり直す段は無くなる
#[test]
fn settings_step_back_and_forward() {
    let mut p = Panels::default();
    let mut h = SetHist::default();
    h.track(p.refs(), false, None);
    assert_eq!(h.list(true).count(), 0);
    let id = 1;
    p.tol.set.insert("trials".into(), "3".into());
    h.track(p.refs(), true, Some(id));
    p.zoom.steps = 7;
    h.track(p.refs(), true, Some(id));
    // 欄を離れるまでは積まない（最初の画面は欄に入ったところで区切る）
    let n = h.list(true).count();
    h.track(p.refs(), false, None);
    assert_eq!(h.list(true).count(), n + 1);
    while h.list(true).count() > 0 {
        h.step(p.muts(), true);
    }
    let mut first = SetHist::default();
    first.settle(Panels::default().refs());
    assert!(!first.changed(p.refs()));
    while h.list(false).count() > 0 {
        h.step(p.muts(), false);
    }
    assert_eq!(p.zoom.steps, 7);
    h.step(p.muts(), true);
    p.zoom.steps = 9;
    h.commit(p.refs());
    assert_eq!(h.list(false).count(), 0);
}

/// 別の窓から続けて届いた変更は 1 段
#[test]
fn changes_from_a_window_join() {
    let mut p = Panels::default();
    let mut h = SetHist::default();
    h.settle(p.refs());
    for n in 1..5 {
        p.zoom.steps = n;
        h.remote = true;
        h.commit(p.refs());
    }
    assert_eq!(h.list(true).count(), 1);
    h.step(p.muts(), true);
    assert_eq!(p.zoom.steps, Panels::default().zoom.steps);
    // この窓で変えた分は別の段
    p.zoom.steps = 8;
    h.commit(p.refs());
    p.zoom.steps = 9;
    h.commit(p.refs());
    assert_eq!(h.list(true).count(), 2);
}

/// 名前を直しただけの変更は段にならず、前後の段の中身も直る（段に残ると、文書の段と一緒に動かしたとき別の面を指す）
#[test]
fn renamed_variables_reach_the_steps() {
    let sys = |ids: [&str; 2]| Sys {
        faces: ids.map(|id| Some((id.to_owned(), 0))).to_vec(),
        airs: vec![None; 2],
        ..Sys::default()
    };
    let name = |p: &Panels| p.opt.vars[0].name.clone();
    let mut p = Panels::default();
    let mut h = SetHist::default();
    h.settle(p.refs());
    p.opt
        .set_params(&json!({"vars": ["0.c"], "iters": 5}))
        .unwrap();
    p.zoom.vars.push(ZoomVarRow {
        name: "1.c".into(),
        ..Default::default()
    });
    h.commit(p.refs());
    p.opt.set.insert("iters".into(), "9".into());
    h.commit(p.refs());
    h.step(p.muts(), true);
    assert!(p.muts().to_blocks(&sys(["B", "A"])));
    h.renamed(p.refs());
    assert_eq!((h.list(true).count(), h.list(false).count()), (1, 1));
    // 並びが変わった後に戻して、やり直す
    h.step(p.muts(), true);
    h.step(p.muts(), false);
    assert!(!p.muts().to_blocks(&sys(["A", "B"])));
    assert_eq!((name(&p), &*p.zoom.vars[0].name), ("B:0.c".into(), "A:0.c"));
    h.step(p.muts(), false);
    p.muts().to_blocks(&sys(["B", "A"]));
    h.renamed(p.refs());
    h.step(p.muts(), true);
    assert_eq!(name(&p), "B:0.c");
}

/// 段には、何をどの値からどの値へ変えたかが出る（内部の名前は出さない）
#[test]
fn a_settings_step_says_what_changed() {
    use lensbench_gui_model::run_set::swap::{SlotRow, VarRow};
    let mut p = Panels::default();
    let mut h = SetHist::default();
    h.track(p.refs(), false, None);
    let mut step = |p: &Panels| {
        h.commit(p.refs());
        let s = h.list(true).next().unwrap();
        (s.title.clone(), s.details.clone())
    };
    p.swap.set.insert("rings".into(), "7".into());
    let (t, d) = step(&p);
    assert!(
        t.starts_with("Settings: Lens swap: Rings: ") && t.ends_with(" → 7"),
        "{t}"
    );
    assert_eq!(d.len(), 1);
    p.swap.set.insert("hammer".into(), "true".into());
    p.swap.set.insert("hammer.rounds".into(), "9".into());
    let (t, d) = step(&p);
    assert!(t.ends_with(" and 1 more") && d.len() == 2, "{t} {d:?}");
    p.swap.slots = vec![SlotRow {
        block: "L1".into(),
        ..Default::default()
    }];
    assert_eq!(step(&p).0, "Settings: Lens swap: Lenses to swap: added L1");
    p.swap.slots[0].efl = ["10".into(), "20".into()];
    assert_eq!(
        step(&p).0,
        "Settings: Lens swap: Lenses to swap L1 · Focal length: — → 10 – 20"
    );
    p.swap.vars = ["d1", "d2"]
        .map(|n| VarRow {
            name: n.into(),
            ..Default::default()
        })
        .into();
    assert_eq!(step(&p).0, "Settings: Lens swap: Variables: added d1, d2");
    p.swap.vars[1].hi = "5".into();
    assert_eq!(step(&p).0, "Settings: Lens swap: Variables d2 · Max: — → 5");
    p.swap.vars.remove(0);
    assert_eq!(step(&p).0, "Settings: Lens swap: Variables: removed d1");
    p.thermal.temps = "60".into();
    assert_eq!(
        step(&p).0,
        "Settings: Thermal states: Temperatures [°C]: — → 60"
    );
    p.zoom.steps += 1;
    assert!(step(&p).0.contains("Points between states: "));
}
