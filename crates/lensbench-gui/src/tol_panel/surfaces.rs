//! 面ごとの公差をまとめて足す: 種類（曲率半径・厚み・偏心・チルト）を選ぶと、当てはまる面の分を 1 行ずつ足す

use egui::Ui;
use lensbench_design::montecarlo::LensTol;

use super::{TolPanel, TolRow};
use crate::lens_data::Row as SurfaceView;
use crate::optim_panel::Cands;
use crate::param_pick::{self as pp, Set};
use lensbench_gui_base::i18n::{n_, tr, trf};

/// 種類: 表示名、面の値の名前、比か、± の初めの値
struct What {
    label: &'static str,
    keys: &'static [&'static str],
    relative: bool,
    pm: fn(&LensTol) -> f64,
}

const WHATS: [What; 4] = [
    What {
        label: n_("Radius (ratio)"),
        keys: &["r"],
        relative: true,
        pm: |t| t.radius_rel,
    },
    What {
        label: n_("Thickness and air gaps"),
        keys: &["t"],
        relative: false,
        pm: |t| t.space,
    },
    What {
        label: n_("Surface decenter X and Y"),
        keys: &["dx", "dy"],
        relative: false,
        pm: |t| t.decenter,
    },
    What {
        label: n_("Surface tilt X and Y"),
        keys: &["tx", "ty"],
        relative: false,
        pm: |t| t.wedge,
    },
];

/// 値の名前 k が、面のソルブ・ピックアップの一覧に入る名前（曲率半径は曲率、偏心・チルトは面の前の傾き偏心の何番目か）
fn link_name(k: &str) -> &str {
    match k {
        "r" => "c",
        "dx" => "before0",
        "dy" => "before1",
        "tx" => "before2",
        "ty" => "before3",
        k => k,
    }
}

/// 間隔の厚みを持つ面。続く座標ブレークの厚みは同じ 1 つの間隔の一部なので、間隔ごとにいちばん大きい厚みの面を 1 つ
/// （置き方の座標ブレークの継ぎ目の厚み 0 に、同じ間隔の公差を重ねて足さない。全部 0 なら最初の面）
fn gap_surfaces(rows: &[SurfaceView]) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    for (j, row) in rows.iter().enumerate() {
        match out.last_mut() {
            Some(g) if row.is_cb() => {
                if row.t.abs() > rows[*g].t.abs() {
                    *g = j;
                }
            }
            _ => out.push(j),
        }
    }
    out
}

/// 種類 w の公差を足せる面の値の名前（物体面・像面・平面の曲率半径・ソルブやピックアップで決まる値・
/// 座標ブレークの継ぎ目・もう表にあるものは除く）
fn targets(w: &What, tols: &[TolRow], c: &Cands) -> Vec<String> {
    let have = |n: &str| {
        tols.iter()
            .any(|t| t.param.split(',').any(|p| p.trim() == n))
    };
    let mut out = Vec::new();
    let gaps = gap_surfaces(c.rows);
    let last = c.rows.len().saturating_sub(1);
    for (j, row) in c.rows.iter().enumerate().take(last).skip(1) {
        let kinds = pp::surf_kinds(&c.sys, j, Set::Any);
        for k in w.keys {
            let n = format!("{j}.{k}");
            let value = match *k {
                "r" => row.r.is_finite() && row.r != 0.0,
                "t" => row.t.is_finite() && gaps.contains(&j),
                // 座標ブレークの偏心・チルトは部品の置き方なので、面の公差に足さない
                _ => !row.is_cb() && !row.ignore,
            };
            let what = link_name(k);
            let mut linked = row.solves.iter().chain(&row.pickups);
            let linked = linked.any(|(q, _)| q == k || q == what);
            if value && !linked && kinds.iter().any(|x| x == k) && !have(&n) {
                out.push(n);
            }
        }
    }
    out
}

/// 種類 w の公差を足す。足した行の範囲
fn add(p: &mut TolPanel, w: &What, names: Vec<String>) -> Option<(usize, usize)> {
    let set = p.set.get("preset").map_or("commercial", String::as_str);
    let pm = |s: &str| {
        let x = LensTol::preset(s).map_or(0.0, |t| (w.pm)(&t));
        (x > 0.0).then_some(x)
    };
    let pm = pm(set).or_else(|| pm("commercial")).unwrap_or_default();
    let lo = p.tols.len();
    p.tols.extend(names.into_iter().map(|param| TolRow {
        param,
        pm: super::sheets::exact(pm),
        relative: w.relative,
        ..Default::default()
    }));
    (p.tols.len() > lo).then(|| (lo, p.tols.len() - 1))
}

/// 種類を選ぶメニュー。足した行の ± の列を選んだ状態にする（打って Ctrl+Enter で全部に同じ値）
pub(super) fn menu(ui: &mut Ui, p: &mut TolPanel, c: &Cands) {
    lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Add for all surfaces"), |ui| {
        for w in &WHATS {
            let names = targets(w, &p.tols, c);
            let label = trf("{} ({} tolerances)", &[&tr(w.label), &names.len()]);
            let b = ui
                .add_enabled(!names.is_empty(), egui::Button::new(label))
                .on_hover_text(tr("Adds one row per surface, on top of the lens tolerances above. The ± cells stay selected: type a value and press Ctrl+Enter to change them all"));
            if b.clicked() {
                if let Some((lo, hi)) = add(p, w, names) {
                    p.tol_sheet.go_to_range(lo..=hi, 1);
                }
                ui.close();
            }
        }
    });
}
