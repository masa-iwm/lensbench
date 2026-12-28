//! 系のまとめの Excel のブック（[`xlsx`]）: レポートと同じ中身（build）を節ごとのシートに、値を全桁で書く。
//! 状態が 2 つ以上なら状態ごとの値のシートも

use super::*;

/// 書き出すファイルが Excel のブック（.xlsx）か（ほかは HTML）
pub fn is_xlsx(p: &std::path::Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("xlsx"))
}

/// 状態のシートに並べる構成: プロジェクトは全部の状態、.zmx は全部の構成（系ファイル・状態の無いプロジェクトは None）
pub fn states_sel(c: &crate::load::SysSpec) -> Option<crate::load::Overlay> {
    use lensbench_project::open::FileKind;
    match FileKind::of(&c.file) {
        FileKind::Project if !crate::load::state_names(c).is_empty() => {
            Some(crate::load::Overlay {
                states: Some("all".into()),
                ..Default::default()
            })
        }
        FileKind::Zmx => Some(crate::load::Overlay {
            cfgs: Some("all".into()),
            ..Default::default()
        }),
        _ => None,
    }
}

/// 状態のシートの入力: 状態（.zmx は構成）ごとの系と名前、読んだときの注意。読めなければ理由（ブックは書き、注意に回す）
pub type States = std::result::Result<crate::load::Overlaid, String>;

/// ファイルの状態（プロジェクト）・構成（.zmx）ごとの系と名前（[`xlsx`] の状態のシート。[`states_sel`]）
pub fn states_of(c: &crate::load::SysSpec) -> States {
    match states_sel(c) {
        Some(l) => crate::load::overlay_systems(c, &l).map_err(|e| e.to_string()),
        None => Ok((Vec::new(), Vec::new())),
    }
}

/// 書き出す系がどの状態か（プロジェクトの選んだ状態、.zmx の今の構成 C1 …。どちらも無ければ空）
pub fn state_label(
    s: &System,
    c: &crate::load::SysSpec,
    at: &[lensbench_project::motions::MotionPos],
) -> String {
    let st = match (&c.state, &s.configs) {
        (Some(st), _) => st.clone(),
        (None, Some(t)) if t.n > 1 => format!("C{}", t.active),
        _ => String::new(),
    };
    std::iter::once(st)
        .filter(|t| !t.is_empty())
        .chain(at.iter().map(|p| p.to_string()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// できた Excel のブック
#[derive(Debug, Clone)]
pub struct Book {
    /// .xlsx の中身
    pub bytes: Vec<u8>,
    /// 書けなかった節など（ブックの注意のシートにも書く）
    pub notes: Vec<String>,
}

/// 系のまとめを Excel のブックに（レポートと同じ中身を、表は値を全桁で）。states は状態（.zmx は構成）ごとの
/// 系と名前で、2 つ以上なら状態ごとの主な値と、状態で変わる面の値のシートを足す
pub fn xlsx(
    s: &System,
    placed: &[crate::defs::bom::BomRow],
    o: &Options,
    states: States,
) -> Result<Book> {
    use lensbench_export::xlsx::{Sheet, Style};
    let d = build(s, placed, o)?;
    let mut notes = d.notes.clone();
    let mut sheets = Vec::new();
    // 状態が 2 つ以上（か読めなかった）なら、ほかのシートがどの状態の系かを要約に書く
    let multi = states.as_ref().map_or(true, |(v, _)| v.len() > 1);

    // 節の並びのとおりにシートを（要約にシステムデータと視野・波長を足す。注意は最後に 1 枚）
    let mut states = Some(states);
    let mut sum_at: Option<usize> = None;
    let mut warn: Vec<String> = Vec::new();
    for x in &d.sections {
        match x.id.as_str() {
            // 概要: 題・ファイル・日付・版、右にレイアウトの図
            "summary" => {
                sum_at = Some(sheets.len());
                sheets.push(summary_sheet(s, placed, o, &d, multi, &mut notes));
            }
            "general" | "fields" => {
                if let Some(sum) = sum_at.map(|k| &mut sheets[k]) {
                    sum.gap();
                    sum.title(x.title.clone());
                    sheet_items(sum, &x.items);
                }
            }
            // 状態のシート（作れなければ注意に回す）
            "states" => match states.take() {
                Some(Ok((v, n))) => {
                    notes.extend(n);
                    if v.len() > 1 {
                        match states_sheet(&v) {
                            Ok(sh) => sheets.push(sh),
                            Err(e) => notes.push(format!("states: {e}")),
                        }
                    }
                }
                Some(Err(e)) => notes.push(format!("states: {e}")),
                None => {}
            },
            "notes" => {
                for it in &x.items {
                    if let Item::Notes(v) = it {
                        warn.extend(v.iter().cloned());
                    }
                }
            }
            _ => {
                if let Some(sh) = section_sheet(s, placed, x, &mut notes) {
                    sheets.push(sh);
                }
            }
        }
    }
    // 処方の注意・節の注意に、ブックを作るときの注意を足す
    warn.extend(notes[d.notes.len()..].iter().map(|w| tr(w)));
    if !warn.is_empty() {
        let mut sh = Sheet::new(tr("Notes"));
        for w in warn {
            sh.push(vec![(Val::from(super::folders::strip(&w)), Style::Plain)]);
        }
        sheets.push(sh);
    }
    Ok(Book {
        bytes: lensbench_export::xlsx::write(&sheets),
        notes,
    })
}

/// 要約のシート: 題・ファイル・日付・版（状態が 2 つ以上ならどの状態か）、右にレイアウトの図（作れなければ注意に）
fn summary_sheet(
    s: &System,
    placed: &[crate::defs::bom::BomRow],
    o: &Options,
    d: &Doc,
    multi: bool,
    notes: &mut Vec<String>,
) -> lensbench_export::xlsx::Sheet {
    use lensbench_export::xlsx::{Picture, Sheet};
    let mut sum = Sheet::new(tr("System summary"));
    sum.title(d.title.clone());
    sum.key_values(
        d.meta
            .iter()
            .map(|(k, v)| {
                if k.is_empty() {
                    ("lensbench".to_string(), Val::from(lensbench_core::VERSION))
                } else {
                    (k.clone(), Val::from(v.as_str()))
                }
            })
            .collect(),
    );
    if multi {
        let st = if o.state.is_empty() {
            tr("none")
        } else {
            o.state.clone()
        };
        sum.key_values(vec![(tr("State"), Val::from(st))]);
    }
    match layout_png(s, placed, o.layout_notes) {
        Ok((png, w, h)) => {
            // 画面で横 760 点ほどに
            let k = 760.0 / f64::from(w.max(1));
            sum.pictures.push(Picture {
                row: 0,
                col: 9,
                dx: 0,
                width: 760,
                height: (f64::from(h) * k).round() as u32,
                png,
                caption: String::new(),
            });
        }
        Err(e) => notes.push(format!("layout: {e}")),
    }
    sum
}

/// 節 1 つのシート（HTML にだけ書く図しか無い節は None）。レイアウトの節は断面図の PNG、解析の図の節は題・表と
/// 図のグラフと値の表、ほかは表（表が 1 つなら見出しの行を固定）
fn section_sheet(
    s: &System,
    placed: &[crate::defs::bom::BomRow],
    x: &Section,
    notes: &mut Vec<String>,
) -> Option<lensbench_export::xlsx::Sheet> {
    use lensbench_export::xlsx::{Picture, Sheet};
    if x.items.iter().all(|i| matches!(i, Item::Html(_))) {
        return None;
    }
    let mut sh = Sheet::new(x.title.clone());
    if let Some(Item::Layout { notes: sel, .. }) = x.items.first() {
        sh.title(x.title.clone());
        match layout_png(s, placed, *sel) {
            Ok((png, w, h)) => {
                // 画面で横 1000 点ほどに
                let k = 1000.0 / f64::from(w.max(1));
                sh.pictures.push(Picture {
                    row: 1,
                    col: 0,
                    dx: 0,
                    width: 1000,
                    height: (f64::from(h) * k).round() as u32,
                    png,
                    caption: String::new(),
                });
            }
            Err(e) => notes.push(format!("layout: {e}")),
        }
        return Some(sh);
    }
    let figs: Vec<&lensbench_analysis::figure::Figure> = x
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Figure { fig, .. } => Some(&**fig),
            _ => None,
        })
        .collect();
    if !figs.is_empty() {
        sh.title(x.title.clone());
        sheet_items(&mut sh, &x.items);
        for f in figs {
            sh.gap();
            super::figsheet::figure(&mut sh, f);
        }
        return Some(sh);
    }
    let only_table = x.items.len() == 1 && matches!(x.items[0], Item::Table { .. });
    let tables = x
        .items
        .iter()
        .filter(|i| matches!(i, Item::Table { .. }))
        .count();
    if only_table {
        sh.freeze = (1, 1);
    } else if tables != 1 {
        sh.title(x.title.clone());
    }
    // 表が 1 つなら見出しの行を固定する（上に文があればその下）
    if !only_table && tables == 1 {
        let before = x
            .items
            .iter()
            .take_while(|i| !matches!(i, Item::Table { .. }))
            .count();
        if x.items[..before].iter().all(|i| matches!(i, Item::Html(_))) {
            sh.freeze = (1, 1);
        }
    }
    sheet_items(&mut sh, &x.items);
    Some(sh)
}

/// 節の中身をシートの下へ足す（図は書かない。解析の図は [`super::figsheet`]）
fn sheet_items(sh: &mut lensbench_export::xlsx::Sheet, items: &[Item]) {
    use lensbench_export::xlsx::Style;
    let mut first = true;
    for it in items {
        if matches!(
            it,
            Item::Html(_) | Item::Figure { .. } | Item::Layout { .. }
        ) {
            continue;
        }
        if !first {
            sh.gap();
        }
        first = false;
        match it {
            Item::Kv(rows) => {
                sh.key_values(
                    rows.iter()
                        .map(|(k, v)| (k.clone(), v.val.clone()))
                        .collect(),
                );
            }
            Item::Table { head, rows, .. } => sh.table(
                head,
                rows.iter()
                    .map(|r| r.iter().map(|c| c.val.clone()).collect())
                    .collect(),
            ),
            Item::Para(t) => sh.push(vec![(Val::from(t.as_str()), Style::Plain)]),
            Item::Notes(v) => {
                for w in v {
                    sh.push(vec![(Val::from(w.as_str()), Style::Plain)]);
                }
            }
            Item::Html(_) | Item::Figure { .. } | Item::Layout { .. } => {}
        }
    }
}

/// 状態ごとの主な値（面の数・物体距離も）と、状態で値の変わる面の曲率半径・厚み・ガラス・コーニック。面の行は最初の
/// 状態と面の数がそろう状態どうしで並べ、そろわない状態の欄は空けてその旨を 1 行書く
fn states_sheet(states: &[(String, System)]) -> Result<lensbench_export::xlsx::Sheet> {
    use lensbench_export::xlsx::{Sheet, Style};
    let a = crate::analyses();
    let d = a.get("prescription").ok_or("no analysis prescription")?;
    let mut prs = Vec::new();
    for (name, s) in states {
        let t = d
            .run_typed(&Cx::new(s), &json!({}))
            .map_err(|e| format!("{name}: {e}"))?;
        let p: &PrescriptionOut = t.get().ok_or("the prescription result has another type")?;
        prs.push(p.clone());
    }
    let unit = prs.first().map(|p| p.unit.clone()).unwrap_or_default();
    let mut sh = Sheet::new(tr("States"));
    sh.freeze = (1, 1);
    let mut head = vec![(Val::from(tr("Item")), Style::Head)];
    head.extend(
        states
            .iter()
            .map(|(n, _)| (Val::from(n.as_str()), Style::Head)),
    );
    sh.push(head);
    let row = |sh: &mut Sheet, k: String, v: Vec<Val>| {
        let mut r = vec![(Val::from(k), Style::Bold)];
        r.extend(v.into_iter().map(|x| (x, Style::Plain)));
        sh.push(r);
    };
    row(
        &mut sh,
        tr("Surfaces"),
        prs.iter().map(|p| Val::from(p.general.surfaces)).collect(),
    );
    // 面 0 の厚み（物体距離。前群を動かす状態では群の移動を含む。面の数が状態で違っても並べられる）
    row(
        &mut sh,
        format!("{} [{unit}]", tr("Thickness of surface 0")),
        prs.iter()
            .map(|p| {
                p.surfaces
                    .first()
                    .map_or(Val::Empty, |x| cl(x.thickness).val)
            })
            .collect(),
    );
    type Get = fn(&PrescriptionOut) -> f64;
    // 射影方式はシステムに 1 つなので、どの状態でも同じ
    let height = (prs.first()).map_or("", |p| p.general.projection.image_height_name());
    let main: [(String, Get); 10] = [
        (format!("{} [{unit}]", tr("Effective focal length")), |p| {
            p.general.effl
        }),
        (format!("{} [{unit}]", tr("Back focal length")), |p| {
            p.general.bfl
        }),
        (format!("{} [{unit}]", tr("Total track")), |p| {
            p.general.total_track
        }),
        (tr("Image space F/#"), |p| p.general.image_fno),
        (tr("Working F/#"), |p| p.general.wfno),
        (tr("Image space NA"), |p| p.general.image_na),
        (format!("{} [{unit}]", tr("Entrance pupil diameter")), |p| {
            p.general.epd
        }),
        (format!("{} [{unit}]", tr("Exit pupil position")), |p| {
            p.general.expp
        }),
        (format!("{} [{unit}]", tr(height)), |p| {
            p.general.paraxial_image_height
        }),
        (tr("Paraxial magnification"), |p| p.general.paraxial_mag),
    ];
    for (k, f) in main {
        row(&mut sh, k, prs.iter().map(|p| cn(f(p), 7).val).collect());
    }
    // 面ごとに状態で変わる値（最初の状態と面の数がそろう状態どうし。ほかは空ける）
    let n = prs[0].surfaces.len();
    let same: Vec<bool> = prs.iter().map(|p| p.surfaces.len() == n).collect();
    let mut first = true;
    for k in 1..n {
        let col = |f: &dyn Fn(&lensbench_analysis::defs::PrescSurface) -> Val| {
            prs.iter()
                .zip(&same)
                .map(|(p, ok)| if *ok { f(&p.surfaces[k]) } else { Val::Empty })
                .collect::<Vec<_>>()
        };
        let rows: [(String, Vec<Val>); 4] = [
            (
                format!("{} [{unit}]", tr("Radius")),
                col(&|x| cn(x.radius, 7).val),
            ),
            (
                format!("{} [{unit}]", tr("Thickness")),
                col(&|x| cl(x.thickness).val),
            ),
            (tr("Glass"), col(&|x| Val::from(x.glass.as_str()))),
            (tr("Conic"), col(&|x| cn(x.conic, 6).val)),
        ];
        for (what, v) in rows {
            let mut got = v.iter().zip(&same).filter(|(_, ok)| **ok).map(|(x, _)| x);
            let v0 = got.next();
            if got.all(|x| Some(x) == v0) {
                continue;
            }
            if first {
                sh.gap();
                first = false;
            }
            row(&mut sh, format!("{} {k} {what}", tr("Surface")), v);
        }
    }
    let other: Vec<&str> = states
        .iter()
        .zip(&same)
        .filter(|(_, ok)| !**ok)
        .map(|(x, _)| x.0.as_str())
        .collect();
    if !other.is_empty() {
        sh.gap();
        sh.push(vec![(
            Val::from(tr(&format!(
                "The surfaces of {} are not compared: their number of surfaces differs from {}",
                other.join(", "),
                states[0].0
            ))),
            Style::Plain,
        )]);
    }
    Ok(sh)
}

/// レイアウト（YZ の断面、視野ごとの光線）の PNG と、その横・縦の画素
fn layout_png(
    s: &System,
    placed: &[crate::defs::bom::BomRow],
    notes: crate::layout::NoteSel,
) -> Result<(Vec<u8>, u32, u32)> {
    let (sc, o2) = layout_scene(s, placed, notes)?;
    let mut buf = Vec::new();
    d2::write_png(&mut buf, &sc, &o2).map_err(|e| e.to_string())?;
    // PNG の IHDR（8 字の印・長さ・種類の後に横・縦）
    let be = |i: usize| -> u32 {
        buf.get(i..i + 4)
            .map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };
    let (w, h) = (be(16), be(20));
    Ok((buf, w, h))
}
