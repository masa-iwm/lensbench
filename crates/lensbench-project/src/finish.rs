//! プロジェクトの面の仕上げ: 散乱と、光を通さない物の反射率。面の行（`scatter`・`reflectance`）・面の上書き
//! （`surface_edits` の `set`）・絞りのブロック・玉の縁（`edge`）・機構部品の項目に書き、展開で系の面の番号の仕上げ
//! （[`lensbench_core::scatter::Finish`]、[`System::finishes`]）に直す。
//! 非順次の追跡（lensbench-nsc）だけが使い、順次の追跡・解析には効かない。

use crate::edit_ops::BlockFace;
use crate::{block_id, Block, LensSource, Project, SurfOrigin, SurfSpec};
use lensbench_core::scatter::{Finish, Scatter};
use lensbench_core::{invalid, Result, System};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 玉の縁の仕上げ（[`Block::Lens`] の `edge`）
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Finishing {
    /// 縁の反射率（0〜1、残りは吸収）。書くと縁は光を通さない（塗った縁）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reflectance: Option<f64>,
    /// 散乱（透明な縁では反射と透過の光、塗った縁では反射した光）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scatter: Option<Scatter>,
}

/// 面の仕上げ 1 つ（展開の中の形）。対象は `face`（ブロックの面）・`edge`（その面を持つ玉の縁）・`mech`（機構部品の名前）のどれか 1 つ
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FinishSpec {
    /// ブロックの面（光学面。空気中の絞り・遮光板のブロックなら開口の外の板）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<BlockFace>,
    /// このブロックの面を持つ玉の縁（縁の輪と円柱）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<BlockFace>,
    /// 機構部品の名前（壁）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mech: Option<String>,
    /// 光を通さない面の反射率（0〜1、残りは吸収）。機構部品・絞りの板は省略で 0（黒）。玉の縁に書くと縁は光を
    /// 通さない（塗った縁）。光学面には書けない（反射は膜込みの Fresnel）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reflect: Option<f64>,
    /// 散乱（光学面・透明な縁では反射と透過の光、光を通さない面では反射した光）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scatter: Option<Scatter>,
}

impl FinishSpec {
    /// 系の面の番号を入れる前の仕上げ（対象はまだ空）
    fn props(&self) -> Finish {
        Finish {
            reflect: self.reflect,
            scatter: self.scatter.clone(),
            ..Default::default()
        }
    }

    /// 値の確かめ（対象がちょうど 1 つ、ブロックがプロジェクトにある、値の範囲）
    pub fn check(&self, blocks: &[Block]) -> Result<()> {
        let n = usize::from(self.face.is_some())
            + usize::from(self.edge.is_some())
            + usize::from(self.mech.is_some());
        if n != 1 {
            invalid!("finish: give one of face, edge and mech ({n} given)");
        }
        for f in [&self.face, &self.edge].into_iter().flatten() {
            if f.coordbrk {
                invalid!("finish: block {} is a coordinate break", f.block);
            }
            if !has_block(blocks, &f.block) {
                invalid!("finish: no block {}", f.block);
            }
        }
        let mut p = self.props();
        p.mech = Some(String::new());
        if self.mech.is_none() && self.reflect.is_none() && self.scatter.is_none() {
            invalid!("finish: give reflect or scatter");
        }
        p.check()
    }
}

/// ブロックの面（往路の 1 回目）
fn at(block: &str, surface: usize) -> BlockFace {
    BlockFace {
        block: block.into(),
        surface,
        coordbrk: false,
        back: false,
        pass: 0,
    }
}

/// ブロックの面の仕上げ
fn face(block: &str, surface: usize, reflect: Option<f64>, scatter: Option<Scatter>) -> FinishSpec {
    FinishSpec {
        face: Some(at(block, surface)),
        reflect,
        scatter,
        ..Default::default()
    }
}

/// 面を直接書いたブロックの面の番号（座標ブレークを除いて 0 から、裏返した玉は光の進む順）と、その面
pub(crate) fn inline_faces(surfaces: &[SurfSpec], reversed: bool) -> Vec<(usize, &SurfSpec)> {
    let v: Vec<&SurfSpec> = surfaces
        .iter()
        .filter(|q| q.coordinate_break.is_none())
        .collect();
    let n = v.len();
    v.into_iter()
        .enumerate()
        .map(|(i, q)| (if reversed { n - 1 - i } else { i }, q))
        .collect()
}

/// プロジェクトの仕上げを集める（ブロックの面・玉の縁。機構部品は置いて名前が決まってから [`mech`]）
pub(crate) fn specs(p: &Project) -> Result<Vec<FinishSpec>> {
    let mut out = Vec::new();
    collect(&p.blocks, &mut out)?;
    for f in &out {
        f.check(&p.blocks)?;
    }
    for m in &p.mechanics {
        if let Some(f) = mech("", m) {
            f.check(&p.blocks)?;
        }
    }
    Ok(out)
}

/// プロジェクトに書いてある仕上げの一覧（要素の面・玉の縁、機構部品の順）。対象や値の確かめはしない。
/// 名前の無い機構部品は mech1, mech2, …（[`crate::finish_json`] と同じ）
pub fn list(p: &Project) -> Result<Vec<FinishSpec>> {
    let mut out = Vec::new();
    collect(&p.blocks, &mut out)?;
    for (k, m) in p.mechanics.iter().enumerate() {
        if m.name.is_empty() {
            out.extend(mech(&format!("mech{}", k + 1), m));
        } else {
            out.extend(mech(&m.name, m));
        }
    }
    Ok(out)
}

/// 機構部品 m（置いた名前 name）の仕上げ
pub(crate) fn mech(name: &str, m: &crate::MechPlacement) -> Option<FinishSpec> {
    (m.scatter.is_some() || m.reflectance.is_some()).then(|| FinishSpec {
        mech: Some(name.into()),
        reflect: m.reflectance,
        scatter: m.scatter.clone(),
        ..Default::default()
    })
}

fn collect(blocks: &[Block], out: &mut Vec<FinishSpec>) -> Result<()> {
    for b in blocks {
        match b {
            Block::Group { blocks, .. } => collect(blocks, out)?,
            Block::Splitter { spec, .. } => {
                for k in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    collect(k, out)?;
                }
            }
            _ => {}
        }
        let id = block_id(b);
        let n0 = out.len();
        let inline = |surfaces: &[SurfSpec], rev: bool, out: &mut Vec<FinishSpec>| {
            for (i, q) in inline_faces(surfaces, rev) {
                if q.scatter.is_some() || q.reflectance.is_some() {
                    out.push(face(id, i, q.reflectance, q.scatter.clone()));
                }
            }
        };
        match b {
            Block::Lens {
                source,
                reversed,
                edge,
                ..
            } => {
                if let LensSource::Surfaces { surfaces } = source {
                    inline(surfaces, *reversed, out);
                }
                if let Some(e) =
                    (edge.as_ref()).filter(|e| e.reflectance.is_some() || e.scatter.is_some())
                {
                    out.push(FinishSpec {
                        edge: Some(at(id, 0)),
                        reflect: e.reflectance,
                        scatter: e.scatter.clone(),
                        ..Default::default()
                    });
                }
            }
            Block::Surfaces { surfaces, .. } => inline(surfaces, false, out),
            Block::Mirror { surface, .. } => inline(std::slice::from_ref(surface), false, out),
            Block::Stop {
                scatter,
                reflectance,
                ..
            } if scatter.is_some() || reflectance.is_some() => {
                out.push(face(id, 0, *reflectance, scatter.clone()));
            }
            _ => {}
        }
        if let Some(m) = b.faces() {
            for e in m.surface_edits.iter().filter(|e| !e.coordbrk) {
                let (r, sc) = crate::surface_edit::finish_of(&e.set)?;
                if r.is_some() || sc.is_some() {
                    out.push(face(id, e.surface, r, sc));
                }
            }
        }
        if out.len() > n0 && id.is_empty() {
            invalid!("a block with scatter or reflectance needs an id");
        }
    }
    Ok(())
}

/// id のブロックが木（群・BS の腕の中も）にあるか
fn has_block(blocks: &[Block], id: &str) -> bool {
    blocks.iter().any(|b| {
        block_id(b) == id
            || match b {
                Block::Group { blocks, .. } => has_block(blocks, id),
                Block::Splitter { spec, .. } => [&spec.ports.b, &spec.ports.c, &spec.ports.d]
                    .iter()
                    .any(|k| has_block(k, id)),
                _ => false,
            }
    })
}

/// 展開した系 s（面の出どころ map）の仕上げ: ブロックの面を系の面の番号に直す。往復・繰り返しで同じ面を何度
/// 通っても、物になるどの回の面にも付ける。この展開に無いブロック・機構部品の仕上げは除く（BS のほかの経路など）
pub(crate) fn resolve(s: &System, specs: &[FinishSpec], map: &[SurfOrigin]) -> Result<Vec<Finish>> {
    let mut out = Vec::new();
    for f in specs {
        if let Some(m) = &f.mech {
            if s.mechanics.iter().any(|p| &p.name == m) {
                let mut x = f.props();
                x.mech = Some(m.clone());
                out.push(x);
            }
            continue;
        }
        let (b, edge) = match (&f.face, &f.edge) {
            (Some(b), _) => (b, false),
            (None, Some(b)) => (b, true),
            _ => continue,
        };
        for j in passes(s, b, map)? {
            let mut x = f.props();
            if edge {
                x.edge = Some(j);
            } else {
                x.surface = Some(j);
            }
            out.push(x);
        }
    }
    Ok(out)
}

/// ブロックの面 b を通る回（往路・復路）の系の面
fn passes(s: &System, b: &BlockFace, map: &[SurfOrigin]) -> Result<Vec<usize>> {
    let mut out = Vec::new();
    for back in [false, true] {
        let n = crate::block_runs(map, &b.block, Some(back)).len();
        for pass in 0..n {
            let q = BlockFace {
                back,
                pass,
                ..b.clone()
            };
            if let Some(j) = crate::faces::block_face_of(s, &q, map)? {
                if !out.contains(&j) {
                    out.push(j);
                }
            }
        }
    }
    // 非順次の場面の物にならない回には付けない: 復路で絞りを通る位置の面は、絞りでも開口でもない空気中の面で、
    // 絞りの板は往路の面の物。どの回も物にならなければそのまま残す（非順次の側が誤りで知らせる）
    if out.iter().any(|&j| crate::scene::is_object(s, j)) {
        out.retain(|&j| crate::scene::is_object(s, j));
    }
    Ok(out)
}
