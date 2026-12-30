//! 動き（ズーム・フォーカス）と絞りの位置（[`lensbench_gui_model::position`]）を、計算の側に当てる（serve の `motion_at`）。文書は
//! 変えず、元に戻すの段にも積まない。スライダーの画面は [`super::motion_bar`] と [`super::iris_bar`]

use super::*;
use lensbench_gui_model::pace::Hold;
use lensbench_gui_model::position::{self, Positions};

/// 文書ごとのスライダー
#[derive(Default)]
pub(super) struct PosBar {
    pub(super) at: Positions,
    /// 絞りのスライダーを出しているか
    iris_shown: bool,
    /// 動きのスライダーをしまったか（動きのある文書では、ふだんは出す）
    motions_hidden: bool,
    /// 再生している動き
    pub(super) play: Option<Play>,
    /// つまみを押している（画面のスライダーが立て、ポインタを離すと [`Core::pos_tick`] が下ろす）
    pub(super) held: bool,
    /// 図の下書きだけを先に頼んだ位置（計算の側に当てたら忘れる）
    pub(super) drawn: Option<Value>,
    /// 図に薄く重ねる、動きの両端の位置
    pub(super) ends: super::pos_ends::Ends,
}

/// 動きの再生（端から端まで行って戻る）
pub(super) struct Play {
    /// 動きの名前
    pub(super) name: String,
    /// 始めた位置（割合）と、そのときの画面の時刻 [s]
    from: f64,
    since: f64,
    /// 当てた最後の位置。ほかの操作が変えたら再生をやめる
    put: position::At,
}

impl Core {
    /// スライダーを動かしている（再生か、つまみを引いている）
    pub(super) fn sliding(&self) -> bool {
        self.d.pos.play.is_some() || self.d.pos.held
    }

    pub(super) fn iris_shown(&self) -> bool {
        self.d.pos.iris_shown && self.d.sys.summary.is_some()
    }

    /// 文書に動きがあるか（あれば「動き」のボタンを出す）
    pub(super) fn has_motions(&self) -> bool {
        self.d.sys.summary.is_some() && !self.d.doc.truth_ref().motions.is_empty()
    }

    pub(super) fn motions_shown(&self) -> bool {
        self.has_motions() && !self.d.pos.motions_hidden
    }

    /// 絞りのスライダーを出す・しまう。しまうと開放に戻す
    pub(super) fn show_iris(&mut self, on: bool) {
        self.d.pos.iris_shown = on;
        if !on {
            self.d.pos.at.iris = None;
        }
    }

    /// 動きのスライダーを出す・しまう。しまうと状態の値に戻す
    pub(super) fn show_motions(&mut self, on: bool) {
        self.d.pos.motions_hidden = !on;
        if !on {
            self.d.pos.play = None;
            self.d.pos.at.release();
        }
    }

    /// 動き name を位置 at に
    pub(super) fn put_motion(&mut self, name: &str, at: position::At) {
        let d = &mut self.d;
        let state = d.core.doc.gui_view().shown();
        d.pos.at.put(d.core.doc.truth_ref(), state, name, at);
    }

    /// 動き name を今の位置から再生する（now は画面の時刻 [s]）・再生を止める
    pub(super) fn toggle_play(&mut self, name: &str, now: f64) {
        if self.d.pos.play.take().is_some_and(|p| p.name == name) {
            return;
        }
        let p = self.d.doc.truth_ref();
        let Some(m) = p.motion(name) else { return };
        let at = self.d.pos.at.thumb(m, self.d.doc.gui_view().shown());
        let from = m.fraction(at).unwrap_or(0.0);
        self.put_motion(name, at);
        self.d.pos.play = Some(Play {
            name: name.into(),
            from,
            since: now,
            put: at,
        });
    }

    /// 再生のコマを進める。計算が間に合わなければ、間のコマは飛ぶ（当てるのはいつも今の時刻の位置）
    pub(super) fn play_tick(&mut self, ctx: &egui::Context) {
        let Some(play) = &self.d.pos.play else { return };
        let p = self.d.doc.truth_ref();
        let kept = self.d.pos.at.chosen(&play.name) == Some(play.put);
        let Some(m) = p.motion(&play.name).filter(|_| kept) else {
            self.d.pos.play = None;
            return;
        };
        let now = ctx.input(|i| i.time);
        let t = position::played(play.from, false, now - play.since);
        let (name, at) = (play.name.clone(), position::at(m, t, 4));
        self.put_motion(&name, at);
        if let Some(play) = &mut self.d.pos.play {
            play.put = at;
        }
        ctx.request_repaint();
    }

    /// 組合せの図の下書きの読み方（位置も当てる）
    pub(super) fn figure_req(&self, p: &Path) -> lensbench_engine::LoadReq {
        lensbench_engine::LoadReq {
            at: Some(self.d.pos.at.list()),
            ..self.load_req(p)
        }
    }

    /// 見ている状態が替わったら、動きの位置を外す
    pub(super) fn pos_follow_state(&mut self) {
        let state = self.d.doc.gui_view().shown().map(str::to_string);
        if self.d.pos.at.follow_state(state.as_deref()) {
            self.d.pos.play = None;
        }
    }

    /// システムを読んだ返事 v。same は同じ文書の組み直し（違う文書なら位置と、途中の面に置いた像面を外す）
    pub(super) fn pos_loaded(&mut self, v: &Value, same: bool) {
        let follower = self.d.popup_doc.copies.follower;
        // 途中の面に置いた像面も、その文書だけの見方。先に描いた図からも外す
        if !same && self.d.ses.conds.image.take().is_some() {
            self.request_layout();
        }
        let d = &mut self.d;
        let why = d.pos.at.loaded(v, d.core.doc.truth_ref(), same, follower);
        d.pos.ends.stale();
        if !same {
            d.pos.play = None;
        }
        if let Some(why) = why {
            self.info(why);
        }
    }

    /// 位置を当てた返事 v: 図・表・開いている解析を今の位置で作り直す
    pub(super) fn pos_moved(&mut self, v: &Value) {
        self.d.pos.at.read(v);
        self.refresh();
        self.read_params();
        self.rerun_built();
    }

    /// 選んだ位置を計算の側に当てる。前の返事と図を待っている間は待ち、いちばん新しい位置だけを当てる。画面に出ない位置
    /// （ほかのプログラムが serve で当てた動きなど）が残っていれば、それも外れる。スライダーを動かしている間は、今の位置で
    /// 頼んだカードの解析も終わるまで待ち（[`timing::DocTiming::holds`]）、図だけを先へ進める
    pub(super) fn pos_tick(&mut self, ctx: &egui::Context) {
        self.pos_follow_state();
        self.d.pos.held &= ctx.input(|i| i.pointer.any_down());
        let hold = match self.sliding() {
            true => self.cards_hold(),
            false => Hold::Free,
        };
        if hold == Hold::Over {
            // 図の下書きもこの解析に遅らされているので、図を待たずにやめる
            self.drop_queued();
        }
        if !self.d.pos.at.pending() && self.d.pos.drawn.take().is_some() {
            // 図だけを先へ進めた後で、計算の側に当ててある位置へ戻った: 図も戻す
            self.request_layout();
        }
        if !self.d.pos.at.pending()
            || self.d.sys.summary.is_none()
            || self.preview_busy()
            || self.d.load_stale()
            || !self.d.is_built()
        {
            return;
        }
        let at = self.d.pos.at.at();
        if self.busy_core() || hold == Hold::Wait {
            if self.sliding() && self.d.pos.drawn.as_ref() != Some(&at) {
                self.d.pos.drawn = Some(at);
                self.request_layout();
            }
            return;
        }
        self.d.pos.drawn = None;
        self.d.pos.at.sent = at.clone();
        self.d.combo_edit = Some(web_time::Instant::now());
        self.drop_queued();
        let call = Tag::MotionAt.call(json!({ "at": at }));
        self.call(Tag::MotionAt, call);
        self.request_layout();
    }

    /// 今の位置で頼んだカードの解析を待っているか
    fn cards_hold(&mut self) -> Hold {
        let (gen, d) = (self.d.sys_gen, &mut self.d);
        let waits = |id: u64| d.results.get(&id).is_some_and(|r| r.inflight > 0);
        d.tm.holds(gen, waits, web_time::Instant::now())
    }

    /// 今の位置（動きと絞り）の値を持つ状態を、今の状態の後に足して選ぶ
    pub(super) fn pos_to_state(&mut self) -> Result<(), String> {
        if self.d.pos.at.pending() || self.busy_core() || self.busy_short() {
            return Err(tr("Still computing this position. Try again when it is done").into());
        }
        let p = self.d.doc.truth();
        let from = self.d.doc.gui_view().state.clone();
        let pos = &self.d.pos.at;
        let name = pos.state_name(&p, |n| {
            p.states.iter().any(|s| s.name == n) || p.beam(n).is_some()
        });
        let rows = &self.d.sys.ld_rows;
        let face = |at: &str, k: &str| {
            let r = rows.iter().find(|r| r.name.as_deref() == Some(at))?;
            (r.moved.get(k).cloned()).or_else(|| lens_data::face_value(r, k))
        };
        let ops = pos.state_ops(&p, from.as_deref(), &name, &face)?;
        let mut view = self.d.doc.gui_view().clone();
        view.set_state(Some(name.clone()));
        self.d.doc.apply_ops(&ops, Some(&view))?;
        self.d.pos.play = None;
        self.d.pos.at.release();
        self.d.pos.at.iris = None;
        self.info_built(trf("Added the states {}", &[&name]));
        Ok(())
    }

    /// 見るパラメータ name を動きの位置が決めていれば、位置での値
    pub(super) fn moved_param(&self, name: &str) -> Option<f64> {
        let d = &self.d;
        if !d.pos.at.moving() {
            return None;
        }
        (d.pos.at).param(name, &d.doc.mark_ref(), &self.param_sys(), &d.sys.ld_rows)
    }
}
