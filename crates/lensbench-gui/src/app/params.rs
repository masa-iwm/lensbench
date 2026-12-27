//! 見るパラメータ（`3.t`・`L1.tx`・`G1.shift` など、名前で指す値）を読む・書く。値は文書に書くので、保存され、元に戻せる

use super::*;
use lensbench_gui_model::run_set::opt::combo_edit;
use lensbench_gui_model::run_set::placed;
use lensbench_gui_model::run_set::var_names::to_system;
use lensbench_project::edit_spec::{EditOp, Num};

/// 文書の要素・面に書く名前か（系全体の値 `aper`・`wave1` などは、システムのプロパティの節で変える）
pub(super) fn writable(name: &str) -> bool {
    name.contains('.')
}

/// [`writable`] でない名前を変えられない理由
pub(super) fn elsewhere(name: &str) -> String {
    trf(
        "{}: change this value in its own section of the system properties",
        &[&name],
    )
}

/// 書き終えていない値を待たせる操作（[`Core::put_off`]）
pub(super) enum PutOff {
    New,
    /// 今のタブの文書を、読んだファイルに替える（[`Core::open_doc_peeked`]）
    Open(PathBuf, Option<Value>),
    /// 元に戻す（true）・やり直すと、段の数
    Undo(bool, usize),
    /// 待たせた操作の後に変えた値（操作の前に書くと、元に戻すがこの値を戻す）
    Set(String, f64),
    /// 待たせた操作と、その後に変えた値を入れて保存する
    Save(super::save_as::SaveTo),
}

impl Doc {
    /// 値と保存を、待たせた操作の後に回す。文書を替える操作があれば、その前に（どちらも、頼んだときに見えていた文書の
    /// もの。後に回すと、値は落ち、次の文書が前の文書のファイルに書かれる）
    pub(super) fn queue(&mut self, op: PutOff) {
        let leaves = |o: &PutOff| matches!(o, PutOff::New | PutOff::Open(..));
        let at = self.put_off.iter().position(leaves);
        self.put_off.insert(at.unwrap_or(self.put_off.len()), op);
    }

    /// 値を書き終えるのを待っている保存があるか
    pub(super) fn save_waits(&self) -> bool {
        let asks = self.ask.as_ref().is_some_and(|a| a.saves);
        asks || self.save_later.is_some()
            || self.put_off.iter().any(|o| matches!(o, PutOff::Save(_)))
    }
}

impl Core {
    /// 見るパラメータの値を読む: 要素・群の動きと空気の厚さは文書から、ほかは今の系から 1 つの要求でまとめて（途中の誤りで止まれば残りは
    /// take が 1 つずつ頼む）
    pub(super) fn read_params(&mut self) {
        let mut calls = Vec::new();
        for p in self.d.ses.params.clone() {
            // 指していた物が無くなった名前は読まない（計算の側に無い）
            if !p.contains(GONE) && !self.read_doc(&p) {
                calls.push(Call::Get(GetReq::One(p)));
            }
        }
        self.call_each(Tag::Gets, calls);
    }

    /// 文書に値のある名前（[`placed::get`]）なら、文書の値を読んで true（動かせない物は値を無しにする）
    fn read_doc(&mut self, name: &str) -> bool {
        let Some(x) = placed::get(&self.d.doc.mark_ref(), name) else {
            return false;
        };
        let vals = &mut self.d.sys.param_vals;
        match x {
            Ok(x) => vals.insert(name.to_string(), x),
            Err(_) => vals.remove(name),
        };
        true
    }

    /// 見るパラメータを足す（読めない名前は断る）
    pub(super) fn add_param(&mut self, name: String) {
        match placed::get(&self.d.doc.mark_ref(), &name) {
            None if self.d.sys.summary.is_none() => {
                self.fail(tr("Open or build a system first, then add the parameter"));
            }
            None => self.call(Tag::Get, Call::Get(GetReq::One(name))),
            Some(Err(e)) => self.fail(format!("{name}: {e}")),
            Some(Ok(_)) => {
                self.read_doc(&name);
                if !self.d.ses.params.contains(&name) {
                    self.d.ses.params.push(name);
                }
            }
        }
    }

    /// パラメータの値を変える（文書に書くのは [`Core::flush_set`]）
    pub(super) fn set_param(&mut self, name: String, x: f64) {
        if !writable(&name) {
            return self.fail(elsewhere(&name));
        }
        if self.moved_param(&name).is_some() {
            return self.fail(lensbench_gui_model::position::moved_reason());
        }
        self.d.sys.param_vals.insert(name.clone(), x);
        if !self.d.put_off.is_empty() {
            return self.d.queue(PutOff::Set(name, x));
        }
        self.d.pending_set.insert(name, x);
    }

    /// 変えた値をまだ文書に書き終えていないか
    pub(super) fn setting(&self) -> bool {
        !self.d.pending_set.is_empty() || self.d.param_back || self.rows_waiting()
    }

    /// 今の文書をまだ書いていない保存があるか（値を待っている・上書きしてよいかを聞いている）
    fn save_pending(&self) -> bool {
        self.d.save_later.is_some() || self.asks_to_save()
    }

    /// 書き終えていない値か、それを待つ保存があれば、操作 op を書き終えた後に回して true（値が次の文書に入る・前の文書の
    /// 値が落ちる・元に戻した後に残りが当たる、のを防ぐ）
    pub(super) fn put_off(&mut self, op: PutOff) -> bool {
        self.flush_set();
        self.save_held();
        if !self.setting() && !self.save_pending() {
            return false;
        }
        self.d.put_off.push(op);
        self.fx.push(msg::Effect::Repaint);
        true
    }

    /// 待たせた操作を、値を書き終えていれば頼んだ順に行う。間に変えた値・保存があれば、続きの操作はそれを書き終えるまで待つ
    pub(super) fn run_put_off(&mut self) {
        if self.d.put_off.is_empty() || self.setting() || self.save_pending() {
            return;
        }
        let mut ops = std::mem::take(&mut self.d.put_off).into_iter();
        while let Some(op) = ops.next() {
            let waits = !matches!(op, PutOff::Set(..));
            if waits && (self.setting() || self.save_pending()) {
                self.d.put_off = std::iter::once(op).chain(ops).collect();
                return;
            }
            if waits {
                // 書いた値までを 1 段に
                self.commit_steps();
            }
            match op {
                PutOff::New => self.new_system(),
                PutOff::Open(p, v) => self.open_doc_peeked(&p, v.as_ref()),
                PutOff::Undo(back, n) => self.undo(back, n),
                PutOff::Set(name, x) => self.set_param(name, x),
                PutOff::Save(to) => self.save_when_ready(to),
            }
        }
    }

    /// 値を待たせた保存と操作をやめる
    pub(super) fn drop_waiting(&mut self) {
        self.d.save_later = None;
        self.d.put_off.clear();
    }

    /// 値を文書に書けない: 理由を出し、欄を今の値に戻す。待たせた保存・操作もやめる（書けなかったことが「保存しました」などで隠れる）
    fn refuse_set(&mut self, why: impl Into<String>) {
        self.fail(why.into());
        self.drop_waiting();
        self.read_params();
    }

    /// 変えた値を文書に書く。要素・群の動きはすぐ、空気と面の値は面の表が今の文書に追いついてからまとめて
    pub(super) fn flush_set(&mut self) {
        if self.d.pending_set.is_empty() {
            return;
        }
        let (moves, rest): (Vec<_>, Vec<_>) = {
            let doc = self.d.doc.mark_ref();
            (std::mem::take(&mut self.d.pending_set).into_iter())
                .partition(|(n, _)| placed::is_motion(&doc, n))
        };
        self.put_placed(moves);
        if rest.is_empty() {
            return;
        }
        // 組み直し・前の書き戻し・元に戻すの返事を待つ間は、値を持っておく
        let built = self.d.loc.built_combo.same(&self.d.doc);
        let wait = self.d.sys.asked_back.is_some() || self.d.load_stale || self.busy_core();
        if wait || !built || (self.rows_current() && !self.names_ready()) {
            return self.d.pending_set.extend(rest);
        }
        // 組んだのに面の表が無い（作れない系）
        if let Err(e) = self.rows_ready() {
            return self.refuse_set(e);
        }
        let faces = self.put_placed(rest);
        if faces.is_empty() {
            return;
        }
        if self.rows_current() {
            self.put_faces(faces);
        } else {
            // 空気を書いた後の系で
            self.d.pending_set.extend(faces);
        }
    }

    /// 文書に値のある名前の値を書く。残り（面の値）を返す
    fn put_placed(&mut self, vals: Vec<(String, f64)>) -> Vec<(String, f64)> {
        if vals.is_empty() {
            return vals;
        }
        let mut faces = Vec::new();
        let v = self.d.doc.view();
        let sys = &self.d.sys;
        let spans =
            lens_data::elem_spans(&v.span_ids(), &sys.elem_blocks, v.lead_stop, &sys.ld_rows);
        let m = self.face_map(&spans);
        for (n, x) in vals {
            let doc = self.d.doc.mark();
            match placed::put(&doc, (&m, &self.d.sys.ld_rows), &n, x) {
                None => faces.push((n, x)),
                Some(p) => {
                    if let Err(e) = p.and_then(|p| self.put_doc(&doc, &p)) {
                        self.refuse_set(format!("{n}: {e}"));
                    }
                }
            }
        }
        faces
    }

    /// 面の値 vals を文書に書く: 厚さ・半径・コーニックは面の表と同じ道で、ほかの値（非球面係数・偏心など）は serve の
    /// write_back で要素の面の上書きに
    fn put_faces(&mut self, vals: Vec<(String, f64)>) {
        let sys = self.param_sys();
        let (mut acts, mut names, mut rest) = (Vec::new(), Vec::new(), Vec::new());
        for (name, x) in vals {
            let n = to_system(&sys, &name).unwrap_or_else(|| name.clone());
            let Ok((j, k, v)) = combo_edit(&self.d.sys.ld_rows, &n, x) else {
                rest.push((name, n, x));
                continue;
            };
            let fields = Map::from_iter([(k.to_string(), v)]);
            let row = self.d.sys.ld_rows.get(j);
            if row.is_some_and(|r| {
                let now = lens_data::typed_before(r, &fields);
                now.iter().any(|(q, w)| q == k && *w == fields[k])
            }) {
                continue;
            }
            names.push(name);
            acts.push(lens_data::Act::Fields { j, fields });
        }
        if !acts.is_empty() {
            let was = self.d.doc.truth();
            self.d.status.error = false;
            self.on_ld(lens_data::Act::Batch(acts));
            if *self.d.doc.truth_ref() == was {
                // 書く所の無い面（キューブ BS の中など）は、面の表が黙って何もしないことがある
                if !self.d.status.error {
                    let why = tr("This value cannot be changed here");
                    self.fail(format!("{}: {why}", names.join(", ")));
                }
                self.drop_waiting();
                self.read_params();
            } else {
                self.name_step();
                // 残りは組み直した系で
                let left = rest.drain(..).map(|(name, _, x)| (name, x));
                self.d.pending_set.extend(left);
            }
        }
        if rest.is_empty() {
            return;
        }
        let ops = (rest.into_iter())
            .map(|(_, param, x)| EditOp::SetParam {
                param,
                value: Num(x),
            })
            .collect();
        match self.ask_write_back(ops) {
            Ok(()) => {
                self.d.param_back = true;
                self.name_step();
            }
            Err(e) => self.refuse_set(e),
        }
    }

    /// 今の文書 doc を p にする
    fn put_doc(
        &mut self,
        doc: &lensbench_docedit::doc::Doc,
        p: &lensbench_project::Project,
    ) -> Result<(), String> {
        let ops = lensbench_project::doc_ops::diff(&doc.project, p)?;
        if ops.is_empty() {
            return Ok(());
        }
        doc.free(&ops)?;
        self.name_step();
        self.apply_doc_ops(&ops)?;
        Ok(())
    }

    /// これから書く変更の、元に戻す段の名前
    fn name_step(&mut self) {
        self.d.combo_hist.kind = Some(tr("Parameters"));
    }
}
