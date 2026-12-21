//! 系の設定の窓が描く文書の写し（[`SysDoc`]）: 文書の正の写しに、窓の下書き（条件の視野の打った文字・「この状態
//! だけの値」・今の状態）を足したもの。系の値の読み書きの規則は組合せと同じ [`SysParts`]、前の絞り・最初の空気・
//! 検出器は文書のブロックを直接読み書きする（[`SysHead`]）。窓が変えた写しは、正との差を文書の操作にして当てる

use crate::elem::prelude::*;
use crate::elem::{Block, DetectorBlock, ElemKind, STOP_SEMI};
use crate::sys_parts::{SysHead, SysParts};
use crate::sysset::{ApertureKind, FieldSolve, SolveCond, StopAt};
use lensbench_project::edit_ops::SurfaceOp;
use lensbench_project::{FieldSolveSpec, Project, State};
use std::collections::BTreeSet;

/// 文書の写しと系の窓の下書き
#[derive(Debug, Clone, PartialEq)]
pub struct SysDoc {
    /// 文書（ブロック・状態も持つ。系の値はプロジェクトの上の項目）。視野の条件（`fields.solve`）は下書きから書く
    /// （[`SysDoc::doc`]）
    p: Project,
    /// 条件の視野の面の下書き（打った文字のまま）
    pub field_solve: FieldSolve,
    /// 文書の視野の条件（下書きが読めない間はこれを書く）
    solve: Option<FieldSolveSpec>,
    /// この状態だけの値を使うと選んだ状態（見え方の `gui.view.sys_own`）
    pub sys_own: BTreeSet<String>,
    /// 今の状態（None は基本）
    pub state: Option<String>,
    /// 今の光束（絞りを探す経路。None は状態か基本の経路）
    beam: Option<String>,
}

impl SysDoc {
    /// 文書 p と見え方（`gui.view` の `state`・`sys_own`）から
    pub fn new(p: &Project, state: Option<&str>, sys_own: &BTreeSet<String>) -> SysDoc {
        let has = |n: &str| p.states.iter().any(|s| s.name == n);
        let mut p = p.clone();
        let solve = p.fields.solve.take();
        let field_solve = draft_of(solve.clone());
        SysDoc {
            p,
            field_solve,
            solve,
            sys_own: sys_own.iter().filter(|n| has(n)).cloned().collect(),
            state: state.filter(|n| has(n)).map(str::to_string),
            beam: None,
        }
    }

    /// 光束 beam の経路で見る（絞りの行をその経路の上で探す。値の当て先は状態のまま）
    pub fn on_beam(mut self, beam: Option<&str>) -> SysDoc {
        self.beam = beam.map(str::to_string);
        self
    }

    /// 今の状態・光束を当てた文書（行を数える経路）
    fn shown(&self) -> Project {
        let q = self.doc();
        let name = self.beam.as_deref().or(self.active_state());
        match name.map(|n| q.with_state(n)) {
            Some(Ok(x)) => x,
            _ => q,
        }
    }

    /// 新しい文書の系の値（ブロック・状態の無い既定の系）。系の値を読み書きする規則（[`SysParts`]）を当てる台
    pub fn blank() -> SysDoc {
        SysDoc::new(&crate::elem::default_sys(), None, &BTreeSet::new())
    }

    /// 書いた文書（視野の条件は下書きが読めれば下書きから、読めない間は前の文書のまま。開口が EPD なら前の絞りの
    /// 半径は入射瞳径の半分。組合せと同じ）
    pub fn doc(&self) -> Project {
        let mut q = self.p.clone();
        if q.aperture.kind == ApertureKind::Epd && self.lead_stop() {
            if let Some(Block::Stop { semi, .. }) = q.blocks.first_mut() {
                *semi = q.aperture.value / 2.0;
            }
        }
        q.fields.solve = match q.fields.kind {
            lensbench_project::FieldKind::Solve => {
                self.field_solve.spec().ok().or_else(|| self.solve.clone())
            }
            _ => None,
        };
        q
    }

    /// 最初の要素の前の空気のブロック（前の絞りが無いとき）
    fn front_air_block(&self) -> Option<f64> {
        match self.p.blocks.first() {
            Some(Block::Air { id, t, .. }) if id.is_empty() && !self.lead_stop() => Some(*t),
            _ => None,
        }
    }
}

/// 文書の視野の条件を窓の下書きにする（組合せの読み方と同じ）
pub(crate) fn draft_of(s: Option<FieldSolveSpec>) -> FieldSolve {
    match s {
        Some(FieldSolveSpec::Position { surface }) => FieldSolve {
            cond: SolveCond::Position,
            s1: surface.text(),
            s2: String::new(),
        },
        Some(FieldSolveSpec::DirSum { s1, s2 }) => FieldSolve {
            cond: SolveCond::DirSum,
            s1: s1.text(),
            s2: s2.text(),
        },
        Some(FieldSolveSpec::DirDiff { s1, s2 }) => FieldSolve {
            cond: SolveCond::DirDiff,
            s1: s1.text(),
            s2: s2.text(),
        },
        None => FieldSolve::default(),
    }
}

impl SysParts for SysDoc {
    fn sys(&self) -> &Project {
        &self.p
    }
    fn sys_mut(&mut self) -> &mut Project {
        &mut self.p
    }
    fn field_solve(&self) -> &FieldSolve {
        &self.field_solve
    }
    fn field_solve_mut(&mut self) -> &mut FieldSolve {
        &mut self.field_solve
    }
    fn states(&self) -> &[State] {
        &self.p.states
    }
    fn states_mut(&mut self) -> &mut Vec<State> {
        &mut self.p.states
    }
    fn sys_own(&self) -> &BTreeSet<String> {
        &self.sys_own
    }
    fn sys_own_mut(&mut self) -> &mut BTreeSet<String> {
        &mut self.sys_own
    }
    fn detector(&self) -> Option<&DetectorBlock> {
        match self.p.blocks.last() {
            Some(Block::Detector(d)) => Some(d),
            _ => None,
        }
    }
    fn detector_blocked(&self) -> Option<&'static str> {
        let last = self
            .p
            .blocks
            .iter()
            .rev()
            .find(|b| !matches!(b, Block::Air { .. } | Block::Detector(_)))?;
        crate::sys_parts::blocked_after(
            matches!(last, Block::Splitter { spec, .. } if !spec.ports.is_empty()),
            matches!(last, Block::Join { .. }),
        )
    }
    fn lead_semi(&self) -> f64 {
        match self.p.aperture.kind {
            ApertureKind::Epd => self.p.aperture.value / 2.0,
            _ => self.stop_semi(),
        }
    }
    fn stop_at(&self) -> StopAt {
        // 今の状態の経路の上の行（往復で 2 度通るブロックは 1 つ）。面を絞りにした要素があればそれを、無ければ
        // 絞りの要素を数える（番号は経路の行の順）
        let q = self.shown();
        let mut seen = BTreeSet::new();
        let picks: Vec<(usize, Block)> = lensbench_project::rows::rows(&q)
            .into_iter()
            .enumerate()
            .filter(|(_, r)| r.id.is_empty() || seen.insert(r.id.clone()))
            .filter_map(|(k, r)| Some((k, crate::doc_from::draft_block(r.block).ok()?)))
            .collect();
        let of = |f: &dyn Fn(&Block) -> bool| -> Vec<usize> {
            picks
                .iter()
                .filter(|(_, p)| f(p))
                .map(|(k, _)| *k)
                .collect()
        };
        let ops = of(&|p| p.stop().is_some());
        let ks = if ops.is_empty() {
            of(&Block::is_stop)
        } else {
            ops
        };
        match ks.as_slice() {
            [] if self.lead_stop() => StopAt::Lead,
            [] => StopAt::Off,
            [k] => StopAt::Pick(*k),
            _ => StopAt::Many(ks),
        }
    }
}

impl SysHead for SysDoc {
    fn lead_stop(&self) -> bool {
        lensbench_project::rows::lead_stop(&self.p)
    }

    fn stop_semi(&self) -> f64 {
        match self.p.blocks.first() {
            Some(Block::Stop { id, semi, .. }) if id.is_empty() => *semi,
            _ => STOP_SEMI,
        }
    }

    fn set_stop_semi(&mut self, r: f64) {
        if let Some(Block::Stop { id, semi, .. }) = self.p.blocks.first_mut() {
            if id.is_empty() {
                *semi = r;
            }
        }
    }

    fn stop_gap(&self) -> f64 {
        match (self.lead_stop(), self.p.blocks.get(1)) {
            (true, Some(Block::Air { id, t, .. })) if id.is_empty() => *t,
            _ => 0.0,
        }
    }

    fn set_stop_gap(&mut self, t: f64) {
        if !self.lead_stop() {
            return;
        }
        match self.p.blocks.get_mut(1) {
            Some(Block::Air { id, t: at, .. }) if id.is_empty() => *at = t,
            _ => self.p.blocks.insert(1, air(t)),
        }
    }

    fn front_air(&self) -> Option<f64> {
        self.front_air_block()
    }

    fn set_front_air(&mut self, t: Option<f64>) {
        let has = self.front_air_block().is_some();
        match (t, has) {
            (Some(t), true) => {
                if let Some(Block::Air { t: at, .. }) = self.p.blocks.first_mut() {
                    *at = t;
                }
            }
            (Some(t), false) if !self.lead_stop() => self.p.blocks.insert(0, air(t)),
            (None, true) => {
                self.p.blocks.remove(0);
            }
            _ => {}
        }
    }

    fn make_stop_element(&mut self) -> Option<usize> {
        if !self.lead_stop() {
            return None;
        }
        let taken = lensbench_project::refs::ids(&serde_json::to_value(&self.p).ok()?);
        let base = ElemKind::Stop.prefix();
        let id = (1..)
            .map(|k| format!("{base}{k}"))
            .find(|x| !taken.contains(x))?;
        if let Some(Block::Stop { id: at, .. }) = self.p.blocks.first_mut() {
            *at = id;
        }
        Some(0)
    }

    fn stop_label(&self, k: usize) -> String {
        let q = self.shown();
        lensbench_project::rows::rows(&q)
            .get(k)
            .map(crate::row_view::label)
            .unwrap_or_default()
    }

    fn active_state(&self) -> Option<&str> {
        self.state.as_deref()
    }

    fn each_op(&self, f: &mut dyn FnMut(&SurfaceOp)) {
        fn go(bs: &[Block], f: &mut dyn FnMut(&SurfaceOp)) {
            for b in bs {
                for o in b.faces().map_or(&[][..], |x| &x.surface_ops) {
                    f(o);
                }
                match b {
                    Block::Group { blocks, .. } => go(blocks, f),
                    Block::Splitter { spec, .. } => {
                        for k in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                            go(k, f);
                        }
                    }
                    _ => {}
                }
            }
        }
        go(&self.p.blocks, f);
    }

    fn each_op_mut(&mut self, f: &mut dyn FnMut(&mut SurfaceOp)) {
        fn go(bs: &mut [Block], f: &mut dyn FnMut(&mut SurfaceOp)) {
            for b in bs {
                if let Some(x) = b.faces_mut() {
                    for o in &mut x.surface_ops {
                        f(o);
                    }
                }
                match b {
                    Block::Group { blocks, .. } => go(blocks, f),
                    Block::Splitter { spec, .. } => {
                        for k in [&mut spec.ports.b, &mut spec.ports.c, &mut spec.ports.d] {
                            go(k, f);
                        }
                    }
                    _ => {}
                }
            }
        }
        go(&mut self.p.blocks, f);
    }

    fn set_detector(&mut self, d: Option<DetectorBlock>) {
        if let Some(Block::Detector(_)) = self.p.blocks.last() {
            self.p.blocks.pop();
        }
        if let Some(d) = d {
            self.p.blocks.push(Block::Detector(d));
        }
    }
}

/// id の無い空気のブロック
fn air(t: f64) -> Block {
    serde_json::from_value(serde_json::json!({ "type": "air", "t": t })).expect("air block")
}
