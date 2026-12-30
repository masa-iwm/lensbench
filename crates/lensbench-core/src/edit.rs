//! 系の編集: 面の挿入・削除・種類の変更、材料・膜・開口、ピックアップとソルブの付け外し、マルチコンフィグの表。
//!
//! どの操作も複製した系に施し、うまくいったときだけ差し替える（途中で失敗しても系は元のまま）。
//! 編集の後は、ピックアップを解決し直し、厚さのソルブを解き直し、屈折率（鏡・座標ブレークの媒質の引き継ぎ、
//! dn・disp）を作り直す。
//!
//! 面の挿入・削除では、面番号を持つもの（ピックアップの元・先、ソルブの面、玉・群の範囲、大域座標の基準面、
//! 条件で定める視野の面、マルチコンフィグの表の面）を付け替える。消した面を参照するピックアップ・ソルブ・表の行は外し、
//! 説明を返す。
//!
//! 媒質は OpticStudio の約束に合わせる: 面の後ろの媒質はその面の材料（空なら空気）、鏡と座標ブレークは前の
//! 媒質を引き継ぐ。面を入れると、入れた面の後ろの区間はその面の材料になる。

use crate::biconic::{XSection, XyPoly};
use crate::error::Result;
use crate::freeform::ZernSag;
use crate::glass::{self, Glass};
use crate::param::{Kind, Param, Target};
use crate::pickup::Pickup;
use crate::solves::{solve_kind_of, Solve};
use crate::surface::{After, Aperture, Material, SurfType, Surface};
use crate::system::Prescription;
use crate::system::{Batch, FieldCond, FieldType, System};
use crate::{invalid, notimpl};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// 面タイプの名前（.zmx の名前と、短い別名）
pub fn surf_type_parse(s: &str) -> Result<SurfType> {
    Ok(match s.trim().to_ascii_uppercase().as_str() {
        "STANDARD" | "STD" => SurfType::Standard,
        "EVENASPH" | "EVEN_ASPHERE" | "ASPH" => SurfType::EvenAsph,
        "COORDBRK" | "CB" | "COORDINATE_BREAK" => SurfType::CoordBrk,
        "JONESMAT" | "JONES" => SurfType::Jones,
        "PARAXIAL" => SurfType::Paraxial,
        "TOROIDAL" => SurfType::Toroidal,
        "SZERNSAG" => SurfType::ZernikeStd,
        "FZERNSAG" => SurfType::ZernikeFringe,
        "GRID_SAG" => SurfType::GridSag,
        "FRESNELS" => SurfType::Fresnel,
        "CFRESNEL" => SurfType::CylFresnel,
        "BINARY_2" => SurfType::Binary2,
        "BINARY_1" => SurfType::Binary1,
        "DGRATING" | "GRATING" => SurfType::Grating,
        "GRINSUR8" => SurfType::Gradium,
        "GRINSUR9" => SurfType::Gradient9,
        "GRINSUR5" => SurfType::Gradient5,
        "ODDASPHE" | "ODD_ASPHERE" => SurfType::OddAsph,
        "TILTSURF" | "TILTED" => SurfType::TiltSurf,
        "IRREGULA" | "IRREGULAR" => SurfType::Irregular,
        "USER" => SurfType::User,
        "USERSHAPE" => SurfType::UserShape,
        // .zmx では x の向きの断面があれば BICONICX、無ければ XPOLYNOM
        "BICONICXY" | "BICONICX" | "BICONIC" | "XPOLYNOM" => SurfType::BiconicXy,
        _ => invalid!("surface type {s}"),
    })
}

/// 面タイプの .zmx の名前（.zmx に 1 対 1 の名前が無い種類は USER・USERSHAPE・BICONICXY）
pub fn surf_type_name(t: SurfType) -> &'static str {
    match t {
        SurfType::Standard => "STANDARD",
        SurfType::EvenAsph => "EVENASPH",
        SurfType::CoordBrk => "COORDBRK",
        SurfType::Jones => "JONESMAT",
        SurfType::Paraxial => "PARAXIAL",
        SurfType::Toroidal => "TOROIDAL",
        SurfType::ZernikeStd => "SZERNSAG",
        SurfType::ZernikeFringe => "FZERNSAG",
        SurfType::GridSag => "GRID_SAG",
        SurfType::Fresnel => "FRESNELS",
        SurfType::CylFresnel => "CFRESNEL",
        SurfType::Binary2 => "BINARY_2",
        SurfType::Binary1 => "BINARY_1",
        SurfType::Grating => "DGRATING",
        SurfType::Gradium => "GRINSUR8",
        SurfType::Gradient9 => "GRINSUR9",
        SurfType::Gradient5 => "GRINSUR5",
        SurfType::OddAsph => "ODDASPHE",
        SurfType::TiltSurf => "TILTSURF",
        SurfType::Irregular => "IRREGULA",
        SurfType::User => "USER",
        SurfType::UserShape => "USERSHAPE",
        SurfType::BiconicXy => "BICONICXY",
    }
}

/// 面の種類の形のデータが揃っているか
fn type_data_ok(d: &Surface) -> Result<()> {
    let ok = match d.typ() {
        SurfType::ZernikeStd | SurfType::ZernikeFringe => match d.zern() {
            Some(_) => true,
            None => invalid!(
                "surface type {} needs its Zernike terms (at least the normalization radius zern_norm)",
                surf_type_name(d.typ())
            ),
        },
        SurfType::GridSag => d.grid().is_some(),
        SurfType::CylFresnel => d.cylf().is_some(),
        SurfType::Binary2 => d.bin2().is_some(),
        SurfType::Binary1 => d.bin1().is_some(),
        SurfType::Gradium | SurfType::Gradient9 | SurfType::Gradient5 => d.grin().is_some(),
        SurfType::User => d.user().is_some(),
        SurfType::UserShape => d.user_shape().is_some(),
        _ => true,
    };
    if !ok {
        notimpl!(
            "changing to surface type {} (it needs shape data; read it from a .zmx)",
            surf_type_name(d.typ())
        );
    }
    Ok(())
}

/// 面の値（[`System::set_surface_fields`] に名前と組で渡す）
#[derive(Debug, Clone, PartialEq)]
pub enum SurfValue {
    Num(f64),
    Nums(Vec<f64>),
    Text(String),
    Bool(bool),
    Aperture(Aperture),
}

/// 材料なし（座標ブレークの材料。読込・展開では [`Material::Inherit`]）
fn no_material(m: &Material) -> bool {
    matches!(m, Material::Air | Material::Inherit)
}

/// 面の値の名前（[`System::set_surface_fields`]・[`System::surface_fields`]）
pub const SURF_FIELDS: &[&str] = &[
    "type",
    "comment",
    "t",
    "c",
    "r",
    "k",
    "asph",
    "zern_coef",
    "zern_norm",
    "zern_extrapolate",
    "zern_dx",
    "zern_dy",
    "cx",
    "bic_free",
    "bic_cx",
    "bic_kx",
    "xy_norm",
    "xy_coef",
    "grating_lines",
    "grating_order",
    "binary1_order",
    "binary1_norm",
    "binary1_coef",
    "binary2_order",
    "err_on",
    "err_size",
    "err_scale",
    "err_angle",
    "err_added",
    "material",
    "coating",
    "semi",
    "semi_auto",
    "mech",
    "mech_auto",
    "chip",
    "ignore",
    "aperture",
    "cb",
    "cb_order",
    "cb_return",
    "focal",
    "jones",
    "dn",
    "disp",
    "nd",
    "vd",
    "dpgf",
];

/// 面の値の名前が表す 1 つの量（c r t k dn disp semi coating）。"r" は曲率（ピックアップ・ソルブの先は曲率）
fn field_qty(name: &str) -> Option<Kind> {
    match name {
        "r" => Some(Kind::Curv),
        "semi" => Some(Kind::Semi),
        "coating" => Some(Kind::Coating),
        _ => Kind::parse(name).ok().filter(|k| k.is_pick()),
    }
}

/// 面の値の名前 name を変えると、ピックアップの量 w の先も変わるか（面の値の名前とピックアップの量の対応はここだけ）
fn field_takes(name: &str, w: Kind) -> bool {
    match name {
        // 材料は媒質のずれのピックアップ（材料のピックアップ）と一緒に動く
        "material" | "nd" | "vd" | "dpgf" => w == Kind::Dn,
        // 面タイプのパラメータに入る値
        "asph" | "cb" | "cx" | "bic_cx" | "bic_kx" | "bic_free" | "focal" | "jones"
        | "grating_lines" | "grating_order" | "binary1_order" | "binary2_order" => {
            matches!(w, Kind::Parm(_))
        }
        _ => field_qty(name) == Some(w),
    }
}

impl SurfValue {
    fn num(&self, name: &str) -> Result<f64> {
        match self {
            SurfValue::Num(v) => Ok(*v),
            _ => invalid!("surface value {name} must be a number"),
        }
    }
    fn nums(&self, name: &str, n: Option<usize>) -> Result<Vec<f64>> {
        let v = match self {
            SurfValue::Nums(v) => v.clone(),
            SurfValue::Num(x) if n.is_none() => vec![*x],
            _ => invalid!("surface value {name} must be a list of numbers"),
        };
        if let Some(n) = n {
            if v.len() != n {
                invalid!("surface value {name} has {n} items ({} items)", v.len());
            }
        }
        if v.iter().any(|x| !x.is_finite()) {
            invalid!("surface value {name} = {v:?}");
        }
        Ok(v)
    }
    fn text(&self, name: &str) -> Result<String> {
        match self {
            SurfValue::Text(v) => Ok(v.clone()),
            _ => invalid!("surface value {name} must be a string"),
        }
    }
    fn flag(&self, name: &str) -> Result<bool> {
        match self {
            SurfValue::Bool(v) => Ok(*v),
            _ => invalid!("surface value {name} must be true or false"),
        }
    }
}

impl System {
    /// 文書を f で直して作り直す: 面の値の確かめ、材料からの屈折率、ピックアップの解決、厚さのソルブ、
    /// 系の確かめ、自動の半直径。失敗なら元のまま
    pub fn edit(&mut self, f: impl FnOnce(&mut Prescription) -> Result<()>) -> Result<()> {
        self.edit_sys(|s| f(s.rx_mut()))
    }

    /// 文書を f で直し、値はそのまま置く（ピックアップ・ソルブ・屈折率・自動の半直径は求め直さない）。
    /// 座標系・近軸量などは作り直し、系を確かめる。失敗なら元のまま（[`System::batch`] の中では系ごと捨てる）
    pub fn edit_raw(&mut self, f: impl FnOnce(&mut Prescription) -> Result<()>) -> Result<()> {
        if self.batch != Batch::Off {
            f(self.rx_mut())?;
            return self.changed();
        }
        let mut s = self.clone();
        f(s.rx_mut())?;
        s.changed()?;
        *self = s;
        Ok(())
    }

    /// ピックアップを解決し、ソルブを解き直す（[`System::edit_raw`] で足したピックアップ・ソルブを効かせる）。
    /// 座標系・近軸量などは作り直す
    pub fn resolve_links(&mut self) -> Result<()> {
        self.invalidate_frames();
        self.resolve_pickups()?;
        if !self.solves.is_empty() || !self.macro_parms.is_empty() {
            self.solve_thickness()?;
        }
        self.changed()
    }

    /// 系を複製して f で変え、編集の後始末（`refresh`）をしてから差し替える。失敗なら元のまま
    /// （[`System::batch`] の中では複製せずに直し、失敗した系は batch が捨てる）
    pub(crate) fn edit_sys(&mut self, f: impl FnOnce(&mut System) -> Result<()>) -> Result<()> {
        // まとめた編集の中では複製しない（失敗すれば batch が系ごと捨てる）
        if self.batch != Batch::Off {
            f(self)?;
            return self.refresh();
        }
        let mut s = self.clone();
        f(&mut s)?;
        s.refresh()?;
        *self = s;
        Ok(())
    }

    /// 編集の後始末: 面の値の確かめ、材料からの屈折率、ピックアップの解決、厚さのソルブ、系の確かめ
    pub(crate) fn refresh(&mut self) -> Result<()> {
        self.invalidate_frames();
        let ns = self.surfaces.len();
        if ns < 3 {
            invalid!("too few surfaces ({ns})");
        }
        if self.surfaces.iter().filter(|d| d.stop).count() != 1 {
            invalid!("there must be exactly one stop surface");
        }
        for (j, d) in self.surfaces.iter().enumerate() {
            type_data_ok(d)?;
            match d.mat {
                Material::Index(n) if !(n.is_finite() && n > 0.0) => {
                    invalid!("surface {j} index {n}")
                }
                Material::Model { nd, vd, dpgf }
                    if !(nd.is_finite() && nd > 0.0 && vd.is_finite() && dpgf.is_finite()) =>
                {
                    invalid!("surface {j}: model glass nd {nd}, vd {vd}, dpgf {dpgf}")
                }
                _ => {}
            }
            if d.typ() == SurfType::CoordBrk && !no_material(&d.mat) {
                invalid!("surface {j}: material {} on a coordinate break", d.mat);
            }
            if j > 0 && !d.t.is_finite() {
                invalid!("surface {j} thickness {}", d.t);
            }
            for (name, v) in [("c", d.c), ("k", d.k), ("semi", d.semi)] {
                if !v.is_finite() {
                    invalid!("surface {j} {name} = {v}");
                }
            }
        }
        if self.glrs >= ns {
            invalid!(
                "global coordinate reference surface {} ({ns} surfaces)",
                self.glrs
            );
        }
        self.pick_names()?;
        self.refresh_media()?;
        self.resolve_pickups()?;
        self.resolve_media()?;
        if !self.solves.is_empty() || !self.macro_parms.is_empty() {
            self.solve_thickness()?;
        }
        self.check_configs()?;
        self.changed()?;
        // 自動の半直径を光線から求め直す
        self.update_semi();
        Ok(())
    }

    /// ガラスを足す（同じ名前は置き換える）。屈折率は材料を設定したときに作る
    pub fn add_glasses(&mut self, g: HashMap<String, Glass>) {
        std::sync::Arc::make_mut(&mut self.rx_mut().glasses).extend(g);
        self.invalidate_frames();
    }

    /// カタログ（AGF の名前、例 "SCHOTT"）を探す場所 dirs から読んで足す。見つからないカタログの名前を返す
    pub fn add_glass_catalogs(&mut self, names: &[String], dirs: &[PathBuf]) -> Vec<String> {
        let (g, missing) = glass::load_catalogs(names, &glass::catalog_dirs(dirs));
        self.add_glasses(g);
        missing
    }

    // ------------------------------------------------------------------------------ 面の挿入・削除
    /// 面 at の前に面 d を入れる（at は 1〜像面）。d.n が空なら材料から屈折率を作る
    pub fn insert_surface(&mut self, at: usize, d: Surface) -> Result<()> {
        if at == 0 || at > self.image() {
            invalid!("position {at} to insert a surface (1 to {})", self.image());
        }
        if d.stop {
            invalid!("make the inserted surface the stop with set_stop");
        }
        self.edit_sys(|s| {
            let mut d = d;
            if d.is_mirror() {
                d.mat = "MIRROR".into();
            }
            // 玉・群の範囲の中（最初の面より後ろ、最後の面まで）に入れた面は範囲に含める。最初の面の前なら含めない
            s.rx_mut().insert_surfaces(at, vec![d]);
            Ok(())
        })
    }

    /// 面 j の値をまとめて変える（名前は [`SURF_FIELDS`]。"r" は曲率半径で 0 なら平面、"type" は最初に当てる）。
    /// 厚さのソルブ・ピックアップで決まる値は変えられない。material は [`System::set_material`] と同じ
    pub fn set_surface_fields(&mut self, j: usize, fields: &[(String, SurfValue)]) -> Result<()> {
        if j > self.image() {
            invalid!("surface {j} (surfaces are 0 to {})", self.image());
        }
        for (name, _) in fields {
            if !SURF_FIELDS.contains(&name.as_str()) {
                invalid!("surface value name {name} ({})", SURF_FIELDS.join(" "));
            }
            if let Some(pk) = self
                .pickups
                .iter()
                .find(|q| q.dst == j && field_takes(name, q.what))
            {
                invalid!("surface {j} {name} is a pickup from surface {}", pk.src);
            }
            // 曲率・厚さ・円錐係数のソルブ（"r" は曲率のソルブ）
            let kind =
                field_qty(name).filter(|k| matches!(k, Kind::Curv | Kind::Thick | Kind::Conic));
            if let Some(k) = kind {
                if self
                    .solves
                    .iter()
                    .any(|q| q.surf == j && q.kind.param_kind() == k)
                {
                    invalid!("surface {j} {name} is set by a solve");
                }
            }
        }
        // 種類・材料・値を 1 つの複製に当て、後始末は最後に 1 回
        let typ = match fields.iter().find(|(n, _)| n == "type") {
            Some((_, v)) => {
                let t = surf_type_parse(&v.text("type")?)?;
                self.check_surface_type(j, t)?;
                Some(t)
            }
            None => None,
        };
        let mat = match fields.iter().find(|(n, _)| n == "material") {
            Some((_, v)) => {
                let txt = v.text("material")?;
                Some((self.check_material(j, &txt)?, txt))
            }
            None => None,
        };
        self.edit_sys(|s| {
            let end = j + 1 == s.surfaces.len();
            let d = &mut s.rx_mut().surfaces[j];
            apply_fields(d, j, end, typ, mat, fields)?;
            // 浮動開口の半径は半直径（開口そのものを書いたときは書いた値）
            let has = |k: &str| fields.iter().any(|(n, _)| n == k);
            if let (Aperture::Floating { semi }, true, false) =
                (&mut d.ap, has("semi"), has("aperture"))
            {
                *semi = d.semi;
            }
            Ok(())
        })
    }

    /// 面 j の値（名前は [`SURF_FIELDS`] と "mirror"・"stop"・"n"。"zern_" の値は Zernike の項のある面、"bic_"・"xy_" の値はバイコーニック + XY 多項式の面だけ。モデルガラスの "nd"・"vd"・"dpgf" は "material" の字にある）
    pub fn surface_fields(&self, j: usize) -> Result<Vec<(&'static str, SurfValue)>> {
        let Some(d) = self.surfaces.get(j) else {
            invalid!("surface {j} (surfaces are 0 to {})", self.image());
        };
        use SurfValue::*;
        let mut out = vec![
            ("type", Text(surf_type_name(d.typ()).into())),
            ("comment", Text(d.comment.clone())),
            ("t", Num(d.t)),
            ("c", Num(d.c)),
            ("r", Num(if d.c == 0.0 { f64::INFINITY } else { 1.0 / d.c })),
            ("k", Num(d.k)),
            ("asph", Nums(d.asph().to_vec())),
            ("cx", Num(d.cx())),
            ("material", Text(d.mat.name())),
            ("mirror", Bool(d.is_mirror())),
            ("coating", Text(d.coat.clone())),
            ("semi", Num(d.semi)),
            ("semi_auto", Bool(d.semi_auto)),
            ("mech", Num(self.mech_radius(j))),
            ("mech_auto", Bool(d.mech_semi.is_none())),
            ("chip", Num(d.chip_zone)),
            ("stop", Bool(d.stop)),
            ("ignore", Bool(d.ignore)),
            ("aperture", Aperture(d.ap)),
            ("cb", Nums(d.cb().to_vec())),
            ("cb_order", Num(d.cb_order() as f64)),
            (
                "cb_return",
                Nums(d.coord_return.map_or(vec![0.0, 0.0], |c| {
                    vec![c.mode.os_code() as f64, c.surf as f64]
                })),
            ),
            ("focal", Num(d.focal())),
            ("jones", Nums(d.jones().to_vec())),
            ("dn", Num(d.dn)),
            ("disp", Num(d.disp)),
            ("n", Nums(self.n(j).to_vec())),
        ];
        if let Some(z) = d.zern() {
            out.extend([
                ("zern_coef", Nums(z.coef.clone())),
                ("zern_norm", Num(z.norm)),
                ("zern_extrapolate", Bool(z.extrapolate)),
                ("zern_dx", Num(z.dx)),
                ("zern_dy", Num(z.dy)),
            ]);
        }
        if let crate::shape::Shape::BiconicXy(b) = d.nominal() {
            out.extend([
                ("bic_free", Bool(d.x_section().is_some())),
                ("bic_cx", Num(b.cx)),
                ("bic_kx", Num(b.kx)),
            ]);
        }
        if let Some(p) = d.xy() {
            out.extend([
                ("xy_norm", Num(p.norm())),
                ("xy_coef", Nums(p.coef().to_vec())),
            ]);
        }
        if let Some(g) = d.grating() {
            out.extend([
                ("grating_lines", Num(g.lines_per_mm)),
                ("grating_order", Num(g.order)),
            ]);
        }
        if let Some(b) = d.bin1() {
            out.extend([
                ("binary1_order", Num(b.order)),
                ("binary1_norm", Num(b.poly.norm())),
                ("binary1_coef", Nums(b.poly.coef().to_vec())),
            ]);
        }
        if let Some(b) = d.bin2() {
            out.push(("binary2_order", Num(b.order)));
        }
        if let Some(e) = &d.figure_error {
            out.extend([
                ("err_on", Bool(e.on())),
                match e.size() {
                    Some(s) => ("err_size", Num(s.value)),
                    None => ("err_scale", Num(e.scale())),
                },
                ("err_angle", Num(e.angle())),
            ]);
            if let Some(z) = e.added() {
                out.push(("err_added", Nums(z.coef.clone())));
            }
        }
        Ok(out)
    }

    /// 面 j（1〜像面の 1 つ前）を消す。消した面を参照するピックアップ・ソルブ・マルチコンフィグの行は外し、その説明を返す
    pub fn delete_surface(&mut self, j: usize) -> Result<Vec<String>> {
        if j == 0 || j >= self.image() {
            invalid!("surface {j} to delete (1 to {})", self.image() - 1);
        }
        if self.surfaces[j].stop {
            invalid!("surface {j} is the stop (make another surface the stop with set_stop first)");
        }
        if let FieldType::Solve(c) = self.field_type {
            let used = match c {
                FieldCond::Position { surf } => surf == j,
                FieldCond::DirSum { s1, s2 } | FieldCond::DirDiff { s1, s2 } => s1 == j || s2 == j,
            };
            if used {
                invalid!("surface {j} is used by the field setting (change the field type first)");
            }
        }
        let mut notes = Vec::new();
        self.edit_sys(|s| {
            notes = drop_refs(s, j);
            s.rx_mut().surfaces.remove(j);
            // 玉・群の範囲は drop_refs で縮めてある
            s.rx_mut()
                .move_surface_numbers(|k| if k > j { k - 1 } else { k });
            Ok(())
        })?;
        Ok(notes)
    }

    /// 面 j を絞りにする
    pub fn set_stop(&mut self, j: usize) -> Result<()> {
        if j == 0 || j >= self.image() {
            invalid!("stop surface {j} (1 to {})", self.image() - 1);
        }
        self.edit_sys(|s| {
            for (k, d) in s.rx_mut().surfaces.iter_mut().enumerate() {
                d.stop = k == j;
            }
            Ok(())
        })
    }

    /// 面 j の種類を変える。種類で意味の変わる値（曲率・円錐係数・非球面、座標ブレークの値、傾き偏心）は、
    /// 新しい種類に無いものを 0 に戻す。Zernike の面は、項を持っていなければ項の無い形（正規化半径は半直径、その外にも
    /// 項を使う）から始める。ほかの形のデータの要る種類（Grid Sag など）は、その面がすでに持つときだけ
    pub fn set_surface_type(&mut self, j: usize, typ: SurfType) -> Result<()> {
        self.check_surface_type(j, typ)?;
        check_terms(&self.surfaces[j], j, typ)?;
        self.edit_sys(|s| {
            let d = &mut s.rx_mut().surfaces[j];
            set_type(d, typ);
            let fringe = typ == SurfType::ZernikeFringe;
            let norm = if d.semi > 0.0 { d.semi } else { 1.0 };
            if let (true, Some(z @ None)) = (fringe || typ == SurfType::ZernikeStd, d.zern_mut()) {
                *z = Some(Arc::new(ZernSag::new(fringe, norm, Vec::new(), true)));
            }
            Ok(())
        })
    }

    /// [`Self::set_surface_type`] の前の確かめ
    fn check_surface_type(&self, j: usize, typ: SurfType) -> Result<()> {
        if j == 0 || j > self.image() {
            invalid!("surface {j}");
        }
        if typ == SurfType::CoordBrk && (j == self.image() || self.surfaces[j].stop) {
            invalid!("surface {j} (image or stop) can't be a coordinate break");
        }
        Ok(())
    }

    /// 面 j の材料（ガラス名・"nd,vd[,dpgf]"・空か AIR・MIRROR）を変える。dn・disp は残す
    pub fn set_material(&mut self, j: usize, mat: &str) -> Result<()> {
        let m = self.check_material(j, mat)?;
        self.edit_sys(|s| set_material(&mut s.rx_mut().surfaces[j], j, m, mat))
    }

    /// [`Self::set_material`] の前の確かめ。読んだ材料を返す
    fn check_material(&self, j: usize, mat: &str) -> Result<Material> {
        if j > self.image() {
            invalid!("surface {j}");
        }
        let m = Material::parse(mat);
        if j == 0 && m.is_mirror() {
            invalid!("the object surface can't be a mirror");
        }
        Ok(m)
    }

    /// 面 j の膜（膜ファイルの名前、空で無し）
    pub fn set_coating(&mut self, j: usize, coat: &str) -> Result<()> {
        if j > self.image() {
            invalid!("surface {j}");
        }
        self.edit_sys(|s| {
            s.rx_mut().surfaces[j].coat = coat.trim().to_string();
            Ok(())
        })
    }

    /// 面 j の開口（[`Aperture::None`] で無し）
    pub fn set_aperture(&mut self, j: usize, ap: Aperture) -> Result<()> {
        if j > self.image() {
            invalid!("surface {j}");
        }
        self.edit_sys(|s| {
            s.rx_mut().surfaces[j].ap = ap;
            Ok(())
        })
    }

    // ------------------------------------------------------------------------------ ピックアップ・ソルブ
    /// ピックアップを足す（同じ先・同じ量のものは置き換える）。先の値はすぐに元から決まる
    pub fn add_pickup(&mut self, p: Pickup) -> Result<()> {
        let ns = self.surfaces.len();
        if p.src >= ns || p.dst >= ns || p.src == p.dst {
            invalid!("pickup surfaces (from {}, to {})", p.src, p.dst);
        }
        if !p.scale.is_finite() || !p.offset.is_finite() {
            invalid!("pickup scale {} and offset {}", p.scale, p.offset);
        }
        if let Some(k) = solve_kind_of(p.what) {
            if self
                .solves
                .iter()
                .any(|q| q.surf == p.dst && q.kind.param_kind() == k)
            {
                invalid!(
                    "surface {} {:?} is set by a solve (remove_solve first)",
                    p.dst,
                    p.what
                );
            }
        }
        if let Some(v) = p.value_in(self) {
            if !v.is_finite() {
                invalid!(
                    "the pickup value is not finite (from surface {} {v})",
                    p.src
                );
            }
        }
        self.edit_sys(|s| {
            s.rx_mut()
                .pickups
                .retain(|q| !(q.dst == p.dst && q.what == p.what));
            s.rx_mut().pickups.push(p);
            Ok(())
        })
    }

    /// 面 dst の量 what のピックアップを外す（値は今の値のまま残る）。無ければエラー
    pub fn remove_pickup(&mut self, dst: usize, what: crate::param::Kind) -> Result<()> {
        if !self.pickups.iter().any(|q| q.dst == dst && q.what == what) {
            invalid!("no pickup of {what:?} on surface {dst}");
        }
        self.edit_sys(|s| {
            s.rx_mut()
                .pickups
                .retain(|q| !(q.dst == dst && q.what == what));
            Ok(())
        })
    }

    /// ソルブ（厚さか曲率、[`crate::solves::SolveKind`]）を足す（同じ面・同じ量のものは置き換える）。値はすぐに解き直す
    pub fn add_solve(&mut self, q: Solve) -> Result<()> {
        let ns = self.surfaces.len();
        if q.surf == 0 || q.surf + 1 >= ns || q.kind.other_surface().is_some_and(|f| f >= ns) {
            invalid!("solve surface {} (1 to {})", q.surf, ns - 2);
        }
        let pk = q.kind.param_kind();
        self.check_param(Param::new(q.surf, pk))?;
        if !q.kind.value().is_finite() {
            invalid!("solve value {}", q.kind.value());
        }
        if self
            .pickups
            .iter()
            .any(|p| p.dst == q.surf && solve_kind_of(p.what) == Some(pk))
        {
            invalid!(
                "surface {} {} is set by a pickup (remove_pickup first)",
                q.surf,
                pk.name()
            );
        }
        self.edit_sys(|s| {
            s.rx_mut()
                .solves
                .retain(|x| !(x.surf == q.surf && x.kind.param_kind() == pk));
            s.rx_mut().solves.push(q);
            Ok(())
        })
    }

    /// 円錐係数・半直径・機械半径・面タイプのパラメータの ZPL マクロのソルブ（[`crate::zpl_solve::MacroParm`]）を足す（同じ面・
    /// 同じ量のものは置き換える）。マクロは [`System::macros`] の番号。値はすぐに解き直す
    pub fn add_macro_parm(&mut self, q: crate::zpl_solve::MacroParm) -> Result<()> {
        let ns = self.surfaces.len();
        if q.surf == 0 || q.surf >= ns {
            invalid!("macro solve surface {} (1 to {})", q.surf, ns - 1);
        }
        if q.id as usize >= self.macros.len() {
            invalid!("no macro {} (the system has {})", q.id, self.macros.len());
        }
        if !matches!(
            q.what,
            Kind::Conic | Kind::Semi | Kind::MechSemi | Kind::Parm(_)
        ) {
            invalid!(
                "a macro solve sets k, semi, mech or p1.. (not {})",
                q.what.name()
            );
        }
        if !q.what.is_pick_only() {
            self.check_param(Param::new(q.surf, q.what))?;
        }
        self.edit_sys(|s| {
            s.rx_mut()
                .macro_parms
                .retain(|x| !(x.surf == q.surf && x.what == q.what));
            s.rx_mut().macro_parms.push(q);
            Ok(())
        })
    }

    /// 面 surf の量 what（円錐係数・半直径・機械半径・面タイプのパラメータ）のマクロのソルブを外す（値は今のまま残る）。
    /// 無ければエラー
    pub fn remove_macro_parm(&mut self, surf: usize, what: Kind) -> Result<()> {
        let hit = |x: &crate::zpl_solve::MacroParm| x.surf == surf && x.what == what;
        if !self.macro_parms.iter().any(hit) {
            invalid!("no macro solve of {} on surface {surf}", what.name());
        }
        self.edit_sys(|s| {
            s.rx_mut().macro_parms.retain(|x| !hit(x));
            Ok(())
        })
    }

    /// 面 surf の量 kind（[`Kind::Thick`] か [`Kind::Curv`]）のソルブを外す（値は今のまま残る）。無ければエラー
    pub fn remove_solve(&mut self, surf: usize, kind: Kind) -> Result<()> {
        let hit = |x: &Solve| x.surf == surf && x.kind.param_kind() == kind;
        if !self.solves.iter().any(hit) {
            invalid!("no solve of {} on surface {surf}", kind.name());
        }
        self.edit_sys(|s| {
            s.rx_mut().solves.retain(|x| !hit(x));
            Ok(())
        })
    }
}

/// 面 j を消す前に、j を参照するピックアップ・ソルブ・表の行・玉・群の範囲を外す。説明を返す
pub(crate) fn drop_refs(s: &mut System, j: usize) -> Vec<String> {
    let mut notes = s.rx_mut().drop_place_returns(j);
    s.rx_mut().surface_names.retain(|n| n.surface != j);
    s.rx_mut().block_gaps.retain(|k| *k != j);
    let mut gone: Vec<String> = Vec::new();
    s.rx_mut().names.retain(|n| {
        let hit = n.param.target == Target::Surf(j);
        if hit && !n.auto {
            gone.push(format!("{}.{}", n.name, n.param.kind.name()));
        }
        !hit
    });
    if !gone.is_empty() {
        notes.push(format!(
            "removed the parameter names {} (surface {j} was deleted)",
            gone.join(", ")
        ));
    }
    s.rx_mut().macro_parms.retain(|q| {
        let hit = q.surf == j;
        if hit {
            notes.push(format!(
                "removed the macro solve of surface {j} ({})",
                q.label()
            ));
        }
        !hit
    });
    s.rx_mut().finishes.retain(|f| {
        let hit = f.surface == Some(j) || f.edge == Some(j);
        if hit {
            notes.push(format!("removed the finish of surface {j}"));
        }
        !hit
    });
    for (k, d) in s.rx_mut().surfaces.iter_mut().enumerate() {
        if d.coord_return.is_some_and(|c| c.surf == j) {
            d.coord_return = None;
            notes.push(format!(
                "removed the coordinate return of surface {k} (to surface {j})"
            ));
        }
    }
    s.rx_mut().pickups.retain(|p| {
        let used = p.src == j || p.dst == j;
        if used {
            notes.push(format!(
                "removed the pickup of surface {} {:?} (from surface {} {:?})",
                p.dst,
                p.what,
                p.src,
                p.from.unwrap_or(p.what)
            ));
        }
        !used
    });
    s.rx_mut().solves.retain(|q| {
        let used = q.surf == j || q.kind.other_surface() == Some(j);
        if used {
            notes.push(if q.kind.is_curv() {
                format!(
                    "removed the curvature solve of surface {} ({:?})",
                    q.surf, q.kind
                )
            } else {
                format!(
                    "removed the thickness solve of surface {} ({:?})",
                    q.surf, q.kind
                )
            });
        }
        !used
    });
    // 玉・群: 範囲を縮め、空になった範囲・玉・群は外す
    let mut unit_map: Vec<Option<usize>> = Vec::with_capacity(s.units.len());
    let mut kept = Vec::new();
    for u in std::mem::take(&mut s.rx_mut().units) {
        let mut u = u;
        u.spans.retain_mut(|sp| {
            let [a, b] = *sp;
            let a2 = if a > j { a - 1 } else { a };
            let b2 = if b >= j && b > 0 { b - 1 } else { b };
            if a == j && b == j {
                return false;
            }
            // 付け替えもここで済ませる（範囲の端の扱いが違う）
            *sp = [a2, b2];
            true
        });
        if u.spans.is_empty() {
            notes.push(format!(
                "removed lens or group {} (its surfaces are gone)",
                u.name
            ));
            unit_map.push(None);
        } else {
            unit_map.push(Some(kept.len()));
            kept.push(u);
        }
    }
    s.rx_mut().units = kept;
    if let Some(c) = &mut s.rx_mut().configs {
        c.rows.retain(|r| {
            let used = match r.param.target {
                Target::Unit(u) => unit_map.get(u).copied().flatten().is_none(),
                Target::System => false,
                Target::Surf(k) => k == j,
            };
            if used {
                notes.push(format!(
                    "removed multi-configuration row {}",
                    r.param.name()
                ));
            }
            !used
        });
        // 消した行を元にする別の行のピックアップは、値を残して外す
        let gone = |q: &Param| match q.target {
            Target::Unit(u) => unit_map.get(u).copied().flatten().is_none(),
            Target::System => false,
            Target::Surf(k) => k == j,
        };
        for r in c.rows.iter_mut() {
            r.picks.retain(|q| !q.row.as_ref().is_some_and(gone));
            for q in r.picks.iter_mut() {
                if let Some(Target::Unit(u)) = q.row.as_mut().map(|x| &mut x.target) {
                    if let Some(Some(k)) = unit_map.get(*u) {
                        *u = *k;
                    }
                }
            }
        }
        for r in c.rows.iter_mut() {
            if let Target::Unit(u) = &mut r.param.target {
                if let Some(Some(k)) = unit_map.get(*u) {
                    *u = *k;
                }
            }
        }
    }
    // 機構部品: 置く面を消したら外す。保持する面からは外す
    s.rx_mut().mechanics.retain_mut(|m| {
        m.holds.retain(|&h| h != j);
        if m.surface == j {
            notes.push(format!(
                "removed mechanical part {} (its surface {j} was deleted)",
                m.name
            ));
            return false;
        }
        true
    });
    // 描く立体: 代わりに描く面を消したら外す（面の並びで描く）
    s.rx_mut()
        .solids
        .retain(|d| d.surface != j && !d.surfaces.contains(&j));
    s.rx_mut().mirror_sets.retain(|m| !m.contains(&j));
    s.rx_mut().ports.retain(|p| p.surface != j);
    if s.glrs == j {
        notes.push(format!(
            "the global coordinate reference surface {j} was deleted, so it is now surface 1"
        ));
        s.rx_mut().glrs = 1;
    }
    notes
}

/// 面 d（系の面 j、end は像面）に面の値を当てる（[`System::set_surface_fields`] の中身。種類・材料は確かめた後の値）
fn apply_fields(
    d: &mut Surface,
    j: usize,
    end: bool,
    typ: Option<SurfType>,
    mat: Option<(Material, String)>,
    fields: &[(String, SurfValue)],
) -> Result<()> {
    if let Some(t) = typ {
        // 係数も一緒に書くなら、前の係数は持ち越さない
        let given = fields.iter().any(|(n, _)| n == "zern_coef");
        if let (true, Some(Some(z))) = (given, d.zern_mut()) {
            Arc::make_mut(z).coef.clear();
        }
        check_terms(d, j, t)?;
        // 正規化半径を省くと項の大きさが決まらない
        let terms = |v: &SurfValue| v.nums("binary1_coef", None).is_ok_and(|a| !a.is_empty());
        if t == SurfType::Binary1
            && d.typ() != t
            && (fields.iter()).any(|(n, v)| n == "binary1_coef" && terms(v))
            && !fields.iter().any(|(n, _)| n == "binary1_norm")
        {
            invalid!("surface {j}: write binary1_norm with binary1_coef");
        }
        set_type(d, t);
    }
    if let Some((m, txt)) = mat {
        set_material(d, j, m, &txt)?;
    }
    let mut zern = false;
    // バイコーニックの x の向きの値は、y の向きの値を当てた後に（無い値は y の値から始める）。y と同じにする指定は最後
    let late = |n: &str| match n {
        "bic_cx" | "bic_kx" => 1,
        "bic_free" => 2,
        _ => 0,
    };
    let mut fields: Vec<&(String, SurfValue)> = fields.iter().collect();
    fields.sort_by_key(|(n, _)| late(n));
    for (name, v) in fields {
        match name.as_str() {
            "type" | "material" => {}
            "comment" => d.comment = v.text(name)?,
            "t" => {
                let t = v.num(name)?;
                if j == 0 && t.is_infinite() && t > 0.0 {
                    d.t = t;
                } else if !t.is_finite() {
                    invalid!("surface {j} thickness {t}");
                } else {
                    d.t = t;
                }
            }
            "c" => d.c = v.num(name)?,
            "r" => {
                let r = v.num(name)?;
                d.c = if r == 0.0 || r.is_infinite() {
                    0.0
                } else {
                    1.0 / r
                };
            }
            "k" => d.k = v.num(name)?,
            "asph" => {
                let a = v.nums(name, None)?;
                if !d.set_asph(a) {
                    invalid!(
                        "surface {j} ({:?}) can't hold these asphere coefficients (asph)",
                        d.typ()
                    );
                }
            }
            "zern_coef" | "zern_norm" | "zern_extrapolate" | "zern_dx" | "zern_dy" => {
                set_zern(d, j, name, v)?;
                zern = true;
            }
            "bic_free" | "bic_cx" | "bic_kx" => set_x_section(d, j, name, v)?,
            "xy_norm" | "xy_coef" => set_xy(d, j, name, v)?,
            "grating_lines" | "grating_order" | "binary1_order" | "binary1_norm"
            | "binary1_coef" | "binary2_order" => set_phase(d, j, name, v)?,
            "err_on" | "err_size" | "err_scale" | "err_angle" | "err_added" => {
                set_figure(d, j, name, v)?
            }
            "cx" => {
                let x = v.num(name)?;
                match d.cx_mut() {
                    Some(c) => *c = x,
                    // ほかの種類の 0 は持たない値と同じ
                    None if x == 0.0 => {}
                    None => invalid!("surface {j} is not a toroidal surface (cx)"),
                }
            }
            "coating" => d.coat = v.text(name)?.trim().to_string(),
            // 数なら固定、"auto" なら自動
            "semi" => match v {
                SurfValue::Text(t) if t.trim().eq_ignore_ascii_case("auto") => d.semi_auto = true,
                _ => {
                    d.semi = v.num(name)?;
                    d.semi_auto = false;
                }
            },
            "semi_auto" => d.semi_auto = v.flag(name)?,
            // 機械半径: 数なら固定、"auto" なら自動（読む値は [`System::mech_radius`]）
            "mech" => match v {
                SurfValue::Text(t) if t.trim().eq_ignore_ascii_case("auto") => d.mech_semi = None,
                _ => d.mech_semi = Some(v.num(name)?),
            },
            "mech_auto" => {
                if v.flag(name)? {
                    d.mech_semi = None
                }
            }
            "chip" => d.chip_zone = v.num(name)?,
            "ignore" => {
                if j == 0 || end {
                    invalid!("the object and image surfaces can't be ignored");
                }
                d.ignore = v.flag(name)?
            }
            "aperture" => match v {
                SurfValue::Aperture(a) => d.ap = *a,
                _ => invalid!("surface value aperture"),
            },
            "cb" => {
                if d.typ() != SurfType::CoordBrk {
                    invalid!("surface {j} is not a coordinate break (cb)");
                }
                let v = v.nums(name, Some(5))?;
                if let Some((cb, _)) = d.cb_mut() {
                    cb.copy_from_slice(&v);
                }
            }
            "cb_order" => {
                let o = v.num(name)?;
                if o != 0.0 && o != 1.0 {
                    invalid!("cb_order must be 0 or 1 ({o})");
                }
                match d.cb_mut() {
                    Some((_, order)) => *order = o as u8,
                    None if o == 0.0 => {}
                    None => invalid!("surface {j} is not a coordinate break (cb_order)"),
                }
            }
            // 座標の戻り [戻し方 0〜3, 戻り先の面]（0 は戻さない）
            "cb_return" => {
                use crate::coord_return::{CoordReturn, ReturnMode};
                let v = v.nums(name, Some(2))?;
                let Some(mode) = (v[0].fract() == 0.0)
                    .then(|| ReturnMode::from_os_code(v[0] as i64))
                    .flatten()
                else {
                    invalid!("cb_return mode {} (0 to 3)", v[0]);
                };
                if mode == ReturnMode::Off {
                    d.coord_return = None;
                } else {
                    if d.typ() != SurfType::CoordBrk {
                        invalid!("surface {j} is not a coordinate break (cb_return)");
                    }
                    if v[1].fract() != 0.0 || !(0.0..j as f64).contains(&v[1]) {
                        invalid!("cb_return surface {} (0 to {})", v[1], j.saturating_sub(1));
                    }
                    d.coord_return = Some(CoordReturn {
                        mode,
                        surf: v[1] as usize,
                    });
                }
            }
            "focal" => {
                let f = v.num(name)?;
                match d.paraxial_mut() {
                    Some((focal, _)) => *focal = f,
                    None if f == 0.0 => {}
                    None => invalid!("surface {j} is not a paraxial lens (focal)"),
                }
            }
            "jones" => {
                let v = v.nums(name, Some(8))?;
                match d.jones_mut() {
                    Some(m) => m.copy_from_slice(&v),
                    None if v == crate::surface::JONES_IDENTITY => {}
                    None => invalid!("surface {j} is not a Jones surface (jones)"),
                }
                d.retarder = None;
            }
            "dn" | "disp" => {
                if d.is_mirror() || d.typ() == SurfType::CoordBrk {
                    invalid!("surface {j} is a mirror or a coordinate break ({name})");
                }
                let x = v.num(name)?;
                if name == "dn" {
                    d.dn = x
                } else {
                    d.disp = x
                }
            }
            // モデルガラス（nd・vd・ΔPgF で書いた材料）の値。材料も一緒に変えるときは、変えた後の材料に
            "nd" | "vd" | "dpgf" => {
                if !d.mat.set_model(name, v.num(name)?) {
                    let m = d.mat.name();
                    invalid!("surface {j}: {name} needs a model glass (nd, vd), not {m:?}");
                }
            }
            _ => unreachable!(),
        }
    }
    if let (true, Some(Some(z))) = (zern, d.zern_mut()) {
        if !(z.norm.is_finite() && z.norm > 0.0) {
            invalid!(
                "surface {j}: the normalization radius of the Zernike terms (zern_norm) must be over 0 ({})",
                z.norm
            );
        }
        Arc::make_mut(z).rebuild();
    }
    Ok(())
}

/// 面 j の面の誤差の値 name（効くか・大きさ・倍率・角度・そのまま足す項の係数）を変える
fn set_figure(d: &mut Surface, j: usize, name: &str, v: &SurfValue) -> Result<()> {
    let Some(e) = &mut d.figure_error else {
        invalid!("surface {j} has no figure error ({name})");
    };
    let e = Arc::make_mut(e);
    let num = || {
        let x = v.num(name)?;
        if !x.is_finite() {
            invalid!("surface {j} {name} = {x}");
        }
        Ok(x)
    };
    let done = match name {
        "err_on" => {
            e.set_on(v.flag(name)?);
            Ok(())
        }
        "err_size" => e.set_size(num()?),
        "err_scale" => e.set_scale(num()?),
        "err_added" => {
            let mut a = v.nums(name, None)?;
            // 短い並びの後ろの項は 0
            a.resize(a.len().max(e.added().map_or(0, |z| z.coef.len())), 0.0);
            let mut each = a.iter().enumerate();
            each.try_for_each(|(i, &x)| e.set_added_term(i + 1, x))
        }
        _ => {
            e.set_angle(num()?);
            Ok(())
        }
    };
    done.map_err(|why| crate::Error::Invalid(format!("surface {j}: {why}")))
}

/// 面 j の Zernike の項の値 name（`zern_` の名前）を変える。項の無い Zernike・Grid Sag の面には項を作る（まとめた多項式は
/// 呼ぶ側で作り直す）
fn set_zern(d: &mut Surface, j: usize, name: &str, v: &SurfValue) -> Result<()> {
    let fringe = d.typ() == SurfType::ZernikeFringe;
    let Some(slot) = d.zern_mut() else {
        // 項の無い係数は持たない値と同じ
        if name == "zern_coef" && v.nums(name, None)?.iter().all(|x| *x == 0.0) {
            return Ok(());
        }
        invalid!("surface {j} is not a Zernike surface ({name})");
    };
    let z = slot.get_or_insert_with(|| Arc::new(ZernSag::new(fringe, 0.0, Vec::new(), true)));
    let z = Arc::make_mut(z);
    match name {
        "zern_coef" => {
            let a = v.nums(name, None)?;
            let max = ZernSag::max_terms(z.fringe);
            if a.len() > max {
                invalid!("surface {j}: {} Zernike terms (at most {max})", a.len());
            }
            z.coef = a;
        }
        "zern_extrapolate" => z.extrapolate = v.flag(name)?,
        _ => {
            let x = v.num(name)?;
            if !x.is_finite() {
                invalid!("surface {j} {name} = {x}");
            }
            match name {
                "zern_norm" => z.norm = x,
                "zern_dx" => z.dx = x,
                _ => z.dy = x,
            }
        }
    }
    Ok(())
}

/// 面 j（バイコーニック + XY 多項式）の x の向きの断面の値 name（曲率 bic_cx・円錐係数 bic_kx・y と別に持つか bic_free）を変える。
/// 断面の無い面に曲率・円錐係数を書くと、もう一方は y の向きの値から始める
fn set_x_section(d: &mut Surface, j: usize, name: &str, v: &SurfValue) -> Result<()> {
    let y = XSection { c: d.c, k: d.k };
    let Some(slot) = d.x_section_mut() else {
        invalid!("surface {j} is not a biconic surface ({name})");
    };
    if name == "bic_free" {
        *slot = v.flag(name)?.then(|| slot.unwrap_or(y));
        return Ok(());
    }
    let x = v.num(name)?;
    if !x.is_finite() {
        invalid!("surface {j} {name} = {x}");
    }
    let s = slot.get_or_insert(y);
    match name {
        "bic_cx" => s.c = x,
        _ => s.k = x,
    }
    Ok(())
}

/// 面 j の XY 多項式の値 name（正規化半径 xy_norm・係数の並び xy_coef）を変える。項の無い面には項を作る（正規化半径を
/// 書かなければ半直径）
fn set_xy(d: &mut Surface, j: usize, name: &str, v: &SurfValue) -> Result<()> {
    let semi = if d.semi > 0.0 { d.semi } else { 1.0 };
    let Some(slot) = d.xy_mut() else {
        if name == "xy_coef" && v.nums(name, None)?.iter().all(|x| *x == 0.0) {
            return Ok(());
        }
        invalid!("surface {j} has no XY polynomial ({name})");
    };
    let (norm, coef) = match slot.as_deref() {
        Some(p) => (p.norm(), p.coef().to_vec()),
        None => (semi, Vec::new()),
    };
    let p = match name {
        "xy_norm" => XyPoly::new(v.num(name)?, coef),
        _ => XyPoly::new(norm, v.nums(name, None)?),
    };
    match p {
        Ok(p) => *slot = Some(Arc::new(p)),
        Err(e) => invalid!("surface {j}: {e}"),
    }
    Ok(())
}

/// 面 j の回折の値 name を変える。値はその種類の面だけが持つ（名前の頭が種類）
fn set_phase(d: &mut Surface, j: usize, name: &str, v: &SurfValue) -> Result<()> {
    if let "binary1_norm" | "binary1_coef" = name {
        let Some(Some(b)) = d.bin1_mut() else {
            invalid!("surface {j} is not a Binary 1 surface ({name})");
        };
        let p = match name {
            "binary1_norm" => XyPoly::new(v.num(name)?, b.poly.coef().to_vec()),
            _ => XyPoly::new(b.poly.norm(), v.nums(name, None)?),
        };
        match p {
            Ok(p) => Arc::make_mut(b).poly = p,
            Err(e) => invalid!("surface {j}: {e}"),
        }
        return Ok(());
    }
    let (kind, typ, what) = match name {
        "grating_lines" => (Kind::Lines, SurfType::Grating, "a diffraction grating"),
        "grating_order" => (Kind::Order, SurfType::Grating, "a diffraction grating"),
        "binary1_order" => (Kind::Order, SurfType::Binary1, "a Binary 1 surface"),
        _ => (Kind::Order, SurfType::Binary2, "a Binary 2 surface"),
    };
    let x = v.num(name)?;
    if !x.is_finite() {
        invalid!("surface {j} {name} = {x}");
    }
    if d.typ() != typ || !d.set_phase_param(kind, x) {
        invalid!("surface {j} is not {what} ({name})");
    }
    Ok(())
}

/// 物体面・像面（系の外で持つ面。image は像面、j は誤りの文に書く面の番号）に面の値を当てる。名前は
/// [`SURF_FIELDS`]（厚さ・材料は呼ぶ側で: 物体面の厚さは物体距離、像面は後の媒質を持たない）。種類は座標ブレークにできない
pub fn set_end_surface_fields(
    d: &mut Surface,
    j: usize,
    image: bool,
    fields: &[(String, SurfValue)],
) -> Result<()> {
    let mut typ = None;
    let mut mat = None;
    for (name, v) in fields {
        match name.as_str() {
            n if !SURF_FIELDS.contains(&n) => {
                invalid!("surface value name {n} ({})", SURF_FIELDS.join(" "))
            }
            "t" => invalid!("the thickness of the object or image surface is not a surface value"),
            "type" => {
                let t = surf_type_parse(&v.text("type")?)?;
                if t == SurfType::CoordBrk {
                    invalid!("the object and image surfaces can't be coordinate breaks");
                }
                typ = Some(t);
            }
            "material" => {
                if image {
                    invalid!("the image surface has no medium after it");
                }
                let txt = v.text("material")?;
                let m = Material::parse(&txt);
                if m.is_mirror() {
                    invalid!("the object surface can't be a mirror");
                }
                mat = Some((m, txt));
            }
            _ => {}
        }
    }
    apply_fields(d, j, image || j != 0, typ, mat, fields)
}

/// 面 d（系の面 j）を種類 typ に変えても、Zernike の項が残るか
fn check_terms(d: &Surface, j: usize, typ: SurfType) -> Result<()> {
    if let Some(i) = d.lost_term(typ) {
        invalid!(
            "no Fringe term matches Zernike term {i} of surface {j} (set its coefficient to 0 first)"
        );
    }
    Ok(())
}

/// 面の種類を変える（[`System::set_surface_type`] の中身）
fn set_type(d: &mut Surface, typ: SurfType) {
    let old = d.typ();
    // 種類ごとの値は新しい種類の既定に（持ち越せる Zernike の項・屈折率分布は持ち越す）
    d.set_type(typ);
    if typ == SurfType::CoordBrk {
        d.c = 0.0;
        d.k = 0.0;
        d.mat = Material::Air;
        d.before = None;
        d.after = After::None;
        d.dn = 0.0;
        d.disp = 0.0;
        d.dnd = 0.0;
        d.dvd = 0.0;
    } else if old == SurfType::CoordBrk && d.mat == Material::Inherit {
        d.mat = Material::Air;
    }
    if typ == SurfType::Jones {
        d.c = 0.0;
        d.k = 0.0;
    }
    // Binary 1 の位相は、項の無い 1 次から（正規化半径は半直径）
    let norm = if d.semi > 0.0 { d.semi } else { 1.0 };
    if let Some(b @ None) = d.bin1_mut() {
        *b = XyPoly::new(norm, Vec::new())
            .ok()
            .map(|poly| Arc::new(crate::diffract::Binary1 { order: 1.0, poly }));
    }
}

/// 面 j の材料を変える（[`System::set_material`] の中身）。mat は誤りの文に書く元の綴り
fn set_material(d: &mut Surface, j: usize, m: Material, mat: &str) -> Result<()> {
    if d.typ() == SurfType::CoordBrk && !no_material(&m) {
        invalid!("surface {j}: material {mat} on a coordinate break");
    }
    let mirror = m.is_mirror();
    // ガラスの nd・vd のずれはガラスとモデルガラスだけ
    let glassy = matches!(m, Material::Glass(_) | Material::Model { .. });
    d.mat = m;
    if mirror {
        d.dn = 0.0;
        d.disp = 0.0;
    }
    if !glassy {
        d.dnd = 0.0;
        d.dvd = 0.0;
    }
    Ok(())
}
