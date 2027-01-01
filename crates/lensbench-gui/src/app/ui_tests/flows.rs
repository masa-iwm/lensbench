//! 操作の通し確認（筋書き）: 道具の窓・パネルごとに「開く → 値を 1 つ変える → 系や結果に反映される → 閉じる」を、
//! 本物のポインタとキーの入力だけで確かめる。
//!
//! ほかの `ui_tests` は AccessKit の操作（`click_accesskit`）で部品を直に押すので、メニューが中のクリックで閉じる・窓が
//! かぶって押せない・押した所に別の部品がある、を拾えない（0.12.0 の「光束・仕上げの表がマウスで変えられない」）。
//! ここではポインタを部品の真ん中に動かしてボタンを押し・離すだけにし、押す前に部品を見える所まで送って画面の中に
//! あることを見る。窓は開いたままかを、変えた後にもう一度部品を探して確かめる。
//!
//! 回し方: `cargo test --profile ci -p lensbench-gui --lib flow_`

use super::*;
use egui_kittest::kittest::by;

mod areas;
mod biconic;
mod board;
mod card_names;
mod cards;
mod close_docs;
mod combo_tools;
mod conditions;
mod coordinates;
mod deleting;
mod devices;
mod diffraction;
mod doc_tabs;
mod dragging;
mod figure_bar;
mod figure_error;
mod file_menu;
mod glass_catalogs;
mod image_plane;
mod iris;
mod lost_work;
mod menu_bar;
mod missing_files;
mod motion;
mod motions;
mod new_fields;
mod notices;
mod opening;
mod os_window;
mod palette;
mod panels;
mod params;
mod perf;
mod properties;
mod random_ops;
mod report_order;
mod runs;
mod selection;
mod set_undo;
mod settings;
mod settings_text;
mod small_screen;
mod spaces;
mod step_fetch;
mod stopping;
mod structure;
mod tables;
mod told;
mod typing_keys;
mod unbuilt;
mod undo_keys;
mod windows;
mod zernike;

/// 見本の系を開く引数（ガラスは試験のカタログ）
fn open(rel: &str) -> Args {
    let r = root();
    Args {
        open: Some(r.join(rel)),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    }
}

/// 筋書きを回す道具: App 全体を窓なしで回し、ポインタとキーで操作する
struct Drive {
    h: Harness<'static, App>,
    /// 筋書きの名前（落ちたときの文言に出す）
    flow: &'static str,
    _g: std::sync::MutexGuard<'static, ()>,
}

impl Drive {
    fn new(flow: &'static str, args: Args) -> Drive {
        Drive::start(flow, args, false)
    }

    /// App の試験は 1 つずつ（serve の系・言語はプロセスで 1 つ）。前の試験（速さの測定）が残した、人の答えを待たない
    /// 運転も戻す（確かめが窓を出さずに「いいえ」になる）
    fn lock() -> std::sync::MutexGuard<'static, ()> {
        let g = crate::serve_lock();
        crate::files::set_unattended(false);
        g
    }

    /// 解析のパネルを閉じて始める（表・操作だけを見る筋書き用。解析を回さないので、遅い機械でも settle が間に合う）
    fn quiet(flow: &'static str, args: Args) -> Drive {
        Drive::start(flow, args, true)
    }

    /// 解析のパネルを最初のフレームの前に閉じて始める（画面は押さず、開いた文書の値だけを見る筋書き用。[`quiet`] は
    /// 最初のフレームの後に閉じるので、そのフレームで走り出した解析を settle が待つ。重い系では遅い機械で 30 秒を超える）
    fn idle(flow: &'static str, args: Args) -> Drive {
        let g = Drive::lock();
        let h = Harness::builder()
            .allow_missing_glyphs()
            .with_size(start_size())
            .with_max_steps(1000)
            .build_eframe(move |cc| {
                let mut app = App::new(cc, args);
                app.c
                    .d
                    .lay
                    .areas
                    .retain(|p| !matches!(p.kind, Kind::Analysis(_)));
                app
            });
        i18n::set(i18n::Lang::En);
        let mut d = Drive { h, flow, _g: g };
        d.settle();
        d
    }

    fn start(flow: &'static str, args: Args, quiet: bool) -> Drive {
        let g = Drive::lock();
        let h = Harness::builder()
            .allow_missing_glyphs()
            .with_size(start_size())
            .with_max_steps(1000)
            .build_eframe(move |cc| App::new(cc, args));
        i18n::set(i18n::Lang::En);
        let mut d = Drive { h, flow, _g: g };
        if quiet {
            close_analyses(&mut d.h);
        }
        d.settle();
        d
    }

    /// 広い画面にする（全部の区画を並べた形そのものを見る筋書き）
    fn wide(&mut self) {
        self.h.set_size(SIZE);
        self.settle();
    }

    /// 1 区画ずつの画面なら広い画面にする（区画どうしの行き来・たたむ・広げるを見る筋書き。1 区画ずつの分は
    /// `small_screen`）
    fn side_by_side(&mut self) {
        if self.app().areas_ui.tier == lensbench_gui_base::frame::Tier::One {
            self.wide();
        }
    }

    fn app(&self) -> &App {
        self.h.state()
    }

    /// [`settle`] に加えて、値を変えた後の操作中の回し直し（`c.d.rerun`）が済むまで待つ。結果の中身を見る試験はこちら
    /// （遅い機械では、解析が `LIGHT_MS` を超えて粗い格子の下書きで返るため。`docs.rs` の `settle_rest` と同じ）
    fn settle_rest(&mut self) {
        let t0 = Instant::now();
        loop {
            self.settle();
            if !self.app().c.d.rerun_waits() {
                return;
            }
            assert!(
                t0.elapsed() < Duration::from_secs(30),
                "[{}] the analyses after the edit never ran: {}",
                self.flow,
                self.app().test_state()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// 計算と下書きの要求が片付くまで回す（30 秒で諦める）
    fn settle(&mut self) {
        let t0 = Instant::now();
        loop {
            self.h.run_steps(2);
            if !self.app().test_state()["busy"].as_bool().unwrap_or(false) {
                self.h.run_steps(2);
                if !self.app().test_state()["busy"].as_bool().unwrap_or(false) {
                    return;
                }
            }
            assert!(
                t0.elapsed() < Duration::from_secs(30),
                "[{}] still busy: {}",
                self.flow,
                self.app().test_state()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// 条件 f（文言・役割）に合う部品の位置の一覧（木の順、位置の無い部品は除く）
    fn rects(&self, f: &Match) -> Vec<egui::Rect> {
        let f = f.clone();
        self.h
            .query_all(by().predicate(move |n| n.label().is_some_and(|l| f(&l, n.role()))))
            .filter_map(|n| rect_of(&n))
            .collect()
    }

    /// 条件 f に合う部品のうち pick が選んだもの（what は落ちたときの文言）を見える所まで送って、その位置を返す。
    /// 送るのは AccessKit の「見える所まで送る」（利用者が送り棒を回すのに当たる）。画面の外なら落とす
    fn target(
        &mut self,
        what: &str,
        f: Match,
        pick: impl Fn(&[egui::Rect]) -> Option<usize>,
    ) -> egui::Rect {
        self.uncover(&f);
        if pick(&self.rects(&f)).is_none() {
            self.look_for(|d| pick(&d.rects(&f)).is_some());
        }
        let Some(i) = pick(&self.rects(&f)) else {
            panic!(
                "[{}] no {what} on the screen; shown: {:?}",
                self.flow,
                self.labels()
            );
        };
        {
            let g = f.clone();
            if let Some(n) = self
                .h
                .query_all(by().predicate(move |n| n.label().is_some_and(|l| g(&l, n.role()))))
                .filter(|n| rect_of(n).is_some())
                .nth(i)
            {
                n.scroll_to_me();
            }
        }
        self.h.run_steps(3);
        // 送りの途中の位置で押さない（低い一覧では送りが 4 フレーム目まで続き、隣の行を押した）
        let mut v = self.rects(&f);
        for _ in 0..20 {
            self.h.run_steps(2);
            let now = self.rects(&f);
            let still = now.len() == v.len() && (now.iter().zip(&v)).all(|(a, b)| a.min == b.min);
            v = now;
            if still {
                break;
            }
        }
        let r = *v
            .get(pick(&v).unwrap_or(i))
            .unwrap_or_else(|| panic!("[{}] {what} is gone after scrolling", self.flow));
        // 横に流れる表の中の「見える所まで送る」は、外の縦の送りに届かない（egui）。残りはホイールで送る
        let r = self.wheel_to(r, &f, &pick);
        let screen = self.h.ctx.content_rect();
        assert!(
            screen.contains(r.center()),
            "[{}] {what} is off the screen at {r:?}",
            self.flow
        );
        r
    }

    /// 位置 r の部品が区画の並ぶ所の上下にはみ出していれば、同じ列でホイールを回して入れる
    fn wheel_to(
        &mut self,
        mut r: egui::Rect,
        f: &Match,
        pick: &impl Fn(&[egui::Rect]) -> Option<usize>,
    ) -> egui::Rect {
        let screen = self.h.ctx.content_rect();
        let status = 34.0;
        let bar = self
            .app()
            .areas_ui
            .bar
            .map_or(status, |b| status + b.height());
        for _ in 0..8 {
            let over = r.bottom() - (screen.bottom() - bar);
            if over <= 0.0 || egui::Popup::is_any_open(&self.h.ctx) {
                break;
            }
            self.wheel(
                egui::pos2(r.center().x, screen.center().y),
                egui::vec2(0.0, -over - 40.0),
            );
            let v = self.rects(f);
            let Some(now) = pick(&v).map(|i| v[i]) else {
                break;
            };
            if now == r {
                break;
            }
            r = now;
        }
        r
    }

    /// 位置 p でホイールを縦に dy だけ回す
    fn wheel(&mut self, p: egui::Pos2, delta: egui::Vec2) {
        self.h.hover_at(p);
        self.h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
        self.h.run_steps(6);
    }

    /// 今の画面に無い部品を、利用者と同じように探す: 1 区画ずつの画面では下のタブで区画を回り、低い表とプロパティは送る
    /// （見える行だけを描くので、送るまで部品が無い）。見つかった所で止める。無ければ元の区画に戻す
    fn look_for(&mut self, found: impl Fn(&Drive) -> bool) {
        use lensbench_gui_base::frame::{Area, Tier};
        if found(self) || self.scroll_table(&found) {
            return;
        }
        if self.app().areas_ui.tier != Tier::One {
            self.scroll_settings(&found);
            return;
        }
        let was = self.app().areas_ui.placed.as_ref().and_then(|p| p.center);
        let order = [
            Area::Settings,
            Area::Table,
            Area::Results,
            Area::Figure,
            Area::Structure,
        ];
        for a in order {
            self.go_to(a);
            if found(self) || (a == Area::Table && self.scroll_table(&found)) {
                return;
            }
        }
        if let Some(a) = was {
            self.go_to(a);
        }
    }

    /// 1 区画ずつの画面なら、下のタブで区画を出す（出ていれば押さない）。並べて出す画面では何もしない
    fn go_to(&mut self, a: lensbench_gui_base::frame::Area) {
        let st = &self.app().areas_ui;
        if st.tier != lensbench_gui_base::frame::Tier::One || self.in_front(a) {
            return;
        }
        let tab = st.tabs.iter().find(|t| t.0 == a);
        let p = tab.expect("the tabs of the areas").1.center();
        self.click_at(p);
    }

    /// 1 区画ずつの画面で、区画 a が一番上に出ているか
    fn in_front(&self, a: lensbench_gui_base::frame::Area) -> bool {
        let st = &self.app().areas_ui;
        match st.drawer {
            Some(d) => d == a,
            None => st.placed.as_ref().is_some_and(|p| p.center == Some(a)),
        }
    }

    /// 1 区画ずつの画面で左から重ねた構造の区画が、部品にかぶっていれば閉じる
    fn uncover(&mut self, f: &Match) {
        use lensbench_gui_base::frame::{Area, Tier};
        let st = &self.app().areas_ui;
        if st.tier != Tier::One || st.drawer.is_none() || egui::Popup::is_any_open(&self.h.ctx) {
            return;
        }
        let v = self.rects(f);
        let top = |r: &egui::Rect| {
            let l = self.h.ctx.layer_id_at(r.center());
            l.is_some_and(|l| l.order != egui::Order::Background)
        };
        // 下のタブはかぶらない
        let on_bar = |r: &egui::Rect| st.bar.is_some_and(|b| b.contains(r.center()));
        if !v.is_empty() && !v.iter().any(|r| top(r) || on_bar(r)) {
            let tab = st.tabs.iter().find(|t| t.0 == Area::Structure);
            let p = tab.expect("the tabs of the areas").1.center();
            self.click_at(p);
        }
    }

    /// 表の区画を上から下へ送りながら探す
    fn scroll_table(&mut self, found: &impl Fn(&Drive) -> bool) -> bool {
        let Some(tab) = self
            .rects(&named("Lens Data", Some(egui::accesskit::Role::Tab)))
            .first()
            .copied()
        else {
            return false;
        };
        let at = tab.left_bottom() + egui::vec2(60.0, 90.0);
        for dy in std::iter::once(1e5).chain(std::iter::repeat_n(-60.0, 40)) {
            self.wheel(at, egui::vec2(0.0, dy));
            if found(self) {
                return true;
            }
        }
        false
    }

    /// 並べて出しているプロパティの区画を上から下へ送りながら探す
    fn scroll_settings(&mut self, found: &impl Fn(&Drive) -> bool) {
        use lensbench_gui_base::frame::Shown;
        let placed = self.app().areas_ui.placed.as_ref();
        let Some(Shown::Open(w)) = placed.map(|p| p.settings) else {
            return;
        };
        let screen = self.h.ctx.content_rect();
        let at = egui::pos2(screen.right() - w / 2.0, screen.center().y);
        for dy in std::iter::once(1e5).chain(std::iter::repeat_n(-200.0, 20)) {
            self.wheel(at, egui::vec2(0.0, dy));
            if found(self) {
                return;
            }
        }
    }

    /// 文言の部品の最後のもの（上の帯のメニューと同じ文言の、パネルのボタン）
    fn find_last(&mut self, label: &str) -> egui::Rect {
        self.target(label, named(label, None), |v| v.len().checked_sub(1))
    }

    /// 文言の部品の最初のもの（記号の字形が無いと文言が字だけになる（fonts::glyph_or）ので、記号を除いた文言でも
    /// 探す）。role を与えればその役割のものだけ
    fn find(&mut self, label: &str, role: Option<egui::accesskit::Role>) -> egui::Rect {
        let f = named(label, role);
        self.target(&format!("{label:?}"), f, |v| (!v.is_empty()).then_some(0))
    }

    /// 画面にある文言の一覧（落ちたときに何が出ていたか）
    fn labels(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .h
            .query_all(by().predicate(|n| n.label().is_some()))
            .filter_map(|n| n.accesskit_node().label())
            .filter(|l| !l.is_empty())
            .collect();
        v.dedup();
        v.truncate(300);
        v
    }

    /// 文言の部品の n 番目（0 から、木の順）の位置
    fn nth_rect(&mut self, label: &str, nth: usize) -> egui::Rect {
        self.target(&format!("{label:?} #{nth}"), named(label, None), |v| {
            (nth < v.len()).then_some(nth)
        })
    }

    /// 出ているか
    fn shown(&self, label: &str) -> bool {
        let want = label.to_owned();
        let bare = strip_symbols(label);
        self.h
            .query_all(by().predicate(move |n| {
                n.label()
                    .is_some_and(|l| l == want || (!bare.is_empty() && l == bare))
            }))
            .next()
            .is_some()
    }

    /// 出ていなければ落とす（窓が閉じた・表が消えた）
    fn expect(&mut self, label: &str, why: &str) {
        self.look_for(|d| d.shown(label));
        assert!(
            self.shown(label),
            "[{}] {label:?} is gone ({why}); shown: {:?}",
            self.flow,
            self.labels()
        );
    }

    /// 位置 p をポインタで押して離す
    fn click_at(&mut self, p: egui::Pos2) {
        self.h.hover_at(p);
        self.h.run_steps(1);
        for pressed in [true, false] {
            self.h.event(egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            });
        }
        self.settle();
    }

    /// 何もしないで画面の時計を secs 秒進める
    fn wait(&mut self, secs: f64) {
        let end = self.h.ctx.input(|i| i.time) + secs;
        while self.h.ctx.input(|i| i.time) < end {
            self.h.run_steps(1);
        }
    }

    /// from から to へポインタで引きずる（窓の題の帯を持って動かすなど）
    fn drag(&mut self, from: egui::Pos2, to: egui::Pos2) {
        self.drag_and_hold(from, to);
        self.release(to);
    }

    /// p でボタンを離す
    fn release(&mut self, p: egui::Pos2) {
        self.h.event(egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        });
        self.settle();
    }

    /// from から to へ引きずって、ボタンは離さない
    fn drag_and_hold(&mut self, from: egui::Pos2, to: egui::Pos2) {
        self.h.hover_at(from);
        self.h.run_steps(1);
        self.h.event(egui::Event::PointerButton {
            pos: from,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        });
        self.h.run_steps(1);
        for k in 1..=8 {
            self.h.hover_at(from + (to - from) * (k as f32 / 8.0));
            self.h.run_steps(1);
        }
    }

    /// 文言の部品を押す
    fn press(&mut self, label: &str) {
        let r = self.find(label, None);
        self.click_at(r.center());
    }

    /// 役割と文言で部品を押す（同じ文言の見出しとボタンがあるとき）
    fn press_role(&mut self, label: &str, role: egui::accesskit::Role) {
        let r = self.find(label, Some(role));
        self.click_at(r.center());
    }

    /// 一覧（ComboBox）を開いて項目を選ぶ。n 番目（0 から）の同じ名前の一覧
    fn choose(&mut self, combo: &str, nth: usize, item: &str) {
        let r = self.target(
            &format!("list {combo:?} #{nth}"),
            named(combo, Some(egui::accesskit::Role::ComboBox)),
            |v| (nth < v.len()).then_some(nth),
        );
        self.click_at(r.center());
        // 同じ文言の部品がほかにもあるとき（図の経路の札など）は、一覧のすぐ下に開いた項目
        let it = self.target(
            &format!("item {item:?} of {combo:?}"),
            named(item, None),
            |v| {
                (0..v.len()).min_by(|&x, &y| {
                    let d = |i: usize| {
                        let c = v[i].center();
                        (c.x - r.center().x).abs()
                            + (c.y - r.bottom()).abs()
                            + if c.y < r.top() { 1e4 } else { 0.0 }
                    };
                    d(x).total_cmp(&d(y))
                })
            },
        );
        self.click_at(it.center());
    }

    /// 文言の欄（字の欄・数の欄）の n 番目を押して中身を text に替え、Enter で決める
    fn type_into(&mut self, label: &str, nth: usize, text: &str) {
        let want = label.to_owned();
        let f: Match = std::rc::Rc::new(move |l: &str, r| {
            l == want
                && matches!(
                    r,
                    egui::accesskit::Role::TextInput | egui::accesskit::Role::SpinButton
                )
        });
        let r = self.target(&format!("field {label:?} #{nth}"), f, |v| {
            (nth < v.len()).then_some(nth)
        });
        self.click_at(r.center());
        self.type_enter(text);
    }

    /// 文言 label の部品のうち、文言 anchor の部品（パネルの札など）より下で一番近いものを押す（同じ名前のボタンが
    /// パネルごとにあるとき）
    fn press_near(&mut self, label: &str, anchor: &str) {
        let mut a = self.find(anchor, None);
        loop {
            let r = self.target(
                &format!("{label:?} near {anchor:?}"),
                named(label, None),
                |v| {
                    (0..v.len())
                        .filter(|&i| v[i].center().y > a.top())
                        .min_by(|&x, &y| {
                            // 同じ行の右端のボタンを、下の行の近くのボタンより先に。同じ行に札が並んでいれば、札の
                            // 右のもの（左は隣の札のボタン）を先に
                            let d = |i: usize| {
                                let d = v[i].center() - a.center();
                                let left = if d.x < 0.0 && d.y.abs() < 8.0 {
                                    4.0
                                } else {
                                    1.0
                                };
                                left * d.x.abs() + 8.0 * d.y.abs()
                            };
                            d(x).total_cmp(&d(y))
                        })
                },
            );
            // 押す部品へ送って札が動いたら、動いた先で選び直す
            let v = self.rects(&named(anchor, None));
            match v.first() {
                Some(&now) if now != a => a = now,
                _ => return self.click_at(r.center()),
            }
        }
    }

    /// 解析のパネルを足す（Panels → Add analysis → + 名前）
    fn add_analysis(&mut self, name: &str) {
        let cmd = (lensbench_gui_model::ext::analyses().iter())
            .find(|a| a.1 == name)
            .map(|a| a.0);
        let group = analyses::group(cmd.unwrap_or_else(|| panic!("no analysis {name}")));
        self.menu(&["Analyses", group, &format!("+ {name}")]);
    }

    /// 文言が条件 f に合う部品の真ん中を押す（表の升など、文言が「Row 1 Weight」の形のもの）
    fn press_where(&mut self, what: &str, f: impl Fn(&str) -> bool + 'static) {
        let r = self.target(what, std::rc::Rc::new(move |l: &str, _| f(l)), |v| {
            (!v.is_empty()).then_some(0)
        });
        self.click_at(r.center());
    }

    /// 欄の中身を全部選んでから字を打ち、Enter で決める（欄を押した後）
    fn type_enter(&mut self, text: &str) {
        self.h
            .key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        self.h.run_steps(1);
        // 空の文字は欄を消す（選んだ字を消してから Enter）
        if text.is_empty() {
            self.h.key_press(egui::Key::Backspace);
            self.h.run_steps(1);
        }
        self.type_cell(text);
    }

    /// 字を打って Enter で決める（表の升を押した後: 表は打ち始めると升を書き換える。Ctrl+A は行を全部選ぶ）
    fn type_cell(&mut self, text: &str) {
        self.h.event(egui::Event::Text(text.to_owned()));
        self.h.run_steps(2);
        self.h.key_press(egui::Key::Enter);
        self.settle();
    }

    /// 種類 cmd の解析の結果（最初のパネル）: 出したときの引数と値
    fn result(&self, cmd: &str) -> Option<(&Value, Option<&Value>, Option<&String>)> {
        self.app()
            .c
            .d
            .results
            .values()
            .find(|r| r.cmd == cmd)
            .map(|r| (&r.params, r.value.as_ref(), r.error.as_ref()))
    }

    /// 解析 cmd の結果が誤りなく出ていること
    fn expect_result(&self, cmd: &str) -> Value {
        let Some((p, v, e)) = self.result(cmd) else {
            panic!(
                "[{}] no {cmd} result: {}",
                self.flow,
                self.app().test_state()
            );
        };
        assert!(e.is_none(), "[{}] {cmd} failed: {e:?}", self.flow);
        assert!(v.is_some(), "[{}] {cmd} has no value", self.flow);
        p.clone()
    }

    /// 上の帯のメニューから項目を選ぶ（例: `["View", "Tables", "Lens Data"]`）
    fn menu(&mut self, path: &[&str]) {
        // 1 区画ずつの幅の窓では「☰」の 1 つにまとまっている
        if self.app().areas_ui.tier == lensbench_gui_base::frame::Tier::One {
            self.press("Menu");
        }
        for (i, p) in path.iter().enumerate() {
            if i == 0 {
                self.press_role(p, egui::accesskit::Role::Button);
            } else {
                self.press(p);
            }
        }
    }
}

/// 試験の画面の大きさ（持ち主の画面: 4K・175 % を最大化した論理の大きさ）
pub(super) const SIZE: egui::Vec2 = egui::vec2(2194.0, 1234.0);

/// 筋書きを始める画面の大きさ。環境変数 `LB_FLOW_SIZE`（`1366x768` の形、論理ピクセル）で小さい画面でも回せる。大きさを
/// 自分で決める筋書き（`small_screen` など）は替わらない
fn start_size() -> egui::Vec2 {
    let Ok(t) = std::env::var("LB_FLOW_SIZE") else {
        return SIZE;
    };
    let (w, h) = t.split_once('x').expect("LB_FLOW_SIZE: WxH");
    let n = |x: &str| x.parse::<f32>().expect("LB_FLOW_SIZE: WxH");
    egui::vec2(n(w), n(h))
}

/// 部品を選ぶ条件（文言・役割）
type Match = std::rc::Rc<dyn Fn(&str, egui::accesskit::Role) -> bool>;

/// 文言 label（記号を除いた文言も）で、role を与えればその役割の部品
fn named(label: &str, role: Option<egui::accesskit::Role>) -> Match {
    let want = label.to_owned();
    let bare = strip_symbols(label);
    std::rc::Rc::new(move |l: &str, r| {
        (l == want || (!bare.is_empty() && l == bare)) && role.is_none_or(|x| x == r)
    })
}

/// 描いた形の中の字（Painter で直に描いた字も。AccessKit には出ない）
fn each_text(s: &egui::Shape, f: &mut impl FnMut(&egui::epaint::TextShape)) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|s| each_text(s, f)),
        egui::Shape::Text(t) => f(t),
        _ => {}
    }
}

/// 部品の位置（位置の無い部品は None。kittest の Node::rect は位置が無いと panic する）
fn rect_of(n: &egui_kittest::Node<'_>) -> Option<egui::Rect> {
    n.accesskit_node().bounding_box().map(|b| {
        egui::Rect::from_min_max(
            egui::pos2(b.x0 as f32, b.y0 as f32),
            egui::pos2(b.x1 as f32, b.y1 as f32),
        )
    })
}

impl Drop for Drive {
    /// 非順次の追跡がゴーストの系を書いた一時フォルダ（試験のプロセスのもの）を消す
    fn drop(&mut self) {
        lensbench_gui_run::nsc_ghosts::finish();
    }
}

/// 字形の無いフォントで消える記号（全角の記号・矢印・三角など）を除き、前後の空白を詰める
fn strip_symbols(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric() || c.is_ascii_punctuation() || *c == ' ')
        .collect::<String>()
        .trim()
        .to_owned()
}
