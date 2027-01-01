//! 表の列: 見出し・見せる字・書き換える字と、打った字から値への読み

use lensbench_core::text::fmt_num;
use lensbench_docedit::elem::MODEL_NUMS;
use lensbench_docedit::names::xy_name;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::num::{accept, Step, MAX_LEN};
use lensbench_gui_base::text::edit_num;
use serde_json::{json, Value};

use super::types::{phase_field, xy_term, zern_term, XY_NORM, ZERN_NORM};
use super::{is_biconic, is_zernike, mat_short, par_label, par_value, type_matches, MatKind, Row};

/// 表の列（変えられる値）。Par は面タイプのパラメータ（8 までは OpticStudio の Par 1〜8 と同じ番号。その先は Zernike の面の値、
/// [`super::par_label`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Col {
    Type,
    Comment,
    R,
    T,
    Material,
    Coating,
    Semi,
    /// チップゾーン・機械半径（OpticStudio と同じく半直径と円錐係数の間）
    Chip,
    Mech,
    Conic,
    Par(u8),
}

/// パラメータの列の数の上限（Zernike の面の 37 項、XY 多項式の 8 次まで）
pub const MAX_PAR: u8 = 48;

/// 面タイプ typ のパラメータの列 i が、ソルブ・ピックアップの量 pN になるか
fn is_parm(typ: &str, i: u8) -> bool {
    i <= match typ {
        t if is_biconic(t) => 2,
        "DGRATING" => 2,
        _ => 8,
    }
}

impl Col {
    /// 表の列（パラメータは npar 列）
    pub fn all(npar: u8) -> Vec<Col> {
        let mut v = vec![
            Col::Type,
            Col::Comment,
            Col::R,
            Col::T,
            Col::Material,
            Col::Coating,
            Col::Semi,
            Col::Chip,
            Col::Mech,
            Col::Conic,
        ];
        v.extend((1..=npar.min(MAX_PAR)).map(Col::Par));
        v
    }

    /// 面の値の名前（serve の edit の set_surface。パラメータは面タイプで変わるので [`par_fields`]）
    pub fn field(self) -> &'static str {
        match self {
            Col::Type => "type",
            Col::Comment => "comment",
            Col::R => "r",
            Col::T => "t",
            Col::Material => "material",
            Col::Coating => "coating",
            Col::Semi => "semi",
            Col::Chip => "chip",
            Col::Mech => "mech",
            Col::Conic => "k",
            Col::Par(_) => "par",
        }
    }

    /// 隠せる列か（曲率半径と厚みはいつも出す）
    pub fn can_hide(self) -> bool {
        !matches!(self, Col::R | Col::T)
    }

    /// 幅を覚える名前（パラメータは番号ごと）
    pub fn key(self) -> String {
        match self {
            Col::Par(i) => format!("par{i}"),
            c => c.field().into(),
        }
    }

    /// 見出し（パラメータは今の面のタイプの名前、無ければ番号）
    pub fn header(self, typ: Option<&str>) -> String {
        match self {
            Col::Type => tr("Type").into(),
            Col::Comment => tr("Comment").into(),
            Col::R => tr("Radius").into(),
            Col::T => tr("Thickness").into(),
            Col::Material => tr("Material").into(),
            Col::Coating => tr("Coating").into(),
            Col::Semi => tr("Semi-diameter").into(),
            Col::Chip => tr("Chip zone").into(),
            Col::Mech => tr("Mechanical semi-diameter").into(),
            Col::Conic => tr("Conic").into(),
            Col::Par(i) => typ
                .and_then(|t| par_label(t, i))
                .map(|l| l.into_owned())
                .unwrap_or_else(|| trf("Par {}", &[&i])),
        }
    }

    /// 面タイプ typ の面のピックアップの量の名前（serve の add_pickup の what）。種類・コメントは None。曲率半径は c（半径 r は元の量に
    /// だけ使える）。ガラスは dn（材料と一緒に追従し、
    /// disp も組で足す）、膜は coating（名前を写す）
    pub fn pick_what(self, typ: &str) -> Option<String> {
        Some(match self {
            Col::R => "c".into(),
            Col::T => "t".into(),
            Col::Semi => "semi".into(),
            Col::Mech => "mech".into(),
            Col::Conic => "k".into(),
            Col::Par(i) if is_parm(typ, i) => format!("p{i}"),
            Col::Par(i) if is_biconic(typ) => xy_name(xy_term(i)?),
            // 次数は .zmx の PARM 0
            Col::Par(i) => match phase_field(typ, i)? {
                (_, Some(n)) => format!("ph{}", xy_name(n)),
                ("binary1_norm", _) => return None,
                _ => "p0".into(),
            },
            Col::Material => "dn".into(),
            Col::Coating => "coating".into(),
            _ => return None,
        })
    }

    /// セルの右端の [...]（ソルブ・ピックアップ・ガラスの追加設定）があるか
    pub fn has_extra(self, typ: &str) -> bool {
        self.solve_what().is_some() || self.pick_what(typ).is_some()
    }

    /// ソルブの量（c・t）
    pub fn solve_what(self) -> Option<&'static str> {
        match self {
            Col::R => Some("c"),
            Col::T => Some("t"),
            _ => None,
        }
    }

    /// マクロのソルブ（円錐係数・半直径・機械半径・面タイプのパラメータ）の量の名前
    pub fn macro_what(self, typ: &str) -> Option<String> {
        Some(match self {
            Col::Conic => "k".into(),
            Col::Semi => "semi".into(),
            Col::Mech => "mech".into(),
            Col::Par(i) if is_parm(typ, i) => format!("p{i}"),
            _ => return None,
        })
    }

    /// 面 r のこの値を決めている物の印と説明: 動きの位置、無ければソルブ・ピックアップ
    pub fn decided(self, r: &Row) -> Option<(char, String)> {
        match r.is_moved(self) {
            true => Some((
                lensbench_docedit::figure::MOVED,
                crate::position::moved_reason(),
            )),
            false => self.solved(r),
        }
    }

    /// 面 r のこの値のソルブ・ピックアップ（説明）
    pub fn solved(self, r: &Row) -> Option<(char, String)> {
        let macros = self.macro_what(&r.typ);
        if let Some(w) = self.solve_what().map(str::to_string).or(macros) {
            if let Some((_, t)) = r.solves.iter().find(|s| s.0 == w) {
                return Some(('S', trf("Solve: {}", &[t])));
            }
        }
        let pw = self.pick_what(&r.typ)?;
        r.pickups
            .iter()
            .find(|p| p.0 == pw)
            .map(|(_, t)| ('P', trf("Pickup: {}", &[t])))
    }

    /// セルに見せる字（数と、直接指定した材料は短い桁に）
    pub fn text(self, r: &Row) -> String {
        let r = &*r.shown();
        let n = |x: f64| {
            if x.is_infinite() {
                if x > 0.0 { "Infinity" } else { "-Infinity" }.to_string()
            } else if x.is_nan() {
                "—".into()
            } else {
                // 小さい値（非球面係数など）は丸めず指数で（丸めると 0 に見える）
                fmt_num(if x.abs() < 1e-3 {
                    x
                } else {
                    (x * 1e6).round() / 1e6
                })
            }
        };
        match self {
            Col::Type => r.typ.clone(),
            Col::Comment => r.comment.clone(),
            Col::R => n(r.r),
            Col::T => n(r.t),
            Col::Material => mat_short(&r.material),
            Col::Coating => r.coating.clone(),
            // 自動は値の後ろに印（入力欄に auto と書くと自動、数を書くと固定）
            Col::Semi if r.semi_auto => format!("{} ({})", n(r.semi), tr("Auto")),
            Col::Semi => n(r.semi),
            Col::Chip => n(r.chip),
            Col::Mech if r.mech_auto => format!("{} ({})", n(r.mech), tr("Auto")),
            Col::Mech => n(r.mech),
            Col::Conic => n(r.k),
            Col::Par(i) => par_value(r, i).map(n).unwrap_or_default(),
        }
    }

    /// 書き換えの最初の文字（丸めない値）
    pub fn edit_text(self, r: &Row) -> String {
        match self {
            Col::R if r.r.is_infinite() => String::new(),
            Col::R => edit_num(typed_radius(r.r)),
            Col::T => edit_num(r.t),
            Col::Semi if r.semi_auto => "auto".into(),
            Col::Semi => edit_num(r.semi),
            Col::Chip => edit_num(r.chip),
            Col::Mech if r.mech_auto => "auto".into(),
            Col::Mech => edit_num(r.mech),
            Col::Conic => edit_num(r.k),
            Col::Material => r.material.clone(),
            Col::Par(i) => match par_value(r, i) {
                Some(x) if x.is_infinite() => String::new(),
                Some(x) => edit_num(x),
                None => String::new(),
            },
            _ => self.text(r),
        }
    }

    /// 入力できるドロップダウンの列（種類・ガラス・膜）
    pub fn has_list(self) -> bool {
        matches!(self, Col::Type | Col::Material | Col::Coating)
    }

    /// 入力の文字を値に（曲率半径の inf・空は平面 = 0）
    pub fn parse(self, s: &str) -> Result<Value, String> {
        let s = s.trim();
        match self {
            Col::Comment | Col::Material | Col::Coating => Ok(json!(s)),
            Col::Type => type_matches(s)
                .first()
                .map(|t| json!(t))
                .ok_or_else(|| trf("No surface type named {}", &[&s])),
            Col::Semi | Col::Mech
                if s.eq_ignore_ascii_case("auto") || s == "Auto" || s == tr("Auto") =>
            {
                Ok(json!("auto"))
            }
            // 物体面の厚さの無限遠（ほかの面では断られる）
            Col::T if s.eq_ignore_ascii_case("inf") || s.eq_ignore_ascii_case("infinity") => {
                Ok(json!({ "$f": "inf" }))
            }
            Col::R | Col::Par(_)
                if s.is_empty()
                    || s.eq_ignore_ascii_case("inf")
                    || s.eq_ignore_ascii_case("infinity") =>
            {
                Ok(json!(0.0))
            }
            _ => {
                let x = s.parse::<f64>().ok().filter(|x| x.is_finite());
                let x = x.ok_or_else(|| trf("{} is not a number", &[&s]))?;
                // 光軸からの大きさは 0 以上
                let (lo, hi) = match self {
                    Col::Semi | Col::Chip | Col::Mech => (0.0, MAX_LEN),
                    _ => (f64::MIN, f64::MAX),
                };
                accept(s, Some(x), false, lo, hi).map(|x| json!(x))
            }
        }
    }

    pub fn numeric(self) -> bool {
        !matches!(
            self,
            Col::Type | Col::Comment | Col::Material | Col::Coating
        )
    }
}

/// 面 j（種類 typ）の列 col の数の刻みの種類（物体面の厚さは物体距離なので、桁の幅が広い）
pub fn step(j: usize, typ: &str, col: Col) -> Step {
    match col {
        Col::T if j != 0 => Step::Gap,
        Col::Par(1..=5) if typ == "COORDBRK" => Step::Offset,
        Col::Par(9 | 10) if is_zernike(typ) => Step::Offset,
        Col::Par(12..) if is_zernike(typ) => Step::Sag,
        Col::Par(i) if is_biconic(typ) && xy_term(i).is_some() => Step::Sag,
        _ => Step::Digits,
    }
}

/// 面の表の列 col の値の、マルチコンフィグの表の面の行の値の名前（面の上書きの名前と、並びの何番目か）。行にできない列は None
pub fn mc_field(r: &Row, col: Col) -> Option<(&'static str, Option<usize>)> {
    Some(match col {
        Col::R => ("r", None),
        Col::T => ("t", None),
        Col::Conic => ("k", None),
        Col::Semi => ("semi", None),
        Col::Material => ("material", None),
        Col::Coating => ("coating", None),
        // 係数の並び（面の値 asph）で持つパラメータ（[`par_value`] の既定の枝と、トロイダルの 2 番目から）。
        // 座標ブレーク（要素の設定で変える）・トロイダルの回転半径・近軸面・Jones 行列は行にしない
        Col::Par(i) if par_label(&r.typ, i).is_some() => match r.typ.as_str() {
            "COORDBRK" | "PARAXIAL" | "JONESMAT" => return None,
            t if phase_field(t, i).is_some() => return phase_field(t, i),
            "TOROIDAL" if i == 1 => return None,
            "SZERNSAG" | "FZERNSAG" if i > 8 => match zern_term(i) {
                None if i != ZERN_NORM => return None,
                None => ("zern_norm", None),
                n => ("zern_coef", n),
            },
            "BICONICXY" => match (i, xy_term(i)) {
                (1, _) => ("bic_cx", None),
                (2, _) => ("bic_kx", None),
                (XY_NORM, _) => ("xy_norm", None),
                (_, n) => ("xy_coef", n),
            },
            "TOROIDAL" => ("asph", Some(i as usize - 2)),
            _ => ("asph", Some(i as usize - 1)),
        },
        _ => return None,
    })
}

/// 面 j の列 col のマルチコンフィグの行の名前（serve の add_config_row の param）。行にできない列は None
pub fn config_param(r: &Row, j: usize, col: Col) -> Option<String> {
    let k = match col {
        Col::R => "r".to_string(),
        Col::T => "t".into(),
        Col::Conic => "k".into(),
        Col::Material => "dn".into(),
        Col::Par(i) => match r.typ.as_str() {
            "SZERNSAG" | "FZERNSAG" if i > 8 => format!("z{}", zern_term(i)? + 1),
            "BICONICXY" => match i {
                1 => "rx".into(),
                2 => "kx".into(),
                _ => xy_name(xy_term(i)?),
            },
            t if phase_field(t, i).is_some() => match phase_field(t, i)? {
                (_, Some(n)) => format!("ph{}", xy_name(n)),
                ("grating_lines", _) => "lines".into(),
                ("binary1_norm", _) => return None,
                _ => "order".into(),
            },
            "EVENASPH" | "SZERNSAG" | "FZERNSAG" | "BINARY_1" | "BINARY_2"
                if (1..=8).contains(&i) =>
            {
                format!("a{}", 2 * i)
            }
            "COORDBRK" if (1..=5).contains(&i) => {
                ["dx", "dy", "tx", "ty", "tz"][i as usize - 1].into()
            }
            _ => return None,
        },
        _ => return None,
    };
    Some(format!("{j}.{k}"))
}

/// 面 j の列 col の右クリックで最適化の変数にする値の名前。今の行が選んだ行 sel（2 行以上）に入っていれば選んだ行の
/// 全部で、変えられない行・平面の曲率半径・無限遠の厚さは飛ばす。1 度に変数にする値ごとの並びで、モデルガラスの材料は
/// nd・νd・ΔPgF の 3 つ（ほかの材料は無し）、ほかの列は 1 つ
pub fn var_names(
    rows: &[Row],
    (j, col): (usize, Col),
    sel: &[usize],
    ro: &dyn Fn(usize, Col) -> Option<String>,
) -> Vec<Vec<String>> {
    let several = sel.len() >= 2 && sel.contains(&j);
    if col == Col::Material {
        let model = |k: &usize| {
            let r = rows.get(*k);
            r.is_some_and(|r| MatKind::of(&r.material) == MatKind::Model)
        };
        if !model(&j) {
            return Vec::new();
        }
        let js: Vec<usize> = match several {
            true => (sel.iter().copied())
                .filter(|k| model(k) && (*k == j || ro(*k, col).is_none()))
                .collect(),
            false => vec![j],
        };
        let of = |f: &str| js.iter().map(|k| format!("{k}.{f}")).collect();
        return MODEL_NUMS.into_iter().map(of).collect();
    }
    let name = |k: usize| config_param(rows.get(k)?, k, col);
    let Some(own) = name(j) else {
        return Vec::new();
    };
    if !several {
        return vec![vec![own]];
    }
    let flat = |r: &Row| match col {
        Col::R => !r.r.is_finite() || r.r == 0.0,
        Col::T => !r.t.is_finite(),
        _ => false,
    };
    let fits = |k: &usize| *k == j || ro(*k, col).is_none() && !rows.get(*k).is_none_or(flat);
    let names = (sel.iter().filter(|k| fits(k))).filter_map(|k| name(*k));
    vec![names.collect()]
}

/// 曲率から戻した半径の端数（62.75 が 62.749999999999936 になる）を落とす。1e-14 より大きく違う値はそのまま
fn typed_radius(r: f64) -> f64 {
    let short: f64 = format!("{r:.12e}").parse().unwrap_or(r);
    if (short - r).abs() <= 1e-14 * r.abs() {
        short
    } else {
        r
    }
}
