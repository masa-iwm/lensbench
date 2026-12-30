//! 「+ 行」で足せる行（描く側がメニューに並べる。欄を開いたときだけ求められるよう、段ごとに分けてある）。
//! 表にもうある行も含む（[`shown_rows`] にあれば描く側が出さない）

use super::*;

/// 足せる行と、メニューに出す名前
pub type Choices = Vec<(Item, String)>;

/// 表にある行（足した行も）
pub fn shown_rows(c: &dyn McRead, view: &View) -> Vec<Item> {
    items(c, false, &view.pinned)
}

/// 系の値（群の名前と行）
pub fn sys_rows(c: &dyn McRead) -> Vec<(&'static str, Choices)> {
    let sys = SysQ::all(c);
    [
        tr("Wavelengths"),
        tr("Aperture"),
        tr("Fields"),
        tr("Other system values"),
    ]
    .into_iter()
    .enumerate()
    .map(|(g, name)| {
        let of = sys.iter().filter(|q| q.group() == g);
        (name, of.map(|q| (Item::Sys(*q), q.label())).collect())
    })
    .collect()
}

/// 要素（id・名前・要素の値の行）。足すと系が組めなくなる行（refused）は出さない。面の値は [`faces`]・[`cb_faces`]（ロックした要素では変えられない）
pub fn elem_rows(c: &dyn McRead, refused: Refused) -> Vec<(Id, String, Choices)> {
    (c.elems().into_iter().filter(|e| e.menu))
        .map(|e| {
            let id = &e.id;
            let mut v = Vec::new();
            if e.on {
                v.push((Item::On(id.clone()), tr("ON / OFF").to_string()));
            }
            let air = Item::Air(id.clone());
            if c.airy(id) && refused(&air).is_none() {
                v.push((air, tr("Gap after").to_string()));
            }
            if e.range {
                v.push((Item::Config(id.clone()), tr("Config").to_string()));
            }
            v.extend((e.place.iter()).map(|&k| (Item::Place(id.clone(), k), PLACE[k].to_string())));
            (id.clone(), el_name(c, id), v)
        })
        .collect()
}

/// 群の ON/OFF と移動
pub fn group_rows(c: &dyn McRead) -> Choices {
    let of = |(g, id)| [Item::On(id), Item::Shift(g)];
    named(c, c.groups().into_iter().enumerate().flat_map(of))
}

/// 検出器のセンサと光源の型番
pub fn part_rows(c: &dyn McRead) -> Choices {
    let dets = c.detectors().into_iter().map(|(id, _)| Item::Sensor(id));
    let srcs = c.sources().into_iter().map(|(id, _)| Item::Source(id));
    named(c, dets.chain(srcs))
}

fn named(c: &dyn McRead, rows: impl Iterator<Item = Item>) -> Choices {
    rows.map(|it| {
        let label = it.label(c);
        (it, label)
    })
    .collect()
}

fn face(id: &str, surf: usize, field: &str, idx: Option<usize>) -> Face {
    Face {
        id: id.to_string(),
        surf,
        field: field.to_string(),
        idx,
    }
}

/// 要素 id の、今の系から読めた面の名前（番号の順。読めない要素＝OFF などと、面の値を書けない要素（[`McRead::faced`]）は空）。
/// 曲率半径は面の表と同じ符号
pub fn faces(c: &dyn McRead, id: &str, now: FaceNow, sign: FaceSign) -> Vec<String> {
    let n = if c.faced(id) { 999 } else { 0 };
    (0..n)
        .map_while(|i| now(&face(id, i, "r", None)).map(|r| (i, r)))
        .map(|(i, r)| {
            let name = trf("Surface {}", &[&(i + 1)]);
            match r.as_f64().filter(|r| r.is_finite() && *r != 0.0) {
                Some(r) => {
                    let r = r * sign(&face(id, i, "r", None));
                    format!("{name}  (r {})", lensbench_core::text::fmt_num(r))
                }
                None => name,
            }
        })
        .collect()
}

/// 要素 id の面 surf の値。要素の最後の面の厚みは要素の後の空気（[`elem_rows`] の「Gap after」）なので出さない。
/// 足すと系が組めなくなる行（refused）も出さない
pub fn face_rows_of(
    id: &str,
    surf: usize,
    surf_no: SurfNo,
    refused: Refused,
) -> Vec<(Face, String)> {
    let last = sys_faces::ends(surf_no, id, surf);
    (FACE_FIELDS.iter())
        .filter(|(f, _)| !(last && *f == "t"))
        .map(|(f, list)| (face(id, surf, f, list.then_some(0)), field_label(f, None)))
        .filter(|(f, _)| refused(&Item::Face(f.clone())).is_none())
        .collect()
}

/// 要素 id の、今の系から読めた座標ブレークの数（面の値を書けない要素は 0）
pub fn cb_count(c: &dyn McRead, id: &str, now: FaceNow) -> usize {
    let n = if c.faced(id) { 999 } else { 0 };
    (0..n)
        .take_while(|&i| now(&face(id, i, &format!("{CB_FIELD}cb"), None)).is_some())
        .count()
}

/// 要素 id の i 番目（座標ブレークだけを数えた番号）の座標ブレークの値: 無視と偏心・傾き
pub fn cb_rows_of(id: &str, i: usize) -> Vec<(Face, String)> {
    let ign = format!("{CB_FIELD}ignore");
    let label = field_label(&ign, None);
    std::iter::once((face(id, i, &ign, None), label))
        .chain(PLACE.iter().enumerate().map(|(k, name)| {
            (
                face(id, i, &format!("{CB_FIELD}cb"), Some(k)),
                name.to_string(),
            )
        }))
        .collect()
}
