//! 要素の設定欄（図の下の欄とレンズデータの下の欄の 1 つの作り）。図の下は置き方を偏心 y・傾き x
//! だけにした [`Detail::Compact`]、レンズデータの下は置き方を全部と群の欄を出す [`Detail::Full`]

use egui::{RichText, Ui};

use super::*;

/// 欄の詳しさ
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Detail {
    /// 図の下: 置き方は偏心 y・傾き x
    Compact,
    /// レンズデータの下: 置き方は偏心 x・y、傾き x・y・z と群の役割
    Full,
}

/// 経路の k 番目の要素の設定欄。head は見出しの行に足すもの（図の下のボタンなど）
pub(super) fn element_settings(
    ui: &mut Ui,
    combo: &mut Combo,
    k: usize,
    detail: Detail,
    head: impl FnOnce(&mut Ui, &mut Pick),
) {
    let chain = combo.chain();
    let last = k + 1 == chain.len();
    let Some(step) = chain.get(k).cloned() else {
        return;
    };
    let air_gap = matches!(step.after, Some(Gap::Air(_)));
    let st = combo.active_state().map(str::to_string);
    let st = st.as_deref();
    // 膜の欄で選べる、系の設定で定義した膜と登録した膜の一覧の名前
    let coats = crate::coat_defs::candidates(combo.sys.coatings.keys());
    // 群の欄の補完の候補（ほかの要素の群の道: 外の群だけのものも）。今の要素は除く（打っている途中の名前が候補に出ない）
    let groups = combo.group_choices(&step.loc);
    // 後の空気と媒質は組合せの値。欄で変えたら最後に書き戻す
    let air0 = combo.air_at(&step.loc, st);
    let mut air = air0;
    let medium0 = combo.air_medium_at(&step.loc);
    let mut medium = medium0.clone();
    // 状態で変わる値（ON/OFF・置き方・構成）も組合せの値。欄で変えたら最後に書き戻す
    let es0 = ElemState::read(combo, &step.loc, st);
    let mut es = es0.clone();
    let group0 = combo.group_path(&step.loc);
    let mut group = group0.clone();
    let Some(p) = combo.get_mut(&step.loc) else {
        return;
    };
    let weak = theme::weak_text(ui.visuals());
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
            kind_fields(ui, p, &mut es, st, k, weak, &coats);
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
    });
    ui.add_enabled_ui(!p.fixed(), |ui| {
        ui.horizontal_wrapped(|ui| {
            if place_fields(p.kind()) {
                match detail {
                    Detail::Full => place_ui(ui, &mut es, &[0, 1], &[0, 1, 2]),
                    Detail::Compact => place_ui(ui, &mut es, &[1], &[0]),
                }
            }
            if air_gap {
                let label = if last {
                    tr("To image")
                } else {
                    tr("Air after")
                };
                if let Some(sv) = super::SolvedGap::current(ui.ctx(), k) {
                    // ソルブ・ピックアップで決まる間隔は今の値だけ（図の寸法と同じ）
                    sv.show(ui, label);
                } else {
                    num(ui, label, &mut air, " mm");
                }
                // 間隔を満たす媒質（液浸）。鏡の後には書けないので、鏡では書いてあるときだけ出す（外せるように）
                if p.kind() != ElemKind::Mirror || !medium.is_empty() {
                    crate::widgets::name_edit::glass_edit(ui, &mut medium, 60.0, tr("Air"), true).on_hover_text(tr(
                        "Medium filling this gap (glass name or refractive index, e.g. for immersion); empty is air",
                    ));
                }
            }
        });
    });
    // 構成への入れる・外すは「位置も」のロックでも変えられる（動かすのではないので）
    ui.horizontal_wrapped(|ui| onoff_ui(ui, p, &mut es, st, k, weak, &groups, &mut group));
    if es != es0 {
        es.write(&es0, combo, &step.loc, st);
    }
    if group != group0 {
        combo.set_group_path(&step.loc, group);
    }
    if air != air0 {
        if let Some(mut v) = combo.air_at_mut(&step.loc, st) {
            *v = air;
        }
    }
    if medium != medium0 {
        combo.set_air_medium_at(&step.loc, &medium);
    }
    // 面の並びの行を変えたら、ほかの要素の操作が指すこの要素の面・座標ブレークの番号も合わせる
    if let Some(m) = remap {
        let id = combo
            .ids_all()
            .into_iter()
            .find(|(l, _)| *l == step.loc)
            .map(|(_, id)| id);
        if let Some(id) = id {
            combo.shift_row_refs(&id, &m);
        }
    }
    let Some(p) = combo.get_mut(&step.loc) else {
        return;
    };
    if p.kind() == ElemKind::Splitter {
        ui.add_enabled_ui(!locked, |ui| {
            super::join::at_fields(ui, combo, &step.loc, weak);
            bs_fields(ui, combo, &step.loc, weak)
        });
    } else if p.is_join() {
        ui.add_enabled_ui(!locked, |ui| {
            super::join::join_fields(ui, combo, &step.loc, weak)
        });
    }
    // 要素の群の役割・移動（レイアウトのパネルの「群」と同じ）
    let g = combo.group_path(&step.loc);
    if detail == Detail::Full && !g.is_empty() {
        ui.horizontal_wrapped(|ui| groups_ui(ui, combo, weak, Some(&g)));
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
