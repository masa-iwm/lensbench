//! 解析の結果を表で見せる。図の無い解析（基点・処方のまとめなど）の普段の見せ方で、図のある解析の「表」もこれ。
//! 表の中身（分け方・名前と単位・丸め・並べ替え）は [`lensbench_gui_model::results`]、ここは描くだけ。元の JSON は
//! 「JSON」の見せ方で見る。

use egui::{RichText, Ui};
use lensbench_gui_base::i18n::tr;
use lensbench_gui_model::results::sheet::{next_sort, sort_mark, Sheet, Sheets, Sort};
use lensbench_gui_model::results::tables::Cell;
use serde_json::Value;

/// 表がほかにもあるときの、1 つの表の高さの上限
const PART_HEIGHT: f32 = 420.0;

/// 数を有効 6 桁くらいで（整数はそのまま）
pub(crate) use lensbench_core::text::fmt_num;

/// 解析 cmd の結果 v を表で見せる。key はパネルの番号と結果の世代（表は世代ごとに 1 度だけ作る）
pub(crate) fn show(ui: &mut Ui, (id, gen): (u64, u64), cmd: &str, v: &Value) {
    let ja = lensbench_core::i18n::is_ja();
    let made = crate::figures::memo(ui, id, ("result-tables", id, cmd, ja), gen, || {
        Sheets::new(cmd, v)
    });
    let all = &made.sheets;
    if all.is_empty() {
        ui.weak(tr("The result has no values"));
        return;
    }
    let room = ui.clip_rect().height();
    for (i, s) in all.iter().enumerate() {
        ui.push_id(("sheet", i), |ui| {
            // 1 つだけの表の名前は題の行の解析の名前と重なる
            if all.len() > 1 && !s.title.is_empty() {
                if i > 0 {
                    ui.add_space(6.0);
                }
                ui.strong(&s.title);
            }
            if s.pairs {
                pairs(ui, s);
            } else {
                let h = if all.len() == 1 { room } else { PART_HEIGHT };
                table(ui, s, h.max(120.0));
            }
        });
    }
    if let Some(t) = made.cut_note() {
        ui.weak(t);
    }
}

/// 項目と値の 2 列（値は選んで写せる）
fn pairs(ui: &mut Ui, s: &Sheet) {
    let weak = lensbench_gui_kit::theme::weak_text(ui.visuals());
    egui::Grid::new("pairs")
        .num_columns(2)
        .striped(true)
        .spacing([16.0, 3.0])
        .show(ui, |ui| {
            for (i, r) in s.rows.iter().enumerate() {
                ui.label(RichText::new(r[0].as_str()).color(weak))
                    .on_hover_text(r[2].as_str());
                ui.add(egui::Label::new(s.text(i, 1)).selectable(true));
                ui.end_row();
            }
        });
}

/// 行と列の表。見える行だけ描くので行の上限は無い。見出しのクリックで並べ替え、数は右寄せ
fn table(ui: &mut Ui, s: &Sheet, height: f32) {
    use egui_extras::Column;
    let id = ui.scope_id().with("table");
    let sort_id = id.with("sort");
    let mut sort: Sort = ui.data(|d| d.get_temp(sort_id)).unwrap_or(None);
    let order = s.order(sort);
    let row_h = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
    egui::ScrollArea::horizontal().id_salt(id).show(ui, |ui| {
        let mut t = lensbench_gui_kit::widgets::table(ui)
            .edge_margin(false)
            .id_salt(id)
            .striped(true)
            .resizable(true)
            .max_scroll_height((height - row_h).max(row_h * 3.0));
        for _ in &s.cols {
            t = t.column(Column::auto().at_least(30.0));
        }
        t.header(row_h, |mut h| {
            for (k, col) in s.cols.iter().enumerate() {
                h.col(|ui| {
                    if col.name.is_empty() {
                        return;
                    }
                    let head = format!("{}{}", col.name, sort_mark(sort, k));
                    if ui
                        .add(
                            egui::Label::new(RichText::new(head).strong())
                                .sense(egui::Sense::click()),
                        )
                        .on_hover_text(format!("{}\n{}", col.key, tr("Click to sort")))
                        .clicked()
                    {
                        sort = next_sort(sort, k);
                    }
                });
            }
        })
        .body(|body| {
            body.rows(row_h, order.len(), |mut row| {
                let r = order[row.index()];
                for (c, cell) in s.rows[r].iter().enumerate().take(s.cols.len()) {
                    row.col(|ui| {
                        let mut text = s.text(r, c);
                        // 空の字は「—」（面 0 のガラスなど）
                        if text.is_empty() {
                            text = "—".to_string();
                        }
                        if matches!(cell, Cell::Num(_)) {
                            let right = egui::Layout::right_to_left(egui::Align::Center);
                            ui.with_layout(right, |ui| ui.label(text));
                        } else {
                            ui.label(text);
                        }
                    });
                }
            });
        });
        lensbench_gui_kit::widgets::scroll_gap(ui);
    });
    if let Some(t) = s.cut_note() {
        ui.weak(t);
    }
    ui.data_mut(|d| d.insert_temp(sort_id, sort));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 品番の列（数・数に読める文字・ほかの文字の混ざった 120 行）を見出しで並べ替えても落ちない
    #[test]
    fn a_mixed_column_is_sorted() {
        use egui_kittest::kittest::Queryable;
        let _g = crate::serve_lock();
        crate::i18n::set(lensbench_gui_base::i18n::Lang::En);
        let parts = [
            "10", "1a", "9", "49-665", "8", "7b", "100", "2c", "3", "20x",
        ];
        let part = |i: usize| match i % 3 {
            0 => json!(i),
            _ => json!(format!("{}{}", parts[i * 7 % 10], "0".repeat(i % 2))),
        };
        let rows: Vec<Value> = (0..120)
            .map(|i| json!({"part": part(i), "count": 1}))
            .collect();
        let v = json!({"rows": rows});
        let mut h = egui_kittest::Harness::builder()
            // 試験の機械には ▲ を持つフォントが無いことがある
            .allow_missing_glyphs()
            .build_ui(move |ui| show(ui, (1, 1), "bom", &v));
        h.run_steps(2);
        h.get_by_label("Part").click();
        h.run_steps(3);
        h.get_by_label("Part ▲");
    }
}
