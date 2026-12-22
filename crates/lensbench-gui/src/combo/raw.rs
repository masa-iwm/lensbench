//! 組合せの欄で書けないブロックをそのまま持つ要素の欄（値は lensbench-docedit の raw）

use egui::{RichText, Ui};
use lensbench_docedit::elem::prelude::*;
use serde_json::Value;

use super::Block;
use lensbench_gui_base::i18n::tr;

/// 絞り・鏡の半径の欄（変えたときだけ書く）
pub(super) fn semi_field(ui: &mut Ui, label: &str, p: &mut Block) {
    let mut v = p.semi();
    super::num_in(ui, label, &mut v, " mm", 0.001);
    if v != p.semi() {
        p.set_semi(v);
    }
}

/// 開口・遮蔽の欄: 形・寸法・偏心をブロックの面の開口へ書く（変えたときだけ）
pub(super) fn ap_fields(ui: &mut Ui, p: &mut Block, k: usize) {
    use super::{num, num_in, ApShape};
    let (ap0, semi0, dec0) = (p.ap(), p.ap_semi(), p.ap_dec());
    let (mut ap, mut semi, mut dec) = (ap0, semi0, dec0);
    egui::ComboBox::from_id_salt(("ap_shape", k))
        .selected_text(ap.shape.label())
        .show_ui(ui, |ui| {
            for a in [
                ApShape::Circle,
                ApShape::Rect,
                ApShape::Ellipse,
                ApShape::Obscuration,
                ApShape::Spider,
            ] {
                ui.selectable_value(&mut ap.shape, a, a.label());
            }
        })
        .response
        .accessible_name(tr("Aperture shape"));
    match ap.shape {
        ApShape::Circle | ApShape::Obscuration => {
            num_in(ui, tr("Inner radius"), &mut ap.min, " mm", 0.0);
            num_in(ui, tr("Outer radius"), &mut semi, " mm", 0.001);
        }
        ApShape::Rect | ApShape::Ellipse => {
            num_in(ui, tr("Half width x"), &mut ap.half[0], " mm", 0.001);
            num_in(ui, tr("Half width y"), &mut ap.half[1], " mm", 0.001);
        }
        ApShape::Spider => {
            num_in(ui, tr("Arm width (full)"), &mut ap.spider_width, " mm", 0.0);
            let mut n = ap.spider_arms as f64;
            num(ui, tr("Number of arms"), &mut n, "");
            ap.spider_arms = n.round().clamp(1.0, 360.0) as u32;
            // 腕は無限に伸びる。図ではこの半径まで描く
            num_in(ui, tr("Drawn radius"), &mut semi, " mm", 0.001);
        }
    }
    num(ui, tr("Decenter x"), &mut dec[0], " mm");
    num(ui, tr("Decenter y"), &mut dec[1], " mm");
    // 形を変えたら、円・遮蔽・スパイダーの径は前の外の縁から
    if ap.shape != ap0.shape && semi <= 0.0 {
        semi = p.ap_extent().max(1.0);
    }
    if (ap, semi, dec) != (ap0, semi0, dec0) {
        p.set_ap(ap, semi, dec);
    }
}

/// そのまま持つブロックの欄: JSON を書き換える（読めない JSON は当てずに印を出す）
pub(super) fn raw_fields(ui: &mut Ui, p: &mut Block, k: usize) {
    let id = ui.scope_id().with(("raw", k));
    let now = serde_json::to_string_pretty(&p.block_json()).unwrap_or_default();
    let mut text: String = ui
        .data_mut(|d| d.get_temp(id))
        .unwrap_or_else(|| now.clone());
    let block = |t: &str| {
        serde_json::from_str::<Value>(t)
            .ok()
            .filter(|v| v.get("type").is_some_and(Value::is_string))
            .filter(|v| !crate::doc_from::is_branched_bs(v))
            .map(|mut v| {
                v.as_object_mut().map(|o| o.remove("id"));
                v
            })
            .and_then(|v| lensbench_docedit::elem::raw::read_block(&v).ok())
    };
    // 欄はパネルの下に隠れやすいので、JSON は別の窓で直す（要素の欄を 1 つにするまで）
    let open_id = id.with("open");
    let mut open: bool = ui.data_mut(|d| d.get_temp(open_id)).unwrap_or(false);
    // 狭い行でも押せるように、説明はボタンのホバーに
    if ui
        .button(tr("Edit JSON…"))
        .on_hover_text(tr(
            "Kept as written in the file (the combination has no fields for it)",
        ))
        .clicked()
    {
        open = true;
    }
    let mut keep = open;
    egui::Window::new(p.raw_label())
        .id(id.with("win"))
        .open(&mut keep)
        .default_size([420.0, 260.0])
        .resizable(true)
        .collapsible(false)
        .show(ui.ctx(), |ui| {
            let lbl = ui.label(RichText::new(tr("Edit the JSON of the block:")).weak());
            let r = egui::ScrollArea::vertical()
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut text)
                            .id(id.with("text"))
                            .code_editor()
                            .desired_rows(10)
                            .desired_width(f32::INFINITY),
                    )
                    .labelled_by(lbl.id)
                })
                .inner;
            match block(&text) {
                Some(b) if r.changed() => p.set_block(b),
                // 外で変わった（元に戻すなど）: 書き直す
                Some(b)
                    if !r.has_focus() && serde_json::to_value(&b).ok() != Some(p.block_json()) =>
                {
                    text = now.clone()
                }
                Some(_) => {}
                None => {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        tr("Not a block (JSON with \"type\", no branches)"),
                    );
                }
            }
        });
    // 窓を閉じている間は今の中身に合わせる
    if !keep {
        text = now;
    }
    ui.data_mut(|d| d.insert_temp(open_id, keep));
    ui.data_mut(|d| d.insert_temp(id, text));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn raw_keeps_the_block() {
        let b = json!({ "type": "lens", "id": "X", "stop": 0, "source": { "surfaces": [] } });
        let p = lensbench_docedit::elem::raw::read_block(&b).unwrap();
        assert!(p.block_json().get("id").is_none());
        assert_eq!(p.raw_block("Y")["id"], "Y");
        assert_eq!(p.raw_block("Y")["source"], b["source"]);
        assert!(p.raw_is_stop());
        assert_eq!(p.block_json()["stop"], 0);
        assert!(!lensbench_docedit::elem::raw::read_block(
            &json!({ "type": "import", "source": {"file": {"path": "a.zmx"}} })
        )
        .unwrap()
        .raw_is_stop());
        assert!(lensbench_docedit::elem::raw::read_block(
            &json!({ "type": "import", "source": {"file": {"path": "a.zmx"}}, "stop": 2 })
        )
        .unwrap()
        .raw_is_stop());
        assert_eq!(p.raw_label(), "Block (lens)");
    }

    /// 窓の JSON を書き換えると要素に入る。読めない JSON は入れない。外で変わったら欄を書き直す
    #[test]
    fn raw_window_edits() {
        let ctx = egui::Context::default();
        let mut p =
            lensbench_docedit::elem::raw::read_block(&json!({ "type": "stop", "semi": 1.0 }))
                .unwrap();
        let mut base = egui::Id::NULL;
        let mut t = 0.0;
        let mut frame = |p: &mut Block, events: Vec<egui::Event>, base: &mut egui::Id| {
            t += 1.0;
            let input = egui::RawInput {
                events,
                time: Some(t),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 900.0),
                )),
                ..Default::default()
            };
            let _ = ctx.run_ui(input, |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    *base = ui.scope_id().with(("raw", 0usize));
                    raw_fields(ui, p, 0)
                });
            });
        };
        frame(&mut p, vec![], &mut base);
        ctx.data_mut(|d| d.insert_temp(base.with("open"), true));
        frame(&mut p, vec![], &mut base);
        let text_id = base.with("text");
        ctx.memory_mut(|m| m.request_focus(text_id));
        frame(&mut p, vec![], &mut base);
        let select_all = egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        let typed = |s: &str| vec![select_all.clone(), egui::Event::Text(s.into())];
        frame(&mut p, typed(r#"{"type": "stop", "semi": 2.5}"#), &mut base);
        assert_eq!(p.block_json(), json!({ "type": "stop", "semi": 2.5 }));
        // 読めない JSON・分岐のある BS は入れない
        frame(&mut p, typed(r#"{"semi": 3}"#), &mut base);
        assert_eq!(p.block_json()["semi"], 2.5);
        frame(
            &mut p,
            typed(r#"{"type": "splitter", "ports": {"b": []}}"#),
            &mut base,
        );
        assert_eq!(p.block_json()["type"], "stop");
        // 外で変わった（元に戻す）: 欄を離れていれば書き直す
        frame(&mut p, typed(r#"{"type": "stop", "semi": 2.5}"#), &mut base);
        ctx.memory_mut(|m| m.surrender_focus(text_id));
        p.set_block(
            lensbench_docedit::elem::raw::read_block(&json!({ "type": "stop", "semi": 1.0 }))
                .unwrap(),
        );
        frame(&mut p, vec![], &mut base);
        let text: String = ctx.data_mut(|d| d.get_temp(base).unwrap());
        assert_eq!(
            serde_json::from_str::<Value>(&text).unwrap(),
            p.block_json()
        );
    }
}
