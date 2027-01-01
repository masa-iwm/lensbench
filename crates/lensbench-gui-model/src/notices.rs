//! 注意の一覧（開いている文書の誤りと注意）の行。文書から分かる注意は serve の `notices` の答え
//! （[`lensbench_project::notices`]）、ほかは画面の側だけが知っているもの（最後の操作の誤り・計算できなかったカード・
//! 結果の注意・同梱のカタログのガラス・計算したケラレ）で、同じ形の行にそろえる

use lensbench_gui_base::i18n::{n_, tr, trf};
use lensbench_project::notices::{Notice, NoticesView, Target};
use serde::Deserialize as _;
use serde_json::Value;

/// serve の `notices` の写し
#[derive(Default)]
pub struct NoticeCopy {
    /// 頼んだときの文書の版と系の世代
    pub asked: Option<(u64, u64)>,
    /// 返事を待っている
    pub waiting: bool,
    pub list: Vec<Notice>,
}

impl NoticeCopy {
    /// 系が変わって捨てた: 次の画面で頼み直す
    pub fn skipped(&mut self) {
        self.asked = None;
        self.waiting = false;
    }

    /// 返事（誤りなら None。前の系の注意を残さない）。下の行にも出す新しい誤りを返す（[`new_macro_errors`]）
    pub fn took(&mut self, v: Option<&Value>) -> Option<String> {
        self.waiting = false;
        let now = v
            .and_then(|v| NoticesView::deserialize(v).ok())
            .map(|v| v.notices)
            .unwrap_or_default();
        let before = std::mem::replace(&mut self.list, now);
        new_macro_errors(&before, &self.list)
    }
}

/// 行が指す物
#[derive(Debug, Clone, PartialEq)]
pub enum At {
    Doc(Target),
    /// ボードのカード
    Card(u64),
}

/// 一覧の 1 行（文は訳した後）
pub struct Row {
    pub error: bool,
    /// 種類の名前（tr の鍵）
    pub kind: &'static str,
    pub text: String,
    pub at: Option<At>,
}

/// serve の注意の種類の名前（tr の鍵）
fn kind_label(kind: &str) -> &'static str {
    match kind {
        "fit" => n_("Fitted values"),
        "catalog" => n_("Catalog"),
        "nominal_spectrum" => n_("Light source"),
        "no_qe" => n_("Detector"),
        "mech" => n_("Mechanics"),
        "motion" => n_("Motions"),
        "model_glass" => n_("Glass"),
        "coating" => n_("Coating"),
        "glass_thickness" => n_("Thickness"),
        "overlap" => n_("Gap"),
        "temperature" => n_("Environment"),
        "overfill" | "spill" => n_("Vignetting"),
        "macro" => n_("ZPL macros"),
        "load" => n_("Reading the file"),
        _ => n_("Notices"),
    }
}

/// 光線を切っている部品
#[derive(Debug, PartialEq)]
pub struct Clip<'a> {
    pub name: &'a str,
    /// 文書の部品の名前（折る部品の出る側・裏の脚は、その本体）
    pub part: &'a str,
    /// いちばん多く切る視野・波長での割合 [%]
    pub pct: f64,
}

/// `mech-check` の結果 v で光線を切っている部品
pub fn clipping(v: &Value) -> Vec<Clip<'_>> {
    let parts = v["parts"].as_array().into_iter().flatten();
    let cut = |p: &'_ Value| p["first_max_pct"].as_f64().filter(|x| *x > 0.0);
    parts
        .filter_map(|p| {
            let name = p["name"].as_str()?;
            Some(Clip {
                name,
                part: p["part_of"].as_str().unwrap_or(name),
                pct: cut(p)?,
            })
        })
        .collect()
}

/// 解析の結果の中の、注意の文の並びの鍵
pub const RESULT_NOTES: [&str; 2] = ["warnings", "notes"];

/// カードの印に出さない文書の注意（注意の一覧だけに出す）。厚みが負のガラスと重なる玉・鏡、室温から遠い温度、光束が玉より太い・ミラーの縁の外へ出る注意は、そのカードの値の
/// 読み方が変わるのでカードにも出す
pub fn off_cards(doc: &[Notice]) -> Vec<Notice> {
    let v = doc.iter().filter(|n| {
        !matches!(
            n.kind.as_str(),
            "overfill" | "spill" | "glass_thickness" | "overlap" | "temperature"
        )
    });
    v.cloned().collect()
}

/// 解析の結果 v の注意（英語の文。同じ文は 1 つ）。文書の注意 doc に同じ文があるもの（合わせた値の注意。どの解析の結果
/// にも付く）は除く
pub fn result_notes<'a>(v: &'a Value, doc: &[Notice]) -> Vec<&'a str> {
    let mut out = Vec::new();
    let all = RESULT_NOTES
        .iter()
        .flat_map(|k| v[k].as_array().into_iter().flatten());
    for t in all.filter_map(Value::as_str) {
        if !out.contains(&t) && !doc.iter().any(|n| n.text == t) {
            out.push(t);
        }
    }
    out
}

/// 止まった・外したマクロのソルブのうち、前の注意 `before` に無かったもの（訳した文）。値が黙って 0 などになるので、
/// 一覧のほかに下の行にも出す
pub fn new_macro_errors(before: &[Notice], now: &[Notice]) -> Option<String> {
    let new = now
        .iter()
        .filter(|n| n.kind == "macro" && !before.contains(n));
    let l: Vec<_> = new.map(|n| lensbench_core::i18n::tr(&n.text)).collect();
    (!l.is_empty()).then(|| l.join("\n"))
}

/// 一覧に並べる物（画面が、毎フレーム借りて作る）
#[derive(Default)]
pub struct Found<'a> {
    /// 最後の操作の誤り
    pub last_error: Option<&'a str>,
    /// 計算できなかったカード（番号・解析・誤り）
    pub cards: Vec<(u64, &'a str, &'a str)>,
    /// カードの結果の注意（番号・解析・[`result_notes`]）。計算のたびに増減するので、[`Found::counts`] には数えない
    pub card_notes: Vec<(u64, &'a str, Vec<&'a str>)>,
    /// カードの図に付く注意（番号・解析・今の言語の文。比べる相手との違いなど、結果の注意に無いもの）
    pub figure_notes: Vec<(u64, &'a str, Vec<String>)>,
    /// serve の注意
    pub doc: &'a [Notice],
    /// 計算してあるケラレ
    pub clipping: Vec<Clip<'a>>,
    /// 読めなかった設定（[`crate::run_set::unread::Unread::texts`]）
    pub unread: &'a [String],
    /// ブラウザに残すファイルの困りごと（Web 版）
    pub kept_files: &'a [String],
    /// 今の文書を書き出したときの注意（.zmx に書けなかった物など）
    pub written: &'a [String],
    /// 同梱のカタログから取ったガラス
    pub builtin: &'a [String],
}

/// カードの注意の行
fn card_row(id: u64, card: &str, text: &str) -> Row {
    Row {
        error: false,
        kind: n_("Analysis"),
        text: format!("{card}: {text}"),
        at: Some(At::Card(id)),
    }
}

impl Found<'_> {
    /// 最後の操作の誤り。ほかの行と同じ誤りを下の行にも出したもの（[`new_macro_errors`] など）は、その行だけにする
    fn last(&self) -> Option<&str> {
        let t = self.last_error?;
        let mut bad = self.doc.iter().filter(|n| n.error);
        let own = bad.any(|n| t.contains(&*lensbench_core::i18n::tr(&n.text)));
        let mut listed = self.unread.iter().chain(self.kept_files);
        (!own && !listed.any(|u| t.contains(u))).then_some(t)
    }

    /// 一覧の行（誤りが先）。`card` は解析の名前（サブコマンド → 画面の名前）
    pub fn rows(&self, card: &dyn Fn(&str) -> String) -> Vec<Row> {
        let mut out = Vec::new();
        if let Some(t) = self.last() {
            out.push(Row {
                error: true,
                kind: n_("Last operation"),
                text: t.to_string(),
                at: None,
            });
        }
        out.extend(self.unread.iter().map(|t| Row {
            error: true,
            kind: n_("Reading the file"),
            text: t.clone(),
            at: None,
        }));
        out.extend(self.kept_files.iter().map(|t| Row {
            error: true,
            kind: n_("Files in the browser"),
            text: t.clone(),
            at: None,
        }));
        for (id, cmd, e) in &self.cards {
            out.push(Row {
                error: true,
                kind: n_("Analysis"),
                text: format!("{}: {}", card(cmd), lensbench_core::i18n::tr(e)),
                at: Some(At::Card(*id)),
            });
        }
        for n in self.doc {
            out.push(Row {
                error: n.error,
                kind: kind_label(&n.kind),
                text: match n.kind == "motion" {
                    true => crate::position::named(&lensbench_core::i18n::tr(&n.text)),
                    false => lensbench_core::i18n::tr(&n.text),
                },
                at: n.target.clone().map(At::Doc),
            });
        }
        out.extend(self.written.iter().map(|t| Row {
            error: false,
            kind: n_("Written file"),
            text: t.clone(),
            at: None,
        }));
        for (id, cmd, notes) in &self.card_notes {
            out.extend(
                (notes.iter()).map(|t| card_row(*id, &card(cmd), &lensbench_core::i18n::tr(t))),
            );
        }
        for (id, cmd, notes) in &self.figure_notes {
            out.extend(notes.iter().map(|t| card_row(*id, &card(cmd), t)));
        }
        for c in &self.clipping {
            out.push(Row {
                error: false,
                kind: n_("Vignetting"),
                text: trf(
                    "{}: clips up to {} % of the rays of a field",
                    &[&c.name, &format!("{:.1}", c.pct)],
                ),
                at: Some(At::Doc(Target::Mech(c.part.to_string()))),
            });
        }
        if !self.builtin.is_empty() {
            out.push(Row {
                error: false,
                kind: n_("Glass"),
                text: builtin_text(self.builtin),
                at: None,
            });
        }
        out.sort_by_key(|r| !r.error);
        out
    }

    /// 誤りの数と、注意の数（毎フレーム呼ぶので文を作らない）
    pub fn counts(&self) -> (usize, usize) {
        let bad = self.doc.iter().filter(|n| n.error).count();
        let errors = bad
            + self.cards.len()
            + self.unread.len()
            + self.kept_files.len()
            + usize::from(self.last().is_some());
        let notes = self.doc.len() - bad
            + self.clipping.len()
            + self.written.len()
            + usize::from(!self.builtin.is_empty());
        (errors, notes)
    }
}

/// 指す物の無い行に載せる説明（押しても何も選ばない訳）
pub const NO_ITEM: &str = n_("The text names no element, light source, part or card to select");

impl Row {
    /// カードの結果の注意か
    fn of_result(&self) -> bool {
        !self.error && matches!(self.at, Some(At::Card(_)))
    }

    /// 誤りか注意か（訳した後）
    pub fn level(&self) -> &'static str {
        if self.error {
            tr("Error")
        } else {
            tr("Notice")
        }
    }
}

/// 同梱のカタログから取ったガラスの知らせ
pub fn builtin_text(names: &[String]) -> String {
    trf(
        "Glass {} came from the built-in catalog (dispersion, thermal expansion and density only; no internal transmittance). Add the maker catalogs in File > Catalog folders…",
        &[&names.join(tr(", "))],
    )
}

/// 一覧の頭の数の文（カードの結果の注意は分けて数える）
pub fn head_text(rows: &[Row]) -> String {
    let errors = rows.iter().filter(|r| r.error).count();
    let cards = rows.iter().filter(|r| r.of_result()).count();
    let t = counts_text(errors, rows.len() - errors - cards);
    match cards {
        0 => t,
        _ => format!("{t} · {}", trf("{} from the cards", &[&cards])),
    }
}

/// 誤りと注意の数の文
pub fn counts_text(errors: usize, notes: usize) -> String {
    trf("{} errors · {} notices", &[&errors, &notes])
}

/// 写す文: 見出しつきのタブ区切り（誤りか注意か・種類・文）
pub fn copy_text(rows: &[Row]) -> String {
    let mut t = [tr("Level"), tr("Type"), tr("Text")].join("\t");
    for r in rows {
        let text = r.text.replace(['\t', '\n', '\r'], " ");
        t += &format!("\n{}\t{}\t{text}", r.level(), tr(r.kind));
    }
    t
}
