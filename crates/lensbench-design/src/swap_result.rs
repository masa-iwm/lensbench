//! 差し替え探索の結果の型（[`super`]、JSON の形）

use super::*;
use crate::swap_write::{holds, object_length, object_writes, Written};
use lensbench_project::doc_ops::find_block;
use lensbench_project::value_at::{ItemAt, ValueAt};

/// 評価関数の小さい順（評価できなかった組は後ろ）、同じなら番号の順
pub fn sort_results(v: &mut [SwapResult]) {
    v.sort_by(|a, b| a.merit().total_cmp(&b.merit()).then(a.i.cmp(&b.i)));
}

/// 差し替え探索の 1 組の結果（JSON はこの形。鍵の並びも同じ）
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SwapResult {
    /// 組の番号（0 始まり）
    pub i: usize,
    pub lenses: Vec<SwapLens>,
    /// 最適化の結果（評価できなければ None で error に理由）
    #[serde(flatten, default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<SwapFit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl SwapResult {
    /// 並べる評価関数（評価できなければ無限大）
    pub fn merit(&self) -> f64 {
        self.fit
            .as_ref()
            .and_then(|f| f.merit)
            .unwrap_or(f64::INFINITY)
    }

    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// 差し替え探索の返事（serve の swap の結果。JSON はこの形で鍵の並びも同じ）。count_only なら
/// count と slots だけ
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct SwapReply {
    /// 組の数
    pub count: usize,
    /// 粗いふるいで残った組の数
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screened: Option<usize>,
    /// 評価した組・失敗した組の数
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<usize>,
    /// 途中で止めた
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancelled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    /// スポットの大きさの単位（ふつうは mm、アフォーカルは角度の単位。状態で違えば空）
    #[serde(default)]
    pub spot_unit: String,
    /// 所ごとの候補
    pub slots: Vec<Vec<SwapCand>>,
    /// 評価関数の順に上位の組
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub results: Option<Vec<SwapResult>>,
}

/// 所の候補の玉
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SwapCand {
    pub vendor: String,
    pub part: String,
    pub reversed: bool,
    /// 2 枚組の後ろの玉
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<SwapPart>,
    /// 置くものの焦点距離（2 枚組なら間の空気の初期値での合成の値）
    pub efl: Option<f64>,
    pub diameter: Option<f64>,
}

impl SwapSearch<'_> {
    /// 評価する状態でのスポットの大きさの単位（[`System::common_image_unit`] と同じ決まり。玉を替えても変わらない）
    pub fn spot_unit(&self) -> lensbench_core::Result<String> {
        let of = |p: &Project| {
            if p.afocal {
                p.afocal_unit.label()
            } else {
                "mm"
            }
        };
        let mut units = Vec::new();
        for n in &self.spec.states {
            units.push(of(&self.base.with_state(n)?));
        }
        let first = *units.first().unwrap_or(&of(&self.base));
        Ok(match units.iter().all(|u| *u == first) {
            true => first.into(),
            false => String::new(),
        })
    }

    /// 所ごとの候補（[`SwapReply::slots`]）
    pub fn slots(&self) -> Vec<Vec<SwapCand>> {
        self.picks
            .iter()
            .map(|v| {
                v.iter()
                    .map(|k| SwapCand {
                        vendor: k.lens.vendor.clone(),
                        part: k.lens.part.clone(),
                        reversed: k.reversed,
                        second: k.second.as_ref().map(SwapPart::of),
                        efl: fin(k.efl),
                        diameter: fin(k.diameter()),
                    })
                    .collect()
            })
            .collect()
    }
}

/// 組の所ごとの玉
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SwapLens {
    pub block: String,
    pub vendor: String,
    pub part: String,
    pub reversed: bool,
    /// 2 枚組の後ろの玉（id は `<block>-2`。前の玉は `<block>-1`、間の空気は `<block>-gap`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<SwapPart>,
    /// 置くものの焦点距離（2 枚組なら間の空気の初期値での合成の値）
    pub efl: Option<f64>,
    pub diameter: Option<f64>,
}

/// 組を最適化した結果（数が有限でなければ None = JSON の null）
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SwapFit {
    pub merit0: Option<f64>,
    pub merit: Option<f64>,
    /// 像の項だけの評価関数
    pub image_merit: Option<f64>,
    /// 採った出発点の番号（starts が無ければ None）
    pub start: Option<usize>,
    pub stop: String,
    pub iterations: usize,
    pub vars: Vec<SwapVar>,
    pub efl: Option<f64>,
    pub total_track: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub states: Option<Vec<SwapState>>,
}

impl SwapFit {
    /// 回した状態の名前。複数の状態で回していなければ、その回の状態 state（無ければ基本だけで空）
    pub fn states_run(&self, state: Option<&str>) -> Vec<String> {
        match &self.states {
            Some(v) => v.iter().map(|s| s.state.clone()).collect(),
            None => state.map(str::to_string).into_iter().collect(),
        }
    }
}

/// 最適化した変数
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SwapVar {
    pub name: String,
    pub param: String,
    pub x0: Option<f64>,
    pub x: Option<f64>,
    /// 名前の空気だけの値（`x` から、群の移動と、合わさったほかの間隔の分を除いたもの。プロジェクトの空気に書ける）。
    /// `x` と同じなら無し
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<f64>,
    /// 状態ごとの変数の状態の名前
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
}

impl SwapVar {
    /// 名前のブロックの項目に書く値
    pub fn own(&self) -> Option<f64> {
        self.own.or(self.x).filter(|x| x.is_finite())
    }
}

/// 状態ごとの像の評価関数と焦点距離
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SwapState {
    pub state: String,
    pub image_merit: Option<f64>,
    pub efl: Option<f64>,
}

/// 有限なら Some（JSON は数、そうでなければ null）
pub(super) fn fin(x: f64) -> Option<f64> {
    x.is_finite().then_some(x)
}

/// 2 枚組の後ろの玉（[`SwapLens::second`]）
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SwapPart {
    pub vendor: String,
    pub part: String,
    pub reversed: bool,
}

impl SwapPart {
    pub(super) fn of(x: &(Candidate, bool)) -> SwapPart {
        SwapPart {
            vendor: x.0.vendor.clone(),
            part: x.0.part.clone(),
            reversed: x.1,
        }
    }
}

impl Pick {
    /// 置くものの径（2 枚組なら大きい方）
    pub fn diameter(&self) -> f64 {
        match &self.second {
            Some((b, _)) => self.lens.diameter.max(b.diameter),
            None => self.lens.diameter,
        }
    }
}

impl SwapSearch<'_> {
    /// 結果 r の組で差し替え、最適化した変数の値を入れたプロジェクトと、入れられなかった変数の説明。入れるのは id のある
    /// 空気の厚さ（`id.t`）・物体面から最初の面まで（`0.t`）・群の移動（`id.shift`）。状態ごとの変数はその状態の値に、
    /// 共通の変数は基本の値と、その値を変えている状態（回した状態だけ）の値に入れる。面のパラメータは入れない。
    /// 理想レンズと 2 枚組の所は玉（と空気）のブロックに置き換わる（[`Slot::block`]・[`Slot::pair`]）
    pub fn fitted_project(&self, r: &SwapResult) -> lensbench_core::Result<(Project, Vec<String>)> {
        let mut p = self.project(r.i)?;
        let mut notes = Vec::new();
        let Some(fit) = &r.fit else {
            return Ok((p, notes));
        };
        // 1 つの状態で回したときの p は、その状態を当てたもの: 基本（当てた値）と、状態の一覧に残るその状態の両方に書く
        let runs = match &self.spec.state {
            Some(n) => vec![Vec::new(), vec![n.clone()]],
            None => vec![self.spec.states.clone()],
        };
        for used in &runs {
            for n in write_vars(&mut p, fit, used) {
                if !notes.contains(&n) {
                    notes.push(n);
                }
            }
        }
        Ok((p, notes))
    }
}

/// 最適化した変数の値を、状態 used で回したものとしてプロジェクト p に書く。書けなかった変数の説明を返す
fn write_vars(p: &mut Project, fit: &SwapFit, used: &[String]) -> Vec<String> {
    let mut notes = Vec::new();
    // 物体面の厚さは、前の空気が決まった後で
    let (object, blocks): (Vec<&SwapVar>, Vec<&SwapVar>) =
        (fit.vars.iter()).partition(|v| v.name == "0.t" && p.object_distance.is_some());
    for v in blocks {
        let (id, k) = v.name.rsplit_once('.').unwrap_or((&v.name, ""));
        let (id, k) = (id.trim(), k.trim());
        let known = matches!(
            (find_block_mut(&mut p.blocks, id), k),
            (Some(Block::Air { .. }), "t") | (Some(Block::Group { .. }), "shift")
        );
        let Some(x) = v.own().filter(|_| known) else {
            notes.push(format!(
                "variable {} is not written (only air thickness id.t, the object distance 0.t and group shift id.shift)",
                v.name
            ));
            continue;
        };
        let at = ValueAt::Item(ItemAt {
            block: id.into(),
            item: k.into(),
        });
        let to = Written::of(p, used, v.state.as_deref(), &at);
        if to.base {
            match find_block_mut(&mut p.blocks, id) {
                Some(Block::Air { t, .. }) => *t = x,
                Some(Block::Group { shift, .. }) => *shift = x,
                _ => {}
            }
        }
        for st in p.states.iter_mut().filter(|s| to.states.contains(&s.name)) {
            let set = st.set.entry(id.to_string()).or_default();
            set.insert(k.to_string(), json!(x));
        }
        if !holds(p, used, v, |q| match find_block(&q.blocks, id) {
            Some(Block::Air { t, .. }) => Some(*t),
            Some(Block::Group { shift, .. }) => Some(*shift),
            _ => None,
        }) {
            notes.push(picked_note(&v.name));
        }
    }
    for v in object {
        let put =
            v.x.and_then(|x| object_writes(p, used, v.state.as_deref(), x));
        let Some((base, states)) = put else {
            notes.push(
                "variable 0.t is not written (the length before the first surface is not known)"
                    .into(),
            );
            continue;
        };
        p.object_distance = base.or(p.object_distance);
        for (n, d) in states {
            for st in p.states.iter_mut().filter(|s| s.name == n) {
                st.system.insert("object_distance".into(), json!(d));
            }
        }
        if !holds(p, used, v, object_length) {
            notes.push(picked_note(&v.name));
        }
    }
    notes
}

fn picked_note(name: &str) -> String {
    format!("variable {name} does not reach every state (a state picks the value up from another state)")
}
