//! 図の記述: 解析の結果から作る、描き方によらない図（軸・単位・系列・線の種類・注意の文）。
//!
//! 解析は [`crate::Analysis::figure`] で結果からこの記述を 1 回だけ作り、描く側（GUI の egui、レポート・CLI の
//! `--plot` の SVG）はこれを受けて描くだけにする。図のコードを解析ごとに出口の数だけ書かないための層。
//!
//! - 文字は英語の鍵（[`Text`]）。描く側が今の言語に訳して穴（`{}`）を埋める（[`Text::localize`]）
//! - 色は意味（視野・波長・番号・参照の線: [`Tone`]）で書き、描く側が自分の色の表で塗る
//! - 点の NaN は線の切れ目
//!
//! 図の中身は折れ線（[`Series`]、点だけの印も）・色の図（[`Image`]、波面・PSF・視野の地図など）・棒（[`Bars`]）。
//! 光線を追う絵の図（スポット・レイアウト・3D・非順次）は描く側の手書き。

use lensbench_core::system::FieldKind;
use lensbench_core::System;
use serde::{Deserialize, Serialize};

#[doc(hidden)]
pub mod overlay;
pub use overlay::Overlay;

/// 訳す文字（英語の鍵と穴の値）。鍵は `lensbench-lang` の訳の表に載せる
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Text {
    /// 英語の鍵（`{}` が穴）
    pub key: String,
    /// 穴に順に入れる値（数・単位など訳さないものは文字、訳す語は [`Text`]）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<Arg>,
}

/// 読む図の記述（スクリプトが作ったもの）の文は、`{"key", "args"}` のほかに文字だけでもよい（穴の無い鍵）
impl<'de> Deserialize<'de> for Text {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Text, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Form {
            Key(String),
            Full {
                key: String,
                #[serde(default)]
                args: Vec<Arg>,
            },
        }
        Ok(match Form::deserialize(d)? {
            Form::Key(key) => Text {
                key,
                args: Vec::new(),
            },
            Form::Full { key, args } => Text { key, args },
        })
    }
}

/// 穴の値: 訳さない文字か、訳す文字
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Arg {
    Raw(String),
    Text(Text),
}

impl From<Text> for Arg {
    fn from(t: Text) -> Arg {
        Arg::Text(t)
    }
}

impl From<String> for Arg {
    fn from(s: String) -> Arg {
        Arg::Raw(s)
    }
}

impl From<&str> for Arg {
    fn from(s: &str) -> Arg {
        Arg::Raw(s.to_string())
    }
}

impl Arg {
    fn localize(&self, tr: &dyn Fn(&str) -> String) -> String {
        match self {
            Arg::Raw(s) => s.clone(),
            Arg::Text(t) => t.localize(tr),
        }
    }
}

impl Text {
    /// 穴の無い文字
    pub fn new(key: impl Into<String>) -> Text {
        Text {
            key: key.into(),
            args: Vec::new(),
        }
    }

    /// 穴のある文字（値は訳さない）
    pub fn with(key: impl Into<String>, args: &[&dyn std::fmt::Display]) -> Text {
        Text {
            key: key.into(),
            args: args.iter().map(|a| Arg::Raw(a.to_string())).collect(),
        }
    }

    /// 穴に訳す語も入る文字（`Text::of("{} [{}]", vec![Text::new("Sag").into(), "mm".into()])`）
    pub fn of(key: impl Into<String>, args: Vec<Arg>) -> Text {
        Text {
            key: key.into(),
            args,
        }
    }

    /// 訳さない文字（数・名前だけのもの）
    pub fn raw(s: impl Into<String>) -> Text {
        Text {
            key: "{}".into(),
            args: vec![Arg::Raw(s.into())],
        }
    }

    /// 空か
    pub fn is_empty(&self) -> bool {
        self.key.is_empty() || self.english().is_empty()
    }

    /// 鍵を tr で訳し、穴を埋めた文字
    pub fn localize(&self, tr: &dyn Fn(&str) -> String) -> String {
        let args: Vec<String> = self.args.iter().map(|a| a.localize(tr)).collect();
        if self.key == "{}" {
            return args.into_iter().next().unwrap_or_default();
        }
        fill(&tr(&self.key), &args)
    }

    /// 英語の文字（訳さない）
    pub fn english(&self) -> String {
        self.localize(&|s| s.to_string())
    }
}

/// `{}` を順に args で埋める（足りなければ空のまま残す）
#[doc(hidden)]
pub fn fill(t: &str, args: &[String]) -> String {
    let mut o = String::with_capacity(t.len() + 16);
    let mut it = args.iter();
    let mut rest = t;
    while let Some(i) = rest.find("{}") {
        o.push_str(&rest[..i]);
        match it.next() {
            Some(a) => o.push_str(a),
            None => o.push_str("{}"),
        }
        rest = &rest[i + 2..];
    }
    o.push_str(rest);
    o
}

/// 色の意味。描く側が自分の色の表で塗る
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "n")]
pub enum Tone {
    /// 視野の色（番号は 1 始まり）
    Field(usize),
    /// 波長の色（番号は 1 始まり。[`Figure::wavelengths`] から色を選ぶ）
    Wave(usize),
    /// 並びの色（番号は 0 始まり）
    Index(usize),
    /// 参照の線（回折限界など、弱い色）
    Ref,
    /// 文字と同じ色（レンズの外形など。紙なら黒）
    Ink,
}

/// 読む図の記述で省いた色は並びの最初の色
impl Default for Tone {
    fn default() -> Tone {
        Tone::Index(0)
    }
}

/// 読む図の記述の数の並び: JSON の null（NaN を書けない）は NaN（点の並びの切れ目・透明な画素）
mod nan {
    use serde::{Deserialize, Deserializer};

    fn f(x: Option<f64>) -> f64 {
        x.unwrap_or(f64::NAN)
    }

    pub(super) fn vec<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<f64>, D::Error> {
        Ok(Vec::<Option<f64>>::deserialize(d)?
            .into_iter()
            .map(f)
            .collect())
    }

    pub(super) fn pairs<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<[f64; 2]>, D::Error> {
        Ok(Vec::<[Option<f64>; 2]>::deserialize(d)?
            .into_iter()
            .map(|[a, b]| [f(a), f(b)])
            .collect())
    }
}

/// 線の種類
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stroke {
    #[default]
    Solid,
    Dashed,
    Dotted,
    /// 一点鎖線（比べる相手の、元が破線・点線の線。[`Figure::overlay`]）
    DashDot,
}

/// 線がどの結果のものか（[`Figure::overlay`] で重ねた線を描く側が見分ける）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    /// 今の結果
    #[default]
    Now,
    /// 値を変える前の結果（薄く描き、今の結果の横軸の範囲で切る）
    Prev,
    /// 比べる相手の結果
    Other,
}

/// 折れ線 1 本
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Series {
    /// 名前（凡例・カーソルの値）
    pub name: Text,
    pub tone: Tone,
    pub stroke: Stroke,
    /// 点 (x, y)。NaN の点で線を切る
    #[serde(deserialize_with = "nan::pairs")]
    pub points: Vec<[f64; 2]>,
    /// 凡例に出す（同じ名前の続きの線・鏡に映した線は false）
    pub legend: bool,
    /// 線で結ばず点の印で描く（今の値の点・光線の交点など）
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dots: bool,
    /// どの結果の線か（重ねた線だけ Now でない）
    #[serde(skip_serializing_if = "is_now")]
    pub layer: Layer,
    /// 何の線か（F 値など、設定で並びの変わる線だけ）。2 つ目の結果は、並びの順や色でなくこれの同じ線に重ねる
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
}

/// 読む図の記述で省いた項目（凡例には出す）
impl Default for Series {
    fn default() -> Series {
        Series {
            name: Text::default(),
            tone: Tone::default(),
            stroke: Stroke::default(),
            points: Vec::new(),
            legend: true,
            dots: false,
            layer: Layer::default(),
            id: String::new(),
        }
    }
}

fn is_now(l: &Layer) -> bool {
    *l == Layer::Now
}

impl Series {
    /// 実線の折れ線
    pub fn new(name: Text, tone: Tone, points: Vec<[f64; 2]>) -> Series {
        Series {
            name,
            tone,
            stroke: Stroke::Solid,
            points,
            legend: true,
            dots: false,
            layer: Layer::Now,
            id: String::new(),
        }
    }

    /// x・y の並びから（長さは短い方）
    pub fn xy(name: Text, tone: Tone, x: &[f64], y: &[f64]) -> Series {
        Series::new(name, tone, x.iter().zip(y).map(|(&a, &b)| [a, b]).collect())
    }

    /// 線の種類を変える
    pub fn stroke(mut self, s: Stroke) -> Series {
        self.stroke = s;
        self
    }

    /// 破線にする（dashed が真のとき）
    pub fn dashed_if(self, dashed: bool) -> Series {
        if dashed {
            self.stroke(Stroke::Dashed)
        } else {
            self
        }
    }

    /// 点の印で描く
    pub fn dots(mut self) -> Series {
        self.dots = true;
        self
    }

    /// 何の線か（[`Series::id`]）
    pub fn id(mut self, id: String) -> Series {
        self.id = id;
        self
    }

    /// 凡例に出さない
    pub fn hidden(mut self) -> Series {
        self.legend = false;
        self
    }

    /// 有限な点の続きごとに分けた線（描く側が線を切る）
    pub fn segments(&self) -> Vec<Vec<[f64; 2]>> {
        let mut out = vec![Vec::new()];
        for &p in &self.points {
            if p[0].is_finite() && p[1].is_finite() {
                out.last_mut().expect("not empty").push(p);
            } else if !out.last().expect("not empty").is_empty() {
                out.push(Vec::new());
            }
        }
        out.retain(|s| !s.is_empty());
        out
    }
}

/// 軸
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Axis {
    /// 軸の名前（単位を含む）
    pub label: Text,
    /// カーソルの値の単位（GUI）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub unit: String,
    /// 範囲に必ず入れる値（0・1 など）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub include: Vec<f64>,
    /// 決まった範囲（None なら点と include から）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<[f64; 2]>,
    /// 名前の目盛り（面の番号など。空なら数の目盛り）。あれば目盛りはこの位置だけ
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ticks: Vec<Tick>,
    /// 点の値は元の値の log10（目盛りとカーソルは元の値で出す）
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub log: bool,
}

/// 名前の目盛り 1 つ
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tick {
    pub at: f64,
    pub label: Text,
    /// 何の目盛りか（[`Series::id`] と同じ。設定で並びの変わる目盛りだけ）。2 つ目の結果の点・色の図は、これの同じ所と比べる
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
}

/// 視野の値の軸の名前（[`Axis::of_field`]）
const OBJECT_HEIGHT: &str = "Object height";
const IMAGE_HEIGHT: &str = "Image height";

impl Axis {
    pub fn new(label: Text) -> Axis {
        Axis {
            label,
            ..Default::default()
        }
    }

    /// 範囲に入れる値を足す
    pub fn include(mut self, v: &[f64]) -> Axis {
        self.include
            .extend(v.iter().copied().filter(|x| x.is_finite()));
        self
    }

    /// カーソルの値の単位
    pub fn unit(mut self, u: impl Into<String>) -> Axis {
        self.unit = u.into();
        self
    }

    /// 値 v にいちばん近い名前の目盛り（数の目盛りの軸では None）
    pub fn nearest_tick(&self, v: f64) -> Option<&Tick> {
        (self.ticks.iter()).min_by(|a, b| (a.at - v).abs().total_cmp(&(b.at - v).abs()))
    }

    /// 視野の値の軸。物体高と像高は単位が同じ mm なので、名前で分ける（前の結果を重ねるかも名前で決まる。[`Axis::differs`]）
    #[doc(hidden)]
    pub fn of_field(kind: FieldKind, unit: &str) -> Axis {
        let t = match kind {
            FieldKind::ObjectHeight => OBJECT_HEIGHT,
            FieldKind::ParaxialImageHeight | FieldKind::RealImageHeight => IMAGE_HEIGHT,
            FieldKind::Angle | FieldKind::Solve => "Field",
        };
        Axis::new(crate::defs::figs_map::with_unit(Text::new(t), unit)).include(&[0.0])
    }

    /// 同じ目盛りに重ねられない軸か: 単位が違うか（長さとアフォーカルの角度など）、物体高と像高
    pub(crate) fn differs(&self, o: &Axis) -> bool {
        let height = |a: &Axis| {
            let name = a.label.english();
            [OBJECT_HEIGHT, IMAGE_HEIGHT]
                .into_iter()
                .find(|h| name.starts_with(h))
        };
        self.units() != o.units() || height(self) != height(o)
    }

    /// 軸の単位: カーソルの値の単位と、軸の名前の [ ] の中（名前にだけ単位を書く軸もある）
    fn units(&self) -> (&str, Vec<String>) {
        let name = self.label.english();
        let inside = name.split('[').skip(1);
        let inside = inside.filter_map(|x| Some(x.split_once(']')?.0.to_string()));
        (&self.unit, inside.collect())
    }

    /// 決まった範囲
    pub fn range(mut self, lo: f64, hi: f64) -> Axis {
        self.range = Some([lo, hi]);
        self
    }

    /// 点の値は元の値の log10
    pub fn log(mut self) -> Axis {
        self.log = true;
        self
    }

    /// 名前の目盛り
    pub fn ticks(mut self, t: Vec<Tick>) -> Axis {
        self.ticks = t;
        self
    }
}

/// 色の表
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Colormap {
    /// 紺→緑→黄（強度・MTF など正の量）
    #[default]
    Viridis,
    /// 青→白→赤（波面・位相など符号のある量。範囲は 0 を中心に）
    CoolWarm,
    /// 黒→白（干渉縞・像）
    Gray,
}

impl Colormap {
    /// t（0〜1、範囲の外は端）の色 [r, g, b]。GUI と SVG で同じ色
    pub fn rgb(self, t: f64) -> [u8; 3] {
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let stops: &[[u8; 3]] = match self {
            Colormap::CoolWarm => &[
                [0x3B, 0x4C, 0xC0],
                [0x8D, 0xB0, 0xFE],
                [0xDD, 0xDD, 0xDD],
                [0xF4, 0x9A, 0x7B],
                [0xB4, 0x04, 0x26],
            ],
            Colormap::Viridis => &[
                [0x44, 0x01, 0x54],
                [0x3B, 0x52, 0x8B],
                [0x21, 0x91, 0x8C],
                [0x5E, 0xC9, 0x62],
                [0xFD, 0xE7, 0x25],
            ],
            Colormap::Gray => {
                let g = (t * 255.0).round() as u8;
                return [g, g, g];
            }
        };
        let x = t * (stops.len() - 1) as f64;
        let i = (x.floor() as usize).min(stops.len() - 2);
        let f = x - i as f64;
        let m = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * f).round() as u8;
        let (a, b) = (stops[i], stops[i + 1]);
        [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2])]
    }
}

/// 色の図: 格子の値を色で塗る（色の帯を添える）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    /// 値（w × h、行 0 が上 = +y）。NaN は透明
    #[serde(deserialize_with = "nan::vec")]
    pub values: Vec<f64>,
    /// 図の座標の範囲 [x0, x1, y0, y1]（画素の端）
    pub extent: [f64; 4],
    pub colors: Colormap,
    /// 色の範囲 [下, 上]
    pub range: [f64; 2],
    /// 値の名前（色の帯・カーソルの値）
    pub value: Text,
    /// 描く側が対数（log10、上の 6 桁）でも見せてよい（PSF）
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub log: bool,
    /// 値が波面 [waves] で、描く側が参照球との干渉縞でも見せてよい
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fringes: bool,
    /// 色そのもの（w × h の [r, g, b]、0〜1。イメージシミュレーションの RGB）。あれば values・色の表の代わりに塗る（色の帯なし）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rgb: Vec<[f64; 3]>,
    /// 色の範囲の最小の幅（値の違いがこれより細かければ丸めの誤差なので、色の差にしない。0 なら決めない）
    #[serde(skip_serializing_if = "is_zero")]
    pub least: f64,
    /// 上限（画素のあふれる電子数など）。これ以上の値は、色の表でなく [`Image::OVER`] で塗る
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    /// 色を選ぶときのガンマ（範囲の中の位置 t を t^(1/gamma) にしてから色にする。値と色の帯の上下の値はそのまま。省くと 1）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gamma: Option<f64>,
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

impl Image {
    /// 上限 [`Image::limit`] 以上の値の色（どの色の表にも無い赤）
    pub const OVER: [u8; 3] = [235, 30, 60];

    /// 色の範囲の中の位置 t（0〜1）の色（[`Image::gamma`] を入れる）
    pub fn shade(&self, t: f64) -> [u8; 3] {
        match self.gamma {
            Some(g) => self.colors.rgb(t.clamp(0.0, 1.0).powf(1.0 / g)),
            None => self.colors.rgb(t),
        }
    }

    /// 色の範囲の最小の幅 [`Image::least`] を決める（[`Image::auto`] の前に）
    pub fn least(mut self, width: f64) -> Image {
        self.least = width;
        self
    }

    /// 地図の行（rows[iy][ix]、iy は y の並びの順）から。x・y は画素の中心の座標（等間隔、減る向きも可）。
    /// 足りない値は NaN。形が合わなければ None
    pub fn from_rows(x: &[f64], y: &[f64], rows: &[Vec<f64>]) -> Option<Image> {
        let (w, h) = (x.len(), y.len());
        if w == 0 || h == 0 || rows.len() != h {
            return None;
        }
        let x_up = w < 2 || x[w - 1] >= x[0];
        let y_up = h < 2 || y[h - 1] >= y[0];
        let mut values = Vec::with_capacity(w * h);
        // 行 0 が +y（大きい y）、列 0 が小さい x
        for k in 0..h {
            let r = &rows[if y_up { h - 1 - k } else { k }];
            values.extend((0..w).map(|i| {
                let i = if x_up { i } else { w - 1 - i };
                r.get(i).copied().unwrap_or(f64::NAN)
            }));
        }
        let (x0, x1) = edges(x);
        let (y0, y1) = edges(y);
        Some(Image {
            w,
            h,
            values,
            extent: [x0, x1, y0, y1],
            ..Default::default()
        })
    }

    /// 色の表と範囲（範囲は値から: 青→赤は 0 を中心に、ほかは最小〜最大。幅が無ければ ±0.5）
    pub fn auto(mut self, c: Colormap, value: Text) -> Image {
        self.colors = c;
        self.value = value;
        let (lo, hi) = self.value_range().unwrap_or((0.0, 1.0));
        self.range = match c {
            Colormap::CoolWarm => {
                let m = lo.abs().max(hi.abs()).max(1e-300);
                [-m, m]
            }
            _ if hi > lo => [lo, hi],
            _ => [lo - 0.5, hi + 0.5],
        };
        let [lo, hi] = self.range;
        if hi - lo < self.least {
            let (mid, half) = (0.5 * (lo + hi), 0.5 * self.least);
            self.range = [mid - half, mid + half];
        }
        self
    }

    /// 色の範囲を決める
    pub fn range(mut self, lo: f64, hi: f64) -> Image {
        self.range = [lo, hi];
        self
    }

    /// 有限な値の最小・最大
    pub fn value_range(&self) -> Option<(f64, f64)> {
        let mut r: Option<(f64, f64)> = None;
        for &x in self.values.iter().filter(|x| x.is_finite()) {
            r = Some(r.map_or((x, x), |(a, b)| (a.min(x), b.max(x))));
        }
        r
    }

    /// 図の座標 (x, y) の値（範囲の外・NaN は None）
    pub fn at(&self, x: f64, y: f64) -> Option<f64> {
        let [x0, x1, y0, y1] = self.extent;
        let ix = ((x - x0) / (x1 - x0) * self.w as f64).floor();
        let iy = ((y1 - y) / (y1 - y0) * self.h as f64).floor();
        if !(ix >= 0.0 && iy >= 0.0 && ix < self.w as f64 && iy < self.h as f64) {
            return None;
        }
        let v = *self.values.get(iy as usize * self.w + ix as usize)?;
        v.is_finite().then_some(v)
    }

    /// 画素の色 [r, g, b, a]（行 0 = 上、NaN は透明）。lo・hi は色の範囲
    pub fn pixels(&self, lo: f64, hi: f64) -> Vec<[u8; 4]> {
        if !self.rgb.is_empty() {
            let u = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
            return self
                .rgb
                .iter()
                .map(|c| [u(c[0]), u(c[1]), u(c[2]), 255])
                .collect();
        }
        let span = if hi > lo { hi - lo } else { 1.0 };
        self.values
            .iter()
            .map(|&x| {
                if x.is_finite() {
                    let [r, g, b] = match self.limit {
                        Some(l) if x >= l => Self::OVER,
                        _ => self.shade((x - lo) / span),
                    };
                    [r, g, b, 255]
                } else {
                    [0, 0, 0, 0]
                }
            })
            .collect()
    }

    /// 対数（log10、上の 6 桁）にした図（[`Image::log`] の見せ方。PSF の裾を見る）
    pub fn to_log(&self) -> Image {
        let peak = self.range[1].max(1e-300);
        let floor = peak * 1e-6;
        let hi = peak.log10();
        Image {
            values: self
                .values
                .iter()
                .map(|&x| {
                    if x.is_finite() {
                        x.max(floor).log10()
                    } else {
                        x
                    }
                })
                .collect(),
            range: [hi - 6.0, hi],
            value: Text::of("log10 {}", vec![self.value.clone().into()]),
            log: false,
            limit: self.limit.map(f64::log10),
            ..self.clone()
        }
    }

    /// 描ける値があるか
    pub fn has_values(&self) -> bool {
        if !self.rgb.is_empty() {
            return self.w > 0 && self.rgb.len() == self.w * self.h;
        }
        self.w > 0 && self.values.len() == self.w * self.h && self.value_range().is_some()
    }
}

/// 等間隔の中心の並びの画素の端（小さい側から）。1 点か、どれも同じ値（視野が軸上だけの系の視野の格子など）なら幅 1
fn edges(a: &[f64]) -> (f64, f64) {
    match a {
        [] => (-0.5, 0.5),
        [c] => (c - 0.5, c + 0.5),
        _ => {
            let (lo, hi) = (a[0].min(a[a.len() - 1]), a[0].max(a[a.len() - 1]));
            let d = match hi > lo {
                true => (hi - lo) / (a.len() - 1) as f64,
                false => 1.0,
            };
            (lo - d / 2.0, hi + d / 2.0)
        }
    }
}

/// 棒の組 1 つ（同じ色の棒。凡例に 1 つ）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bars {
    pub name: Text,
    pub tone: Tone,
    /// 棒 (中心の x, 値)
    #[serde(deserialize_with = "nan::pairs")]
    pub bars: Vec<[f64; 2]>,
    /// 棒の幅（x の単位）
    pub width: f64,
    /// 棒ごとの名前（カーソルの札。空なら x）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<Text>,
}

/// 図の中の横線・縦線（エアリー半径・面の位置など）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    /// true なら縦線（x = at）、false なら横線（y = at）
    pub vertical: bool,
    pub at: f64,
    pub tone: Tone,
    pub stroke: Stroke,
}

/// カーソルの値を読む軸
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cursor {
    /// 横軸の値で各曲線の縦の値
    #[default]
    X,
    /// 縦軸の値で各曲線の横の値（縦軸が視野・瞳の高さの図）
    Y,
}

/// グラフ 1 枚
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Panel {
    /// 上の見出し（扇の視野など）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<Text>,
    pub x: Axis,
    pub y: Axis,
    pub series: Vec<Series>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<Rule>,
    pub cursor: Cursor,
    /// 系列の凡例を図の中に出す（[`View::key`] があれば出さない）
    pub legend: bool,
    /// 色の図（線・棒の下に敷く）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<Image>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bars: Vec<Bars>,
    /// 縦横の縮尺をそろえる（瞳・面・像の図）
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub equal: bool,
    /// 表（名前と値の行）。あればグラフの代わりに表を描く（軸・線は描かない）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub table: Vec<Row>,
    /// 表の列の見出し（名前・値・[`Row::more`] の列。空なら見出しの行なし）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub head: Vec<Text>,
    /// 見出しに書いた値（名前と値の行）。描かないが、比べる相手を重ねると相手の値・差と並べた表になる
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub readings: Vec<Row>,
}

/// 表の 1 行: 名前と値（数は [`Text::raw`]）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Row {
    pub label: Text,
    pub value: Text,
    /// 値の右の列（比べる相手の値と差など）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<Text>,
}

impl Row {
    pub fn new(label: Text, value: Text) -> Row {
        Row {
            label,
            value,
            more: Vec::new(),
        }
    }
}

impl Panel {
    pub fn new(x: Axis, y: Axis) -> Panel {
        Panel {
            x,
            y,
            legend: true,
            ..Default::default()
        }
    }

    /// 色の図 1 枚のグラフ（縦横の縮尺をそろえる）
    pub fn image(x: Axis, y: Axis, im: Image) -> Panel {
        Panel {
            image: Some(im),
            equal: true,
            ..Panel::new(x, y)
        }
    }

    /// 表 1 枚（[`Panel::table`]）
    pub fn rows(rows: Vec<Row>) -> Panel {
        Panel {
            table: rows,
            legend: false,
            ..Default::default()
        }
    }

    /// 描くものがあるか
    pub fn has_content(&self) -> bool {
        !self.table.is_empty()
            || self.series.iter().any(|s| !s.segments().is_empty())
            || self.image.as_ref().is_some_and(Image::has_values)
            || self.bars.iter().any(|b| !b.bars.is_empty())
    }
}

/// 凡例の見本 1 つ（色の四角か線の見本と名前）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Key {
    /// 色（None なら弱い色の線の見本）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tone: Option<Tone>,
    /// 線の見本（None なら色の四角）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<Stroke>,
    /// 比べる相手の点の印（×）の見本
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cross: bool,
    pub label: Text,
}

impl Key {
    /// 色の四角
    pub fn tone(t: Tone, label: Text) -> Key {
        Key {
            tone: Some(t),
            label,
            ..Key::default()
        }
    }

    /// 線の種類の見本
    pub fn stroke(s: Stroke, label: Text) -> Key {
        Key {
            stroke: Some(s),
            label,
            ..Key::default()
        }
    }

    /// 比べる相手の点の印
    pub fn cross(label: Text) -> Key {
        Key {
            cross: true,
            label,
            ..Key::default()
        }
    }
}

/// 図の見方 1 つ（GUI は札で選び、書き出しは全部を縦に並べる）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    /// 札の名前（見方が 1 つなら使わない）
    pub label: Text,
    /// グラフの上の文
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Text>,
    /// 1 行に並べるグラフの数
    pub columns: usize,
    pub panels: Vec<Panel>,
    /// 図の外（下）の凡例。空なら各グラフの系列の凡例
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub key: Vec<Key>,
}

impl View {
    /// グラフ 1 枚の見方
    pub fn single(p: Panel) -> View {
        View {
            columns: 1,
            panels: vec![p],
            ..Default::default()
        }
    }
}

/// 図
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Figure {
    /// 題（書き出しの見出し）
    pub title: Text,
    /// 図の上の文（要約の値など）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Text>,
    /// 注意（標本の不足・比べる相手との違いなど）。画面は図の中に描かずに印から見せ、紙は図の上の文の次に全文を書く
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<Text>,
    pub views: Vec<View>,
    /// 系の波長 [µm]（[`Tone::Wave`] の色）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub wavelengths: Vec<f64>,
    /// 系の視野の座標（比べる相手と視野が違うかを見る。図には描かない）
    #[serde(skip)]
    pub fields: Vec<[f64; 2]>,
}

impl Figure {
    /// 題と見方 1 つの図（波長は fx から）
    pub fn new(title: Text, fx: &FigureCx, views: Vec<View>) -> Figure {
        Figure {
            title,
            notes: Vec::new(),
            warnings: Vec::new(),
            views,
            wavelengths: fx.wavelengths.clone(),
            fields: fx.fields.clone(),
        }
    }

    /// 解析の注意（英語の文）を足す
    pub fn warnings(mut self, w: &[String]) -> Figure {
        self.warnings.extend(w.iter().map(|s| Text::new(s.clone())));
        self
    }

    /// 文を図の上に足す
    pub fn note(mut self, t: Text) -> Figure {
        self.notes.push(t);
        self
    }

    /// 文字をすべて tr で訳して埋めた図（文字は [`Text::raw`]）。毎回訳さずに描く側が持っておく
    pub fn localized(&self, tr: &dyn Fn(&str) -> String) -> Figure {
        let t = |x: &Text| Text::raw(x.localize(tr));
        let axis = |a: &Axis| Axis {
            label: t(&a.label),
            ticks: a
                .ticks
                .iter()
                .map(|k| Tick {
                    at: k.at,
                    label: t(&k.label),
                    ..k.clone()
                })
                .collect(),
            ..a.clone()
        };
        let row = |r: &Row| Row {
            label: t(&r.label),
            value: t(&r.value),
            more: r.more.iter().map(t).collect(),
        };
        Figure {
            title: t(&self.title),
            notes: self.notes.iter().map(t).collect(),
            warnings: self.warnings.iter().map(t).collect(),
            views: self
                .views
                .iter()
                .map(|v| View {
                    label: t(&v.label),
                    notes: v.notes.iter().map(t).collect(),
                    columns: v.columns,
                    panels: v
                        .panels
                        .iter()
                        .map(|p| Panel {
                            title: p.title.as_ref().map(t),
                            x: axis(&p.x),
                            y: axis(&p.y),
                            series: p
                                .series
                                .iter()
                                .map(|s| Series {
                                    name: t(&s.name),
                                    ..s.clone()
                                })
                                .collect(),
                            table: p.table.iter().map(row).collect(),
                            readings: p.readings.iter().map(row).collect(),
                            head: p.head.iter().map(t).collect(),
                            image: p.image.as_ref().map(|im| Image {
                                value: t(&im.value),
                                ..im.clone()
                            }),
                            bars: p
                                .bars
                                .iter()
                                .map(|b| Bars {
                                    name: t(&b.name),
                                    labels: b.labels.iter().map(t).collect(),
                                    ..b.clone()
                                })
                                .collect(),
                            ..p.clone()
                        })
                        .collect(),
                    key: v
                        .key
                        .iter()
                        .map(|k| Key {
                            label: t(&k.label),
                            ..k.clone()
                        })
                        .collect(),
                })
                .collect(),
            wavelengths: self.wavelengths.clone(),
            fields: self.fields.clone(),
        }
    }

    /// 描けるもの（線・色の図・棒）があるか（無ければ呼び手は表で見せる）
    pub fn has_content(&self) -> bool {
        self.views
            .iter()
            .any(|v| v.panels.iter().any(Panel::has_content))
    }
}

/// 図を作るときの系の情報（波長・視野の名前）。結果に無い、系から引く値
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FigureCx {
    /// 波長 [µm]
    pub wavelengths: Vec<f64>,
    /// 視野の座標（系の視野の単位）
    pub fields: Vec<[f64; 2]>,
}

impl FigureCx {
    /// 系から
    pub fn of(s: &System) -> FigureCx {
        FigureCx {
            wavelengths: s.wavelengths.clone(),
            fields: s.fields.iter().map(|f| [f.x, f.y]).collect(),
        }
    }

    /// 視野 f（1 始まり）の名前: `Field 1 (0, 0)`
    pub fn field_name(&self, f: usize) -> Text {
        match f.checked_sub(1).and_then(|i| self.fields.get(i)) {
            Some(c) => Text::with(
                "Field {} {}",
                &[&f, &format!("({}, {})", num(c[0]), num(c[1]))],
            ),
            None => Text::with("Field {}", &[&f]),
        }
    }

    /// 波長 w（1 始まり）の名前: `0.5876 µm`
    pub fn wave_name(&self, w: usize) -> Text {
        match w.checked_sub(1).and_then(|i| self.wavelengths.get(i)) {
            Some(&u) => Text::raw(format!("{} µm", sig(u, 4))),
            None => Text::with("Wavelength {}", &[&w]),
        }
    }
}

/// 数の文字（整数はそのまま、小さい・大きい数は指数、ほかは小数 6 桁まで。末尾の 0 は付けない）
pub fn num(x: f64) -> String {
    if x == x.trunc() && x.abs() < 1e15 {
        format!("{}", x as i64)
    } else if x != 0.0 && (x.abs() < 1e-3 || x.abs() >= 1e6) {
        // 仮数の末尾の 0 は落とす（1.27e-8、5e-10）
        let s = format!("{x:.5e}");
        let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
        let m = m.trim_end_matches('0').trim_end_matches('.');
        format!("{m}e{e}")
    } else {
        let s = format!("{x:.6}");
        let s = s.trim_end_matches('0');
        s.trim_end_matches('.').to_string()
    }
}

/// 有効数字 n 桁の文字
pub fn sig(x: f64, n: i32) -> String {
    if x == 0.0 || !x.is_finite() {
        return num(x);
    }
    let e = x.abs().log10().floor() as i32;
    let k = lensbench_core::jet::powi(10f64, n - 1 - e);
    num((x * k).round() / k)
}

/// 視野の番号の並び（出てきた順、重なりなし）
pub fn distinct<T: PartialEq + Copy>(v: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut o = Vec::new();
    for x in v {
        if !o.contains(&x) {
            o.push(x);
        }
    }
    o
}
