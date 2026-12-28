//! 読んだ処方の表（[`LensTable`]）から文書を作る。ガラスの続く面は 1 つの玉、空気中の平面はそのままの面、可変間隔は
//! id `d<番号>` の空気にして、状態ごとの値を状態に書く。作った系の近軸の値は、表に書いてある値と並べて返す

use lensbench_core::report::{image_of_object, system_data};
use lensbench_core::System;
use lensbench_project::open::{OpenSpec, Source};
use lensbench_project::Project;
use serde::Serialize;
use serde_json::{json, Map, Value};

use super::{ConicMeaning, Gap, LensTable, Num, Position, Quantity, Row};

type R<T> = Result<T, String>;

/// 作り方の選び
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// 有効径を面の開口にする（false は半直径を光線から求める）
    pub apertures: bool,
    pub conic: ConicMeaning,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            apertures: true,
            conic: ConicMeaning::Auto,
        }
    }
}

/// 表の値と、作った系の値
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    pub quantity: Quantity,
    pub value: f64,
    /// 表に書いてある値（無ければ None）
    pub stated: Option<f64>,
    /// 書いてある値とのずれが、書いてある桁の丸めと 0.2 %（F 値は 3 %）より大きい
    pub differs: bool,
}

/// 状態 1 つの確かめ
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Check {
    /// 状態の名前（状態の無い系は None）
    pub state: Option<String>,
    pub items: Vec<Item>,
    /// 像面から近軸像までの距離 [mm]
    pub paraxial_image_shift: f64,
}

/// 作った文書
#[derive(Debug, Clone)]
pub struct Built {
    pub project: Project,
    pub states: Vec<String>,
    pub checks: Vec<Check>,
    /// 確かめてほしいこと（英語の文。訳は誤りの文と同じ表）
    pub notes: Vec<String>,
}

/// 絞りの場所
enum Stop {
    /// 絞りのブロック
    Block,
    /// 玉の面
    Face,
}

const STOP_ID: &str = "STO";

/// 面の表のほかに足してほしいこと
const NEEDS: &str = "no aperture stop and no F-number found (write AS or 絞り in the row of the stop, and add a line such as: F-number 2.8)";

/// 絞りの大きさと F 値の許し（比）。F 値は、近軸の値か実光線の値かで 2 % ほど違うことがある
const F_TOL: f64 = 0.03;

/// 表から文書を作る。名前は表の題、無ければ `name`
pub fn build(t: &LensTable, name: &str, o: Options) -> R<Built> {
    let mut b = Builder {
        t,
        o,
        notes: Vec::new(),
        one_plus: false,
    };
    b.one_plus = b.conic_meaning();
    let bare =
        (t.rows.iter()).filter(|r| r.marked && r.no.is_some_and(|n| !t.aspheres.contains_key(&n)));
    let bare: Vec<String> = bare.filter_map(|r| Some(r.no?.to_string())).collect();
    if !bare.is_empty() {
        b.notes.push(format!(
            "surface {} is marked as aspheric, but has no aspheric coefficients",
            bare.join(", ")
        ));
    }
    b.project(name)
}

struct Builder<'a> {
    t: &'a LensTable,
    o: Options,
    notes: Vec<String>,
    /// 円錐係数の列は 1 + K
    one_plus: bool,
}

fn row_name(r: &Row) -> String {
    r.no.map_or("the stop row".into(), |n| format!("surface {n}"))
}

impl Builder<'_> {
    /// 円錐係数の列が 1 + K か
    fn conic_meaning(&mut self) -> bool {
        let written = || self.t.aspheres.values().filter_map(|a| a.conic);
        let any = written().next().is_some();
        match self.o.conic {
            ConicMeaning::K => false,
            ConicMeaning::OnePlusK => true,
            ConicMeaning::Auto if any && written().all(|k| k == 1.0) => {
                let n = "Every conic value is 1, so they are read as 1 + K (spheres)";
                self.notes.push(n.into());
                true
            }
            ConicMeaning::Auto => {
                if self.t.kappa && written().any(|k| k != 0.0) {
                    self.notes.push("κ is read as the conic constant K (0 is a sphere). If the formula of the patent has 1 − κ(y/r)², choose 1 + K".into());
                }
                false
            }
        }
    }

    fn surface(&mut self, r: &Row, glass: bool) -> R<Value> {
        let mut s = Map::new();
        if r.radius != 0.0 {
            s.insert("radius".into(), json!(r.radius));
        }
        if let Some(a) = r.no.and_then(|n| self.t.aspheres.get(&n)) {
            let k = a
                .conic
                .map_or(0.0, |k| if self.one_plus { k - 1.0 } else { k });
            if k != 0.0 {
                s.insert("conic".into(), json!(k));
            }
            let used = |odd: bool| {
                let l = a
                    .terms
                    .iter()
                    .filter(move |(n, v)| **v != 0.0 && (!odd || *n % 2 == 1));
                l.map(|(n, _)| *n).max()
            };
            if let Some(top) = used(false) {
                let odd = used(true).is_some();
                let limit = if odd { 8 } else { 16 };
                if top > limit {
                    return Err(format!(
                        "{}: aspheric terms up to order {top} can't be used (up to {limit} here)",
                        row_name(r)
                    ));
                }
                let step = if odd { 1 } else { 2 };
                let coef = (1..=top / step).map(|k| a.terms.get(&(k * step)).copied());
                let coef: Vec<f64> = coef.map(Option::unwrap_or_default).collect();
                s.insert("asph".into(), json!(coef));
                if odd {
                    s.insert("shape".into(), json!("odd_asphere"));
                }
            }
        }
        if let Some(d) = r.diameter {
            if self.o.apertures {
                s.insert("semi".into(), json!(d / 2.0));
                s.insert(
                    "aperture".into(),
                    json!({ "type": "circular", "max": d / 2.0 }),
                );
            }
        }
        if glass {
            let Gap::Fixed(d) = r.gap else {
                return Err(format!(
                    "{}: the thickness of the glass is missing or variable",
                    row_name(r)
                ));
            };
            s.insert("t".into(), json!(d));
            let n = r.nd.unwrap_or(1.0);
            let mut m = json!({ "n": n });
            if r.vd != 0.0 {
                m["v"] = json!(r.vd);
                if let Some(p) = r.pgf {
                    // ΔPgF は νd の基準線（K7 と F2 を通る直線）からのずれ
                    let line = 0.6438 - 0.001682 * r.vd;
                    m["dpgf"] = json!(round(p - line, 6));
                }
            }
            s.insert("medium".into(), m);
        }
        Ok(Value::Object(s))
    }

    /// 面の行からブロックの並び。絞りの置き方と、バックフォーカスで決める最後の空気の id も
    fn blocks(&mut self) -> R<(Vec<Value>, Stop, Option<String>)> {
        let rows = &self.t.rows;
        let stops = rows.iter().filter(|r| r.stop).count();
        if stops != 1 {
            return Err(match stops {
                0 => "no aperture stop found (write AS or 絞り in its row)".into(),
                n => format!("{n} rows are marked as the aperture stop"),
            });
        }
        let mut out = Vec::new();
        let mut stop = Stop::Block;
        let mut back = None;
        let mut lens: Vec<Value> = Vec::new();
        let mut lens_stop = None;
        let mut inside = false;
        for (i, r) in rows.iter().enumerate() {
            let glass = r.nd.is_some();
            if !glass && !inside {
                // 空気中の面: 絞り、フレア絞り・ダミーの面
                if r.stop {
                    out.push(json!({ "type": "stop", "id": STOP_ID }));
                    if r.radius != 0.0 {
                        return Err("the aperture stop in the air must be flat".into());
                    }
                } else {
                    let s = self.surface(r, false)?;
                    out.push(json!({ "type": "surfaces", "surfaces": [s] }));
                }
            } else {
                if r.stop {
                    lens_stop = Some(lens.len());
                }
                lens.push(self.surface(r, glass)?);
                if !glass {
                    let faces = std::mem::take(&mut lens);
                    let mut l = json!({ "type": "lens", "source": { "surfaces": faces } });
                    if let Some(k) = lens_stop.take() {
                        l["stop"] = json!(k);
                        stop = Stop::Face;
                    }
                    out.push(l);
                }
            }
            inside = glass;
            if glass {
                continue;
            }
            let last = i + 1 == rows.len();
            let (id, t) = match r.gap {
                Gap::Fixed(d) => (String::new(), d),
                Gap::Var(d) => (format!("d{d}"), 0.0),
                Gap::Back | Gap::Blank if last => {
                    back = Some("Bf".to_string());
                    ("Bf".to_string(), 0.0)
                }
                Gap::Back | Gap::Blank => {
                    return Err(format!("{}: the thickness is missing", row_name(r)))
                }
            };
            let mut air = json!({ "type": "air", "t": t });
            if !id.is_empty() {
                air["id"] = json!(id);
            }
            out.push(air);
        }
        if inside {
            return Err("the last surface has a glass after it (a row is missing?)".into());
        }
        Ok((out, stop, back))
    }

    /// 面の表のほかに足してほしいこと（絞りの行と絞りの大きさ）が両方無ければ、まとめて言う
    fn needs(&self) -> R<()> {
        let stop = self.t.rows.iter().any(|r| r.stop);
        let size = (self.t.positions.iter()).any(|p| {
            [Quantity::FNumber, Quantity::StopDiameter]
                .iter()
                .any(|q| p.values.contains_key(q))
        });
        if !stop && !size {
            return Err(NEEDS.into());
        }
        Ok(())
    }

    fn project(mut self, name: &str) -> R<Built> {
        self.needs()?;
        let (blocks, stop, back) = self.blocks()?;
        let title = match self.t.title.as_str() {
            "" => name,
            t => t,
        };
        // 状態ごとの値を求めるための系: 開口は仮
        let base = json!({
            "format": lensbench_project::PROJECT_FORMAT,
            "format_version": lensbench_project::PROJECT_FORMAT_VERSION,
            "name": title,
            "wavelengths": [{ "um": 0.4861327 }, { "um": 0.5875618 }, { "um": 0.6562725 }],
            "primary": 2,
            "aperture": { "type": "epd", "value": 1.0 },
            "fields": { "type": "angle", "points": [[0.0, 0.0]] },
            "aiming": "real",
            "blocks": blocks,
        });
        let positions = &self.t.positions;
        let mut made = Vec::new();
        for (i, p) in positions.iter().enumerate() {
            made.push(self.place(&base, p, i, back.as_deref())?);
        }
        self.apertures(&mut made, &stop)?;
        self.fields(&mut made);
        self.finish(base, made)
    }

    /// 状態の可変間隔・バックフォーカス・物体距離を当てた値
    fn place(&mut self, base: &Value, p: &Position, i: usize, back: Option<&str>) -> R<Made> {
        let mut set = Map::new();
        for r in &self.t.rows {
            if let Gap::Var(d) = r.gap {
                let Some(v) = p.gaps.get(&d) else {
                    return Err(format!(
                        "the variable space d{d} has no value for position {}",
                        i + 1
                    ));
                };
                if !v.is_finite() {
                    return Err(format!("the variable space d{d} is infinite"));
                }
                set.insert(format!("d{d}"), json!({ "t": v }));
            }
        }
        let of = |q: Quantity| p.values.get(&q).map(|n| n.v);
        let mut object = of(Quantity::ObjectDistance)
            .or(self.t.object)
            .filter(|d| d.is_finite());
        let mut m = Made {
            set,
            system: Map::new(),
            sys: None,
            position: p.clone(),
        };
        if let Some(id) = back {
            // 近軸像の位置に置くのは、値が書いていないときだけ（物体距離が決まった後）
            let t = of(Quantity::BackFocus).unwrap_or(0.0);
            m.set.insert(id.into(), json!({ "t": t }));
        }
        if let (None, Some(l)) = (
            object,
            of(Quantity::ObjectToImage).filter(|l| l.is_finite()),
        ) {
            let track = system_data(&m.system(base)?).totr;
            object = Some(match (back, of(Quantity::BackFocus)) {
                (Some(_), None) => self.with_back(&m, base, l - track)?,
                _ => l - track,
            });
        }
        // 物体距離に ∞ と書いてあれば、倍率があっても無限遠
        let far = of(Quantity::ObjectDistance).is_some();
        let beta = of(Quantity::Magnification).filter(|b| *b != 0.0 && !far);
        if let (None, Some(b)) = (object, beta) {
            // 倍率だけ書いてある近距離: 前側焦点から f/|β| の物体
            let s = m.system(base)?;
            let c = lensbench_core::report::cardinal(&s, s.primary);
            object = Some((c.efl / b).abs() - c.ffl);
            let n = "The object distance of a close position is computed from its magnification";
            self.note(n);
        }
        if let Some(d) = object {
            if d <= 0.0 {
                return Err(format!("position {}: the object distance is {d}", i + 1));
            }
            m.system.insert("object_distance".into(), json!(d));
        }
        if let (Some(id), None) = (back, of(Quantity::BackFocus)) {
            let s = m.system(base)?;
            let t = image_of_object(&s, s.primary, s.image());
            if !t.is_finite() {
                return Err("the back focus can't be computed (the light after the last surface is parallel)".into());
            }
            m.set.insert(id.into(), json!({ "t": t }));
            self.note("The image plane is at the paraxial image (the table has no back focus)");
        }
        m.sys = Some(m.system(base)?);
        Ok(m)
    }

    /// 物体から像までが、最後の面までの長さのほかに `rest` のとき、バックフォーカス（近軸像の位置）を除いた物体距離。
    /// 倍率が 1 倍より小さい方の解
    fn with_back(&self, m: &Made, base: &Value, rest: f64) -> R<f64> {
        let mut at = Made {
            set: m.set.clone(),
            system: m.system.clone(),
            sys: None,
            position: m.position.clone(),
        };
        let mut d = rest;
        for _ in 0..200 {
            at.system.insert("object_distance".into(), json!(d));
            let s = at.system(base)?;
            let next = rest - image_of_object(&s, s.primary, s.image());
            if !(next.is_finite() && next > 0.0) {
                break;
            }
            if (next - d).abs() <= 1e-10 * rest {
                return Ok(next);
            }
            d = next;
        }
        Err("the object distance can't be found from the object to image distance (add the back focus or the object distance)".into())
    }

    fn note(&mut self, n: &str) {
        if !self.notes.iter().any(|x| x == n) {
            self.notes.push(n.into());
        }
    }

    /// 状態ごとの絞りの半径。表の絞り径、F 値（無限遠の状態。近距離は、対応する無限遠の状態と同じ絞り）、面の表の
    /// 絞りの行の有効径の順に使う。絞りのブロックは半径、玉の面の絞りは入射瞳径で書く
    fn apertures(&mut self, made: &mut [Made], stop: &Stop) -> R<()> {
        let row = self.t.rows.iter().find(|r| r.stop).and_then(|r| r.diameter);
        let far: Vec<usize> = (0..made.len()).filter(|&i| made[i].infinite()).collect();
        let mut semi: Vec<Option<f64>> = Vec::new();
        for m in made.iter() {
            let of = |q: Quantity| m.position.values.get(&q).map(|n| n.v);
            let s = m.sys.as_ref().expect("placed");
            let from_f = of(Quantity::FNumber).filter(|f| *f > 0.0 && f.is_finite());
            semi.push(match of(Quantity::StopDiameter) {
                Some(d) if d > 0.0 && d.is_finite() => Some(d / 2.0),
                _ if m.infinite() || far.is_empty() => from_f.map(|f| stop_semi(s, f)),
                _ => None,
            });
        }
        let known = semi.clone();
        self.other_stop(made, &known, row);
        let near = made.len() - far.len();
        let mut k = 0;
        for i in 0..made.len() {
            if made[i].infinite() {
                continue;
            }
            // 近距離の状態 k: 数が同じなら無限遠の k 番目、違えば前にある無限遠の状態
            let mate = if near == far.len() {
                far.get(k).copied()
            } else {
                far.iter().rev().find(|&&j| j < i).or(far.first()).copied()
            };
            k += 1;
            semi[i] = semi[i].or(mate.and_then(|j| known[j]));
        }
        let first = semi.iter().flatten().next().copied();
        let fallback = row.map(|d| d / 2.0).or(first);
        for (m, r) in made.iter_mut().zip(semi) {
            let Some(r) = r.or(fallback) else {
                return Err("the F-number is missing (add a line such as: F-number 2.8, or the diameter of the stop in its row)".into());
            };
            match stop {
                Stop::Block => {
                    m.set.insert(STOP_ID.into(), json!({ "semi": r }));
                    m.system
                        .insert("aperture".into(), json!({ "type": "float" }));
                }
                Stop::Face => {
                    let s = m.sys.as_ref().expect("placed");
                    // 絞りの半径 r を通る近軸光線の、入射瞳での高さ
                    let epd = s.paraxial().epd * r / stop_height(s);
                    m.system
                        .insert("aperture".into(), json!({ "type": "epd", "value": epd }));
                }
            }
        }
        Ok(())
    }

    /// F 値から決めた絞りの直径が、絞りの行に書いてある径 row のどの状態とも合わなければ言う（F 値の確かめは、F 値から
    /// 決めた絞りではいつも合う）
    fn other_stop(&mut self, made: &[Made], semi: &[Option<f64>], row: Option<f64>) {
        let from_f = (made.iter().zip(semi)).filter(|(m, _)| {
            let d = m.position.values.get(&Quantity::StopDiameter);
            !d.is_some_and(|d| d.v > 0.0 && d.v.is_finite())
        });
        let d: Vec<f64> = from_f.filter_map(|(_, r)| Some(2.0 * (*r)?)).collect();
        let Some(row) =
            row.filter(|r| !d.is_empty() && d.iter().all(|d| (d / r - 1.0).abs() > F_TOL))
        else {
            return;
        };
        let mut used: Vec<String> = d.iter().map(|d| round(*d, 2).to_string()).collect();
        used.dedup();
        self.notes.push(format!(
            "The stop diameter is {} mm, from the F-number (the stop row of the table has {row} mm)",
            used.join(", ")
        ));
    }

    /// 視野: 像高があれば実像高、無ければ半画角（全部の状態が無限遠のとき）、どちらも無ければ軸上だけ
    fn fields(&mut self, made: &mut [Made]) {
        let all = |q: Quantity| -> Option<Vec<f64>> {
            let first = made.iter().find_map(|m| m.position.values.get(&q))?.v;
            let v = made.iter().map(|m| {
                let v = m.position.values.get(&q);
                v.map_or(first, |n| n.v)
            });
            Some(v.collect()).filter(|v: &Vec<f64>| v.iter().all(|x| *x > 0.0 && x.is_finite()))
        };
        let height = all(Quantity::ImageHeight);
        let angle = all(Quantity::HalfAngle).filter(|_| made.iter().all(Made::infinite));
        let (kind, v) = match (height, angle) {
            (Some(h), _) => ("real_image_height", h),
            (None, Some(a)) => ("angle", a),
            _ => {
                self.note("Only the axis is in the fields (the table has no image height)");
                return;
            }
        };
        for (m, y) in made.iter_mut().zip(v) {
            let points = [0.0, 0.5, 0.7, 1.0].map(|k| [0.0, round(k * y, 6)]);
            m.system
                .insert("fields".into(), json!({ "type": kind, "points": points }));
        }
    }

    /// 1 つ目の状態の値を文書に、ほかの状態は違う値だけを状態に書く
    fn finish(self, mut base: Value, made: Vec<Made>) -> R<Built> {
        let first = &made[0];
        write(&mut base, &first.set, &first.system);
        let names = names(&made);
        if made.len() > 1 {
            let states: Vec<Value> = (made.iter().zip(&names))
                .map(|(m, name)| {
                    let differ = |a: &Map<String, Value>, b: &Map<String, Value>| {
                        let l = a.iter().filter(|(k, v)| b.get(*k) != Some(v));
                        l.map(|(k, v)| (k.clone(), v.clone()))
                            .collect::<Map<_, _>>()
                    };
                    let mut system = differ(&m.system, &first.system);
                    if m.infinite() && !first.infinite() {
                        system.insert("object_distance".into(), Value::Null);
                    }
                    json!({ "name": name, "set": differ(&m.set, &first.set), "system": system })
                })
                .collect();
            base["states"] = json!(states);
        }
        let project = crate::doc_open::open(&base, std::path::Path::new(""))?;
        let states: Vec<String> = match made.len() {
            1 => Vec::new(),
            _ => names,
        };
        let source = Source::Project {
            path: "table.json".into(),
            text: serde_json::to_string(&project).map_err(|e| e.to_string())?,
            project: Box::new(project.clone()),
            cache: Default::default(),
        };
        let mut checks = Vec::new();
        for (i, m) in made.iter().enumerate() {
            let state = states.get(i);
            let spec = OpenSpec {
                cfg: 1,
                state: state.map(String::as_str),
                ..Default::default()
            };
            let s = source.open(&spec).map_err(|e| e.to_string())?.system;
            checks.push(check(&s, m, state.cloned()));
        }
        Ok(Built {
            project,
            states,
            checks,
            notes: self.notes,
        })
    }
}

/// 状態 1 つの、文書に当てる値
struct Made {
    set: Map<String, Value>,
    system: Map<String, Value>,
    /// 可変間隔と物体距離を当てた系（開口は仮）
    sys: Option<System>,
    position: Position,
}

impl Made {
    fn infinite(&self) -> bool {
        !self.system.contains_key("object_distance")
    }

    fn system(&self, base: &Value) -> R<System> {
        let mut v = base.clone();
        write(&mut v, &self.set, &self.system);
        let p = Project::from_json(&v.to_string())?;
        let env = lensbench_project::Env::in_dir(std::path::Path::new(""), &[], None);
        let x = lensbench_project::expand(&p, &env, &Default::default());
        Ok(x.map_err(|e| e.to_string())?.system)
    }
}

/// 値を文書の JSON の基本の値に書く
fn write(v: &mut Value, set: &Map<String, Value>, system: &Map<String, Value>) {
    for b in v["blocks"].as_array_mut().into_iter().flatten() {
        let id = b["id"].as_str().unwrap_or_default().to_string();
        for (k, x) in set
            .get(&id)
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            b[k] = x.clone();
        }
    }
    for (k, x) in system {
        v[k] = x.clone();
    }
}

/// 入射瞳の縁を通る近軸光線の、絞りでの高さ
fn stop_height(s: &System) -> f64 {
    s.paraxial().marginal.0[s.stop()].abs()
}

/// F 値 f の近軸の絞りの半径（無限遠は焦点距離 ÷ 入射瞳径、有限は像側の作動 F 値）
fn stop_semi(s: &System, f: f64) -> f64 {
    let p = s.paraxial();
    let now = if s.infinite() {
        p.efl.abs() / p.epd
    } else {
        p.wfno
    };
    stop_height(s) * now / f
}

fn round(v: f64, places: i32) -> f64 {
    let k = 10f64.powi(places);
    (v * k).round() / k
}

/// 状態の名前: 列の題、無ければ焦点距離（ズーム）と物体距離
fn names(made: &[Made]) -> Vec<String> {
    let efl: Vec<f64> = (made.iter())
        .map(|m| m.sys.as_ref().map_or(0.0, |s| s.paraxial().efl))
        .collect();
    // 近距離では焦点距離も変わるので、比べるのは無限遠の状態
    let far: Vec<f64> = (made.iter().zip(&efl))
        .filter(|(m, _)| m.infinite())
        .map(|x| *x.1)
        .collect();
    let zoom = far.iter().any(|f| (f / far[0] - 1.0).abs() > 0.01);
    let mut out: Vec<String> = Vec::new();
    for (m, f) in made.iter().zip(&efl) {
        let distance = match m.system.get("object_distance").and_then(Value::as_f64) {
            None => "inf".to_string(),
            Some(d) => format!("{} mm", round(d, 1)),
        };
        let name = match m.position.title.as_str() {
            "" if zoom => format!("f{} {distance}", round(*f, 1)),
            "" => distance,
            t => t.to_string(),
        };
        let free = std::iter::once(name.clone())
            .chain((2..).map(|k| format!("{name} ({k})")))
            .find(|x| !out.contains(x));
        out.push(free.expect("a free name"));
    }
    out
}

/// 作った系の近軸の値と、表に書いてある値
fn check(s: &System, m: &Made, state: Option<String>) -> Check {
    let d = system_data(s);
    let at = |q: Quantity| m.position.values.get(&q).copied();
    let mut items = Vec::new();
    let mut add = |quantity: Quantity, value: f64, stated: Option<Num>| {
        let stated = stated.filter(|n| n.v.is_finite());
        let differs = stated.is_some_and(|n| {
            let ratio = match quantity {
                Quantity::FNumber => F_TOL,
                _ => 0.002,
            };
            let tol = (ratio * n.v.abs()).max(0.51 * n.unit);
            (value.abs() - n.v.abs()).abs() > tol
        });
        items.push(Item {
            quantity,
            value,
            stated: stated.map(|n| n.v),
            differs,
        });
    };
    add(Quantity::FocalLength, d.effl, at(Quantity::FocalLength));
    if m.infinite() {
        let f = d.effl.abs() / d.epdi;
        add(Quantity::FNumber, f, at(Quantity::FNumber));
    }
    add(Quantity::TotalLength, d.totr, at(Quantity::TotalLength));
    if !m.infinite() {
        add(Quantity::Magnification, d.pmag, at(Quantity::Magnification));
        let whole = s.surfaces[0].t + d.totr;
        add(Quantity::ObjectToImage, whole, at(Quantity::ObjectToImage));
    }
    Check {
        state,
        items,
        paraxial_image_shift: image_of_object(s, s.primary, s.image()),
    }
}
