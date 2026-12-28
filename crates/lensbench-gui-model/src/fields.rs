//! 設定の欄の並びの型。どの欄をどの順に出し、値をどう読み書きするかを [`Row`] の並びで表す（描くのは各 GUI）。
//!
//! 値の持ち主 `T` は下書き（要素なら `ElemDoc`、面の並びの面なら `SurfRow`）。読み書きは関数で持ち、同じ形の欄が
//! 並ぶとき（x・y など）は番号 [`Row::i`] を渡す。欄の並びは [`PartialEq`] で比べられ、違えば作り直す（値だけの変化は同じ）

use std::borrow::Cow;

use lensbench_gui_base::num::{max_of, Step};

/// 下限の無い数（長さと角度は、上限と同じ大きさまで）
pub const ANY: f64 = f64::NEG_INFINITY;
/// 0 にできない長さ（半径など）の下限 [mm]
pub const SOME: f64 = 0.001;

/// 図の寸法 g（[`lensbench_docedit::selection::Gap::index`]）の刻みの種類。物体距離だけは桁の幅が広い
pub fn gap_step(g: usize) -> Step {
    if g == lensbench_docedit::selection::OBJECT_GAP {
        Step::Digits
    } else {
        Step::Gap
    }
}

/// 欄 1 つ
#[derive(Debug, Clone)]
pub struct Row<T> {
    /// 名前（訳した字）
    pub name: Cow<'static, str>,
    /// 1 つの画面に同じ名前の欄が並ぶときに見分ける名前（空なら [`Row::name`]）
    pub full: &'static str,
    /// 説明（空なら無し）
    pub hint: Cow<'static, str>,
    /// 読み書きの関数に渡す番号
    pub i: usize,
    /// 今は変えられない（カタログの品の値を見せるだけ）
    pub fixed: bool,
    pub kind: Kind<T>,
}

/// 欄の種類と読み書き
#[derive(Debug, Clone)]
pub enum Kind<T> {
    /// 補足の断り書き（名前がその字）
    Note,
    /// 欄の代わりの字（名前がその字）
    Text,
    Num(Num<T>),
    Check {
        get: fn(&T, usize) -> bool,
        set: fn(&mut T, usize, bool),
    },
    /// 一覧から選ぶ（番号は `all` の順）
    Pick {
        all: Vec<&'static str>,
        get: fn(&T, usize) -> Option<usize>,
        set: fn(&mut T, usize, usize),
    },
    /// 字の欄
    Word {
        list: List,
        /// 空のときに見せる字
        empty: &'static str,
        get: fn(&T, usize) -> String,
        set: fn(&mut T, usize, String),
    },
    /// 押すと値が変わるボタン（名前は行の頭の字）
    Button {
        label: &'static str,
        /// 名前が欄の名前でなく、断り書き（長い文）
        about: bool,
        run: fn(&mut T) -> Result<(), String>,
    },
    /// 1 行にまとめて描ける欄（まとめないなら 1 つずつ）
    Many(Many, Vec<Row<T>>),
}

/// 数の欄
#[derive(Debug, Clone)]
pub struct Num<T> {
    /// 単位（無ければ空）
    pub unit: &'static str,
    pub min: f64,
    pub max: f64,
    pub step: Step,
    /// 見せる小数の桁の上限
    pub decimals: Option<usize>,
    pub get: fn(&T, usize) -> f64,
    pub set: fn(&mut T, usize, f64),
}

/// 字の欄の候補
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    /// ガラス
    Glass,
    /// 膜
    Coat,
    /// 候補なし
    Free,
}

/// [`Kind::Many`] のまとめ方
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Many {
    /// 数と、それを自動で決めるチェック
    Auto,
    /// 最初と最後の番号
    Range,
    /// 実部と虚部
    Complex,
    /// 材料の名前と厚さ
    Plate,
}

impl<T> Row<T> {
    pub fn new(name: impl Into<Cow<'static, str>>, kind: Kind<T>) -> Row<T> {
        Row {
            name: name.into(),
            full: "",
            hint: "".into(),
            i: 0,
            fixed: false,
            kind,
        }
    }

    pub fn note(text: impl Into<Cow<'static, str>>) -> Row<T> {
        Row::new(text, Kind::Note)
    }

    /// 数の欄。`min` より小さい数と、ありえない大きさの長さ・角度（[`max_of`]）は書けない
    pub fn num(
        (name, unit, min): (&'static str, &'static str, f64),
        get: fn(&T, usize) -> f64,
        set: fn(&mut T, usize, f64),
    ) -> Row<T> {
        Row::new(
            name,
            Kind::Num(Num {
                unit,
                min: min.max(-max_of(unit)),
                max: max_of(unit),
                step: Step::Digits,
                decimals: Some(4),
                get,
                set,
            }),
        )
    }

    /// `min` から `max` までの整数の欄
    pub fn int(
        (name, min, max): (&'static str, f64, f64),
        get: fn(&T, usize) -> f64,
        set: fn(&mut T, usize, f64),
    ) -> Row<T> {
        Row::num((name, "", min), get, set).with(|n| {
            n.max = max;
            n.step = Step::Int;
            n.decimals = None;
        })
    }

    pub fn check(
        name: &'static str,
        get: fn(&T, usize) -> bool,
        set: fn(&mut T, usize, bool),
    ) -> Row<T> {
        Row::new(name, Kind::Check { get, set })
    }

    pub fn pick(
        name: &'static str,
        all: Vec<&'static str>,
        get: fn(&T, usize) -> Option<usize>,
        set: fn(&mut T, usize, usize),
    ) -> Row<T> {
        Row::new(name, Kind::Pick { all, get, set })
    }

    pub fn word(
        (name, empty): (impl Into<Cow<'static, str>>, &'static str),
        list: List,
        get: fn(&T, usize) -> String,
        set: fn(&mut T, usize, String),
    ) -> Row<T> {
        Row::new(
            name,
            Kind::Word {
                list,
                empty,
                get,
                set,
            },
        )
    }

    pub fn hint(mut self, hint: impl Into<Cow<'static, str>>) -> Row<T> {
        self.hint = hint.into();
        self
    }

    pub fn full(mut self, full: &'static str) -> Row<T> {
        self.full = full;
        self
    }

    pub fn at(mut self, i: usize) -> Row<T> {
        self.i = i;
        self
    }

    pub fn fixed(mut self, on: bool) -> Row<T> {
        self.fixed = on;
        self
    }

    /// 数の欄の決まりを変える
    pub fn with(mut self, f: impl FnOnce(&mut Num<T>)) -> Row<T> {
        if let Kind::Num(n) = &mut self.kind {
            f(n);
        }
        self
    }

    /// 刻みの種類を決めた数の欄
    pub fn step(self, step: Step) -> Row<T> {
        self.with(|n| n.step = step)
    }

    /// 上限のある数の欄
    pub fn up_to(self, max: f64) -> Row<T> {
        self.with(|n| n.max = max)
    }

    /// 見分けられる名前
    pub fn full_name(&self) -> &str {
        if self.full.is_empty() {
            &self.name
        } else {
            self.full
        }
    }

    /// 欄の種類の番号（関数は比べない。同じ種類の値の欄は、名前と番号で決まる）
    fn tag(&self) -> (u8, &'static str) {
        match &self.kind {
            Kind::Note | Kind::Text => (0, ""),
            Kind::Num(n) => (1, n.unit),
            Kind::Check { .. } => (2, ""),
            Kind::Pick { .. } => (3, ""),
            Kind::Word { empty, .. } => (4, empty),
            Kind::Button { label, .. } => (5, label),
            Kind::Many(..) => (6, ""),
        }
    }
}

impl<T> PartialEq for Row<T> {
    fn eq(&self, o: &Row<T>) -> bool {
        let of = |r: &Row<T>| (r.i, r.fixed, r.full, r.tag());
        self.name == o.name
            && of(self) == of(o)
            && match (&self.kind, &o.kind) {
                (Kind::Many(m, a), Kind::Many(n, b)) => m == n && a == b,
                (Kind::Num(a), Kind::Num(b)) => (a.min, a.max) == (b.min, b.max),
                (Kind::Pick { all: a, .. }, Kind::Pick { all: b, .. }) => a == b,
                _ => true,
            }
    }
}
