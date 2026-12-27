//! 視野の種類を変えたときの、点の値の換算。数をそのまま残すと、0.5 mm の物体高が知らせなしに 0.5° になる

use lensbench_core::system::{FieldKind, FieldValues};
use lensbench_core::text::fmt_sig;
use lensbench_docedit::sysset::{field_unit, FieldPt};
use lensbench_gui_base::i18n::{tr, trf};
use serde::Deserialize;
use serde_json::Value;

use super::SysForm;

/// 換算した値の有効数字の桁
const DIGITS: i32 = 6;
/// 短い数に寄せる幅（値に対する比）
const ROUND: f64 = 1e-5;

/// 組んである系の、視野の値の換算に使う値（`info` の `field_values` と `heights_per_slope`）
#[derive(Debug, Default, Clone, PartialEq)]
pub struct KindValues {
    /// 視野ごとの、同じ主光線の種類ごとの値（実像高は実光線で求めたもの）
    fields: Vec<FieldValues>,
    /// 物体空間の傾き 1 の近軸主光線の、物体の高さと近軸の像高 [mm]。組んだ後に書き換えた点（`fields` に無い）に使う
    object: Option<f64>,
    image: Option<f64>,
}

impl KindValues {
    pub fn of(info: &Value) -> KindValues {
        let of = |k: &str| {
            info["heights_per_slope"][k]
                .as_f64()
                .filter(|x| x.is_finite() && *x != 0.0)
        };
        KindValues {
            fields: Vec::deserialize(&info["field_values"]).unwrap_or_default(),
            object: of("object"),
            image: of("image"),
        }
    }

    /// 点 (x, y)（種類 `from`）の、種類 `to` の値。組んである系の視野の点ならその主光線の値、ほかは近軸の倍率で換算する
    /// （実像高は実光線を追わないと分からないので、換算できない）
    fn convert(&self, p: [f64; 2], from: FieldKind, to: FieldKind) -> Option<[f64; 2]> {
        // 欄の値は丸めてあるので、丸めの幅の中なら同じ点
        let same = |a: [f64; 2]| {
            let width = 1.1 * ROUND * p[0].abs().max(p[1].abs());
            (0..2).all(|k| (a[k] - p[k]).abs() <= width)
        };
        let mut known = self.fields.iter();
        if let Some(v) = known.find(|v| v.of(from).is_some_and(same)) {
            return v.of(to);
        }
        if p == [0.0; 2] && ![from, to].contains(&FieldKind::Solve) {
            return Some(p);
        }
        let (a, b) = (self.scale(from)?, self.scale(to)?);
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
            y.is_finite().then_some(y)
        };
        Some([one(p[0])?, one(p[1])?])
    }

    /// 近軸で決まる種類 `k` の、傾き 1 の値（角度は tan で別に扱う）
    fn scale(&self, k: FieldKind) -> Option<f64> {
        match k {
            FieldKind::Angle => Some(1.0),
            FieldKind::ObjectHeight => self.object,
            FieldKind::ParaxialImageHeight => self.image,
            FieldKind::RealImageHeight | FieldKind::Solve => None,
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

/// 種類 `was` の値だった欄 `f` の点を、今の種類の値にする。主光線が変わらないように、組んである系の値 `by` で
/// 換算する（物体を無限遠に変えて組めなくなったときは、変える前の系の値）。換算できないときは数を残し、そう書く
pub fn change_field_kind(f: &mut SysForm, was: FieldKind, by: &KindValues) -> Option<FieldNote> {
    let to = f.field_kind;
    if to == was {
        return None;
    }
    let axis = |l: &[FieldPt]| l.iter().all(|p| p.x == 0.0 && p.y == 0.0);
    let old = f.fields.clone();
    // 物体側テレセントリックの入射瞳は無限遠なので、角度と高さは対応しない（1 mm が 0° になる）
    let apart = f.telecentric && [was, to].contains(&FieldKind::Angle);
    let one = |(i, p): (usize, &FieldPt)| {
        let v = by.convert([p.x, p.y], was, to).filter(|_| !apart);
        v.map(|[x, y]| FieldPt { x, y, ..*p }).ok_or(i)
    };
    let new: Result<Vec<_>, usize> = old.iter().enumerate().map(one).collect();
    let new = new.map(|mut l| {
        // 最大の視野に比べて無いに等しい値（解いた値の桁落ち）は 0
        let none = 1e-8 * l.iter().map(size).fold(0.0, f64::max);
        let tidy = |a: f64| if a.abs() <= none { 0.0 } else { rounded(a) };
        for p in &mut l {
            (p.x, p.y) = (tidy(p.x), tidy(p.y));
        }
        l
    });
    // 軸上だけのまま変わらない（偏心のある系の実像高は 0 でない）
    if axis(&old) && new.as_ref().map_or(true, |l| axis(l)) {
        return None;
    }
    let text = match new {
        Ok(new) => {
            f.fields = new;
            let k = (0..old.len()).max_by(|&a, &b| size(&old[a]).total_cmp(&size(&old[b])))?;
            let (a, b) = (largest(&old[k]), largest(&f.fields[k]));
            trf(
                "The field values were converted so that the chief rays stay the same ({} → {})",
                &[&with_unit(a, was), &with_unit(b, to)],
            )
        }
        Err(i) => {
            let real = [was, to].contains(&FieldKind::RealImageHeight);
            if real && !apart && !by.fields.is_empty() {
                trf(
                    "The field values were not converted: the real chief ray of field {} doesn't reach the image, or another chief ray has the same image height (for a wide field, turn on ray aiming before changing the type). The numbers are the same as before, but they now mean the new field type",
                    &[&(i + 1)],
                )
            } else {
                tr("The field values were not converted: the numbers are the same as before, but they now mean the new field type").into()
            }
        }
    };
    Some(FieldNote {
        kind: to,
        fields: f.fields.clone(),
        text,
    })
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

/// 有効数字 [`DIGITS`] 桁に丸めた値（−0 は 0）。それより 2 桁短い数と [`ROUND`] 倍まで同じなら、その短い数（丸めた値を換算し直しても、
/// 元のきりのよい数に戻る）
fn rounded(x: f64) -> f64 {
    let to = |digits: usize| {
        let t = format!("{x:.*e}", digits - 1);
        t.parse::<f64>().unwrap_or(x) + 0.0
    };
    let short = to(DIGITS as usize - 2);
    if (short - x).abs() <= ROUND * x.abs() {
        short
    } else {
        to(DIGITS as usize)
    }
}
