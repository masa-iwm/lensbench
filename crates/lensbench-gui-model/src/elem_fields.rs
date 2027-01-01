//! 右の設定の、要素と群の欄: どの欄を出すかと、値の読み書き。値の持ち主は文書の下書き [`ElemDoc`]（[`draft`]）。
//!
//! - 節「置き方」: [`place_rows`]・[`mount_rows`]・[`medium_row`]（どれも「位置も」のロックだけが止める）
//! - 節「状態ごとの値」: [`state_rows`]
//! - 節「群」: [`ROLES`]・[`group_on`]・[`OFF_MODES`]・[`group_shift`]
//! - 節「面」: [`kind_rows`]（要素の種類ごと）・面の並び [`surf_rows`]・そのまま持つブロック [`read_raw`]
//! - 節「分岐」: [`Port`]・[`ARM`]
//! - 節「機構部品」: [`mechanics`]
//!
//! ロックで止める所は [`Part`]。後の空気の数・大域の座標に置く計算・合流の一覧は、系の答えや文書が要るので GUI の側で描く

mod kinds;
mod ports;
mod prism;
mod splitter;
mod surfaces;

use lensbench_docedit::doc_view::{DocGroup, DocView, Makeup};
use lensbench_docedit::elem::join::{at_values, can_place_at, set_at};
use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::elem::{place_fields, ElemKind, MechExt};
use lensbench_docedit::elem_doc::ElemDoc;
use lensbench_docedit::gui_view::GuiView;
use lensbench_gui_base::i18n::{n_, tr, trf};
use lensbench_gui_base::num::Step;
use lensbench_project::{Block, OffMode, Project};

use crate::fields::{Kind, List, Row, ANY};
use crate::state_table::Item;

pub use kinds::kind_rows;
pub use ports::{arm_end, port_of, splitters, Port, ARM, PORT_NAMES};
pub use prism::{kind_label as prism_kind_label, use_label as prism_use_label};
pub use surfaces::{insert_row, surf_rows, write_rows, SURF_KINDS};

/// ロックで止める所
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// 中身（面・ガラスなど）
    Inside,
    /// 位置・向き（反転・大域の座標・偏心・傾き）と後の空気（「位置も」のロックだけが止める）
    Place,
    /// ロックに関わらない（ON/OFF・群）
    Free,
}

impl Part {
    /// 要素 e のロックで止まっているか
    pub fn held(self, e: &ElemDoc) -> bool {
        match self {
            Part::Inside => e.locked,
            Part::Place => e.locked && e.lock_place,
            Part::Free => false,
        }
    }
}

/// 文書 p の要素 id の下書き（今の状態の値で）。見え方 v のロックを写しに置く
pub fn draft(p: &Project, v: &GuiView, id: &str) -> Option<ElemDoc> {
    let mut e = ElemDoc::read(p, v.state.as_deref(), id)?;
    e.locked = v.is_locked(id);
    e.lock_place = v.place_locked(id);
    Some(e)
}

/// レンズデータの表で当てた物の字（無ければ None）: 変えた値の数と、ソルブ・ピックアップの数。後の空気を決めるソルブは、
/// ほかのレンズを直したときに足した物でも前の要素が持つので、変えた値とは分けて数える
pub fn table_edits(p: &Block) -> Option<String> {
    let edits = (!p.edits().is_empty())
        .then(|| trf("Values changed in Lens Data: {}", &[&p.edits().len()]));
    let ops = (!p.ops().is_empty()).then(|| trf("Solves and pickups: {}", &[&p.ops().len()]));
    let v: Vec<String> = edits.into_iter().chain(ops).collect();
    (!v.is_empty()).then(|| v.join(" · "))
}

/// レンズデータの表で変えた値を戻す
pub fn drop_table_edits(p: &mut Block) {
    p.set_edits(&[]);
    if let Some(o) = p.ops_mut() {
        o.clear();
    }
}

// ---- 置き方 ----

/// 置き方の節の頭の欄: 反転・BS の反射の向き・鏡の傾き
pub fn place_rows(e: &ElemDoc) -> Vec<Row<ElemDoc>> {
    let mut v = Vec::new();
    if e.kind() != ElemKind::Raw && e.pick.can_reverse() {
        v.push(Row::check(
            tr("Reverse"),
            |e: &ElemDoc, _| e.es.reversed,
            |e, _, on| e.es.reversed = on,
        ));
    } else if let Some(why) = e.pick.reverse_refusal() {
        v.push(Row::note(why));
    }
    if e.kind() == ElemKind::Splitter {
        v.push(splitter::flip());
    }
    if e.kind() == ElemKind::Mirror {
        v.extend([2, 3].map(offset));
    }
    v
}

/// 取り付けのずれ: 偏心 x・y と傾き x・y・z
pub fn mount_rows(e: &ElemDoc) -> Vec<Row<ElemDoc>> {
    if !place_fields(e.kind()) {
        return Vec::new();
    }
    let hint = tr("Mounting error: decenter and tilt move only this element; the optical axis of the following elements stays where it was");
    (0..5).map(|i| offset(i).hint(hint)).collect()
}

/// 偏心・傾きの欄（番号は [`Item::Place`] と同じ 0〜4 = dx dy tx ty tz）
fn offset(i: usize) -> Row<ElemDoc> {
    const NAMES: [&str; 5] = [
        n_("Decenter x"),
        n_("Decenter y"),
        n_("Tilt x"),
        n_("Tilt y"),
        n_("Tilt z"),
    ];
    let unit = if i < 2 { "mm" } else { "°" };
    Row::num(
        (tr(NAMES[i]), unit, ANY),
        |e: &ElemDoc, i| {
            let p = &e.es.place;
            p.decenter.iter().chain(&p.tilt).nth(i).map_or(0.0, |x| *x)
        },
        |e, i, x| {
            let p = &mut e.es.place;
            if let Some(v) = p.decenter.iter_mut().chain(&mut p.tilt).nth(i) {
                *v = x;
            }
        },
    )
    .step(Step::Offset)
    .at(i)
}

/// 大域の座標に置く欄を出すか（BS・玉・鏡）
pub fn can_place(e: &ElemDoc) -> bool {
    can_place_at(&e.pick) && !e.id.is_empty()
}

/// 「大域の座標に置く」の説明
pub fn global_hint(p: &Block) -> &'static str {
    if matches!(p, Block::Splitter { .. }) {
        tr("Fix the BS in the global coordinates (port A axis), so it stays when the elements before it move. Starts from the current place. Turning it off goes back to the place along the path with no decenter or tilt (Undo returns to where it was)")
    } else {
        tr("Fix the element in the global coordinates (its first surface; the axis of the beam coming in is z), so it stays when the elements before it move. The elements after it follow its axis (for a mirror, the reflected axis). Starts from the current place. Turning it off goes back to the place along the path with no decenter, tilt or fold (Undo returns to where it was)")
    }
}

/// 大域の座標に置いた要素の原点と傾き（置いていなければ無し）
pub fn global_rows(p: &Block) -> Vec<Row<ElemDoc>> {
    const NAMES: [&str; 6] = [
        n_("Origin x"),
        n_("Origin y"),
        n_("Origin z"),
        n_("Global tilt x"),
        n_("Global tilt y"),
        n_("Global tilt z"),
    ];
    if at_values(p).is_none() {
        return Vec::new();
    }
    let one = |i: usize| {
        let unit = if i < 3 { "mm" } else { "°" };
        Row::num(
            (tr(NAMES[i]), unit, ANY),
            |e: &ElemDoc, i| at_values(&e.pick).map_or(0.0, |v| v[i]),
            |e, i, x| {
                if let Some(mut v) = at_values(&e.pick) {
                    v[i] = x;
                    set_at(&mut e.pick, v);
                }
            },
        )
        .step(if i < 3 { Step::Gap } else { Step::Offset })
        .at(i)
    };
    (0..6).map(one).collect()
}

/// 後の空気の欄の名前（`last` は経路の最後の要素）
pub fn air_name(last: bool) -> &'static str {
    if last {
        tr("To image")
    } else {
        tr("Gap after")
    }
}

/// 後の空気を満たす媒質（液浸）。鏡の後には書けないので、鏡では書いてあるときだけ出す（外せるように）
pub fn medium_row(e: &ElemDoc) -> Option<Row<ElemDoc>> {
    let shown = e.air_gap && (e.kind() != ElemKind::Mirror || !e.medium.is_empty());
    shown.then(|| {
        Row::word(
            (tr("Medium"), tr("Air")),
            List::Glass,
            |e: &ElemDoc, _| e.medium.clone(),
            |e, _, t| e.medium = t,
        )
        .hint(tr("Medium filling this gap (glass name or refractive index, e.g. for immersion); empty is air"))
    })
}

// ---- 状態ごとの値 ----

/// 状態の表の行になる欄
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Per {
    /// 系に入れるか
    On,
    /// .zmx の構成
    Config,
    /// 行にならない
    None,
}

impl Per {
    /// 要素 id の、状態の表の行
    pub fn item(self, id: &str) -> Option<Item> {
        match self {
            Per::On => Some(Item::On(id.into())),
            Per::Config => Some(Item::Config(id.into())),
            Per::None => None,
        }
    }
}

/// 「状態ごとの値」の節を出すか
pub fn has_state_rows(e: &ElemDoc) -> bool {
    e.kind().has_on() || e.kind() == ElemKind::ZmxRange || e.es.own
}

/// 「状態ごとの値」の節: 要素の ON/OFF・OFF の残し方・.zmx の構成・基本の値に戻す。`state` は今の状態。ON/OFF は「位置も」の
/// ロックでも変えられる（動かすのではないので）
pub fn state_rows(e: &ElemDoc, state: Option<&str>) -> Vec<(Part, Per, Row<ElemDoc>)> {
    let kind = e.kind();
    let mut v = Vec::new();
    if kind.has_on() {
        let on = Row::check(
            tr("Part of the system"),
            |e: &ElemDoc, _| e.es.on,
            |e, _, on| e.es.on = on,
        );
        let on = match state {
            Some(n) => on.hint(trf(
                "ON/OFF in state {} (an OFF element is left out of the system)",
                &[&n],
            )),
            None => on.hint(tr(
                "An OFF element is left out of the system (insert/remove optics)",
            )),
        };
        v.push((Part::Free, Per::On, on));
        if kind.has_off_mode() {
            let off = Row::pick(
                tr("When OFF"),
                OFF_MODES.map(tr).to_vec(),
                |e: &ElemDoc, _| Some(e.pick.off_air().into()),
                |e, _, k| e.pick.set_off_air(k == 1),
            );
            v.push((Part::Free, Per::None, off));
        }
    }
    if kind == ElemKind::ZmxRange {
        let row = Row::int(
            (tr("Config"), 1.0, 999.0),
            |e: &ElemDoc, _| e.es.config as f64,
            |e, _, x| e.es.config = x.round() as usize,
        );
        let row = match state {
            Some(n) => row.hint(trf("Configuration number of the .zmx in state {}", &[&n])),
            None => row.hint(tr("Configuration number of the .zmx")),
        };
        v.push((Part::Inside, Per::Config, row));
    }
    if let Some(n) = state.filter(|_| e.es.own) {
        let clear = Row::new(
            trf("Values of state {}", &[&n]),
            Kind::Button {
                label: tr("Use base values"),
                about: false,
                run: |e: &mut ElemDoc| {
                    e.es.clear = true;
                    Ok(())
                },
            },
        )
        .hint(tr(
            "Drop the ON/OFF, gap after, decenter, tilt and configuration changed in this state",
        ));
        v.push((Part::Free, Per::None, clear));
    }
    v
}

// ---- 群 ----

/// 群の役割（値、表示名）
pub const ROLES: [(&str, &str); 4] = [
    ("", n_("No role")),
    ("zoom", n_("Zoom")),
    ("focus", n_("Focus")),
    ("fixed", n_("Fixed")),
];

/// 外したときの残し方の欄の候補（詰める・同じ長さの空気で残す）
pub const OFF_MODES: [&str; 2] = [n_("OFF collapses"), n_("OFF leaves air")];

/// 群 g を系に入れるか（状態を選んでいればその状態の値、無ければ基本の値）
pub fn group_on(g: &DocGroup, state: Option<&str>) -> bool {
    state.and(g.state_on).unwrap_or(g.place.on)
}

/// 群を外したときの残し方が、同じ長さの空気か
pub fn group_off_air(g: &DocGroup) -> bool {
    g.place.off == OffMode::Air
}

/// 群を系に入れるかの欄の説明
pub fn group_on_hint(state: Option<&str>) -> String {
    match state {
        Some(n) => trf(
            "ON/OFF in state {} (the elements of an OFF group are left out of the system)",
            &[&n],
        ),
        None => tr("The elements of an OFF group are left out of the system").into(),
    }
}

/// 経路の k 番目の要素が、入っている群の OFF で系に入っていないことの注記
pub fn off_group_note(rows: &DocView, k: usize) -> Option<String> {
    let g = rows.off_group(k)?;
    Some(trf("Not in the system: group {} is OFF", &[&g]))
}

/// 経路の k 番目の要素の「後ろの間隔」が次の面までの間隔（面の表の厚み）と違うとき、その間隔と内訳の行
pub fn gap_lines(rows: &DocView, k: usize) -> Vec<String> {
    let Some(m) = rows.gap_makeup(k) else {
        return Vec::new();
    };
    let mm = |t: f64| lensbench_core::text::fmt_num((t * 1e6).round() / 1e6 + 0.0);
    let to = match m.to_image {
        true => tr("To the image plane"),
        false => tr("To the next surface"),
    };
    let head = match m.total {
        Some(t) => format!("{to}: {} mm", mm(t)),
        None => format!("{to}:"),
    };
    let part = |(what, t): &(Makeup, Option<f64>)| {
        let name = match what {
            Makeup::This => tr("Gap after").to_string(),
            Makeup::Off => {
                return tr("The gap after it is in a group that is OFF, so it is not in the system")
                    .to_string()
            }
            Makeup::Air(id) => trf("Other air after {}", &[id]),
            Makeup::Shift(g) => trf("Shift of group {}", &[g]),
            Makeup::Tail(id) => trf("Last thickness of {}", &[id]),
            Makeup::Inside(id) => trf("Inside {}", &[id]),
            Makeup::Kept(id) => return trf("{} is OFF and leaves air", &[id]),
        };
        match t {
            Some(t) => format!("{name}: {} mm", mm(*t)),
            None => name,
        }
    };
    std::iter::once(head)
        .chain(m.parts.iter().map(part).map(|p| format!("• {p}")))
        .collect()
}

/// 群 g の今の移動（状態を選んでいればその状態の値、無ければ基本の値）
pub fn group_shift(g: &DocGroup, state: Option<&str>) -> f64 {
    state.and(g.state_shift).unwrap_or(g.shift)
}

/// 群の移動の欄の下に書く、どの状態の値か（状態を選んでいるときだけ）
pub fn shift_state(state: Option<&str>) -> Option<String> {
    state.map(|n| {
        trf(
            "This is the shift in state “{}”; the other states keep theirs",
            &[&n],
        )
    })
}

/// 群の欄の名前 t（`many` は入れ子で、どの群の値かを名前に添える）
pub fn group_label(t: &str, id: &str, many: bool) -> String {
    if many {
        format!("{t} ({id})")
    } else {
        t.to_string()
    }
}

// ---- 面 ----

/// 「面」の節の名前
pub fn contents_title(kind: ElemKind) -> &'static str {
    if kind == ElemKind::Raw {
        tr("Contents")
    } else {
        tr("Surfaces")
    }
}

/// 打った JSON を、そのまま持つブロックに（ブロックでないか、分岐のある BS なら None）
pub fn read_raw(t: &str) -> Option<Block> {
    let mut v: serde_json::Value = serde_json::from_str(t).ok()?;
    if !v["type"].is_string() || lensbench_docedit::doc_from::is_branched_bs(&v) {
        return None;
    }
    v.as_object_mut()?.remove("id");
    lensbench_docedit::elem::raw::read_block(&v).ok()
}

// ---- 機構部品 ----

/// 要素 id に置く・要素 id を保持する機構部品の名前
pub fn mechanics<'a>(p: &'a Project, id: &str) -> Vec<&'a str> {
    p.mechanics
        .iter()
        .filter(|m| !id.is_empty() && (m.at() == id || m.holds.iter().any(|h| h == id)))
        .map(|m| m.name.as_str())
        .collect()
}
