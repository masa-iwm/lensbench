//! 系の設定の窓が描く文書の写し（[`SysDoc`]）: 文書の正の写しに、窓の下書き（条件の視野の打った文字・「この状態
//! だけの値」・今の状態）を足したもの。系の値の読み書きの規則は組合せと同じ [`SysParts`]、前の絞り・最初の空気・
//! 検出器は文書のブロックを直接読み書きする（[`SysHead`]）。窓が変えた写しは、正との差を文書の操作にして当てる

use crate::elem::prelude::*;
use crate::elem::{Block, DetectorBlock, ElemKind, STOP_SEMI};
use crate::fig_edit::{fig_ops, front_gap, FigEdit};
use crate::sys_parts::{RowFrom, SysHead, SysParts};
use crate::sysset::{ApertureKind, FieldSolve, SolveCond, StopAt};
use lensbench_project::doc_ops::DocOp;
use lensbench_project::edit_ops::SurfaceOp;
use lensbench_project::row_refs::{self, RowList, RowMove};
use lensbench_project::rows::Exit;
use lensbench_project::{FieldSolveSpec, Project, State};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

/// 文書の写しと系の窓の下書き。窓は毎フレーム写しを複製して比べるので、文書は変えるまで共有する（面の数に比例する
/// 複製と比べをしない）
#[derive(Debug, Clone)]
pub struct SysDoc {
    /// 文書（ブロック・状態も持つ。系の値はプロジェクトの上の項目）。視野の条件（`fields.solve`）は下書きから書く
    /// （[`SysDoc::doc`]）。変えるのは [`SysDoc::p_mut`] から
    p: Arc<Project>,
    /// 絞りの場所の控え（文書を変えたら捨てる）
    stop: OnceLock<StopSeen>,
    /// 光が終わる並び（検出器を置く所）の控え（文書を変えたら捨てる。状態の名前は控えたときの状態）
    exit: OnceLock<(Option<String>, Exit)>,
    /// 条件の視野の面の下書き（打った文字のまま）
    pub field_solve: FieldSolve,
    /// 文書の視野の条件（下書きが読めない間はこれを書く）
    solve: Option<FieldSolveSpec>,
    /// この状態だけの値を使うと選んだ状態（見え方の `gui.view.sys_own`）
    pub sys_own: BTreeSet<String>,
    /// 今の状態（None は基本）
    pub state: Option<String>,
    /// 今の光束（絞りと検出器を探す経路。None は状態か基本の経路）
    beam: Option<String>,
    /// 欄が見せている視野・波長の行の出どころ（今の状態が自分の値を使うなら、その状態の行）
    from: RowFrom,
    /// 前の絞りの後の間隔のうち、最初のインポートの中にある分 [mm]（[`crate::doc_view::DocView::inside_gap`]。文書には無い）
    pub front_inside: f64,
}

/// 状態 state で見た絞りの場所と、1 つに決まるときのその要素の名前
#[derive(Debug, Clone)]
struct StopSeen {
    state: Option<String>,
    at: StopAt,
    label: Option<String>,
    /// 絞りのブロックか
    block: bool,
}

impl PartialEq for SysDoc {
    fn eq(&self, o: &SysDoc) -> bool {
        (self.shares(o) || self.p == o.p)
            && self.field_solve == o.field_solve
            && self.solve == o.solve
            && self.sys_own == o.sys_own
            && self.state == o.state
            && self.beam == o.beam
    }
}

impl SysDoc {
    /// 文書 p と見え方（`gui.view` の `state`・`sys_own`）から
    pub fn new(p: &Project, state: Option<&str>, sys_own: &BTreeSet<String>) -> SysDoc {
        let has = |n: &str| p.states.iter().any(|s| s.name == n);
        let mut p = p.clone();
        let solve = p.fields.solve.take();
        let field_solve = draft_of(solve.clone());
        let state = state.filter(|n| has(n)).map(str::to_string);
        let sys = (p.states.iter()).find(|s| Some(&s.name) == state.as_ref());
        let rows = |k: &str, sub: &[&str], n: usize| {
            let own = sys.and_then(|s| s.system.get(k));
            let own = own.map(|x| sub.iter().fold(x, |x, k| &x[*k]));
            own.and_then(Value::as_array).map_or(n, Vec::len)
        };
        let from = RowFrom::still(
            rows("fields", &["points"], p.fields.points.len()),
            rows("wavelengths", &[], p.wavelengths.len()),
        );
        SysDoc {
            p: Arc::new(p),
            stop: OnceLock::new(),
            exit: OnceLock::new(),
            field_solve,
            solve,
            sys_own: sys_own.iter().filter(|n| has(n)).cloned().collect(),
            state,
            beam: None,
            from,
            front_inside: 0.0,
        }
    }

    /// 光束 beam の経路で見る（絞りの行と検出器をその経路の上で探す。値の当て先は状態のまま）
    pub fn on_beam(mut self, beam: Option<&str>) -> SysDoc {
        self.beam = beam.map(str::to_string);
        self.stop = OnceLock::new();
        self.exit = OnceLock::new();
        self
    }

    /// 文書を写しのまま共有しているか（どちらも、分けてから変える口を通っていない）
    pub fn shares(&self, o: &SysDoc) -> bool {
        Arc::ptr_eq(&self.p, &o.p)
    }

    /// 文書を変える口
    fn p_mut(&mut self) -> &mut Project {
        self.stop = OnceLock::new();
        self.exit = OnceLock::new();
        Arc::make_mut(&mut self.p)
    }

    /// 今の状態・光束を当てた文書（行を数える経路）
    fn shown(&self) -> Cow<'_, Project> {
        let name = self.beam.as_deref().or(self.active_state());
        match name.map(|n| self.p.with_state(n)) {
            Some(Ok(x)) => Cow::Owned(x),
            _ => Cow::Borrowed(&*self.p),
        }
    }

    /// 絞りの場所を探す（面の数に比例する。ふつうは控えの [`SysDoc::stop_seen`] を読む）
    fn find_stop(&self) -> StopSeen {
        // 今の状態の経路の上の行（往復で 2 度通るブロックは 1 つ）。面を絞りにした要素があればそれを、無ければ
        // 絞りの要素を数える（番号は経路の行の順）
        let q = self.shown();
        let rows = lensbench_project::rows::rows(&q);
        let mut seen = BTreeSet::new();
        let picks: Vec<(usize, Block)> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.id.is_empty() || seen.insert(r.id.clone()))
            .filter_map(|(k, r)| Some((k, crate::doc_from::draft_block(r.block.clone()).ok()?)))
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
        let at = match ks.as_slice() {
            [] if self.lead_stop() => StopAt::Lead,
            [] => StopAt::Off,
            [k] => StopAt::Pick(*k),
            _ => StopAt::Many(ks),
        };
        let label = match &at {
            StopAt::Pick(k) => rows.get(*k).map(crate::row_view::label),
            _ => None,
        };
        let block = match &at {
            StopAt::Pick(k) => matches!(rows.get(*k).map(|r| &r.block), Some(Block::Stop { .. })),
            _ => false,
        };
        StopSeen {
            state: self.state.clone(),
            at,
            label,
            block,
        }
    }

    /// 絞りの場所（控えがあればそれ。状態だけを直に変えた写しでは探し直す）
    fn stop_seen(&self) -> Cow<'_, StopSeen> {
        let s = self.stop.get_or_init(|| self.find_stop());
        if s.state == self.state {
            Cow::Borrowed(s)
        } else {
            Cow::Owned(self.find_stop())
        }
    }

    /// 今の経路の光が終わる並び
    fn exit(&self) -> Cow<'_, Exit> {
        let find = || lensbench_project::rows::exit(&self.shown());
        let (state, e) = self.exit.get_or_init(|| (self.state.clone(), find()));
        if *state == self.state {
            Cow::Borrowed(e)
        } else {
            Cow::Owned(find())
        }
    }

    /// 今の経路の光が終わる並び（検出器はこの最後に置く）。並びの無い終わり（口 A へ戻るなど）では None
    pub fn exit_list(&self) -> Option<&[Block]> {
        self.p.exit_list(&self.exit()).map(Vec::as_slice)
    }

    /// 新しい文書の系の値（ブロック・状態の無い既定の系）。系の値を読み書きする規則（[`SysParts`]）を当てる台
    pub fn blank() -> SysDoc {
        SysDoc::new(&crate::elem::default_sys(), None, &BTreeSet::new())
    }

    /// 書いた文書（視野の条件は下書きが読めれば下書きから、読めない間は前の文書のまま。開口が EPD なら前の絞りの
    /// 半径は入射瞳径の半分。組合せと同じ）
    pub fn doc(&self) -> Project {
        let mut q = Project::clone(&self.p);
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

    /// 欄で変えたこの下書きを、文書 a に当てる操作。視野・波長の行の動きも書き、行を番号で指す所が付いて行くようにする。
    /// owner は、欄がその状態の値を変えていた状態
    pub fn change(&self, a: &Project, owner: Option<&str>) -> Result<Vec<DocOp>, String> {
        let b = self.doc();
        let mut ops = lensbench_project::doc_ops::diff(a, &b)?;
        let rows = self.moves(a, &b, owner);
        if rows.is_empty() {
            return Ok(ops);
        }
        let json = |s: &State| Value::Object(s.system.clone().into_iter().collect());
        let listed = |l: RowList| {
            match l {
                RowList::Fields => serde_json::to_value(&b.fields),
                RowList::Wavelengths => serde_json::to_value(&b.wavelengths),
            }
            .map_err(|e| e.to_string())
        };
        // 主波長は欄の値のまま（操作に書かなければ、動いた行に付いて行く）
        let moved = |s: Option<&str>| {
            let hit = |m: &&RowMove| m.list == RowList::Wavelengths && m.state.as_deref() == s;
            rows.iter().find(hit).is_some()
        };
        let mut own = Vec::new();
        for (x, y) in a.states.iter().zip(&b.states) {
            let (p, q) = (json(x), json(y));
            let mut fields = lensbench_project::doc_ops::changed_fields(&p, &q);
            if let Some(n) = q
                .get("primary")
                .filter(|_| moved(Some(&y.name)) || moved(None))
            {
                fields.insert("primary".into(), n.clone());
            }
            let mine = |m: &&RowMove| m.state.as_deref() == Some(&*y.name);
            let rows: Vec<RowMove> = rows.iter().filter(mine).cloned().collect();
            // 同じ値の行の入れ替えでは並びの値が変わらないので、動いた並びを書く
            for m in &rows {
                if let Some(x) = q.get(m.list.name()) {
                    fields.insert(m.list.name().into(), x.clone());
                }
            }
            if !fields.is_empty() || !rows.is_empty() {
                own.push(DocOp::SetState {
                    state: y.name.clone(),
                    block: None,
                    fields,
                    rows: Some(rows),
                });
            }
        }
        // 状態は系の値だけが変わる。並びをまるごと書くと、付いて行った状態のピックアップを前の文書の値で上書きする
        let same = a.states.len() == b.states.len()
            && (a.states.iter().zip(&b.states)).all(|(x, y)| {
                let x = State {
                    system: y.system.clone(),
                    ..x.clone()
                };
                x == *y
            });
        let base: Vec<RowMove> = (rows.iter().filter(|m| m.state.is_none()).cloned()).collect();
        for o in &mut ops {
            let DocOp::SetProject { fields, rows } = o else {
                continue;
            };
            if same {
                fields.remove("states");
            }
            for m in &base {
                fields.insert(m.list.name().into(), listed(m.list)?);
            }
            if moved(None) {
                fields.insert("primary".into(), b.primary.into());
            }
            *rows = (!base.is_empty()).then(|| base.clone()).or(rows.take());
        }
        ops.retain(|o| !matches!(o, DocOp::SetProject { fields, .. } if fields.is_empty()));
        if same {
            ops.extend(own);
        }
        Ok(ops)
    }

    /// 文書 a からこの下書きの文書 b への、視野・波長の行の動き
    fn moves(&self, a: &Project, b: &Project, owner: Option<&str>) -> Vec<RowMove> {
        let mut out = row_refs::moves_between(a, b);
        for list in RowList::ALL {
            let from = match list {
                RowList::Fields => &self.from.fields,
                RowList::Wavelengths => &self.from.waves,
            };
            let len = |p: &Project, s: Option<&str>| row_refs::row_count(p, list, s);
            let (was, now) = (len(a, owner), len(b, owner));
            if from.len() != now || from.iter().flatten().any(|i| *i >= was) {
                continue;
            }
            let at = |i: usize| from.iter().position(|x| *x == Some(i));
            let map: Vec<Option<usize>> = (0..was).map(at).collect();
            // 基本の行を動かすと、同じ数の行を持つ状態の行も一緒に動く
            let follow = |s: &&State| {
                let n = Some(s.name.as_str());
                owner.is_none()
                    && (row_refs::owns_rows(a, list, &s.name)
                        || row_refs::owns_rows(b, list, &s.name))
                    && (len(a, n), len(b, n)) == (was, now)
            };
            let with = b.states.iter().filter(follow).map(|s| Some(s.name.clone()));
            for state in std::iter::once(owner.map(str::to_string)).chain(with) {
                out.retain(|m| m.list != list || m.state != state);
                let map = map.clone();
                let m = RowMove { list, state, map };
                if !m.is_still() {
                    out.push(m);
                }
            }
        }
        out
    }

    /// 当てた後: 今の行を元の行とする
    pub fn settle_rows(&mut self) {
        self.from = RowFrom::still(self.from.fields.len(), self.from.waves.len());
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
        self.p_mut()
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
        &mut self.p_mut().states
    }
    fn sys_own(&self) -> &BTreeSet<String> {
        &self.sys_own
    }
    fn sys_own_mut(&mut self) -> &mut BTreeSet<String> {
        &mut self.sys_own
    }
    fn detector(&self) -> Option<&DetectorBlock> {
        self.p.detector_at(&self.exit())
    }
    fn detector_blocked(&self) -> Option<&'static str> {
        match *self.exit() {
            Exit::Top | Exit::Port { .. } => None,
            Exit::Back => Some("On this path the light goes back out of port A of the beam splitter, so there is no place for a detector after it. Choose a beam or a path that leaves by another port"),
            Exit::Mirror => Some("This path ends with a mirror that goes back (now off), which must stay the last block of the port, so a detector can't follow it. Delete the mirror, or choose another path"),
            Exit::Unknown => Some("The light of this beam or path turns back again or leaves by another side of a beam splitter, so the end of its path is not a fixed place in the project. Choose a beam or a path that ends after the last block of a port, and put the detector there"),
        }
    }
    fn lead_semi(&self) -> f64 {
        crate::figure::lead_semi(&self.p)
    }
    fn stop_at(&self) -> StopAt {
        self.stop_seen().at.clone()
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
        if let Some(Block::Stop { id, semi, .. }) = self.p_mut().blocks.first_mut() {
            if id.is_empty() {
                *semi = r;
            }
        }
    }

    fn stop_gap(&self) -> f64 {
        front_gap(&self.p, self.active_state())
            .map_or(0.0, |g| crate::doc_view::clean(g.t + self.front_inside))
    }

    fn set_stop_gap(&mut self, t: f64) -> Result<(), String> {
        let e = FigEdit::Span {
            k: None,
            t,
            inside: self.front_inside,
        };
        let p = self.doc();
        let Some(ops) = fig_ops(&p, self.active_state(), &e) else {
            return Ok(());
        };
        let q = lensbench_project::doc_ops::apply(&p, &ops?)?;
        // 視野の条件などは窓の下書きが持つので、空気のある所だけ移す
        let to = self.p_mut();
        (to.blocks, to.states) = (q.blocks, q.states);
        Ok(())
    }

    fn front_air(&self) -> Option<f64> {
        self.front_air_block()
    }

    fn set_front_air(&mut self, t: Option<f64>) {
        let has = self.front_air_block().is_some();
        match (t, has) {
            (Some(t), true) => {
                if let Some(Block::Air { t: at, .. }) = self.p_mut().blocks.first_mut() {
                    *at = t;
                }
            }
            (Some(t), false) if !self.lead_stop() => self.p_mut().blocks.insert(0, air(t)),
            (None, true) => {
                self.p_mut().blocks.remove(0);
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
        if let Some(Block::Stop { id: at, .. }) = self.p_mut().blocks.first_mut() {
            *at = id;
        }
        Some(0)
    }

    fn stop_is_block(&self) -> bool {
        self.stop_seen().block
    }

    fn stop_label(&self, k: usize) -> String {
        let s = self.stop_seen();
        if let (true, Some(l)) = (s.at == StopAt::Pick(k), &s.label) {
            return l.clone();
        }
        let q = self.shown();
        lensbench_project::rows::rows(&q)
            .get(k)
            .map(crate::row_view::label)
            .unwrap_or_default()
    }

    fn active_state(&self) -> Option<&str> {
        self.state.as_deref()
    }

    fn row_from(&self) -> &RowFrom {
        &self.from
    }

    fn set_row_from(&mut self, r: RowFrom) {
        self.from = r;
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
        go(&mut self.p_mut().blocks, f);
    }

    fn set_detector(&mut self, d: Option<DetectorBlock>) {
        let e = self.exit().into_owned();
        let d = d.map(|mut d| {
            // 口の先の検出器はいくつも置けるので、名前で見分ける
            if d.id.is_empty() && matches!(e, Exit::Port { .. }) {
                d.id = detector_id(&self.p);
            }
            Block::Detector(d)
        });
        let Some(list) = self.p_mut().exit_list_mut(&e) else {
            return;
        };
        if let Some(Block::Detector(_)) = list.last() {
            list.pop();
        }
        list.extend(d);
    }
}

/// 空いている検出器の名前（`cam1`・`cam2`…）
fn detector_id(p: &Project) -> String {
    let taken = crate::fig_edit::block_ids(p);
    (1..)
        .map(|k| format!("cam{k}"))
        .find(|id| !taken.contains(id.as_str()))
        .unwrap_or_default()
}

/// id の無い空気のブロック
fn air(t: f64) -> Block {
    serde_json::from_value(serde_json::json!({ "type": "air", "t": t })).expect("air block")
}
