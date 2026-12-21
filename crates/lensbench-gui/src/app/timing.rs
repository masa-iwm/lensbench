//! 操作中の解析の回し方と計測の表示。組合せを動かしている間、前回の計算が軽かった解析（[`LIGHT_MS`] 以下）は
//! 待たずに回し、重い解析は止まってから（[`SETTLE`]）回す。新しい系の要求は回っている古い解析を中断する
//! （[`crate::worker::Worker::drop_queued`]）。設定の「計測を表示」で、1 フレームの時間（画面を組む時間）と、
//! 値を変えてから各解析の結果までの時間を出す。前回の計算が重かった FFT 系の解析は、操作中は粗い格子（[`coarse_args`]）
//! で先に回して下書きとして出し、止まってから本来の格子の結果に置き換える

use super::*;

/// 組合せを動かしている間、重い解析を待たせる時間（最後の操作から）
pub(super) const SETTLE: std::time::Duration = std::time::Duration::from_millis(350);

/// 操作中も待たずに回す解析の、前回の計算時間の上限 [ms]（Web 版は Web Worker との往復を含む。[`AnaRes::ms`]）
pub(super) const LIGHT_MS: f64 = 30.0;

/// 文書の計測と、操作中に先に回した軽い解析
#[derive(Default)]
pub(super) struct DocTiming {
    /// 最後に系を変える要求（読込・値の変更・編集・元に戻す）を出した時刻
    pub(super) edited_at: Option<web_time::Instant>,
    /// 操作中に先に回した軽い解析（系の世代と、パネルの番号）
    light: (u64, Vec<u64>),
    /// 操作中に粗い格子で回した重い解析（系の世代と、パネルの番号。止まってから本来の格子で回す）
    coarse: (u64, Vec<u64>),
}

/// 粗い格子の下書きの印（解析パネルの結果 [`AnaRes`] ごと）
#[derive(Default)]
pub(super) struct Coarse {
    /// 返事を待っている解析の要求が粗い格子か（頼んだ順。worker は順に返す）
    queue: std::collections::VecDeque<bool>,
    /// いま届いた返事が粗い格子か（[`Core::ana_back`] が取り出し、take が読む）
    pub(super) arriving: bool,
    /// 出している結果が粗い格子の下書きなら、その計算の時間 [ms]
    pub(super) shown: Option<f64>,
}

impl Coarse {
    pub(super) fn sent(&mut self, coarse: bool) {
        self.queue.push_back(coarse);
    }

    pub(super) fn back(&mut self) {
        self.arriving = self.queue.pop_front().unwrap_or(false);
    }
}

/// GUI の回折 MTF の自動の点数の上限（`mtf` の `n_max`）。1024 にすると、収差の大きい途中の系（物体を水中に置いた
/// P5 など）で 0.6 秒が 7.8 秒になった。見本の C0・C1・Z1〜Z3 は 256 で止めても半分の点数との差が 0.03 未満で、注意は弱い文
const GUI_MTF_N_MAX: usize = 256;

/// 解析の要求の引数（[`Core::analysis_params`] の値 p から取り出し、[`cap_mtf_points`] を当てる）
pub(super) fn request_args(cmd: &str, p: &mut Value) -> Map<String, Value> {
    let mut a = p.as_object_mut().map(std::mem::take).unwrap_or_default();
    cap_mtf_points(cmd, &mut a);
    a
}

/// 回折 MTF の要求の引数に、自動の点数の上限 [`GUI_MTF_N_MAX`] を足す（収差の大きい途中の系で、開いた直後に数十秒
/// かからないように。超えた視野は解析が注意を出す）。点数・上限を書いていれば足さない。設定のファイルには入れない
pub(super) fn cap_mtf_points(cmd: &str, args: &mut Map<String, Value>) {
    if cmd == "mtf" && !args.contains_key("n") && !args.contains_key("n_max") {
        args.insert("n_max".into(), json!(GUI_MTF_N_MAX));
    }
}

/// 粗い格子の上限（瞳・像の格子の一辺、重なりの積分の点 n）
const COARSE_GRID: u64 = 64;

/// 操作中の下書き用に格子を粗くした引数（FFT 系の解析だけ。ほかと、粗くする格子が無いときは None）。指定がないか上限より大きい格子の
/// 引数を [`COARSE_GRID`] にする。像の格子は既定の間隔のまま狭くなる（下書きは中心の形を見る用）。
/// full は前回の本来の格子の結果。自動の点数を結果に書く解析（[`auto_key`]）は、その点数が上限以下なら粗くしない
/// （下書きのほうが本来より細かくなり、下書きにする意味がない）
pub(super) fn coarse_args(
    cmd: &str,
    args: &Map<String, Value>,
    full: Option<&Value>,
) -> Option<Map<String, Value>> {
    let keys: &[&str] = match cmd {
        "mtf" => &["n"],
        "mtf-field" | "mtf-focus" | "mtf-map" => &["n", "pupil", "image"],
        "psf" => &["pupil"],
        "encircled" | "line-spread" => &["pupil", "image", "n"],
        "huygens-mtf" => &["pupil", "image"],
        _ => return None,
    };
    let mut a = args.clone();
    let mut changed = false;
    for k in keys {
        let given = a.get(*k).and_then(Value::as_u64);
        let auto = || {
            let r = auto_key(cmd, k)?;
            max_int(full?, r)
        };
        let fine = match given {
            Some(v) => v > COARSE_GRID,
            None => auto().is_none_or(|v| v > COARSE_GRID),
        };
        if fine {
            a.insert((*k).into(), json!(COARSE_GRID));
            changed = true;
        }
    }
    // 格子がもう粗い（利用者の指定・自動の点数が上限以下）なら下書きにしない（本来と同じ計算を二度回さない）
    changed.then_some(a)
}

/// 自動で決まった格子の点数を結果に書く鍵（解析 cmd の引数 k。視野ごとに書くので、どの深さでも最大を見る）
fn auto_key(cmd: &str, k: &str) -> Option<&'static str> {
    match (cmd, k) {
        ("mtf", "n") | ("psf" | "huygens-mtf", "pupil") => Some("pupil"),
        _ => None,
    }
}

/// 結果 v の中の、鍵 key の整数の最大（どの深さでも）
fn max_int(v: &Value, key: &str) -> Option<u64> {
    match v {
        Value::Object(o) => o
            .iter()
            .filter_map(|(k, x)| match k == key {
                true => x.as_u64(),
                false => max_int(x, key),
            })
            .max(),
        Value::Array(a) => a.iter().filter_map(|x| max_int(x, key)).max(),
        _ => None,
    }
}

/// 粗い格子の下書きを作れる解析か（格子の引数を持つ FFT 系）
pub(super) fn has_coarse(cmd: &str) -> bool {
    coarse_args(cmd, &Map::new(), None).is_some()
}

impl DocTiming {
    /// 系の世代 gen で、パネル id をもう回したか（世代が変われば忘れる）
    fn ran(&mut self, gen: u64, id: u64) -> bool {
        if self.light.0 != gen {
            self.light = (gen, Vec::new());
        }
        self.light.1.contains(&id)
    }

    /// 系の世代 gen で、パネル id を粗い格子でもう回したか
    fn coarse_ran(&mut self, gen: u64, id: u64) -> bool {
        if self.coarse.0 != gen {
            self.coarse = (gen, Vec::new());
        }
        self.coarse.1.contains(&id)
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

    /// 前回の本来の格子の結果（下書きを出している間は、その前の本来の結果）
    pub(super) fn full_result(&self, id: u64) -> Option<&Value> {
        let r = self.d.results.get(&id)?;
        match r.coarse.shown {
            Some(_) => r.prev.as_ref(),
            None => r.value.as_ref(),
        }
    }

    /// 前回の本来の格子の計算が重かった FFT 系の解析か（粗い格子の下書きを先に出す）
    pub(super) fn heavy_fft(&self, id: u64, cfg: &AnaCfg) -> bool {
        // 利用者の格子がもう粗ければ下書きは作らない（普通の重い解析として止まってから回す）
        let coarsens = || {
            Self::analysis_params(cfg, self.ana_conds(cfg), self.cutoff())
                .ok()
                .and_then(|p| coarse_args(&cfg.cmd, p.as_object()?, self.full_result(id)))
                .is_some()
        };
        has_coarse(&cfg.cmd)
            && self
                .d
                .results
                .get(&id)
                .is_some_and(|r| r.cmd == cfg.cmd && r.value.is_some() && r.ms > LIGHT_MS)
            && coarsens()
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
            if busy || self.c.d.tm.ran(gen, id) {
                continue;
            }
            if self.c.light(id, &cfg) {
                self.c.d.tm.light.1.push(id);
                self.c.run(id, &cfg);
            } else if self.c.heavy_fft(id, &cfg) && !self.c.d.tm.coarse_ran(gen, id) {
                self.c.d.tm.coarse.1.push(id);
                self.c.run_with(id, &cfg, true);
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
        self.c.d.tm.light = (gen, Vec::new());
        self.c.d.tm.coarse = (gen, Vec::new());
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 回折 MTF の要求だけ、点数も上限も書いていなければ上限を足す
    #[test]
    fn mtf_requests_cap_the_automatic_points() {
        let mut a = Map::new();
        cap_mtf_points("mtf", &mut a);
        assert_eq!(a.get("n_max"), Some(&json!(GUI_MTF_N_MAX)));
        for given in [json!({"n": 64}), json!({"n_max": 1024})] {
            let mut a = given.as_object().unwrap().clone();
            cap_mtf_points("mtf", &mut a);
            assert_eq!(Value::Object(a), given);
        }
        let mut a = Map::new();
        cap_mtf_points("mtf-focus", &mut a);
        assert!(a.is_empty());
    }

    /// 指定のない格子・上限より大きい格子だけ粗くし、何も粗くしなければ下書きにしない
    #[test]
    fn coarse_args_only_when_it_coarsens() {
        let m = |v: Value| v.as_object().unwrap().clone();
        let a = coarse_args("psf", &m(json!({ "field": 1 })), None).unwrap();
        assert_eq!(a["pupil"], json!(COARSE_GRID));
        let a = coarse_args(
            "huygens-mtf",
            &m(json!({ "pupil": 32, "image": 256 })),
            None,
        )
        .unwrap();
        assert_eq!(
            (a["pupil"].clone(), a["image"].clone()),
            (json!(32), json!(64))
        );
        assert!(coarse_args("mtf", &m(json!({ "n": 32 })), None).is_none());
        assert!(coarse_args("psf", &m(json!({ "pupil": 64 })), None).is_none());
        assert!(coarse_args("spot", &Map::new(), None).is_none());
        assert!(has_coarse("encircled") && !has_coarse("wavefront"));
        // 前回の自動の点数が上限以下なら粗くしない（A0 の mtf は視野ごとに 32〜49）。上限より大きければ粗くする
        let auto =
            |n: u64| json!({ "mtf": [{ "field": 1, "pupil": 32 }, { "field": 2, "pupil": n }] });
        assert!(coarse_args("mtf", &Map::new(), Some(&auto(49))).is_none());
        let a = coarse_args("mtf", &Map::new(), Some(&auto(301))).unwrap();
        assert_eq!(a["n"], json!(COARSE_GRID));
        let psf = json!({ "sampling": [{ "field": 1, "pupil": 48 }] });
        assert!(coarse_args("psf", &Map::new(), Some(&psf)).is_none());
        // 自動の点数を書かない解析は今までどおり
        assert!(coarse_args("encircled", &Map::new(), Some(&psf)).is_some());
    }
}
