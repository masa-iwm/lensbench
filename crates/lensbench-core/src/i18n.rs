//! Message language. Messages are written in English; a Japanese translation is shown
//! when the language is Japanese.
//!
//! - Language: [`set_lang`] (the GUI setting), otherwise `LENSBENCH_LANG` (`ja`・`en`), otherwise the OS language
//!   (Japanese if it starts with `ja`, English otherwise).
//! - Translation: a table (the computing crates' one is `lang/ja.tsv` of the `lensbench-lang` crate, which the entry
//!   points add with [`add_table`] at start-up; it is kept out of this crate so that adding a line does not rebuild
//!   every crate that depends on the core) holds `English template<TAB>Japanese template`. A `{...}` in the English
//!   template (except a JSON example `{"...}`, which is literal text) matches any text, and the same `{...}` in the Japanese template is replaced by that text
//!   (identical tokens such as `{}` are taken in order). Only the text slots `{e}` (a nested message),
//!   `{why}`・`{hint}` (an added note) and `{what}` (a label) are translated again; other slot values (names,
//!   numbers, file names) are kept as they are. Only `{e}` and `{why}` may hold `": "`. When several lines match, the one with the most
//!   literal text wins. A message that is not in the table is split at
//!   `": "` and each part is translated (the context added by [`crate::Error::at`]); text with no match stays as is.
//! - New messages: write them in English and add the Japanese line to `lensbench-lang/lang/ja.tsv`. Crates outside
//!   this repository's public part keep their own table and add it with [`add_table`].

use std::collections::{BTreeMap, HashMap};
use std::ops::Bound;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{OnceLock, RwLock};

/// Message language
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    /// English (the language the messages are written in)
    En,
    /// Japanese (from the tables added with [`add_table`])
    Ja,
}

/// 0: not decided yet, 1: English, 2: Japanese
static LANG: AtomicU8 = AtomicU8::new(0);

/// Choose the message language (the GUI calls this when its language changes)
pub fn set_lang(l: Lang) {
    LANG.store(if l == Lang::Ja { 2 } else { 1 }, Ordering::Relaxed);
}

#[cfg(not(target_arch = "wasm32"))]
fn os_locale() -> String {
    sys_locale::get_locale().unwrap_or_default()
}

/// On wasm the GUI chooses the language with [`set_lang`]
#[cfg(target_arch = "wasm32")]
fn os_locale() -> String {
    String::new()
}

/// Language from `LENSBENCH_LANG`, otherwise the OS language
fn detect() -> Lang {
    let env = std::env::var("LENSBENCH_LANG").unwrap_or_default();
    let s = if env.trim().is_empty() {
        os_locale()
    } else {
        env
    };
    if s.trim().to_lowercase().starts_with("ja") {
        Lang::Ja
    } else {
        Lang::En
    }
}

/// The current message language
pub fn lang() -> Lang {
    match LANG.load(Ordering::Relaxed) {
        1 => Lang::En,
        2 => Lang::Ja,
        _ => {
            let l = detect();
            set_lang(l);
            l
        }
    }
}

/// Whether messages are shown in Japanese
pub fn is_ja() -> bool {
    lang() == Lang::Ja
}

/// One piece of a template: literal text or a `{...}` slot
#[derive(Debug, Clone, PartialEq)]
#[doc(hidden)]
pub enum Piece<'a> {
    Text(&'a str),
    Slot(&'a str),
}

/// The pieces of a template (slices of the template: the tables are read at each start, so no copies). `{"` begins a
/// JSON example written in the message (`{"block": id}`), which is literal text and not a slot
#[doc(hidden)]
pub fn pieces(t: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut rest = t;
    let slot =
        |s: &str| (s.match_indices('{').map(|(a, _)| a)).find(|a| !s[a + 1..].starts_with('"'));
    while let Some(a) = slot(rest) {
        let Some(b) = rest[a..].find('}').map(|b| a + b) else {
            break;
        };
        if a > 0 {
            out.push(Piece::Text(&rest[..a]));
        }
        out.push(Piece::Slot(&rest[a..=b]));
        rest = &rest[b + 1..];
    }
    if !rest.is_empty() {
        out.push(Piece::Text(rest));
    }
    out
}

#[derive(Clone)]
#[doc(hidden)]
pub struct Entry {
    pub en: Vec<Piece<'static>>,
    pub ja: Vec<Piece<'static>>,
}

/// The tables before any [`add_table`]: none (the program adds the computing crates' table with `lensbench_lang::register`)
fn initial() -> Vec<&'static str> {
    Vec::new()
}

/// The table lines with a tab: `(in an "# items" section, English, Japanese)`. Lines of an `# items` section are names
/// (tolerance items such as `{name} decenter x`) that only [`translate_item`] uses: their templates
/// match any head, so they must not take part of a message
fn table_lines(text: &str) -> impl Iterator<Item = (bool, &str, &str)> + '_ {
    let mut items = false;
    text.lines().filter_map(move |l| {
        if l.starts_with('#') {
            items = l.starts_with("# items");
            return None;
        }
        let (en, ja) = l.split_once('\t')?;
        (!l.trim().is_empty()).then_some((items, en, ja))
    })
}

fn entries(text: &'static str, items: bool) -> impl Iterator<Item = Entry> {
    table_lines(text)
        .filter(move |(i, _, _)| *i == items)
        .map(|(_, en, ja)| Entry {
            en: pieces(en),
            ja: pieces(ja),
        })
}

/// One kind of table built from the tables added with [`add_table`]. A text is read the
/// first time this kind is used (`pending` until then), so a start in English, or one that shows no
/// message, does not parse the tables
struct Lazy<T> {
    built: T,
    /// Texts added but not read yet, in the order they were added
    pending: Vec<&'static str>,
    read: fn(&mut T, &'static str),
}

impl<T> Lazy<T> {
    fn new(built: T, read: fn(&mut T, &'static str)) -> RwLock<Self> {
        RwLock::new(Lazy {
            built,
            pending: initial(),
            read,
        })
    }
}

/// The table with every added text read
fn get<T>(l: &'static RwLock<Lazy<T>>) -> std::sync::RwLockReadGuard<'static, Lazy<T>> {
    let t = l.read().unwrap_or_else(|e| e.into_inner());
    if t.pending.is_empty() {
        return t;
    }
    drop(t);
    {
        let mut w = l.write().unwrap_or_else(|e| e.into_inner());
        let w = &mut *w;
        for text in std::mem::take(&mut w.pending) {
            (w.read)(&mut w.built, text);
        }
    }
    l.read().unwrap_or_else(|e| e.into_inner())
}

/// Templates, found by how they begin. A figure translates tens of texts in one frame and the table has thousands
/// of lines, so a lookup must not try every template
#[derive(Default)]
struct Templates {
    all: Vec<Entry>,
    /// The templates that begin with literal text, by that text (numbers into `all`)
    heads: BTreeMap<&'static [u8], Vec<usize>>,
    /// The templates that begin with a slot
    open: Vec<usize>,
}

impl Templates {
    fn add(&mut self, entries: impl Iterator<Item = Entry>) {
        for e in entries {
            let k = self.all.len();
            match e.en.first() {
                Some(Piece::Text(t)) => self.heads.entry(t.as_bytes()).or_default().push(k),
                _ => self.open.push(k),
            }
            self.all.push(e);
        }
    }

    /// The template that matches `s` with the most literal text (the last added of equal ones), and the slots' text
    fn best(&self, s: &str) -> Option<(&Entry, Vec<String>)> {
        let mut best: Option<((usize, usize), Vec<String>)> = None;
        let mut offer = |k: usize| {
            let en = &self.all[k].en;
            // most templates end differently: do not try them
            if matches!(en.last(), Some(Piece::Text(t)) if !s.ends_with(t)) {
                return;
            }
            let rank = (literal_len(en), k);
            if best.as_ref().is_none_or(|(r, _)| rank > *r) {
                if let Some(v) = matches(en, s) {
                    best = Some((rank, v));
                }
            }
        };
        self.open.iter().for_each(|&k| offer(k));
        // every head that `s` begins with, from the longest: the last head up to `end` in order either is one, or
        // shows how much of `s` the shorter ones can have
        let mut end = Bound::Included(s.as_bytes());
        while let Some((head, ks)) = (self.heads)
            .range::<[u8], _>((Bound::Unbounded, end))
            .next_back()
        {
            end = if s.as_bytes().starts_with(head) {
                ks.iter().for_each(|&k| offer(k));
                Bound::Excluded(*head)
            } else {
                let same = s.bytes().zip(*head).take_while(|(a, b)| a == *b).count();
                Bound::Included(&s.as_bytes()[..same])
            };
        }
        best.map(|((_, k), v)| (&self.all[k], v))
    }
}

type Entries = RwLock<Lazy<Templates>>;

/// Message templates
fn table() -> &'static Entries {
    static T: OnceLock<Entries> = OnceLock::new();
    T.get_or_init(|| Lazy::new(Templates::default(), |v, t| v.add(entries(t, false))))
}

/// The names of the `# items` sections ([`translate_item`])
fn item_table() -> &'static Entries {
    static T: OnceLock<Entries> = OnceLock::new();
    T.get_or_init(|| Lazy::new(Templates::default(), |v, t| v.add(entries(t, true))))
}

type Lines = RwLock<Lazy<HashMap<&'static str, &'static str>>>;

/// The table by whole English line for [`translate_doc`] (later lines win). The help of every command is
/// translated at each start, so this is a hash lookup rather than a pass over the templates
fn whole_lines() -> &'static Lines {
    static T: OnceLock<Lines> = OnceLock::new();
    T.get_or_init(|| Lazy::new(HashMap::new(), |m, t| m.extend(lines(t))))
}

/// Add a table of the same format as `lensbench-lang/lang/ja.tsv` (the entry points add that table, and an exe
/// that adds plugins adds the Japanese of their messages, at start-up; the text is read when it is first needed). Check it with [`check_table`] in a test
pub fn add_table(text: &'static str) {
    fn add<T>(l: &RwLock<Lazy<T>>, text: &'static str) {
        l.write()
            .unwrap_or_else(|e| e.into_inner())
            .pending
            .push(text);
    }
    add(table(), text);
    add(item_table(), text);
    add(whole_lines(), text);
}

fn lines(text: &'static str) -> impl Iterator<Item = (&'static str, &'static str)> {
    table_lines(text)
        .filter(|(i, _, _)| !i)
        .map(|(_, en, ja)| (en, ja))
}

/// Check a table: each line has a tab, the same `{…}` in English and Japanese, unnamed `{}` in the same
/// order, no two slots side by side, and no English twice. The errors name the line
pub fn check_table(text: &str) -> Result<(), String> {
    let mut seen = std::collections::HashMap::new();
    for (n, l) in text.lines().enumerate() {
        if l.trim().is_empty() || l.starts_with('#') {
            continue;
        }
        let at = |m: &str| format!("line {}: {m}: {l}", n + 1);
        let (en, ja) = l.split_once('\t').ok_or_else(|| at("no tab"))?;
        if let Some(k) = seen.insert(en, n + 1) {
            return Err(at(&format!("the same English as line {k}")));
        }
        let slots = |t: &str, unnamed: bool| {
            let mut v: Vec<String> = pieces(t)
                .into_iter()
                .filter_map(|p| match p {
                    Piece::Slot(s) if !unnamed || s == "{}" || s.starts_with("{:") => {
                        Some(s.to_string())
                    }
                    _ => None,
                })
                .collect();
            if !unnamed {
                v.sort();
            }
            v
        };
        if slots(en, false) != slots(ja, false) {
            return Err(at("different slots"));
        }
        // 名前の無い {}・{:..} は引数の順に埋まるので、英語と日本語で順を変えない
        if slots(en, true) != slots(ja, true) {
            return Err(at("unnamed slots in a different order"));
        }
        if pieces(en)
            .windows(2)
            .any(|w| matches!(w, [Piece::Slot(_), Piece::Slot(_)]))
        {
            return Err(at("two slots side by side can't be matched"));
        }
    }
    Ok(())
}

/// Match `s` against the pieces `p` (anchored at both ends); the slots' text in order
#[doc(hidden)]
pub fn matches(p: &[Piece], s: &str) -> Option<Vec<String>> {
    matches_at(p, s, false)
}

/// [`matches`]; `open` is whether the text just before ends with "("
fn matches_at(p: &[Piece], s: &str, open: bool) -> Option<Vec<String>> {
    match p.split_first() {
        None => s.is_empty().then(Vec::new),
        Some((Piece::Text(t), rest)) => matches_at(rest, s.strip_prefix(*t)?, t.ends_with('(')),
        Some((Piece::Slot(name), rest)) => {
            // shortest slot text first; a slot never takes an empty string, except a whole
            // parenthesis "({})" (an empty list: "no state x ()")
            let next = match rest.first() {
                Some(Piece::Text(t)) => Some(*t),
                _ => None,
            };
            let empty = open && next.is_some_and(|t| t.starts_with(')'));
            let ends: Vec<usize> = match next {
                Some(t) => s
                    .match_indices(t)
                    .map(|(i, _)| i)
                    .filter(|&i| i > 0 || empty)
                    .collect(),
                None if rest.is_empty() => vec![s.len()],
                None => s.char_indices().map(|(i, _)| i).skip(1).collect(),
            };
            // 値の欄は「: 」を跨がない（跨ぐのは入れ子の誤り {e} と添え書き {why} だけ。「surface 3: cancelled」は「surface {}」に
            // 当てず、「: 」で分けて訳す）
            let nested = *name == "{e}" || *name == "{why}";
            // ラベルの欄（{what}・{hint}）は句（「incidence angle」）が入るので長い方から。ほかは短い方から
            let mut ends = ends;
            if matches!(name.to_ascii_lowercase().as_str(), "{what}" | "{hint}") {
                ends.reverse();
            }
            ends.into_iter()
                .filter(|&i| {
                    let colon =
                        s[..i].contains(": ") || (s[..i].ends_with(':') && s[i..].starts_with(' '));
                    (i > 0 || empty) && (nested || !colon)
                })
                .find_map(|i| {
                    let mut v = matches_at(rest, &s[i..], false)?;
                    v.insert(0, s[..i].to_string());
                    Some(v)
                })
        }
    }
}

/// A slot whose text is itself a message to translate: `{e}`, `{why}`, `{hint}`, `{what}` (any case)
fn is_text_slot(s: &str) -> bool {
    matches!(
        s.to_ascii_lowercase().as_str(),
        "{e}" | "{why}" | "{hint}" | "{what}"
    )
}

/// Fill the Japanese template with the slot texts (by slot token, in order for repeated tokens)
#[doc(hidden)]
pub fn fill(e: &Entry, vals: Vec<String>) -> String {
    let slots: Vec<&&str> =
        e.en.iter()
            .filter_map(|p| match p {
                Piece::Slot(s) => Some(s),
                Piece::Text(_) => None,
            })
            .collect();
    let mut used = vec![false; vals.len()];
    let mut out = String::new();
    for p in &e.ja {
        match p {
            Piece::Text(t) => out.push_str(t),
            Piece::Slot(s) => {
                let i = slots
                    .iter()
                    .enumerate()
                    .position(|(i, x)| *x == s && !used[i])
                    .or_else(|| slots.iter().position(|x| *x == s));
                match i {
                    Some(i) => {
                        used[i] = true;
                        // 文の欄（`{e}`・`{why}`・`{hint}`・`{what}`）だけ訳す。名前・数などの値はそのまま
                        // （ファイル名「surface 3.zmx」を「面 3.zmx」にしない）
                        if is_text_slot(s) {
                            out.push_str(&translate(&vals[i]));
                        } else {
                            out.push_str(&vals[i]);
                        }
                    }
                    None => out.push_str(s),
                }
            }
        }
    }
    out
}

/// Literal text length of a template (a longer one is more specific)
fn literal_len(p: &[Piece]) -> usize {
    p.iter()
        .map(|x| match x {
            Piece::Text(t) => t.len(),
            Piece::Slot(_) => 0,
        })
        .sum()
}

/// Translate one English message into Japanese with the table (None if no entry matches). When several
/// entries match, the one with the most literal text wins (`input {}` loses to `input {key} must be …`)
fn lookup(s: &str) -> Option<String> {
    lookup_in(table(), s)
}

/// The best entry of table `t` for `s`, filled. The lock is released before filling: [`fill`] translates the
/// text slots again ([`translate`]), and a nested read while another thread waits to write (the first use of a
/// table reads the added texts) would wait for ever
fn lookup_in(t: &'static Entries, s: &str) -> Option<String> {
    let (e, v) = {
        let t = get(t);
        let (e, v) = t.built.best(s)?;
        (e.clone(), v)
    };
    Some(fill(&e, v))
}

/// The Japanese of an English message (the whole message, otherwise each `": "`-separated part,
/// otherwise, when every sentence has a line, each sentence: a note of several sentences joined by `". "`
/// becomes sentences joined by "。")
pub fn translate(s: &str) -> String {
    if let Some(t) = lookup(s) {
        return t;
    }
    match s.split_once(": ") {
        Some((a, b)) => format!("{}: {}", translate(a), translate(b)),
        // 文ごとに表の行があるときだけ（英語の文が混ざったまま「。」でつながない）
        None if s.contains(". ") => s
            .split(". ")
            .map(lookup)
            .collect::<Option<Vec<_>>>()
            .map_or_else(|| s.to_string(), |v| v.join("。")),
        None => s.to_string(),
    }
}

/// The message in the current language (English as written, Japanese from the table)
pub fn tr(s: &str) -> String {
    if is_ja() {
        translate(s)
    } else {
        s.to_string()
    }
}

/// The Japanese of a line only when a table line is exactly that text (descriptions: an
/// English text with no line of its own must not be taken apart by message templates such as `surface {}`)
fn exact(s: &str) -> Option<String> {
    get(whole_lines()).built.get(s).map(|j| j.to_string())
}

/// Japanese of a description of several lines (help, analysis settings): each line from its own table line
/// (a trailing ` [unit]` is kept as it is); lines with no line of their own stay English
pub fn translate_doc(s: &str) -> String {
    let line = |l: &str| {
        exact(l)
            .or_else(|| {
                let (a, u) = l.rsplit_once(" [").filter(|(_, u)| u.ends_with(']'))?;
                exact(a).map(|j| format!("{j} [{u}"))
            })
            .unwrap_or_else(|| l.to_string())
    };
    s.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

/// The Japanese of a name from an `# items` section of the table (a tolerance item such as
/// `L1 group decenter x`); other text stays as it is
pub fn translate_item(s: &str) -> String {
    lookup_in(item_table(), s).unwrap_or_else(|| s.to_string())
}

/// [`translate_item`] in the current language
pub fn tr_item(s: &str) -> String {
    if is_ja() {
        translate_item(s)
    } else {
        s.to_string()
    }
}

/// [`translate_doc`] in the current language
pub fn tr_doc(s: &str) -> String {
    if is_ja() {
        translate_doc(s)
    } else {
        s.to_string()
    }
}

/// A warning line for the terminal: "warning: …" in English, "注意: …" (translated) in Japanese
pub fn warning(w: impl AsRef<str>) -> String {
    tr(&format!("warning: {e}", e = w.as_ref()))
}
