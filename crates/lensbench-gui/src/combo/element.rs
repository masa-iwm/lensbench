//! 要素の設定欄（右の設定の、選んだ要素の欄）。欄は文書の下書き（[`ElemDoc`]）に描き、BS の分岐と口の先の並びと群の
//! 役割・移動は編集（`FigAct`）を積む。読むのは文書の正・見え方・行（[`Win`]）。置き方は偏心 x・y、傾き x・y・z を全部出す

use egui::{RichText, Ui};

use lensbench_gui_kit::widgets::fields;

use super::*;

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
    v: &lensbench_docedit::gui_view::GuiView,
    id: &str,
    k: usize,
    last: bool,
) -> Option<(ElemDoc, ElemCx)> {
    let st = v.state.clone();
    let mut d = ElemDoc::read(t, st.as_deref(), id)?;
    d.locked = v.is_locked(id);
    d.lock_place = v.place_locked(id);
    let cx = ElemCx {
        k,
        last,
        st,
        coats: crate::coat_defs::candidates(t.coatings.keys()),
        groups: lensbench_docedit::elem_doc::group_choices(t, id),
        splitters: lensbench_docedit::beam_doc::elem_types(t)
            .into_iter()
            .filter(|(_, ty)| ty == "splitter")
            .map(|(id, _)| id)
            .collect(),
    };
    Some((d, cx))
}

/// 要素の欄で変えた下書き（前, 後）
pub(crate) type ElemChange = (ElemDoc, ElemDoc);

/// 要素の設定欄を文書の下書き d に描く: ロックの行と、節「置き方」「状態ごとの値」「群」「面」「分岐」「機構部品」。
/// BS の分岐と口の先の並び・群の役割と移動は文書 w に描き、変えたら編集。mech は押した機構部品
fn element_settings(
    ui: &mut Ui,
    d: &mut ElemDoc,
    cx: &ElemCx,
    w: Win,
    mech: &mut Option<String>,
) -> Option<FigAct> {
    let k = cx.k;
    let mut edit = None;
    lock_ui(ui, d);
    fields::section(ui, "place", tr("Placement"), true, |ui| {
        placement(ui, d, cx)
    });
    let (kind, st) = (d.kind(), cx.st.as_deref());
    if kind.has_on() || kind == ElemKind::ZmxRange || d.es.own {
        fields::section(ui, "state", tr("Values per state"), true, |ui| {
            state_fields(ui, d, st, k);
        });
    }
    fields::section(ui, "group", tr("Group"), true, |ui| {
        group_field(ui, &mut d.group, &cx.groups);
        if let Some(e) = groups_ui(ui, w, w.rows.group_path(k)) {
            edit = Some(FigAct::Bar(e));
        }
        if kind == ElemKind::ZmxRange {
            ui.add_enabled_ui(!d.locked, |ui| zgroups_ui(ui, &mut d.pick));
        }
    });
    let title = if kind == ElemKind::Raw {
        tr("Contents")
    } else {
        tr("Surfaces")
    };
    fields::section(ui, "surfaces", title, true, |ui| {
        contents(ui, d, cx);
    });
    if kind == ElemKind::Splitter {
        let e = fields::section(ui, "branches", tr("Branches"), true, |ui| {
            ui.add_enabled_ui(!d.locked, |ui| bs_ports(ui, w.p, &d.id))
                .inner
        });
        if let Some(e) = e.flatten() {
            edit = Some(FigAct::Port(e));
        }
    }
    // この要素に置く・この要素を保持する機構部品
    let mechs: Vec<&str> = (w.p.mechanics.iter())
        .filter(|m| !d.id.is_empty() && (m.at() == d.id || m.holds.contains(&d.id)))
        .map(|m| m.name.as_str())
        .collect();
    if !mechs.is_empty() {
        fields::section(ui, "mechanics", tr("Mechanical parts"), true, |ui| {
            ui.horizontal_wrapped(|ui| {
                for m in mechs {
                    if ui
                        .button(m)
                        .on_hover_text(tr("Show its properties"))
                        .clicked()
                    {
                        *mech = Some(m.to_string());
                    }
                }
            });
        });
    }
    edit
}

/// ロックと、レンズデータの表で変えた値の数・戻すボタン
fn lock_ui(ui: &mut Ui, d: &mut ElemDoc) {
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut d.locked, tr("Lock")).on_hover_text(tr(
            "A locked element keeps its contents (surfaces, glass, flip); position and the gap after can still change (toggle with Ctrl+L)",
        ));
        if d.locked {
            ui.checkbox(&mut d.lock_place, tr("Position too")).on_hover_text(tr(
                "Also lock the position (drag, keys, decenter, tilt) and the gap after",
            ));
        }
    });
    let p = &mut d.pick;
    let n = p.edits().len() + p.ops().len();
    // 上書きの中身はレンズデータの表のセルの印で見る
    if n > 0 {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(trf("Changed in Lens Data: {}", &[&n]))
                    .color(ui.visuals().warn_fg_color),
            );
            if ui
                .add_enabled(!d.locked, egui::Button::new(tr("Revert")))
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
        });
    }
}

/// 「置き方」: 反転・大域の座標・鏡の傾き（中身のロックで止める）と、取り付けのずれ・後ろの間隔とその媒質（「位置も」の
/// ロックで止める）
fn placement(ui: &mut Ui, d: &mut ElemDoc, cx: &ElemCx) {
    let kind = d.kind();
    let p = &mut d.pick;
    let es = &mut d.es;
    ui.add_enabled_ui(!d.locked, |ui| {
        if kind != ElemKind::Raw && p.can_reverse() {
            let mut rev = p.reversed();
            if fields::check(ui, &mut rev, tr("Reverse")).changed() {
                p.set_reversed(rev);
            }
        }
        if kind == ElemKind::Mirror {
            place_ui(ui, es, &[], &[0, 1], "");
        }
        // BS・玉・鏡の大域の置き方
        if lensbench_docedit::elem::join::can_place_at(p) && !d.id.is_empty() {
            join::at_fields(ui, p, &d.id);
        }
    });
    let (air, medium) = (&mut d.air, &mut d.medium);
    ui.add_enabled_ui(!(d.locked && d.lock_place), |ui| {
        if place_fields(kind) {
            let hint = tr(
                "Mounting error: decenter and tilt move only this element; the optical axis of the following elements stays where it was",
            );
            place_ui(ui, es, &[0, 1], &[0, 1, 2], hint);
        }
        if d.air_gap {
            let label = if cx.last {
                tr("To image")
            } else {
                tr("Gap after")
            };
            if let Some(sv) = super::solved_gap::current(ui.ctx(), cx.k) {
                // ソルブ・ピックアップで決まる間隔は今の値だけ（図の寸法と同じ）
                super::solved_gap::show(&sv, ui, label);
            } else {
                let mark = |ui: &mut Ui| mark::elem(ui, Item::Air);
                fields::row_marked(ui, label, "", mark, |ui, lbl| {
                    super::value_num(ui, lbl, air, " mm", f64::NEG_INFINITY);
                });
            }
            // 間隔を満たす媒質（液浸）。鏡の後には書けないので、鏡では書いてあるときだけ出す（外せるように）
            if kind != ElemKind::Mirror || !medium.is_empty() {
                let hint = tr(
                    "Medium filling this gap (glass name or refractive index, e.g. for immersion); empty is air",
                );
                fields::row_marked(ui, tr("Medium"), hint, |_| (), |ui, _| {
                    crate::glass_edit::glass_edit(ui, medium, 60.0, tr("Air"), true)
                        .on_hover_text(hint);
                });
            }
        }
    });
}

/// 「面」の節: 種類ごとの欄・面の並び・BS の残りの欄・合流の先（中身のロックで止める）
fn contents(ui: &mut Ui, d: &mut ElemDoc, cx: &ElemCx) {
    let kind = d.kind();
    let p = &mut d.pick;
    let mut remap = None;
    ui.add_enabled_ui(!d.locked, |ui| {
        kind_fields(ui, p, kind, cx.k, &cx.coats);
        if kind == ElemKind::Surfaces {
            remap = surf_table(ui, p, cx.k, theme::weak_text(ui.visuals()));
        }
        if kind == ElemKind::Splitter {
            bs_fields(ui, p, &cx.coats);
        } else if p.is_join() {
            join::join_fields(ui, p, &cx.splitters, cx.k);
        }
    });
    if remap.is_some() {
        d.remap = remap;
    }
}

/// 要素 id（経路の k 番目）の欄を文書の下書きに描き、変えたら（前, 後）の下書きを changed に、文書の編集を edits に。
/// 下書きにできない要素は断り書き
fn elem_doc_ui(ui: &mut Ui, w: Win, k: usize, view: &mut View, changed: &mut Option<ElemChange>) {
    let n = w.rows.len();
    let id = w.rows.ids().get(k).cloned().unwrap_or_default();
    let Some((mut d, cx)) = draft_of(w.p, w.v, &id, k, k + 1 == n) else {
        ui.weak(tr("This element can't be edited here"));
        return;
    };
    let before = d.clone();
    let edit = element_settings(ui, &mut d, &cx, w, &mut view.mech);
    view.edits.extend(edit);
    *changed = (d != before).then_some((before, d));
}

/// 選んだ寸法（入力欄とスライダー）・先頭の絞り・要素の設定
pub(super) fn editor(ui: &mut Ui, w: Win, view: &mut View, changed: &mut Option<ElemChange>) {
    let weak = theme::weak_text(ui.visuals());
    ui.add_space(4.0);
    let dv = w.rows;
    let n = dv.len();
    if let Some(g) = view.dim {
        if g != STOP_GAP && g >= n {
            view.dim = None;
            return;
        }
        let Some(v0) = w.gap(g) else {
            view.dim = None;
            return;
        };
        if let Some(sv) = SolvedGap::find(&view.solved, g) {
            // ソルブで決まる寸法: 系の今の値と、変え方を出す（欄・スライダーは出さない）
            super::solved_gap::show(sv, ui, tr("Gap"));
            ui.label(RichText::new(sv.reason()).small().color(weak));
            return;
        }
        let mut x = v0;
        let v = &mut x;
        let mark = |ui: &mut Ui| {
            if g != STOP_GAP {
                mark::elem(ui, Item::Air);
            }
        };
        fields::row_marked(ui, tr("Gap"), "", mark, |ui, name| {
            ui.add(
                lensbench_gui_kit::widgets::Num::new(v)
                    .range(0.0..=1e5)
                    .suffix(" mm")
                    .max_decimals(4),
            )
            .labelled_by(name)
            .on_hover_text(tr("← → also move it (Shift: 1 mm, Ctrl: 0.01 mm, PageUp/PageDown ×10), or type or drag its number"));
            let top = (*v * 2.0).max(10.0);
            ui.add(egui::Slider::new(v, 0.0..=top).show_value(false));
            // 最後の間隔（像面まで）: 近軸の焦点に合わせる
            if g != STOP_GAP && g + 1 == n {
                view.focus |= ui
                    .button(tr("Image at paraxial focus"))
                    .on_hover_text(tr(
                        "Set the last air gap to where a thin on-axis ray crosses the axis",
                    ))
                    .clicked();
            }
        });
        // 欄で変えたときだけ（図・キーが同じフレームに積んだ寸法の編集を、欄の前の値で打ち消さない）
        if x != v0 {
            view.gap_to(w, g, x);
        }
        return;
    }
    if view.lead {
        if !dv.lead_stop {
            view.lead = false;
        } else {
            lead_stop_settings(ui, w, view);
            return;
        }
    }
    let Some(k) = view.sel.filter(|&k| k < n) else {
        ui.label(RichText::new(pick_hint(view.low)).small().color(weak));
        return;
    };
    elem_doc_ui(ui, w, k, view, changed);
}

/// 図での選び方と操作のキーの案内（low は図が低いとき: 寸法の値は線に当てると出る）
pub(crate) fn pick_hint(low: bool) -> &'static str {
    if low {
        tr("Click an element to select it, drag sideways to move it along the axis (Shift: decenter vertically). The figure is low: point at a dimension line to show its value, then click the value (or select it and press Enter) to type a new value. Keys: [ ] select, ← → move, ↑ ↓ decenter, Shift+↑ ↓ tilt, R reverse, F flip the BS reflection, Delete remove, Ctrl+L lock.")
    } else {
        tr("Click an element to select it, drag sideways to move it along the axis (Shift: decenter vertically). Click a dimension's value (or select it and press Enter) to type a new value; click the line to just select it. Keys: [ ] select, ← → move, ↑ ↓ decenter, Shift+↑ ↓ tilt, R reverse, F flip the BS reflection, Delete remove, Ctrl+L lock.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 自作の玉は、理想レンズの面など反転できない面があれば反転を出さない（反転したものは戻せる）。
    /// Zernike・Binary 2 は反転できる
    #[test]
    fn lens_with_special_faces_reverses_only_when_it_can() {
        let mut p = Block::new(ElemKind::Lens);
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
