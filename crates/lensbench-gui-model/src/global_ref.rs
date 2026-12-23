//! システムのプロパティの「グローバル座標の基準の面」（プロジェクトの `glrs`、.zmx の GLRS）の選び

use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::edit_spec::BlockFace;
use lensbench_project::{EndSurf, SurfAt};

use crate::state_table::SysFaces;

/// 選べる面 1 つ（None は省いたときの面 1）と、見せる字
pub type Choice = (Option<SurfAt>, String);

/// 基準 at の字。要素の面は要素の ID と 1 始まりの面、一覧に出さない指し方（座標ブレーク・復路・2 回目より後の通過）は
/// プロジェクトファイルの 1 行の書き方
pub fn text(at: Option<&SurfAt>) -> String {
    match at {
        None => trf("{} (default)", &[&trf("Surface {}", &[&1])]),
        Some(SurfAt::End(EndSurf::Object)) => tr("Object").into(),
        Some(SurfAt::End(EndSurf::Image)) => tr("Image").into(),
        Some(SurfAt::Block(f)) if !f.coordbrk && !f.back && f.pass == 0 => {
            trf("{} surface {}", &[&f.block, &(f.surface + 1)])
        }
        Some(at) => at.text(),
    }
}

/// 選べる面: 面 1（既定）、物体面（finite: 有限の距離にあるとき）、今の系の要素の面（番号の順。後ろに系の面の番号）、像面
pub fn choices(faces: &SysFaces, finite: bool) -> Vec<Choice> {
    let mut v = vec![(None, text(None))];
    let mut add = |at: SurfAt, n: Option<usize>| {
        let mut t = text(Some(&at));
        if let Some(n) = n {
            t = format!("{t} (S{n})");
        }
        v.push((Some(at), t));
    };
    if finite {
        add(SurfAt::End(EndSurf::Object), None);
    }
    for (id, surface) in faces.stops() {
        let n = faces.surf_no(&id, surface, false);
        let face = BlockFace {
            block: id,
            surface,
            coordbrk: false,
            back: false,
            pass: 0,
        };
        add(SurfAt::Block(face), n);
    }
    add(SurfAt::End(EndSurf::Image), None);
    v
}
