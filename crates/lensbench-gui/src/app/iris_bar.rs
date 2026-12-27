//! 絞りのスライダー（条件の帯の「絞り」で、帯の下に出す）。動かすと計算の側に位置を当てる（serve の `motion_at`）。文書は
//! 変えず、元に戻すの段にも積まない。しまうと開放に戻す

use super::*;
use lensbench_gui_kit::widgets::Num;
use lensbench_gui_model::iris::{self, Iris, Scale};

/// 文書ごとの絞りのスライダー
#[derive(Default)]
pub(super) struct IrisBar {
    shown: bool,
    /// 選んだ F 値（None は開放）
    pub(super) asked: Option<f64>,
    /// 計算の側に当てている位置（最後の返事の `at`）
    held: Value,
    /// 計算の側に頼んだ位置
    pub(super) sent: Value,
    /// 計算の側の絞りの様子。F 値の無いシステムでは None
    now: Option<Iris>,
    /// 当てたときの注意
    notes: Vec<String>,
}

impl IrisBar {
    /// 絞っていれば、当てている F 値
    pub(super) fn stopped(&self) -> Option<f64> {
        self.asked.and(self.now.as_ref()).map(|i| i.f_number)
    }

    /// 選んだ値を当てられなかった（計算の側は前の位置のまま）: 前の位置に戻す
    pub(super) fn refused(&mut self) {
        self.sent = self.held.clone();
        let f = iris_of(&self.held);
        self.asked = f.filter(|_| iris::at(f) == self.held);
    }

    fn read(&mut self, v: &Value) {
        self.now = Iris::read(v);
        self.held = v["at"].clone();
        self.sent = self.held.clone();
        self.notes = (v["at_notes"].as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .map(lensbench_core::i18n::warning)
            .collect();
    }
}

/// 位置 at の絞りの F 値
fn iris_of(at: &Value) -> Option<f64> {
    at["iris"].as_f64()
}

impl Core {
    pub(super) fn iris_shown(&self) -> bool {
        self.d.iris.shown && self.d.sys.summary.is_some()
    }

    /// スライダーを出す・しまう。しまうと開放に戻す
    pub(super) fn show_iris(&mut self, on: bool) {
        self.d.iris.shown = on;
        if !on {
            self.d.iris.asked = None;
        }
    }

    /// 組合せの図の下書きの読み方（絞りの位置も当てる）
    pub(super) fn figure_req(&self, p: &Path) -> lensbench_engine::LoadReq {
        let at = |f| lensbench_project::motions::MotionPos {
            name: lensbench_project::motions::IRIS.into(),
            at: Some(f),
        };
        lensbench_engine::LoadReq {
            at: Some(self.d.iris.asked.map(at).into_iter().collect()),
            ..self.load_req(p)
        }
    }

    /// システムを読んだ返事 v。same は同じ文書の組み直し（違う文書なら開放から）
    pub(super) fn iris_loaded(&mut self, v: &Value, same: bool) {
        let follower = self.d.popup_doc.copies.follower;
        let b = &mut self.d.iris;
        let had = iris_of(&b.sent);
        b.read(v);
        let has = iris_of(&b.sent);
        if follower {
            // 写しの別の窓: 位置は元のタブが決める（印刷の見出しなどに出す）
            b.asked = has;
        } else if !same {
            b.asked = None;
        } else if had.is_some() && has.is_none() && !b.notes.is_empty() {
            // F 値の無いシステムになったなど、計算の側が外した
            b.asked = None;
            let why = b.notes.join(tr(", "));
            self.info(why);
        }
    }

    /// 位置を当てた返事 v: 図・表・開いている解析を今の F 値で作り直す
    pub(super) fn iris_moved(&mut self, v: &Value) {
        self.d.iris.read(v);
        self.call(Tag::Info, info_call());
        self.rerun_built();
    }

    /// 選んだ F 値を計算の側に当てる。前の返事と図を待っている間は待ち、いちばん新しい値だけを当てる。画面に出ない位置
    /// （ほかのプログラムが serve で当てた動きなど）が残っていれば、それも外れる
    pub(super) fn iris_tick(&mut self) {
        let b = &self.d.iris;
        let at = iris::at(b.asked);
        if at == b.sent
            || self.d.sys.summary.is_none()
            || self.busy_core()
            || self.preview_busy()
            || self.d.load_stale
            || !self.d.loc.built_combo.same(&self.d.doc)
        {
            return;
        }
        self.d.iris.sent = at.clone();
        self.d.combo_edit = Some(web_time::Instant::now());
        self.drop_queued();
        let call = Tag::MotionAt.call(json!({ "at": at }));
        self.call(Tag::MotionAt, call);
        self.request_layout();
    }

    /// 今の F 値の開口を持つ状態を、今の状態の後に足して選ぶ
    fn iris_to_state(&mut self) -> Result<(), String> {
        let Some(i) = self.d.iris.now.clone() else {
            return Ok(());
        };
        let from = self.d.doc.gui_view().state.clone();
        let mc = self.d.doc.mc_doc();
        let base = iris::label(i.f_number).replace('/', "");
        let names = lensbench_gui_model::state_table::McRead::states(&*mc);
        let taken =
            |n: &str| names.iter().any(|s| s == n) || self.d.doc.truth_ref().beam(n).is_some();
        let name = std::iter::once(base.clone())
            .chain((2..).map(|k| format!("{base} {k}")))
            .find(|n| !taken(n))
            .unwrap_or_default();
        let ops = iris::state_ops(self.d.doc.truth_ref(), from.as_deref(), &name, &i)?;
        let mut view = self.d.doc.gui_view().clone();
        view.set_state(Some(name.clone()));
        self.d.doc.apply_ops(&ops, Some(&view))?;
        self.d.iris.asked = None;
        self.info(trf("Added the states {}", &[&name]));
        Ok(())
    }
}

/// 要約（EPD・F 値など）の読み直し
fn info_call() -> Call {
    Call::Analyze(Box::new(lensbench_gui_run::worker::AnalyzeReq::new(
        "info",
        serde_json::Map::new(),
    )))
}

impl App {
    /// 絞りのスライダーの行
    pub(super) fn iris_bar(&mut self, ui: &mut Ui) {
        let mut add = false;
        let b = &mut self.c.d.iris;
        ui.horizontal(|ui| {
            ui.weak(tr("Iris"));
            let Some(i) = &b.now else {
                ui.weak(tr("This system has no F-number (afocal)"));
                return;
            };
            let scale = Scale::new(i.open);
            let f = b.asked.unwrap_or(i.open).max(i.open);
            let mut x = f;
            let mut used = false;
            if ui
                .add_enabled(b.asked.is_some(), egui::Button::new(tr("Fully open")))
                .on_hover_text(iris::label(i.open))
                .clicked()
            {
                x = i.open;
                used = true;
            }
            used |= slider(ui, &scale, &mut x);
            ui.add(
                Num::new(&mut x)
                    .range(i.open..=f64::MAX)
                    .prefix("F/")
                    .max_decimals(4),
            )
            .accessible_name(tr("F-number"));
            // 開放で止まっているときは、動かしても値は開放のまま（頼んだ値だけを外す）
            if used || x != f {
                b.asked = (x > i.open).then_some(x);
            }
            if let Some(t) = i.own_unit() {
                ui.weak(t);
            }
            add = ui
                .add_enabled(b.asked.is_some(), egui::Button::new(tr("Add as a state")))
                .on_hover_text(tr(
                    "Add a state with this aperture (and the vignetting factors and Gaussian apodization that go with it). Automatic clear semi-diameters and solves that depend on the aperture follow the stopped-down rays there",
                ))
                .clicked();
            let warn = ui.visuals().warn_fg_color;
            if let Some(t) = b.asked.and_then(|f| iris::clamped_note(i, f)) {
                ui.colored_label(warn, t);
            } else if !b.notes.is_empty() {
                ui.colored_label(warn, "⚠").on_hover_text(b.notes.join("\n"));
            }
        });
        if add {
            if let Err(e) = self.c.iris_to_state() {
                self.c.fail(e);
            }
        }
    }
}

/// F 値のつまみ。目盛りは対数で、1/3 段に吸い付く。1 段ごとに印と値を書く。← → で 1/3 段、PageUp・PageDown で 1 段。
/// 操作したかを返す
fn slider(ui: &mut Ui, scale: &Scale, f: &mut f64) -> bool {
    let w = (ui.available_width() * 0.5).clamp(160.0, 520.0);
    let font = egui::TextStyle::Small.resolve(ui.style());
    let h = ui.spacing().interact_size.y + font.size;
    let (rect, mut r) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click_and_drag());
    let rail = egui::Rangef::new(rect.left() + 12.0, rect.right() - 12.0);
    let y = rect.top() + ui.spacing().interact_size.y / 2.0;
    let before = *f;
    let mut used = false;
    if let Some(p) = r.interact_pointer_pos() {
        if r.dragged() || r.clicked() {
            *f = scale.at(f64::from((p.x - rail.min) / rail.span()));
            used = true;
        }
    }
    if r.clicked() || r.drag_started() {
        r.request_focus();
    }
    if r.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                r.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                },
            )
        });
        let n = ui.input(|i| {
            let k = |k| i.num_presses(k) as i32;
            k(egui::Key::ArrowRight) - k(egui::Key::ArrowLeft)
                + 3 * (k(egui::Key::PageUp) - k(egui::Key::PageDown))
        });
        if n != 0 {
            *f = scale.step(*f, n);
            used = true;
        }
    }
    if *f != before {
        r.mark_changed();
    }
    let (v, on) = (*f, ui.is_enabled());
    let name = tr("Iris slider");
    r.widget_info(|| egui::WidgetInfo::slider(on, v, name));
    if !ui.is_rect_visible(rect) {
        return used;
    }
    let x_of = |f: f64| rail.min + rail.span() * scale.t(f) as f32;
    let vis = ui.style().interact(&r);
    let weak = ui.visuals().weak_text_color();
    let p = ui.painter();
    p.hline(
        rail,
        y,
        egui::Stroke::new(3.0, ui.visuals().widgets.inactive.bg_fill),
    );
    let mut free = f32::MIN;
    for m in std::iter::once(scale.open).chain(scale.marks()) {
        let x = x_of(m);
        p.vline(
            x,
            egui::Rangef::new(y + 4.0, y + 8.0),
            egui::Stroke::new(1.0, weak),
        );
        let g = p.layout_no_wrap(lensbench_core::text::fmt_sig(m, 3), font.clone(), weak);
        // 前の値と重なる値は書かない（開放のすぐ後の印）
        let left = x - g.size().x / 2.0;
        if left > free {
            free = left + g.size().x + 2.0;
            p.galley(egui::pos2(left, y + 8.0), g, weak);
        }
    }
    p.circle(egui::pos2(x_of(*f), y), 6.0, vis.bg_fill, vis.fg_stroke);
    used
}
