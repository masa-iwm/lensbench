//! 引数・設定の一覧から作る入力欄（egui）。一覧の型と値の決まりは [`lensbench_gui_base::argform`]、
//! 解析の引数の一覧は計算の登録簿から引く。

use lensbench_core::LockExt;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, OnceLock};

use egui::{RichText, Ui};
use serde_json::{json, Value};

use lensbench_gui_base::argform::{exclusive_groups, split, step_text, ArgSpec};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::theme;

pub(crate) mod schema;

/// 同梱の解析の引数で、短い名前も短い説明の頭も無いもの（「解析 引数: 説明」の一覧。空が正しい。結合試験 tests/argform_titles.rs）
pub(crate) fn args_without_titles() -> Vec<String> {
    let mut v = Vec::new();
    for (cmd, _, _) in lensbench_gui_base::analyses::ANALYSES {
        for s in analysis_specs(cmd).iter() {
            if s.name != "save" && s.untitled() {
                v.push(format!("{cmd} {}: {}", s.name, s.doc));
            }
        }
    }
    v
}

/// 解析 `cmd` の引数の一覧（CLI の定義から。プロセスの中で 1 度だけ作る）
pub(crate) fn analysis_specs(cmd: &str) -> std::sync::Arc<[ArgSpec]> {
    static CACHE: OnceLock<Mutex<HashMap<String, std::sync::Arc<[ArgSpec]>>>> = OnceLock::new();
    let mut c = CACHE.get_or_init(Default::default).lock_ok();
    c.entry(cmd.to_string())
        .or_insert_with(|| {
            let args = lensbench_engine::params::analysis_args(cmd).unwrap_or_default();
            lensbench_gui_base::argform::analysis_specs(cmd, args).into()
        })
        .clone()
}

/// 設定のオブジェクトの欄の項目（拡張の解析の [`crate::ext::ObjectArg`]。`chosen` は specs_from で選んだプラグイン）
pub(crate) fn object_specs(o: &crate::ext::ObjectArg, chosen: Option<&str>) -> Vec<ArgSpec> {
    ArgSpec::parse_list(&Value::Array(o.specs_for(chosen)))
}

/// これより狭い所では、名前を折り返し、値の欄を縮める
const NARROW: f32 = 360.0;
/// 狭い所の、値の欄の幅と、値・単位・既定に戻す印を合わせて残す幅
const FIELD_W: f32 = 90.0;
const VALUE_W: f32 = 140.0;

/// 欄を並べる（名前・入力・単位・既定に戻す）。一緒に使えない旗は 1 つの選択に。値を変えたら true
/// （文字の欄は入力を終えたとき・Enter・数の欄の ↑↓）
pub(crate) fn form(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    specs: &[&ArgSpec],
    vals: &mut BTreeMap<String, String>,
) -> bool {
    let weak = theme::weak_text(ui.visuals());
    let mut changed = false;
    let groups = exclusive_groups(specs);
    // 狭い区画では名前を折り返して、値の欄を右端の中に収める
    let room = ui.available_width();
    let narrow = room < NARROW;
    let name_w = (room - VALUE_W).max(80.0);
    let in_group = |i: usize| groups.iter().find(|g| g.contains(&i));
    // 広い区画での列の幅を、狭くした後に引き継がない
    egui::Grid::new(("argform", salt, narrow))
        .num_columns(3)
        .spacing([8.0, 3.0])
        .striped(true)
        .show(ui, |ui| {
            for (i, s) in specs.iter().enumerate() {
                if let Some(g) = in_group(i) {
                    if g[0] == i {
                        changed |= choice_group(ui, salt, specs, g, vals);
                    }
                    continue;
                }
                let set = vals.get(&s.name).is_some_and(|t| !t.trim().is_empty());
                let unit = s.unit_text();
                let mut label = RichText::new(s.title());
                if set {
                    label = label.strong();
                }
                // 折り返した名前の高さを先に取る（1 行の高さで置くと、行が足りず隣の行に重なる）
                let (size, name): (_, egui::WidgetText) = if narrow {
                    let g = egui::WidgetText::from(label).into_galley(
                        ui,
                        Some(egui::TextWrapMode::Wrap),
                        name_w,
                        egui::TextStyle::Body,
                    );
                    (g.size(), g.into())
                } else {
                    (egui::vec2(0.0, 0.0), label.into())
                };
                let size = size.max(egui::vec2(0.0, ui.spacing().interact_size.y));
                let row = egui::Layout::left_to_right(egui::Align::Center);
                ui.allocate_ui_with_layout(size, row, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let r = ui.label(name);
                    if s.required {
                        ui.label(RichText::new("*").color(ui.visuals().warn_fg_color))
                            .on_hover_text(tr("Required value"));
                    }
                    r.on_hover_ui(|ui| tip(ui, s));
                });
                ui.horizontal(|ui| {
                    let t = vals.entry(s.name.clone()).or_default();
                    match s.ty.as_str() {
                        "flag" => {
                            let def = s.default == json!(true) || s.default.as_f64() == Some(1.0);
                            let mut b = match s.value(t) {
                                Ok(Some(v)) => v == json!(true),
                                _ => def,
                            };
                            if ui.checkbox(&mut b, "").accessible_name(s.title()).changed() {
                                *t = if b == def {
                                    String::new()
                                } else {
                                    b.to_string()
                                };
                                changed = true;
                            }
                        }
                        "choice" => {
                            let def = s.default_text();
                            let shown = if t.trim().is_empty() {
                                if def.is_empty() {
                                    tr("(default)").to_string()
                                } else {
                                    trf("{} (default)", &[&s.choice_text(&def)])
                                }
                            } else {
                                s.choice_text(t)
                            };
                            let mut combo =
                                egui::ComboBox::from_id_salt(("argchoice", salt, &s.name));
                            if narrow {
                                combo = combo.truncate().width(FIELD_W);
                            }
                            combo
                                .selected_text(shown)
                                .show_ui(ui, |ui| {
                                    if ui.selectable_label(t.is_empty(), tr("(default)")).clicked()
                                    {
                                        t.clear();
                                        changed = true;
                                    }
                                    for c in &s.choices {
                                        if ui.selectable_label(t == c, s.choice_text(c)).clicked() {
                                            *t = if *c == def { String::new() } else { c.clone() };
                                            changed = true;
                                        }
                                    }
                                }).response.accessible_name(s.title());
                        }
                        "set" => {
                                    // 選ばなければすべて（空の欄）
                                    let mut on: Vec<String> =
                                        split(t).map(str::to_string).collect();
                                    for c in &s.choices {
                                        let mut b = on.contains(c);
                                        if ui.checkbox(&mut b, s.choice_text(c)).changed() {
                                            if b {
                                                on.push(c.clone());
                                            } else {
                                                on.retain(|x| x != c);
                                            }
                                            // 選択肢の順にそろえる
                                            *t = s
                                                .choices
                                                .iter()
                                                .filter(|x| on.contains(x))
                                                .cloned()
                                                .collect::<Vec<_>>()
                                                .join(", ");
                                            changed = true;
                                        }
                                    }
                                }
                        _ => {
                            let hint = match (s.default_text(), s.ty.as_str()) {
                                _ if s.hint.is_some() => tr(s.hint.unwrap_or_default()).to_string(),
                                (d, _) if !d.is_empty() => d,
                                (_, "nums") if s.required => tr("a, b, … (required)").to_string(),
                                (_, "nums") => tr("Auto (a, b, …)").to_string(),
                                _ if s.required => tr("required").to_string(),
                                _ => tr("Auto").to_string(),
                            };
                            let w = if matches!(
                                s.ty.as_str(),
                                "path" | "str" | "nums" | "surface" | "counts" | "keys" | "names"
                            ) {
                                if narrow {
                                    FIELD_W
                                } else {
                                    180.0
                                }
                            } else {
                                90.0
                            };
                            let r = ui.add(
                                egui::TextEdit::singleline(t)
                                    .hint_text(hint)
                                    .desired_width(w),
                            );
                            let num = matches!(s.ty.as_str(), "num" | "count" | "int" | "surface");
                            if num && r.has_focus() {
                                // ほかの数の欄と同じ刻み（素の ↑↓・Alt+↑↓ は 0.1、Shift で 1、Ctrl で 0.01、整数は 1・Shift 10。
                                // PageUp/PageDown は 10 倍）
                                let int = s.ty != "num";
                                let mut key = lensbench_gui_kit::widgets::num::take_alt_arrows(ui);
                                if key.is_none() {
                                    // 素の ↑↓（Shift・Ctrl つきも）。単一行の欄では ↑↓ に使い道が無い
                                    key = ui.input_mut(|i| {
                                        // 余分な Shift を無視して合わせるので、Shift つきを先に
                                        [
                                            egui::Modifiers::SHIFT,
                                            egui::Modifiers::COMMAND,
                                            egui::Modifiers::NONE,
                                        ]
                                        .into_iter()
                                        .find_map(|m| {
                                            let up = i.consume_key(m, egui::Key::ArrowUp);
                                            let down = i.consume_key(m, egui::Key::ArrowDown);
                                            (up != down).then_some((if up { 1.0 } else { -1.0 }, m))
                                        })
                                    });
                                }
                                if let Some((n, m)) = key {
                                    let d = lensbench_gui_kit::widgets::num::key_step(m, int) * n;
                                    if let Some(n) = step_text(t, &s.default, &s.ty, d)
                                        .filter(|n| s.value(n).is_ok())
                                    {
                                        *t = n;
                                        changed = true;
                                    }
                                }
                            }
                            let r = if num {
                                r.on_hover_text(tr(
                                    "↑↓ steps the value by 0.1 (Shift 1, Ctrl 0.01; integers by 1, Shift 10). PageUp/PageDown steps 10 times as much",
                                ))
                            } else {
                                r
                            }
                            // 読み上げ・操作の通し確認で欄を名前で探せるように（見出しは左の列の別の部品）
                            .accessible_name(s.title());
                            let bad = s.value(t).is_err();
                            if bad {
                                ui.colored_label(ui.visuals().error_fg_color, "⚠")
                                    .on_hover_text(s.value(t).err().unwrap_or_default());
                            }
                            if r.lost_focus() && !bad {
                                changed = true;
                            }
                            if s.ty == "path" {
                                let start = ui
                                    .small_button("…")
                                    .on_hover_text(tr("Choose a file"))
                                    .clicked();
                                // 欄ごとに区別する（ui.id() は兄弟の Ui で同じになる）
                                let key = format!(
                                    "arg-path-{:?}",
                                    egui::Id::unique(("argpath", salt, &s.name))
                                );
                                if let Some(p) =
                                    crate::files::open(&key, start, crate::files::FileDialog::new)
                                {
                                    *t = p.display().to_string();
                                    changed = true;
                                }
                            }
                        }
                    }
                    if !unit.is_empty() {
                        ui.label(RichText::new(&unit).small().color(weak));
                    }
                });
                if reset_button(ui, set) {
                    vals.remove(&s.name);
                    changed = true;
                }
                ui.end_row();
            }
        });
    // 空の欄は持たない（並びの保存を小さく）
    vals.retain(|_, t| !t.trim().is_empty());
    changed
}

/// 欄の名前に乗せたときの説明（引数の名前・説明・単位・既定）
fn tip(ui: &mut Ui, s: &ArgSpec) {
    ui.label(RichText::new(&s.name).monospace().strong());
    if !s.doc_text().is_empty() {
        ui.label(s.doc_text());
    }
    if !s.unit.is_empty() {
        ui.label(format!("[{}]", s.unit));
    }
    let d = s.default_text();
    if !d.is_empty() {
        ui.label(trf("Default: {}", &[&d]));
    }
}

fn reset_button(ui: &mut Ui, set: bool) -> bool {
    ui.add_enabled(
        set,
        egui::Button::new(RichText::new("↺").small()).frame(false),
    )
    .on_hover_text(tr("Reset to default"))
    .clicked()
}

/// 一緒に使えない旗の組を 1 つの選択（既定・旗のどれか）で
fn choice_group(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    specs: &[&ArgSpec],
    g: &[usize],
    vals: &mut BTreeMap<String, String>,
) -> bool {
    let mut changed = false;
    let on = g.iter().copied().find(|&k| {
        vals.get(&specs[k].name)
            .is_some_and(|t| t == "true" || t == "1")
    });
    let r = ui.label(if on.is_some() {
        RichText::new(tr("Method")).strong()
    } else {
        RichText::new(tr("Method"))
    });
    r.on_hover_ui(|ui| {
        ui.label(tr("Pick one (they can't be combined)"));
        for &k in g {
            ui.separator();
            tip(ui, specs[k]);
        }
    });
    let shown = on.map_or_else(|| tr("Auto (default)").to_string(), |k| specs[k].title());
    egui::ComboBox::from_id_salt(("argexcl", salt, &specs[g[0]].name))
        .selected_text(shown)
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(on.is_none(), tr("Auto (default)"))
                .clicked()
            {
                for &k in g {
                    vals.remove(&specs[k].name);
                }
                changed = true;
            }
            for &k in g {
                let r = ui.selectable_label(on == Some(k), specs[k].title());
                let r = r.on_hover_text(specs[k].doc_text());
                if r.clicked() {
                    for &j in g {
                        vals.remove(&specs[j].name);
                    }
                    vals.insert(specs[k].name.clone(), "true".into());
                    changed = true;
                }
            }
        })
        .response
        .accessible_name(specs[g[0]].title());
    if reset_button(ui, on.is_some()) {
        for &k in g {
            vals.remove(&specs[k].name);
        }
        changed = true;
    }
    ui.end_row();
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⚙ 設定の数の欄の ↑↓ はほかの数の欄と同じ刻み（↑↓ 0.1・Shift 1・Ctrl 0.01、整数は 1・Shift 10、PageUp/PageDown は 10 倍）
    #[test]
    fn arrow_keys_step_like_other_number_fields() {
        use egui_kittest::kittest::{by, Queryable};
        let _g = crate::serve_lock();
        crate::i18n::set(lensbench_gui_base::i18n::Lang::En);
        let mut w = spec("wave", "num");
        w.default = json!(0.5);
        let mut r = spec("rings", "count");
        r.default = json!(3);
        let specs = [w, r];
        let mut h = egui_kittest::Harness::builder()
            // 試験の機械には日本語のフォント（▲ ↑ などを持つ）が無いことがある。egui 0.37 の kittest は既定で欠けた字に panic する
            .allow_missing_glyphs()
            .with_size(egui::vec2(600.0, 300.0))
            .build_ui_state(
                move |ui, vals: &mut BTreeMap<String, String>| {
                    let refs: Vec<&ArgSpec> = specs.iter().collect();
                    form(ui, "t", &refs, vals);
                },
                BTreeMap::new(),
            );
        let key = |h: &mut egui_kittest::Harness<'_, BTreeMap<String, String>>,
                   m: egui::Modifiers,
                   k: egui::Key| {
            h.key_press_modifiers(m, k);
            h.run_steps(2);
        };
        let field = |h: &egui_kittest::Harness<'_, BTreeMap<String, String>>, k: usize| {
            h.get_all(by().role(egui::accesskit::Role::TextInput))
                .nth(k)
                .expect("text field")
                .focus();
        };
        field(&h, 0);
        h.run_steps(2);
        let m = egui::Modifiers::NONE;
        key(&mut h, m, egui::Key::ArrowUp);
        assert_eq!(h.state()["wave"], "0.6");
        key(&mut h, egui::Modifiers::SHIFT, egui::Key::ArrowUp);
        assert_eq!(h.state()["wave"], "1.6");
        key(&mut h, egui::Modifiers::COMMAND, egui::Key::ArrowDown);
        assert_eq!(h.state()["wave"], "1.59");
        key(&mut h, egui::Modifiers::ALT, egui::Key::ArrowUp);
        assert_eq!(h.state()["wave"], "1.69");
        key(&mut h, m, egui::Key::PageDown);
        assert_eq!(h.state()["wave"], "0.69");
        field(&h, 1);
        h.run_steps(2);
        key(&mut h, m, egui::Key::ArrowUp);
        assert_eq!(h.state()["rings"], "4");
        key(&mut h, egui::Modifiers::SHIFT, egui::Key::ArrowUp);
        assert_eq!(h.state()["rings"], "14");
    }

    fn spec(name: &str, ty: &str) -> ArgSpec {
        ArgSpec {
            name: name.into(),
            ty: ty.into(),
            ..Default::default()
        }
    }
}
