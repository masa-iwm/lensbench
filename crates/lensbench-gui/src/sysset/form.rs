//! 系の設定の共通の欄。
//!
//! 文書の系の値（`SysDoc`）を [`SysForm`] に移して欄で描き、描いた後に元へ書き戻す。系の窓にしかない項目は
//! [`Extra`] で差し込む。
//! 共通の項目: 開口の種類と値・エイミング・アフォーカル・テレセントリック・浮動開口・視野（種類・正規化・点・重み・
//! ケラレ係数）・波長（重み・主波長・既定の組）・環境（温度・気圧・屈折率の補正）。

use egui::{RichText, Ui};

use super::{section, Sec};
use crate::rows_ui;
use crate::state_table::mark;
use lensbench_core::system::{AfocalUnit, ApertureKind};
use lensbench_docedit::sysset::{field_unit, ApertureField};
use lensbench_gui_base::i18n::tr;
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::fields;
use lensbench_gui_model::fields::{Kind, List, Row};
use lensbench_gui_model::state_table::SysQ;
use lensbench_gui_model::sys_fields::{self as sf, SysForm};

#[path = "form_sheets.rs"]
mod sheets;

/// 片方にしかない項目を共通の欄の間に差し込む
pub(crate) trait Extra {
    /// 前に自動で置く絞りがあるか（径の欄を開口の表の終わりに出す）
    fn lead_stop(&self) -> bool {
        false
    }
    /// 開口の表の後
    fn after_aperture(&mut self, _ui: &mut Ui, _f: &SysForm) {}
    /// 視野の節の初めの行（物体）
    fn option_rows(&mut self, _ui: &mut Ui) {}
    /// 視野の種類と射影方式の欄の後（`was` は描く前の値）
    fn after_field_kind(&mut self, _ui: &mut Ui, _f: &mut SysForm, _was: &SysForm) {}
    /// 波長の表の後
    fn after_waves(&mut self, _ui: &mut Ui) {}
    /// テレセントリックの欄を出すか
    fn telecentric(&self) -> bool {
        true
    }
}

/// 数の欄。ドラッグ中・入力中は busy に
fn num(
    ui: &mut Ui,
    f: &mut SysForm,
    r: &Row<SysForm>,
    name: egui::Id,
    busy: &mut bool,
    unit: bool,
) {
    let Kind::Num(n) = &r.kind else { return };
    let suffix = if unit {
        rows_ui::suffix(n.unit)
    } else {
        String::new()
    };
    let mut out = rows_ui::num_edit(ui, f, r, n, &suffix).labelled_by(name);
    if !r.hint.is_empty() {
        out = out.on_hover_text(r.hint.as_ref());
    }
    *busy |= out.dragged() || out.has_focus();
}

/// 一覧から選ぶ欄の箱（番号 skip から後ろだけ）。名前は呼ぶ側が付ける
fn choose(
    ui: &mut Ui,
    f: &mut SysForm,
    r: &Row<SysForm>,
    id: egui::Id,
    skip: usize,
    width: Option<f32>,
) -> egui::Response {
    let Kind::Pick { all, get, set } = &r.kind else {
        return ui.label("");
    };
    let was = get(f, r.i);
    let mut now = was;
    let text = was.and_then(|k| all.get(k).copied()).unwrap_or_default();
    let mut b = egui::ComboBox::from_id_salt(id).selected_text(text);
    if let Some(w) = width {
        b = b.width(w);
    }
    let out = b.show_ui(ui, |ui| {
        for (k, name) in all.iter().enumerate().skip(skip) {
            ui.selectable_value(&mut now, Some(k), *name);
        }
    });
    if let Some(k) = now.filter(|_| now != was) {
        set(f, r.i, k);
    }
    out.response
}

/// 名前と値の行。q があれば名前の後ろに「状態ごとに変える」の印
fn line<R>(
    ui: &mut Ui,
    name: &str,
    q: Option<SysQ>,
    add: impl FnOnce(&mut Ui, egui::Id) -> R,
) -> R {
    match q {
        Some(q) => fields::row_marked(ui, name, "", |ui| mark::sys(ui, q), add),
        None => fields::row(ui, name, add),
    }
}

/// 一覧から選ぶ欄の行
fn pick(ui: &mut Ui, f: &mut SysForm, r: &Row<SysForm>, id: egui::Id, q: Option<SysQ>) {
    line(ui, &r.name, q, |ui, lbl| {
        rows_ui::hover(choose(ui, f, r, id, 0, None).labelled_by(lbl), &r.hint)
    });
}

/// チェックの行
fn tick(ui: &mut Ui, f: &mut SysForm, r: &Row<SysForm>, q: Option<SysQ>) {
    let Kind::Check { get, set } = &r.kind else {
        return;
    };
    let mut on = get(f, r.i);
    let mut out = fields::check_marked(
        ui,
        &mut on,
        &r.name,
        q.map(|q| move |ui: &mut Ui| mark::sys(ui, q)),
    );
    if !r.hint.is_empty() {
        out = out.on_hover_text(r.hint.as_ref());
    }
    if out.changed() {
        set(f, r.i, on);
    }
}

/// 共通の欄を描く。ドラッグ中・入力中なら true
pub(crate) fn ui(ui: &mut Ui, f: &mut SysForm, ex: &mut dyn Extra) -> bool {
    let id = ui.scope_id().with("sysform");
    let mut busy = false;

    section(ui, Sec::Aperture, |ui| {
        pick(
            ui,
            f,
            &sf::aperture_kind(),
            id.with("apk"),
            Some(SysQ::ApType),
        );
        for (i, r) in sf::aperture_rows(f, ex.lead_stop()).iter().enumerate() {
            // 初めの行は開口の値（光線で決める開口には無い）、後ろは絞りの径
            let value = i == 0 && f.aperture != ApertureKind::Float;
            // 長さの単位は名前に入っている
            let unit = f.aperture.has_value() && value;
            line(ui, &r.name, value.then_some(SysQ::ApValue), |ui, lbl| {
                num(ui, f, r, lbl, &mut busy, unit)
            });
        }
        pick(ui, f, &sf::apodization_kind(), id.with("apod"), None);
        if let Some(r) = sf::apodization_factor(f) {
            line(ui, &r.name, None, |ui, lbl| {
                num(ui, f, &r, lbl, &mut busy, false)
            });
        }
        ex.after_aperture(ui, f);
        ui.separator();
        // エイミング・像空間・浮動開口
        pick(ui, f, &sf::aiming(), id.with("aim"), None);
        if ex.telecentric() {
            tick(ui, f, &sf::telecentric(), Some(SysQ::Telecentric));
        }
        fields::row(ui, tr("Image space"), |ui, _| {
            let mut on = f.afocal.is_some();
            if ui.checkbox(&mut on, tr("Afocal")).changed() {
                f.afocal = on.then(AfocalUnit::default);
            }
            if f.afocal.is_some() {
                let r = sf::afocal();
                choose(ui, f, &r, id.with("afu"), 1, Some(80.0)).accessible_name(r.name.as_ref());
            }
        });
        for r in sf::clips() {
            tick(ui, f, &r, None);
        }
        tick(ui, f, &sf::unpolarized(), None);
        for r in sf::polarization_rows(f) {
            line(ui, &r.name, None, |ui, lbl| {
                num(ui, f, &r, lbl, &mut busy, true)
            });
        }
    });
    section(ui, Sec::Fields, |ui| {
        ex.option_rows(ui);
        fields_ui(ui, f, ex, id, &mut busy);
    });
    section(ui, Sec::Waves, |ui| {
        waves_ui(ui, f, id, &mut busy);
        ex.after_waves(ui);
    });
    section(ui, Sec::Env, |ui| {
        for (q, r) in sf::env_rows() {
            if matches!(r.kind, Kind::Num(_)) {
                line(ui, &r.name, Some(q), |ui, lbl| {
                    num(ui, f, &r, lbl, &mut busy, true)
                });
            } else {
                tick(ui, f, &r, Some(q));
            }
        }
        let weak = theme::weak_text(ui.visuals());
        ui.label(RichText::new(sf::env_note()).small().color(weak));
    });
    busy
}

/// 視野の種類・正規化・点の表
fn fields_ui(ui: &mut Ui, f: &mut SysForm, ex: &mut dyn Extra, id: egui::Id, busy: &mut bool) {
    let was = f.clone();
    let weak = theme::weak_text(ui.visuals());
    pick(
        ui,
        f,
        &sf::field_kind(f),
        id.with("fk"),
        Some(SysQ::FieldType),
    );
    for r in sf::projection_rows(f) {
        match &r.kind {
            Kind::Pick { .. } => pick(ui, f, &r, id.with("proj"), None),
            _ => surface(ui, f, &r),
        }
    }
    ex.after_field_kind(ui, f, &was);
    pick(ui, f, &sf::field_norm(), id.with("fnorm"), None);
    let solve = sf::solve_rows(f);
    if !solve.is_empty() {
        pick(ui, f, &solve[0], id.with("sc"), None);
        // 条件を変えたら、面の欄は新しい条件の物
        for r in sf::solve_rows(f).iter().skip(1) {
            surface(ui, f, r);
        }
        ui.label(RichText::new(tr(sf::SOLVE_NOTE)).small().color(weak));
    }
    // ケラレ係数の列は持っているときか、選んだときだけ出す
    let vid = id.with("show_vig");
    let mut show_vig = ui
        .data(|d| d.get_temp::<bool>(vid))
        .unwrap_or_else(|| sf::has_vig(f));
    if fields::check(ui, &mut show_vig, tr("Vignetting factors")).changed() {
        ui.data_mut(|d| d.insert_temp(vid, show_vig));
    }
    if show_vig || f.vig_os {
        tick(ui, f, &sf::vig_interp(), None);
    }
    let unit = field_unit(f.field_kind);
    let mut sh = sheets::FieldUi(sf::FieldSheet {
        fields: &mut f.fields,
        from: &mut f.from.fields,
        vig: show_vig,
        unit,
    });
    let (_, b) = lensbench_gui_kit::widgets::sheet::show_temp(ui, id.with("fields"), &mut sh);
    *busy |= b;
}

/// 字の欄（条件で定める視野の面、射影方式の係数・表）
fn surface(ui: &mut Ui, f: &mut SysForm, r: &Row<SysForm>) {
    let Kind::Word {
        list: List::Free,
        empty,
        get,
        set,
    } = &r.kind
    else {
        return;
    };
    let was = get(f, r.i);
    let mut t = was.clone();
    fields::row(ui, &r.name, |ui, lbl| {
        let wide = rows_ui::hint_width(ui, empty, 70.0);
        let out = lensbench_gui_kit::widgets::word(ui, &mut t, |e| {
            e.hint_text(*empty).desired_width(wide)
        });
        rows_ui::hover(out.labelled_by(lbl), &r.hint);
    });
    if t != was {
        set(f, r.i, t);
    }
}

/// 波長の表と既定の組
fn waves_ui(ui: &mut Ui, f: &mut SysForm, id: egui::Id, busy: &mut bool) {
    let weak = theme::weak_text(ui.visuals());
    let (_, b) = lensbench_gui_kit::widgets::sheet::show_temp(
        ui,
        id.with("waves"),
        &mut sheets::WaveUi(sf::WaveSheet { f }),
    );
    *busy |= b;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(tr("Presets:")).small().color(weak));
        for (name, set) in sf::PRESETS {
            if ui.small_button(*name).clicked() {
                sf::use_preset(f, set);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use lensbench_docedit::sys_doc::SysDoc;
    use lensbench_docedit::sys_parts::SysParts;
    use serde_json::json;

    /// 前の絞り（半径 semi）だけの文書の系の値
    fn lead_only(aperture: serde_json::Value, semi: f64) -> SysDoc {
        let doc = crate::combo::test_doc(
            aperture,
            vec![
                json!({"type": "stop", "semi": semi}),
                json!({"type": "air", "t": 5.0}),
            ],
        );
        SysDoc::new(&doc, None, &Default::default())
    }

    #[test]
    fn combo_round_trips() {
        let mut c = lead_only(json!({"type": "float", "value": 0.0}), 1.5);
        c.set_afocal(Some(AfocalUnit::Degrees));
        let f = SysForm::of_combo(&c);
        assert_eq!(f.epd, 3.0);
        let mut t = c.clone();
        f.apply_to(&mut t);
        assert_eq!(t, c);
        // 種類を変えて戻しても入射瞳径は残る（EPD 10 → F 値 → EPD。前の絞りの径が入射瞳径を覚えている）
        let mut c = lead_only(json!({"type": "epd", "value": 10.0}), 5.0);
        let mut f = SysForm::of_combo(&c);
        f.aperture = ApertureKind::FNum;
        f.ap_value = 5.0;
        f.apply_to(&mut c);
        let mut f = SysForm::of_combo(&c);
        f.aperture = ApertureKind::Epd;
        f.apply_to(&mut c);
        assert_eq!(
            (2.0 * SysParts::lead_semi(&c), c.sys().aperture.value),
            (10.0, 10.0)
        );
        // ケラレ係数の求め方はプロジェクトの vig_interp（既定の連続は書かない）
        let doc = |c: &SysDoc| serde_json::to_value(c.doc()).unwrap();
        let mut f = SysForm::of_combo(&c);
        f.vig_os = true;
        f.apply_to(&mut c);
        assert_eq!(doc(&c)["vig_interp"], "opticstudio");
        f.vig_os = false;
        f.apply_to(&mut c);
        assert!(doc(&c).get("vig_interp").is_none());
    }
}
