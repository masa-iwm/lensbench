//! Web 版: 解析のパネルを出した別の窓が自分で計算する（[`crate::web_tabs::Calc`]）。元のタブは系の写し（[`PopupDoc`]）を
//! 送り、別の窓はそれを読んで自分の計算の Web Worker で解析を回す。元のタブが裏に回ってブラウザに止められても、
//! 別の窓の解析は動く。
//!
//! 写しは、元のタブが読んだ文書（ファイルの中身と load の引数）。別の窓は同じに読むので、文書の読み方が要る解析（2 つの状態・構成・経路を重ねる interference
//! など）も元のタブと同じに動く。読んだ文書が分からない（読む前の系へ戻した）ときと、別の窓が写しを読めなかった
//! ときは、serve の save で書き出した平たい系ファイルを送る（膜のファイルは付かない）。

use super::*;

/// 元のタブ: 別の窓に写す系
#[derive(Default)]
pub(super) struct PopupDoc {
    /// 読んだ文書（None は文書が分からない: 平たい系ファイルで送る）
    base: Option<Base>,
    /// 平たい系ファイルの書き出しを頼んだときの系の世代（[`Core::sys_gen`]）
    asked: Option<u64>,
    /// 書き出した平たい系ファイルの世代と中身
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    flat: Option<(u64, std::sync::Arc<Vec<u8>>)>,
    /// 別の窓ごとに、送った系の世代
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    sent: HashMap<u64, u64>,
    /// 別の窓: 今の写しを読み始めたときの計算の世代。これ以前に出した要求（前の写し）の誤りは数えない
    since: u64,
    /// 写した文書を読めなかった別の窓（平たい系ファイルで送る）
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    flat_only: std::collections::HashSet<u64>,
    /// 別の窓: 系を変える要求が通らなかった（写しを読めなかったと元のタブへ知らせる）
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    failed: bool,
    /// 今の系は「更新」で読んだ（別の窓でも古い結果を計算し直す）
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(super) renew: bool,
    /// 文書のパネルの別の窓に写す組合せ・見え方（[`super::copy_panel`]）
    pub(super) copies: super::copy_panel::Copies,
}

/// 読んだ文書
struct Base {
    /// load の引数（file はファイルのパス）
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    load: Value,
    /// 読んだときのファイルの中身
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    bytes: std::sync::Arc<Vec<u8>>,
}

/// 平たい系ファイルを置くパス（元のタブ・別の窓とも置き場の中）
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn flat_path() -> PathBuf {
    lensbench_core::vfs::temp_dir().join("popup-doc.json")
}

/// `serve --http` が送った系の写し（how に `files: [[相対パス, バイト数], ...]`、bytes はその順につないだもの）: ファイルを
/// 一時フォルダの下の serve/ に置き、読み方の相対パス（file・glass_dirs）をそこからにして、最初のファイルの中身を返す。
/// files が無ければ（元のタブからの写し）そのまま
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn serve_files(how: &Value, bytes: Vec<u8>) -> Result<(Value, Vec<u8>), String> {
    let Some(files) = how["files"].as_array() else {
        return Ok((how.clone(), bytes));
    };
    let base = lensbench_core::vfs::temp_dir().join("serve");
    let under = |p: &str| -> Result<PathBuf, String> {
        let rel = std::path::Path::new(p);
        if rel
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
        {
            Ok(base.join(rel))
        } else {
            Err(format!("bad path in the copy: {p}"))
        }
    };
    let mut at = 0;
    let mut first = None;
    for f in files {
        let (Some(name), Some(n)) = (f[0].as_str(), f[1].as_u64()) else {
            return Err("bad file list in the copy".into());
        };
        let body = bytes
            .get(at..at + n as usize)
            .ok_or("the copy is shorter than its file list")?;
        at += n as usize;
        let p = under(name)?;
        if lensbench_core::vfs::read(&p).ok().as_deref() != Some(body) {
            lensbench_core::vfs::write(&p, body).map_err(|e| format!("{}: {e}", p.display()))?;
        }
        first.get_or_insert_with(|| body.to_vec());
    }
    let mut how = how.clone();
    let load = &mut how["load"];
    if let Some(f) = load["file"].as_str() {
        load["file"] = under(f)?.display().to_string().into();
    }
    if let Some(ds) = load["glass_dirs"].as_array_mut() {
        for d in ds {
            if let Some(s) = d.as_str() {
                *d = under(s)?.display().to_string().into();
            }
        }
    }
    Ok((how, first.unwrap_or_default()))
}

/// 写しの要求（serde の形の method と params）を型の要求に戻す
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn wire_call(method: &str, params: &Value) -> Option<Call> {
    serde_json::from_value(json!({ "method": method, "params": params })).ok()
}

/// 別の窓に送る load の引数に、動き・絞りの位置 at を入れる（受けた窓が [`wire_call`] で [`Call`] に戻せる形。serve の `at` の形ではない）
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn load_at(mut load: Value, at: &[lensbench_project::motions::MotionPos]) -> Value {
    load["at"] = json!(at);
    load
}

impl PopupDoc {
    /// 平たい系ファイルの書き出しの返事（[`Tag::PopupDoc`]）。読めなければ持たない（系が変わったら頼み直す）
    pub(super) fn take(&mut self, d: Done) {
        let Some(gen) = self.asked else {
            return;
        };
        let path = match &d.replies[0].call {
            Call::Save { path } => Some(path),
            _ => None,
        };
        let (_, _, r) = d.first();
        let b = r
            .ok()
            .and(path)
            .and_then(|p| lensbench_core::vfs::read(p).ok());
        if let Some(b) = b {
            self.flat = Some((gen, std::sync::Arc::new(b)));
        }
    }

    /// 読み込みの返事（[`Core::take`]、誤りでないもの）: 読んだ文書を覚える
    pub(super) fn track(&mut self, d: &Done) {
        let c = &d.replies[0].call;
        let Call::Load(l) = c else {
            return;
        };
        // 写しは要求の serde の形の params（別の窓は [`wire_call`] で型の要求に戻す）
        let load = serde_json::to_value(c)
            .map(|v| v["params"].clone())
            .unwrap_or_default();
        // 読んだときの中身（組合せの作り直しは同じパスに書き直すので、読んだときに持つ）
        let bytes = lensbench_core::vfs::read(&l.file).ok();
        self.base = bytes.map(|b| Base {
            load,
            bytes: std::sync::Arc::new(b),
        });
    }

    /// 別の窓: 系を変える要求が通らなかった（gen はその要求を出したときの計算の世代）。今の写しを読み始める前に
    /// 出した要求（前の写しの途中の呼び出し）の誤りは数えない
    pub(super) fn failed(&mut self, gen: u64) {
        if gen > self.since {
            self.failed = true;
        }
    }
}

impl App {
    /// パネル id はブラウザの別の窓に出したパネルか（Web 版だけ。元のタブはそのパネルを描かず、解析も回さない）
    pub(super) fn calc_window(&self, id: u64) -> bool {
        #[cfg(target_arch = "wasm32")]
        return self.tabs.as_ref().is_some_and(|t| t.is_open(id));
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = id;
            false
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl Core {
    /// 元のタブ: 解析のパネルの別の窓 ids に今の系を送る（まだその世代を受けていない窓に）。文書が分からないか、
    /// 文書を読めなかった窓には、計算が空いてから書き出した平たい系ファイルを送る
    pub(super) fn send_popup_doc(&mut self, t: &mut crate::web_tabs::Tabs, ids: &[u64]) {
        // 動き・絞りのスライダーの位置（写しも同じ位置で計算する）
        let at = self.d.pos.at.held_list();
        let gen = self.d.sys_gen;
        let pd = &mut self.d.popup_doc;
        pd.sent.retain(|id, _| ids.contains(id));
        pd.flat_only.retain(|id| ids.contains(id));
        if ids.is_empty() || self.d.core.loc.file.is_none() {
            return;
        }
        let todo: Vec<u64> = ids
            .iter()
            .copied()
            .filter(|id| pd.sent.get(id) != Some(&gen))
            .collect();
        let (flat, doc): (Vec<u64>, Vec<u64>) = todo
            .into_iter()
            .partition(|id| pd.base.is_none() || pd.flat_only.contains(id));
        for id in doc {
            let Some(b) = pd.base.as_ref() else {
                continue;
            };
            let load = load_at(b.load.clone(), &at);
            t.send_doc(id, &json!({ "load": load, "renew": pd.renew }), &b.bytes);
            pd.sent.insert(id, gen);
        }
        if flat.is_empty() {
            return;
        }
        let fresh = pd.flat.clone().filter(|(g, _)| *g == gen);
        let Some((_, bytes)) = fresh else {
            if self.d.popup_doc.asked != Some(gen) && !self.busy_core() {
                self.d.popup_doc.asked = Some(gen);
                let path = flat_path().display().to_string();
                self.call(Tag::PopupDoc, Call::Save { path: path.into() });
            }
            return;
        };
        let load = serde_json::to_value(Call::Load(Box::new(self.load_req(&flat_path()))))
            .map(|v| load_at(v["params"].clone(), &at))
            .unwrap_or_default();
        let how = json!({ "load": load, "flat": true, "renew": self.d.popup_doc.renew });
        for id in flat {
            t.send_doc(id, &how, &bytes);
            self.d.popup_doc.sent.insert(id, gen);
        }
    }

    /// 元のタブ: 別の窓 id が始まった（受けた系を持っていない）。次に系を送り直す
    pub(super) fn popup_restarted(&mut self, id: u64) {
        self.d.popup_doc.sent.remove(&id);
    }

    /// 元のタブ: 別の窓 id が写した文書を読めなかった。平たい系ファイルで送り直す
    pub(super) fn popup_wants_flat(&mut self, id: u64) {
        self.d.popup_doc.sent.remove(&id);
        self.d.popup_doc.flat_only.insert(id);
    }

    /// 別の窓: 元のタブの系の写しを読む（how は読み方、bytes は読むファイルの中身）。前の系の待っている解析は
    /// 要らない。段は積まない（元に戻すのは元のタブ）
    fn open_popup_doc(&mut self, how: &Value, bytes: Vec<u8>) {
        let (how, bytes) = match serve_files(how, bytes) {
            Ok(x) => x,
            Err(e) => {
                self.fail(e);
                return;
            }
        };
        let how = &how;
        let Some(Call::Load(l)) = wire_call("load", &how["load"]) else {
            return;
        };
        let file = l.file.clone();
        // 同じ中身なら書かない（ブラウザに残すファイルを書き直さない）
        if lensbench_core::vfs::read(&file).ok().as_deref() != Some(&bytes[..]) {
            if let Err(e) = lensbench_core::vfs::write(&file, bytes) {
                self.fail(format!("{}: {e}", file.display()));
                return;
            }
        }
        self.d.popup_doc.failed = false;
        self.d.popup_doc.since = self.d.lanes.main.gen();
        self.drop_queued();
        self.d.sys.loading = doc_core::Loading::Other;
        self.call(Tag::Load, Call::Load(l));
    }
}

#[cfg(target_arch = "wasm32")]
impl App {
    /// 別の窓（解析のパネル）として始める。パネルと系は元のタブから届く
    pub(super) fn start_calc(&mut self, ctx: &egui::Context, id: u64, sid: String) {
        self.calc = Some(crate::web_tabs::Calc::new(ctx, id, sid));
        self.c.d.popup_doc.copies.follower = true;
        self.c.d.lay.areas = Default::default();
        // serve が配った埋め込みで解析を URL で指定したら、パネルは元から届くのを待たずに作る
        if let Some((_, Some(cmd))) = crate::web_tabs::embed_of_location() {
            let kind = Kind::Analysis(crate::layout::AnaCfg::new(&cmd));
            self.c.d.lay.areas = crate::layout::Areas::one(Pane { id, kind });
            self.c.d.ask_rerun(Rerun::All);
        }
        self.c.d.lay.wins.clear();
        self.apply_dock_translations();
    }

    /// 別の窓（解析のパネル）の 1 画面: 元のタブから届いたものを入れ、計算の結果を受け、パネルを描く
    pub(super) fn calc_frame(&mut self, ui: &mut egui::Ui) {
        use crate::web_tabs::CalcEv;
        let ctx = &ui.ctx().clone();
        let Some(k) = self.calc.as_mut() else {
            return;
        };
        let mut flat = None;
        let mut recopy = false;
        let mut doc_name = None;
        for e in k.events(ctx) {
            match e {
                CalcEv::Pane(v) => {
                    if let Ok(p) = serde_json::from_value::<Pane>(v) {
                        self.c.d.lay.areas = crate::layout::Areas::one(p);
                        self.apply_dock_translations();
                        self.c.d.ask_rerun(Rerun::All);
                    }
                }
                CalcEv::Doc(how, b) => {
                    flat = Some(how["flat"].as_bool() == Some(true));
                    // 元のタブの「更新」で読み直した系
                    if how["renew"].as_bool() == Some(true) {
                        self.c.d.ask_renew();
                    }
                    self.c.open_popup_doc(&how, b);
                }
                CalcEv::Copy(v) => {
                    let c = &mut self.c;
                    if v["combo"].is_object() {
                        // 届いた組合せは本の窓の文書の写し: 写しに当て、文書ごと置き換える
                        if !c
                            .d
                            .popup_doc
                            .copies
                            .recv
                            .combo(&mut c.d.core.doc, &v["combo"])
                        {
                            recopy = true;
                        }
                    }
                    if let Ok(w) =
                        serde_json::from_value::<super::copy_panel::ViewCopy>(v["view"].clone())
                    {
                        w.apply(c);
                        c.d.popup_doc.copies.recv.view = Some(w);
                    }
                    if let Ok(a) =
                        serde_json::from_value::<super::copy_panel::GlassAsk>(v["glass"].clone())
                    {
                        c.take_glass(a);
                    }
                    // 長い計算のパネルの写し: パネルが届いてから当てる（パネルの設定と写しは別の運びで来るので、
                    // 写しが先に着くことがある）
                    if v["tool"].is_object() {
                        c.d.popup_doc
                            .copies
                            .recv
                            .tool
                            .pending
                            .push(v["tool"].clone());
                    }
                    // 元のタブの文書の名前（窓の題に添える）
                    if let Some(n) = v["doc_name"].as_str() {
                        doc_name = Some(n.to_string());
                    }
                }
            }
        }
        if let (Some(n), Some(k)) = (doc_name, self.calc.as_mut()) {
            k.doc_name = n;
        }
        if let Some(f) = flat {
            self.calc_flat = f;
        }
        // 長い計算のパネル: 設定（揃っている設定として覚える）と走り
        let kind0 = self.c.d.lay.areas.tabs().next().map(|p| p.kind.clone());
        if kind0.is_some_and(|k| super::tool_copy::is_tool(&k)) {
            let c = &mut self.c;
            for tool in std::mem::take(&mut c.d.popup_doc.copies.recv.tool.pending) {
                if tool["set"].is_object() {
                    c.d.p.set_tool_sets(&tool["set"]);
                    c.d.popup_doc.copies.recv.tool.set = Some(c.d.p.tool_sets());
                }
                if let Ok(r) =
                    serde_json::from_value::<super::tool_copy::ToolRun>(tool["run"].clone())
                {
                    c.d.p.set_tool_run(&r);
                    c.d.popup_doc.copies.recv.tool.progress = r.progress;
                }
            }
        }
        if let Some(k) = &self.calc {
            if recopy {
                k.ask_recopy();
            }
        }
        self.logic(ctx);
        // 写した文書を読めなかった（元のタブにしか無いファイルを指すなど）: 平たい系ファイルで送り直してもらう
        if std::mem::take(&mut self.c.d.popup_doc.failed) && !self.calc_flat {
            if let Some(k) = &self.calc {
                k.ask_flat();
            }
        }
        let kind = self.c.d.lay.areas.tabs().next().map(|p| p.kind.clone());
        // 解析のパネルは系の写しを、文書のパネルは組合せの写しを受けるまで待つ
        let waiting = match &kind {
            None => true,
            Some(k) if super::tool_copy::is_tool(k) => {
                self.c.d.popup_doc.copies.recv.tool.set.is_none()
                    || (super::copy_panel::needs_combo(k)
                        && !self.c.d.popup_doc.copies.recv.ready())
            }
            Some(k) if super::copy_panel::needs_combo(k) => !self.c.d.popup_doc.copies.recv.ready(),
            Some(_) => self.c.d.sys.summary.is_none(),
        };
        let closed = match &self.calc {
            Some(k) => k.closed,
            None => return,
        };
        // キーの操作（元に戻す・保存など）も元のタブへ送る（窓に落としたファイルは元のタブに無いので開かない）
        let keys: Vec<Msg> = super::frame::input_msgs(ctx)
            .into_iter()
            .filter(|m| !matches!(m, Msg::OpenFile(_)))
            .collect();
        let typing = super::frame::typing(ctx);
        let (now, held) = self.held_keys.pass(ctx, typing, keys);
        self.c.msgs.extend(now);
        let title = self
            .c
            .d
            .lay
            .areas
            .tabs()
            .next()
            .map(|p| p.title())
            .unwrap_or_default();
        egui::Panel::top("calc-bar").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&title).strong());
                // serve が配った窓（埋め込み）には戻す元のタブが無い
                let embed = crate::web_tabs::embed_of_location().is_some();
                if !embed && ui.small_button(tr("Back to the main tab")).clicked() {
                    crate::web_tabs::close_this();
                }
                if closed {
                    ui.label(
                        RichText::new(tr(if embed {
                            "The connection to lensbench serve was closed, so this panel no longer follows the system"
                        } else {
                            "The main tab was closed, so this panel no longer follows the system"
                        }))
                        .small()
                        .color(theme::warn(ui.visuals())),
                    );
                } else if self.calc_flat {
                    ui.label(
                        RichText::new(tr(
                            "Showing a copy without the original file, so states, beam paths and coating files are not available",
                        ))
                        .small()
                        .color(theme::warn(ui.visuals())),
                    );
                } else if self.c.d.status.error {
                    ui.label(
                        RichText::new(&self.c.d.status.text)
                            .small()
                            .color(theme::warn(ui.visuals())),
                    );
                }
            });
        });
        let c = &mut self.c;
        // ドックは今の文書が持つ。描く間だけ取り出す
        let mut areas = std::mem::take(&mut c.d.lay.areas);
        egui::CentralPanel::default().show(ui, |ui| {
            let pane = areas.tabs_mut().next();
            match pane {
                Some(p) if !waiting => c.pane_ui(ui, p),
                _ => {
                    ui.centered_and_justified(|ui| ui.label(tr("Waiting for the main tab…")));
                }
            }
        });
        c.d.lay.areas = areas;
        c.msgs.extend(held);
        if c.d.ask.is_some() {
            c.ask_ui(ctx);
        }
        // この窓で当てるのは文書を変えない操作だけ。文書を変える操作は元のタブへ送り、当てた結果が写しで戻る
        use super::copy_panel::{Fwd, ViewCopy};
        let mut fwd: Vec<Fwd> = Vec::new();
        // 長い計算のパネルの設定が変わった: 操作（「解く」など）より先に送る（元のタブは同じ設定で走らせる）
        if kind.as_ref().is_some_and(super::tool_copy::is_tool) {
            let now = self.c.d.p.tool_sets();
            fwd.extend(self.c.d.popup_doc.copies.recv.tool.changed(now));
        }
        fwd.extend(self.c.msgs.iter().filter_map(Fwd::from_msg));
        // カタログから足した玉の像面合わせの印・見え方（選んだ要素・今のセル・自動の作り直し）も元のタブへ
        if self.c.d.doc.refocus.take().is_some() {
            fwd.push(Fwd::Refocus);
        }
        let view = ViewCopy::of(&self.c);
        // 元のタブの見え方を受けてから（受ける前の窓の既定で元のタブの選択を消さない）
        if self
            .c
            .d
            .popup_doc
            .copies
            .recv
            .view
            .as_ref()
            .is_some_and(|v| *v != view)
        {
            self.c.d.popup_doc.copies.recv.view = Some(view.clone());
            fwd.push(Fwd::View { view });
        }
        let ops: Vec<Value> = fwd
            .into_iter()
            .filter_map(|f| serde_json::to_value(f).ok())
            .collect();
        let focus = super::frame::typing_in(ctx);
        let busy = ctx.input(|i| i.pointer.any_down()) || focus.is_some();
        if let Some(k) = self.calc.as_mut() {
            k.send_ops(ops, busy, focus.map(|f| f.value()));
        }
        self.c.msgs.retain(super::copy_panel::local);
        self.dispatch_queued(ctx);
        let pane = self
            .c
            .d
            .lay
            .areas
            .tabs()
            .next()
            .and_then(|p| serde_json::to_value(p).ok());
        if let (Some(k), Some(v)) = (self.calc.as_mut(), pane) {
            k.set_title(&title);
            k.send_pane(v);
            // 長い計算が走っている間は知らせを細かくし、元のタブに進み具合を送らせる（裏に回った元のタブも
            // 知らせを受けて動く）
            k.fast = kind.as_ref().is_some_and(super::tool_copy::is_tool)
                && self.c.d.p.runs.list().iter().any(|r| r.running());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_calls_come_back_typed() {
        let load = Call::Load(Box::new(lensbench_engine::LoadReq {
            file: "a.json".into(),
            ..Default::default()
        }));
        let p = serde_json::to_value(&load).unwrap()["params"].clone();
        assert_eq!(wire_call("load", &p), Some(load));
    }

    /// 別の窓に送る系に、元のタブが当てている動き・絞りの位置が付く（読めない形だと、窓は何も言わずに空のままになる）
    #[test]
    fn copied_loads_carry_the_position() {
        let load = Call::Load(Box::new(lensbench_engine::LoadReq {
            file: "a.json".into(),
            ..Default::default()
        }));
        let p = serde_json::to_value(&load).unwrap()["params"].clone();
        let mut pos = lensbench_gui_model::position::Positions::default();
        for at in [
            json!(null),
            json!({}),
            json!({ "iris": 5.6, "focus": null }),
        ] {
            pos.read(&json!({ "at": at }));
            let sent = load_at(p.clone(), &pos.held_list()).to_string();
            let sent: Value = serde_json::from_str(&sent).unwrap();
            let Some(Call::Load(l)) = wire_call("load", &sent) else {
                panic!("{at}: {sent}");
            };
            assert_eq!(l.at, Some(pos.held_list()));
            assert_eq!(pos.held_list().len(), at.as_object().map_or(0, |m| m.len()));
        }
    }

    /// 今の写しを読み始める前に出した要求（前の写し）の誤りでは、平たい系ファイルに落ちない
    #[test]
    fn errors_of_an_old_copy_are_not_counted() {
        let mut pd = PopupDoc {
            since: 10,
            ..Default::default()
        };
        pd.failed(9);
        pd.failed(10);
        assert!(!pd.failed);
        pd.failed(11);
        assert!(pd.failed);
    }
}
