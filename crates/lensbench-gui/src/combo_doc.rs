//! 組合せ（GUI が持つ文書）と、カタログから足す位置。カタログのパネルは一覧だけを持ち、
//! 組合せは [`crate::app`] の Core が持つ

use crate::catalog::{pick_from, LensRow, RowKind};
#[cfg(test)]
use crate::combo::Combo;
use crate::combo::MechExt;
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

/// 文書の写し: 正と見え方（前の文書に戻す `Core::back_to_doc`・元に戻すの段・保存した文書・系を組んだ文書）
#[derive(Clone, Default)]
pub(crate) struct DocMark {
    pub truth: Option<lensbench_project::Project>,
    pub view: crate::gui_view::GuiView,
    /// 正が無いときだけ: 組合せのプロジェクトの JSON
    pub raw: Option<Box<serde_json::Value>>,
}

impl DocMark {
    /// 保存するプロジェクト: 正（無ければ組合せの JSON）と見え方（`gui.view`、空なら書かない）
    pub(crate) fn file(&self) -> serde_json::Value {
        let mut v = match (&self.truth, &self.raw) {
            (Some(p), _) => serde_json::to_value(p).unwrap_or_default(),
            (_, Some(v)) => (**v).clone(),
            _ => return serde_json::Value::Null,
        };
        let view = self.view.to_map();
        if !view.is_empty() && v.is_object() {
            v["gui"] = serde_json::json!({ "view": view });
        }
        v
    }

    /// 保存するプロジェクトの形 v（[`DocMark::file`]）の写し
    pub(crate) fn of_file(v: &serde_json::Value) -> Result<DocMark, String> {
        let mut p =
            lensbench_project::Project::from_json(&v.to_string()).map_err(|e| e.to_string())?;
        let view = p
            .gui
            .take()
            .and_then(|g| {
                g.get("view")
                    .and_then(serde_json::Value::as_object)
                    .map(crate::gui_view::GuiView::from_map)
            })
            .unwrap_or_default();
        Ok(DocMark {
            truth: Some(p),
            view,
            raw: None,
        })
    }

    /// 保存するプロジェクトの形 v の写し。正として読めなければ正なし（v をそのまま持つ）
    pub(crate) fn of_stored(v: serde_json::Value) -> DocMark {
        DocMark::of_file(&v).unwrap_or_else(|_| {
            let view = v
                .pointer("/gui/view")
                .and_then(serde_json::Value::as_object)
                .map(crate::gui_view::GuiView::from_map)
                .unwrap_or_default();
            let mut raw = v;
            if let Some(o) = raw.as_object_mut() {
                o.remove("gui");
            }
            DocMark {
                truth: None,
                view,
                raw: (!raw.is_null()).then(|| Box::new(raw)),
            }
        })
    }

    /// 写しの中のファイルのパスを f で書き換える（ポータブルの作業の保存の相対パス）。膜ファイルの名前は検索
    /// フォルダから引くので変えない。`%`・`$` で始まる名前（フォルダの印）と空の名前もそのまま
    pub(crate) fn map_paths(&mut self, f: &dyn Fn(&str) -> String) {
        let g = |p: &str| {
            if p.is_empty() || p.starts_with(['%', '$']) {
                p.to_string()
            } else {
                f(p)
            }
        };
        let map =
            |v: &mut serde_json::Value| lensbench_project::doc_ops::map_paths(v, &g, &|_| false);
        if let Some(t) = &mut self.truth {
            let mut v = serde_json::to_value(&*t).unwrap_or_default();
            map(&mut v);
            if let Ok(q) = serde_json::from_value(v) {
                *t = q;
            }
        }
        if let Some(v) = &mut self.raw {
            map(v);
        }
    }

    /// 作業の保存の組合せ（試験だけ。[`DocMark::file`] から作る。読めなければ空）
    #[cfg(test)]
    pub(crate) fn session_combo(&self) -> Combo {
        crate::app::doc_file::stored::read(&self.file()).unwrap_or_default()
    }
}

/// 作業の保存（`Session`）の文書: 保存するプロジェクトの形（[`DocMark::file`]）で書き、読む
pub(crate) mod stored_mark {
    use super::DocMark;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub(crate) fn serialize<S: Serializer>(m: &DocMark, s: S) -> Result<S::Ok, S::Error> {
        m.file().serialize(s)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<DocMark, D::Error> {
        Ok(DocMark::of_stored(serde_json::Value::deserialize(d)?))
    }

    /// [`stored_mark`] の Option 版
    pub(crate) mod opt {
        use super::*;

        pub(crate) fn serialize<S: Serializer>(
            m: &Option<DocMark>,
            s: S,
        ) -> Result<S::Ok, S::Error> {
            m.as_ref().map(DocMark::file).serialize(s)
        }

        pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
            d: D,
        ) -> Result<Option<DocMark>, D::Error> {
            Ok(Option::<serde_json::Value>::deserialize(d)?.map(DocMark::of_stored))
        }
    }
}

/// 文書（正と見え方）と、カタログから足すときの位置
pub(crate) struct ComboDoc {
    /// 試験だけ: 正から作った組合せ（照合の試験が前の当て方と比べる。[`ComboDoc::combo_mut`] で直接書いた変更は
    /// 次の [`ComboDoc::sync`] が正に当てる）
    #[cfg(test)]
    combo_: Combo,
    /// 足す玉をこの要素の直後へ（組合せの図で選んでいる要素。無ければ後ろ）
    pub insert_after: Option<usize>,
    /// 最後に玉を足した: 系ができたら像面を近軸の焦点へ動かす
    pub refocus: bool,
    /// 文書の版。文書を置くたび（[`ComboDoc::set_doc`]）に 1 つ進める（写しと同じかは版で見て、毎フレーム文書を
    /// 丸ごと比べない）
    pub rev: u64,
    /// 試験だけ: 版を進めたときの組合せ（[`ComboDoc::combo_mut`] で直接書いた変更を正に当てる）
    #[cfg(test)]
    seen: Option<Combo>,
    /// 試験だけ: 組合せを直接書いた（[`ComboDoc::combo_mut`]）。書いていないのに組合せが変わっていたら
    /// [`ComboDoc::sync`] が落ちる（正に届かない書き換えを試験が見逃さない）
    #[cfg(test)]
    touched: bool,
    /// 文書の行（版が進んだら作り直す、[`ComboDoc::view`]）
    pub views: ViewCache,
    /// 文書の正（型つきのプロジェクト）。None は開いた組合せがプロジェクトとして読めない（`raw` がその JSON）
    truth: Option<lensbench_project::Project>,
    /// 正が無いときの組合せのプロジェクトの JSON（系を組む・保存に使う）
    raw: Option<Box<serde_json::Value>>,
    /// 組合せを正にできなかった理由（組合せがプロジェクトとして読めない）
    pub truth_err: Option<String>,
    /// 見え方（ロック・今の状態・表のコメント行と行の順・状態だけの値の印）
    gui_view: crate::gui_view::GuiView,
    /// 画面に出した [`ComboDoc::truth_err`]（同じ理由を毎画面出さない）
    told_err: Option<String>,
    /// 数えた版と [`ComboDoc::census`]（毎画面数え直さない）
    census_at: std::cell::Cell<Option<(u64, [usize; 3])>>,
}

impl Default for ComboDoc {
    /// 空の文書
    fn default() -> Self {
        let mut d = ComboDoc::blank();
        d.clear();
        d
    }
}

/// 文書の写し（最後に系を作った・保存した文書）と、今の文書と比べた版とその答え。版が同じ間は比べ直さない
#[derive(Default)]
pub(crate) struct Snap {
    mark: Option<DocMark>,
    /// 今の文書と比べた版と、そのときの答え
    seen_at: std::cell::Cell<Option<(u64, bool)>>,
}

impl Snap {
    /// 文書 doc の今の写し
    pub(crate) fn of(doc: &ComboDoc) -> Snap {
        Snap {
            mark: Some(doc.mark_ref()),
            seen_at: std::cell::Cell::new(Some((doc.rev, true))),
        }
    }

    /// 別の文書の写し m（今の文書の版と比べた答えは覚えていない。版はほかの文書のものと重なりうる）
    pub(crate) fn of_mark(m: DocMark) -> Snap {
        Snap {
            mark: Some(m),
            seen_at: Default::default(),
        }
    }

    pub(crate) fn is_none(&self) -> bool {
        self.mark.is_none()
    }

    /// 写した文書
    pub(crate) fn get(&self) -> Option<&DocMark> {
        self.mark.as_ref()
    }

    /// doc の今の文書と同じか（正と見え方。正が無ければ写した版と同じか）。比べた版のままなら前の答えを返す
    pub(crate) fn same(&self, doc: &ComboDoc) -> bool {
        if let Some((rev, same)) = self.seen_at.get() {
            if rev == doc.rev {
                return same;
            }
        }
        let same = self.mark.as_ref().is_some_and(|m| doc.is_at(m));
        self.seen_at.set(Some((doc.rev, same)));
        same
    }
}

impl ComboDoc {
    /// 試験だけ: 正から作った組合せ（前の当て方との照合）
    #[cfg(test)]
    pub(crate) fn combo(&self) -> &Combo {
        &self.combo_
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

    /// 試験だけ: 組合せ combo の文書（組合せはここで文書にする）
    #[cfg(test)]
    pub(crate) fn new(combo: Combo) -> Self {
        let mut d = ComboDoc::blank();
        d.replace(combo);
        d
    }

    /// 何も置いていない文書（置く前だけ）
    fn blank() -> Self {
        ComboDoc {
            #[cfg(test)]
            combo_: Combo::default(),
            insert_after: None,
            refocus: false,
            rev: 0,
            #[cfg(test)]
            seen: None,
            #[cfg(test)]
            touched: false,
            views: ViewCache::default(),
            truth: None,
            raw: None,
            truth_err: None,
            gui_view: Default::default(),
            told_err: None,
            census_at: Default::default(),
        }
    }

    /// 文書を空の文書（[`lensbench_combo::doc_open::empty`]、見え方は既定）にする
    pub(crate) fn clear(&mut self) {
        self.put_doc(
            lensbench_combo::doc_open::empty(),
            &Default::default(),
            std::path::Path::new(""),
        )
        .expect("the empty document");
    }

    /// 別の文書 m を開いた: 前の文書との差を操作にしない。work は相対パスの元
    pub(crate) fn open(&mut self, m: DocMark, work: &std::path::Path) -> Result<(), String> {
        self.put_mark(m, work)
    }

    /// 文書の正の JSON。正が無ければ（開いた組合せがプロジェクトとして読めない）その組合せの JSON
    pub(crate) fn project(&mut self) -> serde_json::Value {
        self.sync();
        self.project_now()
    }

    /// [`ComboDoc::project`]（前の [`ComboDoc::sync`] のまま）
    pub(crate) fn project_now(&self) -> serde_json::Value {
        match (&self.truth, &self.raw) {
            (Some(p), _) if self.truth_err.is_none() => serde_json::to_value(p).unwrap_or_default(),
            (_, Some(v)) => (**v).clone(),
            _ => serde_json::Value::Null,
        }
    }

    /// 保存するプロジェクト: 文書の正と見え方（`gui.view`、空なら書かない）
    pub(crate) fn project_file(&mut self) -> serde_json::Value {
        self.sync();
        self.mark_ref().file()
    }

    /// 試験だけ: 作業の保存の組合せ（保存するプロジェクトから作る）
    #[cfg(test)]
    pub(crate) fn session_combo(&self) -> Combo {
        self.mark_ref().session_combo()
    }

    /// 写し m の文書（作業の保存から戻す）。正も組合せの JSON も無い・読めない写しは空の文書
    pub(crate) fn of_mark(m: DocMark) -> Self {
        let mut d = ComboDoc::default();
        if m.truth.is_some() || m.raw.is_some() {
            // 読めなければ空の文書のまま（作業の保存が壊れていても起動する）
            let _ = d.put_mark(m, std::path::Path::new(""));
        }
        d
    }

    /// 系の名前
    pub(crate) fn name(&self) -> &str {
        match (&self.truth, &self.raw) {
            (Some(p), _) => &p.name,
            (_, Some(v)) => v["name"].as_str().unwrap_or_default(),
            _ => "",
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

    /// 動かす量の範囲（文書の正の `ranges`。毎フレーム描く表から呼ぶので、組み直しも写しもしない）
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
                self.raw = Some(Box::new(self.combo_.project()));
                return;
            }
        };
        self.truth_err = None;
        self.raw = None;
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

    /// 多重構成の表が読む文書（文書の正と、状態を当てた写し）。正が無ければ None
    pub(crate) fn mc_doc(&self) -> Option<std::rc::Rc<crate::state_table::McDoc>> {
        let t = self.truth.as_ref().filter(|_| self.truth_err.is_none())?;
        let v = &self.gui_view;
        Some(self.views.mc(self.rev, || {
            crate::state_table::McDoc::of(t, v.state.as_deref(), &v.sys_own).with_view(v)
        }))
    }

    /// 今の文書に戻すための写し（[`DocMark`]）
    pub(crate) fn mark(&mut self) -> DocMark {
        self.sync();
        self.mark_ref()
    }

    /// [`ComboDoc::mark`]（前の [`ComboDoc::sync`] のまま）
    pub(crate) fn mark_ref(&self) -> DocMark {
        DocMark {
            truth: self.truth_ref().cloned(),
            view: self.gui_view.clone(),
            raw: self
                .truth_ref()
                .is_none()
                .then(|| self.raw.clone())
                .flatten(),
        }
    }

    /// 今の文書が写し m と同じ（正と見え方。正が無ければ組合せの JSON と見え方）
    pub(crate) fn is_at(&self, m: &DocMark) -> bool {
        let same = match (&m.truth, self.truth_ref()) {
            (Some(a), Some(b)) => a == b,
            (None, None) => m.raw.is_some() && m.raw == self.raw,
            _ => false,
        };
        same && m.view == self.gui_view
    }

    /// 文書を写し m にする（正が無い写しは組合せの JSON から開き直す。work は相対パスの元）
    pub(crate) fn put_mark(&mut self, m: DocMark, work: &std::path::Path) -> Result<(), String> {
        match (m.truth, m.raw) {
            (Some(q), _) => self.put_doc(q, &m.view, work),
            (None, Some(v)) => {
                let q = lensbench_combo::doc_open::open(&v, work)?;
                self.put_doc(q, &m.view, work)
            }
            (None, None) => Err("no document".into()),
        }
    }

    /// 文書の要素・状態・面の上書きと面の操作の数（消す操作の後に戻し方を出す）
    pub(crate) fn census(&self) -> [usize; 3] {
        fn walk(bs: &serde_json::Value, top: bool, n: &mut [usize; 3]) {
            for (i, b) in bs.as_array().into_iter().flatten().enumerate() {
                let ty = b["type"].as_str().unwrap_or_default();
                let lead =
                    top && i == 0 && ty == "stop" && b["id"].as_str().unwrap_or("").is_empty();
                // 要素だけ（空気・群・検出器・系の入射の絞りは数えない）
                if lensbench_combo::beam_doc::ELEMS.contains(&ty) && !lead {
                    n[0] += 1;
                    for k in ["surface_edits", "surface_ops"] {
                        n[2] += b[k].as_array().map_or(0, Vec::len);
                    }
                }
                for k in lensbench_project::BLOCK_LISTS {
                    if let Some(sub) = b.pointer(k) {
                        walk(sub, false, n);
                    }
                }
            }
        }
        if let Some((rev, n)) = self.census_at.get() {
            if rev == self.rev {
                return n;
            }
        }
        let Some(p) = self.truth_ref() else {
            return [0; 3];
        };
        let mut n = [0, p.states.len(), 0];
        if let Ok(v) = serde_json::to_value(&p.blocks) {
            walk(&v, true, &mut n);
        }
        self.census_at.set(Some((self.rev, n)));
        n
    }

    /// 見え方（保存の `gui.view`）
    pub(crate) fn gui_view(&self) -> &crate::gui_view::GuiView {
        &self.gui_view
    }

    /// 文書の行（今の正から。版が前に作ったときと同じなら作り直さない）
    pub(crate) fn view(&self) -> std::rc::Rc<DocView> {
        self.views.get(self.truth_ref(), &self.gui_view)
    }

    /// 組合せの窓が読む文書（正・見え方と行 rows＝[`ComboDoc::view`]）。正が無ければ None
    pub(crate) fn win<'a>(&'a self, rows: &'a DocView) -> Option<crate::combo::Win<'a>> {
        Some(crate::combo::Win {
            p: self.truth_ref()?,
            v: &self.gui_view,
            rows,
        })
    }

    /// 試験だけ: 文書を丸ごと組合せ c のもの（正は c の文書、見え方は c の見え方）にする。正にできなければ
    /// 正なし（c のプロジェクトの JSON を持つ）
    #[cfg(test)]
    pub(crate) fn replace(&mut self, mut c: Combo) {
        c.freeze_ids();
        c.drop_hidden_lead();
        let view = crate::gui_view::GuiView::of(&c);
        match crate::app::doc_file::doc_of(&c) {
            Ok(t) => {
                self.set_doc(t, view);
                #[cfg(test)]
                self.follow_combo(c);
            }
            Err(e) => {
                self.raw = Some(Box::new(c.project()));
                self.gui_view = view;
                #[cfg(test)]
                {
                    self.combo_ = c;
                    self.seen = Some(self.combo_.clone());
                }
                self.rev += 1;
                self.truth = None;
                self.truth_err = Some(e);
                self.views.set_rev(self.rev);
            }
        }
    }

    /// 文書を正 truth と見え方 view にする。版を進め、画面の行も正から作る
    fn set_doc(&mut self, truth: lensbench_project::Project, view: crate::gui_view::GuiView) {
        self.gui_view = view;
        self.rev += 1;
        self.truth = Some(truth);
        self.raw = None;
        self.truth_err = None;
        if let Some(t) = &self.truth {
            let v = &self.gui_view;
            let x = crate::doc_view::DocView::build(t, v.state.as_deref(), v);
            self.views.put(self.rev, x);
        }
        self.views.set_rev(self.rev);
    }

    /// 試験だけ: 置いた正から作った組合せ combo を持つ（見え方を当てる）。組合せが正を書き戻すか確かめる
    #[cfg(test)]
    fn follow_combo(&mut self, mut combo: Combo) {
        combo.freeze_ids();
        combo.drop_hidden_lead();
        self.gui_view.apply_to(&mut combo);
        self.combo_ = combo;
        self.seen = Some(self.combo_.clone());
        if checking() {
            assert_eq!(
                crate::app::doc_file::doc_of(&self.combo_)
                    .ok()
                    .map(|p| serde_json::to_value(p).unwrap()),
                self.truth
                    .as_ref()
                    .map(|t| serde_json::to_value(t).unwrap()),
                "the combination made from the document doesn't write it back"
            );
        }
        self.check_round_trip();
    }

    /// 文書の操作を正に当てる。見え方は view（元に戻すの段・窓が決めた見え方）か、無ければ今の見え方を操作に
    /// 合わせたもの（[`crate::gui_view::GuiView::apply_with`]）。work は相対パスの元（試験の組合せだけが使う）
    pub(crate) fn apply_ops(
        &mut self,
        ops: &[lensbench_project::doc_ops::DocOp],
        view: Option<&crate::gui_view::GuiView>,
        #[allow(unused_variables)] work: &std::path::Path,
    ) -> Result<(), String> {
        let t = self.truth().ok_or_else(|| {
            crate::i18n::tr("The combination can't be written as a project").to_string()
        })?;
        let (q, v) = match view {
            Some(v) => v.apply_with(t, ops, false)?,
            None => self.gui_view.apply_with(t, ops, true)?,
        };
        // 試験だけ: 組合せを合わせ（できなければ当てた文書から作り直す）、作り直した組合せと要素が同じ（面の上書きを
        // 付けたときの面の並びの印は、作り直すと付けない）
        #[cfg(test)]
        let c = {
            let mut c = self.combo_.clone();
            if !c.follow_doc(&q, ops) {
                c = self.combo_of(&q, work)?;
            }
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
            c
        };
        self.set_doc(q, v);
        #[cfg(test)]
        self.follow_combo(c);
        Ok(())
    }

    /// 文書を丸ごと q と見え方 view にする（元に戻すの段で、差の操作にできない側。work は相対パスの元）
    pub(crate) fn put_doc(
        &mut self,
        q: lensbench_project::Project,
        view: &crate::gui_view::GuiView,
        #[allow(unused_variables)] work: &std::path::Path,
    ) -> Result<(), String> {
        let (q, v) = view.apply_with(q, &[], false)?;
        #[cfg(test)]
        let c = self.combo_of(&q, work)?;
        self.set_doc(q, v);
        #[cfg(test)]
        self.follow_combo(c);
        Ok(())
    }

    /// 試験だけ: 文書 q から作り直した組合せ（見え方は今の組合せから）
    #[cfg(test)]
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

    /// 画面ごとに 1 回呼ぶ: 画面の行の覚えを今の版にする。文書は置くとき（[`ComboDoc::set_doc`]・
    /// [`ComboDoc::replace`]）にだけ変わるので、ここでは比べない。試験だけ、[`ComboDoc::combo_mut`] で直接書いた
    /// 変更を差の操作にして正に当てる
    pub(crate) fn sync(&mut self) {
        #[cfg(test)]
        if self.seen.as_ref() != Some(&self.combo_) {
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
            // 名前は文書の中で別々に（つなぐ相手を名前で選ぶので）
            let mut ms = self.mechanics();
            let mut name = r.part.clone();
            let mut n = 2;
            while ms.iter().any(|m| m.name == name) {
                name = format!("{} {n}", r.part);
                n += 1;
            }
            // 置く要素がカタログの玉で、その径が部品の保持径に入るなら、その玉を保持して座に合わせる
            let view = self.view();
            let held = ids
                .iter()
                .position(|x| !at.is_empty() && *x == at)
                .and_then(|k| view.catalog_part(k))
                .and_then(|(vendor, part)| {
                    lenses
                        .iter()
                        .find(|l| l.vendor == vendor && l.part == part && l.kind != RowKind::Mech)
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
        let view = self.view();
        let n = view.len();
        let at = after.map_or(n, |k| k + 1);
        let (pick, air) = pick_from(r);
        let mut edits = Vec::new();
        // 最後に足す: 前の最後の要素の後（像面までだった空気）は小さな間隔にし、足した玉の後の空気は系ができたら
        // 近軸の焦点まで（2 枚目で像面が遠くに残って像が崩れない）。間に入れるときは前の空気を半分ずつ分ける
        let last = at >= n && n > 0;
        if last {
            let air_after = view.air(n - 1).is_some();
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
            .pick_at(k)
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
        let mut ms = self.mechanics();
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

    /// 文書の機構部品の並び
    fn mechanics(&self) -> Vec<crate::combo::MechPlacement> {
        self.truth_ref()
            .map(|p| p.mechanics.clone())
            .unwrap_or_default()
    }

    /// 経路の k 番目の要素（文書の基本のブロックと後の空気から。状態は当てない）
    fn pick_at(&self, k: usize) -> Option<crate::combo::Pick> {
        let id = self.view().span_ids().get(k).cloned()?;
        lensbench_combo::doc_edit::pick_in(self.truth_ref()?, &id)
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

    /// 空の文書は空の組合せの文書と同じ（保存の形と見え方）
    #[test]
    fn the_empty_document_is_the_empty_combination() {
        let d = ComboDoc::default();
        let want = ComboDoc::new(Combo::default());
        assert_eq!(d.mark_ref().file(), want.mark_ref().file());
        assert!(d.gui_view() == want.gui_view());
    }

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

    /// 保存するプロジェクト（正と見え方）と作業の保存に書く組合せは、組合せから書いた形と同じ。例題全部で
    #[test]
    fn the_saved_file_matches_the_combination() {
        let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let dir = root.join("examples/projects");
        let mut n = 0;
        for e in std::fs::read_dir(&dir).unwrap() {
            let f = e.unwrap().path();
            if f.extension().is_none_or(|x| x != "json") {
                continue;
            }
            let v: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
            let Ok(mut c) = Combo::from_project(&v, &dir) else {
                continue;
            };
            crate::app::doc_file::apply_view(&mut c, v.get("gui"));
            let mut d = ComboDoc::new(c);
            let want = crate::app::doc_file::project_file(d.combo());
            assert_eq!(d.project_file(), want, "{f:?}");
            let back = d.session_combo();
            assert_eq!(crate::app::doc_file::project_file(&back), want, "{f:?}");
            n += 1;
        }
        assert!(n > 20, "{n}");
    }

    /// 見え方は文書の操作に付いていく: id を変えた要素のロックは新しい id に、消した要素のロックは消え、名前を変えた
    /// 状態は今の状態のまま、消した状態は基本に、足した状態は今の状態に
    #[test]
    fn the_view_follows_the_operations() {
        use crate::combo::{ElemKind, Pick};
        use lensbench_project::doc_ops::DocOp;
        let mut c = Combo::default();
        c.push_elem(Pick::new(ElemKind::Plate));
        c.push_elem(Pick::new(ElemKind::Plate));
        c.set_state_names(&["S"]);
        let mut d = ComboDoc::new(c);
        let ids = d.view().ids();
        let (a, b) = (ids[0].clone(), ids[1].clone());
        let mut v = d.gui_view().clone();
        v.set_lock(&a, true, true);
        v.set_lock(&b, true, false);
        v.state = Some("S".into());
        let w = std::path::Path::new("");
        d.apply_ops(&[], Some(&v), w).unwrap();
        let ops = [DocOp::RenameBlock {
            block: a.clone(),
            to: "X".into(),
        }];
        d.apply_ops(&ops, None, w).unwrap();
        let g = d.gui_view();
        assert!(
            g.is_locked("X") && g.place_locked("X") && !g.is_locked(&a),
            "{g:?}"
        );
        assert!(d.combo().elems()[0].locked());
        let ops = [DocOp::RemoveBlock {
            block: b.clone(),
            air: true,
        }];
        d.apply_ops(&ops, None, w).unwrap();
        assert_eq!(d.gui_view().locked, vec!["X".to_string()]);
        let ops = [DocOp::RenameState {
            state: "S".into(),
            to: "T".into(),
        }];
        d.apply_ops(&ops, None, w).unwrap();
        assert_eq!(d.gui_view().state.as_deref(), Some("T"));
        let ops = [DocOp::AddState {
            state: "U".into(),
            from: Some("T".into()),
            after: None,
        }];
        d.apply_ops(&ops, None, w).unwrap();
        assert_eq!(d.gui_view().state.as_deref(), Some("U"));
        let ops = [DocOp::RemoveState { state: "U".into() }];
        d.apply_ops(&ops, None, w).unwrap();
        assert_eq!(d.gui_view().state, None);
    }

    /// 別の文書から作った写しは、版が同じでも中身を比べる（作業の保存から戻した文書の未保存の印）
    #[test]
    fn a_snap_of_another_document_compares_the_content() {
        use crate::combo::{ElemKind, Pick};
        let mut a = Combo::default();
        a.push_elem(Pick::new(ElemKind::Plate));
        let saved = Snap::of_mark(ComboDoc::new(a.clone()).mark_ref());
        a.push_elem(Pick::new(ElemKind::Plate));
        let d = ComboDoc::new(a);
        assert!(!saved.same(&d));
        assert!(Snap::of(&d).same(&d));
    }
}
