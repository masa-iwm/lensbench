//! 名前で指す要素・群の動き（`L1.dx`・`G1.shift`）と空気の厚さ（`d.t`・`L1_air.t`）の、文書の値を読む・書く（見るパラメータの節とパレット）。最適化の結果は
//! 今の置き方への動きなので [`super::doc_vars::motion_doc`]、こちらは値そのもの

use lensbench_docedit::doc::Doc;
use lensbench_docedit::doc_edit::find_block;
use lensbench_docedit::doc_from::draft_of;
use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::elem::{prelude::*, ElemKind};
use lensbench_docedit::face_edit::FaceMap;
use lensbench_gui_base::i18n::tr;
use lensbench_project::{find_block_mut, Block, Project};

use super::doc_vars::{air_names, motion_doc, Motions};
use super::var_names::motion;
use crate::lens_data::{gap_fixed, solved_reason, Row};

/// 動き `name`（`L1.dx`・`G1.shift`）の、文書の今の値（開いている状態が変えていれば、その値）。要素・群の動きの名前でなければ None
fn moved(d: &Doc, name: &str) -> Option<Result<f64, String>> {
    let (id, i) = motion(name)?;
    let b = find_block(&d.project.blocks, id)?;
    let v = serde_json::to_value(b).unwrap_or_default();
    let group = matches!(b, Block::Group { .. });
    // 動かせる物の決まりは `motion_doc` と同じ
    let placed = || {
        let k = draft_of(&v).ok().filter(|x| !x.1).map(|x| x.0);
        group || k.is_some_and(|k| k.has_state_place() && k.kind() != ElemKind::Mirror)
    };
    let state = d.state().and_then(|n| {
        let s = d.project.states.iter().find(|s| s.name == n)?;
        s.set.get(id)
    });
    let of = |k: &str| state.and_then(|m| m.get(k)).unwrap_or(&v[k]).clone();
    Some(match i {
        0 | 1 if placed() => Ok(of("decenter")[i].as_f64().unwrap_or(0.0)),
        2..=4 if placed() => Ok(of("tilt")[i - 2].as_f64().unwrap_or(0.0)),
        5 if group => Ok(of("shift").as_f64().unwrap_or(0.0)),
        _ => Err(tr("only lenses and other placed elements move").into()),
    })
}

/// 動き `name`（`L1.dx`・`G1.shift`）の文書の値を `x` に置き換えた写し。ほかの偏心・傾きは変えない（最適化の動きは今の
/// 置き方に回転を掛けるので、足し算では書けない）
fn placed_at(d: &Doc, name: &str, x: f64) -> Result<Project, String> {
    let (id, i) = motion(name).unwrap_or_default();
    // 動かせない物・状態が変えている物は、最適化の動きと同じに断る（試しに動かす）
    let mut m = Motions::default();
    let (k, by) = if i == 5 { (5, x) } else { (0, 1.0) };
    m.units.entry(id.to_owned()).or_default()[k] = Some(by);
    let shifted = motion_doc(&d.project, d.state(), &m)?;
    if i == 5 {
        return Ok(shifted);
    }
    let mut q = Project::clone(&d.project);
    let place = match find_block_mut(&mut q.blocks, id) {
        Some(Block::Group { place, .. }) => Some(place),
        b => b.and_then(Block::place_mut),
    };
    let at = place.and_then(|p| p.decenter.iter_mut().chain(&mut p.tilt).nth(i));
    *at.ok_or_else(|| tr("only lenses and other placed elements move"))? = x;
    Ok(q)
}

/// 空気の厚さの名前 `name`（`d.t`・`L1_air.t`）の空気
struct AirAt {
    /// 前の要素の id
    id: String,
    /// 文書の今の値（開いている状態の値）
    t: f64,
    /// 変えられない理由（位置ごとのロック）
    fixed: Option<String>,
}

fn air(d: &Doc, name: &str) -> Option<AirAt> {
    let name = name.trim().strip_suffix(".t")?;
    let v = DocView::build(&d.project, d.view.shown(), &d.view);
    let names = air_names(&d.project, &v.rows);
    let k = names.iter().position(|a| a.as_deref() == Some(name))?;
    v.rows[k].air.as_ref()?;
    Some(AirAt {
        id: v.rows[k].id.clone(),
        t: v.gap_after(k)?,
        fixed: gap_fixed(&v, k),
    })
}

/// 要素 id の後の空気を変えられない理由: 次の要素の位置で決まる、ソルブ・ピックアップが付いている（面の表のマスと同じ。傾けた・
/// 偏心した群の後の間隔は、戻りの座標変換の面に付く）
fn held(m: &FaceMap, rows: &[Row], id: &str) -> Option<String> {
    let k = m.ids.iter().position(|x| x == id)?;
    let tail = m.tails.iter().find(|t| t.0 == k).map(|t| t.1);
    let j = tail.or_else(|| Some(m.spans.get(k)?.as_ref()?[1]));
    (m.placed_after(k).map(str::to_owned)).or_else(|| solved_reason(rows.get(j?)?, "t"))
}

/// 名前 `name` の、文書の今の値。要素・群の動きと空気の厚さだけ（ほかの名前は None。今の系の値を読む）。空気は、その空気だけの
/// 値（系の面の厚さは、群の移動・外した要素の分なども合わさり、折り返した後は負になる）
pub fn get(d: &Doc, name: &str) -> Option<Result<f64, String>> {
    moved(d, name).or_else(|| air(d, name).map(|x| Ok(x.t)))
}

/// 名前 `name` の値を `x` にした文書。[`get`] で読める名前だけで、その要素・空気の欄だけを書く（ほかの名前は None。系の面を通して
/// 書く）。`m` と `rows` は今の系の面（効かない空気・ソルブで決まる空気を断る）
pub fn put(
    d: &Doc,
    (m, rows): (&FaceMap, &[Row]),
    name: &str,
    x: f64,
) -> Option<Result<Project, String>> {
    if let Some(now) = moved(d, name) {
        return Some(now.and_then(|_| placed_at(d, name, x)));
    }
    let a = air(d, name)?;
    if let Some(why) = a.fixed.or_else(|| held(m, rows, &a.id)) {
        return Some(Err(why));
    }
    let m = Motions {
        airs: vec![(a.id, x)],
        ..Motions::default()
    };
    Some(motion_doc(&d.project, d.state(), &m))
}

/// 名前 `name` は要素・群の動きか（面の表が今の文書に追いついていなくても書ける）
pub fn is_motion(d: &Doc, name: &str) -> bool {
    moved(d, name).is_some()
}
