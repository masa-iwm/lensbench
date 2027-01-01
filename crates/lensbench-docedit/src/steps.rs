//! 元に戻す・やり直すの段の名前と中身: 前後の文書の差の操作（[`DocOp`]）を、利用者の言葉の
//! 「何が・どの値からどの値へ」に直す（例「要素 2 (…) surface 1 thickness: 5 → 6」「Wavelength 2 [µm]: 0.5876 → 0.6563」）

use std::collections::{BTreeMap, BTreeSet};

use crate::doc::Doc;
use crate::doc_view::DocView;
use crate::face_edit::with_sign;
use crate::face_items::FIGURE;
use crate::i18n::{tr, trf};
use crate::names::{ap_field_label, field_label, SysQ, PLACE};
use lensbench_project::doc_ops::DocOp;
use lensbench_project::edit_ops::json_num;
use lensbench_project::{Block, LensSource, Project, State, SurfSpec};
use serde_json::Value;

/// 中身の行の数の上限（多いときは「ほか N か所」）
const MAX_DETAILS: usize = 12;

/// 元に戻すの 1 段の名前と中身
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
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
    pub fn new(title: impl Into<String>, details: Vec<String>) -> Step {
        Step {
            title: title.into(),
            details,
            at: web_time::Instant::now(),
            doc: false,
        }
    }

    /// 変わった所の一覧 `details` の要約を、名前 `kind` に添えた段
    pub fn with_details(kind: String, mut details: Vec<String>) -> Step {
        let title = match summary(&details) {
            Some(t) => format!("{kind}: {t}"),
            None => kind,
        };
        cut(&mut details);
        Step::new(title, details)
    }

    /// 文書を替えた段（新規・開く）
    pub fn doc(title: &str) -> Step {
        Step {
            doc: true,
            ..Step::new(title, Vec::new())
        }
    }

    /// 積んでからの時間（「12 s ago」「3 min ago」「2 h ago」）
    pub fn age(&self) -> String {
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
    pub fn tip(&self) -> String {
        let mut t = self.title.clone();
        for d in &self.details {
            t.push_str("\n• ");
            t.push_str(d);
        }
        t
    }
}

/// 変わった所の一覧の 1 行の要約（空なら None）
fn summary(details: &[String]) -> Option<String> {
    match details {
        [] => None,
        [one] => Some(one.clone()),
        [first, rest @ ..] => Some(trf("{} and {} more", &[first, &rest.len()])),
    }
}

/// 変わった所の一覧を上限までにする
fn cut(details: &mut Vec<String>) {
    if details.len() > MAX_DETAILS {
        let more = details.len() - MAX_DETAILS;
        details.truncate(MAX_DETAILS);
        details.push(trf("{} more", &[&more]));
    }
}

/// 履歴の一覧の 1 行: その段の直後の状態（一番下の行は、どの段よりも前の状態）
pub struct HistoryRow {
    /// 行の字（段の名前と、積んでからの時間）
    pub line: String,
    /// ホバーの文（変わった所が 2 つ以上の段だけ）
    pub tip: Option<String>,
    /// 押すと戻す（true）・やり直す向きと段の数。今の状態の行は None
    pub jump: Option<(bool, usize)>,
    /// やり直す段（薄く書く）
    pub redo: bool,
    /// 下に区切りの線を引く（文書を替えた段。その下は前の文書）
    pub end: bool,
}

/// 履歴の一覧の行（新しい順）。`undo` は元に戻す段の新しい順、`redo` はやり直す段の次の順。どの行を押しても、その行の
/// 操作をした直後の状態になる。段が 1 つも無ければ空
pub fn history_rows(undo: &[Step], redo: &[Step]) -> Vec<HistoryRow> {
    if undo.is_empty() && redo.is_empty() {
        return Vec::new();
    }
    let row = |s: &Step, jump: Option<(bool, usize)>| {
        let line = format!("{}   {}", s.title, s.age());
        HistoryRow {
            line: match jump {
                Some(_) => line,
                None => trf("Now: {}", &[&line]),
            },
            tip: (s.details.len() > 1).then(|| s.tip()),
            jump,
            redo: jump.is_some_and(|j| !j.0),
            end: s.doc,
        }
    };
    let back = |k: usize| (k > 0).then_some((true, k));
    let first = tr("Start (before all the steps)");
    let start = HistoryRow {
        line: match undo.is_empty() {
            true => trf("Now: {}", &[&first]),
            false => first.into(),
        },
        tip: None,
        jump: back(undo.len()),
        redo: false,
        end: false,
    };
    let ahead = (redo.iter().enumerate().rev()).map(|(i, s)| row(s, Some((false, i + 1))));
    let done = undo.iter().enumerate().map(|(i, s)| row(s, back(i)));
    ahead.chain(done).chain([start]).collect()
}

/// 要素の面の値の、文書の値（要素を光が進む向き）と面の表の値の符号の比（±1）: 要素の id・面（座標ブレークを除く、
/// 系の並びの向き）・値の名前と並びの中の番号（[`crate::face_edit::block_sign`]）から。分からない面は 1
pub type SignOf<'a> = &'a dyn Fn(&str, usize, (&str, Option<usize>)) -> f64;

/// 1 つの要素の [`SignOf`]
type FaceSign<'a> = &'a dyn Fn(usize, (&str, Option<usize>)) -> f64;

/// 文書 docs[0] から docs[1] への変更の段（kind は操作の種類。最適化の反映・差し替えなど、欄の書き換えは None）。
/// rows は前後の文書の行（要素の名前と番号）。文書が無ければ（プロジェクトとして書けない）行の出し入れだけ。面の値は
/// sign で面の表の符号にする
pub fn describe_docs(
    docs: [Option<&Project>; 2],
    rows: [&DocView; 2],
    kind: Option<&str>,
    sign: SignOf,
) -> Step {
    let base = rows_change(rows[0], rows[1]);
    let mut details = if rows[0].len() == rows[1].len() {
        changes(rows[1], docs, sign)
    } else {
        Vec::new()
    };
    let title = summary(&details).unwrap_or(base);
    cut(&mut details);
    let title = match kind {
        Some(k) => format!("{k}: {title}"),
        None => title,
    };
    Step::new(title, details)
}

/// 文書 a から b への変更の段（[`describe_docs`]）
pub fn describe(a: &Doc, b: &Doc, kind: Option<&str>, sign: SignOf) -> Step {
    describe_docs(
        [Some(&a.project), Some(&b.project)],
        [&a.base_rows(), &b.base_rows()],
        kind,
        sign,
    )
}

/// 変更の名前（要素の追加・削除・どの要素か・系の設定）。a・b は前後の文書の行
fn rows_change(a: &DocView, b: &DocView) -> String {
    use std::cmp::Ordering;
    let first_diff = |n: usize| (0..n).find(|&k| a.rows[k].id != b.rows[k].id).unwrap_or(n);
    match b.len().cmp(&a.len()) {
        Ordering::Greater => {
            let k = first_diff(a.len());
            return trf("Add element ({})", &[&b.label(k)]);
        }
        Ordering::Less => {
            let k = first_diff(b.len());
            return trf("Remove element ({})", &[&a.label(k)]);
        }
        Ordering::Equal => {}
    }
    let same = |x: &lensbench_project::rows::Row, y: &lensbench_project::rows::Row| {
        x.id == y.id
            && x.block == y.block
            && x.air == y.air
            && x.lead == y.lead
            && x.groups == y.groups
            && x.port == y.port
    };
    let diff: Vec<usize> = (0..a.len())
        .filter(|&k| {
            !same(&a.rows[k], &b.rows[k]) || a.locked(k) != b.locked(k) || a.fixed(k) != b.fixed(k)
        })
        .collect();
    match diff.as_slice() {
        [] => tr("System settings").into(),
        [k] => trf("Change element {} ({})", &[&(k + 1), &b.label(*k)]),
        _ => trf("Change {} elements", &[&diff.len()]),
    }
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
fn changes(b: &DocView, docs: [Option<&Project>; 2], sign: SignOf) -> Vec<String> {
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
                let el = El::of(b, pb, block);
                let face_sign = |i: usize, key: (&str, Option<usize>)| sign(block, i, key);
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
                                out.push(block_leaf(
                                    &el,
                                    "",
                                    (pb, block),
                                    path,
                                    [x, y],
                                    &face_sign,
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
                    if k == "glrs" {
                        let (a, b) = (surf_at(va.get(k)), surf_at(Some(new)));
                        out.push(format!("{}: {a} → {b}", sys_field(std::slice::from_ref(k))));
                        continue;
                    }
                    let was = old.and_then(|o| o.get(k));
                    if k == "surface_edits" {
                        out.extend(edit_changes(&el.name, "", [was, Some(new)], &face_sign));
                        continue;
                    }
                    leaf_changes(was, Some(new), &mut vec![k.clone()], &mut |path, x, y| {
                        out.push(block_leaf(&el, "", (pb, block), path, [x, y], &face_sign));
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
            DocOp::SetProject { fields, .. } => {
                let va =
                    va_cache.get_or_insert_with(|| serde_json::to_value(pa).unwrap_or(Value::Null));
                for (k, new) in fields {
                    // 同じ状態が並んでいれば、状態ごとに要素と系の値で言う（出し入れ・名前の変更は並びのまま）
                    let names = |p: &Project| -> Vec<String> {
                        p.states.iter().map(|s| s.name.clone()).collect()
                    };
                    if k == "states" && names(pa) == names(pb) {
                        for (x, y) in pa.states.iter().zip(&pb.states) {
                            state_changes(b, pb, [x, y], sign, &mut out);
                        }
                        continue;
                    }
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
            // 要素・状態の出し入れと名前は段の名前（[`rows_change`]）が言う
            _ => {}
        }
    }
    out
}

/// 同じ名前の状態 x から y へ変わった値の行（b・p は後の文書の行と文書）
fn state_changes(
    b: &DocView,
    p: &Project,
    [x, y]: [&State; 2],
    sign: SignOf,
    out: &mut Vec<String>,
) {
    let st = format!(" [{}]", y.name);
    let ids: BTreeSet<&String> = x.set.keys().chain(y.set.keys()).collect();
    for id in ids {
        let (was, new) = (x.set.get(id), y.set.get(id));
        let el = El::of(b, p, id);
        let face_sign = |i: usize, key: (&str, Option<usize>)| sign(id, i, key);
        let keys: BTreeSet<&String> = (was.iter().chain(&new)).flat_map(|m| m.keys()).collect();
        for k in keys {
            let of = [was, new].map(|m| m.and_then(|m| m.get(k)));
            if k == "surface_edits" {
                out.extend(edit_changes(&el.name, &st, of, &face_sign));
                continue;
            }
            leaf_changes(of[0], of[1], &mut vec![k.clone()], &mut |path, x, y| {
                out.push(block_leaf(&el, &st, (p, id), path, [x, y], &face_sign));
            });
        }
    }
    let keys: BTreeSet<&String> = x.system.keys().chain(y.system.keys()).collect();
    for k in keys {
        let mut path = vec![k.clone()];
        leaf_changes(
            x.system.get(k),
            y.system.get(k),
            &mut path,
            &mut |path, x, y| {
                let what = sys_field(path);
                out.push(format!("{what}{st}: {} → {}", show_val(x), show_val(y)));
            },
        );
    }
    let picks = |s: &State| serde_json::to_value(&s.picks).unwrap_or(Value::Null);
    if x.picks != y.picks {
        let (x, y) = (picks(x), picks(y));
        out.push(format!(
            "{}{st}: {} → {}",
            tr("Pickups"),
            show_val(Some(&x)),
            show_val(Some(&y))
        ));
    }
}

/// XY 多項式の項の並び [[i, j, a], …] を {項の名前: a} に（書式でなければ None）
fn xy_terms(v: &Value) -> Option<Value> {
    let term = |t: &Value| {
        let [i, j, a] = t.as_array()?.as_slice() else {
            return None;
        };
        Some((format!("x{}y{}", i.as_u64()?, j.as_u64()?), a.clone()))
    };
    let m: Option<serde_json::Map<String, Value>> = v.as_array()?.iter().map(term).collect();
    m.map(Value::Object)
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
    // XY 多項式の項は、並びの番号でなく項ごとに
    if let ([.., k, t], Some(x), Some(y)) = (path.as_slice(), a, b) {
        let poly = (k == "xy" || k == "phase") && t == "terms";
        if let (true, Some(x), Some(y)) = (poly, xy_terms(x), xy_terms(y)) {
            return leaf_changes(Some(&x), Some(&y), path, f);
        }
    }
    // 測ったデータは、点ごとでなくファイルの名前で
    if path.last().is_some_and(|k| k == "grid") {
        let file = |v: Option<&Value>| v.and_then(|v| v.get("file")).cloned();
        let files = [a, b].map(file);
        if let ([x, y], true) = (&files, files.iter().any(Option::is_some)) {
            return f(path, x.as_ref().or(a), y.as_ref().or(b));
        }
    }
    // 面の行の種類が変わったら、`shape`・`asph` の出入りでなく種類の名前で
    let types = match (list_row_at(path), a, b) {
        (true, Some(x), Some(y)) => [x, y].map(crate::elem::write_face::row_type),
        _ => [None, None],
    };
    let retyped = types[0] != types[1] && types.iter().all(Option::is_some);
    if retyped {
        let [x, y] = types.map(|t| serde_json::json!(t));
        path.push("type".into());
        f(path, Some(&x), Some(&y));
        path.pop();
    }
    // 種類を替えただけの係数（0 だけの並び）は、種類の行が言う
    let zeros = |v: Option<&Value>| {
        let all = |a: &Vec<Value>| a.iter().all(|x| x.as_f64() == Some(0.0));
        v.is_none_or(|v| v.is_null() || v.as_array().is_some_and(all))
    };
    match (a, b) {
        (Some(Value::Object(x)), Some(Value::Object(y))) => {
            let keys: BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            for k in keys {
                let said = k == "shape"
                    || k == "action"
                    || k == "asph" && zeros(x.get(k)) && zeros(y.get(k));
                if retyped && said {
                    continue;
                }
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

/// 値の変わったブロックの名前
struct El {
    /// 要素の名前（[`el_label`]）
    name: String,
    /// name の要素の後の間隔（状態の値を持つために名前「要素の id_air」を付けたもの。自分で付けた名前の間隔は、その名前で言う）
    air: bool,
}

impl El {
    fn of(rows: &DocView, p: &Project, id: &str) -> El {
        let owner = id.rsplit_once("_air").filter(|(owner, n)| {
            let auto = n.is_empty()
                || n.strip_prefix('#')
                    .is_some_and(|n| n.parse::<u32>().is_ok());
            let after = crate::doc_edit::air_after(&p.blocks, owner);
            auto && after.is_some_and(|(air, _)| air.is_some_and(|a| a.id() == id))
        });
        El {
            name: el_label(rows, owner.map_or(id, |x| x.0)),
            air: owner.is_some(),
        }
    }
}

/// ブロックの中の場所 path の値 x → y の行。面の並びの面は、面の表の面の番号（裏返した玉は逆の順）と符号で
fn block_leaf(
    el: &El,
    st: &str,
    (p, id): (&Project, &str),
    path: &[String],
    [x, y]: [Option<&Value>; 2],
    sign: FaceSign,
) -> String {
    let row = list_row(path).and_then(|(i, f, rest)| {
        let b = lensbench_project::doc_ops::find_block(&p.blocks, id)?;
        let (i, flip) = match (f, rest) {
            ("zernike", _) => table_zern(b, i, rest)?,
            (FIGURE, _) => table_figure(b, i, rest)?,
            ("biconic" | "xy", _) => table_biconic(b, i, (f, rest))?,
            ("action", _) => table_action(b, i, rest)?,
            _ => table_face(b, i, f)?,
        };
        let f = match (f, rest) {
            ("zernike", [k, _]) if k == "coef" => "zern_coef",
            ("biconic", [k]) if k != "conic_x" => "bic_cx",
            ("xy", [k, _]) if k == "terms" => "xy_coef",
            _ => f,
        };
        let key = face_key(f);
        let idx = rest.first().and_then(|k| k.parse().ok());
        let name = match (key, rest) {
            ("asph", [_]) => field_label("asph", idx),
            ("zern_coef", [_, i]) => field_label("zern_coef", i.parse().ok()),
            ("zernike", [k]) => field_label(&format!("zern_{k}"), None),
            ("bic_cx", [k]) if k == "radius_x" => tr("X radius").into(),
            ("biconic", [_]) => field_label("bic_kx", None),
            ("biconic", []) => tr("X section of its own").into(),
            ("xy_coef", [_, name]) => name.clone(),
            ("xy", [k]) if k == "norm" => field_label("xy_norm", None),
            ("xy", _) => field_label("xy_coef", None),
            ("action", _) => action_label(rest),
            _ => face_part(key, rest),
        };
        let name = trf("surface {} {}", &[&(i + 1), &name]);
        Some((name, flip * sign(i, (key, idx))))
    });
    let (name, s) = row.unwrap_or_else(|| (block_field(path), 1.0));
    let name = match path {
        [k] if el.air && k == "t" => tr("air").to_string(),
        _ if el.air => format!("{} {name}", tr("air")),
        _ => name,
    };
    let el = &el.name;
    format!(
        "{el} {name}{st}: {} → {}",
        show_turned(x, s),
        show_turned(y, s)
    )
}

/// path が面の並びの 1 つの面（行の全部）か
fn list_row_at(path: &[String]) -> bool {
    match path {
        [a, b, _] => a == "source" && b == "surfaces",
        [a, _] => a == "surfaces",
        _ => false,
    }
}

/// 面の並び（自作の玉の `source`・面の並びの要素）の中の場所なら、書いてある番号・値の名前・その中
fn list_row(path: &[String]) -> Option<(usize, &str, &[String])> {
    let rest = match path {
        [a, b, rest @ ..] if a == "source" && b == "surfaces" => rest,
        [a, rest @ ..] if a == "surfaces" => rest,
        _ => return None,
    };
    let [i, f, rest @ ..] = rest else {
        return None;
    };
    Some((i.parse().ok()?, f, rest))
}

/// 要素 b の面の並びの i 番目の値 f が、面の表で要素の何番目の面（座標ブレークを除く）に出るかと、裏返しの符号。
/// 裏返した玉は面が逆の順で、面の後ろの厚みと媒質は 1 つ前の面に付き、曲率と非球面の符号が逆
fn table_face(b: &Block, i: usize, f: &str) -> Option<(usize, f64)> {
    match b {
        Block::Lens {
            source: LensSource::Surfaces { surfaces },
            reversed: true,
            ..
        } => {
            let gap = matches!(f, "t" | "medium" | "dn" | "disp" | "nd" | "vd" | "dpgf");
            let i = surfaces.len().checked_sub(1 + i + usize::from(gap))?;
            let turned = matches!(f, "radius" | "c" | "asph");
            Some((i, if turned { -1.0 } else { 1.0 }))
        }
        Block::Lens {
            source: LensSource::Surfaces { surfaces },
            ..
        }
        | Block::Surfaces { surfaces, .. } => {
            let cb = |s: &&SurfSpec| s.coordinate_break.is_some();
            if surfaces.get(i).is_none_or(|s| cb(&s)) {
                return None;
            }
            Some((i - surfaces[..i].iter().filter(cb).count(), 1.0))
        }
        _ => None,
    }
}

/// 面の並びの i 番目の面の Zernike の項の値 rest（`zernike` の中の場所）の、[`table_face`]。裏返した玉では、x について奇の項と
/// 偏心 x がもう 1 度裏返る
fn table_zern(b: &Block, i: usize, rest: &[String]) -> Option<(usize, f64)> {
    let (at, _) = table_face(b, i, "zernike")?;
    let Some(row) = turned_row(b, i) else {
        return Some((at, 1.0));
    };
    let fringe = row.zernike.as_ref().is_some_and(|z| z.fringe);
    Some((at, zern_turn(rest, fringe)))
}

/// 裏返した玉の、面の並びの i 番目の行
fn turned_row(b: &Block, i: usize) -> Option<&SurfSpec> {
    match b {
        Block::Lens {
            source: LensSource::Surfaces { surfaces },
            reversed: true,
            ..
        } => surfaces.get(i),
        _ => None,
    }
}

/// 面の並びの i 番目の面の誤差の値 rest（`figure_error` の中の場所）の、[`table_face`]。裏返した玉では項が [`table_zern`] と
/// 同じに裏返り、角度の符号も逆
fn table_figure(b: &Block, i: usize, rest: &[String]) -> Option<(usize, f64)> {
    let (at, _) = table_face(b, i, FIGURE)?;
    let Some(row) = turned_row(b, i) else {
        return Some((at, 1.0));
    };
    let of_terms = |z: Option<&lensbench_core::freeform::ZernSag>, rest| {
        zern_turn(rest, z.is_some_and(|z| z.fringe))
    };
    let e = row.figure_error.as_ref();
    let s = match rest {
        [k, rest @ ..] if k == "zernike" => of_terms(e.and_then(|e| e.zern()), rest),
        [k, rest @ ..] if k == "added" => of_terms(e.and_then(|e| e.added()), rest),
        [k] if k == "angle" => -1.0,
        _ => 1.0,
    };
    Some((at, s))
}

/// 裏返した玉の Zernike の項の値 rest（`coef` の番号か `norm` などの名前）の符号
fn zern_turn(rest: &[String], fringe: bool) -> f64 {
    let odd = |j: usize| lensbench_core::freeform::zern_odd_x(j + 1, fringe);
    let turned = match rest {
        [k, j] if k == "coef" => j.parse().is_ok_and(|j| !odd(j)),
        [k] => k == "dx",
        _ => false,
    };
    if turned {
        -1.0
    } else {
        1.0
    }
}

/// 面の並びの i 番目の面の、x の向きの断面・XY 多項式の値（`biconic`・`xy` とその中の場所）の、[`table_face`]。裏返した玉では、
/// 曲率と、x について偶の項の符号が逆
fn table_biconic(b: &Block, i: usize, (f, rest): (&str, &[String])) -> Option<(usize, f64)> {
    let (at, _) = table_face(b, i, f)?;
    let turned = match (f, rest) {
        ("biconic", [k]) => k != "conic_x",
        ("xy", [_, name]) => !odd_x(name),
        _ => false,
    };
    let back = matches!(b, Block::Lens { reversed: true, .. });
    let s = if turned && back { -1.0 } else { 1.0 };
    Some((at, s))
}

/// 面の並びの i 番目の面の、働きの値（`action` の中の場所 rest）の、[`table_face`]。裏返した玉では、位相の x について奇の項の符号が逆
fn table_action(b: &Block, i: usize, rest: &[String]) -> Option<(usize, f64)> {
    let (at, _) = table_face(b, i, "action")?;
    let odd = matches!(rest, [_, _, t, name] if t == "terms" && odd_x(name));
    let back = matches!(b, Block::Lens { reversed: true, .. });
    Some((at, if odd && back { -1.0 } else { 1.0 }))
}

/// 働きの値（`action` の中の場所 rest）の名前
fn action_label(rest: &[String]) -> String {
    let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
    match rest[..] {
        ["grating", "lines_per_mm"] => field_label("grating_lines", None),
        ["grating", "order"] | [_, "phase", "order"] => field_label("grating_order", None),
        ["binary1", "phase", "norm"] => field_label("binary1_norm", None),
        ["binary1", "phase", "terms", name] => trf("phase {}", &[&name]),
        ["binary1", "phase", "terms"] => field_label("binary1_coef", None),
        ["paraxial", "f"] => field_label("focal", None),
        _ => rest.join(" "),
    }
}

/// XY 多項式の項の名前 name（`x2y1` など）が x について奇か
fn odd_x(name: &str) -> bool {
    let x = name.trim_start_matches('x').split('y').next();
    x.and_then(|x| x.parse().ok())
        .is_some_and(|x: u32| x % 2 == 1)
}

/// 符号 s を掛けた値の字
fn show_turned(v: Option<&Value>, s: f64) -> String {
    show_val(v.map(|v| with_sign(v.clone(), s)).as_ref())
}

/// 面の上書きの並び（ブロックの形 {"surface", "set"} と、状態の形 {"surface", "field", "value"}）の前後を、面と値の
/// 名前ごとに比べた行。el は要素の名前、st は状態（「 [状態]」か空）。値は sign で面の表の符号に
fn edit_changes(
    el: &str,
    st: &str,
    [old, new]: [Option<&Value>; 2],
    sign: FaceSign,
) -> Vec<String> {
    let map = |v: Option<&Value>| -> BTreeMap<(u64, String), Value> {
        v.and_then(Value::as_array)
            .into_iter()
            .flatten()
            .flat_map(|e| {
                if e.get("set").is_some() {
                    return crate::face_items::edit_items(e)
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
    let mut out = Vec::new();
    for k in keys {
        let (s, f) = k;
        let mut turn = sign(*s as usize, (f, None));
        let mut of = [ma.get(k).cloned(), mb.get(k).cloned()];
        if f == FIGURE {
            // 符号が替わるのは項の係数と格子の値だけ
            let s = std::mem::replace(&mut turn, 1.0) * sign(*s as usize, ("zern_coef", None));
            for v in of.iter_mut().flatten() {
                *v = lensbench_project::surface_edit::figure_signed(v, s).unwrap_or(v.take());
            }
        }
        if f == "asph" {
            // 符号が替わるかは項ごと（Irregular の偏心と角度は替わらない）
            turn = 1.0;
            let items = of.iter_mut().flatten().filter_map(Value::as_array_mut);
            for (i, v) in items.flat_map(|a| a.iter_mut().enumerate()) {
                *v = with_sign(v.take(), sign(*s as usize, (f, Some(i))));
            }
        }
        for (name, [x, y]) in parts_changed(f, of.each_ref().map(Option::as_ref)) {
            out.push(format!(
                "{}{st}: {} → {}",
                trf("{} surface {} {}", &[&el, &(s + 1), &name]),
                show_turned(x.as_ref(), turn),
                show_turned(y.as_ref(), turn)
            ));
        }
    }
    out
}

/// 面の値 f の前後 [a, b] で変わった所の名前と値: 開口は中の数ごと（種類が変われば種類）、傾き偏心と係数の並びは数ごと、ほかは値の全部
fn parts_changed(f: &str, [a, b]: [Option<&Value>; 2]) -> Vec<(String, [Option<Value>; 2])> {
    if a == b {
        return Vec::new();
    }
    let inside = |x: Option<Value>, y: Option<Value>| {
        let mut out = Vec::new();
        leaf_changes(x.as_ref(), y.as_ref(), &mut Vec::new(), &mut |p, x, y| {
            out.push((face_part(f, p), [x.cloned(), y.cloned()]));
        });
        out
    };
    if is_ap(f) {
        let ([ka, va], [kb, vb]) = (ap_kind(a), ap_kind(b));
        return match ka == kb {
            true => inside(va, vb),
            false => vec![(face_part(f, &[]), [ka, kb])],
        };
    }
    if let ("before" | "after", Some(x), Some(y)) = (f, tilt_parts(a), tilt_parts(b)) {
        return inside(Some(x), Some(y));
    }
    if f == FIGURE {
        return inside(a.cloned(), b.cloned());
    }
    // 末尾の 0 を持たない並びなので、数を揃えて比べる
    if let ("xy_coef" | "binary1_coef", Some(Value::Array(x)), Some(Value::Array(y))) = (f, a, b) {
        let n = x.len().max(y.len());
        let fill = |a: &[Value]| {
            let mut a = a.to_vec();
            a.resize(n, 0.0.into());
            Some(Value::Array(a))
        };
        return inside(fill(x), fill(y));
    }
    // 係数の並びは変わった番号ごと（数が変われば全部）
    if let ("asph" | "zern_coef", Some(Value::Array(_)), Some(Value::Array(_))) = (f, a, b) {
        return inside(a.cloned(), b.cloned());
    }
    vec![(face_part(f, &[]), [a.cloned(), b.cloned()])]
}

fn is_ap(f: &str) -> bool {
    matches!(f, "aperture" | "ap")
}

/// 開口の値の種類と中の数。書き方は 2 つ: プロジェクトの {"type": 種類, 数…} と、面のデータの {種類: {数…}}
fn ap_kind(v: Option<&Value>) -> [Option<Value>; 2] {
    let Some(Value::Object(o)) = v else {
        return [None, None];
    };
    if let Some(t) = o.get("type") {
        let mut nums = o.clone();
        nums.remove("type");
        return [Some(t.clone()), Some(nums.into())];
    }
    match o.iter().next() {
        Some((k, x)) if o.len() == 1 => [Some(k.to_lowercase().into()), Some(x.clone())],
        _ => [None, v.cloned()],
    }
}

/// 傾き偏心の値を {数の名前: 数, "order": 順序} に（書いていない数は 0）。書き方は 2 つ: プロジェクトの
/// {"decenter", "tilt", "order"} と、面のデータの {"d", "order"}（面の後は {"Tilt": …} の中）
fn tilt_parts(v: Option<&Value>) -> Option<Value> {
    let v = v?;
    let o = v.get("Tilt").unwrap_or(v).as_object()?;
    let num = |i: usize| {
        let (k, i) = if o.contains_key("d") {
            ("d", i)
        } else if i < 2 {
            ("decenter", i)
        } else {
            ("tilt", i - 2)
        };
        o.get(k)
            .and_then(|a| a.get(i))
            .cloned()
            .unwrap_or_else(|| 0.0.into())
    };
    let nums = PLACE.iter().enumerate();
    let mut out: serde_json::Map<String, Value> =
        nums.map(|(i, n)| ((*n).to_string(), num(i))).collect();
    if let Some(x) = o.get("order") {
        out.insert("order".into(), x.clone());
    }
    Some(out.into())
}

/// 面の値 f の、中の場所 path の名前
fn face_part(f: &str, path: &[String]) -> String {
    let last = path.last().map(String::as_str);
    match (f, last) {
        (f, None) if is_ap(f) => tr("aperture").into(),
        (f, Some(k)) if is_ap(f) => format!("{} {}", tr("aperture"), ap_field_label(k)),
        ("before" | "after", _) => {
            let head = match f {
                "before" => tr("Tilt/decenter before"),
                _ => tr("Tilt/decenter after"),
            };
            match last {
                Some("order") => format!("{head} {}", tr("order")),
                Some(n) => format!("{head} {n}"),
                None => head.into(),
            }
        }
        ("asph" | "zern_coef" | "xy_coef" | "binary1_coef", Some(i)) => {
            field_label(f, i.parse().ok())
        }
        (FIGURE, Some(_)) => figure_part(path),
        _ => field_label(f, None),
    }
}

/// 面の誤差の中の場所 path の名前
fn figure_part(path: &[String]) -> String {
    let p: Vec<&str> = path.iter().map(String::as_str).collect();
    let term = |i: &str| i.parse::<usize>().map_or(0, |i| i + 1);
    match p.as_slice() {
        ["on"] => field_label("err_on", None),
        ["size", "value"] => field_label("err_size", None),
        ["scale"] => field_label("err_scale", None),
        ["angle"] => field_label("err_angle", None),
        ["added", "coef", i] => trf("figure error added Z{}", &[&term(i)]),
        ["added", ..] => field_label("err_added", None),
        ["zernike", "coef", i] => trf("figure error Z{}", &[&term(i)]),
        ["zernike"] | ["zernike", "coef"] => tr("Zernike terms of the figure error").into(),
        ["grid", ..] => tr("measured data of the figure error").into(),
        ["size"] => tr("size of the figure error").into(),
        ["size", k] => trf("size of the figure error: {}", &[k]),
        [.., k] => trf("figure error {}", &[k]),
        [] => field_label(FIGURE, None),
    }
}

/// ブロックの中の場所の名前（面の並びの面の値は [`block_leaf`]）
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
        ["apodization", "gaussian"] => tr("Apodization factor").into(),
        ["apodization", ..] => tr("Apodization type").into(),
        ["projection", ..] => tr("Projection").into(),
        ["primary"] => SysQ::Primary.label(),
        ["object_distance"] => SysQ::ObjDist.label(),
        ["glrs"] => tr("Global reference surface").into(),
        ["telecentric"] => SysQ::Telecentric.label(),
        ["environment", "temperature_c"] => SysQ::Temperature.label(),
        ["environment", "pressure_atm"] => SysQ::Pressure.label(),
        ["environment", "adjust_index"] => SysQ::AdjustIndex.label(),
        ["environment"] => tr("Environment").into(),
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

/// 面の参照の表示（プロジェクトファイルの 1 行の書き方。無いは —）
fn surf_at(v: Option<&Value>) -> String {
    let at = v.and_then(|v| serde_json::from_value::<lensbench_project::SurfAt>(v.clone()).ok());
    at.map_or_else(|| show_val(None), |at| at.text())
}

/// 値の表示（数は有効数字 6 桁、並び・中身は要約、無いは —）
fn show_val(v: Option<&Value>) -> String {
    let Some(v) = v else {
        return "—".into();
    };
    if let Some(x) = json_num(v) {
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
