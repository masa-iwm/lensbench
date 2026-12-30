//! 要素の設定欄（右の設定の、選んだ要素の欄）。欄は文書の下書き（[`ElemDoc`]）に描き、BS の分岐と口の先の並びと群の
//! 役割・移動は編集（`FigAct`）を積む。読むのは文書の正・見え方・行（[`Win`]）。置き方は偏心 x・y、傾き x・y・z を全部出す

use egui::{RichText, Ui};

use lensbench_gui_kit::widgets::fields;
use lensbench_gui_model::elem_fields::Part;
use lensbench_gui_model::fields::Row;
use lensbench_gui_model::lens_data::MatPlace;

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

impl ElemCx {
    /// 要素 id の欄の並びの周り
    fn rows<'a>(&'a self, id: &'a str) -> RowCx<'a> {
        RowCx {
            k: self.k,
            id,
            coats: &self.coats,
        }
    }
}

/// 文書の正 t の経路の k 番目の要素（id）の下書きと欄の周り。見え方 v のロックを写しに置く
pub(crate) fn draft_of(
    t: &lensbench_project::Project,
    v: &lensbench_docedit::gui_view::GuiView,
    id: &str,
    k: usize,
    last: bool,
) -> Option<(ElemDoc, ElemCx)> {
    let d = ef::draft(t, v, id)?;
    let cx = ElemCx {
        k,
        last,
        st: v.state.clone(),
        coats: lensbench_gui_model::definitions::candidates(t.coatings.keys()),
        groups: lensbench_docedit::elem_doc::group_choices(t, id),
        splitters: ef::splitters(t),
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
        placement(ui, d, cx, w)
    });
    let kind = d.kind();
    if ef::has_state_rows(d) {
        fields::section(ui, "state", tr("Values per state"), true, |ui| {
            let id = d.id.clone();
            state_fields(ui, d, cx.st.as_deref(), &cx.rows(&id));
            if let Some(t) = ef::off_group_note(w.rows, k) {
                fields::note(ui, &t);
            }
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
    let title = ef::contents_title(kind);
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
    let mechs = ef::mechanics(w.p, &d.id);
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
            "A locked element keeps its contents (surfaces, glass); its position, direction (reverse) and the gap after can still change (toggle with Ctrl+L)",
        ));
        if d.locked {
            ui.checkbox(&mut d.lock_place, tr("Position too")).on_hover_text(tr(
                "Also lock the position and direction (drag, keys, reverse, global coordinates, decenter, tilt) and the gap after",
            ));
        }
    });
    let n = ef::table_edits(&d.pick);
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
                ef::drop_table_edits(&mut d.pick);
            }
        });
    }
}

/// 「置き方」: 反転・大域の座標・傾き・取り付けのずれと、後ろの間隔とその媒質（どれも「位置も」のロックだけが止める）
fn placement(ui: &mut Ui, d: &mut ElemDoc, cx: &ElemCx, w: Win) {
    let id = d.id.clone();
    let rc = cx.rows(&id);
    let offsets = |ui: &mut Ui, d: &mut ElemDoc, rows: Vec<Row<ElemDoc>>| {
        for r in rows {
            let place = |ui: &mut Ui| {
                if matches!(r.kind, Kind::Num(_)) {
                    mark::elem(ui, |id| Item::Place(id, r.i));
                }
            };
            rows_ui::draw(ui, d, &r, &rc, place);
        }
    };
    ui.add_enabled_ui(!Part::Place.held(d), |ui| {
        offsets(ui, d, ef::place_rows(d));
        if ef::can_place(d) {
            join::at_fields(ui, d, &rc);
        }
        offsets(ui, d, ef::mount_rows(d));
        if d.air_gap {
            let label = ef::air_name(cx.last);
            if let Some(sv) = super::solved_gap::current(ui.ctx(), cx.k) {
                // ソルブ・ピックアップで決まる間隔は今の値だけ（図の寸法と同じ）
                super::solved_gap::show(&sv, ui, label);
            } else {
                let mark = |ui: &mut Ui| mark::elem(ui, Item::Air);
                fields::row_marked(ui, label, "", mark, |ui, lbl| {
                    super::value_num(ui, lbl, &mut d.air, " mm", f64::NEG_INFINITY);
                });
                for t in ef::gap_lines(w.rows, cx.k) {
                    ui.label(RichText::new(t).small().weak());
                }
            }
        }
        if let Some(r) = ef::medium_row(d) {
            let look = crate::glass_edit::Look {
                place: MatPlace::Medium,
                name: &r.name,
                kind: &trf("{} type", &[&r.name]),
                hint: &r.hint,
                empty: tr("Air"),
            };
            crate::glass_edit::material(ui, &mut d.medium, &look, |_| (), &mut |_, _| ());
        }
    });
}

/// 「面」の節: 種類ごとの欄・面の並び・合流の先（中身のロックで止める）
fn contents(ui: &mut Ui, d: &mut ElemDoc, cx: &ElemCx) {
    let id = d.id.clone();
    let rc = cx.rows(&id);
    ui.add_enabled_ui(!d.locked, |ui| match d.kind() {
        ElemKind::Surfaces => surf_table(ui, d, &rc),
        ElemKind::Raw => {
            raw::raw_fields(ui, &mut d.pick, cx.k);
            join::join_fields(ui, &mut d.pick, &cx.splitters, cx.k);
        }
        _ => rows_ui::list(ui, d, &rc, ef::kind_rows),
    });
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
        if after_elem(g).is_some_and(|k| k >= n) {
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
        let [lo, hi] = lensbench_docedit::figure::gap_range(g);
        let v = &mut x;
        let mark = |ui: &mut Ui| {
            if g == OBJECT_GAP {
                mark::sys(ui, lensbench_gui_model::state_table::SysQ::ObjDist);
            } else if g != STOP_GAP {
                mark::elem(ui, Item::Air);
            }
        };
        fields::row_marked(ui, tr("Gap"), "", mark, |ui, name| {
            ui.add(
                lensbench_gui_kit::widgets::Num::new(v)
                    .step(lensbench_gui_model::fields::gap_step(g))
                    .range(lo..=hi)
                    .suffix(" mm")
                    .max_decimals(4),
            )
            .labelled_by(name)
            .on_hover_text(tr("← → also move it (Shift: 1 mm, Ctrl: 0.01 mm, PageUp/PageDown ×10), or type or drag its number"));
            let ends = if *v < 0.0 {
                (*v * 2.0).min(-10.0)..=0.0
            } else {
                0.0..=(*v * 2.0).max(10.0)
            };
            ui.add(egui::Slider::new(v, ends).show_value(false));
            // 最後の間隔（像面まで）: 近軸の焦点か、スポットが最小の位置に合わせる
            if after_elem(g).is_some_and(|k| k + 1 == n) {
                for how in [Refocus::Asked, Refocus::Spot] {
                    if ui.button(how.label()).on_hover_text(how.tip()).clicked() {
                        view.focus = Some(how);
                    }
                }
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
    use serde_json::{json, Value};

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
