//! 比べる相手（結果のボード全体で 1 つ）: 開いているほかの文書か、この文書の控えを選ぶと、どの解析も同じ引数でその文書でも計算し、図に重ねる
//! （[`lensbench_analysis::figure::Figure::overlay`]）。相手の文書の順番待ちで回し、返事はパネルを持つ文書へ渡す

use super::board_sets::BoardCmd;
use super::*;
use crate::worker::Answer;
use lensbench_docedit::board::Compare;

/// 自分の結果がこの間変わらなければ、相手を今の横軸で計算し直す（値を続けて変えている間は頼まない）
const ALIGN_WAIT: std::time::Duration = std::time::Duration::from_millis(300);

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
    /// value を計算した（相手の系の世代、解析の引数。横軸を合わせる extra は除く）。同じなら value を使い回せる
    pub made: Option<(u64, Value)>,
    /// value を頼んだときに足した、横軸を合わせる引数
    pub aligned: Option<serde_json::Map<String, Value>>,
    /// 横軸を合わせて頼み直すのを待っている（自分の結果の世代、待ち始めた時刻）
    pub quiet: Option<(u64, web_time::Instant)>,
    /// 返事を待っている
    pub inflight: bool,
    /// 頼んだときの自分の計算の世代（[`crate::worker::Worker::gen`]。横軸を合わせた頼みは、自分の系が変わったら取り下げる）
    pub asked: u64,
    /// 待っている頼みを取り下げた
    pub withdrawn: bool,
    /// 待っている頼みは横軸だけの頼み直しで、value は同じ系・引数の結果のまま（中身は value の [`CmpRes::aligned`]）
    pub kept: Option<Option<serde_json::Map<String, Value>>>,
    /// 頼んだときの相手の系の波長・視野（相手の図の色・名前と、視野・波長が違うかの注意に）
    pub fx: lensbench_analysis::figure::FigureCx,
    /// 横軸が違ったときに相手へ足す引数（今の横軸。[`lensbench_analysis::compare::align_params`]）と、そのときの
    /// 自分の結果の世代
    pub extra: Option<(u64, serde_json::Map<String, Value>)>,
}

/// 届いた返事ごとに進む世代（パネル・相手をまたいで重ならない。図を作り直す目安）
fn next_gen() -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// 文書の系の図の記述の情報（波長と視野の座標）
pub(super) fn figure_cx(d: &Doc) -> lensbench_analysis::figure::FigureCx {
    let s = d.sys.summary.as_ref();
    let nums =
        |k: &str| -> Vec<Value> { s.and_then(|s| s[k].as_array().cloned()).unwrap_or_default() };
    lensbench_analysis::figure::FigureCx {
        wavelengths: nums("wavelengths_um")
            .iter()
            .filter_map(Value::as_f64)
            .collect(),
        fields: nums("fields")
            .iter()
            .map(|f| [f[0].as_f64().unwrap_or(0.0), f[1].as_f64().unwrap_or(0.0)])
            .collect(),
    }
}

impl Core {
    /// 相手の文書の順番待ちから届いた返事を、パネルを持つ文書で受け取る（[`App::take_replies`]）
    pub(super) fn take_compare(&mut self, d: Done) {
        let Tag::Compare(panel, owner) = d.tag else {
            return;
        };
        if owner != self.d.id {
            self.cmp_box.push((owner, panel, self.d.id, d));
            return;
        }
        self.took_compare(panel, self.d.id, d);
    }

    /// パネル panel が文書 from に頼んだ解析の返事
    fn took_compare(&mut self, panel: u64, from: u64, mut d: Done) {
        let Some(r) = self.d.results.get_mut(&panel) else {
            return;
        };
        let (gen, cmd, mine, given) = (r.gen, r.cmd.clone(), r.value.clone(), r.params.clone());
        // 前の相手に頼んだ返事は、今の相手の結果にしない
        let Some(c) = r.cmp.as_mut().filter(|c| c.doc == from) else {
            return;
        };
        c.inflight = false;
        let (withdrawn, kept) = (std::mem::take(&mut c.withdrawn), c.kept.take());
        if d.skipped {
            // 相手の系が変わって捨てたか、取り下げた: 要るなら次のフレームで頼み直す
            c.key = None;
            if withdrawn {
                // 合わせる横軸は、自分の新しい結果が落ち着いてから決め直す
                c.extra = None;
                c.quiet = None;
            }
            match kept {
                Some(a) => c.aligned = a,
                None => c.made = None,
            }
            return;
        }
        let typed = d.take_typed();
        match d.replies.into_iter().next().map(|r| r.result) {
            Some(Ok((v, _))) => {
                // 横軸（周波数など）が今の結果と違えば、今の横軸で頼み直す（差を同じ点どうしで。1 度だけ）。待つ間に
                // 自分の結果が変わっていたら（値を続けて変えている）、止まるのを待つ道（[`App::sync_compares`]）に任せる
                let same = c.key.is_some_and(|k| k.1 == gen);
                let def = lensbench_engine::analyses().get(&cmd).cloned();
                let extra = match (&mine, def, given.as_object()) {
                    (Some(m), Some(def), Some(g))
                        if same && c.extra.as_ref().is_none_or(|e| e.0 != gen) =>
                    {
                        lensbench_analysis::compare::align_params(m, &v, def.axes(), g)
                    }
                    _ => None,
                };
                if let Some(x) = extra {
                    c.extra = Some((gen, x));
                    c.key = None;
                }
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
        c.gen = next_gen();
    }

    /// 比べる相手として選べる文書（今の文書のほか。番号と名前）
    pub(super) fn compare_choices(&self) -> Vec<(u64, String)> {
        self.order
            .iter()
            .filter(|&&id| id != self.d.id)
            .filter_map(|&id| Some((id, self.compared_label(id)?)))
            .collect()
    }

    /// 比べる相手としての文書 id の名前（選んでいる状態つき。控えは今の文書と同じ状態で計算するので、控えの名前だけ）
    pub(super) fn compared_label(&self, id: u64) -> Option<String> {
        let (name, _) = self.doc_label(id)?;
        let d = self.doc_by_id(id)?;
        Some(match d.kept {
            Some(_) => name,
            None => d.doc.gui_view().label(d.doc.truth_ref(), &name),
        })
    }

    /// 今の文書のボードが比べている、開いているほかの文書（控えなら、控えを計算する裏の文書。[`super::kept`]）
    pub(super) fn compare_doc(&self) -> Option<u64> {
        match &self.d.p.board.compare {
            Compare::Doc(o) => Some(*o).filter(|&o| o != self.d.id && self.doc_by_id(o).is_some()),
            Compare::Keep(n) => self.kept_doc(n),
            Compare::Before | Compare::Off => None,
        }
    }

    /// 比較の基準の選び: 変更前・なし・開いているほかの文書・この文書の控え。今の文書を控えに残す・控えを消すのもここから
    pub(super) fn compare_ui(&mut self, ui: &mut Ui, salt: u64) {
        let choices = self.compare_choices();
        let board = &self.d.p.board;
        let can_keep = !self.d.doc.view().is_empty();
        if choices.is_empty() && board.keeps.is_empty() && !can_keep {
            return;
        }
        let now = board.compare.clone();
        let mut sel = now.clone();
        let name = match &now {
            Compare::Before => Some(tr("Before the change").to_string()),
            Compare::Off => None,
            Compare::Doc(o) => choices.iter().find(|c| c.0 == *o).map(|c| c.1.clone()),
            Compare::Keep(n) => Some(n.clone()),
        }
        .unwrap_or_else(|| tr("None").to_string());
        let mut cmd = None;
        egui::ComboBox::from_id_salt(("compare", salt))
            .selected_text(trf("Baseline: {}", &[&name]))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut sel, Compare::Before, tr("Before the change"))
                    .on_hover_text(tr("The result before the last change of the system"));
                ui.selectable_value(&mut sel, Compare::Off, tr("None"));
                for (o, n) in &choices {
                    ui.selectable_value(&mut sel, Compare::Doc(*o), n);
                }
                if !board.keeps.is_empty() {
                    ui.separator();
                    ui.weak(tr("Kept systems"));
                }
                for k in &board.keeps {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut sel, Compare::Keep(k.name.clone()), &k.name);
                        if ui
                            .small_button(tr("Go back"))
                            .on_hover_text(tr(
                                "Put this kept system back into the document (one step of undo)",
                            ))
                            .accessible_name(trf("Go back to {}", &[&k.name]))
                            .clicked()
                        {
                            cmd = Some(BoardCmd::RestoreKeep(k.name.clone()));
                            ui.close();
                        }
                        if ui
                            .small_button("✖")
                            .on_hover_text(tr("Delete"))
                            .accessible_name(trf("Delete {}", &[&k.name]))
                            .clicked()
                        {
                            cmd = Some(BoardCmd::DropKeep(k.name.clone()));
                        }
                    });
                }
                ui.separator();
                if ui
                    .add_enabled(can_keep, egui::Button::new(tr("Keep the current system…")))
                    .on_hover_text(tr(
                        "Keep the system as it is now under a name in this document and compare with it while you change the system",
                    ))
                    .clicked()
                {
                    cmd = Some(BoardCmd::AskKeep);
                    ui.close();
                }
            })
            .response
            .on_hover_text(tr(
                "Draw a baseline (dotted) on the figures of all cards: the result before the last change, another open document, or a kept system",
            ))
            .accessible_name(tr("Baseline"));
        if let Some(c) = cmd {
            self.msgs.push(Msg::Board(c));
        } else if sel != now {
            self.msgs.push(Msg::SetCompare(sel));
        }
    }
}

impl App {
    /// ボードの比較の基準を替える
    pub(super) fn set_compare(&mut self, o: Compare) {
        if let Err(e) = self.c.d.p.board.set_compare(o) {
            self.c.fail(e);
        }
    }

    /// 要らなくなった相手の計算を取り下げる（相手の計算が空くのを待たせない）: 相手を替えた・やめた、パネルを消した、
    /// 自分の系が変わって合わせる横軸が古くなった
    fn withdraw_compares(&mut self) {
        let (me, to) = (self.c.d.id, self.c.compare_doc());
        let gen = self.c.d.lanes.main.gen();
        // まだ要る頼み（パネルと相手の文書）
        let mut keep = std::collections::BTreeMap::new();
        for (id, r) in &mut self.c.d.results {
            let busy = r.inflight > 0;
            let Some(c) = r.cmp.as_mut().filter(|c| c.inflight) else {
                continue;
            };
            if to == Some(c.doc) && (c.aligned.is_none() || c.asked == gen && !busy) {
                keep.insert(*id, c.doc);
            } else {
                c.withdrawn = true;
            }
        }
        for o in &self.c.others {
            o.lanes.main.withdraw(|t| {
                matches!(t, Tag::Compare(id, owner) if *owner == me && keep.get(id) != Some(&o.id))
            });
        }
    }

    /// 今の文書の解析を比べる相手でも計算する: 届いた返事を受け取り、相手の系か自分の結果が変われば相手の文書で
    /// 同じ引数の解析を頼む（自動でないパネルは自分の結果が変わったときだけ）
    pub(super) fn sync_compares(&mut self, ctx: &egui::Context) {
        let me = self.c.d.id;
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.c.cmp_box)
            .into_iter()
            .partition(|x| x.0 == me);
        self.c.cmp_box = rest;
        for (_, panel, from, d) in mine {
            self.c.took_compare(panel, from, d);
        }
        self.withdraw_compares();
        let Some(o) = self.c.compare_doc() else {
            return;
        };
        if let Some(e) = self.c.kept_error(o) {
            for r in self.c.d.results.values_mut() {
                let c = r.cmp.get_or_insert_with(Default::default);
                if c.doc != o || c.error.as_ref() != Some(&e) {
                    *c = CmpRes {
                        doc: o,
                        error: Some(e.clone()),
                        gen: next_gen(),
                        ..Default::default()
                    };
                }
            }
            return;
        }
        let Some(their) = self
            .c
            .doc_by_id(o)
            .filter(|d| d.sys.summary.is_some())
            .map(|d| d.sys_gen)
        else {
            return;
        };
        let mut later: Option<std::time::Duration> = None;
        // 「自動で更新」が切の間に系を変えた: カードは前の系の結果のままなので、比べる相手の結果も前のままにする
        // （相手は今の系の状態にそろう。計算し直したときに合わせる）
        let changing = !self.c.s.auto_update && self.c.busy_core();
        for (id, cfg) in self.analyses() {
            let old = changing || self.c.outdated(id, &cfg);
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
            if c.inflight || old {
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
            // 相手も引数も同じで、変わったのは自分の結果だけなら、相手の結果は手元のもののまま。横軸が今の結果と
            // 違うときだけ、今の横軸で頼み直す（点が多く重いので、自分の結果が [`ALIGN_WAIT`] の間変わらなくなってから。
            // それまでの差は補間で）
            let made = (want.0, params);
            // 届いた返事の横軸が違って、すぐ頼み直すところ（[`Core::took_compare`]）
            let again = c.extra.as_ref().is_some_and(|e| e.0 == gen);
            if let (Some(theirs), false, true) = (&c.value, again, c.made.as_ref() == Some(&made)) {
                let since = c.quiet.filter(|q| q.0 == gen).map(|q| q.1);
                let left = since.and_then(|t| ALIGN_WAIT.checked_sub(t.elapsed()));
                if let Some(left) = left.filter(|x| !x.is_zero()) {
                    later = Some(later.map_or(left, |l| l.min(left)));
                    continue;
                }
                let def = lensbench_engine::analyses().get(&r.cmd).cloned();
                let extra = match (&r.value, def, made.1.as_object()) {
                    (Some(m), Some(def), Some(g)) => {
                        lensbench_analysis::compare::align_params(m, theirs, def.axes(), g)
                    }
                    _ => None,
                };
                // 手元の相手の結果が、もう今の横軸で計算したものなら頼まない（相手の軸は全部の視野の点なので、軸が動いて
                // いなくても違うと出る）
                let Some(x) = extra.filter(|x| c.aligned.as_ref() != Some(x)) else {
                    c.key = Some(want);
                    continue;
                };
                // 自分の系の変更を送ったところ: 終わってから決める
                if self.c.d.lanes.main.busy_core() {
                    continue;
                }
                if since.is_none() {
                    c.quiet = Some((gen, web_time::Instant::now()));
                    later = Some(later.map_or(ALIGN_WAIT, |l| l.min(ALIGN_WAIT)));
                    continue;
                }
                c.extra = Some((gen, x));
            }
            c.key = Some(want);
            let params = made.1.clone();
            let same = c.value.is_some() && c.made.as_ref() == Some(&made);
            c.kept = same.then(|| c.aligned.take());
            c.made = Some(made);
            c.inflight = true;
            c.asked = self.c.d.lanes.main.gen();
            // 横軸を今の結果に合わせる引数（自分の結果が同じ世代のとき）
            c.aligned = (c.extra.as_ref().filter(|e| e.0 == gen)).map(|e| e.1.clone());
            let params = match (&c.extra, params) {
                (Some((g, x)), Value::Object(mut p)) if *g == gen => {
                    p.extend(x.clone());
                    Value::Object(p)
                }
                (_, p) => p,
            };
            let fx = self.c.doc_by_id(o).map(figure_cx).unwrap_or_default();
            if let Some(c) = self.c.d.results.get_mut(&id).and_then(|r| r.cmp.as_mut()) {
                c.fx = fx;
            }
            let call = Tag::Compare(id, me).call(params);
            // 作用の列はアプリで 1 つ（当てるのは今の文書）なので、相手の順番待ちへ直に渡す
            self.c
                .with_doc(o, |c| c.d.lanes.main.send(Tag::Compare(id, me), call));
        }
        if let Some(t) = later {
            ctx.request_repaint_after(t);
        }
    }
}
