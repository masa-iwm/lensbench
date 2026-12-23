//! 差し替える所の表（[`super`]）: 玉か理想レンズの所、候補の絞り込み、2 枚組の設定

use egui::{RichText, Ui};
use serde_json::{json, Value};

use super::{num_text, Cands, SwapPanel};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::sheet::{Cell, Sheet};
use lensbench_gui_kit::widgets::sheet;

/// 差し替える所の行
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct SlotRow {
    /// 玉のブロックの id
    pub block: String,
    pub vendor: String,
    pub efl: [String; 2],
    pub dia: [String; 2],
    pub flip: bool,
    /// 候補の型番（「メーカー:型番」をカンマ区切り。空なら絞り込みで選ぶ）
    pub parts: String,
    /// 2 枚組を置く（spec の `pair`）
    pub pair: bool,
    /// 2 枚組で別の品も組む（spec の `pair.same` の逆。既定は同じ品 2 枚）
    pub mixed: bool,
    /// 2 枚組の間の空気の初期値と範囲（空は既定の 1 と 0〜10）
    pub gap: String,
    pub gap_range: [String; 2],
}

/// 所の行を spec の slots に（所の空の行は飛ばす）
pub(crate) fn slots_json(rows: &[SlotRow]) -> Result<Vec<Value>, String> {
    let mut slots = Vec::new();
    for s in rows {
        if s.block.trim().is_empty() {
            continue;
        }
        let b = s.block.trim();
        let num = |t: &str| lensbench_gui_base::num::parse_num(t, b);
        let mut f = json!({
            "efl": [num(&s.efl[0])?, num(&s.efl[1])?],
            "diameter": [num(&s.dia[0])?, num(&s.dia[1])?],
        });
        if !s.vendor.trim().is_empty() {
            f["vendor"] = json!(s.vendor.trim());
        }
        let mut o = json!({ "block": b, "filter": f, "flip": s.flip });
        let parts = parts_json(&s.parts, b)?;
        if !parts.is_empty() {
            o["parts"] = json!(parts);
        }
        if s.pair {
            let mut pr = json!({ "same": !s.mixed });
            if let Some(g) = num(&s.gap)? {
                pr["gap"] = json!(g);
            }
            let (lo, hi) = (num(&s.gap_range[0])?, num(&s.gap_range[1])?);
            if lo.is_some() || hi.is_some() {
                pr["gap_range"] = json!([lo.unwrap_or(0.0), hi.unwrap_or(10.0)]);
            }
            o["pair"] = pr;
        }
        slots.push(o);
    }
    Ok(slots)
}

/// spec の slots を行に
pub(crate) fn slot_rows(v: &Value) -> Vec<SlotRow> {
    let mut out = Vec::new();
    for s in v.as_array().into_iter().flatten() {
        let f = &s["filter"];
        let two = |a: &Value| [num_text(&a[0]), num_text(&a[1])];
        let pr = &s["pair"];
        out.push(SlotRow {
            block: s["block"].as_str().unwrap_or_default().into(),
            vendor: f["vendor"].as_str().unwrap_or_default().into(),
            efl: two(&f["efl"]),
            dia: two(&f["diameter"]),
            flip: s["flip"].as_bool().unwrap_or(false),
            parts: parts_text(&s["parts"]),
            pair: pr.is_object(),
            mixed: pr["same"].as_bool() == Some(false),
            gap: num_text(&pr["gap"]),
            gap_range: if pr["gap_range"].is_array() {
                two(&pr["gap_range"])
            } else {
                Default::default()
            },
        });
    }
    out
}

/// 候補の型番の欄（「メーカー:型番, …」）を spec の parts に
fn parts_json(t: &str, block: &str) -> Result<Vec<Value>, String> {
    t.split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| match x.split_once(':') {
            Some((v, q)) if !v.trim().is_empty() && !q.trim().is_empty() => {
                Ok(json!({ "vendor": v.trim(), "part": q.trim() }))
            }
            _ => Err(trf(
                "{}: write candidate parts as Vendor:Part separated by commas: {}",
                &[&block, &x],
            )),
        })
        .collect()
}

/// spec の parts を欄の文字に
fn parts_text(v: &Value) -> String {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|x| {
            format!(
                "{}:{}",
                x["vendor"].as_str().unwrap_or_default(),
                x["part"].as_str().unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn slots_ui(ui: &mut Ui, p: &mut SwapPanel, c: &Cands, weak: egui::Color32) {
    if c.blocks.is_empty() {
        ui.label(
            RichText::new(tr(
                "No lens can be swapped (add catalog lenses or ideal lenses to the system, or open a project with lens blocks or ideal lenses that have ids).",
            ))
            .small()
            .color(weak),
        );
    }
    if !p.slots.is_empty() {
        let mut ss = SlotSheet {
            slots: &mut p.slots,
            blocks: &c.blocks,
        };
        sheet::show(ui, "swap_slots", &mut p.slots_sheet, &mut ss);
    }
    let free: Vec<&(String, String)> = c
        .blocks
        .iter()
        .filter(|b| !p.slots.iter().any(|s| s.block == b.0))
        .collect();
    if ui
        .add_enabled(!free.is_empty(), egui::Button::new(tr("Add lens")))
        .clicked()
    {
        p.slots.push(SlotRow {
            block: free[0].0.clone(),
            ..Default::default()
        });
    }
    ui.label(
        RichText::new(tr(
            "Candidates are catalog lenses filtered by focal length, diameter and vendor (empty fields do not filter; focal length may be negative).",
        ))
        .small()
        .color(weak),
    );
}

/// 差し替える所の表（レンズ・メーカー・焦点距離と径の範囲・反転も）
struct SlotSheet<'a> {
    slots: &'a mut Vec<SlotRow>,
    blocks: &'a [(String, String)],
}

impl Sheet for SlotSheet<'_> {
    fn rows(&self) -> usize {
        self.slots.len()
    }
    fn cols(&self) -> usize {
        12
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        match col {
            0 => tr("Lens").into(),
            1 => tr("Vendor").into(),
            2 => trf("{} min", &[&tr("Focal length [mm]")]),
            3 => trf("{} max", &[&tr("Focal length [mm]")]),
            4 => trf("{} min", &[&tr("Diameter [mm]")]),
            5 => trf("{} max", &[&tr("Diameter [mm]")]),
            6 => tr("Flip too").into(),
            7 => tr("Candidate parts").into(),
            8 => tr("Pair").into(),
            9 => tr("Mix parts").into(),
            10 => tr("Gap [mm]").into(),
            11 => tr("Gap range [mm]").into(),
            _ => String::new(),
        }
    }
    fn width(&self, col: usize) -> f32 {
        [
            140.0, 70.0, 64.0, 64.0, 56.0, 56.0, 56.0, 160.0, 44.0, 52.0, 56.0, 80.0,
        ][col]
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let s = &self.slots[row];
        match col {
            0 => Cell::list(s.block.clone(), self.blocks.to_vec(), false).tip(
                self.blocks
                    .iter()
                    .find(|b| b.0 == s.block)
                    .map(|b| b.1.clone())
                    .unwrap_or_default(),
            ),
            1 => Cell::text(s.vendor.clone()).hint(tr("All")),
            2 => Cell::num(s.efl[0].clone()).hint("−∞"),
            3 => Cell::num(s.efl[1].clone()).hint("∞"),
            4 => Cell::num(s.dia[0].clone()).hint("0"),
            5 => Cell::num(s.dia[1].clone()).hint("∞"),
            6 => {
                Cell::boolean(s.flip).tip(tr("Try both orientations (doubles the number of sets)"))
            }
            7 => Cell::text(s.parts.clone()).hint(tr("Filtered")).tip(tr(
                "Candidate part numbers as Vendor:Part separated by commas (empty uses the filter)",
            )),
            8 => Cell::boolean(s.pair).tip(tr(
                "Put two lenses with an air gap between them (the focal length filter is for the pair)",
            )),
            9 => Cell::boolean(s.mixed).tip(tr(
                "Pair different parts too (otherwise two of the same part)",
            )),
            10 => Cell::num(s.gap.clone()).hint("1").tip(tr(
                "Initial air gap between the two lenses (vertex to vertex), optimized per set",
            )),
            _ => Cell::text(gap_range_text(&s.gap_range))
                .hint("0:10")
                .tip(tr("Range of the gap between the two lenses as min:max")),
        }
    }
    fn set(&mut self, row: usize, col: usize, text: &str) -> Result<(), String> {
        let t = text.trim();
        if col == 0 && !self.blocks.iter().any(|b| b.0 == t) {
            return Err(trf("No lens {}", &[&t]));
        }
        if (2..=5).contains(&col) {
            lensbench_gui_base::num::parse_num(t, &self.header(col, None))?;
        }
        if col == 7 {
            parts_json(t, &self.slots[row].block)?;
        }
        if col == 10 {
            lensbench_gui_base::num::parse_num(t, &self.header(col, None))?;
        }
        let range = if col == 11 {
            gap_range_of(t, &self.header(col, None))?
        } else {
            Default::default()
        };
        let s = &mut self.slots[row];
        match col {
            0 => s.block = t.into(),
            1 => s.vendor = t.into(),
            2 | 3 => s.efl[col - 2] = t.into(),
            4 | 5 => s.dia[col - 4] = t.into(),
            6 => s.flip = t == "true",
            7 => s.parts = t.into(),
            8 => s.pair = t == "true",
            9 => s.mixed = t == "true",
            10 => s.gap = t.into(),
            _ => s.gap_range = range,
        }
        Ok(())
    }
    /// 最後の空の行（左端に書くと行を足す）
    fn new_row(&self, full: bool) -> Option<Cell> {
        Some(Cell::list(
            "",
            if full {
                self.blocks.to_vec()
            } else {
                Vec::new()
            },
            false,
        ))
    }
    fn insert(&mut self, at: usize) -> bool {
        // まだ表に無い玉
        let Some(b) = self
            .blocks
            .iter()
            .find(|b| !self.slots.iter().any(|s| s.block == b.0))
        else {
            return false;
        };
        self.slots.insert(
            at,
            SlotRow {
                block: b.0.clone(),
                ..Default::default()
            },
        );
        true
    }
    fn remove(&mut self, rows: std::ops::RangeInclusive<usize>) -> Result<(), String> {
        self.slots.drain(rows);
        Ok(())
    }
    fn swap(&mut self, a: usize) -> bool {
        self.slots.swap(a, a + 1);
        true
    }
}

/// 間の空気の範囲の欄の文字（「下限:上限」、両方空なら空）
fn gap_range_text(r: &[String; 2]) -> String {
    if r[0].is_empty() && r[1].is_empty() {
        String::new()
    } else {
        format!("{}:{}", r[0], r[1])
    }
}

/// 「下限:上限」の欄を読む（空は既定）
fn gap_range_of(t: &str, what: &str) -> Result<[String; 2], String> {
    if t.is_empty() {
        return Ok(Default::default());
    }
    let (lo, hi) = t
        .split_once(':')
        .ok_or_else(|| trf("{}: write the range as min:max", &[&what]))?;
    let (lo, hi) = (lo.trim(), hi.trim());
    lensbench_gui_base::num::parse_num(lo, what)?;
    lensbench_gui_base::num::parse_num(hi, what)?;
    Ok([lo.into(), hi.into()])
}

#[cfg(test)]
mod tests {
    use super::*;
    use lensbench_gui_base::sheet::{copy_all, round_trip_check};

    /// 玉の候補の表まるごとを見出しつきで写して貼り戻すと何も書かない
    #[test]
    fn slot_sheet_round_trip() {
        let mut slots = vec![SlotRow {
            block: "L1".into(),
            vendor: "Edmund".into(),
            efl: ["10".into(), "50.5".into()],
            flip: true,
            ..Default::default()
        }];
        let blocks = vec![("L1".to_string(), "L1".to_string())];
        let sh = SlotSheet {
            slots: &mut slots,
            blocks: &blocks,
        };
        let t = copy_all(&sh);
        assert!(t.contains("50.5\t"), "{t}");
        round_trip_check(&sh).unwrap();
    }
}
