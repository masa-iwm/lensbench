//! カタログの鏡（[`Block::Mirror`] の `source`）: 面を品から引く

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
