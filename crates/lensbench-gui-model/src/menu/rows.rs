//! メニューの行の表

use std::path::{Path, PathBuf};

use lensbench_docedit::board::{builtin_names, builtin_sets, Compare};
use lensbench_docedit::runs::{RunKind, RunTable};
use lensbench_gui_base::analyses::{grouped, Group};
use lensbench_gui_base::colors::Mode;
use lensbench_gui_base::frame::{Area, Tier, View};
use lensbench_gui_base::i18n::{n_, tr, trf, Lang};

use super::{area_title, item, panel, space, view_name, Cmd, Export, Host, Menu, Own, Row};
use crate::add::Add;
use crate::panel::Panel;
use crate::plane::ViewPlane;
use crate::refocus::Refocus;
use crate::sections::Sec;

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

/// メニュー m の行
pub fn rows(h: &dyn Host, m: Menu) -> Vec<Row> {
    match m {
        Menu::File => file_rows(h),
        Menu::Edit => edit_rows(h),
        Menu::Add => add_rows(),
        Menu::System => system_rows(h),
        Menu::Analyses => analysis_rows(h),
        Menu::Run => run_rows(h),
        Menu::View => view_rows(h),
        Menu::Help => help_rows(),
    }
}

fn file_rows(h: &dyn Host) -> Vec<Row> {
    let mut v: Vec<Row> = vec![
        item(tr("New (Ctrl+N)"), "new clear ctrl+n", Cmd::New).into(),
        item(tr("Open… (Ctrl+O)"), "open file ctrl+o", Cmd::Open).into(),
        item(
            tr("Open in this tab…"),
            "open file tab replace",
            Cmd::OpenHere,
        )
        .tip(tr(
            "Replace the document of this tab (Open uses a new tab unless this one is empty)",
        ))
        .into(),
        item(
            tr("New from a prescription table…"),
            "new from prescription table patent paste optical bench txt",
            Cmd::FromTable,
        )
        .tip(tr(
            "Paste the tables of a patent, or open an Optical Bench text file: each zoom or focus position becomes a state",
        ))
        .into(),
        item(
            tr("Add files as states…"),
            "add files as states merge zoom positions configurations",
            Cmd::AddStates,
        )
        .on(!h.is_empty())
        .tip(tr(
            "For the same lens saved as one file per position (zoom, focus). The document gets one state per file with only the values that differ",
        ))
        .into(),
        item(
            tr("New tab (Ctrl+T)"),
            "new tab document ctrl+t",
            Cmd::NewTab,
        )
        .into(),
        item(
            tr("Close tab (Ctrl+W)"),
            "close tab document ctrl+w",
            Cmd::CloseTab,
        )
        .into(),
        item(
            tr("Close all (Ctrl+Shift+W)"),
            "close all tabs files documents ctrl+shift+w",
            Cmd::CloseAll,
        )
        .into(),
    ];
    let samples = h.samples();
    if !samples.is_empty() {
        v.push(Row::Sub(tr("Samples").into(), sample_rows(&samples)));
    }
    if let Some(l) = h.recent() {
        v.push(Row::Sub(tr("Recent files").into(), recent_rows(&l)));
    }
    v.push(
        item(tr("Reload (Ctrl+R)"), "reload ctrl+r", Cmd::Reload)
            .on(h.has_file())
            .into(),
    );
    v.push(Row::Sep);
    let can_save = can_save(h);
    let save = match h.save_to() {
        // クラウドから開いたプロジェクトは、保存でそこへ書き戻す
        Some(l) => trf("Save to {} (Ctrl+S)", &[&l]),
        None => tr("Save (Ctrl+S)").to_string(),
    };
    v.extend([
            item(save, "save ctrl+s", Cmd::Save(false))
                .on(can_save)
                .tip(tr("A system built from elements is saved with its elements in a project .json (opening it restores them). An opened system is saved as a system file"))
                .into(),
            item(
                tr("Save As… (Ctrl+Shift+S)"),
                "save as ctrl+shift+s",
                Cmd::Save(true),
            )
            .on(can_save)
            .into(),
            item(
                tr("Keep the current system…"),
                "keep snapshot baseline compare",
                Cmd::Keep,
            )
            .on(!h.is_empty())
            .tip(tr("Keep the system as it is now under a name in this document and compare with it while you change the system"))
            .into(),
        ]);
    #[cfg(target_arch = "wasm32")]
    v.push(Row::Own(Own::Cloud));
    v.push(Row::Sep);
    v.push(Row::Sub(
        tr("Export").into(),
        export_rows(h.has_system(), h.state_count()),
    ));
    v.push(Row::Sep);
    v.push(
        item(
            tr("Catalog folders…"),
            "folders settings catalogs",
            Cmd::Folders,
        )
        .into(),
    );
    #[cfg(target_arch = "wasm32")]
    v.push(Row::Own(Own::Kept));
    // ブラウザ（Web 版）では閉じられないので出さない
    #[cfg(not(target_arch = "wasm32"))]
    v.extend([
        Row::Sep,
        item(tr("Quit"), "quit exit close", Cmd::Quit).into(),
    ]);
    v
}

/// 見本: 組合せ・プロジェクト・.zmx の系の間に区切り
fn sample_rows(samples: &[String]) -> Vec<Row> {
    let group = |f: &str| {
        // 書き出した先が Windows の道なら区切りは「\\」
        if f.replace('\\', "/").contains("/examples/combos/") {
            0
        } else if f.ends_with(".json") {
            1
        } else {
            2
        }
    };
    let mut v = Vec::new();
    let mut last = None;
    for f in samples {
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
        let open = Cmd::OpenFile(PathBuf::from(f));
        v.push(item(sample_name(f), "sample example", open).tip(f).into());
    }
    v
}

/// 最近のファイル: 親のフォルダとファイルの名前だけを 1 行で出し、フルパスはホバーで（フルパスはメニューの幅で
/// 区切りごとに折れて縦に長くなる）
fn recent_rows(recent: &[String]) -> Vec<Row> {
    if recent.is_empty() {
        return vec![Row::Head(tr("(none)"))];
    }
    let open = |f: &String| {
        let to = Cmd::OpenFile(PathBuf::from(f));
        // パレットではフルパスでも引く
        item(recent_label(f), &format!("recent {f}"), to)
            .tip(f)
            .into()
    };
    let mut v: Vec<Row> = recent.iter().map(open).collect();
    v.push(Row::Sep);
    v.push(item(tr("Clear recent files"), "clear recent", Cmd::ClearRecent).into());
    v
}

fn edit_rows(h: &dyn Host) -> Vec<Row> {
    let mut v: Vec<Row> = vec![
        item(tr("Undo (Ctrl+Z)"), "undo ctrl+z", Cmd::Undo(true, 1))
            .on(h.can_undo(true))
            .into(),
        item(
            tr("Redo (Ctrl+Y)"),
            "redo ctrl+y ctrl+shift+z",
            Cmd::Undo(false, 1),
        )
        .on(h.can_undo(false))
        .into(),
        Row::Sub(tr("History").into(), vec![Row::Own(Own::History)]),
        Row::Sep,
    ];
    for a in h.picked_acts() {
        if a.sep {
            v.push(Row::Sep);
        }
        let mut e = item(a.label, "selected element edit", Cmd::Picked(a.act))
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
                record_label(h.recording()),
                "record operations macro",
                Cmd::Record,
            )
            .tip(tr("Records the operations that change the document, to replay them later in the same order"))
            .into(),
        ]);
    if h.recording() {
        let words = "record operations macro cancel";
        v.push(item(tr("Discard the recording"), words, Cmd::DropRecord).into());
    }
    v.push(
        item(
            tr("Replay recorded operations…"),
            "replay operations macro",
            Cmd::Replay,
        )
        .into(),
    );
    v
}

fn system_rows(h: &dyn Host) -> Vec<Row> {
    let can = h.has_system() || h.has_combination();
    let sec =
        |s: Sec, words: &str| -> Row { item(s.name(), words, Cmd::Section(s)).on(can).into() };
    let focus = |how: Refocus, words: &str| -> Row {
        let words = format!("{words} {}", tr("focusing"));
        item(how.label(), &words, Cmd::FocusImage(how))
            .on(h.can_refocus())
            .tip(how.tip())
            .into()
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
            item(
                tr("Glasses"),
                "glasses glass catalog map abbe",
                Cmd::Show(Panel::Glasses),
            )
            .into(),
            item(
                tr("Definitions"),
                "definitions coating filter glass substitution template",
                Cmd::Show(Panel::Definitions),
            )
            .into(),
            focus(Refocus::Asked, "focus image paraxial"),
            focus(
                Refocus::Spot,
                "focus image smallest best spot rms quick focus",
            ),
            item(
                tr("Make thermal states…"),
                "thermal temperature pressure states configurations zmx",
                Cmd::Show(Panel::Run(RunKind::Thermal)),
            )
            .on(h.has_system())
            .tip(tr(
                "Makes states at other temperatures and exports them as a .zmx (OpticStudio's Make Thermal)",
            ))
            .into(),
        ]
}

/// ボードに足せる解析の群（実行で回す解析は除く。カードは実行の結果から足す）。q を打っていれば絞る。メニュー「解析」と
/// 「＋ カードを足す」が同じ群・同じ順になるように、どちらもここから作る
pub fn card_groups(mut all: Vec<(&'static str, &'static str)>, q: &str) -> Vec<Group> {
    all.retain(|a| RunKind::of_analysis(a.0).is_none());
    grouped(&all, q)
}

/// 焦点距離に関わる項目に足す、探すときの語（英語と今の言語）
pub(super) fn focal_words() -> String {
    format!(" focal length {}", tr("Focal length"))
}

/// 解析の分類ごとの「足す」項目
pub(super) fn analysis_groups(h: &dyn Host) -> Vec<Row> {
    let row = |(cmd, name): (&str, &'static str)| -> Row {
        let mut words = format!("add card panel analysis {cmd}");
        // 名前に無いが、焦点距離を見る解析
        if matches!(cmd, "info" | "cardinal" | "state-compare" | "motion-curve") {
            words += &focal_words();
        }
        item(trf("+ {}", &[&tr(name)]), &words, Cmd::Card(cmd.into())).into()
    };
    (card_groups(h.analyses(), "").into_iter())
        .map(|(g, all)| Row::Sub(tr(g).into(), all.into_iter().map(row).collect()))
        .collect()
}

fn analysis_rows(h: &dyn Host) -> Vec<Row> {
    let mut v: Vec<Row> = analysis_groups(h);
    let has = h.has_system();
    v.extend([
        Row::Sep,
        item(
            tr("Recompute all open analyses"),
            "run all recompute f5",
            Cmd::Recompute,
        )
        .on(has)
        .into(),
        Row::Sub(tr("Baseline").into(), baseline_rows(h)),
        Row::Sub(tr("Card sets").into(), set_rows(h)),
    ]);
    v
}

/// 比較の基準
fn baseline_rows(h: &dyn Host) -> Vec<Row> {
    let now = h.compare();
    let one = |name: String, c: Compare| -> Row {
        let on = now == c;
        item(name, "baseline compare", Cmd::Compare(c))
            .radio(on)
            .into()
    };
    let mut v = vec![
        one(tr("Before the change").into(), Compare::Before),
        one(tr("None").into(), Compare::Off),
    ];
    let docs = h.docs().into_iter();
    v.extend(docs.map(|(id, name)| one(name, Compare::Doc(id))));
    let keeps = h.keeps();
    if !keeps.is_empty() {
        v.push(Row::Head(tr("Kept systems")));
        v.extend((keeps.iter()).map(|k| one(k.clone(), Compare::Keep(k.clone()))));
        v.push(Row::Sep);
        v.extend(keeps.into_iter().map(|k| -> Row {
            item(
                trf("Go back to {}", &[&k]),
                "restore kept system baseline",
                Cmd::RestoreKeep(k),
            )
            .tip(tr(
                "Put this kept system back into the document (one step of undo)",
            ))
            .into()
        }));
    }
    v
}

/// カードのセット
pub(super) fn set_rows(h: &dyn Host) -> Vec<Row> {
    let fit = h.fitting_set();
    let one =
        |name: &str, set| -> Row { item(name, "card set board replace", Cmd::UseSet(set)).into() };
    let mut v: Vec<Row> = (builtin_names().into_iter().zip(builtin_sets()))
        .map(|(en, s)| {
            // 合うセットは光束の名前も入ったもの
            let fit = fit.as_ref().filter(|f| f.name == en);
            one(tr(en), fit.cloned().unwrap_or(s))
        })
        .collect();
    v.push(Row::Sep);
    v.extend(h.sets().iter().map(|s| one(&s.name, s.clone())));
    v.push(
            item(
                tr("Save these cards as a set…"),
                "save card set board",
                Cmd::SaveSet,
            )
            .tip(tr("Keep the cards with their settings, sizes and order under a name to use them in any document"))
            .into(),
        );
    v
}

fn run_rows(h: &dyn Host) -> Vec<Row> {
    let now = h.run_kind();
    let mut v: Vec<Row> = run_kinds().map(|k| panel(Panel::Run(k)).into()).collect();
    let busy = h.run_busy();
    let name = tr(now.label());
    let (text, on) = if busy {
        (trf("■ Stop {} (F9)", &[&name]), true)
    } else {
        let has = now == RunKind::Script || h.has_system();
        (trf("▶ {} (F9)", &[&name]), has)
    };
    v.extend([
        Row::Sep,
        item(text, "start stop run f9", Cmd::RunToggle)
            .on(on)
            .into(),
    ]);
    let runs = h.runs();
    if !runs.is_empty() {
        let past = |&(k, id): &(RunKind, u64)| -> Row {
            let label = format!("{} {id}", tr(k.label()));
            item(label, "run history", Cmd::RunShow(id)).into()
        };
        let past = runs.iter().rev().map(past).collect();
        v.push(Row::Sub(tr("Earlier runs").into(), past));
    }
    v
}

/// 開いている文書の一覧と、次・前のタブ（「表示」のメニューと、文書のタブの端の「▾」）
pub fn doc_rows(h: &dyn Host) -> Vec<Row> {
    let docs = h.open_docs();
    let several = docs.len() > 1;
    let one = |d: super::OpenDoc| -> Row {
        let words = "go switch document tab file";
        item(d.text, words, Cmd::GoTab(d.id)).here(d.now).into()
    };
    let mut v: Vec<Row> = docs.into_iter().map(one).collect();
    v.push(Row::Sep);
    for (label, back) in [
        (tr("Next tab (Ctrl+Tab)"), false),
        (tr("Previous tab (Ctrl+Shift+Tab)"), true),
    ] {
        let words = "next previous tab document ctrl+tab";
        v.push(item(label, words, Cmd::CycleTab(back)).on(several).into());
    }
    v
}

fn view_rows(h: &dyn Host) -> Vec<Row> {
    let (frame, tier) = (h.frame(), h.tier());
    let plane = h.plane();
    let mut v: Vec<Row> = vec![space::menu(h), Row::Sep, Row::Head(tr("Layout"))];
    v.extend(ViewPlane::ALL.map(|p| {
        item(p.label(), "layout plane 2d 3d unfold", Cmd::Plane(p))
            .radio(plane == p)
            .into()
    }));
    v.push(
        item(
            tr("Display settings"),
            "display rays overlay states names dimensions",
            Cmd::DisplaySettings,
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
            Cmd::Zoom(Area::Figure),
        )
        .tip(tr(
            "Enlarges the figure to the whole window, again or Esc to restore",
        ))
        .into(),
    );
    v.push(Row::Sep);
    v.push(Row::Sub(
        tr("Tables").into(),
        [
            Panel::LensData,
            Panel::MultiConfig,
            Panel::Notices,
            Panel::RunTable(RunTable::Variables),
            Panel::RunTable(RunTable::Merit),
            Panel::RunTable(RunTable::Tolerances),
            Panel::Glasses,
            Panel::Definitions,
            Panel::ReportOrder,
        ]
        .map(|p| panel(p).into())
        .into(),
    ));
    // 小さい画面: 中央に出すもの
    v.extend(View::ALL.map(|w| {
        let e = item(
            format!("{} (F8)", view_name(w)),
            "layout results half small screen switch f8",
            Cmd::View(w),
        );
        e.radio(tier == Tier::Mid && frame.mid_view() == w)
            .on(tier == Tier::Mid)
            .into()
    }));
    v.push(
        item(
            tr("Properties of the selected item (Alt+Enter)"),
            "settings show enter",
            Cmd::Properties,
        )
        .into(),
    );
    let mut areas: Vec<Row> = Vec::new();
    // 1 区画ずつの幅の窓では、出す区画を選ぶ
    let one = (tier == Tier::One).then_some(Area::ALL);
    areas.extend(one.into_iter().flatten().map(|a| {
        let on = h.in_main(a);
        item(
            area_title(a, h.space()),
            "area show go",
            Cmd::Fold(a, false),
        )
        .radio(on)
        .into()
    }));
    for a in Area::ALL
        .into_iter()
        .filter(|a| a.foldable() && tier != Tier::One)
    {
        let open = match a {
            Area::Results if tier == Tier::Mid => frame.mid_view() != View::Figure,
            a => !frame.is_folded(a),
        };
        areas.push(
            item(
                area_title(a, h.space()),
                "area fold collapse open",
                Cmd::Fold(a, open),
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
            Cmd::ResetAreas,
        )
        .into(),
    );
    v.push(Row::Sub(tr("Areas").into(), areas));
    let away = Area::ALL.map(|a| {
        let on = frame.is_away(a);
        let words = "area window separate detach main back";
        item(area_title(a, h.space()), words, Cmd::Away(a, !on))
            .check(on)
            .into()
    });
    v.push(Row::Sub(tr("In a separate window").into(), away.into()));
    v.push(Row::Sub(tr("Open documents").into(), doc_rows(h)));
    v.push(Row::Own(Own::Windows));
    v.push(Row::Sep);
    let (mode, lang) = (h.mode(), h.lang());
    let theme = |m: Mode, l: &str| -> Row {
        item(l, "theme color", Cmd::Theme(m))
            .radio(mode == m)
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
    let langs = Lang::ALL.iter().map(|&l| {
        item(l.label(), "language", Cmd::Lang(l))
            .radio(lang == l)
            .into()
    });
    v.push(Row::Sub(tr("Language").into(), langs.collect()));
    #[cfg(not(target_arch = "wasm32"))]
        v.push(
            item(
                tr("Use the OS title bar"),
                "title bar window",
                Cmd::OsTitlebar(!h.os_titlebar()),
            )
            .check(h.os_titlebar())
            .tip(tr("When off, the top bar acts as the title bar (drag to move, double-click to maximize, drag edges to resize)"))
            .into(),
        );
    v.push(
            item(
                tr("Show timings"),
                "timings speed time",
                Cmd::ShowTimings(!h.show_timings()),
            )
            .check(h.show_timings())
            .tip(tr("Show the time to build one frame in the status bar, and on each analysis the computation time and the time from the last change to its result"))
            .into(),
        );
    v.push(Row::Own(Own::Memory));
    v
}

/// 書き出しの行。has は計算できる系があるか、states は文書の状態の数
pub(super) fn export_rows(has: bool, states: usize) -> Vec<Row> {
    let one = |label: &str, words: &str, cmd: Cmd, tip: &str| -> Row {
        item(label, words, cmd).on(has).tip(tip).into()
    };
    let many = states > 1;
    let mut v = vec![one(
        tr("Export to .zmx…"),
        "write zmx export states configurations",
        Cmd::Export(Export::Zmx),
        if many {
            tr("Writes every state as a configuration of one .zmx (the multi-configuration table)")
        } else {
            ""
        },
    )];
    if many {
        v.push(one(
            tr("Export the current state to .zmx…"),
            "write zmx export state configuration",
            Cmd::Export(Export::ZmxState),
            tr("Writes only the state shown now as a .zmx with one configuration"),
        ));
    }
    v.extend([
        one(
            tr("System report (HTML)…"),
            "report prescription print pdf html",
            Cmd::Export(Export::Report),
            tr("Writes the prescription, lenses, catalog parts, cardinal points, layout and main analyses as one HTML file (print it to PDF from a browser)"),
        ),
        one(
            tr("System summary (Excel)…"),
            "excel xlsx workbook spreadsheet report summary parts list",
            Cmd::Export(Export::Excel),
            tr("Writes the system data, states, surfaces, lenses, parts list, cardinal points and analysis tables as one Excel workbook, one sheet each, values at full precision"),
        ),
        item(
            tr("Report order…"),
            "report order layout sections sheets excel customize",
            Cmd::Show(Panel::ReportOrder),
        )
        .tip(tr("Choose and order the sections of the system report and the sheets of the Excel workbook, for this document or as the app default"))
        .into(),
        one(
            tr("Element drawings (ISO 10110)…"),
            "drawing iso 10110 element asphere print",
            Cmd::Export(Export::Drawings),
            tr("Writes an ISO 10110 drawing of each custom element (catalog parts are left out) as one HTML file: section with dimensions, surface and material table, aspheric terms and departure from the best-fit sphere"),
        ),
        one(
            tr("Export the layout…"),
            "export layout 2d 3d svg png dxf step glb stl",
            Cmd::Export(Export::Layout),
            tr("Export with the current view and overlaid states. 2D formats draw the section, 3D formats the solids"),
        ),
    ]);
    v
}

fn add_rows() -> Vec<Row> {
    let mut v: Vec<Row> = vec![
        item(
            tr("Part from the catalog…"),
            "parts catalog lens mechanics camera source",
            Cmd::Show(Panel::Catalog),
        )
        .tip(tr("Shows the Parts panel in the tree area"))
        .into(),
        Row::Sep,
    ];
    for (k, sep) in Add::ALL {
        if sep {
            v.push(Row::Sep);
        }
        let e = item(k.label(), "element insert", Cmd::Add(k));
        v.push(e.tip(k.tip()).into());
    }
    v
}

fn help_rows() -> Vec<Row> {
    let mut v: Vec<Row> = (HELP_PAGES.iter())
        .map(|&(label, page, tip)| {
            item(tr(label), "help manual documentation", Cmd::Manual(page))
                .tip(tr(tip))
                .into()
        })
        .collect();
    v.extend([
        Row::Sep,
        item(
            tr("Keyboard shortcuts (F1)"),
            "help keys shortcuts f1",
            Cmd::Keys,
        )
        .into(),
        Row::Sep,
        Row::Own(Own::Version),
    ]);
    v
}

/// 保存できるか（系のファイルを開いているか、要素か変えた設定があるか）
pub fn can_save(h: &dyn Host) -> bool {
    h.has_file() || !h.is_new()
}

/// この版で回せる実行の種類（並べる順。スクリプトはアプリ版だけ）
pub fn run_kinds() -> impl Iterator<Item = RunKind> {
    (RunKind::ALL.into_iter())
        .filter(|k| *k != RunKind::Script || cfg!(not(target_arch = "wasm32")))
}

/// 最近のファイルの欄の文字: 親のフォルダとファイルの名前（`A0\system.zmx`）。区切りは `/` と `\` のどちらでも
/// （Windows のパスを別の OS で読んでも）、元の区切りのまま出す。上にまだフォルダがあれば前に `…`
pub fn recent_label(f: &str) -> String {
    let parts: Vec<&str> = f.split(['/', '\\']).filter(|x| !x.is_empty()).collect();
    if parts.len() <= 2 {
        return f.to_string();
    }
    let n = parts.len();
    let sep = if f.contains('\\') { '\\' } else { '/' };
    format!("…{sep}{}{sep}{}", parts[n - 2], parts[n - 1])
}

/// 操作の記録を始めた知らせ。やめ方は、メニューとパレットに出ている項目の名前で言う
pub fn record_started() -> String {
    trf(
        "Recording operations (choose \"{}\" to stop)",
        &[&record_label(true)],
    )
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
