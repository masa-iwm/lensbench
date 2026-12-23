//! 右の設定の光束・光源の欄（選んだ光束・光源 1 つ）と、光束・光源を選ぶ札の並び（欄の上と光量の通し計算のパネル）。
//! 変更は文書の操作で当て、選んだ物は文書の選択（[`lensbench_docedit::selection`]）が持つ

use super::bom_edit::text_cell;
use super::source_edit::{beam_rows, beam_source, source_rows, Lights};
use super::*;
use crate::combo::beams;
use crate::combo::FigAct;
use lensbench_docedit::beam_doc::{
    beam_ops, copy_light_ops, move_light_ops, remove_beam_ops, remove_source_ops, rename_beam_ops,
};
use lensbench_docedit::selection::Pick;
use lensbench_docedit::tree::What;
use lensbench_gui_kit::widgets::fields;
use lensbench_gui_model::node;
use lensbench_project::doc_ops::DocOp;

impl Core {
    /// 光束・光源の札の並び: 押すと選んで右の設定に出す。足すと足した物を選ぶ
    pub(super) fn light_chips(&mut self, ui: &mut Ui, key: u64) {
        let p = self.d.doc.truth_ref();
        let sel = self.d.p.sel.pick();
        let weak = theme::weak_text(ui.visuals());
        // 選ぶ物と、その前に当てる操作
        let mut pick: Option<Pick> = None;
        let mut ops: Option<Result<Vec<DocOp>, String>> = None;
        let (mut add_beam, mut add_source) = (false, false);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr("Beams")).small().color(weak))
                .on_hover_text(tr(beams::BEAM_HINT));
            for b in &p.beams {
                let x = Pick::Beam(b.name.clone());
                if ui.selectable_label(*sel == x, b.name.as_str()).clicked() {
                    pick = Some(x);
                }
            }
            add_beam = ui.small_button(trf("+ {}", &[&tr("Add a beam")])).clicked();
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr("Light sources")).small().color(weak))
                .on_hover_text(tr(
                    "Saved in the project's sources. A beam uses its source, or the only source",
                ));
            for s in &p.sources {
                let x = Pick::Source(s.id.clone());
                if ui.selectable_label(*sel == x, s.id.as_str()).clicked() {
                    pick = Some(x);
                }
            }
            add_source = ui.small_button(tr("Add source")).clicked();
            let devs = crate::catalog::devices::get(ui);
            let label = tr("Add a catalog light source");
            let at = ("source-add-cat", key);
            if let Some(Some(d)) =
                crate::catalog::devices::pick(ui, at, label, &devs, false, None, Some(label))
            {
                let mut l = Lights::of(p);
                l.add_catalog(&d);
                pick = l.sources.last().map(|s| Pick::Source(s.id.clone()));
                ops = Some(l.checked(p).map(|l| l.ops()));
            }
        });
        if p.beams.is_empty() && p.sources.len() > 1 {
            ui.colored_label(
                ui.visuals().error_fg_color,
                tr("A project without beams uses its only source: keep one source, or add beams and choose their sources"),
            );
        }
        if add_beam {
            self.add_beam();
        } else if add_source {
            self.add_source();
        } else {
            self.light_edit(ops, pick);
        }
    }

    /// 光束・光源の操作 ops を当て、pick を選ぶ（当てられなければ選ばない）
    fn light_edit(&mut self, ops: Option<Result<Vec<DocOp>, String>>, pick: Option<Pick>) {
        match ops {
            // 組み直しで解析も回り直す
            Some(Ok(o)) => self.msgs.push(Msg::DocOps(o)),
            Some(Err(e)) => return self.fail(e),
            None => {}
        }
        if let Some(x) = pick {
            self.msgs.push(Msg::Pick(x));
        }
    }

    /// 光束を 1 つ足して選ぶ
    pub(super) fn add_beam(&mut self) {
        let p = self.d.doc.truth_ref();
        let (name, v) = beams::added(p);
        let ops = beam_ops(p, &v);
        self.light_edit(Some(ops), Some(Pick::Beam(name)));
    }

    /// 光源を 1 つ足して選ぶ
    pub(super) fn add_source(&mut self) {
        let p = self.d.doc.truth_ref();
        let mut l = Lights::of(p);
        l.add();
        let pick = l.sources.last().map(|s| Pick::Source(s.id.clone()));
        let ops = l.checked(p).map(|l| l.ops());
        self.light_edit(Some(ops), pick);
    }

    /// 光束・光源 w の写しを後ろに足して選ぶ
    pub(super) fn copy_light(&mut self, w: &What) {
        match copy_light_ops(self.d.doc.truth_ref(), w) {
            Some(Ok((ops, pick))) => self.light_edit(Some(Ok(ops)), Some(pick)),
            Some(Err(e)) => self.fail(e),
            None => {}
        }
    }

    /// 光束・光源 w を前後と入れ替える
    pub(super) fn move_light(&mut self, w: &What, dir: i32) {
        if let Some(ops) = move_light_ops(self.d.doc.truth_ref(), w, dir) {
            self.apply_fig(FigAct::Doc(ops));
        }
    }

    /// 光束 name を消す
    pub(super) fn remove_beam(&mut self, name: &str) {
        let ops = remove_beam_ops(self.d.doc.truth_ref(), name);
        self.apply_fig(FigAct::Doc(ops));
    }

    /// 光源 id を消す（光束が選んでいれば確かめてから）
    pub(super) fn remove_source(&mut self, id: &str) {
        let what = What::Source(id.to_string());
        let id = id.to_string();
        let remove = move |c: &mut Core| {
            let ops = remove_source_ops(c.d.doc.truth_ref(), &id);
            c.apply_fig(FigAct::Doc(ops));
        };
        match node::ask_remove(self.d.doc.truth_ref(), &what) {
            Some(q) => self.ask(tr("Remove the light source"), &q, move |c, yes| {
                if yes {
                    remove(c);
                }
            }),
            None => remove(self),
        }
    }

    /// 選んだ光束の欄: 計算に使うか・名前・経路・状態・役割・折り返し・光源
    pub(super) fn beam_settings_ui(&mut self, ui: &mut Ui) {
        let p = self.d.doc.truth_ref();
        let Pick::Beam(name) = self.d.p.sel.pick() else {
            return;
        };
        let Some(i) = p.beams.iter().position(|b| b.name == *name) else {
            return;
        };
        let has_state = |n: &str| p.states.iter().any(|s| s.name == n);
        let mut act = None;
        let mut on = self.d.doc.gui_view().beam.as_ref() == Some(name);
        if ui
            .checkbox(&mut on, tr("Compute with this beam"))
            .on_hover_text(tr(
                "Chooses the beam in the conditions bar: the layout and the analyses use the path, state and turns of the beam",
            ))
            .changed()
        {
            act = Some(if on {
                FigAct::Beam(name.clone())
            } else {
                FigAct::State(p.beams[i].state.clone())
            });
        }
        let mut v = p.beams.clone();
        let mut ops: Option<Result<Vec<DocOp>, String>> = None;
        ui.push_id(("beam", i), |ui| {
            fields::row(ui, tr("Name"), |ui, _| {
                let key = egui::Id::unique(("beam-name", i));
                if let Some(to) = text_cell(ui, key, tr("Beam name"), name, 120.0) {
                    ops = Some(renamed(p, i, &to));
                }
            });
            beams::fields(ui, p, &mut v[i]);
            if !p.sources.is_empty() {
                fields::row(ui, tr("Source"), |ui, _| {
                    if let Some(l) = beam_source(ui, &Lights::of(p), i) {
                        ops = Some(l.checked(p).map(|l| l.ops()));
                    }
                });
            }
        });
        for e in beams::problems(has_state, &p.beams) {
            ui.colored_label(theme::error(ui.visuals()), e);
        }
        if ops.is_none() && v != p.beams {
            ops = Some(beam_ops(p, &v));
        }
        if let Some(o) = ops {
            act = Some(FigAct::Doc(o));
        }
        if let Some(a) = act {
            self.apply_fig(a);
        }
    }

    /// 選んだ光源の欄: id・パワー・スペクトル・出方・消すと、光束ごとの光源
    pub(super) fn source_settings_ui(&mut self, ui: &mut Ui) {
        let p = self.d.doc.truth_ref();
        let Pick::Source(id) = self.d.p.sel.pick() else {
            return;
        };
        let Some(i) = p.sources.iter().position(|s| s.id == *id) else {
            return;
        };
        let cur = Lights::of(p);
        let mut new = source_rows(ui, &cur, i);
        if !cur.beams.is_empty() {
            let l = fields::section(ui, "source-beams", tr("Source of each beam"), true, |ui| {
                beam_rows(ui, &cur)
            });
            if let Some(l) = l.flatten() {
                new = Some(Ok(l));
            }
        }
        match new.map(|r| r.and_then(|l| l.checked(p))) {
            Some(Ok(l)) => self.msgs.push(Msg::DocOps(l.ops())),
            Some(Err(e)) => self.fail(e),
            None => {}
        }
    }
}

/// 光束 i の名前を to に変える操作。使えない名前（空・重なり・状態と同じ・参照球の名前）は理由の誤り
fn renamed(p: &lensbench_project::Project, i: usize, to: &str) -> Result<Vec<DocOp>, String> {
    let has_state = |n: &str| p.states.iter().any(|s| s.name == n);
    let mut v = p.beams.clone();
    let old = beams::problems(has_state, &v);
    v[i].name = to.to_string();
    match beams::problems(has_state, &v)
        .into_iter()
        .find(|e| !old.contains(e))
    {
        Some(e) => Err(e),
        None => rename_beam_ops(p, i, to),
    }
}
