//! カタログの行から組合せの要素を作る

use super::{LensRow, RowKind};
use crate::combo::Pick;
use lensbench_project::{PartRef, PartSource, UserRef};

/// カタログの行の要素と、その後の空気の初めの値
pub(crate) fn pick_from(r: &LensRow) -> (Pick, f64) {
    // 後の空気の初めの値: 正のレンズなら焦点距離（平行光がおおよそ集まる所）、ほかは 5 mm
    let air = if r.efl.is_finite() && r.efl > 0.0 {
        (r.efl * 1e3).round() / 1e3
    } else {
        5.0
    };
    // カタログの鏡・BS は品を引くブロック（ファイルのカタログはその項目）。鏡は傾けて光軸を折れる、BS は向き・経路を
    // 組合せで変えられる
    let src = || match &r.source {
        Some(f) if !f.is_empty() => PartSource::User(UserRef {
            path: f.clone(),
            item: r.part.clone(),
        }),
        _ => PartSource::Catalog(PartRef {
            vendor: r.vendor.clone(),
            part: r.part.clone(),
        }),
    };
    if r.kind == RowKind::Splitter && r.splitter.is_some() {
        let p = Pick::catalog_splitter(src());
        let air = p.kind().new_air();
        return (p, air);
    }
    if r.mirror.is_some() {
        let m = crate::combo::ElemKind::Mirror;
        return (Pick::catalog_mirror(src()), m.new_air());
    }
    // lensbench 形式のカタログの玉はカタログのファイルの項目
    let mut p = match &r.source {
        Some(f) if !f.is_empty() => {
            let mut p = Pick::new_user_item(f, &r.part);
            *p.vendor_mut() = r.vendor.clone();
            p
        }
        _ => Pick::new_catalog(&r.vendor, &r.part),
    };
    // カタログの玉は中身を変えない前提なので、既定でロック（位置・後の空気は変えられる）
    p.set_locked(true);
    (p, air)
}
