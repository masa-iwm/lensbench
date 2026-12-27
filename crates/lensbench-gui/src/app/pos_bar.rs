//! 動き（ズーム・フォーカス）と絞りの位置（[`lensbench_gui_model::position`]）を、計算の側に当てる（serve の `motion_at`）。文書は
//! 変えず、元に戻すの段にも積まない。スライダーの画面は [`super::motion_bar`] と [`super::iris_bar`]

use super::*;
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
        let state = d.doc.gui_view().shown();
        d.pos.at.put(d.doc.truth_ref(), state, name, at);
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

    /// システムを読んだ返事 v。same は同じ文書の組み直し（違う文書なら位置を外す）
    pub(super) fn pos_loaded(&mut self, v: &Value, same: bool) {
        let follower = self.d.popup_doc.copies.follower;
        let d = &mut self.d;
        let why = d.pos.at.loaded(v, d.doc.truth_ref(), same, follower);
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
    /// （ほかのプログラムが serve で当てた動きなど）が残っていれば、それも外れる
    pub(super) fn pos_tick(&mut self) {
        self.pos_follow_state();
        if !self.d.pos.at.pending()
            || self.d.sys.summary.is_none()
            || self.busy_core()
            || self.preview_busy()
            || self.d.load_stale
            || !self.d.loc.built_combo.same(&self.d.doc)
        {
            return;
        }
        let at = self.d.pos.at.at();
        self.d.pos.at.sent = at.clone();
        self.d.combo_edit = Some(web_time::Instant::now());
        self.drop_queued();
        let call = Tag::MotionAt.call(json!({ "at": at }));
        self.call(Tag::MotionAt, call);
        self.request_layout();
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
        self.info(trf("Added the states {}", &[&name]));
        Ok(())
    }

    /// 見るパラメータ name を動きの位置が決めていれば、位置での値
    pub(super) fn moved_param(&self, name: &str) -> Option<f64> {
        let name = name.trim();
        if let Some(m) = self.d.pos.at.moved(name) {
            return m.value;
        }
        if !self.d.pos.at.moving() {
            return None;
        }
        // 文書に値のある名前は、住所がそのまま名前（上）。ほかは面の表の値
        if let Some((id, i)) = lensbench_gui_model::run_set::var_names::motion(name) {
            let k = match i {
                0 | 1 => format!("{id}.decenter/{i}"),
                2..=4 => format!("{id}.tilt/{}", i - 2),
                _ => return None,
            };
            return self.d.pos.at.moved(&k)?.value;
        }
        if lensbench_gui_model::run_set::placed::get(&self.d.doc.mark_ref(), name).is_some() {
            return None;
        }
        let n = lensbench_gui_model::run_set::var_names::to_system(&self.param_sys(), name);
        let n = n.unwrap_or_else(|| name.to_string());
        let (j, k) = n.split_once('.')?;
        let r = self.d.sys.ld_rows.get(j.parse::<usize>().ok()?)?;
        if k == "t" && r.moved.contains_key("t") {
            return Some(r.shown().gap());
        }
        r.moved.get(k)?.as_f64()
    }
}
