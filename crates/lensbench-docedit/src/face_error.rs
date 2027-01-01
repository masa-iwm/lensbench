//! 面の誤差の大きさの決め方（倍率か PV・RMS か）と単位。誤差に 1 つだけある決まりで、数（`size.value`・`scale`）はそれで読む。
//! 決め方か単位を替えるときは、誤差の大きさが変わらないように、基本とどの状態の数も換算する

use crate::elem::prelude::*;
use crate::elem::{Block, ElemKind, SurfKind};
use crate::face_items::{is_figure, join_figure, FIGURE};
use crate::i18n::tr;
use lensbench_core::figure::{FigureError, Measure, Size, SizeUnit};
use lensbench_project::surface_edit::{figure_joined, figure_row};
use serde_json::{json, Value};

/// 大きさの決め方と単位（None は倍率）
type Basis = Option<(Measure, SizeUnit)>;

/// 誤差の値 v（ファイルの形）の大きさの決め方と単位
fn basis(v: &Value) -> Basis {
    let s = &v["size"];
    let m = serde_json::from_value(s["measure"].clone()).ok()?;
    Some((
        m,
        serde_json::from_value(s["unit"].clone()).unwrap_or_default(),
    ))
}

/// 上書き v が大きさの決め方か単位を書くか
fn says_basis(v: &Value) -> bool {
    let Some(s) = v.get("size") else { return false };
    s.is_null() || s.get("measure").is_some() || s.get("unit").is_some()
}

/// 上書き v が大きさの数を書くか
fn says_number(v: &Value) -> bool {
    v["size"].get("value").is_some() || v.get("scale").is_some_and(|x| !x.is_null())
}

/// 丸めの端数を見せない
fn tidy(x: f64) -> f64 {
    format!("{x:.9e}").parse().unwrap_or(x)
}

/// 誤差 e の今の大きさを、誤差の値 to（ファイルの形、数は無くてよい）の決め方と単位で言った数
pub fn number_in(e: &FigureError, to: &Value) -> Result<f64, String> {
    if basis(to).is_none() {
        return Ok(tidy(e.gain()));
    }
    let mut s = to["size"].clone();
    s["value"] = json!(0.0);
    let s: Size = serde_json::from_value(s).map_err(|e| format!("figure_error: {e}"))?;
    let same = |o: &&Size| (o.measure, o.radius) == (s.measure, s.radius);
    if let Some(o) = e.size().filter(same) {
        return Ok(tidy(o.value * o.unit_mm()? / s.unit_mm()?));
    }
    if e.gain() < 0.0 {
        return Err(tr("A negative scale can't be written as a size").into());
    }
    let own = e.measure(s.measure, s.radius);
    if !(own > 0.0 && own.is_finite()) {
        return Err(tr(
            "The figure error is flat, so it has no size. Pick a shape, set the coefficients or load data first",
        )
        .into());
    }
    Ok(tidy(own * e.gain() / s.unit_mm()?))
}

/// 決め方が to の誤差の数 x の、上書きの書き方
fn number_part(to: &Value, x: f64) -> Value {
    match basis(to) {
        None => json!({ "scale": x }),
        Some(_) => json!({ "size": { "value": x } }),
    }
}

/// 面の行の誤差 row に上書き edit を重ねた誤差
fn read(row: Option<&Value>, edit: &Value, turned: bool) -> Option<FigureError> {
    serde_json::from_value(figure_row(row, edit, turned).ok()?).ok()
}

/// 要素の面が持つ面の誤差のうち、文書に書いてあるもの
#[derive(Default)]
pub(crate) struct Written {
    /// 中身（面の行）の誤差に上書きを重ねた値。無ければ null
    all: Value,
    row: Option<Value>,
    edit: Value,
    /// 行と上書きの向きが反対か
    turned: bool,
    /// 読めた誤差（読んだファイルの中だけにある誤差は、上書きが大きさだけだと読めない）。大きい格子では読むのも測るのも
    /// 遅いので、要るまで読まない
    error: std::cell::OnceCell<Option<FigureError>>,
}

impl Written {
    /// 要素 b の面 rel の誤差
    pub(crate) fn of(b: &Block, rel: usize) -> Written {
        let turned = b.reversed();
        let rows = match b.kind() {
            ElemKind::Lens => b.lens_rows(),
            ElemKind::Surfaces => b.surf_rows(),
            _ => Vec::new(),
        };
        let mut rows = rows.iter().filter(|r| r.kind != SurfKind::Coordbrk);
        let row = match turned && b.kind() == ElemKind::Lens {
            true => rows.nth_back(rel),
            false => rows.nth(rel),
        };
        let row = row.and_then(|r| r.more.get(FIGURE)).cloned();
        let edits = b.edits();
        let ours: Vec<_> = (edits.into_iter())
            .filter(|e| e.surface == rel && is_figure(&e.field))
            .collect();
        let edit = join_figure(&ours).pop().map(|e| e.value);
        let all = match (&row, &edit) {
            (_, Some(Value::Null)) => Value::Null,
            (Some(r), Some(e)) => figure_joined(r, e),
            (r, e) => r.clone().or(e.clone()).unwrap_or_default(),
        };
        Written {
            all,
            row,
            edit: edit.unwrap_or_else(|| json!({})),
            turned,
            error: Default::default(),
        }
    }

    fn error(&self) -> Option<&FigureError> {
        let read = || read(self.row.as_ref(), &self.edit, self.turned);
        self.error.get_or_init(read).as_ref()
    }

    /// 誤差の中身が文書にあるか
    fn here(&self) -> bool {
        ["zernike", "grid", "added"]
            .iter()
            .any(|k| self.all[*k].is_object())
    }

    /// 上書き v を重ねた誤差の値
    pub(crate) fn with(&self, v: &Value) -> Value {
        figure_joined(&self.all, v)
    }

    /// 上書き v が、大きさの決め方か単位を替えるか（今の誤差が文書に無ければ、書いてあれば替えるとみる）
    pub(crate) fn recast_by(&self, v: &Value) -> bool {
        if !v.is_object() {
            return false;
        }
        match self.here() {
            true => basis(&self.all) != basis(&self.with(v)),
            false => says_basis(v),
        }
    }

    /// 今の大きさを、誤差の値 to の決め方と単位で書く上書き
    pub(crate) fn as_in(&self, to: &Value) -> Result<Value, String> {
        Ok(number_part(to, number_in(self.known()?, to)?))
    }

    /// 文書から読めた誤差
    pub(crate) fn known(&self) -> Result<&FigureError, String> {
        self.error().ok_or_else(|| {
            tr("the figure error itself is in the imported file, not in this document").into()
        })
    }

    /// 上書き v を重ねた後の誤差
    pub(crate) fn then(&self, v: &Value) -> Written {
        let all = self.with(v);
        Written {
            edit: all.clone(),
            all,
            ..Written::default()
        }
    }

    /// 決め方か単位だけを替えて数を書いていない上書き v に、大きさの変わらない数を足す。倍率の誤差に、測り方の無い大きさは書けない
    pub(crate) fn filled(&self, v: &Value) -> Result<Value, String> {
        let part = v["size"].is_object() && self.here();
        if part && basis(&self.with(v)).is_none() {
            return Err(tr("This figure error is given by a scale, not by a size").into());
        }
        if says_number(v) || !self.recast_by(v) {
            return Ok(v.clone());
        }
        // 誤差の無い面なら、書いたまま（足りない項目は書く所で断る）
        if self.all.is_null() && v.get("size").is_some_and(Value::is_null) {
            return Ok(v.clone());
        }
        Ok(figure_joined(v, &self.as_in(&self.with(v))?))
    }

    /// 中身と大きさが、誤差 o と同じか（基本から受け継いだ誤差）
    pub(crate) fn like(&self, o: &Written) -> bool {
        let part = |w: &Written| {
            let d = w.error()?.data();
            Some((d.zern, d.grid, d.size, d.scale))
        };
        part(self).is_some_and(|a| part(o) == Some(a))
    }

    /// 中身に掛ける数
    fn gain(&self) -> Option<f64> {
        self.error().map(FigureError::gain)
    }

    /// 大きさが、前の誤差 was と同じか
    pub(crate) fn sized_as(&self, was: &Written) -> bool {
        match (self.gain(), was.gain()) {
            (Some(a), Some(b)) => (a - b).abs() <= 1e-8 * b.abs(),
            _ => false,
        }
    }

    /// この誤差の大きさを was に戻す、面の値の名前と数
    pub(crate) fn back_to(&self, was: &Written) -> Result<(&'static str, Value), String> {
        let v = was.as_in(&self.all)?;
        Ok(match v.get("scale") {
            Some(x) => ("err_scale", x.clone()),
            None => ("err_size", v["size"]["value"].clone()),
        })
    }
}
