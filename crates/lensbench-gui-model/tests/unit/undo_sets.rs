//! 実行の設定の元に戻すの段の試験

use lensbench_gui_model::run_set::sets::{SetMuts, SetsRef};
use lensbench_gui_model::run_set::{opt::OptSet, swap::SwapSet, thermal::ThermalSet, tol::TolSet};
use lensbench_gui_model::undo::sets::SetHist;
use lensbench_project::ZoomSaved;

/// 画面の設定の代わり
#[derive(Default)]
struct Panels {
    opt: OptSet,
    swap: SwapSet,
    zoom: ZoomSaved,
    tol: TolSet,
    thermal: ThermalSet,
}

impl Panels {
    fn refs(&self) -> SetsRef<'_> {
        SetsRef {
            opt: &self.opt,
            swap: &self.swap,
            zoom: &self.zoom,
            tol: &self.tol,
            thermal: &self.thermal,
        }
    }

    fn muts(&mut self) -> SetMuts<'_> {
        SetMuts {
            opt: &mut self.opt,
            swap: &mut self.swap,
            zoom: &mut self.zoom,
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
