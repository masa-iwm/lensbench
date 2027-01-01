//! 文書の結果のボード（`gui.board`、[`lensbench_docedit::board`]）と、今の解析のパネルの行き来。カードは
//! 並び（[`crate::areas::Areas::cards`]）と別の窓の解析のパネルが持ち、保存するときに写す（ボード、別の窓の順）。
//! 開くときはカードを解析のパネルにする。比べる相手と控えは文書のパネルの状態（[`DocPanels::board`]）が持つ

use super::*;
use lensbench_docedit::board::{Board, BoardSet, Card, CardView, ARMS, INTERFERENCE};
use lensbench_gui_model::overlay::Overlay;
use lensbench_gui_model::run_set::kept_cards::KeptCards;
use lensbench_project::report_layout::AnalysisItem;

/// 控えの相対パスを、ファイルのフォルダ `dir` からの絶対パスにする
fn absolute(b: &mut Board, dir: Option<&Path>) {
    if let Some(dir) = dir.filter(|d| !d.as_os_str().is_empty()) {
        for k in &mut b.keeps {
            lensbench_project::doc_ops::absolutize(&mut k.project, dir);
        }
    }
}

/// プロジェクトのファイルに保存してあるボードと、パネルの設定（読めない・無いなら空。控えの場所は絶対パス）
pub(super) fn filed(file: Option<&Path>) -> (Board, Value) {
    let read = |f: &Path| -> Option<Value> {
        serde_json::from_str(&std::fs::read_to_string(f).ok()?).ok()
    };
    let mut v = file.and_then(read).unwrap_or_default();
    let board = |v: &Value| Board::from_value(v.pointer("/gui/board")?).ok();
    let mut b = board(&v).unwrap_or_default();
    absolute(&mut b, file.and_then(Path::parent));
    (b, v["design"].take())
}

fn card_view(v: View) -> CardView {
    match v {
        View::Figure => CardView::Figure,
        View::Table => CardView::Table,
        View::Json => CardView::Json,
    }
}

fn pane_view(v: CardView) -> View {
    match v {
        CardView::Figure => View::Figure,
        CardView::Table => View::Table,
        CardView::Json => View::Json,
    }
}

/// 解析のパネルの設定をカードに。設定は serve の `analyze` の引数の形（図のために足す引数と視野・波長は入れない）。
/// 欄の値か追加の引数が読めなければ誤り
pub(super) fn card_of(cfg: &AnaCfg, cutoff: Option<f64>) -> Result<Card, String> {
    let mut c = cfg.clone();
    c.view = View::Table;
    let Value::Object(mut params) = Core::analysis_params(&c, &Conds::default(), cutoff)? else {
        return Ok(Card::new(cfg.cmd.clone()));
    };
    params.remove("cmd");
    // 図でなくても足す既定（MTF の周波数など）は、自分で書いていなければ入れない（開いたシステムで決め直す）
    let mut auto = Map::new();
    figures::figure_params(&cfg.cmd, &mut auto, cutoff, false);
    let extra: Map<String, Value> = serde_json::from_str(cfg.extra.trim()).unwrap_or_default();
    for k in auto.keys() {
        if !cfg.args.contains_key(k) && !extra.contains_key(k) {
            params.remove(k);
        }
    }
    let mut look = Map::new();
    if *cfg.fig != figures::FigState::default() {
        look.insert(
            "fig".into(),
            serde_json::to_value(&*cfg.fig).unwrap_or(Value::Null),
        );
    }
    if cfg.args_open {
        look.insert("args_open".into(), Value::Bool(true));
    }
    Ok(Card {
        analysis: AnalysisItem {
            name: cfg.cmd.clone(),
            params,
            title: String::new(),
        },
        pin: cfg.pin.clone(),
        size: cfg.size,
        view: card_view(cfg.view),
        live: cfg.live,
        look: if look.is_empty() {
            Value::Null
        } else {
            Value::Object(look)
        },
    })
}

/// カードを解析のパネルの設定に（読めない見せ方は既定）
pub(super) fn cfg_of(card: &Card) -> AnaCfg {
    let mut cfg = AnaCfg::new(&card.analysis.name);
    layout::set_params(&mut cfg, &card.analysis.params);
    cfg.pin = card.pin.clone();
    cfg.size = card.size;
    cfg.view = pane_view(card.view);
    cfg.live = card.live;
    if let Some(f) = card
        .look
        .get("fig")
        .and_then(|f| serde_json::from_value(f.clone()).ok())
    {
        cfg.fig = Box::new(f);
    }
    cfg.args_open = card.look["args_open"] == json!(true);
    cfg
}

/// カードが従う文書の物（[`Core::follow_cards`]）
#[derive(Clone)]
pub(super) struct CardsSeen {
    /// 見たときの文書の版
    rev: u64,
    beams: Vec<String>,
    /// 測定の場の最初のカード
    measure: Vec<Card>,
}

/// 解析のパネルをカードに。設定が読めなければ既定のカードにして、誤りを errs に
fn cards_in<'a>(
    panes: impl IntoIterator<Item = &'a Pane>,
    cutoff: Option<f64>,
    errs: &mut Vec<String>,
) -> Vec<Card> {
    let mut out = Vec::new();
    for p in panes {
        let Kind::Analysis(cfg) = &p.kind else {
            continue;
        };
        out.push(card_of(cfg, cutoff).unwrap_or_else(|e| {
            errs.push(format!("{}: {e}", layout::analysis_label(&cfg.cmd)));
            let mut c = Card::new(cfg.cmd.clone());
            c.pin = cfg.pin.clone();
            c
        }));
    }
    out
}

impl Doc {
    /// 保存していない変更に数える、解析のカードと比べる相手（新しい文書のままなら、計算する系が無いので数えない）
    pub(super) fn kept_cards(&self) -> KeptCards {
        if self.doc.is_new() {
            return KeptCards::default();
        }
        let areas = &self.lay.areas;
        // 周波数の既定はカードに入れないので、遮断周波数によらない
        let here = areas.tabs().chain(self.lay.away_from(areas.space));
        let mut all = vec![(areas.space, cards_in(here, None, &mut Vec::new()))];
        for (s, v) in &areas.parked {
            let panes = v.iter().chain(self.lay.away_from(*s));
            all.push((*s, cards_in(panes, None, &mut Vec::new())));
        }
        let spaces = all.iter().map(|(s, v)| (*s, v.iter().collect())).collect();
        let compare = &self.p.board.compare;
        let args = &crate::argform::analysis_specs;
        KeptCards::new(self.doc.truth_ref(), spaces, compare, args)
    }
}

impl Core {
    /// 今の文書の今の場のボード（カードは解析のパネルから）と、設定が読めずに既定で書いたカードの誤り
    pub(super) fn board_now(&self) -> (Board, Vec<String>) {
        let mut b = self.d.p.board.clone();
        b.overlay = self.d.overlay.filed();
        let mut errs = Vec::new();
        let lay = &self.d.lay;
        let here = lay.areas.tabs().chain(lay.away_from(lay.areas.space));
        b.cards = cards_in(here, self.cutoff(), &mut errs);
        (b, errs)
    }

    /// 文書に保存するボード: [`Core::board_now`] に、ほかの場のカード（最初のままの場は書かない）も入れたもの
    pub(super) fn board_file(&self) -> (Board, Vec<String>) {
        let (mut b, mut errs) = self.board_now();
        let areas = &self.d.lay.areas;
        let p = self.d.doc.truth_ref();
        if areas.space != Space::Build {
            let now = std::mem::take(&mut b.cards);
            b.spaces.insert(areas.space, now);
        }
        for (s, v) in &areas.parked {
            let away = self.d.lay.away_from(*s);
            let cards = cards_in(v.iter().chain(away), self.cutoff(), &mut errs);
            match s {
                Space::Build => b.cards = cards,
                _ => drop(b.spaces.insert(*s, cards)),
            }
        }
        b.spaces.retain(|s, v| *v != s.first_cards(p));
        b.params.clone_from(&self.d.ses.params);
        (b, errs)
    }

    /// 作業の保存（[`Session::board`]）から比べる相手と控えを戻す（パネルは並びが戻す。変えたカードを捨てて閉じた文書は、
    /// ファイルのカードにする）
    pub(super) fn restore_board(&mut self, v: &Value) {
        if std::mem::take(&mut self.d.ses.filed_cards) {
            return self.open_board(Some(v), None);
        }
        self.d.p.board = Board::from_value(v).unwrap_or_default();
        self.d.p.board.cards.clear();
        self.d.overlay = Overlay::of_file(&self.d.p.board.overlay);
        self.d.p.keeps_unsaved = self.d.ses.keeps_unsaved;
    }

    /// 作業の保存から、最後に保存した・開いたときの設定を戻す（設定とボードを戻した後に。無ければ、変えていない）
    pub(super) fn restore_saved_sets(&mut self) {
        self.d.accept_sets();
        if let Some(s) = self.d.ses.saved_sets.take() {
            self.d.loc.saved_sets = s;
        }
    }

    /// 開いたファイルの `gui.board`: 比べる相手と控え・見るパラメータ・重ねる状態を持ち、カードがあれば今の解析のパネルをそれに置き換える
    /// （無ければ [`Core::fit_board`]）。控えの相対パスはファイルのフォルダ dir から。読めなければ下の行に誤りを出し、ボードは空
    pub(super) fn open_board(&mut self, v: Option<&Value>, dir: Option<&Path>) {
        self.d.p.board = Board::default();
        self.d.p.keeps_unsaved = false;
        self.d.p.cards_seen = None;
        self.d.ses.params.clear();
        self.d.overlay = Overlay::default();
        self.drop_kept(self.d.id);
        let Some(v) = v.filter(|v| !v.is_null()) else {
            return self.fit_board();
        };
        let mut b = match Board::from_value(v) {
            Ok(b) => b,
            Err(e) => return self.fail(format!("gui.board: {e}")),
        };
        let build = std::mem::take(&mut b.cards);
        let mut spaces = std::mem::take(&mut b.spaces);
        if !build.is_empty() {
            spaces.insert(Space::Build, build);
        }
        absolute(&mut b, dir);
        // ファイルのカードと見るパラメータの名前は、開いた文書の物（前の文書から名前を追わない）
        let truth = self.d.doc.mark_ref().project;
        self.follow_card_names(&[], false, &truth);
        self.d.ses.params = std::mem::take(&mut b.params);
        self.d.overlay = Overlay::of_file(&b.overlay);
        self.d.p.board = b;
        if spaces.is_empty() {
            return self.fit_board();
        }
        // ファイルのボードに替える。カードの無い場は最初のカード（しまってある場は次に開いたときに作る）
        let now = self.d.lay.areas.space;
        let cards =
            (spaces.remove(&now)).unwrap_or_else(|| now.first_cards(self.d.doc.truth_ref()));
        for p in std::mem::take(&mut self.d.lay.areas.parked)
            .values()
            .flatten()
        {
            self.d.core.results.remove(&p.id);
        }
        self.drop_away_cards();
        for (s, v) in spaces {
            let v = v.iter().map(|c| self.new_card(c)).collect();
            self.d.lay.areas.parked.insert(s, v);
        }
        self.set_analysis_panes(cards.iter().map(cfg_of).collect());
    }

    /// 文書の変更にカードを合わせる: 測定の場の最初のカードと、光束の名前
    pub(super) fn follow_cards(&mut self) {
        let rev = self.d.doc.rev;
        if self.d.p.cards_seen.as_ref().is_some_and(|s| s.rev == rev) {
            return;
        }
        let p = self.d.doc.truth_ref();
        let now = CardsSeen {
            rev,
            beams: p.beams.iter().map(|b| b.name.clone()).collect(),
            measure: Space::Measure.first_cards(p),
        };
        let Some(old) = self.d.p.cards_seen.replace(now.clone()) else {
            return;
        };
        if old.measure != now.measure {
            self.fit_measure(&old.measure, &now.measure);
        }
        if old.beams != now.beams {
            self.follow_beams(&old.beams, &now.beams);
        }
    }

    /// 測定の場が最初のカード old のままなら、文書を変えた後の最初のカード new にする（光源を足すと光量の通し計算が出る）
    fn fit_measure(&mut self, old: &[Card], new: &[Card]) {
        if self.d.lay.areas.space == Space::Measure {
            if self.board_now().0.cards == old {
                self.set_analysis_panes(new.iter().map(cfg_of).collect());
            }
            return;
        }
        let Some(v) = self.d.lay.areas.parked.get(&Space::Measure) else {
            return;
        };
        if cards_in(v, self.cutoff(), &mut Vec::new()) != old {
            return;
        }
        let new: Vec<Pane> = new.iter().map(|c| self.new_card(c)).collect();
        let v = self.d.lay.areas.parked.entry(Space::Measure).or_default();
        for p in v.extract_if(.., |p| matches!(p.kind, Kind::Analysis(_))) {
            self.d.core.results.remove(&p.id);
        }
        v.splice(0..0, new);
    }

    /// 光束の名前だけを変えたら、干渉のカードの光束も新しい名前にする（系の種類に合う組が入れた名前も、自分で書いた名前も）
    fn follow_beams(&mut self, old: &[String], now: &[String]) {
        let lay = &mut self.d.lay;
        let parked = std::mem::take(&mut lay.areas.parked);
        let mut parked = parked;
        for p in lay.panes_mut().chain(parked.values_mut().flatten()) {
            let Kind::Analysis(a) = &mut p.kind else {
                continue;
            };
            for k in ARMS.iter().filter(|_| a.cmd == INTERFERENCE) {
                let Some(n) = a.args.get_mut(*k).filter(|n| old.contains(n)) else {
                    continue;
                };
                if let Some(new) = lensbench_docedit::beam_doc::follow_name(old, now, n) {
                    *n = new;
                }
            }
        }
        lay.areas.parked = parked;
    }

    /// 最初のままのボードを、今の文書の系の種類に合うカードにする（自分で並べたボードはそのまま）
    fn fit_board(&mut self) {
        // しまってある場も同じ: 最初のままなら忘れ、次に開いたときに今の文書から作る
        let cut = self.cutoff();
        let results = &mut self.d.core.results;
        self.d.lay.areas.parked.retain(|s, v| {
            let own = !s.is_first(&cards_in(&*v, cut, &mut Vec::new()));
            if !own {
                for p in v {
                    results.remove(&p.id);
                }
            }
            own
        });
        let now = self.board_now().0.cards;
        let s = self.d.lay.areas.space;
        let first = s.first_cards(self.d.doc.truth_ref());
        if now != first && s.is_first(&now) {
            self.set_analysis_panes(first.iter().map(cfg_of).collect());
        }
    }

    fn new_card(&mut self, c: &Card) -> Pane {
        Pane {
            id: self.new_id(),
            kind: Kind::Analysis(cfg_of(c)),
        }
    }

    /// ワークスペースを替える（どの文書でも同じ場になる）。区画の大きさとたたみも場ごと
    pub(super) fn set_space(&mut self, to: Space) {
        if self.s.space != to {
            self.s.frame.switch(self.s.space.key(), to.key());
            self.s.space = to;
        }
        self.follow_space();
    }

    /// 今の文書のボードを、アプリのワークスペースのカードにする（文書を替えた・足したときも）。しまっている間にシステムか条件が
    /// 変わったカードは計算し直す
    pub(super) fn follow_space(&mut self) {
        let to = self.s.space;
        let from = self.d.lay.areas.space;
        if from == to {
            return;
        }
        let at = |c: &Core| (c.d.sys_gen, c.d.ses.conds.clone());
        let settled = !self.d.rerun_waits()
            && (self.d.lay.areas.cards.iter())
                .all(|p| self.d.results.get(&p.id).is_none_or(|r| !r.waits()));
        let now = at(self);
        if settled {
            self.d.p.parked_at.insert(from, now.clone());
        }
        if !self.d.lay.areas.switch(to) {
            let first = to.first_cards(self.d.doc.truth_ref());
            self.d.lay.areas.cards = first.iter().map(|c| self.new_card(c)).collect();
        }
        self.pull_run_cards(|k| Space::of_run(k) == to);
        let seen = self.d.p.parked_at.remove(&to);
        let fresh = seen.as_ref() == Some(&now);
        // 系が変わっていて「自動で更新」が切なら、「更新」まで古い印を付けておく
        let follow = self.s.auto_update || seen.is_some_and(|x| x.0 == now.0);
        self.d.p.board_ui.big = None;
        self.d.p.board_ui.goto = None;
        self.d.p.sel.put_aside();
        let areas = &self.d.lay.areas;
        for (panes, parked) in
            (areas.parked.values().map(|v| (v, true))).chain([(&areas.cards, false)])
        {
            for p in panes {
                if let Some(r) = self.d.core.results.get_mut(&p.id) {
                    r.parked = parked;
                }
            }
        }
        if let Some(k) = lensbench_gui_model::menu::run_kinds().find(|k| Space::of_run(*k) == to) {
            if Space::of_run(self.d.p.run_kind) != to {
                self.d.p.run_kind = k;
            }
        }
        let cards: Vec<(u64, AnaCfg)> = (self.d.lay.areas.cards.iter())
            .filter_map(|p| match &p.kind {
                Kind::Analysis(a) => Some((p.id, a.clone())),
                _ => None,
            })
            .collect();
        if !self.s.auto_update {
            for (id, _) in &cards {
                if !self.d.results.contains_key(id) {
                    self.d.hold_card(*id);
                }
            }
        }
        // 作り直しを待っているなら、その後に計算する
        if self.d.rerun_waits() {
            return;
        }
        for (id, cfg) in cards {
            let none = !self.d.results.contains_key(&id);
            if none || (cfg.live && !fresh && follow) {
                self.run(id, &cfg);
            }
        }
    }

    /// ほかの場にしまってある実行のカードのうち、f の種類を今の場へ持ってくる
    pub(super) fn pull_run_cards(&mut self, f: impl Fn(RunKind) -> bool) {
        let a = &mut self.d.lay.areas;
        for v in a.parked.values_mut() {
            let hit = |p: &mut Pane| matches!(p.kind, Kind::Run(k) if f(k));
            a.cards.extend(v.extract_if(.., hit));
        }
    }

    /// ほかの場から別の窓に出してあるカードを閉じる（ほかの場のカードごと、開いたファイルのボードに替えるとき）
    fn drop_away_cards(&mut self) {
        let now = self.d.lay.areas.space;
        for w in &mut self.d.lay.wins {
            for t in w.tabs.extract_if(.., |t| t.space(now) != now) {
                self.d.core.results.remove(&t.pane.id);
            }
            w.shown = w.shown.min(w.tabs.len().saturating_sub(1));
        }
        self.d.lay.wins.retain(|w| !w.tabs.is_empty());
    }

    /// カードの組に置き換える。add なら今のカードの後ろに足す
    pub(super) fn apply_set(&mut self, set: &BoardSet, add: bool) {
        if !add {
            return self.set_analysis_panes(set.cards.iter().map(cfg_of).collect());
        }
        for c in &set.cards {
            let id = self.push_pane(Kind::Analysis(cfg_of(c)));
            self.d.p.board_ui.show(id);
        }
        self.d.ask_rerun(Rerun::All);
    }

    /// 解析のパネルを cfgs に置き換える: ボードのカード、別の窓の解析の順に当て、余った窓は閉じ、足りない分はカードを足す
    fn set_analysis_panes(&mut self, cfgs: Vec<AnaCfg>) {
        // パネルの番号を使い回すので、前のボードで広げていたカードを戻す
        self.d.p.board_ui.big = None;
        self.d.p.board_ui.goto = None;
        let is_ana = |p: &Pane| matches!(p.kind, Kind::Analysis(_));
        let (mut cards, runs): (Vec<Pane>, Vec<Pane>) = std::mem::take(&mut self.d.lay.areas.cards)
            .into_iter()
            .partition(is_ana);
        let mut wins = std::mem::take(&mut self.d.lay.wins);
        // ほかの場から出したカードは、このボードのものでない
        let now = self.d.lay.areas.space;
        let mine = |t: &layout::WinTab| is_ana(&t.pane) && t.space(now) == now;
        let away = wins.iter().flat_map(|w| &w.tabs).filter(|t| mine(t));
        for p in cards.iter().chain(away.map(|t| &t.pane)) {
            self.d.core.results.remove(&p.id);
        }
        cards.truncate(cfgs.len());
        let mut it = cfgs.into_iter();
        for p in &mut cards {
            if let Some(c) = it.next() {
                p.kind = Kind::Analysis(c);
            }
        }
        for w in &mut wins {
            w.tabs.retain_mut(|t| {
                if !mine(t) {
                    return true;
                }
                match it.next() {
                    Some(c) => {
                        t.pane.kind = Kind::Analysis(c);
                        true
                    }
                    None => false,
                }
            });
            w.shown = w.shown.min(w.tabs.len().saturating_sub(1));
        }
        wins.retain(|w| !w.tabs.is_empty());
        for c in it {
            let id = self.new_id();
            cards.push(Pane {
                id,
                kind: Kind::Analysis(c),
            });
        }
        // 実行のカードは組に入らない（結果は履歴のもの）ので、後ろに残す
        cards.extend(runs);
        self.d.lay.areas.cards = cards;
        self.d.lay.wins = wins;
        self.d.ask_rerun(Rerun::All);
    }

    /// パネルを種類の区画のいちばん広い葉にタブで足す（フォーカスのある小さな所に入って図が潰れない）
    pub(super) fn push_pane(&mut self, kind: Kind) -> u64 {
        let id = self.new_id();
        self.d.lay.areas.push(Pane { id, kind });
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 図でなくても足す既定の周波数はカードに入れず、自分で書いた周波数と設定は残る。カードから戻すと同じ設定
    #[test]
    fn cards_keep_only_the_settings_the_user_wrote() {
        let mut cfg = AnaCfg::new("mtf-field");
        let c = card_of(&cfg, Some(200.0)).unwrap();
        assert!(!c.analysis.params.contains_key("freqs"), "{c:?}");
        cfg.args.insert("freqs".into(), "10, 30".into());
        cfg.pin = Some(Conds {
            field: 2,
            wave: 1,
            image: None,
        });
        cfg.live = false;
        let c = card_of(&cfg, Some(200.0)).unwrap();
        assert_eq!(c.analysis.params.get("freqs"), Some(&json!([10, 30])));
        assert!(!c.analysis.params.contains_key("field"));
        let back = cfg_of(&c);
        assert_eq!(back.args.get("freqs").map(String::as_str), Some("10, 30"));
        assert_eq!(back.pin, cfg.pin);
        assert!(!back.live);
    }
}
