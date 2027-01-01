//! 画面の側: Web Worker（`worker.js`、中は同じ wasm）に要求を 1 つずつ渡す。同じ種類（[`Kind`]）の Worker は
//! GUI の文書で 1 つの Web Worker を分け合い、文書ごとの要求の列から順番に渡す（中は文書ごとに場を持つ、
//! [`super::entry`]。Web Worker を文書ごとに増やすと wasm のメモリが文書の数だけ要る）

use super::*;
use crate::wire::{Request, Response};
use lensbench_core::vfs::sync;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

type Inbox = Rc<RefCell<VecDeque<Result<Vec<u8>, String>>>>;

thread_local! {
    /// [`super::set_sync_base`]
    pub static BASE: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
    /// 計算の Web Worker（serve と同じ要求を受ける方）の見張りのスレッドへの口（スレッドありの版だけ）
    pub static MONITOR: RefCell<Option<Monitor>> = const { RefCell::new(None) };
    /// 見張りから受け取った進み具合（{"id", "doc", "optimize", "tolerance", "swap", "analysis"}）
    static PROGRESS: RefCell<Value> = const { RefCell::new(Value::Null) };
    /// カタログの一覧（`lenses`）の最後の返事にかかった時間（[`super::list_ms`]）
    pub static LIST_MS: RefCell<Value> = const { RefCell::new(Value::Null) };
    /// 回している要求の番号（0 は無し）
    static RUNNING: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// 閉じた文書（種類の番号と文書）。落とすときに分け合う中身を借りずに積み、次の pump で列を外して
    /// Web Worker へ渡す（借りられずに落とすことが無い）
    static CLOSED: RefCell<Vec<(u8, u64)>> = const { RefCell::new(Vec::new()) };
    /// 種類ごとの分け合う Web Worker（[`Kind::code`] → 中身）
    static SHARED: RefCell<Vec<(u8, Rc<RefCell<Shared>>)>> = const { RefCell::new(Vec::new()) };
}

/// 見張りのスレッド（`monitor.js`）への口
pub(super) struct Monitor {
    port: web_sys::MessagePort,
    _on_message: Closure<dyn FnMut(web_sys::MessageEvent)>,
    /// 最後に進み具合を訊いた時刻 [ms]
    asked: f64,
}

/// ページを開いてからの時間 [ms]
pub(super) fn since_open() -> f64 {
    web_sys::window()
        .and_then(|w| w.performance())
        .map_or(0.0, |p| p.now())
}

fn now_ms() -> f64 {
    js_sys::Date::now()
}

/// 見張りに渡す（{"cancel": id} など）
fn tell(v: Value) {
    MONITOR.with(|m| {
        if let Some(m) = &*m.borrow() {
            let o = js_sys::JSON::parse(&v.to_string()).unwrap_or(JsValue::NULL);
            let _ = m.port.post_message(&o);
        }
    });
}

/// Web Worker で今回っている要求が、w の文書の実行 k か（1 つの Web Worker が要求を順に回すので、実行はカードの解析の
/// 後ろで待つことがある）
pub(super) fn running(w: &Worker, k: RunKind) -> bool {
    w.remote.running_run(k).is_some()
}

/// [`super::progress::stop`]: 実行 k を回しているときだけ（先に回っているカードの解析は止めない）
pub(super) fn stop(w: &Worker, k: RunKind) {
    if let Some(id) = w.remote.running_run(k) {
        tell(serde_json::json!({ "stop": k.name(), "id": id }));
    }
}

/// 見張りから受け取った進み具合の what（"optimize" など）。w の文書のものでなければ None
pub(super) fn progress(w: &Worker, what: &str) -> Option<Value> {
    PROGRESS.with(|p| {
        let p = p.borrow();
        (p["doc"].as_u64() == Some(w.remote.doc)).then(|| p[what].clone())
    })
}

/// 見張りの口を受け取る（計算の Web Worker が {monitor: MessagePort} を送ってくる）。計算のスレッドが止まった知らせは、
/// Web Worker が止まったときの誤りと同じく inbox に入れる（計算の Web Worker は待ち続けて、自分では知らせられない）
fn set_monitor(port: web_sys::MessagePort, inbox: Inbox, repaint: Rc<dyn Fn()>) {
    let on_message = Closure::<dyn FnMut(_)>::new(move |e: web_sys::MessageEvent| {
        if let Some(s) = e.data().as_string() {
            let v: Value = serde_json::from_str(&s).unwrap_or(Value::Null);
            if let Some(t) = v["failed"].as_str() {
                inbox.borrow_mut().push_back(Err(t.to_string()));
                repaint();
                return;
            }
            // 終わった要求の、遅れて届いた進み具合は捨てる
            let id = RUNNING.with(|r| r.get());
            if id != 0 && v["id"].as_u64() == Some(id.into()) {
                PROGRESS.with(|p| *p.borrow_mut() = v);
                repaint();
            }
        }
    });
    port.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    MONITOR.with(|m| {
        *m.borrow_mut() = Some(Monitor {
            port,
            _on_message: on_message,
            asked: 0.0,
        })
    });
}

/// 動いている Web Worker
struct Live {
    w: web_sys::Worker,
    _on_message: Closure<dyn FnMut(web_sys::MessageEvent)>,
    _on_error: Closure<dyn FnMut(web_sys::Event)>,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.w.terminate();
    }
}

/// 1 つの文書の要求の列と、結果を返す口
struct Slot {
    doc: u64,
    jobs: Receiver<Job>,
    done: Sender<Done>,
    /// その文書の Worker の今の世代（古い解析は渡さない）
    gen: Arc<AtomicU64>,
    /// 実行のパネルの計算の順番待ち（待っている間に止めた実行は渡さない）
    runs: run_queue::RunQueue,
    /// Web Worker が止まって場を失った（次の要求は、系を読み込むものでなければ誤りで返す）
    lost: bool,
}

/// 文書で分け合う Web Worker
struct Shared {
    kind: Kind,
    /// スレッドの数と描き直す口は最初の文書のもの（文書はどれも同じ画面・同じスレッドの設定で作る）
    threads: Option<usize>,
    repaint: Rc<dyn Fn()>,
    live: Option<Live>,
    inbox: Inbox,
    /// 渡して、結果を待っている要求（文書と要求）とその番号
    inflight: Option<(u64, Job)>,
    inflight_id: u32,
    /// 渡した時刻（返事の ms は渡してから届くまで。Web Worker との往復を含め、操作中に回す軽い解析の目安にする）
    posted: Option<web_time::Instant>,
    next_id: u32,
    /// この版より後の置き場の変更を、次の要求と一緒に渡す
    seq: u64,
    /// Web Worker から受け取って当てたファイル（パス → 当てた版）。送り返さない
    echo: HashMap<String, u64>,
    slots: Vec<Slot>,
    /// 次に要求を見る文書の位置（順番に回す）
    turn: usize,
    /// 閉じた文書（次の要求と一緒に渡し、Web Worker の中の場を捨てる）
    closed: Vec<u64>,
}

/// 文書 doc の Worker の、分け合う Web Worker への口
pub(super) struct Remote {
    doc: u64,
    /// 種類の番号（[`Kind::code`]）
    code: u8,
    s: Rc<RefCell<Shared>>,
}

impl Remote {
    pub(super) fn new(
        kind: Kind,
        doc: u64,
        threads: Option<usize>,
        (jobs, done, gen, runs): (
            Receiver<Job>,
            Sender<Done>,
            Arc<AtomicU64>,
            run_queue::RunQueue,
        ),
        repaint: Box<dyn Fn()>,
    ) -> Remote {
        let s = SHARED.with(|m| {
            let mut m = m.borrow_mut();
            if let Some((_, s)) = m.iter().find(|x| x.0 == kind.code()) {
                return s.clone();
            }
            let s = Rc::new(RefCell::new(Shared {
                kind,
                threads,
                repaint: repaint.into(),
                live: None,
                inbox: Rc::default(),
                inflight: None,
                inflight_id: 0,
                posted: None,
                next_id: 0,
                seq: BASE.with(|b| b.get()).unwrap_or_else(sync::seq),
                echo: HashMap::new(),
                slots: Vec::new(),
                turn: 0,
                closed: Vec::new(),
            }));
            s.borrow_mut().spawn();
            m.push((kind.code(), s.clone()));
            s
        });
        {
            let mut b = s.borrow_mut();
            b.slots.retain(|x| x.doc != doc);
            b.closed.retain(|&d| d != doc);
            b.slots.push(Slot {
                doc,
                jobs,
                done,
                gen,
                runs,
                lost: false,
            });
        }
        Remote {
            doc,
            code: kind.code(),
            s,
        }
    }

    /// 次のフレームを描かせる（そこで pump が待っている要求を Web Worker に渡す）
    pub(super) fn wake(&self) {
        self.repaint()();
    }

    /// 描き直す口
    pub(super) fn repaint(&self) -> Rc<dyn Fn()> {
        self.s.borrow().repaint.clone()
    }

    /// 結果を受け取り、空いていれば次の要求を渡す（どの文書の Worker から呼んでも、全部の文書の分）
    pub(super) fn pump(&mut self, _gen: u64) {
        self.s.borrow_mut().pump();
    }

    /// この文書で回している解析に途中でやめるよう、見張りに頼む（解析でない要求・ほかの文書の要求は止めない）
    pub(super) fn cancel_running(&self) {
        let s = self.s.borrow();
        if s.inflight
            .as_ref()
            .is_some_and(|(d, j)| *d == self.doc && j.tag.skippable())
        {
            tell(serde_json::json!({ "cancel": s.inflight_id }));
        }
    }

    /// この文書で回している要求が取り下げたものなら、途中でやめるよう見張りに頼む
    pub(super) fn cancel_withdrawn(&self) {
        let s = self.s.borrow();
        if (s.inflight.as_ref()).is_some_and(|(d, j)| *d == self.doc && j.withdrawn()) {
            tell(serde_json::json!({ "cancel": s.inflight_id }));
        }
    }

    /// 今回っている要求がこの文書の実行 k なら、その番号
    fn running_run(&self, k: RunKind) -> Option<u32> {
        let s = self.s.borrow();
        (s.inflight.as_ref())
            .is_some_and(|(d, j)| *d == self.doc && Some(&j.tag) == Tag::of_run(k).as_ref())
            .then_some(s.inflight_id)
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        // 文書を閉じた: 次の pump で列を外し、Web Worker の中の場を次の要求で捨てる（回している要求の結果は捨てる）
        CLOSED.with(|c| c.borrow_mut().push((self.code, self.doc)));
    }
}

impl Shared {
    /// Web Worker を作る（中の wasm は見本のファイルだけを持って始まる）
    fn spawn(&mut self) {
        self.live = None;
        self.inbox.borrow_mut().clear();
        let opts = web_sys::WorkerOptions::new();
        opts.set_type(web_sys::WorkerType::Module);
        // ページ（index.html）が globalThis.lensbenchWorker に URL を置く（スレッドありの版は worker.js?mt）
        let url = js_sys::Reflect::get(&js_sys::global(), &"lensbenchWorker".into())
            .ok()
            .and_then(|v| v.as_string())
            .unwrap_or_else(|| "worker.js".into());
        let w = match web_sys::Worker::new_with_options(&url, &opts) {
            Ok(w) => w,
            Err(e) => {
                self.inbox
                    .borrow_mut()
                    .push_back(Err(lensbench_gui_base::i18n::trf(
                        "Cannot start the Web Worker: {}",
                        &[&format!("{e:?}")],
                    )));
                return;
            }
        };
        let (inbox, repaint) = (self.inbox.clone(), self.repaint.clone());
        let on_message = Closure::<dyn FnMut(_)>::new(move |e: web_sys::MessageEvent| {
            let d = e.data();
            // 見張りのスレッドの口（スレッドありの版の、serve と同じ要求を受ける Worker だけが送る）
            if let Some(p) = js_sys::Reflect::get(&d, &"monitor".into())
                .ok()
                .and_then(|p| p.dyn_into::<web_sys::MessagePort>().ok())
            {
                set_monitor(p, inbox.clone(), repaint.clone());
                return;
            }
            let x = match d.dyn_ref::<js_sys::Uint8Array>() {
                Some(a) => Ok(a.to_vec()),
                None => Err(js_sys::Reflect::get(&d, &"error".into())
                    .ok()
                    .and_then(|v| v.as_string())
                    .unwrap_or_else(|| format!("{d:?}"))),
            };
            inbox.borrow_mut().push_back(x);
            repaint();
        });
        let (inbox, repaint) = (self.inbox.clone(), self.repaint.clone());
        let on_error = Closure::<dyn FnMut(_)>::new(move |e: web_sys::Event| {
            let m = e
                .dyn_ref::<web_sys::ErrorEvent>()
                .map(|e| e.message())
                .unwrap_or_else(|| lensbench_gui_base::i18n::tr("Web Worker error").into());
            inbox.borrow_mut().push_back(Err(m));
            repaint();
        });
        w.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        w.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        // 誤りの文の言語も渡す（Worker は GUI の言語の設定を知らない）
        let lang = if lensbench_core::i18n::is_ja() {
            LANG_JA
        } else {
            0
        };
        let _ = w.post_message(&JsValue::from(self.kind.code() | lang));
        self.live = Some(Live {
            w,
            _on_message: on_message,
            _on_error: on_error,
        });
    }

    fn pump(&mut self) {
        // 閉じた文書の列を外す
        let code = self.kind.code();
        let gone: Vec<u64> = CLOSED.with(|c| {
            let mut c = c.borrow_mut();
            let (mine, rest) = c.drain(..).partition(|x| x.0 == code);
            *c = rest;
            mine.into_iter().map(|x: (u8, u64)| x.1).collect()
        });
        for doc in gone {
            self.slots.retain(|x| x.doc != doc);
            if doc != 0 {
                self.closed.push(doc);
            }
        }
        // 今ある分だけ（作り直しのエラーは次のフレームで）
        let msgs: Vec<_> = self.inbox.borrow_mut().drain(..).collect();
        for m in msgs {
            self.receive(m);
        }
        // 回している間は見張りに進み具合を訊く（0.2 秒ごと）
        if matches!(self.kind, Kind::Main) && self.inflight.is_some() {
            let ask = MONITOR.with(|m| {
                let mut m = m.borrow_mut();
                let m = m.as_mut()?;
                let t = now_ms();
                (t - m.asked >= 200.0).then(|| m.asked = t)
            });
            if ask.is_some() {
                tell(serde_json::json!({ "progress": 1 }));
            }
        }
        while self.inflight.is_none() {
            let Some((i, j)) = self.next_job() else { break };
            let slot = &mut self.slots[i];
            let old = j.tag.skippable() && j.gen != slot.gen.load(Ordering::Relaxed);
            if old || j.withdrawn() || j.run.is_some_and(|n| !slot.runs.begin(n, None)) {
                let _ = slot.done.send(j.skip());
                continue;
            }
            // Web Worker が止まって場を失った文書: 系を読み込む要求までは誤りで返す
            if slot.lost {
                if j.calls.iter().any(|c| load_file(c).is_some()) {
                    slot.lost = false;
                } else {
                    slot.runs.end();
                    let e = lensbench_gui_base::i18n::tr(STOPPED);
                    let _ = slot.done.send(error_done(j, e.into(), 0.0));
                    continue;
                }
            }
            let doc = slot.doc;
            self.post(doc, j);
        }
    }

    /// 文書の列を順番に見て、次の要求（列の位置と要求）
    fn next_job(&mut self) -> Option<(usize, Job)> {
        let n = self.slots.len();
        for k in 0..n {
            let i = (self.turn + k) % n;
            if let Ok(j) = self.slots[i].jobs.try_recv() {
                self.turn = (i + 1) % n;
                return Some((i, j));
            }
        }
        None
    }

    fn post(&mut self, doc: u64, j: Job) {
        // 止まった後は、次の要求のときに作り直す（要求ごとに 1 回だけ。作れ続けなくても回り続けない）
        if self.live.is_none() {
            self.spawn();
        }
        let Some(live) = &self.live else {
            // 作れなかった（エラーは inbox にある）
            self.inflight = Some((doc, j));
            return;
        };
        let now = sync::seq();
        let files = sync::changes_since(self.seq)
            .into_iter()
            .filter(|(p, _, v)| self.echo.get(p) != Some(v))
            .map(|(p, b, _)| (p, b))
            .collect();
        self.seq = now;
        self.echo.clear();
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.inflight_id = self.next_id;
        self.posted = Some(web_time::Instant::now());
        if matches!(self.kind, Kind::Main) {
            RUNNING.with(|r| r.set(self.next_id));
        }
        let b = Request {
            id: self.next_id,
            threads: self.threads,
            doc,
            close: std::mem::take(&mut self.closed),
            calls: j.calls.clone(),
            files,
        }
        .encode();
        let a = js_sys::Uint8Array::from(&b[..]);
        if let Err(e) = live
            .w
            .post_message_with_transfer(&a, &js_sys::Array::of1(&a.buffer()))
        {
            self.inbox
                .borrow_mut()
                .push_back(Err(lensbench_gui_base::i18n::trf(
                    "Cannot send to the Web Worker: {}",
                    &[&format!("{e:?}")],
                )));
        }
        self.inflight = Some((doc, j));
    }

    fn receive(&mut self, msg: Result<Vec<u8>, String>) {
        let bytes = msg.as_ref().map_or(0, Vec::len);
        let t0 = web_time::Instant::now();
        let resp = msg.and_then(|b| Response::decode(&b));
        let decode = t0.elapsed().as_secs_f64() * 1e3;
        // 待っている要求の返事でないもの（エラーで先に片づけた要求の遅れた返事など）は捨てる
        if let Ok(r) = &resp {
            if r.id != 0 && (self.inflight.is_none() || r.id != self.inflight_id) {
                return;
            }
        }
        if matches!(self.kind, Kind::Main) {
            RUNNING.with(|r| r.set(0));
            PROGRESS.with(|p| *p.borrow_mut() = Value::Null);
        }
        let Some((doc, j)) = self.inflight.take() else {
            // 要求を待っていないときのエラー（起動の失敗など）: 止めて、次の要求で作り直す
            if let Err(e) = resp {
                web_sys::console::error_1(&e.into());
                self.stop();
            }
            return;
        };
        let d = match resp {
            Ok(r) => {
                for (p, b) in r.files {
                    let v = sync::apply(&p, b);
                    self.echo.insert(p, v);
                }
                let replies = j
                    .calls
                    .into_iter()
                    .zip(r.results)
                    .map(|(call, result)| {
                        let (result, typed) = match result {
                            Ok((b, a)) => {
                                let (v, typed) = b.split();
                                (Ok((v, a)), typed)
                            }
                            Err(e) => (Err(e), None),
                        };
                        Reply {
                            method: call.method().to_string(),
                            call,
                            result,
                            typed,
                        }
                    })
                    .collect();
                // 計算の時間と、渡してから届くまで（往復）の長い方
                let trip = self
                    .posted
                    .take()
                    .map_or(0.0, |t| t.elapsed().as_secs_f64() * 1e3);
                if j.tag == Tag::Lenses {
                    let v = serde_json::json!({
                        "arrived": since_open(),
                        "fetch": r.boot[0], "unpack": r.boot[1], "worker": r.ms,
                        "trip": trip, "decode": decode, "bytes": bytes,
                    });
                    LIST_MS.with(|m| *m.borrow_mut() = v);
                }
                Done {
                    tag: j.tag,
                    replies,
                    ms: r.ms.max(trip),
                    skipped: false,
                    withdrawn: false,
                    gen: j.gen,
                }
            }
            Err(e) => {
                // 計算の側が止まった（panic など）。系は失われるので、次の要求で作り直す
                self.stop();
                let why = if matches!(self.kind, Kind::Main) {
                    STOPPED_WHY
                } else {
                    DRAFT_STOPPED_WHY
                };
                let e = lensbench_gui_base::i18n::trf(why, &[&e]);
                error_done(j, e.into(), 0.0)
            }
        };
        // 閉じた文書の返事は捨てる
        if let Some(s) = self.slots.iter().find(|s| s.doc == doc) {
            if d.tag.run_kind().is_some() {
                s.runs.end();
            }
            let _ = s.done.send(d);
        }
    }

    /// Web Worker を止める（次の要求で作り直し、置き場は全部写し直す）。中の場はすべて失われるので、どの文書も
    /// 系を読み込む要求までは [`STOPPED`] で返す（誤りを返した文書 `told` も。読み込まないまま新しい Web Worker に
    /// 渡すと「no system」になり、原因が分からない）
    fn stop(&mut self) {
        if matches!(self.kind, Kind::Main) {
            MONITOR.with(|m| *m.borrow_mut() = None);
            RUNNING.with(|r| r.set(0));
        }
        self.live = None;
        self.seq = 0;
        self.echo.clear();
        // 中の場が無くなったので、閉じた文書を知らせる要らない
        self.closed.clear();
        // 下書きの Web Worker は系を持たない（一覧などを頼むだけ）ので、次の要求からそのまま回せる
        if matches!(self.kind, Kind::Main) {
            for s in &mut self.slots {
                s.lost = true;
            }
        }
    }
}

/// 計算の Web Worker が止まった後の誤り（系は失われた）
const STOPPED: &str =
    "The computation stopped (internal error) and the system was lost. Reopen the system or reload the page";
/// 止まったときに回していた要求の誤り（{} は panic の文など）
const STOPPED_WHY: &str = "The computation stopped (internal error) and the system was lost. Reopen the system or reload the page: {}";

/// 系を持たない下書きの Web Worker が止まったときの誤り
const DRAFT_STOPPED_WHY: &str = "The computation stopped (internal error): {}";

/// 要求 j の最初の呼び出しの誤りとして返す
fn error_done(j: Job, e: CallErr, ms: f64) -> Done {
    let replies = j
        .calls
        .into_iter()
        .take(1)
        .map(|call| Reply {
            method: call.method().to_string(),
            call,
            result: Err(e.clone()),
            typed: None,
        })
        .collect();
    Done {
        tag: j.tag,
        replies,
        ms,
        skipped: false,
        withdrawn: false,
        gen: j.gen,
    }
}
