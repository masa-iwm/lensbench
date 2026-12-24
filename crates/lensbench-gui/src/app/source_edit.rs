//! 光源（プロジェクトの `sources`）と光束の光源（`beams` の `source`）の欄（右の設定、`app/beam_ui.rs` が置く）。
//! 決まりは共有の層（[`lensbench_gui_model::lights`]）で、ここは欄を並べる

use super::bom_edit::text_cell;
use super::*;
use lensbench_gui_kit::widgets::fields::{row, row_marked};
use lensbench_gui_model::lights::{beam_field, fiber_mfd, fiber_na, EmKind, Lights, SpecKind};
use lensbench_project::light::{
    BeamProfile, Collimated, Emission, Fiber, LightSource, PointLaw, Spectrum,
};

mod catalog_use;

/// 一覧（ComboBox）。選び直したら新しい値
fn pick<T: PartialEq + Clone>(
    ui: &mut Ui,
    key: impl std::hash::Hash + std::fmt::Debug,
    name: &str,
    cur: &T,
    items: &[(T, String)],
) -> Option<T> {
    let mut out = None;
    let text = items
        .iter()
        .find(|(v, _)| v == cur)
        .map(|(_, l)| l.clone())
        .unwrap_or_default();
    egui::ComboBox::from_id_salt(key)
        .selected_text(text)
        .show_ui(ui, |ui| {
            for (v, l) in items {
                if ui.selectable_label(v == cur, l).clicked() && v != cur {
                    out = Some(v.clone());
                }
            }
        })
        .response
        .accessible_name(name);
    out
}

/// 数の欄 1 行（変えたら数。空は None）
fn num_cell(
    ui: &mut Ui,
    key: egui::Id,
    name: &str,
    cur: Option<f64>,
) -> Option<Result<Option<f64>, String>> {
    let s = cur.map(fmt_num).unwrap_or_default();
    row(ui, name, |ui, _| text_cell(ui, key, name, &s, 80.0))
        .map(|t| lensbench_gui_base::num::parse_num(&t, name))
}

/// 一覧の欄 1 行（[`pick`]）
fn pick_row<T: PartialEq + Clone>(
    ui: &mut Ui,
    key: impl std::hash::Hash + std::fmt::Debug,
    name: &str,
    cur: &T,
    items: &[(T, String)],
) -> Option<T> {
    row(ui, name, |ui, _| pick(ui, key, name, cur, items))
}

/// 要る数（空は誤り）
fn need(x: Result<Option<f64>, String>, name: &str) -> Result<f64, String> {
    x?.ok_or_else(|| trf("{} is empty", &[&name]))
}

/// 光源 i の欄（id・パワーか光束をつなぐ・スペクトル・出方）。変えたら新しい値
pub(super) fn source_rows(ui: &mut Ui, cur: &Lights, i: usize) -> Option<Result<Lights, String>> {
    let (s, key) = (&cur.sources[i], i);
    let cell = |f: &str| egui::Id::unique(("source-cell", key, f));
    let edit = |f: &dyn Fn(&mut LightSource)| {
        let mut l = cur.clone();
        f(&mut l.sources[i]);
        l
    };
    let mut out: Option<Result<Lights, String>> = None;
    let id = row(ui, tr("Id"), |ui, _| {
        text_cell(ui, cell("id"), tr("Source id"), &s.id, 80.0)
    });
    if let Some(t) = id {
        let mut l = cur.clone();
        l.rename(i, &t);
        out = Some(Ok(l));
    }
    let linked = s.from_beam.is_some();
    let items = cur.powers(i);
    if let Some(on) = pick_row(ui, ("source-from", key), tr("Power from"), &linked, &items) {
        let mut l = cur.clone();
        l.set_from_beam(i, on);
        out = Some(Ok(l));
    }
    match &s.from_beam {
        None => {
            if let Some(x) = num_cell(ui, cell("power"), tr("Power [W]"), s.power_w) {
                out = Some(need(x, tr("Power [W]")).map(|w| edit(&|s| s.power_w = Some(w))));
            }
        }
        Some(f) => {
            let beams: Vec<(String, String)> = cur
                .beams
                .iter()
                .map(|b| (b.name.clone(), b.name.clone()))
                .collect();
            if let Some(b) = pick_row(ui, ("source-beam", key), tr("Beam"), &f.beam, &beams) {
                out = Some(Ok(edit(&|s| {
                    if let Some(f) = s.from_beam.as_mut() {
                        f.beam = b.clone();
                    }
                })));
            }
            if let Some(x) = num_cell(ui, cell("loss"), tr("Loss [dB]"), Some(f.loss_db)) {
                out = Some(x.map(|v| {
                    edit(&|s| {
                        if let Some(f) = s.from_beam.as_mut() {
                            f.loss_db = v.unwrap_or(0.0);
                        }
                    })
                }));
            }
            if let Some(x) = num_cell(ui, cell("field"), tr("Field"), Some(f.field as f64)) {
                out = Some(need(x, tr("Field")).and_then(|v| {
                    let v = beam_field(v)?;
                    Ok(edit(&|s| {
                        if let Some(f) = s.from_beam.as_mut() {
                            f.field = v;
                        }
                    }))
                }));
            }
        }
    }
    if s.from_beam.is_none() {
        if let Some(r) = catalog_row(ui, cur, i) {
            out = Some(r);
        }
    }
    if s.catalog.is_some() {
        return out;
    }
    if s.from_beam.is_none() {
        let (kind, items) = SpecKind::of(s);
        if let Some(k) = pick_row(ui, ("source-spec", key), tr("Spectrum"), &kind, &items) {
            out = Some(Ok(edit(&|s| s.spectrum = k.spectrum())));
        }
        if let Some(Spectrum::Gaussian { center_um, fwhm_um }) = &s.spectrum {
            let (c, w) = (*center_um, *fwhm_um);
            if let Some(x) = num_cell(ui, cell("center"), tr("Center [µm]"), Some(c)) {
                out = Some(need(x, tr("Center [µm]")).map(|v| {
                    edit(&|s| {
                        s.spectrum = Some(Spectrum::Gaussian {
                            center_um: v,
                            fwhm_um: w,
                        })
                    })
                }));
            }
            if let Some(x) = num_cell(ui, cell("fwhm"), tr("FWHM [µm]"), Some(w)) {
                out = Some(need(x, tr("FWHM [µm]")).map(|v| {
                    edit(&|s| {
                        s.spectrum = Some(Spectrum::Gaussian {
                            center_um: c,
                            fwhm_um: v,
                        })
                    })
                }));
            }
        }
    }
    let kind = EmKind::of(s.emission.as_ref());
    let kinds = EmKind::choices(s);
    if let Some(k) = pick_row(ui, ("source-em", key), tr("Emission"), &kind, &kinds) {
        out = Some(Ok(edit(&|s| s.emission = k.emission())));
    }
    match &s.emission {
        None => {}
        Some(Emission::Fiber(f)) => {
            let set = |f: Fiber| edit(&|s| s.emission = Some(Emission::Fiber(f.clone())));
            if let Some(x) = num_cell(ui, cell("na"), tr("NA"), f.na) {
                out = Some(x.map(|v| set(fiber_na(f, v))));
            }
            if let Some(x) = num_cell(ui, cell("mfd"), tr("MFD [µm]"), f.mfd_um) {
                out = Some(x.map(|v| set(fiber_mfd(f, v))));
            }
        }
        Some(Emission::Point(law)) => {
            let laws = [
                (PointLaw::Isotropic, tr("Isotropic").to_string()),
                (PointLaw::Lambertian, tr("Lambertian").to_string()),
            ];
            if let Some(v) = pick_row(ui, ("source-law", key), tr("Angular law"), law, &laws) {
                out = Some(Ok(edit(&|s| s.emission = Some(Emission::Point(v)))));
            }
        }
        Some(Emission::Collimated(c)) => {
            let profile = c.profile;
            if let Some(x) = num_cell(ui, cell("dia"), tr("Diameter [mm]"), Some(c.diameter_mm)) {
                out = Some(need(x, tr("Diameter [mm]")).map(|d| {
                    edit(&|s| {
                        s.emission = Some(Emission::Collimated(Collimated {
                            diameter_mm: d,
                            profile,
                        }))
                    })
                }));
            }
            let profiles = [
                (BeamProfile::Gaussian, tr("Gaussian").to_string()),
                (BeamProfile::Flat, tr("Flat").to_string()),
            ];
            if let Some(v) = pick_row(ui, ("source-prof", key), tr("Profile"), &profile, &profiles)
            {
                let d = c.diameter_mm;
                out = Some(Ok(edit(&|s| {
                    s.emission = Some(Emission::Collimated(Collimated {
                        diameter_mm: d,
                        profile: v,
                    }))
                })));
            }
        }
    }
    out
}

/// 光源 i のスペクトル・出方の出どころ（欄の値か、カタログの光源の品の参照）。変えたら新しい値
fn catalog_row(ui: &mut Ui, cur: &Lights, i: usize) -> Option<Result<Lights, String>> {
    use crate::catalog::devices;
    let (s, key) = (&cur.sources[i], i);
    let devs = devices::get(ui);
    let shown = s
        .catalog
        .as_ref()
        .map(|r| (r.vendor.as_str(), r.part.as_str()));
    let found = s
        .catalog
        .as_ref()
        .and_then(|r| devs.find(&r.vendor, &r.part).cloned());
    let mut out = None;
    let mark = |ui: &mut Ui| {
        crate::state_table::mark::mark(
            ui,
            lensbench_gui_model::state_table::Item::Source(s.id.clone()),
        );
    };
    row_marked(ui, tr("Spectrum and emission from"), "", mark, |ui, _| {
        let label = tr("Catalog light source");
        let picked = devices::pick(
            ui,
            ("source-cat", key),
            label,
            &devs,
            false,
            shown,
            Some(tr("Values below")),
        );
        let copy = s.catalog.is_some()
            && found.is_some()
            && ui
                .button(tr("Copy values"))
                .on_hover_text(tr("Writes the item's spectrum and emission into the source to change them (the project no longer refers to the catalog item)"))
                .clicked();
        let mut l = cur.clone();
        let done = match (picked, copy) {
            (Some(Some(d)), _) => {
                l.refer(i, &d);
                Ok(())
            }
            (Some(None), _) | (None, true) => l.unrefer(i, found.as_ref(), !devs.loaded),
            (None, false) => return,
        };
        out = Some(done.map(|()| l));
    });
    if let Some(r) = &s.catalog {
        let weak = theme::weak_text(ui.visuals());
        match &found {
            Some(d) => {
                ui.label(RichText::new(d.summary()).small().color(weak));
            }
            None if devs.loaded => {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    lensbench_gui_model::catalog::not_listed_text(r),
                );
            }
            None => {}
        }
    }
    out
}

/// 光束 k の光源の欄（省くと光源が 1 つならそれ）。変えたら新しい値
pub(super) fn beam_source(ui: &mut Ui, cur: &Lights, k: usize) -> Option<Lights> {
    let b = &cur.beams[k];
    let v = pick(
        ui,
        ("source-of-beam", k),
        tr("Source of the beam"),
        &b.source,
        &cur.choices(),
    );
    if cur.must_choose(k) {
        ui.colored_label(
            ui.visuals().error_fg_color,
            tr("Choose a source: there is more than one"),
        );
    }
    v.map(|v| {
        let mut l = cur.clone();
        l.beams[k].source = v;
        l
    })
}

/// 光束ごとの光源の欄。変えたら新しい値
pub(super) fn beam_rows(ui: &mut Ui, cur: &Lights) -> Option<Lights> {
    let mut out = None;
    for (k, b) in cur.beams.iter().enumerate() {
        if let Some(l) = row(ui, &b.name, |ui, _| beam_source(ui, cur, k)) {
            out = Some(l);
        }
    }
    out
}
