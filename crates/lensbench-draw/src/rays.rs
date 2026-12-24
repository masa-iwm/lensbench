//! serve の `layout` の光線の色の番号（2D・3D の図で同じ）

use serde_json::Value;

/// serve の光線の、色分けと薄く描く所に使う欄
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RayTag {
    /// 視野・波長（1 始まり）
    pub field: usize,
    pub wave: usize,
    /// 重ね描きの構成（0 始まり）
    pub cfg: usize,
    /// 機構部品に切られる点の、点の並びでの位置（[`split_faint`]）
    pub faint: Option<usize>,
}

impl RayTag {
    /// serve の `layout` の光線の JSON から
    pub fn read(r: &Value) -> RayTag {
        let us = |x: &Value| x.as_u64().unwrap_or(0) as usize;
        RayTag {
            field: us(&r["field"]),
            wave: us(&r["wave"]),
            cfg: us(&r["cfg"]),
            faint: r["faint"].as_u64().map(|k| k as usize),
        }
    }
}

/// 光線の色の番号（パレットの番号）: color は layout の結果の `color`（field・wave・cfg、空なら by_cfg で決める）
pub fn ray_class(r: &RayTag, color: &str, by_cfg: bool) -> usize {
    match color {
        "wave" => r.wave,
        "field" => r.field,
        "cfg" => r.cfg + 1,
        _ if by_cfg => r.cfg + 1,
        _ => r.field,
    }
}

/// 色の番号（0 始まり）の色の数。これより後の番号は、同じ色で線の種類（[`dash`]）を替える
pub const COLORS: usize = 8;

/// 色の番号（0 始まり）の線の種類: 実線（None）、破線、点線の [線の長さ, 間の長さ]（px）。色と合わせて
/// 3 × [`COLORS`] 個まで見分けられる（書き出す 2D の図の `lensbench_export::dash` と同じ形）
pub fn dash(i: usize) -> Option<[f32; 2]> {
    [None, Some([6.0, 3.0]), Some([1.5, 3.0])][i / COLORS % 3]
}

/// 光線の色の番号に足す印: 機構部品に切られた後ろの、薄く描く部分（[`split_faint`]）
pub const FAINT: usize = 1 << 20;

/// 光線の色の番号（[`FAINT`] の印を除く）と、薄く描くか
pub fn class_of(c: usize) -> (usize, bool) {
    (c & !FAINT, c & FAINT != 0)
}

/// 光線の点を、機構部品に切られる点（`faint`、[`RayTag::faint`]）の前後に分ける。後ろの部分は色の番号に
/// [`FAINT`] の印を付ける（切られる点は両方に入る）
pub fn split_faint<T: Clone>(
    faint: Option<usize>,
    class: usize,
    pts: Vec<T>,
) -> Vec<(usize, Vec<T>)> {
    match faint {
        Some(k) if k + 1 < pts.len() => {
            let back = pts[k..].to_vec();
            let mut front = pts;
            front.truncate(k + 1);
            let mut v = Vec::new();
            if front.len() >= 2 {
                v.push((class, front));
            }
            v.push((class | FAINT, back));
            v
        }
        _ => vec![(class, pts)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_faint_keeps_the_cut_point_in_both() {
        let r = Some(1);
        let v = split_faint(r, 2, vec![0, 1, 2, 3]);
        assert_eq!(v, vec![(2, vec![0, 1]), (2 | FAINT, vec![1, 2, 3])]);
        assert_eq!(class_of(v[1].0), (2, true));
        // 印が無い・最後の点なら分けない
        assert_eq!(split_faint(None, 1, vec![0, 1]), vec![(1, vec![0, 1])]);
        assert_eq!(split_faint(r, 1, vec![0, 1]), vec![(1, vec![0, 1])]);
        // 最初の点で切られる光線は全部薄く
        assert_eq!(
            split_faint(Some(0), 1, vec![0, 1]),
            vec![(1 | FAINT, vec![0, 1])]
        );
    }

    /// 8 つまでは実線のまま。その先も、色と線の種類の組は重ならない
    #[test]
    fn sixteen_overlaid_states_differ_in_color_or_line() {
        assert!((0..COLORS).all(|i| dash(i).is_none()));
        let looks: Vec<_> = (0..16).map(|i| (i % COLORS, dash(i))).collect();
        for (i, a) in looks.iter().enumerate() {
            assert!(!looks[..i].contains(a), "{i}");
        }
    }

    #[test]
    fn class_by_color() {
        let r = RayTag::read(&serde_json::json!({ "field": 2, "wave": 3, "cfg": 0, "faint": 4 }));
        assert_eq!(r.faint, Some(4));
        assert_eq!(ray_class(&r, "wave", false), 3);
        assert_eq!(ray_class(&r, "", true), 1);
        assert_eq!(ray_class(&r, "", false), 2);
        assert_eq!(ray_class(&r, "cfg", false), 1);
    }
}
