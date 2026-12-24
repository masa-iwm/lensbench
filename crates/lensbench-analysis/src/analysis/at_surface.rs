//! 中間の面での評価（OpticStudio の「Evaluating results at intermediate surfaces」）: 面 k の後ろを消し、面 k の
//! 近軸の焦点に平らな像面を置いた系の写しを作る。

use super::*;
use lensbench_core::edit::SurfValue;
use lensbench_core::solves::{Solve, SolveKind};
use lensbench_core::surface::{Aperture, SurfType};
use lensbench_core::system::FieldType;

/// 面 k で評価する系の写し（k が像面なら系の写しそのもの）。OpticStudio と同じく、面 k より後ろの面を消し、
/// 像面を平らな Standard の面（開口なし、材料は面 k と同じ）にして、アフォーカルでなければ面 k の厚さに近軸マージナル光線の高さ 0 の
/// ソルブを置く（像面は面 k の後の近軸の焦点）。
///
/// k が絞りより前なら、絞りを面 1 の前の入射瞳の位置の仮の面に移し、開口を元の近軸の入射瞳径にする（物体側の NA・
/// コーン角のときは開口はそのまま。OpticStudio と同じ）。
///
/// まだ扱わないもの（誤りを返す）: 像高で決める視野（OpticStudio は元の系の主光線の角度・高さに置き換える）
pub fn at_surface(s: &System, k: usize) -> Result<System> {
    let img = s.image();
    if k == 0 || k > img {
        invalid!("surface {k} (1 to the image surface {img})");
    }
    if k == img {
        return Ok(s.clone());
    }
    if !matches!(s.field_type, FieldType::Angle | FieldType::ObjH) {
        notimpl!(
            "evaluating at surface {k} needs fields by angle or object height (the fields are set by the image)"
        );
    }
    let mut t = s.clone();
    let mut k = k;
    let mut img = img;
    // 絞りより前の面: 絞りを面 1 の前の入射瞳の位置の仮の面に移し、開口を元の近軸の入射瞳径にする（物体側の NA・
    // コーン角のときは開口はそのまま）。光線は元の系と同じ（主光線は入射瞳の中心を通る）
    if k < s.stop() {
        let (enpp, epd) = (s.paraxial().enpp, s.paraxial().epd);
        let t0 = t.surfaces[0].t;
        let dummy = lensbench_core::surface::Surface {
            t: -enpp,
            ..Default::default()
        };
        t.insert_surface(1, dummy)?;
        t.set_stop(1)?;
        k += 1;
        img += 1;
        let keep = matches!(
            t.aperture.0,
            lensbench_core::system::ApertureKind::Na | lensbench_core::system::ApertureKind::Cone
        );
        t.edit(|p| {
            if t0.is_finite() {
                p.surfaces[0].t = t0 + enpp;
            }
            if !keep {
                p.aperture = (lensbench_core::system::ApertureKind::Epd, epd);
            }
            Ok(())
        })?;
    }
    for j in (k + 1..img).rev() {
        t.delete_surface(j)?;
    }
    let im = t.image();
    if t.surfaces[im].typ() != SurfType::Standard {
        t.set_surface_type(im, SurfType::Standard)?;
    }
    t.set_surface_fields(im, &[("c".into(), SurfValue::Num(0.0))])?;
    t.set_aperture(im, Aperture::None)?;
    // 像面の材料を面 k と同じに（OpticStudio と同じ。追跡は像面で媒質を変えないので値は変わらず、書き出した .zmx が合う）
    if !t.surfaces[k].is_mirror() {
        let mat = t.surfaces[k].mat.clone();
        t.edit(|p| {
            p.surfaces[im].mat = mat;
            Ok(())
        })?;
    }
    if !t.afocal {
        t.add_solve(Solve {
            surf: k,
            kind: SolveKind::MarginalHeight { height: 0.0 },
        })?;
    }
    Ok(t)
}
