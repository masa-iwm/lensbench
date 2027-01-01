//! 解析の図の記述（[`Figure`]）を塗る形の並び [`Prim`] にする。軸・目盛り・線・棒・点・表・凡例と、拡大した見え方、
//! カーソルの値、グラフの操作（[`navigate`](Plot::navigate)）。色の図の画素は [`Plot::pixels`] で作り、置く場所だけを
//! [`Img`] で返す（画像にして置くのはツールキットの側）。

use std::collections::{BTreeMap, BTreeSet};

use lensbench_analysis::figure::{
    Axis, Colormap, Cursor, Figure, Image, Layer, Panel, Series, Stroke, Tone, View,
};
use lensbench_core::i18n::tr;
use lensbench_core::text::fmt_sig;

use crate::color::Rgba;
use crate::geom::{v2, Align, Rect2, V2};
use crate::nav::PanZoom;
use crate::poly::thin;
use crate::prim::{Font, Prim, Text};
use crate::raster::{colorbar, Grid};
use crate::scale::nice_up;

/// 図の見せ方の選び
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Look {
    /// 選んだ見方（視野・周波数・量など）
    pub view: usize,
    /// 色の図を対数で（[`Image::log`] の図だけ）
    pub log: bool,
    /// 波面を干渉縞で（[`Image::fringes`] の図だけ）: OPD にかける数・傾きの縞の数
    pub fringes: Option<[f64; 3]>,
    /// 凡例で隠した系列の名前
    pub hidden: BTreeSet<String>,
    /// 凡例を省かない（紙の図。画面では高さの 1/4 までで残りは数だけ、名前が 1 つなら出さない）
    pub full_legend: bool,
}

/// 色と、図の記述に無い語
#[derive(Clone, Copy)]
pub struct Style<'a> {
    /// 字
    pub ink: Rgba,
    /// 目盛り・軸の名前・枠・参照の線
    pub weak: Rgba,
    /// カーソルの値の下地
    pub back: Rgba,
    /// 番号の色（視野など）と波長 [µm] の色
    pub series: &'a dyn Fn(usize) -> Rgba,
    pub wave: &'a dyn Fn(f64) -> Rgba,
    /// 干渉縞の値の名前（訳した「Intensity」）
    pub intensity: &'a str,
}

/// 描く図（訳した記述・見せ方・色）
#[derive(Clone, Copy)]
pub struct Plot<'a> {
    pub fig: &'a Figure,
    pub look: &'a Look,
    pub style: Style<'a>,
}

/// 拡大したグラフの範囲（グラフの番号 → [x0, x1, y0, y1]）
pub type Zoom = BTreeMap<usize, [f64; 4]>;

/// 置いたグラフ 1 枚
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Graph {
    pub panel: usize,
    /// 枠の中
    pub rect: Rect2,
    /// 目盛りと軸の名前を含めた所
    pub outer: Rect2,
    pub x: [f64; 2],
    pub y: [f64; 2],
}

impl Graph {
    pub fn at(&self, q: [f64; 2]) -> V2 {
        let r = self.rect;
        v2(
            r.left() + ((q[0] - self.x[0]) / (self.x[1] - self.x[0])) as f32 * r.width(),
            r.bottom() - ((q[1] - self.y[0]) / (self.y[1] - self.y[0])) as f32 * r.height(),
        )
    }

    pub fn value(&self, p: V2) -> [f64; 2] {
        let r = self.rect;
        let t = |a: f32, w: f32, v: [f64; 2]| v[0] + (a / w) as f64 * (v[1] - v[0]);
        [
            t(p.x - r.left(), r.width(), self.x),
            t(r.bottom() - p.y, r.height(), self.y),
        ]
    }
}

/// 色の図を置く所: 画素の束の中の `part`（[左, 上, 幅, 高さ]、全体を 1 とする割合）を `rect` に
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Img {
    pub panel: usize,
    pub rect: Rect2,
    pub part: [f32; 4],
}

/// 塗る物（色の図 → 形の順に塗る）
#[derive(Debug, Clone, Default)]
pub struct Drawn {
    pub images: Vec<Img>,
    pub prims: Vec<Prim<'static>>,
    pub graphs: Vec<Graph>,
    /// 凡例の、押すと系列を隠す・戻す所（場所と名前）
    pub toggles: Vec<(Rect2, String)>,
}

/// 字の大きさを測る口
pub type Measure<'a> = &'a mut dyn FnMut(&str, Font) -> V2;

const F: Font = Font::Prop(11.0);
const LINE: f32 = 15.0;
/// グラフ 1 枚の最小の幅と高さ（入らなければ列を減らし、高さはカードの中で送る）
const MIN: V2 = v2(150.0, 120.0);
/// 縦横の縮尺をそろえるグラフの最小の高さ（軸の名前を横に置けるので低くてよい）
const MIN_EQUAL: f32 = 104.0;
const GAP: f32 = 8.0;
/// 色の帯とその値（`3.23e-7` まで）の幅
const BAR: f32 = 66.0;

fn put(
    out: &mut Vec<Prim<'static>>,
    t: impl Into<String>,
    pos: V2,
    align: [Align; 2],
    color: Rgba,
) {
    let t: String = t.into();
    if !t.is_empty() {
        out.push(Prim::Text(Text {
            pos,
            align,
            text: t.into(),
            font: F,
            color,
        }));
    }
}

/// 幅 w に折り返す（空白か、無ければ字の間で。`max` 行を超える分は … にする）
pub fn wrap(t: &str, w: f32, max: usize, m: Measure) -> Vec<String> {
    wrap_in(F, t, w, max, m)
}

/// [`wrap`] を字 font で
pub(crate) fn wrap_in(font: Font, t: &str, w: f32, max: usize, m: Measure) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut rest = t.trim();
    while !rest.is_empty() {
        if m(rest, font).x <= w {
            lines.push(rest.to_owned());
            break;
        }
        // 入る字の数を二分で探す
        let ends: Vec<usize> = rest
            .char_indices()
            .skip(1)
            .map(|c| c.0)
            .chain([rest.len()])
            .collect();
        let last = lines.len() + 1 >= max;
        let fits = |n: usize, m: &mut dyn FnMut(&str, Font) -> V2| {
            let s = &rest[..ends[n]];
            if last {
                m(&format!("{s}…"), font).x <= w
            } else {
                m(s, font).x <= w
            }
        };
        let (mut lo, mut hi) = (0, ends.len());
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if fits(mid, m) {
                lo = mid
            } else {
                hi = mid
            }
        }
        let cut = ends[lo];
        if last {
            lines.push(format!("{}…", rest[..cut].trim_end()));
            break;
        }
        // 切る所の前の空白で折る（次の字が空白ならそこで）
        let at = match rest[cut..].starts_with(' ') {
            true => cut,
            false => rest[..cut].rfind(' ').filter(|i| *i > 0).unwrap_or(cut),
        };
        lines.push(rest[..at].trim_end().to_owned());
        rest = rest[at..].trim_start();
    }
    lines
}

impl Style<'_> {
    fn color(&self, t: Tone, waves: &[f64]) -> Rgba {
        match t {
            Tone::Field(n) => (self.series)(n.saturating_sub(1)),
            Tone::Wave(n) => match n.checked_sub(1).and_then(|i| waves.get(i)) {
                Some(&u) => (self.wave)(u),
                None => (self.series)(n.saturating_sub(1)),
            },
            Tone::Index(i) => (self.series)(i),
            Tone::Ref => self.weak,
            Tone::Ink => self.ink,
        }
    }
}

/// 折れ線を線の種類で
pub fn stroke(pts: Vec<V2>, s: Stroke, c: Rgba, w: f32) -> Prim<'static> {
    match s {
        Stroke::Solid => Prim::Line(pts, c, w),
        Stroke::Dashed => Prim::Dashed(pts, c, w, 6.0, 4.0),
        Stroke::Dotted => Prim::Dashed(pts, c, w, 1.5, 3.0),
        // 一点鎖線は無いので長い破線で
        Stroke::DashDot => Prim::Dashed(pts, c, w, 12.0, 4.0),
    }
}

/// 線分を矩形で切る
fn cut(r: Rect2, a: V2, b: V2) -> Option<[V2; 2]> {
    let d = b - a;
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [
        (-d.x, a.x - r.left()),
        (d.x, r.right() - a.x),
        (-d.y, a.y - r.top()),
        (d.y, r.bottom() - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else if p < 0.0 {
            t0 = t0.max(q / p);
        } else {
            t1 = t1.min(q / p);
        }
    }
    (t0 <= t1).then(|| [a + d * t0, a + d * t1])
}

/// 折れ線を矩形で切った線の並び
fn clip(r: Rect2, pts: &[V2]) -> Vec<Vec<V2>> {
    let mut out: Vec<Vec<V2>> = Vec::new();
    for w in pts.windows(2) {
        let Some([a, b]) = cut(r, w[0], w[1]) else {
            continue;
        };
        match out.last_mut() {
            Some(l) if l.last() == Some(&a) => l.push(b),
            _ => out.push(vec![a, b]),
        }
    }
    out
}

/// 有限な値の範囲（無ければ 0〜1、幅が無ければ少し広げる）
fn span(v: impl Iterator<Item = f64>) -> [f64; 2] {
    let (lo, hi) = v
        .filter(|x| x.is_finite())
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
            (a.min(x), b.max(x))
        });
    if !lo.is_finite() {
        return [0.0, 1.0];
    }
    if hi - lo < 1e-12 {
        let m = if lo.abs() > 1e-12 {
            lo.abs() * 0.1
        } else {
            0.5
        };
        return [lo - m, hi + m];
    }
    [lo, hi]
}

/// 目盛りの間隔（およそ n 個）
fn step([lo, hi]: [f64; 2], n: f32) -> f64 {
    nice_up((hi - lo) / n.max(2.0) as f64).unwrap_or(1.0)
}

fn ticks(r: [f64; 2], st: f64) -> Vec<f64> {
    let first = (r[0] / st - 1e-9).ceil();
    let n = ((r[1] - r[0]) / st).floor() as i64 + 2;
    (0..n.clamp(0, 100))
        .map(|i| (first + i as f64) * st)
        .filter(|v| *v <= r[1] + st * 1e-9)
        .collect()
}

/// 対数の軸（値は log10）の範囲 r の目盛りと、元の値の字（およそ n 個）。広ければ 10 のべき・1 2 5 の並び、1 2 5 が 2 つも
/// 入らないほど狭ければ等間隔の値
fn log_ticks(r: [f64; 2], n: f32) -> Vec<(f64, String)> {
    let inside = |v: &f64| r[0] - 1e-9 <= *v && *v <= r[1] + 1e-9;
    let decades = r[0].floor() as i64..=r[1].ceil() as i64;
    let at = |m: &'static [f64]| {
        let of = decades
            .clone()
            .flat_map(|e| m.iter().map(move |x| e as f64 + x.log10()));
        of.filter(inside).collect::<Vec<f64>>()
    };
    let sets: [&'static [f64]; 2] = [&[1.0, 2.0, 5.0], &[1.0]];
    let fit = sets
        .iter()
        .map(|m| at(m))
        .find(|v| v.len() as f32 <= n.max(2.0) + 1.0);
    let v = match fit {
        Some(v) if v.len() >= 2 => v,
        _ if r[1] - r[0] > 2.0 => {
            let st = step(r, n).ceil();
            ticks(r, st)
        }
        _ => {
            let r = r.map(|v| 10f64.powf(v));
            let v = ticks(r, step(r, n)).into_iter().filter(|v| *v > 0.0);
            v.map(f64::log10).collect()
        }
    };
    let text = |v: f64| {
        let t = fmt_sig(10f64.powf(v), 4);
        match t.split_once('e') {
            Some((m, e)) if m.contains('.') => {
                format!("{}e{e}", m.trim_end_matches('0').trim_end_matches('.'))
            }
            _ => t,
        }
    };
    v.into_iter().map(|v| (v, text(v))).collect()
}

/// 目盛りの数の字（間隔の桁まで。大きすぎる・小さすぎる値は指数で）
fn tick_text(v: f64, st: f64, big: f64) -> String {
    if v.abs() < st * 1e-6 {
        return "0".into();
    }
    if !(1e-3..1e5).contains(&big) {
        let d = (v.abs().log10().floor() - st.log10().floor()).clamp(0.0, 6.0) as usize;
        return format!("{v:.d$e}");
    }
    let d = (-(st.log10() + 1e-9).floor()).max(0.0) as usize;
    format!("{v:.d$}")
}

/// 凡例で隠した系列か
fn is_hidden(s: &Series, hidden: &BTreeSet<String>) -> bool {
    s.legend && !hidden.is_empty() && hidden.contains(&s.name.english())
}

/// 前の結果に合わせて値の軸を広げるのは、今の結果だけの範囲のこの倍まで
const PREV_WIDER: f64 = 3.0;

/// 拡大していないときの範囲 [x0, x1, y0, y1]（隠した系列は数えない）
fn home(p: &Panel, hidden: &BTreeSet<String>) -> [f64; 4] {
    if let Some(i) = p.image.as_ref().filter(|i| i.has_values()) {
        return i.extent;
    }
    // 前の結果は横軸の範囲を広げない（今の結果の範囲で切る）。値の軸は、prev のときだけ数える
    let pts = |k: usize, prev: bool| {
        let on = move |s: &&Series| {
            (s.layer != Layer::Prev || prev && (k == 0) != (p.cursor == Cursor::X))
                && !is_hidden(s, hidden)
        };
        p.series
            .iter()
            .filter(on)
            .flat_map(move |s| s.points.iter().map(move |q| q[k]))
    };
    let bars = |k: usize| {
        let on = |b: &&lensbench_analysis::figure::Bars| !hidden.contains(&b.name.english());
        p.bars.iter().filter(on).flat_map(move |b| {
            let h = b.width / 2.0;
            b.bars.iter().flat_map(move |q| {
                if k == 0 {
                    [q[0] - h, q[0] + h]
                } else {
                    [0.0, q[1]]
                }
            })
        })
    };
    let rules = |vertical: bool| {
        p.rules
            .iter()
            .filter(move |r| r.vertical == vertical)
            .map(|r| r.at)
    };
    let axis = |a: &Axis, k: usize| {
        if let Some([lo, hi]) = a.range.filter(|r| r[1] > r[0]) {
            return [lo, hi];
        }
        let of = |prev: bool| {
            let v = pts(k, prev).chain(bars(k)).chain(rules(k == 0));
            span(v.chain(a.include.iter().copied()))
        };
        // 前の結果に合わせると今の曲線がつぶれるときは、今の結果の範囲にする（前の結果は枠で切れる）
        let (own, all) = (of(false), of(true));
        let drawn = || pts(k, false).filter(|x| *x != 0.0).any(f64::is_finite);
        let r = if all[1] - all[0] > PREV_WIDER * (own[1] - own[0]) && drawn() {
            own
        } else {
            all
        };
        let st = step(r, 5.0);
        // 区切りちょうどの値で一区切り広げない
        [
            (r[0] / st + 1e-9).floor() * st,
            (r[1] / st - 1e-9).ceil() * st,
        ]
    };
    let ([x0, x1], [y0, y1]) = (axis(&p.x, 0), axis(&p.y, 1));
    [x0, x1, y0, y1]
}

/// 列の数（狭ければ減らす。縦横の縮尺をそろえた図だけなら、いちばん大きく見える数）
fn columns(v: &View, w: f32, h: f32) -> usize {
    let graphs = || v.panels.iter().filter(|p| p.table.is_empty());
    let n = match graphs().count() {
        0 => v.panels.len().max(1),
        n => n,
    };
    let fit = ((w + GAP) / (MIN.x + GAP)).floor().max(1.0) as usize;
    if n > 1 && graphs().count() > 0 && graphs().all(|p| p.equal) {
        let side = |c: usize| (w / c as f32).min(h / n.div_ceil(c) as f32 - LINE);
        return (1..=fit.min(n))
            .max_by(|a, b| side(*a).total_cmp(&side(*b)).then(b.cmp(a)))
            .unwrap_or(1);
    }
    v.columns.max(1).min(n).min(fit)
}

/// 図の並べ方: 行ごとのグラフ・表の番号の範囲（1 行に cols 枚まで。グラフと表は同じ行に並べない）
fn rows_of(v: &View, cols: usize) -> Vec<std::ops::Range<usize>> {
    let mut out: Vec<std::ops::Range<usize>> = Vec::new();
    let table = |k: usize| !v.panels[k].table.is_empty();
    for k in 0..v.panels.len() {
        match out.last_mut() {
            Some(r) if r.len() < cols && table(r.start) == table(k) => r.end = k + 1,
            _ => out.push(k..k + 1),
        }
    }
    out
}

fn table_height(p: &Panel) -> f32 {
    LINE * (p.table.len() + usize::from(!p.head.is_empty()) + usize::from(p.title.is_some())) as f32
        + GAP
}

fn min_height(p: &Panel) -> f32 {
    match (p.table.is_empty(), p.equal) {
        (false, _) => table_height(p),
        (true, true) => MIN_EQUAL,
        (true, false) => MIN.y,
    }
}

/// 図の下へ送る n 行の文の高さ。図との間を空ける（カードの下の端に、1 行目の字の上だけが見えない）
fn below_height(n: usize) -> f32 {
    match n {
        0 => 0.0,
        n => GAP + n as f32 * LINE,
    }
}

/// 表だけの見方か（拡大しない）
pub fn is_table(v: &View) -> bool {
    v.panels.iter().all(|p| !p.table.is_empty())
}

impl<'a> Plot<'a> {
    /// 選んだ見方（番号が外なら最初の）
    pub fn view(&self) -> Option<&'a View> {
        self.fig
            .views
            .get(self.look.view)
            .or(self.fig.views.first())
    }

    /// 幅 w・高さ h のカードで、全部を見せるのに要る高さ（h より高ければカードの中で送る）
    pub fn needed(&self, w: f32, h: f32, m: Measure) -> f32 {
        let Some(v) = self.view() else { return h };
        let cols = columns(v, w, h);
        let rows = rows_of(v, cols).into_iter().map(|r| {
            let r = v.panels[r].iter();
            r.map(min_height).fold(0.0, f32::max) + GAP
        });
        let [top, rest] = self.notes(v, w, m);
        let more = rest.len();
        let (top, rest) = (top.len() as f32 * LINE, below_height(more));
        let legend = if self.legend(v).is_empty() { 0.0 } else { LINE };
        let tell = if self.tells_more(more) { LINE } else { 0.0 };
        h.max(rows.sum::<f32>() + top + legend + tell) + rest
    }

    /// 文を n 行図の下へ送るとき、続きがあることを図の下に書くか（紙には全部が出るので書かない）
    fn tells_more(&self, n: usize) -> bool {
        n > 0 && !self.look.full_legend
    }

    /// 幅 w に描いて余らない、グラフ 1 枚の高さ（縦横の縮尺をそろえる図は、枠の幅を使い切る高さ。ほかは決まらない）
    fn graph_height(&self, p: &Panel, w: f32) -> f32 {
        if !p.equal {
            return f32::INFINITY;
        }
        let [x0, x1, y0, y1] = home(p, &self.look.hidden);
        let ratio = ((y1 - y0) / (x1 - x0)) as f32;
        let bar = p.image.as_ref().is_some_and(|i| i.rgb.is_empty());
        // 題・縦軸の名前・目盛り・横軸の名前の行
        let words = LINE * (3 + usize::from(p.title.is_some())) as f32 + 5.0;
        let frame = (w - if bar { BAR } else { 8.0 }) * ratio;
        (frame + words).max(min_height(p))
    }

    /// 紙に描くときの高さ: 幅 w で、グラフ 1 枚の高さを graph 以下でそろえ、表と凡例は全部入る高さ
    pub fn page_height(&self, w: f32, graph: f32, m: Measure) -> f32 {
        let Some(v) = self.view() else { return 0.0 };
        let rows = |cols: usize| {
            let cw = (w - GAP * (cols - 1) as f32) / cols as f32;
            let graphs = v.panels.iter().filter(|p| p.table.is_empty());
            let graph = graphs
                .map(|p| self.graph_height(p, cw).min(graph))
                .fold(0.0, f32::max);
            let row = |p: &Panel| match p.table.is_empty() {
                true => graph,
                false => table_height(p),
            };
            let r = rows_of(v, cols)
                .into_iter()
                .map(|r| v.panels[r].iter().map(row));
            r.map(|r| r.fold(0.0, f32::max) + GAP).sum::<f32>()
        };
        // 縦横の縮尺をそろえた図は、描くときに大きく見える列の数に並べ直す
        let cols = v.columns.clamp(1, v.panels.len().max(1));
        let height = rows(columns(v, w, rows(cols)));
        let legend = legend_rows(&self.legend(v), w, m).len() as f32 * LINE;
        let [top, rest] = self.notes(v, w, m);
        let notes = top.len() as f32 * LINE + below_height(rest.len());
        height + legend + notes
    }

    /// 注意の文の行: 図の上に出すものと、図の下へ送るもの。行が多いときは、図が見えるように最初の文だけを上に出す。
    /// その文も長ければ上は 2 行までにし、全文を下に出す
    fn notes(&self, v: &View, w: f32, m: Measure) -> [Vec<String>; 2] {
        const TOP: usize = 3;
        const FIRST: usize = 2;
        let notes = self.fig.notes.iter().chain(&v.notes);
        let lines: Vec<Vec<String>> = notes
            .map(|n| wrap(&n.english(), w, usize::MAX, m))
            .collect();
        let many = lines.iter().map(Vec::len).sum::<usize>() > TOP;
        let graphs = v.panels.iter().any(|p| p.table.is_empty());
        if !(many && graphs) {
            return [lines.concat(), Vec::new()];
        }
        if lines[0].len() > FIRST {
            let first = self.fig.notes.iter().chain(&v.notes).next();
            let first = first.map(|n| wrap(&n.english(), w, FIRST, m));
            return [first.unwrap_or_default(), lines.concat()];
        }
        [lines[0].clone(), lines[1..].concat()]
    }
}

/// 凡例を幅 w に折り返した行（項目と左端）
fn legend_rows<'e>(es: &'e [Entry], w: f32, m: Measure) -> Vec<Vec<(&'e Entry, f32)>> {
    let mut rows: Vec<Vec<(&Entry, f32)>> = Vec::new();
    let mut x = 0.0;
    for e in es {
        let need = 24.0 + m(&e.label, F).x + 12.0;
        if rows.is_empty() || x + need > w && x > 0.0 {
            rows.push(Vec::new());
            x = 0.0;
        }
        rows.last_mut().expect("a row").push((e, x));
        x += need;
    }
    rows
}

struct Entry {
    color: Rgba,
    stroke: Option<Stroke>,
    /// 比べる相手の点の印
    cross: bool,
    label: String,
    /// 系列の名前（押すと隠せる。見方が持つ凡例は意味の色の説明なので隠せない）
    series: bool,
    off: bool,
}

impl Plot<'_> {
    /// 図の下の凡例（見方の凡例、無ければグラフの系列の名前を重ねずに集めたもの）
    fn legend(&self, v: &View) -> Vec<Entry> {
        let (st, waves) = (&self.style, &self.fig.wavelengths);
        if !v.key.is_empty() {
            return v
                .key
                .iter()
                .map(|k| Entry {
                    color: k.tone.map_or(st.weak, |t| st.color(t, waves)),
                    stroke: k.stroke,
                    cross: k.cross,
                    label: k.label.english(),
                    series: false,
                    off: false,
                })
                .collect();
        }
        let mut out: Vec<Entry> = Vec::new();
        for p in v.panels.iter().filter(|p| p.legend) {
            let lines = p
                .series
                .iter()
                .filter(|s| s.legend && s.layer != Layer::Prev && !s.points.is_empty());
            let lines = lines.map(|s| {
                let cross = s.dots && s.layer == Layer::Other;
                let stroke = (!s.dots).then_some(s.stroke);
                (s.tone, stroke, cross, s.name.english())
            });
            let bars = p.bars.iter();
            let bars = bars.map(|b| (b.tone, None, false, b.name.english()));
            for (t, stroke, cross, label) in lines.chain(bars) {
                if !label.is_empty() && !out.iter().any(|e| e.label == label) {
                    let off = self.look.hidden.contains(&label);
                    let color = st.color(t, waves).fade(if off { 0.35 } else { 1.0 });
                    out.push(Entry {
                        color,
                        stroke,
                        cross,
                        label,
                        series: true,
                        off,
                    });
                }
            }
        }
        // 名前 1 つだけの凡例は、軸の名前と同じことを言うだけ（紙では、どの視野の図かなどが分かるように出す）
        let prev = self.legend_prev(v);
        if out.len() == 1 && prev.is_none() && !self.look.full_legend {
            return Vec::new();
        }
        out.extend(prev);
        out
    }

    /// 重ねた前の結果の凡例（線の色は今の線と同じなので、線の種類だけで見せる）
    fn legend_prev(&self, v: &View) -> Option<Entry> {
        let mut all = v.panels.iter().flat_map(|p| &p.series);
        let s = all.find(|s| s.layer == Layer::Prev && s.legend && !s.points.is_empty())?;
        let label = s.name.english();
        let off = self.look.hidden.contains(&label);
        Some(Entry {
            color: self.style.weak.fade(if off { 0.35 } else { 1.0 }),
            stroke: (!s.dots).then_some(s.stroke),
            cross: false,
            label,
            series: true,
            off,
        })
    }

    /// 凡例を下から置く（高さの 1/4 まで。低くても 3 行）。使った高さ
    fn put_legend(&self, d: &mut Drawn, es: &[Entry], size: V2, m: Measure) -> f32 {
        let most = match self.look.full_legend {
            true => usize::MAX,
            false => ((size.y / 4.0 / LINE) as usize).max(3),
        };
        let (st, out) = (&self.style, &mut d.prims);
        let rows = legend_rows(es, size.x, m);
        let shown = rows.len().min(most);
        let hidden: usize = rows[shown..].iter().map(Vec::len).sum();
        let h = if es.is_empty() {
            0.0
        } else {
            shown as f32 * LINE + 2.0
        };
        for (k, row) in rows[..shown].iter().enumerate() {
            let y = size.y - h + (k as f32 + 0.5) * LINE;
            for (e, x) in row {
                match e.stroke {
                    Some(s) => out.push(stroke(vec![v2(*x, y), v2(x + 20.0, y)], s, e.color, 1.6)),
                    None if e.cross => out.extend(cross(v2(x + 10.0, y), 3.5, e.color)),
                    None => out.push(Prim::Fill(
                        Rect2::from_center_size(v2(x + 10.0, y), v2(9.0, 9.0)),
                        e.color,
                    )),
                }
                let room = size.x - x - 24.0;
                let label = wrap(&e.label, room, 1, m).pop().unwrap_or_default();
                let w = m(&label, F).x;
                put(
                    out,
                    label,
                    v2(x + 24.0, y),
                    [Align::Min, Align::Center],
                    if e.off { st.weak.fade(0.6) } else { st.ink },
                );
                if e.series {
                    let r = Rect2::from_min_size(v2(*x, y - LINE / 2.0), v2(28.0 + w, LINE));
                    d.toggles.push((r, e.label.clone()));
                }
            }
        }
        if hidden > 0 {
            put(
                out,
                format!("+{hidden}"),
                v2(size.x, size.y - 0.5 * LINE),
                [Align::Max, Align::Center],
                st.weak,
            );
        }
        h
    }

    /// 図を大きさ size に描く
    pub fn draw(&self, zoom: &Zoom, size: V2, m: Measure) -> Drawn {
        let st = &self.style;
        let mut d = Drawn::default();
        let Some(v) = self.view().filter(|_| size.x > 40.0 && size.y > 40.0) else {
            return d;
        };
        let weak = st.weak;
        let mut top = 0.0;
        let [above, below] = self.notes(v, size.x, m);
        let mut note = |l: String, y: f32| {
            let left = [Align::Min, Align::Min];
            put(&mut d.prims, l, v2(0.0, y), left, weak);
        };
        for l in above {
            note(l, top);
            top += LINE;
        }
        // 下へ送る文の分を除いた所に図を置く
        let more = below.len();
        let mut size = v2(size.x, size.y - below_height(more));
        for (i, l) in below.into_iter().enumerate() {
            note(l, size.y + GAP + i as f32 * LINE);
        }
        if self.tells_more(more) {
            // 送らないと見えない文があることを、見える所に
            size.y -= LINE;
            let t = tr(&format!("▼ Scroll down for {more} more lines"));
            note(wrap(&t, size.x, 1, m).concat(), size.y);
        }
        let es = self.legend(v);
        let bottom = self.put_legend(&mut d, &es, size, m);
        let room = v2(size.x, (size.y - top - bottom).max(0.0));
        let cols = columns(v, room.x, room.y);
        let cw = (room.x - GAP * (cols - 1) as f32) / cols as f32;
        // 表の行は中身の高さ、残りをグラフの行が分ける
        let fixed = |r: &[Panel]| r.iter().all(|p| !p.table.is_empty());
        let rows = rows_of(v, cols);
        let hs: Vec<Option<f32>> = rows
            .iter()
            .map(|r| &v.panels[r.clone()])
            .map(|r| fixed(r).then(|| r.iter().map(table_height).fold(0.0, f32::max)))
            .collect();
        let used: f32 = hs.iter().flatten().sum::<f32>() + GAP * hs.len().saturating_sub(1) as f32;
        // 横軸の名前をいちばん下にだけ出すときは、その 1 行を除いて同じ高さに分ける
        let shared = hs.len() > 1
            && v.panels
                .iter()
                .all(|p| p.table.is_empty() && p.x.label == v.panels[0].x.label);
        let tail = if shared && !v.panels[0].x.label.english().is_empty() {
            LINE
        } else {
            0.0
        };
        let share = (room.y - used - tail).max(0.0)
            / hs.iter().filter(|h| h.is_none()).count().max(1) as f32;
        let mut y = top;
        for (r, at) in rows.iter().enumerate() {
            let row = &v.panels[at.clone()];
            let h = hs[r].unwrap_or(share) + if r + 1 == hs.len() { tail } else { 0.0 };
            // 同じ行の題の行数をそろえる
            let titles: Vec<Vec<String>> = row.iter().map(|p| title(p, cw, m)).collect();
            let lines = titles.iter().map(Vec::len).max().unwrap_or(0) as f32;
            for (k, (p, t)) in row.iter().zip(titles).enumerate() {
                let cell = Rect2::from_min_size(v2(k as f32 * (cw + GAP), y), v2(cw, h));
                for (i, l) in t.into_iter().enumerate() {
                    put(
                        &mut d.prims,
                        l,
                        cell.min + v2(0.0, i as f32 * LINE),
                        [Align::Min, Align::Min],
                        st.ink,
                    );
                }
                let body = Rect2::from_min_max(cell.min + v2(0.0, lines * LINE), cell.max);
                if p.table.is_empty() {
                    // 下のグラフと同じ横軸の名前は、下にだけ出す
                    let below = (rows.get(r + 1))
                        .filter(|b| k < b.len())
                        .map(|b| &v.panels[b.start + k])
                        .filter(|q| q.table.is_empty());
                    let named = below.is_none_or(|q| q.x.label != p.x.label);
                    self.graph(&mut d, p, (at.start + k, body), (zoom, named), m);
                } else {
                    self.table(&mut d.prims, p, body, m);
                }
            }
            y += h + GAP;
        }
        d
    }
}

/// グラフの題（「視野 · 値」は入らなければ「·」で 2 行に）
fn title(p: &Panel, w: f32, m: Measure) -> Vec<String> {
    let Some(t) = p
        .title
        .as_ref()
        .map(|t| t.english())
        .filter(|t| !t.is_empty())
    else {
        return Vec::new();
    };
    if m(&t, F).x <= w {
        return vec![t];
    }
    match t.split_once(" · ") {
        Some((a, b)) => [a, b]
            .iter()
            .filter_map(|s| wrap(s, w, 1, m).pop())
            .collect(),
        None => wrap(&t, w, 2, m),
    }
}

impl Plot<'_> {
    fn table(&self, out: &mut Vec<Prim<'static>>, p: &Panel, r: Rect2, m: Measure) {
        let head =
            (!p.head.is_empty()).then(|| p.head.iter().map(|h| h.english()).collect::<Vec<_>>());
        let rows = p.table.iter().map(|r| {
            [&r.label, &r.value]
                .into_iter()
                .chain(&r.more)
                .map(|t| t.english())
                .collect::<Vec<_>>()
        });
        let rows: Vec<Vec<String>> = head.into_iter().chain(rows).collect();
        let n = rows.iter().map(Vec::len).max().unwrap_or(0);
        let mut x = r.left();
        for c in 0..n {
            let want = rows
                .iter()
                .filter_map(|r| r.get(c))
                .map(|t| m(t, F).x)
                .fold(0.0, f32::max);
            // 最後の列のほかは、残りの幅の半分まで
            let left = r.right() - x;
            if left < 12.0 {
                break;
            }
            let w = if c + 1 < n {
                want.min(left * 0.6)
            } else {
                left
            };
            for (i, t) in rows
                .iter()
                .enumerate()
                .filter_map(|(i, r)| r.get(c).map(|t| (i, t)))
            {
                let t = wrap(t, w, 1, m).pop().unwrap_or_default();
                let c = if i == 0 && !p.head.is_empty() {
                    self.style.weak
                } else {
                    self.style.ink
                };
                put(
                    out,
                    t,
                    v2(x, r.top() + i as f32 * LINE),
                    [Align::Min, Align::Min],
                    c,
                );
            }
            x += w + 14.0;
        }
    }

    /// グラフ 1 枚。named は横軸の名前を出すか
    fn graph(
        &self,
        d: &mut Drawn,
        p: &Panel,
        (k, cell): (usize, Rect2),
        (zoom, named): (&Zoom, bool),
        m: Measure,
    ) {
        let (weak, waves) = (self.style.weak, &self.fig.wavelengths);
        let im = p.image.as_ref().filter(|i| i.has_values());
        let bar = im.is_some_and(|i| i.rgb.is_empty());
        let all = home(p, &self.look.hidden);
        let [x0, x1, y0, y1] = zoom.get(&k).copied().unwrap_or(all);
        let (xr, yr) = ([x0, x1], [y0, y1]);
        let big = |r: [f64; 2]| r[0].abs().max(r[1].abs());
        // 縦軸の名前は枠の上、横軸の名前は目盛りの下
        let (mut xl, yl) = (p.x.label.english(), p.y.label.english());
        if !named {
            xl.clear();
        }
        let below = LINE + if xl.is_empty() { 0.0 } else { LINE };
        let name = m(&yl, F).x;
        // 枠の上を above 空けたときの、縦軸の目盛り・その幅・枠
        let mut place = |above: f32| {
            let most = ((cell.height() - above - below) / 28.0).min(6.0);
            let ys = step(yr, most);
            let y_ticks: Vec<(f64, String)> = match p.y.ticks.is_empty() {
                true if p.y.log => log_ticks(yr, most),
                true => ticks(yr, ys)
                    .into_iter()
                    .map(|v| (v, tick_text(v, ys, big(yr))))
                    .collect(),
                false => (p.y.ticks.iter())
                    .map(|t| (t.at, t.label.english()))
                    .collect(),
            };
            let left = y_ticks
                .iter()
                .map(|t| m(&t.1, F).x)
                .fold(0.0, f32::max)
                .min(cell.width() * 0.4)
                + 6.0;
            let room = Rect2::from_min_max(
                cell.min + v2(left, above),
                cell.max - v2(if bar { BAR } else { 8.0 }, below),
            );
            if room.width() < 24.0 || room.height() < 24.0 {
                return None;
            }
            // 縦横の縮尺をそろえる図は、枠を図の縦横比に縮める（拡大しても枠は同じ）
            let r = if p.equal {
                let (w, h) = ((all[1] - all[0]) as f32, (all[3] - all[2]) as f32);
                let s = (room.width() / w).min(room.height() / h);
                let at = v2(room.center().x - w * s / 2.0, room.top());
                Rect2::from_min_size(at, v2(w * s, h * s))
            } else {
                room
            };
            Some((y_ticks, left, r))
        };
        // 縦軸の名前は枠の上に。縮尺をそろえる図で枠の左が空けば、目盛りの字の左に置いて枠を大きくする
        let beside = (p.equal && !bar && !yl.is_empty())
            .then(|| place(5.0))
            .flatten();
        let beside = beside.filter(|(_, left, r)| r.left() - left > cell.left() + name);
        let side = beside.is_some();
        let above = if yl.is_empty() || side {
            5.0
        } else {
            LINE + 5.0
        };
        let Some((y_ticks, _, r)) = beside.or_else(|| place(above)) else {
            return;
        };
        let g = Graph {
            panel: k,
            rect: r,
            outer: cell,
            x: xr,
            y: yr,
        };
        d.graphs.push(g);
        let out = &mut d.prims;
        let grid = weak.fade(0.25);
        let most = (r.width() / 56.0).min(6.0);
        let xs = step(xr, most);
        let x_ticks: Vec<(f64, String)> = match p.x.ticks.is_empty() {
            true if p.x.log => log_ticks(xr, most),
            true => ticks(xr, xs)
                .into_iter()
                .map(|v| (v, tick_text(v, xs, big(xr))))
                .collect(),
            false => {
                p.x.ticks
                    .iter()
                    .map(|t| (t.at, t.label.english()))
                    .collect()
            }
        };
        let mut free = f32::NEG_INFINITY;
        for (v, t) in x_ticks.into_iter().filter(|t| x0 <= t.0 && t.0 <= x1) {
            let x = g.at([v, y0]).x;
            if im.is_none() {
                out.push(Prim::Seg([v2(x, r.top()), v2(x, r.bottom())], grid, 1.0));
            }
            // 前の字に重なる目盛りの字は出さない
            let w = m(&t, F).x;
            if x - w / 2.0 > free {
                let at = x.min(cell.right() - w / 2.0);
                put(
                    out,
                    t,
                    v2(at, r.bottom() + 2.0),
                    [Align::Center, Align::Min],
                    weak,
                );
                free = x + w / 2.0 + 4.0;
            }
        }
        let mut free = f32::INFINITY;
        for (v, t) in y_ticks.into_iter().filter(|t| y0 <= t.0 && t.0 <= y1) {
            let y = g.at([x0, v]).y;
            if im.is_none() {
                out.push(Prim::Seg([v2(r.left(), y), v2(r.right(), y)], grid, 1.0));
            }
            if y + 6.0 < free {
                put(
                    out,
                    t,
                    v2(r.left() - 4.0, y),
                    [Align::Max, Align::Center],
                    weak,
                );
                free = y - 7.0;
            }
        }
        let one = |t: &str, w: f32, m: Measure| wrap(t, w, 1, m).pop().unwrap_or_default();
        let yl = one(&yl, cell.width(), m);
        put(
            out,
            yl,
            v2(cell.left(), r.top() - if side { 6.0 } else { above }),
            [Align::Min, Align::Min],
            weak,
        );
        let xl = one(&xl, cell.width(), m);
        let half = m(&xl, F).x / 2.0;
        let cx = r
            .center()
            .x
            .min(cell.right() - half)
            .max(cell.left() + half);
        put(
            out,
            xl,
            v2(cx, r.bottom() + LINE),
            [Align::Center, Align::Min],
            weak,
        );

        if let Some(i) = im {
            let [a, b, c, e] = i.extent;
            // 図の範囲と見えている範囲の重なり
            let (l, rr) = (x0.max(a), x1.min(b));
            let (bt, tp) = (y0.max(c), y1.min(e));
            if rr > l && tp > bt {
                let part = [
                    (l - a) / (b - a),
                    (e - tp) / (e - c),
                    (rr - l) / (b - a),
                    (tp - bt) / (e - c),
                ];
                d.images.push(Img {
                    panel: k,
                    rect: Rect2::from_two_pos(g.at([l, tp]), g.at([rr, bt])),
                    part: part.map(|x| x as f32),
                });
            }
            if bar {
                let (map, [lo, hi], name) = self.image_scale(i);
                let b = Rect2::from_min_size(v2(r.right() + 8.0, r.top()), v2(10.0, r.height()));
                // 対数・縞に見せ替えたときは、その色の表のまま
                let own = map == i.colors && [lo, hi] == i.range;
                out.extend(colorbar(b, |t| if own { i.shade(t) } else { map.rgb(t) }));
                for (v, y, al) in [(hi, b.top(), Align::Min), (lo, b.bottom(), Align::Max)] {
                    put(
                        out,
                        fmt_sig(v, 3),
                        v2(b.right() + 3.0, y),
                        [Align::Min, al],
                        weak,
                    );
                }
                let w = cell.right() - cell.center().x - 8.0;
                put(
                    out,
                    one(&name, w, m),
                    v2(cell.right(), r.top() - above),
                    [Align::Max, Align::Min],
                    weak,
                );
            }
        }
        for b in p
            .bars
            .iter()
            .filter(|b| !self.look.hidden.contains(&b.name.english()))
        {
            let c = self.style.color(b.tone, waves);
            for q in b
                .bars
                .iter()
                .filter(|q| q[0].is_finite() && q[1].is_finite())
            {
                let bar = Rect2::from_two_pos(
                    g.at([q[0] - b.width / 2.0, 0.0]),
                    g.at([q[0] + b.width / 2.0, q[1]]),
                );
                let bar = bar.intersect(r);
                if bar.is_positive() {
                    out.push(Prim::Fill(bar, c));
                }
            }
        }
        for q in &p.rules {
            let ends = if q.vertical {
                [[q.at, y0], [q.at, y1]]
            } else {
                [[x0, q.at], [x1, q.at]]
            };
            if let Some(s) = cut(r, g.at(ends[0]), g.at(ends[1])) {
                out.push(stroke(
                    s.to_vec(),
                    q.stroke,
                    self.style.color(q.tone, waves),
                    0.8,
                ));
            }
        }
        // 前の結果は、今の結果の横軸の範囲で切る
        let last = p
            .series
            .iter()
            .filter(|s| s.layer != Layer::Prev)
            .flat_map(|s| s.points.iter().map(|q| q[0]));
        let last = last
            .filter(|x| x.is_finite())
            .fold(f64::NEG_INFINITY, f64::max)
            * (1.0 + 1e-9);
        for s in p.series.iter().filter(|s| !is_hidden(s, &self.look.hidden)) {
            let end = if s.layer == Layer::Prev && p.cursor == Cursor::X {
                last
            } else {
                f64::INFINITY
            };
            series(out, s, &g, self.style.color(s.tone, waves), end);
        }
        let e = r;
        let edge = [
            e.min,
            v2(e.right(), e.top()),
            e.max,
            v2(e.left(), e.bottom()),
            e.min,
        ];
        out.push(Prim::Line(edge.to_vec(), weak.fade(0.6), 1.0));
    }
}

/// × の印（中心と、腕の縦横の長さ）
fn cross(c: V2, r: f32, color: Rgba) -> [Prim<'static>; 2] {
    let arm = |s: f32| {
        let ends = vec![v2(c.x - r, c.y - s * r), v2(c.x + r, c.y + s * r)];
        Prim::Line(ends, color, 1.0)
    };
    [arm(1.0), arm(-1.0)]
}

/// 系列 1 本（横軸の値が end までの点だけ）
fn series(out: &mut Vec<Prim<'static>>, s: &Series, g: &Graph, c: Rgba, end: f64) {
    let r = g.rect;
    if s.dots {
        let c = if s.layer == Layer::Prev {
            c.fade(0.35)
        } else {
            c
        };
        // 点の雲は小さい四角で（円より速い）、少ない点は円の印で。比べる相手の点は × で
        let cloud = s.points.len() > 50;
        let near = r.expand(0.5);
        let other = s.layer == Layer::Other;
        // 小さいグラフでは何千もの点がほぼ同じ所に重なるので、半分の画素の升に 1 つだけ塗る。× は印の大きさの升に 1 つ
        // （重なると形が見えない）
        let fine = if other { 0.2 } else { 2.0 };
        let mut seen = std::collections::HashSet::new();
        for q in s
            .points
            .iter()
            .filter(|q| q[0].is_finite() && q[1].is_finite())
        {
            let p = g.at(*q);
            if !near.contains(p)
                || cloud && !seen.insert(((p.x * fine) as i32, (p.y * fine) as i32))
            {
                continue;
            }
            if other {
                out.extend(cross(p, if cloud { 2.0 } else { 3.5 }, c));
                continue;
            }
            out.push(match cloud {
                true => Prim::Fill(Rect2::from_center_size(p, V2::splat(1.6)), c),
                false => Prim::Dot(p, 3.0, c),
            });
        }
        return;
    }
    let (c, w) = if s.layer == Layer::Prev {
        (c.fade(0.45), 1.0)
    } else {
        (c, 1.5)
    };
    for seg in s.segments() {
        let pts: Vec<V2> = seg
            .iter()
            .filter(|q| q[0] <= end)
            .map(|q| g.at(*q))
            .collect();
        for l in clip(r, &pts) {
            let l = if l.len() > 64 { thin(l, 0.2) } else { l };
            out.push(stroke(l, s.stroke, c, w));
        }
    }
}

/// 値を 4 桁で
fn num4(v: f64) -> String {
    let t = fmt_sig(v, 4);
    // 指数の字は桁が多いので短く
    if t.contains('e') {
        format!("{v:.3e}")
    } else {
        t
    }
}

type Scale = (Colormap, [f64; 2], String);

impl Plot<'_> {
    /// 色の図の色の表・範囲・値の名前（見せ方の選びを当てたもの）
    fn image_scale(&self, i: &Image) -> Scale {
        let look = self.look;
        if i.fringes && look.fringes.is_some() {
            return (Colormap::Gray, [0.0, 1.0], self.style.intensity.to_owned());
        }
        if i.log && look.log {
            let l = i.to_log();
            return (l.colors, l.range, l.value.english());
        }
        (i.colors, i.range, i.value.english())
    }

    /// 色の図の画素（幅・高さ・premultiply していない RGBA。行 0 が上）
    pub fn pixels(&self, i: &Image) -> (usize, usize, Vec<[u8; 4]>) {
        let look = self.look;
        if !i.rgb.is_empty() {
            return (i.w, i.h, i.pixels(0.0, 1.0));
        }
        if let Some([scale, xt, yt]) = look.fringes.filter(|_| i.fringes) {
            let g = Grid {
                w: i.w,
                h: i.h,
                v: i.values.clone(),
                extent: i.extent,
            };
            // 粗い格子の縞は細かく補間してから
            let g = g
                .upsample((256 / i.w.max(1)).clamp(1, 8))
                .interferogram(scale, xt, yt);
            let px = g.pixels(0.0, 1.0, |t| Colormap::Gray.rgb(t));
            return (g.w, g.h, px.into_iter().map(|c| c.0).collect());
        }
        if i.log && look.log {
            let l = i.to_log();
            return (l.w, l.h, l.pixels(l.range[0], l.range[1]));
        }
        (i.w, i.h, i.pixels(i.range[0], i.range[1]))
    }

    /// 操作 pz を、点 at のあるグラフ（無ければ全部）に当てる
    pub fn navigate(&self, d: &Drawn, zoom: &mut Zoom, pz: &PanZoom, at: Option<V2>) {
        let Some(v) = self.view() else { return };
        let hit = at.and_then(|p| d.graphs.iter().find(|g| g.rect.expand(24.0).contains(p)));
        let some: Vec<Graph> = match hit {
            Some(g) => vec![*g],
            None => d.graphs.clone(),
        };
        for g in some {
            if pz.reset {
                zoom.remove(&g.panel);
                continue;
            }
            let r = g.rect;
            let equal = v.panels.get(g.panel).is_some_and(|p| p.equal);
            let (a, b) = if let Some(b) = pz.area {
                // 囲んだ枠。縮尺をそろえる図は、枠が全部入る同じ倍率で
                let b = if equal {
                    let k = (b.width() / r.width()).max(b.height() / r.height());
                    Rect2::from_center_size(b.center(), r.size() * k)
                } else {
                    b.intersect(r)
                };
                (v2(b.left(), b.bottom()), v2(b.right(), b.top()))
            } else {
                let k = if equal {
                    V2::splat(pz.zoom)
                } else {
                    pz.zoom_xy
                };
                // 道具の＋・−はカード全体の真ん中を指すので、グラフの外ならグラフの真ん中で。目盛りの上の操作は
                // 枠の端を指し、座標を移す丸めで少し外に出ることがあるので、近ければ枠に寄せる
                let near = pz.at.filter(|p| r.expand(1.0).contains(*p));
                let into = |p: V2| {
                    v2(
                        p.x.clamp(r.left(), r.right()),
                        p.y.clamp(r.top(), r.bottom()),
                    )
                };
                let c = near.map_or(r.center(), into);
                let back = |p: V2| {
                    let q = p - c;
                    c + v2(q.x / k.x, q.y / k.y) - pz.pan
                };
                (back(v2(r.left(), r.bottom())), back(v2(r.right(), r.top())))
            };
            let ([x0, y0], [x1, y1]) = (g.value(a), g.value(b));
            // 数の桁が尽きるほどの拡大はしない
            let ok = |a: f64, b: f64| b - a > 1e-9 * a.abs().max(b.abs()).max(1e-12);
            if ok(x0, x1) && ok(y0, y1) {
                zoom.insert(g.panel, [x0, x1, y0, y1]);
            }
        }
    }
}

/// 折れ線の、軸 k の値が at の所のもう一方の値
fn value_at(s: &Series, k: usize, at: f64) -> Option<f64> {
    s.points.windows(2).find_map(|w| {
        let (a, b) = (w[0], w[1]);
        let t = (at - a[k]) / (b[k] - a[k]);
        (0.0..=1.0)
            .contains(&t)
            .then(|| a[1 - k] + t * (b[1 - k] - a[1 - k]))
            .filter(|v| v.is_finite())
    })
}

impl Plot<'_> {
    /// ポインタ p の所の値（線の図は曲線ごとの値と案内の線、色の図はその画素の値）
    pub fn readout(&self, d: &Drawn, p: V2, size: V2, m: Measure) -> Vec<Prim<'static>> {
        const MOST: usize = 10;
        let mut out = Vec::new();
        let Some(g) = d.graphs.iter().find(|g| g.rect.contains(p)) else {
            return out;
        };
        let Some(q) = self.view().and_then(|v| v.panels.get(g.panel)) else {
            return out;
        };
        let at = g.value(p);
        let text = self.style.ink;
        let mut lines: Vec<(String, Rgba)> = Vec::new();
        let hidden = &self.look.hidden;
        let mut bars = (q.bars.iter()).filter(|b| !hidden.contains(&b.name.english()));
        let with = |v: f64, unit: &str| format!("{} {unit}", num4(v)).trim_end().to_owned();
        // 名前の目盛り（F 値・状態など）の軸は、間の値が無いので、いちばん近い目盛りの名前で読む
        let named = |a: &Axis, v: f64, unit: &str| {
            let t = a.nearest_tick(v).map(|t| t.label.english());
            t.unwrap_or_else(|| with(if a.log { 10f64.powf(v) } else { v }, unit))
        };
        if let Some(i) = q.image.as_ref().filter(|i| i.has_values()) {
            let place = [named(&q.x, at[0], ""), named(&q.y, at[1], "")];
            lines.push((place.join(", "), text));
            if let Some(v) = i.at(at[0], at[1]).filter(|_| i.rgb.is_empty()) {
                lines.push((format!("{} {}", i.value.english(), num4(v)), text));
            }
        } else if let Some((b, k)) = bars.find_map(|b| {
            let near = |x: &[f64; 2]| (x[0] - at[0]).abs() <= b.width / 2.0;
            b.bars.iter().position(near).map(|k| (b, k))
        }) {
            let label = b.labels.get(k).map(|l| l.english()).unwrap_or_default();
            lines.push((
                format!("{label} {}", b.name.english()).trim().to_owned(),
                text,
            ));
            lines.push((with(b.bars[k][1], &q.y.unit), text));
        } else if q.series.iter().any(|s| !s.dots) {
            let k = usize::from(q.cursor == Cursor::Y);
            let r = g.rect;
            let axis = if k == 0 { &q.x } else { &q.y };
            // 目盛りの所の値を読み、案内の線もそこに引く
            let mut at = at;
            if let Some(t) = axis.nearest_tick(at[k]) {
                at[k] = t.at;
            }
            let on = g.at(at);
            let seg = if k == 0 {
                [v2(on.x, r.top()), v2(on.x, r.bottom())]
            } else {
                [v2(r.left(), on.y), v2(r.right(), on.y)]
            };
            out.push(Prim::Seg(seg, self.style.weak, 1.0));
            lines.push((named(axis, at[k], &axis.unit), text));
            for s in q.series.iter().filter(|s| {
                !s.dots && s.legend && s.layer != Layer::Prev && !is_hidden(s, &self.look.hidden)
            }) {
                if let Some(v) = value_at(s, k, at[k]) {
                    let c = self.style.color(s.tone, &self.fig.wavelengths);
                    let across = if k == 0 { &q.y } else { &q.x };
                    let v = if across.log { 10f64.powf(v) } else { v };
                    let t = format!("{} {}", s.name.english(), num4(v));
                    lines.push((t.trim_start().to_owned(), c));
                }
            }
            if lines.len() > MOST {
                let more = lines.len() - MOST;
                lines.truncate(MOST);
                lines.push((format!("+{more}"), text));
            }
        } else {
            let place = [named(&q.x, at[0], ""), named(&q.y, at[1], "")];
            lines.push((place.join(", "), text));
        }
        let w = lines.iter().map(|l| m(&l.0, F).x).fold(0.0, f32::max) + 24.0;
        let h = lines.len() as f32 * LINE + 6.0;
        // ポインタの右（入らなければ左）、図の中に収める
        let x = if p.x + 12.0 + w <= size.x {
            p.x + 12.0
        } else {
            (p.x - 12.0 - w).max(0.0)
        };
        let y = (p.y + 12.0).min(size.y - h).max(0.0);
        let b = Rect2::from_min_size(v2(x, y), v2(w, h));
        out.push(Prim::Fill(b, self.style.back));
        for (i, (t, c)) in lines.into_iter().enumerate() {
            let y = b.top() + 3.0 + (i as f32 + 0.5) * LINE;
            if c != text {
                out.push(Prim::Fill(
                    Rect2::from_center_size(v2(x + 9.0, y), v2(8.0, 8.0)),
                    c,
                ));
            }
            put(
                &mut out,
                t,
                v2(x + if c == text { 5.0 } else { 17.0 }, y),
                [Align::Min, Align::Center],
                text,
            );
        }
        out
    }

    /// 図の字（注意の文・グラフの題・軸の名前。読み上げの名前に）
    pub fn words(&self) -> String {
        let Some(v) = self.view() else {
            return String::new();
        };
        let notes = self.fig.notes.iter().chain(&v.notes);
        let panels = v.panels.iter();
        let names = panels.flat_map(|p| p.title.iter().chain([&p.y.label, &p.x.label]));
        let mut out: Vec<String> = Vec::new();
        for t in notes.chain(names).map(|t| t.english()) {
            if !t.is_empty() && !out.contains(&t) {
                out.push(t);
            }
        }
        out.join(", ")
    }

    /// グラフ k の曲線・点・棒の点の CSV（1 行 1 点: 名前・横・縦）。色の図には無い
    pub fn csv(&self, k: usize) -> Option<String> {
        let p = self.view()?.panels.get(k)?;
        let lines = p
            .series
            .iter()
            .filter(|s| s.layer != Layer::Prev && !s.points.is_empty());
        let lines = lines.map(|s| (s.name.english(), &s.points));
        let bars = p.bars.iter().map(|b| (b.name.english(), &b.bars));
        let mut out = String::from("series,x,y\n");
        for (name, pts) in lines.chain(bars) {
            let name = match name.contains([',', '"', '\n']) {
                true => format!("\"{}\"", name.replace('"', "\"\"")),
                false => name,
            };
            for [x, y] in pts.iter().filter(|q| q[0].is_finite() && q[1].is_finite()) {
                out.push_str(&format!("{name},{x},{y}\n"));
            }
        }
        (out.lines().count() > 1).then_some(out)
    }
}

#[cfg(test)]
#[path = "plot_tests.rs"]
mod tests;
