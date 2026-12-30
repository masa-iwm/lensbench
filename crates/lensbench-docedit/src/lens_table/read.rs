//! 処方の表の文字を表（[`LensTable`]）にする。節の見出し（`[lens data]`・`[面データ]`・「非球面データ」など）、列の題
//! （`r d nd νd 有効径` など）、値の題（焦点距離・`D12`・`Bf` など）を手がかりにし、見出しが無くても行の形で分ける。
//! 列の題が無いときの並びは、番号・曲率半径・間隔・nd・νd・有効径（Optical Bench は nd・有効径・νd）

use std::collections::{BTreeMap, BTreeSet};

use super::text::{cells, clean, is_blank, num, squash};
use super::{Asphere, Gap, LensTable, Num, Position, Quantity, Row};

type R<T> = Result<T, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Surfaces,
    Aspheres,
    Values,
    /// 読まない節（群の焦点距離・条件式の値・図・注記など）
    Other,
    /// 知らない見出しの節。題で分かる行だけ読み、ほかは読まなかった行にする
    Unknown,
}

/// 面の表の列
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Col {
    No,
    Radius,
    Gap,
    Nd,
    Vd,
    Pgf,
    Diameter,
    SemiDiameter,
    /// 使わない列（ガラスの名前など）
    Skip,
}

/// 非球面の表の列
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Term {
    No,
    Radius,
    Conic,
    Order(u32),
}

/// 状態ごとの値の行の題
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Of(Quantity),
    Gap(u32),
}

/// 状態の並びの 1 組（可変間隔の表 1 つ分。広角・望遠の表が無限遠と近距離の 2 つに分かれていれば 2 つ）
#[derive(Default)]
struct Group {
    titles: Vec<Vec<String>>,
    rows: BTreeMap<Key, (usize, Vec<Option<Num>>)>,
}

impl Group {
    fn has_gaps(&self) -> bool {
        self.rows.keys().any(|k| matches!(k, Key::Gap(_)))
    }
}

struct Reader {
    out: LensTable,
    section: Section,
    /// Optical Bench のテキスト形式（像高は対角の長さ、有効径は nd の次の列）
    bench: bool,
    cols: Option<Vec<Col>>,
    terms: Option<Vec<Term>>,
    /// 今の非球面の面（1 つなら続きの行もこの面、2 つ以上なら列ごとの面）
    faces: Vec<u32>,
    groups: Vec<Group>,
    ended: bool,
}

/// 文字 `text` の表を読む。面の行が読めない・1 つも無いなら誤り
pub fn read(text: &str) -> R<LensTable> {
    let mut r = Reader {
        out: LensTable::default(),
        section: Section::Surfaces,
        bench: is_bench(text),
        cols: None,
        terms: None,
        faces: Vec::new(),
        groups: vec![Group::default()],
        ended: false,
    };
    for (i, raw) in text.lines().enumerate() {
        let line = clean(raw);
        // 前後のタブは空の欄（列の位置に効く）なので、空白だけの行かを見るだけ
        if line.trim().is_empty() {
            continue;
        }
        r.line(i + 1, &line)?;
    }
    if r.out.rows.is_empty() {
        return Err(
            "no surface rows found (a row is: surface number, radius, thickness, nd, vd)".into(),
        );
    }
    let known = |f: &u32| r.out.rows.iter().any(|r| r.no == Some(*f));
    if let Some(f) = r.out.aspheres.keys().find(|f| !known(f)) {
        return Err(format!(
            "there are aspheric coefficients for surface {f}, but the surface table has no surface {f}"
        ));
    }
    r.positions()?;
    Ok(r.out)
}

impl Reader {
    fn unread(&mut self, at: usize, line: &str) {
        self.out.unread.push((at, line.trim().to_string()));
    }

    fn line(&mut self, at: usize, line: &str) -> R<()> {
        if let Some(s) = heading(line) {
            // 表の途中の印の説明（`* 非球面`）は節の見出しでない
            if !(s == Section::Aspheres && line.trim().starts_with('*') && legend(line)) {
                self.section = s;
            }
            return Ok(());
        }
        let (c, tabbed) = cells(line);
        if let Some(cols) = surface_header(line, &c, tabbed) {
            if cols.is_empty() {
                return Err(format!(
                    "line {at}: refractive indices at the e line (ne) can't be read, only at the d line (nd): {}",
                    line.trim()
                ));
            }
            (self.cols, self.section) = (Some(cols), Section::Surfaces);
            return Ok(());
        }
        if let Some(t) = asphere_header(line, tabbed) {
            self.out.kappa |= line.contains('κ');
            (self.terms, self.section) = (Some(t), Section::Aspheres);
            self.faces.clear();
            return Ok(());
        }
        if let Some(f) = faces_named(line) {
            (self.faces, self.section) = (f, Section::Aspheres);
            return Ok(());
        }
        if self.section == Section::Other {
            return Ok(());
        }
        let title = c.first().is_some_and(|x| squash(x) == "title");
        if title && c.len() > 1 {
            self.out.title = c[1..].join(" ").trim().to_string();
            return Ok(());
        }
        if self.asphere_pairs(line) {
            return Ok(());
        }
        if misread(line, &c, tabbed) {
            self.unread(at, line);
            return Ok(());
        }
        let (l, mut whole) = labelled(line, &c, tabbed);
        if !l.is_empty() {
            for (k, v) in l {
                whole &= self.value(k, v, at);
            }
            if !whole {
                self.unread(at, line);
            }
            return Ok(());
        }
        if unused(line) {
            return Ok(());
        }
        match self.section {
            Section::Surfaces => self.surface(at, line, &c, tabbed),
            Section::Aspheres => {
                if !self.asphere_row(&c) {
                    self.unread(at, line);
                }
                Ok(())
            }
            Section::Values => {
                self.titles(at, line, c);
                Ok(())
            }
            Section::Other => Ok(()),
            Section::Unknown => {
                self.unread(at, line);
                Ok(())
            }
        }
    }

    // ------------------------------------------------------------------ 面の表

    fn surface(&mut self, at: usize, line: &str, c: &[String], tabbed: bool) -> R<()> {
        let started = !self.out.rows.is_empty();
        let first = c.first().map(|x| squash(x)).unwrap_or_default();
        // `8(像面)`・`0(物面)` のように番号と一緒に書いてあることもある
        let word: String = first.chars().filter(|c| !c.is_ascii_digit()).collect();
        if IMAGE.contains(&first.as_str()) || (word != "i" && IMAGE.contains(&word.as_str())) {
            self.ended = true;
            return Ok(());
        }
        let object = OBJECT.contains(&word.as_str());
        let mut c = c.to_vec();
        let mut stop = false;
        let mut no = None;
        let mut marked = false;
        if object {
            c.remove(0);
        } else {
            marked = c[0].contains('*') || c[0].contains("非球面");
            stop |= mark(&mut c[0]);
            let digits = c[0].trim_matches('*').trim();
            no = digits.parse::<u32>().ok();
            if no.is_some() || c[0].is_empty() {
                c.remove(0);
            } else if !stop {
                // 面の行でない（表の前の文、単位など）
                if started && !self.ended {
                    self.unread(at, line);
                }
                return Ok(());
            }
        }
        if self.ended {
            return Err(format!(
                "line {at}: a surface row after the image surface (paste one lens at a time): {}",
                line.trim()
            ));
        }
        let (is_stop, is_asphere) = tidy(&mut c, tabbed, self.bench);
        (stop, marked) = (stop || is_stop, marked || is_asphere);
        let text = line.trim();
        let radius = c
            .first()
            .and_then(|x| radius_of(x))
            .ok_or_else(|| format!("line {at}: the radius can't be read: {text}"))?;
        let cell = |i: usize| c.get(i).map(String::as_str).unwrap_or_default();
        let gap = gap_of(cell(1), no)
            .ok_or_else(|| format!("line {at}: the thickness can't be read: {text}"))?;
        if object {
            if let Gap::Fixed(d) = gap {
                self.out.object = Some(d);
            }
            return Ok(());
        }
        let mut row = Row {
            no,
            radius,
            gap,
            nd: None,
            vd: 0.0,
            pgf: None,
            diameter: None,
            stop,
            marked,
        };
        let rest = c.get(2..).unwrap_or_default();
        let cols = self.rest_cols();
        let used = place(rest, &cols, tabbed).ok_or_else(|| {
            format!("line {at}: the columns after the thickness can't be told apart (add a header row such as: No r d nd vd diameter): {text}")
        })?;
        for (col, cell) in used {
            if col == Col::Skip || is_blank(cell) {
                continue;
            }
            let v = num(cell)
                .map(|n| n.v)
                .filter(|v| v.is_finite())
                .ok_or_else(|| format!("line {at}: a number can't be read: {text}"))?;
            match col {
                Col::Nd if v != 1.0 => row.nd = Some(v),
                Col::Vd => row.vd = v,
                Col::Pgf => row.pgf = Some(v),
                Col::Diameter if v > 0.0 => row.diameter = Some(v),
                Col::SemiDiameter if v > 0.0 => row.diameter = Some(2.0 * v),
                _ => {}
            }
        }
        if row.nd.is_some_and(|n| !(1.0..=5.0).contains(&n)) {
            return Err(format!(
                "line {at}: the refractive index is out of range (1 to 5): {text}"
            ));
        }
        if row.pgf.is_some_and(|p| !(0.4..=0.8).contains(&p)) {
            return Err(format!(
                "line {at}: the partial dispersion ratio θgF is out of range (0.4 to 0.8): {text}"
            ));
        }
        // 番号 0 の、ガラスの無い平面は物体
        if !started && no == Some(0) && radius == 0.0 && row.nd.is_none() {
            if let Gap::Fixed(d) = gap {
                self.out.object = Some(d);
            }
            return Ok(());
        }
        if matches!(gap, Gap::Fixed(d) if !d.is_finite()) {
            return Err(format!("line {at}: the thickness is infinite: {text}"));
        }
        if let (Some(n), Some(last)) = (no, self.out.rows.iter().rev().find_map(|r| r.no)) {
            // 番号の無い絞りの行は 1 つ飛ばして数えることがある
            let bare = self.out.rows.iter().rev().take_while(|r| r.no.is_none());
            if n <= last || n > last + 1 + bare.count() as u32 {
                return Err(format!(
                    "line {at}: surface {n} comes after surface {last}: {text}"
                ));
            }
        }
        self.out.rows.push(row);
        Ok(())
    }

    /// 間隔の後の列
    fn rest_cols(&self) -> Vec<Col> {
        match &self.cols {
            Some(c) => c
                .iter()
                .copied()
                .filter(|c| !matches!(c, Col::No | Col::Radius | Col::Gap))
                .collect(),
            None if self.bench => vec![Col::Nd, Col::Diameter, Col::Vd],
            None => vec![Col::Nd, Col::Vd, Col::Diameter],
        }
    }

    // ------------------------------------------------------------------ 非球面

    fn conic(&mut self, face: u32, v: f64) {
        self.out.aspheres.entry(face).or_default().conic = Some(v);
    }

    fn term(&mut self, face: u32, t: Term, v: f64) {
        match t {
            Term::Conic => self.conic(face, v),
            Term::Order(n) => {
                let a: &mut Asphere = self.out.aspheres.entry(face).or_default();
                a.terms.insert(n, v);
            }
            Term::No | Term::Radius => {}
        }
    }

    /// `第6面 K = 0.0 A 4=-2.6e-05 A 6= …` の形（面の番号は前の行でもよい）と、列が面の `A4 1.2e-5 3.4e-6 …`
    fn asphere_pairs(&mut self, line: &str) -> bool {
        if line.contains('=') {
            let parts: Vec<&str> = line.split('=').collect();
            let Some((head, first)) = split_term(parts[0]) else {
                return false;
            };
            let digits: String = (head.chars())
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(char::is_ascii_digit)
                .collect();
            let faces = match digits.parse() {
                Ok(n) => vec![n],
                Err(_) => self.faces.clone(),
            };
            let mut term = first;
            let mut found = Vec::new();
            for (i, p) in parts[1..].iter().enumerate() {
                let words: Vec<&str> = p
                    .split([' ', '\t', ','])
                    .filter(|x| !x.is_empty())
                    .collect();
                // 列が面なら値も面の数だけ
                let n = words.iter().take_while(|w| num(w).is_some()).count();
                let n = n.min(faces.len().max(1));
                if n == 0 || n != faces.len() {
                    return false;
                }
                for (w, f) in words.iter().zip(&faces) {
                    found.push((*f, term, num(w).map_or(0.0, |x| x.v)));
                }
                if i + 2 < parts.len() {
                    let next = words[n..].join(" ");
                    match split_term(&next) {
                        Some((_, t)) => term = t,
                        None => return false,
                    }
                }
            }
            self.out.kappa |= line.contains('κ');
            for (f, t, v) in found {
                self.term(f, t, v);
            }
            self.faces = faces;
            self.section = Section::Aspheres;
            return true;
        }
        if self.section != Section::Aspheres || self.faces.is_empty() {
            return false;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let n = self.faces.len();
        if words.len() <= n {
            return false;
        }
        let (head, vals) = words.split_at(words.len() - n);
        let head = head.join(" ");
        let Some((rest, t)) = split_term(&head) else {
            return false;
        };
        let vals: Option<Vec<f64>> = (vals.iter())
            .map(|w| {
                if is_blank(w) {
                    Some(0.0)
                } else {
                    num(w).map(|x| x.v)
                }
            })
            .collect();
        let (true, Some(vals)) = (rest.trim().is_empty(), vals) else {
            return false;
        };
        self.out.kappa |= line.contains('κ');
        for (f, v) in self.faces.clone().into_iter().zip(vals) {
            self.term(f, t, v);
        }
        true
    }

    /// 1 行に 1 面の表の行。列の題が無ければ 番号・K・A4・A6…（2 つ目がその面の曲率半径なら 番号・R・K・A4・A6…）
    fn asphere_row(&mut self, c: &[String]) -> bool {
        let Some(face) = c
            .first()
            .and_then(|x| x.trim_matches('*').trim().parse().ok())
        else {
            return false;
        };
        let vals: Option<Vec<f64>> = (c[1..].iter())
            .map(|x| {
                if is_blank(x) {
                    Some(0.0)
                } else {
                    num(x).map(|n| n.v)
                }
            })
            .collect();
        let Some(vals) = vals.filter(|v| !v.is_empty()) else {
            return false;
        };
        let radius = (self.out.rows.iter())
            .find(|r| r.no == Some(face))
            .map(|r| r.radius);
        let named = |t: &Vec<Term>| t.iter().copied().filter(|t| *t != Term::No).collect();
        let terms: Vec<Term> = match &self.terms {
            Some(t) => named(t),
            None => {
                let first = vals[0];
                // 平面は曲率半径の欄が ∞
                let flat = first.is_infinite() && radius == Some(0.0);
                let with_radius = flat || (first != 0.0 && radius == Some(first));
                let lead = [Term::Radius, Term::Conic];
                (lead.into_iter().skip(usize::from(!with_radius)))
                    .chain((2..).map(|k| Term::Order(2 * k)))
                    .take(vals.len())
                    .collect()
            }
        };
        let number = |(t, v): (&Term, &f64)| *t == Term::Radius || v.is_finite();
        if vals.len() > terms.len() || !terms.iter().zip(&vals).all(number) {
            return false;
        }
        for (t, v) in terms.into_iter().zip(vals) {
            self.term(face, t, v);
        }
        true
    }

    // ------------------------------------------------------------------ 状態ごとの値

    fn group(&mut self) -> &mut Group {
        self.groups.last_mut().expect("at least one group")
    }

    /// 値の行を入れる。前に書いてある値と違って入れられなければ false
    fn value(&mut self, key: Key, mut v: Vec<Option<Num>>, at: usize) -> bool {
        // Optical Bench の像高は対角の長さ
        if self.bench && key == Key::Of(Quantity::ImageHeight) {
            for n in v.iter_mut().flatten() {
                (n.v, n.unit) = (n.v / 2.0, n.unit / 2.0);
            }
        }
        let g = self.group();
        if let Some((_, seen)) = g.rows.get(&key) {
            if g.has_gaps() {
                self.groups.push(Group::default());
            } else if let Some(same) = seen.get(..v.len()) {
                return same == v;
            }
        }
        self.group().rows.insert(key, (at, v));
        true
    }

    /// 値の節の、数の無い行（状態の題）
    fn titles(&mut self, at: usize, line: &str, c: Vec<String>) {
        let c: Vec<String> = c.into_iter().filter(|x| !x.is_empty()).collect();
        if c.iter().any(|x| num(x).is_some_and(|n| n.v.is_finite())) {
            self.unread(at, line);
            return;
        }
        if self.group().has_gaps() {
            self.groups.push(Group::default());
        }
        let g = self.group();
        if !g.titles.contains(&c) {
            g.titles.push(c);
        }
    }

    /// 組ごとの列を、状態の並びにする
    fn positions(&mut self) -> R<()> {
        let mut groups = std::mem::take(&mut self.groups);
        let gaps = groups.iter().any(Group::has_gaps);
        groups.retain(|g| !g.rows.is_empty() && (!gaps || g.has_gaps()));
        // どの列も同じ値の可変間隔は、書いていない組でも同じ
        let mut same: BTreeMap<u32, f64> = BTreeMap::new();
        for g in &groups {
            let long = |gaps: bool| {
                let l = (g.rows.iter()).filter(|(k, _)| !gaps || matches!(k, Key::Gap(_)));
                l.map(|x| x.1 .1.len()).max().unwrap_or(1)
            };
            let n = long(g.has_gaps());
            let mut made: Vec<Position> = (0..n)
                .map(|i| Position {
                    title: title(&g.titles, n, i),
                    ..Default::default()
                })
                .collect();
            for (key, (at, v)) in &g.rows {
                match key {
                    Key::Gap(d) => {
                        if v.len() != n {
                            return Err(format!(
                                "line {at}: d{d} has {} values but the other spaces have {n}",
                                v.len()
                            ));
                        }
                        for (p, x) in made.iter_mut().zip(v) {
                            if let Some(x) = x {
                                p.gaps.insert(*d, x.v);
                            }
                        }
                        if let Some(Some(x)) = v.first() {
                            if v.iter().all(|y| y.is_some_and(|y| y.v == x.v)) {
                                same.insert(*d, x.v);
                            }
                        }
                    }
                    Key::Of(q) => {
                        // 1 つだけ書いた像高・絞り径・バックフォーカスは全部の状態の値、ほかは 1 つ目の状態（無限遠）の値
                        use Quantity::{BackFocus, ImageHeight, StopDiameter};
                        let all = matches!(q, ImageHeight | StopDiameter | BackFocus);
                        if v.len() != n && v.len() != 1 {
                            self.out.unread.push((*at, format!("{q:?}")));
                            continue;
                        }
                        for (i, p) in made.iter_mut().enumerate() {
                            let x = if v.len() == 1 && (all || i == 0) {
                                v[0]
                            } else {
                                v.get(i).copied().flatten()
                            };
                            if let Some(x) = x {
                                p.values.insert(*q, x);
                            }
                        }
                    }
                }
            }
            for p in &mut made {
                // d0 は物体距離
                if let Some(v) = p.gaps.remove(&0) {
                    let d = Num { v, unit: 0.0 };
                    p.values.insert(Quantity::ObjectDistance, d);
                }
                for (d, v) in &same {
                    if *d != 0 {
                        p.gaps.entry(*d).or_insert(*v);
                    }
                }
            }
            self.out.positions.append(&mut made);
        }
        if self.out.positions.is_empty() {
            self.out.positions.push(Position::default());
        }
        Ok(())
    }
}

/// 状態 i（n 個の中）の題。1 つだけの題は全部の状態の頭に付ける
fn title(titles: &[Vec<String>], n: usize, i: usize) -> String {
    let mut out: Vec<&str> = Vec::new();
    for t in titles {
        if t.len() == n {
            out.push(&t[i]);
        } else if t.len() == 1 {
            out.push(&t[0]);
        }
    }
    out.dedup();
    out.join(" ")
}

// ---------------------------------------------------------------------- 題の見分け

/// Optical Bench のテキスト形式か。`[lens data]` は特許の表の見出しにもあるので、ほかの見出しと組で決める
fn is_bench(text: &str) -> bool {
    let names: BTreeSet<String> = (text.lines().map(clean))
        .filter(|l| l.trim().starts_with('['))
        .map(|l| squash(&l))
        .collect();
    let has = |n: &str| names.contains(n);
    has("descriptivedata")
        || has("constants")
        || (has("lensdata") && has("variabledistances") && text.contains('\t'))
}

/// 非球面の印の説明だけの文字か
fn legend(line: &str) -> bool {
    matches!(
        squash(line).as_str(),
        "非球面"
            | "asphere"
            | "asphericsurface"
            | "asphericalsurface"
            | "asphericsurfaces"
            | "asphericalsurfaces"
    )
}

/// 節の見出しの行なら、その節
fn heading(line: &str) -> Option<Section> {
    let t = line.trim();
    let bracket = t.starts_with('[') && t.ends_with(']');
    if !bracket && (t.contains('=') || t.split_whitespace().any(|w| num(w).is_some())) {
        return None;
    }
    let s = squash(t);
    let any = |l: &[&str]| l.iter().any(|w| s.contains(w));
    let of = if bracket && any(&["非球面", "aspher"]) {
        Some(Section::Aspheres)
    } else if any(&[
        "群データ",
        "群焦点",
        "groupdata",
        "条件式",
        "conditional",
        "単レンズ",
    ]) {
        Some(Section::Other)
    } else if any(&[
        "非球面データ",
        "非球面係数",
        "asphericaldata",
        "asphericdata",
        "aspheric",
    ]) {
        Some(Section::Aspheres)
    } else if any(&["面データ", "レンズデータ", "lensdata", "surfacedata"]) {
        Some(Section::Surfaces)
    } else if any(&[
        "可変間隔",
        "各種データ",
        "諸元",
        "ズームデータ",
        "variabledistance",
        "variousdata",
        "zoomdata",
    ]) {
        Some(Section::Values)
    } else {
        None
    };
    match of {
        // 列の題の行（A4 など）は見出しでない
        _ if !bracket && asphere_header(line, line.contains('\t')).is_some() => None,
        None if bracket => Some(match s.as_str() {
            "descriptivedata" | "constants" => Section::Values,
            _ if any(&["図", "figure", "注", "note", "備考", "remark", "式"]) => {
                Section::Other
            }
            _ => Section::Unknown,
        }),
        None if s == "非球面" && !t.starts_with('*') => Some(Section::Aspheres),
        x => x,
    }
}

const OBJECT: [&str; 6] = ["物面", "物体面", "物体", "object", "obj", "objectplane"];
const IMAGE: [&str; 6] = ["像面", "image", "img", "imageplane", "i", "imagesurface"];
const STOP: [&str; 9] = [
    "as",
    "s",
    "sto",
    "stop",
    "aperturestop",
    "絞り",
    "絞りs",
    "開口絞り",
    "開口絞りs",
];
/// 平面のダミーの面・フレア絞り・カバーガラスの印
const PLANE: [&str; 10] = [
    "fs",
    "cg",
    "plane",
    "平面",
    "フレア絞り",
    "フレアカッター",
    "flat",
    "仮想面",
    "ダミー面",
    "dummy",
];

/// 欄から絞りの印を取り除く（`12(絞り)`・`絞り12`）。あれば true
fn mark(cell: &mut String) -> bool {
    let word: String = (cell.chars())
        .filter(|c| c.is_alphabetic())
        .flat_map(char::to_lowercase)
        .collect();
    let stop = STOP.contains(&word.as_str());
    // 番号の欄の印（`12(絞り)`・`6(非球面)`・`SP12`）は除いて数だけにする
    let marked = stop || word == "sp" || cell.starts_with(|c: char| c.is_ascii_digit());
    if marked && cell.chars().any(|c| c.is_ascii_digit()) && num(cell).is_none() {
        *cell = cell.chars().filter(char::is_ascii_digit).collect();
    } else if stop {
        cell.clear();
    }
    stop
}

/// 番号の後の欄を曲率半径・間隔・… の並びに整える: 絞りの印と非球面の印を除く。絞りの行か・非球面の印があったか
fn tidy(c: &mut Vec<String>, tabbed: bool, bench: bool) -> (bool, bool) {
    let is_stop = |x: &str| STOP.contains(&squash(x).as_str());
    let asphere =
        |x: &str| matches!(squash(x).as_str(), "非球面" | "asp" | "asph" | "aspheric") || x == "*";
    let mut stop = false;
    let marked = c.iter().any(|x| asphere(x));
    if c.first().is_some_and(|x| is_stop(x)) {
        stop = true;
        // 印の次が曲率半径（∞・平面）なら印を除き、ほかは印が曲率半径の欄にある（Optical Bench はいつも）
        match c.get(1).and_then(|x| radius_of(x)) {
            Some(0.0) if !bench => {
                c.remove(0);
            }
            _ => c[0] = "∞".into(),
        }
    }
    if tabbed {
        if c.first().is_some_and(|x| asphere(x)) {
            c.remove(0);
        }
        for x in c.iter_mut().skip(1) {
            if is_stop(x) || asphere(x) {
                stop |= is_stop(x);
                x.clear();
            }
        }
    } else {
        c.retain(|x| {
            stop |= is_stop(x);
            !is_stop(x) && !asphere(x)
        });
    }
    (stop, marked)
}

/// 曲率半径（平面は 0）
fn radius_of(x: &str) -> Option<f64> {
    if PLANE.contains(&squash(x).as_str()) {
        return Some(0.0);
    }
    let v = num(x.trim_matches('*'))?.v;
    Some(if v.is_finite() { v } else { 0.0 })
}

/// 間隔の欄。`可変` は面の番号の可変間隔
fn gap_of(x: &str, no: Option<u32>) -> Option<Gap> {
    if is_blank(x) {
        return Some(Gap::Blank);
    }
    if let Some(n) = num(x) {
        return Some(Gap::Fixed(n.v));
    }
    let s = squash(x);
    match s.as_str() {
        "bf" | "backfocus" | "バックフォーカス" => return Some(Gap::Back),
        "可変" | "variable" | "var" => return no.map(Gap::Var),
        _ => {}
    }
    s.strip_prefix('d')?.parse().ok().map(Gap::Var)
}

/// 間隔の後の欄を列に割り当てる。空の欄が残る分け方なら位置のとおり、空白で分けたなら、数が列の数と同じか、
/// ガラスの列（nd・νd など）を除いた数（空気の面）のとき
fn place<'a>(rest: &'a [String], cols: &[Col], tabbed: bool) -> Option<Vec<(Col, &'a str)>> {
    let pair = |c: Vec<Col>| {
        let l = c.into_iter().zip(rest.iter().map(String::as_str));
        Some(l.collect())
    };
    if tabbed {
        // 列の題の無い右の欄は使わない
        return pair(cols.to_vec());
    }
    let glass = |c: &Col| matches!(c, Col::Nd | Col::Vd | Col::Pgf | Col::Skip);
    let air: Vec<Col> = cols.iter().copied().filter(|c| !glass(c)).collect();
    let no_size: Vec<Col> = cols.iter().copied().filter(glass).collect();
    match rest.len() {
        0 => Some(Vec::new()),
        n if n == cols.len() => pair(cols.to_vec()),
        n if n == air.len() => pair(air),
        n if n == no_size.len() => pair(no_size),
        // νd の無い空気の屈折率（1.00000）と有効径
        2 if rest[0].parse::<f64>() == Ok(1.0) && air.len() == 1 => pair(vec![Col::Nd, air[0]]),
        _ => None,
    }
}

/// 面の表の列の題の行なら列の並び。e 線の屈折率の表は空の並び
fn surface_header(line: &str, c: &[String], tabbed: bool) -> Option<Vec<Col>> {
    if c.iter().any(|x| num(x).is_some()) || line.contains('=') {
        return None;
    }
    let words: Vec<String> = if tabbed {
        c.to_vec()
    } else {
        // 2 語の題を 1 語に
        let mut s = line.to_lowercase();
        for (from, to) in [
            ("surface number", "no"),
            ("surface no.", "no"),
            ("surface #", "no"),
            ("radius of curvature", "r"),
            ("curvature radius", "r"),
            ("effective diameter", "diameter"),
            ("clear diameter", "diameter"),
            ("effective radius", "semi-diameter"),
            ("semi diameter", "semi-diameter"),
            ("refractive index", "nd"),
            ("abbe number", "vd"),
            ("abbe no.", "vd"),
        ] {
            s = s.replace(from, to);
        }
        s.split_whitespace().map(str::to_string).collect()
    };
    let col = |x: &String| match squash(x).as_str() {
        "no" | "面番号" | "面" | "面no" | "surface" | "surfacenumber" | "surfaceno" | "i"
        | "番号" | "surf" => Col::No,
        "r" | "ri" | "曲率半径" | "radius" | "radiusofcurvature" | "curvatureradius" | "rmm" => {
            Col::Radius
        }
        "d" | "di" | "間隔" | "面間隔" | "厚さ" | "厚み" | "軸上面間隔" | "thickness"
        | "distance" | "interval" | "dmm" => Col::Gap,
        "nd" | "n" | "屈折率" | "refractiveindex" | "index" | "ndi" => Col::Nd,
        "νd" | "vd" | "ν" | "v" | "アッベ数" | "abbenumber" | "abbe" | "υd" => Col::Vd,
        "θgf" | "pgf" | "θgfi" => Col::Pgf,
        "有効径" | "diameter" | "effectivediameter" | "dia" | "φ" | "ea" | "外径" => {
            Col::Diameter
        }
        "有効半径" | "半径" | "semidiameter" | "effectiveradius" | "sd" | "h" => {
            Col::SemiDiameter
        }
        _ => Col::Skip,
    };
    let cols: Vec<Col> = words.iter().map(col).collect();
    let has = |x: Col| cols.contains(&x);
    if !(has(Col::Radius) && has(Col::Gap)) {
        return None;
    }
    if !has(Col::Nd) && words.iter().any(|w| squash(w) == "ne") {
        return Some(Vec::new());
    }
    Some(cols)
}

/// 係数の名前で終わる文字を、その前と係数に分ける（`第6面 A 4` → `第6面`・4 次）
fn split_term(s: &str) -> Option<(&str, Term)> {
    let t = s.trim_end();
    if let Some(c) = t.chars().last().filter(|c| matches!(c, 'K' | 'k' | 'κ')) {
        return Some((&t[..t.len() - c.len_utf8()], Term::Conic));
    }
    let head = t.trim_end_matches(|c: char| c.is_ascii_digit());
    let n: u32 = t[head.len()..]
        .parse()
        .ok()
        .filter(|n| (3..=30).contains(n))?;
    let head = head.trim_end().trim_end_matches('_');
    let c = head
        .chars()
        .last()
        .filter(|c| matches!(c, 'A' | 'a' | 'C'))?;
    let before = &head[..head.len() - c.len_utf8()];
    // `Data 4` のような語の終わりは係数でない
    if before.chars().last().is_some_and(char::is_alphabetic) && !before.ends_with('面') {
        return None;
    }
    Some((before, Term::Order(n)))
}

/// 非球面の表の列の題の行（`面番号 K A4 A6 …`）なら列の並び
fn asphere_header(line: &str, tabbed: bool) -> Option<Vec<Term>> {
    if line.contains('=') {
        return None;
    }
    let words: Vec<String> = if tabbed {
        cells(line).0
    } else {
        // `A 4` と離れた題をつなぐ
        let mut out: Vec<String> = Vec::new();
        for w in line.split_whitespace() {
            match out.last_mut() {
                Some(p) if matches!(p.as_str(), "A" | "C") && w.parse::<u32>().is_ok() => {
                    p.push_str(w);
                }
                _ => out.push(w.to_string()),
            }
        }
        out
    };
    let mut terms = Vec::new();
    for w in &words {
        let t = match split_term(w) {
            Some((before, t)) if before.trim().is_empty() => t,
            _ if num(w).is_some() => return None,
            _ => match squash(w).as_str() {
                "r" | "曲率半径" => Term::Radius,
                _ if terms.is_empty() => Term::No,
                _ => return None,
            },
        };
        terms.push(t);
    }
    let orders: BTreeSet<u32> = (terms.iter())
        .filter_map(|t| match t {
            Term::Order(n) => Some(*n),
            _ => None,
        })
        .collect();
    (orders.len() >= 2 || (orders.len() == 1 && terms.contains(&Term::Conic))).then_some(terms)
}

/// 面の番号だけの行（`第6面`・`Surface 6 16 17`・`面番号 6 16`）なら、その番号
fn faces_named(line: &str) -> Option<Vec<u32>> {
    let mut s = line.to_lowercase();
    if !s.contains('面') && !s.contains("surface") {
        return None;
    }
    for w in [
        "面番号",
        "面",
        "第",
        "surface",
        "number",
        "no.",
        "no",
        "#",
        ":",
        ",",
    ] {
        s = s.replace(w, " ");
    }
    let l: Option<Vec<u32>> = s.split_whitespace().map(|w| w.parse().ok()).collect();
    l.filter(|l| !l.is_empty())
}

/// 題は知っているが使わない値の行か（読まなかった行として知らせない）
fn unused(line: &str) -> bool {
    let words = line.split_whitespace().take_while(|w| num(w).is_none());
    let s = squash(&words.collect::<String>());
    [
        "na",
        "ho",
        "naundefined",
        "ズーム比",
        "変倍比",
        "zoomratio",
        "入射瞳",
        "射出瞳",
        "前側主点",
        "後側主点",
        "entrancepupil",
        "exitpupil",
    ]
    .iter()
    .any(|w| s == *w || (w.chars().count() > 2 && s.starts_with(w)))
}

/// 値の行の題
fn key_of(label: &str) -> Option<(Key, f64)> {
    use Quantity as Q;
    let s = squash(label);
    // 単位・波長の添え字の付いた題も同じに
    let s = s.trim_end_matches("mm").trim_end_matches('度');
    let one = |q: Q| Some((Key::Of(q), 1.0));
    match s {
        "f" | "焦点距離" | "focallength" | "全系焦点距離" | "全系の焦点距離" => {
            return one(Q::FocalLength)
        }
        "fno" | "fnumber" | "fナンバー" | "f値" | "fナンバ" | "fn" => {
            return one(Q::FNumber)
        }
        "ω" | "w" | "半画角" | "halfangleofview" | "halfangle" | "halfviewangle" => {
            return one(Q::HalfAngle)
        }
        "2ω" | "2w" | "画角" | "全画角" | "angleofview" | "viewangle" => {
            return Some((Key::Of(Q::HalfAngle), 0.5))
        }
        "像高" | "y" | "imageheight" | "最大像高" | "maximumimageheight" => {
            return one(Q::ImageHeight)
        }
        "全長" | "レンズ全長" | "光学全長" | "tl" | "totallength" | "totallenslength"
        | "lenstotallength" | "overalllenslength" => return one(Q::TotalLength),
        "bf" | "backfocus" | "バックフォーカス" | "backfocallength" => {
            return one(Q::BackFocus)
        }
        "倍率" | "撮影倍率" | "横倍率" | "β" | "magnification" | "lateralmagnification" => {
            return one(Q::Magnification)
        }
        "物体距離" | "objectdistance" => return one(Q::ObjectDistance),
        "撮影距離" | "shootingdistance" | "objecttoimagedistance" | "物像間距離" => {
            return one(Q::ObjectToImage)
        }
        "絞り径" | "開口絞り径" | "aperturediameter" | "stopdiameter" => {
            return one(Q::StopDiameter)
        }
        _ => {}
    }
    let d: u32 = s.strip_prefix('d')?.parse().ok()?;
    Some((Key::Gap(d), 1.0))
}

/// 数のつもりで書いてあって読めない字か（`4.0x`・`1:2.8`・`24.0mm`）
fn garbled(x: &str) -> bool {
    let x = x.trim_matches(['(', ')', ',', ';', '°']);
    let body = x.trim_start_matches(['+', '-']);
    let digits = body.strip_prefix('.').unwrap_or(body);
    // `2ω` は題
    digits.starts_with(|c: char| c.is_ascii_digit()) && num(x).is_none() && key_of(x).is_none()
}

/// 知っている題の後に、読めない数がある行か。`=` で書いた行は、値を 1 つも読めないもの（一部だけ読めた行は [`labelled`] が
/// 知らせる）
fn misread(line: &str, c: &[String], tabbed: bool) -> bool {
    if line.contains('=') {
        let parts: Vec<&str> = line.split('=').collect();
        let bad = |p: &[&str]| {
            let last = p[0].split_whitespace().last().unwrap_or_default();
            (key_of(p[0]).is_some() || key_of(last).is_some())
                && p[1].split_whitespace().next().is_some_and(garbled)
        };
        return parts.windows(2).any(bad) && labelled(line, c, tabbed).0.is_empty();
    }
    if tabbed {
        return key_of(&c[0]).is_some() && c[1..].iter().any(|x| garbled(x));
    }
    let titled = |k: usize| key_of(&c[..k].concat()).is_some();
    (1..c.len()).any(|k| garbled(&c[k]) && (1..=k).any(titled))
}

/// 値の行の題と値
type Labelled = Vec<(Key, Vec<Option<Num>>)>;

/// 値の行（`焦点距離 24.0 50.0`・`d12<TAB>10.320<TAB>2.409`・`f = 51.6 Fno = 1.85`）の題と値。題を知らなければ空。
/// 2 つ目は、行の数を全部読んだか
fn labelled(line: &str, c: &[String], tabbed: bool) -> (Labelled, bool) {
    let value = |w: &str| (!w.is_empty()).then(|| num(w)).flatten();
    let scaled = |k: f64, v: Option<Num>| {
        v.map(|n| Num {
            v: n.v * k,
            unit: n.unit * k,
        })
    };
    if tabbed && !line.contains('=') {
        let Some((key, k)) = key_of(&c[0]) else {
            return (Vec::new(), true);
        };
        let mut v = &c[1..];
        while v.last().is_some_and(String::is_empty) {
            v = &v[..v.len() - 1];
        }
        if v.is_empty() || !v.iter().all(|x| is_blank(x) || num(x).is_some()) {
            return (Vec::new(), true);
        }
        let v = v.iter().map(|x| scaled(k, value(x))).collect();
        return (vec![(key, v)], true);
    }
    let line = line.replace(['~', '\t'], " ");
    let words = |s: &str| -> Vec<String> { s.split_whitespace().map(str::to_string).collect() };
    let mut out = Vec::new();
    if line.contains('=') {
        let parts: Vec<&str> = line.split('=').collect();
        let mut label = parts[0].to_string();
        let mut whole = true;
        let number = |x: &str| num(x.trim_matches(['(', ')', ',', ';', '°', '~'])).is_some();
        for p in &parts[1..] {
            let w = words(p);
            let n = (w.iter())
                .take_while(|x| num(x.trim_end_matches([',', ';', '°'])).is_some())
                .count();
            // 題は `=` の直前の語（`f = 24.0 mm Fno = 2.8`）
            let name = key_of(&label).or_else(|| {
                let (rest, last) = label.trim_end().rsplit_once(' ').unwrap_or(("", &label));
                whole &= !rest.split_whitespace().any(number);
                key_of(last)
            });
            whole &= name.is_some() || unused(&label);
            whole &= !w.get(n).is_some_and(|x| garbled(x));
            if let (Some((key, k)), true) = (name, n > 0) {
                let v = w[..n].iter();
                let v = v.map(|x| scaled(k, value(x.trim_end_matches([',', ';', '°']))));
                out.push((key, v.collect()));
            }
            label = w[n..].join(" ");
        }
        whole &= !label.split_whitespace().any(number);
        return (out, whole);
    }
    let w = words(&line);
    let n = (w.iter().rev())
        .take_while(|x| num(x).is_some() || is_blank(x))
        .count();
    let (head, vals) = w.split_at(w.len() - n);
    let label = head.join(" ");
    let vals: Vec<Option<Num>> = vals.iter().map(|x| value(x)).collect();
    // `d 5 1.00 10.0`: 番号が題と離れている
    if squash(&label) == "d" && vals.len() >= 2 {
        if let Some(d) = vals[0].filter(|n| n.v.fract() == 0.0 && n.v >= 0.0 && n.unit == 1.0) {
            return (vec![(Key::Gap(d.v as u32), vals[1..].to_vec())], true);
        }
    }
    match key_of(&label) {
        Some((key, k)) if !vals.is_empty() => {
            let v = vals.into_iter().map(|v| scaled(k, v)).collect();
            (vec![(key, v)], true)
        }
        _ => (out, true),
    }
}
