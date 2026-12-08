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
        let Block::Import {
            id,
            source:
                ImportSource::User(UserRef {
                    path: catalog,
                    item,
                }),
            place,
            groups,
            ..
        } = b
        else {
            unreachable!()
        };
        if !groups.is_empty() {
            return Err(format!("{item}: groups are only for an imported .zmx").into());
        }
        let path = self.base.join(catalog);
        let key = Loading {
            file: lensbench_core::vfs::canonicalize(&path).unwrap_or_else(|_| path.clone()),
            item: Some(item.clone()),
        };
        self.not_loading(&key)?;
        let cat = UserCatalog::load_shared(&path)?;
        let it = cat
            .items
            .get(item)
            .ok_or_else(|| format!("{}: no item {item}", path.display()))?;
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
        Ok((
            Block::Group {
                id: id.clone(),
                name: item.clone(),
                role: None,
                shift: 0.0,
                blocks: it.blocks().to_vec(),
                place: place.clone(),
                // 項目のブロックの面の上書き・操作は当てない（User のブロックのものは User のブロックで当てる）
                faces: FaceMods::default(),
            },
            dir,
            key,
            it.frame().map(|f| (f.spec.clone(), f.reversed)),
        ))
    }
}
