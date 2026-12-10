//! 組合せの系の最適化の変数を、ブロックの住所の名前で書く（面の形・中の厚さ `L1:0.c`・`L1:0.t`、空気 `L1_air.t`、
//! 玉・群の動き `L1.decenter/0`・`L1.tilt/2`・`G1.shift`）。面の番号の名前（`7.t`）は系の並びが変わるとずれるので、
//! 組合せでは足すときに住所の名前へ直し、組合せに当てるときは今の系の面の番号へ戻す

use crate::param_pick::Sys;

/// 面の番号の名前 `j.種類` を、ブロックの住所の名前に（面が要素の面・空気でなければ None）
pub(crate) fn to_block(sys: &Sys, name: &str) -> Option<String> {
    let (j, k) = name.trim().rsplit_once('.')?;
    let j: usize = j.trim().parse().ok()?;
    let k = k.trim();
    if k == "t" {
        if let Some(a) = sys.airs.get(j).and_then(Option::as_ref) {
            return Some(format!("{a}.t"));
        }
    }
    let shape = matches!(k, "c" | "r" | "k" | "t")
        || (k.starts_with('a') || k.starts_with('z')) && k[1..].parse::<u16>().is_ok();
    let (id, i) = sys.faces.get(j)?.as_ref()?;
    shape.then(|| format!("{id}:{i}.{k}"))
}

/// ブロックの住所の名前（面・空気）を、今の系の面の番号の名前に（玉・群の動き・ほかの名前は None）
pub(crate) fn to_system(sys: &Sys, name: &str) -> Option<String> {
    let (left, k) = name.trim().rsplit_once('.')?;
    if let Some((id, i)) = left.rsplit_once(':') {
        let i: usize = i.parse().ok()?;
        let k = match k {
            "radius" => "r",
            "conic" => "k",
            k => k,
        };
        let j = sys
            .faces
            .iter()
            .position(|f| f.as_ref().is_some_and(|(x, n)| x == id && *n == i))?;
        return Some(format!("{j}.{k}"));
    }
    if k != "t" {
        return None;
    }
    let j = sys.airs.iter().position(|a| a.as_deref() == Some(left))?;
    Some(format!("{j}.t"))
}

/// 玉・群の動きの名前の (id, 動きの位置)。位置は偏心 x・y、傾き x・y・z の 0〜4 と群の移動の 5
pub(crate) fn motion(name: &str) -> Option<(&str, usize)> {
    let (id, k) = name.trim().rsplit_once('.')?;
    if id.contains(':') || id.parse::<usize>().is_ok() {
        return None;
    }
    let i = match k {
        "decenter/0" | "dx" => 0,
        "decenter/1" | "dy" => 1,
        "tilt/0" | "tx" => 2,
        "tilt/1" | "ty" => 3,
        "tilt/2" | "tz" => 4,
        "shift" => 5,
        _ => return None,
    };
    Some((id, i))
}

/// 動かせる玉・群 id の動きの変数の名前（place なら偏心・チルト、shift なら群の移動）
pub(crate) fn motion_names(id: &str, place: bool, shift: bool) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    if place {
        for k in ["decenter/0", "decenter/1", "tilt/0", "tilt/1", "tilt/2"] {
            v.push(format!("{id}.{k}"));
        }
    }
    if shift {
        v.push(format!("{id}.shift"));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sys() -> Sys {
        Sys {
            faces: vec![
                None,
                Some(("L1".into(), 0)),
                Some(("L1".into(), 1)),
                None,
                Some(("L2".into(), 0)),
            ],
            airs: vec![None, None, Some("L1_air".into()), None, None],
            ..Default::default()
        }
    }

    /// 面の番号の名前とブロックの住所の名前を行き来する（空気の厚さは空気の id、中の厚さは面の住所）
    #[test]
    fn names_go_both_ways() {
        let s = sys();
        assert_eq!(to_block(&s, "1.c").as_deref(), Some("L1:0.c"));
        assert_eq!(to_block(&s, "1.t").as_deref(), Some("L1:0.t"));
        assert_eq!(to_block(&s, "2.t").as_deref(), Some("L1_air.t"));
        assert_eq!(to_block(&s, "4.a6").as_deref(), Some("L2:0.a6"));
        assert_eq!(to_block(&s, "3.t"), None);
        assert_eq!(to_block(&s, "1.dx"), None);
        assert_eq!(to_block(&s, "G1.shift"), None);
        for n in ["1.c", "1.t", "2.t", "4.a6"] {
            let b = to_block(&s, n).unwrap();
            assert_eq!(to_system(&s, &b).as_deref(), Some(n));
        }
        assert_eq!(to_system(&s, "L1:1.radius").as_deref(), Some("2.r"));
        assert_eq!(to_system(&s, "L9:0.c"), None);
        assert_eq!(motion("L1.decenter/1"), Some(("L1", 1)));
        assert_eq!(motion("L1.tz"), Some(("L1", 4)));
        assert_eq!(motion("G1.shift"), Some(("G1", 5)));
        assert_eq!(motion("L1:0.c"), None);
        assert_eq!(motion("7.dx"), None);
    }
}
