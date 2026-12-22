//! 光束の組（プロジェクトの `beams`）を選ぶ・足すメニュー（組合せの道具の列の「光束」）、状態・光束の一覧（条件の帯）と、
//! 光束 1 つの欄（右の設定、`app/beam_ui.rs`）。値は文書の `beams` にプロジェクトの形のまま持ち、保存・読み込みは
//! そのまま往復する

use egui::{RichText, Ui};
use lensbench_docedit::selection::Pick;
use lensbench_project::doc_ops::DocOp;
use lensbench_project::light::LightSource;
use lensbench_project::{Beam, BeamRole, BsFace, Project, TurnFace};

use super::FigAct;

pub(crate) mod finishes;
use lensbench_gui_base::i18n::{n_, tr, trf};
use lensbench_gui_kit::theme;

/// 光束の組の誤り（プロジェクトの検査と同じ: 名前の空・重なり・状態の名前と同じ・干渉の参照球の名前・無い状態・
/// 経路の文字・折り返す面のブロック）。has_state は状態の名前があるか
pub(crate) fn problems(has_state: impl Fn(&str) -> bool, v: &[Beam]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, b) in v.iter().enumerate() {
        let n = b.name.trim();
        if n.is_empty() {
            out.push(trf("Beam {}: the name is empty", &[&(i + 1)]));
            continue;
        }
        if ["0", "ref", "reference"].contains(&n.to_ascii_lowercase().as_str()) {
            out.push(trf(
                "Beam {}: 0, ref and reference mean the reference sphere in interference",
                &[&n],
            ));
        }
        if v[..i].iter().any(|x| x.name.trim() == n) {
            out.push(trf("Two or more beams are named {}", &[&n]));
        }
        if has_state(n) {
            out.push(trf("Beam {}: a state has the same name", &[&n]));
        }
        if let Some(st) = &b.state {
            if !has_state(st) {
                out.push(trf("Beam {}: no state {}", &[&n, st]));
            }
        }
        if b.turn.iter().any(|t| t.block.trim().is_empty()) {
            out.push(trf("Beam {}: choose the lens to turn back at", &[&n]));
        }
    }
    out
}

fn role_label(r: Option<BeamRole>) -> &'static str {
    match r {
        None => tr("(none)"),
        Some(BeamRole::Sample) => tr("Sample beam"),
        Some(BeamRole::Reference) => tr("Reference beam"),
        Some(BeamRole::Stray) => tr("Stray light"),
    }
}

/// 新しい光束の名前（beam1、beam2…で、光束・状態と重ならないもの）
fn new_name(has_state: impl Fn(&str) -> bool, v: &[Beam]) -> String {
    (1..)
        .map(|k| format!("beam{k}"))
        .find(|n| !v.iter().any(|b| b.name == *n) && !has_state(n))
        .unwrap_or_default()
}

/// 迷光の光束（BS の経路 path・折り返す面の並び turn）を文書 p に足す操作（非順次の経路の表から）。同じ光束が
/// あれば足さない。足した（か同じだった）光束の名前と、操作（同じだったら空）
pub(crate) fn add_stray(
    p: &Project,
    path: Option<String>,
    turn: Vec<TurnFace>,
) -> Result<(String, Vec<lensbench_project::doc_ops::DocOp>), String> {
    let mut v = p.beams.clone();
    if let Some(b) = v
        .iter()
        .find(|b| b.path == path && b.turn == turn && b.state.is_none())
    {
        return Ok((b.name.clone(), Vec::new()));
    }
    let has_state = |n: &str| p.states.iter().any(|s| s.name == n);
    let name = (1..)
        .map(|k| format!("stray{k}"))
        .find(|n| !v.iter().any(|b| b.name == *n) && !has_state(n))
        .unwrap_or_default();
    v.push(Beam {
        name: name.clone(),
        path,
        state: None,
        role: Some(BeamRole::Stray),
        source: None,
        turn,
        analyze: true,
    });
    Ok((name, lensbench_docedit::beam_doc::beam_ops(p, &v)?))
}

/// 光源を 1 つ足した並びの新しい光源（id は空いている `S1`・`S2`…、1 mW、系の波長と開口）
pub(crate) fn new_source(v: &[LightSource]) -> LightSource {
    LightSource {
        id: (1..)
            .map(|k| format!("S{k}"))
            .find(|id| !v.iter().any(|s| &s.id == id))
            .unwrap_or_default(),
        catalog: None,
        power_w: Some(1e-3),
        from_beam: None,
        spectrum: None,
        emission: None,
    }
}

/// 光束を 1 つ足す（名前は空いている `beam1`…）。足した光束の名前と、足した並び
pub(crate) fn added(p: &Project) -> (String, Vec<Beam>) {
    let name = new_name(|n| p.states.iter().any(|s| s.name == n), &p.beams);
    let mut v = p.beams.clone();
    v.push(Beam {
        name: name.clone(),
        path: None,
        state: None,
        role: None,
        source: None,
        turn: Vec::new(),
        analyze: true,
    });
    (name, v)
}

/// 道具の列の「光束」のメニュー: 光束・光源を選ぶ（右の設定で変える）・足す。足したものは選ぶ
pub(crate) fn menu(ui: &mut Ui, p: &Project, out: &mut Vec<FigAct>) {
    let title = if p.beams.is_empty() {
        tr("Beams").to_string()
    } else {
        format!("{} ({})", tr("Beams"), p.beams.len())
    };
    lensbench_gui_kit::widgets::menu::menu_button(ui, title, |ui| {
        for b in &p.beams {
            if ui.button(b.name.as_str()).clicked() {
                out.push(FigAct::Pick(Pick::Beam(b.name.clone())));
                ui.close();
            }
        }
        if ui.button(trf("+ {}", &[&tr("Add a beam")])).clicked() {
            let (name, v) = added(p);
            out.push(FigAct::Doc(lensbench_docedit::beam_doc::beam_ops(p, &v)));
            out.push(FigAct::Pick(Pick::Beam(name)));
            ui.close();
        }
        ui.separator();
        ui.label(
            RichText::new(tr("Light sources"))
                .small()
                .color(theme::weak_text(ui.visuals())),
        );
        for s in &p.sources {
            if ui.button(s.id.as_str()).clicked() {
                out.push(FigAct::Pick(Pick::Source(s.id.clone())));
                ui.close();
            }
        }
        if ui.button(tr("Add source")).clicked() {
            let mut v = p.sources.clone();
            let s = new_source(&v);
            let id = s.id.clone();
            v.push(s);
            let ops = serde_json::to_value(v).map_err(|e| e.to_string()).map(|v| {
                vec![DocOp::SetProject {
                    fields: serde_json::Map::from_iter([("sources".to_string(), v)]),
                }]
            });
            out.push(FigAct::Doc(ops));
            out.push(FigAct::Pick(Pick::Source(id)));
            ui.close();
        }
    })
    .response
    .on_hover_text(tr(BEAM_HINT));
}

/// 光束の説明（メニューと右の設定）
pub(crate) const BEAM_HINT: &str = n_("Named beam splitter paths. Choose a beam by name like a state (analyses, interference, overlays in the layout). Turn back makes the beam return by the partial reflection at a lens or BS surface");

/// 状態・光束の選びの名前（光束があれば光束も選べる）
pub(crate) fn state_label(p: &Project) -> &'static str {
    if p.beams.is_empty() {
        tr("State")
    } else {
        tr("State or beam")
    }
}

/// 状態か光束を 1 つ選ぶ一覧（条件の帯とレイアウトの札）。光束を選ぶと図も解析も光束の経路・状態・折り返しの系になる。
/// 選び直したら操作
pub(crate) fn state_combo(
    ui: &mut Ui,
    salt: &str,
    p: &Project,
    v: &lensbench_docedit::gui_view::GuiView,
) -> (egui::Response, Option<FigAct>) {
    let mut act = None;
    let r = egui::ComboBox::from_id_salt(salt)
        .selected_text(v.shown().unwrap_or(tr("Base")))
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(v.shown().is_none(), tr("Base"))
                .clicked()
            {
                act = Some(FigAct::State(None));
            }
            for s in &p.states {
                let on = v.beam.is_none() && v.state.as_ref() == Some(&s.name);
                if ui.selectable_label(on, s.name.as_str()).clicked() && !on {
                    act = Some(FigAct::State(Some(s.name.clone())));
                }
            }
            if !p.beams.is_empty() {
                ui.separator();
                ui.label(
                    RichText::new(tr("Beams"))
                        .small()
                        .color(theme::weak_text(ui.visuals())),
                );
            }
            for b in &p.beams {
                let on = v.beam.as_ref() == Some(&b.name);
                if ui.selectable_label(on, b.name.as_str()).clicked() && !on {
                    act = Some(FigAct::Beam(b.name.clone()));
                }
            }
        })
        .response;
    (r, act)
}

/// 光束 b の欄（経路・状態・役割・折り返し・解析の既定の組に入れるか）。名前と光源は呼ぶ側
pub(crate) fn fields(ui: &mut Ui, p: &Project, b: &mut Beam) {
    let lenses = lensbench_docedit::beam_doc::lens_ids(p);
    let bs = lensbench_docedit::beam_doc::bs_faces(p);
    ui.label(tr("BS path"));
    let mut path = b.path.clone().unwrap_or_default();
    ui.add(
        egui::TextEdit::singleline(&mut path)
            .desired_width(64.0)
            .hint_text(tr("Default")),
    )
    .accessible_name(tr("BS path"))
    .on_hover_text(tr(
        "T (transmit) and R (reflect) at each BS in the order passed. Empty uses the path of the state or the combination",
    ));
    let path: String = path
        .chars()
        .map(|c| c.to_ascii_uppercase())
        .filter(|c| matches!(c, 'T' | 'R'))
        .collect();
    b.path = (!path.is_empty()).then_some(path);
    ui.end_row();
    ui.label(tr("State"));
    let shown = b.state.clone().unwrap_or_else(|| tr("(none)").to_string());
    egui::ComboBox::from_id_salt("beam_state")
        .selected_text(shown)
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut b.state, None, tr("(none)"));
            for s in &p.states {
                ui.selectable_value(&mut b.state, Some(s.name.clone()), s.name.as_str());
            }
        })
        .response
        .accessible_name(tr("State of the beam"));
    ui.end_row();
    ui.label(tr("Role"));
    egui::ComboBox::from_id_salt("beam_role")
        .selected_text(role_label(b.role))
        .show_ui(ui, |ui| {
            for r in [
                None,
                Some(BeamRole::Sample),
                Some(BeamRole::Reference),
                Some(BeamRole::Stray),
            ] {
                ui.selectable_value(&mut b.role, r, role_label(r));
            }
        })
        .response
        .accessible_name(tr("Role"));
    ui.end_row();
    ui.label(tr("Turn back at"));
    turn_cell(ui, b, &lenses, &bs);
    ui.end_row();
    ui.label(tr("Analyze"));
    ui.checkbox(&mut b.analyze, "")
        .accessible_name(tr("Analyze"))
        .on_hover_text(tr("Include the beam in the default set of the analyses"));
    ui.end_row();
}

/// tour の見本: 試験の腕（TR）と参照の腕（RR）の光束にする操作
pub(crate) fn tour_sample(
    p: &lensbench_project::Project,
) -> Result<Vec<lensbench_project::doc_ops::DocOp>, String> {
    let beam = |name: &str, path: &str, role| Beam {
        name: name.into(),
        path: Some(path.into()),
        state: None,
        role: Some(role),
        source: None,
        turn: Vec::new(),
        analyze: true,
    };
    lensbench_docedit::beam_doc::beam_ops(
        p,
        &[
            beam("test_arm", "TR", BeamRole::Sample),
            beam("ref_arm", "RR", BeamRole::Reference),
        ],
    )
}

/// 道具の窓（[`tool_window`]）の開いているかを覚える id（レイアウトのパネルは 1 枚だけなので、パネルによらない）
fn tool_window_id(key: &str) -> egui::Id {
    egui::Id::unique(("combo-tool-window", key))
}

/// 道具の窓（"combo-finishes"）を開く・閉じる（tour が窓を撮るとき）
pub(crate) fn set_tool_window(ctx: &egui::Context, key: &str, open: bool) {
    ctx.data_mut(|d| d.insert_temp(tool_window_id(key), open));
}

/// 表を開く窓: ボタンで開く・閉じる。中のクリック（入れ子の一覧を含む）では閉じない。メニューは中のクリックで
/// 閉じるので、欄を直す表には使わない
pub(super) fn tool_window(
    ui: &mut Ui,
    title: &str,
    key: &str,
    width: f32,
    add: impl FnOnce(&mut Ui),
) {
    let id = tool_window_id(key);
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let b = ui.selectable_label(open, title);
    if b.clicked() {
        open = !open;
    }
    // ボタンのすぐ下に出す（左上だとメニューの列にかぶる）。動かすまではボタンについて行く: 光束を足すと
    // レイアウトの上に光束を選ぶ行が出て道具の列が下がり、置いたままの窓がボタンにかぶって閉じられなくなる
    let below = b.rect.left_bottom() + egui::vec2(0.0, 4.0);
    let placed_id = id.with("placed");
    let placed = open && ui.data(|d| d.get_temp::<bool>(placed_id)).unwrap_or(false);
    let win_id = id.with("win");
    // egui 0.37 の窓は題の帯でつかむ形のとき current_pos を前の位置で上書きするので、覚えている位置を直に替える
    if !placed {
        if let Some(mut st) = egui::AreaState::load(ui.ctx(), win_id) {
            if st.pivot_pos != Some(below) {
                st.pivot_pos = Some(below);
                ui.ctx().memory_mut(|m| {
                    m.areas_mut()
                        .set_state(egui::LayerId::new(egui::Order::Middle, win_id), st)
                });
            }
        }
    }
    let w = egui::Window::new(title)
        .id(win_id)
        .default_pos(below)
        .open(&mut open)
        .default_width(width)
        .resizable(true)
        .collapsible(false);
    // 持って動かした・左か上の縁で大きさを変えたら（ドラッグの間に窓の角が動いたら）、その後は置いた所に
    let dragging = ui.input(|i| i.pointer.is_decidedly_dragging());
    let moved = w
        .show(ui.ctx(), add)
        .is_some_and(|r| dragging && r.response.rect.min.distance(below) > 2.0);
    ui.data_mut(|d| d.insert_temp(placed_id, placed || moved));
    ui.data_mut(|d| d.insert_temp(id, open));
}

/// 折り返す面の欄: 折り返しごとに玉の id・面の番号（座標ブレークを除いて往路の番号で 0 から）・前の折り返しから
/// 何回目か。向きは折り返すごとに往・復・往…と入れ替わる。「＋」で次の折り返しを足す。最後の折り返しは BS の面
/// でもよい（bs は折り返せる BS の id と面。BS を選ぶと面の名前を選ぶ欄になり、「＋」は出さない）
fn turn_cell(ui: &mut Ui, b: &mut Beam, lenses: &[String], bs: &[(String, Vec<BsFace>)]) {
    let faces_of = |id: &str| bs.iter().find(|(x, _)| x == id).map(|(_, f)| f.as_slice());
    // ブロックを id に選び直した折り返し（BS なら最初の面、玉の面の番号は玉どうしなら残す）
    let pick = |id: String, old: Option<&TurnFace>| {
        let pass = old.map_or(0, |t| t.pass);
        match faces_of(&id) {
            Some(f) => TurnFace {
                block: id,
                surface: None,
                face: f.first().copied(),
                pass,
            },
            None => TurnFace {
                pass,
                ..TurnFace::lens(id, old.and_then(|t| t.surface).unwrap_or(0))
            },
        }
    };
    ui.vertical(|ui| {
        let mut drop = None;
        let n = b.turn.len();
        for k in 0..n.max(1) {
            ui.horizontal(|ui| {
                let now = b.turn.get(k).map(|t| t.block.clone());
                let mut block = now.clone();
                // BS の面の折り返しは並びの最後だけ
                let last = k + 1 >= n;
                egui::ComboBox::from_id_salt(("beam_turn", k))
                    .selected_text(now.clone().unwrap_or_else(|| tr("(none)").to_string()))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut block, None, tr("(none)"));
                        for id in lenses {
                            ui.selectable_value(&mut block, Some(id.clone()), id.as_str());
                        }
                        // 今の値は一覧に残す（読んだファイルで途中の行に BS があっても選び直せる）
                        for (id, _) in bs.iter().filter(|(x, _)| last || now.as_ref() == Some(x)) {
                            ui.selectable_value(&mut block, Some(id.clone()), id.as_str());
                        }
                    })
                    .response
                    .accessible_name(if k == 0 {
                        tr("Turn back at").to_string()
                    } else {
                        trf("Turn {} at", &[&(k + 1).to_string()])
                    })
                    .on_hover_text(tr(
                        "The lens or BS whose surface partly reflects the beam back along its way (ghost paths, back reflections in interferometers)",
                    ));
                if block != now {
                    match (block, b.turn.get_mut(k)) {
                        (None, _) => drop = Some(k),
                        (Some(id), Some(t)) => *t = pick(id, Some(t)),
                        (Some(id), None) => b.turn.push(pick(id, None)),
                    }
                }
                if let Some(t) = b.turn.get_mut(k) {
                    let on_bs = t.face.is_some();
                    if let Some(f) = t.face.as_mut() {
                        let list = faces_of(&t.block).unwrap_or_default();
                        egui::ComboBox::from_id_salt(("beam_turn_face", k))
                            .selected_text(f.name())
                            .show_ui(ui, |ui| {
                                for x in list {
                                    ui.selectable_value(f, *x, x.name());
                                }
                            })
                            .response
                            .accessible_name(tr("BS face"))
                            .on_hover_text(tr(
                                "The face of the BS that partly reflects the beam (a to d of a cube, front or back of a plate). After a reflection inside the BS, the next letter of the path chooses the port",
                            ));
                    } else {
                        let mut s = t.surface.unwrap_or(0);
                        ui.add(
                            egui::DragValue::new(&mut s)
                                .range(0..=99)
                                .prefix(format!("{} ", tr("Surface"))),
                        )
                        .on_hover_text(tr("Surface of the lens from 0"));
                        t.surface = Some(s);
                    }
                    ui.add(
                        egui::DragValue::new(&mut t.pass)
                            .range(0..=9)
                            .prefix(format!("{} ", tr("Pass"))),
                    )
                    .on_hover_text(if on_bs {
                        tr("Which pass through the BS since the last turn, in either direction (from 0)")
                    } else {
                        tr("Which pass through the lens since the last turn (from 0)")
                    });
                }
            });
        }
        if let Some(k) = drop {
            b.turn.remove(k);
        }
        // BS の面の折り返しは並びの最後
        if let Some(last) = b.turn.last().cloned().filter(|t| t.face.is_none()) {
            if ui
                .small_button("+")
                .on_hover_text(tr(
                    "Turn back again at another surface (the direction alternates: out, back, out…)",
                ))
                .clicked()
            {
                b.turn.push(next_turn(&last, n, lenses));
            }
        }
    });
}

/// 「＋」で足す次の折り返しの既定: n 個目（0 始まり）の折り返し last の後に、その向きでたどれる面。
/// 戻る道（n が奇数のあとの往路の逆）は last より手前の面（同じ玉の 1 つ前の面か、前の玉の面 0）、
/// 往路は先の面（同じ玉の次の面）。同じ玉・面 0 のままだとたどれない組み合わせになる
fn next_turn(last: &TurnFace, n: usize, lenses: &[String]) -> TurnFace {
    let s = last.surface.unwrap_or(0);
    let mut t = TurnFace::lens(last.block.clone(), s);
    // n 個の折り返しのあと: n が奇数なら次は戻る道で折り返す（1 つ目は往路、2 つ目は戻る道…）
    let back = n % 2 == 1;
    if back {
        if s > 0 {
            t.surface = Some(s - 1);
        } else if let Some(k) = lenses
            .iter()
            .position(|id| *id == last.block)
            .filter(|&k| k > 0)
        {
            t.block = lenses[k - 1].clone();
            t.surface = Some(0);
        }
    } else {
        t.surface = Some(s + 1);
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 光束はプロジェクトの形のまま持ち、文書に書いて読み戻せる。誤りは一覧に出る
    #[test]
    fn beams_round_trip_through_the_project() {
        let mut c = crate::combo::lens_doc(2.5, 5.0, &[5.0]);
        assert!(c.beams.is_empty());
        let v = vec![
            Beam {
                name: "test".into(),
                path: Some("TR".into()),
                state: None,
                role: Some(BeamRole::Sample),
                source: None,
                turn: Vec::new(),
                analyze: true,
            },
            Beam {
                name: "ghost".into(),
                path: None,
                state: None,
                role: Some(BeamRole::Stray),
                source: None,
                turn: vec![TurnFace::lens("L1", 1)],
                analyze: false,
            },
        ];
        c.beams = v.clone();
        let p = serde_json::to_value(&c).unwrap();
        assert_eq!(
            p["beams"][1]["turn"],
            serde_json::json!({"block": "L1", "surface": 1})
        );
        let e: Vec<lensbench_project::Beam> = serde_json::from_value(p["beams"].clone()).unwrap();
        assert_eq!(e, c.beams);
        let has = |n: &str| c.states.iter().any(|s| s.name == n);
        assert!(problems(has, &v).is_empty());
        let mut bad = v.clone();
        bad[1].name = "test".into();
        bad[0].state = Some("near".into());
        let p = problems(has, &bad);
        assert_eq!(p.len(), 2, "{p:?}");
        c.beams.clear();
        assert!(serde_json::to_value(&c).unwrap().get("beams").is_none());
        assert_eq!(new_name(has, &v), "beam1");
    }

    /// 非順次の表から足す迷光の光束: 名前は stray1…、同じ光束は二度足さない
    #[test]
    fn add_stray_appends_once() {
        use lensbench_project::doc_ops::apply;
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut p: Project = serde_json::from_str(
            &std::fs::read_to_string(root.join("examples/projects/P19_tube_cage.json")).unwrap(),
        )
        .unwrap();
        p.beams.clear();
        let t = TurnFace::lens("L1", 1);
        let add = |p: &mut Project, path: Option<&str>, turn: Vec<TurnFace>| {
            let (name, ops) = add_stray(p, path.map(String::from), turn).unwrap();
            let added = !ops.is_empty();
            *p = apply(p, &ops).unwrap();
            (name, added)
        };
        assert_eq!(
            add(&mut p, Some("TT"), vec![t.clone()]),
            ("stray1".into(), true)
        );
        assert_eq!(
            add(&mut p, Some("TT"), vec![t.clone()]),
            ("stray1".into(), false)
        );
        assert_eq!(add(&mut p, None, vec![t.clone()]), ("stray2".into(), true));
        // 2 回の折り返しは別の光束で、プロジェクトには並びで書く
        let two = vec![
            t.clone(),
            TurnFace {
                surface: Some(0),
                ..t.clone()
            },
        ];
        assert_eq!(add(&mut p, None, two.clone()), ("stray3".into(), true));
        assert_eq!(add(&mut p, None, two), ("stray3".into(), false));
        assert_eq!(
            serde_json::to_value(&p).unwrap()["beams"][2]["turn"],
            serde_json::json!([{"block": "L1", "surface": 1}, {"block": "L1", "surface": 0}])
        );
        let v = &p.beams;
        assert_eq!(v.len(), 3);
        assert_eq!(v[0].role, Some(BeamRole::Stray));
        assert!(
            problems(|_| false, v).is_empty(),
            "{:?}",
            problems(|_| false, v)
        );
    }

    /// 「＋」の既定: 戻る道は手前の面（同じ玉の前の面、面 0 なら前の玉の面 0）、往路は先の面
    #[test]
    fn next_turn_defaults_to_a_reachable_surface() {
        let lenses: Vec<String> = ["L1", "L2"].map(String::from).to_vec();
        let f = |block: &str, surface| TurnFace {
            pass: 2,
            ..TurnFace::lens(block, surface)
        };
        let t = next_turn(&f("L2", 1), 1, &lenses);
        assert_eq!((t.block.as_str(), t.surface, t.pass), ("L2", Some(0), 0));
        let t = next_turn(&f("L2", 0), 1, &lenses);
        assert_eq!((t.block.as_str(), t.surface), ("L1", Some(0)));
        // 前の玉が無ければ同じ面のまま
        let t = next_turn(&f("L1", 0), 1, &lenses);
        assert_eq!((t.block.as_str(), t.surface), ("L1", Some(0)));
        // 2 つ折り返したあとは往路: 先の面
        let t = next_turn(&f("L1", 0), 2, &lenses);
        assert_eq!((t.block.as_str(), t.surface), ("L1", Some(1)));
    }
}
