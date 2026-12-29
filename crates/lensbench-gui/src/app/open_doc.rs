//! 利用者が選んだ系のファイルを開く。プロジェクトの .json は、組合せを同梱しているか（`gui.combo`）を下書きの
//! Worker に見てもらってから開く（画面のスレッドでファイルを丸ごと読まない）

use super::doc::DocAct;
use super::*;
use lensbench_gui_model::missing_files::MissingFiles;

/// ファイルを開くために使ったタブ
pub(super) struct OpenedTab {
    pub(super) file: PathBuf,
    /// 開くために足した（開く前から空だったタブではない）
    pub(super) added: bool,
    pub(super) stage: Stage,
    /// 開けない理由と、その案内（開けなかったときに写す。片付けるまでに下の行はほかの知らせに替わる）
    pub(super) why: Option<Said>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Stage {
    /// 読んでいるか、ファイルの場所・ガラスを聞いている
    Reading,
    Opened,
    Failed,
}

impl Core {
    /// 利用者が選んだ系のファイルを開く（最近のファイルに足す）。今の文書が空でなければ新しいタブに開く。組合せを同梱したプロジェクト（`gui.combo`）は
    /// 組合せに戻して系を作る。同梱していないブロックのプロジェクトも、組合せで書ければ組合せにする
    /// 開く前の文書は元に戻す段に積む（確かめずに替え、元に戻せる）。もう開いているファイルなら、そのタブへ移る
    pub(super) fn open_doc(&mut self, p: &Path) {
        // 処方の表の文字は、読めた値を見比べてから開く
        if lensbench_gui_model::table_ask::is_table(p) {
            self.open_here = false;
            // 窓は 1 つなので、見比べている表を黙って替えない
            if let Some(a) = self.table.as_mut().filter(|a| !a.is_blank()) {
                a.skipped.push(waiting::file_name(p));
                return;
            }
            return self.ask_table(Some(p));
        }
        self.open_with(p, &[]);
    }

    /// [`Self::open_doc`] で、`also` があれば p を基本に、`also` を状態にまとめた 1 つの文書を開く
    fn open_with(&mut self, p: &Path, also: &[PathBuf]) {
        // 今の文書が空でなければ（先に開いたファイルを読んでいる間も）新しいタブに開く。「今のタブに開く」を選んだときは
        // 置き換える
        let here = std::mem::take(&mut self.open_here);
        if let Some(id) = self.tab_of_file(p, here).filter(|_| also.is_empty()) {
            return self.show_open_file(id, p);
        }
        let free = self.doc_empty() && self.d.reading.is_none();
        if !here && !free {
            self.add_doc(Session::default());
        }
        self.d.opened_tab = (!here).then_some(OpenedTab {
            file: p.to_path_buf(),
            added: !free,
            stage: Stage::Reading,
            why: None,
        });
        for f in also.iter().rev() {
            self.push_recent(&f.display().to_string());
        }
        self.push_recent(&p.display().to_string());
        self.read_files(p, also);
    }

    /// ファイル `p` に上書き保存する文書か、`p` を読んでいる文書のタブ。2 つのタブで開くと、後の保存が先の保存を消す。
    /// `here` なら、読み直しになる今のタブは除く。上書きしないファイル（.zmx）はいくつ開いてもよい
    fn tab_of_file(&self, p: &Path, here: bool) -> Option<u64> {
        if !lensbench_project::open::is_json(p) {
            return None;
        }
        let holds = |d: &&super::doc::Doc| {
            let path = d.loc.doc_path.as_ref();
            let path = path.filter(|p| crate::files::writes_back(p));
            let mut at = d.reading.iter().chain(path);
            !(here && d.id == self.d.id) && at.any(|x| docs::same_file(x, p))
        };
        let mut all = std::iter::once(&self.d).chain(&self.others);
        all.find(holds).map(|d| d.id)
    }

    /// もう開いているファイル `p` のタブ `id` を出す
    fn show_open_file(&mut self, id: u64, p: &Path) {
        self.push_recent(&p.display().to_string());
        self.d.docs.at_start = false;
        self.switch_doc(id);
        let changed = doc_save::changed_on_disk(p, self.d.loc.doc_mark.as_deref());
        self.info(docs::already_open(&waiting::file_name(p), changed));
    }

    /// [`Self::open_doc`] で、最近のファイルに足さない（モデルガラスにした写しなど一時のファイル）
    pub(super) fn open_doc_unlisted(&mut self, p: &Path) {
        self.read_files(p, &[]);
    }

    fn read_files(&mut self, p: &Path, also: &[PathBuf]) {
        self.d.combo_census = None;
        self.d.reading = Some(p.to_path_buf());
        self.info(trf("Reading {}…", &[&waiting::file_name(p)]));
        // 続きは答え（{gui, blocks}。.zmx・系ファイルは組合せにできたら combo）を受けて [`Self::open_doc_peeked`]
        let mut q = json!({
            "file": p.display().to_string(),
            "glass_dirs": dirs(&self.s.glass_dirs),
            "lens_catalogs": dirs(&self.s.lens_catalogs()),
        });
        if !also.is_empty() {
            q["also"] = json!(also);
        }
        self.draft(Tag::OpenDoc, q);
    }

    /// [`Self::open_doc`] の続き。v は下書きの Worker の `doc_peek` の答え（{gui, blocks}。.zmx・読めない
    /// ファイルは None）
    pub(super) fn open_doc_peeked(&mut self, p: &Path, v: Option<&Value>) {
        // ファイルから作った開く文書（doc_peek の doc。見え方を戻し、面の上書きを中身へ入れた保存の形）。
        // 読めない文書は開かずに理由を出す（空の文書にすると、保存で元のファイルを空で上書きする）
        let made = |v: &Value| v.get("doc").map(lensbench_docedit::doc::Doc::of_file);
        let name = waiting::file_name(p);
        if self.put_off(super::params::PutOff::Open(p.to_path_buf(), v.cloned())) {
            return;
        }
        // モデルガラスの写しを開き直すときは、元のファイルを開いたときの段を使う
        if !std::mem::take(&mut self.d.reopen_same) || !self.d.docs.opening {
            self.push_opening(trf("Open {}", &[&name]));
        }
        // 複数のファイルをまとめられなければ、理由を出す
        if let Some(why) = v.and_then(|v| v["refused"].as_str()) {
            self.revert_open();
            return self.open_failed(why);
        }
        // 複数のファイルをまとめた文書か（まだどのファイルでもない）
        let merged = v.and_then(|v| v.get("states")).map(state_list);
        // 処方の表から作った文書の知らせ
        let said = v.and_then(|v| v["said"].as_str());
        // 参照しているファイルが無い: 組めないので、開く前に今の場所を聞く（「このまま開く」なら聞かない）
        let gone = |v: &Value| MissingFiles::of(p, v.get("doc")?.clone());
        if let Some((m, v)) = v
            .filter(|v| merged.is_none() && v.get(super::file_ask::AS_IS).is_none())
            .and_then(|v| Some((gone(v)?, v)))
        {
            self.revert_open();
            // 場所を聞いている間、タブは残す（選ばずに閉じたら片付ける）
            if let Some(t) = &mut self.d.opened_tab {
                t.stage = Stage::Reading;
            }
            self.open_failed(m.text());
            self.d.missing_files = Some(super::file_ask::Asking::new(m, v.clone()));
            return;
        }
        if let Some(mut m) = v.and_then(made) {
            // モデルガラスにした写し: 元のガラスの名前を文書に残す（保存して開き直しても注意の一覧に出る）
            let sub = self.d.missing_glass.as_ref();
            if let (Some(g), Ok(d)) = (sub.filter(|g| g.model.as_deref() == Some(p)), &mut m) {
                let q = std::sync::Arc::make_mut(&mut d.project);
                q.glass_stand_ins.clone_from(&g.stand_ins);
            }
            if let Err(e) = m.and_then(|m| self.d.doc.open(m)) {
                self.revert_open();
                return self.open_failed(trf(
                    "{} can't be opened (it can't be written as elements: {})",
                    &[&name, &e],
                ));
            }
            self.tab_opened(true);
            // パネルの設定は開けてから（開けなければ前のファイルの設定のまま）。並びは文書の物なので前の文書から持ち越さない
            self.d.p.clear_design();
            if let Some(g) = v.and_then(|v| v.get("design")) {
                self.set_panels(g);
            }
            self.open_board(v.and_then(|v| v.pointer("/gui/board")), p.parent());
            self.d.accept_sets();
            // 見つからないファイルの場所を選び直したなら、保存してあるのは選び直す前の中身
            let was = v.and_then(|v| v.get(super::file_ask::WAS));
            let was = was.and_then(|w| lensbench_docedit::doc::Doc::of_file(w).ok());
            self.d.loc.saved_combo = match was {
                Some(was) => crate::combo_doc::Snap::of_mark(was),
                // 処方の表から作った文書は、まだどこにも保存していない（閉じる前に確かめる）
                None if said.is_some() => Default::default(),
                None => crate::combo_doc::Snap::of(&self.d.doc),
            };
            // 別の組合せ: 元に戻す段は空から
            self.d.combo_hist = Default::default();
            self.d.set_hist = Default::default();
            self.d.set_hist.settle(self.d.p.sets());
            self.d.p.combo_view = combo::View::default();
            self.d.p.sel = Default::default();
            // .zmx・系ファイルから作った組合せは元のファイルに上書きしない（保存でプロジェクトの書き先を選ばせる）
            let from_zmx = v.is_some_and(|v| v["zmx"] == json!(true));
            self.d.loc.doc_path = (!from_zmx && merged.is_none()).then(|| p.to_path_buf());
            self.d.loc.doc_mark = v.and_then(|v| v["mark"].as_str()).map(str::to_owned);
            self.d.loc.doc_from = from_zmx.then(|| p.to_path_buf());
            {
                let p = self.d.doc.project();
                self.build_combo(p);
            }
            // 処方の表から作った文書
            if let Some(said) = said {
                self.info(said);
                return;
            }
            if let Some(l) = merged {
                self.info(trf("Merged the files into the states {}", &[&l]));
                return;
            }
            // 要素に分けられなかった .zmx は、.zmx を読む要素 1 つで開く。保存したプロジェクトはその .zmx を使う
            let rows = self.d.doc.view();
            if from_zmx && (0..rows.len()).any(|k| rows.kind(k) == combo::ElemKind::ZmxRange) {
                self.info(trf(
                    "{} can't be split into elements, so it opens as one element that reads the .zmx (a saved project needs the .zmx)",
                    &[&name],
                ));
            }
            return;
        }
        // 読めたが組合せで同じ系を書けないファイルと、マルチコンフィグのどれかの構成だけ読めないファイルは開かない（理由を
        // 出す）。読めないファイルは系として読んで、誤り（ガラスが無いときの案内など）を出す
        let why = v.and_then(refusal);
        if let Some(why) = why {
            self.revert_open();
            let msg = trf(
                "{} can't be opened (it can't be written as elements: {})",
                &[&name, &why],
            );
            // スクリプトの show で開いた系（serve の文書のタブ）は、スクリプトのパネルのログにも出す（スクリプトは
            // 窓が開き終わるのを待たないので、ここで知らせないと気づけない）
            #[cfg(not(target_arch = "wasm32"))]
            if self.d.serve_id.is_some() {
                self.p.scripts.note_error(msg.clone());
            }
            self.open_failed(msg);
            return;
        }
        self.d.loc.doc_path = None;
        self.d.loc.doc_mark = None;
        self.d.loc.doc_from = None;
        self.open(p);
    }
}

impl Core {
    /// 今のタブのファイルが開けた（`ok`）・開けなかった
    pub(super) fn tab_opened(&mut self, ok: bool) {
        let empty = self.doc_empty();
        if let Some(t) = &mut self.d.opened_tab {
            match (ok, empty) {
                (true, _) => t.stage = Stage::Opened,
                (false, true) => t.stage = Stage::Failed,
                // 中身は開けたが組めない文書は、理由を出して残す
                (false, false) => {}
            }
        }
    }

    /// 開けない理由を下の行に出し、片付けるときのために覚える
    pub(super) fn open_failed(&mut self, text: impl Into<String>) {
        self.fail(text);
        self.keep_why();
    }

    /// 下の行に出している理由と案内を、開いているファイルの物として覚える
    pub(super) fn keep_why(&mut self) {
        if let Some(t) = &mut self.d.opened_tab {
            t.why = Some(self.d.status.clone());
        }
    }

    /// 開いたタブに、まだ片付けていない物がある（[`Core::settle_opened`] がほかのタブの読み込みを待っている）
    pub(super) fn unsettled(&self) -> bool {
        (std::iter::once(&self.d).chain(&self.others))
            .filter_map(|d| d.opened_tab.as_ref())
            .any(|t| t.stage != Stage::Reading)
    }

    /// 開けなかったファイルのタブを片付ける（毎フレーム。一緒に開いたファイルと、残るタブの系を全部読み終えてから）。足したタブは閉じ、
    /// 開く前から空だったタブは、一緒に開いたほかのファイルがあれば閉じる。理由は残ったタブの下の行にまとめて出す
    /// （裏のタブの行だけに出すと気付かず、ほかのファイルの知らせにも隠れる）
    pub(super) fn settle_opened(&mut self) {
        if !self.unsettled() {
            return;
        }
        let docs = || std::iter::once(&self.d).chain(&self.others);
        let stage = |d: &super::doc::Doc| d.opened_tab.as_ref().map(|t| t.stage);
        // 系を読み込んでいるタブは、開けた物も前からある物も待つ。片付けた後に残ったタブの読み込みが終わると、理由が
        // 「読み込み 完了」の知らせで消える
        let waits = |d: &super::doc::Doc| {
            d.worker.busy_core()
                || stage(d) == Some(Stage::Reading)
                    && (d.reading.is_some() || !d.put_off.is_empty())
        };
        if self.busy_core() || docs().any(waits) {
            return;
        }
        let others_open = docs().any(|d| stage(d) == Some(Stage::Opened));
        let mut failed = Vec::new();
        for id in self.order.clone() {
            let gone = self.with_doc(id, |c| {
                let t = c.d.opened_tab.take_if(|t| t.stage != Stage::Reading)?;
                (t.stage == Stage::Failed && c.doc_empty()).then(|| {
                    let name = waiting::file_name(&t.file);
                    let why = t.why.unwrap_or_default();
                    let text = match why.text.contains(&name) {
                        true => why.text,
                        false => format!("{name}: {}", why.text),
                    };
                    (t.added || others_open, (text, why.hint))
                })
            });
            if let Some((closes, why)) = gone.flatten() {
                failed.push(why);
                if closes {
                    self.close_doc_now(id);
                }
            }
        }
        if failed.is_empty() {
            return;
        }
        let (whys, hints): (Vec<_>, Vec<_>) = failed.into_iter().unzip();
        self.fail(whys.join("\n"));
        self.d.status.hint = hints.into_iter().flatten().next();
    }

    /// 開くファイルを選び終わっていれば開く（毎フレーム。Web 版は選び終わった後のフレームで返る）
    pub(super) fn poll_open(&mut self) {
        let Some(files) = crate::files::picked("open-system") else {
            return;
        };
        // 選ぶのをやめたら、「今のタブに開く」も終わり（次に落としたファイルなどで今の文書を置き換えない）
        self.open_here &= !files.is_empty();
        if files.is_empty() {
            return;
        }
        self.msgs.extend(open_msg(files));
    }

    /// 開くファイルを選ぶ窓を出す
    pub(super) fn pick_and_open(&mut self) {
        self.dialog(
            "open-system",
            crate::files::FileDialog::new()
                .add_filter(tr("Systems (.zmx, project .json)"), &["zmx", "json"])
                .add_filter(tr("Prescription tables (.txt)"), &["txt"])
                // 今のタブに開くのは 1 つだけ
                .several(!self.open_here),
        );
    }
}

/// 選んだ・落としたファイルを開く操作（2 つ以上なら、開き方を聞く）
pub(super) fn open_msg(mut files: Vec<PathBuf>) -> Option<Msg> {
    match files.len() {
        0 => None,
        1 => files.pop().map(Msg::OpenFile),
        _ => Some(Msg::Doc(DocAct::OpenAll(files))),
    }
}

/// 状態の名前の並び（答えの `states`）を、文に入れる形に
fn state_list(v: &Value) -> String {
    let l = v.as_array().into_iter().flatten();
    l.filter_map(Value::as_str).collect::<Vec<_>>().join(", ")
}

impl Core {
    /// 複数のファイルを開く前に、それぞれのタブに開くか、1 つの文書の状態にまとめるかを聞く
    pub(super) fn ask_open_all(&mut self, files: Vec<PathBuf>) {
        let (title, text) = lensbench_docedit::docs::ask_merge(files.len());
        self.ask_with(
            &title,
            &text,
            lensbench_docedit::docs::merge_choices(),
            // 閉じれば何も開かず、そのことを知らせる
            move |c, one| match (one, files.split_first()) {
                (Some(true), Some((p, also))) => c.open_with(p, also),
                (Some(false), _) => c.msgs.extend(files.into_iter().map(Msg::OpenFile)),
                _ => c.info(lensbench_docedit::docs::none_opened()),
            },
        );
    }

    /// 今の文書に状態として足すファイルを選ぶ窓を出す
    pub(super) fn pick_states(&mut self) {
        self.dialog(
            "add-states",
            crate::files::FileDialog::new()
                .add_filter(tr("Systems (.zmx, project .json)"), &["zmx", "json"])
                .several(true),
        );
    }

    /// 状態として足すファイルを選び終わっていれば、読んで足す操作を作る（毎フレーム）
    pub(super) fn poll_states(&mut self) {
        let Some(files) = crate::files::picked("add-states").filter(|l| !l.is_empty()) else {
            return;
        };
        let at = self
            .d
            .loc
            .doc_path
            .as_ref()
            .or(self.d.loc.doc_from.as_ref());
        let at = at.map_or_else(|| tr("Untitled").into(), |p| p.display().to_string());
        let doc = self.d.doc.mark_ref().file();
        self.info(trf("Reading {}…", &[&waiting::file_name(&files[0])]));
        let q = json!({
            "doc": doc,
            "at": at,
            "files": files,
            "tab": self.d.id,
            "rev": self.d.doc.rev,
            "glass_dirs": dirs(&self.s.glass_dirs),
            "lens_catalogs": dirs(&self.s.lens_catalogs()),
        });
        self.draft(Tag::AddStates, q);
    }

    /// [`Self::poll_states`] の答え（足す操作と、足した状態の名前）
    pub(super) fn take_states(&mut self, q: &Value, r: Result<&Value, &str>) {
        let v = match r {
            Ok(v) => v,
            Err(e) => return self.fail(e),
        };
        if q["tab"] != json!(self.d.id) || q["rev"] != json!(self.d.doc.rev) {
            return self.fail(tr(
                "The document changed while the files were read. Add the files again",
            ));
        }
        let ops =
            serde_json::from_value::<Vec<lensbench_project::doc_ops::DocOp>>(v["ops"].clone());
        match ops
            .map_err(|e| e.to_string())
            .and_then(|l| self.apply_doc_ops(&l))
        {
            Ok(()) => {
                self.info_built(trf("Added the states {}", &[&state_list(&v["states"])]));
            }
            Err(e) => self.fail(e),
        }
    }
}

impl Core {
    /// ブロックのプロジェクト p を、その場で組合せにして組み直す（下書きの Worker を待たない。ツアーの例）。
    /// 文書の段は呼ぶ側で積む
    pub(super) fn open_combo_now(&mut self, p: &Path) -> Result<(), String> {
        let b = lensbench_core::vfs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
        let v: Value = serde_json::from_slice(&b).map_err(|e| format!("{}: {e}", p.display()))?;
        let base = p.parent().unwrap_or(Path::new(""));
        let m = lensbench_docedit::doc::Doc::open(&v, base, None)?;
        self.d.doc.open(m)?;
        self.d.loc.saved_combo = crate::combo_doc::Snap::of(&self.d.doc);
        self.d.combo_hist = Default::default();
        self.d.set_hist = Default::default();
        self.d.set_hist.settle(self.d.p.sets());
        self.d.accept_sets();
        self.d.p.combo_view = combo::View::default();
        self.d.p.sel = Default::default();
        self.d.loc.doc_path = Some(p.to_path_buf());
        self.d.loc.doc_mark = Some(doc_save::file_mark(&b));
        self.d.loc.doc_from = None;
        {
            let p = self.d.doc.project();
            self.build_combo(p);
        }
        Ok(())
    }

    /// 系のファイル（.zmx・プロジェクトの .json）を読む
    pub(super) fn open(&mut self, p: &Path) {
        // 別のファイルを開いたら、待たせていた組合せの読み直しはやめる（後から組合せで上書きしない）
        self.d.load_stale &= self.d.loc.combo_path.as_deref() == Some(p);
        // 組合せの段は serve の段: 組合せを変えて組み直すと serve の段に積む（load_req）。まだ積んでいない GUI の段は
        // 積んだら消し、serve の段を空から読むなら serve の段より前の段に移す（どちらも読めたら、[`ComboHist::land`]）
        self.d.combo_hist.land(false);
        let mut req = self.load_req(p);
        if self.d.loc.combo_path.as_deref() == Some(p) && self.d.loc.built_combo.get().is_some() {
            self.d
                .combo_hist
                .sent_to_serve(req.history != lensbench_engine::LoadHistory::Clear, p);
            req.steps = self.passed_steps(p);
            // 開いた・作った・文書の段で戻した組合せは serve の段を空から（その後の組み直しは段を残す）。空から読んだのが
            // 下書きなら、その前の系は serve に無いので、次も空から（段は手元で持つ）
            let h = &mut self.d.combo_hist;
            if !h.serve_keep {
                self.d.serve_hist.clear();
            }
            h.serve_keep |= !h.drafting();
        } else {
            self.d.combo_hist.serve_keep = false;
            self.d.serve_hist.clear();
        }
        self.d.sys.loading = (self.d.loc.combo_path.as_deref() == Some(p))
            .then(|| self.d.loc.built_combo.get().cloned())
            .flatten()
            .map_or(sys_copy::Loading::Other, |m| {
                sys_copy::Loading::Combo(Box::new(m), self.d.loc.built_combo.rev)
            });
        self.call(Tag::Load, Call::Load(Box::new(req)));
        // 組合せは一時ファイルから読む。その場所は利用者のファイルではないので出さない
        match self.d.loc.combo_path.as_deref() == Some(p) {
            true => self.info(tr("Building the system…")),
            false => self.info(trf("Reading {}…", &[&waiting::file_name(p)])),
        }
    }

    /// 前の読み込みを待つ間に続けた変更: serve に 1 つずつの段として積ませる（まとめて 1 段にすると、最後の変更を
    /// 戻したときに前の変更まで戻る）。p は読ませるファイル
    fn passed_steps(&mut self, p: &Path) -> Vec<lensbench_engine::LoadStep> {
        let Some(built) = self.d.loc.built_combo.get() else {
            return Vec::new();
        };
        let name = p.file_stem().unwrap_or_default().to_string_lossy();
        let file = p.with_file_name(format!("{name}^.json"));
        let steps = self.d.combo_hist.passed(built);
        let step = |s: lensbench_gui_model::undo::Passed| {
            let project = serde_json::to_value(&s.mark.project).unwrap_or_default();
            let text = project.to_string();
            // 戻ったときに、この文書の見え方にする
            (self.d.loc).passed(&project, (&s.mark.view, &s.mark.trail));
            lensbench_engine::LoadStep {
                name: s.name,
                project: text,
                file: file.clone(),
                state: s.mark.view.shown().map(str::to_string),
            }
        };
        steps.into_iter().map(step).collect()
    }

    /// 系のファイル p の読み方（ガラス・レンズのフォルダ、組合せの今の状態・光束）
    pub(super) fn load_req(&self, p: &Path) -> lensbench_engine::LoadReq {
        let dirs = |v: &[String]| v.iter().map(PathBuf::from).collect();
        let combo = self.d.loc.combo_path.as_deref() == Some(p);
        let h = &self.d.combo_hist;
        let step = h.sent_step();
        lensbench_engine::LoadReq {
            file: p.to_path_buf(),
            glass_dirs: dirs(&self.s.glass_dirs),
            lens_catalogs: dirs(&self.s.lens_catalogs()),
            // 組合せの今の状態か光束（光束の名前なら、光束の経路・状態・折り返しを当てた系）
            state: combo
                .then(|| self.d.doc.gui_view().shown().map(str::to_string))
                .flatten(),
            // serve の段: 開いた・作ったばかりの組合せは空から、GUI で変えた・戻した組み直しはその名前で積む、
            // 変更の途中は下書き、ほか（設定のフォルダが変わった・serve から追ったなど）は段をそのまま
            history: match (&step, combo && self.d.combo_hist.serve_keep) {
                (_, false) => lensbench_engine::LoadHistory::Clear,
                _ if self.d.combo_hist.drafting() => lensbench_engine::LoadHistory::Draft,
                (Some(_), true) => lensbench_engine::LoadHistory::Push,
                (None, true) => lensbench_engine::LoadHistory::Keep,
            },
            step: step.filter(|_| combo),
            ..Default::default()
        }
    }
}

/// doc_peek の答え v から、開かずに出す理由。組合せで同じ系を書けないとき（stage が combo）と、マルチコンフィグの
/// どれかの構成だけ読めないとき（config。構成 1 は読めるので、系として開くと読めない構成を黙って落とす）。
/// 系として読めないファイル（開く側が誤りを出す）と、組合せにできたファイルは None
fn refusal(v: &Value) -> Option<&str> {
    (v["stage"] == "combo" || v["config"].is_u64())
        .then(|| v["why"].as_str())
        .flatten()
}

#[cfg(test)]
#[test]
fn refusal_covers_unwritable_and_unreadable_configs() {
    let why = |v: Value| refusal(&v).map(str::to_string);
    assert_eq!(
        why(json!({ "stage": "combo", "why": "w" })).as_deref(),
        Some("w")
    );
    // 構成 2 だけ読めないマルチコンフィグ: 構成 1 を系として開かない
    assert_eq!(
        why(json!({ "stage": "load", "config": 2, "why": "configuration 2 of 2: x" })).as_deref(),
        Some("configuration 2 of 2: x")
    );
    // 系として読めない: 開く側が系として読んで誤りを出す
    assert_eq!(why(json!({ "stage": "load", "why": "x" })), None);
    assert_eq!(why(json!({ "combo": {} })), None);
}
