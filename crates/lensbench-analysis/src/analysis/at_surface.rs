//! 中間の面での評価（OpticStudio の「Evaluating results at intermediate surfaces」）: 面 k の後ろを消し、面 k の
//! 近軸の焦点に平らな像面を置いた系の写しを作る。

use super::*;
use lensbench_core::system::{ImageAt, ImageOffset};

/// 面 k で評価する系の写し（k が像面なら系の写しそのもの）。像面は面 k の後の近軸の焦点に置く（アフォーカルの系は面 k の所）。
/// 光は元の系と同じにする（[`System::image_at`]）
pub fn at_surface(s: &System, k: usize) -> Result<System> {
    let img = s.image();
    if k == 0 || k > img {
        invalid!("surface {k} (1 to the image surface {img})");
    }
    if k == img {
        return Ok(s.clone());
    }
    let at = ImageAt {
        surface: k.into(),
        offset: if s.afocal {
            ImageOffset::Mm(0.0)
        } else {
            ImageOffset::Focus
        },
        afocal: Some(s.afocal),
    };
    Ok(s.image_at(&at)?.0)
}
