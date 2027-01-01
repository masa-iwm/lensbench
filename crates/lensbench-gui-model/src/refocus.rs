//! 像面を近軸の焦点（軸上の物点の近軸像）か、RMS スポットが最小の位置へ動かすところの決まり

use crate::lens_data::Row;
use lensbench_core::text::fmt_num;
use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::fig_edit::{last_gap_differs, lengthen_last, END_GAP};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::doc_ops::DocOp;
use lensbench_project::Project;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// 像面を動かす頼み
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refocus {
    /// 要素を足した続き: 像が近くに実像としてできるときだけ動かす（[`FocusPoint::near`]）
    Added,
    /// メニューで近軸の焦点を選んだ: どこにあっても動かす。無ければ誤り
    Asked,
    /// メニューで最小スポットを選んだ: 視野・波長のウェイトつきの RMS スポットが最小の位置へ。無ければ誤り
    Spot,
}

impl Refocus {
    /// 利用者が選んだ頼みか（動かせなければ誤りにする）
    pub fn asked(self) -> bool {
        self != Refocus::Added
    }

    /// 操作の名前（メニュー・元に戻す）
    pub fn label(self) -> &'static str {
        match self {
            Refocus::Added | Refocus::Asked => tr("Image at paraxial focus"),
            Refocus::Spot => tr("Image at smallest spot"),
        }
    }

    /// 操作の説明
    pub fn tip(self) -> &'static str {
        match self {
            Refocus::Added | Refocus::Asked => {
                tr("Set the last air gap to where a thin on-axis ray crosses the axis")
            }
            Refocus::Spot => tr(
                "Set the last air gap to where the RMS spot radius is smallest, over all fields and wavelengths with their weights",
            ),
        }
    }

    /// 位置を求める解析と引数。`last` は像面の前の面の番号
    pub fn analysis(self, last: usize) -> (&'static str, Map<String, Value>) {
        let (cmd, key, value) = match self {
            Refocus::Added | Refocus::Asked => ("cardinal", "last", json!(last)),
            Refocus::Spot => ("spot", "best_focus", json!(true)),
        };
        (cmd, Map::from_iter([(key.to_string(), value)]))
    }

    /// 利用者が選んで動かした知らせ: 最後の間隔が was から gap に変わった（was が無い・同じなら、今の値だけ）
    pub fn moved(self, was: Option<f64>, gap: f64) -> String {
        let now = mm(gap);
        match (self, was.map(mm).filter(|w| *w != now)) {
            (Refocus::Spot, Some(w)) => trf(
                "Moved the image to the smallest spot (last air {} mm, was {} mm)",
                &[&now, &w],
            ),
            (_, Some(w)) => trf(
                "Moved the image to the paraxial focus (last air {} mm, was {} mm)",
                &[&now, &w],
            ),
            (Refocus::Spot, None) => trf("Image at smallest spot (last air {} mm)", &[&now]),
            (_, None) => trf("Image at paraxial focus (last air {} mm)", &[&now]),
        }
    }

    /// 並びの最後に要素を足した続きの知らせ: 足した要素の前の間隔が was（足す前の最後の間隔）から [`END_GAP`] に変わったことと、
    /// 像面を動かした先の間隔 gap（動かさなかったら None）
    pub fn added(was: Option<LastGap>, gap: Option<f64>) -> String {
        let at = match gap {
            Some(g) => trf("Image at paraxial focus (last air {} mm)", &[&mm(g)]),
            None => tr(
                "The image was not moved (the added element forms no real paraxial image nearby)",
            )
            .into(),
        };
        let differs = was.filter(|w| w.differs).map(|_| {
            tr("The differences between the states are now in the gap after the added element")
                .to_string()
        });
        let notes = [end_gap_note(was.map(|w| w.t)), differs, Some(at)];
        notes.into_iter().flatten().collect::<Vec<_>>().join(" / ")
    }

    /// 位置が無いときの理由
    pub fn none(self) -> &'static str {
        match self {
            Refocus::Added | Refocus::Asked => {
                tr("No paraxial focus (the light leaves the system parallel to the axis)")
            }
            Refocus::Spot => tr("The position of the smallest spot could not be found"),
        }
    }
}

/// 知らせに出す長さ [mm]
fn mm(t: f64) -> String {
    fmt_num((t * 1e4).round() / 1e4)
}

/// 並びの最後に要素を足して、前の最後の間隔 was（打った値かもしれない）を [`END_GAP`] に変えた知らせ。変わらなければ None
fn end_gap_note(was: Option<f64>) -> Option<String> {
    let (was, now) = (mm(was?), mm(END_GAP));
    (was != now).then(|| {
        trf(
            "The gap before the added element is {} mm (was {} mm)",
            &[&now, &was],
        )
    })
}

/// 像面の前の面から見た、像面を動かす先
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FocusPoint {
    /// 面の局所の z（面の表の厚みと同じ向き。鏡が奇数枚なら光の進む向きと逆）
    pub z: f64,
    /// 光の進む向きに正の距離（空気のブロックの厚み）
    pub gap: f64,
    /// 焦点距離（アフォーカルなら無い）
    efl: Option<f64>,
}

/// 足した要素の前の間隔の、足す前の値
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LastGap {
    /// 見ている状態の長さ
    pub t: f64,
    /// 状態で違うか
    pub differs: bool,
}

/// 文書 p の並び old に要素を足して now になったときの、足した要素の前の間隔の、足す前の値。足した所（BS の口の先のこともある）の
/// すぐ前の要素の後で見る。[`END_GAP`] に変わった所でなければ None。[`Refocus::added`] に渡す
pub fn gap_before_added(p: &Project, old: &DocView, now: &DocView) -> Option<LastGap> {
    let was = old.ids();
    let ids = now.ids();
    let i = ids.iter().position(|id| !was.contains(id))?;
    let before = i.checked_sub(1)?;
    let k = was.iter().position(|id| *id == ids[before])?;
    (now.rows[before].after == END_GAP).then(|| LastGap {
        t: old.rows[k].after,
        // 状態ごとの違いが足した要素の後ろへ移るのは、並びの最後の間隔だけ
        differs: k + 1 == old.rows.len() && last_gap_differs(p, old),
    })
}

/// 並びの最後に足した要素の後の間隔を近軸の焦点 to までにする操作: 今の系の面の表 rows の像面までの間隔から動く分だけ、基本と
/// 全部の状態で延ばす（足した要素は全部の状態に入る）。後ろに間隔の無い要素が最後なら None
pub fn added_ops(
    p: &Project,
    v: &DocView,
    rows: &[Row],
    to: &FocusPoint,
) -> Option<Result<Vec<DocOp>, String>> {
    lengthen_last(p, v, to.gap - image_gap(rows)?)
}

/// 組んだ系の面の表 rows の、像面の前の面から像面までの間隔（光の進む向きに正）。選んで像面を動かすときの
/// [`Refocus::moved`] の was に使う。外した要素の後の空気や、空気で残した長さも入る
pub fn image_gap(rows: &[Row]) -> Option<f64> {
    let last = rows.len().checked_sub(2)?;
    let mirrors = (rows[..=last].iter()).filter(|r| r.material.eq_ignore_ascii_case("MIRROR"));
    let t = rows[last].t;
    Some(if mirrors.count() % 2 == 1 { -t } else { t })
}

/// 要素を足した続きで像面を動かす距離の上限（焦点距離の倍数。物体が焦点のすぐ近くにあると、像ははるか遠くになる）
const NEAR: f64 = 100.0;

impl FocusPoint {
    /// 頼み how の解析（[`Refocus::analysis`]）の結果 v から。光が軸に平行なら（像が無限遠なら）None
    pub fn of(how: Refocus, v: &Value) -> Option<FocusPoint> {
        if how == Refocus::Spot {
            let at = |k: &str| v["best_focus"][k].as_f64().filter(|x| x.is_finite());
            return Some(FocusPoint {
                z: at("thickness")?,
                gap: at("distance")?,
                efl: None,
            });
        }
        let z = v.get("paraxial_image")?.as_f64()?;
        // 像の空間の屈折率は、鏡が奇数枚なら負
        let n = v.pointer("/index/image")?.as_f64()?;
        let efl = v.get("efl").and_then(Value::as_f64);
        (z.is_finite() && n != 0.0).then(|| FocusPoint {
            z,
            gap: if n < 0.0 { -z } else { z },
            efl: efl.filter(|f| f.is_finite()),
        })
    }

    /// 頼み how で動かしてよいか
    pub fn allows(&self, how: Refocus) -> bool {
        how.asked() || self.near()
    }

    /// 近くの実像か
    fn near(&self) -> bool {
        self.gap > 0.0 && self.efl.is_none_or(|f| self.gap <= NEAR * f.abs())
    }
}
