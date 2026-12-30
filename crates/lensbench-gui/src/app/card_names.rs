//! 結果のカード・ゴースト探索の設定・見るパラメータ・レポートの並びの、系の面・要素を指す名前。実行の設定（[`super::follow`]）と同じく、
//! 面の番号は組んだ系の名前に直し、文書が変わったら同じ物に付いて行かせる。カードは元に戻す段に入らないので、
//! 名前の付け替えの段も実行の設定とは別に持つ

use super::*;
use lensbench_gui_model::run_set::card_refs::{
    conds, flip_conds, flip_report, report, report_rows, Args,
};
use lensbench_gui_model::run_set::flip::Flip;
use lensbench_gui_model::run_set::follow::{has_refs, Followed};
use lensbench_gui_model::run_set::refs::{At, Refs, Visit};
use lensbench_gui_model::run_set::rows::{self, RowVisit};
use lensbench_project::doc_ops::DocOp;
use lensbench_project::report_layout::ReportLayout;
use std::sync::Arc;

/// 解析 cmd の、系を指す引数
pub(super) fn args(cmd: &str) -> Args {
    Args::of(cmd, &crate::argform::analysis_specs(cmd))
}

/// 解析の設定 cfg の、系を指す所を見る（欄と、追加の引数の JSON）
fn visit(cfg: &mut AnaCfg, f: &mut Visit<'_>) {
    if let Some(p) = &mut cfg.pin {
        conds(p, f);
    }
    let to = args(&cfg.cmd);
    if to.is_empty() {
        return;
    }
    for (k, s) in &mut cfg.args {
        to.text(k, s, f);
    }
    if cfg.extra.trim().is_empty() {
        return;
    }
    if let Ok(old) = serde_json::from_str::<Map<String, Value>>(&cfg.extra) {
        let mut new = old.clone();
        to.values(&mut new, f);
        if new != old {
            cfg.extra = Value::Object(new).to_string();
        }
    }
}

/// 解析の設定 cfg の、視野・波長・状態の行を指す所を見る
fn visit_rows(cfg: &mut AnaCfg, f: &mut RowVisit<'_>) {
    if let Some(p) = &mut cfg.pin {
        rows::pin(p, f);
    }
    let to = args(&cfg.cmd);
    if to.is_empty() {
        return;
    }
    for (k, s) in &mut cfg.args {
        to.row_text(k, s, f);
    }
    if cfg.extra.trim().is_empty() {
        return;
    }
    if let Ok(old) = serde_json::from_str::<Map<String, Value>>(&cfg.extra) {
        let mut new = old.clone();
        to.row_values(&mut new, f);
        if new != old {
            cfg.extra = Value::Object(new).to_string();
        }
    }
}

struct CardRefs<'a> {
    cards: Vec<&'a mut AnaCfg>,
    /// 条件の帯
    band: &'a mut Conds,
    params: &'a mut Vec<String>,
    report: Option<&'a mut ReportLayout>,
}

impl Refs for CardRefs<'_> {
    fn each(&mut self, f: &mut Visit<'_>) {
        conds(self.band, f);
        for c in &mut self.cards {
            visit(c, f);
        }
        for p in self.params.iter_mut() {
            if let Some(n) = f(At::Param, p) {
                *p = n;
            }
        }
        if let Some(l) = &mut self.report {
            report(l, &args, f);
        }
    }

    fn rows(&mut self, _states: &[String], f: &mut RowVisit<'_>) {
        rows::pin(self.band, f);
        for c in &mut self.cards {
            visit_rows(c, f);
        }
        if let Some(l) = &mut self.report {
            report_rows(l, &args, f);
        }
    }

    fn flip(&mut self, t: &Flip<'_>) -> bool {
        let mut done = flip_conds(self.band, t);
        for c in &mut self.cards {
            done |= c.pin.as_mut().is_some_and(|p| flip_conds(p, t));
            let to = args(&c.cmd);
            for (k, s) in &mut c.args {
                done |= to.flip_text(k, s, t);
            }
            if let Ok(mut m) = serde_json::from_str::<Map<String, Value>>(&c.extra) {
                if to.flip(&mut m, t) {
                    c.extra = Value::Object(m).to_string();
                    done = true;
                }
            }
        }
        for p in self.params.iter_mut() {
            done |= t.param(p);
        }
        if let Some(l) = &mut self.report {
            done |= flip_report(l, &args, t);
        }
        done
    }
}

/// 文書 d のカード（しまってある場・別の窓も）と、ゴースト探索の設定・見るパラメータ
fn refs(d: &mut doc::Doc) -> CardRefs<'_> {
    let away = d.lay.wins.iter_mut().flat_map(|w| &mut w.tabs);
    let areas = &mut d.lay.areas;
    let shown = (areas.cards.iter_mut()).chain(areas.parked.values_mut().flatten());
    let panes = shown.chain(away.map(|t| &mut t.pane));
    let mut cards: Vec<&mut AnaCfg> = panes
        .filter_map(|p| match &mut p.kind {
            Kind::Analysis(a) => Some(a),
            _ => None,
        })
        .collect();
    cards.extend(d.p.ana.cfg_mut(RunKind::Ghost));
    CardRefs {
        cards,
        band: &mut d.ses.conds,
        params: &mut d.ses.params,
        report: d.p.report.as_mut(),
    }
}

impl Core {
    /// 文書が truth になった（[`Core::follow_names`]）: カードの名前を同じ物に付いて行かせる
    pub(super) fn follow_card_names(
        &mut self,
        ops: &[DocOp],
        undone: bool,
        truth: &Arc<lensbench_project::Project>,
    ) -> Followed {
        let mut names = std::mem::take(&mut self.d.card_names);
        let mut r = refs(&mut self.d);
        let got = if has_refs(&mut r) {
            names.follow(ops, undone, truth, &mut r)
        } else {
            names.reset(truth);
            Followed::default()
        };
        self.d.card_names = names;
        got
    }

    /// 名前 lost を持つカードの解析の名前（同じ解析は 1 つ）
    pub(super) fn cards_with(&mut self, lost: &[String]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for c in refs(&mut self.d).cards {
            let mut hit = false;
            visit(c, &mut |_, s| {
                hit |= lost.iter().any(|x| x == s);
                None
            });
            visit_rows(c, &mut |at, s| {
                hit |= lost.contains(&rows::label(at, s));
                None
            });
            let name = layout::analysis_label(&c.cmd);
            if hit && !out.contains(&name) {
                out.push(name);
            }
        }
        let here = |p: &String| lost.contains(p);
        if self.d.ses.params.iter().any(here) {
            out.push(tr("Parameters").into());
        }
        let mut hit = false;
        if let Some(l) = &mut self.d.p.report {
            report(l, &args, &mut |_, s| {
                hit |= lost.iter().any(|x| x == s);
                None
            });
            report_rows(l, &args, &mut |at, s| {
                hit |= lost.contains(&rows::label(at, s));
                None
            });
        }
        if hit {
            out.push(tr("Report order").into());
        }
        out
    }

    /// 画面ごと: カード・見るパラメータ・レポートの並びに面の番号があれば、読める系ができ次第ブロックの名前に直す。欄に書いている途中は直さない
    pub(super) fn settle_cards(&mut self, typing: bool) {
        if typing || self.busy_core() || !self.names_ready() {
            return;
        }
        let left = refs(&mut self.d).numbered();
        let built = self.d.sys.gaps.as_ref().and_then(|g| g.rev);
        // 直せない番号（要素に属さない面・名前の無い空気）は、文書か系が変わるまで見直さない
        let key = Some((self.d.doc.rev, built, left));
        if key.as_ref().is_some_and(|k| k.2.is_empty()) || self.d.card_numbers == key {
            return;
        }
        let sys = self.param_sys();
        if !sys.faces.is_empty() {
            self.d.renaming(|d| {
                let old = d.ses.params.clone();
                refs(d).to_blocks(&sys);
                let now = std::mem::take(&mut d.ses.params);
                for (was, p) in old.into_iter().zip(now) {
                    let vals = &mut d.sys.param_vals;
                    if let Some(x) = vals.remove(&was) {
                        vals.insert(p.clone(), x);
                    }
                    if !d.ses.params.contains(&p) {
                        d.ses.params.push(p);
                    }
                }
            });
            self.read_params();
        }
        let left = refs(&mut self.d).numbered();
        self.d.card_numbers = Some((self.d.doc.rev, built, left));
    }
}
