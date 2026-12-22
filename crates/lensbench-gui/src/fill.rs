//! 未完のカタログ品（厚さ・径の足りない品）を補う窓。
//!
//! 未完の品を足そうとすると開き、品ページを 1 件だけ開く（Windows はアプリ内のブラウザ [`crate::webview`]、
//! ほかは既定のブラウザ）。アプリ内のブラウザはページの文字を送ってくるので、仕様表（`Thickness (mm):` など）を
//! 読んで欄に入れる。CAD 欄から STEP を落とせば測って入れる。既定のブラウザのときは、ページの文字を写して
//! 貼り付けるか、落とした STEP を選ぶ。ユーザーが値を確かめて確定すると、serve の `catalog_fill` で
//! 補足のカタログ（設定のフォルダの `catalog-fill/<メーカー>.json`）に普通の品として保存する。
//!
//! ページは選んだ品の 1 件だけを開き、裏でまとめて取りに行かない。ボットの判定・captcha はそのまま見せる。

use egui::{Color32, RichText, Ui};
use lensbench_catalog::fill::{
    page_frame, read_page, spec_check, spec_glass_diameter, PageRead, SpecValues,
};
use lensbench_catalog::step::StepSize;
use lensbench_engine::CatalogFillReq as FillReq;
use lensbench_project::MechSpec;
use serde_json::{json, Value};
use std::path::PathBuf;

use crate::catalog::LensRow;
use lensbench_gui_base::i18n::{tr, trf};

/// 補足のカタログを置くフォルダ（ネイティブは設定のフォルダの `catalog-fill`）
#[cfg(not(target_arch = "wasm32"))]
static FILL_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// 補足のカタログのフォルダを決める（起動時に 1 回）
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn set_fill_dir(settings_dir: Option<PathBuf>) {
    if let Some(d) = settings_dir {
        load_timings(Some(&d));
        let _ = FILL_DIR.set(d.join("catalog-fill"));
    }
}

/// 補足のカタログのフォルダ（レンズのフォルダに足す）
pub(crate) fn fill_dir() -> Option<PathBuf> {
    #[cfg(target_arch = "wasm32")]
    return Some(PathBuf::from(crate::web_store::USER_CATALOGS));
    #[cfg(not(target_arch = "wasm32"))]
    FILL_DIR.get().cloned()
}

/// メーカーの補足のカタログのファイル
pub(crate) fn fill_file(vendor: &str) -> Option<PathBuf> {
    let safe: String = vendor
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe = if safe.is_empty() {
        "vendor".into()
    } else {
        safe
    };
    #[cfg(target_arch = "wasm32")]
    return fill_dir().map(|d| d.join(format!("fill-{safe}.json")));
    #[cfg(not(target_arch = "wasm32"))]
    fill_dir().map(|d| d.join(format!("{safe}.json")))
}

/// 径の欄の文字（`25`・`25 x 35`）を値（数か [幅, 高さ]）に
pub(crate) fn parse_diameter(s: &str) -> Option<Value> {
    let nums: Vec<f64> = s
        .split(|c: char| c == 'x' || c == 'X' || c == '×' || c == ',' || c.is_whitespace())
        .filter(|t| !t.is_empty())
        .map(|t| t.parse::<f64>().ok())
        .collect::<Option<_>>()?;
    match nums.as_slice() {
        [d] if *d > 0.0 && d.is_finite() => Some(json!(d)),
        [a, b] if *a > 0.0 && *b > 0.0 && a.is_finite() && b.is_finite() => Some(json!([a, b])),
        _ => None,
    }
}

/// 値（数か [幅, 高さ]）を欄の文字に
pub(crate) fn value_text(v: &Value) -> String {
    match v {
        Value::Array(a) => a
            .iter()
            .map(|x| crate::json_view::fmt_num(x.as_f64().unwrap_or(f64::NAN)))
            .collect::<Vec<_>>()
            .join(" x "),
        x => x
            .as_f64()
            .map(crate::json_view::fmt_num)
            .unwrap_or_default(),
    }
}

fn parse_thickness(s: &str) -> Option<f64> {
    s.trim()
        .parse::<f64>()
        .ok()
        .filter(|t| *t > 0.0 && t.is_finite())
}

/// 品ページのアプリ内のブラウザを起こす（hidden は見せずに）
#[cfg(all(windows, feature = "webview"))]
fn spawn(r: &LensRow, hidden: bool) -> Result<crate::webview::Child, String> {
    let dl = std::env::temp_dir()
        .join("lensbench-gui")
        .join("downloads")
        .join(
            r.part
                .replace(|c: char| !c.is_alphanumeric() && c != '-', "_"),
        );
    let title = format!("{} {} — lensbench", r.vendor, r.part);
    crate::webview::Child::spawn(&r.url, &title, &dl, hidden)
}

/// 裏の読み取りのタイミング [秒]: 行に止まってから開くまで（dwell）、同じサイトで前に開いてから次を開くまで（gap）、
/// 値を待って窓を見せるまで（wait）
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Timing {
    pub dwell_s: f64,
    pub gap_s: f64,
    pub wait_s: f64,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            dwell_s: 1.5,
            gap_s: 5.0,
            wait_s: 20.0,
        }
    }
}

/// サイトごとのタイミングの上書き（書いた項目だけ）
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct TimingPatch {
    pub dwell_s: Option<f64>,
    pub gap_s: Option<f64>,
    pub wait_s: Option<f64>,
}

/// タイミングの設定（設定のフォルダの [`TIMING_FILE`]）:
/// `{"default": {"dwell_s": 1.5, "gap_s": 5, "wait_s": 20}, "sites": {"edmundoptics.com": {"gap_s": 10}}}`。
/// サイトはホスト名（そのサブドメインにも当たる、長い名前が先）。書かない項目は default、default も書かなければ組込みの値
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Timings {
    pub default: Timing,
    pub sites: std::collections::BTreeMap<String, TimingPatch>,
}

/// タイミングの設定のファイルの名前（設定のフォルダ）
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) const TIMING_FILE: &str = "catalog-fill-timing.json";

/// URL のホスト名（小文字）
#[cfg_attr(not(all(windows, feature = "webview")), allow(dead_code))]
pub(crate) fn url_host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or(host);
    host.split(':').next().unwrap_or("").to_ascii_lowercase()
}

impl Timings {
    /// 設定の文字から。読めない・負の値は誤り
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn parse(text: &str) -> Result<Timings, String> {
        let t: Timings = serde_json::from_str(text).map_err(|e| format!("{TIMING_FILE}: {e}"))?;
        let bad = |x: f64| !(x.is_finite() && x >= 0.0);
        let d = t.default;
        if bad(d.dwell_s) || bad(d.gap_s) || bad(d.wait_s) {
            return Err(format!(
                "{TIMING_FILE}: the default seconds must be 0 or more"
            ));
        }
        for (k, p) in &t.sites {
            if [p.dwell_s, p.gap_s, p.wait_s]
                .into_iter()
                .flatten()
                .any(bad)
            {
                return Err(format!(
                    "{TIMING_FILE}: the seconds of {k} must be 0 or more"
                ));
            }
        }
        Ok(t)
    }

    /// サイト（品ページの URL のホスト）の名前と、そのタイミング。設定に無いサイトはホスト名で default
    #[cfg_attr(not(all(windows, feature = "webview")), allow(dead_code))]
    pub(crate) fn for_url(&self, url: &str) -> (String, Timing) {
        let host = url_host(url);
        let hit = self
            .sites
            .iter()
            .filter(|(k, _)| {
                let k = k.trim().trim_start_matches('.').to_ascii_lowercase();
                !k.is_empty() && (host == k || host.ends_with(&format!(".{k}")))
            })
            .max_by_key(|(k, _)| k.len());
        let d = self.default;
        match hit {
            Some((k, p)) => (
                k.trim().trim_start_matches('.').to_ascii_lowercase(),
                Timing {
                    dwell_s: p.dwell_s.unwrap_or(d.dwell_s),
                    gap_s: p.gap_s.unwrap_or(d.gap_s),
                    wait_s: p.wait_s.unwrap_or(d.wait_s),
                },
            ),
            None => (host, d),
        }
    }
}

#[cfg_attr(not(all(windows, feature = "webview")), allow(dead_code))]
fn secs(x: f64) -> std::time::Duration {
    std::time::Duration::from_secs_f64(x.clamp(0.0, 86400.0))
}

/// 設定のフォルダのタイミングの設定（起動時に読む。無ければ組込みの値、読めなければ組込みの値と誤り）
#[cfg(not(target_arch = "wasm32"))]
static TIMINGS: std::sync::OnceLock<(Timings, Option<String>)> = std::sync::OnceLock::new();

#[cfg(not(target_arch = "wasm32"))]
fn load_timings(settings_dir: Option<&std::path::Path>) {
    let r = match settings_dir.map(|d| d.join(TIMING_FILE)) {
        Some(f) if f.is_file() => match std::fs::read_to_string(&f)
            .map_err(|e| format!("{}: {e}", f.display()))
            .and_then(|t| Timings::parse(&t))
        {
            Ok(t) => (t, None),
            Err(e) => (Timings::default(), Some(e)),
        },
        _ => (Timings::default(), None),
    };
    let _ = TIMINGS.set(r);
}

/// 使うタイミングの設定と、読めなかったときの誤り
pub(crate) fn timings() -> (Timings, Option<String>) {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(t) = TIMINGS.get() {
        return t.clone();
    }
    (Timings::default(), None)
}

/// ページの読み取りから、足りない値がすべて一通りに決まるなら catalog_fill の値（厚さ・径）。
/// 同じ値の欄に違う値が並ぶ・決められない欄だけ・ありえない大きさなら None（窓に出してユーザーが決める）
#[cfg_attr(not(all(windows, feature = "webview")), allow(dead_code))]
pub(crate) fn sure_values(
    missing: &[String],
    r: &PageRead,
) -> Option<(Option<f64>, Option<Value>)> {
    let mut t = None;
    let mut d = None;
    for m in missing {
        let vals: Vec<&Value> = r
            .found
            .iter()
            .filter(|f| f.name == m.as_str())
            .filter_map(|f| f.value.as_ref())
            .collect();
        let first = vals.first()?;
        if vals.iter().any(|v| v != first) {
            return None;
        }
        let ok = |x: f64, hi: f64| x > 0.0 && x <= hi;
        match m.as_str() {
            "thickness" => {
                let x = r.thickness.filter(|x| ok(*x, 200.0))?;
                t = Some(x);
            }
            "diameter" => {
                let v = r.diameter.clone()?;
                let good = match &v {
                    Value::Array(a) => a.iter().all(|x| x.as_f64().is_some_and(|x| ok(x, 1000.0))),
                    x => x.as_f64().is_some_and(|x| ok(x, 1000.0)),
                };
                if !good {
                    return None;
                }
                d = Some(v);
            }
            _ => return None,
        }
    }
    Some((t, d))
}

/// catalog_fill の要求
#[cfg_attr(not(all(windows, feature = "webview")), allow(dead_code))]
fn fill_params(
    r: &LensRow,
    t: Option<f64>,
    d: Option<&Value>,
    frame: Option<(&MechSpec, bool)>,
    spec: Option<(SpecValues, bool)>,
    from: &str,
) -> Option<FillReq> {
    let out = fill_file(&r.vendor)?;
    let (frame, frame_reversed) = match frame {
        Some((f, rev)) => (Some(f.clone()), rev),
        None => (None, false),
    };
    let (spec, glass_visible) = match spec {
        Some((sv, visible)) => (Some(sv.to_value()), visible),
        None => (None, false),
    };
    Some(FillReq {
        catalog: r.source.clone()?,
        item: r.part.clone(),
        out: out.display().to_string(),
        from: from.to_string(),
        thickness: t,
        diameter: d.cloned(),
        frame,
        frame_reversed,
        spec,
        glass_visible,
    })
}

/// 補う窓へ引き継ぐもの: 品・見せていないブラウザ・最後に届いたページ（URL と文字）
#[cfg(all(windows, feature = "webview"))]
pub(crate) type Handover = (LensRow, crate::webview::Child, Option<(String, String)>);

/// 裏の読み取りの結果
#[cfg_attr(not(all(windows, feature = "webview")), allow(dead_code))]
pub(crate) enum AutoOut {
    /// 値が決まったので保存する（catalog_fill の要求）
    Save(Box<FillReq>),
    /// 決まらないので補う窓に出す
    #[cfg(all(windows, feature = "webview"))]
    Show(Box<Handover>),
}

/// 行を選んだら、その品のページだけを見えない窓で開いて仕様表を読み、値が一通りに決まればそのまま保存する
/// （Windows）。矢印キーで流したときに続けて開かないよう、行に dwell 止まってから開き、同じサイトでは
/// 次を開くまで gap 空ける（サイトごとの [`Timings`]）。1 度に 1 件、同じ品はこの起動の間は 1 度だけ。決まらない
/// （欄が無い・食い違う・ボットの判定や captcha）ときは wait の後に窓を見せて補う窓へ
#[derive(Default)]
#[cfg_attr(not(all(windows, feature = "webview")), allow(dead_code))]
pub(crate) struct AutoFill {
    /// 選んでいる未完の品（メーカー・型番）と選んだ時刻
    sel: Option<(String, web_time::Instant)>,
    /// 開いた品
    tried: std::collections::HashSet<String>,
    /// サイトごとの最後に開いた時刻
    last_open: std::collections::HashMap<String, web_time::Instant>,
    /// タイミングの設定（初めの tick で読む）
    timings: Option<Timings>,
    /// タイミングの設定の誤りを知らせた
    warned: bool,
    #[cfg(all(windows, feature = "webview"))]
    job: Option<AutoJob>,
}

#[cfg(all(windows, feature = "webview"))]
struct AutoJob {
    row: LensRow,
    child: crate::webview::Child,
    started: web_time::Instant,
    wait: std::time::Duration,
    /// 最後に届いたページの文字
    text: Option<(String, String)>,
}

impl AutoFill {
    /// 毎フレーム: 選んでいる行（未完の品なら）を見て、開く・読む・保存する
    pub(crate) fn tick(&mut self, ctx: &egui::Context, sel: Option<&LensRow>) -> Option<AutoOut> {
        let now = web_time::Instant::now();
        let row = sel.filter(|r| r.is_incomplete() && !r.url.is_empty() && r.source.is_some());
        let key = row.map(|r| format!("{}\t{}", r.vendor, r.part));
        if key.as_deref() != self.sel.as_ref().map(|(k, _)| k.as_str()) {
            self.sel = key.map(|k| (k, now));
        }
        #[cfg(all(windows, feature = "webview"))]
        {
            if let Some(out) = self.poll(now) {
                return Some(out);
            }
            if self.job.is_some() {
                ctx.request_repaint_after(std::time::Duration::from_millis(300));
                return None;
            }
            let (Some(r), Some((k, t0))) = (row, self.sel.clone()) else {
                return None;
            };
            if self.tried.contains(&k) || fill_file(&r.vendor).is_none() {
                return None;
            }
            let (site, tm) = self
                .timings
                .get_or_insert_with(|| timings().0)
                .for_url(&r.url);
            let ready = (t0 + secs(tm.dwell_s)).max(
                self.last_open
                    .get(&site)
                    .map_or(now, |t| *t + secs(tm.gap_s)),
            );
            if now < ready {
                ctx.request_repaint_after(ready - now);
                return None;
            }
            self.tried.insert(k);
            self.last_open.insert(site, now);
            if let Ok(child) = spawn(r, true) {
                self.job = Some(AutoJob {
                    row: r.clone(),
                    child,
                    started: now,
                    wait: secs(tm.wait_s),
                    text: None,
                });
                ctx.request_repaint_after(std::time::Duration::from_millis(300));
            }
        }
        #[cfg(not(all(windows, feature = "webview")))]
        let _ = (ctx, row);
        None
    }

    /// タイミングの設定が読めなかったときの誤り（1 度だけ）
    pub(crate) fn take_timing_error(&mut self) -> Option<String> {
        if self.warned {
            return None;
        }
        self.warned = true;
        timings().1
    }

    /// 補う窓を開いた品は裏で読まない（読んでいれば止める）
    pub(crate) fn forget(&mut self, part: &str) {
        #[cfg(all(windows, feature = "webview"))]
        if self.job.as_ref().is_some_and(|j| j.row.part == part) {
            self.job = None;
        }
        #[cfg(not(all(windows, feature = "webview")))]
        let _ = part;
    }

    #[cfg(all(windows, feature = "webview"))]
    fn poll(&mut self, now: web_time::Instant) -> Option<AutoOut> {
        let job = self.job.as_mut()?;
        let mut closed = false;
        for m in job.child.poll() {
            match m {
                crate::webview::Msg::Page { url, text } => {
                    let miss = job.row.missing();
                    let pr = read_page(&text);
                    if let Some((t, d)) = sure_values(&miss, &pr) {
                        // 枠付きの品は、仕様表の枠の厚さ・外径・有効径から簡単な枠も
                        let frame = page_frame(&pr, t, d.as_ref().and_then(Value::as_f64));
                        let p = fill_params(
                            &job.row,
                            t,
                            d.as_ref(),
                            frame.as_ref().map(|f| (f, false)),
                            None,
                            "page",
                        );
                        self.job = None;
                        return p.map(|r| AutoOut::Save(Box::new(r)));
                    }
                    job.text = Some((url, text));
                }
                crate::webview::Msg::Closed => closed = true,
                crate::webview::Msg::Download { .. } => {}
            }
        }
        if closed {
            self.job = None;
            return None;
        }
        if now.duration_since(job.started) >= job.wait {
            let j = self.job.take()?;
            return Some(AutoOut::Show(Box::new((j.row, j.child, j.text))));
        }
        None
    }
}

/// 窓の状態
#[derive(Default)]
pub(crate) struct FillWin {
    pub open: bool,
    row: Option<LensRow>,
    thickness: String,
    diameter: String,
    /// 欄の値の出どころ（page・step・manual）
    from: &'static str,
    /// 貼り付けたページの文字
    paste: String,
    /// 仕様表の読み取り（ページの URL と結果）
    read: Option<(String, PageRead)>,
    /// 測った STEP（ファイルと結果）
    step: Option<(String, Result<StepSize, String>)>,
    /// 頼む STEP の測り（serve の `catalog_step` の params）
    step_call: Option<Value>,
    /// 返事を待っている STEP のファイル（品を替える [`FillWin::start`] で消える。別の品・前のファイルの返事は捨てる）
    step_wait: Option<String>,
    /// 枠付きの品の枠と、その出どころ（step・page）
    frame: Option<(MechSpec, &'static str)>,
    /// 枠も保存する
    keep_frame: bool,
    /// 光は枠の z の大きい端から入る
    frame_reversed: bool,
    /// 最後の操作の結果（誤りなら true）
    note: Option<(String, bool)>,
    /// 確定を頼んで返事を待っている
    pub pending: bool,
    /// 品ページを開いたか（開くのは 1 回だけ）
    opened: bool,
    /// アプリ内のブラウザ
    #[cfg(all(windows, feature = "webview"))]
    child: Option<crate::webview::Child>,
}

impl FillWin {
    /// 未完の品を選んで開く
    pub(crate) fn start(&mut self, r: LensRow) {
        *self = FillWin {
            open: true,
            from: "manual",
            ..Default::default()
        };
        // 分かっている値は欄に入れておく
        if let Some(v) = r.raw["specs"].get("diameter") {
            self.diameter = value_text(v);
        }
        if let Some(v) = r.raw["specs"].get("thickness") {
            self.thickness = value_text(v);
        }
        self.row = Some(r);
    }

    /// 裏の読み取り（[`AutoFill`]）で値が決まらなかった品を、開いているページのまま引き継ぐ
    #[cfg(all(windows, feature = "webview"))]
    pub(crate) fn adopt(
        &mut self,
        r: LensRow,
        mut child: crate::webview::Child,
        text: Option<(String, String)>,
    ) {
        self.start(r);
        self.opened = true;
        child.show();
        self.child = Some(child);
        if let Some((url, t)) = text {
            self.take_page(url, &t);
        }
        self.note = Some((
            tr("The values could not be decided from the page, so the window is shown").to_string(),
            false,
        ));
    }

    /// serve の `catalog_fill` の結果（この窓の品でなければ何もしない。裏の読み取りの保存も同じ結果で来る）
    pub(crate) fn done(&mut self, v: &Value) {
        if self.row.as_ref().map(|r| r.part.as_str()) != v["item"].as_str() {
            return;
        }
        self.pending = false;
        self.note = Some((
            trf(
                "Saved to {}. It is now listed as a normal part",
                &[&v["catalog"].as_str().unwrap_or_default()],
            ),
            false,
        ));
        self.row = None;
        self.open = false;
        #[cfg(all(windows, feature = "webview"))]
        {
            self.child = None;
        }
    }

    pub(crate) fn failed(&mut self, e: &str) {
        self.pending = false;
        self.note = Some((lensbench_core::i18n::tr(e), true));
    }

    fn missing(&self) -> Vec<String> {
        self.row.as_ref().map(|r| r.missing()).unwrap_or_default()
    }

    /// 品ページを開く（Windows はアプリ内のブラウザ、開けなければ既定のブラウザ）
    fn open_page(&mut self, ctx: &egui::Context) {
        let Some(r) = &self.row else { return };
        if r.url.is_empty() {
            return;
        }
        self.opened = true;
        #[cfg(all(windows, feature = "webview"))]
        {
            match spawn(r, false) {
                Ok(c) => {
                    self.child = Some(c);
                    return;
                }
                Err(e) => {
                    self.note = Some((
                        trf(
                            "Cannot open the in-app browser, opening the default browser: {}",
                            &[&e],
                        ),
                        true,
                    ));
                }
            }
        }
        ctx.open_url(egui::OpenUrl::new_tab(&r.url));
    }

    /// ページの文字を読んで、空の欄に入れる
    fn take_page(&mut self, url: String, text: &str) {
        let r = read_page(text);
        let mut filled = false;
        if self.thickness.trim().is_empty() || self.from == "page" {
            if let Some(t) = r.thickness {
                self.thickness = crate::json_view::fmt_num(t);
                filled = true;
            }
        }
        if self.diameter.trim().is_empty() || self.from == "page" {
            if let Some(d) = &r.diameter {
                self.diameter = value_text(d);
                filled = true;
            }
        }
        if filled && self.from != "step" {
            self.from = "page";
        }
        // STEP で分けた枠が無ければ、仕様表の枠の厚さ・外径・有効径から
        if !matches!(self.frame, Some((_, "step"))) {
            let t = parse_thickness(&self.thickness).or(r.thickness);
            let g = parse_diameter(&self.diameter).and_then(|v| v.as_f64());
            if let Some(f) = page_frame(&r, t, g) {
                self.frame = Some((f, "page"));
                self.keep_frame = true;
            }
        }
        self.read = Some((url, r));
    }

    /// STEP を測るよう頼む（下書きの Worker の serve の `catalog_step`。結果は [`FillWin::stepped`]）
    #[cfg(not(target_arch = "wasm32"))]
    fn take_step(&mut self, path: PathBuf) {
        let name = path.display().to_string();
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if ext == "step" || ext == "stp" {
            self.step_call = Some(serde_json::json!({ "files": [&name] }));
            self.step_wait = Some(name);
            self.step = None;
        } else {
            self.step = Some((name, Err(tr("Not a STEP file (.step, .stp)").to_string())));
        }
    }

    /// 頼む `catalog_step` の params（毎フレーム呼ぶ）
    pub(crate) fn take_step_call(&mut self) -> Option<Value> {
        self.step_call.take()
    }

    /// `catalog_step` の結果: 測った値を空の欄に入れる
    pub(crate) fn stepped(&mut self, params: &Value, r: Result<&Value, &str>) {
        let name = params["files"][0].as_str().unwrap_or_default().to_string();
        if self.step_wait.as_deref() != Some(name.as_str()) {
            return;
        }
        self.step_wait = None;
        let res = r.map_err(lensbench_core::i18n::tr).and_then(|v| {
            let f = &v["files"][0];
            match f["error"].as_str() {
                Some(e) => Err(lensbench_core::i18n::tr(e)),
                None => serde_json::from_value::<StepSize>(f.clone()).map_err(|e| e.to_string()),
            }
        });
        // ガラスの無い機構部品の STEP は、ガラスの厚さ・径にならない
        let res = res.and_then(|s| {
            if s.mech {
                Err(tr("This STEP is a mechanical part without glass (tube, cage plate or mount), so the glass thickness and diameter can't be measured").to_string())
            } else {
                Ok(s)
            }
        });
        if let Ok(s) = &res {
            if let Some(f) = &s.frame {
                self.frame = Some((f.clone(), "step"));
                self.keep_frame = true;
            }
            let miss = self.missing();
            if miss.iter().any(|m| m == "thickness") && self.thickness.trim().is_empty() {
                self.thickness = crate::json_view::fmt_num(s.thickness);
                self.from = "step";
            }
            if miss.iter().any(|m| m == "diameter") && self.diameter.trim().is_empty() {
                self.diameter = value_text(&s.diameter);
                self.from = "step";
            }
        }
        self.step = Some((name, res));
    }

    /// 突き合わせる仕様表の値（読んだページが先、無い値は品の specs）
    fn spec_values(&self, r: &LensRow) -> SpecValues {
        let specs = r.raw["specs"].as_object().cloned().unwrap_or_default();
        SpecValues::of(&specs, self.read.as_ref().map(|(_, p)| p))
    }

    /// STEP で分けた寸法を仕様表の値と突き合わせて見せ、STEP で分からない値を仕様で補う
    fn spec_ui(&mut self, ui: &mut egui::Ui, r: &LensRow, warn: Color32) {
        let Some((_, Ok(s))) = &self.step else {
            return;
        };
        let sv = self.spec_values(r);
        let frame = s.frame.as_ref();
        let cmp = spec_check(Some(s.thickness), s.diameter.as_f64(), frame, s.merged, &sv);
        let glass_d = frame
            .filter(|_| s.merged)
            .zip(s.diameter.as_f64())
            .and_then(|(f, v)| spec_glass_diameter(v, f, &sv).filter(|d| (d - v).abs() > 1e-9));
        if cmp.is_empty() && glass_d.is_none() {
            return;
        }
        let num = crate::json_view::fmt_num;
        let mut use_t = None;
        ui.label(RichText::new(tr("Comparison with the spec table")).strong());
        egui::Grid::new("fill_spec_grid")
            .num_columns(4)
            .striped(true)
            .show(ui, |ui| {
                ui.weak(tr("Item"));
                ui.weak("STEP");
                ui.weak(tr("Spec table"));
                ui.weak("");
                ui.end_row();
                for c in &cmp {
                    ui.label(tr(c.label()));
                    ui.label(format!("{} mm", num(c.step)));
                    ui.label(format!("{} mm", num(c.spec)));
                    if c.ok() {
                        ui.label("✔");
                    } else {
                        ui.colored_label(warn, trf("Off by {} mm", &[&num(c.step - c.spec)]));
                        if c.key == "thickness"
                            && ui
                                .small_button(tr("Use spec value"))
                                .on_hover_text(tr(
                                    "Sets the glass thickness to the spec table value",
                                ))
                                .clicked()
                        {
                            use_t = Some(c.spec);
                        }
                    }
                    ui.end_row();
                }
            });
        if cmp.iter().any(|c| c.spec_key != c.key) {
            ui.weak(tr(
                "The spec table \"thickness\" / \"diameter\" match the mount length / outer diameter, so they were compared as mount values.",
            ));
        }
        if cmp.iter().any(|c| !c.ok()) {
            ui.colored_label(
                warn,
                tr("Mismatched items are recorded in the saved item's notes. Check them against the drawing on the product page."),
            );
        }
        let mut use_d = None;
        if let Some(d) = glass_d {
            ui.horizontal_wrapped(|ui| {
                ui.label(trf(
                    "The STEP models the glass and mount as one solid, so the glass diameter {} mm is the visible diameter. The spec table diameter is {} mm.",
                    &[&s.diameter.to_string(), &num(d)],
                ));
                if ui.small_button(tr("Use spec glass diameter")).clicked() {
                    use_d = Some(d);
                }
            });
        }
        if let Some(t) = use_t {
            self.thickness = num(t);
            self.from = "page";
        }
        if let Some(d) = use_d {
            self.diameter = num(d);
            self.from = "page";
            // 枠に入るガラスの径も合わせる
            if let Some((f, _)) = &mut self.frame {
                if let Some(h) = &mut f.holds {
                    h.diameter = d;
                }
            }
        }
    }

    /// 窓を描く。確定したら serve の `catalog_fill` の params を返す
    pub(crate) fn window(&mut self, ctx: &egui::Context) -> Option<FillReq> {
        let r = self.row.clone()?;
        if !self.opened {
            self.open_page(ctx);
        }
        #[cfg(all(windows, feature = "webview"))]
        if let Some(c) = &mut self.child {
            let mut closed = false;
            for m in c.poll() {
                match m {
                    crate::webview::Msg::Page { url, text } => self.take_page(url, &text),
                    crate::webview::Msg::Download {
                        path: Some(p),
                        ok: true,
                    } => self.take_step(p),
                    crate::webview::Msg::Download { .. } => {}
                    crate::webview::Msg::Closed => closed = true,
                }
            }
            if closed {
                self.child = None;
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
        let mut open = self.open;
        let mut req = None;
        egui::Window::new(trf("Complete part — {} {}", &[&r.vendor, &r.part]))
            .id(egui::Id::unique("catalog_fill"))
            .open(&mut open)
            .default_width(520.0)
            .show(ctx, |ui| {
                req = self.body(ui, &r);
            });
        if !open {
            self.open = false;
            self.row = None;
            #[cfg(all(windows, feature = "webview"))]
            {
                self.child = None;
            }
        }
        req
    }

    fn body(&mut self, ui: &mut Ui, r: &LensRow) -> Option<FillReq> {
        let warn = ui.visuals().warn_fg_color;
        if let Some(t) = r.raw["title"].as_str() {
            ui.label(t);
        }
        ui.colored_label(
            warn,
            trf(
                "Missing: {}. Enter the values and confirm to make it placeable.",
                &[&r.missing_text()],
            ),
        );
        if let Some(n) = r.raw["notes"].as_array() {
            for x in n.iter().filter_map(Value::as_str) {
                ui.weak(lensbench_core::i18n::tr(x));
            }
        }
        ui.horizontal_wrapped(|ui| {
            if !r.url.is_empty() {
                if ui.button(tr("🌐 Reopen the product page")).clicked() {
                    #[cfg(all(windows, feature = "webview"))]
                    {
                        self.child = None;
                    }
                    self.open_page(ui.ctx());
                }
                ui.add(
                    egui::Hyperlink::from_label_and_url(
                        tr("Open in the default browser"),
                        r.url.as_str(),
                    )
                    .open_in_new_tab(true),
                );
            }
        });
        #[cfg(all(windows, feature = "webview"))]
        ui.weak(if self.child.is_some() {
            tr("Reading the spec table of the product page. Download a STEP file from the CAD section to measure it. If a bot check or captcha appears, follow the page.")
        } else {
            tr("The in-app browser is closed. Copy the page text and paste it below, or choose a STEP file.")
        });
        #[cfg(not(all(windows, feature = "webview")))]
        ui.weak(tr("Opened the product page in the default browser. Select and copy all the page text and paste it below, or choose the STEP file downloaded from the CAD section."));
        ui.separator();
        ui.collapsing(tr("Paste the page text"), |ui| {
            egui::ScrollArea::vertical()
                .max_height(120.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.paste)
                            .desired_rows(4)
                            .desired_width(f32::INFINITY)
                            .hint_text("Thickness (mm): 3.00"),
                    );
                });
            if ui.button(tr("Read the spec table")).clicked() {
                let t = std::mem::take(&mut self.paste);
                self.take_page(tr("Pasted text").to_string(), &t);
            }
        });
        #[cfg(not(target_arch = "wasm32"))]
        {
            let start = ui.button(tr("📂 Choose a STEP file to measure…")).clicked();
            // 窓は別のスレッドで出すので、選んだファイルは後のフレームで受ける
            if let Some(p) = crate::files::open("fill_step", start, || {
                crate::files::FileDialog::new().add_filter("STEP", &["step", "stp", "STEP", "STP"])
            }) {
                self.take_step(p);
            }
        }
        // 読んだ値（仕様表と STEP を並べて見比べる）
        if let Some((url, pr)) = &self.read {
            ui.label(RichText::new(trf("Spec table ({})", &[url])).strong());
            if pr.found.is_empty() {
                ui.colored_label(warn, tr("No thickness or diameter field found"));
            }
            for f in &pr.found {
                let v = f.value.as_ref().map_or(tr("(ambiguous)").to_string(), |v| {
                    format!("{} mm", value_text(v))
                });
                ui.label(format!("{}: {}  →  {v}", f.label, f.raw));
            }
        }
        if let Some(name) = &self.step_wait {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(trf("Measuring the STEP ({})…", &[name]));
            });
        }
        if let Some((name, res)) = &self.step {
            ui.label(RichText::new(trf("STEP ({})", &[name])).strong());
            match res {
                Ok(s) => {
                    ui.label(trf(
                        "Thickness {} mm, diameter {} mm",
                        &[
                            &crate::json_view::fmt_num(s.thickness),
                            &value_text(&s.diameter),
                        ],
                    ));
                    ui.weak(&s.note);
                    if s.frame.is_some() {
                        ui.label(tr("Measured as a mounted item, with the glass and the mount separated (the thickness and diameter are those of the glass)."));
                    } else {
                        // ガラスと枠を見分けられない STEP は、外形の寸法になる
                        ui.colored_label(warn, tr("If the STEP of a mounted item does not separate the glass from the mount, the thickness and diameter are those of the outer shape including the mount, not of the glass. Check them against the spec table or the drawing on the product page."));
                    }
                }
                Err(e) => {
                    ui.colored_label(
                        lensbench_gui_kit::theme::error(ui.visuals()),
                        lensbench_core::i18n::tr(e),
                    );
                }
            }
        }
        if let Some((f, from)) = &self.frame {
            let clear = f
                .bores
                .iter()
                .map(|b| b.diameter)
                .fold(f64::INFINITY, f64::min);
            ui.label(RichText::new(tr("Mount")).strong());
            ui.label(trf(
                "Length {} mm, outer diameter {} mm, smallest bore {} mm, glass front {} mm from the mount end ({})",
                &[
                    &crate::json_view::fmt_num(f.length),
                    &crate::json_view::fmt_num(f.outer_diameter),
                    &crate::json_view::fmt_num(clear),
                    &crate::json_view::fmt_num(f.holds.map_or(0.0, |h| h.seat_z)),
                    &if *from == "step" {
                        tr("from the STEP")
                    } else {
                        tr("from the spec table; the glass is assumed centered")
                    },
                ],
            ));
            ui.checkbox(
                &mut self.keep_frame,
                tr("Also save the mount (placed as a mechanical part when the item is added to a combination)"),
            );
            ui.checkbox(&mut self.frame_reversed, tr("Light enters from the other end of the mount"))
                .on_hover_text(tr("The mount from the STEP keeps the STEP's coordinate direction, with light entering from the low-z end (the \"mount end\" above). Check this if the drawing's arrow shows the opposite"));
        }
        self.spec_ui(ui, r, warn);
        ui.separator();
        let miss = self.missing();
        let mut changed = false;
        egui::Grid::new("fill_grid").num_columns(2).show(ui, |ui| {
            if miss.iter().any(|m| m == "thickness") {
                ui.label(tr("Thickness [mm]"));
                changed |= ui.text_edit_singleline(&mut self.thickness).changed();
                ui.end_row();
            }
            if miss.iter().any(|m| m == "diameter") {
                ui.label(tr("Diameter [mm]"));
                changed |= ui
                    .add(egui::TextEdit::singleline(&mut self.diameter).hint_text("25 / 25 x 35"))
                    .changed();
                ui.end_row();
            }
        });
        if changed {
            self.from = "manual";
        }
        let t = parse_thickness(&self.thickness);
        let d = parse_diameter(&self.diameter);
        let ok = miss.iter().all(|m| match m.as_str() {
            "thickness" => t.is_some(),
            "diameter" => d.is_some(),
            _ => false,
        });
        let out = fill_file(&r.vendor);
        let mut req = None;
        ui.horizontal(|ui| {
            let can = ok && !self.pending && out.is_some() && r.source.is_some();
            if ui
                .add_enabled(can, egui::Button::new(tr("✔ Confirm and save")))
                .on_hover_text(tr("Check the values before confirming. They are saved to a supplement catalog; the original catalog is not changed"))
                .clicked()
            {
                let frame = self
                    .frame
                    .as_ref()
                    .filter(|_| self.keep_frame)
                    .map(|f| (&f.0, self.frame_reversed));
                // STEP で測った値は、保存の時に仕様表と突き合わせてメモに残す
                let spec = self.step.as_ref().and_then(|(_, s)| s.as_ref().ok()).map(|s| {
                    // 仕様の径にしたガラスは見えている径でない
                    let visible = s.merged && d.as_ref().and_then(Value::as_f64) == s.diameter.as_f64();
                    (self.spec_values(r), visible)
                });
                req = fill_params(r, t, d.as_ref(), frame, spec, self.from);
                self.pending = req.is_some();
            }
            if self.pending {
                ui.spinner();
            }
            ui.weak(match self.from {
                "page" => tr("Values: from the spec table"),
                "step" => tr("Values: from STEP"),
                _ => tr("Values: entered"),
            });
        });
        if out.is_none() {
            ui.colored_label(
                lensbench_gui_kit::theme::error(ui.visuals()),
                tr("No settings folder for the supplement catalog"),
            );
        }
        if let Some((n, err)) = &self.note {
            ui.colored_label(
                if *err {
                    lensbench_gui_kit::theme::error(ui.visuals())
                } else {
                    ui.visuals().text_color()
                },
                n,
            );
        }
        req
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diameter_text() {
        assert_eq!(parse_diameter("25"), Some(json!(25.0)));
        assert_eq!(parse_diameter(" 25 x 35 "), Some(json!([25.0, 35.0])));
        assert_eq!(parse_diameter("25×35"), Some(json!([25.0, 35.0])));
        assert_eq!(parse_diameter(""), None);
        assert_eq!(parse_diameter("-1"), None);
        assert_eq!(parse_diameter("abc"), None);
        assert_eq!(value_text(&json!([25.0, 35.0])), "25 x 35");
        assert_eq!(value_text(&json!(12.5)), "12.5");
    }

    fn row(missing: &[&str]) -> LensRow {
        let raw = json!({
            "vendor": "V", "part": "F-1", "incomplete": true, "missing": missing,
            "url": "", "specs": { "diameter": 25 }, "source": { "catalog": "/x/V.json", "item": "F-1" },
        });
        let mut r = crate::catalog::parse_lenses(&json!({ "lenses": [raw] })).remove(0);
        r.url.clear();
        r
    }

    #[test]
    fn page_text_fills_empty_fields() {
        let mut w = FillWin::default();
        w.start(row(&["thickness"]));
        assert_eq!(w.diameter, "25");
        assert!(w.thickness.is_empty());
        w.take_page("u".into(), "Thickness (mm):\n3.00 ±0.10\n");
        assert_eq!(w.thickness, "3");
        assert_eq!(w.from, "page");
        // 値の無いページでは欄を変えない
        w.thickness = "2".into();
        w.from = "manual";
        w.take_page("u".into(), "Access denied");
        assert_eq!(w.thickness, "2");
        assert!(w.read.as_ref().unwrap().1.found.is_empty());
    }

    /// 測った STEP の返事（serve の catalog_step）は、頼んだファイルの分だけ欄に入れる。品を替えた後・別のファイルの
    /// 返事は捨てる
    #[test]
    fn step_reply_fills_only_the_asked_item() {
        let reply = |t: f64| {
            json!({ "files": [{ "file": "a.step", "thickness": t, "diameter": 25.0, "unit_mm": 1.0,
                "note": "", "frame": null, "merged": false, "mech": false, "retaining_rings": [] }] })
        };
        let ask = json!({ "files": ["a.step"] });
        let mut w = FillWin::default();
        w.start(row(&["thickness"]));
        w.take_step("a.step".into());
        assert_eq!(w.take_step_call(), Some(ask.clone()));
        // 別のファイルの返事は捨てる
        w.stepped(&json!({ "files": ["b.step"] }), Ok(&reply(9.0)));
        assert!(w.thickness.is_empty() && w.step_wait.is_some());
        w.stepped(&ask, Ok(&reply(3.0)));
        assert_eq!((w.thickness.as_str(), w.from), ("3", "step"));
        assert!(w.step_wait.is_none());
        // 品を替えた後に届いた前の品の返事は捨てる
        w.take_step("a.step".into());
        w.start(row(&["thickness"]));
        w.stepped(&ask, Ok(&reply(4.0)));
        assert!(w.thickness.is_empty() && w.step.is_none());
    }

    #[test]
    fn sure_values_only_when_unambiguous() {
        let m = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let r = read_page("Thickness (mm):\n3.00\nDiameter (mm):\n25.00\n");
        assert_eq!(
            sure_values(&m(&["thickness", "diameter"]), &r),
            Some((Some(3.0), Some(json!(25.0))))
        );
        // 欄が無い（ボットの判定のページなど）
        assert_eq!(
            sure_values(&m(&["thickness"]), &read_page("Verify you are human")),
            None
        );
        // 同じ値の欄に違う値
        let r = read_page("Thickness (mm): 3.00\nSubstrate Thickness (mm): 2.00\n");
        assert_eq!(sure_values(&m(&["thickness"]), &r), None);
        // 決められない欄だけ
        let r = read_page("Substrate Thickness (mm):\n2.00 & 3.00\n");
        assert_eq!(sure_values(&m(&["thickness"]), &r), None);
        // ありえない大きさ
        let r = read_page("Thickness (mm): 3000\n");
        assert_eq!(sure_values(&m(&["thickness"]), &r), None);
    }

    #[test]
    fn timings_per_site() {
        let t = Timings::parse(
            r#"{"default": {"gap_s": 6}, "sites": {"edmundoptics.com": {"gap_s": 12, "wait_s": 30}, "www.thorlabs.co.jp": {"dwell_s": 0.5}}}"#,
        )
        .unwrap();
        let (s, e) = t.for_url("https://www.edmundoptics.com/p/x/123/");
        assert_eq!(s, "edmundoptics.com");
        assert_eq!(
            e,
            Timing {
                dwell_s: 1.5,
                gap_s: 12.0,
                wait_s: 30.0
            }
        );
        let (s, th) = t.for_url("https://www.thorlabs.co.jp/a?b=1");
        assert_eq!(s, "www.thorlabs.co.jp");
        assert_eq!(
            th,
            Timing {
                dwell_s: 0.5,
                gap_s: 6.0,
                wait_s: 20.0
            }
        );
        // 設定に無いサイトはホスト名ごとに default
        let (s, o) = t.for_url("https://optosigma.com:443/us_en/x");
        assert_eq!(s, "optosigma.com");
        assert_eq!(
            o,
            Timing {
                dwell_s: 1.5,
                gap_s: 6.0,
                wait_s: 20.0
            }
        );
        // 似た名前のほかのサイトには当てない
        assert_eq!(
            t.for_url("https://notedmundoptics.com/").0,
            "notedmundoptics.com"
        );
        // 誤り: 負の値・知らない項目
        assert!(Timings::parse(r#"{"sites": {"a.com": {"gap_s": -1}}}"#).is_err());
        assert!(Timings::parse(r#"{"default": {"gap": 1}}"#).is_err());
        assert_eq!(Timings::parse("{}").unwrap(), Timings::default());
    }

    #[test]
    fn auto_fill_waits_on_the_row() {
        // 選んだばかりの行は開かない（Windows 以外は開かない）
        let ctx = egui::Context::default();
        let mut a = AutoFill::default();
        let mut r = row(&["thickness"]);
        r.url = "https://example.com/p/1".into();
        assert!(a.tick(&ctx, Some(&r)).is_none());
        assert!(a.tried.is_empty());
    }

    #[test]
    fn incomplete_row_is_not_placed() {
        let mut b = crate::catalog::Browser::default();
        let d = crate::catalog::ComboDoc::default();
        let r = row(&["thickness"]);
        assert!(r.is_incomplete() && !r.placeable());
        b.add_pick(&d, &r);
        assert!(b.edits.is_empty());
        assert!(d.view().is_empty());
        assert_eq!(b.fill_req.as_ref().map(|x| x.part.as_str()), Some("F-1"));
    }
}
