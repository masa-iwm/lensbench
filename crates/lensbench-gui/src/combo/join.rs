//! 合流（`join`）の欄と、BS を大域の座標に置く（`at`）欄。合流は組合せでは [`ElemKind::Raw`] の要素のまま持ち
//! （[`Block::is_join`]）、入る BS と口をここで選ぶ。BS の `at` は BS の要素の [`Block::block`] に持つ

use egui::{Color32, RichText, Ui};
use lensbench_docedit::elem::prelude::*;

use super::{num, Block, ElemKind};
use lensbench_docedit::elem::join::{at_values, clear_at, set_at, PORTS};
use lensbench_gui_base::i18n::tr;

/// 合流の欄: 入る BS と口（要素の下書き p に。ids は文書の BS の id、k は経路の番号）
pub(super) fn join_fields(ui: &mut Ui, p: &mut Block, ids: &[String], k: usize, weak: Color32) {
    if !p.is_join() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        let lbl = ui.label(RichText::new(tr("Join BS")).color(weak));
        let (now, now_port) = p.join_target().unwrap_or_default();
        let mut sel = now.clone();
        egui::ComboBox::from_id_salt(("join_bs", k))
            .selected_text(if sel.is_empty() { "—".to_string() } else { sel.clone() })
            .show_ui(ui, |ui| {
                for id in ids {
                    ui.selectable_value(&mut sel, id.clone(), id);
                }
            })
            .response
            .labelled_by(lbl.id)
            .on_hover_text(tr(
                "The beam splitter this arm enters (placed on another arm, or the same BS for a ring)",
            ));
        if sel != now {
            p.set_join(&sel, &now_port);
        }
        let lbl = ui.label(RichText::new(tr("Port")).color(weak));
        let (bs, now) = p.join_target().unwrap_or_default();
        let mut port = now.clone();
        egui::ComboBox::from_id_salt(("join_port", k))
            .selected_text(port.to_uppercase())
            .show_ui(ui, |ui| {
                for q in PORTS {
                    ui.selectable_value(&mut port, q.to_string(), q.to_uppercase());
                }
            })
            .response
            .labelled_by(lbl.id)
            .on_hover_text(tr("Port of the BS the beam enters (it must head into the port)"));
        if port != now {
            p.set_join(&bs, &port);
        }
    });
}

/// 分岐の口の並びの最後に足せる要素の「＋」のメニュー。選んだ要素（合流は並びの最後に 1 つだけで、並びが合流か分岐した
/// BS で終わる ends なら選べない）
pub(super) fn add_menu(ui: &mut Ui, ends: bool, bs_ids: &[String]) -> Option<Block> {
    for kind in [
        ElemKind::Lens,
        ElemKind::Plate,
        ElemKind::Mirror,
        ElemKind::Stop,
        ElemKind::Aperture,
        ElemKind::Splitter,
        ElemKind::Prism,
    ] {
        if ui.button(kind.label()).clicked() {
            let mut e = Block::new(kind);
            if kind == ElemKind::Mirror {
                // 腕の端の鏡: 光軸に垂直で往路を戻る
                e.set_mirror_tilt([0.0; 2]);
                e.set_mirror(lensbench_docedit::elem::MirrorData {
                    back: true,
                    ..e.mirror()
                });
            }
            ui.close();
            return Some(e);
        }
    }
    if ui
        .add_enabled(
            !ends && !bs_ids.is_empty(),
            egui::Button::new(tr("Join a BS")),
        )
        .on_hover_text(tr(
            "End this arm by entering a port of a beam splitter (Mach-Zehnder, Sagnac or ring)",
        ))
        .clicked()
    {
        ui.close();
        return Some(Block::join(&bs_ids[0], "d"));
    }
    None
}

/// BS・玉・鏡を大域に置く欄（要素 id の下書き p に）。入れると、今の置き方（[`lensbench_project::splitter_frames`]・
/// [`lensbench_project::block_frames`]、文書を展開して求める）から始めるよう App に頼む（[`take_at_request`]）
pub(super) fn at_fields(ui: &mut Ui, p: &mut Block, id: &str, weak: Color32) {
    let now = at_values(p);
    let bs = matches!(p, Block::Splitter { .. });
    let mut on = now.is_some();
    ui.horizontal_wrapped(|ui| {
        if ui
            .checkbox(&mut on, tr("Place in global coordinates"))
            .on_hover_text(if bs {
                tr("Fix the BS in the global coordinates (port A axis), so it stays when the elements before it move. Starts from the current place. Turning it off goes back to the place along the path with no decenter or tilt (Undo returns to where it was)")
            } else {
                tr("Fix the element in the global coordinates (its first surface; the axis of the beam coming in is z), so it stays when the elements before it move. The elements after it follow its axis (for a mirror, the reflected axis). Starts from the current place. Turning it off goes back to the place along the path with no decenter, tilt or fold (Undo returns to where it was)")
            })
            .changed()
        {
            if on {
                request_at(ui.ctx(), id.to_string());
            } else {
                clear_at(p);
            }
        }
        let Some(mut v) = now.filter(|_| on) else {
            return;
        };
        let names = [
            tr("Origin x"),
            tr("Origin y"),
            tr("Origin z"),
            tr("Tilt x"),
            tr("Tilt y"),
            tr("Tilt z"),
        ];
        for (i, n) in names.iter().enumerate() {
            num(ui, n, &mut v[i], if i < 3 { " mm" } else { "°" });
        }
        if Some(v) != now {
            set_at(p, v);
        }
        if bs {
            ui.label(RichText::new(tr("(port A axis)")).small().color(weak));
        }
    });
}

fn request_id() -> egui::Id {
    egui::Id::unique("lensbench-bs-at-request")
}

fn request_at(ctx: &egui::Context, id: String) {
    ctx.data_mut(|d| d.insert_temp(request_id(), Some(id)));
}

/// 「大域の座標に置く」を入れた BS の id（1 回だけ返す）
pub(crate) fn take_at_request(ctx: &egui::Context) -> Option<String> {
    ctx.data_mut(|d| d.remove_temp::<Option<String>>(request_id()))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 足した合流の要素は、ファイルの合流のブロックと同じに書く（見本 P20 の反射の腕の合流）
    #[test]
    fn added_join_writes_the_join_block() {
        let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let v: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(root.join("examples/projects/P20_mach_zehnder.json")).unwrap(),
        )
        .unwrap();
        let arm = v["blocks"][2]["ports"]["c"].as_array().unwrap();
        let file = arm.last().expect("the join ends the reflected arm");
        let j = lensbench_docedit::doc_from::block_of(file).unwrap();
        assert!(j.is_join() && j.label() == "Join BS2 port D");
        assert_eq!(Block::join("BS2", "d").block(""), *file);
    }
}
