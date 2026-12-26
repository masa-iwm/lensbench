//! 控えとの比べ: 選んだ控えの文書を、タブに出さない裏の文書（[`Doc::kept`]）で計算する。返事の受け取り・組み直しは
//! ほかのタブの文書と同じ道（[`App::background_docs`]）、比べ方もほかの文書との比べと同じ（[`super::compare`]）

use super::*;
use lensbench_docedit::board::Compare;

/// 裏の文書が計算している控え
pub(super) struct KeptOf {
    /// 控えを持つ文書
    pub(super) owner: u64,
    pub(super) name: String,
    /// 今の系の状態・光束のうち、控えに無い名前（控えは基本で計算している）
    pub(super) lacks: Option<String>,
}

impl Core {
    /// 今の文書の控え name を計算している裏の文書
    pub(super) fn kept_doc(&self, name: &str) -> Option<u64> {
        let me = self.d.id;
        let of = |k: &KeptOf| k.owner == me && k.name == name;
        self.others
            .iter()
            .find(|d| d.kept.as_ref().is_some_and(of))
            .map(|d| d.id)
    }

    /// 文書 owner の控えを計算している裏の文書を捨てる
    pub(super) fn drop_kept(&mut self, owner: u64) {
        let of = |d: &Doc| d.kept.as_ref().is_some_and(|k| k.owner == owner);
        while let Some(i) = self.others.iter().position(of) {
            self.remove_doc(i);
        }
    }

    /// 比べる相手が控えなら、その裏の文書を用意し、状態・光束を今の結果を作った系（最後に組んだ文書）に
    /// そろえる。画面の選びは、作り直すまで結果に入っていないので使わない。控えに無い名前なら基本
    /// （[`KeptOf::lacks`]）。控えの中身が文書として読めなければ理由
    pub(super) fn sync_kept(&mut self) -> Option<String> {
        let Compare::Keep(name) = &self.d.p.board.compare else {
            if self.others.iter().any(|d| d.kept.is_some()) {
                self.drop_kept(self.d.id);
            }
            return None;
        };
        let name = name.clone();
        let why = |e: &str| trf("The kept system {} can't be computed: {}", &[&name, &e]);
        let id = match self.kept_doc(&name) {
            Some(id) => id,
            None => match self.add_kept(&name) {
                Ok(id) => id,
                Err(e) => return Some(why(&e)),
            },
        };
        let v = match self.d.loc.built_combo.get() {
            Some(m) => &m.view,
            None => self.d.doc.gui_view(),
        };
        let (state, beam) = (v.state.clone(), v.beam.clone());
        self.with_doc(id, |c| {
            let p = c.d.doc.truth_ref();
            let lacks = match (&beam, &state) {
                (Some(b), _) => p.beam(b).is_none().then_some(b),
                (_, Some(s)) => (!p.states.iter().any(|x| x.name == *s)).then_some(s),
                _ => None,
            }
            .cloned();
            let (state, beam) = match lacks {
                Some(_) => (None, None),
                None => (state, beam),
            };
            let v = c.d.doc.gui_view();
            let same = v.beam == beam && (beam.is_some() || v.state == state);
            if !same {
                let mut v = v.clone();
                match &beam {
                    Some(b) => v.set_beam(p, b),
                    None => v.set_state(state),
                }
                if let Err(e) = c.d.doc.apply_ops(&[], Some(&v)) {
                    return Some(e);
                }
            }
            if let Some(k) = &mut c.d.kept {
                k.lacks = lacks;
            }
            None
        })
        .flatten()
        .map(|e| why(&e))
    }

    /// 裏の文書 id の控えを読めなかった理由（ガラスやファイルが無いなど。比べる相手の選びは残し、カードに出す）
    pub(super) fn kept_error(&self, id: u64) -> Option<String> {
        let d = self.doc_by_id(id).filter(|d| d.kept.is_some())?;
        let e = d.status_err.as_ref().filter(|e| e.0 == Tag::Load)?;
        Some(e.1.clone())
    }

    /// 比べている控えに、今の系の状態・光束が無ければその断り（カードに出す）
    pub(super) fn kept_note(&self) -> Option<String> {
        let k = self.doc_by_id(self.compare_doc()?)?.kept.as_ref()?;
        let n = k.lacks.as_ref()?;
        Some(trf(
            "The kept system {} has no state or beam {}, so its base system is compared",
            &[&k.name, n],
        ))
    }

    /// 今の文書が控えの裏の文書なら、変わった分（足したとき・状態を替えたとき）を組む。「変えたらすぐ作り直す」を
    /// 切っていても組む。計算の要求は今の文書の順番待ちに入るので、裏の文書を回すとき（[`App::background_docs`]）に呼ぶ
    pub(super) fn build_kept(&mut self) {
        if self.d.kept.is_some() && !self.d.loc.built_combo.same(&self.d.doc) {
            self.build_doc();
        }
    }

    /// 今の文書を控え name のシステムに戻す（元に戻す 1 段。控えと比べる相手はそのまま）
    pub(super) fn restore_keep(&mut self, name: &str) -> Result<(), String> {
        let keep = (self.d.p.board.keep_of(name)).ok_or_else(|| "no such keep".to_string())?;
        let m = lensbench_docedit::doc::Doc::of_file(&keep.project)?;
        // 文書の丸ごとの置き換えで、面の表の行は使わないので、組み直しを待たず、組めない系からも戻せる。書き終えていない
        // 値（面の表・状態の表の組み直しを待つ値も）と、それを待つ保存・操作は戻る前の文書のものなのでやめる（頼んだ書き戻しの返事は、
        // 文書の版が違うので当たらない）
        self.d.doc.sync();
        self.d.pending_set.clear();
        self.d.sys.held_rows.clear();
        self.d.p.states.pending.clear();
        self.drop_waiting();
        self.drop_paste();
        // 戻す変更に続く像面合わせもやめる
        self.d.doc.refocus = None;
        self.d.combo_hist.focusing = None;
        // 控えに戻す前の、まだ積んでいない変更を先に積む
        self.d.combo_hist.commit(&mut self.d.doc);
        self.d.combo_hist.kind = Some(tr("Go back to a kept system"));
        self.adopt_mark(m);
        self.d.combo_hist.commit(&mut self.d.doc);
        self.info(trf("Went back to the kept system {}", &[&name]));
        self.rebuild_if_manual();
        Ok(())
    }

    /// 控え name の裏の文書を足す（今の文書の控えの裏の文書は 1 つだけ）
    fn add_kept(&mut self, name: &str) -> Result<u64, String> {
        let owner = self.d.id;
        self.drop_kept(owner);
        let keep = (self.d.p.board.keep_of(name)).ok_or_else(|| "no such keep".to_string())?;
        let ses = Session {
            combo: lensbench_docedit::doc::Doc::of_file(&keep.project)?,
            // パネルを持たない
            area_tabs: Some(Layout {
                areas: Default::default(),
                wins: Vec::new(),
            }),
            ..Default::default()
        };
        let id = self.next_doc;
        self.next_doc += 1;
        let work = doc_loc::work_dir().join(format!("doc{id}"));
        let mut d = Doc::new(
            (&self.new_engine(), id),
            &self.repaint,
            work,
            ses,
            false,
            Status::default(),
        );
        d.kept = Some(KeptOf {
            owner,
            name: name.to_string(),
            lacks: None,
        });
        self.others.push(d);
        Ok(id)
    }
}
