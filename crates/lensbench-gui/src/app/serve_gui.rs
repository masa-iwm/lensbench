//! serve --gui の窓: 同じプロセスの serve の `gui_open` を受けて窓を前に出し、頼まれた文書のタブとパネルを出す。
//! serve の文書の表（`doc_open`・`doc_close`）にタブが追う（app.rs から分けた）

use super::*;
use lensbench_engine::serve::docs::{table, DEFAULT_DOC};
use std::sync::Mutex;

/// `gui_open` で頼まれた文書（None は今のタブ）とパネル（None は窓だけ）と、解析の設定を与えたか。serve のスレッドが積み、
/// 画面のスレッドが毎フレーム出す
#[allow(clippy::type_complexity)]
static ASKS: Mutex<Vec<(Option<String>, Option<Kind>, bool)>> = Mutex::new(Vec::new());

/// 窓の中から `gui_open` と同じ頼みを積む（スクリプトの結果の「Systems」で系を開き直して、解析のパネルも出すとき）
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn ask_panel(k: Kind, set: bool) {
    ASKS.lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((None, Some(k), set));
}

/// serve --gui の窓が追う serve の文書の表
#[derive(Default)]
pub(super) struct Served {
    /// 最後に見た表の版（None はまだ見ていない）
    rev: Option<u64>,
    /// タブを出した serve の文書（利用者がタブを閉じた文書は、表が変わっても出し直さない。`gui_open` の doc で出す）
    shown: Vec<String>,
}

/// `gui_open` の params の `doc`（省略・null は今のタブ。"default" は既定の文書。無い文書は serve の文書の表が誤りにする）
fn doc_of(p: &Value) -> Result<Option<String>, lensbench_engine::GuiErr> {
    match p.get("doc") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(d)) => Ok(Some(d.clone())),
        Some(_) => Err(lensbench_engine::GuiErr::Params(
            "doc must be a string (the id from doc_open)".into(),
        )),
    }
}

/// 場の版を見る間隔（serve の外からの変更を窓に出すまでの遅れ）
const REV_POLL_MS: u64 = 50;

/// `gui_open` の params の `panel` と `params`（解析のパネルの設定。true は設定を与えた）を読む（panel の省略・null は窓だけ）
pub(super) fn ask_of(p: &Value) -> Result<(Option<Kind>, bool), lensbench_engine::GuiErr> {
    use lensbench_engine::GuiErr;
    let mut k = panel_of(p)?;
    match (p.get("params"), &mut k) {
        (None | Some(Value::Null), _) => Ok((k, false)),
        (Some(Value::Object(m)), Some(Kind::Analysis(cfg))) => {
            crate::layout::set_params(cfg, m);
            Ok((k, true))
        }
        (Some(Value::Object(_)), _) => Err(GuiErr::Params(
            "params needs panel to be an analysis (the settings of its panel)".into(),
        )),
        (Some(_), _) => Err(GuiErr::Params("params must be an object".into())),
    }
}

/// `gui_open` の params の `panel` を読む（省略・null は窓だけ）
fn panel_of(p: &Value) -> Result<Option<Kind>, lensbench_engine::GuiErr> {
    use lensbench_engine::GuiErr;
    match p.get("panel") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(n)) => crate::layout::panel_kind(n).map(Some).ok_or_else(|| {
            let names: Vec<&str> = crate::layout::TOOLS.iter().map(|t| t.name).collect();
            GuiErr::Params(format!(
                "no panel {n:?} (one of {}, or the name of an analysis such as spot)",
                names.join(", ")
            ))
        }),
        Some(_) => Err(GuiErr::Params("panel must be a string".into())),
    }
}

impl App {
    /// serve の `gui_open` を受ける（serve --gui の窓のとき、作ったときに 1 度）
    pub(super) fn accept_gui_open(ctx: &egui::Context, engine: &crate::worker::Engine) {
        let c = ctx.clone();
        engine.set_gui(Some(Box::new(move |p: &Value| {
            let (k, set) = ask_of(p)?;
            let ask = (doc_of(p)?, k, set);
            ASKS.lock().unwrap_or_else(|e| e.into_inner()).push(ask);
            c.request_repaint();
            Ok(json!(true))
        })));
        Self::wake_on_rev(ctx, engine.clone());
        Self::wake_on_table(ctx);
    }

    /// serve の文書の表が変わったか、表の文書の版が進んだら画面を起こす（タブを足す・閉じる・裏の文書が追う）
    fn wake_on_table(ctx: &egui::Context) {
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let key = || {
                let t = table()?;
                let revs: u64 = t.list().iter().map(|(_, s)| s.rev()).sum();
                Some((t.rev(), revs))
            };
            let mut seen = key();
            loop {
                std::thread::sleep(std::time::Duration::from_millis(REV_POLL_MS));
                let k = key();
                if k != seen {
                    seen = k;
                    ctx.request_repaint();
                }
            }
        });
    }

    /// serve の文書の表にタブを合わせる: 開いた文書はタブを足してそのシステムを開き、閉じた文書はタブを閉じる
    pub(super) fn sync_served(&mut self, ctx: &egui::Context) {
        let (Some(s), Some(t)) = (self.served.as_mut(), table()) else {
            return;
        };
        if s.rev == Some(t.rev()) {
            return;
        }
        s.rev = Some(t.rev());
        let list = t.list();
        let tabs: Vec<(u64, String)> = std::iter::once(&self.c.d)
            .chain(&self.c.others)
            .filter_map(|d| Some((d.id, d.serve_id.clone()?)))
            .collect();
        let gone: Vec<u64> = tabs
            .iter()
            .filter(|(_, sid)| sid != DEFAULT_DOC && !list.iter().any(|(i, _)| i == sid))
            .map(|x| x.0)
            .collect();
        let add: Vec<_> = list
            .into_iter()
            .filter(|(i, _)| !s.shown.contains(i))
            .collect();
        if gone.is_empty() && add.is_empty() {
            return;
        }
        self.dispatch_queued(ctx);
        self.flush_fx(ctx);
        for id in gone {
            self.c.close_doc_now(id);
        }
        for (sid, sess) in add {
            self.open_served(ctx, sid, sess);
        }
    }

    /// serve の文書 sid（場 sess）のタブを足して今のタブにし、場のシステムを開く
    fn open_served(&mut self, ctx: &egui::Context, sid: String, sess: crate::worker::Engine) {
        let file = sess.file();
        self.c.add_doc_on(Session::default(), Some(sess));
        if let Some(s) = self.served.as_mut() {
            s.shown.retain(|x| *x != sid);
            s.shown.push(sid.clone());
        }
        self.c.d.serve_id = Some(sid);
        if let Some(f) = file {
            self.c.open_here = true;
            self.c.msgs.push(Msg::OpenFile(f));
        }
        // 足したタブの中で当て終える（続けて別のタブを足しても、そちらに当てない）
        self.dispatch_queued(ctx);
        self.flush_fx(ctx);
    }

    /// `gui_open` の doc: その serve の文書のタブを今のタブにする（閉じていれば出し直す）
    fn serve_doc_tab(&mut self, ctx: &egui::Context, sid: &str) {
        self.sync_served(ctx);
        let found = std::iter::once(&self.c.d)
            .chain(&self.c.others)
            .find(|d| d.serve_id.as_deref() == Some(sid))
            .map(|d| d.id);
        match found {
            Some(id) if id == self.c.d.id => {}
            Some(id) => {
                self.dispatch_queued(ctx);
                self.flush_fx(ctx);
                self.c.switch_doc(id);
            }
            None => {
                let sess = match sid {
                    DEFAULT_DOC => Some(lensbench_engine::global().clone()),
                    _ => table().and_then(|t| t.get(Some(sid)).ok()),
                };
                if let Some(sess) = sess {
                    self.dispatch_queued(ctx);
                    self.flush_fx(ctx);
                    self.open_served(ctx, sid.to_string(), sess);
                }
            }
        }
    }

    /// serve の外（set・edit・doc_edit・undo など）で場の版が進んだら画面を起こす（追うのは画面ごとの
    /// follow_serve。入力の無い窓は次の画面まで追わない）
    pub(super) fn wake_on_rev(ctx: &egui::Context, sess: crate::worker::Engine) {
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut seen = sess.rev();
            loop {
                std::thread::sleep(std::time::Duration::from_millis(REV_POLL_MS));
                let r = sess.rev();
                if r != seen {
                    seen = r;
                    ctx.request_repaint();
                }
            }
        });
    }

    /// serve の文書の表にタブを合わせ、頼まれた `gui_open` を当てる: 窓を前に出し、doc の文書のタブにし、パネルを出す
    /// （1 枚だけのパネルはあれば表に、解析は同じ解析のパネルがあればそれを、無ければ足す）
    pub(super) fn serve_asks(&mut self, ctx: &egui::Context) {
        if self.c.p.scripts.take_hosted() {
            self.serve_for_scripts(ctx);
        }
        self.sync_served(ctx);
        let asks = std::mem::take(&mut *ASKS.lock().unwrap_or_else(|e| e.into_inner()));
        if asks.is_empty() {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        for (doc, k, set) in asks {
            if let Some(d) = doc {
                self.serve_doc_tab(ctx, &d);
            }
            let Some(k) = k else { continue };
            let open = match &k {
                Kind::Analysis(a) => {
                    self.pane_of(|x| matches!(x, Kind::Analysis(b) if b.cmd == a.cmd))
                }
                _ => None,
            };
            match (open, k) {
                // 設定を与えた解析は、同じ解析のパネルの設定を置き換えて計算し直す（見せ方・図の見方は残す）
                (Some(id), Kind::Analysis(a)) if set => {
                    for p in self.c.d.lay.areas.tabs_mut() {
                        if let (true, Kind::Analysis(cfg)) = (p.id == id, &mut p.kind) {
                            cfg.pin = a.pin;
                            cfg.args = a.args.clone();
                            cfg.extra = a.extra.clone();
                            cfg.sensor.clear();
                        }
                    }
                    // 与えた設定が見えるように右の設定に出す
                    let card = lensbench_docedit::selection::Pick::Card(id);
                    self.update_state(Msg::Pick(card));
                    self.focus(id);
                    self.update_state(Msg::Analyze(id));
                }
                (Some(id), _) => self.focus(id),
                (None, k @ Kind::Analysis(_)) => self.update_state(Msg::Add(k)),
                (None, k) => self.update_state(Msg::FocusKind(k)),
            }
        }
    }

    /// スクリプトのパネルが窓の待ち受けを始めた（ふつうに起こした GUI）: serve --gui の窓と同じく、serve の文書の表と
    /// `gui_open` を追い始める。共通の場の文書が serve の既定の文書
    fn serve_for_scripts(&mut self, ctx: &egui::Context) {
        if self.served.is_some() {
            return;
        }
        let g = lensbench_engine::global();
        Self::accept_gui_open(ctx, g);
        self.served = Some(Default::default());
        for d in std::iter::once(&mut self.c.d).chain(self.c.others.iter_mut()) {
            if std::sync::Arc::ptr_eq(d.worker.engine(), g) {
                d.serve_id = Some(DEFAULT_DOC.into());
            }
        }
    }
}
