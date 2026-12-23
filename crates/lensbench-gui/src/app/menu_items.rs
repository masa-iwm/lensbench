//! 上の帯のメニューの中身。項目はここの 1 つの表（[`App::menu_rows`]）から作り、メニュー（[`super::menus`]）も
//! パレット（[`super::palette_items`]）も同じ表を読む。項目を足すときはここに 1 行足すと両方に出る

use super::board_sets::BoardCmd;
use super::doc::DocAct;
use super::*;
use crate::combo::add::Add;
use crate::sysset::Sec;
use lensbench_docedit::board::{builtin_names, builtin_sets, fitting_set, Compare};
use lensbench_docedit::runs::RunTable;
use lensbench_gui_base::frame::{Tier, View};

/// 上の帯のメニュー（並びの順）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Menu {
    File,
    Edit,
    Add,
    System,
    Analyses,
    Run,
    View,
    Help,
}

impl Menu {
    pub(super) const ALL: [Menu; 8] = [
        Menu::File,
        Menu::Edit,
        Menu::Add,
        Menu::System,
        Menu::Analyses,
        Menu::Run,
        Menu::View,
        Menu::Help,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Menu::File => tr("File"),
            Menu::Edit => tr("Edit"),
            Menu::Add => tr("Add"),
            Menu::System => tr("System"),
            Menu::Analyses => tr("Analyses"),
            Menu::Run => tr("Run"),
            Menu::View => tr("View"),
            Menu::Help => tr("Help"),
        }
    }

    /// パレットの行の頭にメニューの名前を付けるか（項目の名前だけでは何をするか分からないメニュー）
    pub(super) fn named(self) -> bool {
        matches!(
            self,
            Menu::Add | Menu::System | Menu::Analyses | Menu::Run | Menu::Help
        )
    }
}

/// メニューの 1 行
pub(super) enum Row {
    Item(Box<Entry>),
    Sub(String, Vec<Row>),
    /// 小さい見出し
    Head(&'static str),
    Sep,
    /// 項目でない欄（パレットには出ない）
    Own(Own),
}

/// メニューの項目
pub(super) struct Entry {
    pub(super) label: String,
    /// 説明（無ければ空）
    pub(super) tip: String,
    /// パレットで引く英語の語
    pub(super) words: String,
    pub(super) on: bool,
    pub(super) mark: Mark,
    pub(super) msg: Msg,
}

/// 項目の印
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    None,
    /// 入・切（選んでもメニューを閉じない）
    Check(bool),
    /// どれか 1 つ（選んでもメニューを閉じない）
    Radio(bool),
}

/// 項目でない欄
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Own {
    /// 元に戻す・やり直す段の一覧
    History,
    Accent,
    Memory,
    /// 別の窓の一覧
    Windows,
    /// Google Drive・OneDrive で開く・保存する
    #[cfg(target_arch = "wasm32")]
    Cloud,
    /// ブラウザに残したファイルを消す
    #[cfg(target_arch = "wasm32")]
    Kept,
    Version,
}

/// 項目 1 つ。words はパレットで引く英語の語
pub(super) fn item(label: impl Into<String>, words: &str, msg: Msg) -> Entry {
    Entry {
        label: label.into(),
        tip: String::new(),
        words: words.into(),
        on: true,
        mark: Mark::None,
        msg,
    }
}

impl Entry {
    pub(super) fn tip(mut self, t: impl Into<String>) -> Entry {
        self.tip = t.into();
        self
    }

    fn on(mut self, on: bool) -> Entry {
        self.on = on;
        self
    }

    fn check(mut self, v: bool) -> Entry {
        self.mark = Mark::Check(v);
        self
    }

    pub(super) fn radio(mut self, v: bool) -> Entry {
        self.mark = Mark::Radio(v);
        self
    }
}

impl From<Entry> for Row {
    fn from(e: Entry) -> Row {
        Row::Item(Box::new(e))
    }
}

/// ヘルプのメニューのページ（名前、マニュアルの中のページ、説明）
const HELP_PAGES: &[(&str, &str, &str)] = &[
    (
        n_("Manual"),
        "",
        n_("Table of contents (opens in the browser)"),
    ),
    (
        n_("Using the GUI"),
        "gui.html",
        n_("Screens and panels, with pictures"),
    ),
    (
        n_("Analyses and CLI"),
        "cli.html",
        n_("Analysis types, arguments and example outputs"),
    ),
    (
        n_("Project file"),
        "project-file.html",
        n_("Building systems from blocks in JSON (states, groups, beam splitters)"),
    ),
    (
        n_("Optimize"),
        "optimize.html",
        n_("Merit function, variables and DLS"),
    ),
    (
        n_("Tolerance"),
        "tolerance.html",
        n_("Monte Carlo tolerancing settings"),
    ),
];

impl App {
    /// メニュー m の行
    pub(super) fn menu_rows(&self, m: Menu) -> Vec<Row> {
        match m {
            Menu::File => self.file_rows(),
            Menu::Edit => self.edit_rows(),
            Menu::Add => add_rows(),
            Menu::System => self.system_rows(),
            Menu::Analyses => self.analysis_rows(),
            Menu::Run => self.run_rows(),
            Menu::View => self.view_rows(),
            Menu::Help => help_rows(),
        }
    }

    fn file_rows(&self) -> Vec<Row> {
        let has = self.c.d.sys.summary.is_some();
        let mut v: Vec<Row> = vec![
            item(tr("New (Ctrl+N)"), "new clear ctrl+n", Msg::New).into(),
            item(tr("Open… (Ctrl+O)"), "open file ctrl+o", Msg::Open).into(),
            item(
                tr("Open in this tab…"),
                "open file tab replace",
                Msg::Doc(DocAct::OpenHere),
            )
            .tip(tr(
                "Replace the document of this tab (Open uses a new tab unless this one is empty)",
            ))
            .into(),
            item(
                tr("New tab (Ctrl+T)"),
                "new tab document ctrl+t",
                Msg::Doc(DocAct::New),
            )
            .into(),
            item(
                tr("Close tab (Ctrl+W)"),
                "close tab document ctrl+w",
                Msg::Doc(DocAct::Close(self.c.d.id)),
            )
            .into(),
            item(
                tr("Close all (Ctrl+Shift+W)"),
                "close all tabs files documents ctrl+shift+w",
                Msg::Doc(DocAct::CloseAll),
            )
            .into(),
        ];
        if !self.c.samples.is_empty() {
            v.push(Row::Sub(tr("Samples").into(), self.sample_rows()));
        }
        v.push(Row::Sub(tr("Recent files").into(), self.recent_rows()));
        v.push(
            item(tr("Reload (Ctrl+R)"), "reload ctrl+r", Msg::Reload)
                .on(self.c.d.loc.file.is_some())
                .into(),
        );
        v.push(Row::Sep);
        let can_save = self.c.d.loc.file.is_some() || !self.c.d.doc.view().is_empty();
        // Web 版で Drive・OneDrive から開いたプロジェクトは、保存でそこへ書き戻す（ほかはダウンロード）
        #[cfg(target_arch = "wasm32")]
        let to = (self.c.d.loc.doc_path.as_deref()).and_then(crate::web_cloud::linked_to);
        #[cfg(not(target_arch = "wasm32"))]
        let to: Option<&str> = None;
        let save = match to {
            Some(l) => trf("Save to {} (Ctrl+S)", &[&l]),
            None => tr("Save (Ctrl+S)").to_string(),
        };
        v.extend([
            item(save, "save ctrl+s", Msg::Save(false))
                .on(can_save)
                .tip(tr("A system built from elements is saved with its elements in a project .json (opening it restores them). An opened system is saved as a system file"))
                .into(),
            item(
                tr("Save As… (Ctrl+Shift+S)"),
                "save as ctrl+shift+s",
                Msg::Save(true),
            )
            .on(can_save)
            .into(),
            item(
                tr("Keep the current system…"),
                "keep snapshot baseline compare",
                Msg::Board(BoardCmd::AskKeep),
            )
            .on(!self.c.d.doc.view().is_empty())
            .tip(tr("Keep the system as it is now under a name in this document and compare with it while you change the system"))
            .into(),
        ]);
        #[cfg(target_arch = "wasm32")]
        v.push(Row::Own(Own::Cloud));
        v.push(Row::Sep);
        v.push(Row::Sub(tr("Export").into(), export_rows(has)));
        v.push(Row::Sep);
        v.push(
            item(
                tr("Catalog folders…"),
                "folders settings catalogs",
                Msg::Folders,
            )
            .into(),
        );
        #[cfg(target_arch = "wasm32")]
        v.push(Row::Own(Own::Kept));
        // ブラウザ（Web 版）では閉じられないので出さない
        #[cfg(not(target_arch = "wasm32"))]
        v.extend([
            Row::Sep,
            item(tr("Quit"), "quit exit close", Msg::Quit).into(),
        ]);
        v
    }

    /// 見本: 組合せ・プロジェクト・.zmx の系の間に区切り
    fn sample_rows(&self) -> Vec<Row> {
        let group = |f: &str| {
            if f.contains("/examples/combos/") {
                0
            } else if f.ends_with(".json") {
                1
            } else {
                2
            }
        };
        let mut v = Vec::new();
        let mut last = None;
        for f in &self.c.samples {
            let g = group(f);
            if last.is_some_and(|l| l != g) {
                v.push(Row::Sep);
            }
            if last != Some(g) && g == 0 {
                v.push(Row::Head(tr(
                    "Systems built from elements (open with their elements)",
                )));
            }
            last = Some(g);
            let open = Msg::OpenFile(PathBuf::from(f));
            v.push(item(sample_name(f), "sample example", open).tip(f).into());
        }
        v
    }

    /// 最近のファイル: 親のフォルダとファイルの名前だけを 1 行で出し、フルパスはホバーで（フルパスはメニューの幅で
    /// 区切りごとに折れて縦に長くなる）
    fn recent_rows(&self) -> Vec<Row> {
        let recent = &self.c.s.recent;
        if recent.is_empty() {
            return vec![Row::Head(tr("(none)"))];
        }
        let open = |f: &String| {
            let to = Msg::OpenFile(PathBuf::from(f));
            // パレットではフルパスでも引く
            item(menus::recent_label(f), &format!("recent {f}"), to)
                .tip(f)
                .into()
        };
        let mut v: Vec<Row> = recent.iter().map(open).collect();
        v.push(Row::Sep);
        v.push(item(tr("Clear recent files"), "clear recent", Msg::ClearRecent).into());
        v
    }

    fn edit_rows(&self) -> Vec<Row> {
        let mut v: Vec<Row> = vec![
            item(tr("Undo (Ctrl+Z)"), "undo ctrl+z", Msg::Undo(true, 1))
                .on(self.c.can_undo(true))
                .into(),
            item(
                tr("Redo (Ctrl+Y)"),
                "redo ctrl+y ctrl+shift+z",
                Msg::Undo(false, 1),
            )
            .on(self.c.can_undo(false))
            .into(),
            Row::Sub(tr("History").into(), vec![Row::Own(Own::History)]),
            Row::Sep,
        ];
        for a in self.c.picked_acts() {
            if a.sep {
                v.push(Row::Sep);
            }
            let mut e = item(a.label, "selected element edit", Msg::Picked(a.act))
                .on(a.on)
                .tip(a.tip);
            if let Some(c) = a.check {
                e = e.check(c);
            }
            v.push(e.into());
        }
        v.extend([
            Row::Sep,
            item(
                record_label(self.c.rec.is_some()),
                "record operations macro",
                Msg::Record,
            )
            .tip(tr("Records the operations that change the document, to replay them later in the same order"))
            .into(),
            item(
                tr("Replay recorded operations…"),
                "replay operations macro",
                Msg::Replay,
            )
            .into(),
        ]);
        v
    }

    fn system_rows(&self) -> Vec<Row> {
        let can = self.c.d.sys.summary.is_some() || self.c.d.loc.combo_path.is_some();
        let sec = |s: Sec, words: &str| -> Row {
            item(s.name(), words, Msg::SystemSec(s)).on(can).into()
        };
        vec![
            sec(Sec::Aperture, "aperture stop f-number na"),
            sec(Sec::Fields, "fields field points angle height"),
            sec(Sec::Waves, "wavelengths wave primary light source"),
            sec(Sec::Env, "environment temperature pressure"),
            sec(Sec::Catalogs, "glass catalogs coatings"),
            sec(Sec::Detector, "detector sensor camera fit flange back"),
            sec(Sec::Other, "other aiming afocal title notes"),
            sec(Sec::Params, "parameters values"),
            Row::Sep,
            item(tr("Glasses"), "glasses glass catalog map abbe", {
                Msg::FocusKind(Kind::Glasses)
            })
            .into(),
            item(
                tr("Definitions"),
                "definitions coating filter glass substitution template",
                Msg::FocusKind(Kind::Definitions),
            )
            .into(),
            item(
                tr("Image at paraxial focus"),
                "focus image paraxial",
                Msg::FocusImage,
            )
            .on(self.c.d.loc.file.is_some() && !self.c.d.doc.view().is_empty())
            .tip(tr(
                "Set the last air gap to where a thin on-axis ray crosses the axis",
            ))
            .into(),
            item(
                tr("Make thermal states…"),
                "thermal temperature pressure states configurations zmx",
                Msg::FocusKind(Kind::Run(RunKind::Thermal)),
            )
            .on(self.c.d.sys.summary.is_some())
            .tip(tr(
                "Makes states at other temperatures and exports them as a .zmx (OpticStudio's Make Thermal)",
            ))
            .into(),
        ]
    }

    /// 解析の分類ごとの「足す」項目
    pub(super) fn analysis_groups(&self) -> impl Iterator<Item = Row> {
        use lensbench_gui_base::analyses::{group, GROUPS};
        let kinds: Vec<Kind> = (add_kinds().into_iter())
            .filter(|k| matches!(k, Kind::Analysis(_)))
            .collect();
        let of = move |g: &str| -> Vec<Row> {
            (kinds.iter())
                .filter_map(|k| match k {
                    Kind::Analysis(a) if group(&a.cmd) == g => {
                        let name = layout::analysis_label(&a.cmd);
                        let words = format!("add card panel analysis {}", a.cmd);
                        Some(item(trf("+ {}", &[&name]), &words, Msg::Add(k.clone())).into())
                    }
                    _ => None,
                })
                .collect()
        };
        (GROUPS.iter())
            .map(move |g| Row::Sub(tr(g).into(), of(g)))
            .filter(|r| !matches!(r, Row::Sub(_, v) if v.is_empty()))
    }

    fn analysis_rows(&self) -> Vec<Row> {
        let mut v: Vec<Row> = self.analysis_groups().collect();
        let has = self.c.d.sys.summary.is_some();
        v.extend([
            Row::Sep,
            item(
                tr("Recompute all open analyses"),
                "run all recompute f5",
                Msg::RunAll,
            )
            .on(has)
            .into(),
            Row::Sub(tr("Baseline").into(), self.baseline_rows()),
            Row::Sub(tr("Card sets").into(), self.set_rows()),
        ]);
        v
    }

    /// 比較の基準
    fn baseline_rows(&self) -> Vec<Row> {
        let now = &self.c.d.p.board.compare;
        let one = |name: String, c: Compare| -> Row {
            let on = *now == c;
            item(name, "baseline compare", Msg::SetCompare(c))
                .radio(on)
                .into()
        };
        let mut v = vec![
            one(tr("Before the change").into(), Compare::Before),
            one(tr("None").into(), Compare::Off),
        ];
        let docs = self.c.compare_choices().into_iter();
        v.extend(docs.map(|(id, name)| one(name, Compare::Doc(id))));
        let keeps = &self.c.d.p.board.keeps;
        if !keeps.is_empty() {
            v.push(Row::Head(tr("Kept systems")));
            v.extend((keeps.iter()).map(|k| one(k.name.clone(), Compare::Keep(k.name.clone()))));
        }
        v
    }

    /// カードのセット
    pub(super) fn set_rows(&self) -> Vec<Row> {
        let fit = fitting_set(self.c.d.doc.truth_ref());
        let has_doc = !self.c.d.doc.view().is_empty();
        let one = |name: &str, set| -> Row {
            let to = Msg::Board(BoardCmd::Apply { set, add: false });
            item(name, "card set board replace", to).into()
        };
        let mut v: Vec<Row> = (builtin_names().into_iter().zip(builtin_sets()))
            .map(|(en, s)| {
                // 合うセットは光束の名前も入ったもの
                let s = if has_doc && en == fit.name {
                    fit.clone()
                } else {
                    s
                };
                one(tr(en), s)
            })
            .collect();
        v.push(Row::Sep);
        let mine = &self.c.s.board_sets;
        v.extend(mine.iter().map(|s| one(&s.name, s.clone())));
        v.push(
            item(
                tr("Save these cards as a set…"),
                "save card set board",
                Msg::Board(BoardCmd::AskSet),
            )
            .tip(tr("Keep the cards with their settings, sizes and order under a name to use them in any document"))
            .into(),
        );
        v
    }

    fn run_rows(&self) -> Vec<Row> {
        let now = self.c.d.p.run_kind;
        let mut v: Vec<Row> = crate::run_data::kinds()
            .map(|k| {
                let tool = Kind::Run(k);
                let words = tool.tool().map_or("", |t| t.keywords);
                item(tr(k.label()), words, Msg::FocusKind(tool)).into()
            })
            .collect();
        let busy = self.c.run_busy(now);
        let name = tr(now.label());
        let (text, on) = if busy {
            (trf("■ Stop {} (F9)", &[&name]), now.stoppable())
        } else {
            let has = now == RunKind::Script || self.c.d.sys.summary.is_some();
            (trf("▶ {} (F9)", &[&name]), has)
        };
        v.extend([
            Row::Sep,
            item(text, "start stop run f9", Msg::Run(RunAct::Toggle))
                .on(on)
                .into(),
        ]);
        let runs = self.c.d.p.runs.list();
        if !runs.is_empty() {
            let past = |r: &lensbench_docedit::runs::Run<_>| -> Row {
                let label = format!("{} {}", tr(r.kind.label()), r.id);
                item(label, "run history", Msg::Run(RunAct::Show(r.id))).into()
            };
            let past = runs.iter().rev().map(past).collect();
            v.push(Row::Sub(tr("Earlier runs").into(), past));
        }
        v
    }

    fn view_rows(&self) -> Vec<Row> {
        let (s, frame) = (&self.c.s, &self.c.s.frame);
        let plane = self.c.d.ses.view_plane;
        let mut v: Vec<Row> = vec![self.space_menu(), Row::Sep, Row::Head(tr("Layout"))];
        v.extend(ViewPlane::ALL.map(|p| {
            item(p.label(), "layout plane 2d 3d unfold", Msg::Plane(p))
                .radio(plane == p)
                .into()
        }));
        v.push(
            item(
                tr("Display settings"),
                "display rays overlay states names dimensions",
                Msg::DisplaySettings,
            )
            .tip(tr(
                "Rays to draw, overlaid states, names and dimensions in the layout",
            ))
            .into(),
        );
        v.push(
            item(
                tr("Only the figure (F11)"),
                "figure layout full enlarge zoom f11",
                Msg::ZoomArea(layout::Area::Figure),
            )
            .tip(tr(
                "Enlarges the figure to the whole window, again or Esc to restore",
            ))
            .into(),
        );
        v.push(Row::Sep);
        let table = |k: Kind| -> Row {
            let t = k.tool();
            let words = t.map_or("", |t| t.keywords);
            let title = t.map_or("", |t| tr(t.title));
            item(title, words, Msg::FocusKind(k)).into()
        };
        v.push(Row::Sub(
            tr("Tables").into(),
            [
                Kind::LensData,
                Kind::MultiConfig,
                Kind::Notices,
                Kind::RunTable(RunTable::Variables),
                Kind::RunTable(RunTable::Merit),
                Kind::RunTable(RunTable::Tolerances),
                Kind::Glasses,
                Kind::Definitions,
                Kind::ReportOrder,
            ]
            .map(table)
            .into(),
        ));
        let tier = self.areas_ui.tier;
        // 小さい画面: 中央に出すもの
        v.extend(View::ALL.map(|w| {
            let e = item(
                format!("{} (F8)", super::narrow::view_name(w)),
                "layout results half small screen switch f8",
                Msg::View(w),
            );
            e.radio(tier == Tier::Mid && frame.mid_view() == w)
                .on(tier == Tier::Mid)
                .into()
        }));
        v.push(
            item(
                tr("Properties of the selected item (Alt+Enter)"),
                "settings show enter",
                Msg::Properties,
            )
            .into(),
        );
        let mut areas: Vec<Row> = Vec::new();
        // 1 区画ずつの幅の窓では、出す区画を選ぶ
        let one = (tier == Tier::One).then_some(layout::Area::ALL);
        areas.extend(one.into_iter().flatten().map(|a| {
            let on = self.areas_ui.placed.as_ref().is_some_and(|p| p.in_main(a));
            item(tr(a.name()), "area show go", Msg::FoldArea(a, false))
                .radio(on)
                .into()
        }));
        for a in layout::Area::ALL
            .into_iter()
            .filter(|a| a.foldable() && tier != Tier::One)
        {
            let open = match a {
                layout::Area::Results if tier == Tier::Mid => frame.mid_view() != View::Figure,
                a => !frame.is_folded(a),
            };
            areas.push(
                item(
                    tr(a.name()),
                    "area fold collapse open",
                    Msg::FoldArea(a, open),
                )
                .check(open)
                .on(frame.can_fold(a) || !open)
                .into(),
            );
        }
        areas.push(Row::Sep);
        areas.push(
            item(
                tr("Reset area sizes"),
                "area size reset layout",
                Msg::ResetAreas,
            )
            .into(),
        );
        v.push(Row::Sub(tr("Areas").into(), areas));
        let away = layout::Area::ALL.map(|a| {
            let on = frame.is_away(a);
            let words = "area window separate detach main back";
            item(tr(a.name()), words, Msg::AreaWindow(a, !on))
                .check(on)
                .into()
        });
        v.push(Row::Sub(tr("In a separate window").into(), away.into()));
        v.push(Row::Own(Own::Windows));
        v.push(Row::Sep);
        let theme = |m: Mode, l: &str| -> Row {
            item(l, "theme color", Msg::Theme(m))
                .radio(s.look.mode == m)
                .into()
        };
        v.push(Row::Sub(
            tr("Theme").into(),
            vec![
                theme(Mode::Dark, tr("Dark")),
                theme(Mode::Light, tr("Light")),
                theme(Mode::System, tr("Follow the OS")),
                Row::Head(tr("Accent color")),
                Row::Own(Own::Accent),
            ],
        ));
        let lang = Lang::ALL.iter().map(|&l| {
            item(l.label(), "language", Msg::Lang(l))
                .radio(s.lang == l)
                .into()
        });
        v.push(Row::Sub(tr("Language").into(), lang.collect()));
        #[cfg(not(target_arch = "wasm32"))]
        v.push(
            item(
                tr("Use the OS title bar"),
                "title bar window",
                Msg::OsTitlebar(!s.os_titlebar),
            )
            .check(s.os_titlebar)
            .tip(tr("When off, the top bar acts as the title bar (drag to move, double-click to maximize, drag edges to resize)"))
            .into(),
        );
        v.push(
            item(
                tr("Show timings"),
                "timings speed time",
                Msg::ShowTimings(!s.show_timing),
            )
            .check(s.show_timing)
            .tip(tr("Show the time to build one frame in the status bar, and on each analysis the computation time and the time from the last change to its result"))
            .into(),
        );
        v.push(Row::Own(Own::Memory));
        v
    }
}

pub(super) fn export_rows(has: bool) -> Vec<Row> {
    let one = |label: &str, words: &str, msg: Msg, tip: &str| -> Row {
        item(label, words, msg).on(has).tip(tip).into()
    };
    vec![
        one(tr("Export to .zmx…"), "write zmx export", Msg::WriteZmx, ""),
        one(
            tr("System report (HTML)…"),
            "report prescription print pdf html",
            Msg::Report,
            tr("Writes the prescription, lenses, catalog parts, cardinal points, layout and main analyses as one HTML file (print it to PDF from a browser)"),
        ),
        one(
            tr("System summary (Excel)…"),
            "excel xlsx workbook spreadsheet report summary parts list",
            Msg::ReportExcel,
            tr("Writes the system data, states, surfaces, lenses, parts list, cardinal points and analysis tables as one Excel workbook, one sheet each, values at full precision"),
        ),
        item(
            tr("Report order…"),
            "report order layout sections sheets excel customize",
            Msg::ReportOrder,
        )
        .tip(tr("Choose and order the sections of the system report and the sheets of the Excel workbook, for this document or as the app default"))
        .into(),
        one(
            tr("Element drawings (ISO 10110)…"),
            "drawing iso 10110 element asphere print",
            Msg::Drawing,
            tr("Writes an ISO 10110 drawing of each custom element (catalog parts are left out) as one HTML file: section with dimensions, surface and material table, aspheric terms and departure from the best-fit sphere"),
        ),
        one(
            tr("Export the layout…"),
            "export layout 2d 3d svg png dxf step glb stl",
            Msg::ExportLayout,
            tr("Export with the current view and overlaid states. 2D formats draw the section, 3D formats the solids"),
        ),
    ]
}

fn add_rows() -> Vec<Row> {
    let mut v: Vec<Row> = vec![
        item(
            tr("Part from the catalog…"),
            "parts catalog lens mechanics camera source",
            Msg::FocusKind(Kind::Catalog),
        )
        .tip(tr("Shows the Parts panel in the tree area"))
        .into(),
        Row::Sep,
    ];
    for (k, group) in Add::ALL {
        if group {
            v.push(Row::Sep);
        }
        let e = item(k.label(), "element insert", Msg::AddThing(k));
        v.push(e.tip(k.tip()).into());
    }
    v
}

fn help_rows() -> Vec<Row> {
    let mut v: Vec<Row> = (HELP_PAGES.iter())
        .map(|&(label, page, tip)| {
            item(tr(label), "help manual documentation", Msg::Manual(page))
                .tip(tr(tip))
                .into()
        })
        .collect();
    v.extend([
        Row::Sep,
        item(
            tr("Keyboard shortcuts (F1)"),
            "help keys shortcuts f1",
            Msg::Help,
        )
        .into(),
        Row::Sep,
        Row::Own(Own::Version),
    ]);
    v
}

/// 操作の記録の項目の文言（記録中はやめて保存する）
fn record_label(on: bool) -> &'static str {
    if on {
        tr("Stop recording and save…")
    } else {
        tr("Record operations")
    }
}

/// 見本の名前（例題のプロジェクトはファイル名、tests/refs の系はフォルダの名前）
fn sample_name(f: &str) -> String {
    let p = Path::new(f);
    let stem = p
        .file_stem()
        .map(|x| x.to_string_lossy().into_owned())
        .unwrap_or_default();
    match p.parent().and_then(|d| d.file_name()) {
        Some(d) if stem == "system" => d.to_string_lossy().into_owned(),
        _ => stem,
    }
}
