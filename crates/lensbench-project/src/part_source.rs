//! カタログの品の出どころ（鏡・BS・プリズムの `source`）: 鏡の面と BS・プリズムの中身を品から引く

use crate::blocks::Ctx;
use crate::mirror_block::mirror_spec_surface;
use crate::*;
use lensbench_core::surface::Surface;

impl Ctx<'_, '_> {
    /// カタログの鏡（[`Block::Mirror`] の `source`）の面と軸外の距離: カタログの .zmx の鏡の面（軸上）か、ユーザーカタログの
    /// 品の鏡のブロックの面と `off_axis`
    pub(crate) fn mirror_from(
        &mut self,
        src: &PartSource,
        surface: &SurfSpec,
    ) -> lensbench_core::Result<(Surface, [f64; 2])> {
        if *surface != SurfSpec::default() {
            return Err(
                "a mirror with source takes its surface from the catalog (change it with surface_edits)"
                    .into(),
            );
        }
        if let Some((f, item, b)) = item_block(&self.base, self.env, src)? {
            placed_item(&self.base, self.env, src, &mut self.placed_items)?;
            return match b {
                Block::Mirror {
                    surface,
                    off_axis,
                    source: None,
                    ..
                } => Ok((mirror_spec_surface(&surface)?, off_axis)),
                _ => Err(format!("{}: item {item} is not a mirror", f.display()).into()),
            };
        }
        // メーカーのカタログの鏡: .zmx の最初の鏡の面
        let PartSource::Catalog(PartRef { vendor, part }) = src else {
            unreachable!("a user item is always read")
        };
        let f = self
            .env
            .catalog
            .ok_or_else(|| format!("mirror {vendor} {part}: the catalog can't be read"))?;
        let txt = f
            .zmx(vendor, part)
            .map_err(|e| match e.code() == e.kind() {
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
        Ok((m, [0.0; 2]))
    }
}

/// 品が lensbench 形式のカタログにあれば、そのファイル・品の名前・品。`user` はフォルダ base からのファイル、
/// `catalog` は登録されたカタログ（無ければ None: メーカーのカタログの .zmx）
pub(crate) fn user_item(
    base: &Path,
    env: &Env,
    src: &PartSource,
) -> lensbench_core::Result<Option<(PathBuf, String, UserItem)>> {
    let (f, item) = match src {
        PartSource::User(UserRef { path, item }) => (base.join(path), item),
        PartSource::Catalog(PartRef { vendor, part }) => {
            match env.catalog.and_then(|c| c.item_file(vendor, part)) {
                Some(f) => (f, part),
                None => return Ok(None),
            }
        }
    };
    let cat = UserCatalog::load_shared(&f)?;
    // 型番は大文字・小文字を区別しない（登録されたカタログの引き方と同じ）
    let (name, it) = cat
        .items
        .get_key_value(item)
        .or_else(|| {
            let k = item.trim().to_uppercase();
            cat.items.iter().find(|(n, _)| n.trim().to_uppercase() == k)
        })
        .ok_or_else(|| format!("{}: no item {item}", f.display()))?;
    Ok(Some((f.clone(), name.clone(), it.clone())))
}

/// 置いた品の、展開の注意に要るもの: 品のカタログの膜ファイル（[`UserCatalog::coating_file`]）と品の面が使う膜の名前、
/// 見積りの寸法
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PlacedItem {
    /// 品（メーカー・型番か、ファイルと品の名前）
    pub label: String,
    /// 膜ファイル（カタログのフォルダから引いたパス）
    pub file: PathBuf,
    /// 品の面が使う膜の名前（膜なし・理想膜 `I.xx` を除く。カタログに膜ファイルが無ければ空）
    pub names: Vec<String>,
    /// 膜のモデルの無い、品の膜（[`crate::catalog::RawItem::unmodeled_coating`]）
    pub unmodeled: String,
    /// 出どころが見積り（`<名前>_source` が `assumed`）の仕様の名前と値（[`crate::catalog_spec::assumed_specs`]）
    pub assumed: Vec<(String, serde_json::Value)>,
}

/// 品 src のカタログに膜ファイルがあり、品が膜の名前を使っていれば、その膜（coats に足す。同じ品は 1 つ）。
/// 膜のモデルの無い品の膜（`unmodeled_coating`）と、見積りの寸法も
pub(crate) fn placed_item(
    base: &Path,
    env: &Env,
    src: &PartSource,
    coats: &mut Vec<PlacedItem>,
) -> lensbench_core::Result<()> {
    let Some((f, name, it)) = user_item(base, env, src)? else {
        return Ok(());
    };
    let cat = UserCatalog::load_shared(&f)?;
    let mut names = Vec::new();
    if !cat.coating_file.is_empty() {
        for b in it.blocks() {
            coat_names(b, &mut names);
        }
    }
    let unmodeled = it.unmodeled_coating.trim().to_string();
    let assumed: Vec<(String, serde_json::Value)> = crate::catalog_spec::assumed_specs(&it.specs)
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect();
    if names.is_empty() && unmodeled.is_empty() && assumed.is_empty() {
        return Ok(());
    }
    let (vendor, part) = src.name();
    let label = match src {
        PartSource::Catalog(_) => format!("{vendor} {part}"),
        PartSource::User(_) => format!("{} {name}", f.display()),
    };
    let file = match cat.coating_file.as_str() {
        "" => PathBuf::new(),
        c => f.parent().unwrap_or(Path::new("")).join(c),
    };
    let c = PlacedItem {
        label,
        file,
        names,
        unmodeled,
        assumed,
    };
    if !coats.contains(&c) {
        coats.push(c);
    }
    Ok(())
}

/// ブロック b の面が使う膜の名前（プリズム・BS の `coat`・`ar`・`faces`、鏡の面・面を直接書いた玉の面の `coating`、群の中も）を
/// out に足す
fn coat_names(b: &Block, out: &mut Vec<String>) {
    let mut add = |c: &str| {
        let c = c.trim();
        if !c.is_empty() && !c.starts_with("I.") && !out.iter().any(|o| o == c) {
            out.push(c.to_string());
        }
    };
    match b {
        Block::Prism { spec, .. } => {
            for c in [&spec.coat, &spec.ar]
                .into_iter()
                .chain(spec.faces.values())
            {
                add(c);
            }
        }
        Block::Splitter { spec, .. } => {
            for c in (spec.coat.iter())
                .chain([&spec.ar])
                .chain(spec.faces.values())
            {
                add(c);
            }
        }
        Block::Mirror { surface, .. } => add(&surface.coating),
        Block::Lens {
            source: LensSource::Surfaces { surfaces },
            ..
        } => {
            for q in surfaces {
                add(&q.coating);
            }
        }
        Block::Group { blocks, .. } => {
            for b in blocks {
                coat_names(b, out);
            }
        }
        _ => {}
    }
}

/// [`user_item`] の品のブロック（ブロック 1 つの品だけ。ほかは誤り）
pub(crate) fn item_block(
    base: &Path,
    env: &Env,
    src: &PartSource,
) -> lensbench_core::Result<Option<(PathBuf, String, Block)>> {
    let Some((f, name, it)) = user_item(base, env, src)? else {
        return Ok(None);
    };
    match it.blocks() {
        [b] => Ok(Some((f, name, b.clone()))),
        _ => Err(format!("{}: item {name} is not a single block", f.display()).into()),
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
        Block::Prism { source, .. } => source.is_some(),
        Block::Group { blocks, .. } => sourced(blocks),
        _ => false,
    })
}

/// カタログの BS・プリズム（`source`）の中身を品から引いたプロジェクト（`source` のある BS・プリズムが無ければ None）
/// と、品の膜（[`PlacedItem`]）
pub(crate) fn resolve_parts(
    p: &Project,
    env: &Env,
) -> lensbench_core::Result<(Option<Project>, Vec<PlacedItem>)> {
    if !sourced(&p.blocks) {
        return Ok((None, Vec::new()));
    }
    let mut q = p.clone();
    // 品のガラスのカタログは、取り込み（import）と同じにプロジェクトのものに足す
    let mut cats = std::mem::take(&mut q.glass_catalogs);
    let mut coats = Vec::new();
    fill(&mut q.blocks, env, &mut cats, &mut coats)?;
    q.glass_catalogs = cats;
    Ok((Some(q), coats))
}

/// 品（src）のガラスのカタログを cats に足す（同じ名前は 1 つ）
fn item_cats(src: &PartSource, env: &Env, cats: &mut Vec<String>) -> lensbench_core::Result<()> {
    if let Some((_, _, it)) = user_item(&env.base, env, src)? {
        for c in it.glass_catalogs {
            if !cats.contains(&c) {
                cats.push(c);
            }
        }
    }
    Ok(())
}

fn fill(
    v: &mut [Block],
    env: &Env,
    cats: &mut Vec<String>,
    coats: &mut Vec<PlacedItem>,
) -> lensbench_core::Result<()> {
    for b in v {
        match b {
            Block::Splitter {
                id, source, spec, ..
            } => {
                for l in [&mut spec.ports.b, &mut spec.ports.c, &mut spec.ports.d] {
                    fill(l, env, cats, coats)?;
                }
                let Some(src) = source.take() else { continue };
                if *spec != usage(spec) {
                    return Err(format!(
                        "BS {id}: a BS with source takes its form, size, glass, coatings and ratio from the catalog (write only angle, arm, ports and at)"
                    )
                    .into());
                }
                let mut body = splitter_item(&src, env).map_err(|e| format!("BS {id}: {e}"))?;
                item_cats(&src, env, cats)?;
                placed_item(&env.base, env, &src, coats)?;
                body.angle = crate::splitter::usage_angle(body.form, body.angle, spec.angle);
                body.arm = spec.arm;
                body.ports = std::mem::take(&mut spec.ports);
                body.at = spec.at.take();
                *spec = body;
            }
            Block::Prism {
                id, source, spec, ..
            } => {
                let Some(src) = source.take() else { continue };
                let use_ = prism_usage(spec);
                if *spec != use_ {
                    let name = if id.is_empty() { "prism" } else { id };
                    return Err(format!(
                        "prism {name}: a prism with source takes its kind, size, glass and coatings from the catalog (write only mode, roll, rotate, offset, order and clip)"
                    )
                    .into());
                }
                let mut body = prism_item(&src, env).map_err(|e| {
                    let name = if id.is_empty() { "prism" } else { id };
                    format!("prism {name}: {e}")
                })?;
                item_cats(&src, env, cats)?;
                placed_item(&env.base, env, &src, coats)?;
                // 使い方を書かなければ品の使い方（斜面から入る品は retro など）
                body.mode = use_.mode.or(body.mode);
                body.roll = use_.roll;
                body.rotate = use_.rotate;
                body.offset = use_.offset;
                body.order = use_.order;
                body.clip = use_.clip;
                *spec = body;
            }
            Block::Group { blocks, .. } => fill(blocks, env, cats, coats)?,
            _ => {}
        }
    }
    Ok(())
}

/// 品の BS の中身（口の先の並びの無いもの）
fn splitter_item(src: &PartSource, env: &Env) -> lensbench_core::Result<SplitterSpec> {
    match item_block(&env.base, env, src)? {
        Some((
            _,
            _,
            Block::Splitter {
                spec, source: None, ..
            },
        )) if spec.ports.is_empty() => Ok(spec),
        Some((f, item, _)) => Err(format!("{}: item {item} is not a BS", f.display()).into()),
        None => {
            let (vendor, part) = src.name();
            Err(format!("{vendor} {part}: no such BS in the catalogs").into())
        }
    }
}

/// プリズムの使い方の項目（`source` のあるブロックに書けるもの: mode・roll・rotate・offset・order・clip）だけを残した中身
fn prism_usage(spec: &crate::prism::PrismSpec) -> crate::prism::PrismSpec {
    let mut u: crate::prism::PrismSpec =
        serde_json::from_value(serde_json::json!({})).expect("the default prism");
    u.mode = spec.mode;
    u.roll = spec.roll;
    u.rotate = spec.rotate;
    u.offset = spec.offset;
    u.order = spec.order.clone();
    u.clip = spec.clip;
    u
}

/// 品のプリズムの形（使い方は品に書いたまま。ブロックの使い方で上書きする）
fn prism_item(src: &PartSource, env: &Env) -> lensbench_core::Result<crate::prism::PrismSpec> {
    match item_block(&env.base, env, src)? {
        Some((
            _,
            _,
            Block::Prism {
                spec, source: None, ..
            },
        )) => Ok(spec),
        Some((f, item, _)) => Err(format!("{}: item {item} is not a prism", f.display()).into()),
        None => {
            let (vendor, part) = src.name();
            Err(format!("{vendor} {part}: no such prism in the catalogs").into())
        }
    }
}
