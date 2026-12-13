//! 組合せ（GUI が持つ文書）と、カタログから足す位置。カタログのパネルは一覧だけを持ち、
//! 組合せは [`crate::app`] の Core が持つ

use crate::catalog::{pick_from, LensRow, RowKind};
use crate::combo::{Combo, MechExt};
use crate::doc_view::{DocView, ViewCache};
use crate::i18n::{tr, trf};
#[cfg(test)]
use lensbench_combo::sys_parts::SysParts;

#[cfg(test)]
thread_local! {
    /// 試験だけ: 往復の確かめ（[`ComboDoc::check_round_trip`]）と、操作を当てた組合せ・元に戻した組合せの確かめを
    /// 外す（時間を測る試験）
    pub(crate) static SKIP_ROUND_TRIP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 試験だけの確かめをする（[`SKIP_ROUND_TRIP`] で外していない）
#[cfg(test)]
pub(crate) fn checking() -> bool {
    !SKIP_ROUND_TRIP.with(std::cell::Cell::get)
}

/// 前の文書に戻すための写し: 正・見え方と、正を失っていたときに当て直す組合せ（`Core::back_to_doc`）
#[derive(Clone, Default)]
pub(crate) struct DocMark {
    pub truth: Option<lensbench_project::Project>,
    pub view: crate::gui_view::GuiView,
    pub combo: Combo,
}

/// 組合せと、カタログから足すときの位置
#[derive(Default)]
pub(crate) struct ComboDoc {
    combo_: Combo,
    /// 足す玉をこの要素の直後へ（組合せの図で選んでいる要素。無ければ後ろ）
    pub insert_after: Option<usize>,
    /// 最後に玉を足した: 系ができたら像面を近軸の焦点へ動かす
    pub refocus: bool,
    /// 組合せの版。組合せを置くたび（[`ComboDoc::set_truth`]・[`ComboDoc::replace`]）に 1 つ進める（写しと
    /// 同じかは版で見て、毎フレーム組合せを丸ごと比べない）
    pub rev: u64,
    /// 試験だけ: 版を進めたときの組合せ（[`ComboDoc::combo_mut`] で直接書いた変更を正に当てる）
    #[cfg(test)]
    seen: Option<Combo>,
    /// 試験だけ: 組合せを直接書いた（[`ComboDoc::combo_mut`]・下書きの中で呼ぶ口）。書いていないのに組合せが
    /// 変わっていたら [`ComboDoc::sync`] が落ちる（正に届かない書き換えを試験が見逃さない）
    #[cfg(test)]
    touched: bool,
    /// 文書の行（組合せが変わったら作り直す、[`ComboDoc::view`]）
    pub views: ViewCache,
    /// 文書の正（型つきのプロジェクト）。組合せはこの見え方。None は組合せがプロジェクトとして読めない
    truth: Option<lensbench_project::Project>,
    /// 組合せの変更を正に当てられなかった理由（組合せがプロジェクトとして読めない）
    pub truth_err: Option<String>,
    /// 見え方（ロック・今の状態・表のコメント行と行の順・状態だけの値の印）。組合せを置くたびに組合せから取る
    gui_view: crate::gui_view::GuiView,
    /// 画面に出した [`ComboDoc::truth_err`]（同じ理由を毎画面出さない）
    told_err: Option<String>,
}

/// 組合せの写し（最後に系を作った・保存した組合せ）と、今の組合せと比べた版とその答え。版が同じ間は比べ直さない
#[derive(Default)]
pub(crate) struct Snap {
    combo: Option<Combo>,
    /// 今の組合せと比べた版と、そのときの答え
    seen_at: std::cell::Cell<Option<(u64, bool)>>,
}

impl Snap {
    /// 写しの id は文書と同じく固める（[`ComboDoc::sync`] が文書の要素に id を書くので、開いた直後も同じに見える）
    pub(crate) fn new(mut combo: Option<Combo>) -> Snap {
        if let Some(c) = &mut combo {
            c.freeze_ids();
        }
        Snap {
            combo,
            seen_at: Default::default(),
        }
    }

    pub(crate) fn is_none(&self) -> bool {
        self.combo.is_none()
    }

    /// 写した組合せ
    pub(crate) fn get(&self) -> Option<&Combo> {
        self.combo.as_ref()
    }

    /// doc の今の組合せと同じか。比べた版のままなら前の答え（同じ・違う）を返す（版は画面ごとの [`ComboDoc::sync`] で進むので、
    /// 同じ画面の中で組合せを変えた直後は、次の sync まで前の答えのことがある）
    pub(crate) fn same(&self, doc: &ComboDoc) -> bool {
        if let Some((rev, same)) = self.seen_at.get() {
            if rev == doc.rev {
                return same;
            }
        }
        let same = self.combo.as_ref() == Some(doc.combo());
        self.seen_at.set(Some((doc.rev, same)));
        same
    }
}

impl ComboDoc {
    /// 組合せ（文書の正の見え方）。変えるのは文書の操作（[`ComboDoc::apply_ops`]）・写しからの差（`Core::apply_combo`）・
    /// 置き換え（[`ComboDoc::replace`]）だけ
    pub(crate) fn combo(&self) -> &Combo {
        &self.combo_
    }

    /// 下書き: 組合せを書き換えるウィジェット f を組合せに描き、組合せを描く前に戻す。変えたら（前, 後）も返す
    /// （呼び手が文書の操作にして当てる、`app::edit::stage`）
    pub(crate) fn draft<R>(
        &mut self,
        f: impl FnOnce(&mut Combo) -> R,
    ) -> (R, Option<(Combo, Combo)>) {
        let before = self.combo_.clone();
        let r = f(&mut self.combo_);
        (r, self.undraft(before))
    }

    fn undraft(&mut self, before: Combo) -> Option<(Combo, Combo)> {
        (before != self.combo_).then(|| {
            let after = std::mem::replace(&mut self.combo_, before.clone());
            (before, after)
        })
    }

    /// 試験だけ: 組合せを直接書く（次の [`ComboDoc::sync`] が差の操作にして正に当てる）
    #[cfg(test)]
    pub(crate) fn combo_mut(&mut self) -> &mut Combo {
        self.touch();
        &mut self.combo_
    }

    /// 組合せを直接書いた印（[`ComboDoc::sync`] が見る。[`ComboDoc::combo_mut`] だけが付ける）
    #[cfg(test)]
    fn touch(&mut self) {
        self.touched = true;
    }

    pub(crate) fn new(combo: Combo) -> Self {
        let mut d = Self::default();
        d.replace(combo);
        d
    }

    /// 別の文書を開いた: 正は組合せから作り直し、前の文書との差を操作にしない
    pub(crate) fn open(&mut self, combo: Combo) {
        self.replace(combo);
    }

    /// 文書の正（組合せの変更を当ててから）。組合せがプロジェクトとして読めなければ、その JSON
    pub(crate) fn project(&mut self) -> serde_json::Value {
        self.sync();
        match &self.truth {
            Some(p) if self.truth_err.is_none() => serde_json::to_value(p).unwrap_or_default(),
            _ => self.combo_.project(),
        }
    }

    /// 文書の正（組合せの変更を当ててから）。組合せがプロジェクトとして読めなければ None
    pub(crate) fn truth(&mut self) -> Option<lensbench_project::Project> {
        self.sync();
        self.truth.clone().filter(|_| self.truth_err.is_none())
    }

    /// 文書の正を借りる（前の [`ComboDoc::sync`] のもの。毎画面描く窓が写さずに読む）。正が無い・組合せが
    /// プロジェクトとして読めないときは None
    pub(crate) fn truth_ref(&self) -> Option<&lensbench_project::Project> {
        self.truth.as_ref().filter(|_| self.truth_err.is_none())
    }

    /// 動かす量の範囲（文書の正の `ranges`）。組合せは範囲を持たず、組合せの変更で範囲は変わらないので、前の
    /// [`ComboDoc::sync`] の正のものを借りる（毎フレーム描く表から呼ぶので、組み直しも写しもしない）
    pub(crate) fn ranges(&self) -> &[lensbench_project::ranges::Range] {
        match &self.truth {
            Some(p) => &p.ranges,
            None => &[],
        }
    }

    /// 試験だけ: 直接書いた組合せの変更を正に当てる（組合せのプロジェクトとの差を操作にして）
    #[cfg(test)]
    fn absorb(&mut self) {
        let p = match crate::app::doc_file::doc_of(&self.combo_) {
            Ok(p) => p,
            Err(e) => {
                self.truth_err = Some(e);
                return;
            }
        };
        self.truth_err = None;
        let Some(t) = &self.truth else {
            self.truth = Some(p);
            return;
        };
        match lensbench_project::doc_ops::diff_applied(t, &p) {
            Ok((_, q)) => self.truth = Some(q),
            Err(e) => self.truth_err = Some(e),
        }
        self.check_round_trip();
    }

    /// まだ画面に出していない、正に当てられない理由（[`ComboDoc::truth_err`]。同じ理由は 1 回だけ）
    pub(crate) fn new_truth_err(&mut self) -> Option<String> {
        if self.truth_err == self.told_err {
            return None;
        }
        self.told_err.clone_from(&self.truth_err);
        self.truth_err.clone()
    }

    /// 試験だけ: 正から組合せを作り直してプロジェクトにしても正と同じ（往復で落ちる所が無い）。時間を測る試験は
    /// [`SKIP_ROUND_TRIP`] で外す
    #[cfg(test)]
    fn check_round_trip(&self) {
        if SKIP_ROUND_TRIP.with(std::cell::Cell::get) {
            return;
        }
        let Some(t) = &self.truth else { return };
        let v = serde_json::to_value(t).unwrap();
        let back =
            Combo::from_project(&v, std::path::Path::new("")).unwrap_or_else(|e| panic!("{e}"));
        let q = back.to_project().unwrap();
        assert_eq!(
            serde_json::to_value(&q).unwrap(),
            v,
            "the combination doesn't hold the document"
        );
    }

    /// 多重構成の表が読む文書（文書の正と、状態を当てた写し）。正が無い・組合せと合っていなければ None
    pub(crate) fn mc_doc(&self) -> Option<std::rc::Rc<crate::state_table::McDoc>> {
        let t = self.truth.as_ref().filter(|_| self.truth_err.is_none())?;
        let v = &self.gui_view;
        Some(self.views.mc(self.rev, || {
            crate::state_table::McDoc::of(t, v.state.as_deref(), &v.sys_own)
                .with_view(v.mc_comments.clone(), v.mc_order.clone())
        }))
    }

    /// 今の文書に戻すための写し（[`DocMark`]）
    pub(crate) fn mark(&mut self) -> DocMark {
        DocMark {
            truth: self.truth(),
            view: self.gui_view.clone(),
            combo: self.combo_.clone(),
        }
    }

    /// 見え方（保存の `gui.view`）
    pub(crate) fn gui_view(&self) -> &crate::gui_view::GuiView {
        &self.gui_view
    }

    /// 文書の行（今の組合せの保存の形から作る。組合せが前に作ったときと同じなら作り直さない）
    pub(crate) fn view(&self) -> std::rc::Rc<DocView> {
        self.views.get(&self.combo_)
    }

    /// 文書を丸ごと組合せ c のものにする（serve の元に戻すの段の写し）。正は c の文書（書けなければ正なし）
    pub(crate) fn replace(&mut self, mut c: Combo) {
        c.freeze_ids();
        match crate::app::doc_file::doc_of(&c) {
            Ok(t) => self.set_truth(c, t),
            Err(e) => {
                self.gui_view = crate::gui_view::GuiView::of(&c);
                self.combo_ = c;
                #[cfg(test)]
                {
                    self.seen = Some(self.combo_.clone());
                }
                self.rev += 1;
                self.truth = None;
                self.truth_err = Some(e);
                self.views.set_rev(self.rev);
            }
        }
    }

    /// 文書の操作を当てた正 truth と、それから作った組合せ combo にする（組合せと正の差を取り直さない）。版を進め、
    /// 画面の行も正から作る
    pub(crate) fn set_truth(&mut self, mut combo: Combo, truth: lensbench_project::Project) {
        combo.freeze_ids();
        combo.drop_hidden_lead();
        self.gui_view = crate::gui_view::GuiView::of(&combo);
        self.combo_ = combo;
        #[cfg(test)]
        {
            self.seen = Some(self.combo_.clone());
        }
        self.rev += 1;
        #[cfg(test)]
        if checking() {
            assert_eq!(
                crate::app::doc_file::doc_of(&self.combo_)
                    .ok()
                    .map(|p| serde_json::to_value(p).unwrap()),
                Some(serde_json::to_value(&truth).unwrap()),
                "the combination made from the document doesn't write it back"
            );
        }
        self.truth = Some(truth);
        self.truth_err = None;
        #[cfg(test)]
        self.check_round_trip();
        if let Some(t) = &self.truth {
            let v = &self.gui_view;
            let x = crate::doc_view::DocView::build(t, v.state.as_deref(), v);
            self.views.put(self.rev, x);
        }
        self.views.set_rev(self.rev);
    }

    /// 文書の操作を正に当て、組合せを合わせる（[`Combo::follow_doc`]。できなければ当てた文書から作り直す。GUI だけの
    /// 見る状態は今の組合せから）。next は同じ編集を当てた組合せ（あれば合わせる代わりに使う）、work は相対パスの元、
    /// view は合わせた組合せに見え方を当てる（元に戻すの段）。正は当てた文書のまま（組合せとの差を取り直さない）
    pub(crate) fn apply_ops(
        &mut self,
        ops: &[lensbench_project::doc_ops::DocOp],
        next: Option<Combo>,
        work: &std::path::Path,
        view: impl FnOnce(&mut Combo),
    ) -> Result<(), String> {
        let t = self.truth().ok_or_else(|| {
            crate::i18n::tr("The combination can't be written as a project").to_string()
        })?;
        let q = lensbench_project::doc_ops::apply(&t, ops)?;
        let mut c = match next {
            Some(c) => c,
            None => {
                let mut c = self.combo_.clone();
                if !c.follow_doc(&q, ops) {
                    c = self.combo_of(&q, work)?;
                }
                c
            }
        };
        // 試験だけ: 作り直した組合せと要素が同じ（面の上書きを付けたときの面の並びの印は、作り直すと付けない）
        #[cfg(test)]
        if checking() {
            let want = self.combo_of(&q, work)?;
            let el = |c: &Combo| {
                let mut c = c.clone();
                for l in c.all() {
                    if let Some(p) = c.get_mut(&l) {
                        p.edits_for_mut().clear();
                    }
                }
                format!("{:?}", c.elems())
            };
            assert_eq!(el(&c), el(&want), "the combination doesn't follow {ops:?}");
        }
        view(&mut c);
        self.set_truth(c, q);
        Ok(())
    }

    /// 文書を丸ごと q と見え方 view にする（元に戻すの段で、差の操作にできない側。work は相対パスの元）
    pub(crate) fn put_doc(
        &mut self,
        q: lensbench_project::Project,
        view: &crate::gui_view::GuiView,
        work: &std::path::Path,
    ) -> Result<(), String> {
        let mut c = self.combo_of(&q, work)?;
        view.apply_to(&mut c);
        self.set_truth(c, q);
        Ok(())
    }

    /// 文書 q から作り直した組合せ（GUI だけの見る状態は今の組合せから）
    fn combo_of(
        &self,
        q: &lensbench_project::Project,
        work: &std::path::Path,
    ) -> Result<Combo, String> {
        let v = serde_json::to_value(q).map_err(|e| e.to_string())?;
        let mut c = Combo::from_project(&v, work)?;
        let view = crate::app::doc_file::view_of(&self.combo_);
        crate::app::doc_file::apply_view(&mut c, Some(&serde_json::json!({ "view": view })));
        Ok(c)
    }

    /// 画面ごとに 1 回呼ぶ: 画面の行の覚えを今の版にする。組合せは置くとき（[`ComboDoc::set_truth`]・
    /// [`ComboDoc::replace`]）にだけ変わるので、ここでは比べない。試験だけ、[`ComboDoc::combo_mut`] で直接書いた
    /// 変更を差の操作にして正に当てる
    pub(crate) fn sync(&mut self) {
        #[cfg(test)]
        if self.seen.as_ref() != Some(&self.combo_) {
            // 既定の文書（まだ置いていない）は最初の sync で正を作る
            assert!(
                std::mem::take(&mut self.touched) || self.seen.is_none(),
                "the combination changed without an operation"
            );
            self.combo_.freeze_ids();
            if let Some(t) = &self.truth {
                self.combo_.follow_base_edits(t);
            }
            self.seen = Some(self.combo_.clone());
            self.rev += 1;
            self.gui_view = crate::gui_view::GuiView::of(&self.combo_);
            self.absorb();
            if let Some(t) = self.truth.as_ref().filter(|_| self.truth_err.is_none()) {
                let v = &self.gui_view;
                let x = crate::doc_view::DocView::build(t, v.state.as_deref(), v);
                self.views.put(self.rev, x);
            }
        }
        self.views.set_rev(self.rev);
    }

    /// 素子 `lens` に合わせて機構部品を足す編集: 組合せにその素子があれば、そこに置いて保持する
    pub(crate) fn add_mech_for(
        &self,
        mech: &LensRow,
        lens: &LensRow,
        lenses: &[LensRow],
    ) -> CatEdit {
        let view = self.view();
        let same = |k: usize| view.catalog_part(k) == Some((&lens.vendor, &lens.part));
        // 同じ玉が 2 つ以上あれば、選んでいる方を優先
        let k = self
            .insert_after
            .filter(|&k| same(k))
            .or_else(|| (0..view.len()).find(|&k| same(k)));
        self.add_row_at(k.or(self.insert_after), mech, lenses)
    }

    /// カタログの行を足す編集（未完の品は呼び手が除く）。`lenses` は機構部品が保持する玉を探す一覧
    pub(crate) fn add_row(&self, r: &LensRow, lenses: &[LensRow]) -> CatEdit {
        self.add_row_at(self.insert_after, r, lenses)
    }

    /// [`ComboDoc::add_row`] の、選んでいる要素を after とした形
    fn add_row_at(&self, after: Option<usize>, r: &LensRow, lenses: &[LensRow]) -> CatEdit {
        use lensbench_combo::fig_edit::FigEdit;
        // 機構部品は要素の並びでなく「機構部品」へ（選んでいる要素に置く）
        if r.kind == RowKind::Mech {
            let ids = self.view().ids();
            let at = after
                .and_then(|k| ids.get(k).cloned())
                .or_else(|| ids.iter().find(|x| !x.is_empty()).cloned())
                .unwrap_or_default();
            // 名前は組合せの中で別々に（つなぐ相手を名前で選ぶので）
            let mut ms = self.combo_.sys.mechanics.clone();
            let mut name = r.part.clone();
            let mut n = 2;
            while ms.iter().any(|m| m.name == name) {
                name = format!("{} {n}", r.part);
                n += 1;
            }
            // 置く要素がカタログの玉で、その径が部品の保持径に入るなら、その玉を保持して座に合わせる
            let held = ids
                .iter()
                .position(|x| !at.is_empty() && *x == at)
                .and_then(|k| self.combo_.el(k))
                .filter(|p| p.kind() == crate::combo::ElemKind::Catalog)
                .and_then(|p| {
                    lenses.iter().find(|l| {
                        l.vendor == p.part_vendor()
                            && l.part == p.part_no()
                            && l.kind != RowKind::Mech
                    })
                })
                .is_some_and(|l| lensbench_catalog::spec::fits_row(&r.raw, l.diameter));
            // 登録されたカタログの品をメーカーと型番で（パスを書かない）
            let mut m = lensbench_combo::combo::mech::new_mech(&name, &r.vendor, "", &r.part);
            m.holds = if held { vec![at.clone()] } else { Vec::new() };
            m.seat = held;
            m.set_on(&at, 0);
            ms.push(m);
            return CatEdit::Mechanics(ms);
        }
        let n = self.combo_.len();
        let at = after.map_or(n, |k| k + 1);
        let (pick, air) = pick_from(r);
        let mut edits = Vec::new();
        // 最後に足す: 前の最後の要素の後（像面までだった空気）は小さな間隔にし、足した玉の後の空気は系ができたら
        // 近軸の焦点まで（2 枚目で像面が遠くに残って像が崩れない）。間に入れるときは前の空気を半分ずつ分ける
        let last = at >= n && n > 0;
        if last {
            let chain = self.combo_.chain();
            let air_after = chain
                .last()
                .and_then(|s| s.after.clone())
                .is_some_and(|g| matches!(g, crate::combo_tree::Gap::Air(_)));
            if air_after {
                edits.push(FigEdit::Gap {
                    k: Some(n - 1),
                    t: 5.0,
                });
            }
        }
        edits.push(FigEdit::Insert {
            at,
            pick: Box::new(pick),
            air,
            split: !last,
        });
        CatEdit::Fig {
            edits,
            refocus: last || n == 0,
        }
    }
}

/// カタログのパネルから組合せへの編集（GUI が文書の操作にして当てる、`Core::apply_cat`）
#[derive(Clone, Debug)]
pub(crate) enum CatEdit {
    /// 図の編集（玉を足す）。refocus なら系ができたら像面を近軸の焦点へ動かす
    Fig {
        edits: Vec<lensbench_combo::fig_edit::FigEdit>,
        refocus: bool,
    },
    /// 機構部品の並び（足した・差し替えた後）
    Mechanics(Vec<crate::combo::MechPlacement>),
    /// 経路の k 番目の要素を pick に差し替える（id が空なら品の型番から付け直す）
    Replace(usize, Box<crate::combo::Pick>),
}

impl ComboDoc {
    /// 経路の k 番目の玉をカタログの玉の行 `r` に差し替える編集（id・前後の間隔・反転・群は残す）と、状態の行に
    /// 出す文
    pub(crate) fn replace_row(&self, k: usize, r: &LensRow) -> Result<(String, CatEdit), String> {
        let old = self
            .combo()
            .el(k)
            .filter(|p| p.is_lens_like())
            .ok_or_else(|| tr("Only a lens can be replaced with a catalog lens").to_string())?;
        let (new, _) = pick_from(r);
        if !new.is_lens_like() || r.kind != RowKind::Lens {
            return Err(tr("Only a catalog lens can replace a lens").into());
        }
        let label = old.label();
        let p = old.replaced_by(new);
        let msg = trf("Replaced {} with {}", &[&label, &p.label()]);
        Ok((msg, CatEdit::Replace(k, Box::new(p))))
    }

    /// 機構部品 `name` の品をカタログの行 `r`（機構部品）に差し替える編集（置く所・保持・座・つなぎ・反転は残す）
    pub(crate) fn replace_mech(
        &self,
        name: &str,
        r: &LensRow,
    ) -> Result<(String, CatEdit), String> {
        if r.kind != RowKind::Mech {
            return Err(tr("Only a mechanical part can replace a mechanical part").into());
        }
        let Some(cat) = r.source.clone() else {
            return Err(trf("{} has no catalog file", &[&r.part]));
        };
        let mut ms = self.combo_.sys.mechanics.clone();
        let m = ms
            .iter_mut()
            .find(|m| m.name == name)
            .ok_or_else(|| trf("No mechanical part {}", &[&name]))?;
        let msg = trf(
            "Replaced {} with {}",
            &[&format!("{name} ({})", m.item()), &r.part],
        );
        let vendor = m.vendor().to_string();
        m.set_part(&vendor, &cat, &r.part);
        Ok((msg, CatEdit::Mechanics(ms)))
    }

    /// 試験だけ: カタログの編集 e を前の当て方（組合せに直接）で当てる。足した要素を選ぶ（続けて足すとその後ろへ）
    #[cfg(test)]
    pub(crate) fn apply_cat(&mut self, e: CatEdit) {
        use lensbench_combo::fig_edit::{fig_on_combo, FigEdit};
        match e {
            CatEdit::Fig { edits, refocus } => {
                for e in &edits {
                    let c = self.combo_mut();
                    fig_on_combo(c, e);
                    let n = c.len();
                    if let FigEdit::Insert { at, .. } = e {
                        self.insert_after = Some((*at).min(n.saturating_sub(1)));
                    }
                }
                self.refocus |= refocus;
            }
            CatEdit::Mechanics(ms) => self.combo_mut().sys.mechanics = ms,
            CatEdit::Replace(k, p) => {
                if let Some(x) = self.combo_mut().el_mut(k) {
                    *x = *p;
                }
            }
        }
        self.sync();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 組合せがプロジェクトとして読めない理由は、理由ごとに 1 回だけ画面に出す
    #[test]
    fn a_document_error_is_told_once() {
        use crate::combo::{ElemKind, Pick};
        let unreadable = |c: &mut Combo| {
            c.sys.fields.kind = lensbench_core::system::FieldKind::Solve;
            c.field_solve.s1 = "nowhere:".into();
        };
        let mut c = Combo::default();
        c.push_elem(Pick::new(ElemKind::Plate));
        unreadable(&mut c);
        let mut d = ComboDoc::new(c);
        let e = d.new_truth_err().expect("an error");
        assert!(d.truth_ref().is_none(), "{e}");
        assert_eq!(d.new_truth_err(), None);
        // 読めるようになると消え、また読めなくなると出す
        let mut ok = Combo::default();
        ok.push_elem(Pick::new(ElemKind::Plate));
        d.replace(ok);
        assert_eq!(d.new_truth_err(), None);
        let mut bad = d.combo().clone();
        unreadable(&mut bad);
        d.replace(bad);
        assert_eq!(d.new_truth_err(), Some(e));
    }

    /// 基本の面の上書きを変えると、正の状態の並びの受け継いだ項目も付いていく（状態で変えた項目は残る）
    #[test]
    fn base_edits_follow_into_the_states_of_the_truth() {
        use crate::combo::{ElemKind, Pick};
        use serde_json::json;
        let mut d = ComboDoc::new(Combo::default());
        d.combo_mut().push_elem(Pick::new(ElemKind::Plate));
        d.combo_mut().set_state_names(&["S"]);
        d.combo_mut().elem_mut(0).set_edit(0, "k", json!(-0.5));
        d.combo_mut().set_state_edit(&[0], "S", 0, "r", json!(40.0));
        let t0 = serde_json::to_value(d.truth().unwrap()).unwrap();
        let id = t0["blocks"][2]["id"].as_str().unwrap().to_string();
        d.combo_mut().elem_mut(0).set_edit(0, "k", json!(-1.0));
        let t1 = serde_json::to_value(d.truth().unwrap()).unwrap();
        let es = &t1["states"][0]["set"][&id]["surface_edits"];
        assert_eq!(es[0]["set"]["conic"].as_f64(), Some(-1.0), "{es}");
        assert_eq!(d.combo().state_edit(&[0], "S", 0, "r"), Some(json!(40.0)));
    }

    /// 正のブロックの id は変わらない: 前に要素を足しても後の要素の id はずれず、状態の値も同じブロックに付いたまま。
    /// カタログの玉の型番を替えると、id が前の型番なら新しい型番への id の変更になる
    #[test]
    fn ids_in_the_truth_stay() {
        use crate::combo::{ElemKind, Pick};
        let mut d = ComboDoc::new(Combo::default());
        d.combo_mut().push_elem(Pick::new(ElemKind::Plate));
        d.combo_mut().set_state_names(&["S"]);
        d.combo_mut().set_state_air(&[0], "S", Some(7.0));
        let t0 = serde_json::to_value(d.truth().unwrap()).unwrap();
        let id0 = t0["blocks"][2]["id"].as_str().unwrap().to_string();
        let set0 = t0["states"][0]["set"].clone();
        d.combo_mut().insert_elem(0, Pick::new(ElemKind::Plate));
        let t1 = serde_json::to_value(d.truth().unwrap()).unwrap();
        let ids: Vec<&str> = t1["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|b| b["id"].as_str())
            .filter(|x| !x.is_empty())
            .collect();
        assert!(ids.contains(&id0.as_str()), "{ids:?}");
        assert_eq!(t1["states"][0]["set"], set0);
        // 型番の差し替え
        let row = |part: &str| LensRow {
            vendor: "V".into(),
            part: part.into(),
            efl: 50.0,
            diameter: 25.4,
            thickness: 3.0,
            ..Default::default()
        };
        let (p, _) = pick_from(&row("AAA"));
        d.combo_mut().push_elem(p);
        let t2 = serde_json::to_value(d.truth().unwrap()).unwrap();
        assert!(t2.to_string().contains("\"id\":\"AAA\""), "{t2}");
        let k = d.combo().elems().len() - 1;
        let (_, e) = d.replace_row(k, &row("BBB")).unwrap();
        d.apply_cat(e);
        let t3 = serde_json::to_value(d.truth().unwrap()).unwrap();
        assert!(t3.to_string().contains("\"id\":\"BBB\""), "{t3}");
        assert!(!t3.to_string().contains("\"id\":\"AAA\""), "{t3}");
    }

    /// カタログの玉を最後に足すと、前の最後の玉の後（像面までだった空気）は 5 mm になり、像面は系ができたら近軸の
    /// 焦点へ（refocus）。1 枚目の後の空気は焦点距離のまま残らない（2 枚目で像面が遠くに残らない）
    #[test]
    fn adding_at_the_end_refocuses() {
        let row = |part: &str, efl: f64| LensRow {
            vendor: "V".into(),
            part: part.into(),
            efl,
            diameter: 25.4,
            thickness: 3.0,
            pieces: 1,
            ..Default::default()
        };
        let mut d = ComboDoc::default();
        let e = d.add_row(&row("A", 45.0), &[]);
        d.apply_cat(e);
        assert!(std::mem::take(&mut d.refocus));
        let e = d.add_row(&row("B", 100.0), &[]);
        d.apply_cat(e);
        assert!(d.refocus);
        assert_eq!(d.combo().elems().len(), 2);
        assert_eq!(d.combo().air_after(0), 5.0);
    }

    /// P19 の L1（自作の玉）をカタログの玉に、tube を別の長さのチューブに差し替える。id・後の空気・保持・座・置く所は
    /// 残り、組合せは手で書いたプロジェクト（L1 をカタログの品、tube の item を替えたもの）を読んだものと同じ
    #[test]
    fn replace_keeps_settings_and_matches_hand_written() {
        let _g = crate::serve_lock();
        crate::i18n::set(crate::i18n::Lang::En);
        let ex = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let dir = ex.join("projects");
        let text = std::fs::read_to_string(dir.join("P19_tube_cage.json")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let mut d = ComboDoc::new(Combo::from_project(&v, &dir).unwrap());
        // 長さ 50 のチューブを足したカタログ（試験ごとに別の名前）
        let tmp = std::env::temp_dir().join(format!("lensbench-replace-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mut cat: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(ex.join("lenses/LBP/parts.json")).unwrap(),
        )
        .unwrap();
        let mut t50 = cat["items"]["TUBE-25-30"].clone();
        t50["mech"]["length"] = 50.into();
        t50["mech"]["bores"][0]["z1"] = 50.into();
        cat["items"]["TUBE-25-50"] = t50;
        let cat_path = tmp.join("parts.json");
        std::fs::write(&cat_path, cat.to_string()).unwrap();
        let cat_s = cat_path.display().to_string();

        let ids = d.combo().ids();
        let k = ids.iter().position(|x| x == "L1").unwrap();
        let air = d.combo().air_at(&d.combo().chain()[k].loc, None);
        let lens = LensRow {
            vendor: "LB".into(),
            part: "SL-254-50".into(),
            source: Some(cat_s.clone()),
            kind: RowKind::Lens,
            efl: 50.0,
            diameter: 25.4,
            thickness: 5.0,
            pieces: 1,
            ..Default::default()
        };
        let (msg, e) = d.replace_row(k, &lens).unwrap();
        d.apply_cat(e);
        assert!(
            msg.starts_with("Replaced ") && msg.ends_with("LB SL-254-50"),
            "{msg}"
        );
        let p = d.combo().el(k).unwrap();
        assert_eq!(
            (
                p.kind(),
                p.id(),
                d.combo().air_at(&d.combo().chain()[k].loc, None),
                p.part_no()
            ),
            (crate::combo::ElemKind::Catalog, "L1", air, "SL-254-50")
        );
        let tube = LensRow {
            part: "TUBE-25-50".into(),
            source: Some(cat_s.clone()),
            kind: RowKind::Mech,
            ..Default::default()
        };
        let (_, e) = d.replace_mech("tube", &tube).unwrap();
        d.apply_cat(e);
        // 機構部品でない行・玉でない要素は差し替えない
        assert!(d.replace_mech("tube", &lens).is_err());
        assert!(d.replace_mech("nope", &tube).is_err());
        let stop = ids.iter().position(|x| x == "stop").unwrap();
        assert!(d.replace_row(stop, &lens).is_err());

        let mut hand = v.clone();
        let b = hand["blocks"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|b| b["id"] == "L1")
            .unwrap();
        *b = serde_json::json!({ "type": "import", "id": "L1", "source": {"user": {"path": cat_s, "item": "SL-254-50"}} });
        hand["mechanics"][0]["source"] =
            serde_json::json!({ "user": { "path": cat_s, "item": "TUBE-25-50" } });
        let want = Combo::from_project(&hand, &dir).unwrap();
        assert_eq!(d.combo().project(), want.project());
        let m = &d.combo().sys.mechanics[0];
        assert_eq!((m.at(), m.holds.clone()), ("stop", vec!["L1".to_string()]));
        // 差し替えた組合せで系ができる（保持する L1 はユーザーカタログの品になった）
        let f = tmp.join("p.json");
        std::fs::write(&f, d.combo().project().to_string()).unwrap();
        let gd = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/glass");
        let lay = lensbench_engine::Session::new().preview_layout(
            &serde_json::json!({ "file": f.display().to_string(), "glass_dirs": [gd.display().to_string()] }),
            &serde_json::json!({}),
        )
        .unwrap();
        assert_eq!(lay["mechs"].as_array().map(Vec::len), Some(2), "{lay}");
        std::fs::remove_dir_all(&tmp).ok();
    }
}
