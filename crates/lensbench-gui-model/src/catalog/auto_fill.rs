//! 未完の品の行を選んだときの、裏の読み取り: その品のページだけを見えない窓で開いて仕様表を読み、値が一通りに決まれば
//! そのまま保存する。開く窓（アプリ内のブラウザ）は [`Page`] で受け取る。時刻は画面の時計の秒

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use lensbench_gui_base::i18n::tr;

use super::fill::{Timings, Values};
use super::LensRow;

/// アプリ内のブラウザの窓から届いたもの
#[derive(Debug, Clone, PartialEq)]
pub enum PageMsg {
    /// ページの文字（読み込み・変化のたび）
    Text { url: String, text: String },
    /// 落としたファイル（落とせなければ None）
    Download(Option<PathBuf>),
    /// 窓が閉じた
    Closed,
}

/// 開いている品ページの窓。落とすと窓も閉じる
pub trait Page {
    /// 見せずに開いた窓を見せる
    fn show(&mut self);
    /// 届いたものを全部
    fn poll(&mut self) -> Vec<PageMsg>;
}

/// 補う窓の、品ページの案内。`in_app` はアプリ内のブラウザがあるか、`open` はその窓が開いているか
pub fn page_hint(in_app: bool, open: bool) -> &'static str {
    match (in_app, open) {
        (true, true) => tr("Reading the spec table of the product page. Download a STEP file from the CAD section to measure it. If a bot check or captcha appears, follow the page."),
        (true, false) => tr("The in-app browser is closed. Copy the page text and paste it below, or choose a STEP file."),
        _ => tr("Opened the product page in the default browser. Select and copy all the page text and paste it below, or choose the STEP file downloaded from the CAD section."),
    }
}

/// 補う窓へ引き継ぐもの: 品・見せていない窓・最後に届いたページ（URL と文字）
pub struct Handover {
    pub row: LensRow,
    pub page: Box<dyn Page>,
    pub text: Option<(String, String)>,
}

/// 裏の読み取りの結果
pub enum AutoOut {
    /// 値が決まったので保存する
    Save(Box<(LensRow, Values)>),
    /// 決まらないので補う窓に出す
    Show(Box<Handover>),
}

struct Job {
    row: LensRow,
    page: Box<dyn Page>,
    started: f64,
    wait: f64,
    text: Option<(String, String)>,
}

/// 窓を見ている間隔 [s]
const POLL: f64 = 0.3;

/// 矢印キーで流したときに続けて開かないよう、行に dwell 止まってから開き、同じサイトでは次を開くまで gap 空ける
/// （サイトごとの [`Timings`]）。1 度に 1 件、同じ品はこの起動の間は 1 度だけ。決まらない（欄が無い・食い違う・ボットの判定や
/// captcha）ときは wait の後に窓を見せて補う窓へ
#[derive(Default)]
pub struct AutoFill {
    pub timings: Timings,
    /// 選んでいる未完の品（メーカー・型番）と選んだ時刻
    sel: Option<(String, f64)>,
    /// 開いた品
    tried: HashSet<String>,
    /// サイトごとの最後に開いた時刻
    last_open: HashMap<String, f64>,
    job: Option<Job>,
}

/// 裏で読める行か（未完で、ページと元のカタログが分かる）
fn readable(r: &LensRow) -> bool {
    r.is_incomplete() && !r.url().is_empty() && r.source.is_some()
}

impl AutoFill {
    /// 時刻 `now` に選んでいる行を見て、開く・読む。返すのは、出た結果と、次に見る時刻（None は選びが変わるまで見なくてよい）。
    /// `open` は品のページを見せずに開く（開けなければ、その品は読まない）
    pub fn tick(
        &mut self,
        now: f64,
        sel: Option<&LensRow>,
        open: impl FnOnce(&LensRow) -> Option<Box<dyn Page>>,
    ) -> (Option<AutoOut>, Option<f64>) {
        let row = sel.filter(|r| readable(r));
        let key = row.map(|r| format!("{}\t{}", r.vendor, r.part));
        if key.as_deref() != self.sel.as_ref().map(|(k, _)| k.as_str()) {
            self.sel = key.map(|k| (k, now));
        }
        if let Some(out) = self.poll(now) {
            return (Some(out), Some(now));
        }
        if self.job.is_some() {
            return (None, Some(now + POLL));
        }
        let (Some(r), Some((k, t0))) = (row, self.sel.clone()) else {
            return (None, None);
        };
        if self.tried.contains(&k) {
            return (None, None);
        }
        let (site, tm) = self.timings.for_url(r.url());
        let free = self.last_open.get(&site).map_or(now, |t| t + tm.gap_s);
        let ready = (t0 + tm.dwell_s).max(free);
        if now < ready {
            return (None, Some(ready));
        }
        self.tried.insert(k);
        self.last_open.insert(site, now);
        let Some(page) = open(r) else {
            return (None, None);
        };
        self.job = Some(Job {
            row: r.clone(),
            page,
            started: now,
            wait: tm.wait_s,
            text: None,
        });
        (None, Some(now + POLL))
    }

    /// 補う窓を開いた品は裏で読まない（読んでいれば止める）
    pub fn forget(&mut self, r: &LensRow) {
        self.tried.insert(format!("{}\t{}", r.vendor, r.part));
        if self
            .job
            .as_ref()
            .is_some_and(|j| j.row.vendor == r.vendor && j.row.part == r.part)
        {
            self.job = None;
        }
    }

    fn poll(&mut self, now: f64) -> Option<AutoOut> {
        let mut job = self.job.take()?;
        for m in job.page.poll() {
            match m {
                PageMsg::Text { url, text } => {
                    if let Some(v) = Values::of_page(&job.row.missing(), &text) {
                        return Some(AutoOut::Save(Box::new((job.row, v))));
                    }
                    job.text = Some((url, text));
                }
                PageMsg::Closed => return None,
                PageMsg::Download(_) => {}
            }
        }
        if now - job.started >= job.wait {
            return Some(AutoOut::Show(Box::new(Handover {
                row: job.row,
                page: job.page,
                text: job.text,
            })));
        }
        self.job = Some(job);
        None
    }
}
