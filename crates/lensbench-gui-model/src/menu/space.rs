//! ワークスペースを替える項目と、組むのほかの場で左の区画に出す一覧

use lensbench_docedit::board::Space;
use lensbench_docedit::tree::What;
use lensbench_gui_base::frame::{Area, View};
use lensbench_gui_base::i18n::{tr, trf};

use super::rows::{analysis_groups, export_rows, run_kinds, set_rows};
use super::{item, Cmd, Host, Row};
use crate::add::Add;
use crate::node;
use crate::panel::Panel;

/// 場の説明（ボタンのホバーとメニュー）
pub fn space_tip(s: Space) -> &'static str {
    match s {
        Space::Build => tr("Build the system: the tree and the parts of the catalog"),
        Space::Evaluate => tr("Evaluate the system: the list of analyses and the card sets"),
        Space::Design => {
            tr("Change the design: optimization, lens swap, zoom curves, focus curves and thermal states")
        }
        Space::Tolerance => tr("Tolerance the system: the tolerances and the Monte Carlo runs"),
        Space::Measure => {
            tr("Beams, sources and detectors, non-sequential tracing and stray light")
        }
        Space::Output => tr("Reports, parts list, drawings, exports and scripts"),
    }
}

/// 小さい画面で中央に出すものの名前
pub fn view_name(v: View) -> &'static str {
    match v {
        View::Figure => tr("Layout only"),
        View::Both => tr("Layout and results"),
        View::Results => tr("Results only"),
    }
}

/// 場を替える項目（「表示」のメニューとパレット）
pub(super) fn menu(h: &dyn Host) -> Row {
    let now = h.space();
    let one = |(k, s): (usize, Space)| -> Row {
        let label = format!("{} (Ctrl+{})", tr(s.name()), k + 1);
        let words = format!("workspace space mode {} ctrl+{}", s.key(), k + 1);
        item(label, &words, Cmd::Space(s))
            .radio(s == now)
            .tip(space_tip(s))
            .into()
    };
    let rows = Space::ALL.into_iter().enumerate().map(one).collect();
    Row::Sub(tr("Workspace").into(), rows)
}

/// 区画の名前（見出し・帯・別の窓・メニュー・パレットで同じ）。左の区画は、組むのほかでは中身がワークスペースの一覧なので、
/// その名前
pub fn area_title(a: Area, s: Space) -> &'static str {
    match a {
        Area::Structure if s != Space::Build => tr(s.name()),
        _ => tr(a.name()),
    }
}

/// 今の場の左の区画の一覧（組むの場は木と部品なので空）
pub fn space_rows(h: &dyn Host) -> Vec<Row> {
    match h.space() {
        Space::Build => Vec::new(),
        Space::Evaluate => {
            let mut v = vec![Row::Sub(tr("Card sets").into(), set_rows(h))];
            v.extend(analysis_groups(h));
            v
        }
        Space::Design | Space::Tolerance => kind_rows(h),
        Space::Measure => {
            let mut v = vec![Row::Head(tr("Beams and sources"))];
            for n in &h.tree().nodes {
                let label = match n.what {
                    What::Beam(_) | What::Source(_) | What::Detector(..) | What::Finish(..) => {
                        n.name.clone()
                    }
                    _ => continue,
                };
                let e = item(label, "", Cmd::Reveal(n.what.clone()));
                let how = node::has_menu(n).then(|| tr("Right-click or press Delete to remove it"));
                let tip: Vec<&str> = std::iter::once(n.note.as_str())
                    .chain(how)
                    .filter(|t| !t.is_empty())
                    .collect();
                v.push(e.tip(tip.join("\n")).into());
            }
            for a in [Add::Beam, Add::Source, Add::Finish] {
                let e = item(trf("+ {}", &[&a.label()]), "", Cmd::Add(a));
                v.push(e.tip(a.tip()).into());
            }
            v.push(Row::Head(tr("Calculations")));
            v.extend(kind_rows(h));
            v
        }
        Space::Output => {
            let mut v = export_rows(h.has_system(), h.state_count());
            let runs = kind_rows(h);
            // Web 版にはスクリプトが無い
            if !runs.is_empty() {
                v.push(Row::Head(tr("Calculations")));
                v.extend(runs);
            }
            v
        }
    }
}

/// 今の場でする実行の種類（右の設定に出ている種類に印）
fn kind_rows(h: &dyn Host) -> Vec<Row> {
    let (now, shown, space) = (h.run_kind(), h.run_shown(), h.space());
    run_kinds()
        .filter(|k| Space::of_run(*k) == space)
        .map(|k| {
            let e = item(tr(k.label()), "", Cmd::Show(Panel::Run(k)));
            e.radio(shown && k == now).into()
        })
        .collect()
}
