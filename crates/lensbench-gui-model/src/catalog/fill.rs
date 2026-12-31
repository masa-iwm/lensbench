//! 未完の品（厚さ・径の足りない品）を補う値: 品ページの仕様表と STEP から欄に入れる決まり（[`Draft`]）、仕様表との
//! 突き合わせ、保存する値（[`Values`]）、裏で読むタイミング（[`Timings`]）。ページを開く・ファイルを選ぶ・保存を頼むのは
//! 使う側

pub use lensbench_catalog::fill::FillFrom;
use lensbench_catalog::fill::{
    page_frame, read_page, spec_check, spec_glass_diameter, PageRead, SpecCmp, SpecValues,
};
use lensbench_catalog::step::StepSize;
use lensbench_core::text::fmt_num;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::MechSpec;
use serde_json::{json, Value};

use super::rows::LensRow;

/// 径の欄の文字（`25`・`25 x 35`）を値（数か [幅, 高さ]）に
pub fn parse_diameter(s: &str) -> Option<Value> {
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
pub fn value_text(v: &Value) -> String {
    match v {
        Value::Array(a) => a
            .iter()
            .map(|x| fmt_num(x.as_f64().unwrap_or(f64::NAN)))
            .collect::<Vec<_>>()
            .join(" x "),
        x => x.as_f64().map(fmt_num).unwrap_or_default(),
    }
}

fn parse_thickness(s: &str) -> Option<f64> {
    s.trim()
        .parse::<f64>()
        .ok()
        .filter(|t| *t > 0.0 && t.is_finite())
}

/// 裏の読み取りのタイミング [秒]: 行に止まってから開くまで（dwell）、同じサイトで前に開いてから次を開くまで（gap）、
/// 値を待って窓を見せるまで（wait）
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Timing {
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

/// 1 つの待ちの上限 [s]（1 日）。待つ側が時刻に直せない大きな値も書けるため
const LONGEST: f64 = 86400.0;

impl Timing {
    fn capped(self) -> Timing {
        Timing {
            dwell_s: self.dwell_s.min(LONGEST),
            gap_s: self.gap_s.min(LONGEST),
            wait_s: self.wait_s.min(LONGEST),
        }
    }
}

/// サイトごとのタイミングの上書き（書いた項目だけ）
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TimingPatch {
    pub dwell_s: Option<f64>,
    pub gap_s: Option<f64>,
    pub wait_s: Option<f64>,
}

/// タイミングの設定（設定のフォルダの [`TIMING_FILE`]）:
/// `{"default": {"dwell_s": 1.5, "gap_s": 5, "wait_s": 20}, "sites": {"edmundoptics.com": {"gap_s": 10}}}`。
/// サイトはホスト名（そのサブドメインにも当たる、長い名前が先）。書かない項目は default、default も書かなければ組込みの値
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Timings {
    pub default: Timing,
    pub sites: std::collections::BTreeMap<String, TimingPatch>,
}

/// メーカーの補足のカタログのファイルの名前（拡張子なし）
pub fn supplement_name(vendor: &str) -> String {
    let ok = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    let safe: String = (vendor.chars())
        .map(|c| if ok(c) { c } else { '_' })
        .collect();
    match safe.is_empty() {
        true => "vendor".into(),
        false => safe,
    }
}

/// タイミングの設定のファイルの名前（設定のフォルダ）
pub const TIMING_FILE: &str = "catalog-fill-timing.json";

/// URL のホスト名（小文字）
fn url_host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or(host);
    host.split(':').next().unwrap_or("").to_ascii_lowercase()
}

impl Timings {
    /// 設定の文字から。読めない・負の値は誤り
    pub fn parse(text: &str) -> Result<Timings, String> {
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

    /// サイト（品ページの URL のホスト）の名前と、そのタイミング（どれも 1 日まで）。設定に無いサイトはホスト名で default
    pub fn for_url(&self, url: &str) -> (String, Timing) {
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
                }
                .capped(),
            ),
            None => (host, d.capped()),
        }
    }
}

/// ページの読み取りから、足りない値がすべて一通りに決まるなら catalog_fill の値（厚さ・径）。
/// 同じ値の欄に違う値が並ぶ・決められない欄だけ・ありえない大きさなら None（窓に出してユーザーが決める）
fn sure_values(missing: &[String], r: &PageRead) -> Option<(Option<f64>, Option<Value>)> {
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
                let v = r.glass_diameter()?.clone();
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

/// 保存する値（serve の `catalog_fill` に渡す）
#[derive(Debug, Clone, PartialEq)]
pub struct Values {
    pub thickness: Option<f64>,
    pub diameter: Option<Value>,
    pub from: FillFrom,
    /// 一緒に保存する枠と、光が枠の z の大きい端から入るか
    pub frame: Option<(MechSpec, bool)>,
    /// 保存のときに突き合わせてメモに残す仕様表の値と、ガラスの径が見えている径か
    pub spec: Option<(SpecValues, bool)>,
}

impl Values {
    /// 品 `r` をこの値で補って `out` に保存する `catalog_fill` の params（元のカタログが分からない品は None）
    pub fn request(self, r: &LensRow, out: &std::path::Path) -> Option<Value> {
        let (frame, frame_reversed) = self.frame.map_or((None, false), |(f, rev)| (Some(f), rev));
        let (spec, glass_visible) =
            (self.spec).map_or((None, false), |(sv, seen)| (Some(sv.to_value()), seen));
        Some(json!({
            "catalog": r.source.as_deref()?,
            "item": r.part,
            "out": out.display().to_string(),
            "from": self.from.key(),
            "thickness": self.thickness,
            "diameter": self.diameter,
            "frame": frame,
            "frame_reversed": frame_reversed,
            "spec": spec,
            "glass_visible": glass_visible,
        }))
    }

    /// ページの文字から、足りない値 missing がすべて一通りに決まるときの値。枠付きの品は、仕様表の枠の厚さ・外径・
    /// 有効径から簡単な枠も
    pub fn of_page(missing: &[String], text: &str) -> Option<Values> {
        let r = read_page(text);
        let (thickness, diameter) = sure_values(missing, &r)?;
        let frame = page_frame(&r, thickness, diameter.as_ref().and_then(Value::as_f64));
        Some(Values {
            thickness,
            diameter,
            from: FillFrom::Page,
            frame: frame.map(|f| (f, false)),
            spec: None,
        })
    }
}

/// 補う窓の欄と、読んだ仕様表・測った STEP
#[derive(Debug, Clone)]
pub struct Draft {
    row: LensRow,
    pub thickness: String,
    pub diameter: String,
    /// 欄の値の出どころ
    pub from: FillFrom,
    /// 仕様表の読み取り（ページの URL と結果）
    pub read: Option<(String, PageRead)>,
    /// 測った STEP（ファイルと結果）
    pub step: Option<(String, Result<StepSize, String>)>,
    /// 測るよう頼む STEP のファイル（serve の `catalog_step`）
    step_call: Option<String>,
    /// 前に測った STEP から欄に入れた厚さと径（次の STEP を測ったら入れ替える）
    by_step: [Option<String>; 2],
    /// 返事を待っている STEP のファイル（ほかのファイルの返事は捨てる）
    pub step_wait: Option<String>,
    /// STEP で分けた枠
    step_frame: Option<MechSpec>,
    /// 枠の寸法のあった仕様表（枠は欄の値から [`Draft::frame`] が作る）
    mount_page: Option<PageRead>,
    /// 枠も保存する
    pub keep_frame: bool,
    /// 光は枠の z の大きい端から入る
    pub frame_reversed: bool,
}

/// STEP のファイル file を測る `catalog_step` の params
pub fn step_params(file: &str) -> Value {
    json!({ "files": [file] })
}

/// STEP で分けた寸法と仕様表の値の突き合わせ
#[derive(Debug, Clone, PartialEq)]
pub struct Compared {
    pub rows: Vec<SpecCmp>,
    /// STEP がガラスと枠を 1 つの立体で描いているとき（ガラスの径は見えている径）の、仕様表のガラスの径
    pub glass_diameter: Option<f64>,
}

impl Draft {
    /// 未完の品 row の欄。分かっている値は入れておく
    pub fn new(row: LensRow) -> Draft {
        let text = |k: &str| row.raw["specs"].get(k).map(value_text).unwrap_or_default();
        Draft {
            thickness: text("thickness"),
            diameter: text("diameter"),
            from: FillFrom::Manual,
            read: None,
            step: None,
            step_call: None,
            by_step: [None, None],
            step_wait: None,
            step_frame: None,
            mount_page: None,
            keep_frame: true,
            frame_reversed: false,
            row,
        }
    }

    pub fn row(&self) -> &LensRow {
        &self.row
    }

    /// 足りない値 name（`thickness`・`diameter`）の欄を出すか
    pub fn asks(&self, name: &str) -> bool {
        self.row.missing().iter().any(|m| m == name)
    }

    /// ページの文字を読んで、空の欄に入れる
    pub fn take_page(&mut self, url: String, text: &str) {
        let r = read_page(text);
        self.fill_page(&r, true);
        if page_frame(&r, None, None).is_some() {
            self.mount_page = Some(r.clone());
        }
        self.read = Some((url, r));
    }

    /// 仕様表の値を空の欄に入れる。`again` なら、前に仕様表から入れた値も入れ替える
    fn fill_page(&mut self, r: &PageRead, again: bool) {
        let over = again && self.from == FillFrom::Page;
        let mut filled = false;
        if self.thickness.trim().is_empty() || over {
            if let Some(t) = r.thickness {
                self.thickness = fmt_num(t);
                filled = true;
            }
        }
        if self.diameter.trim().is_empty() || over {
            if let Some(d) = r.glass_diameter() {
                self.diameter = value_text(d);
                filled = true;
            }
        }
        if filled && self.from != FillFrom::Step {
            self.from = FillFrom::Page;
        }
    }

    /// 前の STEP から入れた値と枠を外す（打ち替えた値は残す）
    fn drop_step(&mut self) {
        let [t, d] = std::mem::take(&mut self.by_step);
        for (field, was) in [(&mut self.thickness, t), (&mut self.diameter, d)] {
            if was.is_some_and(|w| w == *field) {
                field.clear();
            }
        }
        if self.step_frame.take().is_some() {
            self.frame_reversed = false;
        }
        if self.from == FillFrom::Step {
            self.from = FillFrom::Manual;
        }
    }

    /// STEP を測るよう頼む（[`Draft::take_step_call`]。結果は [`Draft::stepped`]）
    pub fn take_step(&mut self, file: String) {
        let ext = std::path::Path::new(&file)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if ext == "step" || ext == "stp" {
            self.step_call = Some(file.clone());
            self.step_wait = Some(file);
            self.step = None;
        } else {
            self.step = Some((file, Err(tr("Not a STEP file (.step, .stp)").to_string())));
        }
    }

    /// `catalog_step` で測るよう頼む STEP のファイル（毎フレーム呼ぶ。params は [`step_params`]）
    pub fn take_step_call(&mut self) -> Option<String> {
        self.step_call.take()
    }

    /// ファイル file の `catalog_step` の結果: 前の STEP の値を外し、測った値を空の欄に入れる。STEP から決まらない分は、読んである仕様表から
    pub fn stepped(&mut self, file: &str, r: Result<&Value, &str>) {
        if self.step_wait.as_deref() != Some(file) {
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
        self.drop_step();
        if let Ok(s) = &res {
            self.step_frame.clone_from(&s.frame);
            if self.asks("thickness") && self.thickness.trim().is_empty() {
                self.thickness = fmt_num(s.thickness);
                self.by_step[0] = Some(self.thickness.clone());
                self.from = FillFrom::Step;
            }
            if self.asks("diameter") && self.diameter.trim().is_empty() {
                self.diameter = value_text(&s.diameter);
                self.by_step[1] = Some(self.diameter.clone());
                self.from = FillFrom::Step;
            }
        }
        if let Some((url, page)) = self.read.take() {
            self.fill_page(&page, false);
            self.read = Some((url, page));
        }
        self.step = Some((file.to_string(), res));
    }

    /// 突き合わせる仕様表の値（読んだページが先、無い値は品の specs）
    fn spec_values(&self) -> SpecValues {
        let specs = self.row.raw["specs"]
            .as_object()
            .cloned()
            .unwrap_or_default();
        SpecValues::of(&specs, self.read.as_ref().map(|(_, p)| p))
    }

    /// STEP で分けた寸法と仕様表の値の突き合わせ（測っていない・比べる値が無ければ None）
    pub fn compare(&self) -> Option<Compared> {
        let (_, Ok(s)) = self.step.as_ref()? else {
            return None;
        };
        let sv = self.spec_values();
        let (frame, d) = (s.frame.as_ref(), s.diameter.as_f64());
        let rows = spec_check(Some(s.thickness), d, frame, s.merged, &sv);
        let glass_diameter = (frame.filter(|_| s.merged).zip(d))
            .and_then(|(f, v)| spec_glass_diameter(v, f, &sv).filter(|x| (x - v).abs() > 1e-9));
        (!rows.is_empty() || glass_diameter.is_some()).then_some(Compared {
            rows,
            glass_diameter,
        })
    }

    /// ガラスの厚さを仕様表の値 t に
    pub fn use_spec_thickness(&mut self, t: f64) {
        self.thickness = fmt_num(t);
        self.from = FillFrom::Page;
    }

    /// ガラスの径を仕様表の値 d に（枠に入るガラスの径も合わせる）
    pub fn use_spec_diameter(&mut self, d: f64) {
        self.diameter = fmt_num(d);
        self.from = FillFrom::Page;
        if let Some(h) = self.step_frame.as_mut().and_then(|f| f.holds.as_mut()) {
            h.diameter = d;
        }
    }

    /// 枠付きの品の枠と、その出どころ。STEP で分けた枠が無ければ、仕様表の枠の厚さ・外径・有効径と、欄のガラスの
    /// 厚さ・径から
    pub fn frame(&self) -> Option<(MechSpec, FillFrom)> {
        if let Some(f) = &self.step_frame {
            return Some((f.clone(), FillFrom::Step));
        }
        let r = self.mount_page.as_ref()?;
        let t = parse_thickness(&self.thickness).or(r.thickness);
        let g = parse_diameter(&self.diameter).and_then(|v| v.as_f64());
        Some((page_frame(r, t, g)?, FillFrom::Page))
    }

    /// 保存する値（足りない値の欄がまだ埋まっていなければ None）
    pub fn values(&self) -> Option<Values> {
        let thickness = parse_thickness(&self.thickness);
        let diameter = parse_diameter(&self.diameter);
        let ok = self.row.missing().iter().all(|m| match m.as_str() {
            "thickness" => thickness.is_some(),
            "diameter" => diameter.is_some(),
            _ => false,
        });
        // STEP で測った値は、保存の時に仕様表と突き合わせてメモに残す
        let spec = (self.step.as_ref()).and_then(|(_, s)| s.as_ref().ok());
        let spec = spec.map(|s| {
            // 仕様の径にしたガラスは見えている径でない
            let d = diameter.as_ref().and_then(Value::as_f64);
            (self.spec_values(), s.merged && d == s.diameter.as_f64())
        });
        ok.then_some(Values {
            thickness,
            diameter,
            from: self.from,
            frame: (self.frame())
                .filter(|_| self.keep_frame)
                .map(|(f, _)| (f, self.frame_reversed)),
            spec,
        })
    }

    /// 欄の値の出どころ
    pub fn from_text(&self) -> &'static str {
        match self.from {
            FillFrom::Page => tr("Values: from the spec table"),
            FillFrom::Step => tr("Values: from STEP"),
            FillFrom::Manual => tr("Values: entered"),
        }
    }

    /// 仕様表の読めた欄（1 行ずつ）
    pub fn read_lines(&self) -> Vec<String> {
        let found = self.read.iter().flat_map(|(_, r)| &r.found);
        found
            .map(|f| {
                let v = f.value.as_ref().map_or(tr("(ambiguous)").to_string(), |v| {
                    format!("{} mm", value_text(v))
                });
                format!("{}: {}  →  {v}", f.label, f.raw)
            })
            .collect()
    }

    /// 枠の 1 行
    pub fn frame_text(&self) -> Option<String> {
        let (f, from) = self.frame()?;
        let clear = (f.bores.iter())
            .map(|b| b.diameter)
            .fold(f64::INFINITY, f64::min);
        Some(trf(
            "Length {} mm, outer diameter {} mm, smallest bore {} mm, glass front {} mm from the mount end ({})",
            &[
                &fmt_num(f.length),
                &fmt_num(f.outer_diameter),
                &fmt_num(clear),
                &fmt_num(f.holds.map_or(0.0, |h| h.seat_z)),
                &if from == FillFrom::Step {
                    tr("from the STEP")
                } else {
                    tr("from the spec table; the glass is assumed centered")
                },
            ],
        ))
    }
}
