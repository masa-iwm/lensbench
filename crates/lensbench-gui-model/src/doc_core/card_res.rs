//! 解析のカード 1 枚の結果（[`CardRes`]）: 返事を待っている数、出している結果と値を変える前の結果、粗い格子の下書き、
//! 計測の時刻。届いた返事をどこへ置くか（下書きを前の結果にしない、設定を変えたら前との差を出さない）はここに置く

use lensbench_analysis::figure::FigureCx;
use lensbench_analysis::Typed;
use serde_json::{Map, Value};
use web_time::{Duration, Instant};

use crate::pace::{took, Coarse};

/// 頼んでからこれだけたっても返らなければ「計算中」を重ねる（速い解析でちらつかせない）
const BUSY_AFTER: Duration = Duration::from_millis(250);

/// 頼んでからこれだけたっても返らなければ「止める」を出す
const STOP_AFTER: Duration = Duration::from_secs(1);

/// 届いた解析の返事
pub struct Answer {
    pub cmd: String,
    /// 計算した引数
    pub params: Value,
    pub value: Value,
    pub typed: Option<Typed>,
    /// 計算の時間 [ms]
    pub ms: f64,
}

/// 解析のカードの結果
#[derive(Default)]
pub struct CardRes {
    pub cmd: String,
    /// 最後に頼んだ解析（誤りのときは cmd が前の結果のもの）
    pub asked: String,
    /// 結果を出したときの引数（設定を変えただけなら前の結果は出さない）
    pub params: Value,
    pub value: Option<Value>,
    /// 値を変える前の結果（同じ解析のとき）
    pub prev: Option<Value>,
    /// 組み込みの解析の結果の型（同じプロセスの計算から。Web 版と拡張は無く、図は JSON から読む）
    pub typed: Option<Typed>,
    /// 値を変える前の結果の型
    pub prev_typed: Option<Typed>,
    /// 値を変える前の結果の世代
    pub prev_gen: u64,
    /// 結果が届いたときに見ていた状態（状態を切り替えただけなら、前の結果とは比べない）
    state: Option<String>,
    /// 計算の時間 [ms]（Web 版は Web Worker に渡してから届くまで）
    pub ms: f64,
    pub error: Option<String>,
    /// 「自動で更新」が切なので、まだ計算していない（「更新」か「計算」まで待つ）
    pub held: bool,
    /// 誤りが届いたときの系の世代
    pub failed_gen: u64,
    /// 結果の世代（届くたびに変わる。図の格子を作り直す目安）
    pub gen: u64,
    /// 結果が届いたときの系の世代（[`super::DocCore::sys_gen`]。レイアウト図に重ねる枝は今の系の結果だけ）
    pub sys_gen: u64,
    /// 返事を待っている要求の数と、待ち始めた時刻
    pub inflight: u32,
    pub since: Option<Instant>,
    /// ほかのワークスペースにしまってあるカードの結果（注意の一覧に誤りを出さない）
    pub parked: bool,
    /// 比べる相手の文書の同じ解析の結果
    pub cmp: Option<CmpRes>,
    /// 頼んだときより前の系の変更の時刻（結果が来たら [`CardRes::latency`] に）と、変更から結果までの時間 [ms]
    pub edit: Option<Instant>,
    pub latency: Option<f64>,
    /// 最後に結果が来た時刻
    pub done_at: Option<Instant>,
    /// 最後に結果か粗い格子の下書きが来た時刻
    pub came: Option<Instant>,
    /// 操作中の粗い格子の下書き
    pub coarse: Coarse,
}

/// 比べる相手の結果
#[derive(Default)]
pub struct CmpRes {
    /// 相手の文書
    pub doc: u64,
    pub value: Option<Value>,
    pub typed: Option<Typed>,
    pub error: Option<String>,
    /// 届くたびに変わる世代（図を作り直す目安）
    pub gen: u64,
    /// 頼んだときの（相手の系の世代、自分の結果の世代）。同じなら頼み直さない
    pub key: Option<(u64, u64)>,
    /// value を計算した（相手の系の世代、解析の引数。横軸を合わせる extra は除く）。同じなら value を使い回せる
    pub made: Option<(u64, Value)>,
    /// value を頼んだときに足した、横軸を合わせる引数
    pub aligned: Option<Map<String, Value>>,
    /// 横軸を合わせて頼み直すのを待っている（自分の結果の世代、待ち始めた時刻）
    pub quiet: Option<(u64, Instant)>,
    /// 返事を待っている
    pub inflight: bool,
    /// 頼んだときの自分の計算の世代（本体の列の `gen`。横軸を合わせた頼みは、自分の系が変わったら取り下げる）
    pub asked: u64,
    /// 待っている頼みを取り下げた
    pub withdrawn: bool,
    /// 待っている頼みは横軸だけの頼み直しで、value は同じ系・引数の結果のまま（中身は value の [`CmpRes::aligned`]）
    pub kept: Option<Option<Map<String, Value>>>,
    /// 頼んだときの相手の系の波長・視野（相手の図の色・名前と、視野・波長が違うかの注意に）
    pub fx: FigureCx,
    /// 横軸が違ったときに相手へ足す引数（今の横軸。[`lensbench_analysis::compare::align_params`]）と、そのときの
    /// 自分の結果の世代
    pub extra: Option<(u64, Map<String, Value>)>,
}

impl CardRes {
    /// 計算中と見せるほど返事を待っているか
    pub fn computing(&self) -> bool {
        self.since.is_some_and(|t| t.elapsed() > BUSY_AFTER)
    }

    /// 止めるボタンを出すほど返事を待っているか
    pub fn long_wait(&self) -> bool {
        self.since.is_some_and(|t| t.elapsed() > STOP_AFTER)
    }

    /// 本来の格子の返事を待っている（操作中の粗い格子の下書きだけなら、次を頼んでもその結果を先に見せる）
    pub fn waits_full(&self) -> bool {
        self.coarse.waits_full()
    }

    /// 返事を待っている
    pub fn waits(&self) -> bool {
        self.inflight > 0
    }

    /// 解析 cmd の結果がある
    pub(super) fn has(&self, cmd: &str) -> bool {
        self.cmd == cmd && self.value.is_some()
    }

    /// 前回の本来の格子の結果（下書きを出している間は、その前の本来の結果）
    pub(super) fn full(&self) -> Option<&Value> {
        match self.coarse.shown {
            Some(_) => self.prev.as_ref(),
            None => self.value.as_ref(),
        }
    }

    /// 出している結果と前の結果を忘れる（別の系になった。前との差は出さない）
    pub fn forget_values(&mut self) {
        (self.value, self.prev) = (None, None);
        (self.typed, self.prev_typed) = (None, None);
    }

    /// 時刻 now に頼んだ。edited は最後に系を変えた時刻
    pub(super) fn sent(&mut self, coarse: bool, edited: Option<Instant>, now: Instant) {
        self.coarse.sent(coarse);
        self.held = false;
        if self.inflight == 0 {
            self.since = Some(now);
        }
        // 前の結果の後に系を変えていれば、その変更から測る
        if self.edit.is_none() {
            self.edit = edited.filter(|t| self.done_at.is_none_or(|d| *t > d));
        }
        self.inflight += 1;
    }

    /// 返事が来た（捨てられた分も）
    pub(super) fn back(&mut self) {
        self.coarse.back();
        self.inflight = self.inflight.saturating_sub(1);
        if self.inflight == 0 {
            self.since = None;
        }
    }

    /// 見ている状態。前の結果がほかの状態の物なら、値を変える前の結果ではないので忘れる
    pub(super) fn seen_in(&mut self, state: Option<&str>) {
        if self.state.as_deref() != state {
            self.forget_values();
            self.state = state.map(str::to_owned);
        }
    }

    /// 届いた結果 a を置く。gen は結果の世代、sys_gen は系の世代。粗い格子の下書きだったか
    pub(super) fn put(&mut self, a: Answer, gen: u64, sys_gen: u64, now: Instant) -> bool {
        let coarse = std::mem::take(&mut self.coarse.arriving);
        // 前の結果は同じ解析・同じ設定のとき（系を変えたときの差）だけ。設定を変えたら出さない。
        // 粗い格子の下書き（[`Coarse`]）は前の結果にせず、その前の本来の結果を残す
        // （params も本来の格子のまま。本来の結果が来たらそれと比べる）
        let was_coarse = self.coarse.shown.is_some();
        if !was_coarse {
            self.prev_gen = self.gen;
        }
        if coarse {
            if !was_coarse {
                (self.prev, self.prev_typed) = match self.cmd == a.cmd {
                    true => (self.value.take(), self.typed.take()),
                    false => (None, None),
                };
            }
            self.coarse.shown = Some(a.ms);
        } else {
            let same = self.cmd == a.cmd && self.params == a.params;
            (self.prev, self.prev_typed) = match (same, was_coarse) {
                (false, _) => (None, None),
                (true, true) => (self.prev.take(), self.prev_typed.take()),
                (true, false) => (self.value.take(), self.typed.take()),
            };
            self.params = a.params;
            self.coarse.shown = None;
            // 粗い格子の時間は軽さの目安にしない。変更からの時間は本来の結果で測る
            self.ms = a.ms;
            let after = |t: Instant| now.duration_since(t).as_secs_f64() * 1e3;
            self.latency = self.edit.take().map(after);
            self.done_at = Some(now);
        }
        self.cmd = a.cmd;
        self.value = Some(a.value);
        self.typed = a.typed;
        self.error = None;
        (self.gen, self.sys_gen) = (gen, sys_gen);
        self.came = Some(now);
        coarse
    }

    /// 計測の 1 行（計算の時間と、値を変えてから結果までの時間）
    pub fn took(&self) -> String {
        match self.coarse.shown {
            Some(ms) => took(ms, None, true),
            None => took(self.ms, self.latency, false),
        }
    }
}
