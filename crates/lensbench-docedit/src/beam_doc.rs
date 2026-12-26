//! 光束・表面の仕上げの欄が描く文書の読み口と、変えた一覧の文書の操作。
//! 光束はプロジェクトの `beams`、仕上げは要素の面・玉の縁・機構部品の項目に書いたもの（一覧は
//! [`lensbench_project::finish_json`] の形で集めた見え方）

use lensbench_core::scatter::ScatterModel;
use lensbench_project::doc_ops::{self, DocOp};
use lensbench_project::finish::FinishSpec;
use lensbench_project::light::LightSource;
use lensbench_project::{Beam, BeamRole, Block, Project};
use serde_json::{Map, Value};
use std::borrow::Cow;

use crate::i18n::{tr, trf};
use crate::selection::{FinishAt, Pick};
use crate::tree::What;

/// 要素のブロックの `type`（[`lensbench_project::Block`] の空気・群・検出器のほか）
pub const ELEMS: [&str; 9] = [
    "lens", "stop", "mirror", "surfaces", "import", "splitter", "prism", "join", "pass",
];

/// 文書 p の要素のブロック（空気・群・検出器を除き、群の中と BS の口の先も）の id と種類（`type`）を、id のある
/// ものだけ文書の順に
pub fn elem_types(p: &Project) -> Vec<(String, String)> {
    // 型のまま辿る（図・欄が毎画面読むので、ブロックを JSON にしない）。順は JSON の
    // `lensbench_project::BLOCK_LISTS`（群の中、BS の口 B・C・D の先）と同じ
    fn walk(bs: &[Block], out: &mut Vec<(String, String)>) {
        for b in bs {
            // 検出器のブロックは登録した種類の名前を `type` に持つ（組合せでは要素でなく系の検出器）
            let ty = b.type_name();
            if ELEMS.contains(&ty) && !b.id().is_empty() {
                out.push((b.id().to_string(), ty.to_string()));
            }
            match b {
                Block::Group { blocks, .. } => walk(blocks, out),
                Block::Splitter { spec, .. } => {
                    for k in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        walk(k, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&p.blocks, &mut out);
    out
}

/// 文書 p の要素の id（[`elem_types`] の順）
pub fn elem_ids(p: &Project) -> Vec<String> {
    elem_types(p).into_iter().map(|(id, _)| id).collect()
}

/// 文書 p の玉のブロック（カタログ・自作・.zmx の玉。縁の仕上げと光束の折り返しの先）の id
pub fn lens_ids(p: &Project) -> Vec<String> {
    elem_types(p)
        .into_iter()
        .filter(|(_, ty)| ty == "lens")
        .map(|(id, _)| id)
        .collect()
}

/// 光束の `turn` で面を折り返せる BS の id とその面（群の外の BS。群の中の BS では折り返せない）
pub fn bs_faces(p: &Project) -> Vec<(String, Vec<lensbench_project::BsFace>)> {
    fn walk(bs: &[Block], out: &mut Vec<(String, Vec<lensbench_project::BsFace>)>) {
        for b in bs {
            if let Block::Splitter { id, spec, .. } = b {
                let f = spec.turn_faces();
                if !id.is_empty() && !f.is_empty() {
                    out.push((id.clone(), f));
                }
                for k in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    walk(k, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(&p.blocks, &mut out);
    out
}

/// 光束を v にする操作（同じなら空）
pub fn beam_ops(p: &Project, v: &[Beam]) -> Result<Vec<DocOp>, String> {
    if p.beams == v {
        return Ok(Vec::new());
    }
    let val = if v.is_empty() {
        Value::Null
    } else {
        serde_json::to_value(v).map_err(|e| e.to_string())?
    };
    let mut fields = Map::new();
    fields.insert("beams".into(), val);
    Ok(vec![DocOp::SetProject { fields, rows: None }])
}

/// 光束 i の名前を to に変える操作（光束をつなぐ光源の元の光束・合わせた印の光束も付け替える）。名前にできなければ理由の誤り
pub fn rename_beam_ops(p: &Project, i: usize, to: &str) -> Result<Vec<DocOp>, String> {
    let mut v = p.beams.clone();
    let b = v.get_mut(i).ok_or_else(|| format!("no beam {i}"))?;
    let from = std::mem::replace(&mut b.name, to.to_string());
    let mut ops = beam_ops(p, &v)?;
    let Some(DocOp::SetProject { fields, .. }) = ops.first_mut() else {
        return Ok(ops);
    };
    let mut j = serde_json::to_value(p).map_err(|e| e.to_string())?;
    for (list, at) in [("sources", "/from_beam/beam"), ("fitted", "/beam")] {
        let mut hit = false;
        for x in j[list].as_array_mut().into_iter().flatten() {
            if let Some(n) = x.pointer_mut(at).filter(|n| **n == *from) {
                *n = Value::from(to);
                hit = true;
            }
        }
        if hit {
            fields.insert(list.into(), j[list].take());
        }
    }
    Ok(ops)
}

/// 光束 name を消す操作（合わせた印のうちその光束のものも外す）。つなぐ元にしている光源があれば、その光源を挙げた誤り
/// （光源のパワーが決まらなくなる）
pub fn remove_beam_ops(p: &Project, name: &str) -> Result<Vec<DocOp>, String> {
    let feeds = |s: &&LightSource| s.from_beam.as_ref().is_some_and(|f| f.beam == name);
    let used: Vec<&str> = (p.sources.iter().filter(feeds))
        .map(|s| s.id.as_str())
        .collect();
    if !used.is_empty() {
        return Err(trf(
            "Beam {} can't be removed: it gives the power of light source {}. Change that light source first",
            &[&name, &used.join(", ")],
        ));
    }
    let mut q = p.clone();
    q.beams.retain(|b| b.name != name);
    q.fitted.retain(|m| m.beam() != Some(name));
    doc_ops::diff(p, &q)
}

/// 光源を 1 つ足した並びの新しい光源（id は空いている `S1`・`S2`…、1 mW、系の波長と開口）
pub fn new_source(v: &[LightSource]) -> LightSource {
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

/// 光源の並び v にする操作（プロジェクトの検査を通らなければ、その誤り）
pub fn source_ops(p: &Project, v: &[LightSource]) -> Result<Vec<DocOp>, String> {
    let mut q = p.clone();
    q.sources = v.to_vec();
    q.check_sources().map_err(|e| e.to_string())?;
    doc_ops::diff(p, &q)
}

/// 光源 id を消す操作（それを選んでいた光束は、光源を選ばない形に戻す）。残る光源のつなぎが成り立たなければ誤り
pub fn remove_source_ops(p: &Project, id: &str) -> Result<Vec<DocOp>, String> {
    let mut q = p.clone();
    q.sources.retain(|s| s.id != id);
    for b in q
        .beams
        .iter_mut()
        .filter(|b| b.source.as_deref() == Some(id))
    {
        b.source = None;
    }
    q.check_sources().map_err(|e| e.to_string())?;
    doc_ops::diff(p, &q)
}

/// 写しの名前: 末尾の番号を進めた、`taken` でない名前（`beam1` → `beam2`、`probe` → `probe2`）
fn copy_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let base = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let from = name[base.len()..]
        .parse::<u32>()
        .map_or(2, |n| u64::from(n) + 1);
    (from..)
        .map(|k| format!("{base}{k}"))
        .find(|n| !taken(n))
        .unwrap_or_default()
}

/// 光束・光源 w の写しを後ろに足す操作と、足した物。合わせた印は写さない。1 つだけの光源を写すと、光源を書いていない
/// 光束がどちらを使うか決まらなくなるので、元の光源を書く。参照光は 1 つなので、写しは役割の無い光束にする。ほかの物・無い名前は None
pub fn copy_light_ops(p: &Project, w: &What) -> Option<Result<(Vec<DocOp>, Pick), String>> {
    let mut q = p.clone();
    let pick = match w {
        What::Beam(name) => {
            let i = p.beams.iter().position(|b| b.name == *name)?;
            let taken = |n: &str| p.beam(n).is_some() || p.states.iter().any(|s| s.name == n);
            let to = copy_name(name, taken);
            let mut b = p.beams[i].clone();
            b.name.clone_from(&to);
            b.role = b.role.filter(|r| *r != BeamRole::Reference);
            q.beams.insert(i + 1, b);
            Pick::Beam(to)
        }
        What::Source(id) => {
            let i = p.sources.iter().position(|s| s.id == *id)?;
            let to = copy_name(id, |n| p.sources.iter().any(|s| s.id == n));
            let mut s = p.sources[i].clone();
            s.id.clone_from(&to);
            if p.sources.len() == 1 {
                for b in q.beams.iter_mut().filter(|b| b.source.is_none()) {
                    b.source = Some(id.clone());
                }
            }
            q.sources.insert(i + 1, s);
            Pick::Source(to)
        }
        _ => return None,
    };
    Some(doc_ops::diff(p, &q).map(|ops| (ops, pick)))
}

/// 光束・光源 w を 1 つ前（-1）・後（1）と入れ替える操作（端・ほかの物は None）
pub fn move_light_ops(p: &Project, w: &What, dir: i32) -> Option<Result<Vec<DocOp>, String>> {
    let to = |i: usize, n: usize| {
        let j = i.checked_add_signed(dir as isize)?;
        (j < n).then_some(j)
    };
    let mut q = p.clone();
    match w {
        What::Beam(name) => {
            let i = p.beams.iter().position(|b| b.name == *name)?;
            q.beams.swap(i, to(i, p.beams.len())?);
        }
        What::Source(id) => {
            let i = p.sources.iter().position(|s| s.id == *id)?;
            q.sources.swap(i, to(i, p.sources.len())?);
        }
        _ => return None,
    }
    Some(doc_ops::diff(p, &q))
}

/// 名前の並びが old から new に変わった後の、名前 name の物の名前。残っていれば同じ名前、並びの数が同じで同じ場所に
/// 前に無かった名前があればその名前（名前だけを変えた）、どちらでもなければ None（消えた）
pub fn follow_name(old: &[String], new: &[String], name: &str) -> Option<String> {
    if new.iter().any(|n| n == name) {
        return Some(name.to_string());
    }
    let i = old.iter().position(|n| n == name)?;
    let to = new.get(i).filter(|_| old.len() == new.len())?;
    (!old.contains(to)).then(|| to.clone())
}

/// 文書 p を、選んでいる状態 state か光束 beam の経路で見た写し: 基本の `path` をその経路にし、状態の経路は外す。経路に
/// 沿った行の番号で当てる編集（図・面の表）は、画面の並びと同じこの写しから操作を作る（操作は経路によらない）。経路が
/// 基本と同じなら p のまま
pub fn on_path<'a>(p: &'a Project, state: Option<&str>, beam: Option<&str>) -> Cow<'a, Project> {
    let own = |n: &str| {
        let s = p.states.iter().find(|s| s.name == n)?;
        Some(
            s.system
                .get("path")?
                .as_str()
                .unwrap_or_default()
                .to_string(),
        )
    };
    let at_state = state.and_then(own);
    let at_beam = beam.and_then(|n| p.beam(n)?.path.clone());
    let base = p.path.as_deref().unwrap_or_default();
    match at_beam.or_else(|| at_state.clone()) {
        Some(x) if x != base || at_state.is_some_and(|s| s != x) => {
            let mut q = p.clone();
            q.path = (!x.is_empty()).then_some(x);
            for s in &mut q.states {
                s.system.remove("path");
            }
            Cow::Owned(q)
        }
        _ => Cow::Borrowed(p),
    }
}

/// 文書 p の仕上げの一覧（要素の面・玉の縁・機構部品に書いたものを集めて）。読めない値は誤り
pub fn finishes(p: &Project) -> Result<Vec<FinishSpec>, String> {
    lensbench_project::finish::list(p).map_err(|e| e.to_string())
}

/// 散乱のモデルの名前
pub fn scatter_label(m: ScatterModel) -> &'static str {
    match m {
        ScatterModel::Lambert => tr("Lambertian"),
        ScatterModel::Gauss => tr("Gaussian"),
        ScatterModel::Abg => "ABg",
    }
}

/// 仕上げの短い説明（散乱のモデル、無ければ反射率）
pub fn finish_note(f: &FinishSpec) -> String {
    match (&f.scatter, f.reflect) {
        (Some(s), _) => scatter_label(s.model).to_string(),
        (None, Some(r)) => format!("R {} %", lensbench_core::text::fmt_sig(100.0 * r, 3)),
        (None, None) => String::new(),
    }
}

/// 仕上げを v にする操作（前の仕上げは消し、一覧の項目を要素のブロック・機構部品に書く）と、書いた後の一覧
/// （書けない項目は捨てる）。同じなら操作は空
pub fn finish_ops(p: &Project, v: &[FinishSpec]) -> Result<(Vec<DocOp>, Vec<FinishSpec>), String> {
    let mut j = serde_json::to_value(p).map_err(|e| e.to_string())?;
    lensbench_project::finish_json::gather(&mut j);
    let list = v
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    lensbench_project::finish_json::spread(&mut j, list);
    let q: Project = serde_json::from_value(j).map_err(|e| e.to_string())?;
    let ops = doc_ops::diff(p, &q)?;
    Ok((ops, finishes(&q)?))
}

/// 仕上げを 1 つ付けられる空いた所: まず prefer、無ければ機構部品・要素の最初の面・玉の縁の順。BS など仕上げを
/// 書けない所は飛ばす
pub fn free_finish(p: &Project, prefer: Option<FinishAt>) -> Option<FinishAt> {
    let list = finishes(p).ok()?;
    let taken: Vec<FinishAt> = list.iter().filter_map(FinishAt::of).collect();
    let edge = match &prefer {
        Some(FinishAt::Face(id, _)) if lens_ids(p).contains(id) => Some(FinishAt::Edge(id.clone())),
        _ => None,
    };
    let mechs = p.mechanics.iter().map(|m| FinishAt::Mech(m.name.clone()));
    let faces = elem_ids(p).into_iter().map(|id| FinishAt::Face(id, 0));
    let edges = lens_ids(p).into_iter().map(FinishAt::Edge);
    (prefer.into_iter().chain(edge).chain(mechs))
        .chain(faces)
        .chain(edges)
        .find(|x| !taken.contains(x) && takes_finish(p, x))
}

/// 所 at に仕上げを書けるか（at はまだ空いている所）
fn takes_finish(p: &Project, at: &FinishAt) -> bool {
    let mut f = FinishSpec {
        scatter: Some(lensbench_core::scatter::Scatter::lambert(0.01)),
        ..Default::default()
    };
    at.put(&mut f);
    put_finish(p, None, Some(f)).is_ok()
}

/// 所 at の仕上げを to にする操作（at が None なら足す、to が None なら消す）。対象に別の仕上げがある・書けない所なら
/// 理由の誤り
pub fn put_finish(
    p: &Project,
    at: Option<&FinishAt>,
    to: Option<FinishSpec>,
) -> Result<Vec<DocOp>, String> {
    let mut list = finishes(p)?;
    list.retain(|f| at.is_none() || FinishAt::of(f).as_ref() != at);
    let want = to.as_ref().and_then(FinishAt::of);
    if let Some(w) = &want {
        if list.iter().any(|f| FinishAt::of(f).as_ref() == Some(w)) {
            return Err(trf("{} already has a finish", &[&w.label()]));
        }
    }
    list.extend(to);
    let (ops, back) = finish_ops(p, &list)?;
    match want {
        Some(w) if !back.iter().any(|f| FinishAt::of(f).as_ref() == Some(&w)) => {
            Err(trf("{} cannot have a finish", &[&w.label()]))
        }
        _ => Ok(ops),
    }
}
