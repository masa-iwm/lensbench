//! レイアウトの 2D 表示に重ねる、光軸の上の点（焦点・主点・節点・瞳・近軸像・絞り。serve の `layout` の `points`）の印
//!
//! 点は光軸を横切る短い線と丸、瞳と絞りは半径まで延ばした線で描く。画面で同じ所に来る点（空気中の主点と節点など）は
//! 1 つの印にまとめ、名前を並べる。図の外の点と無限遠の点は [`outside`] が選び、断りの行に出す。

use serde_json::Value;

use crate::geom::{v2, Align, Rect2, V2};
use crate::poly::clip_line;
use crate::prim::{Font, Prim, Text};
use crate::view2d::{keep_in, unstack, CursorLook, Measure, Xform};

/// 点の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointKind {
    Focal,
    Principal,
    Nodal,
    Pupil,
    ParaxialImage,
    Stop,
}

/// 光軸の上の点 1 つ。位置と向きは [横, 縦, 図の面に垂直な成分]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AxisPoint {
    pub kind: PointKind,
    /// 像空間の点か
    pub image_side: bool,
    /// 測った波長（1 始まり）
    pub wave: usize,
    /// 値を測る基準の面
    pub surface: usize,
    /// 基準の面から光軸に沿った位置 [mm]（無限遠なら無限大）
    pub value: f64,
    /// 半径 [mm]（瞳と絞り）
    pub semi: Option<f64>,
    /// 図の位置 [mm]（無限遠なら None）
    pub at: Option<[f64; 3]>,
    pub axis: [f64; 3],
}

/// serve の `points`（知らない種類は飛ばす）
pub fn parse(v: &Value) -> Vec<AxisPoint> {
    let v3 = |v: &Value| Some([v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?]);
    let one = |p: &Value| {
        Some(AxisPoint {
            kind: match p["kind"].as_str()? {
                "focal" => PointKind::Focal,
                "principal" => PointKind::Principal,
                "nodal" => PointKind::Nodal,
                "pupil" => PointKind::Pupil,
                "paraxial_image" => PointKind::ParaxialImage,
                "stop" => PointKind::Stop,
                _ => return None,
            },
            image_side: p["image_side"] == true,
            wave: p["wave"].as_u64()? as usize,
            surface: p["surface"].as_u64()? as usize,
            value: p["value"].as_f64().unwrap_or(f64::INFINITY),
            semi: p["semi"].as_f64(),
            at: v3(&p["at"]),
            axis: v3(&p["axis"])?,
        })
    };
    v.as_array().into_iter().flatten().filter_map(one).collect()
}

const FONT: Font = Font::Prop(11.0);
/// 印の線の光軸からの長さ・丸の半径・瞳と絞りの端の線の長さの半分 [px]
const TICK: f32 = 7.0;
const DOT: f32 = 2.5;
const CAP: f32 = 5.0;
/// 1 つの印にまとめる近さ・指したとみなす近さ [px]
const SAME: f32 = 2.0;
const NEAR: f32 = 7.0;

/// 光軸に垂直な線（瞳と絞り）
#[derive(Debug, Clone, Copy, PartialEq)]
struct Bar {
    /// 光軸に垂直な向きと、半径 [px]
    n: V2,
    half: f32,
    stop: bool,
}

/// 画面の上の印 1 つ
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// まとめた点の番号
    pub of: Vec<usize>,
    pub at: V2,
    /// 光軸に垂直な向き（光軸が図の面に垂直なら None）
    n: Option<V2>,
    bars: Vec<Bar>,
    /// 名前と、その範囲
    pub text: String,
    pub label: Rect2,
    /// 名前を印のすぐ外に置けなかったときの、印から名前への線
    lead: Option<[V2; 2]>,
}

/// 図の中の点を印にする。show は出す点か、name は名前、area は図の矩形、taken は先に置いた字（要素の名前・寸法の数字）
pub fn marks(
    points: &[AxisPoint],
    show: &dyn Fn(&AxisPoint) -> bool,
    name: &dyn Fn(&AxisPoint) -> String,
    xf: Xform,
    area: Rect2,
    taken: &[Rect2],
    measure: &mut Measure,
) -> Vec<Mark> {
    let mut out: Vec<Mark> = Vec::new();
    for (i, p) in points.iter().enumerate().filter(|x| show(x.1)) {
        let Some(at) = place(p, xf).filter(|q| area.contains(*q)) else {
            continue;
        };
        // 画面の縦は下が正
        let u = v2(p.axis[0] as f32, -p.axis[1] as f32);
        let n = (u.length() > 0.02).then(|| {
            let u = u.normalized();
            v2(u.y, -u.x)
        });
        let bar = n.zip(p.semi).map(|(n, r)| Bar {
            n,
            half: (r * xf.s) as f32,
            stop: p.kind == PointKind::Stop,
        });
        match out.iter_mut().find(|m| (m.at - at).length() <= SAME) {
            Some(m) => {
                m.of.push(i);
                m.n = m.n.or(n);
                m.bars.extend(bar);
                m.text = format!("{}, {}", m.text, name(p));
            }
            None => out.push(Mark {
                of: vec![i],
                at,
                n,
                bars: bar.into_iter().collect(),
                text: name(p),
                label: Rect2::from_min_size(at, V2::ZERO),
                lead: None,
            }),
        }
    }
    // 名前は線の端の外に（瞳・絞りは線の端、ほかは光軸の近く）。物体空間の点は上、像空間の点と絞りは下に分けて、混むのを減らす。
    // ほかの字と重なる所は縦にずらす
    let mut placed = taken.to_vec();
    for m in &mut out {
        let size = measure(&m.text, FONT);
        let far = m.bars.iter().map(|b| b.half).fold(TICK, f32::max);
        let first = &points[m.of[0]];
        let up = !first.image_side && first.kind != PointKind::Stop;
        let sign = if up { -1.0 } else { 1.0 };
        let down =
            m.n.map_or(v2(0.0, 1.0), |n| if n.y < 0.0 { n * -1.0 } else { n });
        let to = down * sign;
        // 線の向きに、字の箱が線の端に触れない所まで離す
        let gap = far + 4.0 + (size.x * to.x.abs() + size.y * to.y.abs()) / 2.0;
        let r = Rect2::from_center_size(m.at + to * gap, size);
        let r = keep_in(keep_in(r, area, 0), area, 1);
        let rows = [1.0, 2.0, 3.0, -1.0, -2.0, -3.0, 4.0, 5.0, 6.0].map(|k: f32| k * sign);
        let spot = unstack(r, placed.iter().copied(), size.y + 1.0, Some(area), &rows);
        m.label = spot.unwrap_or(r);
        m.lead = (m.label.min != r.min).then(|| {
            let c = m.label.center();
            let edge = if c.y > m.at.y {
                m.label.top()
            } else {
                m.label.bottom()
            };
            [m.at + to * far, v2(c.x, edge)]
        });
        placed.push(m.label);
    }
    out
}

fn place(p: &AxisPoint, xf: Xform) -> Option<V2> {
    p.at.map(|[h, v, _]| xf.to([h, v]))
}

/// 全体表示の写し方 `whole` で図の矩形 area に入らない点（無限遠の点も）の番号。拡大・移動では変わらない
pub fn outside(
    points: &[AxisPoint],
    show: &dyn Fn(&AxisPoint) -> bool,
    whole: Xform,
    area: Rect2,
) -> Vec<usize> {
    let out = |p: &AxisPoint| !place(p, whole).is_some_and(|q| area.contains(q));
    let all = points.iter().enumerate();
    all.filter(|(_, p)| show(p) && out(p))
        .map(|x| x.0)
        .collect()
}

/// 印と名前を塗る形
pub fn prims<'a>(marks: &'a [Mark], area: Rect2, look: CursorLook) -> Vec<Prim<'a>> {
    let mut out = Vec::new();
    for m in marks {
        for b in &m.bars {
            let end = b.n * b.half;
            let (a, z) = (m.at - end, m.at + end);
            let along = v2(b.n.y, -b.n.x) * CAP;
            if b.stop {
                // 絞りは、開口の縁から外へ開く線
                for (e, s) in [(a, -1.0), (z, 1.0)] {
                    out.push(Prim::Seg([e, e + b.n * (s * 2.0 * CAP)], look.ink, 2.0));
                }
            } else {
                for l in clip_line(&[a, z], area.expand(20.0), 8.0) {
                    out.push(Prim::Dashed(l, look.ink, 1.0, 5.0, 3.0));
                }
            }
            for e in [a, z] {
                out.push(Prim::Seg([e - along, e + along], look.ink, 1.5));
            }
        }
        if let Some(n) = m.n {
            out.push(Prim::Seg([m.at - n * TICK, m.at + n * TICK], look.ink, 1.5));
        }
        out.push(Prim::Dot(m.at, DOT, look.ink));
        out.extend(m.lead.map(|l| Prim::Seg(l, look.weak, 1.0)));
    }
    // 名前は、ほかの印の線の上に
    for m in marks {
        out.push(Prim::Fill(
            m.label.expand(1.0).intersect(area),
            look.back.fade(0.85),
        ));
        out.push(Prim::Text(Text {
            pos: m.label.min,
            align: [Align::Min; 2],
            text: m.text.as_str().into(),
            font: FONT,
            color: look.ink,
        }));
    }
    out
}

/// 点 q が指している印（印か名前の上）
pub fn hit(marks: &[Mark], q: V2) -> Option<&Mark> {
    marks
        .iter()
        .filter(|m| (m.at - q).length() <= NEAR || m.label.contains(q))
        .min_by(|a, b| (a.at - q).length().total_cmp(&(b.at - q).length()))
}

/// 指した点の説明 lines の枠（ポインタ q の右下。図からはみ出すときは内へ寄せる）
pub fn tip(
    lines: Vec<String>,
    q: V2,
    area: Rect2,
    look: CursorLook,
    measure: &mut Measure,
) -> Vec<Prim<'static>> {
    let font = Font::Prop(12.0);
    let sizes: Vec<V2> = lines.iter().map(|t| measure(t, font)).collect();
    let w = sizes.iter().map(|s| s.x).fold(0.0, f32::max);
    let h: f32 = sizes.iter().map(|s| s.y + 2.0).sum();
    let pad = v2(6.0, 4.0);
    let r = Rect2::from_min_size(q + v2(14.0, 14.0), v2(w, h) + pad * 2.0);
    let r = keep_in(keep_in(r, area, 0), area, 1);
    let c = [
        r.min,
        v2(r.right(), r.top()),
        r.max,
        v2(r.left(), r.bottom()),
    ];
    let mut out = vec![Prim::Convex(c.to_vec(), look.back, look.weak, 1.0)];
    let mut y = r.top() + pad.y;
    for (t, s) in lines.into_iter().zip(sizes) {
        out.push(Prim::Text(Text {
            pos: v2(r.left() + pad.x, y),
            align: [Align::Min; 2],
            text: t.into(),
            font,
            color: look.ink,
        }));
        y += s.y + 2.0;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Rgba;
    use serde_json::json;

    fn measure(t: &str, _: Font) -> V2 {
        v2(6.0 * t.chars().count() as f32, 13.0)
    }

    const AREA: Rect2 = Rect2::from_min_max(v2(0.0, 0.0), v2(600.0, 300.0));

    /// 図の [0, 0] が真ん中、1 mm が 10 px
    const XF: Xform = Xform {
        center: v2(300.0, 150.0),
        cz: 0.0,
        cy: 0.0,
        s: 10.0,
    };

    fn points() -> Vec<AxisPoint> {
        let p = |k: &str, side: bool, at: Value, semi: Value| {
            json!({"kind": k, "image_side": side, "wave": 1, "surface": 1, "value": at[0], "at": at,
                "semi": semi, "axis": [1.0, 0.0, 0.0]})
        };
        parse(&json!([
            p("focal", false, json!([-20.0, 0.0, 0.0]), Value::Null),
            p("focal", true, json!([500.0, 0.0, 0.0]), Value::Null),
            p("principal", false, json!([1.0, 0.0, 0.0]), Value::Null),
            p("nodal", false, json!([1.0, 0.0, 0.0]), Value::Null),
            p("nodal", true, json!([1.5, 0.0, 0.0]), Value::Null),
            p("pupil", true, Value::Null, Value::Null),
            p("pupil", false, json!([5.0, 0.0, 0.0]), json!(4.0)),
            p("unknown", false, json!([5.0, 0.0, 0.0]), json!(4.0)),
        ]))
    }

    fn name(p: &AxisPoint) -> String {
        format!("{:?}{}", p.kind, if p.image_side { "′" } else { "" })
    }

    /// 同じ所の点は 1 つにまとまり、名前は互いに重ならない。図の外と無限遠の点は印にせず `outside` に入る
    #[test]
    fn points_at_one_place_share_a_mark() {
        let p = points();
        assert_eq!(p.len(), 7);
        let m = marks(&p, &|_| true, &name, XF, AREA, &[], &mut measure);
        let of: Vec<_> = m.iter().map(|m| (&*m.of, &*m.text)).collect();
        assert_eq!(
            of,
            [
                (&[0][..], "Focal"),
                (&[2, 3], "Principal, Nodal"),
                (&[4], "Nodal′"),
                (&[6], "Pupil"),
            ]
        );
        for (i, a) in m.iter().enumerate() {
            assert!(m[i + 1..].iter().all(|b| !a.label.intersects(b.label)));
            assert!(a.label.bottom() <= AREA.bottom());
            // 物体空間の点の名前は光軸の上、像空間の点は下
            assert_eq!(a.label.center().y > a.at.y, p[a.of[0]].image_side);
        }
        assert_eq!(outside(&p, &|_| true, XF, AREA), [1, 5]);
        // 選んでいない点はどちらにも出ない
        let some = |p: &AxisPoint| p.kind == PointKind::Nodal;
        let m = marks(&p, &some, &name, XF, AREA, &[], &mut measure);
        assert_eq!(m.len(), 2);
        assert!(outside(&p, &some, XF, AREA).is_empty());
    }

    /// 瞳の線は光軸に垂直に、半径の長さ
    #[test]
    fn a_pupil_is_a_line_across_the_axis() {
        let mut p = points();
        for (axis, d) in [
            ([1.0, 0.0, 0.0], v2(0.0, 40.0)),
            ([0.0, 1.0, 0.0], v2(40.0, 0.0)),
        ] {
            p[6].axis = axis;
            let m = marks(&p[6..], &|_| true, &name, XF, AREA, &[], &mut measure);
            let c = Rgba::hex(0);
            let look = CursorLook {
                ink: c,
                weak: c,
                back: c,
            };
            let line = prims(&m, AREA, look).into_iter().find_map(|p| match p {
                Prim::Dashed(l, ..) => Some(l),
                _ => None,
            });
            let line = line.unwrap();
            let got = line[line.len() - 1] - line[0];
            assert!((got.x.abs() - 2.0 * d.x).abs() < 1e-3, "{got:?}");
            assert!((got.y.abs() - 2.0 * d.y).abs() < 1e-3, "{got:?}");
            assert!(!m[0].label.contains(m[0].at));
        }
    }

    /// 印か名前を指すとその印。説明の枠は図の中に収まる
    #[test]
    fn pointing_at_a_mark() {
        let p = points();
        let m = marks(&p, &|_| true, &name, XF, AREA, &[], &mut measure);
        assert_eq!(hit(&m, v2(312.0, 150.0)).unwrap().of, [2, 3]);
        assert_eq!(hit(&m, m[3].label.center()).unwrap().of, [6]);
        assert!(hit(&m, v2(200.0, 40.0)).is_none());
        let c = Rgba::hex(0);
        let look = CursorLook {
            ink: c,
            weak: c,
            back: c,
        };
        let t = tip(
            vec!["a".repeat(20); 3],
            v2(590.0, 290.0),
            AREA,
            look,
            &mut measure,
        );
        let Prim::Convex(b, ..) = &t[0] else { panic!() };
        assert!(b.iter().all(|&q| q.x <= 600.0 && q.y <= 300.0));
        assert_eq!(t.len(), 4);
    }
}
