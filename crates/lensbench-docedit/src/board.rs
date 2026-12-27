//! 結果のボードの持ち方: 解析のカードの並び、カードの組（名前を付けて保存し、どの文書でも呼び出す）、ボード全体で 1 つの
//! 比較の基準、文書の控え（名前を付けて残した時点の文書）。画面に依らない。
//!
//! カードの解析は、系のまとめの並びの解析の項目（[`AnalysisItem`]）と同じ形で持つ。カードの条件は条件の帯に従い、
//! 留めたカードだけ自分の値を持つ（[`crate::conditions`]）。ボードは文書の `gui.board` に、組はアプリの設定に入る

use std::collections::BTreeMap;

use lensbench_project::report_layout::{AnalysisItem, ReportItem, ReportLayout};
use lensbench_project::{BeamRole, Project};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::conditions::Conds;
use crate::i18n::n_;
use crate::runs::RunKind;

/// ワークスペース: 作業の段ごとに、結果のボードのカードと、左の区画の一覧・右の設定の既定を分ける。図・表・選択は場によらず 1 つ
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Space {
    /// システムを組む
    #[default]
    Build,
    /// 解析で評価する
    Evaluate,
    /// 最適化・差し替え・ズーム・温度の状態
    Design,
    Tolerance,
    /// 光束・検出器と、非順次・迷光・スクリプトの計算
    Measure,
    /// レポート・図面・書き出し
    Output,
}

impl Space {
    /// 画面に並べる順
    pub const ALL: [Space; 6] = [
        Space::Build,
        Space::Evaluate,
        Space::Design,
        Space::Tolerance,
        Space::Measure,
        Space::Output,
    ];

    /// 名前（tr の鍵）
    pub fn name(self) -> &'static str {
        match self {
            Space::Build => n_("Build"),
            Space::Evaluate => n_("Evaluate"),
            Space::Design => n_("Design"),
            Space::Tolerance => n_("Tolerance"),
            Space::Measure => n_("Measure"),
            Space::Output => n_("Output"),
        }
    }

    /// 大きさなどを場ごとに覚える鍵（文書の `gui.board.spaces` の鍵と同じ）
    pub fn key(self) -> &'static str {
        match self {
            Space::Build => "build",
            Space::Evaluate => "evaluate",
            Space::Design => "design",
            Space::Tolerance => "tolerance",
            Space::Measure => "measure",
            Space::Output => "output",
        }
    }

    /// 種類 k の実行をする場
    pub fn of_run(k: RunKind) -> Space {
        match k {
            RunKind::Optimize
            | RunKind::Swap
            | RunKind::Zoom
            | RunKind::FocusCurve
            | RunKind::Thermal => Space::Design,
            RunKind::Tolerance => Space::Tolerance,
            RunKind::Nsc | RunKind::Pst | RunKind::Ghost => Space::Measure,
            RunKind::Script => Space::Output,
        }
    }

    /// 文書 p でこの場を初めて開いたときのカード。組む・評価は系の種類に合う組、測定は干渉計なら干渉縞・光源があれば
    /// パワーの収支（どちらも無い系では計算できないので出さない）、公差は実行のカードだけなので空
    pub fn first_cards(self, p: &Project) -> Vec<Card> {
        match self {
            Space::Build | Space::Evaluate => fitting_set(p).cards,
            Space::Measure => {
                let mut v = fitting_set(p).cards;
                v.retain(|c| c.analysis.name == INTERFERENCE);
                if !p.sources.is_empty() {
                    v.push(Card::new(POWER));
                }
                v
            }
            _ => (self.fixed_cards().iter()).map(|c| Card::new(*c)).collect(),
        }
    }

    /// 系の種類によらない場の最初のカード（組む・評価・測定は空）
    fn fixed_cards(self) -> &'static [&'static str] {
        match self {
            Space::Build | Space::Evaluate | Space::Measure | Space::Tolerance => &[],
            Space::Design => &["spot"],
            Space::Output => &["bom", "info"],
        }
    }

    /// カードがこの場の最初のまま（どの系の種類のものでも）か。文書を開いたとき、自分で並べたボードは替えない
    pub fn is_first(self, cards: &[Card]) -> bool {
        match self {
            Space::Build | Space::Evaluate => is_builtin(cards),
            Space::Measure => {
                let names = [INTERFERENCE, POWER].map(first_card);
                cards.len() <= names.len()
                    && cards.windows(2).all(|w| w[0] != w[1])
                    && cards.iter().all(|c| names.contains(&plain(c)))
            }
            _ => {
                let v = self.fixed_cards();
                cards.len() == v.len() && cards.iter().zip(v).all(|(c, n)| *c == Card::new(*n))
            }
        }
    }
}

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
        Card::of_item(AnalysisItem::new(name), false)
    }

    /// 解析の項目からカードを作る。帯で視野・波長を選ぶ解析（`takes_sel`）なら、params の視野・波長（1 以上の整数）は
    /// 留めた値にする。選ばない解析の同じ名前の引数は、その解析の引数なので params に残す
    pub fn of_item(mut analysis: AnalysisItem, takes_sel: bool) -> Card {
        let mut pin: Option<Conds> = None;
        for k in COND_KEYS.into_iter().filter(|_| takes_sel) {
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

    /// 系のまとめの解析の項目: 留めた視野・波長（0 でないもの）を params に入れる。帯に従うカードは帯の値 band を入れる。
    /// 帯で視野・波長を選ばない解析（`takes_sel` が false）には入れない
    pub fn report_item(&self, band: Conds, takes_sel: bool) -> AnalysisItem {
        let mut a = self.analysis.clone();
        if !takes_sel {
            return a;
        }
        let c = crate::conditions::effective(band, self.pin);
        for (k, n) in [("field", c.field), ("wave", c.wave)] {
            if n > 0 {
                a.params.insert(k.into(), Value::from(n));
            }
        }
        a
    }
}

/// 比較の基準（どのカードの図にも重ねる結果。ボード全体で 1 つ）
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Compare {
    /// 変更前: システムを変える前の結果
    #[default]
    Before,
    /// 重ねない
    Off,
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
    /// 組むの場のカードの並び（格子に左上から）
    pub cards: Vec<Card>,
    /// ほかの場のカード（無い場は最初のカード、[`Space::first_cards`]）
    pub spaces: BTreeMap<Space, Vec<Card>>,
    pub compare: Compare,
    /// 文書の控え（残した順）
    pub keeps: Vec<Keep>,
    /// 見るパラメータの名前（システムのプロパティの「パラメータ」の節。画面は別に持ち、文書のファイルを読み書きするときだけ入れる）
    pub params: Vec<String>,
    /// レイアウトに重ねる状態・光束・経路の選び（種類ごとの `"all"` か名前の並びと、ずらす量 `offset`。`params` と同じく、
    /// 画面は別に持つ）
    pub overlay: Map<String, Value>,
}

/// [`Board::overlay`] のキー
pub const OVERLAY_KEYS: [&str; 5] = ["cfgs", "states", "beams", "beam_paths", "offset"];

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

/// 最初から持つ組の名前（訳す前の英語、[`builtin_sets`] の順）
pub fn builtin_names() -> [&'static str; BUILTIN.len()] {
    BUILTIN.map(|b| b.0)
}

/// 最初から持つ組（結像・アフォーカル・干渉計・照明）。名前は訳す前の英語
pub fn builtin_sets() -> Vec<BoardSet> {
    (0..BUILTIN.len()).map(builtin).collect()
}

/// 最初から持つ組 k 番（[`BUILTIN`] の順）
fn builtin(k: usize) -> BoardSet {
    let (name, cards) = BUILTIN[k];
    BoardSet {
        name: name.to_string(),
        cards: cards.iter().map(|c| first_card(c)).collect(),
    }
}

/// 組・場の最初に出す解析 name のカード。干渉縞は検出面の上で重ねる（解析の既定の瞳の上は、光束ごとの主光線を基準に
/// するので、腕の傾きと光路長の差が縞に出ない）
fn first_card(name: &str) -> Card {
    let mut c = Card::new(name);
    if name == INTERFERENCE {
        c.analysis.params.insert("mode".into(), "detector".into());
    }
    c
}

/// 文書 p の系の種類に合う最初の組: 参照光の光束があれば干渉計（干渉のカードには試料と参照の光束の名前を入れる）、
/// 像空間がアフォーカルならアフォーカル、ほかは結像。照明は文書からは決まらないので選ばない
pub fn fitting_set(p: &Project) -> BoardSet {
    let beam = |r: BeamRole| p.beams.iter().find(|b| b.role == Some(r));
    if let Some(reference) = beam(BeamRole::Reference) {
        let mut s = builtin(2);
        if let Some(sample) = beam(BeamRole::Sample) {
            for c in s
                .cards
                .iter_mut()
                .filter(|c| c.analysis.name == INTERFERENCE)
            {
                for (k, b) in ARMS.into_iter().zip([sample, reference]) {
                    c.analysis.params.insert(k.into(), b.name.clone().into());
                }
            }
        }
        return s;
    }
    builtin(if p.afocal { 1 } else { 0 })
}

/// 光源から検出器までのパワーの収支の解析
const POWER: &str = "power-budget";
/// 2 つの光束の干渉縞の解析
pub const INTERFERENCE: &str = "interference";
/// 干渉の 2 つの光束の引数
pub const ARMS: [&str; 2] = ["beam1", "beam2"];

/// 干渉のカードから、[`fitting_set`] が入れる光束の名前を除いたもの
fn plain(c: &Card) -> Card {
    let mut c = c.clone();
    if c.analysis.name == INTERFERENCE {
        for k in ARMS {
            c.analysis.params.remove(k);
        }
    }
    c
}

/// カードが最初から持つ組のまま（[`fitting_set`] が入れた光束の名前のほか、設定・大きさ・並びを変えていない）か。
/// 文書を開いたとき、自分で並べたボードは替えず、組のままのボードだけを系の種類に合わせるのに使う
pub fn is_builtin(cards: &[Card]) -> bool {
    let cards: Vec<Card> = cards.iter().map(plain).collect();
    builtin_sets().iter().any(|s| s.cards == cards)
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
    /// 文書の `gui.board` の JSON から。知らないキー・控えに無い比較の基準は誤り
    pub fn from_value(v: &Value) -> Result<Board, String> {
        unknown_key(
            v,
            &["cards", "spaces", "compare", "keeps", "params", "overlay"],
            "the board",
        )?;
        let cards = cards_of(v.get("cards"), "board")?;
        let mut spaces = BTreeMap::new();
        if let Some(o) = v.get("spaces") {
            let others = Space::ALL.into_iter().filter(|s| *s != Space::Build);
            let keys: Vec<&str> = others.clone().map(Space::key).collect();
            unknown_key(o, &keys, "board spaces")?;
            for s in others {
                if let Some(x) = o.get(s.key()) {
                    spaces.insert(s, cards_of(Some(x), &format!("board {}", s.key()))?);
                }
            }
        }
        let keeps: Vec<Keep> = match v.get("keeps") {
            None => Vec::new(),
            Some(k) => {
                serde_json::from_value(k.clone()).map_err(|e| format!("board keeps: {e}"))?
            }
        };
        let compare = match v.get("compare") {
            None | Some(Value::Null) => Compare::Before,
            Some(Value::Bool(false)) => Compare::Off,
            Some(Value::String(n)) => Compare::Keep(n.clone()),
            Some(_) => return Err("board compare must be the name of a keep or false".into()),
        };
        let params = match v.get("params") {
            None => Vec::new(),
            Some(p) => {
                serde_json::from_value(p.clone()).map_err(|e| format!("board params: {e}"))?
            }
        };
        let overlay = match v.get("overlay") {
            None => Map::new(),
            Some(o) => {
                unknown_key(o, &OVERLAY_KEYS, "board overlay")?;
                o.as_object().cloned().unwrap_or_default()
            }
        };
        let mut b = Board {
            overlay,
            cards,
            spaces,
            compare: Compare::Before,
            keeps,
            params,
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
        if !self.spaces.is_empty() {
            m.insert(
                "spaces".into(),
                serde_json::to_value(&self.spaces).unwrap_or(Value::Null),
            );
        }
        match &self.compare {
            Compare::Keep(n) => drop(m.insert("compare".into(), Value::from(n.clone()))),
            Compare::Off => drop(m.insert("compare".into(), Value::Bool(false))),
            Compare::Before | Compare::Doc(_) => {}
        }
        if !self.keeps.is_empty() {
            m.insert(
                "keeps".into(),
                serde_json::to_value(&self.keeps).unwrap_or(Value::Null),
            );
        }
        if !self.params.is_empty() {
            m.insert("params".into(), Value::from(self.params.clone()));
        }
        if !self.overlay.is_empty() {
            m.insert("overlay".into(), Value::Object(self.overlay.clone()));
        }
        if m.is_empty() {
            Value::Null
        } else {
            Value::Object(m)
        }
    }

    /// 比較の基準を決める。控えは名前がある物だけ
    pub fn set_compare(&mut self, c: Compare) -> Result<(), String> {
        if let Compare::Keep(n) = &c {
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

    /// 控えを消す。比較の基準だったら変更前に戻す
    pub fn drop_keep(&mut self, name: &str) {
        self.keeps.retain(|k| k.name != name);
        if self.compare == Compare::Keep(name.to_string()) {
            self.compare = Compare::Before;
        }
    }

    /// 開いているほかの文書 doc を閉じた: 比較の基準だったら変更前に戻す
    pub fn doc_closed(&mut self, doc: u64) {
        if self.compare == Compare::Doc(doc) {
            self.compare = Compare::Before;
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

    /// カードを系のまとめの並びの解析の項目に（帯の値 band を帯に従うカードに入れる）。並び base の解析の項目をカードに
    /// 替え、ほかの項目（要約・面の表など）はそのまま残す（カードは base の最初の解析の所、無ければ最後に）。base に同じ
    /// 設定の解析があれば、その題を使う。takes_sel は、その名前の解析が帯で視野・波長を選ぶか
    pub fn report_layout(
        &self,
        base: &ReportLayout,
        band: Conds,
        takes_sel: impl Fn(&str) -> bool,
    ) -> ReportLayout {
        let old: Vec<&AnalysisItem> = base
            .items
            .iter()
            .filter_map(|x| match x {
                ReportItem::Analysis(a) => Some(a),
                _ => None,
            })
            .collect();
        let at = base
            .items
            .iter()
            .position(|x| matches!(x, ReportItem::Analysis(_)))
            .unwrap_or(base.items.len());
        let cards = self.cards.iter().map(|c| {
            let mut a = c.report_item(band, takes_sel(&c.analysis.name));
            let same = |o: &&&AnalysisItem| o.name == a.name && o.params == a.params;
            if let Some(o) = old.iter().find(same) {
                a.title.clone_from(&o.title);
            }
            ReportItem::Analysis(a)
        });
        let mut l = base.clone().without_analyses();
        l.items.splice(at..at, cards);
        l
    }

    /// 系のまとめの並びの解析の項目をカードにした並び（帯に従わせたいときは pin を外す）。takes_sel は [`Board::report_layout`] と同じ
    pub fn cards_of_report(l: &ReportLayout, takes_sel: impl Fn(&str) -> bool) -> Vec<Card> {
        l.items
            .iter()
            .filter_map(|x| match x {
                ReportItem::Analysis(a) => Some(Card::of_item(a.clone(), takes_sel(&a.name))),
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

    /// 組を sets に足す（同じ名前の組は置き換える。位置はそのまま）。名前の無い組・カードの無い組は誤り
    pub fn save_in(self, sets: &mut Vec<BoardSet>) -> Result<(), String> {
        if self.name.is_empty() {
            return Err("a board set needs a name".into());
        }
        if self.cards.is_empty() {
            return Err("a board set needs a card".into());
        }
        match sets.iter_mut().find(|x| x.name == self.name) {
            Some(x) => *x = self,
            None => sets.push(self),
        }
        Ok(())
    }
}

/// カードの最小の大きさ（論理ピクセル。これより小さくせず、入らなければ縦に送る）
pub const CARD_MIN: [f32; 2] = [320.0, 240.0];
/// カードの間
pub const CARD_GAP: f32 = 8.0;
/// 縦に送るときの、升の幅に対する高さ
const SCROLL_ASPECT: f32 = 0.62;

/// 格子に置いたカードの升（左上の列・行と、横・縦の升の数）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub col: usize,
    pub row: usize,
    pub w: usize,
    pub h: usize,
}

/// カードを列 cols の格子に並びの順に置く。空いた升には後ろのカードを詰める。列より広いカードは列の数まで。
/// 升（並びの順）と行の数
pub fn pack(sizes: &[CardSize], cols: usize) -> (Vec<Cell>, usize) {
    let cols = cols.max(1);
    let mut used: Vec<Vec<bool>> = Vec::new();
    let cells = sizes
        .iter()
        .map(|s| {
            let (w, h) = s.cells();
            let (w, h) = ((w as usize).min(cols), h as usize);
            let mut row = 0;
            loop {
                while used.len() < row + h {
                    used.push(vec![false; cols]);
                }
                let free = |col: &usize| {
                    (row..row + h).all(|r| used[r][*col..*col + w].iter().all(|u| !u))
                };
                if let Some(col) = (0..=cols - w).find(free) {
                    for r in &mut used[row..row + h] {
                        r[col..col + w].fill(true);
                    }
                    return Cell { col, row, w, h };
                }
                row += 1;
            }
        })
        .collect();
    let rows = used.iter().filter(|r| r.contains(&true)).count();
    (cells, rows)
}

/// ボードの中の置き方: カードごとの [左, 上, 幅, 高さ]（ボードの左上から、論理ピクセル）と全体の高さ
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Placed {
    pub rects: Vec<[f32; 4]>,
    pub height: f32,
}

/// 幅 w・高さ h のボードにカードを置く。カードは [`CARD_MIN`] より小さくしない（ボードがそれより狭ければ幅いっぱい）。
/// 送らずに入る列の数のうち、図がいちばん大きく見えるもの（升の幅と、高さの 1.4 倍の小さい方）を選んで高さいっぱいに
/// 広げる。どの列の数でも入らなければ、いちばん多い列で縦に送る
pub fn place(sizes: &[CardSize], w: f32, h: f32) -> Placed {
    if sizes.is_empty() {
        return Placed::default();
    }
    let span = |n: usize, one: f32| n as f32 * one + n.saturating_sub(1) as f32 * CARD_GAP;
    let fit = ((w + CARD_GAP) / (CARD_MIN[0] + CARD_GAP)).floor().max(1.0) as usize;
    let total: usize = sizes.iter().map(|s| s.cells().0 as usize).sum();
    let most = fit.min(total);
    let part = |all: f32, n: usize| (all - (n - 1) as f32 * CARD_GAP) / n as f32;
    let mut best: Option<(f32, usize, f32)> = None;
    for cols in 1..=most {
        let (_, rows) = pack(sizes, cols);
        let (cw, ch) = (part(w, cols), part(h, rows));
        let score = cw.min(ch * 1.4);
        if ch >= CARD_MIN[1] && best.is_none_or(|b| score > b.0) {
            best = Some((score, cols, ch));
        }
    }
    let (cols, ch) = match best {
        Some((_, cols, ch)) => (cols, ch),
        None => (most, (part(w, most) * SCROLL_ASPECT).max(CARD_MIN[1])),
    };
    let cw = part(w, cols);
    let (cells, rows) = pack(sizes, cols);
    Placed {
        rects: cells
            .iter()
            .map(|c| {
                [
                    c.col as f32 * (cw + CARD_GAP),
                    c.row as f32 * (ch + CARD_GAP),
                    span(c.w, cw),
                    span(c.h, ch),
                ]
            })
            .collect(),
        height: span(rows, ch),
    }
}
