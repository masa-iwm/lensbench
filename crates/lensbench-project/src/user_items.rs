//! ユーザーカタログの項目の取り込み（[`ImportSource::User`]）: 項目を群にして展開する

use super::*;

impl<'a, 'b> Ctx<'a, 'b> {
    /// ユーザーカタログの項目を群にする（と、その中の相対パスの基準）。項目のガラスカタログを足す
    pub(crate) fn user_group(
        &mut self,
        b: &Block,
    ) -> lensbench_core::Result<(Block, PathBuf, Loading)> {
        self.user_group_frame(b).map(|(g, d, k, _)| (g, d, k))
    }

    /// [`Self::user_group`] と、品の枠
    #[allow(clippy::type_complexity)]
    pub(crate) fn user_group_frame(
        &mut self,
        b: &Block,
    ) -> lensbench_core::Result<(Block, PathBuf, Loading, ItemFrame)> {
        let (
            Block::Import {
                id,
                place,
                groups,
                set,
                reversed,
                ..
            },
            Some(src),
        ) = (b, b.item_source())
        else {
            unreachable!()
        };
        let label = src.name().1.to_string();
        if !groups.is_empty() {
            return Err(format!("{label}: groups are only for an imported .zmx").into());
        }
        // 登録されたカタログの品はメーカーと型番でファイルを引く（無い品は誤り）
        crate::part_source::placed_item(&self.base, self.env, &src, &mut self.placed_items)?;
        let (path, item, it) = crate::part_source::user_item(&self.base, self.env, &src)?
            .ok_or_else(|| {
                let (v, p) = src.name();
                lensbench_core::Error::Invalid(format!(
                    "import {v} {p}: no such item in the catalogs. Pass lens catalog folders with --lens-catalog (CLI) or lens_catalogs (serve, Python)"
                ))
                .with_code(lensbench_core::error::code::LENS_NOT_FOUND)
            })?;
        let item = &item;
        if it.camera().is_some() || it.light().is_some() || it.stage().is_some() {
            let (v, p) = src.name();
            return Err(format!(
                "import {v} {p}: a camera, light source or stage is not placed as a block"
            )
            .into());
        }
        let key = Loading {
            file: lensbench_core::vfs::canonicalize(&path).unwrap_or_else(|_| path.clone()),
            item: Some(item.clone()),
        };
        self.not_loading(&key)?;
        let cat = UserCatalog::load_shared(&path)?;
        let dirs = glass::catalog_dirs(&self.env.glass_dirs);
        let (g, missing) = glass::load_catalogs_shared(&it.glass_catalogs, &dirs);
        if !missing.is_empty() {
            return Err(lensbench_core::Error::Invalid(format!(
                "{item}: glass catalog not found: {}. Pass catalog folders with --glass-dir (CLI), glass_dirs (serve, Python) or LENSBENCH_GLASSCAT",
                missing.join(", ")
            ))
            .with_code(lensbench_core::error::code::GLASS_NOT_FOUND));
        }
        self.add_glasses(&g);
        // カタログの膜（フィルタの透過特性）。同じ名前で中身の違う膜は誤り
        for (k, spec) in &cat.coatings {
            let t = spec
                .table()
                .map_err(|e| format!("{}: coating {k}: {e}", path.display()))?;
            match self.coats.get(k) {
                Some(old) if *old != t => {
                    return Err(format!(
                        "{}: coating {k} differs from another catalog",
                        path.display()
                    )
                    .into())
                }
                Some(_) => {}
                None => {
                    self.coats.insert(k.clone(), t);
                }
            }
        }
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        // 取り込みの `set`（状態の `set` の道 `T/L2` も）は品の中のブロックに当てる
        // 品の中のブロックの面の上書き・操作・絞りは展開が当てないので、変えられない
        for (b, fields) in set {
            if let Some(k) = ["surface_edits", "surface_ops", "stop"]
                .into_iter()
                .find(|k| fields.contains_key(*k))
            {
                return Err(format!(
                    "import {label}: set: {k} of block {b} in a catalog item can't be changed"
                )
                .into());
            }
        }
        let mut blocks = it.blocks().to_vec();
        crate::state_picks::set_blocks(&mut blocks, set)
            .map_err(|e| e.map_message(|e| format!("import {label}: set: {e}")))?;
        if *reversed {
            blocks = crate::reversed_blocks(&blocks)
                .map_err(|e| format!("import {label}: the item can't be reversed: {e}"))?;
        }
        Ok((
            Block::Group {
                id: id.clone(),
                name: item.clone(),
                role: None,
                shift: 0.0,
                blocks,
                place: place.clone(),
                // 項目のブロックの面の上書き・操作は当てない（User のブロックのものは User のブロックで当てる）
                faces: FaceMods::default(),
            },
            dir,
            key,
            it.frame()
                .map(|f| (f.spec.clone(), f.reversed != *reversed)),
        ))
    }
}
