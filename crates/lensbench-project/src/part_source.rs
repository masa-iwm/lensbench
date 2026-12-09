//! カタログの品の出どころ（鏡・BS の `source`）: 鏡の面と BS の中身を品から引く

use crate::blocks::{mirror_spec_surface, Ctx};
use crate::*;
use lensbench_core::surface::Surface;

impl Ctx<'_, '_> {
    /// カタログの鏡（[`Block::Mirror`] の `source`）の面: カタログの .zmx の鏡の面か、ユーザーカタログの品の鏡の面
    pub(crate) fn mirror_from(
        &mut self,
        src: &PartSource,
        surface: &SurfSpec,
    ) -> lensbench_core::Result<Surface> {
        if *surface != SurfSpec::default() {
            return Err(
                "a mirror with source takes its surface from the catalog (change it with surface_edits)"
                    .into(),
            );
        }
        match src {
            PartSource::Catalog(PartRef { vendor, part }) => {
                let f = self
                    .env
                    .catalog
                    .ok_or_else(|| format!("mirror {vendor} {part}: the catalog can't be read"))?;
                let txt = f(vendor, part).map_err(|e| match e.code() == e.kind() {
                    true => e.with_code(lensbench_core::error::code::LENS_NOT_FOUND),
                    false => e,
                })?;
                let raw = zmx::parse_text(&txt)?;
                let s = crate::catalog_system(&raw, &self.env.glass_dirs, None)
                    .map_err(|e| format!("{vendor} {part}: {e}"))?;
                let n = s.surfaces.len();
                let mut m = s.surfaces[1.min(n)..n.saturating_sub(1)]
                    .iter()
                    .find(|q| q.is_mirror() && !q.is_coord_break())
                    .cloned()
                    .ok_or_else(|| format!("{vendor} {part}: not a mirror"))?;
                m.t = 0.0;
                m.stop = false;
                Ok(m)
            }
            PartSource::User(UserRef { path, item }) => {
                let p = self.base.join(path);
                let cat = UserCatalog::load_shared(&p)?;
                let it = cat
                    .items
                    .get(item)
                    .ok_or_else(|| format!("{}: no item {item}", p.display()))?;
                match it.blocks() {
                    [Block::Mirror {
                        surface,
                        source: None,
                        ..
                    }] => mirror_spec_surface(surface),
                    _ => Err(format!("{}: item {item} is not a mirror", p.display()).into()),
                }
            }
        }
    }
}

/// BS の使い方の項目（`source` のあるブロックに書けるもの: angle・arm・ports・at）だけを残した中身
fn usage(spec: &SplitterSpec) -> SplitterSpec {
    let mut u: SplitterSpec =
        serde_json::from_value(serde_json::json!({})).expect("the default BS");
    u.angle = spec.angle;
    u.arm = spec.arm;
    u.ports = spec.ports.clone();
    u.at = spec.at;
    u
}

fn sourced(v: &[Block]) -> bool {
    v.iter().any(|b| match b {
        Block::Splitter { source, spec, .. } => {
            source.is_some()
                || [&spec.ports.b, &spec.ports.c, &spec.ports.d]
                    .into_iter()
                    .any(|l| sourced(l))
        }
        Block::Group { blocks, .. } => sourced(blocks),
        _ => false,
    })
}

/// カタログの BS（`source`）の中身を品から引いたプロジェクト（`source` のある BS が無ければ None）
pub(crate) fn resolve_splitters(p: &Project, env: &Env) -> lensbench_core::Result<Option<Project>> {
    if !sourced(&p.blocks) {
        return Ok(None);
    }
    let mut q = p.clone();
    fill(&mut q.blocks, env)?;
    Ok(Some(q))
}

fn fill(v: &mut [Block], env: &Env) -> lensbench_core::Result<()> {
    for b in v {
        match b {
            Block::Splitter {
                id, source, spec, ..
            } => {
                for l in [&mut spec.ports.b, &mut spec.ports.c, &mut spec.ports.d] {
                    fill(l, env)?;
                }
                let Some(src) = source.take() else { continue };
                if *spec != usage(spec) {
                    return Err(format!(
                        "BS {id}: a BS with source takes its form, size, glass, coatings and ratio from the catalog (write only angle, arm, ports and at)"
                    )
                    .into());
                }
                let mut body = splitter_item(&src, env).map_err(|e| format!("BS {id}: {e}"))?;
                body.angle = spec.angle;
                body.arm = spec.arm;
                body.ports = std::mem::take(&mut spec.ports);
                body.at = spec.at.take();
                *spec = body;
            }
            Block::Group { blocks, .. } => fill(blocks, env)?,
            _ => {}
        }
    }
    Ok(())
}

/// 品の BS の中身（口の先の並びの無いもの）
fn splitter_item(src: &PartSource, env: &Env) -> lensbench_core::Result<SplitterSpec> {
    match src {
        PartSource::User(UserRef { path, item }) => {
            let p = env.base.join(path);
            let cat = UserCatalog::load_shared(&p)?;
            let it = cat
                .items
                .get(item)
                .ok_or_else(|| format!("{}: no item {item}", p.display()))?;
            match it.blocks() {
                [Block::Splitter {
                    spec, source: None, ..
                }] if spec.ports.is_empty() => Ok(spec.clone()),
                _ => Err(format!("{}: item {item} is not a BS", p.display()).into()),
            }
        }
        PartSource::Catalog(PartRef { vendor, part }) => Err(format!(
            "{vendor} {part}: a BS is read from a catalog file (write source.user with the file)"
        )
        .into()),
    }
}
