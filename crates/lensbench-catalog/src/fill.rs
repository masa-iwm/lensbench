//! カタログの「未完の品」（厚さ・径の足りない品）を補う。
//!
//! 未完の品（[`lensbench_project::UserItem::is_incomplete`]）は blocks を持たず、分かっている仕様・品ページの URL・
//! 足りない値の名前（`missing`）だけを持つ。ユーザーが品を選んだときに品ページを 1 件だけ開き、
//! - 仕様表の文字（`Thickness (mm): 3.00` など）を [`read_page`] で読むか、
//! - CAD 欄から落とした STEP を [`crate::step::read_step`] で測り、
//!
//! ユーザーが確かめた値で [`complete`] が普通の品（blocks つき）を作る。作った品はユーザー側のカタログ
//! （補足のカタログ）に保存し、次からは普通の品として並べる（元のカタログは書き換えない）。

use crate::step::StepSize;
use lensbench_project::UserItem;
use serde_json::{json, Value};

/// 補える値の名前
pub const FILLABLE: [&str; 2] = ["thickness", "diameter"];

/// 仕様表から読んだ 1 欄
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// 値の名前（`thickness`・`diameter`、枠の `mount_thickness`・`mount_diameter`・`clear_aperture`）
    pub name: &'static str,
    /// ページの欄の名前（`Thickness (mm)` など）
    pub label: String,
    /// 欄の値の文字
    pub raw: String,
    /// 読めた値 [mm]（径は数か [幅, 高さ]）。値が 2 つ以上並ぶなど決められないときは None
    pub value: Option<Value>,
}

/// 仕様表の読み取りの結果
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PageRead {
    /// 厚さ [mm]
    pub thickness: Option<f64>,
    /// 径 [mm]（数か [幅, 高さ]）
    pub diameter: Option<Value>,
    /// 枠付きの品の枠の厚さ・外径、有効径 [mm]（[`page_frame`]）
    pub mount_thickness: Option<f64>,
    pub mount_diameter: Option<f64>,
    pub clear_aperture: Option<f64>,
    /// 見つけた欄（値の読めなかった欄も。ユーザーに見せる）
    pub found: Vec<Reading>,
}

impl PageRead {
    /// 名前の値（`thickness`・`diameter`）
    pub fn get(&self, name: &str) -> Option<Value> {
        match name {
            "thickness" => self.thickness.map(|x| json!(x)),
            "diameter" => self.diameter.clone(),
            "mount_thickness" => self.mount_thickness.map(|x| json!(x)),
            "mount_diameter" => self.mount_diameter.map(|x| json!(x)),
            "clear_aperture" => self.clear_aperture.map(|x| json!(x)),
            _ => None,
        }
    }
}

/// ページの文字のうち見る長さの上限（大きなページでも止まらない）
const MAX_TEXT: usize = 4 << 20;

/// 欄の名前（小文字・末尾の `:` を除いたもの）が、どの値の欄か。優先度（小さいほど先）も返す
fn label_kind(label: &str) -> Option<(&'static str, u8)> {
    let l = label
        .trim()
        .trim_end_matches(':')
        .trim()
        .to_ascii_lowercase();
    // 欄の名前は短い（長い行は説明の文）
    if l.is_empty() || l.len() > 48 {
        return None;
    }
    // 枠（マウント・ハウジング）の厚さ・外径と有効径
    let head0 = l.split('(').next().unwrap_or("").trim();
    let frame = match head0 {
        "mount thickness" | "housing thickness" | "mounted thickness" | "mount thickness t" => {
            Some(("mount_thickness", 0))
        }
        "mount diameter"
        | "mount outer diameter"
        | "housing diameter"
        | "mounted diameter"
        | "housing outer diameter"
        | "mount od" => Some(("mount_diameter", 0)),
        "clear aperture" | "clear aperture ca" | "ca" => Some(("clear_aperture", 0)),
        _ => None,
    };
    if let Some(f) = frame {
        return (head0.len() == l.len() || l[head0.len()..].trim_start().starts_with('('))
            .then_some(f);
    }
    let bad = [
        "mount",
        "housing",
        "tolerance",
        "cell",
        "edge thickness",
        "total",
        "frame",
        "clear aperture",
        "beam",
        "minor",
        "major",
        "wedge",
        "coating",
        "ring",
        "thread",
    ];
    if bad.iter().any(|b| l.contains(b)) {
        return None;
    }
    let head = l.split('(').next().unwrap_or("").trim();
    let t = match head {
        "thickness" | "substrate thickness" | "thickness t" => Some(("thickness", 0)),
        "center thickness" | "center thickness ct" | "ct" => Some(("thickness", 1)),
        "diameter" | "outer diameter" | "diameter d" | "outside diameter" => Some(("diameter", 0)),
        "dimensions" | "size" | "dimension" => Some(("diameter", 1)),
        _ => None,
    };
    // 単位の書かれた欄か、名前だけの欄（`Thickness:`）
    t.filter(|_| head.len() == l.len() || l[head.len()..].trim_start().starts_with('('))
}

/// 欄の単位の倍率（mm へ）。欄の名前の `(mm)`・`(in)`、無ければ値の単位
fn unit_scale(label: &str, raw: &str) -> f64 {
    let l = label.to_ascii_lowercase();
    if l.contains("(mm)") || l.contains("mm)") {
        return 1.0;
    }
    if l.contains("(in") || l.contains("inch") {
        return 25.4;
    }
    let r = raw.to_ascii_lowercase();
    if r.contains("mm") {
        1.0
    } else if r.contains('"') || r.contains("inch") || inch_after_number(&r) {
        25.4
    } else {
        1.0
    }
}

/// 数の直後の `in`（`0.25 in`・`0.25in`）。`3.0 including` のような語の頭は数えない
fn inch_after_number(r: &str) -> bool {
    let b = r.as_bytes();
    numbers(r).iter().any(|&(st, _)| {
        let mut i = st;
        while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
            i += 1;
        }
        while i < b.len() && b[i] == b' ' {
            i += 1;
        }
        b[i..].starts_with(b"in") && b.get(i + 2).is_none_or(|c| !c.is_ascii_alphabetic())
    })
}

/// 文字の中の数（符号のない小数）を順に
fn numbers(s: &str) -> Vec<(usize, f64)> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() || (b[i] == b'.' && i + 1 < b.len() && b[i + 1].is_ascii_digit()) {
            let st = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                i += 1;
            }
            if let Ok(x) = s[st..i].trim_end_matches('.').parse::<f64>() {
                out.push((st, x));
            }
        } else {
            i += 1;
        }
    }
    out
}

/// 欄の値の文字から値 [mm] を読む。許容差（`±0.1`・`+0.00/-0.10`）は捨て、公称値が 2 つ以上
/// （`2.00 & 3.00`）なら決めない。径の欄は `25 x 25` を [幅, 高さ] に
fn parse_value(name: &str, label: &str, raw: &str) -> Option<Value> {
    let k = unit_scale(label, raw);
    // 許容差の始まり（±・+・-）より前だけを公称値として見る。`x`・`×` で並ぶのは寸法
    let cut = raw
        .char_indices()
        .find(|&(_, c)| matches!(c, '±' | '+' | '-' | '−' | '('))
        .map_or(raw.len(), |(i, _)| i);
    let nominal = &raw[..cut];
    let nums = numbers(nominal);
    if nums.is_empty() {
        return None;
    }
    let lower = nominal.to_ascii_lowercase();
    let is_dims = lower.contains(" x ") || lower.contains('×') || lower.contains("x");
    let several = nums.len() > 1;
    if several && !(name == "diameter" && is_dims && nums.len() == 2) {
        return None;
    }
    if name == "diameter" && nums.len() == 2 {
        let (a, b) = (nums[0].1 * k, nums[1].1 * k);
        if (a - b).abs() < 1e-9 {
            return Some(json!(round6(a)));
        }
        return Some(json!([round6(a), round6(b)]));
    }
    let x = nums[0].1 * k;
    (x > 0.0 && x.is_finite()).then(|| json!(round6(x)))
}

fn round6(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

/// 品ページの文字（ブラウザの `document.body.innerText`、またはページを選んで写した文字）から厚さ・径を読む。
/// 欄の名前の行に値が無ければ次の空でない行を値とみる。欄が無いページでは何も返さない（止まらない）
pub fn read_page(text: &str) -> PageRead {
    let text = if text.len() > MAX_TEXT {
        let mut e = MAX_TEXT;
        while !text.is_char_boundary(e) {
            e -= 1;
        }
        &text[..e]
    } else {
        text
    };
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let mut out = PageRead::default();
    let mut best: [Option<(u8, Value)>; 5] = Default::default();
    for (i, line) in lines.iter().enumerate() {
        // `欄: 値`・`欄\t値`・`欄`（値は次の行）
        let (label, rest) = match line.find(':') {
            Some(c) => (&line[..c], line[c + 1..].trim()),
            None => match line.find('\t') {
                Some(c) => (&line[..c], line[c + 1..].trim()),
                None => (*line, ""),
            },
        };
        let Some((name, prio)) = label_kind(label) else {
            continue;
        };
        // 名前だけの行（`Thickness`）は、表の欄として `:` かタブがあるか次の行が値のときだけ
        let raw = if rest.is_empty() {
            match lines[i + 1..].iter().find(|x| !x.is_empty()) {
                Some(n) if label_kind(n.split(':').next().unwrap_or("")).is_none() => *n,
                _ => continue,
            }
        } else {
            rest
        };
        if raw.len() > 80 || numbers(raw).is_empty() {
            continue;
        }
        // 有効径の「90%」などは寸法でない
        let value = if raw.contains('%') {
            None
        } else {
            parse_value(name, label, raw)
        };
        let slot = match name {
            "thickness" => 0,
            "diameter" => 1,
            "mount_thickness" => 2,
            "mount_diameter" => 3,
            _ => 4,
        };
        if let Some(v) = &value {
            if best[slot].as_ref().is_none_or(|(p, _)| prio < *p) {
                best[slot] = Some((prio, v.clone()));
            }
        }
        out.found.push(Reading {
            name,
            label: label.trim().to_string(),
            raw: raw.to_string(),
            value,
        });
    }
    out.thickness = best[0].take().and_then(|(_, v)| v.as_f64());
    out.diameter = best[1].take().map(|(_, v)| v);
    out.mount_thickness = best[2].take().and_then(|(_, v)| v.as_f64());
    out.mount_diameter = best[3].take().and_then(|(_, v)| v.as_f64());
    out.clear_aperture = best[4].take().and_then(|(_, v)| v.as_f64());
    out
}

/// 仕様表の枠の厚さ・外径（無ければ径の欄）・有効径から、枠付きの品の簡単な枠（長さ全体で有効径の穴）。
/// 座の位置は仕様表から分からないので、厚さ `thickness` のガラスを枠の中央に置く。ガラスの径 `glass` が
/// 分かれば保持径にする。値が足りない・外径が有効径以下なら None
pub fn page_frame(
    r: &PageRead,
    thickness: Option<f64>,
    glass: Option<f64>,
) -> Option<lensbench_project::MechSpec> {
    let len = r.mount_thickness.filter(|x| *x > 0.0)?;
    let ca = r.clear_aperture.filter(|x| *x > 0.0)?;
    let od = r
        .mount_diameter
        .or_else(|| r.diameter.as_ref().and_then(Value::as_f64))
        .filter(|x| *x > ca)?;
    let seat = thickness
        .filter(|t| *t > 0.0 && *t <= len)
        .map_or(0.0, |t| round6((len - t) / 2.0));
    Some(lensbench_project::MechSpec {
        bores: vec![lensbench_project::BoreSpec {
            z0: 0.0,
            z1: len,
            diameter: ca,
        }],
        length: len,
        outer_diameter: od,
        holds: Some(lensbench_project::HoldSpec {
            diameter: glass.filter(|g| *g >= ca && *g <= od).unwrap_or(ca),
            seat_z: seat,
            seat_back: false,
            max_diameter: 0.0,
            seat_kind: Default::default(),
        }),
        ..Default::default()
    })
}

/// 仕様表の値（STEP で分けた寸法と突き合わせる [`spec_check`]）[mm]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpecValues {
    pub thickness: Option<f64>,
    pub diameter: Option<f64>,
    pub mount_thickness: Option<f64>,
    pub mount_diameter: Option<f64>,
    pub clear_aperture: Option<f64>,
}

impl SpecValues {
    /// 読んだ仕様表の値を先に、無い値は品の `specs` から
    pub fn of(specs: &serde_json::Map<String, Value>, page: Option<&PageRead>) -> Self {
        let get = |k: &str| {
            page.and_then(|p| p.get(k))
                .or_else(|| specs.get(k).cloned())
                .and_then(|v| v.as_f64())
                .filter(|x| *x > 0.0 && x.is_finite())
        };
        SpecValues {
            thickness: get("thickness"),
            diameter: get("diameter"),
            mount_thickness: get("mount_thickness"),
            mount_diameter: get("mount_diameter"),
            clear_aperture: get("clear_aperture"),
        }
    }

    /// serve の params（`{"thickness": …, …}`）から
    pub fn from_value(v: &Value) -> Self {
        let m = v.as_object().cloned().unwrap_or_default();
        Self::of(&m, None)
    }

    pub fn to_value(&self) -> Value {
        let mut m = serde_json::Map::new();
        for (k, v) in [
            ("thickness", self.thickness),
            ("diameter", self.diameter),
            ("mount_thickness", self.mount_thickness),
            ("mount_diameter", self.mount_diameter),
            ("clear_aperture", self.clear_aperture),
        ] {
            if let Some(v) = v {
                m.insert(k.into(), json!(v));
            }
        }
        Value::Object(m)
    }

    /// 枠付きの品で、仕様の厚さ・径が枠の値か（枠の厚さ・外径の欄が無く、枠の長さ・外径と合う）。
    /// Thorlabs のマウント付きフィルタなどは「厚さ」「径」が枠の値
    fn frame_valued(&self, frame: Option<&lensbench_project::MechSpec>) -> (bool, bool) {
        let Some(f) = frame else {
            return (false, false);
        };
        let near = |a: Option<f64>, b: f64| a.is_some_and(|a| (a - b).abs() <= SPEC_TOL);
        (
            self.mount_thickness.is_none() && near(self.thickness, f.length),
            self.mount_diameter.is_none() && near(self.diameter, f.outer_diameter),
        )
    }
}

/// STEP と仕様表の値が同じとみなす差 [mm]（図面の寸法の丸め程度）
pub const SPEC_TOL: f64 = 0.05;

/// STEP の値と仕様表の値の突き合わせ 1 項目
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpecCmp {
    /// 項目（`thickness`・`diameter` はガラス、`mount_thickness`・`mount_diameter`・`clear_aperture` は枠）
    pub key: &'static str,
    pub step: f64,
    pub spec: f64,
    /// 仕様の値の欄（枠の値を「厚さ」「径」の欄に書く品では `thickness`・`diameter`）
    pub spec_key: &'static str,
}

impl SpecCmp {
    /// 合うか。有効径は品質を保証する範囲で、枠の穴（機構の開口）より小さいのが普通なので、仕様の値が穴より
    /// 大きい時だけ食い違いとする
    pub fn ok(&self) -> bool {
        if self.key == "clear_aperture" {
            self.spec <= self.step + SPEC_TOL
        } else {
            (self.step - self.spec).abs() <= SPEC_TOL
        }
    }

    /// 項目の名前（ユーザーに見せる）
    pub fn label(&self) -> &'static str {
        match self.key {
            "thickness" => "glass thickness",
            "diameter" => "glass diameter",
            "mount_thickness" => "mount thickness",
            "mount_diameter" => "mount outer diameter",
            _ => "clear aperture",
        }
    }

    /// 食い違いの説明（保存する品の notes に書く）
    pub fn note(&self) -> String {
        format!(
            "{what}: STEP {} mm, spec table {} mm (difference {} mm)",
            round6(self.step),
            round6(self.spec),
            round6(self.step - self.spec),
            what = self.label(),
        )
    }
}

/// STEP で測ったガラス（厚さ・径）と枠を、仕様表の値と突き合わせる。比べられる項目だけを返す。
/// 枠付きの品で仕様の「厚さ」「径」が枠の長さ・外径と合えば、それらは枠の値として比べる。
/// ガラスと枠が 1 つの立体（`merged`）のガラスの径は見えている径なので、仕様の径とは比べない
pub fn spec_check(
    thickness: Option<f64>,
    diameter: Option<f64>,
    frame: Option<&lensbench_project::MechSpec>,
    merged: bool,
    s: &SpecValues,
) -> Vec<SpecCmp> {
    let (ft, fd) = s.frame_valued(frame);
    let mut out = Vec::new();
    let mut push = |key, step: Option<f64>, spec: Option<f64>, spec_key| {
        if let (Some(step), Some(spec)) = (step, spec) {
            out.push(SpecCmp {
                key,
                step,
                spec,
                spec_key,
            });
        }
    };
    if !ft {
        push("thickness", thickness, s.thickness, "thickness");
    }
    if !fd && !merged {
        push("diameter", diameter, s.diameter, "diameter");
    }
    if let Some(f) = frame {
        let (mt, mtk) = if ft {
            (s.thickness, "thickness")
        } else {
            (s.mount_thickness, "mount_thickness")
        };
        push("mount_thickness", Some(f.length), mt, mtk);
        let (md, mdk) = if fd {
            (s.diameter, "diameter")
        } else {
            (s.mount_diameter, "mount_diameter")
        };
        push("mount_diameter", Some(f.outer_diameter), md, mdk);
        let clear = f
            .bores
            .iter()
            .map(|b| b.diameter)
            .fold(f64::INFINITY, f64::min);
        push(
            "clear_aperture",
            clear.is_finite().then_some(clear),
            s.clear_aperture,
            "clear_aperture",
        );
    }
    out
}

/// ガラスと枠が 1 つの立体の STEP で、STEP から分からないガラスの本当の径を仕様表で補う。
/// 仕様の径が枠の値でなく、見えている径以上で枠の外径より小さければその値
pub fn spec_glass_diameter(
    visible: f64,
    frame: &lensbench_project::MechSpec,
    s: &SpecValues,
) -> Option<f64> {
    let (_, fd) = s.frame_valued(Some(frame));
    s.diameter
        .filter(|_| !fd)
        .filter(|d| *d >= visible - SPEC_TOL && *d < frame.outer_diameter)
}

/// 品の簡易外形（カタログの `mech`）と、取った STEP から測った寸法の食い違い（長さ・外径・外形の形）。
/// 食い違いの説明の並び（空なら合う）。差は [`SPEC_TOL`] まで許す
pub fn cad_check(mech: &lensbench_project::MechSpec, s: &StepSize) -> Vec<String> {
    let mut v = Vec::new();
    let Some(f) = s.frame.as_ref().filter(|_| s.mech) else {
        return vec!["the mechanical dimensions can't be measured from the STEP (it has glass, no bore, or the like)".into()];
    };
    for (label, cat, step) in [
        ("length", mech.length, f.length),
        ("outer diameter", mech.outer_diameter, f.outer_diameter),
    ] {
        if cat > 0.0 && (cat - step).abs() > SPEC_TOL {
            v.push(format!(
                "{what}: catalog {} mm, STEP {} mm (difference {} mm)",
                cat,
                step,
                round6(step - cat),
                what = label,
            ));
        }
    }
    if mech.outline != f.outline {
        v.push(
            match (mech.outline.is_round(), f.outline.is_round()) {
                (true, true) => "outline: catalog round, STEP round",
                (true, false) => "outline: catalog round, STEP square",
                (false, true) => "outline: catalog square, STEP round",
                (false, false) => "outline: catalog square, STEP square",
            }
            .to_string(),
        );
    }
    v
}

/// 基板の名前からガラス（名前・ガラスのカタログ）。分からない基板は N-BK7 で代用し、代用なら true
pub fn material_glass(material: &str) -> (&'static str, &'static str, bool) {
    let m = material.to_ascii_lowercase();
    let has = |k: &str| m.contains(k);
    if has("fused silica") || has("7980") || has("fused quartz") || has("uvfs") {
        ("F_SILICA", "MISC", false)
    } else if has("n-bk7") || m.trim() == "bk7" || has("bk7") {
        ("N-BK7", "SCHOTT", false)
    } else if has("b270") || has("b 270") {
        ("B270", "SCHOTT", false)
    } else if has("caf2") || has("calcium fluoride") {
        ("CAF2", "MISC", false)
    } else if has("sapphire") {
        ("SAPPHIRE", "INFRARED", false)
    } else if has("baf2") || has("barium fluoride") {
        ("BAF2", "INFRARED", false)
    } else if has("germanium") {
        ("GERMANIUM", "INFRARED", false)
    } else if has("silicon") {
        ("SILICON", "INFRARED", false)
    } else if has("mgf2") || has("magnesium fluoride") {
        ("MGF2", "INFRARED", false)
    } else if has("znse") || has("zinc selenide") {
        ("ZNSE", "INFRARED", false)
    } else {
        ("N-BK7", "SCHOTT", true)
    }
}

/// 値の決め方（補足のメモに書く）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillFrom {
    /// 品ページの仕様表
    Page,
    /// 品ページの CAD（STEP）
    Step,
    /// ユーザーの入力
    Manual,
}

impl FillFrom {
    pub fn parse(s: &str) -> FillFrom {
        match s {
            "page" => FillFrom::Page,
            "step" => FillFrom::Step,
            _ => FillFrom::Manual,
        }
    }
    /// 要求の `from` に書く名前（[`FillFrom::parse`] の逆）
    pub fn key(self) -> &'static str {
        match self {
            FillFrom::Page => "page",
            FillFrom::Step => "step",
            FillFrom::Manual => "manual",
        }
    }
    fn text(self) -> &'static str {
        match self {
            FillFrom::Page => "the spec table of the product page",
            FillFrom::Step => "the STEP of the product page",
            FillFrom::Manual => "the user input",
        }
    }
}

/// 径の値（数か [幅, 高さ]）の半径（四角は長い辺の半分）
fn semi_of(d: &Value) -> Option<f64> {
    let x = match d {
        Value::Number(n) => n.as_f64()?,
        Value::Array(a) => a.iter().filter_map(Value::as_f64).fold(0.0, f64::max),
        _ => return None,
    };
    (x > 0.0 && x.is_finite()).then_some(x / 2.0)
}

/// 未完の品に足りない値を足して、普通の品（blocks つき）にする。
///
/// `thickness`・`diameter` は足りない値（`missing`）の分が要る（ほかは品の specs のまま）。
/// 鏡は平面鏡、ほかは基板（`specs.material`）の平行平板（分からない基板は N-BK7 で代用し、notes に書く）。
/// `checked` は値を確かめた日（YYYY-MM-DD）。`frame` は枠付きの品の枠（[`StepSize::frame`]・[`page_frame`]）で、
/// 品の `frame` に入れる（有効径 `clear_aperture` が無ければ枠の最小の内径を入れる）
pub fn complete(
    item: &UserItem,
    thickness: Option<f64>,
    diameter: Option<Value>,
    frame: Option<lensbench_project::MechSpec>,
    from: FillFrom,
    checked: &str,
) -> lensbench_core::Result<UserItem> {
    use lensbench_project::catalog_spec::ItemKind;
    let mut it = item.clone();
    for m in item.missing() {
        let ok = match m.as_str() {
            "thickness" => thickness.is_some_and(|t| t > 0.0 && t.is_finite()),
            "diameter" => diameter.as_ref().and_then(semi_of).is_some(),
            other => return Err(format!("value that can't be filled in: {other}").into()),
        };
        if !ok {
            return Err(format!("a value for {m} is needed").into());
        }
    }
    if let Some(t) = thickness.filter(|t| *t > 0.0 && t.is_finite()) {
        it.specs.insert("thickness".into(), json!(t));
    }
    if let Some(d) = diameter.filter(|d| semi_of(d).is_some()) {
        it.specs.insert("diameter".into(), d);
    }
    let t = it
        .specs
        .get("thickness")
        .and_then(Value::as_f64)
        .filter(|t| *t > 0.0);
    let semi = it
        .specs
        .get("diameter")
        .and_then(semi_of)
        .ok_or("no diameter (diameter)")?;
    let material = it
        .specs
        .get("material")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    // 四角い品（[幅, 高さ]）は矩形の開口、semi は対角の半分（描く大きさ）
    let rect = match it.specs.get("diameter") {
        Some(Value::Array(a)) if a.len() == 2 => match (a[0].as_f64(), a[1].as_f64()) {
            (Some(w), Some(h)) if w > 0.0 && h > 0.0 => Some((w / 2.0, h / 2.0)),
            _ => None,
        },
        _ => None,
    };
    let semi = rect.map_or(semi, |(hx, hy)| hx.hypot(hy));
    let ap = rect.map(|(hx, hy)| json!({ "type": "rect", "hx": hx, "hy": hy }));
    let surf = |mut v: Value| {
        if let Some(a) = &ap {
            v["aperture"] = a.clone();
        }
        v
    };
    let block = if it.kind == Some(ItemKind::Mirror) {
        json!({"type": "mirror", "surface": surf(json!({ "semi": semi })) })
    } else {
        let t = t.ok_or("no thickness (thickness)")?;
        let (glass, cat, sub) = material_glass(&material);
        if sub {
            it.notes.push(if material.is_empty() {
                "no substrate glass is given, so blocks use N-BK7 instead".to_string()
            } else {
                format!(
                    "the glass of substrate \"{material}\" is unknown, so blocks use N-BK7 instead"
                )
            });
        }
        if !it.glass_catalogs.iter().any(|c| c == cat) {
            it.glass_catalogs.push(cat.to_string());
        }
        json!({
            "type": "lens",
            "source": { "surfaces": [
                surf(json!({ "t": t, "medium": glass, "semi": semi })),
                surf(json!({ "semi": semi })),
            ] },
        })
    };
    let blocks = vec![serde_json::from_value(block).map_err(|e| format!("blocks: {e}"))?];
    let mut frame_spec = None;
    if let Some(f) = frame {
        f.validate().map_err(|e| format!("mount: {e}"))?;
        if f.bores.is_empty() {
            return Err("mount: no bores (bores)".into());
        }
        let clear = f
            .bores
            .iter()
            .map(|b| b.diameter)
            .fold(f64::INFINITY, f64::min);
        it.specs
            .entry("clear_aperture".to_string())
            .or_insert_with(|| json!(round6(clear)));
        if let (Some(h), Some(t)) = (f.holds, t) {
            let len = if f.length > 0.0 {
                f.length
            } else {
                f.bores.iter().map(|b| b.z1).fold(0.0, f64::max)
            };
            let z0 = h.front_z(t);
            if z0 < -1e-6 || z0 + t > len + 1e-6 {
                it.notes.push(format!(
                    "the glass ({} to {} mm) sticks out of the mount length {len} mm",
                    round6(z0),
                    round6(z0 + t)
                ));
            }
        }
        if from == FillFrom::Page {
            it.notes
                .push("the seat in the mount isn't in the spec table, so the glass is placed at the middle of the mount".into());
        }
        it.notes.push(format!(
            "split the mount from {what}: length {} mm, outer diameter {} mm, smallest inner diameter {} mm",
            f.length,
            f.outer_diameter,
            round6(clear),
            what = from.text(),
        ));
        frame_spec = Some(f);
    }
    let thick = item.missing().iter().any(|m| m == "thickness");
    let dia = item.missing().iter().any(|m| m != "thickness");
    let what = match (thick, dia) {
        (true, true) => "the thickness and diameter",
        (true, false) => "the thickness",
        _ => "the diameter",
    };
    it.notes.push(format!(
        "filled {what} from {e} ({checked})",
        e = from.text()
    ));
    if from != FillFrom::Manual && !it.url.is_empty() {
        it.source = it.url.clone();
    }
    if !checked.is_empty() {
        it.checked = checked.to_string();
    }
    if it.description.is_empty() {
        let d = match it.specs.get("diameter") {
            Some(Value::Array(a)) => a
                .iter()
                .map(|x| x.to_string())
                .collect::<Vec<_>>()
                .join(" × "),
            Some(x) => x.to_string(),
            None => "—".into(),
        };
        it.description = format!(
            "{}{}diameter {d} mm, thickness {} mm",
            it.title,
            if it.title.is_empty() { "" } else { ", " },
            t.map_or("—".into(), |x| format!("{x}")),
        );
    }
    it.body = lensbench_project::ItemBody::Optic {
        blocks,
        frame: frame_spec.map(|spec| lensbench_project::Frame {
            spec,
            reversed: false,
        }),
    };
    Ok(it)
}

/// UNIX 時刻（秒）の日付（YYYY-MM-DD、UTC）
pub fn date_of_unix(secs: u64) -> String {
    // Howard Hinnant の civil_from_days
    let z = (secs / 86400) as i64 + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}
