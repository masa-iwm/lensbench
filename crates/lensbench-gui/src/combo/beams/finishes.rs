//! 面の仕上げ（プロジェクトでは面の行・玉の縁・機構部品などの `scatter`・`reflectance`）の一覧と、足す・消す・変える欄（組合せの道具の列の「仕上げ」）。
//! 散乱と光を通さない面の反射率を、要素の面・玉の縁・機構部品に付ける。非順次の追跡と迷光の PST だけが使う。
//! 値は要素の面・玉の縁・機構部品にあるまま持ち、一覧（[`FinishSpec`]）は組合せが集めた見え方

use egui::{RichText, Ui};
use lensbench_core::scatter::{Finish, Scatter, ScatterModel, ScatterSide};
use lensbench_project::doc_ops::DocOp;
use lensbench_project::edit_ops::BlockFace;
use lensbench_project::finish::FinishSpec;
use lensbench_project::Project;
use serde_json::Value;

use super::super::Combo;
use crate::i18n::{tr, trf};
use crate::theme;

/// 組合せの仕上げ（無ければ空）。読めない値は誤り
#[cfg(test)]
pub(crate) fn finishes_of(c: &Combo) -> Result<Vec<FinishSpec>, String> {
    serde_json::from_value(Value::Array(c.finishes())).map_err(|e| e.to_string())
}

/// 仕上げを組合せに書く（要素の面・玉の縁・機構部品に。書けない項目は捨てる）
pub(crate) fn set_finishes(c: &mut Combo, v: &[FinishSpec]) {
    let list = v
        .iter()
        .map(|f| serde_json::to_value(f).unwrap_or(Value::Null))
        .collect();
    c.set_finishes(list);
}

/// 仕上げの対象の種類
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Target {
    Face,
    Edge,
    Mech,
}

impl Target {
    fn of(f: &FinishSpec) -> Target {
        if f.edge.is_some() {
            Target::Edge
        } else if f.mech.is_some() {
            Target::Mech
        } else {
            Target::Face
        }
    }

    fn label(self) -> &'static str {
        match self {
            Target::Face => tr("Surface"),
            Target::Edge => tr("Lens edge"),
            Target::Mech => tr("Mechanical part"),
        }
    }
}

fn model_label(m: Option<ScatterModel>) -> &'static str {
    match m {
        None => tr("(none)"),
        Some(ScatterModel::Lambert) => tr("Lambertian"),
        Some(ScatterModel::Gauss) => tr("Gaussian"),
        Some(ScatterModel::Abg) => "ABg",
    }
}

fn side_label(s: ScatterSide) -> &'static str {
    match s {
        ScatterSide::Both => tr("Reflect and transmit"),
        ScatterSide::Reflect => tr("Reflect only"),
        ScatterSide::Transmit => tr("Transmit only"),
    }
}

/// 仕上げの誤り（対象・値の範囲。ブロックの有無は展開で見る）
pub(crate) fn problems(v: &[FinishSpec]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, f) in v.iter().enumerate() {
        let k = i + 1;
        let empty = |b: &Option<BlockFace>| b.as_ref().is_some_and(|b| b.block.trim().is_empty());
        if empty(&f.face) || empty(&f.edge) || f.mech.as_ref().is_some_and(|m| m.trim().is_empty())
        {
            out.push(trf("Finish {}: choose the target", &[&k]));
            continue;
        }
        let g = Finish {
            surface: f.face.as_ref().map(|_| 0),
            edge: f.edge.as_ref().map(|_| 0),
            mech: f.mech.clone(),
            reflect: f.reflect,
            scatter: f.scatter.clone(),
        };
        if let Err(e) = g.check() {
            out.push(trf(
                "Finish {}: {}",
                &[&k, &lensbench_core::i18n::tr(&e.to_string())],
            ));
        }
    }
    out
}

/// 光学面の要素（id のある要素）と、縁のある要素（玉・自作の玉）の id、機構部品の名前
struct Choices {
    blocks: Vec<String>,
    lenses: Vec<String>,
    mechs: Vec<String>,
}

/// 組合せの仕上げの一覧と選べる対象（組合せの版ごとに 1 度だけ作る、[`crate::doc_view::ViewCache::finishes`]）。
/// 一覧は要素のブロック・機構部品を全部読んで集めるので、毎画面は作らない
pub(crate) struct FinishView {
    now: Result<Vec<FinishSpec>, String>,
    ch: Choices,
}

impl FinishView {
    /// 文書 p の仕上げと選べる対象
    pub(crate) fn build(p: &Project) -> FinishView {
        FinishView {
            now: lensbench_combo::beam_doc::finishes(p),
            ch: Choices {
                blocks: lensbench_combo::beam_doc::elem_ids(p),
                // 縁の仕上げは玉のブロック（カタログ・自作・.zmx の玉）に書ける
                lenses: lensbench_combo::beam_doc::lens_ids(p),
                mechs: p.mechanics.iter().map(|m| m.name.clone()).collect(),
            },
        }
    }
}

/// 道具の列の「仕上げ」のメニュー: 仕上げの一覧と、足す・消す・変える欄。変えたら文書 p の操作。fv は文書の版の
/// 一覧（当てた後は次の画面で作り直される）
pub(crate) fn menu(
    ui: &mut Ui,
    p: &Project,
    fv: &FinishView,
) -> Option<Result<Vec<DocOp>, String>> {
    let now = match &fv.now {
        Ok(v) => v.clone(),
        Err(e) => {
            ui.label(RichText::new(tr("Finishes")).color(theme::weak_text(ui.visuals())))
                .on_hover_text(trf(
                    "The finishes of this project can't be edited here ({})",
                    &[&e],
                ));
            return None;
        }
    };
    // 行は下書き（足した順・まだ書けない行も持つ）。組合せの仕上げが外で変わったら（元に戻す・開き直し）作り直す
    let did = egui::Id::unique("combo-finishes-draft");
    let mut draft: FinishDraft = ui.data(|m| m.get_temp(did)).unwrap_or_default();
    if draft.synced != now {
        draft = FinishDraft {
            synced: now.clone(),
            rows: now,
        };
    }
    let mut v = draft.rows.clone();
    let title = if v.is_empty() {
        tr("Finishes").to_string()
    } else {
        format!("{} ({})", tr("Finishes"), v.len())
    };
    let before = v.clone();
    let ch = &fv.ch;
    super::tool_window(ui, &title, "combo-finishes", 640.0, |ui| {
        ui.label(
            RichText::new(tr(
                "Scatter and reflectance of surfaces, lens edges and mechanical parts. Only the non-sequential trace and the stray light PST use them",
            ))
            .small()
            .color(theme::weak_text(ui.visuals())),
        );
        let mut drop = None;
        egui::Grid::new("combo_finishes")
            .striped(true)
            .num_columns(6)
            .show(ui, |ui| {
                for h in [
                    tr("Applies to"),
                    "",
                    tr("Reflectance"),
                    tr("Scatter"),
                    "",
                    "",
                ] {
                    ui.label(RichText::new(h).small().strong());
                }
                ui.end_row();
                for (i, f) in v.iter_mut().enumerate() {
                    row(ui, i, f, ch);
                    if ui
                        .small_button("✖")
                        .on_hover_text(tr("Remove the finish"))
                        .clicked()
                    {
                        drop = Some(i);
                    }
                    ui.end_row();
                }
            });
        if let Some(i) = drop {
            v.remove(i);
        }
        if ui.button(trf("+ {}", &[&tr("Add a finish")])).clicked() {
            v.push(FinishSpec {
                mech: ch.mechs.first().cloned(),
                face: ch
                    .mechs
                    .is_empty()
                    .then(|| face(ch.blocks.first().cloned().unwrap_or_default())),
                scatter: Some(Scatter::lambert(0.01)),
                ..Default::default()
            });
        }
        for p in problems(&v) {
            ui.colored_label(theme::error(ui.visuals()), p);
        }
    });
    if v == before {
        ui.data_mut(|m| m.insert_temp(did, draft));
        return None;
    }
    let r = lensbench_combo::beam_doc::finish_ops(p, &v).map(|(ops, back)| {
        draft.synced = back;
        ops
    });
    draft.rows = v;
    ui.data_mut(|m| m.insert_temp(did, draft));
    Some(r)
}

/// 仕上げの窓の行の下書き: 最後に文書から読んだ（書いた）一覧と、窓の行
#[derive(Clone, Default)]
struct FinishDraft {
    synced: Vec<FinishSpec>,
    rows: Vec<FinishSpec>,
}

/// tour の見本: 最初の玉の縁を黒く塗り（反射率 4 %）、最初の要素の面に Lambert の散乱（1 %）を置く
pub(crate) fn tour_sample(c: &mut Combo) {
    let lenses: Vec<String> = c
        .ids_all()
        .into_iter()
        .filter(|(l, id)| {
            !id.is_empty()
                && c.get(l).is_some_and(|p| {
                    matches!(p.typed_block(), lensbench_project::Block::Lens { .. })
                })
        })
        .map(|(_, id)| id)
        .collect();
    let blocks: Vec<String> = c
        .ids_all()
        .into_iter()
        .map(|x| x.1)
        .filter(|id| !id.is_empty())
        .collect();
    let mut v = Vec::new();
    if let Some(l) = lenses.first() {
        v.push(FinishSpec {
            edge: Some(face(l.clone())),
            reflect: Some(0.04),
            ..Default::default()
        });
    }
    if let Some(b) = blocks.first() {
        v.push(FinishSpec {
            face: Some(face(b.clone())),
            scatter: Some(Scatter::lambert(0.01)),
            ..Default::default()
        });
    }
    set_finishes(c, &v);
}

fn face(block: String) -> BlockFace {
    BlockFace {
        block,
        surface: 0,
        coordbrk: false,
        back: false,
        pass: 0,
    }
}

/// 1 行の欄: 対象の種類・対象・反射率・散乱のモデルと値（Grid の升ごとに描くので、id は行の番号 i つき）
fn row(ui: &mut Ui, i: usize, f: &mut FinishSpec, ch: &Choices) {
    // 対象の種類と対象
    let mut t = Target::of(f);
    let was = t;
    egui::ComboBox::from_id_salt(("finish-target", i))
        .selected_text(t.label())
        .show_ui(ui, |ui| {
            for x in [Target::Face, Target::Edge, Target::Mech] {
                ui.selectable_value(&mut t, x, x.label());
            }
        })
        .response
        .accessible_name(tr("Applies to"));
    if t != was {
        let block = f
            .face
            .take()
            .or(f.edge.take())
            .map(|b| b.block)
            .unwrap_or_else(|| ch.blocks.first().cloned().unwrap_or_default());
        f.mech = None;
        match t {
            Target::Face => f.face = Some(face(block)),
            Target::Edge => {
                let b = if ch.lenses.contains(&block) {
                    block
                } else {
                    ch.lenses.first().cloned().unwrap_or_default()
                };
                f.edge = Some(face(b));
            }
            Target::Mech => f.mech = Some(ch.mechs.first().cloned().unwrap_or_default()),
        }
        // 光学面に反射率は書けない
        if t == Target::Face {
            f.reflect = None;
        }
    }
    ui.horizontal(|ui| match t {
        Target::Face | Target::Edge => {
            let ids = if t == Target::Face { &ch.blocks } else { &ch.lenses };
            let b = if t == Target::Face { &mut f.face } else { &mut f.edge };
            let b = b.get_or_insert_with(|| face(String::new()));
            let shown = if b.block.is_empty() { tr("(none)").to_string() } else { b.block.clone() };
            egui::ComboBox::from_id_salt(("finish-block", i))
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for id in ids {
                        ui.selectable_value(&mut b.block, id.clone(), id.as_str());
                    }
                })
                .response
                .accessible_name(tr("Element"));
            ui.add(
                egui::DragValue::new(&mut b.surface)
                    .range(0..=99)
                    .prefix(format!("{} ", tr("Surface"))),
            )
            .on_hover_text(if t == Target::Face {
                tr("Surface of the element from 0 (a stop or an aperture: the plate outside the opening)")
            } else {
                tr("A surface of the lens from 0 (the edge of that lens)")
            });
        }
        Target::Mech => {
            let m = f.mech.get_or_insert_with(String::new);
            let shown = if m.is_empty() { tr("(none)").to_string() } else { m.clone() };
            egui::ComboBox::from_id_salt(("finish-mech", i))
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for n in &ch.mechs {
                        ui.selectable_value(m, n.clone(), n.as_str());
                    }
                })
                .response
                .accessible_name(tr("Mechanical part"));
        }
    });
    // 反射率（光を通さない面: 機構部品・絞りの板・塗った縁）
    ui.horizontal(|ui| {
        let mut on = f.reflect.is_some();
        let can = t != Target::Face;
        ui.add_enabled(can, egui::Checkbox::without_text(&mut on))
            .on_hover_text(if can {
                tr("Reflectance of the opaque surface (the rest is absorbed). On a lens edge it makes the edge opaque (a painted edge)")
            } else {
                tr("The reflection of an optical surface comes from the Fresnel equations with its coating")
            });
        if !can {
            on = false;
        }
        match (on, f.reflect) {
            (false, _) => f.reflect = None,
            (true, None) => f.reflect = Some(0.04),
            _ => {}
        }
        if let Some(r) = &mut f.reflect {
            ui.add(egui::DragValue::new(r).range(0.0..=1.0).speed(0.005).max_decimals(4));
        }
    });
    // 散乱のモデルと値
    let mut model = f.scatter.as_ref().map(|s| s.model);
    egui::ComboBox::from_id_salt(("finish-model", i))
        .selected_text(model_label(model))
        .show_ui(ui, |ui| {
            for m in [
                None,
                Some(ScatterModel::Lambert),
                Some(ScatterModel::Gauss),
                Some(ScatterModel::Abg),
            ] {
                ui.selectable_value(&mut model, m, model_label(m));
            }
        })
        .response
        .accessible_name(tr("Scatter"));
    match model {
        None => f.scatter = None,
        Some(m) => {
            let s = f.scatter.get_or_insert_with(|| Scatter::lambert(0.01));
            if s.model != m {
                *s = match m {
                    ScatterModel::Lambert => Scatter {
                        on: s.on,
                        ..Scatter::lambert(0.01)
                    },
                    ScatterModel::Gauss => Scatter {
                        model: m,
                        fraction: 0.01,
                        sigma: 0.05,
                        on: s.on,
                        ..Default::default()
                    },
                    ScatterModel::Abg => Scatter {
                        model: m,
                        a: 1e-3,
                        b: 1e-3,
                        g: 2.0,
                        on: s.on,
                        ..Default::default()
                    },
                };
            }
        }
    }
    ui.horizontal(|ui| {
        let Some(s) = &mut f.scatter else {
            return;
        };
        let num = |ui: &mut Ui, v: &mut f64, name: &str, hint: &str| {
            ui.add(egui::DragValue::new(v).speed(1e-3).max_decimals(6).prefix(format!("{name} ")))
                .on_hover_text(hint.to_string());
        };
        match s.model {
            ScatterModel::Lambert | ScatterModel::Gauss => {
                num(ui, &mut s.fraction, tr("Fraction"), tr("Fraction of the light that scatters (0 to 1)"));
                if s.model == ScatterModel::Gauss {
                    num(ui, &mut s.sigma, "σ", tr("Width of the Gaussian in direction cosine space"));
                }
            }
            ScatterModel::Abg => {
                let h = tr("BSDF = A / (B + |β − β0|^g) [1/sr]; the scattered fraction follows from the BSDF");
                num(ui, &mut s.a, "A", h);
                num(ui, &mut s.b, "B", h);
                num(ui, &mut s.g, "g", h);
            }
        }
        let mut depol = s.depolarizes();
        if ui
            .checkbox(&mut depol, tr("Depolarize"))
            .on_hover_text(tr(
                "The scattered rays lose the polarization (linear polarization in a random direction). Off keeps it, projected onto the plane across the scattered direction. Default: Lambertian loses it, Gaussian and ABg keep it",
            ))
            .changed()
        {
            // 既定と同じなら書かない
            let def = Scatter {
                depolarize: None,
                ..s.clone()
            }
            .depolarizes();
            s.depolarize = (depol != def).then_some(depol);
        }
        egui::ComboBox::from_id_salt(("finish-side", i))
            .selected_text(side_label(s.on))
            .show_ui(ui, |ui| {
                for x in [ScatterSide::Both, ScatterSide::Reflect, ScatterSide::Transmit] {
                    ui.selectable_value(&mut s.on, x, side_label(x));
                }
            })
            .response
            .accessible_name(tr("Scatter side"));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 仕上げは組合せでは一覧で持ち、プロジェクトでは面の行・機構部品の項目に書いて読み戻せる。誤りは一覧に出る
    #[test]
    fn finishes_round_trip_through_the_project() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
        let txt = std::fs::read_to_string(dir.join("P19_tube_cage.json")).unwrap();
        let mut c = Combo::from_project(&serde_json::from_str(&txt).unwrap(), &dir).unwrap();
        assert!(finishes_of(&c).unwrap().is_empty());
        let v = vec![
            FinishSpec {
                face: Some(face("L1".into())),
                scatter: Some(Scatter::lambert(0.02)),
                ..Default::default()
            },
            FinishSpec {
                mech: Some("tube".into()),
                reflect: Some(0.05),
                ..Default::default()
            },
        ];
        set_finishes(&mut c, &v);
        let p = c.project();
        assert!(p.get("finishes").is_none());
        let l1 = p["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["id"] == "L1")
            .unwrap();
        assert_eq!(l1["source"]["surfaces"][0]["scatter"]["model"], "lambert");
        assert_eq!(p["mechanics"][0]["reflectance"], 0.05);
        let back = Combo::from_project(&p, &dir).unwrap();
        assert_eq!(finishes_of(&back).unwrap(), v);
        assert!(problems(&v).is_empty(), "{:?}", problems(&v));
        let mut bad = v.clone();
        bad[0].scatter = Some(Scatter::lambert(2.0));
        bad[1].mech = Some(String::new());
        assert_eq!(problems(&bad).len(), 2, "{:?}", problems(&bad));
        // 光学面に反射率だけ・何も無い面は誤り
        let none = vec![FinishSpec {
            face: Some(face("L1".into())),
            ..Default::default()
        }];
        assert_eq!(problems(&none).len(), 1);
        // 偏光を失うかは既定と違うときだけ書く
        let mut d = v.clone();
        d[0].scatter.as_mut().unwrap().depolarize = Some(false);
        set_finishes(&mut c, &d);
        let p = c.project();
        assert_eq!(
            finishes_of(&Combo::from_project(&p, &dir).unwrap()).unwrap(),
            d
        );
        set_finishes(&mut c, &[]);
        assert!(c.finishes().is_empty());
        assert!(
            finishes_of(&Combo::from_project(&c.project(), &dir).unwrap())
                .unwrap()
                .is_empty()
        );
    }

    /// 玉 1 枚の文書
    pub(super) fn one_lens() -> Project {
        let mut c = Combo::with_elems(vec![crate::combo::Pick::new(crate::combo::ElemKind::Lens)]);
        c.freeze_ids();
        c.to_project().unwrap()
    }

    fn now(p: &Project) -> Vec<FinishSpec> {
        lensbench_combo::beam_doc::finishes(p).unwrap()
    }

    /// 仕上げの窓は中のクリック（足す・入れ子の一覧で選ぶ）で閉じない。メニューだった頃は押すたびに閉じていた
    #[test]
    fn finishes_window_stays_open_while_editing() {
        use egui_kittest::kittest::{by, Queryable};
        let _g = crate::serve_lock();
        crate::i18n::set(crate::i18n::Lang::En);
        let mut h = egui_kittest::Harness::builder()
            .allow_missing_glyphs()
            .with_size(egui::vec2(900.0, 900.0))
            .build_ui_state(
                |ui, p: &mut Project| {
                    // ボタンを下げておく（窓が左上に出るとボタンより上にかぶる）
                    ui.add_space(200.0);
                    let fv = FinishView::build(p);
                    if let Some(r) = menu(ui, p, &fv) {
                        *p = lensbench_project::doc_ops::apply(p, &r.unwrap()).unwrap();
                    }
                },
                one_lens(),
            );
        h.run_steps(1);
        let button = h.get_by_label("Finishes").rect();
        h.get_by_label("Finishes").click();
        h.run_steps(2);
        // 窓はボタンの下に出る
        let add = h.get_by_label("+ Add a finish");
        assert!(
            add.rect().top() > button.bottom(),
            "{:?} {button:?}",
            add.rect()
        );
        add.click();
        h.run_steps(2);
        assert_eq!(now(h.state()).len(), 1);
        h.get(
            by().label("Applies to")
                .role(egui::accesskit::Role::ComboBox),
        )
        .click();
        h.run_steps(2);
        h.get_by_label("Lens edge").click();
        h.run_steps(2);
        let v = now(h.state());
        assert!(v[0].edge.is_some(), "{v:?}");
        // 窓はまだ開いていて、もう 1 つ足せる
        h.get_by_label("+ Add a finish").click();
        h.run_steps(2);
        assert_eq!(now(h.state()).len(), 2);
    }
}

#[cfg(test)]
mod view_tests {
    /// 仕上げの一覧は文書の版ごとに 1 度だけ作る（毎画面、要素のブロックを全部読んで集め直さない）
    #[test]
    fn finish_view_is_built_once_per_revision() {
        let c = super::tests::one_lens();
        let views = crate::doc_view::ViewCache::default();
        views.set_rev(1);
        let a = views.finishes(&c);
        assert!(std::rc::Rc::ptr_eq(&a, &views.finishes(&c)));
        views.set_rev(1);
        assert!(std::rc::Rc::ptr_eq(&a, &views.finishes(&c)));
        views.set_rev(2);
        assert!(!std::rc::Rc::ptr_eq(&a, &views.finishes(&c)));
    }
}
