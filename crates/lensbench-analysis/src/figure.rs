//! 図の記述: 解析の結果から作る、描き方によらない図（軸・単位・系列・線の種類・注意の文）。
//!
//! 解析は [`crate::Analysis::figure`] で結果からこの記述を 1 回だけ作り、描く側（GUI の egui、レポート・CLI の
//! `--plot` の SVG）はこれを受けて描くだけにする。図のコードを解析ごとに出口の数だけ書かないための層。
//!
//! - 文字は英語の鍵（[`Text`]）。描く側が今の言語に訳して穴（`{}`）を埋める（[`Text::localize`]）
//! - 色は意味（視野・波長・番号・参照の線: [`Tone`]）で書き、描く側が自分の色の表で塗る
//! - 点の NaN は線の切れ目
//!
//! 今は折れ線の図だけ（画像・等高線は次の段）。

use lensbench_core::System;
use serde::Serialize;

/// 訳す文字（英語の鍵と穴の値）。鍵は `lensbench-lang` の訳の表に載せる
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Text {
    /// 英語の鍵（`{}` が穴）
    pub key: String,
    /// 穴に順に入れる値（数・単位など訳さないもの）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
}

impl Text {
    /// 穴の無い文字
    pub fn new(key: impl Into<String>) -> Text {
        Text {
            key: key.into(),
            args: Vec::new(),
        }
    }

    /// 穴のある文字
    pub fn with(key: impl Into<String>, args: &[&dyn std::fmt::Display]) -> Text {
        Text {
            key: key.into(),
            args: args.iter().map(|a| a.to_string()).collect(),
        }
    }

    /// 訳さない文字（数・名前だけのもの）
    pub fn raw(s: impl Into<String>) -> Text {
        Text::with("{}", &[&s.into()])
    }

    /// 空か
    pub fn is_empty(&self) -> bool {
        self.key.is_empty() || (self.key == "{}" && self.args.iter().all(String::is_empty))
    }

    /// 鍵を tr で訳し、穴を埋めた文字
    pub fn localize(&self, tr: &dyn Fn(&str) -> String) -> String {
        if self.key == "{}" {
            return self.args.first().cloned().unwrap_or_default();
        }
        fill(&tr(&self.key), &self.args)
    }

    /// 英語の文字（訳さない）
    pub fn english(&self) -> String {
        self.localize(&|s| s.to_string())
    }
}

/// `{}` を順に args で埋める（足りなければ空のまま残す）
fn fill(t: &str, args: &[String]) -> String {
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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
}

/// 線の種類
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stroke {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

/// 折れ線 1 本
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Series {
    /// 名前（凡例・カーソルの値）
    pub name: Text,
    pub tone: Tone,
    pub stroke: Stroke,
    /// 点 (x, y)。NaN の点で線を切る
    pub points: Vec<[f64; 2]>,
    /// 凡例に出す（同じ名前の続きの線・鏡に映した線は false）
    pub legend: bool,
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
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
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
}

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

    /// 決まった範囲
    pub fn range(mut self, lo: f64, hi: f64) -> Axis {
        self.range = Some([lo, hi]);
        self
    }
}

/// 図の中の横線・縦線（エアリー半径・面の位置など）
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rule {
    /// true なら縦線（x = at）、false なら横線（y = at）
    pub vertical: bool,
    pub at: f64,
    pub tone: Tone,
    pub stroke: Stroke,
}

/// カーソルの値を読む軸
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cursor {
    /// 横軸の値で各曲線の縦の値
    #[default]
    X,
    /// 縦軸の値で各曲線の横の値（縦軸が視野・瞳の高さの図）
    Y,
}

/// グラフ 1 枚
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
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
}

/// 凡例の見本 1 つ（色の四角か線の見本と名前）
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Key {
    /// 色（None なら弱い色の線の見本）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tone: Option<Tone>,
    /// 線の見本（None なら色の四角）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<Stroke>,
    pub label: Text,
}

impl Key {
    /// 色の四角
    pub fn tone(t: Tone, label: Text) -> Key {
        Key {
            tone: Some(t),
            stroke: None,
            label,
        }
    }

    /// 線の種類の見本
    pub fn stroke(s: Stroke, label: Text) -> Key {
        Key {
            tone: None,
            stroke: Some(s),
            label,
        }
    }
}

/// 図の見方 1 つ（GUI は札で選び、書き出しは全部を縦に並べる）
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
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
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Figure {
    /// 題（書き出しの見出し）
    pub title: Text,
    /// 図の上の文（解析の注意・要約）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Text>,
    pub views: Vec<View>,
    /// 系の波長 [µm]（[`Tone::Wave`] の色）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub wavelengths: Vec<f64>,
}

impl Figure {
    /// 題と見方 1 つの図（波長は fx から）
    pub fn new(title: Text, fx: &FigureCx, views: Vec<View>) -> Figure {
        Figure {
            title,
            notes: Vec::new(),
            views,
            wavelengths: fx.wavelengths.clone(),
        }
    }

    /// 解析の注意（英語の文）を図の上の文に足す
    pub fn warnings(mut self, w: &[String]) -> Figure {
        self.notes.extend(w.iter().map(|s| Text::new(s.clone())));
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
            ..a.clone()
        };
        Figure {
            title: t(&self.title),
            notes: self.notes.iter().map(t).collect(),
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
        }
    }

    /// 描ける線があるか（無ければ呼び手は表で見せる）
    pub fn has_lines(&self) -> bool {
        self.views.iter().any(|v| {
            v.panels
                .iter()
                .any(|p| p.series.iter().any(|s| !s.segments().is_empty()))
        })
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

/// 数の文字（整数はそのまま、小さい・大きい数は指数、ほかは小数 6 桁まで）
pub fn num(x: f64) -> String {
    if x == x.trunc() && x.abs() < 1e15 {
        format!("{}", x as i64)
    } else if x != 0.0 && (x.abs() < 1e-3 || x.abs() >= 1e6) {
        format!("{x:.5e}")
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
    let k = 10f64.powi(n - 1 - e);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_fills_and_translates() {
        let t = Text::with("Field {} {}", &[&2, &"(0, 1)"]);
        assert_eq!(t.english(), "Field 2 (0, 1)");
        let ja = t.localize(&|k| {
            assert_eq!(k, "Field {} {}");
            "視野 {} {}".to_string()
        });
        assert_eq!(ja, "視野 2 (0, 1)");
        // 訳さない文字は鍵を引かない
        assert_eq!(
            Text::raw("0.5 µm").localize(&|_| panic!("not translated")),
            "0.5 µm"
        );
        assert_eq!(fill("a {} b {}", &["1".into()]), "a 1 b {}");
    }

    #[test]
    fn segments_split_at_nan() {
        let s = Series::xy(
            Text::raw("s"),
            Tone::Index(0),
            &[0.0, 1.0, 2.0, 3.0, 4.0],
            &[1.0, f64::NAN, 2.0, 3.0, f64::NAN],
        );
        assert_eq!(
            s.segments(),
            vec![vec![[0.0, 1.0]], vec![[2.0, 2.0], [3.0, 3.0]]]
        );
    }

    #[test]
    fn names() {
        let fx = FigureCx {
            wavelengths: vec![0.58756],
            fields: vec![[0.0, 14.0]],
        };
        assert_eq!(fx.field_name(1).english(), "Field 1 (0, 14)");
        assert_eq!(fx.field_name(3).english(), "Field 3");
        assert_eq!(fx.wave_name(1).english(), "0.5876 µm");
        assert_eq!(fx.wave_name(2).english(), "Wavelength 2");
        assert_eq!(sig(-1234.5, 2), "-1200");
    }
}
