//! 実行の設定の元に戻す・やり直す（段は [`lensbench_gui_model::undo::sets`]）を、画面の設定（[`DocPanels`]）と文書の段に
//! つなぐ。Ctrl+Z と履歴の一覧では、文書の段と 1 本に見せる（[`Core::undo_list`]・[`Core::undo`]）

use super::*;
use lensbench_docedit::steps::Step;
use lensbench_gui_model::run_set::sets::{SetMuts, SetsRef};
use lensbench_gui_model::undo::sets::{after_waiting, SetHist};

impl DocPanels {
    /// 実行の設定（戻した・進めた設定を入れる。表の選択は残す）
    pub(super) fn sets_mut(&mut self) -> SetMuts<'_> {
        SetMuts {
            opt: &mut self.opt,
            swap: &mut self.swap,
            zoom: &mut self.zoom,
            tol: &mut self.tol,
            thermal: &mut self.thermal,
        }
    }
}

impl Core {
    /// 今までの変更をそれぞれの段に積む（操作の区切り）
    pub(super) fn commit_steps(&mut self) {
        self.d.combo_hist.commit(&mut self.d.doc);
        self.commit_sets();
    }

    /// 実行の設定の変更を段に積む
    pub(super) fn commit_sets(&mut self) {
        self.record_sets(|h, p| h.commit(p));
    }

    /// 画面ごと: 実行の設定の変更が落ち着いていれば段に積む
    pub(super) fn track_sets(&mut self, busy: bool, focus: Option<egui::Id>) {
        if !self.busy_core() {
            self.d.set_hist.sent = None;
        }
        self.settle_changed_vars();
        self.record_sets(|h, p| h.track(p, busy, focus.map(|f| f.value())));
    }

    /// record（積んだら true）で設定の変更を段に積む。文書か設定を新しく変えたら、もう一方のやり直す段も使わない
    fn record_sets(&mut self, record: impl FnOnce(&mut SetHist, SetsRef<'_>) -> bool) {
        // Web 版の別の窓の設定は元のタブの写し（段は元のタブが持つ）
        if self.d.popup_doc.copies.follower {
            return;
        }
        let doc = self.d.combo_hist.sent.last().map(|s| s.at);
        self.d.set_hist.doc_changed(doc);
        if record(&mut self.d.set_hist, self.d.p.sets()) {
            let [_, redo] = self.doc_steps();
            self.d.set_hist.drop_doc_redo(&redo);
        }
    }

    /// 実行の設定を、利用者の変更としてでなく書き換える（段に積まない。その前の変更は積む）
    pub(super) fn quiet_sets<T>(&mut self, f: impl FnOnce(&mut Core) -> T) -> T {
        self.commit_sets();
        let r = f(self);
        self.d.set_hist.settle(self.d.p.sets());
        r
    }

    /// serve に送って返事を待っている元に戻す（true）・やり直すと、その段の数
    pub(super) fn undo_sent(&self) -> Option<(bool, usize)> {
        self.d.set_hist.sent.filter(|_| self.busy_core())
    }

    /// 文書の段の [元に戻す段, やり直す段]。頼んで返事を待っている分は、済んだものとして数える
    fn doc_steps(&self) -> [Vec<Step>; 2] {
        let sent = self.undo_sent();
        let waiting = [sent, self.d.pending_undo];
        // 頼んだ後の編集（いちばん新しい段）は、待っている分に入らない
        let later = match waiting {
            [Some(_), _] => self.d.combo_hist.local_len(true),
            [None, Some(_)] => self.d.combo_hist.later,
            [None, None] => 0,
        };
        let steps = [self.doc_undo_list(true), self.doc_undo_list(false)];
        after_waiting(steps, waiting.into_iter().flatten(), later)
    }

    /// 次に動かす順の段（設定の段か、名前）
    fn merged(&self, back: bool) -> Vec<(bool, Step)> {
        self.d.set_hist.merged(back, self.doc_steps())
    }

    /// 元に戻す・やり直す段の名前（元に戻す段は新しい順、やり直す段は次の順）。文書の段と実行の設定の段を、
    /// 積んだ順に合わせた 1 本
    pub(super) fn undo_list(&self, back: bool) -> Vec<Step> {
        self.merged(back).into_iter().map(|x| x.1).collect()
    }

    /// 元に戻す（back）・やり直すことができるか
    pub(super) fn can_undo(&self, back: bool) -> bool {
        let c = &self.d;
        // まだ段に積んでいない変更（書いている途中の欄など）も戻せる
        let typing = back && (c.combo_hist.can(&c.doc, true) || c.set_hist.typing());
        typing || !self.merged(back).is_empty()
    }

    /// n 段のうち、文書の段の数
    pub(super) fn doc_part(&self, back: bool, n: usize) -> usize {
        let n = n.max(1);
        (self.merged(back).iter().take(n)).filter(|x| !x.0).count()
    }

    /// n 段元に戻す（back）・やり直す（Ctrl+Z・Ctrl+Y、編集メニューの一覧）。設定の段はその場で、文書の段は
    /// [`Core::undo_doc`] で戻す（1 回で動かせるのは文書の 1 つの層の中まで）
    pub(super) fn undo(&mut self, back: bool, n: usize) {
        self.commit_steps();
        let all = self.merged(back);
        if all.is_empty() {
            return;
        }
        let most = self.doc_reach(back);
        let (mut sets, mut docs) = (0, 0);
        let mut what = None;
        for (set, s) in all.into_iter().take(n.max(1)) {
            if set {
                sets += 1;
                what = Some(s.title);
            } else if docs < most {
                docs += 1;
            } else {
                break;
            }
        }
        for _ in 0..sets {
            self.d.set_hist.step(self.d.p.sets_mut(), back);
        }
        if sets > 0 {
            self.fix_stray_names();
        }
        if docs > 0 || sets == 0 {
            self.undo_doc(back, docs.max(1));
        } else if let Some(t) = what {
            // どの設定が戻ったか、表を出していなくても分かるように
            self.info(match back {
                true => trf("Undone: {}", &[&t]),
                false => trf("Redone: {}", &[&t]),
            });
        }
    }
}
