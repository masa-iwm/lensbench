//! 元に戻す・やり直すの段の名前と中身: 前後の文書の差の操作（[`DocOp`]）を、利用者の言葉の
//! 「何が・どの値からどの値へ」に直す（例「要素 2 (…) surface 1 thickness: 5 → 6」「Wavelength 2 [µm]: 0.5876 → 0.6563」）

use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::state_table::{field_label, SysQ, PLACE};
use lensbench_docedit::doc_view::DocView;
use lensbench_project::doc_ops::DocOp;
use lensbench_project::Project;

/// 中身の行の数の上限（多いときは「ほか N か所」）
const MAX_DETAILS: usize = 12;

/// 元に戻すの 1 段の名前と中身
#[derive(Debug, Clone)]
pub(crate) struct Step {
    /// 一覧の 1 行（操作の種類と、変わった所の要約）
    pub title: String,
    /// 変わった所と前後の値（1 行ずつ。ホバーで見せる）
    pub details: Vec<String>,
    /// 積んだ時刻（一覧に「何分前」と出す）
    pub at: web_time::Instant,
    /// 文書を替えた段（新規・開く）。一覧で文書の中の段と区切る
    pub doc: bool,
}

impl Step {
    pub(crate) fn new(title: impl Into<String>, details: Vec<String>) -> Step {
        Step {
            title: title.into(),
            details,
            at: web_time::Instant::now(),
            doc: false,
        }
    }

    /// 文書を替えた段（新規・開く）
    pub(crate) fn doc(title: &str) -> Step {
        Step {
            doc: true,
            ..Step::new(title, Vec::new())
        }
    }

    /// 積んでからの時間（「12 s ago」「3 min ago」「2 h ago」）
    pub(crate) fn age(&self) -> String {
        let s = self.at.elapsed().as_secs();
        if s < 60 {
            trf("{} s ago", &[&s])
        } else if s < 3600 {
            trf("{} min ago", &[&(s / 60)])
        } else {
            trf("{} h ago", &[&(s / 3600)])
        }
    }

    /// ホバーの文: 名前、変わった所の一覧
    pub(crate) fn tip(&self) -> String {
        let mut t = self.title.clone();
        for d in &self.details {
            t.push_str("\n• ");
            t.push_str(d);
        }
        t
    }
}

/// 文書 docs[0] から docs[1] への変更の段（kind は操作の種類。最適化の反映・差し替えなど、欄の書き換えは None）。
/// rows は前後の文書の行（要素の名前と番号）。文書が無ければ（プロジェクトとして書けない）行の出し入れだけ
pub(crate) fn describe_docs(
    docs: [Option<&Project>; 2],
    rows: [&DocView; 2],
    kind: Option<&str>,
) -> Step {
    let base = super::combo_change(rows[0], rows[1]);
    let mut details = if rows[0].len() == rows[1].len() {
        changes(rows[1], docs)
    } else {
        Vec::new()
    };
    let title = match details.as_slice() {
        [] => base,
        [one] => one.clone(),
        [first, rest @ ..] => trf("{} and {} more", &[first, &rest.len()]),
    };
    if details.len() > MAX_DETAILS {
        let more = details.len() - MAX_DETAILS;
        details.truncate(MAX_DETAILS);
        details.push(trf("{} more", &[&more]));
    }
    let title = match kind {
        Some(k) => format!("{k}: {title}"),
        None => title,
    };
    Step::new(title, details)
}

fn block_id(b: &lensbench_project::Block) -> &str {
    match b {
        lensbench_project::Block::Lens { id, .. }
        | lensbench_project::Block::Air { id, .. }
        | lensbench_project::Block::Stop { id, .. }
        | lensbench_project::Block::Mirror { id, .. }
        | lensbench_project::Block::Surfaces { id, .. }
        | lensbench_project::Block::Import { id, .. }
        | lensbench_project::Block::Detector(lensbench_project::DetectorBlock { id, .. })
        | lensbench_project::Block::Splitter { id, .. }
        | lensbench_project::Block::Prism { id, .. }
        | lensbench_project::Block::Join { id, .. }
        | lensbench_project::Block::Pass { id, .. }
        | lensbench_project::Block::Group { id, .. } => id,
    }
}

fn air_t_typed(blocks: &[lensbench_project::Block], id: &str) -> Option<f64> {
    if id.is_empty() {
        return None;
    }
    for b in blocks {
        if block_id(b) == id {
            return match b {
                lensbench_project::Block::Air { t, .. } => Some(*t),
                _ => None,
            };
        }
        match b {
            lensbench_project::Block::Group { blocks: sub, .. } => {
                if let Some(t) = air_t_typed(sub, id) {
                    return Some(t);
                }
            }
            lensbench_project::Block::Splitter { spec, .. } => {
                for sub in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    if let Some(t) = air_t_typed(sub, id) {
                        return Some(t);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn air_t_after_typed(blocks: &[lensbench_project::Block], id: &str) -> Option<f64> {
    if id.is_empty() {
        return None;
    }
    if let Some(i) = blocks.iter().position(|b| block_id(b) == id) {
        return match blocks.get(i + 1) {
            Some(lensbench_project::Block::Air { t, .. }) => Some(*t),
            _ => None,
        };
    }
    blocks.iter().find_map(|b| match b {
        lensbench_project::Block::Group { blocks: sub, .. } => air_t_after_typed(sub, id),
        lensbench_project::Block::Splitter { spec, .. } => {
            [&spec.ports.b, &spec.ports.c, &spec.ports.d]
                .into_iter()
                .find_map(|sub| air_t_after_typed(sub, id))
        }
        _ => None,
    })
}

/// 変わった所の行（「何: 前 → 後」）。前後の文書の差の操作から作る（b は後の文書の行）。面の上書きは面と値の名前ごと
fn changes(b: &DocView, docs: [Option<&Project>; 2]) -> Vec<String> {
    let [Some(pa), Some(pb)] = docs else {
        return Vec::new();
    };
    let Ok(ops) = lensbench_project::doc_ops::changes(pa, pb) else {
        return Vec::new();
    };
    if ops.is_empty() {
        return Vec::new();
    }
    let mut va_cache: Option<Value> = None;
    let mut out = Vec::new();
    for op in &ops {
        match op {
            DocOp::SetBlock { block, fields } => {
                let el = el_label(b, block);
                if fields.len() == 1 {
                    if let (Some(new), Some(old_t)) =
                        (fields.get("t"), air_t_typed(&pa.blocks, block))
                    {
                        let old_v = serde_json::json!(old_t);
                        leaf_changes(
                            Some(&old_v),
                            Some(new),
                            &mut vec!["t".to_string()],
                            &mut |path, x, y| {
                                out.push(format!(
                                    "{el} {}: {} → {}",
                                    block_field(path),
                                    show_val(x),
                                    show_val(y)
                                ));
                            },
                        );
                        continue;
                    }
                }
                let va =
                    va_cache.get_or_insert_with(|| serde_json::to_value(pa).unwrap_or(Value::Null));
                let old = find_block(&va["blocks"], block);
                for (k, new) in fields {
                    let was = old.and_then(|o| o.get(k));
                    if k == "surface_edits" {
                        out.extend(edit_changes(&el, "", was, Some(new)));
                        continue;
                    }
                    leaf_changes(was, Some(new), &mut vec![k.clone()], &mut |path, x, y| {
                        out.push(format!(
                            "{el} {}: {} → {}",
                            block_field(path),
                            show_val(x),
                            show_val(y)
                        ));
                    });
                }
            }
            DocOp::SetAir { after, fields } => {
                let el = after
                    .as_deref()
                    .map_or_else(|| tr("Stop surface").to_string(), |id| el_label(b, id));
                if fields.len() == 1 {
                    if let (Some(new), Some(id)) = (fields.get("t"), after.as_deref()) {
                        if let Some(old_t) = air_t_after_typed(&pa.blocks, id) {
                            let old_v = serde_json::json!(old_t);
                            out.push(format!(
                                "{el} {}: {} → {}",
                                tr("air"),
                                show_val(Some(&old_v)),
                                show_val(Some(new))
                            ));
                            continue;
                        }
                    }
                }
                let va =
                    va_cache.get_or_insert_with(|| serde_json::to_value(pa).unwrap_or(Value::Null));
                let old = after.as_deref().and_then(|id| air_after(&va["blocks"], id));
                for (k, new) in fields {
                    let what = if k == "t" {
                        tr("air").to_string()
                    } else {
                        format!("{} {k}", tr("air"))
                    };
                    let was = old.and_then(|o| o.get(k));
                    out.push(format!(
                        "{el} {what}: {} → {}",
                        show_val(was),
                        show_val(Some(new))
                    ));
                }
            }
            DocOp::SetState {
                state,
                block,
                fields,
            } => {
                let st = format!(" [{state}]");
                let old = pa.states.iter().find(|s| s.name == *state);
                match block {
                    Some(id) => {
                        let was = old.and_then(|s| s.set.get(id));
                        let el = el_label(b, id);
                        for (k, new) in fields {
                            let w = was.and_then(|o| o.get(k));
                            if k == "surface_edits" {
                                out.extend(edit_changes(&el, &st, w, Some(new)));
                                continue;
                            }
                            leaf_changes(w, Some(new), &mut vec![k.clone()], &mut |path, x, y| {
                                out.push(format!(
                                    "{el} {}{st}: {} → {}",
                                    block_field(path),
                                    show_val(x),
                                    show_val(y)
                                ));
                            });
                        }
                    }
                    None => {
                        let was = old.map(|s| &s.system);
                        for (k, new) in fields {
                            leaf_changes(
                                was.and_then(|o| o.get(k)),
                                Some(new),
                                &mut vec![k.clone()],
                                &mut |path, x, y| {
                                    out.push(format!(
                                        "{}{st}: {} → {}",
                                        sys_field(path),
                                        show_val(x),
                                        show_val(y)
                                    ));
                                },
                            );
                        }
                    }
                }
            }
            DocOp::SetProject { fields } => {
                let va =
                    va_cache.get_or_insert_with(|| serde_json::to_value(pa).unwrap_or(Value::Null));
                for (k, new) in fields {
                    leaf_changes(
                        va.get(k),
                        Some(new),
                        &mut vec![k.clone()],
                        &mut |path, x, y| {
                            out.push(format!(
                                "{}: {} → {}",
                                sys_field(path),
                                show_val(x),
                                show_val(y)
                            ));
                        },
                    );
                }
            }
            // 要素・状態の出し入れと名前は段の名前（[`super::combo_change`]）が言う
            _ => {}
        }
    }
    out
}

/// 違う葉を受け取る関数（場所、前、後）
type Leaf<'a> = dyn FnMut(&[String], Option<&Value>, Option<&Value>) + 'a;

/// 値の木 a・b の違う葉（並びの長さが違えば並びごと、形が違えばその所ごと）を f に渡す。path は鍵と番号
fn leaf_changes(a: Option<&Value>, b: Option<&Value>, path: &mut Vec<String>, f: &mut Leaf) {
    let a = a.filter(|x| !x.is_null());
    let b = b.filter(|x| !x.is_null());
    if a == b {
        return;
    }
    match (a, b) {
        (Some(Value::Object(x)), Some(Value::Object(y))) => {
            let keys: BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            for k in keys {
                path.push(k.clone());
                leaf_changes(x.get(k), y.get(k), path, f);
                path.pop();
            }
        }
        (Some(Value::Array(x)), Some(Value::Array(y))) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                path.push(i.to_string());
                leaf_changes(Some(p), Some(q), path, f);
                path.pop();
            }
        }
        _ => f(path, a, b),
    }
}

/// 並び bs（群・BS の口の先も）の中の id のブロック
fn find_block<'a>(bs: &'a Value, id: &str) -> Option<&'a Value> {
    for b in bs.as_array()? {
        if b["id"] == id {
            return Some(b);
        }
        for k in lensbench_project::BLOCK_LISTS {
            if let Some(x) = b.pointer(k).and_then(|l| find_block(l, id)) {
                return Some(x);
            }
        }
    }
    None
}

/// 並び bs の中の id のブロックのすぐ後の空気（id の無い空気）
fn air_after<'a>(bs: &'a Value, id: &str) -> Option<&'a Value> {
    let list = bs.as_array()?;
    if let Some(i) = list.iter().position(|b| b["id"] == id) {
        return list.get(i + 1).filter(|x| x["type"] == "air");
    }
    list.iter().find_map(|b| {
        lensbench_project::BLOCK_LISTS
            .iter()
            .find_map(|k| b.pointer(k).and_then(|l| air_after(l, id)))
    })
}

/// 要素のブロック id の名前（群をまたいで数えた行の番号と品名。行でなければ id）
fn el_label(rows: &DocView, id: &str) -> String {
    match rows.rows.iter().position(|r| r.id == id) {
        Some(k) => trf("Element {} ({})", &[&(k + 1), &rows.label(k)]),
        None => id.to_string(),
    }
}

/// 面の上書きの並び（ブロックの形 {"surface", "set"} と、状態の形 {"surface", "field", "value"}）の前後を、面と値の
/// 名前ごとに比べた行。el は要素の名前、st は状態（「 [状態]」か空）
fn edit_changes(el: &str, st: &str, old: Option<&Value>, new: Option<&Value>) -> Vec<String> {
    let map = |v: Option<&Value>| -> BTreeMap<(u64, String), Value> {
        v.and_then(Value::as_array)
            .into_iter()
            .flatten()
            .flat_map(|e| {
                if e.get("set").is_some() {
                    return crate::combo_tree::edit_items(e)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|(s, f, v)| ((s as u64, f), v))
                        .collect();
                }
                let one = || {
                    let s = e.get("surface")?.as_u64()?;
                    let f = e.get("field")?.as_str()?.to_string();
                    Some(((s, f), e.get("value").cloned().unwrap_or(Value::Null)))
                };
                one().into_iter().collect::<Vec<_>>()
            })
            .collect()
    };
    let (ma, mb) = (map(old), map(new));
    let keys: BTreeSet<&(u64, String)> = ma.keys().chain(mb.keys()).collect();
    keys.into_iter()
        .filter(|k| ma.get(*k) != mb.get(*k))
        .map(|(s, f)| {
            format!(
                "{}{st}: {} → {}",
                trf("{} surface {} {}", &[&el, &(s + 1), &field_label(f, None)]),
                show_val(ma.get(&(*s, f.clone()))),
                show_val(mb.get(&(*s, f.clone())))
            )
        })
        .collect()
}

/// ブロックの中の場所の名前（面の値は面の表の欄の名前）
fn block_field(path: &[String]) -> String {
    let p: Vec<&str> = path.iter().map(String::as_str).collect();
    let idx = |s: &str| s.parse::<usize>().ok();
    match p.as_slice() {
        ["decenter", i] => idx(i)
            .and_then(|i| PLACE.get(i))
            .copied()
            .unwrap_or("decenter")
            .into(),
        ["tilt", i] => idx(i)
            .and_then(|i| PLACE.get(i + 2))
            .copied()
            .unwrap_or("tilt")
            .into(),
        ["on"] => "ON".into(),
        ["semi"] => field_label("semi", None),
        ["source", "surfaces", i, f, rest @ ..] => {
            let name = match (*f, rest) {
                ("asph", [k]) => field_label("asph", idx(k)),
                _ => field_label(face_key(f), None),
            };
            trf("surface {} {}", &[&(idx(i).unwrap_or(0) + 1), &name])
        }
        _ => join(path),
    }
}

/// 面の書式の鍵を面の表の欄の名前の鍵に
fn face_key(f: &str) -> &str {
    match f {
        "radius" => "r",
        "conic" => "k",
        "medium" => "material",
        f => f,
    }
}

/// 系の値の場所の名前（プロジェクトの最上位の項目名から）
fn sys_field(path: &[String]) -> String {
    let p: Vec<&str> = path.iter().map(String::as_str).collect();
    let idx = |s: &str| s.parse::<usize>().unwrap_or(0);
    match p.as_slice() {
        ["wavelengths", i, "um"] => SysQ::Wave(idx(i)).label(),
        ["wavelengths", i, "weight"] => SysQ::WaveW(idx(i)).label(),
        ["wavelengths", ..] => tr("Wavelengths").into(),
        ["fields", "points", i, "0"] => SysQ::FieldX(idx(i)).label(),
        ["fields", "points", i, "1"] => SysQ::FieldY(idx(i)).label(),
        ["fields", "weights", i] => SysQ::FieldW(idx(i)).label(),
        ["fields", "kind" | "type"] => SysQ::FieldType.label(),
        ["fields", ..] => tr("Fields").into(),
        ["aperture", "value"] => SysQ::ApValue.label(),
        ["aperture", ..] => SysQ::ApType.label(),
        ["primary"] => SysQ::Primary.label(),
        ["object_distance"] => SysQ::ObjDist.label(),
        ["telecentric"] => SysQ::Telecentric.label(),
        _ => join(path),
    }
}

/// 知らない場所: 鍵と番号をつないだもの（番号は 1 始まり）
fn join(path: &[String]) -> String {
    path.iter()
        .map(|s| match s.parse::<usize>() {
            Ok(i) => (i + 1).to_string(),
            Err(_) => s.clone(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// 値の表示（数は有効数字 6 桁、並び・中身は要約、無いは —）
fn show_val(v: Option<&Value>) -> String {
    let Some(v) = v else {
        return "—".into();
    };
    if let Some(x) = lensbench_gui_kit::widgets::json_num(v) {
        return lensbench_core::text::fmt_sig(x, 6);
    }
    match v {
        Value::Null => "—".into(),
        Value::Bool(b) => b.to_string(),
        Value::String(s) if s.is_empty() => "\"\"".into(),
        Value::String(s) => s.clone(),
        Value::Array(a) if a.len() <= 4 && a.iter().all(|x| !x.is_array() && !x.is_object()) => {
            format!(
                "[{}]",
                a.iter()
                    .map(|x| show_val(Some(x)))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
        Value::Array(a) => trf("{} items", &[&a.len()]),
        Value::Object(_) => "{…}".into(),
        Value::Number(n) => n.to_string(),
    }
}

/// 操作の種類の名前（段の名前の頭）。欄の書き換え・表示だけの操作は None
pub(in crate::app) fn msg_kind(msg: &Msg) -> Option<&'static str> {
    Some(match msg {
        Msg::Opt(_) | Msg::RunOpt => tr("Optimize"),
        Msg::Swap(_) => tr("Swap search"),
        Msg::Zoom(_) => tr("Zoom"),
        Msg::Tol(_) | Msg::RunTol => tr("Tolerance"),
        Msg::Catalog(_) => tr("Catalog"),
        Msg::LensData(_) => tr("Lens Data"),
        Msg::Combo(_) => tr("Combination"),
        Msg::FocusImage => tr("Image at paraxial focus"),
        Msg::CycleConfig(_) => tr("State"),
        Msg::SetParam(..) | Msg::AddParam(_) | Msg::RemoveParam(_) => tr("Parameters"),
        Msg::Replayed(_, m) => return msg_kind(m),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lensbench_docedit::gui_view::GuiView;

    /// 前の絞りと玉 L1・L2（後の空気は 1 mm）
    fn sample() -> Value {
        serde_json::to_value(crate::combo::lens_doc(2.5, 5.0, &[1.0, 1.0])).unwrap()
    }

    /// 文書 a（見え方 va）から b（vb）への段
    fn describe(a: &Value, va: &GuiView, b: &Value, vb: &GuiView, kind: Option<&str>) -> Step {
        let side = |v: &Value, view: &GuiView| {
            let p: Project = serde_json::from_value(v.clone()).unwrap();
            let rows = lensbench_docedit::doc_view::DocView::build(&p, None, view);
            (p, rows)
        };
        let ((pa, ra), (pb, rb)) = (side(a, va), side(b, vb));
        describe_docs([Some(&pa), Some(&pb)], [&ra, &rb], kind)
    }

    /// 段の名前: 系の値・要素の値・面の上書きは「何: 前 → 後」、変わった所が多いと「ほか N か所」、操作の種類を頭に
    #[test]
    fn steps_name_what_changed() {
        let v0 = GuiView::default();
        let d = |a: &Value, b: &Value, kind| describe(a, &v0, b, &v0, kind);
        let a = sample();
        let mut b = a.clone();
        b["wavelengths"][0]["um"] = json!(0.6563);
        let s = d(&a, &b, None);
        assert!(
            s.title.contains("Wavelength 1") && s.title.contains("→ 0.6563"),
            "{s:?}"
        );
        let mut b = a.clone();
        b["blocks"][5]["t"] = json!(12.5);
        let s = d(&a, &b, Some("Optimize"));
        assert!(s.title.starts_with("Optimize: Element 2 ("), "{s:?}");
        assert!(
            s.title.ends_with("air: 1 → 12.5") || s.title.contains("→ 12.5"),
            "{s:?}"
        );
        // 面の上書き（面の表・マルチコンフィグの表の面の行）
        let mut b = a.clone();
        b["blocks"][2]["surface_edits"] = json!([{"surface": 0, "set": {"t": 6.0}}]);
        let s = d(&a, &b, None);
        assert!(s.title.contains("surface 1 thickness: — → 6"), "{s:?}");
        let mut c = b.clone();
        c["blocks"][2]["surface_edits"][0]["set"]["t"] = json!(7.0);
        let s = d(&b, &c, None);
        assert!(s.title.contains("surface 1 thickness: 6 → 7"), "{s:?}");
        // 群の中の要素も、群をまたいで数えた要素の番号で
        let mut g = a.clone();
        let bl = g["blocks"].as_array().unwrap().clone();
        g["blocks"] = json!([bl[0], bl[1], {"type": "group", "id": "G1",
            "blocks": [bl[2], bl[3], bl[4]]}, bl[5]]);
        let mut h = g.clone();
        h["blocks"][2]["blocks"][2]["surface_edits"] = json!([{"surface": 0, "set": {"t": 6.0}}]);
        let s = d(&g, &h, None);
        assert!(
            s.title.starts_with("Element 2 (") && s.title.contains("surface 1 thickness: — → 6"),
            "{s:?}"
        );
        // 多くの所: 1 行目＋ほか、中身は全部
        let mut b = a.clone();
        b["wavelengths"][0]["um"] = json!(0.5);
        b["fields"]["points"][1][1] = json!(9.0);
        b["aperture"]["value"] = json!(3.0);
        let s = d(&a, &b, None);
        assert_eq!(s.details.len(), 3, "{s:?}");
        assert!(s.title.contains("2 more"), "{s:?}");
        assert!(s.tip().lines().count() == 4);
        // ロックだけ変えたら、その要素の変更
        let mut v1 = GuiView::default();
        v1.set_lock("L2", true, false);
        assert!(describe(&a, &v0, &a, &v1, None)
            .title
            .starts_with("Change element 2 ("));
        // 要素の追加・削除は今までの名前
        let mut b = a.clone();
        b["blocks"].as_array_mut().unwrap().extend([
            crate::combo::test_lens("L3"),
            json!({"type": "air", "t": 1.0}),
        ]);
        assert!(d(&a, &b, None).title.starts_with("Add element"));
        assert!(Step::new("x", Vec::new()).age().contains('s'));
    }
}
