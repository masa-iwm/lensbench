//! 面の表（OpticStudio の Lens Data のような表）と、ブロック（玉・群）の階層・ロック。
//!
//! 表は serve の `surface`（全部の面と、玉・群の面の範囲 `units`）から作る。ブロックは玉・群の面の範囲の入れ子で
//! 木にする（読込で作った玉 lens1 … は、名前のあるブロックの中にあれば出さない）。見せ方は 2 つ（[`Show`]）:
//! 「面」は全部の面を並べ、「ブロック」は玉・群を 1 行にたたんで、その場で開いて（▶/▼）中の面を変える。
//!
//! 値の変更は [`Act::Edit`] で GUI に返す（開いた系は serve の `edit`、組合せの系は組合せの要素の値と面の上書き）。
//! ロックしたブロック（と、その中のブロック）の面は変えられない。

mod bar;
mod batch;
mod cell_menu;
mod group_menu;
mod lines;
mod paste;
mod prefs;
mod table;
pub(crate) use batch::{batch, fan_out};
use cell_menu::{cell_menu, override_item};
use paste::csv_text;
pub(crate) use paste::{copy_text, Paste};

use std::collections::BTreeSet;

#[cfg(test)]
use lines::{fold_lines, lines_of, run_end, visible_key, Line};
pub(crate) use table::{surface_settings, ui};

use egui::{RichText, Ui};
use serde_json::{json, Map, Value};

use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::key_turn::KeyTurn;
pub(crate) use lensbench_gui_model::lens_data::{
    block_locked, config_param, elem_spans, locked_at, locked_cell, material_ok, mc_field,
    par_count, par_value, parse_view, tree, Block, Col, GlassChoice, LensTable, Row, Show, Unit,
};
use lensbench_gui_model::lens_data::{list_choices, par_fields, par_label, path_to};

/// 写した表の列の名前（パラメータは番号の名前）
#[cfg(test)]
pub(crate) fn col_name(col: Col) -> String {
    col.header(None)
}

/// 表から GUI に頼むこと（文書を変える操作は記録のファイルにこの形で残る）
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Act {
    /// 面 j の値を変える
    Edit { j: usize, col: Col, value: Value },
    /// ブロックを選ぶ（None は選ばない）
    Select(Option<String>),
    /// ブロックのロックを切り替える
    Lock(String, bool),
    /// ブロック（要素）の写しをその後ろに足す
    Duplicate(String),
    /// ブロック（要素）を外す
    Remove(String),
    /// 面の範囲 [最初, 最後] だけを系ファイルに書き出す（serve の save_range）
    ExportRange([usize; 2]),
    /// 表に出ない理由（ロック・組合せの要素の設定で変える値など）
    Refused(String),
    /// 面 j の値を名前で変える（serve の edit の set_surface の fields）
    Fields {
        j: usize,
        fields: Map<String, Value>,
    },
    /// 面 j のデータの項目を変える（serve の edit の set_surface_data）
    Data { j: usize, data: Map<String, Value> },
    /// そのほかの編集の操作（絞り・ソルブ・ピックアップ。開いた系だけ）
    Ops(Vec<Value>),
    /// 貼り付けで、ソルブ・ピックアップを替えてから（ops、外す・置く）、面の値を変える（then）。1 つの操作で、1 つでも
    /// 当てられなければ全部やめる
    Paste { ops: Vec<Value>, then: Vec<Act> },
    /// 面 j の全部の項目を読む（serve の surface_data）
    NeedData(usize),
    /// ガラスの候補（ガラスカタログ）を読む
    NeedGlasses,
    /// 膜の列を書き換え始めた: 膜の候補（[`Ctx::coats`]）を頼む
    NeedCoatings,
    /// 最適化の変数に足す（名前は serve の set と同じ 4.t など）
    OptVar(String),
    /// 面 j の列 col の値をマルチコンフィグの表（状態の表）の行にする
    ConfigRow { j: usize, col: Col },
    /// 面 j の列 col の面の上書きを外す（組合せの系、要素の元の値に戻す）
    DropOverride { j: usize, col: Col },
    /// 面の範囲 [最初, 最後] の要素を群にする（組合せの群。名前）
    MakeGroup { span: [usize; 2], name: String },
    /// 群を解除する（中の要素・内側の群は残す）
    Ungroup(String),
    /// カタログの行を表へ落とした: 面 `after` の後に差し込む
    DropPick {
        after: usize,
        #[serde(with = "pick_block")]
        pick: Box<crate::combo::Block>,
        /// 後の空気の初めの値
        air: f64,
        /// 足した要素をロックする（カタログの玉）
        lock: bool,
    },
    /// 面の値の変更（Edit・Fields・Data）をまとめて 1 つの操作に（複数の行への貼り付け・選んだ行全部への変更。
    /// 元に戻すは 1 段で、1 つでも当てられなければ全部やめる）
    Batch(Vec<Act>),
}

/// 表へ落とした要素を、要素のブロック（プロジェクトの形）で記録に書く（組合せの要素自身の直列化は持たない）
mod pick_block {
    use crate::combo::Block;
    use lensbench_docedit::elem::prelude::*;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use serde_json::Value;

    pub(super) fn serialize<S: Serializer>(p: &Block, s: S) -> Result<S::Ok, S::Error> {
        serde_json::to_value(p.out_block(p.id()))
            .map_err(serde::ser::Error::custom)?
            .serialize(s)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Box<Block>, D::Error> {
        let v = Value::deserialize(d)?;
        lensbench_docedit::doc_from::block_of(&v)
            .map(Box::new)
            .map_err(serde::de::Error::custom)
    }
}

/// 候補の一覧の覚え（打った文字、絞るか、ガラスの数、行の数、候補）
type ChoiceCache = (
    String,
    bool,
    usize,
    usize,
    std::sync::Arc<Vec<(String, String)>>,
);

/// 書き換え中のセル
#[derive(Debug, Clone)]
struct Editing {
    j: usize,
    col: Col,
    text: String,
    /// 入力欄にフォーカスを渡したか
    focused: bool,
    /// 最初に全部を選ぶ（Enter・F2・ダブルクリック）。打った文字から始めたときは後ろにカーソル
    select_all: bool,
    /// 種類の候補の選んでいる番号
    pick: usize,
    /// 種類の候補の上にポインタがあった（クリックで入力欄のフォーカスが外れても決めない）
    list_hover: bool,
    /// 候補を打った文字で絞る（打ち始めたら。開いたときは全部の候補から今の値を選ぶ）
    filtered: bool,
    /// 候補を ↑↓ で選んだ（ガラスは選ばなければ打った文字のまま決める）
    moved: bool,
    /// 決められなかった理由（欄を閉じずに赤枠で出す。Esc で取り消し）
    error: Option<String>,
    /// 候補の一覧（打った文字・絞るか・ガラスの数・行の数が変わったときだけ作り直す。毎フレーム全ガラスを
    /// 写さない）
    choices: Option<ChoiceCache>,
    /// 選んでいる候補まで一覧を送る
    scroll: bool,
    /// 欄のフォーカスが外れたら決める文字（描いたフレームごとに置く。行が送られて描かれなくなったら、これで決める）
    leave: lensbench_gui_kit::widgets::cell::Leave,
}

/// セルの右クリックの欄の入力
#[derive(Debug, Clone, Default)]
struct CellMenu {
    /// ソルブの種類・値・param・別の面
    kind: String,
    /// ソルブの種類の一覧を欄の中に開いているか（別の小窓にすると、選んだときに親の欄が閉じて一覧だけ残る）
    kind_open: bool,
    val: String,
    param: String,
    other: String,
    /// マクロのソルブで選んだマクロの名前
    macro_name: String,
    /// ピックアップの元の面・倍率・オフセット
    src: String,
    scale: String,
    offset: String,
    /// ガラスの追加設定の dn・disp の入力（cell の面・列が変わったら今の値から）
    dn: String,
    disp: String,
    cell: Option<(usize, Col)>,
    /// 面・玉・群のピックアップの元（面の番号・「a-b」・ブロックの名前）と向き
    rp_src: String,
    rp_mode: RangePick,
    /// 群にするときの名前
    group_name: String,
}

/// 面・玉・群のピックアップの向き
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum RangePick {
    /// 同じ向き（元と同じ値）
    #[default]
    Same,
    /// 向きを変えた玉（面の順を逆にし、曲率・非球面の符号を変える。厚さはそのまま）
    Flip,
    /// 鏡の後の戻り（面の順を逆にし、曲率はそのまま、厚さの符号を変える。ダブルパス）
    Return,
}

/// 行の右クリックの欄で選んだこと
#[derive(Default)]
struct RowMenu {
    acts: Vec<Act>,
    insert: bool,
    /// 前に挿入（Insert）
    insert_before: bool,
    delete: bool,
    /// 面・ブロックの写しを後ろに足す
    duplicate: bool,
    detail: bool,
    /// 開く・たたむブロック
    toggle: Option<String>,
    /// 貼り付け（false は上書き、true は面を挿入して）
    paste: Option<bool>,
}

impl RowMenu {
    /// 右クリックの欄（4 か所）の結果をこのフレームの操作に足す。何か選んだら true
    fn merge(&mut self, m: RowMenu) -> bool {
        let any = !m.acts.is_empty()
            || m.insert
            || m.delete
            || m.duplicate
            || m.detail
            || m.toggle.is_some()
            || m.paste.is_some();
        self.acts.extend(m.acts);
        self.insert |= m.insert;
        self.insert_before |= m.insert_before;
        if m.paste.is_some() {
            self.paste = m.paste;
        }
        if m.toggle.is_some() {
            self.toggle = m.toggle;
        }
        self.delete |= m.delete;
        self.duplicate |= m.duplicate;
        self.detail |= m.detail;
        any
    }
}

/// 書き換えた文字を、面 j（今の値 r）の列 col の変更に（今と同じなら None）
fn commit_act(r: &Row, j: usize, col: Col, text: &str) -> Option<Act> {
    write_act(r, j, col, text, false)
}

/// [`commit_act`]。force なら今と同じ値でも書く（ソルブを外した後の値。文書に残っている値は表の値と違うことがある）
fn write_act(r: &Row, j: usize, col: Col, text: &str, force: bool) -> Option<Act> {
    // パラメータの列を空で決めたら変えない（焦点距離・非球面係数などに 0 を入れない）
    if matches!(col, Col::Par(_)) && text.trim().is_empty() {
        return None;
    }
    let v = match col.parse(text) {
        Ok(v) => v,
        Err(e) => return Some(Act::Refused(e)),
    };
    let same_num = |cur: f64| {
        let x = v.as_f64();
        if cur.is_infinite() {
            x == Some(0.0)
        } else {
            x == Some(cur)
        }
    };
    let same = match col {
        Col::Semi if v == json!("auto") => r.semi_auto,
        // 自動の面に数を書けば固定にする（値が同じでも）
        Col::Semi if r.semi_auto => false,
        Col::Semi => same_num(r.semi),
        Col::Mech if v == json!("auto") => r.mech_auto,
        Col::Mech if r.mech_auto => false,
        Col::Mech => same_num(r.mech),
        Col::Chip => same_num(r.chip),
        Col::Type => v.as_str() == Some(r.typ.as_str()),
        Col::R => same_num(r.r),
        Col::T if v.get("$f").is_some() => r.t.is_infinite(),
        Col::T => v.as_f64() == Some(r.t),
        Col::Conic => same_num(r.k),
        Col::Par(i) => par_value(r, i).is_none_or(same_num),
        _ => text.trim() == col.text(r),
    };
    if same && !force {
        return None;
    }
    match col {
        Col::Par(i) => match par_fields(r, i, v.as_f64().unwrap_or(0.0)) {
            Ok(fields) => Some(Act::Fields { j, fields }),
            Err(e) => Some(Act::Refused(e)),
        },
        _ => Some(Act::Edit { j, col, value: v }),
    }
}

/// 今のセルの行 cur と起点 anchor の間の行（表の並び rows の順）
fn selection(rows: &[usize], anchor: Option<usize>, cur: Option<usize>) -> Vec<usize> {
    let Some(j) = cur else {
        return Vec::new();
    };
    let pos = |k: usize| rows.iter().position(|&x| x == k);
    match (anchor.and_then(pos), pos(j)) {
        (Some(a), Some(b)) => rows[a.min(b)..=a.max(b)].to_vec(),
        _ => vec![j],
    }
}

impl LensData {
    /// 足した面が表の at と違う行に入るとき（組合せの系で前の絞りの前に足すと絞りの後に入る）、今のセルを移す先を直す
    pub(crate) fn insert_lands_at(&mut self, row: usize) {
        if let Some((at, _)) = self.ins_at.as_mut() {
            *at = row;
        }
    }

    /// 面を足す頼みが断られた: 今のセルを移す先を忘れる（残すと、次に面の数が変わったとき別の面へ飛ぶ）
    pub(crate) fn insert_refused(&mut self) {
        self.ins_at = None;
    }
}

/// 面・玉・群のピックアップの元の面: ブロックの名前ならその面、「a-b」なら a〜b、番号 s なら s から n 面
fn range_src(text: &str, blocks: &[Block], n: usize) -> Result<Vec<usize>, String> {
    let t = text.trim();
    if t.is_empty() {
        return Err(tr("A pickup source (surface number, range or block name) is needed").into());
    }
    if let Some(b) = blocks.iter().find(|b| b.name == t) {
        return Ok(b.surfs.clone());
    }
    let num = |x: &str| x.trim().parse::<usize>().ok();
    if let Some((a, b)) = t.split_once(['-', '~', '〜']) {
        if let (Some(a), Some(b)) = (num(a), num(b)) {
            if a <= b {
                return Ok((a..=b).collect());
            }
        }
    }
    match num(t) {
        Some(s) => Ok((s..s + n).collect()),
        None => Err(trf(
            "Unknown pickup source {} (surface number, 3-5 or block name)",
            &[&t],
        )),
    }
}

/// 面の並び dst を面の並び src からピックアップする操作（serve の edit の add_pickup）。形（曲率・コーニック・
/// 面タイプのパラメータ）と膜は対応する面（反転・戻りは逆の順）から、面の間のガラス・厚さは対応する間から。
/// 1 面だけ（面としてのピックアップ）を同じ向きでするときは、その面の後のガラスも
pub(crate) fn range_pick_ops(
    rows: &[Row],
    dst: &[usize],
    src: &[usize],
    mode: RangePick,
) -> Result<Vec<Value>, String> {
    let n = dst.len();
    if n == 0 || n != src.len() {
        return Err(trf(
            "Surface counts differ (target {}, source {})",
            &[&n, &src.len()],
        ));
    }
    if let Some(k) = dst.iter().chain(src).find(|&&k| k >= rows.len()) {
        return Err(trf("No surface {}", &[k]));
    }
    if dst.iter().any(|d| src.contains(d)) {
        return Err(tr("Pickup target and source surfaces overlap").into());
    }
    let rev = mode != RangePick::Same;
    if rev && dst.iter().chain(src).any(|&k| rows[k].is_cb()) {
        return Err(tr("A range with coordinate breaks cannot be picked up reversed").into());
    }
    let pick = |w: &str, d: usize, s: usize, sc: f64| json!({ "op": "add_pickup", "dst": d, "src": s, "what": w, "scale": sc, "offset": 0.0 });
    let flip = if mode == RangePick::Flip { -1.0 } else { 1.0 };
    let mut ops = Vec::new();
    for (i, &d) in dst.iter().enumerate() {
        let s = if rev { src[n - 1 - i] } else { src[i] };
        let (rd, rs) = (&rows[d], &rows[s]);
        if !rd.is_cb() && !rs.is_cb() {
            ops.push(pick("c", d, s, flip));
            ops.push(pick("k", d, s, 1.0));
        }
        if rd.typ == rs.typ && rd.typ != "JONESMAT" {
            // 反転すると面のサグの符号が変わる（非球面の係数も）。焦点距離（近軸面）はそのまま
            let sc = if rd.typ == "PARAXIAL" { 1.0 } else { flip };
            for p in 1..=par_count(&rd.typ) {
                ops.push(pick(&format!("p{p}"), d, s, sc));
            }
        }
        ops.push(pick("coating", d, s, 1.0));
    }
    let mirror = |k: usize| rows[k].material.eq_ignore_ascii_case("MIRROR");
    let mut gap = |d: usize, s: usize, t: Option<f64>| {
        if !mirror(d) && !mirror(s) && !rows[d].is_cb() && !rows[s].is_cb() {
            ops.push(pick("dn", d, s, 1.0));
            ops.push(pick("disp", d, s, 1.0));
        }
        if let Some(sc) = t {
            ops.push(pick("t", d, s, sc));
        }
    };
    let tsc = if mode == RangePick::Return { -1.0 } else { 1.0 };
    for i in 0..n - 1 {
        let s = if rev { src[n - 2 - i] } else { src[i] };
        gap(dst[i], s, Some(tsc));
    }
    if n == 1 && !rev {
        gap(dst[0], src[0], None);
    }
    Ok(ops)
}

/// 行の右クリックの欄: 絞り・無視・面の挿入・削除・面や玉・群のピックアップ・詳細設定
#[allow(clippy::too_many_arguments)]
fn row_menu(
    ui: &mut Ui,
    cm: &mut CellMenu,
    j: usize,
    r: &Row,
    locked: Option<&str>,
    last: usize,
    span: Option<[usize; 2]>,
    rows: &[Row],
    blocks: &[Block],
    groups: &[(String, Option<String>)],
) -> RowMenu {
    let mut m = RowMenu::default();
    let edge = j == 0 || j == last;
    if let Some(why) = locked {
        ui.label(RichText::new(why).color(ui.visuals().warn_fg_color));
    }
    ui.add_enabled_ui(!edge && locked.is_none(), |ui| {
        if r.stop {
            // 外すと前の絞り・絞りの要素に戻る
            if ui.button(tr("Remove stop")).clicked() {
                m.acts
                    .push(Act::Ops(vec![json!({ "op": "unset_stop", "surface": j })]));
            }
        } else if ui.button(tr("Make this surface the stop")).clicked() {
            m.acts
                .push(Act::Ops(vec![json!({ "op": "set_stop", "surface": j })]));
        }
        let mut ig = r.ignore;
        if ui.checkbox(&mut ig, tr("Ignore this surface")).changed() {
            let mut fields = Map::new();
            fields.insert("ignore".into(), json!(ig));
            m.acts.push(Act::Fields { j, fields });
        }
    });
    ui.separator();
    m.insert_before = ui.button(tr("Insert surface before (Insert)")).clicked();
    m.insert = ui.button(tr("Insert surface after (Alt+Insert)")).clicked();
    if ui.button(tr("Paste (overwrite, Ctrl+V)")).clicked() {
        m.paste = Some(false);
    }
    m.insert |= m.insert_before;
    m.duplicate = ui
        .add_enabled(
            !edge && locked.is_none(),
            egui::Button::new(tr("Duplicate this surface (Ctrl+D)")),
        )
        .clicked();
    m.delete = ui
        .add_enabled(
            !edge && !r.stop,
            egui::Button::new(tr("Delete this surface (Delete)")),
        )
        .clicked();
    ui.separator();
    group_menu::group_menu(ui, cm, &mut m, j, span, blocks, groups);
    // 面・玉・群としてのピックアップ（選んだ範囲の面を、別の面・範囲・ブロックから。反転・戻りの向きも）
    ui.separator();
    let span = span.unwrap_or([j, j]);
    let dst: Vec<usize> = (span[0]..=span[1]).collect();
    ui.label(
        RichText::new(if dst.len() == 1 {
            trf("Pick up surface {} as a surface", &[&j])
        } else {
            trf(
                "Pick up surfaces {}–{} as a lens/group",
                &[&span[0], &span[1]],
            )
        })
        .strong(),
    );
    ui.add_enabled_ui(locked.is_none(), |ui| {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut cm.rp_src)
                    .hint_text(tr("Source: surface, 3-5 or block"))
                    .desired_width(150.0),
            );
            if ui.button(tr("Pickups")).clicked() {
                let r = range_src(&cm.rp_src, blocks, dst.len())
                    .and_then(|src| range_pick_ops(rows, &dst, &src, cm.rp_mode));
                m.acts.push(match r {
                    Ok(ops) => Act::Ops(ops),
                    Err(e) => Act::Refused(e),
                });
            }
        });
        ui.horizontal(|ui| {
            for (v, l, h) in [
                (RangePick::Same, tr("Same"), tr("Same values as the source")),
                (
                    RangePick::Flip,
                    tr("Reverse"),
                    tr("Turned-around lens: reverse surface order, negate curvature and aspheric terms (thickness unchanged)"),
                ),
                (
                    RangePick::Return,
                    tr("Return"),
                    tr("Return pass after a mirror (double pass): reverse surface order, keep curvature, negate thickness"),
                ),
            ] {
                ui.selectable_value(&mut cm.rp_mode, v, l).on_hover_text(h);
            }
        });
    });
    ui.separator();
    m.detail = ui
        .button(tr("Details (aperture, tilt/decenter, shape data)"))
        .clicked();
    if !m.acts.is_empty() || m.insert || m.delete || m.duplicate || m.detail {
        ui.close();
    }
    m
}

/// 表の状態
#[derive(Debug, Clone, Default)]
pub(crate) struct LensData {
    /// 膜の列の候補（書き換え始めたときに serve の coatings の available から作る。[`Ctx::coats`] に渡す）
    pub coats: std::sync::Arc<Vec<GlassChoice>>,
    /// 右クリックの貼り付けを頼んだ（Some(true) は面を挿入して）。次の Paste で使う
    paste_insert: Option<bool>,
    /// 貼り付けを頼んだ画面の回（届かなければ数回で忘れる。次の Ctrl+V が挿入にならない）
    paste_asked: u64,
    /// 選んだブロック
    pub sel: Option<String>,
    /// 選んだ印を付ける面の範囲（図で選んだ要素のうち、表のブロックで選べないもの: BS・先頭に自動で置く絞り）
    pub hl: Vec<[usize; 2]>,
    /// 今のセル（面、列）
    pub cur: Option<(usize, Col)>,
    /// 今のセルを押した・キーで動かした（同じ面の選び直しでも右の設定を面の詳細にする。パネルの側が受けて消す）
    pub picked: bool,
    /// 書き換え中のセル
    edit: Option<Editing>,
    /// セルの右クリックの欄（ソルブ・ピックアップの入力）
    menu: CellMenu,
    /// 右の設定が面の詳細を出している（「面」の見せ方で、ブロック全体でなく選んだ面だけを目立たせる）
    pub on_face: bool,
    /// 足した面（面の数が変わったら今のセルをそこへ。面の数）
    ins_at: Option<(usize, usize)>,
    /// 今のセルを横にも見える所へスクロールする（キーで列を動かしたとき）
    hscroll: bool,
    /// 範囲選択の起点の行（None は今のセルの行だけ）
    anchor: Option<usize>,
    /// キーボード（Shift+F10）・セルの [...] で開いたセルの欄（面、列、出す所、セルの欄だけか）
    kbd_menu: Option<(usize, Col, egui::Pos2, bool)>,
    /// 欄を開いたフレーム（開いたクリックで「外のクリック」として閉じない）
    kbd_fresh: bool,
    /// 面の詳細を右の設定に出すよう頼まれた（ダブルクリック・Enter・右クリックの「詳細」。パネルの側が受けて消す）
    pub show_settings: bool,
    /// 表が最後に描いたときに選んでいた行（右の設定の面の詳細が、選んだ行全部に当てる）
    pub sel_rows: Vec<usize>,
    /// 今のセルがたたんだブロックの行か（右の設定は面でなくブロックの要素の欄を出す）
    pub cur_folded: bool,
    /// キーを表で使う（表をクリックした後）
    active: KeyTurn,
    /// 選んだ面の設定の欄
    pub insp: crate::surf_edit::Inspector,
    /// 「ブロック」の見せ方で開いたブロック
    pub open: BTreeSet<String>,
    /// 次に描くとき、このブロックを見える所へ送る（木・図の「面を見る」）
    pub reveal: Option<String>,
    /// 最後に見える所へスクロールした面（選んだ面が変わったときだけスクロールし、手で動かせるように）
    scrolled: Option<usize>,
}

/// 表を描くときに渡すもの
pub(crate) struct Ctx<'a> {
    pub rows: &'a [Row],
    pub blocks: &'a [Block],
    /// ロックしたブロックの名前
    pub locked: &'a BTreeSet<String>,
    /// 面 j の列 c を表で変えられない理由（ロック以外）
    pub read_only: &'a dyn Fn(usize, Col) -> Option<String>,
    /// 面・列のソルブ・ピックアップの字（空も）が、ほかの行・要素から作られたものか（復路の行・座標ブレークの行）。
    /// 置く・外すのは元の行・要素に
    pub derived: &'a dyn Fn(usize, Col, &str) -> bool,
    /// 面 j の列 c に組合せの要素の面の上書きがある（カタログの玉・取り込み。セルに印、右クリックで外す）
    pub overridden: &'a dyn Fn(usize, Col) -> bool,
    /// 表についての注意（帯の「?」に出す）
    pub note: Option<&'a str>,
    /// ガラスの候補（GUI のガラスカタログ）
    pub glasses: &'a [GlassChoice],
    /// ガラスカタログを読み終えた（候補が空でも）
    pub glasses_loaded: bool,
    /// 膜の候補（系で使える膜の名前と由来。serve の coatings の available）
    pub coats: &'a [GlassChoice],
    /// 群（表のブロックのうち、群にした・解除できるもの）の名前と、解除で消える役割・移動の説明
    pub groups: &'a [(String, Option<String>)],
    /// プロジェクトの ZPL マクロの名前（マクロのソルブで選ぶ）
    pub macros: &'a [String],
}

impl LensData {
    /// 系が変わった（別のファイル）: 選択・開いたブロックを戻す
    pub(crate) fn reset(&mut self) {
        *self = LensData::default();
    }
}

#[cfg(test)]
#[path = "lens_data_tests.rs"]
mod tests;
