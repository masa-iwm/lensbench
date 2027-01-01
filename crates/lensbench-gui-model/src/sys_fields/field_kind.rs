//! 視野の種類・射影方式を変えたときの、点の値の換算。数をそのまま残すと、0.5 mm の物体高が知らせなしに 0.5° になる

use lensbench_core::projection::Projection;
use lensbench_core::system::{angle_dir, dir_angles, tidy_fields, FieldKind, FieldValues};
use lensbench_core::text::{fmt_sig, TIDY_DIGITS, TIDY_ROUND};
use lensbench_docedit::sys_parts::{SysHead, SysParts};
use lensbench_docedit::sysset::{field_unit, Choice, FieldPt};
use lensbench_gui_base::i18n::{tr, trf};
use serde::Deserialize;
use serde_json::Value;

use super::SysForm;
use crate::key_numbers::projection_of;

/// 組んである系の、視野の値の換算に使う値（`info` の `field_values`・`heights_per_slope`・`projection`）
#[derive(Debug, Default, Clone, PartialEq)]
pub struct KindValues {
    /// 視野ごとの、同じ主光線の種類ごとの値（実像高は実光線で求めたもの）
    fields: Vec<FieldValues>,
    /// 物体空間の傾き 1 の近軸主光線の、物体の高さと近軸の像高 [mm]。組んだ後に書き換えた点（`fields` に無い）に使う
    object: Option<f64>,
    image: Option<f64>,
    /// `fields` の近軸像高の射影方式
    projection: Projection,
}

/// 値の意味: 視野の種類と、近軸像高の射影方式
type Meaning<'a> = (FieldKind, &'a Projection);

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
            projection: projection_of(info),
        }
    }

    /// 点 (x, y)（意味 `from`）の、意味 `to` の値。組んである系の視野の点ならその主光線の値、ほかは近軸の倍率で換算する
    /// （実像高は実光線を追わないと分からないので、換算できない）
    fn convert(&self, p: [f64; 2], from: Meaning, to: Meaning) -> Option<[f64; 2]> {
        // 欄の値は丸めてあるので、丸めの幅の中なら同じ点
        let same = |a: [f64; 2]| {
            let width = 1.1 * TIDY_ROUND * p[0].abs().max(p[1].abs());
            (0..2).all(|k| (a[k] - p[k]).abs() <= width)
        };
        let mut known = self.fields.iter();
        if let Some(v) = known.find(|v| self.known(v, from).is_some_and(same)) {
            return self.known(v, to);
        }
        if p == [0.0; 2] && ![from.0, to.0].contains(&FieldKind::Solve) {
            return Some(p);
        }
        let v = self.value(self.direction(p, from)?, to)?;
        v.iter().all(|a| a.is_finite()).then_some(v)
    }

    /// 像高で書いた視野 `f` の画角の行（点の順）。角度の分からない点（実像高を書き換えた後、組み直すまで）があれば None
    pub fn angles(&self, f: &SysForm) -> Option<String> {
        let image = [FieldKind::ParaxialImageHeight, FieldKind::RealImageHeight];
        if !image.contains(&f.field_kind) || f.telecentric || on_axis(&f.fields) {
            return None;
        }
        let p = &f.projection;
        let one = |a: &FieldPt| {
            let [x, y] = self.convert([a.x, a.y], (f.field_kind, p), (FieldKind::Angle, p))?;
            let n = |v: f64| fmt_sig(if v.abs() < 1e-6 { 0.0 } else { v }, 4);
            Some(match (a.x, a.y) {
                (0.0, _) => format!("{}°", n(y)),
                (_, 0.0) => format!("{}°", n(x)),
                _ => format!("({}°, {}°)", n(x), n(y)),
            })
        };
        let l: Option<Vec<_>> = f.fields.iter().map(one).collect();
        Some(trf("Field angles: {}", &[&l?.join(", ")]))
    }

    /// 組んである系の視野 v の、意味 `m` の値。近軸像高は組んだ系の射影方式の値なので、ほかの方式なら角度から
    fn known(&self, v: &FieldValues, m: Meaning) -> Option<[f64; 2]> {
        if m.0 == FieldKind::ParaxialImageHeight && *m.1 != self.projection {
            return self.value(self.direction(v.angle?, (FieldKind::Angle, m.1))?, m);
        }
        v.of(m.0)
    }

    /// 意味 `m` の値 p の、近軸主光線の物体側の向き（長さは決めない）
    fn direction(&self, p: [f64; 2], (kind, projection): Meaning) -> Option<[f64; 3]> {
        match kind {
            FieldKind::Angle => angle_dir(p[0], p[1]).ok(),
            FieldKind::ObjectHeight => self.object.map(|a| [p[0] / a, p[1] / a, 1.0]),
            FieldKind::ParaxialImageHeight => {
                let (f, h) = (self.image?, p[0].hypot(p[1]));
                if h == 0.0 {
                    return Some([0.0, 0.0, 1.0]);
                }
                let (sin, cos) = projection.angle(h / f.abs())?.sin_cos();
                // f が負なら像は反対側
                let k = f.signum() * sin / h;
                Some([k * p[0], k * p[1], cos])
            }
            FieldKind::RealImageHeight | FieldKind::Solve => None,
        }
    }

    /// 物体側の向き d の近軸主光線の、意味 `m` の値（[`KindValues::direction`] の逆）
    fn value(&self, d: [f64; 3], (kind, projection): Meaning) -> Option<[f64; 2]> {
        let [l, m, n] = d;
        match kind {
            FieldKind::Angle => Some(dir_angles(d)),
            FieldKind::ObjectHeight if n > 0.0 => self.object.map(|a| [a * l / n, a * m / n]),
            FieldKind::ParaxialImageHeight => {
                let (f, r) = (self.image?, l.hypot(m));
                if r == 0.0 {
                    return Some([0.0; 2]);
                }
                let k = f * projection.ratio(r.atan2(n))? / r;
                Some([k * l, k * m])
            }
            _ => None,
        }
    }
}

/// 種類か射影方式を変えた後に欄の下に出す文。種類・射影方式・点をさらに変えたら（元に戻すも）消える
#[derive(Debug, Clone, PartialEq)]
pub struct FieldNote {
    kind: FieldKind,
    projection: Projection,
    fields: Vec<FieldPt>,
    text: String,
}

impl FieldNote {
    fn of(f: &SysForm, text: String) -> FieldNote {
        FieldNote {
            kind: f.field_kind,
            projection: f.projection.clone(),
            fields: f.fields.clone(),
            text,
        }
    }

    /// 今の欄の値に当たる文
    pub fn shown(&self, f: &SysForm) -> Option<&str> {
        let same =
            self.kind == f.field_kind && self.projection == f.projection && self.fields == f.fields;
        same.then_some(self.text.as_str())
    }
}

/// 欄 `f` の種類か射影方式を `was` から変えた後: 主光線が変わらないように点の値を換算する（組んである系の値 `by` で）。
/// 欄の下に出す文を返す。`others` は、近軸像高の視野を別に持っていて換算しない所（[`other_heights`]）
pub fn follow_fields(
    f: &mut SysForm,
    was: &SysForm,
    by: &KindValues,
    others: &[String],
) -> Option<FieldNote> {
    if let Some(e) = f.refused.take() {
        return Some(FieldNote::of(f, e));
    }
    if f.projection != was.projection {
        return change_projection(f, &was.projection, by, others);
    }
    change_field_kind(f, was.field_kind, by)
}

/// 近軸像高の視野を別に持つ所の名前: 今の状態が自分の視野を持つなら基本、それと自分の視野を持つほかの状態。`c` は状態の値を
/// 当てていない系の値
pub fn other_heights<C: SysParts + SysHead>(c: &C) -> Vec<String> {
    let kind = |n: &str| c.state_system(n)?.get("fields")?.get("type");
    let own = |n: &str| kind(n).is_some_and(|k| k == FieldKind::ParaxialImageHeight.key());
    let active = c.active_state();
    let base = active.is_some_and(|n| c.state_has_fields(n))
        && c.field_kind() == FieldKind::ParaxialImageHeight;
    let states = c.state_names().filter(|n| Some(*n) != active && own(n));
    (base.then(|| tr("Base")).into_iter().chain(states))
        .map(str::to_string)
        .collect()
}

/// 射影方式 `was` の近軸像高だった欄 `f` の点を、今の射影方式の値にする（ほかの種類の点は変えない）
fn change_projection(
    f: &mut SysForm,
    was: &Projection,
    by: &KindValues,
    others: &[String],
) -> Option<FieldNote> {
    let kind = FieldKind::ParaxialImageHeight;
    let to = f.projection.clone();
    let mut said = Vec::new();
    if f.field_kind == kind && !on_axis(&f.fields) {
        // 物体側テレセントリックには画角が無い
        let known = by.image.is_some() && !f.telecentric;
        let one = |p| known.then(|| by.convert(p, (kind, was), (kind, &to)))?;
        said.push(match converted(&f.fields, one) {
            Ok(new) => {
                let old = std::mem::replace(&mut f.fields, new);
                told(&points(&old), &points(&f.fields), (kind, kind))?
            }
            Err(i) if known => trf(
                "The field values were not converted: the projection {} doesn't reach the field angle of field {}. The numbers are the same as before, but they now mean heights of the new projection",
                &[&to.formula(), &(i + 1)],
            ),
            Err(_) => tr("The field values were not converted: the numbers are the same as before, but they now mean heights of the new projection").into(),
        });
    }
    if !others.is_empty() {
        said.push(trf(
            "The ideal image heights of the fields kept separately were not converted ({}): check their values",
            &[&others.join(", ")],
        ));
    }
    (!said.is_empty()).then(|| FieldNote::of(f, said.join("\n")))
}

fn on_axis(l: &[FieldPt]) -> bool {
    l.iter().all(|p| p.x == 0.0 && p.y == 0.0)
}

/// 点の並びを `one` で換算して丸めたもの。換算できない点があればその番号
fn converted(
    old: &[FieldPt],
    one: impl Fn([f64; 2]) -> Option<[f64; 2]>,
) -> Result<Vec<FieldPt>, usize> {
    let mut l = Vec::with_capacity(old.len());
    for (i, p) in old.iter().enumerate() {
        let [x, y] = one([p.x, p.y]).ok_or(i)?;
        l.push(FieldPt { x, y, ..*p });
    }
    let mut v = points(&l);
    tidy_fields(&mut v);
    for (p, [x, y]) in l.iter_mut().zip(v) {
        (p.x, p.y) = (x, y);
    }
    Ok(l)
}

/// 換算した知らせ。例は、換算する前に最大だった視野
pub(super) fn told(
    old: &[[f64; 2]],
    new: &[[f64; 2]],
    (was, to): (FieldKind, FieldKind),
) -> Option<String> {
    let size = |i: usize| old[i][0].hypot(old[i][1]);
    let k = (0..old.len().min(new.len())).max_by(|&a, &b| size(a).total_cmp(&size(b)))?;
    let (a, b) = (largest(old[k]), largest(new[k]));
    // 3 桁では同じ字になるほど近ければ、欄と同じ桁で
    let near = with_unit(a, was, 3) == with_unit(b, to, 3);
    let digits = if near { TIDY_DIGITS } else { 3 };
    Some(trf(
        "The field values were converted so that the chief rays stay the same ({} → {})",
        &[&with_unit(a, was, digits), &with_unit(b, to, digits)],
    ))
}

/// 種類 `was` の値だった欄 `f` の点を、今の種類の値にする。主光線が変わらないように、組んである系の値 `by` で
/// 換算する（物体を無限遠に変えて組めなくなったときは、変える前の系の値）。換算できないときは数を残し、そう書く
fn change_field_kind(f: &mut SysForm, was: FieldKind, by: &KindValues) -> Option<FieldNote> {
    let to = f.field_kind;
    if to == was {
        return None;
    }
    // 物体側テレセントリックの入射瞳は無限遠なので、角度と高さは対応しない（1 mm が 0° になる）
    let apart = f.telecentric && [was, to].contains(&FieldKind::Angle);
    let p = &f.projection;
    let new = converted(&f.fields, |v| {
        by.convert(v, (was, p), (to, p)).filter(|_| !apart)
    });
    // 軸上だけのまま変わらない（偏心のある系の実像高は 0 でない）
    if on_axis(&f.fields) && new.as_ref().map_or(true, |l| on_axis(l)) {
        return None;
    }
    let text = match new {
        Ok(new) => {
            let old = std::mem::replace(&mut f.fields, new);
            told(&points(&old), &points(&f.fields), (was, to))?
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
    Some(FieldNote::of(f, text))
}

fn points(l: &[FieldPt]) -> Vec<[f64; 2]> {
    l.iter().map(|p| [p.x, p.y]).collect()
}

/// 点の x・y のうち大きいほう
fn largest([x, y]: [f64; 2]) -> f64 {
    if x.abs() > y.abs() {
        x
    } else {
        y
    }
}

fn with_unit(x: f64, k: FieldKind, digits: i32) -> String {
    format!("{}{}", fmt_sig(x, digits), field_unit(k))
}
