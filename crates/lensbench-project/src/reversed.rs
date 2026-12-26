//! ブロックの並びを、同じ場所で前後に裏返す（カタログの品の取り込みの `reversed` と、文書の群の反転）

use crate::{spec_reversible, Block, ImportSource, LensSource, SurfSpec};
use lensbench_core::elements::{reverse, Element, Kind};
use lensbench_core::surface::{After, SurfType};

mod group;
mod names;
pub(crate) use group::reverse_group;
pub use group::{group_refusal, group_sizes, reverse_group_op, reversed_names, BlockSize, Sizes};
pub use names::{Change, ReversedNames};

/// ブロックの並び v を裏返した並び（y 軸のまわりに 180° 回した向き。玉のブロックの `reversed` と同じ）。最初の要素から最後の
/// 要素までの順を逆にし、玉・品の `reversed` を反対にする。両端の空気はその場に残す（要素の並びの前後の間隔を変えない）。
/// 玉・空気・カタログの品だけ。ほかのブロックがあれば、理由の誤り
pub fn reversed_blocks(v: &[Block]) -> Result<Vec<Block>, String> {
    let air = |b: &Block| matches!(b, Block::Air { .. });
    let (Some(a), Some(z)) = (
        v.iter().position(|b| !air(b)),
        v.iter().rposition(|b| !air(b)),
    ) else {
        return Err("it has no lens".into());
    };
    let mut out = v[..a].to_vec();
    for b in v[a..=z].iter().rev() {
        out.push(turned(b)?);
    }
    out.extend_from_slice(&v[z + 1..]);
    Ok(out)
}

/// その場で裏返したブロック
fn turned(b: &Block) -> Result<Block, String> {
    let mut b = b.clone();
    if b.place().is_some_and(crate::Place::moved) {
        return Err(format!(
            "it has a decentered or tilted {} block",
            b.type_name()
        ));
    }
    match &mut b {
        Block::Air { .. } => {}
        Block::Lens { at: Some(_), .. } => {
            return Err("it has a lens placed in global coordinates (at)".into())
        }
        Block::Lens {
            source, reversed, ..
        } => {
            if let LensSource::Surfaces { surfaces } = source {
                if !surfaces.iter().all(spec_reversible) {
                    return Err("it has a surface that can't be reversed".into());
                }
            }
            *reversed = !*reversed;
        }
        Block::Import {
            source: ImportSource::User(_) | ImportSource::Catalog(_),
            reversed,
            ..
        } => *reversed = !*reversed,
        b => {
            return Err(format!(
                "it has a {} block (only lenses, plates and air can be reversed)",
                b.type_name()
            ))
        }
    }
    Ok(b)
}

/// 面の並びのブロックの面（どれも空気中）を裏返した並び。後ろに空気の厚さを持つ並びは誤り
fn reversed_surfaces(id: &str, v: &[SurfSpec]) -> Result<Vec<SurfSpec>, String> {
    if v.last().is_some_and(|q| q.t != 0.0) {
        return Err(format!("{id} has a thickness after its last surface"));
    }
    (0..v.len())
        .rev()
        .map(|j| {
            let mut q = reversed_surface(id, &v[j])?;
            q.t = if j > 0 { v[j - 1].t } else { 0.0 };
            Ok(q)
        })
        .collect()
}

/// 空気中の面 1 枚を裏返す（厚さは 0）
fn reversed_surface(id: &str, q: &SurfSpec) -> Result<SurfSpec, String> {
    let no = || format!("{id} has a surface that can't be reversed");
    let s = crate::expand::surf(q).map_err(|e| e.to_string())?;
    if s.typ() == SurfType::Paraxial && s.before.is_none() && s.after == After::None {
        // 空気中の理想レンズは、どちらの向きも同じ
        let mut q = q.clone();
        if let Some(a) = &mut q.aperture {
            group::mirror_aperture(a)?;
        }
        return Ok(q);
    }
    if !spec_reversible(q) || q.medium.is_some() {
        return Err(no());
    }
    let e = Element {
        kind: Kind::Lens,
        from: 0,
        surfaces: vec![s],
        n: vec![Vec::new()],
        um: Vec::new(),
        t: 0.0,
        reversed: false,
    };
    let r = reverse(&e).map_err(|e| e.to_string())?;
    let mut out = crate::surface_spec(&r.surfaces[0], true).map_err(|e| e.to_string())?;
    if q.radius.is_some() {
        let c = out.curv()?;
        out.set_curv(c, crate::CurvWord::Radius);
    }
    Ok(out)
}
