//! 動きに沿った性能（motion-curve）: プロジェクトの動き（ズーム・フォーカス）の位置を横軸に、焦点距離・F 値・全長・RMS スポット・
//! MTF・歪曲・周辺光量・主光線の像面への入射角を並べ、量ごとにいちばん悪い位置を出す。
//!
//! 1 つの位置の値は、その位置を当てた系（`--at zoom=85`）の `prescription`・`spot`・`mtf` などの値そのもの。

use lensbench_analysis::defs::{auto_mtf_freq, MtfOut, PrescriptionOut, SpotOut};
use lensbench_analysis::figure::{
    sig, Arg, Axis, Figure, FigureCx, Panel, Row, Rule, Series, Stroke, Text, Tone, View,
};
use lensbench_analysis::{illum, Analyses, Analysis, Cx, Meta, Variant};
use lensbench_core::mem::{size, Load};
use lensbench_core::seidel::{self, DistComp};
use lensbench_core::{Error, FieldSel, Result, System};
use lensbench_project::motions::{Motion, MotionPos, MotionRole};
use lensbench_project::Project;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// 動きに沿った性能の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct MotionCurveParams {
    /// Name of the motion to follow (if omitted, the zoom motion, or the focus motion of a project without a zoom motion)
    pub motion: Option<String>,
    /// Number of positions, at equal steps between the ends of the motion (in the logarithm of a focal length or a magnification, and in the reciprocal of an object distance). The positions of the states marked in the motion are added
    #[schemars(extend("x-min" = 2))]
    pub points: usize,
    /// Frequency of the MTF [cycles/mm; cycles per angle unit in afocal image space]. If omitted, half the Nyquist frequency of the detector sensor at the image, or without a sensor a tenth of the diffraction cutoff at the start of the motion (2 digits)
    pub freq: Option<f64>,
    /// Wavelength number (from 1). If omitted, the RMS spot and the MTF are polychromatic and the rest is at the primary wavelength
    pub wave: Option<usize>,
    /// Upper limit of the automatic number of quadrature points of the MTF, as n_max of mtf
    #[schemars(extend("x-min" = 16))]
    pub n_max: Option<usize>,
}

impl Default for MotionCurveParams {
    fn default() -> Self {
        MotionCurveParams {
            motion: None,
            points: 21,
            freq: None,
            wave: None,
            n_max: None,
        }
    }
}

/// 値の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MotionQty {
    /// RMS スポット半径（大きいほど悪い）
    Spot,
    /// MTF（子午と球欠の低い方。小さいほど悪い）
    Mtf,
    /// 歪曲（絶対値の大きいほど悪い）
    Distortion,
    /// 周辺光量（小さいほど悪い）
    Illumination,
    /// 主光線の像面への入射角（大きいほど悪い）
    ChiefAngle,
}

/// 量ごとの、いちばん悪い位置
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MotionWorst {
    pub quantity: MotionQty,
    pub value: f64,
    /// 視野の番号（1 始まり）
    pub field: usize,
    /// 位置（無限遠は null）
    pub at: Option<f64>,
}

/// 動きに沿った性能の結果。並びは位置ごと、視野ごとの表は [視野][位置]。求まらない値は null
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MotionCurveOut {
    /// 動きの名前
    pub motion: String,
    /// 位置の数の意味（efl・pmag・object_distance・free）
    pub axis: String,
    /// 長さの単位
    pub unit: String,
    /// 位置（物体距離の無限遠は null）
    pub at: Vec<Option<f64>>,
    /// 位置に印のある状態の名前
    pub state: Vec<Option<String>>,
    /// 今当てている位置（当てていなければ省く）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<Position>,
    /// ほかに当てている動きと絞りの位置（`focus=1000` の形）
    pub others: Vec<String>,
    /// 空気換算の焦点距離
    pub effl: Vec<Option<f64>>,
    /// 近軸倍率（物体が無限遠なら null）
    pub magnification: Vec<Option<f64>>,
    /// 像側 F 値
    pub image_fno: Vec<Option<f64>>,
    /// 作動 F 値
    pub working_fno: Vec<Option<f64>>,
    /// 全長
    pub total_track: Vec<Option<f64>>,
    /// バックフォーカス
    pub bfl: Vec<Option<f64>>,
    /// 視野の値 (x, y)（位置で変わる視野は null）
    pub fields: Vec<Option<[f64; 2]>>,
    pub field_unit: String,
    /// RMS スポット半径（重心基準）
    pub rms_spot: Vec<Vec<Option<f64>>>,
    pub spot_unit: String,
    /// MTF の周波数
    pub freq: Option<f64>,
    pub freq_unit: String,
    /// 子午の MTF
    pub tangential: Vec<Vec<Option<f64>>>,
    /// 球欠の MTF
    pub sagittal: Vec<Vec<Option<f64>>>,
    /// 歪曲 [%]（システムの射影方式の理想の像高に対する）
    pub distortion: Vec<Vec<Option<f64>>>,
    /// 相対照度（軸上に対する比）
    pub illumination: Vec<Vec<Option<f64>>>,
    /// 主光線の像面への入射角 [deg]
    pub chief_angle: Vec<Vec<Option<f64>>>,
    pub worst: Vec<MotionWorst>,
    pub warnings: Vec<String>,
}

/// 位置 1 つ（無限遠は null）
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Position {
    pub at: Option<f64>,
}

/// 1 つの位置の系の値。視野の並びは系の視野の順
#[derive(Default, Clone)]
struct Point {
    effl: Option<f64>,
    magnification: Option<f64>,
    image_fno: Option<f64>,
    working_fno: Option<f64>,
    total_track: Option<f64>,
    bfl: Option<f64>,
    field_unit: String,
    fields: Vec<[f64; 2]>,
    spot: Vec<Option<f64>>,
    spot_unit: String,
    tangential: Vec<Option<f64>>,
    sagittal: Vec<Option<f64>>,
    distortion: Vec<Option<f64>>,
    illumination: Vec<Option<f64>>,
    chief_angle: Vec<Option<f64>>,
}

fn some(x: f64) -> Option<f64> {
    x.is_finite().then_some(x)
}

/// 動き name（省くとズーム、無ければフォーカス）
pub(super) fn motion_of<'a>(p: &'a Project, name: Option<&str>) -> Result<&'a Motion> {
    let name = name.map(str::trim).filter(|n| !n.is_empty());
    let found = match name {
        Some(n) => p.motion(n),
        None => (p.motions.iter())
            .find(|m| m.role == MotionRole::Zoom)
            .or(p.motions.first()),
    };
    found.ok_or_else(|| {
        let names: Vec<&str> = p.motions.iter().map(|m| m.name.as_str()).collect();
        Error::Invalid(match (name, names.is_empty()) {
            (_, true) => "the project has no motions (make one from the states with motion, or a focus motion with focus-curve)".into(),
            (n, false) => format!("no motion {} ({})", n.unwrap_or_default(), names.join(", ")),
        })
    })
}

/// 動きのあるプロジェクト（.zmx・系ファイルなら誤り）
pub(super) fn project_of(cx: &Cx<'_>) -> Result<Project> {
    match cx.source()?.project_text()? {
        Some(t) => Project::from_json(&t),
        None => Err(Error::Invalid(
            "only project files (.json) have motions".into(),
        )),
    }
}

/// 位置ごとの注意を、同じ文どうしでまとめる
#[derive(Default)]
pub(super) struct Notes(Vec<(String, Vec<String>)>);

impl Notes {
    pub(super) fn add(&mut self, place: &str, notes: impl IntoIterator<Item = String>) {
        for n in notes {
            match self.0.iter_mut().find(|(t, _)| *t == n) {
                Some((_, at)) if at.last().is_some_and(|a| a == place) => {}
                Some((_, at)) => at.push(place.into()),
                None => self.0.push((n, vec![place.into()])),
            }
        }
    }

    /// `zoom=105: …`。同じ文が続けば、最初の位置と残りの数
    pub(super) fn lines(self) -> Vec<String> {
        (self.0.into_iter())
            .map(|(note, at)| match at.len() {
                1 => format!("{}: {note}", at[0]),
                n => format!("{} (and {} more): {note}", at[0], n - 1),
            })
            .collect()
    }
}

impl Point {
    /// 系 s の値。mtf は `mtf` の設定（波長のほか）、w は波長（0 始まり、None は多色と主波長）
    fn of(s: &System, mtf: Option<&Value>, w: Option<usize>, notes: &mut Vec<String>) -> Point {
        let all = Analyses::builtin();
        let cx = Cx::new(s);
        let run = |name: &str, p: Value| {
            (all.get(name))
                .ok_or_else(|| Error::Invalid(format!("no analysis {name}")))?
                .run_typed(&cx, &p)
        };
        let n = s.fields.len();
        let none = || vec![None; n];
        let mut c = Point {
            fields: s.fields.iter().map(|f| [f.x, f.y]).collect(),
            spot: none(),
            tangential: none(),
            sagittal: none(),
            ..Point::default()
        };
        // 1 つの量が求まらなくても、ほかの量は出す
        match run("prescription", json!({})) {
            Ok(t) => {
                if let Some(o) = t.get::<PrescriptionOut>() {
                    let g = &o.general;
                    c.effl = some(g.effl);
                    c.magnification = some(s.surfaces[0].t).and(some(g.paraxial_mag));
                    c.image_fno = some(g.image_fno);
                    c.working_fno = some(g.wfno);
                    c.total_track = some(g.total_track);
                    c.bfl = some(g.bfl);
                    c.field_unit = match g.field_type.as_str() {
                        "angle" => "deg".into(),
                        "solve" => String::new(),
                        _ => o.unit.clone(),
                    };
                }
            }
            Err(e) => notes.push(e.warning_text()),
        }
        let wave = w.map(|w| w + 1);
        match run("spot", json!({ "wave": wave })) {
            Ok(t) => {
                if let Some(o) = t.get::<SpotOut>() {
                    notes.extend(o.warnings.iter().cloned());
                    for r in &o.spot {
                        c.spot[r.field - 1] = some(r.rms_centroid);
                    }
                    c.spot_unit = o.unit.clone();
                }
            }
            Err(e) => notes.push(e.warning_text()),
        }
        if let Some(m) = mtf {
            let mut m = m.clone();
            m["wave"] = json!(wave);
            match run("mtf", m) {
                Ok(t) => {
                    if let Some(o) = t.get::<MtfOut>() {
                        notes.extend(o.warnings.iter().cloned());
                        for r in &o.mtf {
                            let get = |v: &[f64]| v.first().copied().and_then(some);
                            c.tangential[r.field - 1] = get(&r.tangential);
                            c.sagittal[r.field - 1] = get(&r.sagittal);
                        }
                    }
                }
                Err(e) => notes.push(e.warning_text()),
            }
        }
        let w = w.unwrap_or(s.primary);
        let mut each = |r: Result<Vec<Result<f64>>>| -> Vec<Option<f64>> {
            match r {
                Ok(v) => (v.into_iter().enumerate())
                    .map(|(i, x)| match x {
                        Ok(x) => some(x),
                        Err(e) => {
                            notes.push(format!("field {}: {e}", i + 1, e = e.warning_text()));
                            None
                        }
                    })
                    .collect(),
                Err(e) => {
                    notes.push(e.warning_text());
                    none()
                }
            }
        };
        c.chief_angle = each(chief_angles(s, w));
        // 軸上の視野だけの系では、歪曲も周辺光量も無い
        let off_axis = s.fields.iter().any(|f| f.x != 0.0 || f.y != 0.0);
        (c.distortion, c.illumination) = match off_axis {
            true => (each(distortions(s, w)), each(illuminations(s, w))),
            false => (none(), none()),
        };
        c
    }
}

/// 視野ごとの歪曲 [%]（`field-curvature` と同じ: ケラレ係数は使わない）
fn distortions(s: &System, w: usize) -> Result<Vec<Result<f64>>> {
    let s = s.without_vignetting();
    let r = seidel::distortion_ref(&s, &s.projection, w, None)?;
    Ok((0..s.fields.len())
        .map(|i| match (s.fields[i].x, s.fields[i].y) {
            (0.0, 0.0) => Ok(0.0),
            _ => {
                let h = s.field_sel_norm(FieldSel::Index(i), w)?;
                Ok(seidel::distortion_against(&s, w, h, &r, DistComp::Radial)?.1)
            }
        })
        .collect())
}

/// 視野ごとの相対照度（`relative-illumination` と同じ: ケラレ係数は面の開口に置き換える）
fn illuminations(s: &System, w: usize) -> Result<Vec<Result<f64>>> {
    let s = illum::replace_vignetting(s)?;
    let cone = |f| illum::exit_cone(&s, f, w, illum::RIM_POINTS);
    let axis = cone(FieldSel::Norm(0.0, 0.0))?;
    Ok((0..s.fields.len())
        .map(|i| Ok(cone(FieldSel::Index(i))? / axis))
        .collect())
}

/// 視野ごとの、主光線の像面への入射角 [deg]
fn chief_angles(s: &System, w: usize) -> Result<Vec<Result<f64>>> {
    let sys = std::slice::from_ref(s);
    let mut p = lensbench_optim::Problem::single(s.clone());
    Ok((1..=s.fields.len())
        .map(|field| {
            let t = json!({
                "type": "ray", "surf": s.image(), "wave": w + 1, "field": field,
                "px": 0.0, "py": 0.0, "q": "aoi", "target": 0.0,
            });
            p.terms = vec![lensbench_design::merit::term_from_json(&t, sys)?];
            let v = p.term_values(&[])?;
            Ok(v.first().map_or(f64::NAN, |v| v.value()))
        })
        .collect())
}

pub(super) struct MotionCurve;

/// 位置ごとに持つ系 1 つのバイト数の目安（面の表。ガラスの表は共有）
pub(super) fn system_bytes(s: &System) -> u64 {
    (s.surfaces.len() * std::mem::size_of::<lensbench_core::surface::Surface>()) as u64
}

impl Analysis for MotionCurve {
    type Params = MotionCurveParams;
    type Output = MotionCurveOut;
    fn meta(&self) -> Meta {
        Meta {
            name: "motion-curve",
            about: "Performance along a zoom or focus motion: focal length, F-number, RMS spot, MTF, distortion, illumination and chief ray angle against the position, with the worst position",
            help: "Performance along a motion of a project (motions): the motion is set to points positions between its ends, and the values of the system there are put against the position. The values at one position are those of prescription, spot, mtf, field-curvature (distortion) and relative-illumination with the position set (--at zoom=85), for the fields of the system; chief_angle is the angle between the chief ray and the normal of the image surface. The state, the positions of the other motions and the iris stay as they are set. worst gives, for each quantity, the position and the field with the worst value (the largest spot, distortion and chief ray angle, the lowest MTF and illumination) of the positions in the result",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &MotionCurveParams) -> Vec<Load> {
        // 位置ごとに、値の列と視野ごとの表（量 8 つほど）と、読んだ系
        let nf = cx.system.fields.len() as u64;
        let values = (16 + 8 * nf) * size::CELL;
        vec![Load::new(
            "points",
            &[p.points],
            values + system_bytes(cx.system),
        )]
    }
    fn run(&self, cx: &Cx<'_>, p: &MotionCurveParams) -> Result<MotionCurveOut> {
        if p.points < 2 || p.points > 1000 {
            return Err(Error::Invalid("points must be 2 to 1000".into()));
        }
        if p.freq.is_some_and(|f| !(f.is_finite() && f > 0.0)) {
            return Err(Error::Invalid("freq must be more than 0".into()));
        }
        let w = (p.wave)
            .map(|w| lensbench_core::waves::index(w, cx.system.wavelengths.len()))
            .transpose()?;
        let doc = project_of(cx)?;
        let m = motion_of(&doc, p.motion.as_deref())?;
        let src = cx.source()?;
        let (here, rest): (Vec<_>, Vec<_>) =
            (src.motions()?.into_iter()).partition(|(n, _)| *n == m.name);
        let at = m.steps(p.points);
        let mut notes = Notes::default();
        // 系は 1 つずつ読む（読み方は並べて呼べない）
        let mut systems = Vec::with_capacity(at.len());
        let mut first = None;
        for &x in &at {
            lensbench_core::par::check_cancel()?;
            let v = Variant {
                motion: Some((m.name.clone(), x)),
                ..Variant::default()
            };
            let mut n = Vec::new();
            let s = src.load(&v, &mut n);
            if let Err(e) = &s {
                n.push(e.warning_text());
                first.get_or_insert_with(|| e.clone());
            }
            notes.add(&place(&m.name, x), n);
            systems.push(s.ok());
        }
        // どの位置も組めなければ、並べる物が無い
        let Some(start) = systems.iter().flatten().next() else {
            return Err(first.unwrap_or_else(|| Error::Invalid("no system".into())));
        };
        let freq = match p.freq {
            Some(f) => Some(f),
            None => {
                let c = Cx {
                    system: start,
                    source: cx.source,
                };
                match auto_mtf_freq(&c, true, None) {
                    Ok(f) => Some(f),
                    Err(e) => {
                        notes.add(&place(&m.name, at[0]), [e.warning_text()]);
                        None
                    }
                }
            }
        };
        let unit = start.image_unit();
        let mtf = freq.map(|f| json!({ "freqs": [f], "n_max": p.n_max }));
        let points = lensbench_core::par::try_map(&systems, |s| -> Result<_> {
            lensbench_core::par::check_cancel()?;
            let mut n = Vec::new();
            let c = (s.as_ref()).map(|s| Point::of(s, mtf.as_ref(), w, &mut n));
            Ok((c, n))
        })?;
        lensbench_core::par::check_cancel()?;
        let mut cols = Vec::with_capacity(points.len());
        for (&x, (c, n)) in at.iter().zip(points) {
            notes.add(&place(&m.name, x), n);
            cols.push(c.unwrap_or_default());
        }
        let nf = cols.iter().map(|c| c.fields.len()).max().unwrap_or(0);
        let line = |f: fn(&Point) -> Option<f64>| cols.iter().map(f).collect::<Vec<_>>();
        let grid = |f: fn(&Point) -> &Vec<Option<f64>>| -> Vec<Vec<Option<f64>>> {
            (0..nf)
                .map(|i| {
                    (cols.iter())
                        .map(|c| f(c).get(i).copied().flatten())
                        .collect()
                })
                .collect()
        };
        let mut out = MotionCurveOut {
            motion: m.name.clone(),
            axis: axis_name(m),
            unit: "mm".into(),
            state: (at.iter())
                .map(|x| {
                    let k = m.marks.iter().find(|k| k.at == *x);
                    k.map(|k| k.state.clone())
                })
                .collect(),
            at,
            now: here.first().map(|(_, at)| Position { at: *at }),
            others: (rest.into_iter())
                .map(|(name, at)| MotionPos { name, at }.to_string())
                .chain((src.iris()?).map(|f| format!("iris={f}")))
                .collect(),
            effl: line(|c| c.effl),
            magnification: line(|c| c.magnification),
            image_fno: line(|c| c.image_fno),
            working_fno: line(|c| c.working_fno),
            total_track: line(|c| c.total_track),
            bfl: line(|c| c.bfl),
            fields: (0..nf)
                .map(|i| {
                    let mut v = cols.iter().filter_map(|c| c.fields.get(i));
                    let first = v.next()?;
                    v.all(|x| x == first).then_some(*first)
                })
                .collect(),
            field_unit: text_of(&cols, |c| &c.field_unit),
            rms_spot: grid(|c| &c.spot),
            spot_unit: text_of(&cols, |c| &c.spot_unit),
            freq,
            freq_unit: format!("cycles/{unit}"),
            tangential: grid(|c| &c.tangential),
            sagittal: grid(|c| &c.sagittal),
            distortion: grid(|c| &c.distortion),
            illumination: grid(|c| &c.illumination),
            chief_angle: grid(|c| &c.chief_angle),
            worst: Vec::new(),
            warnings: notes.lines(),
        };
        out.worst = worst(&out);
        Ok(out)
    }
    fn figure(&self, o: &MotionCurveOut, fx: &FigureCx) -> Option<Figure> {
        figure(o, fx)
    }
    fn has_figure(&self) -> bool {
        true
    }
    fn read_output(&self, v: &Value) -> Option<MotionCurveOut> {
        lensbench_analysis::read_json(v)
    }
}

/// 初めの空でない文字
fn text_of(cols: &[Point], f: fn(&Point) -> &String) -> String {
    (cols.iter().map(f))
        .find(|t| !t.is_empty())
        .cloned()
        .unwrap_or_default()
}

/// 低い方（片方でも求まらなければ求まらない）
fn lower(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    Some(a?.min(b?))
}

/// 量ごとの、いちばん悪い位置（値の無い量は出さない）
fn worst(o: &MotionCurveOut) -> Vec<MotionWorst> {
    let mtf: Vec<Vec<Option<f64>>> = (o.tangential.iter().zip(&o.sagittal))
        .map(|(t, s)| t.iter().zip(s).map(|(a, b)| lower(*a, *b)).collect())
        .collect();
    // 悪いほど大きい数にして比べる
    let of = |quantity, grid: &[Vec<Option<f64>>], bad: fn(f64) -> f64| {
        let all = grid.iter().enumerate().flat_map(|(i, row)| {
            (row.iter().enumerate()).filter_map(move |(k, v)| Some((i, k, (*v)?)))
        });
        // 同じ値なら、始めの位置・視野
        let (i, k, value) = all.reduce(|a, b| if bad(b.2) > bad(a.2) { b } else { a })?;
        Some(MotionWorst {
            quantity,
            value,
            field: i + 1,
            at: o.at[k],
        })
    };
    let off_axis = |g: &Vec<Vec<Option<f64>>>| g.iter().flatten().flatten().any(|x| *x != 1.0);
    [
        of(MotionQty::Spot, &o.rms_spot, |x| x),
        of(MotionQty::Mtf, &mtf, |x| -x),
        of(MotionQty::Distortion, &o.distortion, f64::abs),
        (of(MotionQty::Illumination, &o.illumination, |x| -x))
            .filter(|_| off_axis(&o.illumination)),
        of(MotionQty::ChiefAngle, &o.chief_angle, |x| x),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// 注意に書く位置（`zoom=85`）。読める桁まで（結果の at は元の値）
pub(super) fn place(motion: &str, at: Option<f64>) -> String {
    let at = at.map(|x| sig(x, 6).parse().unwrap_or(x));
    MotionPos {
        name: motion.into(),
        at,
    }
    .to_string()
}

/// 横軸の種類の、JSON での名前
pub(super) fn axis_name(m: &Motion) -> String {
    (serde_json::to_value(m.axis).ok())
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default()
}

/// 図の横軸の数。物体距離は無限遠も並ぶように逆数 [1/m]
pub(super) fn across(axis: &str, at: Option<f64>) -> f64 {
    match (axis, at) {
        ("object_distance", None) => 0.0,
        ("object_distance", Some(x)) => 1000.0 / x,
        (_, at) => at.unwrap_or(f64::NAN),
    }
}

/// 横軸
pub(super) fn position_axis(motion: &str, axis: &str) -> Axis {
    Axis::new(match axis {
        "efl" => with_unit("Focal length", "mm"),
        "pmag" => Text::new("Magnification"),
        "object_distance" => Text::new("1 / object distance [1/m]"),
        _ => Text::with("Position of {}", &[&motion]),
    })
}

pub(super) fn with_unit(name: &str, unit: &str) -> Text {
    match unit {
        "" => Text::new(name),
        u => Text::of(
            "{} [{}]",
            vec![Arg::Text(Text::new(name)), Arg::Raw(u.into())],
        ),
    }
}

/// 位置の文字（無限遠は ∞）
pub(super) fn position_text(at: Option<f64>) -> String {
    at.map_or("∞".into(), |x| sig(x, 5))
}

/// スポットは µm で見せる（アフォーカルは角度の単位のまま）
fn spot_scale(unit: &str) -> (f64, &str) {
    match unit {
        "mm" => (1e3, "µm"),
        u => (1.0, u),
    }
}

fn figure(o: &MotionCurveOut, fx: &FigureCx) -> Option<Figure> {
    let x: Vec<f64> = o.at.iter().map(|a| across(&o.axis, *a)).collect();
    let name = |i: usize| -> Text {
        let u = if o.field_unit == "deg" {
            "°"
        } else {
            &o.field_unit
        };
        match o.fields.get(i).copied().flatten() {
            Some([a, b]) => {
                let at = match a == 0.0 {
                    true => format!("{} {u}", sig(b, 4)),
                    false => format!("({}, {}) {u}", sig(a, 4), sig(b, 4)),
                };
                Text::with("Field {}: {}", &[&(i + 1), &at.trim_end()])
            }
            None => Text::with("Field {}", &[&(i + 1)]),
        }
    };
    let panel = |y: Axis| {
        let mut p = Panel::new(position_axis(&o.motion, &o.axis), y);
        // 状態の印と、今の位置
        for (x, s) in x.iter().zip(&o.state) {
            if s.is_some() {
                p.rules.push(rule(*x, Stroke::Dotted));
            }
        }
        if let Some(n) = o.now {
            p.rules.push(rule(across(&o.axis, n.at), Stroke::Dashed));
        }
        p
    };
    let ys = |v: &[Option<f64>], k: f64| -> Vec<f64> {
        v.iter().map(|y| y.map_or(f64::NAN, |y| k * y)).collect()
    };
    let mut views = Vec::new();
    let mut add = |label: &str, columns: usize, panels: Vec<Panel>| {
        let panels: Vec<Panel> = panels.into_iter().filter(Panel::has_content).collect();
        if !panels.is_empty() {
            views.push(View {
                label: Text::new(label),
                columns: columns.min(panels.len()),
                panels,
                ..View::default()
            });
        }
    };
    let grid = |y: Axis, g: &[Vec<Option<f64>>], k: f64, stroke: Stroke, p: Option<Panel>| {
        let mut p = p.unwrap_or_else(|| panel(y));
        for (i, row) in g.iter().enumerate() {
            let s = Series::xy(name(i), Tone::Field(i + 1), &x, &ys(row, k)).stroke(stroke);
            p.series.push(match stroke {
                Stroke::Solid => s,
                _ => s.hidden(),
            });
        }
        p
    };
    let (k, u) = spot_scale(&o.spot_unit);
    let spot = with_unit("RMS spot radius", u);
    let y = || Axis::new(spot.clone()).include(&[0.0]);
    add(
        "RMS spot",
        1,
        vec![grid(y(), &o.rms_spot, k, Stroke::Solid, None)],
    );
    if let Some(f) = o.freq {
        let y = Axis::new(Text::with("MTF at {} {}", &[&sig(f, 4), &o.freq_unit]));
        let p = grid(
            y.include(&[0.0, 1.0]),
            &o.tangential,
            1.0,
            Stroke::Solid,
            None,
        );
        let none = Axis::default();
        add(
            "MTF",
            1,
            vec![grid(none, &o.sagittal, 1.0, Stroke::Dashed, Some(p))],
        );
    }
    let y = Axis::new(with_unit("Distortion", "%")).include(&[0.0]);
    add(
        "Distortion",
        1,
        vec![grid(y, &o.distortion, 1.0, Stroke::Solid, None)],
    );
    let y = Axis::new(Text::new("Relative illumination")).include(&[0.0, 1.0]);
    add(
        "Relative illumination",
        1,
        vec![grid(y, &o.illumination, 1.0, Stroke::Solid, None)],
    );
    let y = Axis::new(with_unit("Chief ray angle at the image", "°")).include(&[0.0]);
    add(
        "Chief ray angle",
        1,
        vec![grid(y, &o.chief_angle, 1.0, Stroke::Solid, None)],
    );
    // 近軸の量は、単位も大きさも違うので 1 枚ずつ
    let one = |label: &str, unit: &str, v: &[Option<f64>]| {
        let mut p = panel(Axis::new(with_unit(label, unit)));
        p.series.push(Series::xy(
            Text::new(label),
            Tone::Index(0),
            &x,
            &ys(v, 1.0),
        ));
        p.legend = false;
        p
    };
    add(
        "First order",
        2,
        vec![
            one("Effective focal length", &o.unit, &o.effl),
            one("Working F/#", "", &o.working_fno),
            one("Total track", &o.unit, &o.total_track),
            one("Back focal length", &o.unit, &o.bfl),
            one("Paraxial magnification", "", &o.magnification),
        ],
    );
    let rows: Vec<Row> = o.worst.iter().map(|w| worst_row(o, w, &name)).collect();
    if !rows.is_empty() {
        let mut p = Panel::rows(rows);
        p.head = vec![
            Text::new("Quantity"),
            Text::new("Worst value"),
            Text::new("Position"),
            Text::new("Field"),
        ];
        views.push(View {
            label: Text::new("Worst position"),
            ..View::single(p)
        });
    }
    if views.is_empty() {
        return None;
    }
    let mut f = Figure::new(Text::new("Performance along a motion"), fx, views);
    let marked: Vec<String> = (o.at.iter().zip(&o.state))
        .filter_map(|(a, s)| Some(format!("{} ({})", s.as_ref()?, position_text(*a))))
        .collect();
    if !marked.is_empty() {
        f = f.note(Text::with("States: {}", &[&marked.join(", ")]));
    }
    if let Some(n) = o.now {
        f = f.note(Text::with("Current position: {}", &[&position_text(n.at)]));
    }
    if !o.others.is_empty() {
        f = f.note(Text::with("Also set: {}", &[&o.others.join(", ")]));
    }
    Some(f.warnings(&o.warnings))
}

pub(super) fn rule(at: f64, stroke: Stroke) -> Rule {
    Rule {
        vertical: true,
        at,
        tone: Tone::Ref,
        stroke,
    }
}

fn worst_row(o: &MotionCurveOut, w: &MotionWorst, field: &dyn Fn(usize) -> Text) -> Row {
    let (k, u) = spot_scale(&o.spot_unit);
    let (label, v, unit) = match w.quantity {
        MotionQty::Spot => ("RMS spot radius", k * w.value, u),
        MotionQty::Mtf => ("MTF", w.value, ""),
        MotionQty::Distortion => ("Distortion", w.value, "%"),
        MotionQty::Illumination => ("Relative illumination", w.value, ""),
        MotionQty::ChiefAngle => ("Chief ray angle at the image", w.value, "°"),
    };
    Row {
        more: vec![Text::raw(position_text(w.at)), field(w.field - 1)],
        ..Row::new(with_unit(label, unit), Text::raw(sig(v, 4)))
    }
}
