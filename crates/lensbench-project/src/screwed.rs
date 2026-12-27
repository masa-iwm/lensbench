//! ねじでつないだ 2 つの機構部品の、かみ合う長さと所の形（[`join`]）。
use crate::catalog::ThreadEnd;
use lensbench_core::mech::{Bore, MechPart};

/// 部品 `back` の後ろの端に部品 `front` の前の端をつなぐときの、ねじで重なる長さと [`necks`]。どちらかの端にねじが無ければ
/// 突き当てる（0）。ねじが合わなければ、両端のねじの呼び方を返す
pub(crate) fn join(
    (back, a): (&MechPart, &Option<ThreadEnd>),
    (front, b): (&MechPart, &Option<ThreadEnd>),
) -> Result<(f64, [Vec<Bore>; 2]), [String; 2]> {
    let (Some(a), Some(b)) = (a, b) else {
        return Ok(Default::default());
    };
    if a.thread != b.thread || a.male == b.male {
        let kind = |t: &ThreadEnd| {
            if t.male {
                format!("{} male", t.thread)
            } else {
                format!("{} female", t.thread)
            }
        };
        return Err([kind(a), kind(b)]);
    }
    let overlap = if b.male {
        b.length + a.recess
    } else {
        a.length + b.recess
    };
    Ok((overlap, necks((back, a), (front, b))))
}

/// 部品 `back` の後ろの端に部品 `front` の前の端をねじ込んだ組（部品とその端のねじ。片方がオス、片方がメス）の、外形より
/// 細い所（[`MechPart::necks`]、部品の順）。オスのねじは相手のねじの穴に入るので、半径はその穴の半径（ねじを外径で描く品と
/// 山の径で描く品があるので、オスの側の径は使わない）。メスのねじが端より奥（`recess`）にあれば、その手前に壁は無い
fn necks(back: (&MechPart, &ThreadEnd), front: (&MechPart, &ThreadEnd)) -> [Vec<Bore>; 2] {
    // 端からの距離 d0〜d1 の所。at_back は後ろの端から
    let span = |(p, _): (&MechPart, &ThreadEnd), at_back: bool, d0: f64, d1: f64| {
        let [lo, hi] = p.z_range();
        if at_back {
            [hi - d1, hi - d0]
        } else {
            [lo + d0, lo + d1]
        }
    };
    let (male, female, male_back) = if back.1.male {
        (back, front, true)
    } else {
        (front, back, false)
    };
    let t = female.1;
    // 穴の半径は、メスのねじの中ほどで見る（端の面取りと奥の逃げの溝を除く）
    let mid = t.recess + 0.5 * t.length;
    let [z, _] = span(female, !male_back, mid, mid);
    let hole = female.0.profile();
    let hole = hole.iter().find(|q| q[0] <= z && z <= q[1]);
    let neck = |[z0, z1]: [f64; 2], radius: f64| Bore { z0, z1, radius };
    let on_male = hole
        .map(|q| neck(span(male, male_back, 0.0, male.1.length), q[2]))
        .into_iter()
        .collect();
    let on_female = (t.recess > 0.0)
        .then(|| neck(span(female, !male_back, 0.0, t.recess), 0.0))
        .into_iter()
        .collect();
    if male_back {
        [on_male, on_female]
    } else {
        [on_female, on_male]
    }
}
