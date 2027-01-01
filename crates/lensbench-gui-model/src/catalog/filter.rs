//! 品とガラスの一覧の絞り込み・並べ替えと、種類の選択肢

use lensbench_catalog::spec::SpecFilter;
use lensbench_core::text::fmt_num;
use lensbench_gui_base::i18n::{n_, tr, trf};
use lensbench_gui_base::parts::{FitFilter, FitMode, LensFilter, LensSort, Range, Sign};
use serde_json::Value;

use super::rows::{fits_hold, spec_text, GlassRow, LensRow, RowKind};
use super::{category_label, CATEGORIES};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct GlassFilter {
    pub text: String,
    pub catalog: String,
    pub nd: Range,
    pub vd: Range,
}

/// 一覧にある品の種類（種類の選択肢。[`super::List::lens_meta`] で一覧が変わったときだけ作る）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KindChoices {
    /// 光学素子の種類・機構部品の種類（[`CATEGORIES`] の順）
    pub optics: Vec<&'static str>,
    pub mech: Vec<&'static str>,
    /// 機構部品があるか
    pub has_mech: bool,
    /// カメラの品のマウント（名前の順）
    pub mounts: Vec<String>,
}

impl KindChoices {
    /// 種類の札（すべて・光学素子・その種類・機構部品・その種類）。一覧にある種類だけ
    pub fn chips(&self) -> Vec<KindChip> {
        let chip = |category, group, label| KindChip {
            label,
            category,
            group,
        };
        let mut v = vec![chip(None, None, tr("All"))];
        for (mech, all, kinds) in [
            (false, tr("Optics (all)"), &self.optics),
            (true, tr("Mechanics (all)"), &self.mech),
        ] {
            if self.has_mech {
                v.push(chip(None, Some(mech), all));
            }
            v.extend((kinds.iter()).map(|&k| chip(Some(k), None, category_label(k).unwrap_or(k))));
        }
        v
    }

    pub fn of(rows: &[LensRow]) -> Self {
        let kinds = |mech: bool| {
            CATEGORIES
                .iter()
                .map(|(k, _)| *k)
                .filter(|k| {
                    rows.iter()
                        .any(|l| l.category == *k && (l.kind == RowKind::Mech) == mech)
                })
                .collect()
        };
        let mounts: std::collections::BTreeSet<&str> = (rows.iter())
            .filter_map(|r| camera_spec(r, "mount").as_str())
            .collect();
        KindChoices {
            mounts: mounts.into_iter().map(str::to_string).collect(),
            optics: kinds(false),
            mech: kinds(true),
            has_mech: rows.iter().any(|l| l.kind == RowKind::Mech),
        }
    }
}

/// 仕様の条件を読む（読めない条件は誤りの文に）
pub fn parse_spec_filters(q: &str) -> Result<Vec<SpecFilter>, String> {
    q.split_whitespace().map(SpecFilter::parse).collect()
}

/// カメラの行の仕様 name（カメラでなければ・無ければ null。ほかの種類の品の同じ名前の仕様には当てない）
fn camera_spec<'a>(r: &'a LensRow, name: &str) -> &'a Value {
    match r.kind {
        RowKind::Camera => &r.raw["specs"][name],
        _ => &Value::Null,
    }
}

pub fn filter_lenses(rows: &[LensRow], q: &LensFilter, sort: LensSort, desc: bool) -> Vec<usize> {
    // 読めない仕様の条件は無視する（欄の横に誤りを出す）
    let specs = parse_spec_filters(&q.spec).unwrap_or_default();
    // 「負」を選んだ範囲を 45〜55 のように符号なしで打てば、大きさで比べる
    let size =
        q.sign == Sign::Negative && [q.efl.min, q.efl.max].iter().flatten().all(|x| *x >= 0.0);
    // 検索語は 1 度だけ小文字に。行の文字列は安い条件を通った行だけ、検索語があるときだけ作る
    let words: Vec<String> = q.text.split_whitespace().map(str::to_lowercase).collect();
    let mut v: Vec<usize> = (0..rows.len())
        .filter(|&i| {
            let r = &rows[i];
            (q.vendor.is_empty() || r.vendor == q.vendor)
                && q.category.as_ref().is_none_or(|c| &r.category == c)
                && q.efl.contains(if size { r.efl.abs() } else { r.efl })
                && q.diameter.contains(r.diameter)
                && match q.sign {
                    Sign::Any => true,
                    Sign::Positive => r.efl > 0.0,
                    Sign::Negative => r.efl < 0.0,
                }
                && match q.pieces {
                    0 => true,
                    3 => r.pieces >= 3,
                    n => r.pieces == n,
                }
                && (!q.aspheric || r.aspheric)
                && q.kind_group.is_none_or(|m| (r.kind == RowKind::Mech) == m)
                && q.fit.as_ref().is_none_or(|f| match f.mode {
                    FitMode::MechFor => {
                        r.kind == RowKind::Mech && lensbench_catalog::spec::fits_row(&r.raw, f.d)
                    }
                    FitMode::OpticsFor => {
                        r.kind != RowKind::Mech
                            && r.diameter.is_finite()
                            && fits_hold(f.d, f.max, r.diameter)
                    }
                })
                && (q.mount.is_empty() || camera_spec(r, "mount").as_str() == Some(&q.mount))
                && (q.sensor == Range::default()
                    || (camera_spec(r, "sensor_diag_mm").as_f64())
                        .is_some_and(|d| q.sensor.contains(d)))
                && specs.iter().all(|f| r.meets(f))
                && (words.is_empty() || {
                    let hay = lens_search_text(r);
                    words.iter().all(|w| hay.contains(w.as_str()))
                })
        })
        .collect();
    let key = |i: &usize| {
        let r = &rows[*i];
        match sort {
            LensSort::Vendor | LensSort::Part => 0.0,
            LensSort::Efl => r.efl,
            LensSort::Diameter => r.diameter,
            LensSort::Thickness => r.thickness,
        }
    };
    v.sort_by(|a, b| {
        let o = match sort {
            LensSort::Vendor => {
                (&rows[*a].vendor, &rows[*a].part).cmp(&(&rows[*b].vendor, &rows[*b].part))
            }
            LensSort::Part => rows[*a].part.cmp(&rows[*b].part),
            // NaN は最後
            _ => key(a).total_cmp(&key(b)),
        };
        if desc {
            o.reverse()
        } else {
            o
        }
    });
    v
}

pub fn filter_glasses(rows: &[GlassRow], q: &GlassFilter) -> Vec<usize> {
    (0..rows.len())
        .filter(|&i| {
            let r = &rows[i];
            (q.catalog.is_empty() || r.catalog == q.catalog)
                && text_match(&q.text, &[&r.name, &r.catalog])
                && q.nd.contains(r.nd)
                && q.vd.contains(r.vd)
        })
        .collect()
}

/// 品の検索の対象の文字列（メーカー・品番・ガラス・説明・タグ・仕様を小文字で 1 本に）
fn lens_search_text(r: &LensRow) -> String {
    let mut h = format!(
        "{}\n{}\n{}\n{}",
        r.vendor,
        r.part,
        r.glasses.join(" "),
        r.description
    );
    if let Some(a) = r.raw["tags"].as_array() {
        for t in a.iter().filter_map(Value::as_str) {
            h.push('\n');
            h.push_str(t);
        }
    }
    // 品の名前に無くても、面の形で見つかるように
    if r.aspheric {
        h.push_str("\naspheric asphere ");
        h.push_str(tr("Aspheric"));
    }
    for (_, v) in r.specs() {
        h.push('\n');
        h.push_str(&spec_text("", v));
    }
    h.to_lowercase()
}

/// 文字列の絞り込み: 空白で区切った語がすべて（大文字・小文字を区別せず）どこかに含まれる
fn text_match(query: &str, fields: &[&str]) -> bool {
    let hay: Vec<String> = fields.iter().map(|x| x.to_lowercase()).collect();
    query.split_whitespace().all(|w| {
        let w = w.to_lowercase();
        hay.iter().any(|h| h.contains(&w))
    })
}

/// 1 件も残らない訳: 下限が上限より大きい範囲か、外せば品が出る条件とその数
pub(super) fn why_none(rows: &[LensRow], q: &LensFilter) -> String {
    for (name, r) in [
        (tr("Focal length [mm]"), q.efl),
        (tr("Diameter [mm]"), q.diameter),
        (tr("Sensor diagonal [mm]"), q.sensor),
    ] {
        if matches!((r.min, r.max), (Some(a), Some(b)) if a > b) {
            return trf("{}: Min is greater than Max", &[&name]);
        }
    }
    let mut without: Vec<(String, LensFilter)> = Vec::new();
    let mut off = |name: String, f: &dyn Fn(&mut LensFilter)| {
        let mut q = q.clone();
        f(&mut q);
        without.push((name, q));
    };
    if !q.text.trim().is_empty() {
        off(format!("“{}”", q.text.trim()), &|q| q.text.clear());
    }
    if q.category.is_some() || q.kind_group.is_some() {
        off(kind_name(q).into(), &|q| {
            q.category = None;
            q.kind_group = None;
        });
    }
    for (c, name) in q.active() {
        off(name, &|q| q.clear(c));
    }
    let hits: Vec<String> = (without.iter())
        .map(|(t, q)| (t, filter_lenses(rows, q, LensSort::Vendor, false).len()))
        .filter(|(_, n)| *n > 0)
        .map(|(t, n)| format!("{t} ({n})"))
        .collect();
    if hits.is_empty() || without.len() < 2 {
        return tr("No part meets these filters").into();
    }
    trf(
        "No part meets all the filters. Parts are found without one of these: {}",
        &[&hits.join(", ")],
    )
}

/// 種類の札
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindChip {
    pub label: &'static str,
    /// 品の種類（None はすべてか、種類の組）
    category: Option<&'static str>,
    /// 種類の組（[`LensFilter::kind_group`]）
    group: Option<bool>,
}

impl KindChip {
    /// q がこの種類で絞っているか
    pub fn on(&self, q: &LensFilter) -> bool {
        q.category.as_deref() == self.category
            && (self.category.is_some() || q.kind_group == self.group)
    }

    /// q をこの種類で絞る
    pub fn apply(&self, q: &mut LensFilter) {
        q.set_kind(self.category.map(str::to_string), self.group);
    }
}

/// 径 d の要素 id が入る機構部品だけにする絞り込み
pub fn mech_for(id: &str, d: f64) -> FitFilter {
    FitFilter {
        of_element: true,
        mode: FitMode::MechFor,
        d,
        max: 0.0,
        label: id.to_string(),
    }
}

/// 「非球面」の条件の説明
pub const ASPHERIC_TIP: &str = n_("Only lenses with an aspheric or conic surface");

/// 合う品だけにするボタンの説明
pub fn fit_hint(f: &FitFilter) -> String {
    let d = fmt_num(f.d);
    match f.mode {
        FitMode::MechFor => trf(
            "Show only the mechanical parts that hold {} (diameter {} mm)",
            &[&f.label, &d],
        ),
        FitMode::OpticsFor if f.max > 0.0 => trf(
            "Show only lenses, mirrors etc. whose diameter is {}–{} mm (the range this holder clamps)",
            &[&d, &fmt_num(f.max)],
        ),
        FitMode::OpticsFor => trf(
            "Show only lenses, mirrors etc. whose diameter fits the holding diameter {} mm (down to {} mm smaller)",
            &[&d, &fmt_num(lensbench_catalog::spec::FIT_TOL)],
        ),
    }
}

/// 絞っている種類の名前（絞っていなければ「すべて」）
pub fn kind_name(q: &LensFilter) -> &str {
    match (&q.category, q.kind_group) {
        (Some(k), _) => category_label(k).unwrap_or(k),
        (None, Some(false)) => tr("Optics (all)"),
        (None, Some(true)) => tr("Mechanics (all)"),
        (None, None) => tr("All"),
    }
}
