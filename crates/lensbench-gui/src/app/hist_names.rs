//! 元に戻す・やり直すの段の名前の頭（操作の種類）。段の名前と中身は [`lensbench_docedit::steps`]

use super::*;

/// 操作の種類の名前（段の名前の頭）。欄の書き換え・表示だけの操作は None
pub(in crate::app) fn msg_kind(msg: &Msg) -> Option<&'static str> {
    Some(match msg {
        Msg::Run(RunAct::Revert(_)) => tr("Revert the result"),
        Msg::Run(_) => tr("Apply the result"),
        Msg::Catalog(_) => tr("Catalog"),
        Msg::LensData(_) => tr("Lens Data"),
        Msg::Combo(_) => tr("System"),
        Msg::FocusImage => tr("Image at paraxial focus"),
        Msg::CycleConfig(_) => tr("State"),
        Msg::SetParam(..) | Msg::AddParam(_) | Msg::RemoveParam(_) => tr("Parameters"),
        Msg::Replayed(_, m) => return msg_kind(m),
        _ => return None,
    })
}
