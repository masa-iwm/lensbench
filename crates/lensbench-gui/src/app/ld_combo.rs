//! 組合せの系のレンズデータの表: 変えられないセルの理由と、面の上書きのあるセル（印と個別に外す、文書モデル）

use super::*;

pub(super) fn read_only(
    rows: &[lens_data::Row],
    spans: &[Option<[usize; 2]>],
    view: &lensbench_docedit::doc_view::DocView,
    lead: bool,
    j: usize,
    col: lens_data::Col,
) -> Option<String> {
    use lens_data::Col;
    let img = rows.len().saturating_sub(1);
    if j == 0 || j >= img {
        return end_read_only(j == 0, col);
    }
    let Some(k) = spans
        .iter()
        .position(|s| s.is_some_and(|s| s[0] <= j && j <= s[1]))
    else {
        if lead && rows[j].stop && col == Col::T {
            return None;
        }
        return Some(tr("Surface outside the combination elements (only the thickness of the leading stop can be changed)").into());
    };
    if col == Col::T && spans[k].is_some_and(|s| s[1] == j) {
        if let Some(why) = gap_fixed(view, k) {
            return Some(why);
        }
    }
    if view.kind(k) == combo::ElemKind::Splitter {
        return Some(tr("Set the BS in the element settings").into());
    }
    let end = spans[k].map(|s| s[1]).unwrap_or(j);
    if col == Col::T && j == end {
        return None;
    }
    if matches!(view.kind(k), combo::ElemKind::Prism | combo::ElemKind::Raw) {
        return Some(tr("This value cannot be changed here").into());
    }
    if rows[j].is_cb() {
        return Some(tr("Set decenter and tilt in the element settings").into());
    }
    None
}

/// 要素 k の後の間隔を変えられない理由（位置ごとのロック）
pub(super) fn gap_fixed(view: &lensbench_docedit::doc_view::DocView, k: usize) -> Option<String> {
    (view.fixed(k))
        .then(|| tr("The gap after an element locked with its position cannot change").into())
}

/// 物体面（object）・像面の行の列 col を変えられない理由（プロジェクトの `object`・`image` に書けない値）。
/// 物体面の厚さは物体距離、材料は物体空間の媒質
pub(super) fn end_read_only(object: bool, col: lens_data::Col) -> Option<String> {
    use lens_data::Col;
    match col {
        Col::Type | Col::Comment | Col::R | Col::Conic | Col::Semi | Col::Par(_) => None,
        Col::T | Col::Material if object => None,
        Col::T | Col::Material => {
            Some(tr("The image surface has no thickness or medium after it").into())
        }
        Col::Coating | Col::Chip | Col::Mech => Some(
            tr("Coatings, chip zones and mechanical radii are not used on the object and image surfaces")
                .into(),
        ),
    }
}

/// 列 col の値の上書きの名前（面の上書き `edits` の field。パラメータの列は面タイプのパラメータの全部）
pub(super) fn override_fields(col: lens_data::Col) -> &'static [&'static str] {
    use lens_data::Col;
    match col {
        Col::Type => &["type"],
        Col::Comment => &["comment"],
        Col::R => &["r", "c"],
        Col::T => &["t"],
        Col::Material => &["material"],
        Col::Coating => &["coating"],
        Col::Semi => &["semi", "semi_auto"],
        Col::Chip => &["chip"],
        Col::Mech => &["mech", "mech_auto"],
        Col::Conic => &["k"],
        Col::Par(_) => &["asph", "cx", "focal", "jones", "cb", "cb_order"],
    }
}

/// レイアウト図の寸法のうち、系の厚みがソルブ・ピックアップで決まるもの（要素 g の後の空気は要素の最後の面の厚み、
/// 先頭に自動で置く絞りから最初の要素までは絞りの面の厚み。レンズデータの表で変えられないのと同じ）
pub(super) fn solved_gaps(
    rows: &[lens_data::Row],
    spans: &[Option<[usize; 2]>],
    view: &lensbench_docedit::doc_view::DocView,
    lead: bool,
) -> Vec<combo::SolvedGap> {
    let at = |gap: usize, j: usize| {
        let r = rows.get(j)?;
        let (mark, what) = lens_data::Col::T.solved(r)?;
        Some(combo::SolvedGap {
            gap,
            value: r.t,
            mark,
            what,
        })
    };
    let mut out: Vec<combo::SolvedGap> = spans
        .iter()
        .enumerate()
        .filter(|(k, _)| *k < view.len() && view.kind(*k) != combo::ElemKind::Splitter)
        .filter_map(|(k, sp)| at(k, (*sp)?[1]))
        .collect();
    if lead {
        let inside = |j: usize| spans.iter().flatten().any(|s| s[0] <= j && j <= s[1]);
        if let Some(j) = rows.iter().position(|r| r.stop).filter(|&j| !inside(j)) {
            out.extend(at(combo::STOP_GAP, j));
        }
    }
    out
}

impl Core {
    /// 今の組合せの系で、ソルブ・ピックアップで厚みが決まる寸法（[`solved_gaps`]）
    pub(super) fn solved_gaps(&self) -> Vec<combo::SolvedGap> {
        let view = self.d.doc.view();
        let live = view.span_ids();
        let spans = lens_data::elem_spans(
            &live,
            &self.d.sys.elem_blocks,
            view.lead_stop,
            &self.d.sys.ld_rows,
        );
        solved_gaps(&self.d.sys.ld_rows, &spans, &view, view.lead_stop)
    }
}

/// 面の値 key がソルブ・ピックアップで決まっていれば、変えられない理由（開いた系で serve が断るのと同じ。
/// 組合せでは上書きを入れると系の作り直しが誤りで止まるか、ソルブが値を戻してしまう）
pub(super) fn solved_reason(row: &lens_data::Row, key: &str) -> Option<String> {
    use lens_data::Col;
    let col = match key {
        "t" => Col::T,
        "r" | "c" => Col::R,
        "semi" => Col::Semi,
        "k" => Col::Conic,
        "material" => Col::Material,
        "coating" => Col::Coating,
        _ => return None,
    };
    let (_, what) = col.solved(row)?;
    Some(trf(
        "{} decides this value. Remove it first (right-click the cell)",
        &[&what],
    ))
}

/// 面の表の行 r の面の値 field（面の上書きの JSON の形。平面の曲率半径は inf）。マルチコンフィグの表の面の行の基本の値
pub(crate) fn face_value(r: &lens_data::Row, field: &str) -> Option<Value> {
    Some(match field {
        "r" if r.r == 0.0 || !r.r.is_finite() => json!({ "$f": "inf" }),
        "r" => json!(r.r),
        "t" if r.t.is_finite() => json!(r.t),
        "t" => json!({ "$f": if r.t > 0.0 { "inf" } else { "-inf" } }),
        "k" => json!(r.k),
        "semi" => json!(r.semi),
        "ignore" => json!(r.ignore),
        "material" => json!(r.material),
        "coating" => json!(r.coating),
        "comment" => json!(r.comment),
        "asph" => json!(r.asph),
        "cb" => json!(r.cb),
        "aperture" => r.aperture.clone(),
        _ => return None,
    })
}

/// 組合せの系の面 j の要素と、要素の面の番号（座標ブレークを除く）
pub(super) fn face_of(
    rows: &[lens_data::Row],
    spans: &[Option<[usize; 2]>],
    j: usize,
) -> Option<(usize, usize)> {
    let k = spans
        .iter()
        .position(|s| s.is_some_and(|s| s[0] <= j && j <= s[1]))?;
    let a = spans[k]?[0];
    if !rows.get(j).is_some_and(|r| !r.is_cb()) {
        return None;
    }
    Some((k, (a..j).filter(|&i| !rows[i].is_cb()).count()))
}

pub(super) use lensbench_docedit::face_edit::PassRow;

/// 面 j の列 col に面の上書きがあるか（組合せの系）
pub(super) fn overridden(
    rows: &[lens_data::Row],
    spans: &[Option<[usize; 2]>],
    edits: &dyn Fn(usize) -> Vec<combo::SurfEdit>,
    j: usize,
    col: lens_data::Col,
) -> bool {
    let Some((k, i)) = face_of(rows, spans, j) else {
        return false;
    };
    let names = override_fields(col);
    edits(k)
        .iter()
        .any(|e| e.surface == i && names.contains(&e.field.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lens_data::{Col, Row};
    use lensbench_docedit::elem::prelude::*;

    #[test]
    fn override_marks_skip_cb_rows() {
        let row = |t: &str| Row {
            typ: t.into(),
            ..Default::default()
        };
        // 物体・要素（面・CB・面）・像
        let rows = vec![
            row("STANDARD"),
            row("STANDARD"),
            row("COORDBRK"),
            row("STANDARD"),
            row("STANDARD"),
        ];
        let spans = vec![Some([1, 3])];
        let mut p = lensbench_docedit::elem::raw::empty_catalog();
        p.set_edits(&[combo::SurfEdit {
            surface: 1,
            field: "semi".into(),
            value: serde_json::json!("auto"),
        }]);
        let picks = |k: usize| if k == 0 { p.edits() } else { Vec::new() };
        assert_eq!(face_of(&rows, &spans, 3), Some((0, 1)));
        assert_eq!(face_of(&rows, &spans, 2), None);
        assert!(overridden(&rows, &spans, &picks, 3, Col::Semi));
        assert!(!overridden(&rows, &spans, &picks, 3, Col::R));
        assert!(!overridden(&rows, &spans, &picks, 1, Col::Semi));
        assert!(!overridden(&rows, &spans, &picks, 2, Col::Semi));
    }

    /// ソルブ・ピックアップで決まる値は変えない（A0 の面 7 の厚さ）
    #[test]
    fn solved_values_are_refused() {
        let r = Row {
            solves: vec![("t".into(), "marginal_height 0".into())],
            pickups: vec![("k".into(), "from 1".into())],
            ..Default::default()
        };
        assert!(solved_reason(&r, "t").is_some());
        assert!(solved_reason(&r, "k").is_some());
        assert!(solved_reason(&r, "r").is_none());
        assert!(solved_reason(&r, "comment").is_none());
    }
}
