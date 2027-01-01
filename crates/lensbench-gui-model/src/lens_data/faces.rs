//! 要素で組んだ系の面の表: 変えられないセルの理由と、面の上書き・作られたソルブのあるセル。
//!
//! 行と要素の対応は `lensbench_docedit::face_edit::FaceMap`（[`face_map`]）。セルごとの問いは [`Faces`] がまとめて答える

use std::collections::{BTreeSet, HashMap};

use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::elem::{ElemKind, SurfEdit};
use lensbench_docedit::face_edit::{FaceAt, FaceMap, PassRow};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::turn_edits::{Coefs, FaceCoefs};
use lensbench_project::Project;

use super::types::{phase_field, XY_NORM, ZERN_NORM};
use super::{is_biconic, locked_cell, par_label, Block, Col, Row};

/// 要素のブロックの id と、系の面の範囲（serve の `blocks`）
pub type BlockSpans = Vec<(String, Vec<[usize; 2]>)>;

/// 組んだ系の要素のブロックの面の範囲（往路・復路・その場で折り返した範囲）
#[derive(Debug, Clone, Copy)]
pub struct Built<'a> {
    pub fwd: &'a BlockSpans,
    pub back: &'a BlockSpans,
    pub turned: &'a BlockSpans,
}

/// 組んだ系の行 rows と、文書 doc の要素の対応。spans は要素ごとの面の範囲（[`super::elem_spans`]）、ids は経路に沿った
/// 要素の id（`DocView::span_ids`）
pub fn face_map(
    rows: &[Row],
    spans: &[Option<[usize; 2]>],
    ids: Vec<String>,
    built: Built,
    doc: &Project,
) -> FaceMap {
    let rows = (rows.iter().enumerate())
        .map(|(j, r)| FaceAt {
            cb: r.is_cb(),
            stop: r.stop,
            t: r.t,
            mirror: r.material.eq_ignore_ascii_case("MIRROR"),
            glass: glass_thickness(rows, j),
            coefs: lensbench_project::turn_edits::Coefs::of_type(&r.typ),
        })
        .collect();
    let m = FaceMap {
        rows,
        spans: spans.to_vec(),
        ids,
        fwd: built.fwd.clone(),
        back: built.back.clone(),
        turned: built.turned.clone(),
        ..FaceMap::default()
    };
    m.with_doc(doc)
}

/// 面の表のセルを変えられるか・印を付けるか（行と文書を 1 回だけ対応させておき、セルごとに答える）
pub struct Faces<'a> {
    /// 表に出している行（打った値を重ねたもの）
    rows: &'a [Row],
    view: &'a DocView,
    doc: &'a Project,
    map: FaceMap,
    /// 往路の 2 回目以降・復路の行（同じ面の往路の行で決める）
    passes: HashMap<usize, PassRow>,
}

impl<'a> Faces<'a> {
    pub fn new(rows: &'a [Row], view: &'a DocView, doc: &'a Project, map: FaceMap) -> Self {
        let passes = (0..rows.len())
            .filter_map(|j| Some((j, map.pass_row(j)?)))
            .collect();
        Faces {
            rows,
            view,
            doc,
            map,
            passes,
        }
    }

    /// 面 j の列 col を書く往路の行（書けなければ None）
    fn pass_to(&self, j: usize, col: Col) -> Option<usize> {
        match self.passes.get(&j) {
            None => Some(j),
            Some(p) => p.row_for(override_fields(col, "")[0]),
        }
    }

    /// 面 j で終わる要素（経路に沿った番号）
    fn ends_at(&self, j: usize) -> Option<usize> {
        let end = |s: &Option<[usize; 2]>| s.is_some_and(|s| s[1] == j);
        self.map.spans.iter().position(end)
    }

    /// 折り返しのために、面 j の列 col を当てられない理由
    fn blocked(&self, j: usize, col: Col) -> Option<&'static str> {
        let kind = |k: usize| Some(self.view.kind(k));
        self.map.blocked(j, override_fields(col, "")[0], &kind)
    }

    fn turns(&self) -> bool {
        !self.map.turned.is_empty()
    }

    /// その場で折り返す鏡か（後ろの間隔は、鏡の前の間隔を戻る）
    fn turned_back(&self, j: usize) -> bool {
        let id = self.ends_at(j).and_then(|k| self.map.ids.get(k));
        self.map.rows.get(j).is_some_and(|r| r.mirror)
            && id.is_some_and(|id| lensbench_docedit::doc_edit::returns_in_place(self.doc, id))
    }

    /// 要素 k の後の間隔（行 j の厚さ）を変えられない理由: 位置のロックと、ソルブ・ピックアップ
    fn gap_reason(&self, k: usize, j: usize) -> Option<String> {
        gap_fixed(self.view, k).or_else(|| solved_reason(self.rows.get(j)?, "t"))
    }

    /// 面 j の列 col のソルブ・ピックアップの字 link（空も）が、ほかの行・要素から作られたものか: 座標ブレークの行
    /// （要素の偏心・傾き）、折り返した後の面の後ろの媒質・間隔（往路のもの）、往路の 2 回目以降・復路の行が往路の行に
    /// 付くもの（往路の行がソルブで決まっていれば空）
    pub fn derived(&self, j: usize, col: Col, link: &str) -> bool {
        let pass = self.passes.get(&j);
        if self.rows.get(j).is_some_and(Row::is_cb) {
            return true;
        }
        if matches!(col, Col::T | Col::Material) {
            return pass.is_some()
                || self.turned_back(j)
                || self.turns() && self.blocked(j, col).is_some();
        }
        matches!(col, Col::R | Col::Conic | Col::Par(_))
            && pass.is_some_and(|p| link.is_empty() || link == format!("pickup {}", p.own))
    }

    /// ソルブ・ピックアップを置けない面か（物体面・像面・先頭に自動で置く絞りなど、要素の外の面）
    pub fn bare(&self, j: usize) -> bool {
        let of = |s: &[usize; 2]| s[0] <= j && j <= s[1];
        !self.passes.contains_key(&j) && !self.map.spans.iter().flatten().any(of)
    }

    /// 面 j の列 col を表で変えられない理由（ロックと、その面タイプに無いパラメータは [`cell_ro`]）
    pub fn read_only(&self, j: usize, col: Col) -> Option<String> {
        if self.rows.get(j).is_some_and(|r| r.is_moved(col)) {
            return Some(crate::position::moved_reason());
        }
        let (fm, rows) = (&self.map, self.rows);
        let pass = self.passes.get(&j);
        if col == Col::T {
            if let Some(why) = fm.behind_cb(j, "t") {
                return Some(why.into());
            }
            if let Some(why) = self.ends_at(j).and_then(|k| fm.placed_after(k)) {
                return Some(why.into());
            }
            // 傾けた・偏心した群の後の間隔
            if let Some((k, _)) = fm.tails.iter().find(|t| t.1 == j) {
                return self.gap_reason(*k, j);
            }
        }
        // 折り返した範囲・復路の、面の後ろの媒質と間隔
        if self.turns() || pass.is_some() {
            if let Some(why) = self.blocked(j, col) {
                return Some(why.into());
            }
        }
        if let (Col::T, Some(p)) = (col, pass.filter(|p| p.exit)) {
            // 折り返して要素の後ろへ出る行の厚さは、要素の後の空気
            return self.gap_reason(fm.elem_at(p.own)?, j);
        }
        if col == Col::T && self.turned_back(j) {
            return Some(tr("On the return pass, the medium and spacing after the first surface of an element are those in front of it (change them there)").into());
        }
        let Some(r) = self.pass_to(j, col) else {
            return Some(tr("This value cannot be changed here").into());
        };
        if col == Col::T && pass.is_some_and(|p| !p.back) {
            if let Some(k) = self.ends_at(r) {
                if self.view.back_to_d(k) {
                    // 分岐した BS を戻りに通った後の間隔（口 D の先の頭の空気）
                    return solved_reason(rows.get(j)?, "t");
                }
                return Some(tr("Change the spacing after an element on its first pass").into());
            }
        }
        read_only(rows, &fm.spans, self.view, r, col)
    }

    /// 面 j の列 col に面の上書きがあるか（カタログの玉・取り込み）
    pub fn overridden(&self, j: usize, col: Col) -> bool {
        let edits = |k: usize| {
            let id = self.view.rows.get(k).map(|r| &r.id);
            let turned = id.is_some_and(|id| self.view.turned.contains(id));
            (self.view.base_edits(k), turned)
        };
        self.pass_to(j, col)
            .is_some_and(|r| overridden(self.rows, &self.map.spans, &edits, r, col))
    }
}

/// 面 j の列 col を変えられない理由（パラメータの無い列・ロック・ほか）。locked はロックしたブロックの名前、other は
/// ロック以外の理由（[`Faces::read_only`]）
pub fn cell_ro(
    rows: &[Row],
    blocks: &[Block],
    locked: &BTreeSet<String>,
    other: &dyn Fn(usize, Col) -> Option<String>,
    j: usize,
    col: Col,
) -> Option<String> {
    let r = rows.get(j)?;
    if let Col::Par(i) = col {
        if par_label(&r.typ, i).is_none() {
            return Some(trf("{} has no parameter {}", &[&r.typ, &i]));
        }
    }
    locked_cell(blocks, locked, j, col)
        .map(|n| trf("The contents of {} are locked (surfaces and glass)", &[&n]))
        .or_else(|| other(j, col))
}

/// 要素の面の範囲 spans での、面 j の列 col を変えられない理由（復路・折り返しは見ない）
fn read_only(
    rows: &[Row],
    spans: &[Option<[usize; 2]>],
    view: &DocView,
    j: usize,
    col: Col,
) -> Option<String> {
    let img = rows.len().saturating_sub(1);
    if j == 0 || j >= img {
        return end_read_only(j == 0, col);
    }
    let Some(k) = spans
        .iter()
        .position(|s| s.is_some_and(|s| s[0] <= j && j <= s[1]))
    else {
        if view.lead_stop && rows[j].stop && col == Col::T {
            return None;
        }
        return Some(tr("Surface outside the elements (only the thickness of the leading stop can be changed)").into());
    };
    if col == Col::T && spans[k].is_some_and(|s| s[1] == j) {
        if let Some(why) = gap_fixed(view, k) {
            return Some(why);
        }
    }
    if view.kind(k) == ElemKind::Splitter {
        return Some(tr("Set the BS in the element properties").into());
    }
    let end = spans[k].map(|s| s[1]).unwrap_or(j);
    if col == Col::T && j == end {
        return None;
    }
    if matches!(view.kind(k), ElemKind::Prism | ElemKind::Raw) {
        return Some(tr("This value cannot be changed here").into());
    }
    if rows[j].is_cb() {
        return Some(tr("Set decenter and tilt in the element properties").into());
    }
    None
}

/// 要素 k の後の間隔を変えられない理由（位置ごとのロック）
pub(crate) fn gap_fixed(view: &DocView, k: usize) -> Option<String> {
    view.fixed(k).then(gap_held)
}

/// 位置もロックした要素の後の間隔を変えるのを断る文
pub(crate) fn gap_held() -> String {
    tr("The gap after an element locked with its position cannot change").into()
}

/// 物体面（object）・像面の行の列 col を変えられない理由（プロジェクトの `object`・`image` に書けない値）。
/// 物体面の厚さは物体距離、材料は物体空間の媒質
fn end_read_only(object: bool, col: Col) -> Option<String> {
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

/// 面タイプ typ の面の列 col の値の上書きの名前（面の上書き `edits` の field。パラメータの列は面タイプのパラメータの全部）
pub fn override_fields(col: Col, typ: &str) -> &'static [&'static str] {
    match col {
        Col::Type => &["type"],
        Col::Comment => &["comment"],
        Col::R => &["r", "c"],
        Col::T => &["t"],
        Col::Material => &["material", "nd", "vd", "dpgf"],
        Col::Coating => &["coating"],
        Col::Semi => &["semi", "semi_auto"],
        Col::Chip => &["chip"],
        Col::Mech => &["mech", "mech_auto"],
        Col::Conic => &["k"],
        Col::Par(1) if is_biconic(typ) => &["bic_cx", "bic_free"],
        Col::Par(2) if is_biconic(typ) => &["bic_kx", "bic_free"],
        Col::Par(XY_NORM) if is_biconic(typ) => &["xy_norm"],
        Col::Par(_) if is_biconic(typ) => &["xy_coef"],
        Col::Par(i) if phase_field(typ, i).is_some() => match phase_field(typ, i) {
            Some(("grating_lines", _)) => &["grating_lines"],
            Some(("grating_order", _)) => &["grating_order"],
            Some(("binary1_order", _)) => &["binary1_order"],
            Some(("binary1_norm", _)) => &["binary1_norm"],
            Some(("binary1_coef", _)) => &["binary1_coef"],
            _ => &["binary2_order"],
        },
        Col::Par(9) => &["zern_dx"],
        Col::Par(10) => &["zern_dy"],
        Col::Par(ZERN_NORM) => &["zern_norm"],
        Col::Par(i) if i > ZERN_NORM => &["zern_coef"],
        Col::Par(_) => &["asph", "cx", "focal", "jones", "cb", "cb_order"],
    }
}

/// 行 j の厚さがガラスの厚み（ガラスに入る面と出る面の間）か。前の媒質が同じガラスか、次が同じガラスの面・座標ブレークなら、
/// ガラスの一部の長さなので違う（負にもなる）。前の座標ブレークとミラーは媒質を変えないので、その前の面で見る
/// （空気の中で傾けたレンズ・折りミラーの後のレンズと、ガラスの中の折りを分ける）
pub fn glass_thickness(rows: &[Row], j: usize) -> bool {
    let mirror = |r: &Row| r.material.trim().eq_ignore_ascii_case("MIRROR");
    let Some(row) = rows.get(j).filter(|r| !r.is_cb() && !mirror(r)) else {
        return false;
    };
    let glass = row.material.trim();
    let same = |r: &Row| r.material.trim().eq_ignore_ascii_case(glass);
    let before = rows[..j].iter().rev().find(|r| !r.is_cb() && !mirror(r));
    !glass.is_empty()
        && !before.is_some_and(same)
        && !rows.get(j + 1).is_some_and(|r| r.is_cb() || same(r))
}

/// 面の値 key を決めているソルブ・ピックアップ（表の印 'S'・'P' と説明）
pub fn solved_by(row: &Row, key: &str) -> Option<(char, String)> {
    let col = match key {
        "t" => Col::T,
        "r" | "c" => Col::R,
        "semi" => Col::Semi,
        "k" => Col::Conic,
        "material" | "nd" | "vd" | "dpgf" => Col::Material,
        "coating" => Col::Coating,
        _ => return None,
    };
    col.solved(row)
}

/// 面の値 key がソルブ・ピックアップで決まっていれば、変えられない理由（開いた系で serve が断るのと同じ。
/// 組合せでは上書きを入れると系の作り直しが誤りで止まるか、ソルブが値を戻してしまう）
pub fn solved_reason(row: &Row, key: &str) -> Option<String> {
    let (_, what) = solved_by(row, key)?;
    Some(trf(
        "{} decides this value. Remove it first (right-click the cell)",
        &[&what],
    ))
}

/// 組合せの系の面 j の要素と、要素の面の番号（座標ブレークを除く）
pub fn face_of(rows: &[Row], spans: &[Option<[usize; 2]>], j: usize) -> Option<(usize, usize)> {
    let k = spans
        .iter()
        .position(|s| s.is_some_and(|s| s[0] <= j && j <= s[1]))?;
    let a = spans[k]?[0];
    if !rows.get(j).is_some_and(|r| !r.is_cb()) {
        return None;
    }
    Some((k, (a..j).filter(|&i| !rows[i].is_cb()).count()))
}

/// 要素ごとの面の数（座標ブレークを除く）
pub fn face_counts(rows: &[Row], spans: &[Option<[usize; 2]>]) -> Vec<usize> {
    let count = |s: &Option<[usize; 2]>| {
        let s = s.and_then(|[a, b]| rows.get(a..=b));
        s.map_or(0, |v| v.iter().filter(|r| !r.is_cb()).count())
    };
    spans.iter().map(count).collect()
}

/// 経路に沿った要素 k の面（座標ブレークを除く）の、光が進む向きの係数の並び（系に無ければ None）
pub fn face_coefs(rows: &[Row], spans: &[Option<[usize; 2]>], k: usize) -> Option<Vec<FaceCoefs>> {
    let [a, b] = (*spans.get(k)?)?;
    rows.get(a..=b)?;
    let of = |j: usize| {
        let kind = Coefs::of_type(&rows[j].typ);
        let mirror = |r: &&Row| r.material.eq_ignore_ascii_case("MIRROR");
        let back = rows[..j].iter().filter(mirror).count() % 2 == 1;
        let mut v = rows[j].asph.clone();
        kind.asph_signed(&mut v, if back { -1.0 } else { 1.0 });
        (kind, v)
    };
    let real = (a..=b).filter(|&j| !rows[j].is_cb());
    Some(real.map(of).collect())
}

/// 面 j の列 col に面の上書きがあるか（組合せの系）。edits は要素 k の基本の上書きと、見ている状態が向きを変えているか
pub fn overridden<'a>(
    rows: &[Row],
    spans: &[Option<[usize; 2]>],
    edits: &dyn Fn(usize) -> (&'a [SurfEdit], bool),
    j: usize,
    col: Col,
) -> bool {
    let Some((k, i)) = face_of(rows, spans, j) else {
        return false;
    };
    let names = override_fields(col, &rows[j].typ);
    let (edits, turned) = edits(k);
    let n = face_counts(rows, spans)[k];
    let at = |f: &str| match turned {
        true => lensbench_project::turn_edits::turned_face(f, i, n),
        false => Some(i),
    };
    (edits.iter()).any(|e| names.contains(&e.field.as_str()) && at(&e.field) == Some(e.surface))
}
