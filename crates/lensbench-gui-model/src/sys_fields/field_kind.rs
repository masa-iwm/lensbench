//! 視野の種類を変えたときの、点の値の換算。数をそのまま残すと、0.5 mm の物体高が知らせなしに 0.5° になる

use lensbench_core::system::FieldKind;
use lensbench_core::text::fmt_sig;
use lensbench_docedit::sysset::{field_unit, FieldPt};
use lensbench_gui_base::i18n::{tr, trf};
use serde_json::Value;

use super::SysForm;

/// 換算した値の有効数字の桁
const DIGITS: i32 = 6;

/// 組んである系の、物体空間の傾き 1 の近軸主光線の、物体の高さと近軸の像高 [mm]（`info` の `heights_per_slope`）
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct ChiefHeights {
    object: Option<f64>,
    image: Option<f64>,
}

impl ChiefHeights {
    pub fn of(info: &Value) -> ChiefHeights {
        let of = |k: &str| {
            info["heights_per_slope"][k]
                .as_f64()
                .filter(|x| x.is_finite() && *x != 0.0)
        };
        ChiefHeights {
            object: of("object"),
            image: of("image"),
        }
    }

    /// 種類 `k` の値（角度は tan で別に扱う）
    fn scale(self, k: FieldKind) -> Option<f64> {
        match k {
            FieldKind::Angle => Some(1.0),
            FieldKind::ObjectHeight => self.object,
            FieldKind::ParaxialImageHeight | FieldKind::RealImageHeight => self.image,
            FieldKind::Solve => None,
        }
    }
}

/// 種類を変えた後に欄の下に出す文。種類か点をさらに変えたら（元に戻すも）消える
#[derive(Debug, Clone, PartialEq)]
pub struct FieldNote {
    kind: FieldKind,
    fields: Vec<FieldPt>,
    text: String,
}

impl FieldNote {
    /// 今の欄の値に当たる文
    pub fn shown(&self, f: &SysForm) -> Option<&str> {
        (self.kind == f.field_kind && self.fields == f.fields).then_some(self.text.as_str())
    }
}

/// 種類 `was` の値だった欄 `f` の点を、今の種類の値にする。近軸の主光線が変わらないように、組んである系の値 `by` で
/// 換算する（物体を無限遠に変えて組めなくなったときは、変える前の系の値）。換算できないときは数を残し、そう書く
pub fn change_field_kind(f: &mut SysForm, was: FieldKind, by: ChiefHeights) -> Option<FieldNote> {
    let to = f.field_kind;
    if to == was || same_value(was, to) || f.fields.iter().all(|p| p.x == 0.0 && p.y == 0.0) {
        return None;
    }
    let old = f.fields.clone();
    // 物体側テレセントリックの入射瞳は無限遠なので、角度と高さは対応しない（1 mm が 0° になる）
    let apart = f.telecentric && [was, to].contains(&FieldKind::Angle);
    let new = converted(&old, was, to, by).filter(|_| !apart);
    let text = match new {
        Some(new) => {
            f.fields = new;
            let k = (0..old.len()).max_by(|&a, &b| size(&old[a]).total_cmp(&size(&old[b])))?;
            let (a, b) = (largest(&old[k]), largest(&f.fields[k]));
            trf(
                "The field values were converted so that the paraxial chief rays stay the same ({} → {})",
                &[&with_unit(a, was), &with_unit(b, to)],
            )
        }
        None => tr("The field values were not converted: the numbers are the same as before, but they now mean the new field type").into(),
    };
    Some(FieldNote {
        kind: to,
        fields: f.fields.clone(),
        text,
    })
}

/// 同じ数が同じ視野を指す種類（近軸と実光線の像高は、歪みの分だけ違う）
fn same_value(a: FieldKind, b: FieldKind) -> bool {
    let image = |k| {
        matches!(
            k,
            FieldKind::ParaxialImageHeight | FieldKind::RealImageHeight
        )
    };
    image(a) && image(b)
}

fn size(p: &FieldPt) -> f64 {
    p.x.hypot(p.y)
}

/// 点の x・y のうち大きいほう
fn largest(p: &FieldPt) -> f64 {
    if p.x.abs() > p.y.abs() {
        p.x
    } else {
        p.y
    }
}

fn with_unit(x: f64, k: FieldKind) -> String {
    format!("{}{}", fmt_sig(x, 3), field_unit(k))
}

fn converted(
    l: &[FieldPt],
    from: FieldKind,
    to: FieldKind,
    by: ChiefHeights,
) -> Option<Vec<FieldPt>> {
    let (a, b) = (by.scale(from)?, by.scale(to)?);
    let one = |x: f64| -> Option<f64> {
        let slope = match from {
            FieldKind::Angle if x.abs() >= 90.0 => return None,
            FieldKind::Angle => x.to_radians().tan(),
            _ => x / a,
        };
        let y = match to {
            FieldKind::Angle => slope.atan().to_degrees(),
            _ => slope * b,
        };
        y.is_finite().then(|| rounded(y))
    };
    (l.iter())
        .map(|p| {
            Some(FieldPt {
                x: one(p.x)?,
                y: one(p.y)?,
                ..*p
            })
        })
        .collect()
}

/// 有効数字 [`DIGITS`] 桁に丸めた値（−0 は 0）。それより 2 桁短い数と 1e-5 倍まで同じなら、その短い数（丸めた値を換算し直しても、
/// 元のきりのよい数に戻る）
fn rounded(x: f64) -> f64 {
    let to = |digits: usize| {
        let t = format!("{x:.*e}", digits - 1);
        t.parse::<f64>().unwrap_or(x) + 0.0
    };
    let short = to(DIGITS as usize - 2);
    if (short - x).abs() <= 1e-5 * x.abs() {
        short
    } else {
        to(DIGITS as usize)
    }
}
