//! 機構部品の詳しい形（品の公式の STEP を三角形にしたもの）。
//!
//! 部品に STEP のファイル（[`lensbench_core::mech::MechPart::step`]）があり、3D の書き出し・表示で詳しい形を選ぶと
//! （[`crate::mesh::Options3D::mech_detail`]・[`crate::step::OptionsStep::mech_detail`] に読み手 [`Details`] を渡す）、
//! 簡易外形の代わりにこの三角形で描く。STEP を読んで三角形にするのは重いので、この crate では行わず、呼ぶ側
//! （CLI・GUI・serve）が lensbench-cad の読み手を渡す（以前はプロセス全体の読み手を 1 回だけ決める形で、
//! 決め忘れると黙って簡易外形になった）。読めない部品は簡易外形のまま描く。
use lensbench_core::math::V3;
use std::sync::Arc;

/// 部品の座標 [mm] の三角形（簡易外形と同じ座標: z は部品の端から光軸の向き）
#[derive(Debug, Clone, Default)]
pub struct Detail {
    pub tris: Vec<[V3; 3]>,
    /// 元の STEP（STEP の書き出しで立体を写す。[`crate::step_embed`]）
    pub step: Option<crate::step_embed::StepSource>,
    /// 三角形にできずに除いた面の数（同じ殻を何度も置いた STEP でも、殻の面は 1 回だけ数える）
    pub missing: usize,
}

/// 光軸を折る部品（`MechPart::fold_with`）の詳しい形の置き方。部品の座標は系に置いた入る側の部品の座標
/// （lensbench-catalog の `step::fold_shell_poses`）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fold {
    /// 品の入る口から入る（素子の表が外に出たマウント `MechPart::open_front` はいつもこちら。部品の座標が向きを持つ）
    Entering,
    /// 出る口から入る（折るだけの部品を `reversed` で置いた）
    Reversed,
    /// 素通りの軸の向こうの口から入る（素通りもする部品 `MechPart::fold_through` を `reversed` で置いた）
    Opposite,
}

/// 詳しい形の読み手: STEP のファイルと保持径の手がかり [mm]（部品の保持径。品を測ったときと同じ光軸で置くため。
/// lensbench-catalog の `step::read_step`）と、光軸を折る部品の置き方（None は同軸の部品）→ 詳しい形（読めなければ None）
pub trait DetailSource: Send + Sync {
    fn load(&self, path: &str, hold: Option<f64>, fold: Option<Fold>) -> Option<Arc<Detail>>;
}

impl<F: Fn(&str, Option<f64>, Option<Fold>) -> Option<Arc<Detail>> + Send + Sync> DetailSource
    for F
{
    fn load(&self, path: &str, hold: Option<f64>, fold: Option<Fold>) -> Option<Arc<Detail>> {
        self(path, hold, fold)
    }
}

/// 書き出し・表示の設定に持たせる読み手
#[derive(Clone)]
pub struct Details(pub Arc<dyn DetailSource>);

impl Details {
    pub fn new(src: impl DetailSource + 'static) -> Details {
        Details(Arc::new(src))
    }

    /// STEP のファイルの詳しい形（空のパス・読めなければ None。`hold`・`fold` は [`DetailSource::load`]）
    pub fn load(&self, path: &str, hold: Option<f64>, fold: Option<Fold>) -> Option<Arc<Detail>> {
        if path.is_empty() {
            return None;
        }
        self.0.load(path, hold, fold)
    }

    /// 機構部品の詳しい形（[`Details::load`]。STEP の無い部品・読めなければ None）
    pub fn of(&self, m: &crate::scene::MechShape) -> Option<Arc<Detail>> {
        let (path, _) = m.step.as_ref()?;
        self.load(path, m.hold, m.fold)
    }

    /// 部品ごとに、簡易外形を描かないか: 詳しい形を描く光軸を折る部品の対の枝（その形は詳しい形に入っている）
    pub fn hidden(&self, ms: &[crate::scene::MechShape]) -> Vec<bool> {
        let shown: std::collections::HashSet<&str> = ms
            .iter()
            .filter(|m| m.fold.is_some() && self.of(m).is_some())
            .map(|m| m.name.as_str())
            .collect();
        ms.iter()
            .map(|m| m.step.is_none() && shown.contains(m.fold_with.as_str()))
            .collect()
    }

    /// 簡易外形で描く部品（詳しい形が無いか、STEP を読めない部品。[`Details::hidden`] の枝は数えない）
    pub fn simple<'a>(
        &self,
        ms: &'a [crate::scene::MechShape],
    ) -> Vec<&'a crate::scene::MechShape> {
        let hidden = self.hidden(ms);
        ms.iter()
            .zip(hidden)
            .filter(|(m, h)| !h && self.of(m).is_none())
            .map(|(m, _)| m)
            .collect()
    }

    /// 詳しい形で描けずに除いた面のある部品の名前と、面の数（重ねた構成の同じ部品は 1 つに数える）
    pub fn missing(&self, ms: &[crate::scene::MechShape]) -> Vec<(String, usize)> {
        let mut out: Vec<(String, usize)> = Vec::new();
        for m in ms {
            let n = self.of(m).map_or(0, |d| d.missing);
            if n > 0 && !out.iter().any(|o| o.0 == m.name) {
                out.push((m.name.clone(), n));
            }
        }
        out
    }
}

/// 詳しい形から除いた面のある部品の断り（無ければ None）
pub(crate) fn missing_note(ms: &[(String, usize)]) -> Option<String> {
    let names: Vec<String> = ms.iter().map(|(m, n)| format!("{m} ({n})")).collect();
    (!names.is_empty()).then(|| {
        format!(
            "{} face(s) of the detailed shapes could not be drawn and are left out: {}",
            ms.iter().map(|m| m.1).sum::<usize>(),
            names.join(", ")
        )
    })
}

/// 詳しい形を頼まれたのに簡易外形で書いた部品の断り（無ければ None）。光軸を折る部品の 2 つの枝は 1 つに、
/// 重ねた構成の同じ部品も 1 つに数える
pub(crate) fn simple_note(ms: &[&crate::scene::MechShape]) -> Option<String> {
    let mut names: Vec<&str> = Vec::new();
    for m in ms {
        if !names.contains(&m.name.as_str())
            && (m.fold_with.is_empty() || !names.contains(&m.fold_with.as_str()))
        {
            names.push(&m.name);
        }
    }
    (!names.is_empty()).then(|| {
        format!(
            "{} mechanical part(s) are written as the simple outline, not the detailed shape (no readable STEP has been fetched for them): {}",
            names.len(),
            names.join(", ")
        )
    })
}

impl std::fmt::Debug for Details {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Details(..)")
    }
}
