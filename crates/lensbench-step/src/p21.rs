//! ISO 10303-21（STEP の文字の形）の読み手。品の寸法の測り（[`crate::geom`]）と、書き出す STEP への写し
//! （lensbench-export の `step_embed`）が同じ表を使う（三角形にするのは haecceity）。
//!
//! - 注釈 `/* … */` と文字 `'…'`（`''` は引用符 1 つ）の中は読まない（注釈の中の `#5=…` で実体を上書きしない、
//!   文字の中の `;`・`#`・括弧を数えない）
//! - DATA 部は HEADER の終わり（最初の `ENDSEC;`）の後から探す（HEADER の文字の中の `DATA;` を拾わない）
//! - 括弧の入れ子は再帰でなく明示のスタックで読み、[`MAX_DEPTH`] より深い所は値を読まずに飛ばす（深い入れ子で
//!   スタックがあふれない）
//! - 実体の名前と列挙（`.T.`）は大文字にして比べる
//! - 角度（円錐の半頂角）は読むときに rad に直して持つ（文字も値も。角度の単位が度の STEP がある）。長さは元の単位のまま
use std::collections::{HashMap, HashSet};

/// STEP の 1 つの値
#[derive(Debug, Clone, PartialEq)]
pub enum Arg {
    Ref(u64),
    Num(f64),
    List(Vec<Arg>),
    /// .T.・.F.
    Bool(bool),
    /// 文字・ほかの列挙・`$`・`*`・型つきの値（`NAME(…)`）・[`MAX_DEPTH`] より深い括弧
    Other,
}

impl Arg {
    pub fn r(&self) -> Option<u64> {
        match self {
            Arg::Ref(r) => Some(*r),
            _ => None,
        }
    }
    pub fn num(&self) -> Option<f64> {
        match self {
            Arg::Num(x) => Some(*x),
            _ => None,
        }
    }
    pub fn list(&self) -> Option<&[Arg]> {
        match self {
            Arg::List(v) => Some(v),
            _ => None,
        }
    }
}

/// 括弧の入れ子の深さの上限（これより深い所は読み飛ばす）
pub const MAX_DEPTH: usize = 64;

/// 実体の部分（名前と値の並び）。単純な実体は部分 1 つ、複合の実体 `(A(…) B(…))` は 2 つ以上
pub type Part = (String, Vec<Arg>);

/// 1 つの実体
#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    /// `=` の後ろ・`;` の前の文字（前後の空白と改行を除き、円錐の半頂角を rad に直し、ほかは元のまま。書き出しへの写しに使う）
    pub body: String,
    /// 読んだ部分
    pub parts: Vec<Part>,
}

/// 読んだ STEP（実体の番号 → 実体）と長さの単位
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StepFile {
    ents: HashMap<u64, Entity>,
    unit_mm: f64,
}

impl StepFile {
    /// STEP の文字を読む。DATA 部が無ければ誤り
    pub fn parse(text: &str) -> Result<StepFile, String> {
        let text = strip_comments(text);
        let from = match (text.find("HEADER;"), text.find("ENDSEC;")) {
            (Some(h), Some(e)) if h < e => e + 7,
            _ => 0,
        };
        let Some(data) = text[from..].find("DATA;").map(|k| k + from) else {
            return Err("no DATA section in the STEP".into());
        };
        let body = &text[data + 5..];
        let b = body.as_bytes();
        let mut ents = HashMap::new();
        let mut i = 0;
        while i < b.len() {
            // #n = 本体 ;
            if b[i] != b'#' {
                i += 1;
                continue;
            }
            let st = i + 1;
            let mut j = st;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let Some(id) = body[st..j].parse::<u64>().ok() else {
                i = j.max(i + 1);
                continue;
            };
            skip_ws(b, &mut j);
            if j >= b.len() || b[j] != b'=' {
                i = j;
                continue;
            }
            let b0 = j + 1;
            let end = record_end(b, b0);
            let text = body[b0..end].trim().replace(['\r', '\n'], "");
            let parts = parse_parts(text.as_bytes());
            if !parts.is_empty() || !text.is_empty() {
                ents.insert(id, Entity { body: text, parts });
            }
            i = end + 1;
        }
        let unit_mm = unit_mm(&ents);
        let rad = unit_rad(&ents);
        if rad != 1.0 {
            for e in ents.values_mut() {
                cone_to_rad(e, rad);
            }
        }
        Ok(StepFile { ents, unit_mm })
    }

    /// 長さの単位の倍率（mm へ）
    pub fn unit_mm(&self) -> f64 {
        self.unit_mm
    }

    pub fn get(&self, id: u64) -> Option<&Entity> {
        self.ents.get(&id)
    }

    /// 実体の部分（無ければ None）
    pub fn parts(&self, id: u64) -> Option<&[Part]> {
        self.ents.get(&id).map(|e| e.parts.as_slice())
    }

    pub fn contains(&self, id: u64) -> bool {
        self.ents.contains_key(&id)
    }

    pub fn len(&self) -> usize {
        self.ents.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ents.is_empty()
    }

    /// 実体の番号（小さい順。読む順で結果が変わらないように）
    pub fn ids(&self) -> impl Iterator<Item = u64> + '_ {
        let mut v: Vec<u64> = self.ents.keys().copied().collect();
        v.sort_unstable();
        v.into_iter()
    }

    /// (番号, 部分) の並び（番号の小さい順）
    pub fn iter(&self) -> impl Iterator<Item = (u64, &[Part])> + '_ {
        let mut v: Vec<(u64, &[Part])> = self
            .ents
            .iter()
            .map(|(k, e)| (*k, e.parts.as_slice()))
            .collect();
        v.sort_unstable_by_key(|x| x.0);
        v.into_iter()
    }

    /// roots から参照で辿れる実体だけの写し（書き出しへの写しに要る分だけを持つ）
    pub fn subset(&self, roots: impl IntoIterator<Item = u64>) -> StepFile {
        let mut seen = HashSet::new();
        let mut stack: Vec<u64> = roots.into_iter().collect();
        let mut ents = HashMap::new();
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Some(e) = self.ents.get(&id) else {
                continue;
            };
            stack.extend(refs(&e.body).into_iter().filter(|r| !seen.contains(r)));
            ents.insert(id, e.clone());
        }
        StepFile {
            ents,
            unit_mm: self.unit_mm,
        }
    }

    /// 殻の実体 `id` の面を持つ殻（`ORIENTED_CLOSED_SHELL`・`ORIENTED_OPEN_SHELL` は中の殻、ほかは `id`）
    pub fn base_shell(&self, id: u64) -> u64 {
        self.parts(id)
            .and_then(|ps| ps.iter().find(|(n, _)| n.starts_with("ORIENTED_")))
            .and_then(|(_, a)| a.get(2).and_then(Arg::r))
            .unwrap_or(id)
    }

    /// 殻 `shells`（[`StepFile::base_shell`] の番号）だけを並べた 1 つの面のモデルの STEP の文字（詳しい形を三角形に
    /// する haecceity に渡す。実体の番号は元のまま、長さの単位も元のまま、角度は rad）。元の HEADER・製品・置き方は
    /// 持たない。文字の中身は捨て、名前の `$` は `''` に書く。空の並び `()` を持つ実体（境の無い面 = 球の全体など）と、
    /// それか無い番号に参照でたどり着く実体は書かず、殻の面の並びからも除く（1 つでも読めない面があると、
    /// ファイルごと断られる）
    pub fn shells_text(&self, shells: &[u64]) -> String {
        let mut s = String::from(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\n\
             FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n",
        );
        let list = |ids: &[u64]| {
            let v: Vec<String> = ids.iter().map(|id| format!("#{id}")).collect();
            v.join(",")
        };
        let mut plains: HashMap<u64, String> = HashMap::with_capacity(self.ents.len());
        // 書けない番号と、番号 → それを参照する実体（殻は、残る面だけで下に書き直すので入れない）
        let mut broken: Vec<u64> = Vec::new();
        let mut users: HashMap<u64, Vec<u64>> = HashMap::new();
        for (id, e) in &self.ents {
            let Some(b) = plain(&e.body) else {
                broken.push(*id);
                continue;
            };
            if !shells.contains(id) {
                for r in refs(&b) {
                    users.entry(r).or_default().push(*id);
                }
            }
            plains.insert(*id, b);
        }
        broken.extend(users.keys().filter(|r| !self.contains(**r)));
        while let Some(id) = broken.pop() {
            plains.remove(&id);
            broken.extend(users.remove(&id).into_iter().flatten());
        }
        let mut kept = Vec::new();
        for &id in shells {
            let faces: Vec<u64> = self
                .shell_faces(id)
                .into_iter()
                .filter(|f| plains.contains_key(f))
                .collect();
            if faces.is_empty() {
                continue;
            }
            let open = self
                .parts(id)
                .is_some_and(|ps| ps.iter().any(|(n, _)| n == "OPEN_SHELL"));
            let name = if open { "OPEN_SHELL" } else { "CLOSED_SHELL" };
            plains.insert(id, format!("{name}('',({}))", list(&faces)));
            kept.push(id);
        }
        let mut ids: Vec<u64> = plains.keys().copied().collect();
        ids.sort_unstable();
        for id in &ids {
            s += &format!("#{id}={};\n", plains[id]);
        }
        // 足す実体の番号: 続けて空いている最初の所（番号は u64 の最大まであり得る）
        const EXTRA: usize = 17;
        let mut n = 1u64;
        for &id in &ids {
            if id.saturating_sub(n) >= EXTRA as u64 {
                break;
            }
            n = n.max(id.saturating_add(1));
        }
        let r = |k: u64| format!("#{}", n + k);
        let unit = if self.unit_mm == 1.0 {
            "(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))".to_string()
        } else {
            format!(
                "(CONVERSION_BASED_UNIT('',{})LENGTH_UNIT()NAMED_UNIT({}))",
                r(1),
                r(2)
            )
        };
        let extra: [String; EXTRA] = [
            "(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))".to_string(),
            format!("LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE({:?}),{})", self.unit_mm, r(0)),
            "DIMENSIONAL_EXPONENTS(1.,0.,0.,0.,0.,0.,0.)".into(),
            unit,
            "(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))".into(),
            "(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())".into(),
            format!(
                "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT(({},{},{}))REPRESENTATION_CONTEXT('',''))",
                r(3), r(4), r(5)
            ),
            format!("SHELL_BASED_SURFACE_MODEL('',({}))", list(&kept)),
            format!("MANIFOLD_SURFACE_SHAPE_REPRESENTATION('',({}),{})", r(7), r(6)),
            "APPLICATION_CONTEXT('')".into(),
            format!("PRODUCT_CONTEXT('',{},'mechanical')", r(9)),
            format!("PRODUCT('','','',({}))", r(10)),
            format!("PRODUCT_DEFINITION_FORMATION('','',{})", r(11)),
            format!("PRODUCT_DEFINITION_CONTEXT('',{},'design')", r(9)),
            format!("PRODUCT_DEFINITION('','',{},{})", r(12), r(13)),
            format!("PRODUCT_DEFINITION_SHAPE('','',{})", r(14)),
            format!("SHAPE_DEFINITION_REPRESENTATION({},{})", r(15), r(8)),
        ];
        for (k, b) in (0..).zip(&extra) {
            s += &format!("{}={b};\n", r(k));
        }
        s + "ENDSEC;\nEND-ISO-10303-21;\n"
    }

    /// 殻の実体 `id` の面の番号（書いてある順）
    pub fn shell_faces(&self, id: u64) -> Vec<u64> {
        self.parts(id)
            .into_iter()
            .flatten()
            .flat_map(|(_, args)| args.iter().filter_map(Arg::list))
            .flatten()
            .filter_map(Arg::r)
            .collect()
    }
}

/// [`StepFile::shells_text`] の実体の本体: 文字の中身を捨て、型の名前のすぐ後の `$`（幾何と位相の実体では名前）を `''` に。
/// 空の並びを持てば None
fn plain(body: &str) -> Option<String> {
    let mut out: Vec<u8> = Vec::with_capacity(body.len());
    let b = body.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        i += 1;
        // 開いた括弧の直後か。その前が型の名前か
        let opened = out.last() == Some(&b'(');
        let named = opened
            && (out.len() > 1)
            && matches!(out[out.len() - 2], b'_' | b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9');
        match c {
            b'\'' => {
                // 文字の終わり（`''` は引用符 1 つ）まで飛ばす
                while i < b.len() && (b[i] != b'\'' || b.get(i + 1) == Some(&b'\'')) {
                    i += if b[i] == b'\'' { 2 } else { 1 };
                }
                i += 1;
                out.extend(b"''");
            }
            b'$' if named => out.extend(b"''"),
            b')' if opened && !named => return None,
            c if c.is_ascii_whitespace() => {}
            c => out.push(c),
        }
    }
    String::from_utf8(out).ok()
}

/// 本体の参照（文字の外の #番号）
pub fn refs(body: &str) -> Vec<u64> {
    let b = body.as_bytes();
    let mut v = Vec::new();
    let mut in_str = false;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\'' => in_str = !in_str,
            b'#' if !in_str => {
                let st = i + 1;
                let mut j = st;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                if let Ok(n) = body[st..j].parse() {
                    v.push(n);
                }
                i = j;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    v
}

/// 単純な実体の型と、上の段の引数（文字のまま）。複合の実体（`(` で始まる）は None
pub fn split(body: &str) -> Option<(&str, Vec<&str>)> {
    let open = body.find('(')?;
    let ty = body[..open].trim();
    if ty.is_empty() || !body.ends_with(')') {
        return None;
    }
    let inner = &body[open + 1..body.len() - 1];
    let b = inner.as_bytes();
    let mut args = Vec::new();
    let (mut depth, mut in_str, mut st) = (0i64, false, 0);
    for (i, &c) in b.iter().enumerate() {
        match c {
            b'\'' => in_str = !in_str,
            b'(' if !in_str => depth += 1,
            b')' if !in_str => depth -= 1,
            b',' if !in_str && depth == 0 => {
                args.push(inner[st..i].trim());
                st = i + 1;
            }
            _ => {}
        }
    }
    args.push(inner[st..].trim());
    Some((ty, args))
}

/// 実体 id の部分 name の値
fn part_of<'a>(ents: &'a HashMap<u64, Entity>, id: u64, name: &str) -> Option<&'a [Arg]> {
    let (_, a) = ents.get(&id)?.parts.iter().find(|(n, _)| n == name)?;
    Some(a)
}

/// 形の文脈（`GLOBAL_UNIT_ASSIGNED_CONTEXT`）が使う、部分 kind を持つ単位。ファイルに定義だけがあって使っていない単位は見ない
fn used_unit(ents: &HashMap<u64, Entity>, kind: &str) -> Option<u64> {
    const CTX: &str = "GLOBAL_UNIT_ASSIGNED_CONTEXT";
    let mut ctx: Vec<u64> = (ents.keys().copied())
        .filter(|c| part_of(ents, *c, CTX).is_some())
        .collect();
    ctx.sort_unstable();
    ctx.into_iter().find_map(|c| {
        let units = part_of(ents, c, CTX)?.first()?.list()?;
        (units.iter().filter_map(Arg::r)).find(|u| part_of(ents, *u, kind).is_some())
    })
}

/// 実体の文 body の中の、型つきの値・部分 `name(…)` の括弧の中（中に括弧の無いもの。`name` で始まる長い名前は飛ばす）
fn typed<'a>(body: &'a str, name: &str) -> Option<&'a str> {
    (body.match_indices(name)).find_map(|(i, _)| {
        let v = body[i + name.len()..].trim_start().strip_prefix('(')?;
        Some(v.split_once(')')?.0.trim())
    })
}

/// 長さの単位（mm へ）。形の文脈が使う `LENGTH_UNIT` の倍率。文脈に長さの単位が無いファイルは、書いてあるインチ・SI の
/// 単位から（どれも無ければ mm）
fn unit_mm(ents: &HashMap<u64, Entity>) -> f64 {
    if let Some(k) = used_unit(ents, "LENGTH_UNIT").and_then(|u| length_mm(ents, u, 0)) {
        return k;
    }
    let mut ids: Vec<u64> = ents.keys().copied().collect();
    ids.sort_unstable();
    let known = |name: &str| {
        (ids.iter())
            .filter(|id| part_of(ents, **id, name).is_some())
            .find_map(|id| length_mm(ents, *id, 0))
    };
    known("CONVERSION_BASED_UNIT")
        .or_else(|| known("SI_UNIT"))
        .unwrap_or(1.0)
}

/// 長さの単位の実体 id の倍率（mm へ）。長さの単位でなければ None
fn length_mm(ents: &HashMap<u64, Entity>, id: u64, depth: usize) -> Option<f64> {
    let e = ents.get(&id)?;
    if let Some(a) = part_of(ents, id, "CONVERSION_BASED_UNIT") {
        // CONVERSION_BASED_UNIT('INCH',#n)、#n=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#mm)
        let by_measure = || {
            let m = ents.get(&a.get(1)?.r()?)?;
            let k: f64 = typed(&m.body, "LENGTH_MEASURE")?.parse().ok()?;
            let base = (m.parts.iter().flat_map(|(_, a)| a)).find_map(Arg::r)?;
            // 単位が自分を元にする壊れたファイルで止まる
            let base = (depth < 4).then(|| length_mm(ents, base, depth + 1))??;
            Some(k * base).filter(|k| k.is_finite() && *k > 0.0)
        };
        let name = typed(&e.body, "CONVERSION_BASED_UNIT")?;
        let inch = || {
            let n = name.split('\'').nth(1)?.trim();
            n.eq_ignore_ascii_case("INCH").then_some(25.4)
        };
        return by_measure().or_else(inch);
    }
    part_of(ents, id, "SI_UNIT")?;
    let (prefix, unit) = typed(&e.body, "SI_UNIT")?.split_once(',')?;
    if unit.trim() != ".METRE." {
        return None;
    }
    Some(match prefix.trim() {
        "$" => 1e3,
        ".KILO." => 1e6,
        ".DECI." => 1e2,
        ".CENTI." => 10.0,
        ".MILLI." => 1.0,
        ".MICRO." => 1e-3,
        ".NANO." => 1e-6,
        _ => return None,
    })
}

/// 角度の単位（rad へ）。形の文脈が使う `PLANE_ANGLE_UNIT` が変換の単位（度など）ならその倍率、SI か書いて無ければ 1
fn unit_rad(ents: &HashMap<u64, Entity>) -> f64 {
    // CONVERSION_BASED_UNIT('DEGREE',#n)、#n=PLANE_ANGLE_MEASURE_WITH_UNIT(PLANE_ANGLE_MEASURE(0.01745…),#rad)
    used_unit(ents, "PLANE_ANGLE_UNIT")
        .and_then(|u| part_of(ents, u, "CONVERSION_BASED_UNIT")?.get(1)?.r())
        .and_then(|m| {
            let (_, v) = (ents.get(&m)?.body).split_once("PLANE_ANGLE_MEASURE(")?;
            v.split_once(')')?.0.trim().parse::<f64>().ok()
        })
        .filter(|k| k.is_finite() && *k > 0.0)
        .unwrap_or(1.0)
}

/// 円錐の面なら、半頂角（`CONICAL_SURFACE` の最後の引数。複合の実体の部分でも最後）に rad への倍率 k を掛ける
fn cone_to_rad(e: &mut Entity, k: f64) {
    const CONE: &str = "CONICAL_SURFACE";
    let Some((_, args)) = e.parts.iter_mut().find(|(n, _)| n == CONE) else {
        return;
    };
    let Some(Arg::Num(angle)) = args.last_mut() else {
        return;
    };
    let b = e.body.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\'' => skip_string(b, &mut i),
            c if c.is_ascii_alphabetic() => {
                let cone = read_name(b, &mut i) == CONE;
                skip_ws(b, &mut i);
                if cone && b.get(i) == Some(&b'(') {
                    let open = i;
                    skip_group(b, &mut i);
                    // 閉じていない括弧（途中で切れた記録）は書き直せないので、そのまま
                    let close = i - 1;
                    if b.get(close) != Some(&b')') {
                        return;
                    }
                    let Some(comma) = e.body[open..close].rfind(',') else {
                        return;
                    };
                    *angle *= k;
                    // 指数の形なら必ず小数点が付く（STEP の実数の決まり）
                    e.body
                        .replace_range(open + comma + 1..close, &format!("{angle:.16E}"));
                    return;
                }
                continue;
            }
            _ => {}
        }
        i += 1;
    }
}

fn skip_ws(b: &[u8], j: &mut usize) {
    while *j < b.len() && b[*j].is_ascii_whitespace() {
        *j += 1;
    }
}

/// 文字の外の最初の `;` の位置（無ければ末尾）
fn record_end(b: &[u8], from: usize) -> usize {
    let mut q = from;
    let mut in_str = false;
    while q < b.len() {
        match b[q] {
            b'\'' => in_str = !in_str,
            b';' if !in_str => return q,
            _ => {}
        }
        q += 1;
    }
    b.len()
}

/// 注釈 `/* … */` を空白 1 つに（文字 '…' の中は残す）
fn strip_comments(t: &str) -> std::borrow::Cow<'_, str> {
    if !t.contains("/*") {
        return std::borrow::Cow::Borrowed(t);
    }
    let b = t.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    let mut quoted = false;
    while i < b.len() {
        if quoted {
            out.push(b[i]);
            if b[i] == b'\'' {
                if b.get(i + 1) == Some(&b'\'') {
                    out.push(b'\'');
                    i += 1;
                } else {
                    quoted = false;
                }
            }
            i += 1;
        } else if b[i] == b'\'' {
            quoted = true;
            out.push(b[i]);
            i += 1;
        } else if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i < b.len() && !(b[i] == b'*' && b.get(i + 1) == Some(&b'/')) {
                i += 1;
            }
            i += 2;
            out.push(b' ');
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    std::borrow::Cow::Owned(String::from_utf8_lossy(&out).into_owned())
}

/// 名前（英数字と _）を読み、大文字にする
fn read_name(b: &[u8], j: &mut usize) -> String {
    let ns = *j;
    while *j < b.len() && (b[*j].is_ascii_alphanumeric() || b[*j] == b'_') {
        *j += 1;
    }
    String::from_utf8_lossy(&b[ns..*j]).to_ascii_uppercase()
}

/// 本体（`NAME(…)` か `(NAME(…) NAME(…) …)`）の部分
fn parse_parts(b: &[u8]) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut j = 0;
    skip_ws(b, &mut j);
    let compound = j < b.len() && b[j] == b'(';
    if compound {
        j += 1;
    }
    loop {
        skip_ws(b, &mut j);
        if j >= b.len() || b[j] == b')' {
            break;
        }
        let name = read_name(b, &mut j);
        skip_ws(b, &mut j);
        if j < b.len() && b[j] == b'(' {
            let args = parse_args(b, &mut j);
            if !name.is_empty() {
                parts.push((name, args));
            }
        } else if name.is_empty() {
            break;
        }
        if !compound {
            break;
        }
    }
    parts
}

/// s[*i] の '(' に対応する ')' の後へ進む（文字の中の括弧は数えない）
fn skip_group(s: &[u8], i: &mut usize) {
    let mut depth = 0usize;
    while *i < s.len() {
        match s[*i] {
            b'(' => depth += 1,
            b')' => {
                if depth <= 1 {
                    *i += 1;
                    return;
                }
                depth -= 1;
            }
            b'\'' => skip_string(s, i),
            _ => {}
        }
        *i += 1;
    }
}

/// s[*i] の `'` から、閉じる `'` へ進む（`''` は引用符 1 つ）
fn skip_string(s: &[u8], i: &mut usize) {
    *i += 1;
    while *i < s.len() {
        if s[*i] == b'\'' {
            if s.get(*i + 1) == Some(&b'\'') {
                *i += 2;
                continue;
            }
            break;
        }
        *i += 1;
    }
}

/// `(a,b,(c,d))` の中身を値の並びに。s[*i] は '('。入れ子は明示のスタックで読む
pub fn parse_args(s: &[u8], i: &mut usize) -> Vec<Arg> {
    // (値の並び, 型つきの値の中か)。型つきの値の中身は読んで捨てる
    let mut stack: Vec<(Vec<Arg>, bool)> = vec![(Vec::new(), false)];
    *i += 1;
    loop {
        while *i < s.len() && (s[*i].is_ascii_whitespace() || s[*i] == b',') {
            *i += 1;
        }
        if *i >= s.len() {
            // 閉じていない: 読めた所まで
            while stack.len() > 1 {
                let (v, typed) = stack.pop().expect("1 段以上");
                let top = &mut stack.last_mut().expect("1 段以上").0;
                top.push(if typed { Arg::Other } else { Arg::List(v) });
            }
            return stack.pop().map(|x| x.0).unwrap_or_default();
        }
        match s[*i] {
            b')' => {
                *i += 1;
                let (v, typed) = stack.pop().expect("1 段以上");
                match stack.last_mut() {
                    None => return v,
                    Some(top) => top.0.push(if typed { Arg::Other } else { Arg::List(v) }),
                }
            }
            b'(' => {
                if stack.len() > MAX_DEPTH {
                    skip_group(s, i);
                    stack.last_mut().expect("1 段以上").0.push(Arg::Other);
                } else {
                    *i += 1;
                    stack.push((Vec::new(), false));
                }
            }
            b'\'' => {
                skip_string(s, i);
                *i += 1;
                stack.last_mut().expect("1 段以上").0.push(Arg::Other);
            }
            b'#' => {
                *i += 1;
                let st = *i;
                while *i < s.len() && s[*i].is_ascii_digit() {
                    *i += 1;
                }
                let n = std::str::from_utf8(&s[st..*i])
                    .ok()
                    .and_then(|x| x.parse().ok());
                stack
                    .last_mut()
                    .expect("1 段以上")
                    .0
                    .push(n.map_or(Arg::Other, Arg::Ref));
            }
            c if c == b'-'
                || c == b'+'
                || c == b'.' && s.get(*i + 1).is_some_and(u8::is_ascii_digit)
                || c.is_ascii_digit() =>
            {
                let st = *i;
                *i += 1;
                while *i < s.len()
                    && (s[*i].is_ascii_digit() || matches!(s[*i], b'.' | b'e' | b'E' | b'-' | b'+'))
                {
                    *i += 1;
                }
                let x = std::str::from_utf8(&s[st..*i])
                    .ok()
                    .and_then(|x| x.parse::<f64>().ok());
                stack
                    .last_mut()
                    .expect("1 段以上")
                    .0
                    .push(x.map_or(Arg::Other, Arg::Num));
            }
            _ => {
                // 列挙（.T.）・$・* ・型つきの値（名前(...)）
                let st = *i;
                while *i < s.len() && !matches!(s[*i], b',' | b')' | b'(') {
                    *i += 1;
                }
                let tok = std::str::from_utf8(&s[st..*i])
                    .unwrap_or("")
                    .trim()
                    .to_ascii_uppercase();
                if *i < s.len() && s[*i] == b'(' {
                    if stack.len() > MAX_DEPTH {
                        skip_group(s, i);
                        stack.last_mut().expect("1 段以上").0.push(Arg::Other);
                    } else {
                        *i += 1;
                        stack.push((Vec::new(), true));
                    }
                } else {
                    stack
                        .last_mut()
                        .expect("1 段以上")
                        .0
                        .push(match tok.as_str() {
                            ".T." => Arg::Bool(true),
                            ".F." => Arg::Bool(false),
                            _ => Arg::Other,
                        });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 番号の並びは読む順・表の作りによらず小さい順（測る側が並びで同じ値の候補を選ぶので、回によって結果が変わらないように）
    #[test]
    fn ids_and_iter_are_in_number_order() {
        let mut t = String::from("ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n");
        // 番号を飛ばし飛ばし、逆の順に書く
        for i in (1..=200u64).rev() {
            t.push_str(&format!("#{}=CARTESIAN_POINT('',(0.,0.,{i}.));\n", i * 7));
        }
        t.push_str("ENDSEC;");
        let want: Vec<u64> = (1..=200u64).map(|i| i * 7).collect();
        for _ in 0..5 {
            let f = StepFile::parse(&t).unwrap();
            assert_eq!(f.ids().collect::<Vec<_>>(), want);
            assert_eq!(f.iter().map(|x| x.0).collect::<Vec<_>>(), want);
        }
    }

    #[test]
    fn entities_split_refs() {
        let t = "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n#1=CARTESIAN_POINT('a;b',(1.,2.,\n3.));\n#2 = circle('',#3,2.5);\n#3=(A()B(#1));\nENDSEC;";
        let f = StepFile::parse(t).unwrap();
        assert_eq!(f.get(1).unwrap().body, "CARTESIAN_POINT('a;b',(1.,2.,3.))");
        assert_eq!(
            f.parts(1).unwrap()[0],
            (
                "CARTESIAN_POINT".into(),
                vec![
                    Arg::Other,
                    Arg::List(vec![Arg::Num(1.0), Arg::Num(2.0), Arg::Num(3.0)])
                ]
            )
        );
        // 名前は大文字にする
        assert_eq!(f.parts(2).unwrap()[0].0, "CIRCLE");
        assert_eq!(
            split(&f.get(2).unwrap().body).unwrap(),
            ("circle", vec!["''", "#3", "2.5"])
        );
        assert!(split(&f.get(3).unwrap().body).is_none());
        assert_eq!(refs(&f.get(3).unwrap().body), vec![1]);
        let p3: Vec<&str> = f.parts(3).unwrap().iter().map(|p| p.0.as_str()).collect();
        assert_eq!(p3, ["A", "B"]);
        // 辿れる実体だけ
        let sub = f.subset([3]);
        assert!(sub.contains(1) && sub.contains(3) && !sub.contains(2));
    }

    /// 無い番号・空の並びにたどり着く面だけを殻から除き、循環する参照でも終わる。足す実体の番号はあふれず、重ならない
    #[test]
    fn shells_text_leaves_out_faces_that_cannot_be_read() {
        let big = u64::MAX;
        let t = format!(
            "DATA;\n#1=CLOSED_SHELL('',(#2,#3,#4,#5));\n#2=ADVANCED_FACE('',(#6),#7,.T.);\n\
             #3=ADVANCED_FACE('',(#8),#7,.T.);\n#4=ADVANCED_FACE('',(#6),#99,.T.);\n\
             #5=ADVANCED_FACE('',(#10),#7,.T.);\n#6=FACE_BOUND('',#{big},.T.);\n#7=PLANE('',#7);\n\
             #8=FACE_BOUND('',#9,.T.);\n#9=EDGE_LOOP('',());\n#10=FACE_BOUND('',#11,.T.);\n\
             #11=EDGE_LOOP('',(#12));\n#12=ORIENTED_EDGE('',*,*,#98,.T.);\n\
             #{big}=EDGE_LOOP('',(#7));\nENDSEC;\n"
        );
        let f = StepFile::parse(&t).unwrap();
        let out = StepFile::parse(&f.shells_text(&[1])).unwrap();
        assert_eq!(out.shell_faces(1), [2]);
        assert!([3, 4, 5, 8, 9, 10, 11, 12].iter().all(|id| {
            // 番号の空いた所には、足した実体が入ることがある
            out.get(*id)
                .is_none_or(|e| e.body != f.get(*id).unwrap().body)
        }));
        assert_eq!(out.len(), 5 + 17);
        for (id, e) in &out.ents {
            assert!(refs(&e.body).iter().all(|r| out.contains(*r)), "#{id}");
        }
    }

    /// 深い括弧の入れ子でスタックがあふれず、注釈の中の実体（#5 の上書き）を読まない。文字の中の注釈・;・# は文字
    #[test]
    fn deep_nesting_comments_and_strings() {
        let deep = format!(
            "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n#1=X({}1{});\n#2=CARTESIAN_POINT('',(1.,2.,3.));\nENDSEC;\n",
            "(".repeat(300_000),
            ")".repeat(300_000)
        );
        let f = StepFile::parse(&deep).unwrap();
        assert!(f.contains(1) && f.contains(2));
        let c = "ISO-10303-21;\nHEADER;\nFILE_NAME('DATA;','',(''),(''),'','','');\nENDSEC;\nDATA;\n\
#5=CIRCLE('',#4,12.7);\n/* #5=CIRCLE('',#4,99.); */\n#6=X('/* not a comment */');\n#7=Y('it''s;#9',#5);\nENDSEC;\n";
        let f = StepFile::parse(c).unwrap();
        assert!(matches!(f.parts(5).unwrap()[0].1[2], Arg::Num(r) if r == 12.7));
        assert_eq!(f.get(6).unwrap().body, "X('/* not a comment */')");
        assert_eq!(refs(&f.get(7).unwrap().body), vec![5]);
        assert_eq!(f.parts(7).unwrap()[0].1, vec![Arg::Other, Arg::Ref(5)]);
        assert!(StepFile::parse("not a step").is_err());
    }

    #[test]
    fn typed_values_enums_and_units() {
        let t = "DATA;\n#1=A(.t.,.F.,$,*,LENGTH_MEASURE(2.5),#2,(#3,(4.)));\n#2=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));\nENDSEC;";
        let f = StepFile::parse(t).unwrap();
        assert_eq!(
            f.parts(1).unwrap()[0].1,
            vec![
                Arg::Bool(true),
                Arg::Bool(false),
                Arg::Other,
                Arg::Other,
                Arg::Other,
                Arg::Ref(2),
                Arg::List(vec![Arg::Ref(3), Arg::List(vec![Arg::Num(4.0)])]),
            ]
        );
        assert_eq!(f.unit_mm(), 1.0);
        // 文脈の角度の単位が度なら、円錐の半頂角（単純・複合の実体）を文字も値も rad に。使っていない度の定義は見ない
        let cones = |unit: &str| {
            let t = format!(
                "DATA;\n#1=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));\n\
#2=PLANE_ANGLE_MEASURE_WITH_UNIT(PLANE_ANGLE_MEASURE(0.0174532925199433),#1);\n\
#3=(CONVERSION_BASED_UNIT('DEGREE',#2)NAMED_UNIT(#9)PLANE_ANGLE_UNIT());\n\
#4=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#8,{unit}))REPRESENTATION_CONTEXT('',''));\n\
#5=CONICAL_SURFACE('CONICAL_SURFACE(1,2)',#6,2.5,45.);\n\
#6=(CONICAL_SURFACE(2.5,45.)ELEMENTARY_SURFACE(#7)SURFACE());\nENDSEC;"
            );
            let f = StepFile::parse(&t).unwrap();
            [5, 6].map(|id| {
                let e = f.get(id).unwrap();
                let (_, a) = (e.parts.iter()).find(|p| p.0 == "CONICAL_SURFACE").unwrap();
                let v = a.last().and_then(Arg::num).unwrap();
                // 書き直した文字を読み直しても同じ値で、ほかの引数は変わらない
                let again = parse_parts(e.body.as_bytes());
                assert_eq!(again, e.parts);
                assert_eq!(a[a.len() - 2], Arg::Num(2.5));
                v
            })
        };
        // 途中で切れた記録（閉じていない括弧）でも落ちない
        for cut in ["2.5,45.,", "2.5,45.", "2.5,(45.", "2.5,45.,'a", "2.5,45.,'"] {
            let t = format!(
                "DATA;\n#1=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));\n\
#2=PLANE_ANGLE_MEASURE_WITH_UNIT(PLANE_ANGLE_MEASURE(0.0174532925199433),#1);\n\
#3=(CONVERSION_BASED_UNIT('DEGREE',#2)NAMED_UNIT(#9)PLANE_ANGLE_UNIT());\n\
#4=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#8,#3))REPRESENTATION_CONTEXT('',''));\n\
#5=CONICAL_SURFACE({cut};\n"
            );
            StepFile::parse(&t).unwrap();
        }
        assert_eq!(cones("#1"), [45.0; 2]);
        for v in cones("#3") {
            assert!((v - std::f64::consts::FRAC_PI_4).abs() < 1e-12, "{v}");
        }
        let inch = "DATA;\n#1=CONVERSION_BASED_UNIT( 'INCH' ,#2);\nENDSEC;";
        assert_eq!(StepFile::parse(inch).unwrap().unit_mm(), 25.4);
    }

    /// 長さの単位は形の文脈が使うものだけを見る（インチの定義や文字があるだけの mm のファイルを拡大しない）
    #[test]
    fn the_length_unit_is_the_one_the_shapes_use() {
        let mm = |used: &str| {
            let t = format!(
                "HEADER;\nFILE_NAME('INCH');\nENDSEC;\nDATA;\n\
#1=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));\n\
#2=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#1);\n\
#3=(CONVERSION_BASED_UNIT('INCH',#2)LENGTH_UNIT()NAMED_UNIT(#9));\n\
#4=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT( $ , .METRE. ));\n\
#5=(CONVERSION_BASED_UNIT('FOOT',#6)LENGTH_UNIT()NAMED_UNIT(#9));\n\
#6=(LENGTH_MEASURE_WITH_UNIT()MEASURE_WITH_UNIT(LENGTH_MEASURE(0.3048),#4));\n\
#7=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.CENTI.,.METRE.));\n\
#8=(CONVERSION_BASED_UNIT('LOOP',#10)LENGTH_UNIT()NAMED_UNIT(#9));\n\
#10=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(2.),#8);\n\
#11=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));\n\
#12=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#11,{used}))REPRESENTATION_CONTEXT('INCH',''));\n\
#13=PRODUCT('INCH','','',());\nENDSEC;"
            );
            StepFile::parse(&t).unwrap().unit_mm()
        };
        assert_eq!(mm("#1"), 1.0);
        assert_eq!(mm("#3"), 25.4);
        assert_eq!(mm("#4"), 1000.0);
        assert!((mm("#5") - 304.8).abs() < 1e-9);
        assert_eq!(mm("#7"), 10.0);
        // 自分を元にする壊れた単位でも止まる
        assert!(mm("#8") > 0.0);
    }
}
