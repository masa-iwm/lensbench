//! 公差のパネルのレンズの表と群の表。システムのレンズ・群を全部並べ（足さなくてよい）、書いていないセルには今当たっている
//! 値を薄く出す。書いた行だけを設定（`lenses`・`groups`）に入れる

use std::ops::RangeInclusive;

use lensbench_design::montecarlo::LensTol;
use lensbench_design::tol_spec::{Face, TolSpec};
use lensbench_design::tolerance::{read_spec, LensDefaults, LensGeom, ALL};
use lensbench_project::surface_view::{LensView, UnitView};
use serde_json::{json, Value};

use super::sheets::exact;
use super::{preset_label, GroupRow, TolPanel, PRESETS};
use crate::tol_catalog::{num_val, FIELDS};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::sheet::{Cell, Sheet};

/// くさびの面の鍵と表示名
const FACES: [(&str, &str); 2] = [
    ("back", lensbench_gui_base::i18n::n_("Back face")),
    ("front", lensbench_gui_base::i18n::n_("Front face")),
];

/// レンズごとの公差の上書き（空の欄は書かない = 既定のまま）。名前が [`ALL`] の行は全部のレンズ
/// （組は設定の `preset` に持つ）
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct LensRow {
    pub name: String,
    /// 組の名前（"none" は公差なし）
    pub preset: String,
    /// 項目の値（[`FIELDS`] の順）
    pub fields: [String; 9],
    /// くさびの面（"back"・"front"）
    pub face: String,
}

impl LensRow {
    /// 設定の JSON（何も書いていなければ None）
    pub(super) fn to_json(&self) -> Result<Option<Value>, String> {
        let mut o = serde_json::Map::new();
        for ((k, l, _), t) in FIELDS.iter().zip(&self.fields) {
            let what = format!("{} {}", self.name, tr(l));
            if let Some(x) = lensbench_gui_base::num::parse_num(t, &what)? {
                o.insert(k.to_string(), num_val(x));
            }
        }
        if !self.face.is_empty() {
            o.insert("wedge_face".into(), json!(self.face));
        }
        Ok(match (o.is_empty(), self.preset.as_str()) {
            (true, "") => None,
            (true, "none") => Some(Value::Null),
            (true, p) => Some(json!(p)),
            (false, "") => Some(Value::Object(o)),
            (false, p) => {
                o.insert("preset".into(), json!(p));
                Some(Value::Object(o))
            }
        })
    }

    /// 設定の JSON から（数は丸めない）。欄で書けない形なら None（そのまま残す）
    pub(super) fn from_json(name: &str, v: &Value) -> Option<LensRow> {
        let mut r = LensRow {
            name: name.into(),
            ..Default::default()
        };
        match v {
            Value::Null => r.preset = "none".into(),
            Value::String(s) => r.preset = s.clone(),
            Value::Object(o) => {
                for (k, x) in o {
                    match k.as_str() {
                        "preset" => r.preset = x.as_str()?.into(),
                        "wedge_face" => r.face = x.as_str()?.into(),
                        _ => {
                            let i = FIELDS.iter().position(|f| f.0 == k)?;
                            r.fields[i] = exact(x.as_f64()?);
                        }
                    }
                }
            }
            _ => return None,
        }
        Some(r)
    }
}

/// 並べる名前（システムにあるもの）と、書いた行のうちそこに無いもの
struct Names {
    listed: Vec<String>,
    /// 書いた行ごとの、当たるものの名前（行の順）
    keys: Vec<String>,
    /// 書いた行の番号
    extra: Vec<usize>,
}

impl Names {
    fn new(listed: Vec<String>, keys: Vec<String>) -> Names {
        let extra = (0..keys.len())
            .filter(|&i| !listed.contains(&keys[i]))
            .collect();
        Names {
            listed,
            keys,
            extra,
        }
    }
    fn len(&self) -> usize {
        self.listed.len() + self.extra.len()
    }
    /// 表の行 row の、書いた行の番号（まだ書いていなければ None）
    fn at(&self, row: usize) -> Option<usize> {
        match self.listed.get(row) {
            Some(n) => self.keys.iter().position(|x| x == n),
            None => self.extra.get(row - self.listed.len()).copied(),
        }
    }
    fn is_extra(&self, row: usize) -> bool {
        row >= self.listed.len()
    }
    /// 表の行 rows に当たる、書いた行の番号（大きい順。消すとき）
    fn written(&self, rows: RangeInclusive<usize>) -> Vec<usize> {
        let mut v: Vec<usize> = rows.filter_map(|r| self.at(r)).collect();
        v.sort_unstable_by(|a, b| b.cmp(a));
        v
    }
}

/// 書いた行ごとの、当たるレンズの名前。lens1 … の名前で書いた行は、そのレンズの行に出す（同じレンズの行が別にあれば、
/// 書いた名前のまま下に並べて注意を付ける）
fn lens_keys(rows: &[LensRow], units: &[UnitView]) -> Vec<String> {
    let key = |r: &LensRow| {
        let hit = lenses(units).find(|(_, l)| l.aliases.contains(&r.name));
        let other = |u: &UnitView, l: &LensView| {
            let same = |q: &LensRow| q.name == u.name || l.aliases.contains(&q.name);
            rows.iter().any(|q| q.name != r.name && same(q))
        };
        hit.filter(|(u, l)| !other(u, l))
            .map_or(&r.name, |(u, _)| &u.name)
            .clone()
    };
    rows.iter().map(key).collect()
}

/// レンズの公差の表
pub(super) struct LensSheet<'a> {
    rows: &'a mut Vec<LensRow>,
    set: &'a mut std::collections::BTreeMap<String, String>,
    units: &'a [UnitView],
    names: Names,
    /// 書いていない項目の値の元（設定が読めなければ None）
    spec: Option<TolSpec>,
}

impl<'a> LensSheet<'a> {
    pub(super) fn new(p: &'a mut TolPanel, units: &'a [UnitView]) -> LensSheet<'a> {
        let listed = std::iter::once(ALL.to_string())
            .chain(lenses(units).map(|(u, _)| u.name.clone()))
            .collect();
        let names = Names::new(listed, lens_keys(&p.lenses, units));
        let mut s = LensSheet {
            spec: None,
            rows: &mut p.lenses,
            set: &mut p.set,
            units,
            names,
        };
        // メーカーの公差は、欄で書けない読んだままの値（extra）もある
        let cat = match crate::tol_catalog::to_json(&p.catalog_tols) {
            Ok(Some(v)) => Some(v),
            _ => p.extra.get("catalog_tols").cloned(),
        };
        s.read(cat);
        s
    }

    fn read(&mut self, catalog_tols: Option<Value>) {
        let mut v = json!({});
        for k in ["preset", "wedge_face"] {
            if let Some(x) = self.set.get(k).filter(|x| !x.is_empty()) {
                v[k] = json!(x);
            }
        }
        v["catalog"] = json!(super::fields::DESC.on(self.set, "catalog"));
        if let Some(c) = catalog_tols {
            v["catalog_tols"] = c;
        }
        let all = self.rows.iter().find(|r| r.name == ALL);
        if let Some(Ok(Some(x))) = all.map(LensRow::to_json) {
            v["lenses"] = json!({ ALL: x });
        }
        self.spec = read_spec(&v).ok();
    }

    fn at(&self, row: usize) -> Option<&LensRow> {
        self.rows.get(self.names.at(row)?)
    }

    /// 行 row で項目を書かないときの値
    fn base(&self, row: usize) -> Option<LensTol> {
        let spec = self.spec.as_ref()?;
        let written = self.at(row).map_or("", |r| r.preset.as_str());
        if row == 0 {
            return Some(LensTol {
                wedge_first: spec.wedge_face == Face::Front,
                ..LensTol::preset(&spec.preset).ok()?
            });
        }
        let d = LensDefaults::new(spec).ok()?;
        if !written.is_empty() {
            return lensbench_design::tol_spec::preset(written, d.base).ok();
        }
        let l = lenses(self.units).nth(row - 1).map(|x| x.1);
        let g = l.map_or(LensGeom::UNKNOWN, |l| LensGeom {
            dia: l.dia.unwrap_or(f64::NAN),
            efl: l.efl.unwrap_or(f64::NAN),
            glasses: l.glasses,
        });
        d.of(l.and_then(|l| l.vendor.as_deref()), g).ok()
    }
}

/// 公差のレンズ（システムの順）
pub(super) fn lenses(units: &[UnitView]) -> impl Iterator<Item = (&UnitView, &LensView)> {
    units.iter().filter_map(|u| Some((u, u.lens.as_ref()?)))
}

fn field(t: &LensTol, i: usize) -> f64 {
    [
        t.radius_rel,
        t.focal_rel,
        t.thickness,
        t.wedge,
        t.dn,
        t.disp,
        t.decenter,
        t.tilt,
        t.space,
    ][i]
}

/// 薄く出す値の字（有効数字 4 桁。指数で書くと、狭い列で「5.0…」と切れて違う値に見える）
fn short(x: f64) -> String {
    exact(format!("{x:.3e}").parse().unwrap_or(x))
}

/// 組・面の選択肢のセル（空なら hint を薄く出す）
fn choice(key: &str, all: &[(&'static str, &'static str)], hint: &str) -> Cell {
    let items = all
        .iter()
        .map(|x| (x.0.to_string(), tr(x.1).to_string()))
        .collect();
    let shown = all.iter().find(|x| x.0 == key).map_or(key, |x| tr(x.1));
    Cell::list(key, items, false).shown(shown).hint(hint)
}

impl Sheet for LensSheet<'_> {
    fn rows(&self) -> usize {
        self.names.len()
    }
    fn cols(&self) -> usize {
        3 + FIELDS.len()
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        match col {
            0 => tr("Lens").into(),
            1 => tr("Set").into(),
            c if c - 2 < FIELDS.len() => {
                let (_, l, u) = FIELDS[c - 2];
                match u {
                    "" => tr(l).into(),
                    u => format!("{} [{}]", tr(l), tr(u)),
                }
            }
            _ => tr("Wedge face").into(),
        }
    }
    fn width(&self, col: usize) -> f32 {
        match col {
            0 => 100.0,
            1 => 90.0,
            _ => 76.0,
        }
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let r = self.at(row);
        if col == 0 {
            if row == 0 {
                return Cell::text(ALL)
                    .shown(tr("All lenses"))
                    .ro(Some(String::new()))
                    .tip(tr("Values here apply to every lens. Catalog lenses keep their catalog radius, focal length, thickness and wedge tolerances unless \"Catalog tolerances\" is off"));
            }
            let name = match self.names.listed.get(row) {
                Some(n) => n.clone(),
                None => r.map(|r| r.name.clone()).unwrap_or_default(),
            };
            let c = Cell::text(name).ro(Some(String::new()));
            let twin = |r: &LensRow| lenses(self.units).any(|(_, l)| l.aliases.contains(&r.name));
            return match r.filter(|_| self.names.is_extra(row) && !self.units.is_empty()) {
                Some(r) if twin(r) => c.warn(tr(
                    "Another row also sets this lens. Delete one of the rows",
                )),
                Some(_) => c.warn(tr(
                    "The system has no lens with this name, so the row has no effect",
                )),
                None => c,
            };
        }
        if col == 1 {
            let sets = &PRESETS[..4];
            if row == 0 {
                let set = self.set.get("preset").map_or("", String::as_str);
                return choice(set, sets, preset_label("commercial"));
            }
            return choice(r.map_or("", |r| r.preset.as_str()), sets, tr("Default"));
        }
        let base = self.base(row);
        if let Some(i) = Some(col - 2).filter(|i| *i < FIELDS.len()) {
            let hint = base.map(|b| short(field(&b, i)));
            return Cell::num(r.map_or("", |r| r.fields[i].as_str()))
                .hint(hint.unwrap_or_default())
                .tip(tr("± (0: no tolerance, empty: the value shown in gray)"));
        }
        let hint = base.map_or("", |b| tr(FACES[usize::from(b.wedge_first)].1));
        choice(r.map_or("", |r| r.face.as_str()), &FACES, hint)
    }
    fn set(&mut self, row: usize, col: usize, text: &str) -> Result<(), String> {
        let t = text.trim();
        match col {
            0 => return Err(String::new()),
            1 if !t.is_empty() && !PRESETS[..4].iter().any(|x| x.0 == t) => {
                return Err(trf("No set {}", &[&t]));
            }
            1 if row == 0 => {
                match t {
                    "" => self.set.remove("preset"),
                    t => self.set.insert("preset".into(), t.into()),
                };
                return Ok(());
            }
            c if c >= 2 + FIELDS.len() => {
                if !t.is_empty() && !FACES.iter().any(|x| x.0 == t) {
                    return Err(trf("No set {}", &[&t]));
                }
            }
            1 => {}
            c => {
                let x = lensbench_gui_base::num::parse_num(t, &self.header(c, None))?;
                if x.is_some_and(|x| x < 0.0) {
                    return Err(tr("A tolerance is 0 or more").into());
                }
            }
        }
        let i = match self.names.at(row) {
            Some(i) => i,
            None if t.is_empty() => return Ok(()),
            None => {
                let name = self.names.listed[row].clone();
                self.names.keys.push(name.clone());
                self.rows.push(LensRow {
                    name,
                    ..Default::default()
                });
                self.rows.len() - 1
            }
        };
        let r = &mut self.rows[i];
        match col {
            1 => r.preset = t.into(),
            c if c < 2 + FIELDS.len() => r.fields[c - 2] = t.into(),
            _ => r.face = t.into(),
        }
        Ok(())
    }
    fn key_col(&self) -> Option<usize> {
        Some(0)
    }
    fn can_insert(&self) -> bool {
        false
    }
    fn can_remove(&self, row: usize) -> bool {
        self.names.is_extra(row)
    }
    /// 決まった行は書いた値を消し（Delete で空にするのと同じ）、足した行は行ごと消す
    fn remove(&mut self, rows: RangeInclusive<usize>) -> Result<(), String> {
        if rows.contains(&0) {
            self.set.remove("preset");
        }
        for i in self.names.written(rows) {
            self.rows.remove(i);
        }
        let listed = std::mem::take(&mut self.names.listed);
        self.names = Names::new(listed, lens_keys(self.rows, self.units));
        Ok(())
    }
}

/// 群・ブロックの公差の表
pub(super) struct GroupSheet<'a> {
    rows: &'a mut Vec<GroupRow>,
    units: &'a [UnitView],
    names: Names,
}

impl<'a> GroupSheet<'a> {
    pub(super) fn new(rows: &'a mut Vec<GroupRow>, units: &'a [UnitView]) -> GroupSheet<'a> {
        // レンズ 1 つのブロックはレンズの表で足りるので、足したときだけ並べる
        let listed = (units.iter())
            .filter(|u| !u.auto && u.lens.is_none())
            .map(|u| u.name.clone())
            .collect();
        let names = Names::new(listed, rows.iter().map(|r| r.name.clone()).collect());
        GroupSheet { rows, units, names }
    }
}

impl Sheet for GroupSheet<'_> {
    fn rows(&self) -> usize {
        self.names.len()
    }
    fn cols(&self) -> usize {
        4
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        match col {
            0 => tr("Name").into(),
            1 => format!("{} [mm]", tr("Decenter")),
            2 => format!("{} [°]", tr("Tilt")),
            _ => format!("{} [mm]", tr("Shift")),
        }
    }
    fn width(&self, col: usize) -> f32 {
        [100.0, 90.0, 84.0, 84.0][col]
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let i = self.names.at(row);
        let r = i.and_then(|i| self.rows.get(i));
        let v = |f: fn(&GroupRow) -> &String| r.map_or("", |r| f(r).as_str());
        match col {
            0 => {
                let listed = self.names.listed.get(row).map(String::as_str);
                let name = listed.unwrap_or(v(|r| &r.name));
                let c = Cell::text(name).ro(Some(String::new()));
                let known = self.units.iter().any(|u| !u.auto && u.name == name);
                match known || self.units.is_empty() {
                    true => c,
                    false => c.warn(tr(
                        "The system has no group or element with this name, so the row has no effect",
                    )),
                }
            }
            1 => Cell::num(v(|r| &r.decenter)).hint("0"),
            2 => Cell::num(v(|r| &r.tilt)).hint("0"),
            _ => Cell::num(v(|r| &r.shift)).hint("0"),
        }
    }
    fn set(&mut self, row: usize, col: usize, text: &str) -> Result<(), String> {
        let t = text.trim();
        if col == 0 {
            return Err(String::new());
        }
        let x = lensbench_gui_base::num::parse_num(t, &self.header(col, None))?;
        if x.is_some_and(|x| x < 0.0) {
            return Err(tr("A tolerance is 0 or more").into());
        }
        let i = match self.names.at(row) {
            Some(i) => i,
            None if t.is_empty() => return Ok(()),
            None => {
                let name = self.names.listed[row].clone();
                self.names.keys.push(name.clone());
                self.rows.push(GroupRow {
                    name,
                    ..Default::default()
                });
                self.rows.len() - 1
            }
        };
        let g = &mut self.rows[i];
        *[&mut g.decenter, &mut g.tilt, &mut g.shift][col - 1] = t.into();
        Ok(())
    }
    fn key_col(&self) -> Option<usize> {
        Some(0)
    }
    fn can_insert(&self) -> bool {
        false
    }
    fn can_remove(&self, row: usize) -> bool {
        self.names.is_extra(row)
    }
    /// 決まった行は書いた値を消し（Delete で空にするのと同じ）、足した行は行ごと消す
    fn remove(&mut self, rows: RangeInclusive<usize>) -> Result<(), String> {
        for i in self.names.written(rows) {
            self.rows.remove(i);
        }
        let listed = std::mem::take(&mut self.names.listed);
        self.names = Names::new(listed, self.rows.iter().map(|r| r.name.clone()).collect());
        Ok(())
    }
}
