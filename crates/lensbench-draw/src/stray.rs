//! レイアウト図に重ねる枝（非順次の解析の結果の `rays`）の折れ線: 選び方・色・重ねる順と、2D の図に塗る形

use crate::color::Rgba;
use crate::geom::V2;
use crate::prim::Prim;
use crate::view2d::Xform;
use serde_json::Value;

/// 対数の図で見せる桁の数（ピークから下へ）。枝の濃さと、検出器の照度の図で同じ
pub const DECADES: f64 = 6.0;

/// 2D の図の線の太さ [px]
const WIDTH: f32 = 1.0;

/// 枝 1 本（大域座標 mm）
#[derive(Debug, Clone, PartialEq)]
pub struct Stray {
    pub color: Rgba,
    /// 2D の図に写す点（大きく拡大しても崩れないよう f64 のまま）
    pub pts: Vec<[f64; 3]>,
    /// 3D の図の点（場面と同じ f32。フレームごとに直さないよう、作るときに持つ）
    pub pts3: Vec<[f32; 3]>,
}

/// 重ねる枝（塗る順）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StrayLines {
    pub lines: Vec<Stray>,
}

impl StrayLines {
    /// 結果 `v` の `rays` を、見ている経路 `path`（0 は全部）と反射の回数の範囲 `refl`（経路を選んでいる間は見ない）で
    /// 選んで、経路の色 `color`（0 は表に無い経路）を付ける。パワーの小さい枝ほど薄く（ピークから [`DECADES`] 桁で）
    pub fn from_result(
        v: &Value,
        refl: [usize; 2],
        path: usize,
        color: &dyn Fn(usize) -> Rgba,
    ) -> StrayLines {
        let Some(rays) = v["rays"].as_array() else {
            return StrayLines::default();
        };
        let keep = |r: &&Value| {
            let k = r["path"].as_u64().unwrap_or(0) as usize;
            if path > 0 {
                return k == path;
            }
            let m = r["reflections"].as_u64().unwrap_or(0) as usize;
            (refl[0]..=refl[1]).contains(&m)
        };
        let chosen: Vec<&Value> = rays.iter().filter(keep).collect();
        let top = chosen
            .iter()
            .filter_map(|r| r["power_w"].as_f64())
            .fold(0.0, f64::max);
        let mut lines = chosen
            .into_iter()
            .filter_map(|r| {
                let p = r["power_w"].as_f64().unwrap_or(0.0);
                let t = if top > 0.0 && p > 0.0 {
                    (1.0 + (p / top).log10() / DECADES).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let pts: Vec<[f64; 3]> = r["pts"]
                    .as_array()?
                    .iter()
                    .filter_map(|q| Some([q[0].as_f64()?, q[1].as_f64()?, q[2].as_f64()?]))
                    .collect();
                let k = r["path"].as_u64().unwrap_or(0) as usize;
                // 表に無い経路は控えめに
                let a = (0.2 + 0.7 * t as f32) * if k == 0 { 0.4 } else { 1.0 };
                (pts.len() >= 2).then(|| {
                    let line = Stray {
                        color: color(k).fade(a),
                        pts3: pts.iter().map(|q| q.map(|x| x as f32)).collect(),
                        pts,
                    };
                    (k, line)
                })
            })
            .collect::<Vec<_>>();
        // 表に無い経路を先に（表の経路が上に描かれる）。表の経路は順位の大きい方から
        lines.sort_by_key(|x| if x.0 == 0 { usize::MAX } else { x.0 });
        lines.reverse();
        StrayLines {
            lines: lines.into_iter().map(|x| x.1).collect(),
        }
    }

    /// 2D の図の折れ線（`xz` は縦が x の図）
    pub fn prims2(&self, xf: Xform, xz: bool) -> Vec<Prim<'static>> {
        let to = |q: &[f64; 3]| -> V2 { xf.to([q[2], if xz { q[0] } else { q[1] }]) };
        self.lines
            .iter()
            .map(|l| Prim::Line(l.pts.iter().map(to).collect(), l.color, WIDTH))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn result() -> Value {
        json!({ "rays": [
            {"path": 1, "reflections": 0, "power_w": 1.0, "pts": [[0, 0, 0], [0, 0, 10]]},
            {"path": 2, "reflections": 2, "power_w": 1e-3, "pts": [[0, 0, 0], [3, 1, 10]]},
            {"path": 0, "reflections": 4, "power_w": 1e-9, "pts": [[0, 0, 0], [0, 2, 10]]},
        ] })
    }

    fn lines(refl: [usize; 2], path: usize) -> StrayLines {
        StrayLines::from_result(&result(), refl, path, &|_| Rgba::rgb(200, 100, 50))
    }

    /// 重ねる枝は選んだ経路か反射の回数で選び、パワーの小さいものほど薄い
    #[test]
    fn stray_lines_follow_the_choice() {
        let all = lines([0, 99], 0).lines;
        assert_eq!(all.len(), 3);
        // 表に無い経路が先、順位 1 が最後（上に描く）。パワーの大きいものほど濃い
        assert_eq!(all[0].pts[1], [0.0, 2.0, 10.0]);
        assert_eq!(all[2].pts[1], [0.0, 0.0, 10.0]);
        assert!(all[2].color.0[3] > all[1].color.0[3]);
        assert!(all[1].color.0[3] > all[0].color.0[3]);
        assert_eq!(lines([2, 2], 0).lines.len(), 1);
        // 経路を選んでいる間は反射の回数で絞らない
        let one = lines([2, 2], 1).lines;
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].pts[1], [0.0, 0.0, 10.0]);
        let none = StrayLines::from_result(&json!({}), [0, 99], 0, &|_| Rgba::rgb(0, 0, 0));
        assert!(none.lines.is_empty());
    }

    /// 2D の図は断面の面へ写した折れ線、3D の図は同じ点の f32
    #[test]
    fn stray_lines_in_both_figures() {
        let l = lines([2, 2], 0);
        let xf = Xform {
            center: V2 { x: 100.0, y: 50.0 },
            cz: 0.0,
            cy: 0.0,
            s: 2.0,
        };
        let end = |xz| match &l.prims2(xf, xz)[..] {
            [Prim::Line(q, c, _)] => {
                assert_eq!(*c, l.lines[0].color);
                q[1]
            }
            p => panic!("{p:?}"),
        };
        assert_eq!(end(false), V2 { x: 120.0, y: 48.0 });
        assert_eq!(end(true), V2 { x: 120.0, y: 44.0 });
        assert_eq!(l.lines[0].pts3, [[0.0; 3], [3.0, 1.0, 10.0]]);
    }
}
