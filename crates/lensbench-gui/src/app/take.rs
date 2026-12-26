//! 計算の結果を受け取って状態に入れる（app.rs から分けた）

use super::*;
use crate::worker::Answer;
use lensbench_project::surface_view::SurfacesView;

impl Core {
    /// 面の表と要約を 1 つの要求で読み直す（途中の状態を見せない）
    pub(super) fn refresh(&mut self) {
        self.call_each(Tag::Refresh, Tag::refresh_calls());
    }

    pub(super) fn take(&mut self, mut d: Done) {
        // GUI が頼んだ系を変える要求で進んだ場の版は追わない（serve の外からの変更だけを追う）。読むだけの要求（解析・表・
        // 図など）の返事では見たことにしない（待っている間の外の変更を吸ってしまう）
        if !d.tag.quiet() {
            self.absorb_rev();
        }
        // 別の窓に写す系（下の行・解析の印は変えない）
        if d.tag == Tag::PopupDoc {
            return self.d.popup_doc.take(d);
        }
        if d.tag == Tag::Refresh {
            let n = d.replies.len();
            if !d.skipped {
                for c in Tag::refresh_calls().into_iter().skip(n) {
                    self.call(Tag::of_refresh(c.method()), c);
                }
            }
            return d.split().into_iter().for_each(|d| self.take(d));
        }
        // 束ねたパラメータの get: 1 つずつ Get として受ける。途中の誤り（消えたパラメータなど）で止まったら、返事の無い
        // ものは 1 つずつ頼み直す（先頭で止まって返事が 1 つでも同じ。束ねた要求は Gets の印で見分ける）
        if d.tag == Tag::Gets {
            let asked: Vec<String> = d
                .replies
                .iter()
                .filter_map(|r| get_param(&r.call).map(String::from))
                .collect();
            let stopped = d.error().is_some() && !d.skipped;
            let mut d = d;
            d.tag = Tag::Get;
            d.split_same().into_iter().for_each(|d| self.take(d));
            if stopped {
                for p in self.d.ses.params.clone() {
                    if !asked.contains(&p) && !p.contains(GONE) {
                        self.call(Tag::Get, Call::Get(GetReq::One(p)));
                    }
                }
            }
            return;
        }
        self.d.rev += 1;
        let changes = d.tag == Tag::Load;
        if changes {
            self.d.sys_gen += 1;
        }
        let ms = d.ms;
        // 解析のパネルの別の窓に写すため、読んだ文書を覚える。系を変えたかは最初の呼び出しで
        // 決める（後ろに付けた読み直しの誤りでは、系は変わっている）
        if changes {
            if d.replies.first().is_some_and(|r| r.result.is_ok()) {
                self.d.popup_doc.track(&d);
            } else {
                self.d.popup_doc.failed(d.gen());
            }
        }
        if d.error().is_some() {
            return self.take_error(&d);
        }
        let text = trf(
            "{} done ({} ms)",
            &[
                &method_label(&d.replies[0].method).unwrap_or(&d.replies[0].method),
                &fmt_num((ms * 10.0).round() / 10.0),
            ],
        );
        let typed = d.take_typed();
        let (call, v) = d.take_first();
        if let Some(text) = self.on_reply(&d, call, (v, typed), ms, text) {
            self.set_done_status(&d.tag, text);
        }
    }

    /// 誤りの返事: 解析の結果・欄・長い計算のパネルに誤りを入れ、下の行に出す
    fn take_error(&mut self, d: &Done) {
        let Some((method, e)) = d.error() else {
            return;
        };
        let why = super::status::plain_error(e);
        let asked = (d.tag == Tag::Get).then(|| get_param(&d.replies[0].call));
        // 画面が自分で頼む要求（状態の一覧など）の名前は、画面に無い言葉なので出さない
        let text = match (asked.flatten(), method_label(method)) {
            (Some(p), _) => trf(
                "{} is not a parameter of this system (choose one from the list, such as 2.t for the thickness of surface 2)",
                &[&p],
            ),
            (None, Some(m)) => format!("{m}: {why}"),
            (None, None) => why,
        };
        if let Some(k) = d.tag.run_kind() {
            // そこまでの結果を返さない種類は、止めると「中断」の誤りで返る
            if !k.keeps_partial() && e.is("cancelled") {
                self.run_stopped(k, d.ms / 1000.0);
                self.info(trf("{}: stopped", &[&tr(k.label())]));
                return;
            }
            self.run_done(k, d.ms / 1000.0, Err(e.to_string()));
        }
        match &d.tag {
            // 系の膜ファイルが読めない: 前に開いた系の膜の候補を残さない
            Tag::Coatings => {
                self.d.p.ld.coats = Default::default();
                self.d.p.sys_tables.failed(e);
            }
            Tag::SourceWaves => self.d.p.sys_tables.waves.failed(&e.to_string()),
            Tag::SourceAperture => self.d.p.sys_tables.waves.ap.done(Err(e.to_string())),
            Tag::FitCamera => self.d.p.sys_tables.waves.cam.done(Err(e.to_string())),
            Tag::FitCheck => self.d.p.sys_tables.waves.checked(None),
            Tag::Notices => {
                self.d.sys.notices.took(None);
            }
            Tag::GlassNear | Tag::GlassSwaps => self.took_near(&d.tag, Err(&e.to_string())),
            Tag::MechCheck => self
                .d
                .sys
                .took_mech_check(serde_json::json!({ "error": e.to_string() })),
            Tag::Analyze(id) => {
                self.d.results.entry(*id).or_default().error = Some(e.to_string());
            }
            Tag::Get => {
                if let Some(p) = get_param(&d.replies[0].call) {
                    self.d.sys.param_vals.remove(p);
                }
            }
            Tag::Focus => self.d.doc.focusing = None,
            Tag::WriteBack => {
                self.d.sys.asked_back = None;
                self.d.sys.paste = None;
                self.d.param_back = false;
                self.drop_waiting();
                self.read_params();
                self.give_up_run(&lensbench_core::i18n::tr(e));
            }
            // 開けなかったファイルは最近のファイルから外す。ガラスが無いなら案内を出す。ほかの理由で
            // 読めなければ開く前の文書に戻す
            Tag::Load => {
                let combo = matches!(self.d.sys.loading, sys_copy::Loading::Combo(..));
                self.d.sys.loading = Default::default();
                self.d.combo_hist.land(false);
                if combo && self.rows_failed(&text) {
                    return;
                }
                if missing_glass_of(e, e.code.as_deref()).is_none() {
                    self.revert_open();
                }
                if let Some(f) = load_file(&d.replies[0].call) {
                    let f = f.display().to_string();
                    self.s.recent.retain(|x| x != &f);
                    if let Some(name) = missing_glass_of(e, e.code.as_deref()) {
                        let m = self.d.missing_glass.get_or_insert_with(Default::default);
                        let same = m
                            .model
                            .as_ref()
                            .is_some_and(|p| p.display().to_string() == f);
                        if !same {
                            *m = MissingGlass {
                                file: PathBuf::from(&f),
                                ..Default::default()
                            };
                        }
                        if !m.names.contains(&name) {
                            m.names.push(name);
                        }
                        if same && m.tries < 64 {
                            // 代用した写しにまだ無いガラスがある: それも代用して読み直す
                            self.open_model_glass();
                            return;
                        }
                    }
                }
            }
            Tag::Follow => self.d.following = false,
            Tag::UserCatalog(_) => self.p.cat_save.note = Some((e.to_string(), true)),
            Tag::CatalogFill => self.p.fill.failed(e),
            _ => {}
        }
        self.d.status_err = Some((d.tag.clone(), text.clone()));
        let hint = super::status::error_hint(e);
        self.fail(text);
        // 案内と符号は、訳した後の文に結びつける（文が変われば出さない）
        let shown = self.d.status.text.clone();
        self.d.status_hint = hint.filter(|h| !shown.contains(h.as_str())).map(|h| {
            let c = e.code.as_deref().unwrap_or_default();
            (shown.clone(), format!("{h}\n[{c}]"))
        });
    }

    /// うまくいった返事を状態に入れる。下の行に出す文を返す（None は出さない。画面が自分で頼んだ途中の要求など）
    fn on_reply(
        &mut self,
        d: &Done,
        call: Call,
        (v, typed): (Value, Option<Answer>),
        ms: f64,
        mut text: String,
    ) -> Option<String> {
        let got = get_param(&call).map(str::to_string);
        let params = into_params(call);
        // serve の元に戻す段の写し（段の一覧が付いた返事はどれも）
        let moved = matches!(d.tag, Tag::Undo);
        (self.d.serve_hist).absorb(&v, &self.d.combo_hist.sent, moved);
        match d.tag {
            // 比べる相手の解析は take_replies が先に受け取る（ここへは来ない）
            Tag::Compare(..) => return None,
            Tag::Optimize
            | Tag::Swap
            | Tag::Tolerance
            | Tag::Zoom
            | Tag::Thermal
            | Tag::RunAnalysis(_) => {
                let k = d.tag.run_kind()?;
                return Some(self.job_done(k, (v, typed), ms, text));
            }
            Tag::Glasses | Tag::Lenses | Tag::UserCatalog(_) | Tag::CatalogFill => {
                return Some(self.catalog_done(d, v, ms, text));
            }
            Tag::Load | Tag::Surfaces => {
                return self.system_done(d, (v, typed), text);
            }
            Tag::Info => self.d.sys.info = Some(v),
            Tag::Follow => {
                self.followed(&v);
                return None;
            }
            Tag::Undo => {
                self.absorb_rev();
                self.undone(&v, d.replies[0].method == "undo");
                return None;
            }
            Tag::Coatings => {
                self.d.p.ld.coats = std::sync::Arc::new(coat_choices(&v));
                if v.get("tables").is_some() {
                    self.d.p.sys_tables.took(&v["tables"]);
                }
                return None;
            }
            Tag::GlassNear | Tag::GlassSwaps => {
                self.took_near(&d.tag, Ok(&v));
                return None;
            }
            Tag::MechCheck => {
                self.d.sys.took_mech_check(v);
                return None;
            }
            Tag::SourceWaves => {
                self.d.p.sys_tables.waves.took(&v);
                // 合わせた印（`fitted`）は文書の操作で当てる（波長は次の画面で欄から）
                let marks: Vec<lensbench_project::doc_ops::DocOp> = v["ops"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|o| o["fields"].get("fitted").is_some())
                    .filter_map(|o| serde_json::from_value(o.clone()).ok())
                    .collect();
                if !marks.is_empty() {
                    if let Err(e) = self.apply_doc_ops(&marks) {
                        self.d.p.sys_tables.waves.failed(&e);
                    }
                }
                return None;
            }
            Tag::FitCheck => {
                self.d.p.sys_tables.waves.checked(Some(&v));
                return None;
            }
            Tag::ZoomFromStates => {
                self.take_zoom_fill(&v);
                return None;
            }
            Tag::Notices => {
                if let Some(e) = self.d.sys.notices.took(Some(&v)) {
                    // もう出ている誤りは上書きしない（一覧には出る）
                    if !self.d.status.error {
                        self.fail(e);
                    }
                }
                return None;
            }
            // 開口・アポダイゼーション（状態が開口を持てばその状態）、カバーガラス・フランジバックの操作を文書に当てる
            Tag::SourceAperture | Tag::FitCamera => {
                let ops: Result<Vec<lensbench_project::doc_ops::DocOp>, _> =
                    serde_json::from_value(v["ops"].clone());
                let r = ops
                    .map_err(|e| e.to_string())
                    .and_then(|ops| self.apply_doc_ops(&ops));
                let w = &mut self.d.p.sys_tables.waves;
                let q = if d.tag == Tag::FitCamera {
                    &mut w.cam
                } else {
                    &mut w.ap
                };
                q.done(r.map(|()| lensbench_gui_model::sys_fields::notes_of(&v)));
                return None;
            }
            Tag::Analyze(id) => {
                let cmd = params["cmd"].as_str().unwrap_or_default().to_string();
                let gen = self.d.rev;
                let r = self.d.results.entry(id).or_default();
                let coarse = std::mem::take(&mut r.coarse.arriving);
                // 前の結果は同じ解析・同じ設定のとき（系を変えたときの差）だけ。設定を変えたら出さない。
                // 粗い格子の下書き（[`super::timing::Coarse`]）は前の結果にせず、その前の本来の結果を残す
                // （params も本来の格子のまま。本来の結果が来たらそれと比べる）
                let was_coarse = r.coarse.shown.is_some();
                if !was_coarse {
                    r.prev_gen = r.gen;
                }
                if coarse {
                    if !was_coarse {
                        (r.prev, r.prev_typed) = if r.cmd == cmd {
                            (r.value.take(), r.typed.take())
                        } else {
                            (None, None)
                        };
                    }
                    r.coarse.shown = Some(ms);
                } else {
                    let same = r.cmd == cmd && r.params == params;
                    (r.prev, r.prev_typed) = match (same, was_coarse) {
                        (false, _) => (None, None),
                        (true, true) => (r.prev.take(), r.prev_typed.take()),
                        (true, false) => (r.value.take(), r.typed.take()),
                    };
                    r.params = params;
                    r.coarse.shown = None;
                }
                r.cmd = cmd;
                r.value = Some(v);
                r.typed = match typed {
                    Some(Answer::Analysis(t)) => Some(*t),
                    _ => None,
                };
                // 粗い格子の時間は軽さの目安（[`Core::light`]）にしない。変更からの時間は本来の結果で測る
                if !coarse {
                    r.ms = ms;
                    r.latency = r.edit.take().map(|t| t.elapsed().as_secs_f64() * 1e3);
                    r.done_at = Some(web_time::Instant::now());
                }
                r.error = None;
                r.gen = gen;
                r.sys_gen = self.d.sys_gen;
            }
            Tag::Get => {
                if let (Some(p), Some(x)) = (got.as_deref(), v["value"].as_f64()) {
                    self.d.sys.param_vals.insert(p.to_string(), x);
                    if !self.d.ses.params.iter().any(|q| q == p) {
                        self.d.ses.params.push(p.to_string());
                    }
                }
                return None;
            }
            // take の頭で分けて回すので来ない
            Tag::Refresh | Tag::Gets => {}
            // 書き出しの注意（.zmx に書けなかったもの・熱の構成の注意）
            Tag::Write => {
                let mut v = v;
                self.d.p.sets().zmx_notes_into(&mut v);
                let notes: Vec<String> = v["notes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str().map(lensbench_core::i18n::tr))
                    .collect();
                if !notes.is_empty() {
                    text = notes.join("\n");
                }
            }
            Tag::Drawing => {
                let n = v["elements"].as_array().map_or(0, |a| a.len());
                text = trf(
                    "Wrote {} element drawing(s) to {}",
                    &[
                        &n.to_string(),
                        &v["written"][0].as_str().unwrap_or_default(),
                    ],
                );
            }
            Tag::Report => {
                text = trf(
                    "Wrote the system report to {}",
                    &[&v["written"].as_str().unwrap_or_default()],
                );
            }
            Tag::LayoutExport => {
                text = trf(
                    "Exported the layout to {}",
                    &[&v["written"].as_str().unwrap_or_default()],
                );
                // 簡易外形で書いた機構部品など
                for n in v["notes"].as_array().into_iter().flatten() {
                    let n = n.as_str().unwrap_or_default();
                    text = format!("{text}\n{}", lensbench_core::i18n::tr(n));
                }
            }
            Tag::SurfData(j) => {
                self.d.p.ld.insp.set(j, v);
                return None;
            }
            Tag::WriteBack => {
                let done = self.paste_back(&v);
                self.d.param_back = false;
                if !matches!(done, Ok(true)) {
                    // 書けなかった値は、見るパラメータの欄も今の値に戻す
                    self.read_params();
                }
                match done {
                    Ok(_) => self.settle_run(),
                    Err(e) => {
                        self.drop_waiting();
                        // 誤りの色のまま残す（下の注意の文で上書きしない）
                        self.give_up_run(&e);
                        self.fail(e);
                        return None;
                    }
                }
                let notes: Vec<String> = v["notes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str().map(lensbench_core::i18n::tr))
                    .collect();
                if notes.is_empty() {
                    return Some(String::new());
                }
                text = notes.join("\n");
            }
            Tag::SaveRange => {
                text = trf(
                    "Exported to {}",
                    &[&v["written"].as_str().unwrap_or_default()],
                );
            }
            Tag::Layout => {
                self.d.layout_data = Some(combo::LayoutAnswer::new(v, typed));
                self.d.layout_old = false;
                // 前の図の誤り（別の系で残った重ねる経路など）は、図が描けたら消す
                self.set_done_status(&d.tag, String::new());
                return None;
            }
            // 下書きの Worker の分（tick で受け取る）
            Tag::Preview
            | Tag::LensPreview(_)
            | Tag::Folders
            | Tag::CadStep
            | Tag::CatalogStep
            | Tag::OpenDoc
            | Tag::AddStates => return None,
            // 先頭で受け取る（ここには来ない）
            Tag::PopupDoc => return None,
            Tag::Focus => {
                // 同じプロセスの計算は型の答え（JSON は null）
                let v = match typed {
                    Some(Answer::Analysis(t)) => t.to_json().unwrap_or(Value::Null),
                    _ => v,
                };
                self.focus_from(&v);
                return None;
            }
            Tag::Configs => {
                // 別の系を開いて、重ねていた構成・状態・BS の経路が無くなった: 開いたときのレイアウトは
                // 前の選択で頼んで誤りになっているので、選択を外して頼み直す（誤りは同じ要求の成功で消える）
                if self.d.overlay.update(&v) {
                    self.request_layout();
                }
                return None;
            }
        }
        Some(text)
    }

    /// 系を開いた・変えた・読み直した返事（面の表・要約）。下の行に出す文を返す
    fn system_done(
        &mut self,
        d: &Done,
        (v, typed): (Value, Option<Answer>),
        mut text: String,
    ) -> Option<String> {
        match d.tag {
            Tag::Load => {
                self.opened();
                self.d.combo_hist.land(true);
                if d.replies[0].method == "reload" {
                    text = tr("Reloaded").into();
                }
                // 読んだときの注意（プロジェクトの展開・分散式・.zmx の読めなかった行など）は履歴へ、下の行には数
                let notes: Vec<String> = v["notes"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str())
                            .map(lensbench_core::i18n::warning)
                            .collect()
                    })
                    .unwrap_or_default();
                if !notes.is_empty() {
                    text = trf(
                        "{} ({} notes, click for the history)",
                        &[&text, &notes.len()],
                    );
                    self.note_history(notes);
                }
                if let Some(m) = self.d.missing_glass.take() {
                    if m.model.is_some() {
                        let names = m.names.join(lensbench_gui_base::i18n::tr(", "));
                        text = trf(
                            "Opened with model glasses (nd, νd) in place of {} (the original file is unchanged; use Save As)",
                            &[&names],
                        );
                    }
                }
                self.sync_names();
                self.d.sys.loaded = std::mem::take(&mut self.d.sys.loading);
                let loaded = std::mem::take(&mut self.d.sys.loaded);
                self.rows_built(&loaded);
                self.d.sys.loaded = loaded;
                self.on_loaded(v);
            }
            Tag::Surfaces => {
                // 同じプロセスの計算は型のまま、Web 版は JSON を型に読む
                let view = match typed {
                    Some(Answer::Surfaces(t)) => Ok(*t),
                    _ => views::read::<SurfacesView>(&v).map_err(|e| format!("surface: {e}")),
                };
                // 要約の面の数も今の系に（読み込み時のままにしない）
                if let (Some(sum), Ok(t)) = (self.d.sys.summary.as_mut(), &view) {
                    sum["surfaces"] = json!(t.surfaces.len());
                }
                let (rows, units) = match view.map(lens_data::parse_view) {
                    Ok(x) => x,
                    Err(text) => {
                        self.fail(text);
                        return None;
                    }
                };
                self.sync_names();
                self.d.sys.put_units(units, self.d.doc.trail());
                self.d.p.ld.insp.stale();
                self.d.sys.put_rows(rows);
                self.d.doc.sync();
                self.d.combo_hist.signs = self.sys_faces().signs(&self.d.sys.ld_rows);
                if (self.d.sys.gaps.as_ref()).is_none_or(|g| self.d.doc.is_at(&g.mark)) {
                    self.d.sys.typed.clear();
                }
                // 同梱のカタログ（屈折率だけ）から取ったガラスがあれば知らせる
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let mats: Vec<&str> = self
                        .d
                        .sys
                        .ld_rows
                        .iter()
                        .map(|r| r.material.as_str())
                        .collect();
                    let used = crate::builtin_glass::used(
                        &mats,
                        &crate::worker::agf_names(&self.s.glass_dirs),
                    );
                    if !used.is_empty() && !self.d.status.error {
                        let text = lensbench_gui_model::notices::builtin_text(&used);
                        // 前回の続きを戻した・設定の指す物が無くなった知らせは残す（ガラスは注意の一覧にも出る）
                        if self.d.load_said.as_ref() == Some(&self.d.status.text) {
                            self.note_history(vec![text]);
                        } else {
                            self.info(text);
                        }
                    }
                    self.d.sys.builtin_glass = used;
                }
                return None;
            }
            _ => {}
        }
        Some(text)
    }

    /// ガラス・カタログの返事。下の行に出す文を返す
    fn catalog_done(&mut self, d: &Done, v: Value, ms: f64, mut text: String) -> String {
        match d.tag {
            Tag::Glasses => {
                self.browser
                    .list
                    .set_glasses(lensbench_gui_model::catalog::parse_glasses(&v));
                self.ld_glasses = std::sync::Arc::new(
                    self.browser
                        .list
                        .glasses
                        .iter()
                        .map(|g| g.choice())
                        .collect(),
                );
                text = trf("{} glasses", &[&self.browser.list.glasses.len()]);
            }
            Tag::Lenses => {
                // 選んでいた品は一覧の中で探し直す（set_lenses）。断面は捨てて頼み直す
                // （同じ番号の行でも別の玉かもしれない。作りかけの結果も受け取らない）
                let t0 = web_time::Instant::now();
                self.browser
                    .list
                    .set_lenses(lensbench_gui_model::catalog::parse_lenses(v));
                self.browser.rows_ms = t0.elapsed().as_secs_f64() * 1e3;
                self.browser.preview = None;
                self.preview_req = None;
                let bad = self
                    .browser
                    .list
                    .lenses
                    .iter()
                    .filter(|l| l.error.is_some())
                    .count();
                text = if bad > 0 {
                    trf(
                        "{} catalog lenses, {} unreadable ({} ms)",
                        &[&self.browser.list.lenses.len(), &bad, &fmt_num(ms.round())],
                    )
                } else {
                    trf(
                        "{} catalog lenses ({} ms)",
                        &[&self.browser.list.lenses.len(), &fmt_num(ms.round())],
                    )
                };
            }
            Tag::UserCatalog(op) => {
                self.p.cat_save.draft.take(&v);
                text = match op {
                    CatOp::Add => trf(
                        "Saved to {}: {}",
                        &[
                            &v["catalog"].as_str().unwrap_or_default(),
                            &v["added"].as_str().unwrap_or_default(),
                        ],
                    ),
                    CatOp::Edit => trf("Updated {}", &[&v["catalog"].as_str().unwrap_or_default()]),
                    CatOp::Items => text,
                };
                // Web 版: ブラウザに残すユーザーカタログのフォルダは、最初に保存したときにレンズのフォルダに足す
                #[cfg(target_arch = "wasm32")]
                if op == CatOp::Add {
                    let d = crate::web_store::USER_CATALOGS.to_string();
                    if v["catalog"].as_str().is_some_and(|c| c.starts_with(&d)) {
                        super::folders::add_dir(&mut self.s.lens_dirs, &d);
                    }
                }
                if op != CatOp::Items {
                    self.p.cat_save.note = Some((text.clone(), false));
                    // カタログブラウザに並ぶカタログなら一覧を読み直す
                    self.refresh_catalog();
                }
            }
            Tag::CatalogFill => {
                self.p.fill.done(&v);
                text = trf(
                    "Completed {} {} and saved to {}",
                    &[
                        &v["vendor"].as_str().unwrap_or_default(),
                        &v["item"].as_str().unwrap_or_default(),
                        &v["catalog"].as_str().unwrap_or_default(),
                    ],
                );
                // 補足のカタログのフォルダをレンズのフォルダに足し、一覧を読み直す
                if let Some(d) = crate::fill::fill_dir() {
                    super::folders::add_dir(&mut self.s.lens_dirs, &d.display().to_string());
                }
                self.refresh_catalog();
            }
            _ => {}
        }
        text
    }

    /// 長い計算が終わった: 結果を実行の履歴に入れる。下の行に出す文を返す
    fn job_done(
        &mut self,
        k: RunKind,
        (v, typed): (Value, Option<Answer>),
        ms: f64,
        text: String,
    ) -> String {
        use crate::run_data::RunResult;
        use std::sync::Arc;
        let r = match (k, typed) {
            (RunKind::Optimize, Some(Answer::Optimize(r))) => Ok(RunResult::Optimize(Arc::new(*r))),
            (RunKind::Swap, Some(Answer::Swap(r))) => Ok(RunResult::Swap(Arc::new(*r))),
            (RunKind::Tolerance, Some(Answer::Tolerance(r))) => {
                Ok(RunResult::Tolerance(Arc::new(*r)))
            }
            (RunKind::Zoom, Some(Answer::Zoom(r))) => Ok(RunResult::Zoom(Arc::new(*r))),
            (RunKind::Thermal, Some(Answer::Thermal(r))) => Ok(RunResult::Thermal(Arc::new(*r))),
            (k, _) => RunResult::read(k, &v),
        };
        let counted = matches!(&r, Ok(RunResult::Swap(r)) if r.results.is_none());
        self.run_done(k, ms / 1000.0, r);
        let t = fmt_num((ms * 10.0).round() / 10.0);
        match k {
            // 数えただけ
            RunKind::Swap if counted => text,
            RunKind::Swap => trf("Lens swap done ({} ms)", &[&t]),
            RunKind::Optimize => trf("Optimization done ({} ms)", &[&t]),
            RunKind::Tolerance => trf("Tolerance done ({} ms)", &[&t]),
            RunKind::Zoom => trf("Zoom curves done ({} ms)", &[&t]),
            RunKind::Thermal => trf("Thermal states made ({} ms)", &[&t]),
            RunKind::Nsc | RunKind::Pst | RunKind::Ghost | RunKind::Script => {
                trf("{} done ({} ms)", &[&tr(k.label()), &t])
            }
        }
    }

    /// 要求がうまくいったときの下の行。画面が自分で頼んだ要求（[`Tag::quiet`]）は、同じ要求が出した誤りを
    /// 消すだけで、利用者の操作の結果（元に戻した・保存したなど）を上書きしない
    pub(super) fn set_done_status(&mut self, tag: &Tag, text: String) {
        if !tag.quiet() {
            self.d.status_err = None;
            // 文書を読み終えても、設定の指す物が無くなった・前回の続きを戻した知らせは消さない
            let note = matches!(tag, Tag::Load).then(|| self.d.load_note.take());
            let note = note.flatten();
            if note.is_some() {
                self.d.load_said.clone_from(&note);
            }
            self.info(note.unwrap_or(text));
            return;
        }
        if self.d.status_err.as_ref().is_some_and(|(t, _)| t == tag) {
            if let Some((_, e)) = self.d.status_err.take() {
                if self.d.status.error && self.d.status.text == e {
                    self.d.status = Status::default();
                }
            }
        }
    }
}

/// serve の coatings の available（系で使える膜の名前と由来）を、レンズデータの膜の列の候補に
pub(super) fn coat_choices(v: &Value) -> Vec<lens_data::GlassChoice> {
    v["available"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let name = c["coat"].as_str()?.to_string();
            let desc = match c["origin"].as_str().unwrap_or_default() {
                "system" => tr("system settings").to_string(),
                "store" => tr("shared store").to_string(),
                o => o.to_string(),
            };
            Some(lens_data::GlassChoice {
                name,
                desc,
                ..Default::default()
            })
        })
        .collect()
}
