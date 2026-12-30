//! 公差のパネルの個別の公差の表と、個別の公差の行と JSON の行き来（tol_panel.rs から分けた）

use serde_json::{json, Value};

use super::{dist_label, TolRow, DISTS};
use crate::run_set::names as pp;
use crate::run_set::refs::At;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::sheet::{Cell, Sheet};

/// パラメータの欄の名前の並び（カンマ区切り）
fn names(param: &str) -> Vec<&str> {
    param
        .split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .collect()
}

fn nums(s: &str, what: &str) -> Result<Vec<f64>, String> {
    s.split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| Ok(lensbench_gui_base::num::parse_num(x, what)?.unwrap_or(0.0)))
        .collect()
}

/// 分布の名前が書けるか（"normal:3"・"disc_x" なども）
fn dist_ok(v: &str) -> bool {
    v.is_empty() || serde_json::from_value::<lensbench_design::montecarlo::Dist>(json!(v)).is_ok()
}

impl TolRow {
    /// 個別の公差の JSON（`lensbench tolerance --spec` の tols の 1 つ）。パラメータが空なら None
    pub fn to_json(&self) -> Result<Option<Value>, String> {
        let ns = names(&self.param);
        let Some(first) = ns.first() else {
            return Ok(None);
        };
        let p = self.param.trim();
        let mut o = if ns.len() > 1 || self.multi {
            json!({ "params": ns })
        } else {
            json!({ "param": first })
        };
        let num = |s: &str| lensbench_gui_base::num::parse_num(s, p);
        match (num(&self.pm)?, num(&self.lo)?, num(&self.hi)?) {
            (Some(pm), None, None) => o["pm"] = json!(pm),
            (None, Some(lo), Some(hi)) => {
                o["lo"] = json!(lo);
                o["hi"] = json!(hi);
            }
            (None, None, None) => return Err(trf("{} has no ±", &[&p])),
            _ => return Err(trf("{}: give ± or both lo and hi", &[&p])),
        }
        if !self.dist.is_empty() {
            o["dist"] = json!(self.dist);
        }
        if self.relative {
            o["relative"] = json!(true);
        }
        let sc = nums(&self.scale, p)?;
        if !sc.is_empty() {
            o["scale"] = json!(sc);
        }
        if !self.label.trim().is_empty() {
            o["label"] = json!(self.label.trim());
        }
        if let Some(z) = &self.zernike {
            o["zernike"] = z.clone();
        }
        Ok(Some(o))
    }

    /// 個別の公差の JSON から（数は丸めずに欄の文字に。表を通して保存しても値が変わらない）。欄で表せない書き方なら None（そのまま残す）
    pub fn from_json(t: &Value) -> Option<TolRow> {
        let o = t.as_object()?;
        let f = |k: &str| {
            o.get(k)
                .map(|x| x.as_f64().map(exact))
                .unwrap_or(Some(String::new()))
        };
        let s = |k: &str| {
            o.get(k)
                .map(|x| x.as_str().map(String::from))
                .unwrap_or(Some(String::new()))
        };
        let (param, multi) = match (o.get("param"), o.get("params")) {
            (Some(Value::String(p)), None) if !p.contains(',') => (p.clone(), false),
            (None, Some(Value::Array(a))) => {
                let v: Option<Vec<&str>> = a.iter().map(Value::as_str).collect();
                let v = v.filter(|v| !v.is_empty() && v.iter().all(|x| !x.contains(',')))?;
                (v.join(", "), true)
            }
            _ => return None,
        };
        let scale = match o.get("scale") {
            None => String::new(),
            Some(Value::Array(a)) if a.iter().all(Value::is_number) => a
                .iter()
                .filter_map(Value::as_f64)
                .map(exact)
                .collect::<Vec<_>>()
                .join(", "),
            _ => return None,
        };
        let known = [
            "param", "params", "pm", "lo", "hi", "dist", "relative", "scale", "label", "zernike",
        ];
        if o.keys().any(|k| !known.contains(&k.as_str())) {
            return None;
        }
        Some(TolRow {
            param,
            multi,
            pm: f("pm")?,
            lo: f("lo")?,
            hi: f("hi")?,
            dist: s("dist")?,
            relative: match o.get("relative") {
                None => false,
                Some(x) => x.as_bool()?,
            },
            scale,
            label: s("label")?,
            zernike: o.get("zernike").cloned(),
        })
    }
}

/// パラメータの欄の説明。不規則性の形を Zernike の項で書いた行は、その項も
fn param_tip(t: &TolRow) -> String {
    let what = if names(&t.param).len() > 1 {
        tr("Parameters (comma-separated) get the same error").to_string()
    } else {
        pp::param_desc(&t.param)
    };
    let Some(z) = &t.zernike else {
        return what;
    };
    let order = match z["order"].as_str() {
        Some("fringe") => "Zernike Fringe",
        _ => "Zernike Standard",
    };
    format!("{what} · {order} {}–{}", z["from"], z["to"])
}

/// 個別の公差の表
pub struct TolSheet<'a> {
    pub tols: &'a mut Vec<TolRow>,
    pub sys: &'a pp::Sys,
    pub names: Vec<(String, String)>,
}

impl Sheet for TolSheet<'_> {
    fn rows(&self) -> usize {
        self.tols.len()
    }
    fn cols(&self) -> usize {
        8
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        [
            tr("Parameter"),
            "±",
            tr("Min"),
            tr("Max"),
            tr("Distribution"),
            tr("Ratio"),
            tr("Scale"),
            tr("Label"),
        ][col]
            .into()
    }
    fn width(&self, col: usize) -> f32 {
        [90.0, 64.0, 64.0, 64.0, 100.0, 50.0, 70.0, 80.0][col]
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let t = &self.tols[row];
        match col {
            0 => {
                let c = Cell::list(t.param.clone(), self.names.clone(), true)
                    .hint("3.t")
                    .tip(param_tip(t));
                pp::flagged(c, self.sys, At::Param, &t.param)
            }
            1 => Cell::num(t.pm.clone()).tip(tr("± (or Min and Max)")),
            2 => Cell::num(t.lo.clone())
                .hint("—")
                .tip(tr("Lower limit (with Max, instead of ±)")),
            3 => Cell::num(t.hi.clone())
                .hint("—")
                .tip(tr("Upper limit (with Min, instead of ±)")),
            4 => Cell::list(
                t.dist.clone(),
                DISTS
                    .iter()
                    .map(|x| (x.0.to_string(), tr(x.1).to_string()))
                    .collect(),
                true,
            )
            .shown(dist_label(&t.dist))
            .hint(tr("Default")),
            5 => Cell::boolean(t.relative)
                .tip(tr("Make ± a ratio of the current value (0.01 = ±1%)")),
            6 => Cell::text(t.scale.clone()).hint("—").tip(tr(
                "Factor per parameter on the error (comma-separated, as many as the parameters)",
            )),
            _ => Cell::text(t.label.clone())
                .hint("—")
                .tip(tr("Name in the results (empty = the parameters)")),
        }
    }
    fn set(&mut self, row: usize, col: usize, text: &str) -> Result<(), String> {
        let v = text.trim();
        let t = &mut self.tols[row];
        match col {
            0 => t.param = v.into(),
            1..=3 => {
                lensbench_gui_base::num::parse_num(v, &t.param)?;
                *[&mut t.pm, &mut t.lo, &mut t.hi][col - 1] = v.into();
            }
            4 => {
                if !dist_ok(v) {
                    return Err(trf("No distribution {}", &[&v]));
                }
                t.dist = v.into();
            }
            5 => t.relative = v == "true",
            6 => {
                nums(v, &t.param)?;
                t.scale = v.into();
            }
            _ => t.label = v.into(),
        }
        Ok(())
    }
    fn new_row(&self, full: bool) -> Option<Cell> {
        Some(Cell::list(
            "",
            if full { self.names.clone() } else { Vec::new() },
            true,
        ))
    }
    fn insert(&mut self, at: usize) -> bool {
        self.tols.insert(at, TolRow::default());
        true
    }
    fn remove(&mut self, rows: std::ops::RangeInclusive<usize>) -> Result<(), String> {
        self.tols.drain(rows);
        Ok(())
    }
    fn swap(&mut self, a: usize) -> bool {
        self.tols.swap(a, a + 1);
        true
    }
}

/// 数を欄の文字に（整数は小数点なし、ほかは読み直すと同じ値になる最短の文字）
pub fn exact(x: f64) -> String {
    if x == x.trunc() && x.abs() < 1e15 {
        format!("{}", x as i64)
    } else {
        format!("{x}")
    }
}
