//! 結果のボードの持ち方: 解析のカードの並び、カードの組（名前を付けて保存し、どの文書でも呼び出す）、ボード全体で 1 つの
//! 比べる相手、文書の控え（名前を付けて残した時点の文書）。画面に依らない。
//!
//! カードの解析は、系のまとめの並びの解析の項目（[`AnalysisItem`]）と同じ形で持つ。カードの条件は条件の帯に従い、
//! 留めたカードだけ自分の値を持つ（[`crate::conditions`]）。ボードは文書の `gui.board` に、組はアプリの設定に入る

use lensbench_project::report_layout::{AnalysisItem, ReportItem, ReportLayout};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::conditions::Conds;
use crate::i18n::n_;

/// カードの格子の大きさ（横×縦の升の数）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardSize {
    #[default]
    #[serde(rename = "1x1")]
    One,
    #[serde(rename = "2x1")]
    Wide,
    #[serde(rename = "2x2")]
    Large,
}

impl CardSize {
    /// 升の数（横, 縦）
    pub fn cells(self) -> (u8, u8) {
        match self {
            CardSize::One => (1, 1),
            CardSize::Wide => (2, 1),
            CardSize::Large => (2, 2),
        }
    }
}

/// カードの結果の見せ方
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardView {
    /// 図（図の無い解析は表）
    #[default]
    Figure,
    Table,
    Json,
}

fn is_default<T: Default + PartialEq>(x: &T) -> bool {
    *x == T::default()
}

fn is_true(b: &bool) -> bool {
    *b
}

fn yes() -> bool {
    true
}

/// 解析のカード 1 枚
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Card {
    /// 解析と設定（系のまとめの解析の項目と同じ形。視野・波長は params に入れず pin に持つ）
    pub analysis: AnalysisItem,
    /// 留めた視野・波長（None は条件の帯に従う）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<Conds>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub size: CardSize,
    #[serde(default, skip_serializing_if = "is_default")]
    pub view: CardView,
    /// 系の値が変わったら計算し直す
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub live: bool,
    /// 画面の側の見せ方（図の拡大・対数・選んだ視野など）。中身は画面が決め、ここでは読まずに運ぶ
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub look: Value,
}

/// 条件の帯で選ぶ引数（カードでは pin に持つ）
const COND_KEYS: [&str; 2] = ["field", "wave"];

impl Card {
    /// 既定の設定の解析のカード（帯に従う、1×1、図、系が変わると計算し直す）
    pub fn new(name: impl Into<String>) -> Card {
        Card::of_item(AnalysisItem::new(name))
    }

    /// 解析の項目からカードを作る。params の視野・波長（1 以上の整数）は留めた値にする
    pub fn of_item(mut analysis: AnalysisItem) -> Card {
        let mut pin: Option<Conds> = None;
        for k in COND_KEYS {
            let Some(n) = analysis.params.get(k).and_then(Value::as_u64) else {
                continue;
            };
            analysis.params.remove(k);
            let p = pin.get_or_insert_with(Conds::default);
            if k == "field" {
                p.field = n as usize;
            } else {
                p.wave = n as usize;
            }
        }
        Card {
            analysis,
            pin,
            size: CardSize::default(),
            view: CardView::default(),
            live: true,
            look: Value::Null,
        }
    }

    /// 系のまとめの解析の項目: 留めた視野・波長（0 でないもの）を params に入れる。帯に従うカードは帯の値 band を入れる
    pub fn report_item(&self, band: Conds) -> AnalysisItem {
        let mut a = self.analysis.clone();
        let c = crate::conditions::effective(band, self.pin);
        for (k, n) in [("field", c.field), ("wave", c.wave)] {
            if n > 0 {
                a.params.insert(k.into(), Value::from(n));
            }
        }
        a
    }
}

/// 比べる相手（ボード全体で 1 つ）
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Compare {
    /// 開いているほかの文書（画面の文書の番号。開いている間だけの選びで、保存しない）
    Doc(u64),
    /// この文書の控え（名前）
    Keep(String),
}

/// 文書の控え: 名前を付けて残した時点の文書（プロジェクトの JSON。`gui` は持たない）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keep {
    pub name: String,
    pub project: Value,
}

/// 結果のボード（文書に 1 つ）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Board {
    /// カードの並び（格子に左上から）
    pub cards: Vec<Card>,
    pub compare: Option<Compare>,
    /// 文書の控え（残した順）
    pub keeps: Vec<Keep>,
}

/// 名前を付けたカードの組（並びと大きさも持つ）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardSet {
    pub name: String,
    pub cards: Vec<Card>,
}

/// 最初から持つ組（名前は訳す前の英語、解析の名前）
const BUILTIN: [(&str, &[&str]); 4] = [
    (n_("Imaging"), &["spot", "mtf", "wavefront"]),
    (n_("Afocal"), &["wavefront", "zernike", "footprint"]),
    (
        n_("Interferometer"),
        &["interference", "wavefront", "zernike"],
    ),
    // 迷光（非順次・PST・ゴースト）は長い計算の「実行」なのでカードの組に入れない
    (
        n_("Illumination"),
        &[
            "relative-illumination",
            "vignetting",
            "transmission",
            "footprint",
        ],
    ),
];

/// 最初から持つ組（結像・アフォーカル・干渉計・照明）。名前は訳す前の英語
pub fn builtin_sets() -> Vec<BoardSet> {
    BUILTIN
        .iter()
        .map(|(name, cards)| BoardSet {
            name: name.to_string(),
            cards: cards.iter().map(|c| Card::new(*c)).collect(),
        })
        .collect()
}

/// オブジェクト o の知らないキー（allowed の外）があれば誤り
fn unknown_key(o: &Value, allowed: &[&str], what: &str) -> Result<(), String> {
    match o.as_object() {
        None => Err(format!("{what} must be an object")),
        Some(m) => match m.keys().find(|k| !allowed.contains(&k.as_str())) {
            Some(k) => Err(format!("{what} has an unknown key {k}")),
            None => Ok(()),
        },
    }
}

/// カードの並びを JSON から（誤りにはカードの番号を添える）
fn cards_of(v: Option<&Value>, what: &str) -> Result<Vec<Card>, String> {
    let Some(v) = v else {
        return Ok(Vec::new());
    };
    let a = v
        .as_array()
        .ok_or_else(|| format!("{what} cards must be a list"))?;
    a.iter()
        .enumerate()
        .map(|(i, x)| {
            serde_json::from_value(x.clone()).map_err(|e| format!("{what} card {}: {e}", i + 1))
        })
        .collect()
}

impl Board {
    /// 文書の `gui.board` の JSON から。知らないキー・控えに無い比べる相手は誤り
    pub fn from_value(v: &Value) -> Result<Board, String> {
        unknown_key(v, &["cards", "compare", "keeps"], "the board")?;
        let cards = cards_of(v.get("cards"), "board")?;
        let keeps: Vec<Keep> = match v.get("keeps") {
            None => Vec::new(),
            Some(k) => {
                serde_json::from_value(k.clone()).map_err(|e| format!("board keeps: {e}"))?
            }
        };
        let compare = match v.get("compare") {
            None | Some(Value::Null) => None,
            Some(Value::String(n)) => Some(Compare::Keep(n.clone())),
            Some(_) => return Err("board compare must be the name of a keep".into()),
        };
        let mut b = Board {
            cards,
            compare: None,
            keeps,
        };
        for (i, k) in b.keeps.iter().enumerate() {
            if b.keeps[..i].iter().any(|x| x.name == k.name) {
                return Err(format!("board keeps: two keeps are named {}", k.name));
            }
        }
        b.set_compare(compare)?;
        Ok(b)
    }

    /// `gui.board` の JSON。開いているほかの文書との比べは書かない。空のボードは Null
    pub fn to_value(&self) -> Value {
        let mut m = Map::new();
        if !self.cards.is_empty() {
            m.insert(
                "cards".into(),
                serde_json::to_value(&self.cards).unwrap_or(Value::Null),
            );
        }
        if let Some(Compare::Keep(n)) = &self.compare {
            m.insert("compare".into(), Value::from(n.clone()));
        }
        if !self.keeps.is_empty() {
            m.insert(
                "keeps".into(),
                serde_json::to_value(&self.keeps).unwrap_or(Value::Null),
            );
        }
        if m.is_empty() {
            Value::Null
        } else {
            Value::Object(m)
        }
    }

    /// 比べる相手を決める（None は比べない）。控えは名前がある物だけ
    pub fn set_compare(&mut self, c: Option<Compare>) -> Result<(), String> {
        if let Some(Compare::Keep(n)) = &c {
            if self.keep_of(n).is_none() {
                return Err(format!("no keep named {n} to compare with"));
            }
        }
        self.compare = c;
        Ok(())
    }

    /// 名前 name の控え
    pub fn keep_of(&self, name: &str) -> Option<&Keep> {
        self.keeps.iter().find(|k| k.name == name)
    }

    /// 文書 project（プロジェクトの JSON）を控えに残す。同じ名前の控えは置き換える（位置はそのまま）。`gui` は落とす
    pub fn keep(&mut self, name: &str, mut project: Value) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("a keep needs a name".into());
        }
        if let Some(o) = project.as_object_mut() {
            o.remove("gui");
        }
        let k = Keep {
            name: name.to_string(),
            project,
        };
        match self.keeps.iter_mut().find(|x| x.name == name) {
            Some(x) => *x = k,
            None => self.keeps.push(k),
        }
        Ok(())
    }

    /// 控えを消す。比べる相手だったら比べるのをやめる
    pub fn drop_keep(&mut self, name: &str) {
        self.keeps.retain(|k| k.name != name);
        if self.compare == Some(Compare::Keep(name.to_string())) {
            self.compare = None;
        }
    }

    /// 開いているほかの文書 doc を閉じた: 比べる相手だったらやめる
    pub fn doc_closed(&mut self, doc: u64) {
        if self.compare == Some(Compare::Doc(doc)) {
            self.compare = None;
        }
    }

    /// カード c を後ろに足す。足した位置
    pub fn add(&mut self, c: Card) -> usize {
        self.cards.push(c);
        self.cards.len() - 1
    }

    /// i のカードを to の位置へ動かす（外の番号は何もしない）
    pub fn move_card(&mut self, i: usize, to: usize) {
        if i < self.cards.len() && to < self.cards.len() {
            let c = self.cards.remove(i);
            self.cards.insert(to, c);
        }
    }

    /// 今のカードの並びを組にする
    pub fn to_set(&self, name: &str) -> BoardSet {
        BoardSet {
            name: name.trim().to_string(),
            cards: self.cards.clone(),
        }
    }

    /// 組のカードに置き換える（比べる相手と控えはそのまま）
    pub fn apply_set(&mut self, s: &BoardSet) {
        self.cards = s.cards.clone();
    }

    /// カードを系のまとめの並びの解析の項目に（帯の値 band を帯に従うカードに入れる）。要約・面の表などは
    /// [`ReportLayout::with_analyses`] と同じ既定の並び
    pub fn report_layout(&self, band: Conds) -> ReportLayout {
        let mut l = ReportLayout::with_analyses(&[]).without_analyses();
        l.items.extend(
            self.cards
                .iter()
                .map(|c| ReportItem::Analysis(c.report_item(band))),
        );
        l
    }

    /// 系のまとめの並びの解析の項目をカードにした並び（帯に従わせたいときは pin を外す）
    pub fn cards_of_report(l: &ReportLayout) -> Vec<Card> {
        l.items
            .iter()
            .filter_map(|x| match x {
                ReportItem::Analysis(a) => Some(Card::of_item(a.clone())),
                _ => None,
            })
            .collect()
    }
}

impl BoardSet {
    /// 組の JSON（{name, cards}）から
    pub fn from_value(v: &Value) -> Result<BoardSet, String> {
        unknown_key(v, &["name", "cards"], "a board set")?;
        let name = v
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("a board set needs a name")?
            .to_string();
        let cards = cards_of(v.get("cards"), &format!("board set {name}"))?;
        Ok(BoardSet { name, cards })
    }
}
