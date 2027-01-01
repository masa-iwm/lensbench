//! 値を動かしている間の解析の回し方。前回の計算が軽かった解析（[`LIGHT_MS`] 以下）は待たずに回し、重い解析は
//! 止まってから（[`SETTLE`]）回す。新しい系の要求は回っている古い解析を中断する
//! （lensbench-gui-run の `Worker::drop_queued`）。前回の計算が重かった FFT 系の解析は、操作中は粗い格子（[`coarse_args`]）
//! で先に回して下書きとして出し、止まってから本来の格子の結果に置き換える。
//!
//! スライダーを動かしている間（動きの再生・つまみを引いている間）は、位置が次々に変わるので、位置ごとに頼んだ解析を終えて
//! から次の位置を当てる（[`DocTiming::while_sliding`]。レイアウト図は待たずに先へ進める）。待たずに次を当てると、解析は毎回途中で捨てられ、
//! カードが前の位置のまま残る

use lensbench_core::text::fmt_num;
use lensbench_gui_base::i18n::trf;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use web_time::{Duration, Instant};

/// 組合せを動かしている間、重い解析を待たせる時間（最後の操作から）
pub const SETTLE: Duration = Duration::from_millis(350);

/// 操作中も待たずに回す解析の、前回の計算時間の上限 [ms]（Web 版は Web Worker との往復を含む）
pub const LIGHT_MS: f64 = 30.0;

/// スライダーを動かしている間、解析 1 つが終わるのを待つ上限。解析が回っている間はレイアウト図も遅れるので、短くする
pub const HOLD: Duration = Duration::from_millis(400);

/// スライダーを動かしている間、重い解析（粗い格子の下書きも）に 1 つの位置で使う時間の上限 [ms]（前回の計算時間の合計。
/// 1 つで超える解析は、それだけで回す）
pub const TURN_MS: f64 = 250.0;

/// 同じ重い解析を次に回すまで、前回の計算時間の何倍を空けるか（レイアウト図の動きを止める時間の割合を抑える）
const SPACING: f64 = 4.0;

/// [`HOLD`] までに終わらなかった解析を、動かしている間にもう一度試すまでの時間の下限（軽い位置に戻れば、また回る）。続けて
/// 終わらないたびに倍にする
pub const RETRY: Duration = Duration::from_secs(1);

/// スライダーを動かしている間、カードの結果がこれより長く前の位置のままなら、薄くする
pub const STALE: Duration = Duration::from_secs(1);

/// スライダーの次の位置を当てるのを待つか（[`DocTiming::holds`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// 待つ解析は無い
    Free,
    /// 今の位置の解析が終わるまで待つ
    Wait,
    /// 上限を過ぎた: 回っている解析をやめて、次へ進む
    Over,
}

/// スライダーを動かしている間の、重い解析の前の回
struct Heavy {
    /// 最後に頼んだ時刻
    at: Instant,
    /// 粗い格子の下書きの計算時間 [ms]（届いていれば）
    coarse_ms: Option<f64>,
    /// 続けて [`HOLD`] までに終わらなかった回数
    over: u32,
}

impl Heavy {
    fn new(at: Instant) -> Heavy {
        Heavy {
            at,
            coarse_ms: None,
            over: 0,
        }
    }
}

/// スライダーを動かしている間の、1 つの位置（系の世代）で頼んだ解析
#[derive(Default)]
struct Turn {
    gen: u64,
    /// 最初の解析を頼んだか、前の解析が終わった時刻
    since: Option<Instant>,
    ids: Vec<u64>,
    /// 重い解析に使う時間（前回の計算時間の合計）[ms]
    spent: f64,
    /// 待つ上限を過ぎた（この位置ではもう頼まない）
    over: bool,
    /// パネルごとの、重い解析の前の回
    heavy: BTreeMap<u64, Heavy>,
}

impl Turn {
    /// 重い解析（パネル id、本来の格子の前回の計算時間 ms）を、時刻 now に今の位置で回すか
    fn admits(&mut self, id: u64, ms: f64, g: Grid, now: Instant) -> bool {
        let h = self.heavy.get(&id);
        // 下書きの時間は、1 度回すまで分からない
        let cost = match g {
            Grid::Full => ms,
            Grid::Coarse => h.and_then(|h| h.coarse_ms).unwrap_or(TURN_MS),
        };
        let over = h.map_or(0, |h| h.over);
        let spaced = |ms: f64| Duration::from_secs_f64(SPACING * ms / 1e3);
        let gap = match over {
            0 => spaced(cost),
            n => RETRY.max(spaced(ms)) * (1 << (n - 1).min(4)),
        };
        if h.is_some_and(|h| now.duration_since(h.at) < gap)
            || self.spent > 0.0 && self.spent + cost > TURN_MS
        {
            return false;
        }
        self.spent += cost;
        self.heavy.entry(id).or_insert(Heavy::new(now)).at = now;
        true
    }
}

/// 文書の計測と、操作中に先に回した軽い解析
#[derive(Default)]
pub struct DocTiming {
    /// 最後に系を変える要求（読込・値の変更・編集・元に戻す）を出した時刻
    pub edited_at: Option<Instant>,
    /// 操作中に先に回した軽い解析（系の世代と、パネルの番号）
    light: (u64, Vec<u64>),
    /// 操作中に粗い格子で回した重い解析（系の世代と、パネルの番号。止まってから本来の格子で回す）
    coarse: (u64, Vec<u64>),
    turn: Turn,
}

/// 粗い格子の下書きの印（解析パネルの結果ごと）
#[derive(Default)]
pub struct Coarse {
    /// 返事を待っている解析の要求が粗い格子か（頼んだ順。worker は順に返す）
    queue: std::collections::VecDeque<bool>,
    /// いま届いた返事が粗い格子か（[`Coarse::back`] が取り出し、結果を受ける側が読む）
    pub arriving: bool,
    /// 出している結果が粗い格子の下書きなら、その計算の時間 [ms]
    pub shown: Option<f64>,
}

impl Coarse {
    /// 解析を頼んだ
    pub fn sent(&mut self, coarse: bool) {
        self.queue.push_back(coarse);
    }

    /// 粗くない格子の返事を待っている
    pub fn waits_full(&self) -> bool {
        self.queue.contains(&false)
    }

    /// 解析の返事が届いた
    pub fn back(&mut self) {
        self.arriving = self.queue.pop_front().unwrap_or(false);
    }
}

/// GUI の回折 MTF の自動の点数の上限（`mtf` の `n_max`）。1024 にすると、収差の大きい途中の系（物体を水中に置いた
/// P5 など）で 0.6 秒が 7.8 秒になった。見本の C0・C1・Z1〜Z3 は 256 で止めても半分の点数との差が 0.03 未満で、注意は弱い文
pub const GUI_MTF_N_MAX: usize = 256;

/// 解析の要求の引数（引数の JSON p から取り出し、[`cap_mtf_points`] を当てる）
pub fn request_args(cmd: &str, p: &mut Value) -> Map<String, Value> {
    let mut a = p.as_object_mut().map(std::mem::take).unwrap_or_default();
    cap_mtf_points(cmd, &mut a);
    a
}

/// 回折 MTF の要求の引数に、自動の点数の上限 [`GUI_MTF_N_MAX`] を足す（収差の大きい途中の系で、開いた直後に数十秒
/// かからないように。超えた視野は解析が注意を出す）。点数・上限を書いていれば足さない。設定のファイルには入れない
pub fn cap_mtf_points(cmd: &str, args: &mut Map<String, Value>) {
    if matches!(cmd, "mtf" | "motion-curve")
        && !args.contains_key("n")
        && !args.contains_key("n_max")
    {
        args.insert("n_max".into(), json!(GUI_MTF_N_MAX));
    }
}

/// 粗い格子の上限（瞳・像の格子の一辺、重なりの積分の点 n）
pub const COARSE_GRID: u64 = 64;

/// 操作中の下書き用に格子を粗くした引数（FFT 系の解析だけ。ほかと、粗くする格子が無いときは None）。指定がないか上限より大きい格子の
/// 引数を [`COARSE_GRID`] にする。像の格子は既定の間隔のまま狭くなる（下書きは中心の形を見る用）。
/// points は前回の本来の格子の結果にある自動の点数（[`auto_points`]。自動の点数を結果に書く解析だけ聞く）で、上限以下なら粗くしない
/// （下書きのほうが本来より細かくなり、下書きにする意味がない）
pub fn coarse_args(
    cmd: &str,
    args: &Map<String, Value>,
    points: impl Fn() -> Option<u64>,
) -> Option<Map<String, Value>> {
    let is = |k: &str, v: &str| args.get(k).and_then(Value::as_str) == Some(v);
    // 求め方に合わない引数は、解析が誤りにする（method の既定は fft）
    let keys: &[&str] = match cmd {
        "mtf" => &["n"],
        "iris-table" if is("quantity", "spot") || is("quantity", "illumination") => return None,
        "iris-table" => &["n"],
        "mtf-field" | "mtf-focus" | "mtf-map" if is("method", "huygens") => &["pupil", "image"],
        "mtf-field" | "mtf-focus" | "mtf-map" => &["n"],
        "psf" => &["pupil"],
        "encircled" | "line-spread" if is("method", "geometric") => &["n"],
        "encircled" | "line-spread" => &["pupil", "image"],
        "huygens-mtf" => &["pupil", "image"],
        _ => return None,
    };
    let mut a = args.clone();
    let mut changed = false;
    for k in keys {
        let given = a.get(*k).and_then(Value::as_u64);
        let auto = || auto_key(cmd, k).and_then(|_| points());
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

/// 本来の格子の結果 full に書いてある、自動で決まった格子の点数（書かない解析と、結果に無いときは None）
pub fn auto_points(cmd: &str, full: &Value) -> Option<u64> {
    let key = ["n", "pupil"].iter().find_map(|k| auto_key(cmd, k))?;
    max_int(full, key)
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
pub fn has_coarse(cmd: &str) -> bool {
    coarse_args(cmd, &Map::new(), || None).is_some()
}

/// 操作中に先に回すときの格子
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grid {
    /// 本来の格子
    Full,
    /// 粗い格子の下書き（[`coarse_args`]）
    Coarse,
}

/// 値を動かしている間に、解析をどの格子で今回すか（None は止まるまで待つ）。ms は同じ解析の前回の結果の計算時間（無ければ
/// None）、coarsens は粗い格子の下書きを作れるか（重い解析のときだけ聞く）
pub fn grid(ms: Option<f64>, coarsens: impl FnOnce() -> bool) -> Option<Grid> {
    if ms? <= LIGHT_MS {
        return Some(Grid::Full);
    }
    coarsens().then_some(Grid::Coarse)
}

/// 計測の 1 行: 計算の時間 ms と、値を変えてから結果までの時間 after。coarse なら粗い格子の下書き
pub fn took(ms: f64, after: Option<f64>, coarse: bool) -> String {
    let n = |x: f64| fmt_num(x.round());
    match after {
        _ if coarse => trf("Coarse grid in {} ms", &[&n(ms)]),
        Some(a) => trf(
            "Computed in {} ms, {} ms after the change",
            &[&n(ms), &n(a)],
        ),
        None => trf("Computed in {} ms", &[&n(ms)]),
    }
}

impl DocTiming {
    /// 値を動かしている間、系の世代 gen でパネル id の解析を今回すか（[`grid`]。世代ごとに、それぞれの格子で 1 回だけ）
    pub fn while_moving(
        &mut self,
        gen: u64,
        id: u64,
        ms: Option<f64>,
        coarsens: impl FnOnce() -> bool,
    ) -> Option<Grid> {
        if self.ran(gen, id) {
            return None;
        }
        if self.coarse.0 != gen {
            self.coarse = (gen, Vec::new());
        }
        let drafted = self.coarse.1.contains(&id);
        let g = grid(ms, || !drafted && coarsens())?;
        self.mark(gen, id, g);
        Some(g)
    }

    /// スライダーを動かしている間（時刻 now）、系の世代 gen でパネル id の解析を今回すか。軽い解析は位置ごとに、重い解析は
    /// 粗い格子の下書きがあればそれで、無ければ本来の格子で、図の動きを止めない割合だけ回す（[`TURN_MS`]）。結果の古い
    /// パネルから順に呼ぶ
    pub fn while_sliding(
        &mut self,
        gen: u64,
        id: u64,
        ms: Option<f64>,
        coarsens: impl FnOnce() -> bool,
        now: Instant,
    ) -> Option<Grid> {
        if self.ran(gen, id) || self.coarse.0 == gen && self.coarse.1.contains(&id) {
            return None;
        }
        let t = &mut self.turn;
        if t.gen != gen {
            (t.gen, t.since, t.spent, t.over) = (gen, None, 0.0, false);
            t.ids.clear();
        }
        let ms = ms.filter(|_| !t.over)?;
        // 軽い位置で測った時間が短くても、終わらなかった解析は重いと見る
        let heavy = ms > LIGHT_MS || t.heavy.get(&id).is_some_and(|h| h.over > 0);
        let g = match heavy && coarsens() {
            true => Grid::Coarse,
            false => Grid::Full,
        };
        if heavy && !t.admits(id, ms, g, now) {
            return None;
        }
        t.since.get_or_insert(now);
        t.ids.push(id);
        self.mark(gen, id, g);
        Some(g)
    }

    /// スライダーの次の位置を当てるのを、今の位置（系の世代 gen）の解析が終わるまで待つか。waits はパネルの返事を待って
    /// いるか。[`HOLD`] を過ぎたら [`Hold::Over`] を 1 度返し、回っている解析（頼んだ順の最初）は [`RETRY`] の間試さない
    pub fn holds(&mut self, gen: u64, waits: impl Fn(u64) -> bool, now: Instant) -> Hold {
        let t = &mut self.turn;
        let Some(since) = t.since.filter(|_| t.gen == gen) else {
            return Hold::Free;
        };
        let n = t.ids.len();
        t.ids.retain(|id| waits(*id));
        if t.ids.is_empty() {
            return Hold::Free;
        }
        if t.ids.len() < n {
            t.since = Some(now);
            return Hold::Wait;
        }
        if now.duration_since(since) < HOLD {
            return Hold::Wait;
        }
        t.over = true;
        let h = t.heavy.entry(t.ids[0]).or_insert(Heavy::new(now));
        (h.at, h.over) = (now, h.over + 1);
        for id in t.ids.drain(..) {
            // 途中でやめるので、この位置で止まったら回し直す
            self.light.1.retain(|x| *x != id);
            self.coarse.1.retain(|x| *x != id);
        }
        Hold::Over
    }

    /// パネル id の結果（coarse なら粗い格子の下書き）が ms で届いた
    pub fn finished(&mut self, id: u64, ms: f64, coarse: bool) {
        if let Some(h) = self.turn.heavy.get_mut(&id) {
            if coarse {
                h.coarse_ms = Some(ms);
            }
            h.over = 0;
        }
    }

    /// パネル id を格子 g で頼んだ
    fn mark(&mut self, gen: u64, id: u64, g: Grid) {
        let v = match g {
            Grid::Full => &mut self.light,
            Grid::Coarse => &mut self.coarse,
        };
        if v.0 != gen {
            *v = (gen, Vec::new());
        }
        v.1.push(id);
    }

    /// 系の世代 gen で、パネル id を本来の格子でもう回したか（世代が変われば忘れる）
    pub fn ran(&mut self, gen: u64, id: u64) -> bool {
        if self.light.0 != gen {
            self.light = (gen, Vec::new());
        }
        self.light.1.contains(&id)
    }

    /// 止まって、残りの解析を全部回した
    pub fn rested(&mut self, gen: u64) {
        self.light = (gen, Vec::new());
        self.coarse = (gen, Vec::new());
        self.turn = Turn::default();
    }
}
