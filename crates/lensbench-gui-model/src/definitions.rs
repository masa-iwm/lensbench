//! 名前や設定で要素・解析から使う物の定義（コーティング、膜の実測表のファイル、ガラス置換のテンプレート）の決まり。
//! 値はプロジェクトの `coatings`（名前 → フィルタの透過特性、[`CoatSpec`]）・`coating_tables`・`glass_template`

use std::collections::BTreeMap;

use lensbench_design::glass_sub::RESIST_NAMES;
use lensbench_gui_base::i18n::{n_, tr, trf};
use lensbench_project::doc_ops::DocOp;
use lensbench_project::filter::{CoatSpec, Ideal};
use lensbench_project::Project;

mod curve;

pub use curve::CurveSheet;

/// 一覧で選んだ物
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum DefSel {
    /// 最初のコーティング（無ければ案内）
    #[default]
    First,
    /// コーティング（名前）
    Coat(String),
    /// システムの表のコーティングを写す一覧
    System,
    /// 実測表のファイル
    Tables,
    /// ガラス置換のテンプレート
    Template,
}

/// 選び sel で出す物: 文書 p に無いコーティングなら最初の物
pub fn shown(sel: &DefSel, p: &Project) -> DefSel {
    match sel {
        DefSel::Coat(n) if p.coatings.contains_key(n) => sel.clone(),
        DefSel::First | DefSel::Coat(_) => {
            (p.coatings.keys().next()).map_or(DefSel::First, |n| DefSel::Coat(n.clone()))
        }
        _ => sel.clone(),
    }
}

/// プロジェクトの最上位の項目 key を v にする操作
pub fn set(key: &str, v: impl serde::Serialize) -> Option<DocOp> {
    let v = serde_json::to_value(v).ok()?;
    let fields = serde_json::Map::from_iter([(key.to_string(), v)]);
    Some(DocOp::SetProject { fields, rows: None })
}

/// 種類の名前（serde の type）と表示名
pub const KINDS: &[(&str, &str)] = &[
    ("longpass", n_("Longpass")),
    ("shortpass", n_("Shortpass")),
    ("bandpass", n_("Bandpass")),
    ("notch", n_("Notch")),
    ("nd", "ND"),
    ("curve", n_("Transmission per wavelength")),
    ("table", n_("Table (per angle and wavelength)")),
];

fn ideal() -> Ideal {
    Ideal {
        t: 0.95,
        od: 4.0,
        width_nm: None,
        neff: 2.0,
        absorptive: false,
    }
}

/// 種類の表示名
pub fn kind_label(s: &CoatSpec) -> &'static str {
    let k = kind_of(s);
    tr(KINDS.iter().find(|x| x.0 == k).map_or(k, |x| x.1))
}

pub fn kind_of(s: &CoatSpec) -> &'static str {
    match s {
        CoatSpec::Longpass { .. } => "longpass",
        CoatSpec::Shortpass { .. } => "shortpass",
        CoatSpec::Bandpass { .. } => "bandpass",
        CoatSpec::Notch { .. } => "notch",
        CoatSpec::Nd { .. } => "nd",
        CoatSpec::Curve { .. } => "curve",
        CoatSpec::Table { .. } => "table",
    }
}

/// 種類を変えた膜（近い値を引き継ぐ）
pub fn with_kind(s: &CoatSpec, k: &str) -> CoatSpec {
    let (edge, center, fwhm, id) = match s {
        CoatSpec::Longpass { edge_nm, ideal } | CoatSpec::Shortpass { edge_nm, ideal } => {
            (*edge_nm, *edge_nm, 0.1 * edge_nm, ideal.clone())
        }
        CoatSpec::Bandpass {
            center_nm,
            fwhm_nm,
            ideal,
        }
        | CoatSpec::Notch {
            center_nm,
            fwhm_nm,
            ideal,
        } => (*center_nm, *center_nm, *fwhm_nm, ideal.clone()),
        _ => (550.0, 550.0, 40.0, ideal()),
    };
    match k {
        "longpass" => CoatSpec::Longpass {
            edge_nm: edge,
            ideal: id,
        },
        "shortpass" => CoatSpec::Shortpass {
            edge_nm: edge,
            ideal: id,
        },
        "bandpass" => CoatSpec::Bandpass {
            center_nm: center,
            fwhm_nm: fwhm,
            ideal: id,
        },
        "notch" => CoatSpec::Notch {
            center_nm: center,
            fwhm_nm: fwhm,
            ideal: id,
        },
        "nd" => CoatSpec::Nd {
            od: 1.0,
            absorptive: true,
        },
        "curve" => CoatSpec::Curve {
            wavelengths_nm: vec![400.0, 700.0],
            t: vec![0.9, 0.9],
            r: Vec::new(),
        },
        _ => CoatSpec::Table {
            rows: vec![[0.0, 0.55, 0.05, 0.05, 0.95, 0.95]],
            phase: Vec::new(),
        },
    }
}

/// 系で使える表の膜の 1 つ（serve の coatings の `tables`）
#[derive(Debug, Clone, PartialEq)]
pub struct SysTable {
    pub coat: String,
    /// 由来（`system` は系に書いた表、ほかは膜ファイルの名前）
    pub origin: String,
    /// 行 [入射角 deg, 波長 µm, Rs, Rp, Ts, Tp]
    pub rows: Vec<[f64; 6]>,
    /// 行ごとの位相 [rs, rp, ts, tp]（deg。位相の無い表は空）
    pub phase: Vec<[f64; 4]>,
}

impl SysTable {
    /// serve の coatings の `tables` から（読めない表は飛ばす）
    pub fn read(v: &serde_json::Value) -> Vec<SysTable> {
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| {
                Some(SysTable {
                    coat: t["coat"].as_str()?.to_string(),
                    origin: t["origin"].as_str().unwrap_or_default().to_string(),
                    rows: serde_json::from_value(t["rows"].clone()).ok()?,
                    phase: serde_json::from_value(t["phase"].clone()).unwrap_or_default(),
                })
            })
            .collect()
    }

    /// 写した定義（位相も。表の欄で行の数を変えると位相は外れる）
    pub fn spec(&self) -> CoatSpec {
        CoatSpec::Table {
            rows: self.rows.clone(),
            phase: self.phase.clone(),
        }
    }

    /// もう同じ定義があるか
    pub fn copied(&self, all: &BTreeMap<String, CoatSpec>) -> bool {
        all.get(&self.coat).is_some_and(
            |c| matches!(c, CoatSpec::Table { rows, phase } if *rows == self.rows && *phase == self.phase),
        )
    }

    /// 写すボタンの名前
    pub fn copy_label(&self, all: &BTreeMap<String, CoatSpec>) -> &'static str {
        if self.copied(all) {
            tr("Copied")
        } else if all.contains_key(&self.coat) {
            tr("Overwrite")
        } else {
            tr("Copy")
        }
    }

    /// 由来と行の数
    pub fn about(&self) -> String {
        let origin = match self.origin.as_str() {
            "system" => tr("system settings"),
            o => o,
        };
        trf("{} ({} rows)", &[&origin, &self.rows.len()])
    }
}

/// 新しいコーティング（ロングパス）を空いた名前で足し、名前を返す
pub fn add(coatings: &mut BTreeMap<String, CoatSpec>) -> String {
    let mut k = 1;
    while coatings.contains_key(&format!("FILTER{k}")) {
        k += 1;
    }
    let name = format!("FILTER{k}");
    let spec = CoatSpec::Longpass {
        edge_nm: 550.0,
        ideal: ideal(),
    };
    coatings.insert(name.clone(), spec);
    name
}

/// コーティング name を to に変えられない理由（空・同じ名前は None で、何もしない）
pub fn name_error(all: &BTreeMap<String, CoatSpec>, name: &str, to: &str) -> Option<String> {
    let taken = to != name && all.contains_key(to);
    taken.then(|| trf("Two or more coatings are named {}", &[&to]))
}

/// 定義の数 1 つ: 名前と範囲、値
pub struct Num {
    pub name: &'static str,
    pub range: (f64, f64),
    pub value: fn(&mut CoatSpec) -> Option<&mut f64>,
}

/// 理想フィルタの決まった数
fn ideal_of(s: &mut CoatSpec) -> Option<&mut Ideal> {
    match s {
        CoatSpec::Longpass { ideal, .. }
        | CoatSpec::Shortpass { ideal, .. }
        | CoatSpec::Bandpass { ideal, .. }
        | CoatSpec::Notch { ideal, .. } => Some(ideal),
        _ => None,
    }
}

/// 定義 s の数の並び（理想フィルタのエッジの幅は、自動でなければ）
pub fn nums(s: &CoatSpec) -> Vec<Num> {
    let one = |name, range, value| Num { name, range, value };
    let nm = (1.0, 5000.0);
    let mut out = match s {
        CoatSpec::Longpass { .. } | CoatSpec::Shortpass { .. } => {
            vec![one(tr("Edge [nm]"), nm, |s| match s {
                CoatSpec::Longpass { edge_nm, .. } | CoatSpec::Shortpass { edge_nm, .. } => {
                    Some(edge_nm)
                }
                _ => None,
            })]
        }
        CoatSpec::Bandpass { .. } | CoatSpec::Notch { .. } => vec![
            one(tr("Center [nm]"), nm, |s| match s {
                CoatSpec::Bandpass { center_nm, .. } | CoatSpec::Notch { center_nm, .. } => {
                    Some(center_nm)
                }
                _ => None,
            }),
            one(tr("FWHM [nm]"), (0.01, 5000.0), |s| match s {
                CoatSpec::Bandpass { fwhm_nm, .. } | CoatSpec::Notch { fwhm_nm, .. } => {
                    Some(fwhm_nm)
                }
                _ => None,
            }),
        ],
        CoatSpec::Nd { .. } => vec![one("OD", (0.0, 12.0), |s| match s {
            CoatSpec::Nd { od, .. } => Some(od),
            _ => None,
        })],
        CoatSpec::Curve { .. } | CoatSpec::Table { .. } => Vec::new(),
    };
    if let Some(auto) = auto_width(s) {
        out.extend([
            one(tr("In-band transmission"), (0.0, 1.0), |s| {
                Some(&mut ideal_of(s)?.t)
            }),
            one(tr("Out-of-band OD"), (0.0, 12.0), |s| {
                Some(&mut ideal_of(s)?.od)
            }),
        ]);
        if !auto {
            out.push(one(tr("Edge width [nm]"), (0.01, 1000.0), |s| {
                ideal_of(s)?.width_nm.as_mut()
            }));
        }
        out.push(one(tr("Effective index"), (1.0, 5.0), |s| {
            Some(&mut ideal_of(s)?.neff)
        }));
    }
    out
}

/// [`nums`] の並びの何番目の前に「自動の幅」の印を置くか（幅の欄の所。理想フィルタでなければ None）
pub fn auto_at(s: &CoatSpec) -> Option<usize> {
    let after = if auto_width(s)? { 1 } else { 2 };
    Some(nums(s).len() - after)
}

/// エッジの幅が自動か（理想フィルタでなければ None）
pub fn auto_width(s: &CoatSpec) -> Option<bool> {
    match s {
        CoatSpec::Longpass { ideal, .. }
        | CoatSpec::Shortpass { ideal, .. }
        | CoatSpec::Bandpass { ideal, .. }
        | CoatSpec::Notch { ideal, .. } => Some(ideal.width_nm.is_none()),
        _ => None,
    }
}

pub fn set_auto_width(s: &mut CoatSpec, auto: bool) {
    if let Some(i) = ideal_of(s).filter(|i| i.width_nm.is_none() != auto) {
        i.width_nm = (!auto).then_some(5.0);
    }
}

/// 吸収型（反射なし）か（選べない種類は None）
pub fn absorptive(s: &mut CoatSpec) -> Option<&mut bool> {
    match s {
        CoatSpec::Nd { absorptive, .. } => Some(absorptive),
        s => ideal_of(s).map(|i| &mut i.absorptive),
    }
}

/// 波長ごとの透過に、反射も書く（初めは 1 − 透過）・書かない
pub fn set_reflection(s: &mut CoatSpec, on: bool) {
    if let CoatSpec::Curve { t, r, .. } = s {
        *r = match on {
            true => t.iter().map(|x| (1.0 - x).max(0.0)).collect(),
            false => Vec::new(),
        };
    }
}

/// 表の行の字（1 行に JSON の [入射角 deg, 波長 µm, Rs, Rp, Ts, Tp]）
pub fn rows_text(rows: &[[f64; 6]]) -> String {
    let one = |r: &[f64; 6]| serde_json::to_string(r).unwrap_or_default();
    rows.iter().map(one).collect::<Vec<_>>().join("\n")
}

/// [`rows_text`] の字を読む（空の行は飛ばす。行が無ければ空の並び）
pub fn read_rows(t: &str) -> Result<Vec<[f64; 6]>, String> {
    t.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            serde_json::from_str::<[f64; 6]>(l.trim().trim_end_matches(','))
                .map_err(|e| format!("{l}: {e}"))
        })
        .collect()
}

/// 表の行を to にする（行の数が変われば、行ごとの位相は合わないので外す）
pub fn set_rows(s: &mut CoatSpec, to: Vec<[f64; 6]>) {
    if let CoatSpec::Table { rows, phase } = s {
        if phase.len() != to.len() {
            phase.clear();
        }
        *rows = to;
    }
}

/// 透過の曲線を描く範囲 [nm]。理想フィルタは 45° でエッジが短波長側へずれた所も入れる
fn view_range(spec: &CoatSpec) -> (f64, f64) {
    // 45° のエッジの位置の比 √(1 − (sin45° / neff)²)
    let shift = |i: &Ideal| (1.0 - 0.5 / (i.neff * i.neff)).max(0.0).sqrt();
    match spec {
        CoatSpec::Longpass { edge_nm, ideal } | CoatSpec::Shortpass { edge_nm, ideal } => {
            (edge_nm * 0.9 * shift(ideal), edge_nm * 1.1)
        }
        CoatSpec::Bandpass {
            center_nm,
            fwhm_nm,
            ideal,
        }
        | CoatSpec::Notch {
            center_nm,
            fwhm_nm,
            ideal,
        } => (
            (center_nm - 3.0 * fwhm_nm) * shift(ideal),
            center_nm + 3.0 * fwhm_nm,
        ),
        CoatSpec::Nd { .. } => (400.0, 700.0),
        CoatSpec::Curve { wavelengths_nm, .. } => (
            wavelengths_nm.first().copied().unwrap_or(400.0),
            wavelengths_nm.last().copied().unwrap_or(700.0),
        ),
        CoatSpec::Table { rows, .. } => {
            let (lo, hi) = rows.iter().fold((f64::MAX, f64::MIN), |(a, b), r| {
                (a.min(r[1] * 1e3), b.max(r[1] * 1e3))
            });
            if lo < hi {
                (lo, hi)
            } else {
                (lo - 50.0, lo + 50.0)
            }
        }
    }
}

/// 入射角 a に近い角の行の、波長 [nm] と透過（Ts・Tp の平均）
fn curve_at(spec: &CoatSpec, a: f64) -> Result<Vec<[f64; 2]>, String> {
    let t = spec.table()?;
    let Some((_, rows)) = t
        .iter()
        .min_by(|x, y| (x.0 - a).abs().total_cmp(&(y.0 - a).abs()))
    else {
        return Ok(Vec::new());
    };
    Ok(rows
        .iter()
        .map(|r| [r[0] * 1e3, 0.5 * (r[3] + r[4])])
        .collect())
}

/// 透過の曲線の図: 0° と、角度で変わる膜（理想フィルタ・表）なら 45° の線（波長 [nm]・透過）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Curves {
    /// 描く範囲 [nm]
    pub range: (f64, f64),
    /// 0° と 45°（無ければ空）
    pub lines: [Vec<[f64; 2]>; 2],
}

pub fn curves(spec: &CoatSpec) -> Result<Curves, String> {
    let p0 = curve_at(spec, 0.0)?;
    let tilted = !matches!(spec, CoatSpec::Nd { .. } | CoatSpec::Curve { .. });
    let p45 = match tilted {
        true => curve_at(spec, 45.0).unwrap_or_default(),
        false => Vec::new(),
    };
    let (lo, hi) = view_range(spec);
    let m = (hi - lo) * 0.05;
    let clip = |p: Vec<[f64; 2]>| {
        let near = |q: &[f64; 2]| q[0] >= lo - m && q[0] <= hi + m;
        p.into_iter().filter(near).collect()
    };
    Ok(Curves {
        range: (lo, hi),
        lines: [clip(p0), clip(p45)],
    })
}

/// 膜の欄の補完の候補: 「定義」のタブで定義した膜（defined）の後に、拡張が登録した膜の一覧の膜（同じ名前は 1 つ）
pub fn candidates<'a>(defined: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut v: Vec<String> = defined.cloned().collect();
    for n in lensbench_core::ext::current().coating_names() {
        if !v.iter().any(|d| d.eq_ignore_ascii_case(&n)) {
            v.push(n);
        }
    }
    v
}

/// 上限を置けるガラスの性質の名前（`GlassTemplate` の `check`・`max` の順）
pub fn limit_names() -> Vec<String> {
    std::iter::once(tr("Relative cost").to_string())
        .chain(RESIST_NAMES.iter().map(|k| k.to_ascii_uppercase()))
        .collect()
}

/// カタログの区分の名前（`GlassTemplate` の `status` の順）
pub fn status_names() -> [&'static str; 4] {
    [
        tr("Standard"),
        tr("Preferred"),
        tr("Obsolete"),
        tr("Special"),
    ]
}
