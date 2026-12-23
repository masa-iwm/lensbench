//! 機構部品 1 つの欄（右の設定に出す）: 名前・品番・種類と寸法、置く所・保持・反転、寸法。差し替えの候補はカタログの一覧から

use super::*;
use crate::combo::{MechExt, MechPlacement};
use lensbench_gui_kit::widgets::fields::{check, row, section};

/// 機構部品の欄でした操作（値の書き換えのほか）
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum MechAct {
    /// 寸法をユーザーカタログの品として保存する窓を開く（今の品の種類）
    Save(Option<lensbench_project::catalog_spec::ItemKind>),
    /// 名前を変える（空・ほかの部品と重なる名前を断るのは呼ぶ側）
    Rename(String),
}

/// 打ちかけの部品の名前（今の名前と、欄の字）。欄が描かれないまま選択が替わっても、呼ぶ側が当てられるように持つ
pub(crate) type NameDraft = Option<(String, String)>;

/// 部品の名前の欄（Enter・フォーカスを外したときに決める）
fn name_ui(ui: &mut Ui, cur: &str, draft: &mut NameDraft) -> Option<String> {
    let mut buf = match draft.take() {
        Some((n, b)) if n == cur => b,
        _ => cur.to_string(),
    };
    let r = row(ui, tr("Name"), |ui, lbl| {
        ui.add(egui::TextEdit::singleline(&mut buf).desired_width(120.0))
            .on_hover_text(tr("Name of the part in the project"))
            .labelled_by(lbl)
    });
    if r.has_focus() {
        *draft = Some((cur.to_string(), buf));
        return None;
    }
    Some(buf.trim().to_string()).filter(|n| n != cur)
}

/// 部品の欄の選択肢の元
pub(crate) struct MechRefs<'a> {
    /// 保持する要素
    pub ids: &'a [String],
    /// 間隔環を置ける空気
    pub airs: &'a [String],
    /// カタログの一覧（差し替えの候補）
    pub lenses: &'a [LensRow],
    /// 保持する要素の径
    pub held: Option<f64>,
}

/// 機構部品の並び ms の k 番目の欄: 名前・品番・種類と寸法、置く要素・面・ずれ・保持する要素、寸法。値は ms の写しに
/// 書く（変えたら呼ぶ側が文書の操作にする）。draft は打ちかけの名前。
pub(crate) fn mech_ui(
    ui: &mut Ui,
    ms: &mut [MechPlacement],
    k: usize,
    refs: &MechRefs<'_>,
    draft: &mut NameDraft,
) -> Option<MechAct> {
    let &MechRefs {
        ids,
        airs,
        lenses,
        held,
    } = refs;
    let mut act = None;
    let prev: Vec<String> = ms[..k].iter().map(|m| m.name.clone()).collect();
    if let Some(n) = name_ui(ui, &ms[k].name, draft) {
        act = Some(MechAct::Rename(n));
    }
    let m = &mut ms[k];
    let from = if m.vendor().is_empty() {
        m.catalog()
    } else {
        m.vendor()
    };
    let src = trf("Catalog {}", &[&from]);
    let found = m.lookup();
    row(ui, tr("Part"), |ui, _| {
        match &found {
            Ok(it) => {
                let hover = if it.description.is_empty() {
                    src
                } else {
                    format!("{}\n{src}", it.description)
                };
                ui.label(RichText::new(m.item()).strong())
                    .on_hover_text(hover);
            }
            Err(e) => {
                let t = RichText::new(format!("⚠ {}", m.item())).color(ui.visuals().warn_fg_color);
                ui.label(t).on_hover_text(e);
            }
        }
        change_ui(ui, m, lenses, held);
    });
    if let Ok(it) = &found {
        let info = RichText::new(lensbench_gui_model::mech::info(it)).weak();
        ui.add(egui::Label::new(info).wrap());
    }
    section(ui, "place", tr("Placement"), true, |ui| {
        place_ui(ui, m, k, &prev, ids, airs);
    });
    if super::mech_dims::dims_ui(ui, m, k) {
        act = Some(MechAct::Save(m.lookup().ok().and_then(|it| it.kind)));
    }
    act
}

fn place_ui(
    ui: &mut Ui,
    m: &mut MechPlacement,
    k: usize,
    prev: &[String],
    ids: &[String],
    airs: &[String],
) {
    let none = tr("(surface 1)").to_string();
    // 消した・名前の変わった要素は ⚠ を付けて選び直してもらう
    let show = |id: &str| {
        if stale_id(id, ids) {
            format!("⚠ {id}")
        } else {
            id.to_string()
        }
    };
    let gone = tr("The element is gone (removed or renamed). Choose it again");
    // 置く所: 要素か、前の機構部品の後ろ（つなぐ）か、間隔環として id のある空気の中（空気の厚さを決める）
    let after_text = |n: &str| trf("Connect after {}", &[&n]);
    let gap_text = |n: &str| trf("Spacer in air {}", &[&n]);
    let (cur_at, cur_after) = (m.at().to_string(), m.after_name().to_string());
    let cur_gap = m.gap.clone().unwrap_or_default();
    let stale_after = !cur_after.is_empty() && !prev.contains(&cur_after);
    let stale_gap = !cur_gap.is_empty() && !airs.contains(&cur_gap);
    row(ui, tr("Place at"), |ui, lbl| {
        egui::ComboBox::from_id_salt(("mech-at", k))
        .selected_text(if !cur_gap.is_empty() {
            if stale_gap {
                format!("⚠ {}", gap_text(&cur_gap))
            } else {
                gap_text(&cur_gap)
            }
        } else if !cur_after.is_empty() {
            if stale_after {
                format!("⚠ {}", after_text(&cur_after))
            } else {
                after_text(&cur_after)
            }
        } else if cur_at.is_empty() {
            none.clone()
        } else {
            show(&cur_at)
        })
        .show_ui(ui, |ui| {
            let mut pick = |ui: &mut Ui, at: &str, after: &str, gap: &str, label: String| {
                let sel = m.at() == at
                    && m.after_name() == after
                    && m.gap.as_deref().unwrap_or("") == gap;
                if ui.selectable_label(sel, label).clicked() {
                    let face = m.face();
                    m.set_on(at, face);
                    m.set_after(after);
                    m.gap = (!gap.is_empty()).then(|| gap.to_string());
                    if !after.is_empty() || !gap.is_empty() {
                        m.seat = false;
                    }
                }
            };
            pick(ui, "", "", "", none.clone());
            for id in ids {
                pick(ui, id, "", "", id.clone());
            }
            for n in prev {
                pick(ui, "", n, "", after_text(n));
            }
            for a in airs {
                pick(ui, "", "", a, gap_text(a));
            }
        })
        .response
        .labelled_by(lbl)
        .on_hover_text(if stale_id(&cur_at, ids) || stale_after || stale_gap {
            gone
        } else if !cur_gap.is_empty() {
            tr("A spacer ring in this air: the air thickness is solved so that the ring's length is the edge thickness where it touches the lenses (give the air an id to list it here)")
        } else if !cur_after.is_empty() {
            tr("Connects to the back end of the earlier part. If both ends have threads, checks that they mate and overlaps by the male thread length")
        } else {
            tr("Element to place at")
        });
    });
    let mut face = m.face();
    row(ui, tr("Surface"), |ui, lbl| {
        // 置く要素が無い（系の面 1）間は面の番号を持てないので、欄は触れなくする
        ui.add_enabled(
            !m.at().is_empty() && m.gap.is_none(),
            lensbench_gui_kit::widgets::Num::new(&mut face).range(0..=99),
        )
        .on_hover_text(tr("Which surface of the element to place at (0-based)"))
        .labelled_by(lbl);
    });
    if face != m.face() {
        let at = m.at().to_string();
        m.set_on(&at, face);
    }
    row(ui, "z", |ui, lbl| {
        ui.add(lensbench_gui_kit::widgets::Num::new(&mut m.offset[2]).suffix(" mm"))
            .on_hover_text(tr(
                "Offset from the placement surface along the light direction",
            ))
            .labelled_by(lbl);
    });
    row(ui, tr("Holds"), |ui, lbl| {
        holds_ui(ui, lbl, &mut m.holds, k, ids)
    });
    let seat = !m.holds.is_empty() && m.after_name().is_empty() && m.gap.is_none();
    row(ui, "", |ui, _| {
        ui.add_enabled(seat, egui::Checkbox::new(&mut m.seat, tr("Seat on element")))
    })
    .on_hover_text(tr("Places the part so that its seat (the face the held element rests on) meets the front of the held element (instead of the element and face to place on; z is an offset from there)"));
    check(ui, &mut m.reversed, tr("Reverse"))
        .on_hover_text(tr("Places the part reversed (light enters from its back end; bores, seat and end threads are swapped too)"));
}

/// 保持する要素の欄: 閉じていれば並びの名前、開くと要素ごとのチェック（いくつでも）。足した要素は並びの最後に入る
/// （座に合わせるのは最初の要素）。一覧に無い要素も ⚠ を付けて並べ、外せる
fn holds_ui(ui: &mut Ui, lbl: egui::Id, holds: &mut Vec<String>, k: usize, ids: &[String]) {
    /// 閉じた欄に出す名前の数（残りは数だけ。名前は開くか、マウスを載せると全部出る）
    const SHOWN: usize = 3;
    let mark = |id: &String| {
        if stale_id(id, ids) {
            format!("⚠ {id}")
        } else {
            id.clone()
        }
    };
    let names: Vec<String> = holds.iter().map(mark).collect();
    let text = match names.len() {
        0 => tr("Holds nothing").to_string(),
        n if n > SHOWN => format!("{} +{}", names[..SHOWN].join(", "), n - SHOWN),
        _ => names.join(", "),
    };
    let mut hover = if holds.iter().any(|h| stale_id(h, ids)) {
        tr("The element is gone (removed or renamed). Choose it again").to_string()
    } else {
        tr("Elements the part holds (checks protrusion and hold diameter). The seat takes the first one")
            .to_string()
    };
    if names.len() > SHOWN {
        hover = format!("{}\n{hover}", names.join(", "));
    }
    let gone: Vec<String> = (holds.iter())
        .filter(|h| stale_id(h, ids))
        .cloned()
        .collect();
    egui::ComboBox::from_id_salt(("mech-holds", k))
        .selected_text(text)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            for id in ids.iter().chain(&gone) {
                let mut on = holds.contains(id);
                if ui.checkbox(&mut on, mark(id)).changed() {
                    holds.retain(|h| h != id);
                    if on {
                        holds.push(id.clone());
                    }
                }
            }
        })
        .response
        .labelled_by(lbl)
        .on_hover_text(hover);
}

/// 文書 p の部品 m が保持する要素（holds の最初）の径。自作の玉は面の半径の最大の 2 倍、カタログの品（玉・鏡）は
/// 一覧の径
pub(crate) fn held_diameter(
    p: &lensbench_project::Project,
    m: &MechPlacement,
    lenses: &[LensRow],
) -> Option<f64> {
    element_diameter(p, m.holds.first()?, |vendor, part| {
        (lenses.iter())
            .find(|l| l.vendor == vendor && l.part == part && l.kind != RowKind::Mech)
            .map(|l| l.diameter)
    })
}

/// 文書 p の要素 id の径（[`held_diameter`] と同じ決まり）。look はカタログの品（メーカー、型番）の一覧の径
pub(crate) fn element_diameter(
    p: &lensbench_project::Project,
    id: &str,
    look: impl FnOnce(&str, &str) -> Option<f64>,
) -> Option<f64> {
    use lensbench_docedit::block_read::BlockRead;
    let b = lensbench_docedit::doc_edit::find_block(&p.blocks, id)?;
    let d = match lensbench_docedit::row_view::part(b) {
        Some((vendor, part)) => look(&vendor, &part)?,
        // 自作の玉は面の表があれば面の半径の最大、無ければ（面を書かない簡単な玉）玉の半径
        None => 2.0 * b.drawn_semi(),
    };
    (d.is_finite() && d > 0.0).then_some(d)
}

/// 差し替えの候補: 部品と同じ種類の品（部品のカタログのファイルの品と、一覧の機構部品の行）。
/// （カタログのファイル、品番、種類と寸法の 1 行、保持する要素が保持径に入るか（径が分からなければ None））
pub(super) fn candidates(
    m: &MechPlacement,
    lenses: &[LensRow],
    held: Option<f64>,
) -> Vec<(String, String, String, String, Option<bool>)> {
    let Ok(cur) = m.lookup() else {
        return Vec::new();
    };
    let kind = cur.kind;
    // (メーカー, ファイル, 品番, 説明, 入るか)。メーカーがあれば登録されたカタログの品
    let mut out: Vec<(String, String, String, String, Option<bool>)> = Vec::new();
    let fits = |raw: &Value| held.map(|d| lensbench_catalog::spec::fits_row(raw, d));
    if let Some(c) = m
        .catalog_file()
        .and_then(|f| lensbench_project::UserCatalog::load_shared(&f).ok())
    {
        for (name, it) in &c.items {
            if name == m.item() || it.mech().is_none() || it.kind != kind {
                continue;
            }
            let raw = serde_json::to_value(it).unwrap_or_default();
            let info = lensbench_gui_model::mech::info(it);
            out.push((
                m.vendor().to_string(),
                m.catalog().to_string(),
                name.clone(),
                info,
                fits(&raw),
            ));
        }
    }
    for r in lenses
        .iter()
        .filter(|r| r.kind == RowKind::Mech && !r.is_incomplete())
    {
        let same_kind = kind.is_none_or(|k| k.as_str() == r.category);
        let dup = out.iter().any(|o| o.0 == r.vendor && o.2 == r.part);
        if !same_kind || dup || (r.vendor == m.vendor() && r.part == m.item()) {
            continue;
        }
        out.push((
            r.vendor.clone(),
            String::new(),
            r.part.clone(),
            row_detail(r),
            fits(&r.raw),
        ));
    }
    // 入るものを先に、品番の順
    out.sort_by(|a, b| {
        (a.4 == Some(false))
            .cmp(&(b.4 == Some(false)))
            .then(a.2.cmp(&b.2))
    });
    out
}

/// 「品を変える…」: 置く所・保持・座・つなぎ・反転は残し、カタログのファイルと品番だけ替える（Ctrl+Z で戻る）
fn change_ui(ui: &mut Ui, m: &mut MechPlacement, lenses: &[LensRow], held: Option<f64>) {
    lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Change item…"), |ui| {
        let cands = candidates(m, lenses, held);
        if cands.is_empty() {
            ui.weak(tr("No other part of the same kind in the catalogs"));
            return;
        }
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for (vendor, cat, item, info, fit) in cands {
                let label = if fit == Some(false) {
                    format!("⚠ {item}  {info}")
                } else {
                    format!("{item}  {info}")
                };
                let hover = if fit == Some(false) {
                    format!("{}\n{vendor}{cat}", tr("The held element does not fit the holding diameter"))
                } else {
                    if vendor.is_empty() { cat.clone() } else { vendor.clone() }
                };
                if ui.button(label).on_hover_text(hover).clicked() {
                    m.set_part(&vendor, &cat, &item);
                    ui.close();
                }
            }
        });
    })
    .response
    .on_hover_text(tr("Replaces the item with another part of the same kind; placement, held elements, seat, connection and reversal are kept"));
}
