//! 品とガラスの一覧と、絞り込み・選んだ行。一覧から作るもの（並び・選択肢・対応する品）は、条件と一覧が
//! 変わったときだけ作り直す（何万件もあるので、毎画面作り直すと 1 画面が遅くなる）

use std::sync::Arc;

use lensbench_docedit::doc_edit::find_block;
use lensbench_gui_base::parts::{FitFilter, FitMode, LensFilter, LensSort, Parts};

use super::devices::Devices;
use super::edit::Target;
use super::filter::{filter_glasses, filter_lenses, why_none, GlassFilter, KindChoices};
use super::held::element_diameter;
use super::near::Near;
use super::rows::{fits_hold, hold_diameter, hold_max, GlassRow, LensRow, RowKind};

/// 一覧の版（入れ替えた回数、件数）
type ListKey = (u64, usize);

/// 条件・並べ方と、その結果の行の番号
type LensIdx = (ListKey, LensFilter, LensSort, bool, Arc<[usize]>);

/// ガラスの条件・近い順にする的（[`Near::nums`]）と、その結果の行の番号
type GlassIdx = (ListKey, GlassFilter, Option<([f64; 3], u32)>, Arc<[usize]>);

/// [`List`] の一覧から作るもの。`gen` は一覧を入れ替えた回数（[`List::set_lenses`]）。
/// 毎フレーム渡すので中身は Arc（複製しない）
#[derive(Default)]
struct ListCache {
    lens_gen: u64,
    glass_gen: u64,
    /// メーカー・品の種類の選択肢
    lens_meta: Option<(ListKey, Arc<[String]>, Arc<KindChoices>)>,
    lens_idx: Option<LensIdx>,
    /// 1 件も残らない訳（[`List::why_none`]）
    why_none: Option<(ListKey, LensFilter, Arc<str>)>,
    /// 選んだ行と対応する品（素子なら入る機構部品、機構部品なら入る素子。行の番号）
    lens_fit: Option<(ListKey, usize, Arc<[usize]>)>,
    /// 選んだ要素のカタログの品（メーカー、型番）の径（毎フレーム一覧を探さない）
    part_d: Option<(ListKey, String, String, Option<f64>)>,
    glass_meta: Option<(ListKey, Arc<[String]>)>,
    glass_idx: Option<GlassIdx>,
    /// 選んだ行の写し（毎フレーム LensRow を複製しない）
    lens_picked: Option<(ListKey, usize, Arc<LensRow>)>,
}

/// 品とガラスの一覧と、絞り込み・並べ方・選んだ行
#[derive(Default)]
pub struct List {
    pub glasses: Vec<GlassRow>,
    pub lenses: Vec<LensRow>,
    pub glass_q: GlassFilter,
    /// 部品の絞り込み・並べ方・選んだ品・好み
    pub parts: Parts,
    pub glass_sel: Option<usize>,
    /// 一覧で選んで見せるガラスの名前か、直接指定した材料の字（欄から開いたとき。[`List::show_wanted`] が見せる）
    pub glass_want: Option<String>,
    /// 直接指定した材料に近い順に見せる（None はいつもの一覧）
    pub near: Option<Near>,
    /// 一覧のカメラ・光源の品（検出器のセンサ・光源の欄が選ぶ）
    pub devices: Arc<Devices>,
    cache: ListCache,
}

impl List {
    /// 頼まれたガラス（[`List::glass_want`]）を選び、絞り込んだ並びの何行目かを返す（絞り込みで隠れていれば外す）。
    /// 直接指定の材料なら近い順の候補にし（[`List::near`]）、一覧に無い名前なら何もしない
    pub fn show_wanted(&mut self) -> Option<usize> {
        let name = self.glass_want.take()?;
        self.near = Near::of(&name);
        if self.near.is_some() {
            (self.glass_q, self.glass_sel) = (GlassFilter::default(), None);
            return None;
        }
        let find = |f: &dyn Fn(&GlassRow) -> bool| self.glasses.iter().position(f);
        let i = find(&|g| g.full().eq_ignore_ascii_case(&name))
            .or_else(|| find(&|g| g.name.eq_ignore_ascii_case(&name)))?;
        self.glass_sel = Some(i);
        // 前の絞り込みで隠れるガラスなら、絞り込みを外して見せる
        if !self.glass_idx().contains(&i) {
            self.glass_q = GlassFilter::default();
        }
        self.glass_idx().iter().position(|&k| k == i)
    }

    /// 選んだガラス
    pub fn glass_picked(&self) -> Option<&GlassRow> {
        self.glasses.get(self.glass_sel?)
    }

    /// 品 r と合う品だけにする絞り込み: 素子なら入る機構部品、機構部品なら保持径に入る素子。径の分からない品は None
    pub fn fit_filter(r: &LensRow) -> Option<FitFilter> {
        let (mode, d, max) = if r.kind == RowKind::Mech {
            (FitMode::OpticsFor, hold_diameter(r)?, hold_max(r))
        } else if r.is_incomplete() || r.diameter.is_nan() || r.diameter <= 0.0 {
            return None;
        } else {
            (FitMode::MechFor, r.diameter, 0.0)
        };
        Some(FitFilter {
            of_element: false,
            mode,
            d,
            max,
            label: r.part.clone(),
        })
    }

    /// 品の一覧を入れ替える。選んでいた品は (メーカー, 型番) で探し直す（無ければ外す）
    pub fn set_lenses(&mut self, v: Vec<LensRow>) {
        let key = self
            .parts
            .sel
            .and_then(|i| self.lenses.get(i))
            .map(|r| (r.vendor.clone(), r.part.clone()));
        self.parts.sel =
            key.and_then(|(vd, pt)| v.iter().position(|r| r.vendor == vd && r.part == pt));
        self.devices = Arc::new(Devices::of(&v, true));
        self.lenses = v;
        self.cache.lens_gen += 1;
    }

    /// ガラスの一覧を入れ替える。選んでいたガラスは (カタログ, 名前) で探し直す
    pub fn set_glasses(&mut self, v: Vec<GlassRow>) {
        let key = self
            .glass_sel
            .and_then(|i| self.glasses.get(i))
            .map(|g| (g.catalog.clone(), g.name.clone()));
        self.glass_sel =
            key.and_then(|(c, n)| v.iter().position(|g| g.catalog == c && g.name == n));
        self.glasses = v;
        self.cache.glass_gen += 1;
    }

    /// 選んだ行（一覧か選択が変わったときだけ写す）
    pub fn lens_picked(&mut self) -> Option<Arc<LensRow>> {
        let i = self.parts.sel?;
        let key = self.lens_key();
        if let Some((k, j, r)) = &self.cache.lens_picked {
            if *k == key && *j == i {
                return Some(r.clone());
            }
        }
        let r = Arc::new(self.lenses.get(i)?.clone());
        self.cache.lens_picked = Some((key, i, r.clone()));
        Some(r)
    }

    fn lens_key(&self) -> ListKey {
        (self.cache.lens_gen, self.lenses.len())
    }

    fn glass_key(&self) -> ListKey {
        (self.cache.glass_gen, self.glasses.len())
    }

    /// 文書の要素に合わせた絞り込みを、その要素が無くなったら外す（消したレンズの札で一覧が絞られたまま残らない）
    pub fn drop_lost_fit(&mut self, p: &lensbench_project::Project) {
        if self.lost_fit(p) {
            self.parts.filter.fit = None;
        }
    }

    /// 絞り込みが、もう文書に無い要素に合わせた物か
    pub fn lost_fit(&self, p: &lensbench_project::Project) -> bool {
        let lost = |f: &FitFilter| f.of_element && find_block(&p.blocks, &f.label).is_none();
        self.parts.filter.fit.as_ref().is_some_and(lost)
    }

    /// 文書で選んでいる要素の id と径（径が分からない・無い要素は None）
    pub fn picked_element(&mut self, doc: &Target) -> Option<(String, f64)> {
        let id = doc.rows.ids().get(doc.picked?)?.clone();
        let (key, lenses, cache) = (self.lens_key(), &self.lenses, &mut self.cache.part_d);
        let d = element_diameter(&doc.doc.project, &id, |v, p| {
            let hit = (cache.as_ref()).is_some_and(|c| c.0 == key && c.1 == v && c.2 == p);
            if !hit {
                let d = (lenses.iter())
                    .find(|l| l.vendor == v && l.part == p && l.kind != RowKind::Mech)
                    .map(|l| l.diameter);
                *cache = Some((key, v.to_string(), p.to_string(), d));
            }
            cache.as_ref()?.3
        })?;
        (!id.is_empty()).then_some((id, d))
    }

    /// メーカーと、一覧にある品の種類（選択肢）
    pub fn lens_meta(&mut self) -> (Arc<[String]>, Arc<KindChoices>) {
        let key = self.lens_key();
        if let Some(c) = self.cache.lens_meta.as_ref().filter(|c| c.0 == key) {
            return (c.1.clone(), c.2.clone());
        }
        let mut vendors: Vec<String> = self.lenses.iter().map(|l| l.vendor.clone()).collect();
        vendors.sort();
        vendors.dedup();
        let vendors: Arc<[String]> = vendors.into();
        let kinds = Arc::new(KindChoices::of(&self.lenses));
        self.cache.lens_meta = Some((key, vendors.clone(), kinds.clone()));
        (vendors, kinds)
    }

    /// 絞り込んで並べた行の番号
    pub fn lens_idx(&mut self) -> Arc<[usize]> {
        let key = self.lens_key();
        let p = &self.parts;
        if let Some(c) = (self.cache.lens_idx.as_ref())
            .filter(|c| c.0 == key && c.1 == p.filter && c.2 == p.sort && c.3 == p.desc)
        {
            return c.4.clone();
        }
        let idx: Arc<[usize]> = filter_lenses(&self.lenses, &p.filter, p.sort, p.desc).into();
        self.cache.lens_idx = Some((key, p.filter.clone(), p.sort, p.desc, idx.clone()));
        idx
    }

    /// 絞り込みで 1 件も残らないとき、その訳
    pub fn why_none(&mut self) -> Option<Arc<str>> {
        if self.lenses.is_empty() || !self.lens_idx().is_empty() {
            return None;
        }
        let (key, q) = (self.lens_key(), &self.parts.filter);
        if let Some(c) = (self.cache.why_none.as_ref()).filter(|c| c.0 == key && c.1 == *q) {
            return Some(c.2.clone());
        }
        let why: Arc<str> = why_none(&self.lenses, q).into();
        self.cache.why_none = Some((key, q.clone(), why.clone()));
        Some(why)
    }

    /// 行 `sel`（品 `r`）と対応する品の行: 機構部品なら保持径に入る素子、素子ならその径が入る機構部品
    pub fn lens_fit(&mut self, sel: usize, r: &LensRow) -> Arc<[usize]> {
        let key = self.lens_key();
        if let Some(c) = (self.cache.lens_fit.as_ref()).filter(|c| c.0 == key && c.1 == sel) {
            return c.2.clone();
        }
        let of = |keep: &dyn Fn(&LensRow) -> bool| -> Arc<[usize]> {
            (0..self.lenses.len())
                .filter(|&i| keep(&self.lenses[i]))
                .collect()
        };
        let fit = if r.kind == RowKind::Mech {
            let max = hold_max(r);
            hold_diameter(r).map_or_else(Default::default, |h| {
                of(&|l| {
                    l.kind != RowKind::Mech
                        && l.diameter.is_finite()
                        && fits_hold(h, max, l.diameter)
                })
            })
        } else {
            of(&|m| {
                m.kind == RowKind::Mech && lensbench_catalog::spec::fits_row(&m.raw, r.diameter)
            })
        };
        self.cache.lens_fit = Some((key, sel, fit.clone()));
        fit
    }

    /// ガラスのカタログの名前（選択肢）
    pub fn glass_cats(&mut self) -> Arc<[String]> {
        let key = self.glass_key();
        if let Some(c) = self.cache.glass_meta.as_ref().filter(|c| c.0 == key) {
            return c.1.clone();
        }
        let mut cats: Vec<String> = self.glasses.iter().map(|g| g.catalog.clone()).collect();
        cats.sort();
        cats.dedup();
        let cats: Arc<[String]> = cats.into();
        self.cache.glass_meta = Some((key, cats.clone()));
        cats
    }

    /// 絞り込んだガラスの行の番号（[`List::near`] があれば近い順の候補）
    pub fn glass_idx(&mut self) -> Arc<[usize]> {
        let key = self.glass_key();
        let near = self.near.as_ref().map(Near::order);
        if let Some(c) = (self.cache.glass_idx.as_ref())
            .filter(|c| c.0 == key && c.1 == self.glass_q && c.2 == near)
        {
            return c.3.clone();
        }
        let mut v = filter_glasses(&self.glasses, &self.glass_q);
        if let Some(n) = &self.near {
            v = n.sort(&self.glasses, v);
        }
        let idx: Arc<[usize]> = v.into();
        self.cache.glass_idx = Some((key, self.glass_q.clone(), near, idx.clone()));
        idx
    }
}
