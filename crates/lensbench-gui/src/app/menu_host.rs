//! 共有のメニューの表（[`lensbench_gui_model::menu`]）と、この画面のつなぎ: 今の様子を答え（[`Host`]）、押した行の操作
//! （[`Cmd`]）を [`Msg`] に直す

use std::rc::Rc;

use lensbench_docedit::board::{self, BoardSet, Compare};
use lensbench_docedit::tree::Tree;
use lensbench_gui_base::frame::{Area, Frame, Tier};
use lensbench_gui_model::menu::{Cmd, Export, Host, OpenDoc};
use lensbench_gui_model::node::{self, NodeItem};

use super::board_sets::BoardCmd;
use super::doc::DocAct;
use super::*;

impl Host for App {
    fn has_system(&self) -> bool {
        self.c.d.sys.summary.is_some()
    }

    fn is_empty(&self) -> bool {
        self.c.d.doc.view().is_empty()
    }

    fn is_new(&self) -> bool {
        self.c.untouched()
    }

    fn has_file(&self) -> bool {
        self.c.d.loc.file.is_some()
    }

    fn state_count(&self) -> usize {
        self.c.d.doc.truth_ref().states.len()
    }

    fn has_combination(&self) -> bool {
        self.c.d.loc.combo_path.is_some()
    }

    /// Web 版で Drive・OneDrive から開いたプロジェクト
    fn save_to(&self) -> Option<String> {
        #[cfg(target_arch = "wasm32")]
        return (self.c.d.loc.doc_path.as_deref())
            .and_then(crate::web_cloud::linked_to)
            .map(str::to_string);
        #[cfg(not(target_arch = "wasm32"))]
        None
    }

    fn samples(&self) -> Vec<String> {
        self.c.samples.clone()
    }

    fn recent(&self) -> Option<Vec<String>> {
        Some(self.c.s.recent.clone())
    }

    fn can_undo(&self, back: bool) -> bool {
        self.c.can_undo(back)
    }

    fn picked_acts(&self) -> Vec<NodeItem> {
        let tree = self.c.d.doc.tree();
        match node::picked(&tree, &self.c.d.p.sel) {
            Some(k) => self.c.node_acts(&tree.nodes[k]),
            None => node::no_acts(),
        }
    }

    fn recording(&self) -> bool {
        self.c.rec.is_some()
    }

    fn compare(&self) -> Compare {
        self.c.d.p.board.compare.clone()
    }

    fn docs(&self) -> Vec<(u64, String)> {
        self.c.compare_choices()
    }

    fn keeps(&self) -> Vec<String> {
        let keeps = &self.c.d.p.board.keeps;
        keeps.iter().map(|k| k.name.clone()).collect()
    }

    fn fitting_set(&self) -> Option<BoardSet> {
        (!self.is_empty()).then(|| board::fitting_set(self.c.d.doc.truth_ref()))
    }

    fn sets(&self) -> Vec<BoardSet> {
        self.c.s.board_sets.clone()
    }

    fn run_kind(&self) -> RunKind {
        self.c.d.p.run_kind
    }

    fn run_busy(&self) -> bool {
        self.c.run_busy(self.c.d.p.run_kind)
    }

    fn run_shown(&self) -> bool {
        self.c.settings_shown() == settings_ui::Shown::Run
    }

    fn runs(&self) -> Vec<(RunKind, u64)> {
        let runs = self.c.d.p.runs.list();
        runs.iter().map(|r| (r.kind, r.id)).collect()
    }

    fn space(&self) -> Space {
        self.c.s.space
    }

    fn plane(&self) -> ViewPlane {
        self.c.d.ses.view_plane
    }

    fn tier(&self) -> Tier {
        self.areas_ui.tier
    }

    fn frame(&self) -> Frame {
        self.c.s.frame.clone()
    }

    fn in_main(&self, a: Area) -> bool {
        self.areas_ui.placed.as_ref().is_some_and(|p| p.in_main(a))
    }

    fn zoomed(&self) -> Option<Area> {
        self.areas_ui.zoomed
    }

    fn mode(&self) -> Mode {
        self.c.s.look.mode
    }

    fn lang(&self) -> Lang {
        self.c.s.lang
    }

    fn os_titlebar(&self) -> bool {
        self.c.s.os_titlebar
    }

    fn show_timings(&self) -> bool {
        self.c.s.show_timing
    }

    fn tree(&self) -> Rc<Tree> {
        self.c.d.doc.tree()
    }

    fn open_docs(&self) -> Vec<OpenDoc> {
        let one = |&id: &u64| {
            let (name, dirty) = self.c.doc_label(id)?;
            let runs = self.c.doc_by_id(id).map(|d| &d.p.runs);
            let running = runs.is_some_and(|r| r.list().iter().any(|r| r.running()));
            Some(OpenDoc {
                id,
                text: docs::tab_label(&name, dirty, running),
                now: id == self.c.d.id,
            })
        };
        self.c.order.iter().filter_map(one).collect()
    }
}

impl Core {
    /// メニュー・パレットの操作を、この画面の操作に
    pub(super) fn menu_msg(&self, c: Cmd) -> Msg {
        match c {
            Cmd::New => Msg::New,
            Cmd::Open => Msg::Open,
            Cmd::OpenHere => Msg::Doc(DocAct::OpenHere),
            Cmd::FromTable => Msg::Doc(DocAct::FromTable),
            Cmd::AddStates => Msg::Doc(DocAct::AddStates),
            Cmd::OpenFile(p) => Msg::OpenFile(p),
            Cmd::NewTab => Msg::Doc(DocAct::New),
            Cmd::CloseTab => Msg::Doc(DocAct::Close(self.d.id)),
            Cmd::CloseAll => Msg::Doc(DocAct::CloseAll),
            Cmd::CycleTab(back) => Msg::Doc(DocAct::Cycle(back)),
            Cmd::GoTab(id) => Msg::Doc(DocAct::Switch(id)),
            Cmd::ClearRecent => Msg::ClearRecent,
            Cmd::Reload => Msg::Reload,
            Cmd::Save(new) => Msg::Save(new),
            Cmd::Keep => Msg::Board(BoardCmd::AskKeep),
            Cmd::Export(Export::Zmx) => Msg::WriteZmx(false),
            Cmd::Export(Export::ZmxState) => Msg::WriteZmx(true),
            Cmd::Export(Export::Report) => Msg::Report,
            Cmd::Export(Export::Excel) => Msg::ReportExcel,
            Cmd::Export(Export::Drawings) => Msg::Drawing,
            Cmd::Export(Export::Layout) => Msg::ExportLayout,
            Cmd::Folders => Msg::Folders,
            #[cfg(not(target_arch = "wasm32"))]
            Cmd::Quit => Msg::Quit,
            Cmd::Undo(back, n) => Msg::Undo(back, n),
            Cmd::History => Msg::ToggleHistory,
            Cmd::Picked(a) => Msg::Picked(a),
            Cmd::Record => Msg::Record,
            Cmd::DropRecord => Msg::DropRecord,
            Cmd::Replay => Msg::Replay,
            Cmd::Add(a) => Msg::AddThing(a),
            Cmd::Section(s) => Msg::SystemSec(s),
            Cmd::Show(p) => Msg::FocusKind(p.into()),
            Cmd::FocusImage(how) => Msg::FocusImage(how),
            Cmd::Card(cmd) => Msg::Add(Kind::Analysis(AnaCfg::new(&cmd))),
            Cmd::Recompute => Msg::RunAll,
            Cmd::Compare(c) => Msg::SetCompare(c),
            Cmd::RestoreKeep(n) => Msg::Board(BoardCmd::RestoreKeep(n)),
            Cmd::UseSet(set) => Msg::Board(BoardCmd::Apply { set, add: false }),
            Cmd::SaveSet => Msg::Board(BoardCmd::AskSet),
            Cmd::RunToggle => Msg::Run(RunAct::Toggle),
            Cmd::RunStart(k) => Msg::Run(RunAct::Open(k)),
            Cmd::RunShow(id) => Msg::Run(RunAct::Show(id)),
            Cmd::Space(s) => Msg::Space(s),
            Cmd::Plane(p) => Msg::Plane(p),
            Cmd::DisplaySettings => Msg::DisplaySettings,
            Cmd::Zoom(a) => Msg::ZoomArea(a),
            Cmd::View(v) => Msg::View(v),
            Cmd::Properties => Msg::Properties,
            Cmd::Fold(a, on) => Msg::FoldArea(a, on),
            Cmd::ResetAreas => Msg::ResetAreas,
            Cmd::Away(a, on) => Msg::AreaWindow(a, on),
            Cmd::Theme(m) => Msg::Theme(m),
            Cmd::Accent(i) => Msg::Accent(i),
            Cmd::Lang(l) => Msg::Lang(l),
            #[cfg(not(target_arch = "wasm32"))]
            Cmd::OsTitlebar(on) => Msg::OsTitlebar(on),
            Cmd::ShowTimings(on) => Msg::ShowTimings(on),
            Cmd::Manual(page) => Msg::Manual(page),
            Cmd::Keys => Msg::Help,
            Cmd::Reveal(w) => Msg::Reveal(w),
            Cmd::ShowParam(n) => Msg::ShowParam(n),
            Cmd::SetParam(n, x) => Msg::SetParam(n, x),
            Cmd::AddPart(vendor, part) => Msg::AddPart(vendor, part),
        }
    }
}
