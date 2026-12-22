//! 文書の結果のボード（`gui.board`、[`lensbench_docedit::board`]）と、今の解析のパネルの行き来。カードは
//! 並び（[`crate::areas::Areas::cards`]）と別の窓の解析のパネルが持ち、保存するときに写す（ボード、別の窓の順）。
//! 開くときはカードを解析のパネルにする。比べる相手と控えは文書のパネルの状態（[`DocPanels::board`]）が持つ

use super::*;
use lensbench_docedit::board::{
    fitting_set, is_builtin, Board, BoardSet, Card, CardView, ARMS, INTERFERENCE,
};
use lensbench_project::report_layout::AnalysisItem;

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
    let Value::Object(mut params) = Core::analysis_params(&c, Conds::default(), cutoff)? else {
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
        pin: cfg.pin,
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
    cfg.pin = card.pin;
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

impl Core {
    /// 解析のパネル（区画、別の窓の順）
    fn analysis_panes(&self) -> Vec<&AnaCfg> {
        (self.d.lay.panes())
            .filter_map(|p| match &p.kind {
                Kind::Analysis(a) => Some(a),
                _ => None,
            })
            .collect()
    }

    /// 今の文書のボード（カードは解析のパネルから）と、設定が読めずに既定で書いたカードの誤り
    pub(super) fn board_now(&self) -> (Board, Vec<String>) {
        let mut b = self.d.p.board.clone();
        let mut errs = Vec::new();
        b.cards = self
            .analysis_panes()
            .into_iter()
            .map(|cfg| {
                card_of(cfg, self.cutoff()).unwrap_or_else(|e| {
                    errs.push(format!("{}: {e}", layout::analysis_label(&cfg.cmd)));
                    let mut c = Card::new(cfg.cmd.clone());
                    c.pin = cfg.pin;
                    c
                })
            })
            .collect();
        (b, errs)
    }

    /// 作業の保存（[`Session::board`]）から比べる相手と控えを戻す（パネルは並びが戻す）
    pub(super) fn restore_board(&mut self, v: &Value) {
        self.d.p.board = Board::from_value(v).unwrap_or_default();
        self.d.p.board.cards.clear();
        self.d.p.keeps_unsaved = self.d.ses.keeps_unsaved;
    }

    /// 開いたファイルの `gui.board`: 比べる相手と控えを持ち、カードがあれば今の解析のパネルをそれに置き換える
    /// （無ければ [`Core::fit_board`]）。控えの相対パスはファイルのフォルダ dir から。読めなければ下の行に誤りを出し、ボードは空
    pub(super) fn open_board(&mut self, v: Option<&Value>, dir: Option<&Path>) {
        self.d.p.board = Board::default();
        self.d.p.keeps_unsaved = false;
        self.d.p.beams_seen = None;
        self.drop_kept(self.d.id);
        let Some(v) = v.filter(|v| !v.is_null()) else {
            return self.fit_board();
        };
        let mut b = match Board::from_value(v) {
            Ok(b) => b,
            Err(e) => return self.fail(format!("gui.board: {e}")),
        };
        let cards = std::mem::take(&mut b.cards);
        if let Some(dir) = dir.filter(|d| !d.as_os_str().is_empty()) {
            for k in &mut b.keeps {
                lensbench_project::doc_ops::absolutize(&mut k.project, dir);
            }
        }
        self.d.p.board = b;
        if cards.is_empty() {
            self.fit_board();
        } else {
            self.set_analysis_panes(cards.iter().map(cfg_of).collect());
        }
    }

    /// 光束の名前だけを変えたら、干渉のカードの光束も新しい名前にする（系の種類に合う組が入れた名前も、自分で書いた名前も）
    pub(super) fn follow_beams(&mut self) {
        let rev = self.d.doc.rev;
        if self.d.p.beams_seen.as_ref().is_some_and(|s| s.0 == rev) {
            return;
        }
        let beams = &self.d.doc.truth_ref().beams;
        let now: Vec<String> = beams.iter().map(|b| b.name.clone()).collect();
        let old = self.d.p.beams_seen.replace((rev, now.clone()));
        let Some((_, old)) = old.filter(|o| o.1 != now) else {
            return;
        };
        for p in self.d.lay.panes_mut() {
            let Kind::Analysis(a) = &mut p.kind else {
                continue;
            };
            for k in ARMS.iter().filter(|_| a.cmd == INTERFERENCE) {
                let Some(n) = a.args.get_mut(*k).filter(|n| old.contains(n)) else {
                    continue;
                };
                if let Some(new) = lensbench_docedit::beam_doc::follow_name(&old, &now, n) {
                    *n = new;
                }
            }
        }
    }

    /// 最初から持つ組のままのボードを、今の文書の系の種類に合う組にする（自分で並べたボードはそのまま）
    fn fit_board(&mut self) {
        let now = self.board_now().0.cards;
        let set = fitting_set(self.d.doc.truth_ref());
        if now != set.cards && is_builtin(&now) {
            self.set_analysis_panes(set.cards.iter().map(cfg_of).collect());
        }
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
        self.d.rerun = Some(false);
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
        let away = wins.iter().flat_map(|w| &w.tabs).map(|t| &t.pane);
        for p in cards.iter().chain(away) {
            if is_ana(p) {
                self.d.results.remove(&p.id);
            }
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
                if !is_ana(&t.pane) {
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
        self.d.rerun = Some(false);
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
        cfg.pin = Some(Conds { field: 2, wave: 1 });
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
