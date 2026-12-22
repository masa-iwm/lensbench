//! 組合せに置く機構部品（[`MechPlacement`]）

use crate::json_view::fmt_num;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::{MechOutline, UserItem};
use serde_json::Value;

pub(crate) use lensbench_docedit::elem::{MechExt, MechPlacement};

/// レイアウト図で選んだ部品の説明の行（名前と品番、種類と寸法、品の説明、穴・保持、置いた所、保持する要素）
pub(crate) fn card(m: &MechPlacement) -> Vec<String> {
    let mut v = vec![format!("{}  {}", m.name, m.item())];
    match m.lookup() {
        Ok(it) => {
            v.push(mech_info(&it));
            if !it.description.is_empty() {
                v.push(it.description.clone());
            }
            if let Some(m) = it.mech() {
                let bores: Vec<String> = m
                    .bores
                    .iter()
                    .map(|b| {
                        trf(
                            "⌀{} mm (z {}–{} mm)",
                            &[&fmt_num(b.diameter), &fmt_num(b.z0), &fmt_num(b.z1)],
                        )
                    })
                    .collect();
                if !bores.is_empty() {
                    v.push(trf("Bores {}", &[&bores.join(", ")]));
                }
                if let Some(h) = &m.holds {
                    v.push(trf(
                        if h.seat_back {
                            "Holding diameter {} mm, seat at z {} mm (the back of the element)"
                        } else {
                            "Holding diameter {} mm, seat at z {} mm"
                        },
                        &[&fmt_num(h.diameter), &fmt_num(h.seat_z)],
                    ));
                }
            }
        }
        Err(e) => v.push(format!("⚠ {e}")),
    }
    v.push(m.placement());
    if !m.holds.is_empty() {
        v.push(trf("Holds {}", &[&m.holds.join(", ")]));
    }
    v
}

/// レイアウト図と組合せの機構部品の欄で選んだ部品の名前（egui のメモリ。どちらで選んでも両方で目立つ）
pub(crate) fn sel_id() -> egui::Id {
    egui::Id::unique("lensbench-mech-sel")
}

/// 図で選んだので、欄のその部品の行まで送る（欄が受け取ったら消す）
pub(crate) fn scroll_id() -> egui::Id {
    egui::Id::unique("lensbench-mech-sel-scroll")
}

/// 選んでいる部品の名前
pub(crate) fn selected(ctx: &egui::Context) -> Option<String> {
    ctx.data(|d| d.get_temp::<String>(sel_id()))
}

/// 部品を選ぶ（None で外す）
pub(crate) fn select(ctx: &egui::Context, name: Option<&str>) {
    ctx.data_mut(|d| match name {
        Some(n) => {
            d.insert_temp(sel_id(), n.to_string());
        }
        None => {
            d.remove::<String>(sel_id());
        }
    });
}

/// 品の種類と主な寸法の 1 行（例「Tube: length 30 mm, bore 23 mm, outer diameter 30.5 mm, thread M25」）
pub(crate) fn mech_info(it: &UserItem) -> String {
    let kind = it
        .kind
        .and_then(|k| {
            crate::catalog::CATEGORIES
                .iter()
                .find(|(c, _)| *c == k.as_str())
                .map(|(_, n)| tr(n))
        })
        .unwrap_or_else(|| tr("Mechanical part"));
    let Some(m) = it.mech() else {
        return kind.to_string();
    };
    let mut t = trf("{}: length {} mm", &[&kind, &fmt_num(m.length)]);
    let bore = m
        .bores
        .iter()
        .map(|b| b.diameter)
        .fold(f64::INFINITY, f64::min);
    if bore.is_finite() {
        t.push_str(&trf(", bore {} mm", &[&fmt_num(bore)]));
    }
    if m.outer_diameter > 0.0 {
        t.push_str(&if m.outline == MechOutline::Square {
            trf(", square side {} mm", &[&fmt_num(m.outer_diameter)])
        } else {
            trf(", outer diameter {} mm", &[&fmt_num(m.outer_diameter)])
        });
    }
    if m.rod_spacing > 0.0 {
        t.push_str(&trf(", cage rods {} mm apart", &[&fmt_num(m.rod_spacing)]));
    }
    if !m.thread.is_empty() {
        t.push_str(&trf(", thread {}", &[&m.thread]));
    }
    t
}

/// 選んだ部品の札に出す mech-check の結果（app が毎フレーム置く。値が Null なら計算中）
fn check_id() -> egui::Id {
    egui::Id::unique("lensbench-mech-check")
}

/// 札に出す mech-check の結果を置く（None は計算中）
pub(crate) fn put_check(ctx: &egui::Context, v: Option<std::sync::Arc<Value>>) {
    let v = v.unwrap_or_else(|| std::sync::Arc::new(Value::Null));
    ctx.data_mut(|d| d.insert_temp(check_id(), v));
}

/// 札に出す mech-check の結果（まだ置かれていなければ None）
pub(crate) fn check(ctx: &egui::Context) -> Option<std::sync::Arc<Value>> {
    ctx.data(|d| d.get_temp(check_id()))
}

/// 札の行の数の上限（視野×波長が多いとき）
const CHECK_ROWS: usize = 12;

/// mech-check の結果 v のうち、部品 name の分の札の行: 視野・波長ごとの通る割合とこの部品が最初に切る割合
/// （解析「機構のケラレ」の表の行と列）、収まりの注意。v が Null なら計算中
pub(crate) fn check_lines(name: &str, v: &Value) -> Vec<String> {
    if v.is_null() {
        return vec![tr("Mechanical vignetting: computing…").to_string()];
    }
    if let Some(e) = v["error"].as_str() {
        return vec![trf("Mechanical vignetting: {}", &[&e])];
    }
    let Some(k) = v["parts"]
        .as_array()
        .and_then(|a| a.iter().position(|p| p["name"] == name))
    else {
        return Vec::new();
    };
    let pct = |x: &Value| format!("{:.1}", x.as_f64().unwrap_or(f64::NAN));
    let rows = v["results"].as_array().cloned().unwrap_or_default();
    let mut out = vec![tr("Field, wave: passes / this part first (all) [%]").to_string()];
    for r in rows.iter().take(CHECK_ROWS) {
        let q = &r["parts"][k];
        let cut = r["passed_pct"].as_f64().is_some_and(|x| x < 100.0 - 1e-9);
        out.push(format!(
            "{}{}, {}: {} / {} ({})",
            if cut { "⚠ " } else { "" },
            r["field"],
            r["wave"],
            pct(&r["passed_pct"]),
            pct(&q["first_pct"]),
            pct(&q["clipped_pct"]),
        ));
    }
    if rows.len() > CHECK_ROWS {
        out.push(trf(
            "… {} more rows in the \"Mechanical vignetting\" analysis",
            &[&(rows.len() - CHECK_ROWS)],
        ));
    }
    out.extend(fit_lines(name, v));
    out
}

/// mech-check の結果 v のうち、部品 name の収まりの注意（`fit`。誤りは ⚠ を付ける）
pub(crate) fn fit_lines(name: &str, v: &Value) -> Vec<String> {
    v["fit"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["part"] == name || f["other"] == name)
        .map(|f| {
            let m = f["message"].as_str().unwrap_or_default();
            if f["error"] == true {
                format!("⚠ {m}")
            } else {
                m.to_string()
            }
        })
        .collect()
}
