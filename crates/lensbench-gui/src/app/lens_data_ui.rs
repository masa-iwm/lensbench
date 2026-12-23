//! レンズデータの表・状態の表のパネルと、組合せの系の面の書き換え（app.rs から分けた）

use super::*;
use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::face_edit::{FaceAt, FaceMap};

impl Core {
    /// ガラスの候補を要素の欄（ガラス・媒質の補完）へ渡す。欄が頼んだら、まだ読んでいなければカタログを読む
    pub(super) fn share_glasses(&mut self, ctx: &egui::Context) {
        if crate::glass_edit::take_glass_request(ctx) && !self.browser.loaded {
            self.refresh_catalog();
        }
        crate::glass_edit::set_glasses(ctx, self.ld_glasses.clone());
        // カタログのカメラ・光源（検出器のセンサ・光源の欄）も同じ形で。パネルを描く前に呼ぶ（App::ui の始めの方）。
        // 最初のフレームで欄が先に読むと空の一覧（loaded が偽）で、頼みが出るだけ
        if crate::catalog::devices::take_request(ctx) && !self.browser.loaded {
            self.refresh_catalog();
        }
        crate::catalog::devices::share(ctx, self.browser.devices.clone());
    }

    /// 面の表: 組合せ（要素の後の空気・面の上書き）を変えて作り直す
    pub(super) fn lens_data_ui(&mut self, ui: &mut Ui) {
        if self.d.sys.summary.is_none() || self.d.sys.ld_rows.is_empty() {
            ui.add_space(8.0);
            ui.label(tr(
                "Open a system or build one from elements to see its surfaces here.",
            ));
            // 空の文書: 平面 1 枚から面を足していける（11/16 masa 決定: 表から自由に面を足す）
            if self.d.doc.view().is_empty() {
                ui.add_space(4.0);
                if ui
                    .button(tr("+ Add a surface"))
                    .on_hover_text(tr(
                        "Starts a surface list with one plane surface. Insert more surfaces from the table, and set a glass after a surface to make a lens",
                    ))
                    .clicked()
                {
                    use lensbench_docedit::elem::{ElemKind, Block};
                    use lensbench_docedit::fig_edit::{fig_ops, FigEdit};
                    let e = FigEdit::Insert {
                        at: 0,
                        pick: Box::new(Block::new(ElemKind::Surfaces)),
                        air: 0.0,
                        split: false,
                        lock: false,
                    };
                    let r = fig_ops(self.d.doc.truth_ref(), None, &e)
                        .ok_or_else(|| tr("This value cannot be changed here").to_string())
                        .and_then(|ops| ops.and_then(|ops| self.apply_doc_ops(&ops)));
                    if let Err(why) = r {
                        self.fail(format!("{}: {why}", tr("The change could not be applied")));
                    }
                }
            }
            return;
        }
        let view = self.d.doc.view();
        let ids = view.ids();
        let lead = view.lead_stop;
        // 表のブロックで選べない要素（BS の面・先頭に自動で置く絞りの面は表のブロックの名前を持たない）は、
        // 要素の面の行を選んだ印にする。表で範囲の外の行を選んだら外す
        self.d.p.ld.on_face = self.d.p.sel.shown_face().is_some();
        self.d.p.ld.hl = if self.d.p.combo_view.lead() && lead {
            self.d
                .sys
                .ld_rows
                .iter()
                .position(|r| r.stop)
                .map(|j| vec![[j, j]])
                .unwrap_or_default()
        } else {
            match self.d.p.combo_view.sel().and_then(|k| ids.get(k)) {
                Some(id) if !self.d.sys.ld_blocks.iter().any(|b| &b.name == id) => self
                    .d
                    .sys
                    .elem_blocks
                    .iter()
                    .find(|(b, _)| b == id)
                    .map(|(_, r)| r.clone())
                    .unwrap_or_default(),
                _ => Vec::new(),
            }
        };
        if let Some((j, _)) = self.d.p.ld.cur {
            if !self.d.p.ld.hl.iter().any(|r| r[0] <= j && j <= r[1]) {
                self.d.p.ld.hl.clear();
            }
        }
        let acts = self.with_ld_ctx(|ld, pf, ctx| lens_data::ui(ui, ld, pf, ctx));
        for a in acts {
            self.msgs.push(Msg::LensData(a));
        }
        if std::mem::take(&mut self.d.p.ld.show_settings) {
            self.msgs.push(Msg::SurfaceSettings);
        }
    }

    /// 右の設定の、選んだ面の詳細（開口・傾き偏心・形のデータ・全項目）。表を閉じていても描ける
    pub(super) fn surface_settings_ui(&mut self, ui: &mut Ui) {
        let acts = self.with_ld_ctx(|ld, _, ctx| lens_data::surface_settings(ui, ld, ctx));
        for a in acts {
            self.msgs.push(Msg::LensData(a));
        }
    }

    /// 面の表の描き方（変えられない欄・ロック・群・ガラスの候補）を作って f に渡す（表と右の設定の面の詳細で同じ）
    pub(super) fn with_ld_ctx<R>(
        &mut self,
        f: impl FnOnce(&mut lens_data::LensData, &mut lens_data::LensTable, &lens_data::Ctx) -> R,
    ) -> R {
        use lens_data::Col;
        let now = self.rows_now();
        let view = self.d.doc.view();
        let ids = view.ids();
        let locked: BTreeSet<String> = ids
            .iter()
            .enumerate()
            .filter(|&(k, _)| view.locked(k))
            .map(|(_, i)| i.clone())
            .collect();
        let lead = view.lead_stop;
        let live = view.span_ids();
        let base_edits = |k: usize| view.base_edits(k).to_vec();
        let spans =
            lens_data::elem_spans(&live, &self.d.sys.elem_blocks, lead, &self.d.sys.ld_rows);
        let rows = now.as_ref().unwrap_or(&self.d.sys.ld_rows);
        // 往路の 2 回目以降・復路の行は、同じ面の往路の行で決める
        let fm = self.face_map(&spans);
        let passes: HashMap<usize, ld_combo::PassRow> = (0..rows.len())
            .filter_map(|j| Some((j, fm.pass_row(j)?)))
            .collect();
        let turns = !fm.turned.is_empty();
        let pass_to = |j: usize, col: Col| -> Result<usize, ()> {
            match passes.get(&j) {
                None => Ok(j),
                Some(p) => p.row_for(ld_combo::override_fields(col)[0]).ok_or(()),
            }
        };
        let truth = self.d.doc.truth_ref();
        // その場で折り返す鏡（後ろの間隔は、鏡の前の間隔を戻る）
        let turned_back = |j: usize| -> bool {
            let end = |s: &Option<[usize; 2]>| s.is_some_and(|s| s[1] == j);
            let id = spans.iter().position(end).and_then(|k| live.get(k));
            fm.rows.get(j).is_some_and(|r| r.mirror)
                && id.is_some_and(|id| lensbench_docedit::doc_edit::returns_in_place(truth, id))
        };
        // 作られたソルブ・ピックアップ（か空）: 座標ブレークの行（要素の偏心・傾き）、折り返した後の面の後ろの媒質・間隔
        // （往路のもの）、往路の 2 回目以降・復路の行が往路の行に付くもの（往路の行がソルブで決まっていれば空）
        let derived = |j: usize, col: Col, link: &str| -> bool {
            let pass = passes.get(&j);
            if rows.get(j).is_some_and(lens_data::Row::is_cb) {
                return true;
            }
            if matches!(col, Col::T | Col::Material) {
                let field = ld_combo::override_fields(col)[0];
                return pass.is_some()
                    || turned_back(j)
                    || turns && fm.blocked(j, field, &|k| Some(view.kind(k))).is_some();
            }
            matches!(col, Col::R | Col::Conic | Col::Par(_))
                && pass.is_some_and(|p| link.is_empty() || link == format!("pickup {}", p.own))
        };
        let read_only = |j: usize, col: Col| -> Option<String> {
            let pass = passes.get(&j);
            if col == Col::T {
                if let Some(why) = fm.behind_cb(j, "t") {
                    return Some(why.into());
                }
                let end = |s: &Option<[usize; 2]>| s.is_some_and(|s| s[1] == j);
                if let Some(why) = (spans.iter().position(end)).and_then(|k| fm.placed_after(k)) {
                    return Some(why.into());
                }
                // 傾けた・偏心した群の後の間隔
                if let Some((k, _)) = fm.tails.iter().find(|t| t.1 == j) {
                    return ld_combo::gap_fixed(&view, *k)
                        .or_else(|| ld_combo::solved_reason(rows.get(j)?, "t"));
                }
            }
            // 折り返した範囲・復路の、面の後ろの媒質と間隔
            if turns || pass.is_some() {
                let field = ld_combo::override_fields(col)[0];
                if let Some(why) = fm.blocked(j, field, &|k| Some(view.kind(k))) {
                    return Some(why.into());
                }
            }
            if let (Col::T, Some(p)) = (col, pass.filter(|p| p.exit)) {
                // 折り返して要素の後ろへ出る行の厚さは、要素の後の空気
                let k = fm.elem_at(p.own)?;
                return ld_combo::gap_fixed(&view, k)
                    .or_else(|| ld_combo::solved_reason(rows.get(j)?, "t"));
            }
            if col == Col::T && turned_back(j) {
                return Some(tr("On the return pass, the medium and spacing after the first surface of an element are those in front of it (change them there)").into());
            }
            match pass_to(j, col) {
                Ok(r)
                    if col == Col::T
                        && passes.get(&j).is_some_and(|p| !p.back)
                        && spans.iter().flatten().any(|s| s[1] == r) =>
                {
                    let k = spans.iter().position(|s| s.is_some_and(|s| s[1] == r));
                    if k.is_some_and(|k| view.back_to_d(k)) {
                        // 分岐した BS を戻りに通った後の間隔（口 D の先の頭の空気）
                        return ld_combo::solved_reason(rows.get(j)?, "t");
                    }
                    Some(tr("Change the spacing after an element on its first pass").into())
                }
                Ok(r) => ld_combo::read_only(rows, &spans, &view, lead, r, col),
                Err(()) => Some(tr("This value cannot be changed here").into()),
            }
        };
        let overridden = |j: usize, col: Col| {
            pass_to(j, col).is_ok_and(|r| ld_combo::overridden(rows, &spans, &base_edits, r, col))
        };
        // 群（要素の名前と同じ名前は群にしない）と、解除で消える役割・移動
        let states = self.d.doc.truth_ref().states.as_slice();
        let mut groups: Vec<(String, Option<String>)> = Vec::new();
        for g in self.d.doc.view().groups() {
            if ids.contains(&g.id) || groups.iter().any(|(n, _)| *n == g.id) {
                continue;
            }
            let lost = group_settings(g, states);
            groups.push((g.id.clone(), lost));
        }
        let coats = self.d.p.ld.coats.clone();
        let macros: Vec<String> = (self.d.doc.truth_ref().macros.iter())
            .map(|m| m.name.clone())
            .collect();
        let ctx = lens_data::Ctx {
            macros: &macros,
            groups: &groups,
            glasses: &self.ld_glasses,
            glasses_loaded: self.browser.loaded && !self.browser.glasses_pending,
            coats: &coats,
            rows,
            blocks: &self.d.sys.ld_blocks,
            locked: &locked,
            read_only: &read_only,
            derived: &derived,
            overridden: &overridden,
            note: Some(tr(
                "System built from elements: changes go into the elements (the gap after is the element spacing). Catalog lenses and imported elements keep them as surface overrides, marked in the cell (right-click to remove). Set decenter, tilt and BS in the element properties. The object row's thickness is the object distance and its material the object-space medium.",
            )),
        };
        f(&mut self.d.p.ld, &mut self.s.lens_table, &ctx)
    }

    /// 組合せの次（back なら前）の状態にする（Ctrl+A・Ctrl+Shift+A、最後の次は最初）
    pub(super) fn cycle_config(&mut self, back: bool) {
        let names: Vec<String> = (self.d.doc.truth_ref().states.iter())
            .map(|s| s.name.clone())
            .collect();
        let n = names.len();
        if n < 2 {
            return;
        }
        let now = (self.d.doc.gui_view().state.as_deref())
            .and_then(|a| names.iter().position(|s| s == a))
            .unwrap_or(0);
        let k = if back {
            (now + n - 1) % n
        } else {
            (now + 1) % n
        };
        let name = names[k].clone();
        let mut v = self.d.doc.gui_view().clone();
        v.set_state(Some(name.clone()));
        if let Err(e) = self.apply_doc_view(&[], v) {
            return self.fail(e);
        }
        self.info(trf("State {} ({} / {})", &[&name, &(k + 1), &n]));
    }

    /// 状態の表（変えた値は組合せの変更として組み直す）
    pub(super) fn config_ui(&mut self, ui: &mut Ui) {
        let (faces, cbs) = (self.face_index(), self.face_index_of(true));
        let rows = &self.d.sys.ld_rows;
        let now = |f: &lensbench_gui_model::state_table::Face| -> Option<Value> {
            face_now(rows, &faces, &cbs, f)
        };
        // 絞りにできる面: 今の系の要素の面（経路の順、面の順）
        let mut stops: Vec<(String, usize)> = faces.keys().cloned().collect();
        stops.sort_by_key(|k| faces[k]);
        // 面の表の行の番号が系の通しの面番号（物体面が 0）
        let surf_no = |id: &str, i: usize, cb: bool| -> Option<usize> {
            let map = if cb { &cbs } else { &faces };
            map.get(&(id.to_string(), i)).copied()
        };
        // 動かす量の範囲（文書の正が持つ。組合せは持たない。数行なので写して表に渡す）
        let ranges = self.d.doc.ranges().to_vec();
        // 表の行と値は文書の正から読む（版が進むまで作り直さない）
        let mc = self.d.doc.mc_doc();
        let fresh = self.rows_current();
        let st = &mut self.d.p.states;
        st.fresh = fresh;
        let sel = self.d.p.sel.pick();
        let src = lensbench_gui_model::state_table::Source {
            read: &*mc,
            now: &now,
            stops: &stops,
            surf_no: &surf_no,
            ranges: &ranges,
            sel,
        };
        crate::state_table::ui(ui, st, &mut self.d.p.states_sheet, src);
        // 動かした行の要素を文書の選択に（レンズデータの表・図でも同じ要素が目立つ）
        if let Some(p) = self.d.p.states.picked.take() {
            self.d.p.sel.choose(p);
        }
        let _ = self.apply_mc_edits();
    }

    /// 値 it を状態ごとに変えられるようにする: 状態の表の「+ 行」と同じ編集を当て、表でその行を見せる
    pub(super) fn vary_by_state(&mut self, it: lensbench_gui_model::state_table::Item) {
        let st = &mut self.d.p.states;
        if !st.pinned.contains(&it) {
            st.pinned.push(it.clone());
        }
        let edit = lensbench_gui_model::state_table::McEdit::AddRow(it.clone());
        st.pending.push(edit);
        if !self.apply_mc_edits() {
            return;
        }
        self.d.p.states.show = Some(it);
        self.msgs.push(Msg::FocusKind(Kind::MultiConfig));
        if !self.s.auto_build {
            let p = self.d.doc.project();
            self.build_combo(p);
        }
    }

    /// 状態の表の編集を文書の操作と見え方にして当てる（表の読み口 [`lensbench_gui_model::state_table::McDoc`] で行を引く）。
    /// 操作にできない編集は断る。どれも当たったか（当たらなければ理由を出してある）
    pub(super) fn apply_mc_edits(&mut self) -> bool {
        let mut ok = true;
        for e in std::mem::take(&mut self.d.p.states.pending) {
            // 編集ごとに読み直す（前の編集で版が進む）
            let mc = self.d.doc.mc_doc();
            if let Some((ops, v)) = e.view_edit(self.d.doc.gui_view(), &*mc) {
                if let Err(x) = self.apply_doc_view(&ops, v) {
                    ok = false;
                    self.fail(x);
                }
                continue;
            }
            let t = self.d.doc.truth();
            let current = self.rows_current();
            let (ops, read) = {
                let (faces, cbs) = (self.face_index(), self.face_index_of(true));
                let rows = &self.d.sys.ld_rows;
                let read = std::cell::Cell::new(false);
                let now = |f: &lensbench_gui_model::state_table::Face| -> Option<Value> {
                    read.set(true);
                    face_now(rows, &faces, &cbs, f)
                };
                let ops = e.ops(&t, &*mc, self.d.doc.gui_view(), &self.d.p.states, &now);
                (ops, read.get())
            };
            // 今の系の値を書く編集は、行が今の文書のものになってから（自動で組み直さない設定なら、rows_ready が組み直す）
            let ops = match (ops, read) {
                (Some(Ok(_)), true) if !current => Some(self.rows_ready().and_then(|()| {
                    Err(tr("The system is being rebuilt. Try again when it is done").into())
                })),
                (ops, _) => ops,
            };
            match ops {
                Some(Ok((ops, None))) if ops.is_empty() => {}
                Some(Ok((ops, v))) => {
                    // 状態の列を足す・消す・名前を変える編集は見え方（今の状態・コメント行）も一緒に。系の値の
                    // セルは「状態だけの系の値を使う」の印も
                    let v = v.or_else(|| e.view_after(self.d.doc.gui_view(), &*mc));
                    let r = match v {
                        Some(v) => self.apply_doc_view(&ops, v),
                        None => self.apply_doc_ops(&ops),
                    };
                    if let Err(x) = r {
                        ok = false;
                        self.fail(x);
                    }
                }
                Some(Err(x)) => {
                    ok = false;
                    self.fail(x);
                }
                // 操作にできない形（文書に id の無い行）は断る。開いた文書の要素はいつも id を持つ
                None => {
                    ok = false;
                    let why = tr("This value cannot be changed here");
                    self.fail(format!("{}: {why}", tr("The change could not be applied")));
                }
            }
        }
        ok
    }

    /// 組合せの要素の面（場所・要素の面の番号）→ 今の系の面の番号（今の経路の要素だけ）
    pub(super) fn face_index(&self) -> HashMap<(String, usize), usize> {
        self.face_index_of(false)
    }

    /// 今の系の要素の面（cb なら座標ブレークだけを数えた番号、でなければ座標ブレークを除いた番号）→ 系の面
    fn face_index_of(&self, cb: bool) -> HashMap<(String, usize), usize> {
        let mut out = HashMap::new();
        let rows = &self.d.sys.ld_rows;
        if rows.is_empty() {
            return out;
        }
        let view = self.d.doc.view();
        let lead = view.lead_stop;
        let live = view.span_ids();
        let spans = lens_data::elem_spans(&live, &self.d.sys.elem_blocks, lead, rows);
        for (k, span) in spans.into_iter().enumerate() {
            let Some([a, b]) = span else { continue };
            let Some(id) = live.get(k).filter(|id| !id.is_empty()) else {
                continue;
            };
            let mut js: Vec<usize> = (a..=b)
                .filter(|&j| rows.get(j).is_some_and(|r| r.is_cb() == cb))
                .collect();
            // 偏心・傾きを付けた要素の入口・戻りの座標ブレークは要素の面ではない（要素の座標ブレークの番号に数えない）。
            // 鏡の座標ブレークは傾きのものだけ
            if cb && view.kind(k) == crate::combo::ElemKind::Mirror {
                continue;
            }
            // 行のブロックは今の状態を当てたもの
            let moved = (view.rows.get(k).and_then(|r| r.block.place()))
                .filter(|_| lensbench_docedit::elem::place_fields(view.kind(k)))
                .is_some_and(|pl| pl.decenter.iter().chain(&pl.tilt).any(|v| *v != 0.0));
            if cb && moved {
                if js.len() < 2 {
                    continue;
                }
                js.pop();
                js.remove(0);
            }
            for (i, j) in js.into_iter().enumerate() {
                out.insert((id.clone(), i), j);
            }
        }
        out
    }

    /// 組合せの系の面 j の値を、組合せの要素に当てて作り直す
    pub(super) fn surface_fields(
        &mut self,
        spans: &[Option<[usize; 2]>],
        j: usize,
        fields: Map<String, Value>,
    ) {
        let before = self.typed_before(j, &fields);
        let after: Vec<(String, Value)> =
            fields.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let m = self.face_map(spans);
        let rows = &self.d.sys.ld_rows;
        let solved = |row: usize, k: &str| ld_combo::solved_reason(rows.get(row)?, k);
        let t = self.d.doc.truth();
        let kind = |k: usize| {
            use lensbench_docedit::block_read::BlockRead;
            lensbench_docedit::doc_edit::find_block(&t.blocks, m.ids.get(k)?).map(|b| b.elem_kind())
        };
        let (writes, out) = match m.route(j, fields, &solved, &kind) {
            Ok(x) => x,
            Err(e) => {
                self.fail(e);
                return;
            }
        };
        // 組み直すまで表に出す値（前の値は、元に戻したとき用）
        let typed: Vec<_> = (before.into_iter().chain(after))
            .filter_map(|(k, v)| {
                let one = Map::from_iter([(k.clone(), v.clone())]);
                let w = m.route(j, one, &solved, &kind).ok()?.0;
                Some((k, v, self.row_to_air(&m, j, w).ok()?))
            })
            .collect();
        let done = (self.row_to_air(&m, j, writes)).and_then(|w| self.apply_writes(&t, &m, w));
        // 当てても文書が変わらない値（文書が持てない値）は、文書の値として出さない
        if done.is_ok() && *self.d.doc.truth_ref() != t {
            self.typed(j, &m.ids, typed);
        }
        if let Err(e) = done {
            self.fail(e);
            return;
        }
        for n in out.notes {
            self.info(n);
        }
        if !self.s.auto_build {
            self.build_doc();
        }
    }

    /// 面の表の行 j の厚さで作った間隔の当て先を、空気の値にする（[`FaceMap::to_air`]）
    fn row_to_air(
        &self,
        m: &FaceMap,
        j: usize,
        writes: Vec<lensbench_docedit::face_edit::FaceWrite>,
    ) -> Result<Vec<lensbench_docedit::face_edit::FaceWrite>, String> {
        let now = self.d.doc.gui_view();
        let (t, v, row) = match &self.d.sys.gaps {
            Some(g) => (&g.mark.truth, &g.mark.view, g.t.get(j).copied()),
            None => (self.d.doc.truth_ref(), now, m.rows.get(j).map(|r| r.t)),
        };
        m.to_air(
            j,
            row.unwrap_or(0.0),
            writes,
            &v.on_path(t),
            v.state.as_deref(),
        )
    }

    /// 面の表の値の変更の当て先 writes を、正 t の文書の操作にして当てる（[`lensbench_docedit::doc_edit::face_ops`]）。
    /// ブロックの操作にならない当て先（物体距離・前の絞りの後の間隔・要素の分け直し）は正の写しに当てた差で
    /// （[`lensbench_docedit::doc_edit::face_doc`]）。どちらにもできない形は断る
    pub(super) fn apply_writes(
        &mut self,
        t: &lensbench_project::Project,
        m: &FaceMap,
        writes: Vec<lensbench_docedit::face_edit::FaceWrite>,
    ) -> Result<(), String> {
        use lensbench_docedit::doc_edit::{face_doc, face_ops};
        use lensbench_docedit::face_edit::FaceWrite;
        let v = self.d.doc.gui_view().clone();
        let state = v.state.as_deref();
        let mirror = |k: usize| {
            let span = m.spans.get(k).copied().flatten();
            span.is_none_or(|[a, b]| (a..=b).any(|j| m.rows.get(j).is_some_and(|r| r.mirror)))
        };
        // 要素の分け直し・鏡にする（鏡をやめる）変更の後は、行と要素の対応・間隔の向きが変わる。傾けた要素・群の中の
        // 長さを変えた後は、後ろの間隔の空気のほかの分が変わる
        // 傾けた範囲の中にソルブで決まる厚みがあれば、どの変更でも（範囲の前の面の変更でも）その厚みが動きうる
        let solved = m.moved_ranges().any(|[a, b]| {
            (a..=b).any(|j| {
                let r = self.d.sys.ld_rows.get(j);
                r.is_some_and(|r| ld_combo::solved_reason(r, "t").is_some())
            })
        });
        let same_rows = !solved
            && !writes.iter().any(|w| match w {
                FaceWrite::Reshape { .. } => true,
                w if m.inside_moved(w) => true,
                FaceWrite::Face { k, key, value, .. } => {
                    key == "material"
                        && (mirror(*k)
                            || value
                                .as_str()
                                .is_some_and(|g| g.eq_ignore_ascii_case("MIRROR")))
                }
                _ => false,
            });
        self.d.doc.sync();
        let from = self.d.doc.rev;
        if let Some(ops) = face_ops(&v.on_path(t), &m.ids, state, &writes) {
            ops.and_then(|ops| self.apply_doc_ops(&ops))?;
            if same_rows {
                self.d.sys.row_step(from, self.d.doc.rev);
            }
            return Ok(());
        }
        let locked = |id: &str| v.is_locked(id);
        if let Some(sd) = face_doc(t, &m.ids, state, &v.sys_own, &locked, &writes) {
            sd.and_then(|sd| self.apply_sys_doc(&sd))?;
            if same_rows {
                self.d.sys.row_step(from, self.d.doc.rev);
            }
            return Ok(());
        }
        Err(tr("This value cannot be changed here").into())
    }

    /// 像面までの空気（経路の最後の要素の後の間隔、状態を選んでいれば状態の値）を t にする。文書の操作で当てる
    /// （[`Core::apply_writes`]）。最後が最上位の往路を戻る鏡なら、鏡の後の空気（戻った後の空気。無ければ基本の値で
    /// 置く。状態を選んでいて空気が無いときは断る。前の当て方は組合せが状態の値を作っていた）
    pub(super) fn set_image_gap(&mut self, t: f64) -> Result<(), String> {
        use lensbench_project::Block;
        let truth = self.d.doc.truth();
        let on = self.d.doc.gui_view().on_path(&truth).into_owned();
        let rs = lensbench_project::rows::rows(&on);
        let Some(last) = rs.last() else {
            return Ok(());
        };
        if matches!(
            last.block,
            Block::Mirror { back: true, .. } | Block::Join { .. }
        ) {
            // BS の口の先の中の鏡の後は像面までの間隔ではない（前の当て方と同じく何もしない）。群の中の鏡は群の後の空気
            if last
                .node
                .0
                .iter()
                .any(|s| matches!(s, lensbench_project::expand::NodeStep::Arm(..)))
            {
                return Ok(());
            }
            // 鏡の後に空気が無ければ置く（基本の値。前の当て方と同じ）
            let st = self.d.doc.gui_view().state.clone();
            let ops =
                match lensbench_docedit::doc_edit::air_ops(&on, &last.id, st.as_deref(), Some(t)) {
                    Some(ops) => ops,
                    None if st.is_none() => {
                        let mut f = serde_json::Map::new();
                        f.insert("t".into(), t.into());
                        // 群の最後の鏡は群の後ろ（いちばん外の群）
                        let after = last.groups.first().unwrap_or(&last.id).clone();
                        vec![lensbench_project::doc_ops::DocOp::SetAir {
                            after: Some(after),
                            fields: f,
                        }]
                    }
                    None => return Err(tr("This value cannot be changed here").to_string()),
                };
            return self.apply_doc_ops(&ops);
        }
        let k = rs.len() - 1;
        let m = self.face_map(&[]);
        let w = lensbench_docedit::face_edit::FaceWrite::Gap { k, t };
        let writes = self.row_to_air(&m, m.rows.len().saturating_sub(2), vec![w])?;
        self.apply_writes(&truth, &m, writes)
    }

    /// 今の系の面と組合せの要素の対応（spans は要素ごとの面の範囲、[`lens_data::elem_spans`]）
    pub(super) fn face_map(&self, spans: &[Option<[usize; 2]>]) -> FaceMap {
        let rows = self
            .d
            .sys
            .ld_rows
            .iter()
            .map(|r| FaceAt {
                cb: r.is_cb(),
                stop: r.stop,
                t: r.t,
                mirror: r.material.eq_ignore_ascii_case("MIRROR"),
            })
            .collect();
        let m = FaceMap {
            rows,
            spans: spans.to_vec(),
            ids: self.d.doc.view().span_ids(),
            fwd: self.d.sys.elem_blocks.clone(),
            back: self.d.sys.elem_back.clone(),
            turned: self.d.sys.elem_turned.clone(),
            ..FaceMap::default()
        };
        m.with_doc(self.d.doc.truth_ref())
    }

    /// 組合せの系の面 j（系の面の番号）の要素と、要素の面の番号（座標ブレークを除く）
    pub(super) fn combo_face(
        &self,
        spans: &[Option<[usize; 2]>],
        j: usize,
    ) -> Option<(usize, usize)> {
        ld_combo::face_of(&self.d.sys.ld_rows, spans, j)
    }

    /// 組合せの系の面 j の値 key を、組合せの要素に当てる。当てられなければ知らせて false
    pub(super) fn combo_surface_edit(
        &mut self,
        spans: &[Option<[usize; 2]>],
        j: usize,
        key: &str,
        value: Value,
    ) -> bool {
        let m = self.face_map(spans);
        let t = self.d.doc.truth();
        let kind = |k: usize| {
            use lensbench_docedit::block_read::BlockRead;
            lensbench_docedit::doc_edit::find_block(&t.blocks, m.ids.get(k)?).map(|b| b.elem_kind())
        };
        let r = m
            .write_of(j, key, value, &kind)
            .and_then(|w| self.row_to_air(&m, j, vec![w]))
            .and_then(|w| self.apply_writes(&t, &m, w));
        match r {
            Ok(()) => true,
            Err(e) => {
                self.fail(e);
                false
            }
        }
    }
}

/// 状態の表の面の行の今の系の値（座標ブレークの項目は座標ブレークの番号で引く）
fn face_now(
    rows: &[crate::lens_data::Row],
    faces: &HashMap<(String, usize), usize>,
    cbs: &HashMap<(String, usize), usize>,
    f: &lensbench_gui_model::state_table::Face,
) -> Option<Value> {
    let (map, field) = match f.field.strip_prefix(crate::combo_tree::CB_FIELD) {
        Some(k) => (cbs, k),
        None => (faces, f.field.as_str()),
    };
    let j = *map.get(&(f.id.clone(), f.surf))?;
    ld_combo::face_value(rows.get(j)?, field)
}

/// 群 g を解除すると消える役割・移動（状態の移動も。状態の並び states から数える）
fn group_settings(
    g: &lensbench_docedit::doc_view::DocGroup,
    states: &[lensbench_project::State],
) -> Option<String> {
    let mut v: Vec<String> = Vec::new();
    if !g.role.is_empty() {
        v.push(trf("role {}", &[&g.role]));
    }
    if g.shift != 0.0 {
        v.push(trf("shift {} mm", &[&g.shift]));
    }
    let k = states
        .iter()
        .filter(|s| s.set.get(&g.id).is_some_and(|x| x.get("shift").is_some()))
        .count();
    if k > 0 {
        v.push(trf("shift in {} states", &[&k]));
    }
    (!v.is_empty()).then(|| v.join(", "))
}
