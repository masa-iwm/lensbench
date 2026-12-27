//! 動きのスライダーを動かしている間、図に薄く重ねる両端の位置の外形（2D だけ）。両端の図は動かしても変わらないので、
//! 文書・見る面・動かす動きが変わったときだけ頼む

use super::*;
use lensbench_engine::layout::View;
use lensbench_project::motions::MotionPos;
use std::sync::Arc;

type Outlines = Arc<Vec<Vec<[f64; 2]>>>;

/// 両端の位置の外形
#[derive(Default)]
pub(super) struct Ends {
    /// 頼んだ両端の位置と、見る面・展開
    asked: Option<(Vec<Vec<MotionPos>>, View, bool)>,
    /// 頼んだ番号（前に頼んだ図の返事を使わない）
    n: u64,
    /// 届いた端の外形
    parts: [Vec<Vec<[f64; 2]>>; 2],
    pub(super) lines: Outlines,
}

impl Ends {
    /// 文書を組み直した: 次に頼み直す（届くまでは前の外形のまま）
    pub(super) fn stale(&mut self) {
        self.asked = None;
    }
}

impl Core {
    /// 図の返事を置く
    pub(super) fn put_layout(&mut self, mut a: combo::LayoutAnswer) {
        a.data.ends = self.d.pos.ends.lines.clone();
        self.d.layout_data = Some(a);
        self.d.layout_old = false;
    }

    /// 両端の図が要れば頼み、要らなくなれば外す。状態・構成を重ねた図には出さない（どの系の外形か分からなくなる）
    pub(super) fn ends_tick(&mut self) {
        let r = self.layout_params();
        let over = [&r.cfgs, &r.states, &r.beams, &r.beam_paths];
        let on = r.plane != View::D3 && over.iter().all(|x| x.is_none());
        let p = self.d.doc.truth_ref();
        let ends = match on && self.d.pos.at.moving() {
            true => self.d.pos.at.ends(p),
            false => Vec::new(),
        };
        if ends.is_empty() {
            if self.d.pos.ends.asked.take().is_some() || !self.d.pos.ends.lines.is_empty() {
                self.d.pos.ends.n += 1;
                self.set_ends(Default::default());
            }
            return;
        }
        // 引いている間は計算が途切れないので、空くのを待たない（当てている位置によらない図なので、間に入れてよい）
        let key = (ends, r.plane, r.unfold);
        if self.d.pos.ends.asked.as_ref() == Some(&key)
            || self.d.load_stale
            || !self.d.loc.built_combo.same(&self.d.doc)
        {
            return;
        }
        let e = &mut self.d.pos.ends;
        e.n += 1;
        let n = e.n;
        for (i, at) in key.0.iter().enumerate() {
            // 外形だけを使うので、光線は軸上の 1 本
            let req = LayoutReq {
                plane: r.plane,
                unfold: r.unfold,
                fields: Some(lensbench_engine::layout::Pick::List(vec![1])),
                rays: Some(1),
                at: Some(at.clone()),
                ..Default::default()
            };
            self.call(Tag::LayoutEnd(n, i), Call::Layout(Box::new(req)));
        }
        self.d.pos.ends.asked = Some(key);
    }

    /// 端 i の図の返事。描けない端は重ねない（スライダーを動かせば、その位置の誤りとして出る）
    pub(super) fn end_drawn(&mut self, n: u64, i: usize, mut d: Done) {
        if n != self.d.pos.ends.n {
            return;
        }
        let ok = d.error().is_none() && !d.skipped && !d.replies.is_empty();
        let lines = match ok {
            true => {
                let solids = lensbench_draw::layout::LayoutData::parse(&d.take_first().1).solids;
                solids.into_iter().map(|s| s.pts).collect()
            }
            false => Vec::new(),
        };
        self.d.pos.ends.parts[i] = lines;
        if i == 1 {
            let all = self.d.pos.ends.parts.concat();
            self.set_ends(Arc::new(all));
        }
    }

    fn set_ends(&mut self, lines: Outlines) {
        if let Some(a) = &mut self.d.layout_data {
            a.data.ends = lines.clone();
        }
        self.d.pos.ends.lines = lines;
    }
}
