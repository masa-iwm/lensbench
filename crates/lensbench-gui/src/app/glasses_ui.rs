//! ガラスのパネル（下の表の区画）と右の設定の欄のつなぎ、近い順の候補の値と、モデルガラスをまとめて替える窓

use super::*;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_model::catalog::{field_surface, merit_params, model_count, Swaps};
use lensbench_gui_model::lens_data::{batch, commit_act, Col};

/// まとめて替える窓の中身の幅
const SWAPS_W: f32 = 420.0;

/// モデルガラスをまとめて替える窓
pub(super) struct SwapWin {
    /// 頼んだときの系の版
    rev: u64,
    /// 答え（待っている間は None）
    pub(super) got: Option<Result<Swaps, String>>,
}

impl Core {
    /// ガラスの一覧とマップ。選んだガラスは、右の設定で選んでいる物のガラスの欄へ返す
    pub(super) fn glasses_ui(&mut self, ui: &mut Ui) {
        if !self.browser.loaded {
            self.refresh_catalog();
        }
        let now = self.d.p.sel.pick();
        // 面の詳細などに替えた後も、設定の区画を描くまでは前の欄が残っている（1 区画ずつの画面・たたんだとき）
        let shown = self.settings_shown();
        let to = (self.d.p.glass_to.clone()).filter(|f| {
            f.owner == *now
                && match shown {
                    settings_ui::Shown::Element => f.face.is_none(),
                    settings_ui::Shown::Surface(j) => f.face == Some(j),
                    _ => false,
                }
        });
        let name = match now {
            _ if to.as_ref().is_some_and(|f| f.face.is_some()) => {
                let j = to.as_ref().and_then(|f| f.face).unwrap_or_default();
                trf("Surface {}", &[&j])
            }
            lensbench_docedit::selection::Pick::Element(id) => id.clone(),
            _ => self.picked_name(),
        };
        let text = to.as_ref().map(|f| f.use_text(&name));
        let glasses = self.doc_glasses();
        let cur = (to.as_ref()).map(|f| lens_data::full_name(&f.text, &glasses));
        let target = text.as_deref().zip(cur.as_deref());
        if let Some(f) = &to {
            self.near_tick(f);
        }
        let models = model_count(&self.d.sys.ld_rows);
        let act = (self.browser).glasses_ui(ui, (self.s.glass_dirs.len(), models), target);
        match (act, to) {
            (Some(catalog::GlassAct::Use(g)), Some(f)) => {
                let g = lens_data::glass_name(&g, &glasses, &[]).unwrap_or(g);
                self.msgs.push(Msg::UseGlass(Box::new(f), g));
            }
            (Some(catalog::GlassAct::SwapModels), _) => self.ask_swaps(),
            (Some(catalog::GlassAct::Folders), _) => {
                self.msgs.push(Msg::Catalog(catalog::Action::Settings))
            }
            _ => {}
        }
    }

    /// 評価関数の設定（最適化の今の設定。読めなければ既定の評価関数）
    fn near_merit(&self) -> Option<Value> {
        let p = self.run_settings(RunKind::Optimize).ok()?;
        Some(merit_params(&p))
    }

    /// 近い順の候補を行き先の欄 f の材料に合わせ、替えただけのときの値を頼む（系が今の文書のものになってから）
    fn near_tick(&mut self, f: &crate::glass_edit::Field) {
        let Some(n) = &mut self.browser.list.near else {
            return;
        };
        n.follow(&f.text);
        if !self.d.rows_current() || self.busy_core() {
            return;
        }
        let id = match &f.owner {
            lensbench_docedit::selection::Pick::Element(id) => id.as_str(),
            _ => "",
        };
        let j = field_surface(&self.d.sys.ld_rows, id, f.face, &f.text);
        let merit = self.near_merit();
        let (gen, list) = (self.d.sys_gen, &mut self.browser.list);
        let at = (list.glass_q.catalog.as_str(), gen);
        let ask = list
            .near
            .as_mut()
            .and_then(|n| n.ask(&f.text, j, at, merit.as_ref()));
        if let Some(p) = ask {
            self.calc(Tag::GlassNear, p);
        }
    }

    /// 「モデルガラスをすべて置き換え…」: 面ごとの一番近いガラスを頼み、窓を出す
    fn ask_swaps(&mut self) {
        if let Err(e) = self.rows_ready() {
            return self.fail(e);
        }
        self.glass_swaps = Some(SwapWin {
            rev: self.d.sys_gen,
            got: None,
        });
        let merit = self.near_merit();
        self.calc(Tag::GlassSwaps, Swaps::ask(merit.as_ref()));
    }

    /// 頼んだ値の答え
    pub(super) fn took_near(&mut self, tag: &Tag, v: Result<&Value, &str>) {
        if *tag == Tag::GlassNear {
            if let Some(n) = &mut self.browser.list.near {
                n.took(v);
            }
        } else if let Some(w) = &mut self.glass_swaps {
            w.got = Some(v.map_err(str::to_string).and_then(Swaps::of));
        }
    }

    /// モデルガラスをまとめて替える窓
    pub(super) fn swaps_window(&mut self, ctx: &egui::Context) {
        let Some(w) = &self.glass_swaps else {
            return;
        };
        let stale = w.rev != self.d.sys_gen || !self.d.rows_current();
        let (mut open, mut go, mut close) = (true, false, false);
        egui::Window::new(tr("Replace all model glasses"))
            .open(&mut open)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                let s = match &w.got {
                    None => return drop(ui.label(tr("Computing…"))),
                    Some(Err(e)) => return drop(ui.colored_label(ui.visuals().error_fg_color, e)),
                    Some(Ok(s)) => s,
                };
                // 計算を待つ間の狭い窓のまま、表の右を切らない
                ui.set_min_width(SWAPS_W);
                ui.label(tr("Each model glass becomes the closest catalog glass. Nothing is optimized (to choose glasses while optimizing, use Glass substitution in the Optimize settings)"));
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    egui::Grid::new("glass_swaps").striped(true).show(ui, |ui| {
                        for t in Swaps::heads() {
                            ui.strong(t);
                        }
                        ui.end_row();
                        for r in &s.rows {
                            for t in r.cells() {
                                ui.label(t);
                            }
                            ui.end_row();
                        }
                    });
                });
                for n in &s.notes {
                    ui.label(n);
                }
                if stale {
                    ui.label(tr("The document has changed; try again"));
                }
                ui.horizontal(|ui| {
                    let b = egui::Button::new(tr("Replace"));
                    go = ui.add_enabled(!stale && !s.rows.is_empty(), b).clicked();
                    close = ui.button(tr("Cancel")).clicked();
                });
            });
        if go {
            let done = self
                .glass_swaps
                .as_ref()
                .and_then(|w| w.got.as_ref()?.as_ref().ok());
            let rows = &self.d.sys.ld_rows;
            let acts = done
                .into_iter()
                .flat_map(|s| &s.rows)
                .filter_map(|x| commit_act(rows.get(x.surface)?, x.surface, Col::Material, &x.to));
            let acts = batch(acts.collect());
            self.msgs.extend(acts.into_iter().map(Msg::LensData));
        }
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if go || close || !open || esc {
            self.glass_swaps = None;
        }
    }
}
