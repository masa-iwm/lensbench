//! パラメータの名前（`3.t`・`G1.shift` など）を打つ欄の補完と、面・玉・群から階層で選ぶ欄。
//!
//! マルチコンフィグ・最適化・公差・入れ替え・ズーム・系のパネルで共通に使う。候補は欄に入力があるとき・欄を開いたときだけ作る。

use egui::{Key, Response, Ui};
use lensbench_gui_base::i18n::tr;
use lensbench_gui_model::run_set::names::{
    complete_lower, names, param_desc, surf_kinds, unit_kinds, Set, Sys,
};

/// 候補の一覧（名前・説明と、その小文字）。系が変わったときだけ作り直す
type Cands = std::sync::Arc<Vec<(String, String, String, String)>>;

/// 打った文字に合う候補。候補の一覧は系（と言語）が変わったときだけ、絞り込みは打った文字が変わったときだけ
/// 作り直す（フォーカス中に毎フレーム全候補を作らない）
fn cached_complete(
    ui: &Ui,
    sid: egui::Id,
    sys: &Sys,
    set: Set,
    text: &str,
) -> std::sync::Arc<Vec<(String, String)>> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    sys.surfs.hash(&mut h);
    sys.units.hash(&mut h);
    sys.waves.hash(&mut h);
    sys.faces.hash(&mut h);
    sys.airs.hash(&mut h);
    sys.moves.hash(&mut h);
    format!("{set:?}").hash(&mut h);
    lensbench_gui_base::i18n::is_ja().hash(&mut h);
    let key = h.finish();
    let (cid, mid) = (sid.with("cands"), sid.with("matches"));
    let cands = match ui.data(|d| d.get_temp::<(u64, Cands)>(cid)) {
        Some((k, c)) if k == key => c,
        _ => {
            let c: Cands = std::sync::Arc::new(
                names(sys, set)
                    .into_iter()
                    .map(|(n, d)| {
                        let (ln, ld) = (n.to_lowercase(), d.to_lowercase());
                        (n, d, ln, ld)
                    })
                    .collect(),
            );
            ui.data_mut(|d| d.insert_temp(cid, (key, c.clone())));
            c
        }
    };
    type Matches = (u64, String, std::sync::Arc<Vec<(String, String)>>);
    if let Some((k, t, m)) = ui.data(|d| d.get_temp::<Matches>(mid)) {
        if k == key && t == text {
            return m;
        }
    }
    let m = std::sync::Arc::new(complete_lower(&cands, text));
    ui.data_mut(|d| d.insert_temp::<Matches>(mid, (key, text.to_string(), m.clone())));
    m
}

/// 欄の補完の状態（↑↓ で選んでいる候補・Tab の後に欄へ戻す）
#[derive(Clone, Copy, Default)]
struct CompState {
    pick: usize,
    /// 欄に入ってから字を打ったか ↑↓ で選んだ（Tab で入れるのはこのときだけ。Tab で通り過ぎた欄に最初の候補を入れない）
    touched: bool,
    refocus: bool,
}

/// 補完つきの名前の欄。戻り値の bool は名前を決めた（Enter・候補のクリック）とき true
///
/// 打つと候補（説明付き）が出て、↑↓ で選び、Tab で欄に入れ、Enter・クリックで決める（打った名前が候補と同じなら Enter はそのまま）。
/// 候補の元の sys は、欄にフォーカスがあるときだけ呼ぶ（面の多い系では作るのが重い）
pub(crate) fn edit<S: std::ops::Deref<Target = Sys>>(
    ui: &mut Ui,
    s: &mut String,
    width: f32,
    hint: &str,
    sys: impl Fn() -> S,
    set: Set,
) -> (Response, bool) {
    let resp = ui.add(
        egui::TextEdit::singleline(s)
            .hint_text(hint)
            .desired_width(width),
    );
    lensbench_gui_kit::widgets::name_field(&resp, hint, s);
    let sid = resp.id.with("param_comp");
    let mut st: CompState = ui.data(|d| d.get_temp(sid)).unwrap_or_default();
    if std::mem::take(&mut st.refocus) {
        resp.request_focus();
    }
    if resp.gained_focus() {
        st.touched = false;
    }
    st.touched |= resp.changed();
    let enter = resp.lost_focus() && ui.input(|x| x.key_pressed(Key::Enter));
    let mut chosen = enter;
    if resp.has_focus() || enter {
        let m = cached_complete(ui, sid, &sys(), set, s);
        let exact = m.iter().any(|x| x.0.eq_ignore_ascii_case(s.trim()));
        if resp.changed() || st.pick >= m.len() {
            st.pick = 0;
        }
        let (up, down, tab) = ui.input(|x| {
            (
                x.key_pressed(Key::ArrowUp),
                x.key_pressed(Key::ArrowDown),
                x.key_pressed(Key::Tab),
            )
        });
        st.touched |= up || down;
        let tab = tab && st.touched;
        if up && st.pick > 0 {
            st.pick -= 1;
        }
        if down && st.pick + 1 < m.len() {
            st.pick += 1;
        }
        if !m.is_empty() && !(exact && m.len() == 1) {
            let shown = lensbench_gui_kit::widgets::choices::Choices {
                scroll_to: (up || down).then_some(st.pick),
                max_height: 240.0,
                ..lensbench_gui_kit::widgets::choices::Choices::new(&m, st.pick)
            }
            .show(ui, resp.id.with("comp"), resp.rect);
            let clicked = shown.clicked.and_then(|k| m.get(k)).map(|x| x.0.clone());
            if let Some(n) = clicked {
                *s = n;
                chosen = true;
            } else if tab {
                if let Some(n) = m.get(st.pick) {
                    *s = n.0.clone();
                    st.refocus = true;
                }
            } else if enter && !exact {
                if let Some(n) = m.get(st.pick) {
                    *s = n.0.clone();
                }
            }
        }
    }
    ui.data_mut(|d| d.insert_temp(sid, st));
    (resp, chosen)
}

/// 名前を階層で選ぶ欄の中身（面 → 面番号 → 種類、玉・群 → 名前 → 種類、ほか）。選んだ名前を返す
pub(crate) fn menu(ui: &mut Ui, sys: &Sys, set: Set) -> Option<String> {
    let mut out = None;
    let mut pick = |ui: &mut Ui, n: &str, label: String| {
        if ui.button(label).clicked() {
            out = Some(n.to_string());
            ui.close();
        }
    };
    if let Set::Swap { gaps } = set {
        if !gaps.is_empty() {
            lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Gap"), |ui| {
                for (id, d) in gaps {
                    let n = format!("{id}.t");
                    pick(ui, &n, format!("{n}  {d}"));
                }
            });
        }
    }
    let any_surf = (0..sys.surfs.len()).any(|j| !surf_kinds(sys, j, set).is_empty());
    if any_surf {
        lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Surface"), |ui| {
            egui::ScrollArea::vertical()
                .max_height(400.0)
                .show(ui, |ui| {
                    for (j, (typ, comment, _)) in sys.surfs.iter().enumerate() {
                        let kinds = surf_kinds(sys, j, set);
                        if kinds.is_empty() {
                            continue;
                        }
                        let label = if comment.is_empty() {
                            format!("{j}  {typ}")
                        } else {
                            format!("{j}  {typ}  {comment}")
                        };
                        lensbench_gui_kit::widgets::menu::menu_button(ui, label, |ui| {
                            egui::ScrollArea::vertical()
                                .max_height(400.0)
                                .show(ui, |ui| {
                                    for k in kinds {
                                        let n = format!("{j}.{k}");
                                        pick(ui, &n, format!("{k}  {}", param_desc(&n)));
                                    }
                                });
                        });
                    }
                });
        });
    }
    let uk = unit_kinds(set);
    if !uk.is_empty() {
        ui.add_enabled_ui(!sys.units.is_empty(), |ui| {
            lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Lenses / groups"), |ui| {
                for u in &sys.units {
                    lensbench_gui_kit::widgets::menu::menu_button(ui, u, |ui| {
                        for k in uk {
                            let n = format!("{u}.{k}");
                            pick(ui, &n, format!("{k}  {}", param_desc(&n)));
                        }
                    });
                }
            });
        });
    }
    if matches!(set, Set::Any) {
        lensbench_gui_kit::widgets::menu::menu_button(ui, tr("object position"), |ui| {
            for n in ["objx", "objy"] {
                pick(ui, n, format!("{n}  {}", param_desc(n)));
            }
        });
    }
    if matches!(set, Set::Any) && sys.waves > 0 {
        lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Wavelengths"), |ui| {
            for i in 1..=sys.waves {
                let n = format!("wave{i}");
                pick(ui, &n, format!("{n}  {}", param_desc(&n)));
            }
        });
    }
    out
}

/// 階層で選ぶ […] ボタン。選んだ名前を返す。候補の元の sys は開いているときだけ呼ぶ
pub(crate) fn menu_button<S: std::ops::Deref<Target = Sys>>(
    ui: &mut Ui,
    sys: impl Fn() -> S,
    set: Set,
    hover: &str,
) -> Option<String> {
    let r = lensbench_gui_kit::widgets::menu::menu_button(ui, "…", |ui| menu(ui, &sys(), set));
    r.response.on_hover_text(hover);
    r.inner.flatten()
}

/// 補完つきの欄と […] を並べる（欄の名前を […] で選んだ名前に置き換える）。戻り値の bool は名前を決めたとき true
pub(crate) fn edit_pick<S: std::ops::Deref<Target = Sys>>(
    ui: &mut Ui,
    s: &mut String,
    width: f32,
    hint: &str,
    sys: impl Fn() -> S,
    set: Set,
) -> (Response, bool) {
    let (resp, mut chosen) = edit(ui, s, width, hint, &sys, set);
    if let Some(n) = menu_button(ui, sys, set, tr("Pick from surfaces, lenses and groups")) {
        *s = n;
        chosen = true;
    }
    (resp, chosen)
}
