//! 要素の設定欄（図の下の欄とレンズデータの下の欄の 1 つの作り）。欄は文書の下書き（[`ElemDoc`]）に描き、BS の分岐と
//! 口の先の並びと群の役割・移動は編集（`FigAct`）を積む。組合せは読むだけ。図の下は置き方を偏心 y・傾き x
//! だけにした [`Detail::Compact`]、レンズデータの下は置き方を全部と群の欄を出す [`Detail::Full`]

use egui::{RichText, Ui};

use super::*;
pub(crate) use lensbench_combo::elem_doc::ElemDoc;

/// 欄の詳しさ
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Detail {
    /// 図の下: 置き方は偏心 y・傾き x
    Compact,
    /// レンズデータの下: 置き方は偏心 x・y、傾き x・y・z と群の役割
    Full,
}

/// 要素の欄の周り（欄が読むだけのもの）
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ElemCx {
    /// 経路の番号（欄の id）
    pub(crate) k: usize,
    /// 経路の最後の要素（後の空気は像面まで）
    pub(crate) last: bool,
    /// 今の状態
    pub(crate) st: Option<String>,
    /// 膜の欄で選べる膜の名前
    pub(crate) coats: Vec<String>,
    /// 群の欄の補完の候補
    pub(crate) groups: Vec<String>,
    /// 合流の欄で選べる BS の id
    pub(crate) splitters: Vec<String>,
}

/// 文書の正 t の経路の k 番目の要素（id）の下書きと欄の周り。見え方 v のロックを写しに置く
pub(crate) fn draft_of(
    t: &lensbench_project::Project,
    v: &crate::gui_view::GuiView,
    id: &str,
    k: usize,
    last: bool,
) -> Option<(ElemDoc, ElemCx)> {
    let st = v.state.clone();
    let mut d = ElemDoc::read(t, st.as_deref(), id)?;
    *d.pick.locked_mut() = v.is_locked(id);
    *d.pick.lock_place_mut() = v.place_locked(id);
    let cx = ElemCx {
        k,
        last,
        st,
        coats: crate::coat_defs::candidates(t.coatings.keys()),
        groups: lensbench_combo::elem_doc::group_choices(t, id),
        splitters: lensbench_combo::beam_doc::elem_types(t)
            .into_iter()
            .filter(|(_, ty)| ty == "splitter")
            .map(|(id, _)| id)
            .collect(),
    };
    Some((d, cx))
}

/// 要素の欄で変えた下書き（前, 後）
pub(crate) type ElemChange = (ElemDoc, ElemDoc);

/// 要素の設定欄を文書の下書き d に描く。head は見出しの行に足すもの（図の下のボタンなど）
pub(crate) fn element_settings(
    ui: &mut Ui,
    d: &mut ElemDoc,
    cx: &ElemCx,
    detail: Detail,
    head: impl FnOnce(&mut Ui, &mut Pick),
) {
    let (k, st) = (cx.k, cx.st.as_deref());
    let weak = theme::weak_text(ui.visuals());
    let p = &mut d.pick;
    let es = &mut d.es;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(format!("{}. {}", k + 1, p.label())).strong());
        ui.label(RichText::new(p.kind().label()).color(weak));
        head(ui, p);
        ui.checkbox(p.locked_mut(), tr("Lock")).on_hover_text(tr(
            "A locked element keeps its contents (surfaces, glass, flip); position and the air after can still change (toggle with Ctrl+L)",
        ));
        if p.locked() {
            ui.checkbox(p.lock_place_mut(), tr("Position too")).on_hover_text(tr(
                "Also lock the position (drag, keys, decenter, tilt) and the air after",
            ));
        }
        // 上書きの中身はレンズデータの表のセルの印で見る
        if !p.edits().is_empty() || !p.ops().is_empty() {
            ui.label(
                RichText::new(trf(
                    "Changed in Lens Data: {}",
                    &[&(p.edits().len() + p.ops().len())],
                ))
                .color(ui.visuals().warn_fg_color),
            );
            if ui
                .add_enabled(!p.locked(), egui::Button::new(tr("Revert")))
                .on_hover_text(tr(
                    "Drop the values changed in the surface table (including stop, solves and pickups)",
                ))
                .clicked()
            {
                p.set_edits(&[]);
                if let Some(o) = p.ops_mut() {
                    o.clear();
                }
            }
        }
    });
    // ロックは中身（種類ごとの欄・面・反転）だけを止める。位置・後の空気は「位置も」で止める。ON/OFF はいつも変えられる
    let locked = p.locked();
    let mut remap = None;
    ui.add_enabled_ui(!locked, |ui| {
        ui.horizontal_wrapped(|ui| {
            kind_fields(ui, p, es, st, k, weak, &cx.coats);
            if p.can_reverse() {
                let mut rev = p.reversed();
                if ui.checkbox(&mut rev, tr("Reverse")).changed() {
                    p.set_reversed(rev);
                }
            }
        });
        if p.kind() == ElemKind::Surfaces {
            remap = surf_table(ui, p, k, weak);
        }
        // BS の大域の置き方・中身の欄と、合流の先
        if p.kind() == ElemKind::Splitter {
            join::at_fields(ui, p, &d.id, weak);
            bs_fields(ui, p, &d.id, &cx.coats, weak);
        } else if p.is_join() {
            join::join_fields(ui, p, &cx.splitters, k, weak);
        }
    });
    let (air, medium) = (&mut d.air, &mut d.medium);
    ui.add_enabled_ui(!p.fixed(), |ui| {
        ui.horizontal_wrapped(|ui| {
            if place_fields(p.kind()) {
                match detail {
                    Detail::Full => place_ui(ui, es, &[0, 1], &[0, 1, 2]),
                    Detail::Compact => place_ui(ui, es, &[1], &[0]),
                }
            }
            if d.air_gap {
                let label = if cx.last {
                    tr("To image")
                } else {
                    tr("Air after")
                };
                if let Some(sv) = super::SolvedGap::current(ui.ctx(), k) {
                    // ソルブ・ピックアップで決まる間隔は今の値だけ（図の寸法と同じ）
                    sv.show(ui, label);
                } else {
                    num(ui, label, air, " mm");
                }
                // 間隔を満たす媒質（液浸）。鏡の後には書けないので、鏡では書いてあるときだけ出す（外せるように）
                if p.kind() != ElemKind::Mirror || !medium.is_empty() {
                    crate::widgets::name_edit::glass_edit(ui, medium, 60.0, tr("Air"), true).on_hover_text(tr(
                        "Medium filling this gap (glass name or refractive index, e.g. for immersion); empty is air",
                    ));
                }
            }
        });
    });
    // 構成への入れる・外すは「位置も」のロックでも変えられる（動かすのではないので）
    let group = &mut d.group;
    ui.horizontal_wrapped(|ui| onoff_ui(ui, p, es, st, k, weak, &cx.groups, group));
    if remap.is_some() {
        d.remap = remap;
    }
}

/// 面の表で選んだ要素 k（ブロック）の設定。図の下の欄と同じで、置き方（偏心 x・y、傾き x・y・z）まで全部出す。
/// 要素の欄の下書きの変更と、BS の分岐・群の欄の編集（[`Core::apply_fig`] で当てる）を返す
pub(crate) fn block_settings(
    ui: &mut Ui,
    combo: &Combo,
    doc: Option<(&lensbench_project::Project, &crate::gui_view::GuiView)>,
    id: &str,
    k: usize,
) -> (Option<ElemChange>, Option<FigAct>) {
    let last = k + 1 == combo.chain().len();
    let ch = elem_doc_ui(ui, doc, id, k, last, Detail::Full, |_, _| {});
    let a = elem_extras(ui, combo, doc.map(|d| d.0), id, k, Detail::Full);
    (ch, a)
}

/// 要素 id（経路の k 番目）の欄を文書の下書きに描き、変えたら（前, 後）の下書き。下書きにできない要素は断り書き
pub(super) fn elem_doc_ui(
    ui: &mut Ui,
    doc: Option<(&lensbench_project::Project, &crate::gui_view::GuiView)>,
    id: &str,
    k: usize,
    last: bool,
    detail: Detail,
    head: impl FnOnce(&mut Ui, &mut Pick),
) -> Option<ElemChange> {
    let Some((mut d, cx)) = doc.and_then(|(t, v)| draft_of(t, v, id, k, last)) else {
        ui.weak(tr("This element can't be edited here"));
        return None;
    };
    let before = d.clone();
    element_settings(ui, &mut d, &cx, detail, head);
    (d != before).then_some((before, d))
}

/// 要素 id（経路の k 番目）の欄のうち BS の分岐と口の先の並び（文書 t に描く）と、群の役割・移動（Full だけ）。
/// 変えたら編集
pub(super) fn elem_extras(
    ui: &mut Ui,
    combo: &Combo,
    t: Option<&lensbench_project::Project>,
    id: &str,
    k: usize,
    detail: Detail,
) -> Option<FigAct> {
    let step = combo.chain().get(k).cloned()?;
    let weak = theme::weak_text(ui.visuals());
    let p = combo.get(&step.loc)?;
    let locked = p.locked();
    let mut edit = None;
    if let (ElemKind::Splitter, Some(t)) = (p.kind(), t) {
        edit = ui
            .add_enabled_ui(!locked, |ui| bs_ports(ui, t, id, weak))
            .inner
            .map(FigAct::Port);
    }
    // 要素の群の役割・移動（レイアウトのパネルの「群」と同じ）
    let g = combo.group_path(&step.loc);
    if detail == Detail::Full && !g.is_empty() {
        if let Some(e) = ui
            .horizontal_wrapped(|ui| groups_ui(ui, combo, weak, Some(&g)))
            .inner
        {
            edit = Some(FigAct::Bar(e));
        }
    }
    edit
}

/// 選んだ寸法（入力欄とスライダー）・要素の設定。面の表で見る要素を返す
pub(super) fn editor(
    ui: &mut Ui,
    combo: &Combo,
    views: &ViewCache,
    view: &mut View,
    doc: Option<(&lensbench_project::Project, &crate::gui_view::GuiView)>,
    changed: &mut Option<ElemChange>,
) -> Option<usize> {
    let weak = theme::weak_text(ui.visuals());
    ui.add_space(4.0);
    let dv = views.get(combo);
    let n = dv.len();
    if let Some(g) = view.dim {
        if g != STOP_GAP && g >= n {
            view.dim = None;
            return None;
        }
        let name = if g == STOP_GAP {
            tr("Stop → first element").to_string()
        } else if g + 1 == n {
            trf("{} → image", &[&dv.label(g)])
        } else {
            trf("{} → {}", &[&dv.label(g), &dv.label(g + 1)])
        };
        let Some(v0) = gap_get(combo, g) else {
            view.dim = None;
            return None;
        };
        if let Some(sv) = SolvedGap::find(&view.solved, g) {
            // ソルブで決まる寸法: 系の今の値と、変え方を出す（欄・スライダーは出さない）
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Gap")).color(weak));
                ui.label(RichText::new(name).strong());
                ui.label(format!("{} mm", fmt_num((sv.value * 1e4).round() / 1e4)));
            });
            ui.label(RichText::new(sv.reason()).small().color(weak));
            return None;
        }
        let mut x = v0;
        let v = &mut x;
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Gap")).color(weak));
            let lbl = ui.label(RichText::new(name).strong());
            ui.add(
                crate::widgets::Num::new(v)
                    .range(0.0..=1e5)
                    .suffix(" mm")
                    .max_decimals(4),
            )
            .labelled_by(lbl.id);
            let top = (*v * 2.0).max(10.0);
            ui.add(egui::Slider::new(v, 0.0..=top).show_value(false));
        });
        // 欄で変えたときだけ（図・キーが同じフレームに積んだ寸法の編集を、欄の前の値で打ち消さない）
        if x != v0 {
            view.gap_to(combo, g, x);
        }
        ui.label(
            RichText::new(tr("← → also move it (Shift: 1 mm, Ctrl: 0.01 mm, PageUp/PageDown ×10), or type or drag its number"))
                .small()
                .color(weak),
        );
        return None;
    }
    if view.lead {
        if !combo.lead_stop() {
            view.lead = false;
        } else {
            lead_stop_settings(ui, combo, view);
            return None;
        }
    }
    let Some(k) = view.sel.filter(|&k| k < n) else {
        let t = if view.low {
            tr("Click an element to select it, drag sideways to move it along the axis (Shift: decenter vertically). The figure is low: point at a dimension line to show its value, then click the value (or select it and press Enter) to type a new value. Keys: [ ] select, ← → move, ↑ ↓ decenter, Shift+↑ ↓ tilt, R reverse, F flip the BS reflection, Delete remove, Ctrl+L lock.")
        } else {
            tr("Click an element to select it, drag sideways to move it along the axis (Shift: decenter vertically). Click a dimension's value (or select it and press Enter) to type a new value; click the line to just select it. Keys: [ ] select, ← → move, ↑ ↓ decenter, Shift+↑ ↓ tilt, R reverse, F flip the BS reflection, Delete remove, Ctrl+L lock.")
        };
        ui.label(RichText::new(t).small().color(weak));
        return None;
    };
    let where_ = combo
        .chain()
        .get(k)
        .map(|s| combo.where_label(&s.loc))
        .unwrap_or_default();
    let can_prev = combo.can_swap(k, -1);
    let can_next = combo.can_swap(k, 1);
    let mut remove = false;
    let mut swap: Option<i32> = None;
    let mut open = None;
    let mut save = false;
    let id = dv.ids().get(k).cloned().unwrap_or_default();
    let last = k + 1 == n;
    *changed = elem_doc_ui(ui, doc, &id, k, last, Detail::Compact, |ui, _| {
        if !where_.is_empty() {
            ui.label(RichText::new(trf("(beyond {})", &[&where_])).color(weak))
                .on_hover_text(tr("An element in the row beyond a BS port"));
        }
        if ui
            .button(tr("Lens Data"))
            .on_hover_text(tr(
                "View and edit this element's surfaces in the Lens Data table (or double-click the element in the figure)",
            ))
            .clicked()
        {
            open = Some(k);
        }
        if ui
            .button(tr("📚 Save to catalog"))
            .on_hover_text(tr(
                "Save this element (or a range) as an item of a user catalog",
            ))
            .clicked()
        {
            save = true;
        }
        if ui
            .add_enabled(can_prev, egui::Button::new("◀"))
            .on_hover_text(tr("Earlier"))
            .clicked()
        {
            swap = Some(-1);
        }
        if ui
            .add_enabled(can_next, egui::Button::new("▶"))
            .on_hover_text(tr("Later"))
            .clicked()
        {
            swap = Some(1);
        }
        if ui.button("✖").on_hover_text(tr("Remove")).clicked() {
            remove = true;
        }
    });
    if let Some(a) = elem_extras(ui, combo, doc.map(|d| d.0), &id, k, Detail::Compact) {
        view.edits.push(a);
    }
    if save {
        view.save = Some(k);
    }
    if remove {
        view.push(FigEdit::Remove(k));
        view.set_sel(None);
    } else if let Some(dir) = swap {
        // 入れ替えた要素は呼ぶ側が当てた後に選び直す（`Core::apply_fig`）
        view.push(FigEdit::Swap { k, dir });
    }
    open
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 自作の玉は、理想レンズの面など反転できない面があれば反転を出さない（反転したものは戻せる）。
    /// Zernike・Binary 2 は反転できる
    #[test]
    fn lens_with_special_faces_reverses_only_when_it_can() {
        let mut p = Pick::new(ElemKind::Lens);
        let mut rows = vec![
            SurfRow {
                radius: 50.0,
                t: 4.0,
                glass: "N-BK7".into(),
                ..Default::default()
            },
            SurfRow {
                radius: -50.0,
                ..Default::default()
            },
        ];
        p.set_lens_rows(&rows);
        assert!(p.can_reverse());
        // 欄の無い形・働きは面の more に（Zernike の形）
        let special = |more: Value| -> serde_json::Map<String, Value> {
            more.as_object().cloned().unwrap_or_default()
        };
        rows[1].more = special(json!({ "shape": "zernike_standard", "zernike": { "norm": 10.0 } }));
        p.set_lens_rows(&rows);
        assert!(p.can_reverse());
        rows[1].more = special(json!({ "action": { "paraxial": { "f": 50.0 } } }));
        p.set_lens_rows(&rows);
        // 読める面で、理想レンズの面だから反転しない
        assert!(serde_json::from_value::<lensbench_project::SurfSpec>(rows[1].json()).is_ok());
        assert!(!p.can_reverse());
        p.set_reversed(true);
        assert!(p.can_reverse());
        p.set_reversed(false);
        rows[1].more = special(json!({
            "asph": [0.0], "action": { "binary2": { "phase": { "order": 1.0, "norm": 10.0, "coef": [-20.0] } } },
        }));
        p.set_lens_rows(&rows);
        assert!(p.can_reverse());
    }
}
