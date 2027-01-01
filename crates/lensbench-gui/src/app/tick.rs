//! 毎フレームの描かない処理（結果の受け取り・解析の回し直し・系の作り直しなど）と、Web 版の別の窓のパネル（web_tabs）・元のタブが
//! 裏に回っている間の処理

use super::*;
use lensbench_gui_run::lanes::{Back, DraftBack};

#[path = "table_files.rs"]
mod table_files;

impl App {
    /// 閉じたカード・文書・消した実行の図の作り置き（テクスチャなど）を捨てる
    fn sweep_figures(&self, ctx: &egui::Context) {
        let docs = || std::iter::once(&self.c.d).chain(&self.c.others);
        let cards: std::collections::HashSet<u64> = docs().flat_map(|d| d.lay.ids()).collect();
        crate::card_memo::sweep(ctx, |id| {
            if let Some(k) = id.checked_sub(super::run_ana::RUN_ID) {
                let kind = RunKind::ALL.into_iter().find(|r| *r as u64 == k);
                return kind.is_some_and(|k| docs().any(|d| d.p.runs.shown(k).is_some()));
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Some((doc, run)) = super::script_results_ui::run_of(id) {
                return docs().any(|d| d.id == doc && d.p.runs.get(run).is_some());
            }
            cards.contains(&id)
        });
    }

    /// 毎フレームの描かない処理。画面を描く前に呼ぶ（[`eframe::App::update`]）。Web 版で元のタブが裏に
    /// 回っている間は [`App::background`] からも呼ぶ
    pub(super) fn logic(&mut self, ctx: &egui::Context) {
        self.sweep_figures(ctx);
        // ソルブ・ピックアップで厚みが決まる間隔は、図・要素の欄・システムの設定で変えない（レンズデータの表と同じ）
        let solved = self.c.solved_gaps();
        combo::solved_gap::store(ctx, solved.clone());
        self.c.d.p.combo_view.solved = solved;
        combo::moved::store(ctx, &self.c.d.pos.at);
        self.c.mech_check_tick(ctx);
        // Web 版: 選び終わったファイルを開く・書かれたファイルをダウンロードにする
        self.c.poll_open();
        self.c.poll_states();
        self.c.poll_replay();
        self.c.poll_saves();
        self.c.poll_adds();
        self.c.table_files();
        crate::files::flush_downloads();
        if crate::files::take_failed() {
            self.c.fail(tr("Could not open the file dialog (Linux needs zenity). You can also drop files onto the window"));
        }
        // Web 版: 読み込んだファイル・ユーザーカタログをブラウザに残す
        // 解析のパネルの別の窓は残さない（元のタブが同じ所に後から書いたものを、古い写しで戻さない）
        #[cfg(target_arch = "wasm32")]
        if self.calc.is_none() {
            let repaint = ctx.clone();
            crate::web_store::flush(move || repaint.request_repaint());
            self.c.kept_troubles = crate::web_store::troubles();
            if let Some(e) = crate::web_store::take_error() {
                self.c.fail(e);
            }
            // 端末をまたいで合わせる置き場（別の入口が決めたときだけ）
            crate::web_remote::tick();
            if let Some(r) = crate::web_remote::take_report() {
                if r.error {
                    self.c.fail(r.text);
                } else {
                    self.c.info(r.text);
                }
                if r.changed {
                    // 置き場から来たユーザーカタログを一覧に出す
                    let d = crate::web_store::USER_CATALOGS.to_string();
                    if lensbench_core::vfs::is_dir(&d) {
                        super::folders::add_dir(&mut self.c.s.lens_dirs, &d);
                    }
                    self.c.refresh_catalog();
                }
            }
            // Google Drive・OneDrive から開いたファイルに書いた分を送る
            crate::web_cloud::flush(ctx);
            while let Some(r) = crate::web_cloud::take_report() {
                if r.error {
                    self.c.fail(r.text);
                } else {
                    self.c.info(r.text);
                }
            }
        }
        // 替えた・足した文書のボードも、アプリのワークスペースに
        self.c.follow_space();
        if let Some(e) = self.c.sync_kept() {
            self.set_compare(Default::default());
            self.c.fail(e);
        }
        self.take_catalog();
        self.take_replies(ctx);
        // 文書の id・面の番号の付け替えをパネルの変数の名前に
        self.c.follow_names();
        #[cfg(not(target_arch = "wasm32"))]
        self.c.poll_script(ctx);
        self.c.follow_runs();
        self.c.take_run_settings();
        self.c.follow_cards();
        // Web 版の別の窓: 組合せは元のタブの写し。手直し・作り直し・焦点合わせは元のタブがする
        if self.c.d.popup_doc.copies.follower {
            self.c.d.doc.sync();
            return;
        }
        let mut focus = super::frame::typing_in(ctx);
        let mut busy = ctx.input(|i| i.pointer.any_down()) || focus.is_some();
        // Web 版: 写しを持つ別の窓で欄を書き換えている間も、元に戻す段を区切らない
        for (id, (b, f)) in &self.c.d.popup_doc.copies.busy {
            busy |= *b;
            if focus.is_none() {
                focus = f.map(|f| egui::Id::unique(("copy-window", *id, f)));
            }
        }
        // 消す操作（要素・状態・面の上書き）の後は、戻し方を状態の行に出す（確認の窓は出さない）
        if let Some(text) = self.c.d.lost_text() {
            self.c.info(text);
        }
        // 組合せの版をここで進める（以下と次の画面の「写しと同じか」は版で見る）
        self.c.d.doc.sync();
        self.c.auto_apply();
        // 最後に玉を足した組合せの系ができたら、像面を近軸の焦点へ
        if self.c.d.doc.refocus.is_some()
            && self.c.d.loc.file.is_some()
            && self.c.d.is_built()
            && !self.c.busy_short()
        {
            if let Some(how) = self.c.d.doc.refocus.take() {
                self.c.request_focus(how);
            }
        }
        // 貼り付けの残りがあれば、値まで当ててから段を区切る
        let wait = self.c.paste_tick() | self.c.refocusing();
        // 見るパラメータの値を書き終えるまでも区切らない（ドラッグの最後の値は、離した後に書くことがある）
        let hold = wait || self.c.setting();
        (self.c.d).track(busy, hold, focus.map(|f| f.value()));
        self.c.track_sets(busy, focus);
        // 像面合わせまで終わった: 部品がフォーカスを持ったままでも、ここで区切る
        self.c.d.track_wait(wait);
        self.c.send_undo();
        self.c.follow_serve();
        self.c.show_emptied();
        self.c.pos_follow_state();
        self.c.play_tick(ctx);
        self.c.auto_build();
        self.c.notices_tick();
        self.c.mark_outdated_runs();
        self.sync_stray(ctx);
        self.nsc_request(ctx);
        self.bs_at_request(ctx);
    }

    /// カタログと品の要求の返事を受け取り、溜まっている品の STEP の要求を出す
    fn take_catalog(&mut self) {
        while let Some(d) = self.c.catalog.poll() {
            // カタログの一覧は系の要求と同じに扱う（状態の行・失敗の表示も）
            if matches!(
                d.tag,
                Tag::Glasses | Tag::Lenses | Tag::UserCatalog(_) | Tag::CatalogFill
            ) {
                let b = &mut self.c.browser;
                // 後から別の並びで頼み直した一覧は、届いた順によらず最後に頼んだものだけを使う（届くまで読み込み中のまま）。
                // 順は、Web 版の画面が自分で取る一覧と Web Worker の間で入れ替わる
                if d.tag == Tag::Lenses
                    && d.replies.first().map(|r| &r.call) != b.lenses_asked.as_ref()
                {
                    continue;
                }
                // 失敗しても読み込み中は終わる
                let error = d.error().map(|(_, e)| e.message.clone());
                match d.tag {
                    Tag::Glasses => (b.glasses_pending, b.glasses_error) = (false, error),
                    Tag::Lenses => (b.lenses_pending, b.lenses_error) = (false, error),
                    _ => {}
                }
                self.c.take(d);
                continue;
            }
            match (&d.tag, d.first()) {
                (Tag::Folders(glass, lenses), Ok(v)) => self.c.take_folders(glass, lenses, v),
                (Tag::CadStep(key), r) => self.c.browser.cad.answered(key, r.map_err(|e| &**e)),
                (Tag::CatalogStep(f), r) => self.c.p.fill.stepped(f, r.map_err(|e| &**e)),
                // カタログの玉の断面（読めなければ空の図）
                // 頼んだ行の結果だけ受け取る（カタログを読み直す前に頼んだ分は捨てる）
                (Tag::LensPreview(i), r) if self.c.preview_req == Some(*i) => {
                    self.c.preview_req = None;
                    let mut data = r.ok().map(combo::LayoutData::parse).unwrap_or_default();
                    // 負の単レンズの断面は虚物体（前側焦点へ集まる光）。入る光を玉の前から描く
                    data.virtual_object_from_front();
                    self.c.browser.preview = Some((*i, data));
                }
                _ => {}
            }
        }
        // 品の STEP の取得と簡易外形との照合、未完の品を補う窓の STEP の測り（下書きの Worker の serve の口）
        for key in self.c.browser.cad.take_calls() {
            let p = lensbench_gui_model::catalog::cad::call_of(&key);
            self.c.draft(Tag::CadStep(key), p);
        }
        if let Some(f) = self.c.p.fill.take_step_call() {
            let p = lensbench_gui_model::catalog::fill::step_params(&f);
            self.c.draft(Tag::CatalogStep(f), p);
        }
    }

    /// 今の文書の順番待ちの返事を受け取り、系が変わった後の解析を回し、まとめた値の変更を送る（裏の文書も
    /// [`App::background_docs`] が今の文書にして呼ぶ）
    pub(super) fn take_replies(&mut self, ctx: &egui::Context) {
        let mut redo = Vec::new();
        while let Some(b) = self.c.d.lanes.poll() {
            match b {
                Back::Compare(d) => self.c.take_compare(d),
                Back::Take(d) => {
                    if let Tag::Analyze(id) = d.tag {
                        self.c.d.card_back(id);
                    }
                    self.c.take(d);
                }
                Back::Dropped(Tag::Analyze(id)) => {
                    self.c.d.card_back(id);
                    redo.push(id);
                }
                Back::Withdrawn(t) => {
                    if let Tag::Analyze(id) = t {
                        self.c.d.card_back(id);
                    }
                }
                // 窓が開いていれば次の描画で頼み直す
                Back::Dropped(Tag::FitCheck) => self.c.d.p.sys_tables.waves.check_rev = None,
                Back::Dropped(Tag::Notices) => self.c.d.sys.notices.skipped(),
                Back::Dropped(Tag::Coatings) => {
                    // 「システムの表のコーティングを写す」の一覧を待っている: 頼み直す（待ちの印が残らない）
                    let t = &mut self.c.d.p.sys_tables;
                    if t.open && t.list.is_none() {
                        t.want = true;
                    }
                }
                Back::Dropped(_) => {}
            }
        }
        self.sync_compares(ctx);
        // 系が変わって捨てた解析: 系の変更のあとにまとめて回し直す物のほかに、回し直さないパネル
        // （頼まれて回していたもの）だけ新しい系で頼み直す
        if !redo.is_empty() {
            redo.sort_unstable();
            redo.dedup();
            for (id, cfg) in self.analyses() {
                if redo.contains(&id) && !(cfg.live && self.c.s.auto_update) {
                    self.c.run(id, &cfg);
                }
            }
        }
        while let Some(b) = self.c.d.lanes.poll_draft() {
            let d = match b {
                // 図は返事を複製せずに受け取る（コピー用に持つ）
                DraftBack::Figure(v, typed) => {
                    self.c.put_layout(combo::LayoutAnswer::new(v, typed));
                    continue;
                }
                DraftBack::Other(d) => d,
            };
            match (&d.tag, d.first()) {
                // 読めないファイルは系の読み込みの方で誤りを出す
                (Tag::OpenDoc(f), r) => {
                    // 続けて別のファイルを開いたなら、その返事を待つ
                    self.c.d.reading.take_if(|r| r == f);
                    self.c.open_doc_peeked(f, r.ok());
                }
                (Tag::AddStates { tab, rev }, r) => {
                    self.c.take_states((*tab, *rev), r.map_err(|e| &**e));
                }
                _ => {}
            }
        }
        // 組合せを動かしている間は、系の作り直しとレイアウト図と軽い解析を先に回し、重い解析は止まってから。
        let next = self.c.d.pos.play.is_some() || self.c.d.pos.at.pending();
        match self.c.d.take_round(next, web_time::Instant::now()) {
            Some(Round::Light(how)) => {
                self.run_light(how);
                ctx.request_repaint_after(super::timing::SETTLE);
            }
            Some(Round::Rest(how)) => self.run_rest(how),
            None => {}
        }
        self.c.held_rows_tick();
        self.c.states_tick();
        self.c.pos_tick(ctx);
        self.c.ends_tick();
        self.c.flush_set();
        self.c.save_held();
        self.c.run_put_off();
        self.run_waiting();
        self.run_conds();
    }

    /// BS・玉・鏡の欄で「大域の座標に置く」を入れた: 文書を展開して今の置き方を求め、`at` に書く（文書の操作で、
    /// 元に戻せる）
    fn bs_at_request(&mut self, ctx: &egui::Context) {
        let Some(id) = combo::join::take_at_request(ctx) else {
            return;
        };
        let t = self.c.d.doc.truth();
        let gone = || tr("The element is no longer there").to_string();
        let before = lensbench_docedit::elem_doc::ElemDoc::read(&t, None, &id).ok_or_else(gone);
        let bs =
            matches!(&before, Ok(b) if matches!(b.pick, lensbench_project::Block::Splitter { .. }));
        let frames = self.c.with_env(|t, env| {
            let f = if bs {
                lensbench_project::splitter_frames(t, env, None)
            } else {
                lensbench_project::block_frames(t, env, None)
            };
            f.map_err(|e| e.to_string())
        });
        let r = frames.and_then(|f| {
            let before = before?;
            let at = f
                .get(&id)
                .ok_or_else(|| format!("{id}: {}", tr("not on any path")))?;
            let mut after = before.clone();
            lensbench_docedit::elem::join::put_at(&mut after.pick, at);
            let ops = after.ops(&before, &t, None)?;
            self.c.apply_doc_ops(&ops)
        });
        if let Err(e) = r {
            self.c.fail(e);
        }
    }

    /// 非順次の経路の表から頼まれた操作: 組合せに迷光の光束を足す（元に戻せる書き換え）・ゴーストの系を開く
    fn nsc_request(&mut self, ctx: &egui::Context) {
        match crate::nsc_view::take_request(ctx) {
            Some(crate::nsc_view::NscAct::AddBeam { path, turn }) => {
                let r = lensbench_gui_model::beams::add_stray(self.c.d.doc.truth_ref(), path, turn)
                    .and_then(|(name, ops)| {
                        let added = !ops.is_empty();
                        if added {
                            self.c.apply_doc_ops(&ops)?;
                        }
                        Ok((name, added))
                    });
                match r {
                    Ok((name, true)) => self.c.info(trf("Added the beam {}", &[&name])),
                    Ok((name, false)) => self
                        .c
                        .info(trf("The beam {} already has this path", &[&name])),
                    Err(e) => self.c.fail(e),
                }
            }
            Some(crate::nsc_view::NscAct::Open(p)) => self.c.open_doc_unlisted(&p),
            None => {}
        }
    }

    /// レイアウト図に重ねる非順次の枝: 見ている非順次の実行の結果から。無ければ、「レイアウト図に重ねる」を入れた最初の
    /// nsc のカードの、今の系の結果から
    fn sync_stray(&mut self, ctx: &egui::Context) {
        if let Some((gen, fig, path)) = self.c.stray_run() {
            // カードの番号と重ならない番号で
            crate::nsc_view::set_stray(ctx, Some((u64::MAX, gen, fig, path)), |_| {
                match &self.c.d.p.runs.shown(RunKind::Nsc)?.result.result {
                    Some(crate::run_data::RunResult::Analysis(v)) => Some(&**v),
                    _ => None,
                }
            });
            return;
        }
        let found = (self.c.d.lay.panes()).find_map(|p| match &p.kind {
            Kind::Analysis(a) if a.cmd == "nsc" && a.fig.nsc.layout => {
                let r = self.c.d.results.get(&p.id)?;
                r.value.as_ref()?;
                // 前の系の結果の枝は今のレイアウト図とずれるので重ねない
                (r.sys_gen == self.c.d.sys_gen).then_some(())?;
                Some((p.id, r.gen, a.fig.nsc.clone(), a.fig.view))
            }
            _ => None,
        });
        crate::nsc_view::set_stray(ctx, found, |id| {
            self.c.d.results.get(&id).and_then(|r| r.value.as_ref())
        });
    }

    /// Web 版: 元のタブが裏に回っている間（ブラウザが画面を止める）に、別の窓の入力・計算の結果を合図に
    /// 回す（[`crate::web_bg`]）。描かない処理を回し、別の窓に出したパネルを描いて送る。
    /// 別の窓が無ければ何もしない（タブが前に戻れば、いつもの画面で受け取る）
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn background(&mut self, ctx: &egui::Context) {
        if self.calc.is_some() || !self.tabs.as_ref().is_some_and(|t| t.any_open()) {
            return;
        }
        self.logic(ctx);
        self.web_tabs(ctx);
        // 写しを持つ別の窓から届いた操作も当てて、変わった写しを送る
        if !self.c.msgs.is_empty() {
            self.dispatch_queued(ctx);
            self.flush_fx(ctx);
            self.web_tabs(ctx);
        } else {
            self.flush_fx(ctx);
        }
        // 今でない文書（の窓）も
        self.background_docs(ctx);
    }

    /// Web 版（元のタブ）: 別の窓に出したパネルを別の窓で開き、系・組合せ・履歴・長い計算のパネルの写しを送る。
    /// 窓でした操作は、ここで操作の列に入れて元のタブで当てる。
    /// 窓を閉じたらドックに戻す
    /// 窓はそれぞれの文書に付く。今でない文書の窓から届いたことは、その文書を裏で回すときに当てる
    /// （[`App::web_tabs_doc`]、[`App::background_docs`]）
    #[cfg(target_arch = "wasm32")]
    pub(super) fn web_tabs(&mut self, ctx: &egui::Context) {
        let Some(t) = self.tabs.as_mut() else {
            return;
        };
        let all: Vec<u64> = std::iter::once(&self.c.d)
            .chain(&self.c.others)
            .flat_map(|d| d.lay.away().map(|p| p.id))
            .collect();
        t.retain(&all);
        t.names.retain(|id, _| all.contains(id));
        let mine: Vec<u64> = self.c.d.lay.away().map(|p| p.id).collect();
        let mut now = Vec::new();
        for e in std::mem::take(&mut t.later).into_iter().chain(t.events()) {
            let id = e.id();
            if mine.contains(&id) {
                now.push(e);
            } else if all.contains(&id) {
                t.later.push(e);
            }
        }
        self.web_tabs_doc(ctx, now);
    }

    /// Web 版（元のタブ）: 裏の文書の窓から届いたことを当て、写しを送る（その文書を今に入れ替えて呼ぶ）
    #[cfg(target_arch = "wasm32")]
    pub(super) fn web_tabs_later(&mut self, ctx: &egui::Context) {
        let Some(t) = self.tabs.as_mut() else {
            return;
        };
        let mine: Vec<u64> = self.c.d.lay.away().map(|p| p.id).collect();
        let (now, later) = std::mem::take(&mut t.later)
            .into_iter()
            .partition(|e| mine.contains(&e.id()));
        t.later = later;
        self.web_tabs_doc(ctx, now);
    }

    /// 今の文書の窓: 開き、届いたこと evs を当て、写しを送る
    #[cfg(target_arch = "wasm32")]
    fn web_tabs_doc(&mut self, ctx: &egui::Context, evs: Vec<crate::web_tabs::Ev>) {
        use crate::web_tabs::Ev;
        let name = (self.c.doc_count() > 1)
            .then(|| self.c.doc_label(self.c.d.id).map(|l| l.0))
            .flatten();
        let Some(t) = self.tabs.as_mut() else {
            return;
        };
        // 窓の一覧の写し（回しながら Core の操作を呼ぶ）
        let wins: Vec<(u64, [f32; 2])> = (self.c.d.lay.wins.iter())
            .flat_map(|w| w.tabs.iter().map(|t| (t.pane.id, w.place.size)))
            .collect();
        for (id, size) in wins {
            // 別の窓は元のタブの写しを持って自分で描く
            if !t.is_open(id) && !t.blocked.contains(&id) && !t.open(id, size) {
                self.c.fail(tr("The browser blocked opening another tab or window (allow pop-ups to move panels to another tab or window). Showing it as a window inside the page"));
            }
        }
        for e in evs {
            match e {
                // 窓が始まった: パネルの設定を送り、写しを全部送り直す
                Ev::Hello(id) => {
                    if let Some(p) = self.c.d.lay.away().find(|p| p.id == id) {
                        if let Ok(v) = serde_json::to_value(p) {
                            t.send_pane(id, &v);
                        }
                    }
                    self.c.popup_restarted(id);
                    self.c.d.popup_doc.copies.sync.restart(id);
                    t.names.remove(&id);
                }
                Ev::Flat(id) => self.c.popup_wants_flat(id),
                Ev::Recopy(id) => self.c.d.popup_doc.copies.sync.restart(id),
                Ev::Busy(id, busy, focus) => {
                    self.c.d.popup_doc.copies.busy.insert(id, (busy, focus));
                }
                Ev::Ops(id, ops) => {
                    for op in ops {
                        match serde_json::from_value::<copy_panel::Fwd>(op) {
                            Ok(f) => self.c.take_fwd(id, f),
                            Err(e) => self.c.fail(format!(
                                "{} {id}: {e}",
                                tr("Could not apply an operation from another window")
                            )),
                        }
                    }
                }
                Ev::Pane(id, v) => {
                    let p = serde_json::from_value::<Pane>(v)
                        .ok()
                        .filter(|p| p.id == id);
                    let mine = (self.c.d.lay.wins.iter_mut())
                        .flat_map(|w| &mut w.tabs)
                        .find(|t| t.pane.id == id);
                    if let (Some(t), Some(p)) = (mine, p) {
                        t.pane = p;
                    }
                }
                Ev::Gone(id) => {
                    self.c.d.popup_doc.copies.busy.remove(&id);
                    // 別の窓で計算していた解析は、元のタブで回し直す
                    let back = self.c.d.lay.bring_back(id).map(|p| p.kind.clone());
                    if let Some(Kind::Analysis(cfg)) = back {
                        self.c.run(id, &cfg);
                    }
                }
            }
        }
        // 解析のパネルの別の窓に今の系を送る
        let calc: Vec<u64> = (self.c.d.lay.away())
            .map(|p| p.id)
            .filter(|id| t.is_open(*id))
            .collect();
        self.c.send_popup_doc(t, &calc);
        // 文書のパネルの別の窓に、組合せ（と履歴のパネルには元に戻す段）の写しを送る
        let open: Vec<u64> = self.c.d.lay.away().map(|p| p.id).collect();
        self.c.d.popup_doc.copies.sync.retain(&open);
        self.c
            .d
            .popup_doc
            .copies
            .busy
            .retain(|id, _| open.contains(id));
        let panes: Vec<Pane> = self.c.d.lay.away().cloned().collect();
        for p in &panes {
            let id = p.id;
            if !t.is_open(id) {
                continue;
            }
            // 文書が 2 つ以上なら、窓の題に添える文書の名前（変わったときだけ）
            let n = name.clone().unwrap_or_default();
            if t.names.get(&id) != Some(&n) {
                t.send_copy(id, &json!({ "doc_name": n }));
                t.names.insert(id, n);
            }
            // 長い計算のパネル: 設定と走り（進み具合・結果）
            if super::tool_copy::is_tool(&p.kind) {
                let c = &mut self.c;
                let progress = c.tool_progress_all();
                if let Some(v) =
                    c.d.popup_doc
                        .copies
                        .sync
                        .tool
                        .copy_for(id, &c.d.p, progress)
                {
                    t.send_copy(id, &json!({ "tool": v }));
                }
            }
            if !copy_panel::needs_combo(&p.kind) {
                continue;
            }
            let c = &mut self.c;
            if let Some(v) =
                c.d.popup_doc
                    .copies
                    .sync
                    .combo_for(id, c.d.core.doc.rev, &c.d.core.doc)
            {
                t.send_copy(id, &json!({ "combo": v }));
            }
            if let Some(v) =
                c.d.popup_doc
                    .copies
                    .sync
                    .view_for(id, copy_panel::ViewCopy::of(c))
            {
                t.send_copy(id, &json!({ "view": v }));
            }
            // 見え方（行き先の欄・選んだ要素）の後に
            if let Some(a) = c.glass_for(&p.kind) {
                t.send_copy(id, &json!({ "glass": a }));
            }
        }
        // 子のタブを閉じたのに気づく
        if t.any_open() {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }
}

impl Core {
    /// 今の文書と、その系を組む環境（文書のフォルダ・ガラス・レンズカタログ）で f を呼ぶ
    pub(super) fn with_env<R>(
        &self,
        f: impl FnOnce(&lensbench_project::Project, &lensbench_project::Env) -> Result<R, String>,
    ) -> Result<R, String> {
        let paths = |v: &[String]| v.iter().map(std::path::PathBuf::from).collect::<Vec<_>>();
        let glass = paths(&self.s.glass_dirs);
        let cat = lensbench_project::Registered::load(&paths(&self.s.lens_catalogs_here()));
        let base = (self.d.loc.combo_path.as_ref())
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| self.d.work.clone());
        crate::work_fs::with(|| {
            let look = cat.map_err(|e| e.to_string())?;
            let env = lensbench_project::Env {
                catalog: Some(&look),
                ..lensbench_project::Env::in_dir(&base, &glass, None)
            };
            f(self.d.doc.truth_ref(), &env)
        })
    }
}
