//! 右の設定の表面の仕上げの欄の決まり: 付ける所・反射率・散乱の選びと、選び直したときの値。散乱と光を通さない面の
//! 反射率を、要素の面・玉の縁・機構部品に付ける。値は文書の面の行・玉の縁・機構部品の項目にある

use lensbench_core::scatter::{Scatter, ScatterModel, ScatterSide};
use lensbench_docedit::beam_doc::{
    elem_ids, elem_types, finish_ops, finishes, free_finish, lens_ids, scatter_label,
};
use lensbench_docedit::selection::{FinishAt, Selection};
use lensbench_gui_base::i18n::tr;
use lensbench_project::doc_ops::DocOp;
use lensbench_project::finish::FinishSpec;
use lensbench_project::Project;

use crate::lens_data::{face_of, Row};

/// 対象の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kinds {
    Face,
    Edge,
    Mech,
}

impl Kinds {
    pub fn of(at: &FinishAt) -> Kinds {
        match at {
            FinishAt::Face(..) => Kinds::Face,
            FinishAt::Edge(_) => Kinds::Edge,
            FinishAt::Mech(_) => Kinds::Mech,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kinds::Face => tr("Surface"),
            Kinds::Edge => tr("Lens edge"),
            Kinds::Mech => tr("Mechanical part"),
        }
    }

    /// 選べる種類（付ける物の無い種類は選べない）
    pub fn choices(p: &Project) -> [(Kinds, bool); 3] {
        [
            (Kinds::Face, !elem_ids(p).is_empty()),
            (Kinds::Edge, !lens_ids(p).is_empty()),
            (Kinds::Mech, !p.mechanics.is_empty()),
        ]
    }

    /// 付ける所 at を、この種類の所にする（前の要素に付けられればそのまま、でなければ種類の最初の物。無ければ None）
    pub fn at(self, p: &Project, at: &FinishAt) -> Option<FinishAt> {
        if Kinds::of(at) == self {
            return Some(at.clone());
        }
        let keep = |v: Vec<String>| {
            let same = v.iter().position(|x| x == name(at));
            v.into_iter().nth(same.unwrap_or(0))
        };
        match self {
            Kinds::Face => keep(elem_ids(p)).map(|id| FinishAt::Face(id, 0)),
            Kinds::Edge => keep(lens_ids(p)).map(FinishAt::Edge),
            Kinds::Mech => p.mechanics.first().map(|m| FinishAt::Mech(m.name.clone())),
        }
    }

    /// 名前の行の見出し
    pub fn name_label(self) -> &'static str {
        match self {
            Kinds::Face | Kinds::Edge => tr("Element"),
            Kinds::Mech => tr("Mechanical part"),
        }
    }

    /// 名前の選び（要素・玉・機構部品）
    pub fn names(self, p: &Project) -> Vec<String> {
        match self {
            Kinds::Face => elem_ids(p),
            Kinds::Edge => lens_ids(p),
            Kinds::Mech => p.mechanics.iter().map(|m| m.name.clone()).collect(),
        }
    }
}

/// 付ける所の要素・機構部品の名前
pub fn name(at: &FinishAt) -> &str {
    match at {
        FinishAt::Face(n, _) | FinishAt::Edge(n) | FinishAt::Mech(n) => n,
    }
}

/// 付ける所 at の名前を n にする（面の番号は残す）
pub fn named(at: &FinishAt, n: String) -> FinishAt {
    match at {
        FinishAt::Face(_, k) => FinishAt::Face(n, *k),
        FinishAt::Edge(_) => FinishAt::Edge(n),
        FinishAt::Mech(_) => FinishAt::Mech(n),
    }
}

/// 散乱の向きの選び
pub const SIDES: [ScatterSide; 3] = [
    ScatterSide::Both,
    ScatterSide::Reflect,
    ScatterSide::Transmit,
];

/// 散乱のモデルの選び（None は散乱なし）
pub const MODELS: [Option<ScatterModel>; 4] = [
    None,
    Some(ScatterModel::Lambert),
    Some(ScatterModel::Gauss),
    Some(ScatterModel::Abg),
];

pub fn model_label(m: Option<ScatterModel>) -> &'static str {
    m.map_or(tr("(none)"), scatter_label)
}

/// 文書 p の、所 at の仕上げ
pub fn find(p: &Project, at: &FinishAt) -> Option<FinishSpec> {
    let list = finishes(p).ok()?;
    list.into_iter()
        .find(|f| FinishAt::of(f).as_ref() == Some(at))
}

pub fn side_label(s: ScatterSide) -> &'static str {
    match s {
        ScatterSide::Both => tr("Reflect and transmit"),
        ScatterSide::Reflect => tr("Reflect only"),
        ScatterSide::Transmit => tr("Transmit only"),
    }
}

/// 所 at に反射率を書けるか（光を通さない面だけ: 絞りの板・玉の縁・機構部品。光学面の反射はコーティングで決まる）
pub fn takes_reflectance(p: &Project, at: &FinishAt) -> bool {
    match at {
        FinishAt::Face(id, _) => elem_types(p).iter().any(|(x, ty)| x == id && ty == "stop"),
        FinishAt::Edge(_) | FinishAt::Mech(_) => true,
    }
}

/// モデル m の散乱の初めの値（向きは side）
fn scatter_of(m: ScatterModel, on: ScatterSide) -> Scatter {
    match m {
        ScatterModel::Lambert => Scatter {
            on,
            ..Scatter::lambert(0.01)
        },
        ScatterModel::Gauss => Scatter {
            model: m,
            fraction: 0.01,
            sigma: 0.05,
            on,
            ..Default::default()
        },
        ScatterModel::Abg => Scatter {
            model: m,
            a: 1e-3,
            b: 1e-3,
            g: 2.0,
            on,
            ..Default::default()
        },
    }
}

/// 所 at に新しく付ける仕上げ（Lambert の散乱 1 %）
pub fn fresh(at: &FinishAt) -> FinishSpec {
    let mut f = FinishSpec {
        scatter: Some(scatter_of(ScatterModel::Lambert, ScatterSide::Both)),
        ..Default::default()
    };
    at.put(&mut f);
    f
}

/// 仕上げ f の付ける所を to にする（反射率を書けない所なら外し、何も無くなれば散乱を入れる）
pub fn move_to(p: &Project, f: &mut FinishSpec, to: &FinishAt) {
    to.put(f);
    if !takes_reflectance(p, to) {
        f.reflect = None;
        let s = || scatter_of(ScatterModel::Lambert, ScatterSide::Both);
        f.scatter.get_or_insert_with(s);
    }
}

/// 反射率を付け外しできるか（散乱が無ければ外せない。何も無い仕上げは残らない）
pub fn can_drop_reflectance(f: &FinishSpec) -> bool {
    f.reflect.is_none() || f.scatter.is_some()
}

/// 反射率を付ける（初めの値は 4 %）・外す
pub fn set_reflectance(f: &mut FinishSpec, on: bool) {
    if on != f.reflect.is_some() {
        f.reflect = on.then_some(0.04);
    }
}

/// 散乱のモデル m を選べるか（散乱も反射率も無い仕上げは残らない）
pub fn can_choose(f: &FinishSpec, m: Option<ScatterModel>) -> bool {
    m.is_some() || f.reflect.is_some()
}

/// 散乱のモデルを m にする（変われば初めの値にし、向きは残す）
pub fn set_model(f: &mut FinishSpec, m: Option<ScatterModel>) {
    if m != f.scatter.as_ref().map(|s| s.model) {
        let on = f.scatter.as_ref().map(|s| s.on).unwrap_or_default();
        f.scatter = m.map(|m| scatter_of(m, on));
    }
}

/// 散乱した光が偏光を失うかを on にする（モデルの既定と同じなら書かない）
pub fn set_depolarizes(s: &mut Scatter, on: bool) {
    s.depolarize = None;
    s.depolarize = (on != s.depolarizes()).then_some(on);
}

/// 散乱の数 1 つ: 名前・説明・範囲と、値
pub struct Num {
    pub name: &'static str,
    pub hint: &'static str,
    pub range: (f64, f64),
    pub value: fn(&mut Scatter) -> &mut f64,
}

/// モデル m の数の並び
pub fn nums(m: ScatterModel) -> Vec<Num> {
    let one = |name, hint, range, value| Num {
        name,
        hint,
        range,
        value,
    };
    let fraction = || {
        let hint = tr("Fraction of the light that scatters (0 to 1)");
        one(tr("Fraction"), hint, (0.0, 1.0), |s| &mut s.fraction)
    };
    match m {
        ScatterModel::Lambert => vec![fraction()],
        ScatterModel::Gauss => {
            let hint = tr("Width of the Gaussian in direction cosine space");
            let sigma = one("σ", hint, (1e-6, f64::INFINITY), |s| &mut s.sigma);
            vec![fraction(), sigma]
        }
        ScatterModel::Abg => {
            let hint = tr(
                "BSDF = A / (B + |β − β0|^g) [1/sr]; the scattered fraction follows from the BSDF",
            );
            vec![
                one("A", hint, (0.0, f64::INFINITY), |s| &mut s.a),
                one("B", hint, (1e-12, f64::INFINITY), |s| &mut s.b),
                one("g", hint, (0.0, 10.0), |s| &mut s.g),
            ]
        }
    }
}

/// 今の系の面と要素の対応
pub struct Faces<'a> {
    /// 選びの面を探す要素の id と、`ids` と同じ順の面の範囲
    pub ids: &'a [String],
    pub spans: &'a [Option<[usize; 2]>],
    pub rows: &'a [Row],
    /// 光束が中で折り返す要素の、面の行と折り返す前の要素の面の番号
    pub turned: &'a [(String, Vec<[usize; 2]>)],
}

impl Faces<'_> {
    /// 選んでいる面の、要素の面の番号（座標ブレークを除く。光束が中で折り返す要素では折り返す前の面の番号）
    fn picked(&self, sel: &Selection) -> Option<usize> {
        let j = sel.face_row(self.ids, self.spans)?;
        let id = sel.face()?.elem.as_ref()?;
        let turned = self.turned.iter().find(|(n, _)| n == id);
        match turned.and_then(|(_, v)| v.iter().find(|x| x[0] == j)) {
            Some(x) => Some(x[1]),
            None => face_of(self.rows, self.spans, j).map(|(_, i)| i),
        }
    }
}

/// 新しい仕上げを付ける所: 選んでいる機構部品・面・要素、無ければ（もう付いていれば）空いた所。残っていなければ None
pub fn place(p: &Project, sel: &Selection, s: &Faces) -> Option<FinishAt> {
    let on_elem = |id: &str, k: usize| {
        let known = elem_ids(p).iter().any(|x| x == id);
        known.then(|| FinishAt::Face(id.to_string(), k))
    };
    let mech = sel.shown_mech().map(|m| FinishAt::Mech(m.to_string()));
    let face = (sel.shown_face()).and_then(|f| on_elem(f.elem.as_deref()?, s.picked(sel)?));
    let elem = sel.elem().and_then(|id| on_elem(id, 0));
    free_finish(p, mech.or(face).or(elem))
}

/// tour の見本: 最初の玉の縁を黒く塗り（反射率 4 %）、最初の要素の面に Lambert の散乱（1 %）を置く操作
pub fn tour_sample(p: &Project) -> Result<Vec<DocOp>, String> {
    let mut v = Vec::new();
    if let Some(l) = lens_ids(p).first() {
        let mut f = FinishSpec {
            reflect: Some(0.04),
            ..Default::default()
        };
        FinishAt::Edge(l.clone()).put(&mut f);
        v.push(f);
    }
    if let Some(b) = elem_ids(p).first() {
        v.push(fresh(&FinishAt::Face(b.clone(), 0)));
    }
    finish_ops(p, &v).map(|(ops, _)| ops)
}
