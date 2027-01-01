//! 文書の中の段を元に戻す・やり直す。段は 3 つの層に分かれる: まだ serve に積んでいない段（手元）・serve の段・serve の段より
//! 前の段。1 回に動かすのは 1 つの層の中だけで、どの層になるかがまだ決まらなければ（読み込み・送った元に戻すの返事待ち）待たせる。
//!
//! serve に頼む所と、文書を替えた段（新規・開く）は画面が持つ。芯は、次に画面がすること（[`Next`]）と下の行に出す文（[`Say`]）を返す

use std::path::Path;

use lensbench_docedit::doc::Doc;
use lensbench_docedit::steps::Step;
use lensbench_gui_base::i18n::{tr, trf};
use serde_json::Value;

use super::{DocCore, DocKey};
use crate::undo::{Field, Later};

/// 下の行に出す文（出す順。後の文が残る）
#[derive(Debug, Clone, PartialEq)]
pub enum Say {
    Info(String),
    Fail(String),
}

fn info(text: &str) -> Say {
    Say::Info(text.into())
}

/// 元に戻した（back）・やり直した文
pub fn undone_text(back: bool) -> &'static str {
    tr(if back { "Undone" } else { "Redone" })
}

/// 動かす段が無い文
pub fn nothing_text(back: bool) -> &'static str {
    tr(if back {
        "Nothing to undo"
    } else {
        "Nothing to redo"
    })
}

/// 段を動かした後に画面がすること
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Next {
    /// 文書の中の段は無い: 文書を替えた段を 1 段動かす。動いたら、続けて押した残り rest を [`DocCore::send_undo`] で
    Doc { back: bool, rest: usize },
    /// serve の undo・redo を頼む
    Serve { back: bool, steps: usize },
    /// 待っている元に戻す・やり直すを続ける（[`DocCore::send_undo`]）
    Resume,
    /// 今の文書を組み直す
    Build,
}

/// 段を動かした結果
#[derive(Debug, Default, PartialEq)]
pub struct Moved {
    pub said: Vec<Say>,
    pub next: Option<Next>,
    /// 頼まれた段を動かせなかった（一緒に戻した実行の設定の段も返す）
    pub stayed: bool,
}

/// 文書を替えるときに移す芯（元に戻すと [`DocCore::rejoin`] で戻す）
pub struct Left {
    doc: Doc,
    hist: crate::undo::ComboHist,
    loc: super::DocLoc,
}

impl Left {
    /// 組合せの文書を開いていた（読み込んだ系が組合せのファイル）
    pub fn is_combo(&self) -> bool {
        self.loc.combo_path.is_some() && self.loc.combo_path == self.loc.file
    }
}

/// 動いた層
enum Layer {
    /// その場で動かした段の数
    Moved(usize),
    /// 待たせた
    Waits,
    /// 文書の中の段は無い
    Empty,
}

impl DocCore {
    /// 今までの変更を段に積む（操作の区切り）
    pub fn commit(&mut self) {
        self.combo_hist.commit(&mut self.doc);
    }

    /// 画面ごと: 変更が落ち着いていれば段に積む（[`crate::undo::ComboHist::track`]）
    pub fn track(&mut self, busy: bool, wait: bool, focus: Option<Field>) {
        self.combo_hist.track(&mut self.doc, (busy, wait, focus));
    }

    /// 画面ごと: 続く変更を待っているか（wait）。待ち終わったら、欄を離れていなくてもここで区切る
    pub fn track_wait(&mut self, wait: bool) {
        if std::mem::replace(&mut self.combo_hist.waited, wait) && !wait {
            self.commit();
        }
    }

    /// serve の返事 v に段の一覧があれば写す。moved は元に戻す・やり直すの返事か（[`crate::undo::ServeHist::absorb`]）
    pub fn took_serve_steps(&mut self, v: &Value, moved: bool) {
        self.serve_hist.absorb(v, &self.combo_hist.sent, moved);
    }

    /// 文書の中の元に戻せる段の数（まだ serve に積んでいない段・serve の段・serve の段より前の段）
    pub fn depth(&self) -> usize {
        self.combo_hist.list(true).len()
            + self.serve_list(true).len()
            + self.combo_hist.base_list(true).len()
    }

    /// 今の文書の組み直しを待たなくてよい（組んだ文書のまま。要素の無い文書は組まない）
    fn build_done(&self) -> bool {
        self.is_built() || self.lost_all()
    }

    /// 今使える serve の段（serve の場の組合せのとき。やり直すは、まだ serve に積んでいない変更が無いときだけ）
    fn serve_list(&self, back: bool) -> &[Step] {
        let ok =
            self.serve_doc() && (back || !self.combo_hist.unsent(&self.doc) && self.build_done());
        if ok {
            self.serve_hist.list(back)
        } else {
            &[]
        }
    }

    /// 文書の中の段の名前（元に戻す段は新しい順、やり直す段は次の順）。元に戻す順に、まだ serve に積んでいない段・
    /// serve の段・serve の段より前の段
    pub fn steps(&self, back: bool) -> Vec<Step> {
        let serve = self.serve_list(back).to_vec();
        let (local, base) = (self.combo_hist.list(back), self.combo_hist.base_list(back));
        if back {
            [local, serve, base].concat()
        } else {
            [base, serve, local].concat()
        }
    }

    /// serve に送って返事を待っている元に戻す（true）・やり直すと、その段の数。busy は系の読み込みなどの返事待ちか
    pub fn undo_sent(&self, busy: bool) -> Option<(bool, usize)> {
        self.sent_undo.filter(|_| busy)
    }

    /// 返事を待っている要求が無い: 送った元に戻すも済んだ
    pub fn undo_landed(&mut self) {
        self.sent_undo = None;
    }

    /// 頼んで返事を待っている分（頼んだ順）と、頼んだ後に積んだ編集の数（いちばん新しい段。待っている分に入らない）
    pub fn waiting_steps(&self, busy: bool) -> (Vec<(bool, usize)>, usize) {
        let sent = self.undo_sent(busy);
        let later = match (sent, self.pending_undo) {
            (Some(_), _) => self.combo_hist.local_len(true),
            (None, Some(_)) => self.combo_hist.later,
            (None, None) => 0,
        };
        (sent.into_iter().chain(self.pending_undo).collect(), later)
    }

    /// どの層を動かすかは、返事が来るまで決まらない: 一番上の段が読み込みか、送った元に戻す・やり直すの返事待ち。やり直すは、
    /// 待っている読み込み・元に戻すで次の段が変わるので、済んでから
    fn undecided(&self, back: bool, busy: bool) -> bool {
        if back {
            self.combo_hist.local_len(true) == 0
                && (self.combo_hist.flying() || self.undo_sent(busy).is_some())
        } else {
            busy
        }
    }

    /// 今 1 回で動かせる文書の段の数（待たせるなら、続きは [`DocCore::send_undo`] が動かすので上限なし）
    pub fn reach(&self, back: bool, busy: bool) -> usize {
        if self.pending_undo.is_some() || self.undecided(back, busy) {
            return usize::MAX;
        }
        let h = &self.combo_hist;
        let (local, serve, base) = (
            h.local_len(back),
            self.serve_list(back).len(),
            h.base_list(back).len(),
        );
        let order = if back {
            [local, serve, base]
        } else {
            [base, serve, local]
        };
        order.into_iter().find(|n| *n > 0).unwrap_or(1)
    }

    /// 文書の段を n 段元に戻す（back）・やり直す。1 回で動かすのは 1 つの層の中だけ（層を越える分はもう一度選ぶ）。まだ
    /// 積んでいない段と serve より前の段はその場で戻し、serve の段は待たせて [`DocCore::send_undo`] が頼む
    pub fn undo_steps(&mut self, back: bool, n: usize, busy: bool) -> Moved {
        let mut out = Moved::default();
        let n = n.max(1);
        if let Some((b, m)) = self.pending_undo {
            self.commit();
            let later = self.combo_hist.later;
            if later > 0 {
                // 待たせた後に編集した: 戻すのはその編集から。変えた後なので、やり直す段は無い（serve に送った後の編集は
                // ここを通らず、送ったやり直しの返事に当て直す: 送ったものは取り消せない）
                if back {
                    self.name_undone = true;
                    self.step_local(true, n.min(later), &mut out);
                    self.combo_hist.later = later.saturating_sub(n);
                } else {
                    out.said.push(info(nothing_text(false)));
                }
                return out;
            }
            // 前に押した分がまだ当たっていない: 同じ向きなら足し、逆向きなら差し引く
            self.pending_undo = match (b == back, m.cmp(&n)) {
                (true, _) => Some((back, m + n)),
                (false, std::cmp::Ordering::Greater) => Some((b, m - n)),
                (false, std::cmp::Ordering::Equal) => None,
                (false, std::cmp::Ordering::Less) => Some((back, n - m)),
            };
            return out;
        }
        self.name_undone = true;
        if let Layer::Empty = self.step_layer(back, n, busy, &mut out) {
            out.next = Some(Next::Doc { back, rest: 0 });
        }
        out
    }

    /// [`DocCore::undo_steps`] の 1 つの層の分
    fn step_layer(&mut self, back: bool, n: usize, busy: bool, out: &mut Moved) -> Layer {
        // 戻して要素が減っても「外しました」は出さない
        self.census = None;
        self.commit();
        if self.undecided(back, busy) {
            return self.wait_undo(back, n);
        }
        let local = self.combo_hist.local_len(back);
        let serve = self.serve_list(back).len();
        let base = self.combo_hist.base_list(back).len();
        // 元に戻すは まだ積んでいない段 → serve → それより前、やり直すはその逆
        let (first, last) = if back { (local, base) } else { (base, local) };
        let (is_local, k) = if first > 0 {
            (back, first)
        } else if serve > 0 {
            // 組み直しを読み終えてから送る（[`DocCore::send_undo`]）
            return self.wait_undo(back, n.min(serve));
        } else if last > 0 {
            (!back, last)
        } else {
            return Layer::Empty;
        };
        if is_local {
            return Layer::Moved(self.step_local(back, n.min(k), out));
        }
        if back && !self.serve_hist.list(false).is_empty() {
            // serve のやり直す段はここで無くなるので、その先の段もやり直せない
            self.combo_hist.clear_local_redo();
        }
        self.serve_hist.clear();
        let r = self.combo_hist.step_base(&mut self.doc, back, n.min(k));
        Layer::Moved(stepped(back, r, out))
    }

    fn wait_undo(&mut self, back: bool, n: usize) -> Layer {
        self.combo_hist.later = 0;
        self.pending_undo = Some((back, n));
        Layer::Waits
    }

    /// まだ serve に積んでいない段を n 段戻す（back）・やり直す
    fn step_local(&mut self, back: bool, n: usize, out: &mut Moved) -> usize {
        if back {
            self.serve_hist.cut_redo();
        }
        let r = self.combo_hist.step(&mut self.doc, back, n);
        stepped(back, r, out)
    }

    /// 待たせた元に戻す・やり直すを、前の組み直しを読み終えてから当てる（画面ごと。serve の段なら serve に頼む）。busy は系の
    /// 読み込みなどの返事待ちか
    pub fn send_undo(&mut self, busy: bool) -> Moved {
        let mut out = Moved::default();
        while let Some((back, n)) = self.pending_undo.filter(|_| !busy) {
            self.commit();
            // 待たせた後の編集は残し、その前の段を動かす
            let later = self.combo_hist.later;
            debug_assert!(later <= self.combo_hist.local_len(true));
            let local = back && self.combo_hist.local_len(true) > later;
            if !local && !self.serve_list(back).is_empty() {
                // 待たせた後の編集があれば、serve の場はその前の文書のまま: 組み直す前に送り、編集は返事の後に当て直す
                if later == 0 && (self.load_stale || !self.build_done()) {
                    return out;
                }
                let steps = n.min(self.serve_list(back).len());
                self.pending_undo = (n > steps).then_some((back, n - steps));
                self.sent_undo = Some((back, steps));
                let last = &self.serve_list(back)[steps - 1];
                self.undo_end = self.combo_hist.end_of(last, back).cloned();
                out.next = Some(Next::Serve { back, steps });
                return out;
            }
            // 読み込みが誤りになって手元に戻った段・serve の段より前になった段・手元のやり直す段
            self.pending_undo = None;
            if later > 0 && !back {
                // 変えた後なので、やり直す段は無い
                out.said.push(info(nothing_text(false)));
                return out;
            }
            let edits = self.combo_hist.peel(&mut self.doc, later);
            let h = &self.combo_hist;
            let moved =
                if edits.is_empty() || h.local_len(true) > 0 || !h.base_list(true).is_empty() {
                    match self.step_layer(back, n, busy, &mut out) {
                        Layer::Moved(k) => k,
                        Layer::Waits => 0,
                        Layer::Empty => {
                            out.next = Some(Next::Doc { back, rest: n - 1 });
                            0
                        }
                    }
                } else {
                    // 残りは文書を替えた段だけ: 編集した文書のまま
                    0
                };
            if !edits.is_empty() {
                self.replay_later(edits, &mut out.said);
            }
            // 続けて押した分が層を越えるなら、残りも（動かせなければやめる）。組む前に続ける: 組むと、当て直した編集が
            // serve の段になり、残りがそれを戻す
            if moved == 0 || moved >= n || out.stayed {
                return out;
            }
            self.pending_undo = Some((back, n - moved));
        }
        out
    }

    /// serve の undo・redo の返事の文書 p: 戻した文書を今の文書にする（段にしない。serve の段はそのまま）。返事を待つ間の
    /// 編集は、戻した文書に当て直す。work は相対パスの元
    pub fn undone(&mut self, p: &Value, work: &Path, back: bool) -> Moved {
        let mut out = Moved::default();
        // 頼んだ後に文書を替えた: 前の文書への返事なので、今の文書には入れない
        if self.sent_undo.take().is_none() {
            return out;
        }
        // 頼んだときは、手元の段は待たせた後の編集だけ
        self.commit();
        let n = self.combo_hist.local_len(true);
        let edits = self.combo_hist.peel(&mut self.doc, n);
        let moved = match self.adopt_undone(p, work) {
            Ok(()) => true,
            Err(why) => {
                out.said.push(why);
                false
            }
        };
        out.stayed = !moved;
        if !moved && edits.is_empty() {
            self.pending_undo = None;
            return out;
        }
        // 続けて押したやり直しが serve の段なら、戻した文書を組み終えてから（組む前は serve のやり直す段を数えず、その先の
        // 手元の段を先に当ててしまう）
        let redo = matches!(self.pending_undo, Some((false, _)));
        let build_first = redo && edits.is_empty() && !self.serve_hist.list(false).is_empty();
        let fits = edits.is_empty() || self.replay_later(edits, &mut out.said);
        out.stayed |= !fits;
        if out.stayed {
            // 続けて押した残りは、動かなかった段の先なのでやめる
            self.pending_undo = None;
        }
        if fits && moved {
            out.said.push(info(undone_text(back)));
        }
        // 続けて押した残りを先に（組むと、当て直した編集が serve の段になり、残りがそれを戻す）
        out.next = Some(match self.pending_undo.is_some() && !build_first {
            true => Next::Resume,
            false => Next::Build,
        });
        out
    }

    /// 外した編集を当て直す（当たらず、元に戻すをやめたら知らせて false）
    fn replay_later(&mut self, edits: Vec<Later>, said: &mut Vec<Say>) -> bool {
        let fits = self.combo_hist.replay(&mut self.doc, edits);
        if !fits {
            said.push(info(tr(
                "The edits made while waiting don't fit the undone system, so they were kept as they are",
            )));
        }
        fits
    }

    /// serve の undo・redo の返事の文書を今の文書にする（段にしない）。追えない文書なら変えずに理由を返す
    fn adopt_undone(&mut self, p: &Value, work: &Path) -> Result<(), Say> {
        // 組合せでない段（serve の外から開いたシステムなど）まで戻した: 窓の組合せは追えない
        let end = self.undo_end.take();
        let mut m = self.mark_of(p, work, false).ok_or_else(|| {
            info(tr(
                "Undone through serve to a system that is not built from these elements; the window keeps the system built from elements",
            ))
        })?;
        // 見え方だけの段（状態の表の行の並び・コメント行）は文書が同じなので、段を積んだときの見え方にする
        if let Some(end) = end.filter(|e| e.project == m.project) {
            (m.view, m.trail) = (end.view, end.trail);
        }
        // 戻した段の文書をそのまま正と組合せにする（段は文書の写しなので、差の操作にしない。組合せは前に作った
        // ものなので、作り直すと文書に出ない値（空気の id の残りなど）が変わる）
        self.doc.put_mark(m).map_err(Say::Fail)?;
        self.combo_hist.adopt(&mut self.doc);
        self.name_undone = true;
        Ok(())
    }

    /// 場の文書（`doc_get` の返事 v）が、最後に組んだ文書と違えば（serve の外で変えた）、それを今の文書にして段に積む。
    /// 頼んだ後（そのとき組んでいた文書 asked）に別の文書を組んだ・組んだ後に変えたなら、画面の方を残す
    pub fn follow(&mut self, v: &Value, work: &Path, asked: Option<&DocKey>) -> Vec<Say> {
        if !self.is_built() || asked != self.loc.built_key.as_ref() {
            return Vec::new();
        }
        // 組合せに書き戻せない変更（ブロックに当たらない面の値など）は追わない（窓は組合せのまま、図・表は場の系）
        if v["notes"].as_array().is_some_and(|n| !n.is_empty()) {
            return vec![info(tr(
                "Changed through serve in a way the elements can't hold; the window keeps the system built from elements",
            ))];
        }
        let Some(m) = self.mark_of(&v["project"], work, true) else {
            return Vec::new();
        };
        self.commit();
        self.combo_hist.kind = Some(tr("From serve"));
        let mut said: Vec<Say> = self.adopt(m).err().map(Say::Fail).into_iter().collect();
        // 場はもうこの組合せ（画面の段には「serve から」で積み、serve の段には積まない）
        self.combo_hist.from_serve = true;
        self.commit();
        self.combo_hist.from_serve = false;
        self.combo_hist.serve_step = None;
        said.push(info(tr("The system was changed through serve")));
        said
    }

    /// 消す操作（要素・状態・面の上書き）の後に、戻し方を知らせる文（画面ごとに呼ぶ。前の画面より減っていれば）
    pub fn lost_text(&mut self) -> Option<String> {
        let now = self.doc.census();
        let prev = self.census.replace(now)?;
        let names = [
            tr("{} elements"),
            tr("{} states"),
            tr("{} surface overrides"),
        ];
        let lost: Vec<String> = (prev.iter().zip(now).zip(names))
            .filter(|((p, n), _)| *p > n)
            .map(|((p, n), f)| f.replace("{}", &(p - n).to_string()))
            .collect();
        // 新規・開くで組合せごと入れ替えたときは出さない
        (!lost.is_empty() && (now[0] > 0 || self.lost_all()))
            .then(|| trf("Removed {} (Ctrl+Z to undo)", &[&lost.join(tr(", "))]))
    }

    /// 要素の数が次に変わっても、消したと知らせない（文書を替えた・戻した）
    pub fn forget_census(&mut self) {
        self.census = None;
    }

    /// 文書を替える前に、返事を待っている段を手元に戻し、待たせた・送った元に戻すをやめる（どれもこの文書のもの）。続けて
    /// [`DocCore::leave`]
    pub fn settle_steps(&mut self) {
        self.sys.held_rows.clear();
        self.combo_hist.land(false);
        (self.pending_undo, self.sent_undo) = (None, None);
    }

    /// 今の文書・段・所在を移す（文書は空になる）
    pub fn leave(&mut self) -> Left {
        // 待っている読み込みはこの文書のもの
        self.sys.loading = Default::default();
        self.sys.loaded = Default::default();
        self.sys.emptied = false;
        let doc = self.doc.mark();
        self.doc.clear();
        Left {
            doc,
            hist: std::mem::take(&mut self.combo_hist),
            loc: self.loc.leave(),
        }
    }

    /// 移した文書を戻す。前に開いていた系のファイルと、戻せなければ理由を返す
    pub fn rejoin(&mut self, was: Left) -> (Option<std::path::PathBuf>, Result<(), String>) {
        let done = self.doc.put_mark(was.doc);
        self.sys.emptied = self.doc.view().is_empty();
        self.combo_hist = was.hist;
        // serve の段は今の文書のもの: 戻した文書は serve の段を空から
        self.combo_hist.serve_keep = false;
        self.serve_hist.clear();
        (self.loc.rejoin(was.loc), done)
    }

    /// 段を全部忘れる（別の文書を開いた）
    pub fn forget_steps(&mut self) {
        self.combo_hist = Default::default();
        (self.pending_undo, self.sent_undo) = (None, None);
    }
}

/// その場で動かした後の文。動かした段の数を返す
fn stepped(back: bool, (moved, err): (usize, Option<String>), out: &mut Moved) -> usize {
    if let Some(e) = err {
        out.stayed = true;
        out.said
            .push(info(&trf("Can't undo or redo this step: {}", &[&e])));
    }
    if moved > 0 {
        out.said.push(info(undone_text(back)));
    }
    moved
}
