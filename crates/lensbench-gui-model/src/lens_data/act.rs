//! 表から頼む操作（[`Act`]）と、打った字からの作り方・まとめ方

use lensbench_docedit::elem::MODEL_NUMS;
use serde_json::{json, Map, Value};

use crate::surf_fields::figure;

use super::{
    glass_name, mat_nums, par_fields, par_value, type_off, with_mat_num, Col, GlassChoice, MatKind,
    Row,
};

impl Act {
    /// 元に戻す段を区切らないか: 面の欄の値の変更（何行かにまとめて書くものも。引いている間は続けて来る）と、読む頼み
    /// （引いている間も、組み直すたびに出る）
    pub fn goes_on(&self) -> bool {
        match self {
            Act::Data { .. } | Act::NeedData(_) | Act::NeedGlasses | Act::NeedCoatings => true,
            Act::Batch(v) => !v.is_empty() && v.iter().all(Act::goes_on),
            _ => false,
        }
    }

    /// 後から来た変更 b を当てれば、この変更は要らないか（同じ面の同じ項目を書き直す）
    pub fn replaced_by(&self, b: &Act) -> bool {
        match (self, b) {
            (Act::Data { j, data }, Act::Data { j: k, data: new }) => {
                let same = |(k, x): (&String, &Value)| match k.as_str() {
                    figure::KEY => new.get(k).is_some_and(|y| figure::covers(y, x)),
                    _ => new.contains_key(k),
                };
                j == k && data.len() == new.len() && data.iter().all(same)
            }
            (Act::Batch(a), Act::Batch(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.replaced_by(y))
            }
            _ => false,
        }
    }
}

/// 表から GUI に頼むこと（文書を変える操作は記録のファイルにこの形で残る）
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    /// 面 j の値を変える
    Edit { j: usize, col: Col, value: Value },
    /// ブロックを選ぶ（None は選ばない）
    Select(Option<String>),
    /// ブロックの列を押してブロックを選ぶ（右の設定は、面でなくブロックの欄になる）
    Block(String),
    /// ブロック（要素・群）の名前を変える欄を出す
    Rename(String),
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
    OptVar(Vec<String>),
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
        pick: Box<lensbench_docedit::elem::Block>,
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
    use lensbench_docedit::elem::prelude::*;
    use lensbench_docedit::elem::Block;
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

/// 書き換えた文字を、面 j（今の値 r）の列 col の変更に（今と同じなら None）
pub fn commit_act(r: &Row, j: usize, col: Col, text: &str) -> Option<Act> {
    write_act(r, j, col, text, false)
}

/// [`commit_act`]。force なら今と同じ値でも書く（ソルブを外した後の値。文書に残っている値は表の値と違うことがある）
pub fn write_act(r: &Row, j: usize, col: Col, text: &str, force: bool) -> Option<Act> {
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
        // 欄の字は半径の端数を落としてある
        Col::R => same_num(r.r) || text.trim() == col.edit_text(r),
        Col::T if v.get("$f").is_some() => r.t.is_infinite(),
        Col::T => v.as_f64() == Some(r.t),
        Col::Conic => same_num(r.k),
        Col::Par(i) => par_value(r, i).is_none_or(same_num),
        _ => text.trim() == col.edit_text(r),
    };
    if same && !force {
        return None;
    }
    if let (Col::Type, false, Some(t)) = (col, same, v.as_str()) {
        if let Some(why) = type_off(t) {
            return Some(Act::Refused(why));
        }
    }
    match col {
        Col::Par(i) => match par_fields(r, i, v.as_f64().unwrap_or(0.0)) {
            Ok(fields) => Some(Act::Fields { j, fields }),
            Err(e) => Some(Act::Refused(e)),
        },
        _ => Some(Act::Edit { j, col, value: v }),
    }
}

/// セルに打った字（数は IME を ON にしたまま打っても読む）
pub fn typed_text(col: Col, text: String) -> String {
    if col.numeric() {
        lensbench_gui_base::num::half_width(&text)
    } else {
        text
    }
}

/// 面 j の列 col に打って決めた字 text（[`typed_text`]）の変更（今と同じなら None）。カタログ glasses に無いガラスは、
/// serve に送る前に断る（欄を閉じて黙って戻らない）
pub fn typed_act(
    rows: &[Row],
    glasses: &[GlassChoice],
    j: usize,
    col: Col,
    text: &str,
) -> Option<Act> {
    let act = commit_act(&rows[j], j, col, text)?;
    if col != Col::Material || !matches!(act, Act::Edit { .. }) {
        return Some(act);
    }
    match glass_name(text, glasses, rows) {
        Ok(name) => commit_act(&rows[j], j, col, &name),
        Err(e) => Some(Act::Refused(e)),
    }
}

/// 面の値を書く操作 a の材料を、文書に入れる名前（[`glass_name`]）にする。貼り付け・複数の行への変更など、欄を通らない道も
/// ここで揃える。カタログに無い名前はそのまま（組めない理由は serve が返す）。材料を書く操作なら true
pub fn name_glasses(a: &mut Act, glasses: &[GlassChoice], rows: &[Row]) -> bool {
    let name = |v: &mut Value| {
        let n = v.as_str().and_then(|t| glass_name(t, glasses, rows).ok());
        if let Some(n) = n {
            *v = n.into();
        }
        true
    };
    match a {
        Act::Edit {
            col: Col::Material,
            value,
            ..
        } => name(value),
        Act::Fields { fields, .. } => fields.get_mut(Col::Material.field()).is_some_and(name),
        Act::Batch(all) | Act::Paste { then: all, .. } => {
            let mut named = false;
            for a in all {
                named |= name_glasses(a, glasses, rows);
            }
            named
        }
        _ => false,
    }
}

impl Act {
    /// 文書の面の値を変える操作（[`Act::Batch`] にまとめるもの）
    fn is_value(&self) -> bool {
        matches!(
            self,
            Act::Edit { .. } | Act::Fields { .. } | Act::Data { .. }
        )
    }
}

/// 面の値の変更が 2 つ以上なら [`Act::Batch`] 1 つにまとめる（ほかの操作・断った理由はそのまま後に）
pub fn batch(acts: Vec<Act>) -> Vec<Act> {
    let (vals, rest): (Vec<Act>, Vec<Act>) = acts.into_iter().partition(Act::is_value);
    let mut out = if vals.len() > 1 {
        vec![Act::Batch(vals)]
    } else {
        vals
    };
    out.extend(rest);
    out
}

/// 右の設定で、面 j の材料を字 text に変える操作。num は数の欄で変えたなら、その数の番号（[`super::MatNum::i`]）で、選んだ行 sel
/// のうち面 j と同じ種類で直接指定した材料のその数だけを変える（ほかの数はそれぞれの行のまま）。種類・名前を変えたなら None で、
/// 選んだ行の全部を同じ材料にする
pub fn material_acts(
    rows: &[Row],
    j: usize,
    text: &str,
    num: Option<usize>,
    sel: &[usize],
) -> Vec<Act> {
    let Some(r) = rows.get(j) else {
        return Vec::new();
    };
    // νd を 0 にすると種類が変わるので、変える前の種類で比べる
    let kind = MatKind::of(&r.material);
    let one = num.and_then(|i| Some((i, mat_nums(text)?[i])));
    let inner = |k: usize| k > 0 && k + 1 < rows.len();
    let to = |k: usize| -> Option<Act> {
        let r = rows.get(k)?;
        let t = match one {
            Some(_) if MatKind::of(&r.material) != kind => return None,
            // モデルガラスの数は、その数だけを書く（状態がほかの数を持っていても混ぜない）。物体面・像面と、νd を 0 にする
            // （屈折率だけにする）変更は材料ごと
            Some((i, x)) if kind == MatKind::Model && !(i == 1 && x == 0.0) && inner(k) => {
                let same = mat_nums(&r.material).is_some_and(|v| v[i] == x);
                let fields = Map::from_iter([(MODEL_NUMS[i].to_string(), json!(x))]);
                return (!same).then_some(Act::Fields { j: k, fields });
            }
            Some((i, x)) => with_mat_num(&r.material, i, x),
            None => text.to_string(),
        };
        commit_act(r, k, Col::Material, &t)
    };
    sel.iter().filter_map(|&k| to(k)).collect()
}

/// 今の行 j の面の値の変更を、選んだ行 sel（j を含む 2 行以上のとき）の全部に広げて 1 つの操作に。変えられない
/// 行（ro が理由を返す行。Fields・Data は曲率半径の列で見る）と、面の誤差の値の合わない行は飛ばす。ほかの操作はそのまま
pub fn fan_out(
    acts: Vec<Act>,
    j: usize,
    sel: &[usize],
    ro: &dyn Fn(usize, Col) -> Option<String>,
    rows: &[Row],
) -> Vec<Act> {
    if sel.len() < 2 || !sel.contains(&j) {
        return acts;
    }
    let mut out = Vec::new();
    for a in acts {
        match a {
            Act::Edit { j: aj, col, value } if aj == j => {
                out.extend(
                    sel.iter()
                        .filter(|&&k| ro(k, col).is_none())
                        .map(|&k| Act::Edit {
                            j: k,
                            col,
                            value: value.clone(),
                        }),
                );
            }
            Act::Fields { j: aj, fields } if aj == j => {
                out.extend(sel.iter().filter(|&&k| ro(k, Col::R).is_none()).map(|&k| {
                    Act::Fields {
                        j: k,
                        fields: fields.clone(),
                    }
                }));
            }
            Act::Data { j: aj, data } if aj == j => {
                let others = figure::for_others(&data);
                out.extend(
                    sel.iter()
                        .filter(|&&k| ro(k, Col::R).is_none())
                        .filter(|&&k| k == j || rows.get(k).is_none_or(|r| figure::fits(r, &data)))
                        .map(|&k| Act::Data {
                            j: k,
                            data: if k == j { &data } else { &others }.clone(),
                        }),
                );
            }
            a => out.push(a),
        }
    }
    batch(out)
}
