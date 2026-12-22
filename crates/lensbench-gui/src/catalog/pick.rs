//! カタログの行から組合せの要素を作る

use super::{LensRow, RowKind};
use crate::combo::Block;
use lensbench_docedit::elem::prelude::*;
use lensbench_project::{PartRef, PartSource};

/// カタログの行の要素、その後の空気の初めの値、足したときにロックするか（カタログの玉は中身を変えない前提なので、
/// 既定でロック。位置・後の空気は変えられる。ロックは見え方なので要素には持たない）
pub(crate) fn pick_from(r: &LensRow) -> (Block, f64, bool) {
    // 後の空気の初めの値: 正のレンズなら焦点距離（平行光がおおよそ集まる所）、ほかは 5 mm
    let air = if r.efl.is_finite() && r.efl > 0.0 {
        (r.efl * 1e3).round() / 1e3
    } else {
        5.0
    };
    // カタログの鏡・BS は登録されたカタログの品をメーカーと型番で引くブロック（パスを書かない）。鏡は傾けて光軸を
    // 折れる、BS は向き・経路を組合せで変えられる
    let src = || {
        PartSource::Catalog(PartRef {
            vendor: r.vendor.clone(),
            part: r.part.clone(),
        })
    };
    if r.kind == RowKind::Splitter && r.splitter().is_some() {
        let p = Block::catalog_splitter(src());
        let air = p.kind().new_air();
        return (p, air, false);
    }
    if r.kind == RowKind::Prism {
        // 登録されたカタログで引ければメーカーと型番、ほかはカタログのファイルの項目
        let src = match &r.source {
            Some(f) if !f.is_empty() && !registered(&r.vendor, &r.part, f) => {
                PartSource::User(lensbench_project::UserRef {
                    path: f.to_string(),
                    item: r.part.clone(),
                })
            }
            _ => src(),
        };
        let p = Block::catalog_prism(src);
        let air = p.kind().new_air();
        return (p, air, false);
    }
    if let Some((radius, _)) = r.mirror {
        let m = crate::combo::ElemKind::Mirror;
        // 軸外の鏡: 品の軸外の距離をブロックに写す（展開は品と同じ値を求める。向きは面から決まるので折り曲げは無し）。
        // 後ろの空気は、軸外放物面鏡（一覧の行に off_axis_deg がある）なら焦点まで（反射焦点距離）。ほかの軸外の鏡の efl は
        // 近軸の値で切り出しの中心からの焦点ではないので、ふつうの空気
        if let Some(off) = off_axis_of(r) {
            let mut p = Block::catalog_mirror(src(), [0.0; 2]);
            p.set_mirror(lensbench_docedit::elem::MirrorData {
                off_axis: off,
                ..p.mirror()
            });
            let air = Some(r.efl)
                .filter(|f| r.raw["off_axis_deg"].is_number() && f.is_finite() && *f > 0.0);
            return (p, air.unwrap_or_else(|| m.new_air()), false);
        }
        let curved = radius.is_finite() && radius != 0.0;
        let fold = catalog_mirror_fold(curved, r.raw["specs"].get("aoi_deg"));
        return (Block::catalog_mirror(src(), fold), m.new_air(), false);
    }
    // lensbench 形式のカタログの玉: 登録されたカタログでメーカーと型番から同じファイルが引ければその形（パスを
    // 書かない）、ほかはカタログのファイルの項目
    let p = match &r.source {
        Some(f) if !f.is_empty() && registered(&r.vendor, &r.part, f) => {
            Block::new_catalog_item(&r.vendor, &r.part)
        }
        // 社名はカタログのファイルから（文書に書かない）
        Some(f) if !f.is_empty() => Block::new_user_item(f, &r.part),
        _ => Block::new_catalog(&r.vendor, &r.part),
    };
    (p, air, true)
}

/// 登録されたカタログで vendor の part を引くとファイル file か
fn registered(vendor: &str, part: &str, file: &str) -> bool {
    lensbench_project::Registered::last().is_some_and(|c| same_file(&*c, vendor, part, file))
}

/// カタログ cat で vendor の part を引くとファイル file か
fn same_file(
    cat: &dyn lensbench_project::CatalogAccess,
    vendor: &str,
    part: &str,
    file: &str,
) -> bool {
    use lensbench_core::vfs::canonicalize;
    let canon = |p: &std::path::Path| canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    cat.item_file(vendor, part)
        .is_some_and(|f| canon(&f) == canon(std::path::Path::new(file)))
}

/// 一覧の行の軸外の鏡の軸外の距離 x・y [mm]（軸上の鏡は None）
pub(crate) fn off_axis_of(r: &LensRow) -> Option<[f64; 2]> {
    let a = r.raw["off_axis"].as_array()?;
    let v = [a.first()?.as_f64()?, a.get(1)?.as_f64()?];
    (v != [0.0; 2]).then_some(v)
}

#[cfg(test)]
mod tests {
    #[test]
    fn registered_items_are_found_by_the_same_file() {
        let root =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/lenses/LBP");
        let reg = lensbench_project::Registered::load(std::slice::from_ref(&root)).unwrap();
        let f = root.join("parts.json").display().to_string();
        assert!(super::same_file(&reg, "LB", "SL-254-50", &f));
        assert!(super::same_file(&reg, "lb", "sl-254-50", &f));
        // 別のファイルの同じ型番・無い品は登録された品でない（ファイルの項目のまま書く）
        assert!(!super::same_file(
            &reg,
            "LB",
            "SL-254-50",
            "other/parts.json"
        ));
        assert!(!super::same_file(&reg, "LB", "SL-999", &f));
    }
}
