//! 取った品の STEP を測る・詳しい形（三角形）にする。ネイティブと Web 版の両方で使う
//! （取る・上げるのは [`crate`]、ネイティブだけ。Web 版は GUI が置き場から取って置き場（vfs）に入れる）。
use lensbench_catalog::{fill, step};
use lensbench_project::{MechSpec, UserItem};

/// STEP を catalog-step と同じ読み方で測り、品の簡易外形と比べる（測った寸法、食い違い・測れなかった理由）。
/// 品の保持径（径を選ばず挟む部品を除く）を光軸の手がかりにする（品を作ったときと同じ読み方。
/// [`step::read_step`]、光軸を折る部品と素子の表が外に出たマウントは [`step::read_step_fold`]）
pub fn measure(item: &UserItem, text: &[u8]) -> (Option<step::StepSize>, Vec<String>) {
    let text = String::from_utf8_lossy(text);
    let by_light = |m: &MechSpec| m.fold.is_some() || m.incidence.is_some();
    let read = match hold_of(item) {
        Some(h) if item.mech().is_some_and(by_light) => step::read_step_fold(&text, h),
        hold => step::read_step(&text, hold),
    };
    match read {
        Ok(s) => {
            let notes = match item.mech() {
                Some(m) => fill::cad_check(m, &s),
                None => Vec::new(),
            };
            (Some(s), notes)
        }
        Err(e) => (None, vec![format!("the STEP can't be measured: {e}")]),
    }
}

/// 品の保持径 [mm]（STEP の光軸の手がかり）。径を選ばず挟む部品と、保持径の無い品は None
pub fn hold_of(item: &UserItem) -> Option<f64> {
    item.mech()
        .and_then(|m| m.holds)
        .filter(|h| !h.is_range() && h.diameter > 0.0)
        .map(|h| h.diameter)
}

#[cfg(all(feature = "mesh", not(lensbench_no_mesh)))]
/// 詳しい形の三角形の細かさ [mm]（面からのずれの許し）
const DETAIL_TOL_MM: f64 = 0.2;

/// STEP の文字を部品の座標の三角形にする（[`step::shell_poses`] の置き方で、殻ごとに三角形にして置く。光軸を折る部品
/// `fold` は [`step::fold_shell_poses`] の置き方で、保持径 `hold` が要る）。
/// 三角形にできなかった面と、殻の辺の箱から 1% を超えて外れる面（境の読めなかった面）と、三角形の細かさより小さい球の面は除く。
/// 壊れた STEP では truck が panic することがある（ノットの並び・許容差の検査の unwrap など）。読む所の panic は Err に、
/// 殻を三角形にする所の panic はその殻を除くだけにする（[`no_panic`]。panic=abort の Web 版では受けられない）
#[cfg(all(feature = "mesh", not(lensbench_no_mesh)))]
pub fn detail_of_step(
    text: &str,
    hold: Option<f64>,
    fold: Option<lensbench_export::detail::Fold>,
) -> lensbench_core::Result<lensbench_export::detail::Detail> {
    use truck_meshalgo::prelude::*;
    use truck_stepio::r#in::Table;
    // 文字は 1 回だけ読み、置き方・単位・書き出しへの写しが同じ表を使う
    let file = step::StepFile::parse(text)?;
    // 光軸を折る部品は、系に置いた入る側の部品の座標に置く（保持する素子の径が要る）
    let poses = match (fold, hold) {
        (Some(f), Some(h)) => {
            use lensbench_export::detail::Fold;
            let enter = match f {
                Fold::Entering => step::FoldEntry::Entrance,
                Fold::Reversed => step::FoldEntry::Exit,
                Fold::Opposite => step::FoldEntry::Opposite,
            };
            step::fold_shell_poses(&file, h, enter)?
        }
        (Some(_), None) => return Err("a folding part needs the held element's diameter".into()),
        (None, _) => step::shell_poses(&file, hold)?,
    };
    let all_poses = poses.clone();
    let upper_unit = file.unit_mm();
    // 殻から辿れる実体だけを、truck の読める形に書き直して渡す
    let file = file.subset(all_poses.iter().map(|p| p.0));
    let table = no_panic(|| Table::from_step(&file.to_text()))
        .flatten()
        .ok_or("the STEP can't be read (truck)")?;
    let tol = DETAIL_TOL_MM / upper_unit;
    let mut meshed: std::collections::HashMap<u64, Vec<[[f64; 3]; 3]>> = Default::default();
    let mut tris = Vec::new();
    for (shell, m) in poses {
        if let std::collections::hash_map::Entry::Vacant(slot) = meshed.entry(shell) {
            let Some(sh) = table.shell.get(&file.base_shell(shell)) else {
                continue;
            };
            let Some(ms) = no_panic(|| {
                let mut cs = table.to_compressed_shell(sh).ok()?;
                // 許容差より小さい球の面は三角形にできない（truck が panic する）ので除く。描いても見えない大きさ
                cs.faces
                    .retain(|f| sphere_radius(&f.surface).is_none_or(|r| r.is_finite() && r > tol));
                Some(cs.robust_triangulation(tol))
            })
            .flatten() else {
                // 同じ殻を別の置き方で使うとき、同じ panic を繰り返さないよう空で覚える
                slot.insert(Vec::new());
                continue;
            };
            let mut bb = BoundingBox::<Point3>::new();
            for e in &ms.edges {
                e.curve.iter().for_each(|p| bb.push(*p));
            }
            let d = bb.diameter() * 0.01;
            let (lo, hi) = (bb.min(), bb.max());
            let mut v = Vec::new();
            for f in &ms.faces {
                let Some(poly) = &f.surface else { continue };
                let ps = poly.positions();
                if ps
                    .iter()
                    .any(|p| (0..3).any(|i| p[i] < lo[i] - d || p[i] > hi[i] + d))
                {
                    continue;
                }
                for t in poly.faces().triangle_iter() {
                    let q = |k: usize| {
                        let p = ps[t[k].pos];
                        [p[0], p[1], p[2]]
                    };
                    v.push([q(0), q(1), q(2)]);
                }
            }
            slot.insert(v);
        }
        let apply = |p: [f64; 3]| {
            let mut q = [0.0; 3];
            for (i, r) in m.iter().enumerate() {
                q[i] = r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3];
            }
            q
        };
        tris.extend(meshed[&shell].iter().map(|t| t.map(apply)));
    }
    if tris.is_empty() {
        return Err("the STEP can't be triangulated".into());
    }
    Ok(lensbench_export::detail::Detail {
        tris,
        step: Some(lensbench_export::step_embed::StepSource {
            file: std::sync::Arc::new(file),
            unit_mm: upper_unit,
            shells: all_poses,
        }),
    })
}

/// f の panic を None にする（truck の中の panic。panic の hook は動くので、GUI の crash.log には残る）
#[cfg(all(feature = "mesh", not(lensbench_no_mesh)))]
fn no_panic<T>(f: impl FnOnce() -> T) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok()
}

/// 球の面の半径（面の置き方の倍率を掛けた、ファイルの単位の値）。球でなければ None。
/// truck は球を「許容差 / 倍率 < 半径」でしか分割できない。倍率は置き方の行列の 3 行 3 列の行列式の 3 乗根で
/// 小さめに見積もる（truck の倍率は Iwasawa 分解の対角の最大で、これより小さくない）
#[cfg(all(feature = "mesh", not(lensbench_no_mesh)))]
fn sphere_radius(s: &truck_stepio::r#in::alias::Surface) -> Option<f64> {
    use truck_meshalgo::prelude::*;
    use truck_stepio::r#in::alias::{ElementarySurface, Surface};
    let Surface::ElementarySurface(e) = s else {
        return None;
    };
    let ElementarySurface::Sphere(p) = &**e else {
        return None;
    };
    let m = p.transform();
    let det = Matrix3::from_cols(m.x.truncate(), m.y.truncate(), m.z.truncate()).determinant();
    Some(p.entity().0.radius() * det.abs().cbrt() / m.w.w.abs())
}

#[cfg(all(feature = "mesh", not(lensbench_no_mesh)))]
/// 詳しい形の読み手（[`details`]）。ファイルごとに読んで覚える。
/// 更新時刻が変われば読み直し、覚えるのは最近使った [`MEMO_MAX`] 個まで（STEP の全文を持つので増やし続けない）
pub fn load_detail(
    path: &str,
    hold: Option<f64>,
    fold: Option<lensbench_export::detail::Fold>,
) -> Option<std::sync::Arc<lensbench_export::detail::Detail>> {
    use lensbench_core::LockExt;
    use std::sync::{Arc, Mutex};
    type Entry = (
        String,
        (Option<f64>, Option<lensbench_export::detail::Fold>),
        Option<std::time::SystemTime>,
        Option<Arc<lensbench_export::detail::Detail>>,
    );
    // 最近使った順（末尾が新しい）
    static MEMO: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
    let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    {
        let mut m = MEMO.lock_ok();
        if let Some(i) = m.iter().position(|e| e.0 == path && e.1 == (hold, fold)) {
            let e = m.remove(i);
            if e.2 == mtime {
                let d = e.3.clone();
                m.push(e);
                return d;
            }
        }
    }
    let d = lensbench_core::vfs::read(path)
        .ok()
        .and_then(|b| gunzip(b, 512 << 20).ok())
        .and_then(|b| detail_of_step(&String::from_utf8_lossy(&b), hold, fold).ok())
        .map(Arc::new);
    let mut m = MEMO.lock_ok();
    m.retain(|e| !(e.0 == path && e.1 == (hold, fold)));
    m.push((path.to_string(), (hold, fold), mtime, d.clone()));
    if m.len() > MEMO_MAX {
        let n = m.len() - MEMO_MAX;
        m.drain(..n);
    }
    d
}

/// [`load_detail`] が覚える数の上限
#[cfg(all(feature = "mesh", not(lensbench_no_mesh)))]
pub const MEMO_MAX: usize = 64;

/// 詳しい形の読み手（書き出し・表示の設定 `mech_detail` に渡す）。feature `mesh` が無いか、
/// `--cfg lensbench_no_mesh` で組んだときは何も読めない読み手（どの部品も簡易外形で、書き出しは断りを書く）
pub fn details() -> lensbench_export::detail::Details {
    #[cfg(all(feature = "mesh", not(lensbench_no_mesh)))]
    return lensbench_export::detail::Details::new(load_detail);
    #[cfg(not(all(feature = "mesh", not(lensbench_no_mesh))))]
    lensbench_export::detail::Details::new(
        |_: &str, _: Option<f64>, _: Option<lensbench_export::detail::Fold>| None,
    )
}

/// STEP を gzip にする（キャッシュと置き場の形）
pub fn gzip(b: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(b).expect("メモリへの書き込み");
    e.finish().expect("メモリへの書き込み")
}

/// gzip なら展開する（置き場の STEP は gzip。展開して `max` バイトを超えれば Err）
pub fn gunzip(b: Vec<u8>, max: u64) -> lensbench_core::Result<Vec<u8>> {
    use std::io::Read;
    if !b.starts_with(&[0x1f, 0x8b]) {
        return Ok(b);
    }
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(&b[..])
        .take(max + 1)
        .read_to_end(&mut out)
        .map_err(lensbench_core::Error::io_at("gzip can't be inflated"))?;
    if out.len() as u64 > max {
        return Err("the gzip content is too large".into());
    }
    Ok(out)
}
