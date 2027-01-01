//! カタログの部品の区画の決まり: 絞り込みの条件・並べ方・選んだ品と、一覧と選んだ品の欄の高さの分け方。
//! 一覧の行の型・絞り込みの実行・描き方は GUI の側

use crate::i18n::{tr, trf};
use lensbench_core::text::fmt_num;
use serde::{Deserialize, Serialize};

/// 下限・上限（None は制限なし）。NaN の値は制限があれば外す
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Range {
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Range {
    pub fn contains(&self, x: f64) -> bool {
        if self.min.is_none() && self.max.is_none() {
            return true;
        }
        !x.is_nan() && self.min.is_none_or(|m| x >= m) && self.max.is_none_or(|m| x <= m)
    }

    /// 「10–100 mm」「≥ 10 mm」「≤ 100 mm」（制限が無ければ None）
    fn text(&self) -> Option<String> {
        Some(match (self.min, self.max) {
            (None, None) => return None,
            (Some(a), Some(b)) => format!("{}–{} mm", fmt_num(a), fmt_num(b)),
            (Some(a), None) => format!("≥ {} mm", fmt_num(a)),
            (None, Some(b)) => format!("≤ {} mm", fmt_num(b)),
        })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sign {
    #[default]
    Any,
    Positive,
    Negative,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LensSort {
    #[default]
    Vendor,
    Part,
    Efl,
    Diameter,
    Thickness,
}

/// 玉と機構部品の対応での絞り込みの向き
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FitMode {
    /// 径 `d` の素子が入る機構部品（保持径が d 以上、d + FIT_TOL 以下）
    MechFor,
    /// 保持径 `d` の機構部品に入る素子（径が d − FIT_TOL 以上、d 以下）
    OpticsFor,
}

/// 玉と機構部品の対応での絞り込み
#[derive(Debug, Clone, PartialEq)]
pub struct FitFilter {
    pub mode: FitMode,
    /// 素子の径（MechFor）か、機構部品の保持径（OpticsFor。挟むホルダーは入る径の下限）[mm]
    pub d: f64,
    /// OpticsFor の挟むホルダーの入る径の上限 [mm]（0 は径の決まった部品）
    pub max: f64,
    /// 元の品の型番か、文書の要素の id
    pub label: String,
    /// 文書で選んだ要素に合わせた（要素を消したら外す）
    pub of_element: bool,
}

/// 品の一覧の絞り込み
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LensFilter {
    pub text: String,
    /// 空ならすべてのメーカー
    pub vendor: String,
    pub efl: Range,
    pub diameter: Range,
    /// 正のレンズだけ・負のレンズだけ
    pub sign: Sign,
    /// ガラスの枚数（0 はすべて、3 は 3 枚以上）
    pub pieces: usize,
    /// 非球面の品だけ
    pub aspheric: bool,
    /// 品の種類（serve の `category`、None はすべて）
    pub category: Option<String>,
    /// カメラのマウント（空ならすべて）
    pub mount: String,
    /// カメラのセンサの面の対角 [mm]
    pub sensor: Range,
    /// 種類の組（category が None のとき。Some(true) は機構部品だけ、Some(false) は光学素子だけ）
    pub kind_group: Option<bool>,
    /// 仕様の条件（空白で区切る。CLI catalog-search --spec と同じ書き方: `wavelength_nm=633`・`extinction_ratio>=1000`）
    pub spec: String,
    /// 玉と機構部品の対応での絞り込み（選んだ玉が入る機構部品・選んだ機構部品に入る素子）
    pub fit: Option<FitFilter>,
}

/// 「絞り込み」の中の条件（効いているものを 1 つずつ外せる札にする。語と種類は見えている欄なので入れない）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cond {
    Fit,
    Vendor,
    Sign,
    Pieces,
    Aspheric,
    Efl,
    Diameter,
    Mount,
    Sensor,
    Spec,
}

impl LensFilter {
    /// 効いている条件と、その文
    pub fn active(&self) -> Vec<(Cond, String)> {
        let mut v = Vec::new();
        if let Some(f) = &self.fit {
            v.push((
                Cond::Fit,
                match f.mode {
                    FitMode::MechFor => trf(
                        "Mechanics that hold {} (diameter {} mm)",
                        &[&f.label, &fmt_num(f.d)],
                    ),
                    FitMode::OpticsFor if f.max > f.d => trf(
                        "Optics that {} clamps (diameter {}–{} mm)",
                        &[&f.label, &fmt_num(f.d), &fmt_num(f.max)],
                    ),
                    FitMode::OpticsFor => trf(
                        "Optics that fit {} (holding diameter {} mm)",
                        &[&f.label, &fmt_num(f.d)],
                    ),
                },
            ));
        }
        if !self.vendor.is_empty() {
            v.push((Cond::Vendor, self.vendor.clone()));
        }
        match self.sign {
            Sign::Any => {}
            Sign::Positive => v.push((Cond::Sign, tr("Positive").into())),
            Sign::Negative => v.push((Cond::Sign, tr("Negative").into())),
        }
        if self.pieces > 0 {
            let n = if self.pieces >= 3 {
                "3+".to_string()
            } else {
                self.pieces.to_string()
            };
            v.push((Cond::Pieces, trf("Lens count {}", &[&n])));
        }
        if self.aspheric {
            v.push((Cond::Aspheric, tr("Aspheric").into()));
        }
        if let Some(t) = self.efl.text() {
            v.push((Cond::Efl, trf("Focal length {}", &[&t])));
        }
        if let Some(t) = self.diameter.text() {
            v.push((Cond::Diameter, trf("Diameter {}", &[&t])));
        }
        if !self.mount.is_empty() {
            v.push((Cond::Mount, trf("Mount {}", &[&self.mount])));
        }
        if let Some(t) = self.sensor.text() {
            v.push((Cond::Sensor, trf("Sensor diagonal {}", &[&t])));
        }
        if !self.spec.trim().is_empty() {
            v.push((Cond::Spec, self.spec.trim().to_string()));
        }
        v
    }

    /// カメラだけに効く条件（マウント・センサの対角）の欄を出すか（種類がカメラのとき）
    pub fn of_cameras(&self) -> bool {
        self.category.as_deref() == Some("camera")
    }

    /// 品の種類で絞る（None はすべてか、種類の組 group）。カメラでなければ、見えなくなるカメラだけの条件は外す
    pub fn set_kind(&mut self, category: Option<String>, group: Option<bool>) {
        self.category = category;
        self.kind_group = group;
        if !self.of_cameras() {
            self.clear(Cond::Mount);
            self.clear(Cond::Sensor);
        }
    }

    /// 玉と機構部品の対応で絞る（None は外す）。種類の絞りが残っていると合う品が隠れるので、種類は外す
    pub fn set_fit(&mut self, fit: Option<FitFilter>) {
        self.fit = fit;
        self.set_kind(None, None);
    }

    /// 条件 c を外す
    pub fn clear(&mut self, c: Cond) {
        match c {
            Cond::Fit => self.fit = None,
            Cond::Vendor => self.vendor.clear(),
            Cond::Sign => self.sign = Sign::Any,
            Cond::Pieces => self.pieces = 0,
            Cond::Aspheric => self.aspheric = false,
            Cond::Efl => self.efl = Range::default(),
            Cond::Diameter => self.diameter = Range::default(),
            Cond::Mount => self.mount.clear(),
            Cond::Sensor => self.sensor = Range::default(),
            Cond::Spec => self.spec.clear(),
        }
    }
}

/// 部品の区画の様子
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Parts {
    pub filter: LensFilter,
    pub sort: LensSort,
    pub desc: bool,
    /// 選んだ品（一覧の行の番号）
    pub sel: Option<usize>,
    /// 低くて一覧と並べて置けないとき、選んだ品の欄を区画いっぱいに開いている
    pub full: bool,
    pub prefs: PartsPrefs,
}

/// 部品の区画の好み（アプリの設定として覚える）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PartsPrefs {
    /// 一覧で隠す列（列の鍵の名前）
    pub hide: Vec<String>,
    /// 選んだ品の欄の高さの割合（None は既定、0 は 1 行にたたむ）
    pub split: Option<f32>,
    /// 左右に並べたときの、選んだ品の欄の幅の割合（None は既定）
    pub side: Option<f32>,
}

impl Parts {
    /// 高さ h の区画の分け方
    pub fn split(&self, s: &SplitSizes, h: f32) -> Split {
        if !s.roomy(h) && self.full {
            return Split {
                list: 0.0,
                item: (h - s.gap).max(0.0),
                line: false,
            };
        }
        s.split(h, self.prefs.split)
    }

    /// 選んだ品の名前を押した: たたんだ 1 行と開いた欄を切り替える（低ければ区画いっぱいに開き、一覧に戻す）
    pub fn toggle_item(&mut self, s: &SplitSizes, h: f32) {
        if s.roomy(h) {
            let folded = self.prefs.split == Some(0.0);
            self.prefs.split = if folded { None } else { Some(0.0) };
        } else {
            self.full = !self.full;
        }
    }
}

/// 一覧と選んだ品の欄の分け方（高さ。境の太さは入れない）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Split {
    pub list: f32,
    pub item: f32,
    /// 選んだ品の欄が 1 行（型番と「足す」だけ）
    pub line: bool,
}

/// 分けるときの大きさ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplitSizes {
    /// 境の太さ
    pub gap: f32,
    /// 一覧に残す高さ（見出しと 3 行）
    pub list: f32,
    /// 選んだ品の欄を開くのに要る高さ
    pub item: f32,
    /// 1 行にたたんだ高さ
    pub line: f32,
}

/// 左右に並べる幅と、そのとき一覧・選んだ品の欄に残す幅
pub const SIDE_W: f32 = 640.0;
const SIDE_LIST: f32 = 340.0;
const SIDE_ITEM: f32 = 240.0;

/// 幅 w の区画で、一覧を左、選んだ品を右に並べるか（区画を別のウィンドウに出したときなど）
pub fn beside(w: f32) -> bool {
    w >= SIDE_W
}

/// 左右に並べたときの選んだ品の欄の幅。share は覚えた割合、gap は境の太さ
pub fn side_item(w: f32, gap: f32, share: Option<f32>) -> f32 {
    let most = (w - gap - SIDE_LIST).max(SIDE_ITEM);
    (share.unwrap_or(ITEM_SHARE) * w).clamp(SIDE_ITEM, most)
}

/// 選んだ品の欄の既定の割合
pub const ITEM_SHARE: f32 = 0.45;

impl SplitSizes {
    /// 開いた欄を置ける高さか（境を動かせるか）
    pub fn roomy(&self, h: f32) -> bool {
        h >= self.list + self.gap + self.item
    }

    /// 高さ h を分ける。一覧に 3 行残すと選んだ品の欄が収まらなければ 1 行にたたむ
    pub fn split(&self, h: f32, share: Option<f32>) -> Split {
        let line = !self.roomy(h) || share == Some(0.0);
        let item = if line {
            self.line
        } else {
            (share.unwrap_or(ITEM_SHARE) * h).clamp(self.item, h - self.gap - self.list)
        };
        Split {
            list: (h - self.gap - item).max(0.0),
            item,
            line,
        }
    }

    /// 境を動かした後の割合。`item` は選んだ品の欄をポインタの所まで引いた高さで、開ける高さの半分より低ければたたむ
    pub fn dragged(&self, h: f32, item: f32) -> f32 {
        if item < 0.5 * self.item {
            0.0
        } else {
            item.clamp(self.item, h - self.gap - self.list) / h
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: SplitSizes = SplitSizes {
        gap: 7.0,
        list: 110.0,
        item: 130.0,
        line: 28.0,
    };

    #[test]
    fn low_area_folds_the_item_to_a_line() {
        let s = S.split(200.0, None);
        assert!(s.line && s.item == 28.0 && s.list == 165.0);
        // 覚えた割合があっても、低ければたたむ
        assert!(S.split(246.0, Some(0.6)).line);
        let s = S.split(247.0, None);
        assert_eq!((s.list, s.item, s.line), (110.0, 130.0, false));
        let s = S.split(600.0, None);
        assert_eq!((s.item, s.line), (270.0, false));
    }

    #[test]
    fn pressing_the_item_opens_and_folds_it() {
        let mut p = Parts::default();
        // 低い: 区画いっぱいに開き、戻すと一覧と 1 行
        p.toggle_item(&S, 200.0);
        let s = p.split(&S, 200.0);
        assert_eq!((s.list, s.item, s.line), (0.0, 193.0, false));
        // 広げると並べて置く
        assert_eq!(p.split(&S, 600.0), S.split(600.0, None));
        p.toggle_item(&S, 200.0);
        assert_eq!(p.split(&S, 200.0), S.split(200.0, None));
        // 高い: たたむ・開く
        p.toggle_item(&S, 600.0);
        assert!(p.split(&S, 600.0).line);
        p.toggle_item(&S, 600.0);
        assert!(!p.split(&S, 600.0).line);
    }

    #[test]
    fn dragging_keeps_three_rows_and_folds_at_the_bottom() {
        // 上へ引ききっても一覧は残る
        let f = S.dragged(600.0, 900.0);
        assert!((S.split(600.0, Some(f)).list - 110.0).abs() < 1e-3);
        // 下へ引くとたたみ、戻すと開く
        assert_eq!(S.dragged(600.0, 40.0), 0.0);
        assert!(S.split(600.0, Some(0.0)).line);
        let f = S.dragged(600.0, 100.0);
        assert!((S.split(600.0, Some(f)).item - 130.0).abs() < 1e-3);
    }

    #[test]
    fn wide_area_keeps_both_sides() {
        assert!(!beside(639.0) && beside(640.0));
        assert_eq!(side_item(1000.0, 7.0, None), 450.0);
        // 左へ引ききっても一覧、右へ引ききっても選んだ品が残る
        assert_eq!(side_item(1000.0, 7.0, Some(1.0)), 653.0);
        assert_eq!(side_item(1000.0, 7.0, Some(0.0)), 240.0);
        assert_eq!(side_item(640.0, 7.0, None), 288.0);
    }

    #[test]
    fn active_conditions_clear_one_by_one() {
        let mut q = LensFilter {
            text: "bk7".into(),
            category: Some("lens".into()),
            vendor: "Acme".into(),
            sign: Sign::Negative,
            pieces: 3,
            efl: Range {
                min: Some(10.0),
                max: None,
            },
            diameter: Range {
                min: Some(5.0),
                max: Some(25.4),
            },
            spec: " wavelength_nm=633 ".into(),
            fit: Some(FitFilter {
                of_element: false,
                mode: FitMode::MechFor,
                d: 25.4,
                max: 0.0,
                label: "L25".into(),
            }),
            ..Default::default()
        };
        let all = q.active();
        let t: Vec<&str> = all.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(t.len(), 7);
        assert!(t.iter().any(|t| t.contains("≥ 10 mm")) && t.iter().any(|t| t.contains("5–25.4")));
        for (k, (c, _)) in all.iter().enumerate() {
            q.clear(*c);
            assert_eq!(q.active().len(), 6 - k, "{c:?}");
        }
        // 語と種類は残る
        assert_eq!(
            (q.text.as_str(), q.category.as_deref()),
            ("bk7", Some("lens"))
        );
    }
}
