//! パラメータの種類の名前（[`Kind`] の `parse`・`name`）

use super::{Kind, VIG};
use crate::error::Result;
use crate::invalid;

impl Kind {
    pub fn parse(s: &str) -> Result<Kind> {
        if let Some(n) = s
            .trim()
            .strip_prefix("u_")
            .filter(|n| !n.is_empty() && !n.contains('.'))
        {
            return match crate::usershape::UserKey::get(n) {
                Some(k) => Ok(Kind::User(k)),
                None => invalid!("no user-defined shape has the number setting {n}"),
            };
        }
        let l = s.trim().to_ascii_lowercase();
        Ok(match l.as_str() {
            "c" | "curv" => Kind::Curv,
            "r" | "radius" => Kind::Radius,
            "k" | "conic" => Kind::Conic,
            "t" | "thick" | "thickness" => Kind::Thick,
            "dx" => Kind::Dx,
            "dy" => Kind::Dy,
            "tx" => Kind::Tx,
            "ty" => Kind::Ty,
            "tz" => Kind::Tz,
            "dn" => Kind::Dn,
            "disp" => Kind::Disp,
            "objx" => Kind::ObjX,
            "objy" => Kind::ObjY,
            "semi" => Kind::Semi,
            "ignore" => Kind::Ignore,
            "apmax" => Kind::ApMax,
            "material" => Kind::Material,
            "apmin" => Kind::ApMin,
            "apdx" => Kind::ApDx,
            "apdy" => Kind::ApDy,
            "aptype" => Kind::ApType,
            "beforeorder" => Kind::BeforeOrder,
            "afterorder" => Kind::AfterOrder,
            "cx" => Kind::CurvX,
            "erron" => Kind::ErrOn,
            "errsize" => Kind::ErrSize,
            "errscale" => Kind::ErrScale,
            "errangle" => Kind::ErrAngle,
            "rx" => Kind::RadiusX,
            "kx" => Kind::ConicX,
            "lines" => Kind::Lines,
            "order" => Kind::Order,
            "nd" => Kind::ModelNd,
            "vd" => Kind::ModelVd,
            "dpgf" => Kind::ModelDpgf,
            "tce" => Kind::Tce,
            "mech" => Kind::MechSemi,
            "chip" => Kind::ChipZone,
            "cror" => Kind::CoordRet,
            "crsr" => Kind::CoordRetSurf,
            "primary" => Kind::Primary,
            "aper" => Kind::Aper,
            "atype" => Kind::ApertureType,
            "stop" => Kind::Stop,
            "ftype" => Kind::FieldType,
            "temp" => Kind::Temp,
            "pres" => Kind::Pres,
            "afocal" => Kind::Afocal,
            "apodtype" => Kind::ApodType,
            "apod" => Kind::Apod,
            "aiming" => Kind::Aiming,
            "ropd" => Kind::Ropd,
            "pshx" => Kind::AimPupil(0),
            "pshy" => Kind::AimPupil(1),
            "pshz" => Kind::AimPupil(2),
            "pscx" => Kind::AimPupil(3),
            "pscy" => Kind::AimPupil(4),
            "polun" => Kind::InputPol(0),
            "poljx" => Kind::InputPol(1),
            "poljy" => Kind::InputPol(2),
            "polpx" => Kind::InputPol(3),
            "polpy" => Kind::InputPol(4),
            "coating" | "coat" => Kind::Coating,
            _ => {
                let num = |p: &str| l.strip_prefix(p).and_then(|n| n.parse::<u8>().ok());
                if let Some(i) = num("before").filter(|&i| i < 5) {
                    return Ok(Kind::Before(i));
                }
                if let Some(i) = num("after").filter(|&i| i < 5) {
                    return Ok(Kind::After(i));
                }
                if let Some(i) = num("parm").or_else(|| num("p")) {
                    return Ok(Kind::Parm(i));
                }
                if let Some(i) = num("csp").filter(|&i| (1..=2).contains(&i)) {
                    return Ok(Kind::CurvSolve(i - 1));
                }
                if let Some(i) = num("tsp").filter(|&i| (1..=3).contains(&i)) {
                    return Ok(Kind::ThickSolve(i - 1));
                }
                if let Some((i, n)) = l
                    .strip_prefix("psp")
                    .and_then(|r| r.split_once('_'))
                    .and_then(|(i, n)| Some((i.parse::<u8>().ok()?, n.parse::<u8>().ok()?)))
                    .filter(|&(i, n)| (1..=3).contains(&i) && n >= 1)
                {
                    return Ok(Kind::ParmSolve(n, i - 1));
                }
                for (j, pre) in VIG.iter().enumerate() {
                    if let Some(n) = l.strip_prefix(pre).and_then(|v| v.parse::<u16>().ok()) {
                        if (1..=256).contains(&n) {
                            return Ok(Kind::FieldVig((n - 1) as u8, j as u8));
                        }
                    }
                }
                for (pre, f) in [
                    ("wwt", Kind::WaveW as fn(u8) -> Kind),
                    ("fx", Kind::FieldX),
                    ("fy", Kind::FieldY),
                    ("fwt", Kind::FieldW),
                ] {
                    if let Some(n) = l.strip_prefix(pre).and_then(|v| v.parse::<u16>().ok()) {
                        if (1..=256).contains(&n) {
                            return Ok(f((n - 1) as u8));
                        }
                    }
                }
                if let Some(n) = l.strip_prefix("wave").and_then(|v| v.parse::<u16>().ok()) {
                    if (1..=256).contains(&n) {
                        return Ok(Kind::Wave((n - 1) as u8));
                    }
                }
                if let Some(k) = l.strip_prefix("ph").and_then(xy_term) {
                    return Ok(Kind::Phase(k));
                }
                if let Some(k) = xy_term(&l) {
                    return Ok(Kind::Xy(k));
                }
                if let Some(n) = l.strip_prefix("errz").and_then(|v| v.parse::<u16>().ok()) {
                    if (1..=231).contains(&n) {
                        return Ok(Kind::ErrTerm(n));
                    }
                }
                if let Some(n) = l.strip_prefix('z').and_then(|v| v.parse::<u16>().ok()) {
                    if (1..=231).contains(&n) {
                        return Ok(Kind::Zern(n));
                    }
                }
                if let Some(n) = l.strip_prefix('a').and_then(|v| v.parse::<u16>().ok()) {
                    if (2..=480).contains(&n) && n % 2 == 0 {
                        return Ok(Kind::Asph((n / 2 - 1) as u8));
                    }
                }
                invalid!("parameter type {s} (c r k a2..a480 z1..z231 cx rx kx x<i>y<j> lines order phx<i>y<j> t dx dy tx ty tz dn disp objx objy wave1.. wwt1.. primary aper fx1.. fy1.. fwt1.. u_<setting>, for pickups also semi p1.. before0..4 after0..4 coating)")
            }
        })
    }

    pub fn name(&self) -> String {
        match self {
            Kind::Curv => "c".into(),
            Kind::Radius => "r".into(),
            Kind::Conic => "k".into(),
            Kind::Asph(i) => format!("a{}", 2 * (*i as usize + 1)),
            Kind::Zern(j) => format!("z{j}"),
            Kind::CurvX => "cx".into(),
            Kind::ErrOn => "erron".into(),
            Kind::ErrSize => "errsize".into(),
            Kind::ErrScale => "errscale".into(),
            Kind::ErrAngle => "errangle".into(),
            Kind::ErrTerm(j) => format!("errz{j}"),
            Kind::RadiusX => "rx".into(),
            Kind::ConicX => "kx".into(),
            Kind::Xy(k) => {
                let (i, j) = crate::biconic::term_powers(*k as usize);
                format!("x{i}y{j}")
            }
            Kind::Lines => "lines".into(),
            Kind::Order => "order".into(),
            Kind::Phase(k) => {
                let (i, j) = crate::biconic::term_powers(*k as usize);
                format!("phx{i}y{j}")
            }
            Kind::Thick => "t".into(),
            Kind::Dx => "dx".into(),
            Kind::Dy => "dy".into(),
            Kind::Tx => "tx".into(),
            Kind::Ty => "ty".into(),
            Kind::Tz => "tz".into(),
            Kind::Dn => "dn".into(),
            Kind::Disp => "disp".into(),
            Kind::ObjX => "objx".into(),
            Kind::ObjY => "objy".into(),
            Kind::Wave(i) => format!("wave{}", *i as usize + 1),
            Kind::WaveW(i) => format!("wwt{}", *i as usize + 1),
            Kind::Primary => "primary".into(),
            Kind::Aper => "aper".into(),
            Kind::ApertureType => "atype".into(),
            Kind::Stop => "stop".into(),
            Kind::FieldType => "ftype".into(),
            Kind::Temp => "temp".into(),
            Kind::Pres => "pres".into(),
            Kind::Afocal => "afocal".into(),
            Kind::ApodType => "apodtype".into(),
            Kind::Apod => "apod".into(),
            Kind::Aiming => "aiming".into(),
            Kind::Ropd => "ropd".into(),
            Kind::InputPol(i) => {
                ["polun", "poljx", "poljy", "polpx", "polpy"][(*i as usize).min(4)].into()
            }
            Kind::AimPupil(i) => {
                ["pshx", "pshy", "pshz", "pscx", "pscy"][(*i as usize).min(4)].into()
            }
            Kind::FieldX(i) => format!("fx{}", *i as usize + 1),
            Kind::FieldY(i) => format!("fy{}", *i as usize + 1),
            Kind::FieldW(i) => format!("fwt{}", *i as usize + 1),
            Kind::FieldVig(i, j) => format!("{}{}", VIG[*j as usize], *i as usize + 1),
            Kind::Unit(u) => u.name().into(),
            Kind::Semi => "semi".into(),
            Kind::Ignore => "ignore".into(),
            Kind::ApMax => "apmax".into(),
            Kind::Material => "material".into(),
            Kind::ApMin => "apmin".into(),
            Kind::ApDx => "apdx".into(),
            Kind::ApDy => "apdy".into(),
            Kind::ApType => "aptype".into(),
            Kind::BeforeOrder => "beforeorder".into(),
            Kind::AfterOrder => "afterorder".into(),
            Kind::ModelNd => "nd".into(),
            Kind::ModelVd => "vd".into(),
            Kind::ModelDpgf => "dpgf".into(),
            Kind::Tce => "tce".into(),
            Kind::MechSemi => "mech".into(),
            Kind::ChipZone => "chip".into(),
            Kind::CoordRet => "cror".into(),
            Kind::CoordRetSurf => "crsr".into(),
            Kind::CurvSolve(i) => format!("csp{}", i + 1),
            Kind::ThickSolve(i) => format!("tsp{}", i + 1),
            Kind::ParmSolve(n, i) => format!("psp{}_{n}", i + 1),
            Kind::Parm(i) => format!("p{i}"),
            Kind::Before(i) => format!("before{i}"),
            Kind::After(i) => format!("after{i}"),
            Kind::Coating => "coating".into(),
            Kind::User(k) => format!("u_{}", k.name()),
        }
    }
}

/// XY 多項式の項の名前（x2y1）の番号（[`Kind::Xy`]）
fn xy_term(s: &str) -> Option<u8> {
    let (i, j) = s.strip_prefix('x')?.split_once('y')?;
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    if !digits(i) || !digits(j) {
        return None;
    }
    let (i, j) = (i.parse::<u32>().ok()?, j.parse::<u32>().ok()?);
    let n = i.checked_add(j)?;
    ((1..=crate::biconic::MAX_DEGREE).contains(&n)).then(|| crate::biconic::term_index(i, j) as u8)
}
