//! ブロックの並びを、同じ場所で前後に裏返す（カタログの品の取り込みの `reversed`）

use crate::{spec_reversible, Block, ImportSource, LensSource};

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
        Block::Lens { at: Some(_), .. } => return Err("it has a lens placed with at".into()),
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
