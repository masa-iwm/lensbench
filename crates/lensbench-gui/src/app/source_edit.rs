//! 光源（プロジェクトの `sources`）と光束の光源（`beams` の `source`）を、光量の通し計算のパネルから入れる・直す。
//! 変更は系の値の操作（`set_project` の `sources`・`beams`）で当て、当てる前に光源の検査（`check_sources`）を通す

use super::bom_edit::text_cell;
use super::*;
use lensbench_project::doc_ops::DocOp;
use lensbench_project::light::{
    BeamProfile, Collimated, Emission, Fiber, FromBeam, LightSource, PointLaw, Spectrum,
};
use lensbench_project::Project;

mod catalog_use;

/// 光源と光束の欄にかかわる所だけ（`sources`・`beams`）の写し
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Lights {
    pub sources: Vec<LightSource>,
    pub beams: Vec<lensbench_project::Beam>,
}

impl Lights {
    pub(super) fn of(p: &Project) -> Lights {
        Lights {
            sources: p.sources.clone(),
            beams: p.beams.clone(),
        }
    }

    /// p に入れて光源の検査を通したもの（誤りは文）
    pub(super) fn checked(&self, p: &Project) -> Result<Lights, String> {
        let mut q = p.clone();
        q.sources = self.sources.clone();
        q.beams = self.beams.clone();
        q.check_sources().map_err(|e| e.to_string())?;
        Ok(self.clone())
    }

    /// 系の値にする操作（空の並びは項目を消す）
    pub(super) fn ops(&self) -> Vec<DocOp> {
        let val = |v: Value| match &v {
            Value::Array(a) if a.is_empty() => Value::Null,
            _ => v,
        };
        let mut fields = Map::new();
        fields.insert(
            "sources".into(),
            val(serde_json::to_value(&self.sources).unwrap_or(Value::Null)),
        );
        fields.insert(
            "beams".into(),
            val(serde_json::to_value(&self.beams).unwrap_or(Value::Null)),
        );
        vec![DocOp::SetProject { fields }]
    }

    /// 光源を 1 つ足す（id は空いている `S1`・`S2`…、1 mW、系の波長と開口）
    pub(super) fn add(&mut self) {
        let id = (1..)
            .map(|k| format!("S{k}"))
            .find(|id| !self.sources.iter().any(|s| &s.id == id))
            .unwrap_or_default();
        self.sources.push(LightSource {
            id,
            catalog: None,
            power_w: Some(1e-3),
            from_beam: None,
            spectrum: None,
            emission: None,
        });
    }

    /// i 番目の光源を消す（それを指す光束は光源を選ばない形に戻す）
    pub(super) fn remove(&mut self, i: usize) {
        let id = self.sources.remove(i).id;
        for b in &mut self.beams {
            if b.source.as_deref() == Some(id.as_str()) {
                b.source = None;
            }
        }
    }

    /// i 番目の光源の id を替える（それを指す光束も付け替える）
    pub(super) fn rename(&mut self, i: usize, to: &str) {
        let from = std::mem::replace(&mut self.sources[i].id, to.to_string());
        for b in &mut self.beams {
            if b.source.as_deref() == Some(from.as_str()) {
                b.source = Some(to.to_string());
            }
        }
    }

    /// i 番目の光源のパワーの決め方を替える（光束をつなぐなら最初の光束から、出方はファイバー、スペクトルは元の光束）
    pub(super) fn set_from_beam(&mut self, i: usize, on: bool) {
        let first = self.beams.first().map(|b| b.name.clone());
        let s = &mut self.sources[i];
        match (on, first) {
            (true, Some(beam)) => {
                s.power_w = None;
                s.from_beam = Some(FromBeam {
                    beam,
                    loss_db: 0.0,
                    field: 1,
                });
                s.spectrum = None;
                if !matches!(s.emission, Some(Emission::Fiber(_))) {
                    s.emission = Some(Emission::Fiber(Fiber {
                        na: Some(0.1),
                        mfd_um: None,
                    }));
                }
            }
            (false, _) => {
                s.from_beam = None;
                s.power_w = Some(1e-3);
            }
            (true, None) => {}
        }
    }
}

/// 出方の種類（欄の選び）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EmKind {
    Aperture,
    Fiber,
    Point,
    Collimated,
}

impl EmKind {
    const ALL: [EmKind; 4] = [
        EmKind::Aperture,
        EmKind::Fiber,
        EmKind::Point,
        EmKind::Collimated,
    ];
    fn of(e: Option<&Emission>) -> EmKind {
        match e {
            None => EmKind::Aperture,
            Some(Emission::Fiber(_)) => EmKind::Fiber,
            Some(Emission::Point(_)) => EmKind::Point,
            Some(Emission::Collimated(_)) => EmKind::Collimated,
        }
    }
    fn label(self) -> &'static str {
        match self {
            EmKind::Aperture => tr("System aperture"),
            EmKind::Fiber => tr("Fiber end"),
            EmKind::Point => tr("Point source"),
            EmKind::Collimated => tr("Collimated"),
        }
    }
    /// この種類の出方の初めの値
    fn emission(self) -> Option<Emission> {
        match self {
            EmKind::Aperture => None,
            EmKind::Fiber => Some(Emission::Fiber(Fiber {
                na: Some(0.1),
                mfd_um: None,
            })),
            EmKind::Point => Some(Emission::Point(PointLaw::Isotropic)),
            EmKind::Collimated => Some(Emission::Collimated(Collimated {
                diameter_mm: 1.0,
                profile: BeamProfile::Gaussian,
            })),
        }
    }
}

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

/// 数の欄（変えたら数。空は None）
fn num_cell(
    ui: &mut Ui,
    key: egui::Id,
    name: &str,
    cur: Option<f64>,
    w: f32,
) -> Option<Result<Option<f64>, String>> {
    let s = cur.map(fmt_num).unwrap_or_default();
    // 単位も見えるように、欄の名前を前に出す
    ui.label(name);
    text_cell(ui, key, name, &s, w).map(|t| lensbench_gui_kit::widgets::parse_num(&t, name))
}

/// 要る数（空は誤り）
fn need(x: Result<Option<f64>, String>, name: &str) -> Result<f64, String> {
    x?.ok_or_else(|| trf("{} is empty", &[&name]))
}

impl Core {
    /// 光量の通し計算のパネルの「光源」の欄（プロジェクトの `sources` と、光束ごとの光源）
    pub(super) fn source_edit_ui(&mut self, ui: &mut Ui, id: u64) {
        // 文書の正から読む（組合せは光源を持たない）。読めなければ欄を出さない
        let p = self.d.doc.truth();
        let cur = Lights::of(&p);
        let mut new: Option<Result<Lights, String>> = None;
        egui::CollapsingHeader::new(tr("Light sources"))
            .id_salt(("source-edit", id))
            .default_open(cur.sources.is_empty())
            .show(ui, |ui| {
                ui.label(
                    RichText::new(tr(
                        "Saved in the project's sources. A beam uses its source, or the only source",
                    ))
                    .small()
                    .color(theme::weak_text(ui.visuals())),
                );
                for i in 0..cur.sources.len() {
                    ui.separator();
                    if let Some(r) = source_rows(ui, (id, i), &cur, i) {
                        new = Some(r);
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button(tr("Add source")).clicked() {
                        let mut l = cur.clone();
                        l.add();
                        new = Some(Ok(l));
                    }
                    let devs = crate::catalog::devices::get(ui);
                    let label = tr("Add a catalog light source");
                    if let Some(Some(d)) = crate::catalog::devices::pick(ui, ("source-add-cat", id), label, &devs, false, None, Some(label)) {
                        let mut l = cur.clone();
                        l.add_catalog(&d);
                        new = Some(Ok(l));
                    }
                });
                if cur.beams.is_empty() && cur.sources.len() > 1 {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        tr("A project without beams uses its only source: keep one source, or add beams and choose their sources"),
                    );
                }
                if !cur.beams.is_empty() && !cur.sources.is_empty() {
                    ui.separator();
                    if let Some(l) = beam_rows(ui, id, &cur) {
                        new = Some(Ok(l));
                    }
                }
            });
        match new.map(|r| r.and_then(|l| l.checked(&p))) {
            // 組み直しで解析も回り直す
            Some(Ok(l)) => self.msgs.push(Msg::DocOps(l.ops())),
            Some(Err(e)) => self.fail(e),
            None => {}
        }
    }
}

/// 光源 i の欄（id・パワーか光束をつなぐ・スペクトル・出方・消す）。変えたら新しい値
fn source_rows(
    ui: &mut Ui,
    key: (u64, usize),
    cur: &Lights,
    i: usize,
) -> Option<Result<Lights, String>> {
    let s = &cur.sources[i];
    let cell = |f: &str| egui::Id::unique(("source-cell", key, f));
    let edit = |f: &dyn Fn(&mut LightSource)| {
        let mut l = cur.clone();
        f(&mut l.sources[i]);
        l
    };
    let mut out: Option<Result<Lights, String>> = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Id"));
        if let Some(t) = text_cell(ui, cell("id"), tr("Source id"), &s.id, 80.0) {
            let mut l = cur.clone();
            l.rename(i, &t);
            out = Some(Ok(l));
        }
        let linked = s.from_beam.is_some();
        let mut items = vec![(false, tr("Power").to_string())];
        // カタログの品の光源は光束から取れない（スペクトル・出方が品のもの）
        if !cur.beams.is_empty() && s.catalog.is_none() {
            items.push((true, tr("From a beam").to_string()));
        }
        if let Some(on) = pick(ui, ("source-from", key), tr("Power from"), &linked, &items) {
            let mut l = cur.clone();
            l.set_from_beam(i, on);
            out = Some(Ok(l));
        }
        match &s.from_beam {
            None => {
                if let Some(x) = num_cell(ui, cell("power"), tr("Power [W]"), s.power_w, 70.0) {
                    out = Some(need(x, tr("Power [W]")).map(|w| edit(&|s| s.power_w = Some(w))));
                }
            }
            Some(f) => {
                let beams: Vec<(String, String)> = cur
                    .beams
                    .iter()
                    .map(|b| (b.name.clone(), b.name.clone()))
                    .collect();
                if let Some(b) = pick(ui, ("source-beam", key), tr("Beam"), &f.beam, &beams) {
                    out = Some(Ok(edit(&|s| {
                        if let Some(f) = s.from_beam.as_mut() {
                            f.beam = b.clone();
                        }
                    })));
                }
                if let Some(x) = num_cell(ui, cell("loss"), tr("Loss [dB]"), Some(f.loss_db), 50.0)
                {
                    out = Some(x.map(|v| {
                        edit(&|s| {
                            if let Some(f) = s.from_beam.as_mut() {
                                f.loss_db = v.unwrap_or(0.0);
                            }
                        })
                    }));
                }
                if let Some(x) =
                    num_cell(ui, cell("field"), tr("Field"), Some(f.field as f64), 30.0)
                {
                    out = Some(need(x, tr("Field")).and_then(|v| {
                        if v.fract() != 0.0 || v < 1.0 {
                            return Err(trf("Field {} (a number from 1)", &[&fmt_num(v)]));
                        }
                        Ok(edit(&|s| {
                            if let Some(f) = s.from_beam.as_mut() {
                                f.field = v as usize;
                            }
                        }))
                    }));
                }
            }
        }
        if ui.button(tr("Remove")).clicked() {
            let mut l = cur.clone();
            l.remove(i);
            out = Some(Ok(l));
        }
    });
    if s.from_beam.is_none() {
        if let Some(r) = catalog_row(ui, key, cur, i) {
            out = Some(r);
        }
    }
    if s.catalog.is_some() {
        return out;
    }
    if s.from_beam.is_none() {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Spectrum"));
            let kind = match &s.spectrum {
                None => 0,
                Some(Spectrum::Gaussian { .. }) => 1,
                Some(Spectrum::Table(_)) => 2,
                Some(Spectrum::Nominal { .. }) => 3,
            };
            let mut items = vec![
                (0, tr("System wavelengths").to_string()),
                (1, tr("Gaussian").to_string()),
            ];
            if let Some(Spectrum::Table(t)) = &s.spectrum {
                items.push((2, trf("Table ({} points)", &[&t.len()])));
            }
            if let Some(Spectrum::Nominal { center_um, .. }) = &s.spectrum {
                items.push((3, trf("Nominal {} µm (no width)", &[&fmt_num(*center_um)])));
            }
            if let Some(k) = pick(ui, ("source-spec", key), tr("Spectrum"), &kind, &items) {
                out = Some(Ok(edit(&|s| {
                    s.spectrum = (k == 1).then_some(Spectrum::Gaussian {
                        center_um: 0.55,
                        fwhm_um: 0.01,
                    });
                })));
            }
            if let Some(Spectrum::Gaussian { center_um, fwhm_um }) = &s.spectrum {
                let (c, w) = (*center_um, *fwhm_um);
                if let Some(x) = num_cell(ui, cell("center"), tr("Center [µm]"), Some(c), 60.0) {
                    out = Some(need(x, tr("Center [µm]")).map(|v| {
                        edit(&|s| {
                            s.spectrum = Some(Spectrum::Gaussian {
                                center_um: v,
                                fwhm_um: w,
                            })
                        })
                    }));
                }
                if let Some(x) = num_cell(ui, cell("fwhm"), tr("FWHM [µm]"), Some(w), 60.0) {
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
        });
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Emission"));
        let kind = EmKind::of(s.emission.as_ref());
        let kinds: Vec<(EmKind, String)> = EmKind::ALL
            .iter()
            .filter(|k| s.from_beam.is_none() || **k == EmKind::Fiber)
            .map(|k| (*k, k.label().to_string()))
            .collect();
        if let Some(k) = pick(ui, ("source-em", key), tr("Emission"), &kind, &kinds) {
            out = Some(Ok(edit(&|s| s.emission = k.emission())));
        }
        match &s.emission {
            None => {}
            Some(Emission::Fiber(f)) => {
                let set = |na: Option<f64>, mfd: Option<f64>| {
                    edit(&|s| s.emission = Some(Emission::Fiber(Fiber { na, mfd_um: mfd })))
                };
                // NA と MFD はどちらか一方: 片方を入れたら、もう片方は消す
                if let Some(x) = num_cell(ui, cell("na"), tr("NA"), f.na, 50.0) {
                    out = Some(x.map(|v| set(v, if v.is_some() { None } else { f.mfd_um })));
                }
                if let Some(x) = num_cell(ui, cell("mfd"), tr("MFD [µm]"), f.mfd_um, 50.0) {
                    out = Some(x.map(|v| set(if v.is_some() { None } else { f.na }, v)));
                }
            }
            Some(Emission::Point(law)) => {
                let laws = [
                    (PointLaw::Isotropic, tr("Isotropic").to_string()),
                    (PointLaw::Lambertian, tr("Lambertian").to_string()),
                ];
                if let Some(v) = pick(ui, ("source-law", key), tr("Angular law"), law, &laws) {
                    out = Some(Ok(edit(&|s| s.emission = Some(Emission::Point(v)))));
                }
            }
            Some(Emission::Collimated(c)) => {
                let profile = c.profile;
                if let Some(x) = num_cell(
                    ui,
                    cell("dia"),
                    tr("Diameter [mm]"),
                    Some(c.diameter_mm),
                    50.0,
                ) {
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
                if let Some(v) = pick(ui, ("source-prof", key), tr("Profile"), &profile, &profiles)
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
    });
    out
}

/// 光源 i のスペクトル・出方の出どころ（欄の値か、カタログの光源の品の参照）。変えたら新しい値
fn catalog_row(
    ui: &mut Ui,
    key: (u64, usize),
    cur: &Lights,
    i: usize,
) -> Option<Result<Lights, String>> {
    use crate::catalog::devices;
    let s = &cur.sources[i];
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
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Spectrum and emission from"));
        let label = tr("Catalog light source");
        let picked = devices::pick(ui, ("source-cat", key), label, &devs, false, shown, Some(tr("Values below")));
        let copy = s.catalog.is_some()
            && found.is_some()
            && ui
                .button(tr("Copy values"))
                .on_hover_text(tr("Writes the item's spectrum and emission into the source to change them (the project no longer refers to the catalog item)"))
                .clicked();
        let mut l = cur.clone();
        let t = &mut l.sources[i];
        match (picked, copy) {
            (Some(Some(d)), _) => {
                let max = d.light.as_ref().and_then(|x| x.power_max_w);
                t.catalog = Some(lensbench_project::PartRef {
                    vendor: d.vendor.clone(),
                    part: d.part.clone(),
                });
                t.spectrum = None;
                t.emission = None;
                t.power_w = Some(match (t.power_w, max) {
                    (Some(p), Some(m)) => p.min(m),
                    (Some(p), None) => p,
                    (None, m) => m.map_or(1e-3, |m| m.min(1e-3)),
                });
            }
            // 参照を外す: 品のスペクトル・出方を写す（品が一覧に無ければ系の波長・開口に戻す）
            (Some(None), _) | (None, true) => {
                t.catalog = None;
                if let Some(x) = found.as_ref().and_then(|d| d.light.as_ref()) {
                    t.spectrum = Some(x.spectrum.clone());
                    t.emission = x.emission.clone();
                }
            }
            (None, false) => return,
        }
        out = Some(Ok(l));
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
                    trf("{} {} is not in the catalogs (add its catalog folder in File > Catalog folders…)", &[&r.vendor, &r.part]),
                );
            }
            None => {}
        }
    }
    out
}

/// 光束ごとの光源の欄（省くと光源が 1 つならそれ）。変えたら新しい値
fn beam_rows(ui: &mut Ui, id: u64, cur: &Lights) -> Option<Lights> {
    let mut out = None;
    let mut items = vec![(None, tr("Only source").to_string())];
    items.extend(
        cur.sources
            .iter()
            .map(|s| (Some(s.id.clone()), s.id.clone())),
    );
    // 光源が 2 つ以上なら、光束ごとに選ばないと解析が誤りにする
    let must = cur.sources.len() > 1;
    egui::Grid::new(("source-beams", id)).show(ui, |ui| {
        ui.label(RichText::new(tr("Beam")).strong());
        ui.label(RichText::new(tr("Source")).strong());
        ui.end_row();
        for (k, b) in cur.beams.iter().enumerate() {
            ui.label(&b.name);
            if let Some(v) = pick(
                ui,
                ("source-of-beam", id, k),
                tr("Source of the beam"),
                &b.source,
                &items,
            ) {
                let mut l = cur.clone();
                l.beams[k].source = v;
                out = Some(l);
            }
            if must && b.source.is_none() {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    tr("Choose a source: there is more than one"),
                );
            }
            ui.end_row();
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Project {
        let f = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/projects/P6_states_focus_group.json"
        );
        let mut v: Value = std::fs::read_to_string(f)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        v["sources"] = json!([{"id": "a", "power_w": 0.01}]);
        v["beams"] = json!([{"name": "s", "source": "a"}, {"name": "r"}]);
        serde_json::from_value(v).unwrap_or_else(|e| panic!("{e}"))
    }

    fn lights() -> Lights {
        Lights::of(&project())
    }

    #[test]
    fn rename_and_remove_follow_the_beams() {
        let mut l = lights();
        l.rename(0, "laser");
        assert_eq!(l.beams[0].source.as_deref(), Some("laser"));
        l.add();
        assert_eq!(l.sources[1].id, "S1");
        l.remove(0);
        assert_eq!((l.sources.len(), l.beams[0].source.clone()), (1, None));
    }

    #[test]
    fn linking_a_beam_makes_a_fiber_without_its_own_spectrum() {
        let mut l = lights();
        l.sources[0].spectrum = Some(Spectrum::Gaussian {
            center_um: 0.84,
            fwhm_um: 0.02,
        });
        l.add();
        l.set_from_beam(1, true);
        let s = &l.sources[1];
        assert_eq!(
            (s.power_w, s.from_beam.as_ref().map(|f| f.beam.as_str())),
            (None, Some("s"))
        );
        assert!(matches!(s.emission, Some(Emission::Fiber(_))));
        // 元の光束 s の光源 a がファイバーでないので、検査が誤りにする
        let p = project();
        assert!(l.checked(&p).is_err());
        l.sources[0].emission = EmKind::Fiber.emission();
        assert!(l.checked(&p).is_ok(), "{:?}", l.checked(&p));
        // 空の並びは項目を消す
        let ops = Lights {
            sources: vec![],
            beams: vec![],
        }
        .ops();
        let DocOp::SetProject { fields } = &ops[0] else {
            panic!("{ops:?}")
        };
        assert_eq!(
            (&fields["sources"], &fields["beams"]),
            (&Value::Null, &Value::Null)
        );
    }
}
