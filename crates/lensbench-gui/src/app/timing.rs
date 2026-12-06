//! 操作中の解析の回し方と計測の表示。組合せを動かしている間、前回の計算が軽かった解析（[`LIGHT_MS`] 以下）は
//! 待たずに回し、重い解析は止まってから（[`SETTLE`]）回す。新しい系の要求は回っている古い解析を中断する
//! （[`crate::worker::Worker::drop_queued`]）。設定の「計測を表示」で、1 フレームの時間（画面を組む時間）と、
//! 値を変えてから各解析の結果までの時間を出す

use super::*;

/// 組合せを動かしている間、重い解析を待たせる時間（最後の操作から）
pub(super) const SETTLE: std::time::Duration = std::time::Duration::from_millis(350);

/// 操作中も待たずに回す解析の、前回の計算時間の上限 [ms]
pub(super) const LIGHT_MS: f64 = 30.0;

/// 文書の計測と、操作中に先に回した軽い解析
#[derive(Default)]
pub(super) struct DocTiming {
    /// 最後に系を変える要求（読込・値の変更・編集・元に戻す）を出した時刻
    pub(super) edited_at: Option<web_time::Instant>,
    /// 操作中に先に回した軽い解析（系の世代と、パネルの番号）
    light: (u64, Vec<u64>),
}

impl DocTiming {
    /// 系の世代 gen で、パネル id をもう回したか（世代が変われば忘れる）
    fn ran(&mut self, gen: u64, id: u64) -> bool {
        if self.light.0 != gen {
            self.light = (gen, Vec::new());
        }
        self.light.1.contains(&id)
    }
}

impl Core {
    /// 前回の計算が軽かった解析か（同じ解析の結果があり、計算時間が [`LIGHT_MS`] 以下）
    pub(super) fn light(&self, id: u64, cfg: &AnaCfg) -> bool {
        self.d
            .results
            .get(&id)
            .is_some_and(|r| r.cmd == cfg.cmd && r.value.is_some() && r.ms <= LIGHT_MS)
    }
}

impl App {
    /// 組合せを動かしている間: 開いている解析（live なら自動の解析だけ）のうち軽いものを、系の世代ごとに 1 回回す
    pub(super) fn run_light(&mut self, live_only: bool) {
        let gen = self.c.d.sys_gen;
        for (id, cfg) in self.analyses() {
            if (live_only && !cfg.live) || !self.c.light(id, &cfg) {
                continue;
            }
            let busy = self.c.d.results.get(&id).is_some_and(|r| r.inflight > 0);
            if busy || self.c.d.tm.ran(gen, id) {
                continue;
            }
            self.c.d.tm.light.1.push(id);
            self.c.run(id, &cfg);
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
        self.c.d.tm.light = (gen, Vec::new());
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
    match r.latency {
        Some(l) => trf(
            "Computed in {} ms, {} ms after the change",
            &[&fmt_num(r.ms.round()), &fmt_num(l.round())],
        ),
        None => trf("Computed in {} ms", &[&fmt_num(r.ms.round())]),
    }
}
