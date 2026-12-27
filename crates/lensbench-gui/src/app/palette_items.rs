//! パレット（Ctrl+K）の行: 共有の行（[`lensbench_gui_model::menu::palette`]）に、開いているパネルと別の窓を足す

use super::menus::detach_label;
use super::*;
use lensbench_gui_model::menu::palette;
use lensbench_gui_model::run_set::names::{names, numbered, Set};

impl App {
    /// パレットの行
    pub(super) fn palette_items(&mut self) -> Vec<Item<Msg>> {
        let q = self.palette.query.clone();
        let lenses = &self.c.browser.list.lenses;
        let parts = lenses.iter().map(|r| (r.vendor.as_str(), r.part.as_str()));
        self.found.look_up(&q, self.c.d.rev, parts, || {
            // 番号でも名前でも引ける（どちらでも書ける面は、打った形のほうだけが合う）
            let sys = self.c.param_sys();
            let mut all = numbered(&sys, Set::Any);
            all.extend(names(&sys, Set::Any).into_iter().map(|x| x.0));
            let mut seen = std::collections::HashSet::new();
            all.retain(|n| seen.insert(n.clone()));
            all
        });
        let own = self.pane_items();
        let to = |c| Some(self.c.menu_msg(c));
        palette::items(self, &q, &self.found, own, to)
    }

    /// 開いているパネル（移る・別の窓に出す）と、別の窓（移る）
    fn pane_items(&self) -> Vec<Item<Msg>> {
        let mut v = Vec::new();
        let mut push = |label: String, hint: String, cmd: Msg| {
            v.push(Item {
                label,
                hint,
                danger: false,
                cmd,
            })
        };
        for p in self.c.d.lay.areas.tabs() {
            let name = match (&p.kind, p.kind.tool()) {
                (Kind::Analysis(a), _) => a.cmd.clone(),
                (_, Some(t)) => t.name.to_string(),
                _ => String::new(),
            };
            push(
                trf("Go to panel: {}", &[&p.title()]),
                format!("go focus panel {name}"),
                Msg::Focus(p.id),
            );
            let label = detach_label(cfg!(target_arch = "wasm32"));
            push(
                format!("{label}: {}", p.title()),
                format!("window monitor detach {name}"),
                Msg::ToWindow(p.id, None),
            );
        }
        if self.c.d.sys.summary.is_some() {
            let on = self.c.iris_shown();
            let label = match on {
                true => tr("Hide the iris slider (fully open)"),
                false => tr("Show the iris slider"),
            };
            push(
                label.into(),
                "iris stop down f-number aperture conditions".into(),
                Msg::Iris(!on),
            );
        }
        if self.c.has_motions() {
            let on = self.c.motions_shown();
            let label = match on {
                true => tr("Hide the motion sliders (state values)"),
                false => tr("Show the motion sliders"),
            };
            push(
                label.into(),
                "motion zoom focus slider position conditions".into(),
                Msg::Motions(!on),
            );
        }
        for (k, t) in self.window_list() {
            push(
                trf("Go to window: {}", &[&t]),
                "go focus separate window".into(),
                Msg::RaiseWindow(k),
            );
        }
        v
    }
}
