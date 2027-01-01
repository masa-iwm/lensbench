//! レイアウト図の「表示の設定」（[`RaySet`]、CLI の `layout` の --field・--wave・--fan・--rays・--from・--to・--color）と
//! 重ねる状態の欄、書き出しの窓の設定（[`ExportSet`]、--width・--segments・--rings・--tube）。値が空・0 の項目は serve の既定（見る面の
//! 向きの扇など）。

use egui::Ui;
use lensbench_engine::layout::{
    Movie, Pick, MOVIE_FPS, MOVIE_FPS_RANGE, MOVIE_FRAMES, MOVIE_FRAME_RANGE,
};
use lensbench_engine::{LayoutExportReq, LayoutReq};
use lensbench_gui_base::num::Step;
use lensbench_gui_model::position;
use lensbench_project::motions::Motion;
use serde::{Deserialize, Serialize};

use lensbench_docedit::conditions::Conds;
use lensbench_gui_base::i18n::{n_, tr};
use lensbench_gui_model::overlay::{Kind, Overlay};
use lensbench_gui_model::plane::ViewPlane;
use lensbench_gui_model::show2::{self, Show2};

/// 光線の並び（serve の fan。空は既定: 2D は見る面の向きの扇、3D は ring）
const FANS: &[(&str, &str)] = &[
    ("", n_("Default")),
    ("y", n_("y fan")),
    ("x", n_("x fan")),
    ("cross", n_("Cross")),
    ("grid", n_("Grid")),
    ("ring", n_("Ring")),
];

/// 色分け（空は既定: 重ね描きなら構成ごと、ほかは視野ごと）
const COLORS: &[(&str, &str)] = &[
    ("", n_("Default")),
    ("field", n_("Fields")),
    ("wave", n_("Wavelengths")),
    ("cfg", n_("State")),
];

/// 表の表示名（翻訳の検査用）
#[cfg(test)]
pub(crate) const LABELS: [&str; 9] = [
    n_("Default"),
    n_("y fan"),
    n_("x fan"),
    n_("Cross"),
    n_("Grid"),
    n_("Ring"),
    n_("Fields"),
    n_("Wavelengths"),
    n_("State"),
];

/// レイアウト図の「表示の設定」
#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct RaySet {
    /// この図だけの視野の番号（1 始まり。空は全視野）。None は条件の帯に従う
    pub own_fields: Option<Vec<usize>>,
    /// この図だけの波長の番号（1 始まり。空は主波長）。None は条件の帯に従う（多色は主波長）
    pub own_waves: Option<Vec<usize>>,
    pub fan: String,
    /// 光線の本数（0 は既定）
    pub rays: usize,
    /// 像面まで届く光線だけを描く
    pub whole_rays: bool,
    /// 描き始める面・描き終える面（0 は既定）
    pub first: usize,
    pub last: usize,
    pub color: String,
    /// 機構部品を、取った品の STEP の詳しい形で描く（3D の表示と、3D・STEP の書き出し）
    pub mech_detail: bool,
    /// 2D の図に出すもの
    pub show2: Show2,
}

impl RaySet {
    /// serve の layout の要求に足す。conds は条件の帯の視野・波長と、像面を置く所。描く系に無い番号は、計算の側で系ごとに落とす
    /// （組み直す前や重ねる構成では、視野・波長の数が今の系と違う）
    pub(crate) fn apply(&self, r: &mut LayoutReq, conds: &Conds) {
        let pick = |own: &Option<Vec<usize>>, bar: usize| -> Option<Pick> {
            let bar = [bar];
            let v: Vec<usize> = (own.as_deref().unwrap_or(&bar).iter().copied())
                .filter(|&i| i >= 1)
                .collect();
            (!v.is_empty()).then_some(Pick::Present(v))
        };
        let some = |s: &str| (!s.is_empty()).then(|| s.to_string());
        r.fields = pick(&self.own_fields, conds.field);
        r.waves = pick(&self.own_waves, conds.wave);
        r.fan = some(&self.fan);
        r.rays = pos(self.rays);
        r.whole_rays = self.whole_rays;
        r.first = pos(self.first);
        r.last = (self.last > 0 && self.last >= self.first).then_some(self.last);
        r.color = some(&self.color);
        r.mech_detail = self.mech_detail;
        r.image_at = conds.image.clone();
    }

    /// 既定から変えた項目が無いか
    pub(crate) fn is_default(&self) -> bool {
        *self == RaySet::default()
    }

    /// 「表示の設定」の欄（名前を左、値を右）
    pub(crate) fn ui(&mut self, ui: &mut Ui, n_fields: usize, n_waves: usize) {
        ui.set_min_width(PANEL.min(ui.ctx().content_rect().width() - 40.0));
        field_row(ui, tr("Fields"), |ui, _| {
            own_ui(ui, &mut self.own_fields, n_fields, tr("All fields"));
        });
        field_row(ui, tr("Wavelengths"), |ui, _| {
            own_ui(ui, &mut self.own_waves, n_waves, tr("Primary wavelength"));
        });
        field_row(ui, tr("Ray pattern"), |ui, _| {
            choices(ui, &mut self.fan, FANS);
        });
        field_row(ui, tr("Rays"), |ui, id| {
            zero_auto(ui, &mut self.rays, 1..=200, id);
            let (name, why) = show2::WHOLE_RAYS;
            ui.checkbox(&mut self.whole_rays, tr(name))
                .on_hover_text(tr(why));
        });
        field_row(ui, tr("Color by"), |ui, _| {
            choices(ui, &mut self.color, COLORS);
        });
        field_row(ui, tr("Surfaces drawn"), |ui, id| {
            zero_auto(ui, &mut self.first, 0..=9999, id);
            ui.label("–");
            zero_auto(ui, &mut self.last, 0..=9999, id);
        });
        field_row(ui, tr("Show in 2D"), |ui, _| {
            for (name, at) in show2::ITEMS {
                ui.checkbox(at(&mut self.show2), tr(name));
            }
        });
        field_row(ui, tr("Points on the axis"), |ui, _| {
            for (name, at) in show2::POINTS {
                ui.checkbox(at(&mut self.show2), tr(name))
                    .on_hover_text(tr(show2::POINTS_WHY));
            }
        });
        #[cfg(not(target_arch = "wasm32"))]
        field_row(ui, tr("Mechanical parts"), |ui, _| {
            ui.checkbox(&mut self.mech_detail, tr("Detailed mech shapes"))
                .on_hover_text(tr("If the catalog item's STEP has been fetched (\"Fetch detailed shape (STEP)\" in the catalog details), mechanical parts are drawn with that shape in the 3D view and exports. Parts without it keep the simple outline"));
        });
    }
}

/// serve の layout の要求: 重ねる物と見る面（光線の設定は [`RaySet::apply`]）
pub(crate) fn overlay_req(o: &Overlay, plane: ViewPlane) -> LayoutReq {
    use lensbench_engine::layout::View;
    LayoutReq {
        cfgs: o.pick(Kind::Cfg),
        states: o.pick(Kind::State),
        beams: o.pick(Kind::Beam),
        beam_paths: o.pick(Kind::Path),
        with_current: o.with_current(),
        offset: o.shift(plane),
        plane: match plane {
            ViewPlane::Yz | ViewPlane::Unfold => View::YZ,
            ViewPlane::Xz => View::XZ,
            ViewPlane::D3 => View::D3,
        },
        unfold: plane == ViewPlane::Unfold,
        ..Default::default()
    }
}

/// 重ねる物を選ぶ欄（選べる物が無ければ出さない）。vert は図の縦の軸の名前
pub(crate) fn overlay_ui(o: &mut Overlay, ui: &mut Ui, vert: &str) {
    if o.items.is_empty() {
        return;
    }
    ui.separator();
    ui.label(tr("Overlay"));
    for kind in Kind::ALL {
        let items: Vec<(String, bool)> =
            (o.of(kind)).map(|x| (x.name.clone(), o.is_on(x))).collect();
        if items.is_empty() {
            continue;
        }
        field_row(ui, tr(kind.label()), |ui, _| {
            // 1 つしか無ければ「すべて」は要らない
            if items.len() > 1 {
                let mut all = o.is_all(kind);
                let r = ui.checkbox(&mut all, tr("All"));
                if r.on_hover_text(tr("Also overlays the ones you add later"))
                    .changed()
                {
                    o.set_all(kind, all);
                }
            }
            for (name, mut on) in items {
                if ui.checkbox(&mut on, name.as_str()).changed() {
                    o.set(kind, &name, on);
                }
            }
        });
    }
    if o.any() {
        field_row(ui, tr("Offset by"), |ui, _| {
            for (i, l) in ["z", vert].into_iter().enumerate() {
                let lbl = ui.weak(l);
                ui.add(
                    lensbench_gui_kit::widgets::Num::new(&mut o.offset[i])
                        .step(Step::Gap)
                        .suffix(" mm"),
                )
                .labelled_by(lbl.id);
            }
        });
    }
}

/// 「表示の設定」の欄の幅と、名前の列の幅
const PANEL: f32 = 420.0;
const NAME: f32 = 110.0;

/// 欄 1 行: 名前を左の決まった幅に、値を右に（入りきらなければ右の中で折り返す）。add には名前の id を渡す
pub(crate) fn field_row(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui, egui::Id)) {
    ui.horizontal_top(|ui| {
        let size = egui::vec2(NAME, ui.spacing().interact_size.y);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let id = ui
            .allocate_ui_with_layout(size, layout, |ui| {
                ui.set_min_size(size);
                ui.label(name).id
            })
            .inner;
        ui.vertical(|ui| ui.horizontal_wrapped(|ui| add(ui, id)));
    });
}

/// レイアウト図の書き出しの設定（書き出しの窓）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ExportSet {
    /// PNG の横幅 [px]（0 は既定 1600）
    pub width: usize,
    /// 周方向・面の線の分割数（0 は既定 64）
    pub segments: usize,
    /// 3D の半径方向の分割数（0 は既定 16）
    pub rings: usize,
    /// 3D の光線の管の半径 [mm]（0 は既定）
    pub tube: f64,
    /// 2D に、品の名前・型番を引き出し線で書く
    pub note_labels: bool,
    /// 2D に、空気の間隔と全長を寸法線で書く
    pub note_dims: bool,
    /// 注記の文字の高さ [px]（0 は既定 14）
    pub note_size: usize,
    /// 寸法の小数の桁
    pub note_digits: usize,
    /// SVG・PNG の地を透明にする
    pub transparent: bool,
    /// PNG を、動きに沿った連番にする
    pub series: bool,
    /// 動画の動きの名前（文書に無ければ最初の動き）
    pub motion: String,
    /// 動画のコマの数（片道）と、1 秒のコマ数
    pub frames: usize,
    pub fps: f64,
}

impl Default for ExportSet {
    fn default() -> Self {
        ExportSet {
            width: 0,
            segments: 0,
            rings: 0,
            tube: 0.0,
            note_labels: false,
            note_dims: false,
            note_size: 0,
            note_digits: lensbench_engine::layout::default_note_digits(),
            transparent: false,
            series: false,
            motion: String::new(),
            frames: MOVIE_FRAMES,
            fps: MOVIE_FPS,
        }
    }
}

/// PNG の連番を書けるか（Web 版の保存は 1 回に 1 つのファイル）
const SERIES: bool = !cfg!(target_arch = "wasm32");

impl ExportSet {
    /// layout_export の要求: ファイル file に、layout と書き出しの細かさ
    pub(crate) fn req(&self, layout: LayoutReq, file: String) -> LayoutExportReq {
        LayoutExportReq {
            file,
            layout,
            width: pos(self.width),
            segments: pos(self.segments),
            rings: pos(self.rings),
            tube: (self.tube > 0.0 && self.tube.is_finite()).then_some(self.tube),
            notes: lensbench_engine::layout::NoteSel {
                labels: self.note_labels,
                dims: self.note_dims,
            },
            note_size: pos(self.note_size).map(|x| x as f64),
            note_digits: Some(self.note_digits),
            transparent: self.transparent,
            movie: None,
        }
    }

    /// 形式 ext の動画の頼み（動画にしない形式・動きの無い文書なら None）
    pub(crate) fn movie(&self, ext: &str, motions: &[Motion]) -> Option<Movie> {
        if ext != "gif" && !(ext == "png" && self.series && SERIES) {
            return None;
        }
        Some(Movie {
            motion: self.motion_in(motions)?.name.clone(),
            frames: self.frames,
            fps: self.fps,
        })
    }

    fn motion_in<'a>(&self, motions: &'a [Motion]) -> Option<&'a Motion> {
        let chosen = motions.iter().find(|m| m.name == self.motion);
        chosen.or(motions.first())
    }

    /// 動画の欄（動き・コマの数・速さ）
    fn movie_ui(&mut self, ui: &mut Ui, ext: &str, motions: &[Motion]) {
        if ext == "png" && SERIES && !motions.is_empty() {
            ui.label(tr("Movie"));
            ui.checkbox(&mut self.series, tr("Numbered images along a motion"))
                .on_hover_text(tr(
                    "Writes name_001.png, name_002.png, … from one end of the motion to the other",
                ));
            ui.end_row();
        }
        let Some(m) = self.movie(ext, motions) else {
            return;
        };
        let lbl = ui.label(tr("Motion"));
        let shown = self.motion_in(motions).map(position::title);
        egui::ComboBox::from_id_salt("movie-motion")
            .selected_text(shown.unwrap_or_default())
            .show_ui(ui, |ui| {
                for x in motions {
                    if ui
                        .selectable_label(x.name == m.motion, position::title(x))
                        .clicked()
                    {
                        self.motion = x.name.clone();
                    }
                }
            })
            .response
            .labelled_by(lbl.id);
        ui.end_row();
        let lbl = ui.label(tr("Number of frames"));
        let (a, b) = MOVIE_FRAME_RANGE;
        ui.add(lensbench_gui_kit::widgets::Num::new(&mut self.frames).range(a..=b))
            .labelled_by(lbl.id);
        ui.end_row();
        if ext == "gif" {
            let lbl = ui.label(tr("Frames per second"));
            let (a, b) = MOVIE_FPS_RANGE;
            ui.add(lensbench_gui_kit::widgets::Num::new(&mut self.fps).range(a..=b))
                .labelled_by(lbl.id);
            ui.end_row();
        }
    }

    /// 形式 ext で効く欄（2D は横幅・注記、3D は半径の分割と光線の管）
    pub(crate) fn ui(&mut self, ui: &mut Ui, ext: &str, flat: bool, motions: &[Motion]) {
        egui::Grid::new("layout-export")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                if matches!(ext, "png" | "gif") {
                    let lbl = ui.label(tr("Image width [px]"));
                    zero_auto(ui, &mut self.width, 100..=20000, lbl.id);
                    ui.end_row();
                }
                let lbl = ui.label(tr("Segments (circumference, surface lines)"));
                zero_auto(ui, &mut self.segments, 4..=1024, lbl.id);
                ui.end_row();
                if !flat {
                    let lbl = ui.label(tr("Segments (3D radial)"));
                    zero_auto(ui, &mut self.rings, 1..=256, lbl.id);
                    ui.end_row();
                    let lbl = ui.label(tr("Ray tube radius [mm]"));
                    ui.add(
                        lensbench_gui_kit::widgets::Num::new(&mut self.tube)
                            .range(0.0..=100.0)
                            .custom_formatter(|x, _| {
                                if x <= 0.0 {
                                    tr("Default").to_string()
                                } else {
                                    format!("{x}")
                                }
                            }),
                    )
                    .labelled_by(lbl.id);
                    ui.end_row();
                    return;
                }
                if matches!(ext, "svg" | "png") {
                    ui.label(tr("Background"));
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut self.transparent, false, tr("White"));
                        ui.radio_value(&mut self.transparent, true, tr("Transparent"));
                    });
                    ui.end_row();
                }
                ui.label(tr("Notes"));
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.note_labels, tr("Part labels"))
                        .on_hover_text(tr("Block ids, catalog part numbers and mechanical part names with leader lines (projects)"));
                    ui.checkbox(&mut self.note_dims, tr("Dimensions"))
                        .on_hover_text(tr("Air spaces and the total track as dimension lines"));
                });
                ui.end_row();
                let lbl = ui.label(tr("Text size [px]"));
                zero_auto(ui, &mut self.note_size, 4..=200, lbl.id);
                ui.end_row();
                let lbl = ui.label(tr("Decimals"));
                ui.add(lensbench_gui_kit::widgets::Num::new(&mut self.note_digits).range(0..=6))
                    .labelled_by(lbl.id);
                ui.end_row();
                self.movie_ui(ui, ext, motions);
            });
    }
}

/// 0（既定）でない値
fn pos(x: usize) -> Option<usize> {
    (x > 0).then_some(x)
}

/// 条件の帯に従うか、この図だけの番号か
fn own_ui(ui: &mut Ui, own: &mut Option<Vec<usize>>, n: usize, all: &str) {
    let follow = ui
        .selectable_label(own.is_none(), tr("Follow the conditions bar"))
        .clicked();
    let mut v = own.clone().unwrap_or_default();
    if nums_ui(ui, own.is_some(), &mut v, n, all) {
        *own = Some(v);
    }
    if follow {
        *own = None;
    }
}

/// 番号のトグル（1〜n）。全部外すと既定（label）。on は選びが効いているか。押したら true
fn nums_ui(ui: &mut Ui, on: bool, sel: &mut Vec<usize>, n: usize, label: &str) -> bool {
    let mut hit = false;
    if ui.selectable_label(on && sel.is_empty(), label).clicked() {
        sel.clear();
        hit = true;
    }
    for i in 1..=n.min(64) {
        let has = sel.contains(&i);
        if ui.selectable_label(on && has, i.to_string()).clicked() {
            if has {
                sel.retain(|&x| x != i);
            } else {
                sel.push(i);
                sel.sort_unstable();
            }
            hit = true;
        }
    }
    hit
}

/// 0 を「既定」と表示する整数の欄
fn zero_auto(ui: &mut Ui, x: &mut usize, range: std::ops::RangeInclusive<usize>, name: egui::Id) {
    let (lo, hi) = (*range.start(), *range.end());
    let mut r = ui
        .add(
            lensbench_gui_kit::widgets::Num::new(x)
                .range(0..=hi)
                .custom_formatter(|v, _| {
                    if v < 0.5 {
                        tr("Default").to_string()
                    } else {
                        format!("{v:.0}")
                    }
                }),
        )
        .labelled_by(name);
    // 下限より小さい値（0 は既定）は下限に
    if r.changed() && *x > 0 && *x < lo {
        *x = lo;
        r.mark_changed();
    }
}

/// 札から 1 つ選ぶ（吹き出しの中なので、もう 1 つ開く一覧にしない）
fn choices(ui: &mut Ui, v: &mut String, items: &[(&str, &'static str)]) {
    for (k, label) in items {
        ui.selectable_value(v, k.to_string(), tr(label));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 重ねる物と見る面（xz 面ではずらす量の縦が x）
    #[test]
    fn overlay_in_each_plane() {
        use lensbench_engine::layout::View;
        let mut o = Overlay::default();
        let req = |o: &Overlay, p| overlay_req(o, p);
        assert_eq!(req(&o, ViewPlane::Yz), LayoutReq::default());
        o.update(&serde_json::json!({ "cfgs": 1, "beams": ["ref"], "paths": ["TT", "RR"] }));
        o.offset = [10.0, 5.0];
        assert_eq!(req(&o, ViewPlane::Yz), LayoutReq::default());
        o.set(Kind::Path, "RR", true);
        let r = req(&o, ViewPlane::Xz);
        assert_eq!(
            (r.offset.as_slice(), r.plane),
            (&[5.0, 0.0, 10.0][..], View::XZ)
        );
        assert_eq!(r.beam_paths.as_deref(), Some("RR"));
        let r = req(&o, ViewPlane::Unfold);
        assert_eq!(
            (r.offset.as_slice(), r.plane, r.unfold),
            (&[0.0, 5.0, 10.0][..], View::YZ, true)
        );
        assert_eq!(req(&o, ViewPlane::D3).plane, View::D3);
    }

    #[test]
    fn apply_default_adds_nothing() {
        let mut r = LayoutReq::default();
        RaySet::default().apply(&mut r, &Conds::default());
        assert_eq!(r, LayoutReq::default());
        let e = ExportSet::default().req(LayoutReq::default(), "a.svg".into());
        assert_eq!(
            (e.width, e.segments, e.rings, e.tube),
            (None, None, None, None)
        );
    }

    /// 視野・波長は既定では条件の帯の値、この図だけの番号を選べばそれ（空は全視野・主波長）
    #[test]
    fn fields_and_waves_follow_the_conditions() {
        let bar = Conds {
            field: 2,
            wave: 3,
            image: None,
        };
        let req = |s: &RaySet, c: Conds| {
            let mut q = LayoutReq::default();
            s.apply(&mut q, &c);
            (q.fields, q.waves)
        };
        let list = |i: usize| Some(Pick::Present(vec![i]));
        let mut s = RaySet::default();
        assert_eq!(req(&s, bar.clone()), (list(2), list(3)));
        assert_eq!(
            req(
                &s,
                Conds {
                    field: 9,
                    wave: 0,
                    image: None
                }
            ),
            (list(9), None)
        );
        s.own_fields = Some(Vec::new());
        s.own_waves = Some(vec![1]);
        assert_eq!(req(&s, bar.clone()), (None, list(1)));
    }

    #[test]
    fn apply_writes_the_changed_items() {
        let r = RaySet {
            own_fields: Some(vec![1, 3, 5]),
            own_waves: Some(vec![2, 4]),
            fan: "grid".into(),
            rays: 9,
            whole_rays: true,
            first: 2,
            last: 1,
            color: "wave".into(),
            ..Default::default()
        };
        let mut q = LayoutReq::default();
        r.apply(&mut q, &Conds::default());
        assert_eq!(
            q,
            LayoutReq {
                fields: Some(Pick::Present(vec![1, 3, 5])),
                waves: Some(Pick::Present(vec![2, 4])),
                fan: Some("grid".into()),
                rays: Some(9),
                whole_rays: true,
                first: Some(2),
                color: Some("wave".into()),
                ..Default::default()
            }
        );
        let e = ExportSet {
            width: 800,
            tube: 0.05,
            ..Default::default()
        };
        let e = e.req(q, "a.png".into());
        assert_eq!(e.width, Some(800));
        assert_eq!(e.tube, Some(0.05));
        assert_eq!(e.segments, None);
    }
}
