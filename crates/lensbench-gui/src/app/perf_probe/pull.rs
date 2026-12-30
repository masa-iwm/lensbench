//! レイアウトの 2D の図の要素を引いて動かす段: 引いた値の図が画面に出るまでと、引いている間に更新されたカードの数を測る。
//!
//! 位置はフレームの数でなく時刻で決める（描画の速い exe ほど速く引いて、文書の変更が増えることが無い）

use super::*;
use std::collections::{HashMap, VecDeque};
use std::time::Duration;

/// 引く時間と、往復の周期
const TIME: Duration = Duration::from_secs(4);
const PERIOD_S: f64 = 2.0;
/// 引く幅の半分 [pt]
const REACH: f64 = 12.0;
/// 図がこの数だけ届くまでは [`TIME`] を過ぎても続ける（上限は [`PHASE_LIMIT`]）
const MIN_FIGURES: usize = 3;

/// 図の要素を引いている間の覚え
pub(super) struct Pull {
    /// つかんだ所（要素の真ん中）と、引き始めた時刻
    at: egui::Pos2,
    since: Instant,
    pressed: bool,
    /// 文書の版と、その版になったフレームの始まり（図を待っている版から後ろ）
    revs: VecDeque<(u64, Instant)>,
    /// 最後に見た文書の版と、頼んである図の文書の版
    rev: u64,
    asked: Option<u64>,
    /// 届いた図の数（[`super::super::doc::Doc::layouts`]）
    layouts: u64,
    /// 解析のパネルごとの結果の世代
    gens: HashMap<u64, u64>,
    changes: usize,
    cards: usize,
    /// 値を変えたフレームの始まりから、その値の図を描いたフレームの終わりまで [ms]
    follow: Vec<f64>,
}

impl Pull {
    /// 図の真ん中に近い、動かせる要素をつかむ。無ければ None
    pub(super) fn grab(c: &Core) -> Option<Pull> {
        let view = &c.d.p.combo_view;
        let fig = view.fig_rect?.shrink(2.0 * REACH as f32);
        let rows = c.d.doc.view();
        let at = (0..rows.len())
            .filter(|&k| !rows.fixed(k))
            .filter_map(|k| view.mid(k))
            .filter(|p| fig.contains(*p))
            .min_by(|a, b| {
                let far = |p: &egui::Pos2| p.distance_sq(fig.center());
                far(a).total_cmp(&far(b))
            })?;
        Some(Pull {
            at,
            since: Instant::now(),
            pressed: false,
            revs: VecDeque::new(),
            rev: c.d.doc.rev,
            asked: None,
            layouts: c.d.layouts,
            gens: gens(c).collect(),
            changes: 0,
            cards: 0,
            follow: Vec::new(),
        })
    }

    /// ポインタを今の時刻の位置へ（はじめのフレームで押す）
    pub(super) fn input(&mut self, raw: &mut egui::RawInput) {
        if !self.pressed {
            self.pressed = true;
            self.since = Instant::now();
            raw.events.push(egui::Event::PointerMoved(self.at));
            raw.events.push(egui::Event::PointerButton {
                pos: self.at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            });
            return;
        }
        let x = REACH * wave(self.since.elapsed().as_secs_f64() / PERIOD_S);
        let p = self.at + egui::vec2(x as f32, 0.0);
        raw.events.push(egui::Event::PointerMoved(p));
    }

    /// フレームの終わり（t0 はこのフレームの始まり）。引き終えたら true
    pub(super) fn frame(&mut self, c: &Core, t0: Instant) -> bool {
        let rev = c.d.doc.rev;
        if rev != self.rev {
            self.rev = rev;
            self.changes += 1;
            self.revs.push_back((rev, t0));
        }
        if c.d.layouts != self.layouts {
            self.layouts = c.d.layouts;
            // 図を頼んでから届くまで次の図は頼まないので、届いたのは前のフレームまでに頼んだ版の図
            if let Some(shown) = self.asked.take() {
                while self.revs.front().is_some_and(|r| r.0 < shown) {
                    self.revs.pop_front();
                }
                if let Some((_, at)) = self.revs.pop_front_if(|r| r.0 == shown) {
                    self.follow.push(at.elapsed().as_secs_f64() * 1e3);
                }
            }
        }
        if c.preview_busy() {
            self.asked = c.d.loc.built_combo.rev;
        }
        for (id, gen) in gens(c) {
            if self.gens.insert(id, gen) != Some(gen) {
                self.cards += 1;
            }
        }
        let t = self.since.elapsed();
        t > PHASE_LIMIT || t >= TIME && self.follow.len() >= MIN_FIGURES
    }

    /// 結果（frames はこの段のフレームの時間）
    pub(super) fn json(&self, frames: &Frames) -> Value {
        let mut v = frames.json(0);
        v["seconds"] = json!(r3(self.since.elapsed().as_secs_f64()));
        v["changes"] = json!(self.changes);
        v["figures"] = json!(self.follow.len());
        v["follow_ms"] = stats(&self.follow);
        v["cards"] = json!(self.cards);
        v
    }
}

/// 結果の出ている解析のパネルと、結果の世代
fn gens(c: &Core) -> impl Iterator<Item = (u64, u64)> + '_ {
    let shown = |r: &&CardRes| r.value.is_some();
    let results = c.d.results.iter();
    results
        .filter(move |(_, r)| shown(r))
        .map(|(id, r)| (*id, r.gen))
}

/// 周期 1 の三角波（0 から始まり、±1 の間を往復する）
fn wave(t: f64) -> f64 {
    1.0 - 4.0 * ((t + 0.25).rem_euclid(1.0) - 0.5).abs()
}

#[cfg(test)]
#[test]
fn the_wave_starts_at_rest_and_turns_at_one() {
    for (t, w) in [
        (0.0, 0.0),
        (0.25, 1.0),
        (0.5, 0.0),
        (0.75, -1.0),
        (1.0, 0.0),
    ] {
        assert!((wave(t) - w).abs() < 1e-12, "{t}: {}", wave(t));
    }
}
