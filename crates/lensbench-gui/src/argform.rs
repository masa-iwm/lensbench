//! 引数・設定の一覧から作る入力欄（egui）。一覧の型と値の決まりは [`lensbench_gui_base::argform`]、
//! 解析の引数の一覧は計算の登録簿から引く。

use lensbench_core::LockExt;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, OnceLock};

use egui::{RichText, Ui};
use serde_json::json;

use lensbench_gui_base::argform::{exclusive_groups, split, step_text, ArgSpec};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::widgets::fields::{self, combo_width, room, text_width, Widths};
use lensbench_gui_model::ext::ObjectArg;
use lensbench_gui_model::run_set::desc::Desc;

/// 設定の記述（[`Desc`]）から欄を並べる口
pub(crate) trait DescUi {
    /// 欄を並べる（names の順）。値を変えたら true
    fn ui(
        &self,
        ui: &mut Ui,
        salt: &str,
        vals: &mut BTreeMap<String, String>,
        names: &[&str],
    ) -> bool;
}

impl DescUi for Desc {
    fn ui(
        &self,
        ui: &mut Ui,
        salt: &str,
        vals: &mut BTreeMap<String, String>,
        names: &[&str],
    ) -> bool {
        form(ui, (self.id(), salt), &self.pick(names), vals)
    }
}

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

/// 解析 cmd の設定のオブジェクトの欄 o の、選んだプラグイン（あれば）と項目。args は引数の欄の字
pub(crate) fn object_specs(
    o: &ObjectArg,
    cmd: &str,
    args: &BTreeMap<String, String>,
) -> (Option<String>, Vec<ArgSpec>) {
    let chosen = o.chosen_plugin(&analysis_specs(cmd), |n| args.get(n).cloned());
    let specs = o.fields(chosen.as_deref(), lensbench_engine::params::plugin_params);
    (chosen, specs)
}

/// 名前の列に入る名前の幅の上限
const NAME_MAX: f32 = 240.0;

/// k 番目の行（1 行おきに地を付ける）
fn row<R>(
    ui: &mut Ui,
    k: usize,
    w: Widths,
    name: impl FnOnce(&mut Ui),
    value: impl FnOnce(&mut Ui) -> R,
) -> R {
    let bg = ui.painter().add(egui::Shape::Noop);
    let r = ui.scope(|ui| {
        fields::place(ui, w, name, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                value(ui)
            })
            .inner
        })
    });
    if k % 2 == 1 {
        let rect = egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), r.response.rect.y_range());
        let color = ui.visuals().faint_bg_color;
        ui.painter()
            .set(bg, egui::Shape::rect_filled(rect, 2.0, color));
    }
    r.inner
}

/// 選びの欄に出す文字。空なら既定で、「（デフォルト）」は入る幅（room）があるときだけ付ける
fn choice_shown(ui: &Ui, s: &ArgSpec, t: &str, room: f32) -> String {
    let def = s.default_text();
    if !t.trim().is_empty() {
        return s.choice_text(t);
    } else if def.is_empty() {
        return tr("(default)").to_string();
    }
    let short = s.choice_text(&def);
    let full = trf("{} (default)", &[&short]);
    if combo_width(ui, &full) <= room {
        full
    } else {
        short
    }
}

/// 値を次の行に置いたときに使える幅
fn value_room(ui: &Ui) -> f32 {
    room(ui) - 16.0 - RESET_W
}

/// 文字の欄の幅（数は短く、名前・一覧・パスは長く）
fn text_field_width(ty: &str) -> f32 {
    let long = [
        "path", "str", "surface", "surfaces", "counts", "keys", "names",
    ];
    // 数の並びの既定（迷光の PST の角度は 10 個）が「…」にならない幅
    if ty == "nums" {
        260.0
    } else if long.contains(&ty) {
        180.0
    } else {
        90.0
    }
}

/// パスの欄の後ろに置く、ファイルを選ぶ「…」の幅
fn path_button(ty: &str) -> f32 {
    if ty == "path" {
        30.0
    } else {
        0.0
    }
}

/// 名前の字（既定から変えた欄は太く）
fn name_text(name: &str, set: bool) -> RichText {
    let t = RichText::new(name);
    if set {
        t.strong()
    } else {
        t
    }
}

/// 欄を並べる（名前・入力・単位・既定に戻す）。一緒に使えない旗は 1 つの選択に。値を変えたら true
/// （文字の欄は入力を終えたとき・Enter・数の欄の ↑↓）
pub(crate) fn form(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    specs: &[&ArgSpec],
    vals: &mut BTreeMap<String, String>,
) -> bool {
    let mut changed = false;
    let groups = exclusive_groups(specs);
    let in_group = |i: usize| groups.iter().find(|g| g.contains(&i));
    let set = |vals: &BTreeMap<String, String>, s: &ArgSpec| {
        vals.get(&s.name).is_some_and(|t| !t.trim().is_empty())
    };
    let name_w = |ui: &Ui, s: &ArgSpec, set: bool| {
        let star = if s.required { 10.0 } else { 0.0 };
        text_width(ui, name_text(&s.title(), set), egui::TextStyle::Body) + star
    };
    let col = (specs.iter().enumerate())
        .filter(|(i, _)| in_group(*i).is_none())
        .map(|(_, s)| name_w(ui, s, set(vals, s)))
        .filter(|w| *w <= NAME_MAX.min(ui.available_width() * 0.5))
        .fold(0.0, f32::max);
    ui.push_id(("argform", salt), |ui| {
        let mut k = 0;
        for (i, s) in specs.iter().enumerate() {
            if let Some(g) = in_group(i) {
                if g[0] == i {
                    changed |= choice_group(ui, salt, (k, col), specs, g, vals);
                    k += 1;
                }
                continue;
            }
            let on = set(vals, s);
            let unit = s.unit_text();
            let value = match s.ty.as_str() {
                "flag" => ui.spacing().icon_width,
                "choice" => {
                    let t = vals.get(&s.name).map_or("", String::as_str);
                    combo_width(ui, &choice_shown(ui, s, t, value_room(ui)))
                }
                // 何行にもなる選びは、名前の下で幅いっぱいを使う
                "set" => f32::INFINITY,
                ty => {
                    // 空のときの薄い字が切れず、長い字の欄は書いた字も見える幅（書いた字では変えない）
                    let w = text_width(ui, s.hint_text(), egui::TextStyle::Body) + 20.0;
                    let long = text_field_width(ty);
                    let w = w.max(long * 0.7);
                    w.min(long) + path_button(ty)
                }
            };
            let unit_w = if unit.is_empty() {
                0.0
            } else {
                text_width(ui, unit.as_str(), egui::TextStyle::Small) + 4.0
            };
            let tail = unit_w + RESET_W;
            let w = Widths {
                col,
                name: name_w(ui, s, on),
                value: value + tail,
            };
            let name = |ui: &mut Ui| {
                let r = ui.label(name_text(&s.title(), on));
                if s.required {
                    ui.label(RichText::new("*").color(ui.visuals().warn_fg_color))
                        .on_hover_text(tr("Required value"));
                }
                r.on_hover_ui(|ui| tip(ui, s));
            };
            changed |= row(ui, k, w, name, |ui| {
                let mut c = value_ui(ui, salt, s, vals, (value, tail));
                if !unit.is_empty() {
                    let weak = lensbench_gui_kit::theme::weak_text(ui.visuals());
                    ui.label(RichText::new(&unit).small().color(weak));
                }
                if reset_button(ui, on) {
                    vals.remove(&s.name);
                    c = true;
                }
                c
            });
            k += 1;
        }
    });
    // 空の欄は持たない（並びの保存を小さく）
    vals.retain(|_, t| !t.trim().is_empty());
    changed
}

/// 戻す印の幅（間を含む）
const RESET_W: f32 = 22.0;

/// 欄 s の値の部品。natural は折らずに要る幅、tail は後ろに置く物の幅。値を変えたら true
fn value_ui(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    s: &ArgSpec,
    vals: &mut BTreeMap<String, String>,
    (natural, tail): (f32, f32),
) -> bool {
    let mut changed = false;
    // 置ける幅（後ろの物の分を残す）
    let room = (ui.available_width() - tail).max(40.0);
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
            let shown = choice_shown(ui, s, t, natural);
            let mut combo = egui::ComboBox::from_id_salt(("argchoice", salt, &s.name));
            if ui.available_width() < natural + tail {
                combo = combo.truncate().width(room);
            }
            combo
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(t.is_empty(), tr("(default)")).clicked() {
                        t.clear();
                        changed = true;
                    }
                    for c in &s.choices {
                        if ui.selectable_label(t == c, s.choice_text(c)).clicked() {
                            *t = if *c == def { String::new() } else { c.clone() };
                            changed = true;
                        }
                    }
                })
                .response
                .accessible_name(s.title());
        }
        "set" => {
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(room);
                // 選ばなければすべて（空の欄）
                let mut on: Vec<String> = split(t).map(str::to_string).collect();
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
            });
        }
        _ => {
            let hint = s.hint_text();
            let was = t.clone();
            let w = (room - path_button(&s.ty)).min(text_field_width(&s.ty));
            let r = ui.add(
                egui::TextEdit::singleline(t)
                    .hint_text(hint)
                    .desired_width(w),
            );
            // Esc でやめたら、欄に入ったときの字に戻す
            let was_id = r.id.with("arg-was");
            if r.gained_focus() {
                ui.data_mut(|d| d.insert_temp(was_id, was));
            } else if r.lost_focus() {
                let was = ui.data_mut(|d| d.remove_temp::<String>(was_id));
                if let Some(was) = was.filter(|_| ui.input(|i| i.key_pressed(egui::Key::Escape))) {
                    *t = was;
                }
            }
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
                    if let Some(n) =
                        step_text(t, &s.default, &s.ty, d).filter(|n| s.value(n).is_ok())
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
                if let Some(p) = crate::files::open(&key, start, crate::files::FileDialog::new) {
                    *t = p.display().to_string();
                    changed = true;
                }
            }
        }
    }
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
    (k, col): (usize, f32),
    specs: &[&ArgSpec],
    g: &[usize],
    vals: &mut BTreeMap<String, String>,
) -> bool {
    let mut changed = false;
    let on = g.iter().copied().find(|&k| {
        vals.get(&specs[k].name)
            .is_some_and(|t| t == "true" || t == "1")
    });
    let name = name_text(tr("Method"), on.is_some());
    let shown = on.map_or_else(|| tr("Auto (default)").to_string(), |k| specs[k].title());
    let w = Widths {
        col,
        name: text_width(ui, name.clone(), egui::TextStyle::Body),
        value: combo_width(ui, &shown) + RESET_W,
    };
    let label = |ui: &mut Ui| {
        let r = ui.label(name.clone());
        r.on_hover_ui(|ui| {
            ui.label(tr("Pick one (they can't be combined)"));
            for &k in g {
                ui.separator();
                tip(ui, specs[k]);
            }
        });
    };
    row(ui, k, w, label, |ui| {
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
    });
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
