//! 動きに沿った公差（設定の `along`）: 動きの位置を構成として並べ、カムの誤差を位置ごとの公差に、補償子を位置をまたぐ
//! 合わせ方に直す。直した設定は、複数の構成の公差（[`crate::tolerance::spec_from_read`]）としてそのまま回せる
//!
//! カムの誤差は溝の位置の誤差で、位置ごとに独立に引く。どの位置でも同じだけずれる分は群の移動の公差（`groups` の `shift`）。
//! 全部の群が同じ角度だけずれる回転の誤差は、少し違う位置になるだけなので入れない

use std::collections::BTreeSet;

use lensbench_analysis::figure::sig;
use lensbench_core::param::{Kind, Param};
use lensbench_core::{Error, Result, System};
use lensbench_project::motions::{Motion, MotionPos, MotionRole};
use lensbench_project::Project;

use crate::tol_report::AlongInfo;
use crate::tol_spec::{
    AlongFocus, CamError, CompModeName, Compensators, TolItem, TolSpec, VarObj, VarSpec,
};

/// 動きに沿って評価する公差の、位置ごとの系
pub struct AlongSystems {
    pub systems: Vec<System>,
    /// 位置の名前（`zoom=85`）
    pub names: Vec<String>,
    pub info: AlongInfo,
}

/// 設定 m に `along` があれば取り出し、位置ごとの系を load で読んで、m を位置の数だけの構成の設定に直す
pub fn place_along(
    m: &mut TolSpec,
    p: Option<&Project>,
    mut load: impl FnMut(&MotionPos) -> Result<System>,
) -> Result<Option<AlongSystems>> {
    let Some(a) = m.along.take() else {
        return Ok(None);
    };
    let bad = |t: String| Error::Invalid(format!("along: {t}"));
    let p = p.ok_or_else(|| bad("only project files (.json) have motions".into()))?;
    let motion = motion_of(p, a.motion.as_deref()).map_err(bad)?;
    if !(2..=101).contains(&a.points) {
        return Err(bad("points must be 2 to 101".into()));
    }
    let cam = cam_errors(motion, a.cam.as_ref()).map_err(bad)?;
    let at: Vec<Option<f64>> = (0..a.points)
        .map(|i| motion.at_fraction(i as f64 / (a.points - 1) as f64))
        .collect();
    let mut systems = Vec::with_capacity(at.len());
    let mut names = Vec::with_capacity(at.len());
    for &x in &at {
        lensbench_core::par::check_cancel()?;
        let short = |x: f64| sig(x, 6).parse().unwrap_or(x);
        let mut pos = MotionPos {
            name: motion.name.clone(),
            at: x.map(short),
        };
        let name = pos.to_string();
        pos.at = x;
        systems.push(load(&pos).map_err(|e| e.at(&name))?);
        names.push(name);
    }
    let n = systems.len();
    // 位置ごとに 1 つずつの公差
    let errors = cam.iter().flat_map(|(param, pm)| {
        names.iter().enumerate().map(move |(k, name)| TolItem {
            param: Some(param.clone()),
            params: None,
            pm: Some(*pm),
            lo: None,
            hi: None,
            relative: None,
            dist: None,
            label: Some(format!("cam {param} ({name})")),
            scale: None,
            configs: Some(vec![k + 1]),
            zernike: None,
        })
    });
    m.tols.get_or_insert_default().extend(errors);
    // 書いていない補償子は像面の前の間隔（ピント）
    if m.comp_mode == CompModeName::Optimize && m.compensators.is_none() {
        m.compensators =
            focus_gap(&systems).map(|j| Compensators::One(VarSpec::Text(format!("{j}.t"))));
    }
    if a.focus == AlongFocus::Each {
        if let Some(c) = &m.compensators {
            m.compensators = Some(Compensators::Many(
                c.list().into_iter().flat_map(|v| each(v, n)).collect(),
            ));
        }
    }
    // 構成を書いていない項は、どの位置でも評価する
    if let Some(terms) = m.terms.take() {
        let mut out = Vec::new();
        for t in terms {
            if t.config.is_some() || t.is_comment() {
                out.push(t);
                continue;
            }
            out.extend((1..=n as u64).map(|k| {
                let mut t = t.clone();
                t.config = Some(k);
                t
            }));
        }
        m.terms = Some(out);
    }
    Ok(Some(AlongSystems {
        systems,
        names,
        info: AlongInfo {
            motion: motion.name.clone(),
            axis: name_of(&motion.axis),
            at,
            focus: name_of(&a.focus),
        },
    }))
}

/// 列挙の JSON での名前
fn name_of(x: &impl serde::Serialize) -> String {
    (serde_json::to_value(x).ok())
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default()
}

/// 動き name（省くとズーム、無ければ最初の動き）
fn motion_of<'a>(p: &'a Project, name: Option<&str>) -> std::result::Result<&'a Motion, String> {
    let name = name.map(str::trim).filter(|n| !n.is_empty());
    let found = match name {
        Some(n) => p.motion(n),
        None => (p.motions.iter())
            .find(|m| m.role == MotionRole::Zoom)
            .or(p.motions.first()),
    };
    found.ok_or_else(|| match (name, p.motions.is_empty()) {
        (_, true) => "the project has no motions".into(),
        (n, false) => {
            let names: Vec<&str> = p.motions.iter().map(|m| m.name.as_str()).collect();
            format!("no motion {} ({})", n.unwrap_or_default(), names.join(", "))
        }
    })
}

/// 動きが動かす、カムの誤差を付けられる量（群の移動と間隔）
pub fn cam_values(m: &Motion) -> BTreeSet<&str> {
    let on_axis = |k: &&str| !k.contains(':') && (k.ends_with(".shift") || k.ends_with(".t"));
    m.moves().into_iter().filter(on_axis).collect()
}

/// カムの誤差の (量, ±mm)。0 は除く
fn cam_errors(
    m: &Motion,
    cam: Option<&CamError>,
) -> std::result::Result<Vec<(String, f64)>, String> {
    let known = cam_values(m);
    let list: Vec<(String, f64)> = match cam {
        None => Vec::new(),
        Some(CamError::All(_)) if known.is_empty() => {
            return Err(format!("motion {} moves no group and no gap", m.name));
        }
        Some(CamError::All(x)) => known.iter().map(|k| (k.to_string(), *x)).collect(),
        Some(CamError::Each(v)) => v.iter().map(|(k, x)| (k.clone(), *x)).collect(),
    };
    for (k, x) in &list {
        if !known.contains(k.as_str()) {
            let names: Vec<&str> = known.iter().copied().collect();
            return Err(format!(
                "cam.{k}: motion {} doesn't move it as a group shift or a gap ({})",
                m.name,
                names.join(", ")
            ));
        }
        if !(x.is_finite() && *x >= 0.0) {
            return Err(format!("cam.{k} must be 0 or more ({x})"));
        }
    }
    Ok(list.into_iter().filter(|x| x.1 > 0.0).collect())
}

/// 位置によらずピントの補償子にできる、像面の前の間隔の面。ソルブ・ピックアップで決まるか、像がアフォーカルなら無し
fn focus_gap(systems: &[System]) -> Option<usize> {
    let j = systems.first()?.image().checked_sub(1).filter(|&j| j > 0)?;
    let free = |s: &System| {
        let p = Param::new(j, Kind::Thick);
        s.image() == j + 1
            && !s.afocal
            && s.check_param(p).is_ok()
            && s.pickup_of(p).is_none()
            && !(s.solves.iter()).any(|q| q.surf == j && !q.kind.is_curv())
    };
    systems.iter().all(free).then_some(j)
}

/// 位置ごとに 1 つずつの補償子（効く位置を書いた物はそのまま）
fn each(v: &VarSpec, n: usize) -> Vec<VarSpec> {
    let o = match v {
        VarSpec::Obj(o) if o.configs.is_some() => return vec![v.clone()],
        VarSpec::Obj(o) => o.clone(),
        VarSpec::Text(t) => match t.split_once('=') {
            // 範囲の書き方の誤りは、補償子を読む所で分かる
            Some((p, r)) => {
                let part = |x: Option<&str>| x.and_then(|x| x.trim().parse::<f64>().ok());
                let mut r = r.splitn(2, ':');
                VarObj {
                    param: p.trim().into(),
                    lo: part(r.next()),
                    hi: part(r.next()),
                    configs: None,
                }
            }
            None => VarObj {
                param: t.trim().into(),
                lo: None,
                hi: None,
                configs: None,
            },
        },
    };
    (1..=n)
        .map(|k| {
            VarSpec::Obj(VarObj {
                configs: Some(vec![k]),
                ..o.clone()
            })
        })
        .collect()
}
