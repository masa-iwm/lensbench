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
/// 詳しい形の三角形の細かさ: 面からのずれの許し [mm] と、隣り合う三角形の向きの差の許し [rad]
const DETAIL_TOL: (f64, f64) = (0.2, 0.5);

#[cfg(all(feature = "mesh", not(lensbench_no_mesh)))]
/// STEP の文字を部品の座標の三角形にする（[`step::shell_poses`] の置き方で、殻ごとに三角形にして置く。光軸を折る部品
/// `fold` は [`step::fold_shell_poses`] の置き方で、保持径 `hold` が要る）。
/// 三角形にできなかった面は除き、数を [`lensbench_export::detail::Detail::missing`] に書く。読めない殻があれば、殻を 1 つずつ読み直して、その殻だけを除く
pub fn detail_of_step(
    text: &str,
    hold: Option<f64>,
    fold: Option<lensbench_export::detail::Fold>,
) -> lensbench_core::Result<lensbench_export::detail::Detail> {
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
    // 殻から辿れる実体だけを持つ（三角形化と、書き出しへの写しに使う）
    let file = file.subset(poses.iter().map(|p| p.0));
    let mut shells: Vec<u64> = Vec::new();
    for (shell, _) in &poses {
        let base = file.base_shell(*shell);
        if !shells.contains(&base) {
            shells.push(base);
        }
    }
    let meshed = match mesh_shells(&file, &shells) {
        Some(m) => m,
        // 殻から辿れる実体だけを渡す（毎回ファイルの全部を読むと、殻の数の 2 乗の時間になる）
        None if shells.len() > 1 => (shells.iter())
            .flat_map(|s| {
                mesh_shells(&file.subset([*s]), &[*s]).unwrap_or_else(|| vec![ShellMesh::default()])
            })
            .collect(),
        None => return Err("the STEP can't be read (haecceity)".into()),
    };
    // 読めなかった殻の面も、除いた面に数える
    let faces: usize = shells.iter().map(|s| file.shell_faces(*s).len()).sum();
    let drawn: usize = meshed.iter().map(|m| m.faces).sum();
    let mut tris = Vec::new();
    for (shell, m) in &poses {
        let base = file.base_shell(*shell);
        let Some(k) = shells.iter().position(|s| *s == base) else {
            continue;
        };
        let apply = |p: [f64; 3]| m.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3]);
        tris.extend(meshed[k].tris.iter().map(|t| t.map(apply)));
    }
    if tris.is_empty() {
        return Err("the STEP can't be triangulated".into());
    }
    let unit_mm = file.unit_mm();
    Ok(lensbench_export::detail::Detail {
        tris,
        step: Some(lensbench_export::step_embed::StepSource {
            file: std::sync::Arc::new(file),
            unit_mm,
            shells: poses,
        }),
        missing: faces.saturating_sub(drawn),
    })
}

#[cfg(all(feature = "mesh", not(lensbench_no_mesh)))]
/// 1 つの殻の三角形（座標はファイルの単位）と、三角形にできた面の数
#[derive(Clone, Default)]
struct ShellMesh {
    tris: Vec<[[f64; 3]; 3]>,
    faces: usize,
}

#[cfg(all(feature = "mesh", not(lensbench_no_mesh)))]
/// 殻 `shells` をまとめて三角形にする。どれかが読めなければ None。haecceity は壊れた STEP も誤りで断る作りだが、
/// 万一の panic も None にする（panic の hook は動くので、GUI の crash.log には残る。panic=abort の Web 版では受けられない）
fn mesh_shells(file: &step::StepFile, shells: &[u64]) -> Option<Vec<ShellMesh>> {
    std::panic::catch_unwind(|| {
        let part = haecceity::step::read_step_owned(file.shells_text(shells).into_bytes()).ok()?;
        // 面の番号 → その面を持つ殻（同じ面を持つ殻が 2 つあれば、読んだ面も 2 つある。順に当てる）
        let mut owners: std::collections::HashMap<u64, Vec<usize>> = Default::default();
        for (k, s) in shells.iter().enumerate().rev() {
            for f in file.shell_faces(*s) {
                owners.entry(f).or_default().push(k);
            }
        }
        let mut out = vec![ShellMesh::default(); shells.len()];
        let (tol, angle) = DETAIL_TOL;
        for (i, mesh) in part.mesh_for_display(tol, angle).into_iter().enumerate() {
            let owner = part
                .face_source(i)
                .and_then(|s| owners.get_mut(&s.entity))
                .and_then(Vec::pop);
            let (Ok(mesh), Some(k)) = (mesh, owner) else {
                continue;
            };
            // haecceity の座標は mm
            let points: Vec<[f64; 3]> =
                (mesh.points.iter().map(|p| p.map(|x| x / file.unit_mm()))).collect();
            out[k].faces += usize::from(!mesh.triangles.is_empty());
            (out[k].tris).extend(mesh.triangles.iter().map(|t| t.map(|v| points[v])));
        }
        Some(out)
    })
    .ok()
    .flatten()
}

#[cfg(all(feature = "mesh", not(lensbench_no_mesh)))]
/// 詳しい形の読み手（[`details`]）。ファイルごとに読んで覚える。
/// 更新の印（時刻と大きさ）が変われば読み直し、覚えるのは最近使った [`MEMO_MAX`] 個まで（STEP の全文を持つので増やし続けない）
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
        Option<lensbench_core::vfs::Stamp>,
        Option<Arc<lensbench_export::detail::Detail>>,
    );
    // 最近使った順（末尾が新しい）
    static MEMO: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
    let stamp = lensbench_core::vfs::stamp(path).ok();
    {
        let mut m = MEMO.lock_ok();
        if let Some(i) = m.iter().position(|e| e.0 == path && e.1 == (hold, fold)) {
            let e = m.remove(i);
            if e.2 == stamp {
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
    m.push((path.to_string(), (hold, fold), stamp, d.clone()));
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
