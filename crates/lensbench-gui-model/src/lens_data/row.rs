//! 表の 1 行（1 つの面の値）と、serve の `surface` の答えからの読み

use lensbench_core::text::fmt_num;
use lensbench_docedit::elem::MODEL_NUMS;
use lensbench_gui_base::i18n::trf;
use lensbench_project::surface_view::{PickupView, SolveView, SurfacesView};
use serde_json::{json, Value};

use super::{is_biconic, is_zernike, mat_nums, solve_name, with_mat_num, Col, MatKind};

/// 玉・群（serve の surface の units）
pub use lensbench_project::surface_view::UnitView as Unit;

/// 面の Zernike の項
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Zern {
    /// 係数 [mm]
    pub coef: Vec<f64>,
    /// 正規化半径
    pub norm: f64,
    /// 正規化半径の外にも項を使うか
    pub extrapolate: bool,
    /// 項の中心の偏心
    pub dx: f64,
    pub dy: f64,
}

/// 種類を Zernike に替えた面の、初めの項の数（係数は全部 0）
const NEW_TERMS: usize = 16;

impl Zern {
    /// 値の名前と値（面の値の `zern_` の名前）
    pub fn fields(&self) -> [(&'static str, Value); 5] {
        [
            ("zern_coef", json!(self.coef)),
            ("zern_norm", json!(self.norm)),
            ("zern_extrapolate", json!(self.extrapolate)),
            ("zern_dx", json!(self.dx)),
            ("zern_dy", json!(self.dy)),
        ]
    }
}

/// バイコーニック + XY 多項式の面の、x の向きの断面と項
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Biconic {
    /// x の向きの曲率と円錐係数（None は y の向きと同じ）
    pub x: Option<[f64; 2]>,
    /// 正規化半径（項の無い面は None）
    pub norm: Option<f64>,
    /// 項の係数 [mm]（末尾の 0 は無い。項の順は [`lensbench_core::biconic::term_powers`]）
    pub coef: Vec<f64>,
}

impl Biconic {
    /// 値の名前と値（面の値の `bic_`・`xy_` の名前。持っている値だけ）
    pub fn fields(&self) -> Vec<(&'static str, Value)> {
        let mut v = vec![("bic_free", json!(self.x.is_some()))];
        if let Some([c, k]) = self.x {
            v.extend([("bic_cx", json!(c)), ("bic_kx", json!(k))]);
        }
        if let Some(n) = self.norm {
            v.extend([("xy_norm", json!(n)), ("xy_coef", json!(self.coef))]);
        }
        v
    }

    /// 面 r の x の向きの曲率と円錐係数
    pub fn x_section(&self, r: &Row) -> [f64; 2] {
        self.x.unwrap_or([y_curv(r), r.k])
    }

    /// 面 r の項の正規化半径（無ければクリア半径）
    pub fn norm(&self, r: &Row) -> f64 {
        self.norm.unwrap_or(clear_radius(r))
    }
}

/// 回折の面（回折格子・Binary 1・Binary 2）の値。種類に無い値は 0 のまま
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Phase {
    /// 溝の密度 [本/mm]（回折格子）
    pub lines: f64,
    /// 次数
    pub order: f64,
    /// 位相の正規化半径と係数 [rad]（Binary 1。項の順は [`lensbench_core::biconic::term_powers`]）
    pub norm: f64,
    pub coef: Vec<f64>,
}

impl Phase {
    /// 面の値の名前 key の数
    pub fn num(&self, key: &str) -> f64 {
        match key {
            "grating_lines" => self.lines,
            "binary1_norm" => self.norm,
            _ => self.order,
        }
    }

    /// 種類を typ に替えた面の、値の名前と値
    pub fn fields(&self, typ: &str) -> Vec<(&'static str, Value)> {
        match typ {
            "DGRATING" => vec![
                ("grating_lines", json!(self.lines)),
                ("grating_order", json!(self.order)),
            ],
            "BINARY_1" => vec![
                ("binary1_order", json!(self.order)),
                ("binary1_norm", json!(self.norm)),
                ("binary1_coef", json!(self.coef)),
            ],
            _ => Vec::new(),
        }
    }
}

/// 面の誤差の数（大きさ `size` と倍率 `scale` は一方だけ）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FigureNums {
    pub on: bool,
    /// 大きさ（単位は誤差の `size` のもの）
    pub size: Option<f64>,
    pub scale: Option<f64>,
    /// 頂点のまわりの角度 [deg]
    pub angle: f64,
}

fn y_curv(r: &Row) -> f64 {
    match r.r.is_finite() && r.r != 0.0 {
        true => 1.0 / r.r,
        false => 0.0,
    }
}

/// 種類を替えた面の、初めの正規化半径
fn clear_radius(r: &Row) -> f64 {
    match r.semi.is_finite() && r.semi > 0.0 {
        true => r.semi,
        false => 1.0,
    }
}

/// 表の 1 行（1 つの面）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub typ: String,
    pub comment: String,
    /// ブロックの面の名前（`L1:0`・`L1:0:back`・`L1:cb0` など）
    pub name: Option<String>,
    /// 曲率半径（平面は inf）
    pub r: f64,
    pub t: f64,
    /// 厚さのうち、傾けた範囲の後ろで元の光軸に戻る分（変数 `7.t` の値は、これを除いた [`Row::gap`]）
    pub t_return: f64,
    pub material: String,
    pub coating: String,
    pub semi: f64,
    /// 半径を光線から求める（自動）
    pub semi_auto: bool,
    /// 玉の半径（機械半径、自動なら求めた値）・自動か・チップゾーン
    pub mech: f64,
    pub mech_auto: bool,
    pub chip: f64,
    pub k: f64,
    pub stop: bool,
    /// 光線が通らない面（無視）
    pub ignore: bool,
    /// 開口（無ければ null。プロジェクトの面の aperture と同じ形）
    pub aperture: Value,
    /// 非球面の係数 r², r⁴, …（面タイプのパラメータ）
    pub asph: Vec<f64>,
    /// Zernike の項（項のある面だけ）
    pub zern: Option<Zern>,
    /// x の向きの断面と XY 多項式（バイコーニックの面だけ）
    pub bic: Option<Biconic>,
    /// 回折の値（回折格子・Binary 1・Binary 2 の面だけ）
    pub phase: Option<Phase>,
    /// 面の誤差（誤差のある面だけ）
    pub err: Option<FigureNums>,
    /// x の曲率（Toroidal）
    pub cx: f64,
    /// 座標ブレークの偏心 x y・傾き x y z と順序
    pub cb: Vec<f64>,
    pub cb_order: f64,
    /// 焦点距離（Paraxial）
    pub focal: f64,
    /// Jones 行列（実・虚 ×4）
    pub jones: Vec<f64>,
    /// 媒質の屈折率のずれ dn・分散の相対変化 disp（ガラスの追加設定）
    pub dn: f64,
    pub disp: f64,
    /// ソルブ（量 c・t、説明）
    pub solves: Vec<(String, String)>,
    /// ピックアップ（量 c r t k pN semi …、説明）
    pub pickups: Vec<(String, String)>,
    /// ソルブ・ピックアップの、表計算と行き来する字（量、字。[`lensbench_gui_base::links::read`]）
    pub links: Vec<(String, String)>,
    /// 動きの位置が決めている値（値の名前 → 位置での値）。ほかの項目は文書の値のまま
    pub moved: serde_json::Map<String, Value>,
}

impl Row {
    /// 列 col の値を、動きの位置が決めているか
    pub fn is_moved(&self, col: Col) -> bool {
        !self.moved.is_empty()
            && (super::override_fields(col, &self.typ).iter()).any(|k| self.moved.contains_key(*k))
    }

    /// 画面に出す行: 動きの位置が決めている値を、位置での値にしたもの
    pub fn shown(&self) -> std::borrow::Cow<'_, Row> {
        if self.moved.is_empty() {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut r = self.clone();
        for (k, v) in &self.moved {
            r.set(k, v);
        }
        std::borrow::Cow::Owned(r)
    }

    /// 列 col の値を決めているソルブ・ピックアップの字（無ければ空）
    pub fn link(&self, col: Col) -> &str {
        let what = col.pick_what(&self.typ);
        let mut it = self.links.iter().filter(|x| Some(&x.0) == what.as_ref());
        it.next().map_or("", |x| &x.1)
    }

    /// 面の種類を typ に替える。Zernike の面にするときは項も: 項のある面なら同じ形（Standard と Fringe で係数の順と
    /// 大きさが違う）、無い面なら係数 0・正規化半径はクリア半径で、正規化半径の外にも項を使う（縁に段を作らない）。
    /// もう一方の順に無い項があれば誤りで、行は変えない。バイコーニックの面にするときは、x の向きが y と同じで項の無い、
    /// 今の面と同じ形から。回折格子・Binary 1 の面は、溝・位相の項の無い 1 次から
    pub fn set_type(&mut self, typ: &str) -> Result<(), String> {
        use lensbench_core::freeform::ZernSag;
        let fringe = typ == "FZERNSAG";
        match (is_zernike(typ), &mut self.zern) {
            (false, z) => *z = None,
            (true, Some(_)) if self.typ == typ => {}
            (true, Some(z)) if is_zernike(&self.typ) => {
                let old = ZernSag::new(!fringe, z.norm, z.coef.clone(), z.extrapolate);
                let new = old.with_order(fringe).map_err(|i| {
                    trf(
                        "{} has no term that matches Z{} of this surface. Set it to 0 first",
                        &[&typ, &i],
                    )
                })?;
                z.coef = new.coef;
                z.coef.resize(z.coef.len().max(NEW_TERMS), 0.0);
            }
            (true, _) => {
                self.zern = Some(Zern {
                    coef: vec![0.0; NEW_TERMS],
                    norm: clear_radius(self),
                    extrapolate: true,
                    ..Zern::default()
                });
            }
        }
        if self.typ != typ {
            self.bic = match is_biconic(typ) {
                true => {
                    let norm = clear_radius(self);
                    // 偶数次非球面の係数は、同じ形の項に直す
                    let a = match self.typ == "EVENASPH" {
                        true => &self.asph[..],
                        false => &[],
                    };
                    let xy = lensbench_core::biconic::XyPoly::from_even_asph(norm, a)?;
                    Some(Biconic {
                        norm: Some(norm),
                        coef: xy.coef().to_vec(),
                        ..Biconic::default()
                    })
                }
                false => None,
            };
            // 回折の面は、1 次で、溝・位相の項の無い所から
            self.phase = matches!(typ, "DGRATING" | "BINARY_1").then(|| Phase {
                order: 1.0,
                norm: clear_radius(self),
                ..Phase::default()
            });
        }
        // x の曲率（トロイダル面）は、ほかの種類に持ち越さない
        if self.typ == "TOROIDAL" && typ != "TOROIDAL" {
            self.cx = 0.0;
        }
        self.typ = typ.into();
        Ok(())
    }

    pub fn is_cb(&self) -> bool {
        self.typ == "COORDBRK"
    }

    /// 値 v を、名前 key の値（面の上書きの名前）に置く。自動（求めるまで値の分からないもの）と知らない名前はそのまま
    pub fn set(&mut self, key: &str, v: &Value) {
        let num = match v {
            Value::Object(o) => match o.get("$f").and_then(Value::as_str) {
                Some("inf") => Some(f64::INFINITY),
                Some("-inf") => Some(f64::NEG_INFINITY),
                _ => None,
            },
            v => v.as_f64(),
        };
        let nums = |to: &mut Vec<f64>| {
            if let Some(a) = v.as_array() {
                *to = a.iter().filter_map(Value::as_f64).collect();
            }
        };
        match (key, num, v.as_str()) {
            // 替えられない種類は、書くときに断る（[`super::route`]）
            ("type", _, Some(s)) => _ = self.set_type(s),
            ("comment", _, Some(s)) => self.comment = s.into(),
            ("material", _, Some(s)) => self.material = s.into(),
            (f, Some(x), _) if MODEL_NUMS.contains(&f) => {
                if let Some(i) = MODEL_NUMS.iter().position(|n| *n == f) {
                    self.material = with_mat_num(&self.material, i, x);
                }
            }
            ("coating", _, Some(s)) => self.coating = s.into(),
            ("r", Some(x), _) => self.r = if x == 0.0 { f64::INFINITY } else { x },
            ("t", Some(x), _) => self.t = x,
            ("k", Some(x), _) => self.k = x,
            ("chip", Some(x), _) => self.chip = x,
            ("semi", Some(x), _) => (self.semi, self.semi_auto) = (x, false),
            ("mech", Some(x), _) => (self.mech, self.mech_auto) = (x, false),
            ("cx", Some(x), _) => self.cx = x,
            ("focal", Some(x), _) => self.focal = x,
            ("cb_order", Some(x), _) => self.cb_order = x,
            ("asph", ..) => nums(&mut self.asph),
            (k, x, _) if k.starts_with("zern_") => {
                let Some(z) = self.zern.as_mut() else { return };
                match (k, x) {
                    ("zern_coef", _) => nums(&mut z.coef),
                    ("zern_norm", Some(x)) => z.norm = x,
                    ("zern_dx", Some(x)) => z.dx = x,
                    ("zern_dy", Some(x)) => z.dy = x,
                    ("zern_extrapolate", _) => z.extrapolate = v == true,
                    _ => {}
                }
            }
            (k, x, _) if k.starts_with("bic_") || k.starts_with("xy_") => {
                let y = [y_curv(self), self.k];
                let norm = clear_radius(self);
                let Some(b) = self.bic.as_mut() else { return };
                match (k, x) {
                    ("bic_free", _) if v == false => b.x = None,
                    ("bic_free", _) => _ = b.x.get_or_insert(y),
                    ("bic_cx", Some(x)) => b.x.get_or_insert(y)[0] = x,
                    ("bic_kx", Some(x)) => b.x.get_or_insert(y)[1] = x,
                    ("xy_norm", Some(x)) => b.norm = Some(x),
                    ("xy_coef", _) => {
                        nums(&mut b.coef);
                        b.norm.get_or_insert(norm);
                    }
                    _ => {}
                }
            }
            (k, x, _) if k.starts_with("grating_") || k.starts_with("binary") => {
                let Some(p) = self.phase.as_mut() else { return };
                match (k, x) {
                    ("binary1_coef", _) => nums(&mut p.coef),
                    ("binary1_norm", Some(x)) => p.norm = x,
                    ("grating_lines", Some(x)) => p.lines = x,
                    (_, Some(x)) => p.order = x,
                    _ => {}
                }
            }
            (k, x, _) if k.starts_with("err_") => {
                let Some(e) = self.err.as_mut() else { return };
                match (k, x) {
                    ("err_on", _) => e.on = v == true,
                    ("err_size", Some(_)) => e.size = x,
                    ("err_scale", Some(_)) => e.scale = x,
                    ("err_angle", Some(x)) => e.angle = x,
                    _ => {}
                }
            }
            ("cb", ..) => nums(&mut self.cb),
            ("jones", ..) => nums(&mut self.jones),
            _ => {}
        }
    }
}

/// ソルブ（serve の solves の 1 つ）の量と説明
fn solve_text(q: &SolveView) -> (String, String) {
    if let Some(m) = &q.macro_name {
        return (q.what.clone(), trf("macro {}", &[m]));
    }
    let mut t = format!("{} {}", solve_name(&q.kind), fmt_num(q.value));
    if let Some(o) = q.other {
        t += &trf("(surface {})", &[&o]);
    }
    (q.what.clone(), t)
}

impl Row {
    /// 後ろの間隔（変数・パラメータ `7.t` の値）
    pub fn gap(&self) -> f64 {
        self.t - self.t_return
    }
}

/// ピックアップ（serve の pickups の 1 つ）の量と説明
fn pickup_text(p: &PickupView) -> (String, String) {
    let t = format!(
        "{} × {} {} + {}",
        fmt_num(p.scale),
        trf("Surface {}", &[&p.src]),
        p.from.as_deref().unwrap_or(&p.what),
        fmt_num(p.offset),
    );
    (p.what.clone(), t)
}

/// 面の表の型（[`SurfacesView`]）を、表の行と玉・群に
pub fn parse_view(r: SurfacesView) -> (Vec<Row>, Vec<Unit>) {
    let rows = r
        .surfaces
        .into_iter()
        .map(|f| Row {
            links: if f.solves.is_empty() && f.pickups.is_empty() {
                Vec::new()
            } else {
                lensbench_gui_base::links::read(
                    &json!({ "solves": f.solves, "pickups": f.pickups }),
                )
            },
            solves: f.solves.iter().map(solve_text).collect(),
            pickups: f.pickups.iter().map(pickup_text).collect(),
            typ: f.typ,
            comment: f.comment,
            name: f.name,
            r: f.r,
            t: f.t,
            t_return: f.t_return,
            material: f.material,
            coating: f.coating,
            semi: f.semi,
            semi_auto: f.semi_auto,
            mech: f.mech,
            mech_auto: f.mech_auto,
            chip: f.chip,
            k: f.k,
            stop: f.stop,
            ignore: f.ignore,
            aperture: f.aperture,
            asph: f.asph,
            zern: f.zern_coef.map(|coef| Zern {
                coef,
                norm: f.zern_norm.unwrap_or_default(),
                extrapolate: f.zern_extrapolate.unwrap_or_default(),
                dx: f.zern_dx.unwrap_or_default(),
                dy: f.zern_dy.unwrap_or_default(),
            }),
            bic: f.bic_free.map(|own| Biconic {
                x: own.then(|| [f.bic_cx.unwrap_or_default(), f.bic_kx.unwrap_or_default()]),
                norm: f.xy_norm,
                coef: f.xy_coef.unwrap_or_default(),
            }),
            phase: (f.grating_order.or(f.binary1_order).or(f.binary2_order)).map(|order| Phase {
                lines: f.grating_lines.unwrap_or_default(),
                order,
                norm: f.binary1_norm.unwrap_or_default(),
                coef: f.binary1_coef.unwrap_or_default(),
            }),
            err: f.err_on.map(|on| FigureNums {
                on,
                size: f.err_size,
                scale: f.err_scale,
                angle: f.err_angle.unwrap_or_default(),
            }),
            cx: f.cx,
            cb: f.cb,
            cb_order: f.cb_order,
            focal: f.focal,
            jones: f.jones,
            dn: f.dn,
            disp: f.disp,
            moved: f.moved,
        })
        .collect();
    (rows, r.units)
}

/// 面の表の行 r の面の値 field（面の上書きの JSON の形。平面の曲率半径は inf）。マルチコンフィグの表の面の行の基本の値
pub fn face_value(r: &Row, field: &str) -> Option<Value> {
    Some(match field {
        "r" if r.r == 0.0 || !r.r.is_finite() => json!({ "$f": "inf" }),
        "r" => json!(r.r),
        "t" if r.t.is_finite() => json!(r.t),
        "t" => json!({ "$f": if r.t > 0.0 { "inf" } else { "-inf" } }),
        "k" => json!(r.k),
        "semi" => json!(r.semi),
        "ignore" => json!(r.ignore),
        "material" => json!(r.material),
        f if MODEL_NUMS.contains(&f) && MatKind::of(&r.material) == MatKind::Model => {
            let i = MODEL_NUMS.iter().position(|n| *n == f)?;
            json!(mat_nums(&r.material)?[i])
        }
        "coating" => json!(r.coating),
        "comment" => json!(r.comment),
        "asph" => json!(r.asph),
        // 今の種類が Zernike でない面にも、状態の表の行は残る
        "zern_coef" => json!(r.zern.as_ref().map_or(&[][..], |z| &z.coef)),
        "zern_norm" => json!(r.zern.as_ref()?.norm),
        "bic_cx" => json!(r.bic.as_ref()?.x_section(r)[0]),
        "bic_kx" => json!(r.bic.as_ref()?.x_section(r)[1]),
        "xy_coef" => json!(r.bic.as_ref().map_or(&[][..], |b| &b.coef)),
        "xy_norm" => json!(r.bic.as_ref()?.norm(r)),
        "binary1_coef" => json!(r.phase.as_ref().map_or(&[][..], |p| &p.coef)),
        f if f.starts_with("grating_") || f.starts_with("binary") => {
            json!(r.phase.as_ref()?.num(f))
        }
        "err_on" => json!(r.err.as_ref()?.on),
        "err_size" => json!(r.err.as_ref()?.size?),
        "err_scale" => json!(r.err.as_ref()?.scale?),
        "err_angle" => json!(r.err.as_ref()?.angle),
        "cb" => json!(r.cb),
        "aperture" => r.aperture.clone(),
        _ => return None,
    })
}
