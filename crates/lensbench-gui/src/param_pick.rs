//! パラメータの名前（`3.t`・`G1.shift` など）を打つ欄の補完と、面・玉・群から階層で選ぶ欄。
//!
//! マルチコンフィグ・最適化・公差・入れ替え・ズーム・系のパネルで共通に使う。候補は欄に入力があるとき・欄を開いたときだけ作る。

use egui::{Key, Response, Ui};
use lensbench_core::surface::SurfType;
use lensbench_gui_base::i18n::{tr, trf};

/// 名前の候補を作るための系の面・玉・群
#[derive(Debug, Clone, Default)]
pub(crate) struct Sys {
    /// 面ごとの (面タイプ, コメント, 鏡か)
    pub surfs: Vec<(String, String, bool)>,
    /// 玉・群の名前
    pub units: Vec<String>,
    /// 波長の数（wave1〜）
    pub waves: usize,
    /// 組合せの系: 面ごとの要素の面（要素の id と、座標ブレークを除いた面の番号）。変数をブロックの住所で書く
    /// （[`crate::var_names`]）
    pub faces: Vec<Option<(String, usize)>>,
    /// 組合せの系: 面ごとの、その面の厚さが入る空気の id（固めていない空気は付ける名前）
    pub airs: Vec<Option<String>>,
    /// 組合せの系: 動かせる玉・群の id と、偏心・チルトを・群の移動を変数にできるか（構成で値が変われば外す）
    pub moves: Vec<(String, bool, bool)>,
}

/// どの名前を候補にするか
#[derive(Debug, Clone, Copy)]
pub(crate) enum Set<'a> {
    /// 最適化・ズームの変数（組合せの系なら面の t・r・k と形の係数だけ）
    Var { combo: bool },
    /// 公差・系のパネル（物体の位置・波長も）
    Any,
    /// 玉・群の名前だけ（公差の玉・群の欄）
    Units,
    /// 入れ替えの変数: 組合せの間隔 (id, 説明) の `id.t` と玉・群
    Swap { gaps: &'a [(String, String)] },
}

/// 面の前後の傾き偏心の値の名前（before0〜4・after0〜4）の (後か, 値の位置 dx dy tx ty tz)
fn tilt_slot(k: &str) -> Option<(bool, usize)> {
    let (after, n) = match k.strip_prefix("before") {
        Some(n) => (false, n),
        None => (true, k.strip_prefix("after")?),
    };
    let i = n.parse::<usize>().ok().filter(|&i| i < 5)?;
    Some((after, i))
}

/// パラメータの名前の説明（3.t → 面 3 の厚さ、G1.shift → G1 の移動）
pub(crate) fn param_desc(name: &str) -> String {
    let Some((who, k)) = name.trim().rsplit_once('.') else {
        let n = name.trim();
        return match n {
            "objx" => tr("Object position X").into(),
            "objy" => tr("Object position Y").into(),
            "primary" => tr("Primary wavelength").into(),
            "aper" => tr("Aperture value").into(),
            "atype" => tr("Aperture type").into(),
            "stop" => tr("Stop surface").into(),
            "ftype" => tr("Field type").into(),
            "temp" => tr("Temperature").into(),
            "pres" => tr("Pressure").into(),
            "afocal" => tr("Afocal").into(),
            "apodtype" => tr("Apodization type").into(),
            "apod" => tr("Apodization factor").into(),
            "aiming" => tr("Ray aiming").into(),
            "ropd" => tr("OPD reference").into(),
            "pshx" => tr("Pupil shift X").into(),
            "pshy" => tr("Pupil shift Y").into(),
            "pshz" => tr("Pupil shift Z").into(),
            "pscx" => tr("Pupil compress X").into(),
            "pscy" => tr("Pupil compress Y").into(),
            "polun" => tr("Unpolarized").into(),
            "poljx" => tr("Input polarization Jx").into(),
            "poljy" => tr("Input polarization Jy").into(),
            "polpx" => tr("Input polarization X phase").into(),
            "polpy" => tr("Input polarization Y phase").into(),
            _ if n.starts_with("wave") => trf("Wave {}", &[&&n[4..]]),
            _ if n.starts_with("wwt") => trf("Wave {} weight", &[&&n[3..]]),
            _ if n.starts_with("fwt") => trf("Field {} weight", &[&&n[3..]]),
            _ if n.starts_with("fx") => trf("Field {} X", &[&&n[2..]]),
            _ if n.starts_with("fy") => trf("Field {} Y", &[&&n[2..]]),
            _ if n.len() > 3 && ["vdx", "vdy", "vcx", "vcy", "van"].contains(&&n[..3]) => trf(
                "Field {} vignetting {}",
                &[&&n[3..], &n[..3].to_ascii_uppercase()],
            ),
            _ => String::new(),
        };
    };
    let what = match k.to_ascii_lowercase().as_str() {
        "decenter/0" => tr("Decenter X").to_string(),
        "decenter/1" => tr("Decenter Y").into(),
        "tilt/0" => tr("Tilt X").into(),
        "tilt/1" => tr("Tilt Y").into(),
        "tilt/2" => tr("Tilt Z").into(),
        "c" => tr("Curvature").to_string(),
        "r" => tr("Radius").into(),
        "k" => tr("Conic").into(),
        "t" => tr("Thickness").into(),
        "dx" => tr("Decenter X").into(),
        "dy" => tr("Decenter Y").into(),
        "tx" => tr("Tilt X").into(),
        "ty" => tr("Tilt Y").into(),
        "tz" => tr("Tilt Z").into(),
        "dn" => tr("index offset").into(),
        "disp" => tr("dispersion change").into(),
        "semi" => tr("Semi-diameter").into(),
        "ignore" => tr("Ignore this surface").into(),
        "apmax" => tr("Aperture maximum radius").into(),
        "apmin" => tr("Aperture minimum radius").into(),
        "apdx" => tr("Aperture decenter X").into(),
        "apdy" => tr("Aperture decenter Y").into(),
        "aptype" => tr("Aperture type").into(),
        "beforeorder" => tr("Order before the surface").into(),
        "afterorder" => tr("Order after the surface").into(),
        "nd" => tr("Model glass nd").into(),
        "vd" => tr("Model glass vd").into(),
        "dpgf" => tr("Model glass dPgF").into(),
        "tce" => tr("Thermal expansion coefficient").into(),
        "mech" => tr("Mechanical semi-diameter").into(),
        "chip" => tr("Chip zone").into(),
        "cror" => tr("Coordinate return").into(),
        "crsr" => tr("Coordinate return surface").into(),
        "coating" => tr("Coating").into(),
        "csp1" | "csp2" => trf("Curvature solve value {}", &[&&k[3..]]),
        "tsp1" | "tsp2" | "tsp3" => trf("Thickness solve value {}", &[&&k[3..]]),
        p if p.starts_with("psp") && p.contains('_') => {
            let (i, n) = p[3..].split_once('_').unwrap_or_default();
            trf("Parameter {} pickup value {}", &[&n, &i])
        }
        b if tilt_slot(b).is_some() => {
            let (after, i) = tilt_slot(b).unwrap_or_default();
            let what = [
                tr("Decenter X"),
                tr("Decenter Y"),
                tr("Tilt X"),
                tr("Tilt Y"),
                tr("Tilt Z"),
            ][i];
            if after {
                trf("{} after the surface", &[&what])
            } else {
                trf("{} before the surface", &[&what])
            }
        }
        "material" => tr("Material").into(),
        "shift" => tr("Shift").into(),
        a if a.starts_with('a') && a[1..].parse::<u8>().is_ok() => {
            trf("r^{} coefficient", &[&&a[1..]])
        }
        z if z.starts_with('z') && z[1..].parse::<u16>().is_ok() => trf("Zernike {}", &[&&z[1..]]),
        _ => return String::new(),
    };
    if who.trim().parse::<usize>().is_ok() {
        trf("Surface {} {}", &[&who.trim(), &what])
    } else {
        trf("{} {}", &[&who.trim(), &what])
    }
}

/// 面タイプの係数（偶数次非球面・自由曲面 a2〜a16、Zernike z1〜z37）
fn coef_kinds(typ: &str) -> Vec<String> {
    let t = lensbench_core::edit::surf_type_parse(typ).ok();
    let mut v = Vec::new();
    if t.is_some_and(|t| t == SurfType::EvenAsph || lensbench_core::freeform::is_freeform(t)) {
        v.extend((1..=8).map(|i| format!("a{}", 2 * i)));
    }
    if matches!(t, Some(SurfType::ZernikeStd | SurfType::ZernikeFringe)) {
        v.extend((1..=37).map(|i| format!("z{i}")));
    }
    v
}

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

/// 面 j の種類 k を core が受け付けるか（core の `System::check_param` と同じ条件）
fn surf_ok(sys: &Sys, j: usize, k: &str) -> bool {
    let (typ, _, mirror) = &sys.surfs[j];
    let t = lensbench_core::edit::surf_type_parse(typ).ok();
    let curved = t.is_some_and(|t| {
        matches!(t, SurfType::Standard | SurfType::EvenAsph)
            || lensbench_core::freeform::is_freeform(t)
    });
    let cb = t == Some(SurfType::CoordBrk);
    match k {
        "r" | "c" | "k" => j > 0 && curved,
        "dx" | "dy" | "tx" | "ty" | "tz" => j > 0,
        "t" => j + 1 < sys.surfs.len(),
        "dn" | "disp" => !mirror && !cb,
        _ => true,
    }
}

/// 面 j で候補にする種類
fn surf_kinds(sys: &Sys, j: usize, set: Set) -> Vec<String> {
    let typ = sys.surfs[j].0.as_str();
    let cb = typ == "COORDBRK";
    let mut v = match set {
        Set::Var { combo: true } => strs(&["t", "r", "k"]),
        Set::Var { .. } if cb => strs(&["t", "dx", "dy", "tx", "ty", "tz"]),
        Set::Var { .. } => strs(&["r", "c", "t", "k", "dx", "dy", "tx", "ty", "tz"]),
        Set::Any if cb => strs(&["t", "dx", "dy", "tx", "ty", "tz"]),
        Set::Any => strs(&[
            "r", "c", "t", "k", "dx", "dy", "tx", "ty", "tz", "dn", "disp",
        ]),
        Set::Units | Set::Swap { .. } => return Vec::new(),
    };
    if !cb {
        v.extend(coef_kinds(typ));
    }
    v.retain(|k| surf_ok(sys, j, k));
    v
}

/// 玉・群で候補にする種類
fn unit_kinds(set: Set) -> &'static [&'static str] {
    match set {
        Set::Any => &["shift", "dx", "dy", "tx", "ty", "tz", "dn", "disp"],
        Set::Var { combo: true } | Set::Units => &[],
        Set::Var { .. } | Set::Swap { .. } => &["shift", "dx", "dy", "tx", "ty", "tz"],
    }
}

/// 候補の (名前, 説明) の全部
pub(crate) fn names(sys: &Sys, set: Set) -> Vec<(String, String)> {
    let mut v: Vec<String> = Vec::new();
    if let Set::Swap { gaps } = set {
        let mut out: Vec<(String, String)> = gaps
            .iter()
            .map(|(id, d)| (format!("{id}.t"), d.clone()))
            .collect();
        for u in &sys.units {
            for k in unit_kinds(set) {
                let n = format!("{u}.{k}");
                let d = param_desc(&n);
                out.push((n, d));
            }
        }
        return out;
    }
    if let Set::Units = set {
        return sys
            .units
            .iter()
            .map(|u| (u.clone(), String::new()))
            .collect();
    }
    // 組合せの変数は要素の面・空気・玉・群の住所で（面の番号のままは要素に属さない面だけ）
    let block = matches!(set, Set::Var { combo: true }) && !sys.faces.is_empty();
    for j in 0..sys.surfs.len() {
        for k in surf_kinds(sys, j, set) {
            let n = format!("{j}.{k}");
            v.push(match block {
                true => crate::var_names::to_block(sys, &n).unwrap_or(n),
                false => n,
            });
        }
    }
    if block {
        for (id, place, shift) in &sys.moves {
            v.extend(crate::var_names::motion_names(id, *place, *shift));
        }
    }
    for u in &sys.units {
        for k in unit_kinds(set) {
            v.push(format!("{u}.{k}"));
        }
    }
    if matches!(set, Set::Any) {
        v.push("objx".into());
        v.push("objy".into());
        v.extend((1..=sys.waves).map(|i| format!("wave{i}")));
    }
    v.into_iter()
        .map(|n| {
            let d = param_desc(&n);
            (n, d)
        })
        .collect()
}

/// 打った文字に合う候補（前方一致を先に、次に名前・説明の部分一致）。多すぎるときは先頭だけ。
/// 画面は小文字を先に作った [`complete_lower`] を使う（これは試験の基準）
#[cfg(test)]
fn complete(all: Vec<(String, String)>, text: &str) -> Vec<(String, String)> {
    let q = text.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let (mut head, mut rest) = (Vec::new(), Vec::new());
    for (n, d) in all {
        match lensbench_gui_base::choices::match_rank(&n.to_lowercase(), &d.to_lowercase(), &q) {
            Some(true) => head.push((n, d)),
            Some(false) => rest.push((n, d)),
            None => {}
        }
    }
    head.extend(rest);
    head.truncate(200);
    head
}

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

/// [`complete`] と同じ規則で、小文字を作ってある候補から
fn complete_lower(all: &[(String, String, String, String)], text: &str) -> Vec<(String, String)> {
    let q = text.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let (mut head, mut rest) = (Vec::new(), Vec::new());
    for (n, d, ln, ld) in all {
        match lensbench_gui_base::choices::match_rank(ln, ld, &q) {
            Some(true) => head.push((n.clone(), d.clone())),
            Some(false) if rest.len() < 200 => rest.push((n.clone(), d.clone())),
            _ => {}
        }
    }
    head.extend(rest);
    head.truncate(200);
    head
}

/// 欄の補完の状態（↑↓ で選んでいる候補・Tab の後に欄へ戻す）
#[derive(Clone, Copy, Default)]
struct CompState {
    pick: usize,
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
    if let Set::Units = set {
        for u in &sys.units {
            pick(ui, u, u.clone());
        }
        return out;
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 面 0 物体、1 偶数次非球面、2 座標ブレーク、3 トロイダル、4 鏡、5 像面
    fn sys() -> Sys {
        Sys {
            surfs: vec![
                ("STANDARD".into(), String::new(), false),
                ("EVENASPH".into(), "L1".into(), false),
                ("COORDBRK".into(), String::new(), false),
                ("TOROIDAL".into(), String::new(), false),
                ("STANDARD".into(), String::new(), true),
                ("STANDARD".into(), String::new(), false),
            ],
            units: vec!["G1".into()],
            waves: 2,
            ..Default::default()
        }
    }

    /// 小文字を先に作った絞り込みは、前の complete と同じ結果
    #[test]
    fn complete_lower_matches_complete() {
        let all = names(&sys(), Set::Any);
        let low: Vec<_> = all
            .iter()
            .map(|(n, d)| (n.clone(), d.clone(), n.to_lowercase(), d.to_lowercase()))
            .collect();
        for t in ["", "1", "1.", "G", "wave", "k", "thick", "zz"] {
            assert_eq!(complete_lower(&low, t), complete(all.clone(), t), "{t}");
        }
    }

    #[test]
    fn names_by_set() {
        let s = sys();
        let has = |set: Set, n: &str| names(&s, set).iter().any(|x| x.0 == n);
        assert!(
            has(Set::Var { combo: false }, "1.c") && has(Set::Var { combo: false }, "G1.shift")
        );
        assert!(!has(Set::Var { combo: false }, "objx"));
        let combo = names(&s, Set::Var { combo: true });
        // 組合せ: 厚さ・半径・コーニックと形の係数（偏心・曲率・玉・群は無い）
        assert!(combo.iter().all(|x| {
            let k = x.0.rsplit_once('.').unwrap().1;
            !matches!(k, "c" | "dx" | "dy" | "tx" | "ty" | "tz" | "shift")
        }));
        assert!(has(Set::Var { combo: true }, "1.a4") && has(Set::Var { combo: true }, "1.r"));
        assert!(has(Set::Any, "wave2") && has(Set::Any, "1.dn") && !has(Set::Any, "wave3"));
        assert_eq!(
            names(&s, Set::Units),
            vec![("G1".to_string(), String::new())]
        );
        let gaps = [("d1".to_string(), "lens1 の後".to_string())];
        let sw = names(&s, Set::Swap { gaps: &gaps });
        assert_eq!(sw[0], ("d1.t".to_string(), "lens1 の後".to_string()));
        assert!(sw.iter().any(|x| x.0 == "G1.shift"));
    }

    /// core の check_param が断る名前は候補に出さない（面 0 の曲率・傾き偏心、像面の厚さ、鏡の dn、曲率の無い面タイプ）
    #[test]
    fn names_follow_check_param() {
        let s = sys();
        for set in [
            Set::Var { combo: false },
            Set::Var { combo: true },
            Set::Any,
        ] {
            let n: Vec<String> = names(&s, set).into_iter().map(|x| x.0).collect();
            for bad in [
                "0.r", "0.c", "0.k", "0.dx", "0.tx", "3.r", "3.k", "5.t", "4.dn", "4.disp", "2.dn",
            ] {
                assert!(!n.contains(&bad.to_string()), "{set:?} {bad}");
            }
            assert!(
                n.contains(&"0.t".to_string()) && n.contains(&"4.t".to_string()),
                "{set:?}"
            );
        }
        let any: Vec<String> = names(&s, Set::Any).into_iter().map(|x| x.0).collect();
        assert!(any.contains(&"3.t".to_string()) && any.contains(&"3.dn".to_string()));
        assert!(any.contains(&"5.r".to_string()) && any.contains(&"4.r".to_string()));
        assert!(!any.contains(&"3.a4".to_string()) && any.contains(&"1.a16".to_string()));
    }

    #[test]
    fn completion_order() {
        let s = sys();
        let c = |t: &str| -> Vec<String> {
            complete(names(&s, Set::Any), t)
                .into_iter()
                .map(|x| x.0)
                .collect()
        };
        assert_eq!(c("g1.s"), vec!["G1.shift".to_string()]);
        assert_eq!(c("2.t")[..2], ["2.t".to_string(), "2.tx".to_string()]);
        assert!(c("").is_empty());
        assert_eq!(param_desc("3.t"), "Surface 3 Thickness");
        assert_eq!(param_desc("G1.shift"), "G1 Shift");
        assert_eq!(param_desc("wave2"), "Wave 2");
    }
}
