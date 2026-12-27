//! 処方の表から始める窓の中身: 貼った文字と読み方、読めた表の値と作った系の値の並び、開く文書。
//! 表の読み方は [`lensbench_docedit::lens_table`]

use lensbench_docedit::lens_table::{build, read, Built, Check, ConicMeaning, Options, Quantity};
use lensbench_gui_base::i18n::{tr, trf};
use serde_json::{json, Value};

/// 窓の様子
#[derive(Default)]
pub struct TableAsk {
    /// 貼った文字
    pub text: String,
    /// 文書の名前（表に題があればその題）
    pub name: String,
    /// 有効径を面の開口にしない
    pub no_apertures: bool,
    pub conic: ConicMeaning,
    /// 窓に別の表がある間に開こうとして、開かなかったファイルの名前
    pub skipped: Vec<String>,
    /// 最後に読んだ文字と読み方、その結果
    got: Option<(Key, Result<Read, String>)>,
}

type Key = (String, String, bool, ConicMeaning);

/// 読めた表
pub struct Read {
    pub surfaces: usize,
    built: Built,
    /// 読めなかった行（行の番号と中身）
    pub unread: Vec<(usize, String)>,
}

/// 確かめの 1 行: 状態・量・表の値・作った系の値・ずれているか
#[derive(Debug, Clone, PartialEq)]
pub struct CheckRow {
    pub state: String,
    pub quantity: String,
    pub stated: String,
    pub value: String,
    pub differs: bool,
}

impl TableAsk {
    /// 名前 name の文字 text を読む窓
    pub fn of(name: &str, text: String) -> TableAsk {
        TableAsk {
            text,
            name: name.to_string(),
            ..Default::default()
        }
    }

    /// 窓にまだ何も書いていないか（ほかの表に替えてよいか）
    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// 開かなかったファイルの知らせ
    pub fn skipped_note(&self) -> Option<String> {
        let l = &self.skipped;
        (!l.is_empty()).then(|| trf("Not opened (one table at a time): {}", &[&l.join(", ")]))
    }

    /// 今の文字を今の読み方で読んだ結果（同じ文字は読み直さない）。何も貼っていなければ None
    pub fn read(&mut self) -> Option<&Result<Read, String>> {
        if self.is_blank() {
            return None;
        }
        let same = self.got.as_ref().is_some_and(|((t, n, a, c), _)| {
            *t == self.text && *n == self.name && *a == self.no_apertures && *c == self.conic
        });
        if !same {
            let key = (
                self.text.clone(),
                self.name.clone(),
                self.no_apertures,
                self.conic,
            );
            let o = Options {
                apertures: !self.no_apertures,
                conic: self.conic,
            };
            self.got = Some((key, make(&self.text, &self.name, o)));
        }
        self.got.as_ref().map(|x| &x.1)
    }

    /// 開く文書（開く側に渡す、ファイルを読んだ答えの形）。読めていなければ None
    pub fn answer(&mut self) -> Option<Value> {
        let r = self.read()?.as_ref().ok()?;
        let states = &r.built.states;
        let said = match states.is_empty() {
            true => trf(
                "Made a system of {} surfaces from the table",
                &[&r.surfaces],
            ),
            false => trf(
                "Made a system of {} surfaces from the table, with the states {}",
                &[&r.surfaces, &states.join(", ")],
            ),
        };
        Some(json!({"doc": r.built.project, "states": states, "said": said}))
    }
}

fn make(text: &str, name: &str, o: Options) -> Result<Read, String> {
    let t = read(text)?;
    let name = match name.trim() {
        "" => tr("Lens table"),
        n => n,
    };
    Ok(Read {
        surfaces: t.rows.len(),
        built: build(&t, name, o)?,
        unread: t.unread,
    })
}

impl Read {
    /// 読めた物の要点
    pub fn summary(&self) -> String {
        let n = self.surfaces;
        match self.built.states.is_empty() {
            true => trf("{} surfaces", &[&n]),
            false => trf(
                "{} surfaces, states: {}",
                &[&n, &self.built.states.join(", ")],
            ),
        }
    }

    /// 注意と、読めなかった行
    pub fn warnings(&self) -> Vec<String> {
        let notes = self.built.notes.iter().map(|n| lensbench_core::i18n::tr(n));
        let unread = (self.unread.iter()).map(|(n, t)| trf("Line {} was not read: {}", &[n, t]));
        notes.chain(unread).collect()
    }

    /// 作った系の値と、表に書いてある値
    pub fn checks(&self) -> Vec<CheckRow> {
        self.built.checks.iter().flat_map(rows).collect()
    }
}

fn rows(c: &Check) -> Vec<CheckRow> {
    let state = c.state.clone().unwrap_or_default();
    let one = |quantity: &str, stated: Option<f64>, value: f64, differs: bool| CheckRow {
        state: state.clone(),
        quantity: quantity.to_string(),
        stated: stated.map_or_else(String::new, short),
        value: short(value),
        differs,
    };
    let mut v: Vec<CheckRow> = (c.items.iter())
        .map(|i| one(label(i.quantity), i.stated, i.value, i.differs))
        .collect();
    v.push(one(
        tr("Image plane to paraxial image [mm]"),
        None,
        c.paraxial_image_shift,
        false,
    ));
    v
}

fn short(x: f64) -> String {
    if !x.is_finite() {
        return "∞".into();
    }
    // 近軸像のずれのような小さい値も桁が残るように
    let s = match x.abs() < 0.01 && x != 0.0 {
        true => format!("{x:.2e}"),
        false => format!("{x:.4}"),
    };
    match s.contains('e') {
        true => s,
        false => s.trim_end_matches('0').trim_end_matches('.').to_string(),
    }
}

/// 量の名前
fn label(q: Quantity) -> &'static str {
    match q {
        Quantity::FocalLength => tr("Focal length [mm]"),
        Quantity::FNumber => tr("F-number"),
        Quantity::HalfAngle => tr("Half field angle [deg]"),
        Quantity::ImageHeight => tr("Image height [mm]"),
        Quantity::TotalLength => tr("Total length [mm]"),
        Quantity::BackFocus => tr("Back focus [mm]"),
        Quantity::Magnification => tr("Magnification"),
        Quantity::ObjectDistance => tr("Object distance [mm]"),
        Quantity::ObjectToImage => tr("Object to image [mm]"),
        Quantity::StopDiameter => tr("Stop diameter [mm]"),
    }
}

/// 円錐係数の列の意味の選択肢
pub fn conics() -> [(ConicMeaning, &'static str); 3] {
    [
        (ConicMeaning::Auto, tr("Automatic")),
        (ConicMeaning::K, tr("K (0 is a sphere)")),
        (ConicMeaning::OnePlusK, tr("1 + K (1 is a sphere)")),
    ]
}

/// 窓の題・貼る欄の説明
pub fn title() -> &'static str {
    tr("New from a prescription table")
}

pub fn hint() -> &'static str {
    tr("Paste the tables of a patent (surfaces, aspheric coefficients, variable spaces) one after another, or open an Optical Bench text file. Each zoom or focus position becomes a state, and the glasses become model glasses")
}

/// 開いた後の案内
pub fn next() -> &'static str {
    tr("After opening: make a zoom or focus motion from the … menu of the States table, and look for real glasses from the material boxes")
}

/// 処方の表の文字のファイルか（名前の拡張子から）
pub fn is_table(p: &std::path::Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("txt"))
}
