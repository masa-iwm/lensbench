//! 組合せの系の最適化の変数を、ブロックの住所の名前で書く（面の形・中の厚さ `L1:0.c`・`L1:0.t`、空気 `L1_air.t`、
//! 玉・群の動き `L1.decenter/0`・`L1.tilt/2`・`G1.shift`）。面の番号の名前（`7.t`）は系の並びが変わるとずれるので、
//! 組合せでは足すときに住所の名前へ直し、組合せに当てるときは今の系の面の番号へ戻す

use crate::run_set::names::Sys;
use lensbench_project::turn_edits::Coefs;

/// 面の番号の名前 `j.種類` を、ブロックの住所の名前に（面が要素の面・空気でなければ None）
pub fn to_block(sys: &Sys, name: &str) -> Option<String> {
    let (j, k) = name.trim().rsplit_once('.')?;
    let j: usize = j.trim().parse().ok()?;
    let k = k.trim();
    if k == "t" {
        if let Some(a) = sys.airs.get(j).and_then(Option::as_ref) {
            return Some(format!("{a}.t"));
        }
    }
    let shape = matches!(
        k,
        "c" | "r" | "k" | "cx" | "rx" | "kx" | "t" | "nd" | "vd" | "dpgf"
    ) || (k.starts_with('a') || k.starts_with('z')) && k[1..].parse::<u16>().is_ok()
        || k.strip_prefix('x').is_some_and(|k| k.contains('y'));
    if let Some((id, i)) = sys.faces.get(j)?.as_ref().filter(|_| shape) {
        return Some(format!("{id}:{i}.{k}"));
    }
    point(sys, j).filter(|_| j > 0).map(|p| format!("{p}.{k}"))
}

/// 面 j の名前（像面は `image`、物体面は動かないので番号のまま。どちらでもなく名前も無い面は None）
pub fn point(sys: &Sys, j: usize) -> Option<String> {
    let last = sys.points.len().checked_sub(1)?;
    match j {
        0 => None,
        j if j == last => Some("image".into()),
        j => sys.points.get(j)?.clone(),
    }
}

/// ブロックの住所の名前（面・空気）を、今の系の面の番号の名前に（玉・群の動き・ほかの名前は None）
pub fn to_system(sys: &Sys, name: &str) -> Option<String> {
    let (left, k) = name.trim().rsplit_once('.')?;
    let k = match k {
        "radius" => "r",
        "conic" => "k",
        k => k,
    };
    if let Some(j) = face_no(sys, left) {
        return Some(format!("{j}.{k}"));
    }
    if k != "t" {
        return None;
    }
    let j = sys.airs.iter().position(|a| a.as_deref() == Some(left))?;
    Some(format!("{j}.t"))
}

/// 空気の名前 name（`d1.t`）の厚さに入っている、ほかの分（[`Sys::rests`]。空気の名前でなければ 0）
pub fn rest(sys: &Sys, name: &str) -> f64 {
    let own = |a: &Option<String>| a.as_deref() == name.trim().strip_suffix(".t");
    (sys.airs.iter().position(|a| a.is_some() && own(a)))
        .and_then(|j| sys.rests.get(j))
        .copied()
        .unwrap_or(0.0)
}

/// 面の番号の名前 name（`7.c`）の値の、今の系での光の向きの符号（光の進む向きで書いた値に掛けると系の値になる。
/// [`lensbench_core::System::light_sign`] と同じ決まり）
pub fn light(sys: &Sys, name: &str) -> f64 {
    let Some((Ok(j), k)) = (name.rsplit_once('.')).map(|(j, k)| (j.trim().parse::<usize>(), k))
    else {
        return 1.0;
    };
    let coef = |c| k.strip_prefix(c).is_some_and(|n| n.parse::<u16>().is_ok());
    let before = match k {
        "t" => j + 1,
        "c" | "r" => j,
        _ if coef('a') || coef('z') => {
            let typ = sys.surfs.get(j).map_or("", |s| s.0.as_str());
            let idx = k.strip_prefix('a').and_then(|n| n.parse::<usize>().ok());
            let idx = idx.and_then(|n| (n / 2).checked_sub(1));
            if Coefs::of_type(typ).asph_sign(idx, -1.0) > 0.0 {
                return 1.0;
            }
            j
        }
        _ => return 1.0,
    };
    match sys.surfs.iter().take(before).filter(|s| s.2).count() % 2 {
        0 => 1.0,
        _ => -1.0,
    }
}

/// 面の名前（`L1:0`・`L1:0:back`・`image` など）の、今の系の面の番号
pub fn face_no(sys: &Sys, name: &str) -> Option<usize> {
    let name = name.trim();
    if name == "image" {
        return sys.points.len().checked_sub(1);
    }
    let own = |(id, i): (&str, &str)| {
        let i: usize = i.parse().ok()?;
        let hit = |f: &Option<(String, usize)>| f.as_ref().is_some_and(|(x, n)| x == id && *n == i);
        sys.faces.iter().position(hit)
    };
    let own = name.rsplit_once(':').and_then(own);
    own.or_else(|| sys.points.iter().position(|p| p.as_deref() == Some(name)))
}

/// 玉・群の動きの名前の (id, 動きの位置)。位置は偏心 x・y、傾き x・y・z の 0〜4 と群の移動の 5
pub fn motion(name: &str) -> Option<(&str, usize)> {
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
pub fn motion_names(id: &str, place: bool, shift: bool) -> Vec<String> {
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
