//! システムを書き出すファイルの形式と、読んでいるファイルを書き出しで壊さないための確かめ。
//!
//! 計算の前に確かめる（[`Cmd::check_outputs`]）。長い計算の後で断ると結果が失われる。

use std::path::{Path, PathBuf};

use lensbench_core::System;
use lensbench_formats::zmx::merit::MeritRow;
use lensbench_formats::zmx_write;
use lensbench_project::open::{is_json, keep_project, same_file, FileKind};
use lensbench_project::sysfile;

use crate::error::AppError;
use crate::text_out::warn_notes;
use crate::Cmd;

/// 拡張子が .zmx か（大文字小文字を区別しない）
pub(crate) fn is_zmx(p: &Path) -> bool {
    p.extension().is_some_and(|x| x.eq_ignore_ascii_case("zmx"))
}

/// システムを、拡張子の形式（.json はシステムファイル、.zmx は .zmx）で書く。`merit` は .zmx のメリットファンクションの行。
/// 書けなかったものは標準エラーへ
pub(crate) fn write_system(out: &Path, s: &System, merit: &[MeritRow]) -> Result<(), AppError> {
    check_extension(out)?;
    let notes = if is_zmx(out) {
        zmx_write::save_with_merit(out, s, merit)?
    } else {
        sysfile::save(out, s)?;
        sysfile::save_notes(s)
    };
    warn_notes(notes);
    Ok(())
}

/// 熱の構成を [`write_system`] と同じく書く（.zmx では構成に温度の題名を付ける）
pub(crate) fn write_thermal(
    out: &Path,
    t: &lensbench_core::thermal::Thermal,
) -> Result<(), AppError> {
    if !is_zmx(out) {
        return write_system(out, &t.system, &[]);
    }
    warn_notes(zmx_write::save_titled(out, &t.system, &t.names)?);
    Ok(())
}

/// システムの書き出し先の拡張子は .json か .zmx
fn check_extension(out: &Path) -> Result<(), AppError> {
    if is_zmx(out) || is_json(out) {
        return Ok(());
    }
    Err(AppError::usage(format!(
        "--out {}: write a .json or .zmx file",
        out.display()
    )))
}

/// 書き出し先が .zmx だけのコマンド
fn check_zmx(out: &Path) -> Result<(), AppError> {
    if is_zmx(out) {
        return Ok(());
    }
    Err(AppError::usage(format!(
        "--out {}: write a .zmx file",
        out.display()
    )))
}

/// 読んでいるファイルの上に、結果や図など別の形のものを書かない
fn keep_input(input: &Path, out: &Path) -> Result<(), AppError> {
    if same_file(input, out) {
        return Err(AppError::usage(format!(
            "{} is the file being read; write to another file",
            out.display()
        )));
    }
    Ok(())
}

impl Cmd {
    /// 書き出し先が、書けない形式の名前や、読んでいるファイルでないことを確かめる。プロジェクトをプロジェクトとして書く
    /// `--write`（swap・motion・focus-curve）は入力と同じでよい
    pub(crate) fn check_outputs(&self) -> Result<(), AppError> {
        let system = |input: &Path, out: &Path| {
            check_extension(out)?;
            keep_project(input, out).map_err(|x| AppError::usage_of(x.base().clone()))
        };
        let mut others: Vec<&Path> = Vec::new();
        let input: &Path = match self {
            Cmd::Convert { c, out } => {
                system(&c.file, out)?;
                &c.file
            }
            Cmd::MakeThermal(a) => {
                system(&a.c.file, &a.out)?;
                &a.c.file
            }
            Cmd::Zmx { c, out, .. } => {
                check_zmx(out)?;
                &c.file
            }
            Cmd::Optimize(a) => {
                a.out.iter().try_for_each(|o| system(&a.c.file, o))?;
                others.extend(a.c.save.as_deref());
                &a.c.file
            }
            Cmd::Tolerance {
                c,
                out,
                comp_csv,
                results,
                ..
            } => {
                out.iter().try_for_each(|o| system(&c.file, o))?;
                others.extend(
                    [&c.save, comp_csv, results]
                        .into_iter()
                        .flatten()
                        .map(|p| &**p),
                );
                &c.file
            }
            Cmd::ZmxBeams { c, out, .. } => {
                others.push(out);
                &c.file
            }
            Cmd::Layout { c, out, .. } => {
                others.extend(out.iter().map(|p| &**p));
                others.extend(c.save.as_deref());
                &c.file
            }
            Cmd::Report(a) => {
                others.push(&a.out);
                &a.c.file
            }
            Cmd::Drawing(a) => {
                others.push(&a.out);
                &a.c.file
            }
            Cmd::Zoom(a) => {
                others.extend(a.save.as_deref());
                &a.file
            }
            Cmd::Swap(a) => {
                others.extend([&a.out, &a.save].into_iter().flatten().map(|p| &**p));
                &a.file
            }
            Cmd::FromTable(a) => {
                others.push(&a.out);
                &a.file
            }
            Cmd::MergeStates(a) => {
                // 書くのはプロジェクト。プロジェクトの上には書ける
                let not_project = |f: &&std::path::PathBuf| FileKind::of(f) != FileKind::Project;
                return (a.files.iter().filter(not_project))
                    .try_for_each(|f| keep_input(f, &a.out));
            }
            Cmd::Analysis(a) => {
                others.extend(a.c.save.as_deref());
                let all = lensbench_engine::analyses();
                let params = all.get(&a.name).map(|d| d.params()).unwrap_or_default();
                for p in params.iter().filter(|p| p.write) {
                    let Some(out) = a.params[&p.name].as_str().map(Path::new) else {
                        continue;
                    };
                    // elements は組み直したシステムを .zmx に書く
                    if a.name == "elements" {
                        check_zmx(out)?;
                    } else {
                        others.push(out);
                    }
                }
                return others.iter().try_for_each(|o| keep_input(&a.c.file, o));
            }
            _ => return Ok(()),
        };
        others.iter().try_for_each(|o| keep_input(input, o))
    }
}

/// レイアウトの書き出し先ごとの形式（拡張子から）
pub(crate) fn layout_formats(
    out: &[PathBuf],
) -> Result<Vec<lensbench_export::LayoutFormat>, AppError> {
    out.iter()
        .map(|p| {
            lensbench_export::LayoutFormat::from_path(p).ok_or_else(|| {
                AppError::usage(format!(
                    "{}: the extension must be svg, png, dxf, gltf, glb, obj, stl, step or stp",
                    p.display()
                ))
            })
        })
        .collect()
}
