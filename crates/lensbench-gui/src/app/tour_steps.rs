//! 通し確認（--tour）の各段の操作（app.rs から分けた）

use super::*;
use lensbench_gui_model::overlay::Kind as OverlayKind;

impl App {
    /// 通し確認を 1 フレーム進める
    pub(super) fn tour_frame(&mut self, ctx: &egui::Context) {
        let Some(mut t) = self.tour.take() else {
            return;
        };
        ctx.request_repaint();
        // カタログの一覧の読み込み（下書きの worker）も待つ（待たないと、組合せの段がレンズの一覧の無いうちに進む）
        let busy = self.c.busy() || self.c.browser.lenses_pending || self.c.browser.glasses_pending;
        if t.timed_out() {
            t.errors.push(format!("{} で時間切れ", t.step.name()));
            t.step = Step::Done;
        }
        if t.step != Step::Done {
            if t.take_shot(ctx) {
                // 撮れた。次の段へ
            } else if t.ready(busy) {
                if self.c.d.status.error {
                    t.errors
                        .push(format!("{}: {}", t.step.name(), self.c.d.status.text));
                    self.c.d.status.error = false;
                }
                if !t.acted {
                    t.acted = true;
                    let dir = t.dir.clone();
                    self.tour_act(ctx, t.step, &dir);
                } else {
                    t.request_shot(ctx);
                }
            }
        }
        if t.step == Step::Done {
            t.finish();
            // 通し確認は保存していない変更があっても聞かずに閉じる（ここで tour を外すので close_guard の tour の除外は
            // 効かない）
            self.c.close_ok = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            self.tour = Some(t);
        }
    }

    /// 通し確認の各段の操作
    pub(super) fn tour_act(&mut self, ctx: &egui::Context, step: Step, dir: &Path) {
        match step {
            Step::Open | Step::Done => {}
            Step::Analysis => self.run_all(),
            Step::MtfMap => {
                // MTF マップのパネルを足して計算する（開いた例の系、周波数は遮断の 1/10・1/4・1/2）
                let cfg = AnaCfg::new("mtf-map");
                let id = self.add_pane(Kind::Analysis(cfg.clone()));
                self.focus(id);
                self.c.run(id, &cfg);
            }
            Step::States => self.tour_states(ctx),
            Step::Coatings => self.tour_coatings(ctx),
            Step::CoatingCurve => {
                // 膜の特性のパネルを足して計算する（前の段のフィルタの膜の面、入射角 0〜90°）
                let cfg = AnaCfg::new("coating-curve");
                let id = self.add_pane(Kind::Analysis(cfg.clone()));
                self.focus(id);
                self.c.run(id, &cfg);
            }
            Step::UndoOpen => {
                // ズームの例を開く前の段まで戻す: 開く前の組合せ（干渉計）に戻る
                let n = self.c.undo_list(true).len();
                self.c.undo(true, n);
                self.dispatch(ctx, Msg::FocusKind(Kind::Layout));
            }
            Step::TwoDocs => {
                // 空でない文書の「開く」は新しいタブ: ズームの例を 2 つ目のタブに開く
                let p = crate::tour::zoom_sample(dir);
                self.c.open_doc(&p);
                self.dispatch(ctx, Msg::FocusKind(Kind::Layout));
            }
            Step::Zoom => self.tour_zoom(ctx, dir),
            Step::FocusCurve => self.tour_focus_curve(ctx),
            // ズームの例の状態（wide・mid・tele）をマルチコンフィグの表で見せる
            Step::MultiConfig => self.dispatch(ctx, Msg::FocusKind(Kind::MultiConfig)),
            Step::Encircled | Step::LineSpread => {
                // 包囲エネルギー（回折限界の破線つき）・線像と縁像のパネルを足して計算する（開いた例の系）
                let mut cfg = AnaCfg::new(if step == Step::Encircled {
                    "encircled"
                } else {
                    "line-spread"
                });
                if step == Step::Encircled {
                    cfg.args.insert("diff_limit".into(), "true".into());
                }
                let id = self.add_pane(Kind::Analysis(cfg.clone()));
                self.focus(id);
                self.c.run(id, &cfg);
            }
            // 開いた系に解析のパネルを足して計算する（既定の設定）
            Step::ZernikeField | Step::Cardinal | Step::Prescription | Step::UniversalPlot => {
                let cmd = match step {
                    Step::Cardinal => "cardinal",
                    Step::Prescription => "prescription",
                    Step::UniversalPlot => "universal-plot",
                    _ => "zernike-field",
                };
                let cfg = AnaCfg::new(cmd);
                let id = self.add_pane(Kind::Analysis(cfg.clone()));
                self.focus(id);
                self.c.run(id, &cfg);
            }
            Step::Pst => {
                self.dispatch(ctx, Msg::ZoomArea(crate::layout::Area::Figure));
                // 迷光の PST を実行のパネルで回す（干渉計の系、光源の角度は既定）
                self.dispatch(ctx, Msg::Run(RunAct::Open(RunKind::Pst)));
                // 図と経路の表が見えるように、カードをボードいっぱいに
                self.tour_big(RunKind::Pst);
            }
            Step::ComboBeams => {
                self.c.d.p.board_ui.big = None;
                if self.tour_result(RunKind::Pst).is_none() {
                    self.c.fail("迷光の PST の結果がない");
                }
                // 光束（試験・参照の腕）と仕上げ（縁・面）の行を入れ、光束を選んで右の設定に出す
                self.tour_ops(lensbench_gui_model::beams::tour_sample);
                self.tour_ops(lensbench_gui_model::finish::tour_sample);
                self.c.d.overlay.items.clear();
                self.dispatch(ctx, Msg::FocusKind(Kind::Layout));
                let beam = lensbench_docedit::selection::Pick::Beam("test_arm".into());
                self.dispatch(ctx, Msg::Pick(beam));
            }
            Step::ComboFinishes => {
                // 最初の仕上げを選んでプロパティに出す
                let names = lensbench_docedit::selection::Names::of(self.c.d.doc.truth_ref());
                if let Some(at) = names.finishes.into_iter().next() {
                    let pick = lensbench_docedit::selection::Pick::Finish(at);
                    self.dispatch(ctx, Msg::Pick(pick));
                }
            }
            Step::Pop => {
                // 簡易 POP のパネルを足して計算する（像面の前の面から像面まで）
                let cfg = AnaCfg::new("pop");
                let id = self.add_pane(Kind::Analysis(cfg.clone()));
                self.focus(id);
                self.c.run(id, &cfg);
                // 図が切れないように、カードをボードいっぱいに
                self.c.d.p.board_ui.big = Some(id);
            }
            Step::Catalog => {
                // 撮り終えた解析のパネルは閉じる（後の図の結果の列を、開いた時のカードだけにする）。重い解析
                // （包囲エネルギー・線像・MTF マップ）は開いたままだと後の段で系を変えるたびに計算し直し、収差の大きい系
                // （FreeEdit の単レンズ）では MTF マップだけで 1 分近くかかる
                self.tour_close_analyses(&[
                    "zernike-field",
                    "cardinal",
                    "prescription",
                    "universal-plot",
                    "encircled",
                    "line-spread",
                    "mtf-map",
                ]);
                if let Some(id) = self.pane_of(|k| matches!(k, Kind::Catalog)) {
                    self.focus(id);
                }
                self.c.refresh_catalog();
                // 1 件目を選んで、下に断面を出す
                self.c.browser.list.parts.sel = Some(0);
            }
            Step::Combo => self.tour_combo(),
            Step::Build => {
                let p = self.c.d.doc.project();
                self.c.build_combo(p);
            }
            Step::Layout => {
                // レイアウト図: 2 枚目を選び、1 枚目の後の空気の寸法を選ぶ
                self.dispatch(ctx, Msg::FocusKind(Kind::Layout));
                // 1 枚目の後の空気の寸法を、その場で書き換えるところ
                let rows = self.c.d.doc.view();
                self.c
                    .d
                    .p
                    .combo_view
                    .start_edit(self.c.d.core.doc.win(&rows), 0);
            }
            Step::Layout3d => {
                // 3D 表示: 2 枚目を選んだまま
                self.c.select_elem(1);
                self.c.d.ses.view_plane = ViewPlane::D3;
                self.c.request_layout();
            }
            Step::LensData => self.tour_lens_data(ctx),
            Step::LensDataTree => self.tour_lens_data_tree(ctx),
            Step::ComboSpot => self.tour_combo_spot(),
            Step::Optimize => self.tour_optimize(ctx),
            Step::OptApply => self.tour_opt_apply(),
            Step::Swap => self.tour_swap(ctx),
            Step::SwapInsert => self.tour_swap_insert(),
            Step::Tolerance => self.tour_tolerance(ctx),
            Step::Param => {
                self.c.d.p.board_ui.big = None;
                // 「組む」に戻り、右はシステムのプロパティのパラメータの節、結果の列はスポット図
                self.dispatch(ctx, Msg::Space(Space::Build));
                self.dispatch(ctx, Msg::SystemSec(crate::sysset::Sec::Params));
                if let Some(id) =
                    self.pane_of(|k| matches!(k, Kind::Analysis(a) if a.cmd == "spot"))
                {
                    self.c.d.p.board_ui.show(id);
                }
                // 1 枚目の後の空気を少し動かす（解析は自動で計算し直し、前との差が出る）
                self.c.d.ses.params = vec!["1.t".into()];
                self.c.read_params();
                self.c.d.pending_set.insert("1.t".into(), 2.5);
            }
            Step::Glasses => self.tour_glasses(ctx),
            Step::Window => self.tour_window(),
            Step::Palette => {
                self.open_palette(None);
                self.palette.query = "spot".into();
            }
            Step::English => {
                self.palette.open = false;
                self.dispatch(ctx, Msg::Lang(Lang::En));
                self.dispatch(ctx, Msg::Theme(Mode::Light));
            }
            Step::Settings => self.tour_settings(ctx),
            Step::Interferometer => self.tour_interferometer(ctx),
            Step::Nsc => {
                // 非順次の追跡を実行のパネルで回す。枝はレイアウト図にも重なる（見せ方の既定）
                if let Some(cfg) = self.c.d.p.ana.cfg_mut(RunKind::Nsc) {
                    cfg.args.insert("grid".into(), "11".into());
                }
                self.dispatch(ctx, Msg::Run(RunAct::Open(RunKind::Nsc)));
                // 図と経路の表が見えるように、カードをボードいっぱいに
                self.tour_big(RunKind::Nsc);
            }
            Step::NscLayout => {
                self.c.d.p.board_ui.big = None;
                if self.tour_result(RunKind::Nsc).is_none() {
                    self.c.fail("非順次の追跡の結果がない");
                }
                // 重ねた構成を消し、非順次の枝だけを重ねて見せる
                self.c.d.overlay.items.clear();
                self.c.request_layout();
                self.dispatch(ctx, Msg::FocusKind(Kind::Layout));
                // レイアウト図を広げる（次の段で戻す）
                self.dispatch(ctx, Msg::ZoomArea(crate::layout::Area::Figure));
            }
            Step::FreeEdit => self.tour_free_edit(ctx),
        }
    }

    /// 通し確認の段 States
    fn tour_states(&mut self, ctx: &egui::Context) {
        self.c.d.p.board_ui.big = None;
        // 干渉計の組合せに状態を足し、状態だけの系の値（物体距離）と経路（参照の腕）にする
        self.tour_doc(|q| {
            q.states = vec![lensbench_project::State {
                name: "参照".into(),
                system: serde_json::Map::from_iter([
                    ("object_distance".to_string(), json!(200.0)),
                    ("path".to_string(), json!("RR")),
                ]),
                ..Default::default()
            }];
        });
        let mut v = self.c.d.doc.gui_view().clone();
        v.set_state(Some("参照".into()));
        if let Err(e) = self.c.apply_doc_view(&[], v) {
            self.c.fail(e);
        }
        let p = self.c.d.doc.project();
        self.c.build_combo(p);
        self.dispatch(ctx, Msg::SystemSettings);
    }

    /// 通し確認の段 Coatings
    fn tour_coatings(&mut self, ctx: &egui::Context) {
        // 膜（フィルタ）の定義: バンドパスを定義して BS の膜にし、系の設定の膜の欄を開いて見せる
        self.tour_doc(|q| {
            q.coatings.insert(
                "BP633".into(),
                lensbench_project::filter::CoatSpec::Bandpass {
                    center_nm: 633.0,
                    fwhm_nm: 10.0,
                    ideal: lensbench_project::filter::Ideal {
                        t: 0.9,
                        od: 4.0,
                        width_nm: None,
                        neff: 2.0,
                        absorptive: false,
                    },
                },
            );
        });
        let p = self.c.d.doc.project();
        self.c.build_combo(p);
        self.dispatch(ctx, Msg::FocusKind(Kind::Definitions));
    }

    /// 通し確認の段 Zoom
    fn tour_zoom(&mut self, ctx: &egui::Context, dir: &Path) {
        // 3 群のズーム（例の P17）を開き、群 2・3 の移動で焦点距離 140・160・175 mm に合わせ、間を 2 点ずつたどる
        // 前の組合せは文書の段に積む（最後の段で元に戻す）
        let p = crate::tour::zoom_sample(dir);
        let _ = self.c.push_doc(trf("Open {}", &[&"P17"]));
        // 組合せとして開く（その場で作るので、続けて頼むズームは組み直した系で計算する）
        if let Err(e) = self.c.open_combo_now(&p) {
            self.c.fail(e);
        }
        let z = &mut self.c.d.p.zoom;
        z.vars = ["G2.shift", "G3.shift"]
            .map(|n| lensbench_project::ZoomVarRow {
                name: n.into(),
                ..Default::default()
            })
            .to_vec();
        z.steps = 2;
        let cands: Vec<lensbench_gui_model::run_set::zoom::Cand> =
            [("wide", "140"), ("mid", "160"), ("tele", "175")]
                .map(|(n, t)| {
                    z.states.insert(
                        n.into(),
                        lensbench_project::ZoomStateRow {
                            on: true,
                            target: t.into(),
                        },
                    );
                    (false, n.to_string())
                })
                .to_vec();
        let p = lensbench_gui_model::run_set::zoom::params(z, &cands);
        self.c.start_run(RunKind::Zoom, p, false);
        self.dispatch(ctx, Msg::FocusKind(Kind::Run(RunKind::Zoom)));
        self.tour_big(RunKind::Zoom);
    }

    /// 通し確認の段 FocusCurve
    fn tour_focus_curve(&mut self, ctx: &egui::Context) {
        // 前の段の P17 で、群 3 を動かして無限遠から 1 m まで
        let f = &mut self.c.d.p.focus;
        f.vars = vec![lensbench_project::FocusVarRow {
            name: "G3.shift".into(),
            ..Default::default()
        }];
        f.near = "1000".into();
        f.points = 6;
        let p = lensbench_gui_model::run_set::focus::params(f);
        self.c.start_run(RunKind::FocusCurve, p, false);
        self.dispatch(ctx, Msg::FocusKind(Kind::Run(RunKind::FocusCurve)));
        self.tour_big(RunKind::FocusCurve);
    }

    /// 通し確認の段 Combo
    fn tour_combo(&mut self) {
        // 正のレンズ（ガラスの玉。鏡は除く）を焦点距離の短い順に 2 枚。組合せの既定の入射瞳径 5 mm の光束が収まる径
        // （12 mm 以上）のものから選ぶ（メーカーのカタログには径 1〜2 mm の玉や凹面鏡があり、選ぶと光線がけられ・止まる）。
        // lensbench 形式のカタログの品（ファイルを参照する玉）は差し替え探索の段で差し替えられないので除く
        let b = &mut self.c.browser;
        let mut pos: Vec<lensbench_gui_model::catalog::LensRow> = b
            .list
            .lenses
            .iter()
            .filter(|l| {
                l.error.is_none()
                    && l.efl > 0.0
                    && l.diameter >= 12.0
                    && l.mirror.is_none()
                    && l.pieces >= 1
                    && l.source.is_none()
            })
            .cloned()
            .collect();
        pos.sort_by(|a, b| a.efl.total_cmp(&b.efl));
        b.list.parts.sel = b.list.lenses.iter().position(|l| Some(l) == pos.first());
        self.tour_clear();
        // カタログのパネルと同じく、足した玉の後ろへ続けて足す編集を文書の操作で当てる
        for l in pos.iter().take(2) {
            self.c.place_from_selection();
            let e = self
                .c
                .d
                .doc
                .target()
                .add_row(l, &self.c.browser.list.lenses);
            self.c.apply_cat(e);
        }
        if !self.c.d.doc.view().rows.is_empty() {
            let w = lensbench_docedit::face_edit::FaceWrite::Gap { k: 0, t: 3.0 };
            let m = self.c.face_map(&[]);
            let t = self.c.d.doc.truth();
            let r = self.c.apply_writes(&t, &m, vec![w]);
            if let Err(e) = r {
                self.c.fail(e);
            }
        }
    }

    /// 通し確認の段 LensData
    fn tour_lens_data(&mut self, ctx: &egui::Context) {
        // レイアウト図の見る面は 2D に戻す（前の段は 3D）
        self.c.d.ses.view_plane = ViewPlane::Yz;
        self.c.request_layout();
        // 面の表: 1 枚目の玉の前の面の半径を表から変え（組合せの面の上書きで作り直す）、その玉に入る
        self.c.select_elem(0);
        let ids = self.c.d.doc.view().span_ids();
        let spans = lens_data::elem_spans(
            &ids,
            &self.c.d.sys.elem_blocks,
            self.c.d.doc.view().lead_stop,
            &self.c.d.sys.ld_rows,
        );
        if let Some(Some([a, _])) = spans.first().copied() {
            self.c.combo_surface_edit(&spans, a, "semi", json!(6.0));
        }
        // 「面」の見せ方で 1 枚目の玉（ブロック）を選び、右の設定に要素の欄を出す
        self.c.s.lens_table.show = lens_data::Show::Surfaces;
        if let Some(id) = ids.first() {
            let p = &mut self.c.d.p;
            p.sel
                .set_pick(lensbench_docedit::selection::Pick::Element(id.clone()));
            p.sel.set_face(None);
        }
        self.dispatch(ctx, Msg::FocusKind(Kind::LensData));
    }

    /// 通し確認の段 LensDataTree
    fn tour_lens_data_tree(&mut self, ctx: &egui::Context) {
        // 「ブロック」の見せ方: 1 枚目の玉をその場で開き、中の面を選ぶ
        let ids = self.c.d.doc.view().span_ids();
        self.c.s.lens_table.show = lens_data::Show::Blocks;
        if let Some(id) = ids.first() {
            self.c.d.p.ld.open.insert(id.clone());
            self.c
                .d
                .p
                .sel
                .set_pick(lensbench_docedit::selection::Pick::Element(id.clone()));
            let first = self
                .c
                .d
                .sys
                .ld_blocks
                .iter()
                .find(|b| &b.name == id)
                .and_then(|b| b.surfs.first().copied());
            let all = self.c.d.doc.view().ids();
            let spans = lens_data::elem_spans(
                &ids,
                &self.c.d.sys.elem_blocks,
                self.c.d.doc.view().lead_stop,
                &self.c.d.sys.ld_rows,
            );
            self.c.d.p.sel.set_face_row(first, &all, &spans);
        }
        self.dispatch(ctx, Msg::FocusKind(Kind::LensData));
    }

    /// 通し確認の段 ComboSpot
    fn tour_combo_spot(&mut self) {
        let spot = |k: &Kind| matches!(k, Kind::Analysis(a) if a.cmd == "spot");
        // 面の表の表示を戻し、結果の列はスポット図のカードまで送る
        self.c.s.lens_table.show = lens_data::Show::Surfaces;
        self.c.d.p.ld.open.clear();
        if let Some(id) = self.pane_of(spot) {
            self.focus(id);
            self.c.d.p.board_ui.show(id);
        }
    }

    /// 通し確認の段 Optimize
    fn tour_optimize(&mut self, ctx: &egui::Context) {
        // 最適化: 像面の前の間隔を変数に、既定の RMS スポットと縁の光線の項で回す
        self.dispatch(ctx, Msg::FocusKind(Kind::Run(RunKind::Optimize)));
        let img = self.c.d.sys.ld_rows.len().saturating_sub(1);
        let o = &mut self.c.d.p.opt;
        o.vars = vec![lensbench_gui_model::run_set::opt::VarRow {
            name: format!("{}.t", img.saturating_sub(1)),
            lo: "0".into(),
            ..Default::default()
        }];
        let mut t = lensbench_gui_model::run_set::opt::TermRow::new("ray");
        t.weight = "0.1".into();
        o.terms = vec![t];
        self.c.on_run(RunAct::Start(RunKind::Optimize));
        self.tour_big(RunKind::Optimize);
    }

    /// 通し確認の段 OptApply
    fn tour_opt_apply(&mut self) {
        self.c.d.p.board_ui.big = None;
        // 結果を組合せに当てる（後の空気が変わり、系を作り直して解析も計算し直す）
        match self.tour_result(RunKind::Optimize) {
            Some(id) => {
                self.c.on_run(RunAct::Apply(id, None));
                if let Some(n) = self.c.d.p.runs.get(id).and_then(|r| r.note.clone()) {
                    self.c.fail(n);
                }
            }
            None => self.c.fail("最適化の結果がない"),
        }
    }

    /// 種類 k の実行のカードをボードいっぱいに広げる
    fn tour_big(&mut self, k: RunKind) {
        self.c.d.p.board_ui.big = self.pane_of(|x| Kind::Run(k).same(x));
    }

    /// 種類 k で見ている実行の番号（結果があるときだけ）
    fn tour_result(&self, k: RunKind) -> Option<u64> {
        let r = self.c.d.p.runs.shown(k)?;
        r.result.result.as_ref().map(|_| r.id)
    }

    /// 通し確認の段 Swap
    fn tour_swap(&mut self, ctx: &egui::Context) {
        // 差し替え探索: 2 枚目をカタログの全部（裏返しも）で差し替え、間の空気と像面までを最適化
        self.dispatch(ctx, Msg::FocusKind(Kind::Run(RunKind::Swap)));
        let (_, cands) =
            lensbench_gui_model::run_set::swap::doc::doc_project(self.c.d.doc.truth_ref());
        let sw = &mut self.c.d.p.swap;
        sw.slots = cands
            .blocks
            .iter()
            .skip(1)
            .take(1)
            .map(|b| lensbench_gui_model::run_set::swap::SlotRow {
                block: b.0.clone(),
                flip: true,
                ..Default::default()
            })
            .collect();
        // 間隔の名前は、空気に id が付いていればその id（前の段の最適化で像面の前の空気に付く）
        let gaps = &cands.gaps;
        sw.vars = [(gaps.get(1), "0.5"), (gaps.last(), "1")]
            .into_iter()
            .filter_map(|(g, lo)| {
                Some(lensbench_gui_model::run_set::swap::VarRow {
                    name: format!("{}.t", g?.0),
                    lo: lo.to_string(),
                    hi: String::new(),
                })
            })
            .collect();
        self.c.on_run(RunAct::Start(RunKind::Swap));
        self.tour_big(RunKind::Swap);
    }

    /// 通し確認の段 SwapInsert
    fn tour_swap_insert(&mut self) {
        self.c.d.p.board_ui.big = None;
        // 1 位の組を組合せに入れる（パネルの「入れる」と同じ道。系を作り直して解析も計算し直す）
        let Some(id) = self.tour_result(RunKind::Swap) else {
            self.c.fail("差し替え探索の結果がない".to_string());
            return;
        };
        // 1 位の組が誤りなら、どの組も求まっていない
        let run = self.c.d.p.runs.get(id);
        let first = match run.and_then(|r| r.result.result.as_ref()) {
            Some(crate::run_data::RunResult::Swap(r)) => {
                r.results.as_ref().and_then(|x| x.first()).cloned()
            }
            _ => None,
        };
        let why = match first {
            Some(r) => r.error,
            None => Some("差し替え探索の組がない".to_string()),
        };
        if let Some(e) = why {
            self.c.fail(format!("差し替え探索: {e}"));
            return;
        }
        let fails = self.c.fails;
        self.c.on_run(RunAct::Apply(id, Some(0)));
        if self.c.fails == fails {
            let p = self.c.d.doc.project();
            self.c.build_combo(p);
        }
    }

    /// 通し確認の段 Tolerance
    fn tour_tolerance(&mut self, ctx: &egui::Context) {
        // モンテカルロ公差: 精密の組、像面の前の間隔を補償子に、30 回
        self.dispatch(ctx, Msg::FocusKind(Kind::Run(RunKind::Tolerance)));
        let img = self.c.d.sys.ld_rows.len().saturating_sub(1);
        let t = &mut self.c.d.p.tol;
        for (k, v) in [
            ("trials", "30"),
            ("preset", "precision"),
            ("percentiles", "50, 90, 98"),
        ] {
            t.set.insert(k.into(), v.into());
        }
        // カタログの玉の公差: どのメーカーも中心厚 ±0.05 mm、外径 10 mm 未満は焦点距離 ±1%
        t.catalog_tols =
            lensbench_gui_model::run_set::tol::catalog::from_json(&serde_json::json!({
                "*": { "thickness": 0.05, "rules": [{ "dia_lt": 10, "focal_rel": 0.01 }] }
            }))
            .unwrap_or_default();
        t.opt.vars = vec![lensbench_gui_model::run_set::opt::VarRow {
            name: format!("{}.t", img.saturating_sub(1)),
            ..Default::default()
        }];
        self.c.on_run(RunAct::Start(RunKind::Tolerance));
        self.tour_big(RunKind::Tolerance);
    }

    /// 通し確認の段 Glasses
    fn tour_glasses(&mut self, ctx: &egui::Context) {
        self.dispatch(ctx, Msg::FocusKind(Kind::Glasses));
        let b = &mut self.c.browser;
        b.list.glass_sel = (!b.list.glasses.is_empty()).then_some(0);
        // アッベ図は選んだガラスの辺りを 3 倍に（目盛りが範囲に合うかを見る）
        b.glass_view = catalog::MapView::FULL;
        if let Some(g) = b.list.glass_sel.and_then(|i| b.list.glasses.get(i)) {
            if g.vd.is_finite() && g.nd.is_finite() {
                let (vd, nd) = (g.vd, g.nd);
                b.glass_view.zoom(vd, nd, 3.0);
            }
        }
    }

    /// 通し確認の段 Window
    fn tour_window(&mut self) {
        let spot = |k: &Kind| matches!(k, Kind::Analysis(a) if a.cmd == "spot");
        // MTF を別の窓に出す（本体の画面では MTF が消え、スポットが表に出る）
        if let Some(id) = self.pane_of(|k| matches!(k, Kind::Analysis(a) if a.cmd == "mtf")) {
            self.detach(id, None);
        }
        if let Some(id) = self.pane_of(spot) {
            self.focus(id);
        }
    }

    /// 通し確認の段 Settings
    fn tour_settings(&mut self, ctx: &egui::Context) {
        // 系の設定のパネル: 視野に重み、波長を 1 つ足し、エイミングを実光線に（系は自動で作り直す）
        self.dispatch(ctx, Msg::Lang(Lang::Ja));
        self.dispatch(ctx, Msg::Theme(Mode::Dark));
        // 前の段はパラメータの節まで送っているので、頭の節へ戻す
        self.dispatch(ctx, Msg::SystemSec(crate::sysset::Sec::ALL[0]));
        self.tour_doc(|q| {
            let f = &mut q.fields;
            if !f.points.is_empty() {
                f.weights.resize(f.points.len(), 1.0);
                *f.weights.last_mut().expect("視野") = 0.5;
            }
            q.wavelengths.push(crate::sysset::Wave {
                um: 0.55,
                weight: 2.0,
            });
            q.aiming = crate::sysset::Aiming::Real;
        });
    }

    /// 通し確認の段 Interferometer
    fn tour_interferometer(&mut self, ctx: &egui::Context) {
        // BS の分岐で組んだ Twyman-Green。経路 TR（試験の腕を往復して口 D へ）で、BS を選ぶ。物体高 0・0.5 mm、
        // NA 0.02、波長 0.6328 µm
        self.tour_sample(include_str!("tour_docs/twyman_green.json"), None);
        // 参照の腕（RR）も重ねて描く。光線は視野 1 の十字
        let paths = json!({ "paths": ["TR", "RR"] });
        self.c.d.overlay.update(&paths);
        for path in ["TR", "RR"] {
            self.c.d.overlay.set(OverlayKind::Path, path, true);
        }
        self.c.s.rays.own_fields = Some(vec![1]);
        self.c.s.rays.fan = "cross".into();
        let p = self.c.d.doc.project();
        self.c.build_combo(p);
        self.c.select_elem(1);
        self.dispatch(ctx, Msg::FocusKind(Kind::Layout));
    }

    /// 解析 cmds のパネルをすべて閉じる（通し確認の途中で）
    fn tour_close_analyses(&mut self, cmds: &[&str]) {
        let ids: Vec<u64> = self
            .c
            .d
            .lay
            .areas
            .tabs()
            .filter(|p| matches!(&p.kind, Kind::Analysis(c) if cmds.contains(&c.cmd.as_str())))
            .map(|p| p.id)
            .collect();
        for id in ids {
            self.c.d.lay.areas.take(id);
            self.c.d.results.remove(&id);
        }
    }

    /// 通し確認の段 FreeEdit
    fn tour_free_edit(&mut self, ctx: &egui::Context) {
        // 空の文書から面を足していく: 平面 1 枚の面の並びに半径とガラスを入れて玉にし、後ろに平面を足した文書
        self.tour_sample(
            include_str!("tour_docs/free_edit.json"),
            Some(tr("Catalog lens system")),
        );
        self.c.d.overlay.items.clear();
        let p = self.c.d.doc.project();
        self.c.build_combo(p);
        self.c.select_elem(0);
        self.dispatch(ctx, Msg::FocusKind(Kind::LensData));
    }

    /// 通し確認の段の見本の文書 json（name があれば系の名前をそれに）を置く
    fn tour_sample(&mut self, json: &str, name: Option<&str>) {
        let q = lensbench_project::Project::from_json(json).map(|mut q| {
            if let Some(n) = name {
                q.name = n.to_string();
            }
            q
        });
        let r = q
            .map_err(|e| e.to_string())
            .and_then(|q| self.c.d.doc.put_doc(q, &Default::default()));
        if let Err(e) = r {
            self.c.fail(e);
        }
    }

    /// 通し確認の段の文書の書き換え f を、正の写しに当てて差の操作で当てる
    fn tour_doc(&mut self, f: impl FnOnce(&mut lensbench_project::Project)) {
        self.tour_ops(|t| {
            let mut q = t.clone();
            f(&mut q);
            lensbench_project::doc_ops::diff(t, &q)
        });
    }

    /// 通し確認の段の文書の操作（正から作る）を当てる
    fn tour_ops(
        &mut self,
        f: impl FnOnce(
            &lensbench_project::Project,
        ) -> Result<Vec<lensbench_project::doc_ops::DocOp>, String>,
    ) {
        let t = self.c.d.doc.truth();
        let r = f(&t).and_then(|ops| self.c.apply_doc_ops(&ops));
        if let Err(e) = r {
            self.c.fail(e);
        }
    }

    /// 通し確認の段: 要素を全部外す（前の絞りとその後の空気は残す）。外すブロックを指す参照も消す
    fn tour_clear(&mut self) {
        self.tour_ops(|t| {
            let air = matches!(t.blocks.get(1), Some(lensbench_project::Block::Air { .. }));
            let keep = match lensbench_project::rows::lead_stop(t) {
                true => 1 + usize::from(air),
                false => 0,
            };
            let mut ops: Vec<_> = t.blocks[keep.min(t.blocks.len())..]
                .iter()
                .filter(|b| !b.id().is_empty())
                .map(|b| lensbench_project::doc_ops::DocOp::RemoveBlock {
                    block: b.id().to_string(),
                    air: false,
                })
                .collect();
            let mut q = lensbench_project::doc_ops::apply(t, &ops)?;
            let q1 = q.clone();
            q.blocks.truncate(keep);
            ops.extend(lensbench_project::doc_ops::diff(&q1, &q)?);
            Ok(ops)
        });
    }
}
