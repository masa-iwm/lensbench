//! 状態の節: 状態ごとの主な値と、状態で変わる面の値の表（HTML と Excel が同じ物を書く）

use super::*;

/// 状態ごとの主な値（面の数・物体距離も）と、状態で値の変わる面の曲率半径・厚み・ガラス・コーニック。面の行は最初の
/// 状態と面の数がそろう状態どうしで並べ、そろわない状態の欄は空けてその旨を 1 行書く
pub(super) fn items(states: &[(String, System)]) -> Result<Vec<Item>> {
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
    let head = |first: String| -> Vec<String> {
        std::iter::once(first)
            .chain(states.iter().map(|(n, _)| n.clone()))
            .collect()
    };
    let row = |k: String, v: Vec<C>| -> Vec<C> { std::iter::once(ct(k)).chain(v).collect() };
    let mut main_rows = vec![
        row(
            tr("Surfaces"),
            prs.iter().map(|p| ci(p.general.surfaces)).collect(),
        ),
        // 面 0 の厚み（物体距離。前群を動かす状態では群の移動を含む。面の数が状態で違っても並べられる）
        row(
            format!("{} [{unit}]", tr("Thickness of surface 0")),
            prs.iter()
                .map(|p| p.surfaces.first().map_or_else(blank, |x| cl(x.thickness)))
                .collect(),
        ),
    ];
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
        main_rows.push(row(k, prs.iter().map(|p| cn(f(p), 7)).collect()));
    }
    // 面ごとに状態で変わる値（最初の状態と面の数がそろう状態どうし。ほかは空ける）
    let n = prs[0].surfaces.len();
    let same: Vec<bool> = prs.iter().map(|p| p.surfaces.len() == n).collect();
    let mut surf_rows = Vec::new();
    for k in 1..n {
        let col = |f: &dyn Fn(&lensbench_analysis::defs::PrescSurface) -> C| {
            prs.iter()
                .zip(&same)
                .map(|(p, ok)| if *ok { f(&p.surfaces[k]) } else { blank() })
                .collect::<Vec<_>>()
        };
        let rows: [(String, Vec<C>); 4] = [
            (
                format!("{} [{unit}]", tr("Radius")),
                col(&|x| cn(x.radius, 7)),
            ),
            (
                format!("{} [{unit}]", tr("Thickness")),
                col(&|x| cl(x.thickness)),
            ),
            (tr("Glass"), col(&|x| ct(x.glass.as_str()))),
            (tr("Conic"), col(&|x| cn(x.conic, 6))),
        ];
        for (what, mut v) in rows {
            let mut got = v
                .iter()
                .zip(&same)
                .filter(|(_, ok)| **ok)
                .map(|(x, _)| &x.val);
            let v0 = got.next();
            if got.all(|x| Some(x) == v0) {
                continue;
            }
            tell_apart(&mut v);
            surf_rows.push(row(format!("{} {k} {what}", tr("Surface")), v));
        }
    }
    // 状態の数だけ列が増えるので、横に流れる枠に入れる
    let wide = |head, rows| Item::Table {
        head,
        rows,
        wrap: true,
    };
    let mut out = vec![wide(head(tr("Item")), main_rows)];
    if !surf_rows.is_empty() {
        out.push(wide(head(tr("Item")), surf_rows));
    }
    let other: Vec<&str> = states
        .iter()
        .zip(&same)
        .filter(|(_, ok)| !**ok)
        .map(|(x, _)| x.0.as_str())
        .collect();
    if !other.is_empty() {
        out.push(Item::Para(tr(&format!(
            "The surfaces of {} are not compared: their number of surfaces differs from {}",
            other.join(", "),
            states[0].0
        ))));
    }
    Ok(out)
}

/// 値が違うのに見せる字が同じ欄があれば、違いの見える桁まで出す
fn tell_apart(v: &mut [C]) {
    let hidden = |v: &[C]| {
        let clash =
            |(i, a): (usize, &C)| (v[..i].iter()).any(|b| a.shown == b.shown && a.val != b.val);
        v.iter().enumerate().any(clash)
    };
    for sig in 7..=17 {
        if !hidden(v) {
            return;
        }
        for c in v.iter_mut() {
            if let Val::Num(x) = c.val {
                c.shown = num(x, sig);
            }
        }
    }
}

/// 印刷する紙（A4 の縦、余白 12 mm）に入る幅 [px]。印刷の字は 10px
const PAPER: usize = 690;

/// 字の幅の見積もり [px]（10px の字。半角は 0.62 倍とみる）と、欄の余白・線
fn text_width(s: &str) -> usize {
    let w: usize = (s.chars())
        .map(|c| if c.is_ascii() { 62 } else { 100 })
        .sum();
    w / 10 + 14
}

/// 状態の表を、紙の幅に入る列の数ごとの表に分けて縦に並べる（どの表にも最初の列を付ける）
pub(super) fn paged(items: &[Item]) -> Vec<Item> {
    let mut out = Vec::new();
    for it in items {
        let Item::Table { head, rows, wrap } = it else {
            out.push(it.clone());
            continue;
        };
        let width = |k: usize| {
            let cells = rows
                .iter()
                .filter_map(|r| r.get(k))
                .map(|c| text_width(&c.shown));
            cells.fold(text_width(&head[k]), usize::max)
        };
        let mut from = 1;
        while from < head.len() {
            let (mut to, mut w) = (from + 1, width(0) + width(from));
            while to < head.len() && w + width(to) <= PAPER {
                w += width(to);
                to += 1;
            }
            let cut = |r: &[C]| -> Vec<C> { [&r[..1], &r[from..to]].concat() };
            out.push(Item::Table {
                head: [&head[..1], &head[from..to]].concat(),
                rows: rows.iter().map(|r| cut(r)).collect(),
                wrap: *wrap,
            });
            from = to;
        }
    }
    out
}

/// 空けた欄
fn blank() -> C {
    C {
        shown: String::new(),
        val: Val::Empty,
    }
}
