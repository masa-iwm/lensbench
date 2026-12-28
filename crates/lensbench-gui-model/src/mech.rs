//! 機構部品（[`MechPlacement`]）の説明と、機構のケラレ（解析 mech-check）の答えのうちその部品の分の行。図の札と右の設定が使う

use lensbench_core::text::fmt_num;
use lensbench_docedit::elem::{MechExt, MechPlacement};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::{MechOutline, MechSpec, UserItem};
use serde_json::Value;

use crate::catalog::category_label;

pub mod dims;
pub mod place;

/// 品の説明の行（種類と寸法、品の説明、穴・保持）
pub fn item_lines(m: &MechPlacement) -> Vec<String> {
    let mut v = Vec::new();
    match m.lookup() {
        Ok(it) => {
            v.push(info(&it));
            if !it.description.is_empty() {
                v.push(it.description.clone());
            }
            if let Some(m) = it.mech() {
                let bores: Vec<String> = m
                    .bores
                    .iter()
                    .map(|b| {
                        trf(
                            "Ø{} mm (z {}–{} mm)",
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
    v
}

/// 図の上の札の行: 名前と品番、種類、置いた所、注意（切る光線があること・収まり。v は mech-check の結果）。
/// 図を隠さないように短くし、寸法・視野ごとの割合は部品の設定（[`item_lines`]・[`check_lines`]）に出す
pub fn card(m: &MechPlacement, v: &Value) -> Vec<String> {
    let kind = m
        .lookup()
        .map_or_else(|e| format!("⚠ {e}"), |it| kind_name(&it).to_string());
    let mut out = vec![
        format!("{}  {}", m.name, m.item()).trim().to_owned(),
        kind,
        m.placement(),
    ];
    out.extend(cut_line(&m.name, v));
    out.extend(fit_lines(&m.name, v));
    out
}

/// 部品 name が切る光線の割合の、視野・波長の中で一番大きい値の行（切らなければ None）
fn cut_line(name: &str, v: &Value) -> Option<String> {
    let k = (v["parts"].as_array()?.iter()).position(|p| p["name"] == name)?;
    let cuts = v["results"].as_array()?.iter();
    let worst = cuts
        .filter_map(|r| r["parts"][k]["clipped_pct"].as_f64())
        .fold(0.0, f64::max);
    (worst > 1e-9).then(|| trf("⚠ Cuts up to {} % of the rays", &[&format!("{worst:.1}")]))
}

/// 品の種類の名前
fn kind_name(it: &UserItem) -> &'static str {
    it.kind
        .and_then(|k| category_label(k.as_str()))
        .unwrap_or_else(|| tr("Mechanical part"))
}

/// 品の種類と主な寸法の 1 行（例「Tube: length 30 mm, bore 23 mm, outer diameter 30.5 mm, thread M25」）
pub fn info(it: &UserItem) -> String {
    let kind = kind_name(it);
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

/// 割合の行の数の上限（視野×波長が多いとき）
const CHECK_ROWS: usize = 12;

/// mech-check の結果 v のうち、部品 name の分の行: 視野・波長ごとの通る割合とこの部品が最初に切る割合
/// （解析「機構のケラレ」の表の行と列）、収まりの注意。v が Null なら計算中
pub fn check_lines(name: &str, v: &Value) -> Vec<String> {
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
pub fn fit_lines(name: &str, v: &Value) -> Vec<String> {
    v["fit"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["part"] == name || f["other"] == name)
        .map(|f| {
            let m = f["message"].as_str().unwrap_or_default();
            let m = lensbench_core::i18n::tr(m);
            if f["error"] == true {
                format!("⚠ {m}")
            } else {
                m
            }
        })
        .collect()
}

/// 寸法 s の閉じた壁（穴の無い z の範囲）の注意の行。光軸を折る部品・素子の表が外に出たマウントは、穴の先が光の折れる
/// 空間なので出さない
pub fn closed_lines(s: &MechSpec) -> Vec<String> {
    if s.fold.is_some() || s.incidence.is_some() {
        return Vec::new();
    }
    s.part("", 0, [0.0; 3], [0.0; 3])
        .closed()
        .iter()
        .map(|[a, b]| {
            trf(
                "⚠ No bore from z {} to {} mm: a closed wall that blocks the light",
                &[&fmt_num(*a), &fmt_num(*b)],
            )
        })
        .collect()
}
