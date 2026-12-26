//! プロパティの表面の仕上げの欄（選んだ仕上げ 1 つ）の描き。選びと、選び直したときの値は [`lensbench_gui_model::finish`]。
//! 並びはツリーの節「表面の仕上げ」に出る

use super::*;
use crate::combo::FigAct;
use lensbench_docedit::beam_doc::put_finish;
use lensbench_docedit::selection::{FinishAt, Pick};
use lensbench_gui_kit::widgets::fields::{row, row_marked};
use lensbench_gui_kit::widgets::Num;
use lensbench_gui_model::finish::{self, fresh, takes_reflectance, Kinds};
use lensbench_project::finish::FinishSpec;
use lensbench_project::Project;

impl Core {
    /// 仕上げを 1 つ足して選ぶ: 選んでいる面・要素・機構部品に、無ければ（もう付いていれば）空いた所に
    pub(super) fn add_finish(&mut self) {
        let p = self.d.doc.truth_ref();
        let sys = &self.d.sys;
        let view = self.d.doc.view();
        let ids = view.span_ids();
        let spans = lens_data::elem_spans(&ids, &sys.elem_blocks, view.lead_stop, &sys.ld_rows);
        let faces = finish::Faces {
            ids: &view.ids(),
            spans: &spans,
            rows: &sys.ld_rows,
            turned: &sys.elem_turned,
        };
        let Some(at) = finish::place(p, &self.d.p.sel, &faces) else {
            return self.info(tr("There is no surface or part left to put a finish on"));
        };
        match put_finish(p, None, Some(fresh(&at))) {
            Ok(ops) => {
                self.msgs.push(Msg::DocOps(ops));
                self.msgs.push(Msg::Pick(Pick::Finish(at)));
            }
            Err(e) => self.fail(e),
        }
    }

    /// 所 at の仕上げを消す
    pub(super) fn remove_finish(&mut self, at: &FinishAt) {
        let ops = put_finish(self.d.doc.truth_ref(), Some(at), None);
        self.apply_fig(FigAct::Doc(ops));
    }

    /// 選んだ仕上げの欄: 付ける所・反射率・散乱
    pub(super) fn finish_settings_ui(&mut self, ui: &mut Ui) {
        let p = self.d.doc.truth_ref();
        let Pick::Finish(at) = self.d.p.sel.pick() else {
            return;
        };
        let Some(old) = finish::find(p, at) else {
            return;
        };
        let mut f = old.clone();
        ui.label(
            RichText::new(tr(
                "Only the non-sequential trace and the stray light PST use it",
            ))
            .small()
            .color(theme::weak_text(ui.visuals())),
        );
        let mut to = at.clone();
        target_rows(ui, p, &mut to);
        if to != *at {
            finish::move_to(p, &mut f, &to);
        }
        if takes_reflectance(p, &to) || f.reflect.is_some() {
            reflect_row(ui, &mut f);
        }
        scatter_rows(ui, &mut f);
        if f != old {
            let ops = put_finish(p, Some(at), Some(f));
            self.apply_fig(FigAct::Doc(ops));
        }
    }
}

/// 名前 name の行に、今の字 cur と names の一覧の選び（一覧は開いたときだけ作る）
fn name_row(ui: &mut Ui, name: &str, cur: &mut String, names: impl FnOnce() -> Vec<String>) {
    row(ui, name, |ui, _| {
        egui::ComboBox::from_id_salt(("finish", name))
            .selected_text(cur.as_str())
            .show_ui(ui, |ui| {
                for n in names() {
                    let on = *cur == n;
                    if ui.selectable_label(on, n.as_str()).clicked() {
                        *cur = n;
                    }
                }
            })
            .response
            .accessible_name(name);
    });
}

/// 付ける所: 種類と、要素と面・玉・機構部品
fn target_rows(ui: &mut Ui, p: &Project, at: &mut FinishAt) {
    let mut kind = Kinds::of(at);
    row(ui, tr("Applies to"), |ui, _| {
        egui::ComboBox::from_id_salt("finish-target")
            .selected_text(kind.label())
            .show_ui(ui, |ui| {
                for (k, on) in Kinds::choices(p) {
                    ui.add_enabled_ui(on, |ui| ui.selectable_value(&mut kind, k, k.label()));
                }
            })
            .response
            .accessible_name(tr("Applies to"));
    });
    if let Some(to) = kind.at(p, at) {
        *at = to;
    }
    let kind = Kinds::of(at);
    let mut name = finish::name(at).to_string();
    name_row(ui, kind.name_label(), &mut name, || kind.names(p));
    if name != finish::name(at) {
        *at = finish::named(at, name);
    }
    if let FinishAt::Face(_, k) = at {
        let hint = tr(
            "Surface of the element from 0 (a stop or an aperture: the plate outside the opening)",
        );
        row_marked(
            ui,
            tr("Surface"),
            hint,
            |_| (),
            |ui, lbl| ui.add(Num::new(k).range(0..=99)).labelled_by(lbl),
        );
    }
}

/// 反射率（光を通さない面: 機構部品・絞りの板・塗った縁）。散乱が無ければ外せない（何も無い仕上げは残らない）
fn reflect_row(ui: &mut Ui, f: &mut FinishSpec) {
    let hint = tr("Reflectance of the opaque surface (the rest is absorbed). On a lens edge it makes the edge opaque (a painted edge)");
    row_marked(
        ui,
        tr("Reflectance"),
        hint,
        |_| (),
        |ui, lbl| {
            let mut on = f.reflect.is_some();
            let can = finish::can_drop_reflectance(f);
            ui.add_enabled(can, egui::Checkbox::without_text(&mut on))
                .accessible_name(tr("Set the reflectance"));
            finish::set_reflectance(f, on);
            if let Some(r) = &mut f.reflect {
                ui.add(Num::new(r).range(0.0..=1.0).max_decimals(4))
                    .labelled_by(lbl);
            }
        },
    );
}

/// 散乱のモデルと値
fn scatter_rows(ui: &mut Ui, f: &mut FinishSpec) {
    let mut model = f.scatter.as_ref().map(|s| s.model);
    row(ui, tr("Scatter"), |ui, _| {
        egui::ComboBox::from_id_salt("finish-model")
            .selected_text(finish::model_label(model))
            .show_ui(ui, |ui| {
                for m in finish::MODELS {
                    // 散乱も反射率も無い仕上げは残らない（消すのは「…」とツリーから）
                    let on = finish::can_choose(f, m);
                    let name = finish::model_label(m);
                    ui.add_enabled_ui(on, |ui| ui.selectable_value(&mut model, m, name));
                }
            })
            .response
            .accessible_name(tr("Scatter"));
    });
    finish::set_model(f, model);
    let Some(s) = &mut f.scatter else {
        return;
    };
    for n in finish::nums(s.model) {
        row_marked(
            ui,
            n.name,
            n.hint,
            |_| (),
            |ui, lbl| {
                let v = (n.value)(s);
                ui.add(Num::new(v).max_decimals(6).range(n.range.0..=n.range.1))
                    .labelled_by(lbl)
            },
        );
    }
    row(ui, tr("Scatter side"), |ui, _| {
        egui::ComboBox::from_id_salt("finish-side")
            .selected_text(finish::side_label(s.on))
            .show_ui(ui, |ui| {
                for x in finish::SIDES {
                    ui.selectable_value(&mut s.on, x, finish::side_label(x));
                }
            })
            .response
            .accessible_name(tr("Scatter side"));
    });
    let mut depol = s.depolarizes();
    let r = lensbench_gui_kit::widgets::fields::check(ui, &mut depol, tr("Depolarize"));
    if r
        .on_hover_text(tr(
            "The scattered rays lose the polarization (linear polarization in a random direction). Off keeps it, projected onto the plane across the scattered direction. Default: Lambertian loses it, Gaussian and ABg keep it",
        ))
        .changed()
    {
        finish::set_depolarizes(s, depol);
    }
}
