//! 浮かせた欄（メニュー・一覧・コマンドパレット）の外を押したら閉じるだけにし、その押下を下の部品に渡さない。
//! egui の欄は外のクリックで閉じるが、同じクリックが下のボタン・セル・スクロールバーにも効く。描き始める前の入力で
//! 見分けるので、部品の側では何もしなくてよい（[`install`] を App の初めに一度呼ぶ）。
//!
//! - egui の `Popup`（メニュー・右クリックの欄・ComboBox）と [`watch_menu`] の欄: 押下の代わりに、窓の外でのクリックを
//!   渡す（書いている途中の欄は値を決めてから閉じる）。右クリックはそのまま通す（押した所の欄を開き直す）
//! - [`watch`] の欄（コマンドパレット）: どのボタンも、どの窓で押しても受け取り、[`pressed`] で知らせる
//!
//! 欄を閉じた押下を離すまでの入力も渡さない（ドラッグの途中から下の物が動かないように）

use egui::{Context, Event, LayerId, Order, PointerButton, Pos2, Rect, ViewportId};
use std::collections::HashMap;

use super::key_turn::Held;

/// 窓の外（どの部品にも、どの欄にも当たらない）
const AWAY: Pos2 = Pos2::new(-1.0e4, -1.0e4);

/// 1 つの窓の様子
#[derive(Default)]
struct View {
    /// 開いているメニューの類と、その上に出ている欄の場所（どのメニューも開いていなければ None）
    menus: Option<Vec<Rect>>,
    /// このパスで描いた、`Popup` でないメニュー
    watched: bool,
    /// メニューではない浮かせた層（その中を押すのは、メニューの外）
    base: Vec<LayerId>,
    /// 渡さなかった押下のボタン（離すまで）
    held: Vec<PointerButton>,
    /// 窓の外のクリックに替えたフレームの後で戻す、ポインタの位置と表のキーの番
    back: Option<(Option<Pos2>, Held)>,
}

#[derive(Default)]
struct Outside {
    views: HashMap<ViewportId, View>,
    /// [`watch`] の欄の窓と場所
    panel: Option<(ViewportId, Rect)>,
    /// 今のパスで [`watch`] が呼ばれた
    seen: bool,
    /// [`watch`] の欄の外が押された
    hit: bool,
}

impl View {
    /// メニューを閉じる押下か
    fn closes(&self, pos: Pos2, button: PointerButton) -> bool {
        let outside = |m: &Vec<Rect>| !m.iter().any(|r| r.contains(pos));
        button != PointerButton::Secondary && self.menus.as_ref().is_some_and(outside)
    }
}

impl Outside {
    fn filter(&mut self, id: ViewportId, events: &mut Vec<Event>) {
        let v = self.views.entry(id).or_default();
        let mut out = Vec::with_capacity(events.len() + 1);
        if let Some((pos, keys)) = v.back.take() {
            keys.give_back();
            out.push(pos.map_or(Event::PointerGone, Event::PointerMoved));
        }
        for e in events.drain(..) {
            match e {
                Event::PointerButton {
                    button,
                    pressed: false,
                    ..
                } if v.held.contains(&button) => v.held.retain(|b| *b != button),
                Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    modifiers,
                } => {
                    // 前の押下の「離した」は届かないことがある（タッチの取り消し）
                    v.held.retain(|b| *b != button);
                    let panel = (self.panel).is_some_and(|(at, r)| at != id || !r.contains(pos));
                    if self.hit || panel {
                        self.hit = true;
                        v.held.push(button);
                    } else if v.back.is_some() {
                        // 同じフレームの 2 度目の押下（速いダブルクリック）
                        v.held.push(button);
                    } else if v.closes(pos, button) {
                        v.held.push(button);
                        v.back = Some((Some(pos), Held::now()));
                        out.extend([true, false].map(|pressed| Event::PointerButton {
                            pos: AWAY,
                            button,
                            pressed,
                            modifiers,
                        }));
                    } else {
                        out.push(e);
                    }
                }
                // 替えたフレームの間はポインタを窓の外に置いたまま（戻すと、クリックが下の部品に当たる）
                Event::PointerMoved(p) if v.back.is_some() => {
                    v.back = v.back.take().map(|(_, k)| (Some(p), k));
                }
                Event::PointerGone if v.back.is_some() => {
                    v.back = v.back.take().map(|(_, k)| (None, k));
                }
                e => out.push(e),
            }
        }
        *events = out;
    }
}

impl egui::Plugin for Outside {
    fn debug_name(&self) -> &'static str {
        "lensbench outside press"
    }

    fn input_hook(&mut self, _ctx: &Context, input: &mut egui::RawInput) {
        self.filter(input.viewport_id, &mut input.events);
    }

    fn on_end_pass(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx();
        let id = ctx.viewport_id();
        let v = self.views.entry(id).or_default();
        let base = std::mem::take(&mut v.base);
        let open = std::mem::take(&mut v.watched) || egui::Popup::is_any_open(ctx);
        v.menus = open.then(|| {
            ctx.memory(|m| {
                let layers = m.layer_ids().filter(|l| {
                    l.order == Order::Foreground
                        && m.areas().is_visible(l)
                        && !base.contains(l)
                        && m.top_modal_layer() != Some(*l)
                });
                layers.filter_map(|l| m.area_rect(l.id)).collect()
            })
        });
        if v.back.is_some() {
            ctx.request_repaint();
        }
        // 別の窓は本体のパスの中で描くので、本体の終わりに全部の窓を見終わっている
        if id == ViewportId::ROOT {
            if !std::mem::take(&mut self.seen) {
                self.panel = None;
                self.hit = false;
            }
            if self.hit {
                ctx.request_repaint();
            }
        }
    }
}

fn with<R: Default>(ctx: &Context, f: impl FnOnce(&mut Outside) -> R) -> R {
    ctx.with_plugin(f).unwrap_or_default()
}

/// App の初めに一度呼ぶ
pub fn install(ctx: &Context) {
    ctx.add_plugin(Outside::default());
}

/// この窓の rect に欄を出している。外のどこを押しても、下に渡さず [`pressed`] で知らせる（出している間、毎フレーム呼ぶ）
pub fn watch(ctx: &Context, rect: Rect) {
    let id = ctx.viewport_id();
    with(ctx, |o| {
        o.panel = Some((id, rect));
        o.seen = true;
    });
}

/// [`watch`] の欄の外が押された
pub fn pressed(ctx: &Context) -> bool {
    with(ctx, |o| std::mem::take(&mut o.hit))
}

/// egui の開いた欄の記録に載らないメニューを出している（出している間、毎フレーム呼ぶ）
pub fn watch_menu(ctx: &Context) {
    let id = ctx.viewport_id();
    with(ctx, |o| o.views.entry(id).or_default().watched = true);
}

/// この層は浮いているがメニューではない（中で開いたメニューの外に数える。出している間、毎フレーム呼ぶ）
pub fn not_menu(ctx: &Context, layer: LayerId) {
    let id = ctx.viewport_id();
    with(ctx, |o| o.views.entry(id).or_default().base.push(layer));
}

/// 今のフレームの押下は、メニューを閉じるのに使った
pub fn used(ctx: &Context) -> bool {
    let id = ctx.viewport_id();
    with(ctx, |o| o.views.get(&id).is_some_and(|v| v.back.is_some()))
}

#[cfg(test)]
mod tests {
    use super::super::menu;
    use super::*;
    use egui_kittest::Harness;

    #[derive(Default)]
    struct S {
        below: usize,
        picked: usize,
        dragged: f32,
        text: String,
        kept: String,
        form_open: bool,
        drawer: bool,
    }

    /// 左上にメニュー、右に欄のある右クリックの場所、下にボタンと引ける所
    fn app(ui: &mut egui::Ui, s: &mut S) {
        install(ui.ctx());
        let at = |x: f32, y: f32| Rect::from_min_size(Pos2::new(x, y), egui::vec2(80.0, 24.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(at(10.0, 10.0)), |ui| {
            menu::menu_button(ui, "Menu", |ui| {
                if ui.button("Item").clicked() {
                    s.picked += 1;
                }
            });
        });
        let r = ui.put(at(200.0, 10.0), egui::Button::new("Form"));
        let form = menu::context_form(&r, |ui| {
            if ui.text_edit_singleline(&mut s.text).lost_focus() {
                s.kept = s.text.clone();
            }
        });
        s.form_open = form.is_some();
        if ui
            .put(at(10.0, 250.0), egui::Button::new("Below"))
            .clicked()
        {
            s.below += 1;
        }
        let d = ui.interact(
            at(200.0, 250.0),
            ui.scope_id().with("drag"),
            egui::Sense::drag(),
        );
        s.dragged += d.drag_delta().x;
        if s.drawer {
            let area = egui::Area::new(egui::Id::unique("drawer")).order(Order::Foreground);
            let r = area.fixed_pos(Pos2::new(0.0, 200.0)).show(ui.ctx(), |ui| {
                if ui.put(at(10.0, 250.0), egui::Button::new("In")).clicked() {
                    s.below += 1;
                }
            });
            not_menu(ui.ctx(), r.response.layer_id);
        }
    }

    fn harness() -> Harness<'static, S> {
        let size = egui::vec2(400.0, 300.0);
        let b = Harness::builder().with_size(size);
        let mut h = b.build_ui_state(app, S::default());
        h.run_steps(2);
        h
    }

    fn button(h: &Harness<'_, S>, pos: Pos2, button: PointerButton, pressed: bool) {
        h.event(Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }

    /// 動かす・押す・離すを 1 フレームずつ
    fn click(h: &mut Harness<'_, S>, pos: Pos2, b: PointerButton) {
        h.hover_at(pos);
        h.run_steps(1);
        for down in [true, false] {
            button(h, pos, b, down);
            h.run_steps(1);
        }
        h.run_steps(2);
    }

    const MENU: Pos2 = Pos2::new(30.0, 20.0);
    const FORM: Pos2 = Pos2::new(230.0, 20.0);
    const BELOW: Pos2 = Pos2::new(40.0, 260.0);
    const DRAG: Pos2 = Pos2::new(220.0, 260.0);
    use PointerButton::{Primary, Secondary};

    fn open(h: &Harness<'_, S>) -> bool {
        egui::Popup::is_any_open(&h.ctx)
    }

    #[test]
    fn a_press_outside_a_menu_only_closes_it() {
        let mut h = harness();
        click(&mut h, BELOW, Primary);
        assert_eq!(h.state().below, 1, "no menu");
        click(&mut h, MENU, Primary);
        assert!(open(&h));
        click(&mut h, BELOW, Primary);
        assert!(!open(&h));
        assert_eq!(h.state().below, 1);
        // 次の押下はふだんどおり
        click(&mut h, BELOW, Primary);
        assert_eq!(h.state().below, 2);
        // 開いた名前をもう一度押すと閉じる。中の項目は選べる
        click(&mut h, MENU, Primary);
        click(&mut h, MENU, Primary);
        assert!(!open(&h));
        click(&mut h, MENU, Primary);
        click(&mut h, MENU + egui::vec2(0.0, 32.0), Primary);
        assert_eq!((h.state().picked, open(&h)), (1, false));
    }

    #[test]
    fn a_drag_outside_a_menu_moves_nothing() {
        let mut h = harness();
        click(&mut h, MENU, Primary);
        h.hover_at(DRAG);
        h.run_steps(1);
        button(&h, DRAG, Primary, true);
        for k in 1..5 {
            h.hover_at(DRAG + egui::vec2(5.0 * k as f32, 0.0));
            h.run_steps(1);
        }
        button(&h, DRAG, Primary, false);
        h.run_steps(2);
        assert!(!open(&h));
        assert_eq!(h.state().dragged, 0.0);
        let at = h.ctx.input(|i| i.pointer.latest_pos());
        assert_eq!(at, Some(DRAG + egui::vec2(20.0, 0.0)), "the pointer");
    }

    /// 押して離すのが 2 回と、その後の動きが同じフレームに届く: 渡すのは窓の外のクリック 1 回で、ポインタは次のフレームに戻る
    #[test]
    fn a_double_click_in_one_frame_is_one_press() {
        let mut o = Outside::default();
        let id = ViewportId::ROOT;
        o.views.entry(id).or_default().menus = Some(vec![]);
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut ev: Vec<Event> = [true, false, true, false].map(|p| press(BELOW, p)).into();
        ev.push(Event::PointerMoved(DRAG));
        o.filter(id, &mut ev);
        assert_eq!(ev, [press(AWAY, true), press(AWAY, false)]);
        o.views.entry(id).or_default().menus = None;
        let mut ev = vec![press(DRAG, true), press(DRAG, false)];
        o.filter(id, &mut ev);
        let want = [
            Event::PointerMoved(DRAG),
            press(DRAG, true),
            press(DRAG, false),
        ];
        assert_eq!(ev, want);
    }

    /// 閉じた押下の「離した」が届かなくても（タッチの取り消し）、次の押下はふだんどおり効く
    #[test]
    fn a_lost_release_does_not_eat_the_next_click() {
        let mut h = harness();
        click(&mut h, MENU, Primary);
        h.hover_at(DRAG);
        h.run_steps(1);
        button(&h, DRAG, Primary, true);
        h.run_steps(2);
        h.event(Event::PointerGone);
        h.run_steps(2);
        assert!(!open(&h));
        click(&mut h, BELOW, Primary);
        assert_eq!(h.state().below, 1);
        assert!(!h.ctx.input(|i| i.pointer.any_down()));
    }

    #[test]
    fn a_form_keeps_what_was_typed_and_a_right_click_goes_through() {
        let mut h = harness();
        click(&mut h, MENU, Primary);
        click(&mut h, FORM, Secondary);
        assert!(h.state().form_open, "the right click opened the form");
        click(&mut h, FORM + egui::vec2(20.0, 14.0), Primary);
        h.event(Event::Text("abc".into()));
        h.run_steps(2);
        assert_eq!(h.state().text, "abc");
        click(&mut h, BELOW, Primary);
        let s = h.state();
        assert_eq!((s.kept.as_str(), s.form_open, s.below), ("abc", false, 0));
    }

    #[test]
    fn a_floating_area_is_outside_the_menu_unless_it_is_one() {
        let mut h = harness();
        h.state_mut().drawer = true;
        h.run_steps(2);
        click(&mut h, BELOW, Primary);
        assert_eq!(h.state().below, 1);
        click(&mut h, MENU, Primary);
        click(&mut h, BELOW, Primary);
        assert_eq!((h.state().below, open(&h)), (1, false));
    }
}
