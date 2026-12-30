//! 開いている解析を、芯（[`doc_core::DocCore`]）が選んだとおりに回す所と、計測の表示。
//! 設定の「計測を表示」で、1 フレームの時間（画面を組む時間）と、値を変えてから各解析の結果までの時間を出す

use super::*;
pub(super) use lensbench_gui_model::pace::{coarse_args, request_args, Grid, SETTLE};
use web_time::Instant;

impl Core {
    /// 芯に渡す、解析のカード id
    fn card<'a>(&self, id: u64, cfg: &'a AnaCfg) -> Card<'a> {
        Card {
            id,
            cmd: &cfg.cmd,
            live: cfg.live,
            auto_update: self.s.auto_update,
        }
    }

    /// 解析の本来の格子の引数を作る口（引数を作るのは、粗い格子の下書きを作れるかを見るときだけ）
    fn grid_args<'a>(&self, cfg: &'a AnaCfg) -> impl Fn() -> Option<Map<String, Value>> + use<'a> {
        let (conds, cutoff) = (self.ana_conds(cfg), self.cutoff());
        move || match Self::analysis_params(cfg, &conds, cutoff).ok()? {
            Value::Object(m) => Some(m),
            _ => None,
        }
    }

    /// カードの結果が今の系の物でなく、「更新」か「計算」まで計算し直さない（[`doc_core::DocCore::outdated`]）
    pub(super) fn outdated(&self, id: u64, cfg: &AnaCfg) -> bool {
        self.d.outdated(self.card(id, cfg))
    }

    /// カードの結果が値を変える前の物で、時間のかかる計算を待っている（[`doc_core::DocCore::awaits`]）
    pub(super) fn awaits(&self, id: u64, cfg: &AnaCfg) -> bool {
        let waiting = self.setting() || self.busy_core();
        let args = || self.grid_args(cfg)();
        (self.d).awaits(self.card(id, cfg), self.sliding(), waiting, args)
    }

    /// 頼まれた計算（「計算（F5）」・カードの「計算」）。変えた値をまだ組み終えていなければ、組んだ後にも計算する
    pub(super) fn run_asked(&mut self, id: u64, cfg: &AnaCfg) {
        if self.setting() || self.rebuilding() {
            self.d.run_when_built(id);
        }
        self.run(id, cfg);
    }

    /// 系を組み終えた: カードを計算し直す
    pub(super) fn rerun_built(&mut self) {
        self.d.popup_doc.renew = self.d.rerun_built();
    }
}

#[cfg(test)]
impl Core {
    /// 操作中は粗い格子の下書きを先に出す解析か
    pub(super) fn heavy_fft(&self, id: u64, cfg: &AnaCfg) -> bool {
        self.d.drafts(self.card(id, cfg), self.grid_args(cfg))
    }
}

impl App {
    /// 組み終えるのを待っていた頼まれた計算（[`Core::run_asked`]）を、結果が前の系の物なら回す
    pub(super) fn run_waiting(&mut self) {
        if !self.c.d.waits_for_build() || self.c.setting() || self.c.rebuilding() {
            return;
        }
        let go = self.c.d.take_built();
        for (id, cfg) in self.analyses() {
            if go.contains(&id) {
                self.c.run(id, &cfg);
            }
        }
    }

    /// 値を動かしている間: 開いている解析（how の物だけ）のうち、いま回すものを回す（[`doc_core::DocCore::light_round`]）
    pub(super) fn run_light(&mut self, how: Rerun) {
        let open = self.analyses();
        let c = &mut self.c;
        let now = (c.sliding(), c.busy_core());
        let cards = (open.iter())
            .map(|(id, cfg)| (c.card(*id, cfg), c.grid_args(cfg)))
            .collect();
        for (id, g) in c.d.light_round(how, cards, now, Instant::now()) {
            if let Some((_, cfg)) = open.iter().find(|x| x.0 == id) {
                c.run_with(id, cfg, g == Grid::Coarse);
            }
        }
    }

    /// 止まってから: 開いている解析のうち、この系でまだ回していないものを回す
    pub(super) fn run_rest(&mut self, how: Rerun) {
        let open = self.analyses();
        let c = &mut self.c;
        let cards: Vec<_> = open.iter().map(|(id, cfg)| c.card(*id, cfg)).collect();
        let go = c.d.rest_round(how, cards);
        for (id, cfg) in open.iter().filter(|x| go.contains(&x.0)) {
            c.run(*id, cfg);
        }
    }
}

/// 1 フレームの時間（画面を組む時間 [ms]、なめらかにした値）を覚える
pub(super) fn frame_done(ctx: &egui::Context, t0: web_time::Instant) {
    let ms = t0.elapsed().as_secs_f64() as f32 * 1e3;
    let id = egui::Id::unique("lensbench-frame-ms");
    ctx.data_mut(|d| {
        let v = d.get_temp::<f32>(id).map_or(ms, |p| 0.9 * p + 0.1 * ms);
        d.insert_temp(id, v);
    });
}

/// 覚えた 1 フレームの時間 [ms]
pub(super) fn frame_ms(ctx: &egui::Context) -> Option<f32> {
    ctx.data(|d| d.get_temp(egui::Id::unique("lensbench-frame-ms")))
}
