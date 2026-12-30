//! 途中の面に像面を置いて評価する選び（条件の帯と、留めたカード）: ボタン 1 つと、面・距離・焦点・アフォーカルを選ぶ欄。
//! 文書は変えない。計算の側には解析の共通の設定 `image_at` で渡す

use super::*;
use lensbench_core::system::{ImageAt, ImageOffset, SurfSel};
use lensbench_gui_kit::widgets::Num;
use lensbench_gui_model::ext::image_text;

/// 欄の幅
const WIDTH: f32 = 300.0;

/// 面の一覧の高さ（超える分は送る）
const LIST: f32 = 260.0;

impl Core {
    /// 像面を置ける面: 書く名前（ブロックの名前の無い面は番号）と、一覧の字。像面・座標ブレークは除く
    pub(super) fn image_faces(&self) -> Vec<(String, String)> {
        let sys = self.param_sys();
        let end = sys.surfs.len().saturating_sub(1);
        let of = |j: usize| {
            let (ty, comment, _) = &sys.surfs[j];
            if ty == "COORDBRK" {
                return None;
            }
            let n = j.to_string();
            let name = sys.points.get(j).cloned().flatten();
            let mut text = match &name {
                Some(p) => format!("{n}  {p}"),
                None => n.clone(),
            };
            if !comment.trim().is_empty() {
                text = format!("{text}  {}", comment.trim());
            }
            Some((name.unwrap_or(n), text))
        };
        (1..end).filter_map(of).collect()
    }

    /// 像面を置く所の選び。変えたら true
    pub(super) fn image_chip(
        &self,
        ui: &mut Ui,
        id: (&str, u64),
        at: &mut Option<ImageAt>,
    ) -> bool {
        let before = at.clone();
        let text = match at.as_ref() {
            Some(a) => RichText::new(image_text(a)).color(theme::warn(ui.visuals())),
            None => RichText::new(tr("At the image")),
        };
        let b = ui
            .add(egui::Button::new(text).selected(at.is_some()))
            .on_hover_text(tr(
                "Evaluate the light just after a surface inside the system, without changing the document",
            ))
            .accessible_name(tr("Image plane"));
        egui::Popup::menu(&b)
            .id(egui::Id::unique(("image-plane", id)))
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(WIDTH.min(ui.ctx().content_rect().width() - 32.0));
                lensbench_gui_kit::widgets::menu::dropdown(ui, |ui| self.image_fields(ui, at));
            });
        *at != before
    }

    /// 欄: 面、像面までの距離か近軸の焦点、アフォーカル
    fn image_fields(&self, ui: &mut Ui, at: &mut Option<ImageAt>) {
        // 欄の中で一覧（`ComboBox`）を開くと、この欄が閉じるので、面は並べて出す
        let now = at.as_ref().map(|a| a.surface.to_string());
        let mut pick = now.clone();
        ui.label(tr("Surface to evaluate at"));
        egui::ScrollArea::vertical()
            .id_salt("image-plane-surface")
            .max_height(LIST)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                    ui.selectable_value(&mut pick, None, tr("Image surface"));
                    for (name, text) in self.image_faces() {
                        ui.selectable_value(&mut pick, Some(name), text);
                    }
                });
            });
        ui.separator();
        if pick != now {
            // 面を替えても、距離とアフォーカルの選びは残す
            *at = pick.map(|s| ImageAt {
                surface: SurfSel::from(s.as_str()),
                offset: at.as_ref().map_or_else(Default::default, |a| a.offset),
                afocal: at.as_ref().and_then(|a| a.afocal),
            });
        }
        if let Some(a) = at {
            let mut focus = a.offset == ImageOffset::Focus;
            ui.horizontal(|ui| {
                ui.label(tr("Distance from the surface"));
                let mut v = match a.offset {
                    ImageOffset::Mm(v) => v,
                    ImageOffset::Focus => 0.0,
                };
                let r = ui
                    .add_enabled(!focus, Num::new(&mut v).suffix(" mm"))
                    .on_hover_text(tr(
                        "From the surface to the image plane, positive in the direction the light travels. Negative: before the surface, where the light is virtual",
                    ))
                    .accessible_name(tr("Distance to the image plane"));
                if r.changed() {
                    a.offset = ImageOffset::Mm(v);
                }
                if ui.checkbox(&mut focus, tr("Paraxial focus")).changed() {
                    a.offset = if focus { ImageOffset::Focus } else { ImageOffset::default() };
                    // 焦点と平行光は一緒に選べない
                    if focus {
                        a.afocal = None;
                    }
                }
            });
            let mut afocal = a.afocal == Some(true);
            let c = ui
                .checkbox(&mut afocal, tr("Afocal (as collimated light)"))
                .on_hover_text(tr(
                    "Spots as angles and the wavefront against a plane wave. For light that is parallel, or nearly so, after the surface",
                ));
            if c.changed() {
                set_afocal(a, afocal);
            }
        }
        ui.separator();
        ui.add(
            egui::Label::new(
                RichText::new(tr(
                    "Nothing in the document changes. The layout, the surface data, the parts list and other analyses of the whole system stay as they are",
                ))
                .small()
                .weak(),
            )
            .wrap(),
        );
    }

    /// 解析の題の行の印: 帯で途中の面を選んでいるのに、その設定の効かない解析
    pub(super) fn image_unused_mark(&self, ui: &mut Ui, cfg: &AnaCfg) {
        let Some(a) = &self.d.ses.conds.image else {
            return;
        };
        if layout::takes(&cfg.cmd).image {
            return;
        }
        ui.label(RichText::new(tr("Whole system")).small().weak())
            .on_hover_text(trf(
                "The image plane of the conditions bar ({}) has no effect here: this analysis is of the whole system",
                &[&image_text(a)],
            ));
    }

    /// 与えてある設定のうち、途中の面では使えないもの（像で視野を決めた系の、視野の単位の大きさ）を欄の上に知らせる
    pub(super) fn image_sizes_note(&self, ui: &mut Ui, cfg: &AnaCfg, specs: &[&ArgSpec]) {
        use lensbench_project::FieldKind;
        // 状態が自分の視野の種類を持つことがあるので、選んでいる状態で組んだ系の種類を見る
        let kind = (self.d.sys.info.as_ref())
            .and_then(|i| serde_json::from_value(i["field_type"].clone()).ok());
        let by_image =
            kind.is_some_and(|k| !matches!(k, FieldKind::Angle | FieldKind::ObjectHeight));
        if !by_image || self.ana_conds(cfg).image.is_none() || !layout::takes(&cfg.cmd).image {
            return;
        }
        let sizes = analyses::field_sizes(&cfg.cmd);
        let given =
            |s: &&&ArgSpec| sizes.contains(&s.name.as_str()) && cfg.args.contains_key(&s.name);
        let names: Vec<&str> = (specs.iter().filter(given))
            .map(|s| s.label.map_or(s.name.as_str(), |l| tr(l)))
            .collect();
        if names.is_empty() {
            return;
        }
        let t = trf(
            "{}: can't be used at an intermediate surface, because the image sets the fields of this system. Leave it empty, or give the fields as angles or object heights",
            &[&names.join(", ")],
        );
        let c = theme::warn(ui.visuals());
        ui.add(egui::Label::new(RichText::new(t).small().color(c)).wrap());
    }

    /// 結果の注意が「平行に近い」なら、アフォーカルに替えるボタンを出せる設定か
    pub(super) fn offers_afocal(&self, cfg: &AnaCfg, notes: &[&str]) -> bool {
        let at = self.ana_conds(cfg).image;
        at.is_some_and(|a| a.afocal != Some(true))
            && (notes.iter()).any(|n| n.contains(lensbench_core::system::NEARLY_COLLIMATED))
    }

    /// 解析が使っている像面をアフォーカルに替える（留めていれば留めた値、いなければ帯の値）。留めた値を替えたら true
    pub(super) fn take_afocal(&mut self, cfg: &mut AnaCfg) -> bool {
        if let Some(a) = cfg.pin.as_mut().map(|p| &mut p.image) {
            a.iter_mut().for_each(|a| set_afocal(a, true));
            return true;
        }
        let mut c = self.d.ses.conds.clone();
        c.image.iter_mut().for_each(|a| set_afocal(a, true));
        self.msgs.push(Msg::Conds(c));
        false
    }
}

/// アフォーカルを選ぶ・外す。焦点とは一緒に選べない
fn set_afocal(a: &mut ImageAt, on: bool) {
    a.afocal = on.then_some(true);
    if on && a.offset == ImageOffset::Focus {
        a.offset = ImageOffset::default();
    }
}
