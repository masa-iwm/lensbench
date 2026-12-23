//! 公差の設定の `catalog_tols`（メーカーごとのカタログの玉の公差）。メーカーごとに、玉の公差の項目の値と、外径・焦点距離・
//! 貼り合わせの条件つきの上書き（`rules`、前から順に、条件が合うものを当てる）を持つ。
//! 形は lensbench_design::tolerance::catalog_rule

use serde_json::{json, Map, Value};

use lensbench_core::text::fmt_num;
use lensbench_gui_base::i18n::n_;

/// 玉の公差の項目（名前、表示名、単位）
pub const FIELDS: [(&str, &str, &str); 9] = [
    ("radius_rel", n_("Radius"), n_("Ratio")),
    ("focal_rel", n_("Focal length"), n_("Ratio")),
    ("thickness", n_("Center thickness"), "mm"),
    ("wedge", n_("Wedge"), "°"),
    ("dn", n_("Index"), ""),
    ("disp", n_("Dispersion"), n_("Ratio")),
    ("decenter", n_("Decenter"), "mm"),
    ("tilt", n_("Tilt"), "°"),
    ("space", n_("Space after"), "mm"),
];

/// 下限・上限の比べ方
pub const LO_OPS: [&str; 2] = ["ge", "gt"];

pub const HI_OPS: [&str; 2] = ["lt", "le"];

/// 条件つきの上書き（rules の 1 つ）。空の欄は条件・項目なし
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Rule {
    /// 外径 [mm] の下限（比べ方 ge・gt）と上限（lt・le）
    pub dia_lo: (String, String),
    pub dia_hi: (String, String),
    /// 焦点距離の絶対値 [mm] の下限・上限
    pub efl_lo: (String, String),
    pub efl_hi: (String, String),
    /// 貼り合わせ: None は問わない
    pub cemented: Option<bool>,
    pub fields: [String; 9],
}

/// メーカー 1 つ
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct VendorTol {
    /// メーカー名（大文字小文字・空白・記号を無視して、ブロックのメーカー名に含まれれば合う。複数が合えばいちばん長い名前。"*" はほか）
    pub vendor: String,
    /// 組の名前（commercial など）か "none"（公差なし）。空なら下の項目
    pub preset: String,
    pub fields: [String; 9],
    pub rules: Vec<Rule>,
}

fn num_text(v: &Value) -> String {
    v.as_f64().map(fmt_num).unwrap_or_default()
}

fn put_fields(o: &mut Map<String, Value>, f: &[String; 9], what: &str) -> Result<(), String> {
    for (i, (k, _, _)) in FIELDS.iter().enumerate() {
        if let Some(x) = lensbench_gui_base::num::parse_num(&f[i], &format!("{what} {k}"))? {
            o.insert(k.to_string(), num_val(x));
        }
    }
    Ok(())
}

/// 整数の値は整数で書く（読んだファイルと同じ形に戻す）
pub fn num_val(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        json!(x as i64)
    } else {
        json!(x)
    }
}

/// 欄から catalog_tols の JSON（メーカーが無ければ None）
pub fn to_json(v: &[VendorTol]) -> Result<Option<Value>, String> {
    let mut out = Map::new();
    for t in v {
        let name = t.vendor.trim();
        if name.is_empty() {
            continue;
        }
        if t.preset == "none" {
            out.insert(name.into(), Value::Null);
            continue;
        }
        if !t.preset.is_empty() {
            out.insert(name.into(), json!(t.preset));
            continue;
        }
        let mut o = Map::new();
        put_fields(&mut o, &t.fields, name)?;
        let mut rules = Vec::new();
        for (i, r) in t.rules.iter().enumerate() {
            let what = format!("{name} rules[{i}]");
            let mut ro = Map::new();
            for (q, (op, val)) in [
                ("dia", &r.dia_lo),
                ("dia", &r.dia_hi),
                ("efl", &r.efl_lo),
                ("efl", &r.efl_hi),
            ] {
                if let Some(x) = lensbench_gui_base::num::parse_num(val, &format!("{what} {q}"))? {
                    ro.insert(format!("{q}_{op}"), num_val(x));
                }
            }
            if let Some(c) = r.cemented {
                ro.insert("cemented".into(), json!(c));
            }
            put_fields(&mut ro, &r.fields, &what)?;
            rules.push(Value::Object(ro));
        }
        if !rules.is_empty() {
            o.insert("rules".into(), Value::Array(rules));
        }
        out.insert(name.into(), Value::Object(o));
    }
    Ok((!out.is_empty()).then_some(Value::Object(out)))
}

fn fields_of(m: &Map<String, Value>, what: &str) -> Result<[String; 9], String> {
    let mut f: [String; 9] = Default::default();
    for (k, x) in m {
        let i = FIELDS
            .iter()
            .position(|(n, _, _)| n == k)
            .ok_or_else(|| format!("{what}: {k}"))?;
        if !x.is_number() {
            return Err(format!("{what}: {k}"));
        }
        f[i] = num_text(x);
    }
    Ok(f)
}

/// catalog_tols の JSON から欄へ。欄で書けない形（同じ量の同じ向きの条件が 2 つなど）は Err（設定にそのまま残す）
pub fn from_json(v: &Value) -> Result<Vec<VendorTol>, String> {
    let m = v.as_object().ok_or("catalog_tols")?;
    let mut out = Vec::new();
    for (name, x) in m {
        let mut t = VendorTol {
            vendor: name.clone(),
            ..Default::default()
        };
        match x {
            Value::Null => t.preset = "none".into(),
            Value::String(s) => t.preset = s.clone(),
            Value::Object(o) => {
                let mut plain = o.clone();
                let rules = plain.remove("rules");
                t.fields = fields_of(&plain, name)?;
                for r in rules
                    .as_ref()
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let ro = r.as_object().ok_or(name.as_str())?;
                    let mut rule = Rule::default();
                    let mut rest = Map::new();
                    for (k, y) in ro {
                        if k == "cemented" {
                            rule.cemented = Some(y.as_bool().ok_or(k.as_str())?);
                            continue;
                        }
                        let slot = match k.split_once('_') {
                            Some(("dia", op)) if LO_OPS.contains(&op) => {
                                Some((&mut rule.dia_lo, op))
                            }
                            Some(("dia", op)) if HI_OPS.contains(&op) => {
                                Some((&mut rule.dia_hi, op))
                            }
                            Some(("efl", op)) if LO_OPS.contains(&op) => {
                                Some((&mut rule.efl_lo, op))
                            }
                            Some(("efl", op)) if HI_OPS.contains(&op) => {
                                Some((&mut rule.efl_hi, op))
                            }
                            _ => None,
                        };
                        match slot {
                            Some((s, op)) => {
                                if !s.1.is_empty() {
                                    return Err(format!("{name}: {k}"));
                                }
                                *s = (op.to_string(), num_text(y));
                            }
                            None => {
                                rest.insert(k.clone(), y.clone());
                            }
                        }
                    }
                    rule.fields = fields_of(&rest, name)?;
                    t.rules.push(rule);
                }
            }
            _ => return Err(name.clone()),
        }
        out.push(t);
    }
    Ok(out)
}
