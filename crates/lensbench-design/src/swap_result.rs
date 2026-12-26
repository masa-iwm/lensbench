//! 差し替え探索の結果の型（[`super`]、JSON の形）

use super::*;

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

/// 最適化した変数
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SwapVar {
    pub name: String,
    pub param: String,
    pub x0: Option<f64>,
    pub x: Option<f64>,
    /// 状態ごとの変数の状態の名前
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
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
    /// 空気の厚さ（`id.t`）・物体面から最初の面まで（`0.t`）・群の移動（`id.shift`）で、展開した系の値の変わった分を足す。状態ごとの変数と面のパラメータは入れない。
    /// 理想レンズと 2 枚組の所は玉（と空気）のブロックに置き換わる（[`Slot::block`]・[`Slot::pair`]）
    pub fn fitted_project(&self, r: &SwapResult) -> lensbench_core::Result<(Project, Vec<String>)> {
        let mut p = self.project(r.i)?;
        let mut notes = Vec::new();
        let Some(fit) = &r.fit else {
            return Ok((p, notes));
        };
        let look = |v: &str, q: &str| self.cat.zmx(v, q);
        let env = Env {
            step_files: None,
            base: self.dir.clone(),
            glass_dirs: self.glass_dirs.clone(),
            catalog: Some(&look),
        };
        let x = expand(
            &p,
            &env,
            &ExpandOpts {
                cache: Some(&self.lenses),
                ..Default::default()
            },
        )?;
        let mut object = None;
        for v in &fit.vars {
            let (Some(val), None) = (v.x, &v.state) else {
                notes.push(format!(
                    "variable {} is not written (per-state value)",
                    v.name
                ));
                continue;
            };
            // 物体面の厚さは、前の空気が決まった後で
            if v.name == "0.t" && p.object_distance.is_some() {
                object = Some(val);
                continue;
            }
            // 展開した系の値 b がブロックの値と同じなら最適化した値をそのまま入れ、違えば（群の移動の入った間隔など）変わった分を足す
            let set = |old: &mut f64, b: f64| *old = if *old == b { val } else { *old + (val - b) };
            let base = var_param(&x.system, &x.gaps, &v.name).and_then(|q| x.system.get_param(q));
            let (id, k) = v.name.rsplit_once('.').unwrap_or((&v.name, ""));
            let ok = match (find_block_mut(&mut p.blocks, id.trim()), k.trim(), base) {
                (Some(Block::Air { t, .. }), "t", Ok(b)) => {
                    set(t, b);
                    true
                }
                (Some(Block::Group { shift, .. }), "shift", Ok(b)) => {
                    set(shift, b);
                    true
                }
                _ => false,
            };
            if !ok {
                notes.push(format!(
                    "variable {} is not written (only air thickness id.t, the object distance 0.t and group shift id.shift)",
                    v.name
                ));
            }
        }
        if let Some(val) = object {
            match lensbench_project::rows::front(&p) {
                Some(front) => p.object_distance = Some(val - front),
                None => notes.push(
                    "variable 0.t is not written (the length before the first surface is not known)"
                        .into(),
                ),
            }
        }
        Ok((p, notes))
    }
}
