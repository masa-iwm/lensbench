//! 系の設定: 文書の開口・視野・波長と重み・エイミング・物体距離・絞りの位置・アフォーカルなど。
//!
//! 値はプロジェクトファイル（lensbench-project）の項目で、名前（serde）はプロジェクトファイルと同じ。

use egui::{Color32, RichText, Ui};
use lensbench_docedit::sys_parts::SysParts;

use crate::coat_defs::SysTables;
use lensbench_docedit::sys_parts::SysHead;
use lensbench_gui_base::argform::{flatten, ArgSpec};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::theme;

pub(crate) mod form;
mod glass_tpl;
mod macros;
mod sensor_ref;
/// 系の設定の値と組合せの系の値（画面に依らない所は lensbench-docedit）
pub(crate) use lensbench_docedit::sysset::*;

/// 系の設定の窓が描く文書の写し
type SysWin = lensbench_docedit::sys_doc::SysDoc;

/// 浮動開口の欄の説明
pub(crate) const FLOATING_CLIP_HINT: &str = "Floating apertures (FLAP in .zmx etc.). Uncheck to ignore semi-diameters (to compare with models that do not clip at semi-diameters)";

/// 機構部品の欄の説明
pub(crate) const MECH_CLIP_HINT: &str = "Rays leaving the bores of the mechanical parts (tubes, cage plates, mounts) are vignetted in all analyses and stop at the part in the layout. Uncheck to see the vignetting only in the mechanical vignetting analysis; the layout then draws the rays faint after the part";

/// 系の設定の節（目次の並び）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) enum Sec {
    #[default]
    Aperture,
    Fields,
    Waves,
    Env,
    Catalogs,
    Detector,
    Other,
    /// 見るパラメータ（文書の値ではなく、作業の様子。[`crate::app`] が描く）
    Params,
}

impl Sec {
    const ALL: [Sec; 8] = [
        Sec::Aperture,
        Sec::Fields,
        Sec::Waves,
        Sec::Env,
        Sec::Catalogs,
        Sec::Detector,
        Sec::Other,
        Sec::Params,
    ];

    fn name(self) -> &'static str {
        match self {
            Sec::Aperture => tr("Aperture and stop"),
            Sec::Fields => tr("Fields"),
            Sec::Waves => tr("Wavelengths"),
            Sec::Env => tr("Environment"),
            Sec::Catalogs => tr("Catalogs and coatings"),
            Sec::Detector => tr("Detector"),
            Sec::Other => tr("Other"),
            Sec::Params => tr("Parameters"),
        }
    }
}

fn goto_id() -> egui::Id {
    egui::Id::unique("lensbench-sysset-goto")
}

/// 次に描くとき、節 s を開いて頭まで送る
pub(crate) fn goto(ctx: &egui::Context, s: Sec) {
    ctx.data_mut(|d| d.insert_temp(goto_id(), s));
}

/// 頭の目次: 押すとその節へ
pub(crate) fn toc(ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 2.0);
        for s in Sec::ALL {
            let b = ui
                .small_button(s.name())
                .accessible_name(trf("Go to {}", &[&s.name()]));
            if b.clicked() {
                goto(ui.ctx(), s);
            }
        }
    });
}

/// 1 つの節（見出しでたためる）
pub(crate) fn section(ui: &mut Ui, s: Sec, body: impl FnOnce(&mut Ui)) {
    section_as(ui, s, s.name().to_string(), true, body);
}

/// 見出しの字と、初めに開いているかを決める節
fn section_as(ui: &mut Ui, s: Sec, head: String, open: bool, body: impl FnOnce(&mut Ui)) {
    let here = ui.data(|d| d.get_temp::<Sec>(goto_id())) == Some(s);
    if here {
        ui.data_mut(|d| d.remove_temp::<Sec>(goto_id()));
    }
    ui.add_space(4.0);
    let r = egui::CollapsingHeader::new(RichText::new(head).strong())
        .id_salt(("sysset", s))
        .default_open(open)
        .open(here.then_some(true))
        .show_unindented(ui, body);
    if here {
        r.header_response.scroll_to_me(Some(egui::Align::Min));
    }
}

/// 系の設定の欄。cats はガラスのフォルダにある AGF の名前（ガラスカタログの候補）。状態を選んでいれば、
/// その状態だけの値（開口・視野・波長・物体距離・エイミング・アフォーカル）にもできる
/// 最後に置く検出器（組み込みのカメラと、拡張が足した検出器のブロック）
fn detector_ui(
    ui: &mut Ui,
    det: &mut Option<crate::combo::DetectorBlock>,
    blocked: Option<&'static str>,
    id: egui::Id,
) {
    let kinds = crate::ext::detectors();
    if kinds.is_empty() && det.is_none() {
        return;
    }
    let head = match det.as_ref().and_then(|d| crate::ext::detector(&d.kind)) {
        Some(d) => format!("{} ({})", tr("Detector"), tr(d.object.title)),
        None => tr("Detector").to_string(),
    };
    section_as(ui, Sec::Detector, head, det.is_some(), |ui| {
        let weak = theme::weak_text(ui.visuals());
        let cur = det.as_ref().map(|d| d.kind.clone());
        ui.horizontal_wrapped(|ui| {
            if ui.selectable_label(cur.is_none(), tr("Off")).clicked() {
                *det = None;
            }
            for d in &kinds {
                if ui
                    .selectable_label(cur.as_deref() == Some(d.kind), tr(d.object.title))
                    .clicked()
                    && cur.as_deref() != Some(d.kind)
                {
                    *det = Some(crate::combo::new_detector(d.kind));
                }
            }
        });
        ui.label(
            RichText::new(tr(
                "Detector block at the image surface (the last block of the project; the last air is the distance to the detector). Empty fields use the defaults",
            ))
            .small()
            .color(weak),
        );
        // 並びの終わりが分岐のある BS・合流なら、検出器は置かれない（状態の行の短い文だけでは分かりにくい）
        if let Some(b) = blocked {
            ui.colored_label(theme::error(ui.visuals()), tr(b));
        }
        let Some(d) = det.as_mut() else {
            return;
        };
        if d.kind == "camera" {
            ui.label(
                RichText::new(tr(
                    "The camera starts with placeholder values: choose a catalog camera, or set those of your camera under Sensor",
                ))
                .small()
                .color(weak),
            );
        }
        let Some(kind) = crate::ext::detector(&d.kind) else {
            ui.label(trf(
                "Detector {} is not available in this build (its settings are kept)",
                &[&d.kind],
            ));
            return;
        };
        // センサはカタログのカメラの参照にもできる（参照ならセンサの欄は出さない）
        let is_ref = crate::ext::takes_sensor(&d.kind)
            && sensor_ref::ui(ui, &d.id, &mut d.params, id.with("sensor_ref"));
        let shown = |p: &serde_json::Map<String, serde_json::Value>| {
            let mut p = p.clone();
            if is_ref {
                p.remove("sensor");
            }
            flatten(&serde_json::Value::Object(p))
        };
        // 欄の文字は下書き（打ちかけの値を持つ）。ブロックが外で変わったら（元に戻す・開き直し）作り直し、
        // 読める値になったときだけブロックに書く
        let did = id.with("detector_draft");
        let mut draft: DetectorDraft = ui.data(|m| m.get_temp(did)).unwrap_or_default();
        if draft.kind != d.kind || draft.params != d.params {
            draft = DetectorDraft {
                kind: d.kind.clone(),
                params: d.params.clone(),
                vals: shown(&d.params),
                err: None,
            };
        }
        let vals0 = draft.vals.clone();
        let mut specs = crate::argform::object_specs(&kind.object, None);
        if is_ref {
            specs.retain(|s| !s.name.starts_with("sensor."));
        }
        let mut done = vec![false; specs.len()];
        let mut groups: Vec<(&str, Vec<&ArgSpec>)> = Vec::new();
        for (prefix, title) in kind.object.groups {
            let g: Vec<usize> = (0..specs.len())
                .filter(|&k| !done[k] && specs[k].name.starts_with(prefix))
                .collect();
            for &k in &g {
                done[k] = true;
            }
            groups.push((title, g.into_iter().map(|k| &specs[k]).collect()));
        }
        let rest: Vec<&ArgSpec> = (0..specs.len())
            .filter(|&k| !done[k])
            .map(|k| &specs[k])
            .collect();
        if !rest.is_empty() {
            groups.push(("", rest));
        }
        for (title, g) in groups {
            if g.is_empty() {
                continue;
            }
            egui::CollapsingHeader::new(if title.is_empty() {
                tr("Others")
            } else {
                tr(title)
            })
            .id_salt(id.with(("detector_group", title)))
            .show(ui, |ui| {
                crate::argform::form(ui, ("detector", title), &g, &mut draft.vals);
            });
        }
        draft.vals.retain(|_, t| !t.trim().is_empty());
        if draft.vals != vals0 {
            match crate::ext::detector_json(&d.kind, &draft.vals) {
                Some(Ok(serde_json::Value::Object(mut m))) => {
                    // 参照のセンサは欄に無いので、ブロックの値を残す
                    if let Some(r) = d.params.get("sensor").filter(|_| is_ref) {
                        m.insert("sensor".into(), r.clone());
                    }
                    d.params = m.clone();
                    draft.params = m;
                    draft.err = None;
                }
                Some(Err(e)) => draft.err = Some(e),
                _ => {}
            }
        }
        if let Some(e) = &draft.err {
            ui.colored_label(
                theme::error(ui.visuals()),
                trf("Detector settings: {}", &[e]),
            );
        }
        ui.data_mut(|m| m.insert_temp(did, draft));
    });
}

/// 検出器の欄の下書き（[`detector_ui`]）: 種類・書いたときのブロックの項目・欄の文字・読めなかった誤り
#[derive(Clone, Default)]
struct DetectorDraft {
    kind: String,
    params: serde_json::Map<String, serde_json::Value>,
    vals: std::collections::BTreeMap<String, String>,
    err: Option<String>,
}

pub(crate) fn ui(ui: &mut Ui, c: &mut SysWin, cats: &[String], tables: &mut SysTables) {
    let Some(n) = c.active_state().map(str::to_string) else {
        base_body(ui, c, cats, tables);
        return;
    };
    let weak = theme::weak_text(ui.visuals());
    let mut own = c.state_has_sys(&n);
    let r = ui
        .checkbox(&mut own, trf("Use values for state {} only", &[&n]))
        .on_hover_text(tr(
            "Change the aperture, fields, wavelengths, object distance, telecentricity, aiming and afocal mode for this state only (stop position and glass catalogs are shared by all states)",
        ));
    if r.changed() {
        c.set_state_has_sys(&n, own);
    }
    let Some(snap) = c.state_snap(&n) else {
        ui.label(
            RichText::new(trf("State {} uses the base values too", &[&n]))
                .small()
                .color(weak),
        );
        ui.add_space(4.0);
        base_body(ui, c, cats, tables);
        return;
    };
    // 状態の値を当てた写しで編集し、状態の値と、ほかの（共通の）項目の変更を戻す
    let base = c.snap();
    let mut t = c.clone();
    t.apply_snap(&snap);
    body(ui, &mut t, cats, tables);
    let edited = t.snap();
    t.apply_snap(&base);
    t.set_state_snap(&n, &edited);
    if t != *c {
        *c = t;
    }
}

/// 基本の値の欄。状態の値のうち基本と同じものは付いていき、視野・波長を足す・消す・入れ替えたら状態で変えた点も同じ点に付いていく
fn base_body(ui: &mut Ui, c: &mut SysWin, cats: &[String], tables: &mut SysTables) {
    let before = c.any_state_sys().then(|| c.snap());
    body(ui, c, cats, tables);
    if let Some(b) = before {
        c.base_sys_changed(&b);
    }
}

/// 組合せだけの項目（絞りの径と位置・物体・最初の空気）を共通の欄に差し込む
struct ComboExtra<'a>(&'a mut SysWin, &'a mut SourceWaves);

impl form::Extra for ComboExtra<'_> {
    fn aperture_rows(&mut self, ui: &mut Ui, f: &mut form::SysForm) {
        let c = &*self.0;
        // 前に自動で置く絞りの径（EPD は入射瞳径の欄が兼ねる。絞りが要素なら要素の半径）
        if f.aperture != ApertureKind::Epd && c.lead_stop() {
            let lbl = ui.label(if f.aperture == ApertureKind::Float {
                tr("Stop diameter [mm]")
            } else {
                tr("Stop diameter (drawing only) [mm]")
            });
            // 欄の値（f）を変える。c を直接変えると後の apply_to で戻る
            ui.add(
                lensbench_gui_kit::widgets::Num::new(&mut f.epd)
                    .range(1e-3..=1e4)
                    .max_decimals(4),
            )
            .labelled_by(lbl.id);
            ui.end_row();
        }
    }

    fn after_aperture(&mut self, ui: &mut Ui, f: &form::SysForm) {
        if !self.0.sys().sources.is_empty() {
            self.1.aperture_ui(ui);
        }
        let c = &mut *self.0;
        let weak = theme::weak_text(ui.visuals());
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr("Aperture stop")).strong());
            crate::state_table::mark::mark(ui, crate::state_table::Item::Stop);
            match c.stop_at() {
                StopAt::Lead => {
                    ui.label(tr("Before the first element (automatic)"));
                    // ソルブ・ピックアップで決まる間隔は今の値だけ（レイアウトの寸法と同じ）
                    match crate::combo::SolvedGap::current(ui.ctx(), crate::combo::STOP_GAP) {
                        Some(sv) => sv.show(ui, tr("Gap")),
                        None => {
                            let lbl = ui.label(tr("Gap"));
                            let mut t = c.stop_gap();
                            ui.add(
                                lensbench_gui_kit::widgets::Num::new(&mut t)
                                    .range(0.0..=1e5)
                                    .suffix(" mm"),
                            ).labelled_by(lbl.id);
                            if t != c.stop_gap() {
                                c.set_stop_gap(t);
                            }
                        }
                    }
                    if ui
                        .button(tr("Make the stop an element"))
                        .on_hover_text(tr(
                            "Put a \"Stop\" element at the head of the sequence. Drag it in the figure to move it anywhere",
                        ))
                        .clicked()
                    {
                        c.make_stop_element();
                    }
                }
                StopAt::Pick(k) => {
                    let label = c.stop_label(k);
                    ui.label(trf("Element {}: \"{}\"", &[&(k + 1), &label]));
                }
                StopAt::Many(ks) => {
                    let s: Vec<String> = ks.iter().map(|k| (k + 1).to_string()).collect();
                    ui.label(
                        RichText::new(trf("Elements {} (keep only one)", &[&s.join(", ")]))
                            .color(lensbench_gui_kit::theme::error(ui.visuals())),
                    );
                }
                StopAt::Off => {
                    ui.label(
                        RichText::new(tr("None on this path (put one on each arm of the beam splitter)"))
                            .color(lensbench_gui_kit::theme::error(ui.visuals())),
                    );
                }
            }
        });
        ui.label(
            RichText::new(tr(
                "Place a \"Stop\" from the structure tree (＋) anywhere in the sequence to set the stop there. Without one, a stop is placed automatically before the first element.",
            ))
            .small()
            .color(weak),
        );
        if f.aperture == ApertureKind::Float && !c.lead_stop() {
            ui.label(
                RichText::new(tr("The aperture is set by the stop element's radius"))
                    .small()
                    .color(weak),
            );
        }
    }

    fn option_rows(&mut self, ui: &mut Ui) {
        let c = &mut *self.0;
        ui.horizontal(|ui| {
            ui.label(tr("Object"));
            crate::state_table::mark::sys(ui, crate::state_table::SysQ::ObjDist);
        });
        ui.horizontal(|ui| {
            let mut finite = c.sys().object_distance.is_some();
            ui.radio_value(&mut finite, false, tr("Infinity"));
            ui.radio_value(&mut finite, true, tr("Finite"));
            match (finite, c.sys().object_distance) {
                (true, None) => c.sys_mut().object_distance = Some(100.0),
                (false, Some(_)) => c.sys_mut().object_distance = None,
                _ => {}
            }
            if let Some(mut d) = c.sys().object_distance {
                ui.add(
                    lensbench_gui_kit::widgets::Num::new(&mut d)
                        .range(0.0..=1e9)
                        .max_decimals(4)
                        .suffix(" mm"),
                )
                .on_hover_text(tr(
                    "From the object surface to the first element (or the leading stop)",
                ));
                if c.sys().object_distance != Some(d) {
                    c.sys_mut().object_distance = Some(d);
                }
            }
        });
        ui.end_row();
        crate::combo_tree::lead_air_row(ui, c);
    }

    fn after_waves(&mut self, ui: &mut Ui, f: &mut form::SysForm) {
        if !self.0.sys().sources.is_empty() {
            self.1.ui(ui, f);
        }
    }

    fn telecentric(&self) -> bool {
        self.0.sys().object_distance.is_some()
    }
}

/// 系の設定の「光源から」: 光束の光源のスペクトル × 検出器の QE から波長と重みを作る（serve の `waves_from_source`）。
/// 返事の波長は次の画面で欄に入れ、ほかの欄と同じく文書に当てる（状態だけの値を使う状態ではその状態に）
#[derive(Debug, Default)]
pub(crate) struct SourceWaves {
    /// 頼む params（App が serve へ）
    pub(crate) want: Option<serde_json::Value>,
    /// 頼んで返事を待っている
    pub(crate) busy: bool,
    /// 届いた波長と主波長（次の画面で欄に入れる）
    pub(crate) got: Option<(Vec<Wave>, usize)>,
    /// 最後の返事の注意か誤り
    pub(crate) notes: Option<Result<Vec<String>, String>>,
    /// 作る波長の数（None は 5）
    count: Option<usize>,
    /// 「開口を光源から」（serve の aperture_from_source）
    pub(crate) ap: OpsReq,
    /// 開口を遠視野の 1/e² の NA の何倍にするか（None は 1）
    ap_scale: Option<f64>,
    /// 「カメラに合わせる」（serve の fit_camera）
    pub(crate) cam: OpsReq,
    /// マウントの面にする要素の id（None はフランジバックを合わせない）
    cam_mount: Option<String>,
    /// センサの前の板（カバーガラス・IRCF など）を足すか（None は足す）
    cam_window: Option<bool>,
    /// 合わせた値が今の光源・カメラに合っているか（serve の fit_check の `checks`。None はまだ・印が無い）
    pub(crate) check: Option<Vec<serde_json::Value>>,
    /// check を頼んだ文書の版
    pub(crate) check_rev: Option<u64>,
}

/// 返事の文書の操作を App が当てる要求（params・待ち・最後の返事の注意か誤り）
#[derive(Debug, Default)]
pub(crate) struct OpsReq {
    /// 頼む params（App が serve へ）
    pub(crate) want: Option<serde_json::Value>,
    /// 返事を待っている
    pub(crate) busy: bool,
    /// 最後の返事の注意か誤り
    pub(crate) notes: Option<Result<Vec<String>, String>>,
}

impl OpsReq {
    /// params を頼む
    fn ask(&mut self, p: serde_json::Value) {
        self.want = Some(p);
        self.busy = true;
        self.notes = None;
    }

    /// 返事（当てた結果）を受け取る
    pub(crate) fn done(&mut self, r: Result<Vec<String>, String>) {
        self.busy = false;
        self.notes = Some(r);
    }
}

/// serve の返事の注意（訳す）
pub(crate) fn notes_of(v: &serde_json::Value) -> Vec<String> {
    v["notes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| n.as_str().map(lensbench_core::i18n::tr))
        .collect()
}

/// 注意（ℹ）か誤り（⚠）の行
fn notes_ui(ui: &mut Ui, notes: &Option<Result<Vec<String>, String>>) {
    let weak = theme::weak_text(ui.visuals());
    match notes {
        Some(Ok(n)) => {
            for n in n {
                ui.label(RichText::new(format!("ℹ {n}")).small().color(weak));
            }
        }
        Some(Err(e)) => {
            let c = lensbench_gui_kit::theme::error(ui.visuals());
            ui.label(RichText::new(format!("⚠ {e}")).small().color(c));
        }
        None => {}
    }
}

impl SourceWaves {
    /// serve の返事を受け取る
    pub(crate) fn took(&mut self, v: &serde_json::Value) {
        self.busy = false;
        let waves: Option<Vec<Wave>> = serde_json::from_value(v["wavelengths"].clone()).ok();
        match (waves, v["primary"].as_u64()) {
            (Some(w), Some(p)) if !w.is_empty() => {
                self.got = Some((w, p as usize));
                self.notes = Some(Ok(notes_of(v)));
            }
            _ => self.notes = Some(Err(v.to_string())),
        }
    }

    /// fit_check の返事（誤りなら None）
    pub(crate) fn checked(&mut self, v: Option<&serde_json::Value>) {
        self.check = v.and_then(|v| v["checks"].as_array().cloned());
    }

    /// 種類 kind（`waves`・`aperture`・`camera`）の合わせた値が合っていなければ、その注意の行（⚠）
    fn check_ui(&self, ui: &mut Ui, kind: &str) {
        for c in self.check.iter().flatten() {
            if c["fit"] == kind && c["ok"] == false {
                let col = lensbench_gui_kit::theme::warn(ui.visuals());
                let n = c["note"]
                    .as_str()
                    .map(lensbench_core::i18n::tr)
                    .unwrap_or_default();
                ui.label(RichText::new(format!("⚠ {n}")).small().color(col));
            }
        }
    }

    /// 頼んだが誤りだった
    pub(crate) fn failed(&mut self, e: &str) {
        self.busy = false;
        self.notes = Some(Err(e.to_string()));
    }

    fn ui(&mut self, ui: &mut Ui, f: &mut form::SysForm) {
        if let Some((w, p)) = self.got.take() {
            f.waves = w;
            f.primary = p;
        }
        let weak = theme::weak_text(ui.visuals());
        ui.horizontal_wrapped(|ui| {
            let mut n = self.count.unwrap_or(5);
            let lbl = ui.label(RichText::new(tr("Count")).small().color(weak));
            ui.add(lensbench_gui_kit::widgets::Num::new(&mut n).range(1..=24))
                .labelled_by(lbl.id);
            if n != self.count.unwrap_or(5) {
                self.count = Some(n);
            }
            let b = ui
                .add_enabled(!self.busy, egui::Button::new(tr("From the light source")).small())
                .on_hover_text(tr(
                    "Set the wavelengths and weights from the spectrum of the beam's light source times the quantum efficiency of the detector at the end of its path (weights in proportion to the electrons; without a detector, to the source power). The result is plain wavelengths and weights: make them again after changing the source or the sensor",
                ));
            if b.clicked() {
                self.want = Some(serde_json::json!({ "count": n }));
                self.busy = true;
                self.notes = None;
            }
            self.check_ui(ui, "waves");
        });
        notes_ui(ui, &self.notes);
    }

    /// 「開口を光源から」: 物体側の NA とガウスのアポダイゼーションをファイバーの光源の遠視野に合わせる。返事の
    /// 操作は App が文書に当てる
    fn aperture_ui(&mut self, ui: &mut Ui) {
        let weak = theme::weak_text(ui.visuals());
        ui.horizontal_wrapped(|ui| {
            let mut k = self.ap_scale.unwrap_or(1.0);
            let lbl = ui.label(RichText::new(tr("× fiber NA")).small().color(weak));
            ui.add(lensbench_gui_kit::widgets::Num::new(&mut k).range(0.1..=5.0).max_decimals(3))
                .labelled_by(lbl.id);
            if k != self.ap_scale.unwrap_or(1.0) {
                self.ap_scale = Some(k);
            }
            let b = ui
                .add_enabled(!self.ap.busy, egui::Button::new(tr("Aperture from the light source")).small())
                .on_hover_text(tr(
                    "Set the object-side NA to the far-field NA (1/e²) of the beam's fiber light source times the factor, with a Gaussian apodization whose edge intensity is exp(−2 × factor²) (factor 1: the aperture edge is at 1/e² of the far field)",
                ));
            if b.clicked() {
                self.ap.ask(serde_json::json!({ "scale": k }));
            }
            self.check_ui(ui, "aperture");
        });
        notes_ui(ui, &self.ap.notes);
    }

    /// 「カメラに合わせる」: カタログのカメラの品のセンサの前の板を足し、選んだ要素（マウントの面）からセンサまでの
    /// 空気換算の長さを品のフランジバックにする。ids はカメラより前の最上位の要素の id。返事の操作は App が文書に当てる
    fn camera_ui(&mut self, ui: &mut Ui, ids: &[String], id: egui::Id) {
        let weak = theme::weak_text(ui.visuals());
        ui.horizontal_wrapped(|ui| {
            let mut window = self.cam_window.unwrap_or(true);
            ui.checkbox(&mut window, tr("Sensor window plates"))
                .on_hover_text(tr("The camera's plates in front of the sensor: cover glass, IR cut filter, low-pass filter, protective window"));
            self.cam_window = Some(window);
            let lbl = ui.label(RichText::new(tr("Mount face after")).small().color(weak));
            let none = tr("(flange back not set)");
            let cur = self.cam_mount.clone().filter(|m| ids.contains(m));
            egui::ComboBox::from_id_salt(id.with("cam_mount"))
                .selected_text(cur.clone().unwrap_or_else(|| none.to_string()))
                .show_ui(ui, |ui| {
                    if ui.selectable_label(cur.is_none(), none).clicked() {
                        self.cam_mount = None;
                    }
                    for m in ids {
                        if ui.selectable_label(cur.as_deref() == Some(m.as_str()), m).clicked() {
                            self.cam_mount = Some(m.clone());
                        }
                    }
                })
                .response
                .labelled_by(lbl.id);
            let can = !self.cam.busy && (window || cur.is_some());
            let b = ui
                .add_enabled(can, egui::Button::new(tr("Fit to the camera")).small())
                .on_hover_text(tr(
                    "From the catalog camera: put its plates in front of the sensor (cover glass, IR cut filter…) before the sensor at their spacing, and with a mount face, set the air after that element so that the air-equivalent length from its last surface to the sensor (each plate counted as thickness / index) is the camera's flange back (the standard value of the mount if the camera has none). Without a mount face the sensor stays where it is",
                ));
            if b.clicked() {
                let mut p = serde_json::json!({ "window": window });
                if let Some(m) = &cur {
                    p["mount"] = serde_json::json!(m);
                }
                self.cam.ask(p);
            }
            self.check_ui(ui, "camera");
        });
        notes_ui(ui, &self.cam.notes);
    }
}

fn body(ui: &mut Ui, c: &mut SysWin, cats: &[String], tables: &mut SysTables) {
    let weak = theme::weak_text(ui.visuals());
    let id = ui.scope_id().with("sysset");
    let shown = form::SysForm::of_combo(c);
    let mut f = shown.clone();
    form::ui(ui, &mut f, &mut ComboExtra(c, &mut tables.waves));
    // 書き戻しは径と開口の値をそろえるので、欄を変えていないのに当てると、描いただけで文書が変わる
    if f != shown {
        f.apply_to(c);
    }
    let probs = c.settings_problems();
    if !probs.is_empty() {
        for p in probs {
            let c = lensbench_gui_kit::theme::error(ui.visuals());
            ui.label(RichText::new(format!("⚠ {p}")).color(c));
        }
    }
    section(ui, Sec::Catalogs, |ui| {
        // 写しを書き換える口（sys_mut）は文書を複製するので、変わったときだけ当てる
        let mut v = c.sys().glass_catalogs.clone();
        glass_catalogs_ui(ui, &mut v, cats, weak);
        if v != c.sys().glass_catalogs {
            c.sys_mut().glass_catalogs = v;
        }
        // 膜（フィルタ）の定義（プロジェクトの coatings）
        let head = if c.sys().coatings.is_empty() {
            tr("Coating (filter) definitions").to_string()
        } else {
            format!(
                "{} ({})",
                tr("Coating (filter) definitions"),
                c.sys().coatings.len()
            )
        };
        // 通し確認では開いて見せる（[`crate::coat_defs::focus`]）
        let focus = crate::coat_defs::take_focus(ui.ctx());
        let r = egui::CollapsingHeader::new(RichText::new(head).strong())
            .id_salt(id.with("coat_defs"))
            .open(focus.then_some(true))
            .show(ui, |ui| {
                crate::coat_defs::ui(ui, &mut c.sys_mut().coatings, tables);
            });
        if focus {
            r.header_response.scroll_to_me(Some(egui::Align::Min));
        }
        let mut v = c.sys().coating_tables.clone();
        coating_tables_ui(ui, &mut v, id, weak, tables);
        if v != c.sys().coating_tables {
            c.sys_mut().coating_tables = v;
        }
        // ガラス置換のテンプレート（プロジェクトの glass_template、.zmx の GSTD）
        let head = if c.sys().glass_template.enabled {
            tr("Glass substitution template (on)").to_string()
        } else {
            tr("Glass substitution template").to_string()
        };
        egui::CollapsingHeader::new(RichText::new(head).strong())
            .id_salt(id.with("glass_tpl"))
            .show(ui, |ui| {
                // 既定のテンプレートは書かない（無いのと同じ）
                let mut g =
                    (!c.sys().glass_template.is_default()).then_some(c.sys().glass_template);
                glass_tpl::ui(ui, &mut g, weak);
                let g = g.unwrap_or_default();
                if g != c.sys().glass_template {
                    c.sys_mut().glass_template = g;
                }
            });
    });
    let mut det = c.detector().cloned();
    detector_ui(ui, &mut det, c.detector_blocked(), id);
    if det.as_ref() != c.detector() {
        c.set_detector(det);
    }
    // カタログのカメラなら、品のカバーガラス・フランジバックに合わせる
    let cam = c.detector().filter(|d| {
        d.params
            .get("sensor")
            .and_then(lensbench_project::device_ref::sensor_ref)
            .is_some_and(|r| r.is_ok())
    });
    if cam.is_some() {
        let ids: Vec<String> = c
            .sys()
            .blocks
            .iter()
            .filter_map(|b| serde_json::to_value(b).ok())
            .filter(|b| b.get("type").and_then(serde_json::Value::as_str) != Some("air"))
            .filter_map(|b| {
                b.get("id")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string)
            })
            .filter(|i| Some(i.as_str()) != c.detector().map(|d| d.id.as_str()))
            .collect();
        tables.waves.camera_ui(ui, &ids, id);
    }
    section(ui, Sec::Other, |ui| {
        // ZPL マクロ（マクロのソルブが呼ぶもの）
        let head = match c.sys().macros.len() {
            0 => tr("ZPL macros").to_string(),
            n => format!("{} ({n})", tr("ZPL macros")),
        };
        egui::CollapsingHeader::new(RichText::new(head).strong())
            .id_salt(id.with("macros"))
            .show(ui, |ui| {
                macros::ui(ui, c, weak);
            });
    });
}

/// 膜の実測表・モデルのファイル（プロジェクトの `coating_tables`、後のものが勝つ）: 足す・外す
fn coating_tables_ui(
    ui: &mut Ui,
    s: &mut Vec<String>,
    id: egui::Id,
    weak: Color32,
    tables: &mut SysTables,
) {
    let before = s.len();
    let head = match s.len() {
        0 => tr("Measured coating tables").to_string(),
        n => format!("{} ({n})", tr("Measured coating tables")),
    };
    egui::CollapsingHeader::new(RichText::new(head).strong())
        .id_salt(id.with("coat_tables"))
        .show(ui, |ui| {
            ui.label(
                RichText::new(tr(
                    "Coating tables and models (LBCT, LBCM) with amplitudes and phases per angle and wavelength, used by polarization traces. Later files win",
                ))
                .small()
                .color(weak),
            );
            let mut drop = None;
            for (k, p) in s.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui
                        .small_button("✖")
                        .on_hover_text(tr("Remove the file"))
                        .clicked()
                    {
                        drop = Some(k);
                    }
                    ui.label(p);
                });
            }
            if let Some(k) = drop {
                s.remove(k);
            }
            let start = ui.button(tr("+ Add a file…")).clicked();
            if let Some(p) = crate::files::open("sysset-coat-table", start, || {
                crate::files::FileDialog::new().add_filter(
                    tr("Coating table or model"),
                    &["lbct", "ctab", "lbcm", "lbcb"],
                )
            }) {
                let p = p.display().to_string();
                if !s.contains(&p) {
                    s.push(p);
                }
            }
        });
    // 「システムの表のコーティングを写す」の一覧を開いていれば、変わった表で読み直す
    if s.len() != before && tables.open {
        tables.want = true;
        tables.list = None;
    }
}

/// ガラスカタログ: 前ほど優先。ガラスのフォルダの AGF から足す・外す・順を変える
fn glass_catalogs_ui(ui: &mut Ui, s: &mut Vec<String>, cats: &[String], weak: Color32) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(tr("Glass catalogs")).strong());
        let n = s.len();
        let (mut up, mut del) = (None, None);
        for (i, name) in s.iter().enumerate() {
            let missing = !cats.is_empty() && !cats.iter().any(|x| x.eq_ignore_ascii_case(name));
            let t = RichText::new(name.as_str());
            ui.label(if missing {
                t.color(lensbench_gui_kit::theme::error(ui.visuals()))
            } else {
                t
            })
            .on_hover_text(if missing {
                tr("Not in the glass folders")
            } else {
                tr("Earlier ones take precedence")
            });
            if i > 0 && ui.small_button("◀").on_hover_text(tr("Earlier")).clicked() {
                up = Some(i);
            }
            if ui.small_button("✖").on_hover_text(tr("Remove")).clicked() {
                del = Some(i);
            }
            if i + 1 < n {
                ui.weak("·");
            }
        }
        if let Some(i) = up {
            s.swap(i - 1, i);
        }
        if let Some(i) = del {
            s.remove(i);
        }
        let rest: Vec<&String> = cats
            .iter()
            .filter(|x| !s.iter().any(|y| y.eq_ignore_ascii_case(x)))
            .collect();
        if !rest.is_empty() {
            lensbench_gui_kit::widgets::menu::menu_button(ui, tr("+ Add"), |ui| {
                for x in rest {
                    if ui.button(x.as_str()).clicked() {
                        s.push(x.clone());
                        ui.close();
                    }
                }
            });
        }
    });
    ui.label(
        RichText::new(tr(
            "Catalogs for the glass of custom lenses, plates and beam splitters (earlier ones first; SCHOTT if empty). Choices are the AGF files in the glass folders",
        ))
        .small()
        .color(weak),
    );
}

/// 波長のよく使う組（F・d・C、e、He-Ne）
const PRESETS: &[(&str, &[f64])] = &[
    ("F d C", &[0.4861327, 0.5875618, 0.6562725]),
    ("F' e C'", &[0.4799914, 0.5460740, 0.6438470]),
    ("d", &[0.5875618]),
    ("He-Ne", &[0.6328]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combo::{test_doc, test_lens, Block, ElemKind};
    use lensbench_docedit::elem::prelude::*;
    use lensbench_docedit::sys_doc::SysDoc;
    use serde_json::{json, Value};

    /// 開口 aperture・ブロック blocks の文書の系の値（基本の状態）
    fn sys_of(aperture: Value, blocks: Vec<Value>) -> SysDoc {
        SysDoc::new(&test_doc(aperture, blocks), None, &Default::default())
    }

    /// 前の絞り（半径 semi、間隔 gap）と玉 L1、後の空気 t
    fn lead_lens(semi: f64, gap: f64, t: f64) -> Vec<Value> {
        vec![
            json!({"type": "stop", "semi": semi}),
            json!({"type": "air", "t": gap}),
            test_lens("L1"),
            json!({"type": "air", "t": t}),
        ]
    }

    fn epd(v: f64) -> Value {
        json!({"type": "epd", "value": v})
    }

    /// 書いた文書の JSON
    fn doc_json(d: &SysDoc) -> Value {
        serde_json::to_value(d.doc()).unwrap()
    }

    /// 欄で開口の種類を k に（窓と同じ: 値のある種類は初めの値、入射瞳径は残す）
    fn set_aperture_kind(d: &mut SysDoc, k: ApertureKind) {
        let mut f = form::SysForm::of_combo(d);
        f.aperture = k;
        if k.has_value() && k != ApertureKind::Epd {
            f.ap_value = ApertureField::initial(k);
        }
        f.apply_to(d);
    }

    #[test]
    fn settings_go_to_the_project() {
        let mut c = sys_of(epd(5.0), lead_lens(2.5, 5.0, 5.0));
        c.sys_mut().aperture = lensbench_project::ApertureSpec {
            kind: ApertureKind::FNum,
            value: 4.0,
        };
        c.sys_mut().fields.kind = FieldKind::ObjectHeight;
        c.set_fields(&[FieldPt::xyw(1.0, 2.0, 0.5)]);
        c.sys_mut().wavelengths = vec![Wave {
            um: 0.6,
            weight: 2.0,
        }];
        c.sys_mut().primary = 3;
        c.sys_mut().object_distance = Some(50.0);
        c.sys_mut().telecentric = true;
        c.sys_mut().aiming = Aiming::Real;
        c.set_afocal(Some(lensbench_core::system::AfocalUnit::ArcSeconds));
        let p = serde_json::to_value(c.settings_project().unwrap()).unwrap();
        assert_eq!(p["aperture"], json!({"type": "fnum", "value": 4.0}));
        assert_eq!(p["fields"]["type"], "object_height");
        assert_eq!(p["fields"]["points"], json!([[1.0, 2.0]]));
        assert_eq!(p["fields"]["weights"], json!([0.5]));
        assert_eq!(p["wavelengths"], json!([{"um": 0.6, "weight": 2.0}]));
        assert_eq!(p["primary"], 1);
        assert_eq!(p["object_distance"], 50.0);
        assert_eq!(p["telecentric"], true);
        assert_eq!(p["aiming"], "real");
        assert_eq!(p["afocal"], true);
        assert_eq!(p["afocal_unit"], "arc_seconds");
        assert!(c
            .settings_problems()
            .iter()
            .any(|s| s.contains("telecentric")));
        // 新しい文書の系の値は項目を増やさない
        let d = serde_json::to_value(SysDoc::blank().settings_project().unwrap()).unwrap();
        for k in ["object_distance", "telecentric", "aiming", "afocal"] {
            assert!(d.get(k).is_none(), "{k}");
        }
        assert!(d["fields"].get("weights").is_none());
        assert_eq!(d["aperture"], json!({"type": "epd", "value": 5.0}));
    }

    #[test]
    fn solve_field_and_float() {
        let mut c = sys_of(epd(5.0), lead_lens(2.5, 5.0, 5.0));
        set_aperture_kind(&mut c, ApertureKind::Float);
        c.sys_mut().fields.kind = FieldKind::Solve;
        *c.field_solve_mut() = FieldSolve {
            cond: SolveCond::DirSum,
            s1: "L1:0".into(),
            s2: "L1:1:back".into(),
        };
        let p = doc_json(&c);
        assert_eq!(p["aperture"]["type"], "float");
        assert_eq!(p["blocks"][0]["semi"], 2.5);
        assert_eq!(
            p["fields"]["solve"],
            json!({"cond": "dir_sum", "s1": {"block": "L1", "surface": 0},
                "s2": {"block": "L1", "surface": 1, "back": true}})
        );
    }

    /// 描いただけでは文書を複製しない（毎フレーム、面の数に比例する複製と比べをしない）
    #[test]
    fn drawing_does_not_copy_the_document() {
        let lens = lead_lens(4.0, 5.0, 5.0);
        // 先頭の絞りのある系と、絞りの要素の前に空気のある系
        let mut open = vec![json!({"type": "air", "t": 3.0})];
        open.extend(lens[1..].iter().filter(|b| b["type"] != "air").cloned());
        for blocks in [lens, open] {
            let mut sd = sys_of(epd(8.0), blocks);
            sd.sys_mut().object_distance = Some(100.0);
            let before = sd.clone();
            let _ = egui::Context::default().run_ui(Default::default(), |root| {
                egui::CentralPanel::default().show(root, |u| {
                    ui(u, &mut sd, &[], &mut SysTables::default());
                });
            });
            assert!(sd.shares(&before));
        }
    }

    /// 開口の値と先頭の絞りの径が違う文書（外から開口だけ変えた）も、描いただけでは変わらない
    #[test]
    fn drawing_keeps_a_stop_that_differs_from_the_aperture() {
        let doc = test_doc(epd(6.0), lead_lens(4.0, 5.0, 5.0));
        let mut sd = SysDoc::new(&doc, None, &Default::default());
        let before = sd.clone();
        let _ = egui::Context::default().run_ui(Default::default(), |root| {
            egui::CentralPanel::default().show(root, |u| {
                ui(u, &mut sd, &[], &mut SysTables::default());
            });
        });
        assert_eq!(sd, before);
    }

    /// 先頭に自動で置く絞りの径（入射瞳径以外の種類）は欄の値 f.epd で変え、apply_to で文書の写しに残る。
    /// 何も変えないフレームでは写しは変わらない
    #[test]
    fn stop_diameter_goes_through_the_form() {
        let ui_ = |u: &mut Ui, sd: &mut SysWin| ui(u, sd, &[], &mut SysTables::default());
        let doc = test_doc(
            json!({"type": "fnum", "value": 4.0}),
            lead_lens(4.0, 5.0, 5.0),
        );
        // 窓は文書の写しに描く
        let mut sd = SysDoc::new(&doc, None, &Default::default());
        assert!(sd.lead_stop());
        let before = sd.clone();
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(Default::default(), |root| {
            egui::CentralPanel::default().show(root, |ui| ui_(ui, &mut sd));
        });
        assert_eq!(sd, before);
        assert_eq!(sd.doc(), doc);
        let mut f = form::SysForm::of_combo(&sd);
        assert_eq!(f.epd, 8.0);
        f.epd = 6.0;
        f.apply_to(&mut sd);
        assert_eq!(
            (
                sd.stop_semi(),
                sd.sys().aperture.value,
                sd.sys().aperture.kind
            ),
            (3.0, 4.0, ApertureKind::FNum)
        );
    }

    #[test]
    fn lead_stop_becomes_an_element() {
        let mut blocks = lead_lens(3.0, 3.0, 5.0);
        let mut c = sys_of(epd(6.0), blocks.clone());
        assert_eq!(c.stop_at(), StopAt::Lead);
        let before = doc_json(&c)["blocks"].clone();
        assert_eq!(c.make_stop_element(), Some(0));
        assert_eq!(c.stop_at(), StopAt::Pick(0));
        assert_eq!(c.make_stop_element(), None);
        // 作る系は同じ（絞り・空気・玉の並び）
        let after = doc_json(&c)["blocks"].clone();
        assert_eq!(before[0]["semi"], after[0]["semi"]);
        assert_eq!(before[1], after[1]);
        assert_eq!(
            before.as_array().unwrap().len(),
            after.as_array().unwrap().len()
        );
        // 絞りの要素が 2 つ
        blocks[0]["id"] = json!("S1");
        blocks.push(json!({"type": "stop", "id": "S2", "semi": 3.0}));
        let c = sys_of(epd(6.0), blocks);
        assert!(matches!(c.stop_at(), StopAt::Many(_)));
        assert!(!c.settings_problems().is_empty());
    }

    /// 玉の前面を絞りに・ガラスカタログ: 絞りは玉の前面で、前に自動の絞りを置かない。ガラスカタログは
    /// プロジェクトの glass_catalogs になり、OHARA のガラスも引ける
    #[test]
    fn lens_front_stop_and_glass_catalogs() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let glass = root.join("tests/glass").display().to_string();
        let dir = std::env::temp_dir().join(format!("lensbench-stopfront-{}", std::process::id()));
        lensbench_core::vfs::create_dir_all(&dir).unwrap();
        let f = dir.join("combo.json");
        let a = Block::new(ElemKind::Lens);
        let mut b = Block::new(ElemKind::Lens);
        b.set_custom(&crate::combo::CustomLens {
            glass: "S-FSL5".into(),
            ..b.custom()
        });
        b.set_stop_front(true);
        let blocks = vec![
            a.block("L1"),
            json!({"type": "air", "t": 10.0}),
            b.block("L2"),
            json!({"type": "air", "t": 40.0}),
        ];
        let mut c = sys_of(epd(5.0), blocks);
        assert_eq!(c.stop_at(), StopAt::Pick(1));
        assert!(!c.lead_stop());
        c.sys_mut().glass_catalogs = vec!["OHARA".into(), "SCHOTT".into()];
        let p = doc_json(&c);
        assert_eq!(p["glass_catalogs"], json!(["OHARA", "SCHOTT"]));
        let bl = p["blocks"].as_array().unwrap();
        assert_eq!(bl[0]["type"], "lens");
        assert_eq!(bl[2]["stop"], 0);
        lensbench_core::vfs::write(&f, p.to_string()).unwrap();
        let load = json!({ "file": f.display().to_string(), "glass_dirs": [glass] });
        let v = lensbench_engine::Session::new()
            .preview_layout(&load, &json!({}))
            .unwrap();
        let surfs = v["surfaces"].as_array().unwrap();
        let st = surfs.iter().position(|x| x["stop"] == true).unwrap();
        // 物体・玉 1 の 2 面のあと、玉 2 の前面
        assert_eq!(st, 3, "{v}");
        // ユーザーカタログの項目（群）は前面を絞りにできない
        let mut u = Block::new_user_item("x.json", "A");
        u.set_stop_front(true);
        assert!(!u.is_stop() && u.block("U")["stop"].is_null());
        // .zmx の玉の構成番号
        let mut z = Block::new_zmx_lens("a.zmx", 1);
        assert!(z.block("Z")["source"]["file"]["config"].is_null());
        z.set_zmx_config(2);
        assert_eq!(z.block("Z")["source"]["file"]["config"], 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// 画面で問題が無いと言う設定は、serve で系になる
    #[test]
    fn settings_build_through_serve() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let glass = root.join("tests/glass").display().to_string();
        let dir = std::env::temp_dir().join(format!("lensbench-sysset-{}", std::process::id()));
        lensbench_core::vfs::create_dir_all(&dir).unwrap();
        let f = dir.join("combo.json");
        let build = |c: &SysDoc| {
            lensbench_core::vfs::write(&f, doc_json(c).to_string()).unwrap();
            let load = json!({ "file": f.display().to_string(), "glass_dirs": [glass] });
            lensbench_engine::Session::new().preview_layout(&load, &json!({}))
        };
        let base = sys_of(epd(5.0), lead_lens(2.5, 5.0, 45.0));
        let mut n = 0;
        for &ap in ApertureKind::ALL {
            for fk in [
                FieldKind::Angle,
                FieldKind::ObjectHeight,
                FieldKind::ParaxialImageHeight,
                FieldKind::RealImageHeight,
            ] {
                for obj in [None, Some(80.0)] {
                    for &aim in Aiming::ALL {
                        let mut c = base.clone();
                        set_aperture_kind(&mut c, ap);
                        c.sys_mut().fields.kind = fk;
                        c.sys_mut().object_distance = obj;
                        c.sys_mut().aiming = aim;
                        if fk != FieldKind::Angle {
                            c.set_fields(&[0.0, 0.5, 1.0].map(FieldPt::y));
                        }
                        let r = build(&c);
                        // 問題があると言う設定の中には、系になっても瞳が無限大になるもの（無限遠物体の NA）もある
                        if c.settings_problems().is_empty() {
                            assert!(r.is_ok(), "{ap:?} {fk:?} {obj:?} {aim:?}: {:?}", r.err());
                            n += 1;
                        }
                    }
                }
            }
        }
        assert!(n > 40, "{n}");
        // 重み・アフォーカル・物体側テレセントリック
        let mut c = base.clone();
        let mut f = c.fields();
        f[1].w = 2.0;
        c.set_fields(&f);
        c.sys_mut().wavelengths[0].weight = 0.5;
        c.set_afocal(Some(lensbench_core::system::AfocalUnit::Milliradians));
        assert!(build(&c).is_ok());
        c.set_afocal(None);
        c.sys_mut().object_distance = Some(80.0);
        c.sys_mut().telecentric = true;
        c.sys_mut().aperture = lensbench_project::ApertureSpec {
            kind: ApertureKind::Na,
            value: 0.05,
        };
        c.sys_mut().fields.kind = FieldKind::ObjectHeight;
        assert!(c.settings_problems().is_empty());
        assert!(build(&c).is_ok(), "{:?}", build(&c).err());
        set_aperture_kind(&mut c, ApertureKind::FNum);
        assert!(!c.settings_problems().is_empty());
        assert!(build(&c).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// BS の腕ごとの絞り（P26）: 経路ごとに 1 つなら組める。腕の絞りを消すと、その腕を通る経路だけ「絞りが無い」
    #[test]
    fn stops_are_counted_on_the_path() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let f = root.join("examples/projects/P26_arm_stops.json");
        let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        let open = |v: &Value| lensbench_docedit::doc_open::open(v, f.parent().unwrap()).unwrap();
        let p = open(&v);
        // 状態が経路を持つ（test arm は TR、reference arm は RT）。基本の経路は TR のまま
        let mut seen = Vec::new();
        for st in ["test arm", "reference arm"] {
            let c = SysDoc::new(&p, Some(st), &Default::default());
            let StopAt::Pick(k) = c.stop_at() else {
                panic!("{st}: {:?}", c.stop_at());
            };
            assert!(c.settings_problems().is_empty(), "{st}");
            let q = p.with_state(st).unwrap();
            seen.push(lensbench_project::rows::rows(&q)[k].id.clone());
        }
        assert_eq!(SysDoc::new(&p, None, &Default::default()).path(), "TR");
        assert_eq!(seen, ["STOP_TEST", "STOP_REF"]);
        // 参照の腕（口 c）の絞りを消す: 参照の腕の状態だけ作れない
        let arm = v["blocks"][1]["ports"]["c"].as_array_mut().unwrap();
        arm.retain(|b| b["type"] != "stop");
        let p = open(&v);
        let c = SysDoc::new(&p, Some("test arm"), &Default::default());
        assert!(!c.lead_stop());
        assert!(matches!(c.stop_at(), StopAt::Pick(_)));
        let c = SysDoc::new(&p, Some("reference arm"), &Default::default());
        assert_eq!(c.stop_at(), StopAt::Off);
        assert!(!c.settings_problems().is_empty());
    }
}
