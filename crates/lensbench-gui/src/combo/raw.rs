//! 組合せの欄で書けないブロックをそのまま持つ要素の欄（値は lensbench-combo の raw）

use egui::{RichText, Ui};
use serde_json::Value;

use super::Pick;
use crate::i18n::tr;

/// ブロックを持つ要素の、ブロックの数の項目 key の欄（変えたときだけ書く）
pub(super) fn block_num(ui: &mut Ui, label: &str, p: &mut Pick, key: &str, unit: &str, min: f64) {
    let mut v = p.num(key);
    super::num_in(ui, label, &mut v, unit, min);
    if v != p.num(key) {
        p.set_num(key, v);
    }
}

/// そのまま持つブロックの欄: JSON を書き換える（読めない JSON は当てずに印を出す）
pub(super) fn raw_fields(ui: &mut Ui, p: &mut Pick, k: usize) {
    let id = ui.scope_id().with(("raw", k));
    let now = serde_json::to_string_pretty(&p.extra).unwrap_or_default();
    let mut text: String = ui
        .data_mut(|d| d.get_temp(id))
        .unwrap_or_else(|| now.clone());
    let block = |t: &str| {
        serde_json::from_str::<Value>(t)
            .ok()
            .filter(|v| v.get("type").is_some_and(Value::is_string))
            .filter(|v| !crate::combo_from::is_branched_bs(v))
            .map(|mut v| {
                v.as_object_mut().map(|o| o.remove("id"));
                v
            })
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
                Some(v) if r.changed() => p.extra = v,
                // 外で変わった（元に戻すなど）: 書き直す
                Some(v) if !r.has_focus() && v != p.extra => text = now.clone(),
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
        let b = json!({ "type": "lens", "id": "X", "stop": true, "source": { "surfaces": [] } });
        let p = Pick::raw(&b);
        assert!(p.extra.get("id").is_none());
        assert_eq!(p.raw_block("Y")["id"], "Y");
        assert_eq!(p.raw_block("Y")["source"], b["source"]);
        assert!(p.is_stop());
        assert!(!Pick::raw(&json!({ "type": "zmx", "path": "a.zmx", "stop": false })).is_stop());
        assert!(Pick::raw(&json!({ "type": "zmx", "path": "a.zmx" })).is_stop());
        assert_eq!(p.label(), "Block (lens)");
    }

    /// 窓の JSON を書き換えると要素に入る。読めない JSON は入れない。外で変わったら欄を書き直す
    #[test]
    fn raw_window_edits() {
        let ctx = egui::Context::default();
        let mut p = Pick::raw(&json!({ "type": "stop", "semi": 1.0 }));
        let mut base = egui::Id::NULL;
        let mut t = 0.0;
        let mut frame = |p: &mut Pick, events: Vec<egui::Event>, base: &mut egui::Id| {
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
        assert_eq!(p.extra, json!({ "type": "stop", "semi": 2.5 }));
        // 読めない JSON・分岐のある BS は入れない
        frame(&mut p, typed(r#"{"semi": 3}"#), &mut base);
        assert_eq!(p.extra["semi"], 2.5);
        frame(&mut p, typed(r#"{"type": "splitter", "t": []}"#), &mut base);
        assert_eq!(p.extra["type"], "stop");
        // 外で変わった（元に戻す）: 欄を離れていれば書き直す
        frame(&mut p, typed(r#"{"type": "stop", "semi": 2.5}"#), &mut base);
        ctx.memory_mut(|m| m.surrender_focus(text_id));
        p.extra = json!({ "type": "stop", "semi": 1.0 });
        frame(&mut p, vec![], &mut base);
        let text: String = ctx.data_mut(|d| d.get_temp(base).unwrap());
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), p.extra);
    }
}
