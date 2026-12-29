//! 機構部品が保持する要素の径と、差し替えの候補

use lensbench_docedit::elem::mech::MechExt;
use lensbench_project::{MechPlacement, Project};
use serde_json::Value;

use super::detail::row_detail;
use super::rows::{LensRow, RowKind};

/// 文書 p の部品 m が保持する要素（holds の最初）の径。自作の玉は面の半径の最大の 2 倍、カタログの品（玉・鏡）は
/// 一覧の径
pub fn held_diameter(p: &Project, m: &MechPlacement, lenses: &[LensRow]) -> Option<f64> {
    element_diameter(p, m.holds.first()?, |vendor, part| {
        (lenses.iter())
            .find(|l| l.vendor == vendor && l.part == part && l.kind != RowKind::Mech)
            .map(|l| l.diameter)
    })
}

/// 文書 p の要素 id の径（[`held_diameter`] と同じ決まり）。look はカタログの品（メーカー、型番）の一覧の径
pub fn element_diameter(
    p: &Project,
    id: &str,
    look: impl FnOnce(&str, &str) -> Option<f64>,
) -> Option<f64> {
    use lensbench_docedit::block_read::BlockRead;
    let b = lensbench_docedit::doc_edit::find_block(&p.blocks, id)?;
    let d = match lensbench_docedit::row_view::part(b) {
        Some((vendor, part)) => look(&vendor, &part)?,
        // 自作の玉は面の表があれば面の半径の最大、無ければ（面を書かない簡単な玉）玉の半径
        None => 2.0 * b.drawn_semi(),
    };
    (d.is_finite() && d > 0.0).then_some(d)
}

/// 差し替えの候補
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// メーカー（登録されたカタログの品）。空ならファイル catalog の品
    pub vendor: String,
    pub catalog: String,
    pub item: String,
    /// 種類と寸法の 1 行
    pub info: String,
    /// 保持する要素が保持径に入るか（径が分からなければ None）
    pub fits: Option<bool>,
}

impl Candidate {
    /// 絞り込みの語 q がすべて、型番・寸法の行・メーカー（カタログのファイル名）のどこかに含まれる。フォルダの名前は
    /// 見ない（同じファイルの品がすべて当たって、絞れなくなる）
    pub fn matches(&self, q: &str) -> bool {
        let file = self.catalog.rsplit(['/', '\\']).next().unwrap_or_default();
        let from = format!("{} {} {file}", self.info, self.vendor);
        lensbench_gui_base::palette::matches(q, &self.item, &from)
    }
}

/// 差し替えの候補: 部品 m と同じ種類の品（部品のカタログのファイルの品と、一覧の機構部品の行）。held は保持する要素の径
pub fn candidates(m: &MechPlacement, lenses: &[LensRow], held: Option<f64>) -> Vec<Candidate> {
    let Ok(cur) = m.lookup() else {
        return Vec::new();
    };
    let kind = cur.kind;
    let mut out: Vec<Candidate> = Vec::new();
    let fits = |raw: &Value| held.map(|d| lensbench_catalog::spec::fits_row(raw, d));
    if let Some(c) = m
        .catalog_file()
        .and_then(|f| lensbench_project::UserCatalog::load_shared(&f).ok())
    {
        for (name, it) in &c.items {
            if name == m.item() || it.mech().is_none() || it.kind != kind {
                continue;
            }
            let raw = serde_json::to_value(it).unwrap_or_default();
            out.push(Candidate {
                vendor: m.vendor().to_string(),
                catalog: m.catalog().to_string(),
                item: name.clone(),
                info: crate::mech::info(it),
                fits: fits(&raw),
            });
        }
    }
    for r in lenses
        .iter()
        .filter(|r| r.kind == RowKind::Mech && !r.is_incomplete())
    {
        let same_kind = kind.is_none_or(|k| k.as_str() == r.category);
        let dup = (out.iter()).any(|o| o.vendor == r.vendor && o.item == r.part);
        if !same_kind || dup || (r.vendor == m.vendor() && r.part == m.item()) {
            continue;
        }
        out.push(Candidate {
            vendor: r.vendor.clone(),
            catalog: String::new(),
            item: r.part.clone(),
            info: row_detail(r),
            fits: fits(&r.raw),
        });
    }
    // 入るものを先に、品番の順
    out.sort_by(|a, b| {
        (a.fits == Some(false))
            .cmp(&(b.fits == Some(false)))
            .then(a.item.cmp(&b.item))
    });
    out
}

/// 機構部品の置く要素・保持する要素の id が今の要素に無いか（空は面 1・保持なしで、無いとは言わない）
pub fn stale_id(id: &str, ids: &[String]) -> bool {
    !id.is_empty() && !ids.iter().any(|x| x == id)
}
