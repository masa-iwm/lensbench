//! 表のエリアのタブ「注意」: 開いている文書の誤りと注意を 1 つの一覧に並べる。行を押すと、その行が指す物（要素・検出器・
//! 光源・光束・機構部品・カード）を選ぶ。
//!
//! 文書から分かる注意は serve の `notices`（[`lensbench_engine::session::notices`]）が集める。ここでは、画面の側だけが
//! 知っているもの（最後の操作の誤り・計算できなかったカード・モデルガラスでの代用・同梱のカタログのガラス・計算した
//! ケラレ）を同じ形で足す。
//! `notices` は系が変わるたびに 1 回、ほかの計算が済んでから頼む

use super::*;
use lensbench_docedit::selection::Pick;
use lensbench_engine::session::notices::{Notice, NoticesView, Target};
use lensbench_gui_base::i18n::n_;

/// `notices` の写し
#[derive(Default)]
pub(super) struct Notices {
    /// 頼んだときの文書の版と系の世代
    asked: Option<(u64, u64)>,
    /// 返事を待っている
    waiting: bool,
    list: Vec<Notice>,
}

impl Notices {
    /// 系が変わって捨てた: 次の画面で頼み直す
    pub(super) fn skipped(&mut self) {
        self.asked = None;
        self.waiting = false;
    }

    /// 返事（誤りなら None。前の系の注意を残さない）
    pub(super) fn took(&mut self, v: Option<&Value>) {
        self.waiting = false;
        self.list = v
            .and_then(|v| NoticesView::deserialize(v).ok())
            .map(|v| v.notices)
            .unwrap_or_default();
    }
}

/// 行が指す物
#[derive(Debug, Clone, PartialEq)]
enum At {
    Doc(Target),
    /// ボードのカード
    Card(u64),
}

/// 一覧の 1 行（文は訳した後）
struct Row {
    error: bool,
    /// 種類の名前（tr の鍵）
    kind: &'static str,
    text: String,
    at: Option<At>,
}

/// serve の注意の種類の名前（tr の鍵）
fn kind_label(kind: &str) -> &'static str {
    match kind {
        "fit" => n_("Fitted values"),
        "catalog" => n_("Catalog"),
        "nominal_spectrum" => n_("Light source"),
        "no_qe" => n_("Detector"),
        "mech" => n_("Mechanics"),
        "load" => n_("Reading the file"),
        _ => n_("Notices"),
    }
}

/// 光線を切っている部品
#[derive(Debug, PartialEq)]
struct Clip<'a> {
    name: &'a str,
    /// 文書の部品の名前（折る部品の出る側・裏の脚は、その本体）
    part: &'a str,
    /// いちばん多く切る視野・波長での割合 [%]
    pct: f64,
}

/// `mech-check` の結果 v で光線を切っている部品
fn clipping(v: &Value) -> Vec<Clip<'_>> {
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

impl Core {
    /// 注意の集め直しのほかに待っている物の数（結果が出そろったか・下の行の「計算中」。集め直しは結果に関わらない）
    pub(super) fn pending_results(&self) -> usize {
        let own = usize::from(self.d.sys.notices.waiting);
        self.pending().saturating_sub(own)
    }

    /// 系が変わっていれば、注意を集め直すように頼む。ほかの計算を待たせないよう、手が空いてから
    pub(super) fn notices_tick(&mut self) {
        if self.d.sys.summary.is_none() {
            return;
        }
        let key = (self.d.doc.rev, self.d.sys_gen);
        // 場の系がまだ今の文書でない（組み直しを待つ・読み込み中）
        let behind = self.d.load_stale || !self.d.loc.built_combo.same(&self.d.doc);
        if self.d.sys.notices.asked == Some(key)
            || behind
            || self.d.rerun.is_some()
            || self.busy_short()
        {
            return;
        }
        self.d.sys.notices.asked = Some(key);
        self.d.sys.notices.waiting = true;
        self.calc(Tag::Notices, json!({}));
    }

    /// 今の文書の今の場の、計算できなかったカード（番号・解析・誤り。番号の順）。区画を描いている間はカードの並びが
    /// 文書に無いので、結果の側から
    fn failed_cards(&self) -> Vec<(u64, &str, &str)> {
        let mut v: Vec<_> = (self.d.results.iter())
            .filter(|(_, r)| !r.parked)
            .filter_map(|(id, r)| Some((*id, r.asked.as_str(), r.error.as_deref()?)))
            .collect();
        v.sort_unstable_by_key(|c| c.0);
        v
    }

    /// 最後の操作の誤り（カードの誤りと同じものは、しまったカードの分も除く）
    fn last_error(&self) -> Option<&str> {
        let s = &self.d.status;
        let card = |e: &str| s.text.contains(&*lensbench_core::i18n::tr(e));
        (s.error
            && !self
                .d
                .results
                .values()
                .filter_map(|r| r.error.as_deref())
                .any(card))
        .then_some(s.text.as_str())
    }

    /// 今の系で計算してあるケラレ（部品を選んだときの確かめか、機構のケラレのカード）
    fn known_clipping(&self) -> Option<Vec<Clip<'_>>> {
        let gen = self.d.sys_gen;
        let own = (self.d.sys.mech_check.as_ref())
            .filter(|c| c.0 == gen)
            .and_then(|c| c.1.as_deref());
        let card = || {
            let mut r = self.d.results.values();
            r.find(|r| r.cmd == "mech-check" && r.sys_gen == gen && r.error.is_none())
                .and_then(|r| r.value.as_ref())
        };
        own.or_else(card).map(clipping)
    }

    /// モデルガラスで代用して開いた .zmx のガラスの名前
    fn substituted(&self) -> Option<&str> {
        let (file, names) = self.d.model_glass.as_ref()?;
        (self.d.loc.doc_from.as_ref() == Some(file)).then_some(names.as_str())
    }

    /// 一覧の行（誤りが先）
    fn notice_rows(&self) -> Vec<Row> {
        let mut out = Vec::new();
        if let Some(t) = self.last_error() {
            out.push(Row {
                error: true,
                kind: n_("Last operation"),
                text: t.to_string(),
                at: None,
            });
        }
        for (id, cmd, e) in self.failed_cards() {
            out.push(Row {
                error: true,
                kind: n_("Analysis"),
                text: format!(
                    "{}: {}",
                    layout::analysis_label(cmd),
                    lensbench_core::i18n::tr(e)
                ),
                at: Some(At::Card(id)),
            });
        }
        for n in &self.d.sys.notices.list {
            out.push(Row {
                error: n.error,
                kind: kind_label(&n.kind),
                text: lensbench_core::i18n::tr(&n.text),
                at: n.target.clone().map(At::Doc),
            });
        }
        for c in self.known_clipping().into_iter().flatten() {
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
        if let Some(names) = self.substituted() {
            out.push(Row {
                error: false,
                kind: n_("Glass"),
                text: trf(
                    "Computed with model glasses (nd, νd) in place of {}, which is not in the catalogs",
                    &[&names],
                ),
                at: None,
            });
        }
        if !self.d.sys.builtin_glass.is_empty() {
            out.push(Row {
                error: false,
                kind: n_("Glass"),
                text: builtin_text(&self.d.sys.builtin_glass),
                at: None,
            });
        }
        out.sort_by_key(|r| !r.error);
        out
    }

    /// 誤りの数と、注意の数（毎フレーム呼ぶので文を作らない）
    fn notice_counts(&self) -> (usize, usize) {
        let list = &self.d.sys.notices.list;
        let bad = list.iter().filter(|n| n.error).count();
        let errors = bad + self.failed_cards().len() + usize::from(self.last_error().is_some());
        let notes = list.len() - bad
            + self.known_clipping().map_or(0, |c| c.len())
            + usize::from(self.substituted().is_some())
            + usize::from(!self.d.sys.builtin_glass.is_empty());
        (errors, notes)
    }

    /// 下の行の印: 誤りと注意の数。無ければ出さない。押すと一覧を出す
    pub(super) fn notices_mark(&mut self, ui: &mut Ui) {
        let (errors, notes) = self.notice_counts();
        if errors + notes == 0 {
            return;
        }
        let vis = ui.visuals();
        let col = if errors > 0 {
            theme::error(vis)
        } else {
            theme::warn(vis)
        };
        let b = ui
            .button(RichText::new(format!("⚠ {}", errors + notes)).color(col))
            .on_hover_text(trf(
                "{} (click for the list)",
                &[&counts_text(errors, notes)],
            ))
            .accessible_name(tr("Show the notices"));
        if b.clicked() {
            self.msgs.push(Msg::FocusKind(Kind::Notices));
        }
    }

    /// タブの中身
    pub(super) fn notices_ui(&mut self, ui: &mut Ui) {
        // 別の窓だけの画面（Web 版）でも集める
        self.notices_tick();
        if self.opening_ui(ui) {
            return;
        }
        let rows = self.notice_rows();
        let weak = theme::weak_text(ui.visuals());
        if rows.is_empty() {
            ui.label(RichText::new(tr("No errors or notices")).color(weak));
            return;
        }
        ui.horizontal(|ui| {
            let errors = rows.iter().filter(|r| r.error).count();
            ui.label(RichText::new(counts_text(errors, rows.len() - errors)).color(weak));
            let copy = ui
                .small_button(tr("Copy"))
                .on_hover_text(tr("Copy the list as a table (tab-separated)"))
                .accessible_name(tr("Copy the notices"));
            if copy.clicked() {
                ui.ctx().copy_text(copy_text(&rows));
            }
        });
        let mut go = None;
        egui::ScrollArea::vertical()
            .id_salt("notices")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (k, r) in rows.iter().enumerate() {
                    let on = r.at.as_ref().is_some_and(|a| self.notice_picked(a));
                    if ui.push_id(k, |ui| row_ui(ui, r, on)).inner {
                        go = r.at.clone();
                    }
                }
            });
        if let Some(at) = go {
            self.go_to_notice(at);
        }
    }

    /// 行の指す物を今選んでいるか
    fn notice_picked(&self, at: &At) -> bool {
        let s = &self.d.p.sel;
        match at {
            At::Card(id) => s.card() == Some(*id),
            At::Doc(Target::Block(id)) => s.elem() == Some(id),
            At::Doc(Target::Mech(n)) => s.shown_mech() == Some(n),
            At::Doc(Target::Source(n)) => *s.pick() == Pick::Source(n.clone()),
            At::Doc(Target::Beam(n)) => *s.pick() == Pick::Beam(n.clone()),
        }
    }

    /// 行の指す物を選んで、右の設定に出す
    fn go_to_notice(&mut self, at: At) {
        match at {
            At::Card(id) => self.msgs.push(Msg::Pick(Pick::Card(id))),
            At::Doc(Target::Source(n)) => self.msgs.push(Msg::Pick(Pick::Source(n))),
            At::Doc(Target::Beam(n)) => self.msgs.push(Msg::Pick(Pick::Beam(n))),
            At::Doc(Target::Mech(n)) => {
                self.choose_mech(&n);
                self.msgs.push(Msg::FocusKind(Kind::Settings));
            }
            At::Doc(Target::Block(id)) => self.show_block(&id),
        }
    }
}

/// 同梱のカタログから取ったガラスの知らせ
pub(super) fn builtin_text(names: &[String]) -> String {
    trf(
        "Glass {} came from the built-in catalog (dispersion, thermal expansion and density only; no internal transmittance). Add the maker catalogs in File > Catalog folders…",
        &[&names.join(tr(", "))],
    )
}

fn counts_text(errors: usize, notes: usize) -> String {
    trf("{} errors · {} notices", &[&errors, &notes])
}

/// 写す文: 見出しつきのタブ区切り（誤りか注意か・種類・文）
fn copy_text(rows: &[Row]) -> String {
    let mut t = [tr("Level"), tr("Type"), tr("Text")].join("\t");
    for r in rows {
        let text = r.text.replace(['\t', '\n', '\r'], " ");
        t += &format!("\n{}\t{}\t{text}", level(r), tr(r.kind));
    }
    t
}

fn level(r: &Row) -> &'static str {
    if r.error {
        tr("Error")
    } else {
        tr("Notice")
    }
}

/// 1 行（印・種類・文。長い文は折り返す）。押したら true
fn row_ui(ui: &mut Ui, r: &Row, on: bool) -> bool {
    let vis = ui.visuals();
    let (mark, weak) = (
        if r.error {
            theme::error(vis)
        } else {
            theme::warn(vis)
        },
        theme::weak_text(vis),
    );
    let font = egui::TextStyle::Button.resolve(ui.style());
    let mut t = egui::text::LayoutJob::default();
    let fmt = |c| egui::TextFormat::simple(font.clone(), c);
    t.append("●", 0.0, fmt(mark));
    t.append(tr(r.kind), 6.0, fmt(weak));
    t.append(&r.text, 8.0, fmt(egui::Color32::PLACEHOLDER));
    let name = format!("{}: {}: {}", level(r), tr(r.kind), r.text);
    let w = ui.available_width();
    if r.at.is_none() {
        // 指す物の無い行は押せない（文字は選んで写せる）
        ui.add_sized(
            [w, 0.0],
            egui::Label::new(t).wrap().halign(egui::Align::Min),
        );
        return false;
    }
    let left = egui::Layout::top_down_justified(egui::Align::Min);
    ui.with_layout(left, |ui| {
        ui.add(egui::Button::selectable(on, t).wrap())
            .on_hover_text(tr("Click to select it"))
            .accessible_name(name)
            .clicked()
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ケラレの行は、光線を切っている部品だけ
    #[test]
    fn clipping_keeps_the_parts_that_cut() {
        let v = json!({"parts": [
            {"name": "tube", "first_max_pct": 0.0},
            {"name": "ring", "first_max_pct": 12.0},
            {"name": "H exit", "part_of": "H", "first_max_pct": 5.0},
        ]});
        let clip = |name, part, pct| Clip { name, part, pct };
        let want = [clip("ring", "ring", 12.0), clip("H exit", "H", 5.0)];
        assert_eq!(clipping(&v), want);
        assert!(clipping(&json!({"error": "x"})).is_empty());
    }

    /// 写す文は 1 行 1 件（文の中の改行・タブは空白に）
    #[test]
    fn copied_rows_stay_on_one_line() {
        let r = Row {
            error: true,
            kind: "Glass",
            text: "a\nb\tc".into(),
            at: None,
        };
        assert_eq!(copy_text(&[r]), "Level\tType\tText\nError\tGlass\ta b c");
    }
}
