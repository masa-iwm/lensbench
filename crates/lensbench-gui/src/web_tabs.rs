//! Web 版: パネルをブラウザの別の窓（ポップアップ）に出す（ネイティブの「別の窓」の代わり）。
//!
//! - 元のタブ（[`Tabs`]）が文書を持ったまま。パネルは `?panel=<id>&main=<sid>` のページを別の窓で開く。別の窓（[`Calc`]）は
//!   自分の計算の Web Worker を持ち、元のタブから系の写しとパネルの設定（解析以外は組合せと履歴の写し、長い計算のパネル
//!   （最適化・公差・差し替え探索・ズーム）は設定と走りの写しも）を受けて自分で描く。窓でした操作は元のタブへ送り、
//!   元のタブが当てる。長い計算は元のタブだけで回し、進み具合と結果を窓へ写す。元のタブが裏に回ってブラウザに止められても、
//!   別の窓は描ける
//! - 窓の側の運びは [`Link`] で差し替えられる。`lensbench serve --http` が配ったページ（URL に `ws=1`）は [`WsLink`]
//!   （serve の WebSocket。serve が元のタブの代わりに系の写しを送る、docs/serve.md）、ほかは [`Broadcast`]（JSON は BroadcastChannel（[`CHANNEL`]）、
//!   バイト列は元のタブが開いた窓（`window.open` の戻り）へ `postMessage` で直に送り、バッファを写さずに渡す（transfer）。
//!   別の窓は自分の窓の `message` で、同じ origin から来たものだけを受ける（[`Frames`]））。`sid` は元のタブごとの番号で、
//!   同じページを 2 つ開いても混ざらない
//!   - 窓 → 元 `{sid, from, hello}`（パネルの設定が届くまで 1 秒ごと）・`{sid, from}`（2 秒ごと、長い計算が走っている間は
//!     0.2 秒ごと）・`{sid, from, pane}`（パネルの設定を変えた）・`{sid, from, flat}`（写した文書を読めなかった）・
//!     `{sid, from, busy, focus, ops}`（窓でした操作と、ポインタを押しているか・入力を受けている欄。変わったときも）・
//!     `{sid, from, resend}`・`{sid, from, recopy}`（写しが続かなかった）・`{sid, from, bye}`（閉じた。pagehide で送る）
//!   - 元 → 窓 `{sid, to, pane}`（hello への返事）、`{sid, closed}`（元のタブを閉じた）と系の写し（`LBD1` の頭、系を変えるたび。
//!     元のタブが読んだ文書のファイルと読み方・その後の変更。写せなければ平たい系ファイル）、組合せ・履歴・見え方・長い計算の
//!     パネルの写し（`LBC1` の頭、`{combo}`・`{hist}`・`{view}`・`{tool}` の JSON。変わったとき）
//! - 元のタブが裏に回るとブラウザはその画面（requestAnimationFrame）を止めるが、メッセージは届くので、
//!   別の窓の知らせ・計算の結果を合図に元のタブが回して写しを送る（[`crate::web_bg`]）
//! - 窓を閉じると、パネルは元のタブのドックに戻る。元のタブを閉じると、窓にその知らせを出す

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use serde_json::{json, Value};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

/// BroadcastChannel の名前
pub(crate) const CHANNEL: &str = "lensbench-panels";

/// ページの URL の `?panel=<id>&main=<sid>`（別のタブのパネルのとき）
pub(crate) fn panel_of_location() -> Option<(u64, String)> {
    let q = web_sys::window()?.location().search().ok()?;
    let q = web_sys::UrlSearchParams::new_with_str(&q).ok()?;
    let id = q.get("panel")?.parse().ok()?;
    let sid = q.get("main")?;
    Some((id, sid))
}

/// serve（`lensbench serve --http`）が配ったページの埋め込みか（`?panel=<id>&main=<合い言葉>&ws=1`）。そうなら
/// serve の WebSocket の URL（同じ host の `/ws?main=<合い言葉>`）と、URL で指定した解析（`&cmd=spot` など）
pub(crate) fn embed_of_location() -> Option<(String, Option<String>)> {
    let w = web_sys::window()?;
    let loc = w.location();
    let q = web_sys::UrlSearchParams::new_with_str(&loc.search().ok()?).ok()?;
    if q.get("ws").as_deref() != Some("1") {
        return None;
    }
    let (_, sid) = panel_of_location()?;
    let scheme = if loc.protocol().ok()? == "https:" {
        "wss"
    } else {
        "ws"
    };
    let main = js_sys::encode_uri_component(&sid);
    let url = format!("{scheme}://{}/ws?main={main}", loc.host().ok()?);
    Some((url, q.get("cmd").filter(|c| !c.is_empty())))
}

/// このページが別の窓に出したパネルか（`?panel=`。元のタブの写しを持って自分で描く）
pub(crate) fn calc_panel() -> bool {
    panel_of_location().is_some()
}

struct Chan {
    ch: web_sys::BroadcastChannel,
    inbox: Rc<RefCell<Vec<Value>>>,
    _on: Closure<dyn FnMut(web_sys::MessageEvent)>,
    _hide: Option<Closure<dyn FnMut()>>,
}

/// 窓が閉じて口を外すときは、受け手を外して閉じる（閉じないとページが生きている間ブラウザに残る）
impl Drop for Chan {
    fn drop(&mut self) {
        self.ch.set_onmessage(None);
        if let (Some(w), Some(h)) = (web_sys::window(), self._hide.as_ref()) {
            let _ = w.remove_event_listener_with_callback("pagehide", h.as_ref().unchecked_ref());
        }
        self.ch.close();
    }
}

impl Chan {
    /// 口 `name` を開く。`bye` はページを閉じるときに送るもの
    fn new(ctx: &egui::Context, name: &str, bye: Option<Value>) -> Option<Chan> {
        let ch = web_sys::BroadcastChannel::new(name).ok()?;
        let inbox: Rc<RefCell<Vec<Value>>> = Rc::default();
        let (i, c) = (inbox.clone(), ctx.clone());
        let on = Closure::<dyn FnMut(_)>::new(move |e: web_sys::MessageEvent| {
            let d = e.data();
            if let Some(v) = d.as_string().and_then(|s| serde_json::from_str(&s).ok()) {
                i.borrow_mut().push(v);
                c.request_repaint();
                // 元のタブが裏に回っていても、別の窓の入力で描く（別の窓のタブでは何もしない）
                crate::web_bg::kick();
            }
        });
        ch.set_onmessage(Some(on.as_ref().unchecked_ref()));
        let hide = bye.and_then(|bye| {
            let ch2 = ch.clone();
            let bye = bye.to_string();
            let hide = Closure::<dyn FnMut()>::new(move || {
                let _ = ch2.post_message(&JsValue::from_str(&bye));
            });
            web_sys::window()
                .and_then(|w| {
                    w.add_event_listener_with_callback("pagehide", hide.as_ref().unchecked_ref())
                        .ok()
                })
                .map(|_| hide)
        });
        Some(Chan {
            ch,
            inbox,
            _on: on,
            _hide: hide,
        })
    }

    fn post(&self, v: &Value) {
        let _ = self.ch.post_message(&JsValue::from_str(&v.to_string()));
    }

    fn take(&self) -> Vec<Value> {
        std::mem::take(&mut *self.inbox.borrow_mut())
    }
}

/// この窓の origin（画面を送る相手・受ける相手を同じ origin に限る）
fn origin() -> Option<String> {
    web_sys::window()?.location().origin().ok()
}

/// 別の窓: 元のタブから `postMessage` で届くバイト列（画面・系ファイル）を受ける口（窓の `message`）
struct Frames {
    bins: Rc<RefCell<Vec<Vec<u8>>>>,
    on: Closure<dyn FnMut(web_sys::MessageEvent)>,
}

impl Frames {
    fn new(ctx: &egui::Context) -> Option<Frames> {
        let w = web_sys::window()?;
        let me = origin()?;
        let bins: Rc<RefCell<Vec<Vec<u8>>>> = Rc::default();
        let (b, c) = (bins.clone(), ctx.clone());
        let on = Closure::<dyn FnMut(_)>::new(move |e: web_sys::MessageEvent| {
            if e.origin() != me {
                return;
            }
            let d = e.data();
            if d.is_instance_of::<js_sys::ArrayBuffer>() || d.is_instance_of::<js_sys::Uint8Array>()
            {
                b.borrow_mut().push(js_sys::Uint8Array::new(&d).to_vec());
                c.request_repaint();
            }
        });
        w.add_event_listener_with_callback("message", on.as_ref().unchecked_ref())
            .ok()?;
        Some(Frames { bins, on })
    }

    fn take(&self) -> Vec<Vec<u8>> {
        std::mem::take(&mut *self.bins.borrow_mut())
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        if let Some(w) = web_sys::window() {
            let _ =
                w.remove_event_listener_with_callback("message", self.on.as_ref().unchecked_ref());
        }
    }
}

/// 系の写しのバイト列の印（頭の後に、JSON の長さ u32・JSON（読み方と変更）・ファイルの中身）
const DOC: &[u8; 4] = b"LBD1";
/// 組合せ・履歴の写しのバイト列の印（頭の後に JSON）
const COPY: &[u8; 4] = b"LBC1";

/// 別の窓に送るバイト列の頭（印 4 バイト、sid の長さ u8・sid、宛先のパネル id u64）
fn frame_head(magic: &[u8; 4], sid: &str, to: u64) -> Vec<u8> {
    let mut h = magic.to_vec();
    h.push(sid.len().min(255) as u8);
    h.extend_from_slice(&sid.as_bytes()[..sid.len().min(255)]);
    h.extend_from_slice(&to.to_le_bytes());
    h
}

/// 印が magic の頭を読む: (sid, 宛先, 残り)
fn split_head<'a>(magic: &[u8; 4], b: &'a [u8]) -> Option<(&'a str, u64, &'a [u8])> {
    if b.get(..4)? != magic {
        return None;
    }
    let n = *b.get(4)? as usize;
    let sid = std::str::from_utf8(b.get(5..5 + n)?).ok()?;
    let to = u64::from_le_bytes(b.get(5 + n..13 + n)?.try_into().ok()?);
    Some((sid, to, &b[13 + n..]))
}

fn now_ms() -> f64 {
    js_sys::Date::now()
}

// ---- 運び

/// 写しを持つ別の窓が元（元のタブ）とやりとりする運び。中身（`sid`・宛先の付いた JSON と、印の付いたバイト列）は
/// 運びによらず同じなので、運びだけを差し替えられる（今は [`Broadcast`]。serve から配る窓では WebSocket を載せる）
pub(crate) trait Link {
    /// 元へ JSON を送る
    fn post(&self, v: &Value);
    /// 届いた JSON（元のタブからの知らせ）
    fn take(&mut self) -> Vec<Value>;
    /// 届いたバイト列（系・組合せの写し）
    fn take_bins(&mut self) -> Vec<Vec<u8>>;
}

/// 同じブラウザの元のタブとの運び: JSON は BroadcastChannel（[`CHANNEL`]）、バイト列は元のタブが開いた窓へ
/// 直に `postMessage`（[`Frames`]）
struct Broadcast {
    chan: Chan,
    frames: Option<Frames>,
}

impl Broadcast {
    /// bye はページを閉じるときに送るもの
    fn new(ctx: &egui::Context, bye: Value) -> Option<Broadcast> {
        Some(Broadcast {
            chan: Chan::new(ctx, CHANNEL, Some(bye))?,
            frames: Frames::new(ctx),
        })
    }
}

impl Link for Broadcast {
    fn post(&self, v: &Value) {
        self.chan.post(v);
    }

    fn take(&mut self) -> Vec<Value> {
        self.chan.take()
    }

    fn take_bins(&mut self) -> Vec<Vec<u8>> {
        self.frames.as_ref().map(Frames::take).unwrap_or_default()
    }
}

/// serve（`lensbench serve --http`）との運び: JSON はテキスト、写しはバイナリのフレーム。つながる前に送ったものは
/// つながってから送る。切れたら元のタブを閉じたのと同じ知らせ（`closed`）を受けたことにする
struct WsLink {
    ws: web_sys::WebSocket,
    inbox: Rc<RefCell<Vec<Value>>>,
    bins: Rc<RefCell<Vec<Vec<u8>>>>,
    queue: Rc<RefCell<Vec<String>>>,
    _on: [Closure<dyn FnMut(web_sys::MessageEvent)>; 1],
    _open: Closure<dyn FnMut()>,
    _close: Closure<dyn FnMut()>,
}

impl WsLink {
    fn new(ctx: &egui::Context, url: &str, sid: &str) -> Option<WsLink> {
        let ws = web_sys::WebSocket::new(url).ok()?;
        ws.set_binary_type(web_sys::BinaryType::Arraybuffer);
        let inbox: Rc<RefCell<Vec<Value>>> = Rc::default();
        let bins: Rc<RefCell<Vec<Vec<u8>>>> = Rc::default();
        let queue: Rc<RefCell<Vec<String>>> = Rc::default();
        let (i, b, c) = (inbox.clone(), bins.clone(), ctx.clone());
        let on = Closure::<dyn FnMut(_)>::new(move |e: web_sys::MessageEvent| {
            let d = e.data();
            if let Some(v) = d.as_string().and_then(|s| serde_json::from_str(&s).ok()) {
                i.borrow_mut().push(v);
            } else if d.is_instance_of::<js_sys::ArrayBuffer>() {
                b.borrow_mut().push(js_sys::Uint8Array::new(&d).to_vec());
            }
            c.request_repaint();
        });
        ws.set_onmessage(Some(on.as_ref().unchecked_ref()));
        let (w2, q) = (ws.clone(), queue.clone());
        let open = Closure::<dyn FnMut()>::new(move || {
            for m in q.borrow_mut().drain(..) {
                let _ = w2.send_with_str(&m);
            }
        });
        ws.set_onopen(Some(open.as_ref().unchecked_ref()));
        let (i, c, bye) = (
            inbox.clone(),
            ctx.clone(),
            json!({ "sid": sid, "closed": true }),
        );
        let close = Closure::<dyn FnMut()>::new(move || {
            i.borrow_mut().push(bye.clone());
            c.request_repaint();
        });
        ws.set_onclose(Some(close.as_ref().unchecked_ref()));
        Some(WsLink {
            ws,
            inbox,
            bins,
            queue,
            _on: [on],
            _open: open,
            _close: close,
        })
    }
}

impl Drop for WsLink {
    fn drop(&mut self) {
        self.ws.set_onmessage(None);
        self.ws.set_onopen(None);
        self.ws.set_onclose(None);
        let _ = self.ws.close();
    }
}

impl Link for WsLink {
    fn post(&self, v: &Value) {
        let s = v.to_string();
        if self.ws.ready_state() == web_sys::WebSocket::OPEN {
            let _ = self.ws.send_with_str(&s);
        } else if self.ws.ready_state() == web_sys::WebSocket::CONNECTING {
            self.queue.borrow_mut().push(s);
        }
    }

    fn take(&mut self) -> Vec<Value> {
        std::mem::take(&mut *self.inbox.borrow_mut())
    }

    fn take_bins(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut *self.bins.borrow_mut())
    }
}

// ---- 元のタブ

/// 元のタブで起きたこと
pub(crate) enum Ev {
    /// 子のタブを閉じた（ドックに戻す）
    Gone(u64),
    /// 別の窓のパネルが始まった（パネルの設定と写しを初めから送り直す）
    Hello(u64),
    /// 別の窓の解析のパネルが設定を変えた（[`crate::layout::Pane`] の JSON）
    Pane(u64, Value),
    /// 別の窓の解析のパネルが、写した文書を読めなかった（平たい系ファイルで送り直す）
    Flat(u64),
    /// 別の窓の解析のパネルに届いた写しが前のものと続かなかった（全部を送り直す）
    Resend(u64),
    /// 写しを持つ別の窓でした操作（[`crate::app`] の送る操作の JSON）
    Ops(u64, Vec<Value>),
    /// 写しを持つ別の窓に届いた組合せの写しが続かなかった（全部を送り直す）
    Recopy(u64),
    /// 写しを持つ別の窓で、ポインタを押しているか欄が入力を受けているか、その欄（元に戻す段の区切りに使う）
    Busy(u64, bool, Option<u64>),
}

impl Ev {
    /// どの窓（パネルの番号）から届いたか
    pub(crate) fn id(&self) -> u64 {
        match self {
            Ev::Gone(i) | Ev::Hello(i) | Ev::Flat(i) | Ev::Resend(i) | Ev::Recopy(i) => *i,
            Ev::Pane(i, _) | Ev::Ops(i, _) | Ev::Busy(i, ..) => *i,
        }
    }
}

struct Open {
    win: web_sys::Window,
    /// 最後に知らせが届いた時刻 [ms]（開いた時刻から）
    seen: f64,
}

/// 元のタブ: 別のタブに出したパネル
pub(crate) struct Tabs {
    chan: Option<Chan>,
    sid: String,
    open: HashMap<u64, Open>,
    /// 画面を送る相手の origin（自分と同じ）
    origin: String,
    /// 開けなかった（ポップアップを止められた）パネル。本体の中の窓にする
    pub blocked: std::collections::HashSet<u64>,
    /// 今でない文書の窓から届いたこと（その文書を裏で回すときに当てる）
    pub later: Vec<Ev>,
    /// 窓ごとに送った文書の名前（文書が 2 つ以上のとき、窓の題に出す）
    pub names: HashMap<u64, String>,
}

impl Tabs {
    pub(crate) fn new(ctx: &egui::Context) -> Tabs {
        let sid = format!("{:x}", (js_sys::Math::random() * 1e15) as u64);
        Tabs {
            chan: Chan::new(ctx, CHANNEL, Some(json!({ "sid": sid, "closed": true }))),
            sid,
            open: HashMap::new(),
            origin: origin().unwrap_or_default(),
            blocked: Default::default(),
            later: Vec::new(),
            names: HashMap::new(),
        }
    }

    pub(crate) fn is_open(&self, id: u64) -> bool {
        self.open.contains_key(&id)
    }

    /// パネル id の別の窓を前に出す（窓が無ければ false）
    pub(crate) fn focus(&self, id: u64) -> bool {
        let Some(o) = self.open.get(&id) else {
            return false;
        };
        let _ = o.win.focus();
        true
    }

    pub(crate) fn any_open(&self) -> bool {
        !self.open.is_empty()
    }

    /// パネル id を別の窓（ポップアップ）で開く（同じ窓のタブだと元のタブが裏に回り、ブラウザが元のタブの画面を
    /// 止めるため）。別の窓は元のタブの写しを持って自分で描く。ブラウザに止められたら false
    pub(crate) fn open(&mut self, id: u64, size: [f32; 2]) -> bool {
        if self.chan.is_none() || self.blocked.contains(&id) {
            return false;
        }
        let Some(w) = web_sys::window() else {
            return false;
        };
        let path = w.location().pathname().unwrap_or_default();
        let target = format!("lensbench-{}-{id}", self.sid);
        let url = format!("{path}?panel={id}&main={}", self.sid);
        let [w0, h0] = size;
        let features = format!("popup=yes,width={},height={}", w0.round(), h0.round());
        let r = w.open_with_url_and_target_and_features(&url, &target, &features);
        match r {
            Ok(Some(win)) => {
                self.open.insert(
                    id,
                    Open {
                        win,
                        seen: now_ms(),
                    },
                );
                true
            }
            _ => {
                self.blocked.insert(id);
                false
            }
        }
    }

    /// 子のタブから届いたこと（閉じたタブも）
    pub(crate) fn events(&mut self) -> Vec<Ev> {
        let mut out = Vec::new();
        if let Some(c) = &self.chan {
            for m in c.take() {
                if m["sid"].as_str() != Some(&self.sid) {
                    continue;
                }
                let Some(id) = m["from"].as_u64() else {
                    continue;
                };
                if !self.open.contains_key(&id) {
                    continue;
                }
                if let Some(o) = self.open.get_mut(&id) {
                    o.seen = now_ms();
                }
                if m["bye"].as_bool() == Some(true) {
                    out.push(Ev::Gone(id));
                    continue;
                }
                if m["hello"].as_bool() == Some(true) {
                    // 始まった: パネルの設定と写しを初めから送り直す
                    out.push(Ev::Hello(id));
                }
                if m["pane"].is_object() {
                    out.push(Ev::Pane(id, m["pane"].clone()));
                }
                if m["flat"].as_bool() == Some(true) {
                    out.push(Ev::Flat(id));
                }
                if m["resend"].as_bool() == Some(true) {
                    out.push(Ev::Resend(id));
                }
                if let Some(b) = m["busy"].as_bool() {
                    out.push(Ev::Busy(id, b, m["focus"].as_u64()));
                }
                if let Some(ops) = m["ops"].as_array() {
                    out.push(Ev::Ops(id, ops.clone()));
                }
                if m["recopy"].as_bool() == Some(true) {
                    out.push(Ev::Recopy(id));
                }
            }
        }
        for (id, o) in &self.open {
            // 別の窓（ポップアップ）は、開いた直後に closed が true を返すブラウザがあるので、少し前まで知らせが
            // 届いていれば閉じていないとみる（別の窓は 2 秒ごとに知らせる。閉じるときは bye も送る）
            let quiet = now_ms() - o.seen > 6000.0;
            if quiet
                && o.win.closed().unwrap_or(true)
                && !out.iter().any(|e| matches!(e, Ev::Gone(x) if x == id))
            {
                out.push(Ev::Gone(*id));
            }
        }
        for e in &out {
            if let Ev::Gone(id) = e {
                self.open.remove(id);
            }
        }
        out
    }

    /// 頭（印 magic）と中身を 1 つの JS のバッファに置き、別の窓 id に写さずに渡す（送った後このタブからは使えなくなる）
    fn post_bytes(&mut self, id: u64, magic: &[u8; 4], body: &[&[u8]]) {
        let Some(o) = self.open.get_mut(&id) else {
            return;
        };
        let head = frame_head(magic, &self.sid, id);
        let n = head.len() + body.iter().map(|b| b.len()).sum::<usize>();
        let a = js_sys::Uint8Array::new_with_length(n as u32);
        let mut at = 0;
        for b in std::iter::once(&head[..]).chain(body.iter().copied()) {
            a.subarray(at as u32, (at + b.len()) as u32).copy_from(b);
            at += b.len();
        }
        let buf = a.buffer();
        let _ = o
            .win
            .post_message_with_transfer(&buf, &self.origin, &js_sys::Array::of1(&buf));
    }

    /// 解析のパネルの別の窓に、系の写しを送る（how は読み方と変更の JSON、bytes は読むファイルの中身）
    pub(crate) fn send_doc(&mut self, id: u64, how: &Value, bytes: &[u8]) {
        let j = how.to_string();
        let n = (j.len() as u32).to_le_bytes();
        self.post_bytes(id, DOC, &[&n, j.as_bytes(), bytes]);
    }

    /// 写しを持つ別の窓に、組合せ・履歴の写し（`{combo}`・`{hist}` の JSON）を送る
    pub(crate) fn send_copy(&mut self, id: u64, v: &Value) {
        self.post_bytes(id, COPY, &[v.to_string().as_bytes()]);
    }

    /// 解析のパネルの別の窓に、パネル（[`crate::layout::Pane`] の JSON）を送る
    pub(crate) fn send_pane(&mut self, id: u64, pane: &Value) {
        if let Some(c) = &self.chan {
            c.post(&json!({ "sid": self.sid, "to": id, "pane": pane }));
        }
    }

    /// keep に無いパネルのタブを閉じる（並びを呼び出して窓のパネルが無くなったときなど）
    pub(crate) fn retain(&mut self, keep: &[u64]) {
        // 本体に戻したパネルは、次に出すときまたブラウザの窓を試す
        self.blocked.retain(|id| keep.contains(id));
        self.open.retain(|id, o| {
            let k = keep.contains(id);
            if !k {
                let _ = o.win.close();
            }
            k
        });
    }
}

/// この窓を閉じる（元のタブに戻す）
pub(crate) fn close_this() {
    if let Some(w) = web_sys::window() {
        let _ = w.close();
    }
}

/// ブラウザのタブの題
pub(crate) fn set_title(t: &str) {
    if let Some(d) = web_sys::window().and_then(|w| w.document()) {
        d.set_title(t);
    }
}

// ---- 解析のパネル: 別の窓が自分で計算する

/// 別の窓（解析のパネル）に元のタブから届いたもの
pub(crate) enum CalcEv {
    /// パネル（[`crate::layout::Pane`] の JSON）
    Pane(Value),
    /// 系の写し（読み方と変更の JSON、読むファイルの中身）
    Doc(Value, Vec<u8>),
    /// 組合せ・履歴の写し（`{combo}`・`{hist}` の JSON）
    Copy(Value),
}

/// 別の窓（解析のパネル）: 元のタブから系とパネルの設定を受ける口。計算と描くのは画面（`App`）が自分で
pub(crate) struct Calc {
    /// 元のタブとの運び（無ければ何も受けず送らない）
    link: Option<Box<dyn Link>>,
    pub id: u64,
    sid: String,
    /// 元のタブを閉じた
    pub closed: bool,
    /// 最後に知らせを送った時刻 [ms]
    hello: f64,
    /// 最後に受けた・送ったパネル（変えたときだけ元のタブへ送る）
    pane: Option<Value>,
    /// ブラウザのタブの題に出したパネルの名前
    title: String,
    /// 元のタブで出した文書の名前（文書が 2 つ以上のときだけ届く。題に添える）
    pub doc_name: String,
    /// 最後に送った、ポインタを押しているか・入力を受けている欄
    busy: (bool, Option<u64>),
    /// 長い計算が走っている（知らせを 0.2 秒ごとにし、元のタブに進み具合を送らせる）
    pub fast: bool,
}

impl Calc {
    pub(crate) fn new(ctx: &egui::Context, id: u64, sid: String) -> Calc {
        // serve が配ったページなら serve の WebSocket、ほかは同じブラウザの元のタブ
        let link: Option<Box<dyn Link>> = match embed_of_location() {
            Some((url, _)) => WsLink::new(ctx, &url, &sid).map(|l| Box::new(l) as Box<dyn Link>),
            None => Broadcast::new(ctx, json!({ "sid": sid, "from": id, "bye": true }))
                .map(|l| Box::new(l) as Box<dyn Link>),
        };
        Calc {
            link,
            id,
            sid,
            closed: false,
            hello: f64::NEG_INFINITY,
            pane: None,
            title: String::new(),
            doc_name: String::new(),
            busy: (false, None),
            fast: false,
        }
    }

    /// ブラウザのタブの題をパネルの名前 t に（変わったときだけ。文書の名前が届いていれば添える）
    pub(crate) fn set_title(&mut self, t: &str) {
        let t = if self.doc_name.is_empty() {
            t.to_string()
        } else {
            format!("{t} — {}", self.doc_name)
        };
        if t != self.title {
            set_title(&format!("lensbench — {t}"));
            self.title = t;
        }
    }

    /// 元のタブから届いたもの。パネルが届くまでは 1 秒ごとに hello、届いた後は 2 秒ごとに知らせる
    /// （元のタブは知らせが途切れると窓を閉じたとみる）
    pub(crate) fn events(&mut self, ctx: &egui::Context) -> Vec<CalcEv> {
        let mut out = Vec::new();
        let Some(c) = self.link.as_mut() else {
            return out;
        };
        for b in c.take_bins() {
            if let Some((sid, to, rest)) = split_head(COPY, &b) {
                if sid == self.sid && to == self.id {
                    if let Ok(v) = serde_json::from_slice::<Value>(rest) {
                        out.push(CalcEv::Copy(v));
                    }
                }
                continue;
            }
            let Some((sid, to, rest)) = split_head(DOC, &b) else {
                continue;
            };
            if sid != self.sid || to != self.id || rest.len() < 4 {
                continue;
            }
            let n = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
            let Some(how) = rest
                .get(4..4 + n)
                .and_then(|j| serde_json::from_slice::<Value>(j).ok())
            else {
                continue;
            };
            out.push(CalcEv::Doc(how, rest[4 + n..].to_vec()));
        }
        for m in c.take() {
            if m["sid"].as_str() != Some(&self.sid) {
                continue;
            }
            if m["closed"].as_bool() == Some(true) {
                self.closed = true;
            } else if m["to"].as_u64() == Some(self.id) && m["pane"].is_object() {
                self.pane = Some(m["pane"].clone());
                out.push(CalcEv::Pane(m["pane"].clone()));
            }
        }
        let t = now_ms();
        let every = match (self.pane.is_none(), self.fast) {
            (true, _) => 1000.0,
            (false, true) => 200.0,
            (false, false) => 2000.0,
        };
        if !self.closed && t - self.hello >= every {
            self.hello = t;
            let mut m = json!({ "sid": self.sid, "from": self.id });
            if self.pane.is_none() {
                m["hello"] = true.into();
            }
            c.post(&m);
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(every / 1e3));
        out
    }

    /// 写した文書を読めなかったと元のタブへ知らせる（平たい系ファイルで送り直してもらう）
    pub(crate) fn ask_flat(&self) {
        if let Some(c) = &self.link {
            c.post(&json!({ "sid": self.sid, "from": self.id, "flat": true }));
        }
    }

    /// 届いた写しが前のものと続かなかったと元のタブへ知らせる（全部を送り直してもらう）
    pub(crate) fn ask_resend(&self) {
        if let Some(c) = &self.link {
            c.post(&json!({ "sid": self.sid, "from": self.id, "resend": true }));
        }
    }

    /// 窓でした操作を元のタブへ送る（元のタブが当てる）。busy はポインタを押しているか欄が入力を受けているか、focus は
    /// その欄（元のタブは、窓の欄を離れるまでの書き換えを 1 段の元に戻すにまとめる）。操作が無くても、busy・focus が
    /// 変わったら送る
    pub(crate) fn send_ops(&mut self, ops: Vec<Value>, busy: bool, focus: Option<u64>) {
        if self.closed || (ops.is_empty() && self.busy == (busy, focus)) {
            return;
        }
        self.busy = (busy, focus);
        let mut m = json!({ "sid": self.sid, "from": self.id, "busy": busy, "focus": focus });
        if !ops.is_empty() {
            m["ops"] = ops.into();
        }
        if let Some(c) = &self.link {
            c.post(&m);
        }
    }

    /// 届いた組合せの写しが前のものと続かなかったと元のタブへ知らせる（全部を送り直してもらう）
    pub(crate) fn ask_recopy(&self) {
        if let Some(c) = &self.link {
            c.post(&json!({ "sid": self.sid, "from": self.id, "recopy": true }));
        }
    }

    /// パネル（[`crate::layout::Pane`] の JSON）を変えたら元のタブへ送る（元のタブに戻したときに同じ設定にする）
    pub(crate) fn send_pane(&mut self, pane: Value) {
        if self.pane.as_ref() == Some(&pane) || self.closed {
            return;
        }
        if let Some(c) = &self.link {
            c.post(&json!({ "sid": self.sid, "from": self.id, "pane": pane }));
        }
        self.pane = Some(pane);
    }
}
