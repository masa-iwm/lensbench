//! 比べる相手: 解析のパネルで開いているほかの文書を選ぶと、同じ引数でその文書でも計算し、図に重ねる
//! （[`lensbench_analysis::figure::Figure::overlay`]）。相手の文書の順番待ちで回し、返事はパネルを持つ文書へ渡す

use super::*;
use crate::worker::Answer;

/// 比べる相手の結果
#[derive(Default)]
pub(super) struct CmpRes {
    /// 相手の文書
    pub doc: u64,
    pub value: Option<Value>,
    pub typed: Option<lensbench_analysis::Typed>,
    pub error: Option<String>,
    /// 届くたびに変わる世代（図を作り直す目安）
    pub gen: u64,
    /// 頼んだときの（相手の系の世代、自分の結果の世代）。同じなら頼み直さない
    pub key: Option<(u64, u64)>,
    /// 返事を待っている
    pub inflight: bool,
}

impl Core {
    /// 相手の文書の順番待ちから届いた返事を、パネルを持つ文書で受け取る（[`App::take_replies`]）
    pub(super) fn take_compare(&mut self, d: Done) {
        let Tag::Compare(panel, owner) = d.tag else {
            return;
        };
        if owner != self.d.id {
            self.cmp_box.push((owner, panel, d));
            return;
        }
        self.took_compare(panel, d);
    }

    fn took_compare(&mut self, panel: u64, mut d: Done) {
        let rev = self.d.rev;
        let Some(c) = self.d.results.get_mut(&panel).and_then(|r| r.cmp.as_mut()) else {
            return;
        };
        c.inflight = false;
        if d.skipped {
            // 相手の系が変わって捨てた: 次のフレームで頼み直す
            c.key = None;
            return;
        }
        let typed = d.take_typed();
        match d.replies.into_iter().next().map(|r| r.result) {
            Some(Ok((v, _))) => {
                c.value = Some(v);
                c.typed = match typed {
                    Some(Answer::Analysis(t)) => Some(*t),
                    _ => None,
                };
                c.error = None;
            }
            Some(Err(e)) => {
                c.value = None;
                c.typed = None;
                c.error = Some(e.to_string());
            }
            None => {}
        }
        c.gen = rev.wrapping_add(c.gen).wrapping_add(1);
    }

    /// 比べる相手として選べる文書（今の文書のほか。番号と名前）
    pub(super) fn compare_choices(&self) -> Vec<(u64, String)> {
        self.order
            .iter()
            .filter(|&&id| id != self.d.id)
            .filter_map(|&id| Some((id, self.doc_label(id)?.0)))
            .collect()
    }
}

impl App {
    /// 今の文書の、比べる相手を選んだ解析のパネル: 届いた返事を受け取り、相手の系か自分の結果が変われば相手の文書で
    /// 同じ引数の解析を頼む（自動でないパネルは自分の結果が変わったときだけ）
    pub(super) fn sync_compares(&mut self) {
        let me = self.c.d.id;
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.c.cmp_box)
            .into_iter()
            .partition(|x| x.0 == me);
        self.c.cmp_box = rest;
        for (_, panel, d) in mine {
            self.c.took_compare(panel, d);
        }
        if self.c.others.is_empty() {
            return;
        }
        for (id, cfg) in self.analyses() {
            let Some(o) = cfg.compare.filter(|&o| o != me) else {
                continue;
            };
            let Some(their) = self
                .c
                .doc_by_id(o)
                .filter(|d| d.sys.summary.is_some())
                .map(|d| d.sys_gen)
            else {
                continue;
            };
            let Some(r) = self.c.d.results.get_mut(&id) else {
                continue;
            };
            if r.value.is_none() || r.inflight > 0 {
                continue;
            }
            let (gen, params) = (r.gen, r.params.clone());
            let c = r.cmp.get_or_insert_with(Default::default);
            if c.doc != o {
                *c = CmpRes {
                    doc: o,
                    ..Default::default()
                };
            }
            if c.inflight {
                continue;
            }
            let want = match c.key {
                // 自動でないパネルは相手が変わっても頼み直さない（自分を計算し直したときに）
                Some((t, g)) if !cfg.live && g == gen => (t, g),
                _ => (their, gen),
            };
            if c.key == Some(want) {
                continue;
            }
            c.key = Some(want);
            c.inflight = true;
            let call = Tag::Compare(id, me).call(params);
            // 作用の列はアプリで 1 つ（当てるのは今の文書）なので、相手の順番待ちへ直に渡す
            self.c
                .with_doc(o, |c| c.d.worker.send(Tag::Compare(id, me), call));
        }
    }
}
