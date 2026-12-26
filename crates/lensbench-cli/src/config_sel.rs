//! 重ね描き・マルチコンフィグの書き出しで並べる構成の選び方（`--cfgs`・`--states`・`--beam-paths`・`--beams`）

use clap::Args;
use lensbench_core::System;

use crate::text_out::warn_notes;
use crate::Common;

/// 重ね描き・マルチコンフィグの書き出しで並べる構成
#[derive(Args, Clone, Default)]
pub(crate) struct ConfigSel {
    /// .zmx multi-configurations (from 1, comma-separated, all for every one)
    #[arg(long)]
    pub(crate) cfgs: Option<String>,
    /// Project states (comma-separated names, all for every one)
    #[arg(long)]
    pub(crate) states: Option<String>,
    /// Beam splitter paths (comma-separated strings of T and R, all for every possible path)
    #[arg(long = "beam-paths")]
    pub(crate) paths: Option<String>,
    /// Project beams (comma-separated names, all for every beam not marked analyze: false)
    #[arg(long)]
    pub(crate) beams: Option<String>,
}

impl ConfigSel {
    pub(crate) fn overlay(&self) -> lensbench_engine::load::Overlay {
        lensbench_engine::load::Overlay {
            state_list: Vec::new(),
            cfgs: self.cfgs.clone(),
            states: self.states.clone(),
            paths: self.paths.clone(),
            beams: self.beams.clone(),
        }
    }
}

/// 重ね描きする構成の系と名前。重ね描きでなければ今の系 1 つ（名前は空）。読んだときの注意は標準エラーへ
pub(crate) fn overlay_systems(
    c: &Common,
    l: &ConfigSel,
) -> lensbench_core::Result<Vec<(String, System)>> {
    let (systems, notes) = lensbench_engine::load::overlay_systems(&c.spec(), &l.overlay())?;
    for w in notes {
        eprintln!("{}", lensbench_core::i18n::warning(&w));
    }
    Ok(systems)
}

/// .zmx に書く。構成を選ばず `--state` も無ければ、状態が 2 つ以上のプロジェクトは全部の状態を構成にする
/// （[`lensbench_engine::load::zmx_set`]）。構成の名前と、最初の構成の系を返す
pub(crate) fn write_zmx(
    c: &Common,
    l: &ConfigSel,
    out: &std::path::Path,
) -> lensbench_core::Result<(Vec<String>, System)> {
    let mut sel = l.overlay();
    let src = lensbench_project::open::Source::read(&c.file)?;
    if let Some(p) = src.project() {
        if !sel.any() && c.state.is_none() {
            let set = lensbench_engine::load::zmx_set(p, None);
            sel.state_list = set.states;
            warn_notes(set.notes);
        }
        warn_notes(p.design.zmx_notes().into_iter().map(String::from).collect());
    }
    let (systems, notes) = lensbench_engine::load::overlay_systems(&c.spec(), &sel)?;
    warn_notes(notes);
    let (names, systems): (Vec<String>, Vec<System>) = systems.into_iter().unzip();
    warn_notes(lensbench_formats::zmx_write::save_configs(
        out, &systems, &names,
    )?);
    let first = systems.into_iter().next();
    Ok((names, first.ok_or("no system to write")?))
}

/// 最適化する構成の系と、構成ごとのプロジェクトのブロックの面の範囲（変数 `ブロック:面.種類`）。構成を選ばなければ
/// 今の系 1 つ。構成ごとの状態（光束）の名前も（変数の既定の範囲を状態を当てた値から引く）。読んだときの注意は
/// 標準エラーへ
pub(crate) fn optimize_systems(c: &Common, l: &ConfigSel) -> lensbench_core::Result<OptSystems> {
    let (v, notes) = lensbench_engine::load::overlay_systems_spans(&c.spec(), &l.overlay())?;
    for w in notes {
        eprintln!("{}", lensbench_core::i18n::warning(&w));
    }
    let mut out = OptSystems::default();
    for (s, sp, st) in v {
        out.0.push(s);
        out.1.push(sp);
        out.2.push(st);
    }
    Ok(out)
}

/// [`optimize_systems`] の構成ごとの系・ブロックの面の範囲・状態の名前
pub(crate) type OptSystems = (
    Vec<System>,
    Vec<Vec<lensbench_project::BlockSpans>>,
    Vec<Option<String>>,
);
