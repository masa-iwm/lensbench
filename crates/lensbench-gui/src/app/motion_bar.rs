//! 動き（ズーム・フォーカス）のスライダー。動きのある文書では条件の帯の下に、動き 1 つに 1 本出す（帯の「動き」でしまう）。
//! 目盛りと位置の決まりは [`lensbench_gui_model::position`]、当てるのは [`super::pos_bar`]

use super::slide::{row, slide};
use super::*;
use lensbench_gui_kit::widgets::Num;
use lensbench_gui_model::position::{self, Key};
use lensbench_project::motions::{Motion, MotionAxis};

/// 1 本に要る幅。これより広く取れれば横に並べる
const ONE_W: f32 = 560.0;

/// 1 本への操作
enum Act {
    Put(position::At),
    Play,
}

impl App {
    /// 動きのスライダーの行
    pub(super) fn motion_bar(&mut self, ui: &mut Ui) {
        let p = self.c.d.doc.truth();
        let state = self.c.d.doc.gui_view().shown().map(str::to_string);
        let n = p.motions.len();
        let per_row = ((ui.available_width() / ONE_W) as usize).clamp(1, n.max(1));
        let mut act = None;
        let mut add = false;
        for (i, line) in p.motions.chunks(per_row).enumerate() {
            row(ui, |ui| {
                let last = (i + 1) * per_row >= n;
                // 最後の行の右に、位置を外す・状態に足すのボタンを置く
                let side = if last { 230.0 } else { 0.0 };
                let w = (ui.available_width() - side) / line.len() as f32;
                for m in line {
                    let at = self.c.d.pos.at.thumb(m, state.as_deref());
                    let on = self.c.d.pos.at.chosen(&m.name).is_some();
                    let placed = self.c.d.pos.at.placed(m, state.as_deref()).is_some();
                    let playing = (self.c.d.pos.play.as_ref()).is_some_and(|x| x.name == m.name);
                    let (a, held) = one(ui, w, m, (at, on, placed), playing);
                    self.c.d.pos.held |= held;
                    if let Some(a) = a {
                        act = Some((m.name.clone(), a));
                    }
                }
                if last {
                    add = self.motion_side(ui);
                }
            });
        }
        match act {
            Some((name, Act::Put(at))) => {
                self.c.d.pos.play = None;
                self.c.put_motion(&name, at);
            }
            Some((name, Act::Play)) => {
                let now = ui.input(|i| i.time);
                self.c.toggle_play(&name, now);
            }
            None => {}
        }
        if add {
            if let Err(e) = self.c.pos_to_state() {
                self.c.fail(e);
            }
        }
    }

    /// 右のボタン: 位置を外す・状態に足す（押したら true）と、当てたときの注意
    fn motion_side(&mut self, ui: &mut Ui) -> bool {
        let pos = &mut self.c.d.pos;
        let on = pos.at.moving();
        if ui
            .add_enabled(on, egui::Button::new(tr("State values")))
            .on_hover_text(tr("Go back to the values of the chosen state"))
            .clicked()
        {
            pos.play = None;
            pos.at.release();
        }
        let add = ui
            .add_enabled(on, egui::Button::new(tr("Add as a state")))
            .on_hover_text(tr(
                "Add a state with the values at this position (and the iris, if it is stopped down)",
            ))
            .clicked();
        let notes = self.c.d.pos.at.bar_notes(&self.c.d.sys.notices.list);
        if !notes.is_empty() {
            let warn = theme::warn(ui.visuals());
            ui.colored_label(warn, "⚠").on_hover_text(notes.join("\n"));
        }
        add
    }
}

/// 幅 w の 1 本: 名前・再生・つまみ・位置の欄。placed でなければ、今のシステムは動きのどの位置でもない。
/// 操作と、つまみを押しているかを返す
fn one(
    ui: &mut Ui,
    w: f32,
    m: &Motion,
    (at, on, placed): (position::At, bool, bool),
    playing: bool,
) -> (Option<Act>, bool) {
    let mut act = None;
    let title = position::title(m);
    let start = ui.cursor().left();
    let r = ui.weak(&title);
    r.on_hover_text(position::axis_name(m.axis));
    let (icon, tip) = match playing {
        true => ("⏸", tr("Stop")),
        false => ("▶", tr("Play back and forth")),
    };
    if ui
        .button(icon)
        .on_hover_text(tip)
        .accessible_name(format!("{title}: {tip}"))
        .clicked()
    {
        act = Some(Act::Play);
    }
    let marks: Vec<(f64, String)> = (position::marks(m).into_iter())
        .map(|k| (k.0, k.2.to_string()))
        .collect();
    let t = placed.then(|| m.fraction(at).unwrap_or(0.0));
    let left = w - (ui.cursor().left() - start) - 110.0;
    let name = trf("{} slider", &[&title]);
    let value = at.unwrap_or(f64::INFINITY);
    let (s, r) = slide(ui, left.clamp(140.0, 640.0), t, &marks, (&name, value), on);
    r.on_hover_text(tr(
        "Moves the figures and the open analyses without changing the document. Click a mark for the position of that state. ← →: 1 % of the travel (Shift: 10 %, Ctrl: 0.1 %), PageUp/PageDown: next mark, Home/End: ends",
    ));
    if let Some(t) = s.to {
        act = Some(Act::Put(position::pulled(m, t)));
    }
    let step = match (s.mods.shift, s.mods.command) {
        (true, _) => 0.1,
        (_, true) => 0.001,
        _ => 0.01,
    };
    let mut key = |k: Key, n: i32| act = Some(Act::Put(position::keyed(m, at, k, n)));
    match (s.arrows, s.pages, s.end) {
        (0, 0, 0) => {}
        (n, 0, 0) => key(Key::By(step * f64::from(n.signum())), n.abs()),
        (_, n, 0) => key(Key::Mark(n.signum()), n.abs()),
        (.., n) => key(Key::By(f64::from(n)), 1),
    }
    if let Some(x) = field(ui, m, (at, placed), &title) {
        act = Some(Act::Put(x));
    }
    (act, s.held)
}

/// 数の欄で無限遠の代わりにする物体距離 [mm]（欄は有限の数だけを受ける）
const FAR: f64 = 1e10;

/// 位置の数の欄。打った値が表の範囲の外なら断る。無限遠は inf か ∞。
/// placed でなければ数の代わりに「–」を見せる
fn field(
    ui: &mut Ui,
    m: &Motion,
    (at, placed): (position::At, bool),
    title: &str,
) -> Option<position::At> {
    let is_far = |x: f64| m.axis == MotionAxis::ObjectDistance && x >= 0.1 * FAR;
    let [a, b] = m.ends().map(|v| v.unwrap_or(FAR));
    let mut x = at.unwrap_or(FAR);
    let was = x;
    let unit = m.axis.unit();
    // 打って決めた数（見せていない位置と同じ数を打っても、そこへ動かす）
    let typed = std::cell::Cell::new(None);
    let r = ui.add(
        Num::new(&mut x)
            .range(a.min(b)..=a.max(b))
            .suffix(if is_far(was) || !placed { "" } else { unit })
            .max_decimals(4)
            .custom_formatter(move |x, _| match (placed, is_far(x)) {
                (false, _) => position::NOWHERE.into(),
                (true, true) => "∞".into(),
                (true, false) => lensbench_core::text::fmt_sig(x, 5),
            })
            .custom_parser(|t| {
                typed.set(match t.trim().to_lowercase().as_str() {
                    "∞" | "inf" | "infinity" => Some(FAR),
                    t => t.trim_end_matches(unit.trim()).trim().parse().ok(),
                });
                typed.get()
            }),
    );
    let same = !placed && !r.has_focus() && typed.get() == Some(x);
    r.accessible_name(format!("{title}: {}", position::axis_name(m.axis)));
    (x != was || same).then(|| (!is_far(x)).then_some(x))
}
