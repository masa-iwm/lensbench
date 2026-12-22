//! プロパティの表面の仕上げの欄（選んだ仕上げ 1 つ）。散乱と光を通さない面の反射率を、要素の面・玉の縁・機構部品に
//! 付ける。非順次の追跡と迷光の PST だけが使う。値は文書の面の行・玉の縁・機構部品の項目にあり、
//! 並びはツリーの節「表面の仕上げ」に出る

use super::*;
use crate::combo::FigAct;
use lensbench_core::scatter::{Scatter, ScatterModel, ScatterSide};
use lensbench_docedit::beam_doc::{
    elem_ids, elem_types, finishes, free_finish, lens_ids, put_finish, scatter_label,
};
use lensbench_docedit::selection::{FinishAt, Pick};
use lensbench_gui_kit::widgets::fields::{row, row_marked};
use lensbench_gui_kit::widgets::Num;
use lensbench_project::doc_ops::DocOp;
use lensbench_project::finish::FinishSpec;
use lensbench_project::Project;

/// 対象の種類
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kinds {
    Face,
    Edge,
    Mech,
}

impl Kinds {
    fn of(at: &FinishAt) -> Kinds {
        match at {
            FinishAt::Face(..) => Kinds::Face,
            FinishAt::Edge(_) => Kinds::Edge,
            FinishAt::Mech(_) => Kinds::Mech,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Kinds::Face => tr("Surface"),
            Kinds::Edge => tr("Lens edge"),
            Kinds::Mech => tr("Mechanical part"),
        }
    }
}

fn side_label(s: ScatterSide) -> &'static str {
    match s {
        ScatterSide::Both => tr("Reflect and transmit"),
        ScatterSide::Reflect => tr("Reflect only"),
        ScatterSide::Transmit => tr("Transmit only"),
    }
}

/// 所 at に反射率を書けるか（光を通さない面だけ: 絞りの板・玉の縁・機構部品。光学面の反射はコーティングで決まる）
fn takes_reflectance(p: &Project, at: &FinishAt) -> bool {
    match at {
        FinishAt::Face(id, _) => elem_types(p).iter().any(|(x, ty)| x == id && ty == "stop"),
        FinishAt::Edge(_) | FinishAt::Mech(_) => true,
    }
}

/// モデル m の散乱の初めの値（向きは side）
fn scatter_of(m: ScatterModel, on: ScatterSide) -> Scatter {
    match m {
        ScatterModel::Lambert => Scatter {
            on,
            ..Scatter::lambert(0.01)
        },
        ScatterModel::Gauss => Scatter {
            model: m,
            fraction: 0.01,
            sigma: 0.05,
            on,
            ..Default::default()
        },
        ScatterModel::Abg => Scatter {
            model: m,
            a: 1e-3,
            b: 1e-3,
            g: 2.0,
            on,
            ..Default::default()
        },
    }
}

/// 所 at に新しく付ける仕上げ（Lambert の散乱 1 %）
fn fresh(at: &FinishAt) -> FinishSpec {
    let mut f = FinishSpec {
        scatter: Some(scatter_of(ScatterModel::Lambert, ScatterSide::Both)),
        ..Default::default()
    };
    at.put(&mut f);
    f
}

/// tour の見本: 最初の玉の縁を黒く塗り（反射率 4 %）、最初の要素の面に Lambert の散乱（1 %）を置く操作
pub(super) fn tour_sample(p: &Project) -> Result<Vec<DocOp>, String> {
    use lensbench_docedit::beam_doc::finish_ops;
    let mut v = Vec::new();
    if let Some(l) = lens_ids(p).first() {
        let mut f = FinishSpec {
            reflect: Some(0.04),
            ..Default::default()
        };
        FinishAt::Edge(l.clone()).put(&mut f);
        v.push(f);
    }
    if let Some(b) = elem_ids(p).first() {
        v.push(fresh(&FinishAt::Face(b.clone(), 0)));
    }
    finish_ops(p, &v).map(|(ops, _)| ops)
}

impl Core {
    /// 仕上げを 1 つ足して選ぶ: 選んでいる面・要素・機構部品に、無ければ（もう付いていれば）空いた所に
    pub(super) fn add_finish(&mut self) {
        let p = self.d.doc.truth_ref();
        let sel = &self.d.p.sel;
        let on_elem = |id: &str, k: usize| {
            let known = elem_ids(p).iter().any(|x| x == id);
            known.then(|| FinishAt::Face(id.to_string(), k))
        };
        let mech = sel.shown_mech().map(|m| FinishAt::Mech(m.to_string()));
        let face =
            (sel.shown_face()).and_then(|f| on_elem(f.elem.as_deref()?, self.picked_face()?));
        let elem = sel.elem().and_then(|id| on_elem(id, 0));
        let Some(at) = free_finish(p, mech.or(face).or(elem)) else {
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

    /// 選んでいる面の、要素の面の番号（座標ブレークを除く。光束が中で折り返す要素では折り返す前の面の番号）
    fn picked_face(&self) -> Option<usize> {
        let sel = &self.d.p.sel;
        let sys = &self.d.sys;
        let view = self.d.doc.view();
        let ids = view.span_ids();
        let spans = lens_data::elem_spans(&ids, &sys.elem_blocks, view.lead_stop, &sys.ld_rows);
        let j = sel.face_row(&view.ids(), &spans)?;
        let id = sel.face()?.elem.as_ref()?;
        let turned = (sys.elem_turned.iter()).find(|(n, _)| n == id);
        match turned.and_then(|(_, v)| v.iter().find(|x| x[0] == j)) {
            Some(x) => Some(x[1]),
            None => self.combo_face(&spans, j).map(|(_, i)| i),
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
        let list = finishes(p).unwrap_or_default();
        let Some(old) = (list.into_iter()).find(|f| FinishAt::of(f).as_ref() == Some(at)) else {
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
        let opaque = takes_reflectance(p, &to);
        if to != *at {
            to.put(&mut f);
            if !opaque {
                f.reflect = None;
                let s = || scatter_of(ScatterModel::Lambert, ScatterSide::Both);
                f.scatter.get_or_insert_with(s);
            }
        }
        if opaque || f.reflect.is_some() {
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
    let was = Kinds::of(at);
    let mut kind = was;
    row(ui, tr("Applies to"), |ui, _| {
        egui::ComboBox::from_id_salt("finish-target")
            .selected_text(kind.label())
            .show_ui(ui, |ui| {
                let (lens, mech) = (!lens_ids(p).is_empty(), !p.mechanics.is_empty());
                for (k, on) in [
                    (Kinds::Face, !elem_ids(p).is_empty()),
                    (Kinds::Edge, lens),
                    (Kinds::Mech, mech),
                ] {
                    ui.add_enabled_ui(on, |ui| ui.selectable_value(&mut kind, k, k.label()));
                }
            })
            .response
            .accessible_name(tr("Applies to"));
    });
    if kind != was {
        // 前の要素に付けられればそのまま、でなければ種類の最初の物
        let id = match &*at {
            FinishAt::Face(id, _) | FinishAt::Edge(id) => id.clone(),
            FinishAt::Mech(_) => String::new(),
        };
        let keep = |v: Vec<String>| {
            let same = v.contains(&id).then(|| id.clone());
            same.or_else(|| v.into_iter().next())
        };
        let to = match kind {
            Kinds::Face => keep(elem_ids(p)).map(|id| FinishAt::Face(id, 0)),
            Kinds::Edge => keep(lens_ids(p)).map(FinishAt::Edge),
            Kinds::Mech => p.mechanics.first().map(|m| FinishAt::Mech(m.name.clone())),
        };
        if let Some(to) = to {
            *at = to;
        }
    }
    match at {
        FinishAt::Face(id, k) => {
            name_row(ui, tr("Element"), id, || elem_ids(p));
            let hint = tr("Surface of the element from 0 (a stop or an aperture: the plate outside the opening)");
            row_marked(
                ui,
                tr("Surface"),
                hint,
                |_| (),
                |ui, lbl| ui.add(Num::new(k).range(0..=99)).labelled_by(lbl),
            );
        }
        FinishAt::Edge(id) => name_row(ui, tr("Element"), id, || lens_ids(p)),
        FinishAt::Mech(n) => name_row(ui, tr("Mechanical part"), n, || {
            p.mechanics.iter().map(|m| m.name.clone()).collect()
        }),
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
            let can = !on || f.scatter.is_some();
            ui.add_enabled(can, egui::Checkbox::without_text(&mut on))
                .accessible_name(tr("Set the reflectance"));
            if on != f.reflect.is_some() {
                f.reflect = on.then_some(0.04);
            }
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
    let name = |m: Option<ScatterModel>| m.map_or(tr("(none)"), scatter_label);
    row(ui, tr("Scatter"), |ui, _| {
        egui::ComboBox::from_id_salt("finish-model")
            .selected_text(name(model))
            .show_ui(ui, |ui| {
                for m in [
                    None,
                    Some(ScatterModel::Lambert),
                    Some(ScatterModel::Gauss),
                    Some(ScatterModel::Abg),
                ] {
                    // 散乱も反射率も無い仕上げは残らない（消すのは「…」とツリーから）
                    let on = m.is_some() || f.reflect.is_some();
                    ui.add_enabled_ui(on, |ui| ui.selectable_value(&mut model, m, name(m)));
                }
            })
            .response
            .accessible_name(tr("Scatter"));
    });
    if model != f.scatter.as_ref().map(|s| s.model) {
        let on = f.scatter.as_ref().map(|s| s.on).unwrap_or_default();
        f.scatter = model.map(|m| scatter_of(m, on));
    }
    let Some(s) = &mut f.scatter else {
        return;
    };
    let num = |ui: &mut Ui, v: &mut f64, name: &str, hint: &str, min: f64, max: f64| {
        row_marked(
            ui,
            name,
            hint,
            |_| (),
            |ui, lbl| {
                ui.add(Num::new(v).max_decimals(6).range(min..=max))
                    .labelled_by(lbl)
            },
        );
    };
    match s.model {
        ScatterModel::Lambert | ScatterModel::Gauss => {
            let hint = tr("Fraction of the light that scatters (0 to 1)");
            num(ui, &mut s.fraction, tr("Fraction"), hint, 0.0, 1.0);
            if s.model == ScatterModel::Gauss {
                let hint = tr("Width of the Gaussian in direction cosine space");
                num(ui, &mut s.sigma, "σ", hint, 1e-6, f64::INFINITY);
            }
        }
        ScatterModel::Abg => {
            let hint = tr(
                "BSDF = A / (B + |β − β0|^g) [1/sr]; the scattered fraction follows from the BSDF",
            );
            num(ui, &mut s.a, "A", hint, 0.0, f64::INFINITY);
            num(ui, &mut s.b, "B", hint, 1e-12, f64::INFINITY);
            num(ui, &mut s.g, "g", hint, 0.0, 10.0);
        }
    }
    row(ui, tr("Scatter side"), |ui, _| {
        egui::ComboBox::from_id_salt("finish-side")
            .selected_text(side_label(s.on))
            .show_ui(ui, |ui| {
                for x in [
                    ScatterSide::Both,
                    ScatterSide::Reflect,
                    ScatterSide::Transmit,
                ] {
                    ui.selectable_value(&mut s.on, x, side_label(x));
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
        // 既定と同じなら書かない
        let def = Scatter {
            depolarize: None,
            ..s.clone()
        }
        .depolarizes();
        s.depolarize = (depol != def).then_some(depol);
    }
}
