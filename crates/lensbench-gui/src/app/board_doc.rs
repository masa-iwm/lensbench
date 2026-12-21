//! 文書の結果のボード（`gui.board`、[`lensbench_docedit::board`]）と、今の解析のパネルの行き来。ボードの画面ができるまでは、
//! カードは解析のパネルが持ち、保存するときにパネルの並び（ドック、別の窓の順）から写す。開くときはカードを解析の
//! パネルにする。比べる相手と控えは文書のパネルの状態（[`DocPanels::board`]）が持つ

use super::*;
use lensbench_docedit::board::{Board, Card, CardView};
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
    c.compare = None;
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
        size: Default::default(),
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
    /// 解析のパネル（ドック、別の窓の順）
    fn analysis_panes(&self) -> Vec<&AnaCfg> {
        self.d
            .lay
            .dock
            .iter_all_tabs()
            .map(|(_, p)| p)
            .chain(self.d.lay.windows.iter().map(|w| &w.pane))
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
    }

    /// 開いたファイルの `gui.board`: 比べる相手と控えを持ち、カードがあれば今の解析のパネルをそれに置き換える
    /// （無ければパネルはそのまま）。控えの相対パスはファイルのフォルダ dir から。読めなければ下の行に誤りを出し、ボードは空
    pub(super) fn open_board(&mut self, v: Option<&Value>, dir: Option<&Path>) {
        self.d.p.board = Board::default();
        let Some(v) = v.filter(|v| !v.is_null()) else {
            return;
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
        if !cards.is_empty() {
            self.set_analysis_panes(cards.iter().map(cfg_of).collect());
        }
    }

    /// 解析のパネルを cfgs に置き換える: 今の解析のパネルを順に使い（場所はそのまま）、余ったパネルは閉じ、足りない分は
    /// 最後に使ったパネルの所（無ければいちばん広い所）に足す
    fn set_analysis_panes(&mut self, cfgs: Vec<AnaCfg>) {
        let mut it = cfgs.into_iter();
        let mut drop: BTreeSet<u64> = BTreeSet::new();
        let mut last = None;
        let mut used = Vec::new();
        let panes = self
            .d
            .lay
            .dock
            .iter_all_tabs_mut()
            .map(|(_, p)| p)
            .chain(self.d.lay.windows.iter_mut().map(|w| &mut w.pane));
        for p in panes {
            if !matches!(p.kind, Kind::Analysis(_)) {
                continue;
            }
            match it.next() {
                Some(c) => {
                    p.kind = Kind::Analysis(c);
                    used.push(p.id);
                    last = Some(p.id);
                }
                None => {
                    drop.insert(p.id);
                }
            }
        }
        self.d.lay.dock.retain_tabs(|p| !drop.contains(&p.id));
        self.d.lay.windows.retain(|w| !drop.contains(&w.pane.id));
        for id in used.iter().chain(&drop) {
            self.d.results.remove(id);
        }
        let mut at = last.and_then(|id| {
            self.d.lay.dock.find_tab(&Pane {
                id,
                kind: Kind::System,
            })
        });
        for c in it {
            match at {
                Some(path) => {
                    let id = self.new_id();
                    self.d
                        .lay
                        .dock
                        .set_focused_node_and_surface(path.node_path());
                    self.d.lay.dock.push_to_focused_leaf(Pane {
                        id,
                        kind: Kind::Analysis(c),
                    });
                }
                None => {
                    let id = self.push_pane(Kind::Analysis(c));
                    at = self.d.lay.dock.find_tab(&Pane {
                        id,
                        kind: Kind::System,
                    });
                }
            }
        }
        self.d.rerun = Some(false);
    }

    /// パネルをいちばん広い葉にタブで足す（フォーカスのある小さな所に入って図が潰れない）
    pub(super) fn push_pane(&mut self, kind: Kind) -> u64 {
        let id = self.new_id();
        let big = self
            .d
            .lay
            .dock
            .main_surface()
            .iter()
            .enumerate()
            .filter(|(_, n)| n.is_leaf())
            .filter_map(|(i, n)| n.rect().map(|r| (i, r.area())))
            .filter(|(_, a)| a.is_finite() && *a > 0.0)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| NodeIndex(i));
        if let Some(n) = big {
            self.d
                .lay
                .dock
                .set_focused_node_and_surface(egui_dock::NodePath {
                    surface: SurfaceIndex::main(),
                    node: n,
                });
        }
        self.d.lay.dock.push_to_focused_leaf(Pane { id, kind });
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
