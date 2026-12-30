//! 操作（[`Msg`]）と外への作用（[`Effect`]）: 操作は [`App::update`] が当てて状態を変え、計算の要求・見た目を
//! 画面に当てることは作用として返す（当てるのは [`App::apply`]）。キー・メニュー・パレット・パネルは操作を出す
//! だけで、フレームの決まった所（入力の後・パネルを描いた後）でまとめて当てる。画面なしでも操作を当てて、状態と
//! 作用を確かめられる。パネルの中で直接変える状態はまだ残っており、その計算の要求も作用として溜め、フレームの
//! 終わりに当てる（[`App::flush_fx`]）

use super::doc::DocAct;
use super::*;

/// パレット・メニュー・キー・パネルから出す操作
#[derive(Clone, Debug)]
pub(super) enum Msg {
    New,
    /// 文書のタブの操作（新しいタブ・今のタブに開く・切り替え・閉じる）
    Doc(DocAct),
    /// 元に戻す（true）・やり直す、段の数
    Undo(bool, usize),
    Open,
    /// ファイルを開く（最近のファイル・見本・窓に落としたファイル）
    OpenFile(PathBuf),
    Reload,
    /// 最近のファイルの一覧を空にする（Web 版はクラウドのファイルの結び付きも消す）
    ClearRecent,
    RunAll,
    /// .zmx に書き出す（true は今の状態だけ、false は全部の状態を構成として）
    WriteZmx(bool),
    /// 系のレポート（HTML）を書き出す
    Report,
    /// 系のまとめを Excel のブックに書き出す
    ReportExcel,
    /// 要素の図面（ISO 10110）を書き出す
    Drawing,
    /// 保存（true は名前を付けて保存）
    Save(bool),
    Add(Kind),
    Focus(u64),
    /// その種類のパネルを表に出す（無ければ足す）
    FocusKind(Kind),
    /// ガラスのパネルを出し、その名前のガラスを見せる（右の設定の「カタログで探す…」）
    ShowGlass(String),
    /// 右の設定のガラスの欄に名前を入れる（ガラスのパネルの「使う」）
    UseGlass(Box<crate::glass_edit::Field>, String),
    /// 選択を外して右の設定にシステムの設定を出す（カタログの「システムの設定」・通し確認）
    SystemSettings,
    /// 選択を外してシステムの設定を出し、その節まで送る（「システム」のメニュー）
    SystemSec(crate::sysset::Sec),
    /// 物を並びに足す（「足す」のメニュー）
    AddThing(combo::add::Add),
    /// 選んでいる物への操作（「編集」のメニュー）
    Picked(lensbench_gui_model::node::NodeAct),
    /// ツリーの物を選ぶ・状態を替える（パレット）
    Reveal(lensbench_docedit::tree::What),
    /// カタログの品（メーカー・品番）を、選んでいる物の後ろに足す（パレット）
    AddPart(String, String),
    /// パラメータを「システム」の「パラメータ」に出す（パレット）
    ShowParam(String),
    /// 図の表示面
    Plane(ViewPlane),
    /// 図の「表示の設定」を開く
    DisplaySettings,
    /// 図を書き出す窓を開く
    ExportLayout,
    /// マニュアルのページをブラウザで開く
    Manual(&'static str),
    /// OS のタイトルバーを使う
    #[cfg(not(target_arch = "wasm32"))]
    OsTitlebar(bool),
    /// 計測を表示する
    ShowTimings(bool),
    /// アプリを終える
    #[cfg(not(target_arch = "wasm32"))]
    Quit,
    /// 選んだ面の詳細を右の設定に出す（面の表のダブルクリック・Enter・「詳細」）
    SurfaceSettings,
    /// 物（光束・光源・ボードのカード）を選んで右の設定に出す
    Pick(lensbench_docedit::selection::Pick),
    /// 木の行の物を選ぶ: [`Msg::Pick`] と同じだが、1 区画ずつの画面では木を出したままにする（続けてダブルクリックできる）
    Select(lensbench_docedit::selection::Pick),
    /// 選んだ物のプロパティを出してキーのフォーカスを移す。1 区画ずつの画面では、もう一度で元の区画に戻る
    Properties,
    /// OS の別の窓のキーで頼んだ、結果が本体に出る操作（パレット・キーの一覧・新しいタブ・次の文書）。窓の文書を今の
    /// 文書にして当て、本体を前に出す
    InMain(Box<Msg>),
    /// 別の窓のキーで頼んだパレット（その窓の中に開く・閉じる）
    PaletteIn(super::windows::WinKey),
    /// パネルを別の窓に出す（窓の番号があればその窓のタブに足す）
    ToWindow(u64, Option<u64>),
    /// 別の窓を前に出す・閉じて中身を本体に戻す（None は全部）
    RaiseWindow(super::windows::WinKey),
    CloseWindow(Option<super::windows::WinKey>),
    /// 別の窓のタブ 1 枚を本体に戻す
    TabBack(u64),
    /// 条件の帯の視野・波長を変える（別の窓の札から）
    Conds(Conds),
    /// 絞りのスライダーを出す・しまう（しまうと開放に戻す）
    Iris(bool),
    /// 動きのスライダーを出す・しまう（しまうと状態の値に戻す）
    Motions(bool),
    /// ワークスペースを替える
    Space(Space),
    /// 次（true は前）の区画へキーのフォーカスを移す
    NextArea(bool),
    /// 区画をたたむ（true）・開く（false）
    FoldArea(crate::layout::Area, bool),
    /// 区画を一時的に枠いっぱいに広げる・戻す
    ZoomArea(crate::layout::Area),
    /// 小さい画面で中央に出すもの（図・半分ずつ・結果）を次へ・選ぶ
    NextView,
    View(lensbench_gui_base::frame::View),
    /// 区画の大きさを全部既定に
    ResetAreas,
    /// 区画を別の窓に出す（true）・本体に戻す（false）
    AreaWindow(crate::layout::Area, bool),
    Theme(Mode),
    Accent(usize),
    Lang(Lang),
    Folders,
    Help,
    /// 上の帯のメニューにキーで移る・元に戻る（Alt・F10）
    MenuBar,
    /// 使い方の窓を開く・閉じる
    ToggleHelp,
    /// コマンドパレットを開く・閉じる
    TogglePalette,
    /// 履歴の引き出しを開く・閉じる
    ToggleHistory,
    /// マルチコンフィグの次・前（true）の構成
    CycleConfig(bool),
    /// 像面を近軸の焦点へ
    FocusImage(lensbench_gui_model::refocus::Refocus),
    /// 実行（最適化・差し替え探索・ズーム軌跡・公差）の操作
    Run(crate::run_data::RunAct),
    /// パネルの操作: 組合せの図・カタログ
    Combo(combo::Act),
    Catalog(catalog::Action),
    /// レンズデータの表の操作
    LensData(lens_data::Act),
    /// 解析のパネルを今の設定で計算する
    Analyze(u64),
    /// 結果のボードの比較の基準（変更前・なし・開いているほかの文書・控え）
    SetCompare(lensbench_docedit::board::Compare),
    /// 結果のボードの組・控え・レポートとの行き来（[`super::board_sets`]）
    Board(super::board_sets::BoardCmd),
    /// 見るパラメータを足す・外す、値を変える（システムのパネル）
    AddParam(String),
    RemoveParam(usize),
    SetParam(String, f64),
    /// 欄の値の書き換え（組合せの図・要素の設定・状態の表・系の設定・カタログから足す。[`super::edit`]）。
    /// 元に戻す段は区切らない（入力の途中・ドラッグの途中も 1 段のまま。区切りは欄を離れたとき）
    Edit(super::edit::Edit),
    /// 文書の操作（serve の `doc_edit` と同じ）を正に当て、組合せを作り直す（記録の流し直し。[`super::record`]）
    DocOps(Vec<lensbench_project::doc_ops::DocOp>),
    /// 操作の記録を始める・やめて保存する（[`super::record`]）
    Record,
    /// 操作の記録を保存せずにやめる
    DropRecord,
    /// 記録した操作のファイルを選んで流し直す
    Replay,
    /// 流し直す操作（1 始まりの番号、操作）。当たらなかったら残りは当てない（[`super::record`]）
    Replayed(usize, Box<Msg>),
}

/// 計算の順番待ち: 本体（serve の系）と下書き（レイアウト図・カタログ）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pool {
    Main,
    Preview,
}

/// 1 つの要求の呼び出し
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Calls {
    /// 1 回（[`Worker::send`]）
    One(Call),
    /// 順に（[`Worker::send_batch`]）
    Each(Vec<Call>),
}

impl Calls {
    /// 順番待ちに入る要求か（呼び出しが空なら何も出さない）
    fn sends(&self, _tag: &Tag) -> bool {
        match self {
            Calls::One(_) => true,
            Calls::Each(v) => !v.is_empty(),
        }
    }
}

/// 状態の外への作用
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Effect {
    /// 計算の要求
    Calc { pool: Pool, tag: Tag, calls: Calls },
    /// 待っている解析を捨て、回している解析をやめる（[`Worker::drop_queued`]）
    DropQueued,
    /// 色を画面に当てる
    Look,
    /// 言語を画面（字形）に当てる
    Lang,
    /// 本体の窓を前に出す
    Front,
    /// 上の帯のメニューにキーで移る・元に戻る
    MenuBar,
    /// 開いているメニューを閉じ、帯から元の場所に戻る（ほかの窓・区画がキーを受ける前に）
    LeaveMenus,
    /// ブラウザで開く
    Url(String),
    /// 本体の窓を閉じる（保存していなければ確かめる）
    #[cfg(not(target_arch = "wasm32"))]
    Quit,
    /// 画面を描き直す（パネルを描いた後に当てた書き換えを、先に描いたパネルにも出す）
    Repaint,
    /// ファイルの窓を出す（答えは同じ id で受ける）
    Dialog {
        id: String,
        kind: crate::files::DialogKind,
        dialog: crate::files::FileDialog,
    },
}

/// まだ当てていない作用（[`Core`] の操作が足し、[`App::apply`] が当てる）
#[derive(Default)]
pub(super) struct Fx(Vec<Effect>);

impl Fx {
    pub(super) fn push(&mut self, e: Effect) {
        self.0.push(e);
    }

    pub(super) fn take(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.0)
    }

    /// 本体の順番待ちに入れる要求の数: (すべて、解析でない要求、長い要求)
    fn queued(&self) -> (usize, usize, usize) {
        let mut n = (0, 0, 0);
        for e in &self.0 {
            if let Effect::Calc {
                pool: Pool::Main,
                tag,
                calls,
            } = e
            {
                if !calls.sends(tag) {
                    continue;
                }
                n.0 += 1;
                if tag.long() {
                    n.2 += 1;
                } else if !tag.skippable() {
                    n.1 += 1;
                }
            }
        }
        n
    }

    /// 下書き（catalog ならカタログ）の順番待ちに入れる要求がある
    fn preview_queued(&self, catalog: bool) -> bool {
        self.0.iter().any(
            |e| matches!(e, Effect::Calc { pool: Pool::Preview, tag, calls } if calls.sends(tag) && tag.catalog() == catalog),
        )
    }
}

impl Core {
    /// 本体に型を付けていない要求を出す（method は印から、params は serve の JSON）
    pub(super) fn calc(&mut self, tag: Tag, params: Value) {
        // method の無い印（読み直しを束ねた印）は出さない
        if tag.method().is_none() {
            return;
        }
        let c = tag.call(params);
        self.call(tag, c);
    }

    /// 本体に型の要求を出す（JSON を通さない）
    pub(super) fn call(&mut self, tag: Tag, c: Call) {
        self.fx.push(Effect::Calc {
            pool: Pool::Main,
            tag,
            calls: Calls::One(c),
        });
    }

    /// 本体に型の呼び出しを 1 つの要求として出す
    pub(super) fn call_each(&mut self, tag: Tag, calls: Vec<Call>) {
        self.fx.push(Effect::Calc {
            pool: Pool::Main,
            tag,
            calls: Calls::Each(calls),
        });
    }

    /// 下書きの順番待ちに要求を出す
    pub(super) fn draft(&mut self, tag: Tag, params: Value) {
        let c = tag.call(params);
        self.draft_call(tag, c);
    }

    /// 下書きの worker に型の要求を出す
    pub(super) fn draft_call(&mut self, tag: Tag, c: Call) {
        self.fx.push(Effect::Calc {
            pool: Pool::Preview,
            tag,
            calls: Calls::One(c),
        });
    }

    /// ファイルを開く窓を出す（答えは同じ id の [`crate::files::open`] が返す）
    pub(super) fn dialog(&mut self, id: &str, d: crate::files::FileDialog) {
        self.fx.push(Effect::Dialog {
            id: id.to_string(),
            kind: crate::files::DialogKind::Open,
            dialog: d.or_directory(self.d.loc.dir(&doc_loc::work_dir())),
        });
    }

    /// 待っている解析を捨て、回している解析をやめる
    pub(super) fn drop_queued(&mut self) {
        self.fx.push(Effect::DropQueued);
    }

    /// 何か待っている（まだ出していない要求も）
    pub(super) fn busy(&self) -> bool {
        self.d.worker.busy() || self.fx.queued().0 > 0
    }

    /// 待っている要求の数
    pub(super) fn pending(&self) -> usize {
        self.d.worker.pending() + self.fx.queued().0
    }

    /// 長い要求（最適化など）のほかに待っている
    pub(super) fn busy_short(&self) -> bool {
        let q = self.fx.queued();
        self.d.worker.busy_short() || q.0 > q.2
    }

    /// 解析でない要求（系の読み込み・レイアウトなど）を待っている
    pub(super) fn busy_core(&self) -> bool {
        self.d.worker.busy_core() || self.fx.queued().1 > 0
    }

    /// 下書きの順番待ちに何かある
    pub(super) fn preview_busy(&self) -> bool {
        self.d.preview.busy() || self.fx.preview_queued(false)
    }

    /// カタログの要求の返事を待っている
    pub(super) fn catalog_busy(&self) -> bool {
        self.catalog.busy() || self.fx.preview_queued(true)
    }

    /// 計算の作用を順番待ちに渡す（画面に当てる作用は返す）
    pub(super) fn send_calcs(&mut self, fx: Vec<Effect>) -> Vec<Effect> {
        let mut rest = Vec::new();
        for e in fx {
            match e {
                Effect::Calc { pool, tag, calls } => {
                    // 値を変えてから結果までの時間（計測の表示）の起点
                    if matches!(pool, Pool::Main) && tag.changes_system() {
                        self.d.tm.edited_at = Some(web_time::Instant::now());
                    }
                    #[cfg(test)]
                    if matches!(pool, Pool::Main) {
                        self.d.sent.push(tag.clone());
                    }
                    let w = match pool {
                        Pool::Main => &mut self.d.worker,
                        Pool::Preview if tag.catalog() => &mut self.catalog,
                        Pool::Preview => &mut self.d.preview,
                    };
                    match calls {
                        Calls::One(c) => w.send(tag, c),
                        Calls::Each(v) => w.send_batch(tag, v),
                    }
                }
                Effect::DropQueued => self.d.worker.drop_queued(),
                e => rest.push(e),
            }
        }
        rest
    }
}

impl App {
    /// 操作を当てる: 状態を変え、外への作用を返す（当てるのは [`App::apply`]）
    pub(super) fn update(&mut self, msg: Msg) -> Vec<Effect> {
        // 操作は元に戻す段の区切り: 前の入力・ドラッグと、この操作の変更をそれぞれ 1 段に。欄の値の書き換えは
        // 区切らない（欄を離れたときに [`ComboHist::track`] が区切る）。面の欄の数も、引いている間は続けて書き換える
        let step = !matches!(&msg, Msg::Edit(_) | Msg::DocOps(_) | Msg::SetParam(..))
            && !matches!(&msg, Msg::LensData(a) if a.goes_on())
            && !matches!(&msg, Msg::Replayed(_, m) if matches!(**m, Msg::Edit(_) | Msg::DocOps(_)));
        // 値を書き終えるまで待つ操作は、書き終えたところで区切る（[`Core::put_off`]）
        let step = step && !(self.c.setting() && matches!(&msg, Msg::Undo(..) | Msg::New));
        if step {
            self.c.commit_steps();
            // この操作の段の名前の頭（最適化の反映・差し替えなど）
            self.c.d.combo_hist.kind = super::history::hist_names::msg_kind(&msg);
        }
        self.record_before();
        let rec = self.c.rec.as_ref().and_then(|_| match &msg {
            // 記録するのは文書の段だけ
            Msg::Undo(back, n) => match self.c.doc_part(*back, *n) {
                0 => None,
                n => super::record::from_msg(&Msg::Undo(*back, n)),
            },
            m => super::record::from_msg(m),
        });
        let undo = matches!(&msg, Msg::Undo(..))
            || matches!(&msg, Msg::Replayed(_, m) if matches!(**m, Msg::Undo(..)));
        let waited = self.c.d.pending_undo.is_some();
        self.update_state(msg);
        let step = step && !self.c.refocusing();
        // serve の段の元に戻すは返事を待って当たる: 操作としては残さず、当たった変更を次の操作の前に残す
        let waits = waited || self.c.d.pending_undo.is_some() || !self.c.d.put_off.is_empty();
        let rec = rec.filter(|_| !(undo && waits));
        if step {
            self.c.commit_steps();
        }
        self.record(rec);
        self.c.fx.take()
    }

    /// 作用を当てる
    pub(super) fn apply(&mut self, ctx: &egui::Context, fx: Vec<Effect>) {
        for e in self.c.send_calcs(fx) {
            match e {
                Effect::Look => theme::apply(ctx, &self.c.s.look),
                Effect::Lang => lensbench_gui_kit::fonts::follow_lang(ctx),
                Effect::Front => frame::to_front(ctx),
                Effect::MenuBar => widgets::menu::enter_bar(ctx),
                Effect::LeaveMenus => widgets::menu::leave(ctx),
                Effect::Url(u) => ctx.open_url(egui::OpenUrl::new_tab(u)),
                #[cfg(not(target_arch = "wasm32"))]
                Effect::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Effect::Repaint => ctx.request_repaint(),
                Effect::Dialog { id, kind, dialog } => crate::files::start(&id, kind, dialog),
                Effect::Calc { .. } | Effect::DropQueued => {}
            }
        }
    }

    /// 操作を当て、作用もすぐ当てる
    pub(super) fn dispatch(&mut self, ctx: &egui::Context, msg: Msg) {
        let fx = self.update(msg);
        self.apply(ctx, fx);
    }

    /// パネルが出した操作を当てる（操作が出した操作も続けて）
    pub(super) fn dispatch_queued(&mut self, ctx: &egui::Context) {
        for _ in 0..8 {
            let ms = std::mem::take(&mut self.c.msgs);
            if ms.is_empty() {
                return;
            }
            for m in ms {
                self.dispatch(ctx, m);
            }
        }
    }

    /// パネルなどがまだ直接足した作用を当てる（フレームの終わり）
    pub(super) fn flush_fx(&mut self, ctx: &egui::Context) {
        let fx = self.c.fx.take();
        self.apply(ctx, fx);
    }

    /// 別の窓のキーで頼んだ、結果が本体に出る操作（[`Msg::InMain`]）
    fn in_main(&mut self, m: Msg) {
        // 裏の文書の窓なら、その文書のタブに切り替える（今の文書なら何も変わらない）
        self.c.doc_req = Some(DocAct::Switch(self.c.d.id));
        // 出す先が別の窓の区画のことがある操作
        let shows = matches!(m, Msg::Focus(_) | Msg::Add(_));
        match m {
            // 本体でもう開いていれば、閉じずに前に出すだけ
            Msg::ToggleHelp if self.c.help_open => {}
            // 窓の文書から数える（裏の文書の窓でも）
            Msg::Doc(DocAct::Cycle(back)) => {
                let to = self.c.cycle_doc(back).unwrap_or(self.c.d.id);
                self.c.doc_req = Some(DocAct::Switch(to));
            }
            m => self.update_state(m),
        }
        // 出したパネルが別の窓の区画なら、その窓が前に出る（mark_if_folded）
        let away = |a| self.c.s.frame.is_away(a);
        if !(shows && self.areas_ui.last.is_some_and(away)) {
            self.c.fx.push(Effect::Front);
        }
    }

    pub(super) fn update_state(&mut self, msg: Msg) {
        match msg {
            Msg::New => self.c.new_system(),
            // タブを替える・閉じるのは次のフレームの始め（この画面で頼んだ操作・計算を今の文書に当て終えてから）
            Msg::Doc(DocAct::OpenHere) => {
                self.c.open_here = true;
                self.c.pick_and_open();
            }
            Msg::Doc(DocAct::OpenAll(l)) => self.c.ask_open_all(l),
            Msg::Doc(DocAct::FromTable) => self.c.ask_table(None),
            Msg::Doc(DocAct::AddStates) => self.c.pick_states(),
            Msg::Doc(a) => self.c.doc_req = Some(a),
            Msg::Undo(back, n) => self.c.undo(back, n),
            Msg::Open => {
                self.c.open_here = false;
                self.c.pick_and_open();
            }
            // Web 版: 再読み込みの後の Google Drive・OneDrive のファイルは読み直してから開く
            #[cfg(target_arch = "wasm32")]
            Msg::OpenFile(f) if crate::web_cloud::reopen(&f) => {}
            Msg::OpenFile(f) => {
                self.c.prepare_sample(&f.display().to_string());
                self.c.open_doc(&f);
            }
            Msg::Reload => self.c.reload(),
            Msg::ClearRecent => {
                self.c.s.recent.clear();
                #[cfg(target_arch = "wasm32")]
                crate::web_cloud::forget_known();
            }
            Msg::RunAll => self.run_all(),
            Msg::WriteZmx(one) => self.c.write_zmx(one),
            Msg::Report => self.c.write_report(false),
            Msg::ReportExcel => self.c.write_report(true),
            Msg::Drawing => self.c.write_drawings(),
            Msg::Save(as_new) => self.c.save(as_new),
            // 1 枚だけのパネルは、あれば表に出す
            Msg::Add(k) if k.single() => self.update_state(Msg::FocusKind(k)),
            Msg::Add(k) => {
                let id = self.add_pane(k);
                self.focus(id);
            }
            Msg::Focus(id) => self.focus(id),
            Msg::SystemSettings => {
                self.c.d.p.sel.clear();
                self.update_state(Msg::FocusKind(Kind::Settings));
            }
            Msg::SystemSec(s) => {
                self.c.sys_goto = Some(s);
                self.update_state(Msg::SystemSettings);
            }
            Msg::AddThing(a) => self.c.add_thing(a),
            Msg::Picked(a) => self.c.on_picked(a),
            Msg::Reveal(w) => self.c.reveal(&w),
            Msg::AddPart(vendor, part) => self.c.add_catalog_part(&vendor, &part),
            Msg::ShowParam(p) => {
                self.update_state(Msg::AddParam(p));
                self.update_state(Msg::SystemSec(crate::sysset::Sec::Params));
            }
            Msg::Plane(p) => {
                self.c.d.ses.view_plane = p;
                self.update_state(Msg::FocusKind(Kind::Layout));
                self.c.request_layout();
            }
            Msg::DisplaySettings => {
                self.c.show_display = Some(true);
                self.update_state(Msg::FocusKind(Kind::Layout));
            }
            Msg::ExportLayout => self.c.export_open = true,
            Msg::Manual(page) => self.c.fx.push(Effect::Url(docs_url(page))),
            #[cfg(not(target_arch = "wasm32"))]
            Msg::OsTitlebar(on) => self.c.s.os_titlebar = on,
            Msg::ShowTimings(on) => self.c.s.show_timing = on,
            #[cfg(not(target_arch = "wasm32"))]
            Msg::Quit => self.c.fx.push(Effect::Quit),
            Msg::SurfaceSettings => {
                self.c.d.p.sel.show_face();
                self.update_state(Msg::FocusKind(Kind::Settings));
            }
            Msg::Properties => self.show_properties(),
            Msg::Select(p) if self.areas_ui.tier == lensbench_gui_base::frame::Tier::One => {
                self.c.d.p.sel.choose(p);
            }
            Msg::Pick(p) | Msg::Select(p) => {
                self.c.d.p.sel.choose(p);
                self.update_state(Msg::FocusKind(Kind::Settings));
            }
            // 実行の種類: 設定と表（とあれば結果のカード）を出す
            Msg::ShowGlass(name) => {
                self.c.browser.pick_glass(&name);
                self.update_state(Msg::FocusKind(Kind::Glasses));
            }
            Msg::UseGlass(to, name) => {
                self.c.d.p.glass_put = Some((*to, name));
                self.update_state(Msg::FocusKind(Kind::Settings));
            }
            Msg::FocusKind(Kind::Run(k)) => self.open_run(k),
            Msg::FocusKind(k) => {
                // 部品は組むの場の左の区画だけにある（別の窓に出していれば、そのまま前に出す）
                let there = |x: &Kind| k.same(x);
                if k == Kind::Catalog && self.pane_of(there).is_some() {
                    self.c.set_space(Space::Build);
                }
                if let Some(id) = self.pane_of(|x| k.same(x)) {
                    self.focus(id);
                } else if !self.raise_single(&k) {
                    let id = self.add_pane(k);
                    self.focus(id);
                }
            }
            Msg::InMain(m) => self.in_main(*m),
            Msg::ToWindow(id, win) => self.detach(id, win),
            Msg::PaletteIn(k) => {
                if self.palette.open && self.wins.palette == Some(k) {
                    self.palette.toggle_off();
                } else {
                    self.open_palette(Some(k));
                }
            }
            Msg::RaiseWindow(k) => self.wins.raise(k),
            Msg::CloseWindow(k) => self.close_windows(k),
            Msg::TabBack(id) => {
                self.c.d.lay.bring_back(id);
            }
            Msg::Conds(c) => self.set_conds(c),
            Msg::Iris(on) => self.c.show_iris(on),
            Msg::Motions(on) => self.c.show_motions(on),
            Msg::Space(s) => self.c.set_space(s),
            Msg::NextArea(back) => self.next_area(back),
            Msg::FoldArea(a, on) => self.fold_area(a, on),
            Msg::ZoomArea(a) => self.zoom_area(a),
            Msg::NextView => self.next_view(),
            Msg::View(v) => self.set_view(v),
            Msg::ResetAreas => self.c.s.frame.reset_all(),
            Msg::AreaWindow(a, on) => self.area_window(a, on),
            Msg::Theme(m) => {
                self.c.s.look.mode = m;
                self.c.fx.push(Effect::Look);
            }
            Msg::Accent(i) => {
                self.c.s.look.accent = colors::ACCENTS[i % colors::ACCENTS.len()];
                self.c.fx.push(Effect::Look);
            }
            Msg::Lang(l) => {
                self.c.s.lang = l;
                i18n::set(l);
                // 済んだことの知らせは前の言語の文のまま残さない（誤りは残す）
                let c = &mut self.c;
                for d in std::iter::once(&mut c.d).chain(&mut c.others) {
                    if !d.status.error {
                        d.status = Said::default();
                    }
                }
                self.apply_dock_translations();
                self.c.fx.push(Effect::Lang);
            }
            Msg::Folders => self.c.folders_open = true,
            Msg::Help => self.c.help_open = true,
            // 確かめの窓は、どこにフォーカスがあっても Enter を「はい」と読む
            Msg::MenuBar if self.palette.open || self.c.d.ask.is_some() => {}
            Msg::MenuBar => self.c.fx.push(Effect::MenuBar),
            Msg::ToggleHelp => self.c.help_open = !self.c.help_open,
            Msg::TogglePalette => {
                if self.palette.open && self.wins.palette.is_none() {
                    self.palette.toggle_off();
                } else {
                    self.open_palette(None);
                }
            }
            Msg::ToggleHistory => self.history_open = !self.history_open,
            Msg::CycleConfig(back) => self.c.cycle_config(back),
            Msg::FocusImage(how) => self.c.focus_image(how),
            Msg::Run(a) => self.on_run(a),
            Msg::Combo(a) => self.c.on_combo(a),
            Msg::Catalog(a) => self.c.on_catalog(a),
            Msg::LensData(a) => self.c.on_ld(a),
            Msg::Analyze(id) => {
                if let Some((_, cfg)) = self.analyses().into_iter().find(|x| x.0 == id) {
                    self.c.run_asked(id, &cfg);
                }
            }
            Msg::SetCompare(o) => self.set_compare(o),
            Msg::Board(b) => self.board_cmd(b),
            Msg::AddParam(p) => self.c.add_param(p),
            Msg::RemoveParam(i) => {
                if i < self.c.d.ses.params.len() {
                    let p = self.c.d.ses.params.remove(i);
                    self.c.d.sys.param_vals.remove(&p);
                }
            }
            Msg::SetParam(p, x) => self.c.set_param(p, x),
            Msg::Edit(e) => {
                // Web 版の別の窓から届いた書き換え（文書の操作と見え方）
                let v = e.view.unwrap_or_else(|| self.c.d.doc.gui_view().clone());
                match self.c.apply_doc_view(&e.ops, v) {
                    Ok(()) => self.c.fx.push(Effect::Repaint),
                    Err(why) => self
                        .c
                        .fail(format!("{}: {why}", tr("The change could not be applied"))),
                }
            }
            Msg::DocOps(ops) => {
                if let Err(why) = self.c.apply_doc_ops(&ops) {
                    self.c
                        .fail(format!("{}: {why}", tr("The change could not be applied")));
                } else {
                    self.c.fx.push(Effect::Repaint)
                }
            }
            Msg::Record => self.c.toggle_record(),
            Msg::DropRecord => self.c.drop_record(),
            Msg::Replay => self.c.pick_replay(),
            Msg::Replayed(i, m) => {
                if !self.c.replay_ok(i, &m) {
                    return;
                }
                let fails = self.c.fails;
                // 記録した書き換えが何も変えなければ、当たっていない
                // 文書（正）と見え方で比べる（組合せの形の違いを変わったと見ない）
                let now = |c: &Core| (c.d.doc.truth_ref().clone(), c.d.doc.gui_view().clone());
                let before = matches!(*m, Msg::Edit(_) | Msg::DocOps(_)).then(|| now(&self.c));
                match *m {
                    // 記録した元に戻すは文書の段の数（実行の設定の変更は記録しない）
                    Msg::Undo(back, n) => self.c.undo_doc(back, n),
                    m => self.update_state(m),
                }
                if self.c.fails == fails && before.is_some_and(|b| b == now(&self.c)) {
                    self.c.fail(lensbench_gui_model::record::no_change());
                }
                self.c.replayed(i, fails);
            }
        }
    }
}
