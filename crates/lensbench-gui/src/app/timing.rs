//! 操作中の解析の回し方のうち画面の側（開いている解析を [`lensbench_gui_model::pace`] の決まりで回す）と、計測の表示。
//! 設定の「計測を表示」で、1 フレームの時間（画面を組む時間）と、値を変えてから各解析の結果までの時間を出す

use super::*;
pub(super) use lensbench_gui_model::pace::{
    auto_points, coarse_args, has_coarse, request_args, took, Coarse, DocTiming, Grid, LIGHT_MS,
    SETTLE, STALE,
};

/// 系を読んだ後に、どの解析を計算し直すか（結果の無い解析はいつも計算する）
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Rerun {
    /// 系が変わった: 「自動で更新」が入なら、カードの「自動」が入の解析
    System,
    /// 「更新」を押した: カードの「自動」が入の解析のうち、結果が前の系の物
    Update,
    /// 開いている解析をすべて（カードを並べ直した後など）
    All,
}

impl Core {
    /// how のとき、解析のパネル id を計算し直すか
    pub(super) fn reruns(&self, how: Rerun, id: u64, cfg: &AnaCfg) -> bool {
        let r = self.d.results.get(&id);
        r.is_none_or(|r| r.cmd != cfg.cmd || r.value.is_none())
            || match how {
                Rerun::System => cfg.live && self.s.auto_update,
                // 粗い格子の下書きのままなら、本来の格子でも回す
                Rerun::Update => {
                    let old = |r: &AnaRes| {
                        r.sys_gen != self.d.sys_gen || r.coarse.shown.is_some() || r.inflight > 0
                    };
                    cfg.live && r.is_some_and(old)
                }
                Rerun::All => true,
            }
    }

    /// 結果が今の系の物でなく、「更新」か「計算」まで計算し直さない（カードに古い印を付ける）
    pub(super) fn outdated(&self, id: u64, cfg: &AnaCfg) -> bool {
        let r = self.d.results.get(&id);
        r.is_some_and(|r| r.value.is_some() && r.inflight == 0 && r.sys_gen != self.d.sys_gen)
            && !self.reruns(Rerun::System, id, cfg)
            && !self.d.rerun.is_some_and(|how| self.reruns(how, id, cfg))
            && !self.d.run_after.contains(&id)
    }

    /// 結果が値を変える前の物で、時間のかかる計算を待っている（カードの結果を薄くする）。すぐ返る解析と粗い格子の下書きを
    /// 先に出す解析は、値を引くたびに薄くなるだけなので除く。
    ///
    /// スライダーを動かしている間は位置ごとに計算し直すので、しばらく前の位置のままのカードだけを薄くする
    pub(super) fn awaits(&self, id: u64, cfg: &AnaCfg) -> bool {
        if self.sliding() {
            let old = |r: &AnaRes| r.came.is_none_or(|t| t.elapsed() > STALE);
            return self.reruns(Rerun::System, id, cfg)
                && self.d.results.get(&id).is_some_and(old)
                && (self.d.results.get(&id)).is_some_and(|r| r.sys_gen != self.d.sys_gen);
        }
        self.last_ms(id, cfg).is_some_and(|ms| ms > LIGHT_MS)
            && self.reruns(Rerun::System, id, cfg)
            && (self.setting()
                || self.busy_core()
                || !self.d.is_built()
                || (self.d.results.get(&id)).is_some_and(|r| r.sys_gen != self.d.sys_gen))
            && !self.coarsens(id, cfg)
    }

    /// 頼まれた計算（「計算（F5）」・カードの「計算」）。変えた値をまだ組み終えていなければ、組んだ後にも計算する
    pub(super) fn run_asked(&mut self, id: u64, cfg: &AnaCfg) {
        if self.setting() || self.rebuilding() {
            self.d.run_after.insert(id);
        }
        self.run(id, cfg);
    }

    /// 周波数の既定に使う F 値の返事を待っているか（待たずに回すと、遮断周波数によらない既定で計算する）。返事が誤り
    /// だったときは待たない
    pub(super) fn awaits_cutoff(&self, cfg: &AnaCfg) -> bool {
        lensbench_gui_base::ana_params::takes_cutoff(&cfg.cmd)
            && self.d.sys.summary.is_some()
            && self.d.sys.info.is_none()
            && self.busy_core()
    }

    /// 系を組み終えた: カードを計算し直す。「更新」の後の変更も読み終えるまでは、押したことを残す
    pub(super) fn rerun_built(&mut self) {
        let renew = self.d.renew;
        self.d.renew &= self.d.load_stale();
        let how = match renew {
            true => Rerun::Update,
            false => Rerun::System,
        };
        self.d.popup_doc.renew = renew;
        self.d.rerun = self.d.rerun.max(Some(how));
    }

    /// 前回の本来の格子の結果（下書きを出している間は、その前の本来の結果）
    fn full_result(&self, id: u64) -> Option<&Value> {
        let r = self.d.results.get(&id)?;
        match r.coarse.shown {
            Some(_) => r.prev.as_ref(),
            None => r.value.as_ref(),
        }
    }

    /// 前回の本来の格子の結果にある、自動の点数（[`auto_points`]）
    pub(super) fn points(&self, id: u64, cmd: &str) -> Option<u64> {
        auto_points(cmd, self.full_result(id)?)
    }

    /// 同じ解析の前回の結果の計算時間 [ms]（結果が無ければ None）
    fn last_ms(&self, id: u64, cfg: &AnaCfg) -> Option<f64> {
        let r = self.d.results.get(&id)?;
        (r.cmd == cfg.cmd && r.value.is_some()).then_some(r.ms)
    }

    /// 粗い格子の下書きを作れるか。利用者の格子がもう粗ければ作らない（普通の重い解析として止まってから回す）
    fn coarsens(&self, id: u64, cfg: &AnaCfg) -> bool {
        has_coarse(&cfg.cmd)
            && Self::analysis_params(cfg, &self.ana_conds(cfg), self.cutoff())
                .ok()
                .and_then(|p| coarse_args(&cfg.cmd, p.as_object()?, || self.points(id, &cfg.cmd)))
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
    /// 組み終えるのを待っていた頼まれた計算（[`Core::run_asked`]）を、結果が前の系の物なら回す
    pub(super) fn run_waiting(&mut self) {
        let d = &self.c.d;
        if d.run_after.is_empty() || d.rerun.is_some() || self.c.setting() || self.c.rebuilding() {
            return;
        }
        let asked = std::mem::take(&mut self.c.d.run_after);
        // 組めなかった: カードは「今は組めない」と断る
        if self.c.d.behind() {
            return;
        }
        let gen = self.c.d.sys_gen;
        for (id, cfg) in self.analyses() {
            let new = |r: &AnaRes| r.sys_gen == gen || r.inflight > 0;
            if asked.contains(&id) && !self.c.d.results.get(&id).is_some_and(new) {
                self.c.run(id, &cfg);
            }
        }
    }

    /// 組合せを動かしている間: 開いている解析（how の物だけ）のうち軽いものを、系の世代ごとに 1 回回す。
    /// 重い FFT 系の解析は粗い格子で回す（[`coarse_args`]）
    pub(super) fn run_light(&mut self, how: Rerun) {
        let gen = self.c.d.sys_gen;
        let sliding = self.c.sliding();
        let mut cards = self.analyses();
        if sliding {
            // 1 つの位置で回しきれないときは、結果の古いカードから
            cards.sort_by_key(|(id, _)| self.c.d.results.get(id).and_then(|r| r.came));
        }
        for (id, cfg) in cards {
            if !self.c.reruns(how, id, &cfg) || self.c.awaits_cutoff(&cfg) {
                continue;
            }
            let busy = self.c.d.results.get(&id).is_some_and(|r| r.inflight > 0);
            if busy {
                continue;
            }
            let ms = self.c.last_ms(id, &cfg);
            let mut tm = std::mem::take(&mut self.c.d.tm);
            let coarsens = || self.c.coarsens(id, &cfg);
            let grid = match sliding {
                true => tm.while_sliding(gen, id, ms, coarsens, web_time::Instant::now()),
                false => tm.while_moving(gen, id, ms, coarsens),
            };
            self.c.d.tm = tm;
            if let Some(g) = grid {
                self.c.run_with(id, &cfg, g == Grid::Coarse);
            }
        }
    }

    /// 止まってから: 開いている解析のうち、この系でまだ回していないものを回す
    pub(super) fn run_rest(&mut self, how: Rerun) {
        let gen = self.c.d.sys_gen;
        for (id, cfg) in self.analyses() {
            if self.c.reruns(how, id, &cfg) && !self.c.d.tm.ran(gen, id) {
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
    match r.coarse.shown {
        Some(ms) => took(ms, None, true),
        None => took(r.ms, r.latency, false),
    }
}
