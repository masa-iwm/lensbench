//! 機構部品の寸法を置き方から引く（その場の寸法か、カタログの品）

use crate::{Env, MechPlacement, MechSpec};
use std::path::PathBuf;

/// 機構部品の寸法と出どころ（[`mech_spec`]）
pub(crate) struct MechFound {
    pub spec: MechSpec,
    /// カタログの品の名前（その場の寸法なら空）
    pub item: String,
    /// 取ってキャッシュにある品の STEP（無ければ空）
    pub step: String,
    /// 品のカタログのファイル（その場の寸法・メーカーの .zmx なら None）
    pub file: Option<PathBuf>,
    /// 品のねじの系列（[`crate::spacer::thread_of`]、無ければ仕様の `thread`）
    pub thread: Option<String>,
}

/// k 番目（0 始まり）の機構部品の名前: 書いた名前 name、無ければ品の名前 item、それも無ければ mech1, mech2, …。`after`・部品表・
/// 仕上げはこの名前で指す
pub(crate) fn called(name: &str, item: &str, k: usize) -> String {
    match (name, item) {
        ("", "") => format!("mech{}", k + 1),
        ("", n) | (n, _) => n.to_string(),
    }
}

/// [`called`] を、機構部品の JSON から
pub(crate) fn called_json(m: &serde_json::Value, k: usize) -> String {
    let text = |p: &str| m.pointer(p).and_then(|x| x.as_str());
    let item = text("/source/user/item").or_else(|| text("/source/catalog/part"));
    called(
        text("/name").unwrap_or_default(),
        item.unwrap_or_default(),
        k,
    )
}

impl MechPlacement {
    /// k 番目（0 始まり）に置いたときの名前（書いていなければ品の名前か mech1, mech2, …）
    pub fn called(&self, k: usize) -> String {
        let item = self.source.as_ref().map_or("", |s| s.name().1);
        called(&self.name, item, k)
    }
}

/// 置き方 m の部品の寸法（その場の寸法か、カタログの品）
pub(crate) fn mech_spec(
    m: &MechPlacement,
    env: &Env<'_>,
    tag: &str,
) -> lensbench_core::Result<MechFound> {
    // 取ってキャッシュにある品の STEP（詳しい形の描画に使う）
    let mut step = String::new();
    let mut file = None;
    let mut spec_thread = None;
    let (spec, item) = match (&m.mech, &m.source) {
        (Some(x), None) => (x.clone(), String::new()),
        (None, Some(part)) => {
            let (path, item, it) = crate::part_source::user_item(&env.base, env, part)?
                .ok_or_else(|| {
                    let (v, p) = part.name();
                    format!("{tag}: no {v} {p} in the catalogs")
                })?;
            let x = it.mech().cloned().ok_or_else(|| {
                format!(
                    "{tag}: item {item} in {} is not a mechanical part (no mech)",
                    path.display()
                )
            })?;
            // URL の無い品も、共有の置き場から取ってあればキャッシュにある（引き方は呼ぶ側が渡す）
            if let Some(f) = env.step_files.and_then(|look| look(&item, &it.cad.step)) {
                step = f.display().to_string();
            }
            spec_thread = it
                .specs
                .get("thread")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            file = Some(path);
            (x, item)
        }
        _ => return Err(format!("{tag}: write a part with mech or with source, not both").into()),
    };
    spec.validate().map_err(|e| format!("{tag}: {e}"))?;
    let thread = crate::spacer::thread_of(&spec).or(spec_thread);
    Ok(MechFound {
        spec,
        item,
        step,
        file,
        thread,
    })
}
