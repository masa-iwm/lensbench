//! 操作中の解析の回し方のうち画面の側（開いている解析を [`lensbench_gui_run::pace`] の決まりで回す）と、計測の表示。
//! 設定の「計測を表示」で、1 フレームの時間（画面を組む時間）と、値を変えてから各解析の結果までの時間を出す

use super::*;
#[cfg(test)]
pub(super) use lensbench_gui_run::pace::LIGHT_MS;
pub(super) use lensbench_gui_run::pace::{
    coarse_args, has_coarse, request_args, Coarse, DocTiming, Grid, SETTLE,
};

impl Core {
    /// 前回の本来の格子の結果（下書きを出している間は、その前の本来の結果）
    pub(super) fn full_result(&self, id: u64) -> Option<&Value> {
        let r = self.d.results.get(&id)?;
        match r.coarse.shown {
            Some(_) => r.prev.as_ref(),
            None => r.value.as_ref(),
        }
    }

    /// 同じ解析の前回の結果の計算時間 [ms]（結果が無ければ None）
    fn last_ms(&self, id: u64, cfg: &AnaCfg) -> Option<f64> {
        let r = self.d.results.get(&id)?;
        (r.cmd == cfg.cmd && r.value.is_some()).then_some(r.ms)
    }

    /// 粗い格子の下書きを作れるか。利用者の格子がもう粗ければ作らない（普通の重い解析として止まってから回す）
    fn coarsens(&self, id: u64, cfg: &AnaCfg) -> bool {
        has_coarse(&cfg.cmd)
            && Self::analysis_params(cfg, self.ana_conds(cfg), self.cutoff())
                .ok()
                .and_then(|p| coarse_args(&cfg.cmd, p.as_object()?, self.full_result(id)))
                .is_some()
    }
}

#[cfg(test)]
impl Core {
    /// 操作中は粗い格子の下書きを先に出す解析か
    pub(super) fn heavy_fft(&self, id: u64, cfg: &AnaCfg) -> bool {
        self.last_ms(id, cfg).is_some_and(|ms| ms > LIGHT_MS) && self.coarsens(id, cfg)
    }
}

impl App {
    /// 組合せを動かしている間: 開いている解析（live なら自動の解析だけ）のうち軽いものを、系の世代ごとに 1 回回す。
    /// 重い FFT 系の解析は粗い格子で回す（[`coarse_args`]）
    pub(super) fn run_light(&mut self, live_only: bool) {
        let gen = self.c.d.sys_gen;
        for (id, cfg) in self.analyses() {
            if live_only && !cfg.live {
                continue;
            }
            let busy = self.c.d.results.get(&id).is_some_and(|r| r.inflight > 0);
            if busy {
                continue;
            }
            let ms = self.c.last_ms(id, &cfg);
            let mut tm = std::mem::take(&mut self.c.d.tm);
            let grid = tm.while_moving(gen, id, ms, || self.c.coarsens(id, &cfg));
            self.c.d.tm = tm;
            if let Some(g) = grid {
                self.c.run_with(id, &cfg, g == Grid::Coarse);
            }
        }
    }

    /// 止まってから: 開いている解析のうち、この系でまだ回していないものを回す
    pub(super) fn run_rest(&mut self, live_only: bool) {
        let gen = self.c.d.sys_gen;
        for (id, cfg) in self.analyses() {
            if (!live_only || cfg.live) && !self.c.d.tm.ran(gen, id) {
                self.c.run(id, &cfg);
            }
        }
        self.c.d.tm.rested(gen);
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

/// 解析の計測の 1 行（計算の時間と、値を変えてから結果までの時間）
pub(super) fn result_line(r: &AnaRes) -> String {
    if let Some(ms) = r.coarse.shown {
        return trf("Coarse grid in {} ms", &[&fmt_num(ms.round())]);
    }
    match r.latency {
        Some(l) => trf(
            "Computed in {} ms, {} ms after the change",
            &[&fmt_num(r.ms.round()), &fmt_num(l.round())],
        ),
        None => trf("Computed in {} ms", &[&fmt_num(r.ms.round())]),
    }
}
