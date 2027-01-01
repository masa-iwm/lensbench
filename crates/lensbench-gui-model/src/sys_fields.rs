//! 右の設定のシステムの欄（開口・視野・波長・環境・ガラスカタログ・検出器）: どの欄を出すかと、値の読み書き。
//!
//! 値の持ち主は、文書の系の値（`SysDoc`）を欄で変えられる形にした [`SysForm`]。描く前に [`SysForm::of_combo`] で写し、変えたら
//! [`SysForm::apply_to`] で書き戻す。欄は [`Row`] の並び、視野と波長は表（[`FieldSheet`]・[`WaveSheet`]）、検出器はブロックの項目
//! （[`camera_specs`] ほか）。
//!
//! 絞りの位置・物体距離・最初の空気・光源やカメラに合わせる計算は、系の答えや serve が要るので GUI の側で描く

mod change_type;
mod detector;
mod field_kind;
mod projection;
mod sheets;

use lensbench_core::projection::Projection;
use lensbench_core::pupil::Apodization;
use lensbench_core::system::{
    AfocalUnit, Aiming, ApertureKind, FieldKind, FieldNorm, InputPolarization, VigInterp,
};
use lensbench_docedit::names::SysQ;
use lensbench_docedit::sys_parts::{RowFrom, SysHead, SysParts};
use lensbench_docedit::sysset::{
    field_kind_label, ApertureField, Choice, FieldPt, FieldSolve, SolveCond, Wave, AFOCAL_UNITS,
};
use lensbench_gui_base::i18n::{n_, tr, trf};
use lensbench_project::Environment;

use crate::fields::{List, Row};

pub(crate) use change_type::{left_text, type_told};
pub use change_type::{remove_label, remove_left, type_request, TypeNote, TypeRequest, CONVERTING};
pub use detector::{
    camera_specs, fit_params, fit_problems, has_plates, keep_sensor, mount_ids, notes_of,
    sensor_is_ref, FIT_COUNT, FIT_SCALE,
};
pub use field_kind::{follow_fields, other_heights, FieldNote, KindValues};
pub use projection::projection_rows;
pub use sheets::{FieldSheet, WaveSheet, VIG};

/// 系の設定の共通の値
#[derive(Debug, Clone, PartialEq)]
pub struct SysForm {
    pub aperture: ApertureKind,
    /// 開口の値（F 値・NA など。Float の値は使わない）
    pub ap_value: f64,
    /// 入射瞳径 [mm]（種類を変えても残す）
    pub epd: f64,
    /// 瞳の振幅の分布
    pub apodization: Apodization,
    pub field_kind: FieldKind,
    /// 条件で定める視野の条件
    pub field_solve: FieldSolve,
    pub field_rect: bool,
    /// 射影方式（画角と理想の像高の関係。状態ごとには変えない）
    pub projection: Projection,
    /// 射影方式の欄に打った字を読めなかった理由（文書には書かない。[`follow_fields`] が欄の下の文にする）
    pub refused: Option<String>,
    pub fields: Vec<FieldPt>,
    pub waves: Vec<Wave>,
    /// 主波長（1 から）
    pub primary: usize,
    /// 視野・波長の行の出どころ（表の挿入・消す・入れ替えで動かす）
    pub from: RowFrom,
    pub telecentric: bool,
    pub aiming: Aiming,
    pub afocal: Option<AfocalUnit>,
    pub floating_clip: bool,
    pub mech_clip: bool,
    /// 入射の偏光（状態ごとには変えない）
    pub input_pol: InputPolarization,
    pub env: Environment,
    /// 定義した視野以外の点のケラレ係数を OpticStudio と同じ求め方にする（既定は連続）
    pub vig_os: bool,
}

impl SysForm {
    /// 組合せの値から
    pub fn of_combo<C: SysParts + SysHead>(c: &C) -> SysForm {
        SysForm {
            aperture: c.sys().aperture.kind,
            ap_value: if c.sys().aperture.kind.has_value() {
                c.sys().aperture.value
            } else {
                0.0
            },
            epd: 2.0 * SysParts::lead_semi(c),
            apodization: c.sys().apodization,
            field_kind: c.sys().fields.kind,
            field_solve: c.field_solve().clone(),
            field_rect: c.sys().fields.norm == FieldNorm::Rect,
            projection: c.sys().projection.clone(),
            refused: None,
            fields: c.fields().clone(),
            waves: c.sys().wavelengths.clone(),
            primary: c.sys().primary,
            from: c.row_from().clone(),
            telecentric: c.sys().telecentric,
            aiming: c.sys().aiming,
            afocal: c.afocal(),
            floating_clip: c.sys().floating_clip,
            mech_clip: c.sys().mech_clip,
            input_pol: c.sys().input_pol,
            env: c.sys().environment,
            vig_os: c.sys().vig_interp == Some(VigInterp::OpticStudio),
        }
    }

    /// 組合せへ書き戻す
    pub fn apply_to<C: SysParts + SysHead>(&self, c: &mut C) {
        c.sys_mut().aperture = lensbench_project::ApertureSpec {
            kind: self.aperture,
            value: match self.aperture {
                ApertureKind::Epd => self.epd,
                ApertureKind::Float => 0.0,
                _ => self.ap_value,
            },
        };
        c.set_stop_semi(if self.aperture == ApertureKind::Epd {
            lensbench_docedit::elem::STOP_SEMI
        } else {
            self.epd / 2.0
        });
        c.sys_mut().apodization = self.apodization;
        c.sys_mut().fields.kind = self.field_kind;
        *c.field_solve_mut() = self.field_solve.clone();
        c.sys_mut().fields.norm = if self.field_rect {
            FieldNorm::Rect
        } else {
            FieldNorm::Radial
        };
        c.sys_mut().projection = self.projection.clone();
        c.set_fields(&self.fields.clone());
        c.sys_mut().wavelengths = self.waves.clone();
        c.sys_mut().primary = self.primary;
        c.set_row_from(self.from.clone());
        c.sys_mut().telecentric = self.telecentric;
        c.sys_mut().aiming = self.aiming;
        c.set_afocal(self.afocal);
        c.sys_mut().floating_clip = self.floating_clip;
        c.sys_mut().mech_clip = self.mech_clip;
        c.sys_mut().input_pol = self.input_pol;
        c.sys_mut().environment = self.env;
        c.sys_mut().vig_interp = self.vig_os.then_some(VigInterp::OpticStudio);
    }
}

// ---- 開口 ----

/// 開口の種類。値のある種類に変えると初めの値から（入射瞳径・絞りの径は残す）
pub fn aperture_kind() -> Row<SysForm> {
    Row::pick(
        tr("Aperture type"),
        labels::<ApertureKind>(),
        |f: &SysForm, _| index(f.aperture),
        |f, _, k| {
            let k = ApertureKind::ALL[k];
            if f.aperture != k && k.has_value() {
                f.ap_value = k.initial();
            }
            f.aperture = k;
        },
    )
}

/// 開口の値と、前に自動で置く絞りの径（`lead` は前の絞りがあるか。入射瞳径の欄はそれを兼ねる）
pub fn aperture_rows(f: &SysForm, lead: bool) -> Vec<Row<SysForm>> {
    let mut v = Vec::new();
    if f.aperture.has_value() {
        let value = Row::num(
            (f.aperture.label(), f.aperture.unit(), 1e-6),
            |f: &SysForm, _| f.ap_value,
            |f, _, x| f.ap_value = x,
        );
        v.push(
            value
                .full(tr("Aperture value"))
                .up_to(1e6)
                .with(|n| n.decimals = Some(6)),
        );
    }
    let size = |name, full| {
        Row::num(
            (name, "mm", 1e-3),
            |f: &SysForm, _| f.epd,
            |f, _, x| f.epd = x,
        )
        .full(full)
        .up_to(1e4)
    };
    match f.aperture {
        ApertureKind::Epd => v.push(size(
            tr("Entrance pupil diameter [mm]"),
            tr("Aperture value"),
        )),
        ApertureKind::Float if lead => {
            v.push(size(tr("Stop diameter [mm]"), tr("Stop diameter")));
        }
        _ if lead => v.push(size(
            tr("Stop diameter (drawing only) [mm]"),
            tr("Stop diameter (drawing only)"),
        )),
        _ => {}
    }
    v
}

/// 絞りを要素にした系で、光束の太さが何で決まるか（開口の種類 `k`）。開口の値で決まるとき、絞りのブロック（`block`）の
/// 半径は光線を切らない。レンズなどの面を絞りにしたときは、その面の半直径でも切れうるので何も言わない
pub fn stop_element_note(k: ApertureKind, block: bool) -> Option<&'static str> {
    match k {
        ApertureKind::Float => Some(tr("The aperture is set by the stop element's radius")),
        _ => block.then(|| tr("The aperture value above sets the size of the beam. The stop element's radius is not used")),
    }
}

/// 瞳のアポダイゼーションの種類（番号は .zmx の GFAC と同じ）。ガウスに変えると、縁の強度が 1/e² の係数 1 から
pub fn apodization_kind() -> Row<SysForm> {
    Row::pick(
        tr("Apodization type"),
        vec![tr("Uniform"), tr("Gaussian"), tr("Cosine cubed")],
        |f: &SysForm, _| usize::try_from(f.apodization.os_code()).ok(),
        |f, _, k| {
            if f.apodization.os_code() != k as i64 {
                f.apodization = Apodization::from_os_code(k as i64, 1.0);
            }
        },
    )
}

/// ガウスのアポダイゼーションの係数（ほかの種類には無い）
pub fn apodization_factor(f: &SysForm) -> Option<Row<SysForm>> {
    matches!(f.apodization, Apodization::Gaussian(_)).then(|| {
        Row::num(
            (tr("Apodization factor"), "", 0.0),
            |f: &SysForm, _| f.apodization.factor(),
            |f, _, x| f.apodization = Apodization::Gaussian(x),
        )
        .hint(tr("G of the pupil amplitude exp(−G ρ²), ρ: 1 at the pupil edge. The intensity at the edge is exp(−2G) (G 1: 1/e²)"))
        .up_to(1e6)
        .with(|n| n.decimals = Some(6))
    })
}

/// 光線のエイミング
pub fn aiming() -> Row<SysForm> {
    Row::pick(
        tr("Ray aiming"),
        labels::<Aiming>(),
        |f: &SysForm, _| index(f.aiming),
        |f, _, k| f.aiming = Aiming::ALL[k],
    )
}

/// 物体側テレセントリック（物体が有限のときだけ出す）
pub fn telecentric() -> Row<SysForm> {
    Row::check(
        tr("Telecentric in object space"),
        |f: &SysForm, _| f.telecentric,
        |f, _, on| f.telecentric = on,
    )
}

/// アフォーカルの単位（0 はアフォーカルにしない）
pub fn afocal() -> Row<SysForm> {
    Row::pick(
        tr("Afocal unit"),
        {
            let units = AFOCAL_UNITS.iter().map(|u| u.label());
            std::iter::once(tr("Off")).chain(units).collect()
        },
        |f: &SysForm, _| match f.afocal {
            None => Some(0),
            Some(u) => AFOCAL_UNITS.iter().position(|x| *x == u).map(|i| i + 1),
        },
        |f, _, k| f.afocal = k.checked_sub(1).map(|i| AFOCAL_UNITS[i]),
    )
}

/// 面の外・機構部品での光線のケラレ
pub fn clips() -> Vec<Row<SysForm>> {
    vec![
        Row::check(
            tr("Vignette at fixed semi-diameters"),
            |f: &SysForm, _| f.floating_clip,
            |f, _, on| f.floating_clip = on,
        )
        .hint(tr("Floating apertures (FLAP in .zmx etc.). Uncheck to ignore semi-diameters (to compare with models that do not clip at semi-diameters)")),
        Row::check(
            tr("Vignette at mechanical parts"),
            |f: &SysForm, _| f.mech_clip,
            |f, _, on| f.mech_clip = on,
        )
        .hint(tr("Rays leaving the bores of the mechanical parts (tubes, cage plates, mounts) are vignetted in all analyses and stop at the part in the layout. Uncheck to see the vignetting only in the mechanical vignetting analysis; the layout then draws the rays faint after the part")),
    ]
}

/// 入射の偏光: 偏光なしか
pub fn unpolarized() -> Row<SysForm> {
    Row::check(
        tr("Unpolarized input light"),
        |f: &SysForm, _| f.input_pol.unpolarized,
        |f, _, on| f.input_pol.unpolarized = on,
    )
    .hint(tr("The light used by every analysis with coatings and polarization. The polarization analyses can set their own in the card"))
}

/// 入射の偏光の振幅と位相（偏光なしなら無い）
pub fn polarization_rows(f: &SysForm) -> Vec<Row<SysForm>> {
    if f.input_pol.unpolarized {
        return Vec::new();
    }
    // 番号は [`InputPolarization::value`]
    let row = |i: usize, name, unit, full| {
        Row::num(
            (name, unit, f64::NEG_INFINITY),
            |f: &SysForm, i| f.input_pol.value(i as u8),
            |f, i, x| f.input_pol.set(i as u8, x),
        )
        .at(i)
        .full(full)
        .with(|n| n.decimals = Some(6))
    };
    vec![
        row(1, "Jx", "", tr("Input polarization Jx")),
        row(2, "Jy", "", tr("Input polarization Jy")),
        row(
            3,
            tr("Input polarization X phase"),
            "°",
            tr("Input polarization X phase"),
        ),
        row(
            4,
            tr("Input polarization Y phase"),
            "°",
            tr("Input polarization Y phase"),
        ),
    ]
}

// ---- 視野・波長 ----

/// 視野の種類の名前（[`FieldKind::ALL`] の順。近軸像高には射影方式が付く）
pub fn kind_labels(p: &Projection) -> Vec<&'static str> {
    let l = FieldKind::ALL.iter();
    l.map(|k| field_kind_label(*k, p)).collect()
}

/// 視野の種類（選んだら、点の値は [`follow_fields`] で換算する）
pub fn field_kind(f: &SysForm) -> Row<SysForm> {
    Row::pick(
        tr("Field type"),
        kind_labels(&f.projection),
        |f: &SysForm, _| index(f.field_kind),
        |f, _, k| f.field_kind = FieldKind::ALL[k],
    )
}

/// 視野の正規化
pub fn field_norm() -> Row<SysForm> {
    Row::pick(
        tr("Normalization"),
        vec![tr("Radial"), tr("Rectangular")],
        |f: &SysForm, _| Some(f.field_rect.into()),
        |f, _, k| f.field_rect = k == 1,
    )
}

/// 条件で定める視野の条件と面（ほかの種類の視野には無い）
pub fn solve_rows(f: &SysForm) -> Vec<Row<SysForm>> {
    if f.field_kind != FieldKind::Solve {
        return Vec::new();
    }
    let at = |i: usize, name| {
        let hint = tr("id:surface, object or image");
        Row::word(
            (name, hint),
            List::Free,
            |f: &SysForm, i| [&f.field_solve.s1, &f.field_solve.s2][i].clone(),
            |f, i, t| *[&mut f.field_solve.s1, &mut f.field_solve.s2][i] = t,
        )
        .at(i)
    };
    let cond = Row::pick(
        tr("Condition"),
        SolveCond::ALL.map(SolveCond::label).to_vec(),
        |f: &SysForm, _| SolveCond::ALL.iter().position(|c| *c == f.field_solve.cond),
        |f, _, k| f.field_solve.cond = SolveCond::ALL[k],
    );
    let two = f.field_solve.cond != SolveCond::Position;
    let mut v = vec![
        cond,
        at(0, if two { tr("Surface 1") } else { tr("Surface") }),
    ];
    if two {
        v.push(at(1, tr("Surface 2")));
    }
    v
}

/// 条件で定める視野の断り書き
pub const SOLVE_NOTE: &str = n_("Solves the object so the primary-wavelength chief ray meets the condition (x, y below). Cannot be written to .zmx");

/// ケラレ係数を持つ視野があるか
pub fn has_vig(f: &SysForm) -> bool {
    f.fields.iter().any(FieldPt::has_vig)
}

/// 定義した視野の間のケラレ係数の求め方
pub fn vig_interp() -> Row<SysForm> {
    Row::check(
        tr("OpticStudio-compatible interpolation"),
        |f: &SysForm, _| f.vig_os,
        |f, _, on| f.vig_os = on,
    )
    .hint(tr("Vignetting factors at points between the defined fields: as OpticStudio (steps between fields) instead of continuous. Use it to compare with OpticStudio"))
}

/// 波長のよく使う組（F・d・C、e、He-Ne）
pub const PRESETS: &[(&str, &[f64])] = &[
    ("F d C", &[0.4861327, 0.5875618, 0.6562725]),
    ("F' e C'", &[0.4799914, 0.5460740, 0.6438470]),
    ("d", &[0.5875618]),
    ("He-Ne", &[0.6328]),
];

/// 波長の並びをまるごと `waves` に替える（前の行との対応は値から決める）
pub fn use_waves(f: &mut SysForm, waves: Vec<Wave>, primary: usize) {
    f.waves = waves;
    f.primary = primary;
    f.from.waves.clear();
}

/// 波長を組 `set` にする（3 つの組は真ん中が主波長）
pub fn use_preset(f: &mut SysForm, set: &[f64]) {
    let waves = set.iter().map(|&u| Wave::um(u)).collect();
    use_waves(f, waves, if set.len() == 3 { 2 } else { 1 });
}

// ---- 環境・ガラスカタログ ----

/// 温度・気圧と、屈折率をそれに合わせるか（状態ごとに変える値の行も）
pub fn env_rows() -> Vec<(SysQ, Row<SysForm>)> {
    let num = |r: Row<SysForm>, max| {
        r.with(|n| {
            n.max = max;
            n.decimals = None;
        })
    };
    let temp = num(
        Row::num(
            (tr("Temperature"), "°C", -273.15),
            |f: &SysForm, _| f.env.temperature_c,
            |f, _, x| f.env.temperature_c = x,
        ),
        1e4,
    );
    let pres = num(
        Row::num(
            (tr("Pressure"), "atm", 0.0),
            |f: &SysForm, _| f.env.pressure_atm,
            |f, _, x| f.env.pressure_atm = x,
        ),
        1e3,
    );
    let adjust = Row::check(
        tr("Adjust refractive index"),
        |f: &SysForm, _| f.env.adjust_index,
        |f, _, on| f.env.adjust_index = on,
    )
    .hint(tr("Adjust index to temperature and pressure"));
    vec![
        (SysQ::Temperature, temp),
        (SysQ::Pressure, pres),
        (SysQ::AdjustIndex, adjust),
    ]
}

/// 環境の節の下の断り: ここの温度で変わる物と、熱膨張まで入れる道具
pub fn env_note() -> String {
    trf(
        "Only the refractive indices follow this temperature. To include the thermal expansion of the lenses and the housing, use \"{}\"",
        &[&tr(lensbench_docedit::runs::RunKind::Thermal.label())],
    )
}

/// ガラスカタログ `name` が、使えるカタログ `known` に無い（一覧がまだ空なら無いとは言わない）
pub fn glass_missing(name: &str, known: &[String]) -> bool {
    !known.is_empty() && !has(known, name)
}

/// 並び `used` に足せるガラスカタログ
pub fn glass_rest<'a>(used: &[String], known: &'a [String]) -> Vec<&'a String> {
    known.iter().filter(|x| !has(used, x)).collect()
}

fn has(all: &[String], name: &str) -> bool {
    all.iter().any(|x| x.eq_ignore_ascii_case(name))
}

/// ガラスカタログの並びの説明
pub const GLASS_NOTE: &str = n_("Catalogs for the glass of custom lenses, plates and beam splitters (earlier ones first; SCHOTT if empty). Choices are the AGF files in the glass folders");

fn labels<T: Choice>() -> Vec<&'static str> {
    T::ALL.iter().map(|k| k.label()).collect()
}

fn index<T: Choice + PartialEq>(now: T) -> Option<usize> {
    T::ALL.iter().position(|k| *k == now)
}
