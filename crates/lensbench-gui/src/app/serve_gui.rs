//! serve --gui の窓: 同じプロセスの serve の `gui_open` を受けて窓を前に出し、頼まれたパネルを出す（app.rs から分けた）

use super::*;
use std::sync::Mutex;

/// `gui_open` で頼まれたパネル（None は窓だけ）。serve のスレッドが積み、画面のスレッドが毎フレーム出す
static ASKS: Mutex<Vec<Option<Kind>>> = Mutex::new(Vec::new());

/// 場の版を見る間隔（serve の外からの変更を窓に出すまでの遅れ）
const REV_POLL_MS: u64 = 50;

/// `gui_open` の params の `panel` を読む（省略・null は窓だけ）
pub(super) fn ask_of(p: &Value) -> Result<Option<Kind>, lensbench_engine::GuiErr> {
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
    pub(super) fn accept_gui_open(ctx: &egui::Context) {
        let c = ctx.clone();
        lensbench_engine::session::global().set_gui(Some(Box::new(move |p: &Value| {
            let ask = ask_of(p)?;
            ASKS.lock().unwrap_or_else(|e| e.into_inner()).push(ask);
            c.request_repaint();
            Ok(json!(true))
        })));
        Self::wake_on_rev(ctx);
    }

    /// serve の外（set・edit・combo_edit・undo など）で場の版が進んだら画面を起こす（追うのは画面ごとの
    /// follow_serve。入力の無い窓は次の画面まで追わない）
    pub(super) fn wake_on_rev(ctx: &egui::Context) {
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let sess = lensbench_engine::session::global();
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

    /// 頼まれた `gui_open` を当てる: 窓を前に出し、パネルを出す（1 枚だけのパネルはあれば表に、解析は同じ解析の
    /// パネルがあればそれを、無ければ足す）
    pub(super) fn serve_asks(&mut self, ctx: &egui::Context) {
        let asks = std::mem::take(&mut *ASKS.lock().unwrap_or_else(|e| e.into_inner()));
        if asks.is_empty() {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        for k in asks.into_iter().flatten() {
            let open = match &k {
                Kind::Analysis(a) => {
                    self.pane_of(|x| matches!(x, Kind::Analysis(b) if b.cmd == a.cmd))
                }
                _ => None,
            };
            match (open, k) {
                (Some(id), _) => self.focus(id),
                (None, k @ Kind::Analysis(_)) => self.update_state(Msg::Add(k)),
                (None, k) => self.update_state(Msg::FocusKind(k)),
            }
        }
    }
}
