//! 解析の結果を表で見せる。図の無い解析（基点・処方のまとめなど）の普段の見せ方で、図のある解析の「表」もこれ。
//! 表の分け方はコピー・CSV と同じ [`crate::export_table`]、名前と単位は [`crate::result_labels`]。元の JSON は
//! 「JSON」の見せ方で見る。

use egui::{RichText, Ui};
use lensbench_gui_base::i18n::{tr, trf};
use serde_json::Value;

use crate::export_table::{tables, Cell, Kind, Table, NOTES};
use crate::result_labels::Units;

/// 一度に出す表の数の上限（超えた分は数だけ示す）
const MAX_TABLES: usize = 40;
/// 表の列の数の上限（超えた分は数だけ示す。コピー・保存には全部入る）
const MAX_COLS: usize = 60;
/// 表がほかにもあるときの、1 つの表の高さの上限
const PART_HEIGHT: f32 = 420.0;

/// 数を有効 6 桁くらいで（整数はそのまま）
pub(crate) use lensbench_core::text::fmt_num;

/// 見せる表 1 つ
struct Sheet {
    title: String,
    /// 列の見出し・値の倍率・元の鍵
    cols: Vec<(String, f64, String)>,
    rows: Vec<Vec<Cell>>,
    /// 行ごとの倍率（行ごとに名前と単位が違う表。空なら列の倍率だけ）
    scale: Vec<f64>,
    /// 項目と値の 2 列（見出しを出さない）
    pairs: bool,
    /// 上限を超えて出さない列の数
    cut: usize,
}

/// 値の文字（数だった値だけを丸めて倍率を掛け、計算の丸めの残り（単位を持つ値の 1e-12 より小さいもの）は 0 に。
/// 数に読める文字（品番など）はそのまま）
fn shown(cell: &Cell, k: f64) -> String {
    match cell {
        Cell::Empty => "—".into(),
        Cell::Flag(true) => tr("yes").into(),
        Cell::Flag(false) => tr("no").into(),
        Cell::Text(t) if t.is_empty() => "—".into(),
        Cell::Text(t) => t.clone(),
        Cell::Num(t) => match t.parse::<f64>() {
            Ok(x) if k != 1.0 && x.abs() < 1e-12 => fmt_num(0.0),
            Ok(x) => fmt_num(x * k),
            Err(_) => t.clone(),
        },
    }
}

/// 並べ替えの順: 数（大きさの順）→ 文字（字の順）→ 空。種類を先に分けるので、混ざった列でも順序が矛盾しない
fn order((a, ka): (&Cell, f64), (b, kb): (&Cell, f64)) -> std::cmp::Ordering {
    let num = |c: &Cell, k: f64| match c {
        Cell::Num(t) => t.parse::<f64>().ok().map(|x| x * k),
        _ => None,
    };
    match (num(a, ka), num(b, kb)) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => (a.is_empty(), a.as_str()).cmp(&(b.is_empty(), b.as_str())),
    }
}

impl Sheet {
    fn new(t: Table, u: &Units) -> Sheet {
        let title = u.title(&t.name);
        match t.kind {
            Kind::Pairs | Kind::One => {
                let items: Vec<(String, Cell)> = match t.kind {
                    Kind::Pairs => (t.rows.into_iter())
                        .filter_map(|r| <[Cell; 2]>::try_from(r).ok())
                        .map(|[k, v]| (k.as_str().to_string(), v))
                        .collect(),
                    _ => t
                        .cols
                        .into_iter()
                        .zip(t.rows.into_iter().flatten())
                        .collect(),
                };
                // 単位は名前に添えて出す
                let (rows, scale) = (items.into_iter().filter(|x| x.0 != "unit"))
                    .map(|(key, v)| {
                        let (name, k) = u.column(&key);
                        (vec![Cell::Text(name), v, Cell::Text(key)], k)
                    })
                    .unzip();
                Sheet {
                    title,
                    cols: Vec::new(),
                    rows,
                    scale,
                    pairs: true,
                    cut: 0,
                }
            }
            Kind::Named => {
                let (rows, scale) = (t.rows.into_iter())
                    .map(|mut r| {
                        let (name, k) = u.column(r[0].as_str());
                        r[0] = Cell::Text(name);
                        (r, k)
                    })
                    .unzip();
                Sheet {
                    title,
                    rows,
                    scale,
                    cols: (t.cols.into_iter().enumerate())
                        .map(|(i, c)| match i {
                            0 => (String::new(), 1.0, c),
                            _ => (u.column(&c).0, 1.0, c),
                        })
                        .collect(),
                    pairs: false,
                    cut: 0,
                }
            }
            Kind::Rows | Kind::Grid => {
                // どの行でも空の列（書いていない価格・メモなど）は出さない
                let used: Vec<usize> = (0..t.cols.len())
                    .filter(|&c| t.cols[c] != "unit" && t.rows.iter().any(|r| !r[c].is_empty()))
                    .collect();
                let keep = &used[..used.len().min(MAX_COLS)];
                Sheet {
                    title,
                    cols: (keep.iter())
                        .map(|&c| {
                            let key = t.cols[c].clone();
                            let (name, k) = u.column(&key);
                            (name, k, key)
                        })
                        .collect(),
                    rows: (t.rows.into_iter())
                        .map(|mut r| keep.iter().map(|&c| std::mem::take(&mut r[c])).collect())
                        .collect(),
                    scale: Vec::new(),
                    pairs: false,
                    cut: used.len() - keep.len(),
                }
            }
        }
    }
}

impl Sheet {
    /// 行 r・列 c の倍率
    fn k(&self, r: usize, c: usize) -> f64 {
        self.scale
            .get(r)
            .or(self.cols.get(c).map(|x| &x.1))
            .copied()
            .unwrap_or(1.0)
    }

    /// 行 r・列 c の画面の文字
    fn text(&self, r: usize, c: usize) -> String {
        shown(&self.rows[r][c], self.k(r, c))
    }
}

/// 結果 v を見せる表に
fn sheets(cmd: &str, v: &Value) -> (Vec<Sheet>, usize) {
    let u = Units {
        cmd,
        unit: v["unit"].as_str(),
        with: v["compare"]["with"].as_str(),
    };
    let mut t = tables(v);
    // 注意の文は表の上に出る（[`notes`]）
    t.retain(|t| t.name != "compare" && !NOTES.contains(&t.name.as_str()));
    let n = t.len();
    t.truncate(MAX_TABLES);
    let s = t.into_iter().map(|t| Sheet::new(t, &u));
    (s.filter(|s| !s.rows.is_empty()).collect(), n)
}

/// 結果の注意（膜の注意は図・表の上に別に出るので除く）
fn notes(v: &Value) -> Vec<String> {
    NOTES
        .iter()
        .flat_map(|k| v[k].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .filter(|w| !w.starts_with("coating "))
        .map(lensbench_core::i18n::warning)
        .collect()
}

/// 解析 cmd の結果 v を表で見せる。key はパネルの番号と結果の世代（表は世代ごとに 1 度だけ作る）
pub(crate) fn show(ui: &mut Ui, (id, gen): (u64, u64), cmd: &str, v: &Value) {
    let ja = lensbench_core::i18n::is_ja();
    let made = crate::figures::memo(ui, ("result-tables", id, cmd, ja), gen, || {
        (sheets(cmd, v), notes(v))
    });
    let ((all, n), notes) = &*made;
    for w in notes {
        let c = ui.visuals().warn_fg_color;
        ui.label(RichText::new(w).small().color(c));
    }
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
    if *n > MAX_TABLES {
        ui.weak(trf(
            "The first {} of {} tables (Copy and Save have all)",
            &[&MAX_TABLES, n],
        ));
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
    use egui_extras::{Column, TableBuilder};
    let id = ui.scope_id().with("table");
    // 並べ替え（列の番号、逆順）
    let sort_id = id.with("sort");
    let mut sort: Option<(usize, bool)> = ui.data(|d| d.get_temp(sort_id)).unwrap_or(None);
    let mut order: Vec<usize> = (0..s.rows.len()).collect();
    if let Some((c, desc)) = sort.filter(|x| x.0 < s.cols.len()) {
        order.sort_by(|&a, &b| {
            let at = |r: usize| (&s.rows[r][c], s.k(r, c));
            let o = self::order(at(a), at(b));
            if desc {
                o.reverse()
            } else {
                o
            }
        });
    }
    let row_h = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
    egui::ScrollArea::horizontal().id_salt(id).show(ui, |ui| {
        let mut t = TableBuilder::new(ui)
            .edge_margin(false)
            .id_salt(id)
            .striped(true)
            .resizable(true)
            .max_scroll_height((height - row_h).max(row_h * 3.0));
        for _ in &s.cols {
            t = t.column(Column::auto().at_least(30.0));
        }
        t.header(row_h, |mut h| {
            for (k, (head, _, key)) in s.cols.iter().enumerate() {
                h.col(|ui| {
                    if head.is_empty() {
                        return;
                    }
                    let mark = match sort {
                        Some((x, false)) if x == k => " ▲",
                        Some((x, true)) if x == k => " ▼",
                        _ => "",
                    };
                    if ui
                        .add(
                            egui::Label::new(RichText::new(format!("{head}{mark}")).strong())
                                .sense(egui::Sense::click()),
                        )
                        .on_hover_text(format!("{key}\n{}", tr("Click to sort")))
                        .clicked()
                    {
                        sort = match sort {
                            Some((x, false)) if x == k => Some((k, true)),
                            Some((x, true)) if x == k => None,
                            _ => Some((k, false)),
                        };
                    }
                });
            }
        })
        .body(|body| {
            body.rows(row_h, order.len(), |mut row| {
                let r = order[row.index()];
                for (c, cell) in s.rows[r].iter().enumerate().take(s.cols.len()) {
                    row.col(|ui| {
                        let text = s.text(r, c);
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
    if s.cut > 0 {
        ui.weak(trf("{} more columns (Copy and Save have all)", &[&s.cut]));
    }
    ui.data_mut(|d| d.insert_temp(sort_id, sort));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_are_short() {
        assert_eq!(fmt_num(2.0), "2");
        assert_eq!(fmt_num(33.124650689903426), "33.124651");
        assert_eq!(fmt_num(4e-10), "4.00000e-10");
        assert_eq!(shown(&Cell::Num("0.001".into()), 1e3), "1");
        // 倍率の付く値の丸めの残りだけ 0 に（単位の無い値は小さくてもそのまま）
        assert_eq!(shown(&Cell::Num("-3.4e-17".into()), 1e3), "0");
        assert_eq!(shown(&Cell::Num("4e-13".into()), 1.0), "4.00000e-13");
        assert_eq!(shown(&Cell::Empty, 1.0), "—");
        assert_eq!(shown(&Cell::Text("N-BK7".into()), 1.0), "N-BK7");
    }

    /// 基点: 単位の行・木の見出しは出さず、項目の表と「物体側・像側」の表になる
    #[test]
    fn cardinal_points_are_two_tables() {
        let _g = crate::serve_lock();
        crate::i18n::set(lensbench_gui_base::i18n::Lang::En);
        let v = json!({"unit": "mm", "wave": 2, "efl": 50.0,
            "index": {"object": 1.0, "image": 1.0},
            "focal": {"object": -39.5, "image": 0.0}, "bfl": 0.0});
        let (s, _) = sheets("cardinal", &v);
        assert_eq!(s.len(), 2);
        let rows: Vec<&str> = s[0].rows.iter().map(|r| r[0].as_str()).collect();
        assert_eq!(rows.len(), 3, "{rows:?}");
        assert!(rows.contains(&"Effective focal length [mm]"), "{rows:?}");
        assert_eq!(s[1].cols[1].0, "Object side");
        let row: Vec<String> = (0..3).map(|c| s[1].text(1, c)).collect();
        assert_eq!(row, ["Focal point [mm]", "-39.5", "0"]);
    }

    /// どの行でも空の列は出さない
    #[test]
    fn empty_columns_are_hidden() {
        let v = json!({"rows": [{"part": "A", "note": ""}, {"part": "B", "note": null}]});
        let (s, _) = sheets("bom", &v);
        assert_eq!(s[0].cols.len(), 1);
        assert_eq!(s[0].rows, [["A"], ["B"]]);
    }

    /// 品番・メモなど、数に読める文字は書き換えない
    #[test]
    fn text_that_reads_as_a_number_is_kept() {
        let v = json!({"rows": [{"part": "0123", "count": 2.50}, {"part": "49E3", "count": 1}, {"part": "nan", "count": 1}]});
        let (s, _) = sheets("bom", &v);
        let part: Vec<String> = (0..3).map(|r| s[0].text(r, 0)).collect();
        assert_eq!(part, ["0123", "49E3", "nan"]);
        assert_eq!(s[0].text(0, 1), "2.5");
    }

    /// 並べ替えの順は、数・数に読める文字・ほかの文字・空が混ざっても矛盾しない（矛盾すると sort_by が panic する）
    #[test]
    fn the_sort_order_is_total() {
        let n = |t: &str| Cell::Num(t.into());
        let t = |t: &str| Cell::Text(t.into());
        let c = [
            n("9"),
            n("10"),
            n("-1e3"),
            t("10"),
            t("1a"),
            t("9"),
            t("nan"),
            t(""),
            Cell::Empty,
            Cell::Flag(true),
        ];
        let o = |a: &Cell, b: &Cell| order((a, 1.0), (b, 1.0));
        for a in &c {
            for b in &c {
                assert_eq!(o(a, b), o(b, a).reverse(), "{a:?} {b:?}");
                for d in &c {
                    if o(a, b).is_le() && o(b, d).is_le() {
                        assert!(o(a, d).is_le(), "{a:?} {b:?} {d:?}");
                    }
                }
            }
        }
        assert!(o(&n("9"), &n("10")).is_lt() && o(&n("10"), &t("1a")).is_lt());
    }

    /// 注意の文は表の上に出るので、表には出さない。空の文字は値なしと同じに見せる
    #[test]
    fn notes_are_shown_above_the_tables() {
        let v = json!({"rows": [{"glass": "", "x": 1}, {"glass": "F2", "x": 2}],
            "z": [0, 1, 2, 3, 4], "warnings": ["a long note"]});
        let (all, _) = sheets("field-curvature", &v);
        assert_eq!(notes(&v).len(), 1);
        assert_eq!(all.len(), 2);
        let texts = |s: &Sheet| -> Vec<String> {
            (0..s.rows.len())
                .flat_map(|r| (0..s.cols.len()).map(move |c| s.text(r, c)))
                .collect()
        };
        assert!(all.iter().flat_map(texts).all(|t| !t.contains("note")));
        assert!(all.iter().flat_map(texts).any(|t| t == "—"));
    }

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
