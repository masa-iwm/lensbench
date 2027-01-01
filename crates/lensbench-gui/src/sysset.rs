//! 系の設定: 文書の開口・視野・波長と重み・エイミング・物体距離・絞りの位置・アフォーカルなど。
//!
//! 値はプロジェクトファイル（lensbench-project）の項目で、名前（serde）はプロジェクトファイルと同じ。

use egui::{Color32, RichText, Ui};
use lensbench_docedit::sys_parts::SysParts;
use lensbench_gui_base::num::Step;
use lensbench_project::FitMark;

use crate::coat_defs::SysTables;
use lensbench_docedit::sys_parts::SysHead;
use lensbench_gui_base::argform::{flatten, ArgSpec};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::fields;
use lensbench_gui_model::ext;
use lensbench_gui_model::state_table;
use lensbench_gui_model::sys_fields::{self as sf, SysForm};

pub(crate) mod form;
pub(crate) mod glass_tpl;
mod macros;
mod sensor_ref;
/// 系の設定の値と組合せの系の値（画面に依らない所は lensbench-docedit）
pub(crate) use lensbench_docedit::sysset::*;

/// 系の設定の窓が描く文書の写し
type SysWin = lensbench_docedit::sys_doc::SysDoc;

pub(crate) use lensbench_gui_model::sections::Sec;

/// 今の系の要素の面（基準の面の一覧を開いたときだけ作る）
pub(crate) type Faces<'a> = &'a dyn Fn() -> lensbench_gui_model::state_table::SysFaces;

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
        // 送れる所の端は字が薄れるので、その分だけ見出しの上を空ける
        let fade = ui.spacing().scroll.fade.size;
        let rect = r.header_response.rect.expand2(egui::vec2(0.0, fade));
        ui.scroll_to_rect(rect, Some(egui::Align::Min));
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
    let kinds = ext::detectors();
    if kinds.is_empty() && det.is_none() {
        return;
    }
    let head = match det.as_ref().and_then(|d| ext::detector(&d.kind)) {
        Some(d) => format!("{} ({})", tr("Detector"), tr(d.object.title)),
        None => tr("Detector").to_string(),
    };
    section_as(ui, Sec::Detector, head, det.is_some(), |ui| {
        let weak = theme::weak_text(ui.visuals());
        let cur = det.as_ref().map(|d| d.kind.clone());
        fields::flow(ui, |ui| {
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
                "Detector block at the image surface (the end of the current path: the last block of the project or of a beam-splitter port; the last air is the distance to the detector). Empty fields use the defaults",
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
        let Some(kind) = ext::detector(&d.kind) else {
            ui.label(trf(
                "Detector {} is not available in this build (its settings are kept)",
                &[&d.kind],
            ));
            return;
        };
        // センサはカタログのカメラの参照にもできる（参照ならセンサの欄は出さない）
        let is_ref = ext::takes_sensor(&d.kind)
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
        let mut specs = kind.fields();
        if is_ref {
            specs.retain(|s| !s.name.starts_with("sensor."));
        }
        for (title, g) in kind.object.grouped(&specs) {
            let g: Vec<&ArgSpec> = g.into_iter().map(|k| &specs[k]).collect();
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
            match ext::object_json(&specs, &draft.vals, false) {
                Ok(serde_json::Value::Object(mut m)) => {
                    // 参照のセンサは欄に無いので、ブロックの値を残す
                    if is_ref {
                        sf::keep_sensor(&d.params, &mut m);
                    }
                    d.params = m.clone();
                    draft.params = m;
                    draft.err = None;
                }
                Err(e) => draft.err = Some(e),
                Ok(_) => {}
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

pub(crate) fn ui(
    ui: &mut Ui,
    c: &mut SysWin,
    cats: &[String],
    faces: Faces,
    tables: &mut SysTables,
) {
    tables.field_kind.others = sf::other_heights(c);
    let Some(n) = c.active_state().map(str::to_string) else {
        base_body(ui, c, cats, faces, tables);
        return;
    };
    let weak = theme::weak_text(ui.visuals());
    let mut own = c.state_has_sys(&n);
    let r = ui
        .checkbox(&mut own, trf("Use values for state {} only", &[&n]))
        .on_hover_text(tr(
            "Change the aperture, fields, wavelengths, object distance, telecentricity, aiming, afocal mode, temperature and pressure for this state only (stop position and glass catalogs are shared by all states)",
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
        base_body(ui, c, cats, faces, tables);
        return;
    };
    // 状態の値を当てた写しで編集し、状態の値と、ほかの（共通の）項目の変更を戻す
    let mut t = c.clone();
    t.edit_state(&n, &snap, |t| body(ui, t, cats, faces, tables));
    if t != *c {
        *c = t;
    }
}

/// 基本の値の欄。状態の値のうち基本と同じものは付いていき、視野・波長を足す・消す・入れ替えたら状態で変えた点も同じ点に付いていく
fn base_body(ui: &mut Ui, c: &mut SysWin, cats: &[String], faces: Faces, tables: &mut SysTables) {
    let before = c
        .any_state_sys()
        .then(|| (c.snap(), c.sys().projection.clone()));
    body(ui, c, cats, faces, tables);
    if let Some((b, projection)) = before {
        c.base_sys_changed(&b, &projection);
    }
}

/// 組合せだけの項目（絞りの径と位置・物体・最初の空気）を共通の欄に差し込む
struct ComboExtra<'a>(
    &'a mut SysWin,
    &'a mut SourceWaves,
    &'a mut FieldKindChange,
    &'a mut KindReq,
);

impl form::Extra for ComboExtra<'_> {
    fn lead_stop(&self) -> bool {
        self.0.lead_stop()
    }

    fn after_aperture(&mut self, ui: &mut Ui, f: &SysForm) {
        self.3.ui(ui, self.0, f, true);
        if !self.0.sys().sources.is_empty() {
            self.1.aperture_ui(ui);
        }
        let c = &mut *self.0;
        let weak = theme::weak_text(ui.visuals());
        ui.add_space(4.0);
        let mark = |ui: &mut Ui| {
            crate::state_table::mark::mark(ui, lensbench_gui_model::state_table::Item::Stop)
        };
        let at = c.stop_at();
        fields::row_marked(ui, tr("Aperture stop"), "", mark, |ui, _| {
            let bad =
                |t: String| RichText::new(t).color(lensbench_gui_kit::theme::error(ui.visuals()));
            let text = match &at {
                StopAt::Lead => RichText::new(tr("Before the first element (automatic)")),
                StopAt::Pick(k) => {
                    let label = c.stop_label(*k);
                    RichText::new(trf("Element {}: \"{}\"", &[&(k + 1), &label]))
                }
                StopAt::Many(ks) => {
                    let s: Vec<String> = ks.iter().map(|k| (k + 1).to_string()).collect();
                    bad(trf("Elements {} (keep only one)", &[&s.join(", ")]))
                }
                StopAt::Off => {
                    bad(tr("None on this path (put one on each arm of the beam splitter)").into())
                }
            };
            ui.label(text);
        });
        if matches!(at, StopAt::Lead) {
            // ソルブ・ピックアップで決まる間隔は今の値だけ（レイアウトの寸法と同じ）
            match crate::combo::solved_gap::current(ui.ctx(), crate::combo::STOP_GAP) {
                Some(sv) => crate::combo::solved_gap::show(&sv, ui, tr("Gap")),
                None => {
                    // 図の寸法と同じ、面の間の長さ
                    let t0 = c.stop_gap();
                    let mut t = t0;
                    fields::row(ui, tr("Gap"), |ui, lbl| {
                        ui.add(
                            lensbench_gui_kit::widgets::Num::new(&mut t)
                                .step(Step::Gap)
                                .range(-1e5..=1e5)
                                .suffix(" mm"),
                        )
                        .labelled_by(lbl);
                    });
                    if t != t0 {
                        c.set_stop_gap(t).ok();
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
        ui.label(
            RichText::new(tr(
                "Place a \"Stop\" from the tree (＋) anywhere in the sequence to set the stop there. Without one, a stop is placed automatically before the first element.",
            ))
            .small()
            .color(weak),
        );
        let note = sf::stop_element_note(f.aperture, c.stop_is_block());
        if let (StopAt::Pick(_), Some(t)) = (&at, note) {
            ui.label(RichText::new(t).small().color(weak));
        }
    }

    fn option_rows(&mut self, ui: &mut Ui) {
        let c = &mut *self.0;
        let mark = |ui: &mut Ui| {
            crate::state_table::mark::sys(ui, lensbench_gui_model::state_table::SysQ::ObjDist)
        };
        if crate::combo::moved::row(ui, tr("Object distance"), "object_distance") {
            return crate::combo_tree::lead_air_row(ui, c);
        }
        fields::row_marked(ui, tr("Object"), "", mark, |ui, _| {
            let mut finite = c.sys().object_distance.is_some();
            ui.radio_value(&mut finite, false, tr("Infinity"));
            ui.radio_value(&mut finite, true, tr("Finite"));
            match (finite, c.sys().object_distance) {
                (true, None) => c.sys_mut().object_distance = Some(100.0),
                (false, Some(_)) => c.sys_mut().object_distance = None,
                _ => {}
            }
        });
        // 無限遠でも行は残す（有限に替えたときに下の欄がずれて、続けて押すと別の欄に当たらないように）
        fields::row(ui, tr("Object distance"), |ui, _| {
            let Some(mut d) = c.sys().object_distance else {
                ui.weak("∞");
                return;
            };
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
        });
        crate::combo_tree::lead_air_row(ui, c);
    }

    fn after_field_kind(&mut self, ui: &mut Ui, f: &mut SysForm, was: &SysForm) {
        if (f.field_kind, &f.projection, &f.refused) != (was.field_kind, &was.projection, &None) {
            self.2.note = sf::follow_fields(f, was, &self.2.by, &self.2.others);
        }
        if let Some(t) = self.2.by.angles(f) {
            let weak = theme::weak_text(ui.visuals());
            ui.label(RichText::new(t).small().color(weak));
        }
        if let Some(t) = self.2.note.as_ref().and_then(|n| n.shown(f)) {
            let weak = theme::weak_text(ui.visuals());
            ui.label(RichText::new(format!("ℹ {t}")).small().color(weak));
        }
        self.3.ui(ui, self.0, f, false);
    }

    fn after_waves(&mut self, ui: &mut Ui) {
        // 波長を変えると焦点が動く: 像面が離れたままなことと、合わせるボタンをその場に出す
        if let Some(t) = &self.1.defocus {
            let how = lensbench_gui_model::refocus::Refocus::Asked;
            ui.label(RichText::new(t).small());
            self.1.focus |= ui.button(how.label()).on_hover_text(how.tip()).clicked();
        }
        if !self.0.sys().sources.is_empty() {
            self.1.ui(ui);
        }
    }

    fn telecentric(&self) -> bool {
        self.0.sys().object_distance.is_some()
    }
}

/// 視野の種類・射影方式を変えたときの値の換算（[`sf::follow_fields`]）
#[derive(Debug, Default)]
pub(crate) struct FieldKindChange {
    /// 組んである系の値（App が描く前に入れる）
    pub(crate) by: sf::KindValues,
    /// 換算しない視野を別に持つ所（描く前に入れる）
    others: Vec<String>,
    /// 最後に変えたときの文
    note: Option<sf::FieldNote>,
}

/// 視野・開口の種類を、ほかの状態と動きの表の値と一緒に替える頼み（serve の `change_type`）と、その知らせ
#[derive(Debug, Default)]
pub(crate) struct KindReq {
    pub(crate) req: OpsReq,
    /// 頼みと、頼めなかったときに当てる、欄だけを替えた写し
    pub(crate) draft: Option<(sf::TypeRequest, SysWin)>,
    /// 状態の表のセルで替えた種類の頼みと、そのときの表の編集（換算を当てた後に当てる）
    pub(crate) table: Option<(state_table::TypeEdits, Vec<state_table::McEdit>)>,
    pub(crate) note: Option<sf::TypeNote>,
    /// 押した「動きの表から外す」の量
    pub(crate) remove: Option<std::collections::BTreeSet<String>>,
}

impl KindReq {
    /// 版 rev の文書の、種類を替えた写し draft を当てる代わりに、頼み q を出す
    pub(crate) fn ask(&mut self, q: sf::TypeRequest, draft: SysWin, rev: u64) {
        self.req.ask(q.params.clone());
        self.req.asked = Some(rev);
        self.draft = Some((q, draft));
        self.note = None;
    }

    /// 版 rev の文書への、状態の表の編集 edits の種類の変更 q を頼む
    pub(crate) fn ask_table(
        &mut self,
        q: state_table::TypeEdits,
        edits: Vec<state_table::McEdit>,
        rev: u64,
    ) {
        self.req.ask(q.params.clone());
        self.req.asked = Some(rev);
        self.table = Some((q, edits));
        self.note = None;
    }

    /// 開口（aperture）か視野の種類の欄の下の行
    fn ui(&mut self, ui: &mut Ui, c: &SysWin, f: &SysForm, aperture: bool) {
        let weak = theme::weak_text(ui.visuals());
        let here = |q: &sf::TypeRequest| q.on_aperture() == aperture;
        if self.draft.as_ref().is_some_and(|(q, _)| here(q)) {
            if self.req.busy {
                ui.label(RichText::new(tr(sf::CONVERTING)).small().color(weak));
            } else {
                notes_ui(ui, &self.req.notes);
            }
        }
        let Some(n) = self.note.as_ref().filter(|n| n.on_aperture() == aperture) else {
            return;
        };
        for t in n.shown(f) {
            ui.label(RichText::new(format!("ℹ {t}")).small().color(weak));
        }
        if let Some((left, t)) = n.left(&c.doc(), f) {
            let bad = lensbench_gui_kit::theme::error(ui.visuals());
            ui.label(RichText::new(format!("⚠ {t}")).small().color(bad));
            if ui.button(sf::remove_label()).clicked() {
                self.remove = Some(left);
            }
        }
    }
}

/// 系の設定の「光源から」: 光束の光源のスペクトル × 検出器の QE から波長と重みを作る（serve の `waves_from_source`）。
/// 返事の波長は届いたときに、合わせた印と一緒に文書に当てる（状態だけの値を使う状態ではその状態に）
#[derive(Debug, Default)]
pub(crate) struct SourceWaves {
    /// 像面が近軸の焦点から離れているときの文（[`lensbench_gui_model::key_numbers::defocus`]）
    pub(crate) defocus: Option<String>,
    /// 「像面を近軸の焦点へ」を押した
    pub(crate) focus: bool,
    /// 「光源から」（serve の waves_from_source）
    pub(crate) waves: OpsReq,
    /// 打ち直した波長の数（None は印の値か 5）
    count: Option<usize>,
    /// 「開口を光源から」（serve の aperture_from_source）
    pub(crate) ap: OpsReq,
    /// 開口を遠視野の 1/e² の NA の何倍にするか（打ち直した値。None は印の値か 1）
    ap_scale: Option<f64>,
    /// 「カメラに合わせる」（serve の fit_camera）
    pub(crate) cam: OpsReq,
    /// 選び直したマウントの面にする要素の id（中の None はフランジバックを合わせない、外の None は印の値か無し）
    cam_mount: Option<Option<String>>,
    /// センサの前の板（カバーガラス・IRCF など）を足すか（None は印の値か、足す）
    cam_window: Option<bool>,
    /// 合わせた値が今の光源・カメラに合っているか（serve の fit_check の `checks`。None はまだ・印が無い）
    pub(crate) check: Option<Vec<serde_json::Value>>,
    /// check を頼んだ文書の版
    pub(crate) check_rev: Option<u64>,
    /// 今の光束の、合わせた印（文書の `fitted`。欄の初めの値になる）
    marks: Vec<FitMark>,
    /// 頼む前に、今の文書の組み直しを始めた
    pub(crate) rebuilt: bool,
}

/// 返事の文書の操作を App が当てる要求（params・待ち・最後の返事の注意か誤り）
#[derive(Debug, Default)]
pub(crate) struct OpsReq {
    /// 頼む params（App が serve へ）
    pub(crate) want: Option<serde_json::Value>,
    /// 返事を待っている
    pub(crate) busy: bool,
    /// 頼んだときの文書の版（None は、まだ送っていない。待つ間に変わっていたら、返事は当てない）
    asked: Option<u64>,
    /// 最後の返事の注意か誤り
    pub(crate) notes: Option<Result<Vec<String>, String>>,
}

impl OpsReq {
    /// params を頼む
    fn ask(&mut self, p: serde_json::Value) {
        self.want = Some(p);
        self.asked = None;
        self.busy = true;
        self.notes = None;
    }

    /// 頼む物があれば取り出す。rev は今の文書の版（頼みが前の版の写しを持つ物は、写しを取った版のまま）
    pub(crate) fn send(&mut self, rev: u64) -> Option<serde_json::Value> {
        let p = self.want.take()?;
        self.asked.get_or_insert(rev);
        Some(p)
    }

    /// 頼んだ文書の版が、今の版 rev と同じか
    pub(crate) fn is_for(&self, rev: u64) -> bool {
        self.asked == Some(rev)
    }

    /// 返事（当てた結果）を受け取る
    pub(crate) fn done(&mut self, r: Result<Vec<String>, String>) {
        self.busy = false;
        self.notes = Some(r);
    }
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
    /// fit_check の返事（誤りなら None）
    pub(crate) fn checked(&mut self, v: Option<&serde_json::Value>) {
        self.check = v.and_then(|v| v["checks"].as_array().cloned());
    }

    /// 今の光束の合わせた印 marks に替える。変わったら（合わせた・元に戻した・別の文書）、欄は印の値から始める
    pub(crate) fn set_marks(&mut self, marks: Vec<FitMark>) {
        if self.marks != marks {
            self.marks = marks;
            (self.count, self.ap_scale) = (None, None);
            (self.cam_mount, self.cam_window) = (None, None);
        }
    }

    /// 要求 tag（`SourceWaves`・`SourceAperture`・`FitCamera`）の頼みと返事
    pub(crate) fn of(&mut self, tag: &crate::worker::Tag) -> &mut OpsReq {
        match tag {
            crate::worker::Tag::SourceWaves => &mut self.waves,
            crate::worker::Tag::SourceAperture => &mut self.ap,
            _ => &mut self.cam,
        }
    }

    /// 頼む物があるか
    pub(crate) fn wants(&self) -> bool {
        self.waves.want.is_some() || self.ap.want.is_some() || self.cam.want.is_some()
    }

    /// 頼もうとした物を、理由 e でやめる
    pub(crate) fn give_up(&mut self, e: &str) {
        for r in [&mut self.waves, &mut self.ap, &mut self.cam] {
            if r.want.take().is_some() {
                r.done(Err(e.to_string()));
            }
        }
    }

    /// 種類 kind（`waves`・`aperture`・`camera`）の合わせた値が合っていなければ、その注意の行（⚠）
    fn check_ui(&self, ui: &mut Ui, kind: &str) {
        let col = lensbench_gui_kit::theme::warn(ui.visuals());
        for n in sf::fit_problems(self.check.as_deref().unwrap_or_default(), kind) {
            ui.label(RichText::new(format!("⚠ {n}")).small().color(col));
        }
    }

    fn ui(&mut self, ui: &mut Ui) {
        let weak = theme::weak_text(ui.visuals());
        fields::flow(ui, |ui| {
            let (first, min, max) = sf::FIT_COUNT;
            let mark = self.marks.iter().find_map(|m| match m {
                FitMark::Waves { count, .. } => Some(*count),
                _ => None,
            });
            let was = self.count.or(mark).unwrap_or(first);
            let mut n = was;
            let lbl = ui.label(RichText::new(tr("Count")).small().color(weak));
            ui.add(lensbench_gui_kit::widgets::Num::new(&mut n).range(min..=max))
                .labelled_by(lbl.id);
            if n != was {
                self.count = Some(n);
            }
            let b = ui
                .add_enabled(!self.waves.busy, egui::Button::new(tr("From the light source")).small())
                .on_hover_text(tr(
                    "Set the wavelengths and weights from the spectrum of the beam's light source times the quantum efficiency of the detector at the end of its path (weights in proportion to the electrons; without a detector, to the source power). The result is plain wavelengths and weights: make them again after changing the source or the sensor",
                ));
            if b.clicked() {
                self.waves.ask(serde_json::json!({ "count": n }));
            }
            self.check_ui(ui, "waves");
        });
        notes_ui(ui, &self.waves.notes);
    }

    /// 「開口を光源から」: 物体側の NA とガウスのアポダイゼーションをファイバーの光源の遠視野に合わせる。返事の
    /// 操作は App が文書に当てる
    fn aperture_ui(&mut self, ui: &mut Ui) {
        let weak = theme::weak_text(ui.visuals());
        fields::flow(ui, |ui| {
            let (first, min, max) = sf::FIT_SCALE;
            let mark = self.marks.iter().find_map(|m| match m {
                FitMark::Aperture { scale, .. } => Some(*scale),
                _ => None,
            });
            let was = self.ap_scale.or(mark).unwrap_or(first);
            let mut k = was;
            let lbl = ui.label(RichText::new(tr("× fiber NA")).small().color(weak));
            ui.add(
                lensbench_gui_kit::widgets::Num::new(&mut k)
                    .range(min..=max)
                    .max_decimals(3),
            )
            .labelled_by(lbl.id);
            if k != was {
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
    /// 空気換算の長さを品のフランジバックにする。ids はカメラより前の最上位の要素の id、had は前に足した板があるか。返事の操作は App が文書に当てる
    fn camera_ui(&mut self, ui: &mut Ui, ids: &[String], had: bool, id: egui::Id) {
        let weak = theme::weak_text(ui.visuals());
        fields::flow(ui, |ui| {
            let mark = self.marks.iter().find_map(|m| match m {
                FitMark::Camera { mount, window, .. } => Some((mount.clone(), *window)),
                _ => None,
            });
            let (mount, plates) = mark.unwrap_or((None, true));
            let mut window = self.cam_window.unwrap_or(plates);
            ui.checkbox(&mut window, tr("Sensor window plates"))
                .on_hover_text(tr("The camera's plates in front of the sensor: cover glass, IR cut filter, low-pass filter, protective window"));
            self.cam_window = Some(window);
            let lbl = ui.label(RichText::new(tr("Mount face after")).small().color(weak));
            let none = tr("(flange back not set)");
            let cur = self.cam_mount.clone().unwrap_or(mount);
            let cur = cur.filter(|m| ids.contains(m));
            egui::ComboBox::from_id_salt(id.with("cam_mount"))
                .selected_text(cur.clone().unwrap_or_else(|| none.to_string()))
                .show_ui(ui, |ui| {
                    if ui.selectable_label(cur.is_none(), none).clicked() {
                        self.cam_mount = Some(None);
                    }
                    for m in ids {
                        if ui
                            .selectable_label(cur.as_deref() == Some(m.as_str()), m)
                            .clicked()
                        {
                            self.cam_mount = Some(Some(m.clone()));
                        }
                    }
                })
                .response
                .labelled_by(lbl.id);
            let ask = sf::fit_params(window, cur.as_deref(), had);
            let can = !self.cam.busy && ask.is_some();
            let b = ui
                .add_enabled(can, egui::Button::new(tr("Fit to the camera")).small())
                .on_hover_text(tr(
                    "From the catalog camera: put its plates in front of the sensor (cover glass, IR cut filter…) before the sensor at their spacing, and with a mount face, set the gap after that element so that the air-equivalent length from its last surface to the sensor (each plate counted as thickness / index) is the camera's flange back (the standard value of the mount if the camera has none). Without a mount face the sensor stays where it is",
                ));
            if let Some(p) = ask.filter(|_| b.clicked()) {
                self.cam.ask(p);
            }
            self.check_ui(ui, "camera");
        });
        notes_ui(ui, &self.cam.notes);
    }
}

fn body(ui: &mut Ui, c: &mut SysWin, cats: &[String], faces: Faces, tables: &mut SysTables) {
    let weak = theme::weak_text(ui.visuals());
    let id = ui.scope_id().with("sysset");
    let shown = SysForm::of_combo(c);
    let mut f = shown.clone();
    let mut extra = ComboExtra(
        c,
        &mut tables.waves,
        &mut tables.field_kind,
        &mut tables.kinds,
    );
    form::ui(ui, &mut f, &mut extra);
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
        if definitions_link(ui, c) {
            tables.show = true;
        }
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
        let ids = sf::mount_ids(c);
        tables.waves.camera_ui(ui, &ids, sf::has_plates(c), id);
    }
    section(ui, Sec::Other, |ui| {
        global_ref_row(ui, c, faces);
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

/// グローバル座標の基準の面（全部の状態で共通）。長い ID は欄の幅で切り、指すと全部を出す
fn global_ref_row(ui: &mut Ui, c: &mut SysWin, faces: Faces) {
    use lensbench_gui_kit::widgets::fields;
    use lensbench_gui_model::global_ref as gr;
    let was = c.sys().glrs.clone();
    let mut now = was.clone();
    let text = gr::text(was.as_ref());
    // 次の行に置いたとき（左に 16 px）も見えている右端まで
    let want = fields::combo_width(ui, &text);
    let w = want.min(fields::room(ui) - 16.0);
    let pad = 2.0 * ui.spacing().button_padding.x;
    let hint = tr(
        "Origin and axes of the global coordinates: the vertex of this surface. Used by the layout, the prescription and the exported files. Shared by all states",
    );
    let mark = |_: &mut Ui| {};
    fields::row_marked(ui, tr("Global reference surface"), hint, mark, |ui, lbl| {
        let r = egui::ComboBox::from_id_salt("global_ref")
            .selected_text(&text)
            .width(w - pad)
            .truncate()
            .show_ui(ui, |ui| {
                for (at, name) in gr::choices(&faces(), c.sys().object_distance.is_some()) {
                    ui.selectable_value(&mut now, at, name);
                }
            });
        let r = r.response.labelled_by(lbl);
        if w < want {
            r.on_hover_text(&text);
        }
    });
    if now != was {
        c.sys_mut().glrs = now;
    }
}

/// コーティング・実測表・ガラス置換のテンプレート（タブ「定義」で直す）の数と、タブを開くボタン。押したら true
fn definitions_link(ui: &mut Ui, c: &SysWin) -> bool {
    let sys = c.sys();
    fields::flow(ui, |ui| {
        let mut has = Vec::new();
        for (n, name) in [
            (sys.coatings.len(), tr("Coatings")),
            (sys.coating_tables.len(), tr("Measured coating tables")),
        ] {
            if n > 0 {
                has.push(format!("{name} {n}"));
            }
        }
        if sys.glass_template.enabled {
            has.push(tr("Glass substitution template (on)").to_string());
        }
        if !has.is_empty() {
            ui.label(has.join(" · "));
        }
        ui.button(tr("Open the definitions"))
            .on_hover_text(tr(
                "Shows the Definitions tab in the table area: coatings (filters), measured coating tables and the glass substitution template",
            ))
            .clicked()
    })
}

/// ガラスカタログ: 前ほど優先。ガラスのフォルダの AGF から足す・外す・順を変える
fn glass_catalogs_ui(ui: &mut Ui, s: &mut Vec<String>, cats: &[String], weak: Color32) {
    fields::flow(ui, |ui| {
        ui.label(RichText::new(tr("Glass catalogs")).strong());
        let n = s.len();
        let (mut up, mut del) = (None, None);
        for (i, name) in s.iter().enumerate() {
            let missing = sf::glass_missing(name, cats);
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
        let rest = sf::glass_rest(s, cats);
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
    ui.label(RichText::new(tr(sf::GLASS_NOTE)).small().color(weak));
}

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
        let mut f = SysForm::of_combo(d);
        f.aperture = k;
        if k.has_value() && k != ApertureKind::Epd {
            f.ap_value = ApertureField::initial(k);
        }
        f.apply_to(d);
    }

    #[test]
    fn settings_go_to_the_project() {
        let _g = crate::english();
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
                    ui(
                        u,
                        &mut sd,
                        &[],
                        &Default::default,
                        &mut SysTables::default(),
                    );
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
                ui(
                    u,
                    &mut sd,
                    &[],
                    &Default::default,
                    &mut SysTables::default(),
                );
            });
        });
        assert_eq!(sd, before);
    }

    /// 先頭に自動で置く絞りの径（入射瞳径以外の種類）は欄の値 f.epd で変え、apply_to で文書の写しに残る。
    /// 何も変えないフレームでは写しは変わらない
    #[test]
    fn stop_diameter_goes_through_the_form() {
        let ui_ = |u: &mut Ui, sd: &mut SysWin| {
            ui(u, sd, &[], &Default::default, &mut SysTables::default())
        };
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
        let mut f = SysForm::of_combo(&sd);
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
