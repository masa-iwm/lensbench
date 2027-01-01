//! 解析のカードをいつ計算し直すか: 系が変わった後・「更新」・頼まれた計算が組み直しを待つ間・条件の帯の変更と、値を
//! 動かしている間の順番。動かしている間にどの格子で回すかは [`crate::pace`]、カードの結果は [`CardRes`]。
//!
//! 画面は、開いているカード（[`Card`]）を渡し、答えのとおりに頼む

use std::collections::BTreeSet;

use lensbench_gui_base::ana_params::takes_cutoff;
use serde_json::{Map, Value};
use web_time::Instant;

use super::card_res::{Answer, CardRes};
use super::DocCore;
use crate::pace::{auto_points, coarse_args, has_coarse, Grid, Hold, LIGHT_MS, SETTLE, STALE};

/// 系を読んだ後に、どの解析を計算し直すか（結果の無い解析はいつも計算する）
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rerun {
    /// 系が変わった: 「自動で更新」が入なら、カードの「自動」が入の解析
    System,
    /// 「更新」を押した: カードの「自動」が入の解析のうち、結果が前の系の物
    Update,
    /// 開いている解析をすべて（カードを並べ直した後など）
    All,
}

/// 開いている解析のカード
#[derive(Clone, Copy, Debug)]
pub struct Card<'a> {
    pub id: u64,
    pub cmd: &'a str,
    /// カードの「自動」が入
    pub live: bool,
    /// 「自動で更新」が入（アプリの設定）
    pub auto_update: bool,
}

/// 今回回す解析
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Round {
    /// 値を動かしている: 軽い解析と粗い格子の下書きだけ（[`DocCore::light_round`]）
    Light(Rerun),
    /// 止まった: 残り全部（[`DocCore::rest_round`]）
    Rest(Rerun),
}

/// 計算し直すのを待っているカード
#[derive(Default)]
pub(super) struct Waiting {
    /// 開いている解析を計算し直す
    rerun: Option<Rerun>,
    /// 「更新」を押した: 次に読んだ系で [`Rerun::Update`] にする
    renew: bool,
    /// 変えた値を組み終える前に計算を頼んだカード
    built: BTreeSet<u64>,
    /// 条件の帯を変えたとき、前の計算を待っていたカード。返事が来たら、そのときの帯で 1 回だけ計算する（像面までの距離を
    /// ドラッグしても、途中の値の計算が溜まらない）
    conds: BTreeSet<u64>,
    /// 最後に、値・位置を変えて系を作り直した時刻
    moved_at: Option<Instant>,
}

impl DocCore {
    /// how のとき、カード k を計算し直すか
    pub fn reruns(&self, how: Rerun, k: Card) -> bool {
        let r = self.results.get(&k.id);
        let Some(r) = r.filter(|r| r.has(k.cmd)) else {
            // 誤りで返った・まだ計算していない解析は、自動で更新しないなら「更新」まで回さない
            let failed = r.is_some_and(|r| r.held || r.error.is_some() && r.asked == k.cmd);
            return k.auto_update || how != Rerun::System || !failed;
        };
        match how {
            Rerun::System => k.live && k.auto_update,
            // 粗い格子の下書きのままなら、本来の格子でも回す
            Rerun::Update => {
                k.live && (r.sys_gen != self.sys_gen || r.coarse.shown.is_some() || r.waits())
            }
            Rerun::All => true,
        }
    }

    /// 結果が今の系の物でなく、「更新」か「計算」まで計算し直さない（カードに古い印を付ける）
    pub fn outdated(&self, k: Card) -> bool {
        let old = |r: &CardRes| {
            let gen = match &r.error {
                Some(_) => Some(r.failed_gen),
                None => r.value.as_ref().map(|_| r.sys_gen),
            };
            !r.waits() && (r.held || gen.is_some_and(|g| g != self.sys_gen))
        };
        self.results.get(&k.id).is_some_and(old)
            && !self.reruns(Rerun::System, k)
            && !(self.waiting.rerun).is_some_and(|how| self.reruns(how, k))
            && !self.runs_when_built(k.id)
    }

    /// 結果が値を変える前の物で、時間のかかる計算を待っている（カードの結果を薄くする）。すぐ返る解析と粗い格子の下書きを
    /// 先に出す解析は、値を引くたびに薄くなるだけなので除く。waiting は書き終えていない値か返事を待っているか、args は
    /// 本来の格子の引数。
    ///
    /// スライダーを動かしている間（sliding）は位置ごとに計算し直すので、しばらく前の位置のままのカードだけを薄くする
    pub fn awaits(
        &self,
        k: Card,
        sliding: bool,
        waiting: bool,
        args: impl FnOnce() -> Option<Map<String, Value>>,
    ) -> bool {
        let r = self.results.get(&k.id);
        let behind = r.is_some_and(|r| r.sys_gen != self.sys_gen);
        if sliding {
            let old = |r: &CardRes| r.came.is_none_or(|t| t.elapsed() > STALE);
            return self.reruns(Rerun::System, k) && r.is_some_and(old) && behind;
        }
        self.last_ms(k).is_some_and(|ms| ms > LIGHT_MS)
            && self.reruns(Rerun::System, k)
            && (waiting || !self.is_built() || behind)
            && !self.coarsens(k, args)
    }

    /// 周波数の既定に使う F 値の返事を待っているか（待たずに回すと、遮断周波数によらない既定で計算する）。返事が誤り
    /// だったときは待たない
    pub fn awaits_cutoff(&self, cmd: &str, busy: bool) -> bool {
        takes_cutoff(cmd) && self.sys.summary.is_some() && self.sys.info.is_none() && busy
    }

    /// 前回の本来の格子の結果にある、自動の点数（[`auto_points`]）
    pub fn points(&self, id: u64, cmd: &str) -> Option<u64> {
        auto_points(cmd, self.results.get(&id)?.full()?)
    }

    /// 同じ解析の前回の結果の計算時間 [ms]（結果が無ければ None）
    fn last_ms(&self, k: Card) -> Option<f64> {
        let r = self.results.get(&k.id)?;
        r.has(k.cmd).then_some(r.ms)
    }

    /// 粗い格子の下書きを作れるか。利用者の格子（args）がもう粗ければ作らない（普通の重い解析として止まってから回す）
    fn coarsens(&self, k: Card, args: impl FnOnce() -> Option<Map<String, Value>>) -> bool {
        has_coarse(k.cmd)
            && args().is_some_and(|a| coarse_args(k.cmd, &a, || self.points(k.id, k.cmd)).is_some())
    }

    /// 操作中は粗い格子の下書きを先に出すカードか
    pub fn drafts(&self, k: Card, args: impl FnOnce() -> Option<Map<String, Value>>) -> bool {
        self.last_ms(k).is_some_and(|ms| ms > LIGHT_MS) && self.coarsens(k, args)
    }

    /// 開いている解析を計算し直す（前に頼んだ分より狭くはしない）
    pub fn ask_rerun(&mut self, how: Rerun) {
        self.waiting.rerun = self.waiting.rerun.max(Some(how));
    }

    /// 開いている解析を計算し直すのを待っている
    pub fn rerun_waits(&self) -> bool {
        self.waiting.rerun.is_some()
    }

    /// 「更新」を押した: 次に読んだ系で計算し直す
    pub fn ask_renew(&mut self) {
        self.waiting.renew = true;
    }

    /// 系を組み終えた: カードを計算し直す。「更新」の後の変更も読み終えるまでは、押したことを残す。「更新」で読んだ系か
    pub fn rerun_built(&mut self) -> bool {
        let renew = self.waiting.renew;
        self.waiting.renew &= self.load_stale();
        self.ask_rerun(match renew {
            true => Rerun::Update,
            false => Rerun::System,
        });
        renew
    }

    /// カード id の計算を頼まれたが、変えた値をまだ組み終えていない: 組んだ後にも計算する
    pub fn run_when_built(&mut self, id: u64) {
        self.waiting.built.insert(id);
    }

    /// カード id は、組んだ後にも計算する
    pub fn runs_when_built(&self, id: u64) -> bool {
        self.waiting.built.contains(&id)
    }

    /// 組み終えるのを待っている頼まれた計算があるか（まとめて計算し直すなら、その後で見る）
    pub fn waits_for_build(&self) -> bool {
        !self.waiting.built.is_empty() && self.waiting.rerun.is_none()
    }

    /// 組み終えた: 待っていた頼まれた計算のうち、結果が前の系の物。組めなかったときは回さない（カードは「今は組めない」と
    /// 断る）
    pub fn take_built(&mut self) -> BTreeSet<u64> {
        let mut asked = std::mem::take(&mut self.waiting.built);
        if self.behind() {
            return BTreeSet::new();
        }
        let new = |r: &CardRes| r.sys_gen == self.sys_gen || r.waits();
        asked.retain(|id| !self.results.get(id).is_some_and(new));
        asked
    }

    /// カード id が受ける条件を変えた
    pub fn conds_changed(&mut self, id: u64) {
        self.waiting.conds.insert(id);
    }

    /// 条件を変えて計算し直すカードがあるか
    pub fn conds_wait(&self) -> bool {
        !self.waiting.conds.is_empty()
    }

    /// 条件を変えて計算し直すカード（開いている open のうち）の、前の計算の返事が来ているもの（今の条件で計算する）
    pub fn take_conds(&mut self, open: impl IntoIterator<Item = u64>) -> BTreeSet<u64> {
        let asked = std::mem::take(&mut self.waiting.conds);
        let waits = |id: &u64| self.results.get(id).is_some_and(CardRes::waits);
        let open = open.into_iter().filter(|id| asked.contains(id));
        let (wait, go) = open.partition(waits);
        self.waiting.conds = wait;
        go
    }

    /// 値・位置を変えて系を作り直す（時刻 now。止まったと見るまで重い解析を待たせる）
    pub fn moved(&mut self, now: Instant) {
        self.waiting.moved_at = Some(now);
    }

    /// 今回回す解析（計算し直しを待っていなければ None）。計算に [`SETTLE`] より長くかかる系では、返事が届いたときに次の値・
    /// 位置が待っている（next は位置の側）ので、それも動かしている途中と見る
    ///
    /// 要素を足した続きに像面を合わせる間は待つ（途中の像面の結果は要らず、重い解析の後ろで像面合わせが待たされる）
    pub fn take_round(&mut self, next: bool, now: Instant) -> Option<Round> {
        let how = self.waiting.rerun?;
        if self.focusing_image() {
            return None;
        }
        let just = |t: Instant| now.duration_since(t) < SETTLE;
        let moving = self.load_stale() || next || self.waiting.moved_at.is_some_and(just);
        if self.loc.file.is_some() && moving {
            return Some(Round::Light(how));
        }
        self.waiting.rerun = None;
        Some(Round::Rest(how))
    }

    /// 組んだ系で像面を合わせる位置を求める途中か、これから求める
    fn focusing_image(&self) -> bool {
        self.doc.focusing.is_some() || self.doc.refocus.is_some() && self.is_built()
    }

    /// 値を動かしている間（時刻 now）: 開いているカード（how の物だけ）のうち軽いものを、系の世代ごとに 1 回回す。重い FFT 系の
    /// 解析は粗い格子で回す（[`coarse_args`]）。sliding はスライダーを動かしているか、busy は返事待ちか。cards は、カードと、
    /// 本来の格子の引数を作る口
    pub fn light_round<F: Fn() -> Option<Map<String, Value>>>(
        &mut self,
        how: Rerun,
        mut cards: Vec<(Card, F)>,
        (sliding, busy): (bool, bool),
        now: Instant,
    ) -> Vec<(u64, Grid)> {
        if sliding {
            // 1 つの位置で回しきれないときは、結果の古いカードから
            cards.sort_by_key(|(k, _)| self.results.get(&k.id).and_then(|r| r.came));
        }
        let gen = self.sys_gen;
        let mut tm = std::mem::take(&mut self.tm);
        let mut go = Vec::new();
        for (k, args) in &cards {
            if !self.reruns(how, *k)
                || self.awaits_cutoff(k.cmd, busy)
                || self.results.get(&k.id).is_some_and(CardRes::waits)
            {
                continue;
            }
            let ms = self.last_ms(*k);
            let coarsens = || self.coarsens(*k, args);
            let grid = match sliding {
                true => tm.while_sliding(gen, k.id, ms, coarsens, now),
                false => tm.while_moving(gen, k.id, ms, coarsens),
            };
            go.extend(grid.map(|g| (k.id, g)));
        }
        self.tm = tm;
        go
    }

    /// 止まってから: 開いているカード（how の物だけ）のうち、この系でまだ本来の格子で回していないもの
    pub fn rest_round<'a>(
        &mut self,
        how: Rerun,
        cards: impl IntoIterator<Item = Card<'a>>,
    ) -> Vec<u64> {
        let gen = self.sys_gen;
        let mut go = Vec::new();
        for k in cards {
            if self.reruns(how, k) && !self.tm.ran(gen, k.id) {
                go.push(k.id);
            }
        }
        self.tm.rested(gen);
        go
    }

    /// スライダーの次の位置を当てるのを、今の位置で頼んだカードの解析が終わるまで待つか
    pub fn cards_hold(&mut self, now: Instant) -> Hold {
        let results = &self.results;
        let waits = |id: u64| results.get(&id).is_some_and(CardRes::waits);
        self.tm.holds(self.sys_gen, waits, now)
    }

    /// 系を変える要求を時刻 now に出した（変えてから結果までの時間の起点）
    pub fn system_changes(&mut self, now: Instant) {
        self.tm.edited_at = Some(now);
    }

    /// カード id の解析を頼んだ（返事が来るまで「計算中」）
    pub fn card_sent(&mut self, id: u64, coarse: bool, now: Instant) {
        let edited = self.tm.edited_at;
        let r = self.results.entry(id).or_default();
        r.sent(coarse, edited, now);
    }

    /// カード id を、頼まれるまで計算しない（「自動で更新」が切のまま、まだ計算していないカードのある場へ移った）
    pub fn hold_card(&mut self, id: u64) {
        self.results.entry(id).or_default().held = true;
    }

    /// カード id の解析の返事が来た（捨てられた分も）
    pub fn card_back(&mut self, id: u64) {
        if let Some(r) = self.results.get_mut(&id) {
            r.back();
        }
    }

    /// カード id の結果 a を置く。gen は結果の世代
    pub fn put_card(&mut self, id: u64, a: Answer, gen: u64, now: Instant) {
        let ms = a.ms;
        let r = self.results.entry(id).or_default();
        r.seen_in(self.doc.view().state.as_deref());
        let coarse = r.put(a, gen, self.sys_gen, now);
        self.tm.finished(id, ms, coarse);
    }

    /// カード id の計算を頼めなかった・誤りで返った
    pub fn card_failed(&mut self, id: u64, why: String) {
        let gen = self.sys_gen;
        let r = self.results.entry(id).or_default();
        (r.error, r.failed_gen) = (Some(why), gen);
    }
}
