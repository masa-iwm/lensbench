//! 文書の見え方: ブロックの木から作る「行」（要素 1 つと後ろの空気）の並び。
//!
//! 行は、BS の経路（[`Project::path`]）に沿ってブロックの木をたどった順の、空気でないブロックの並び。群は開いて
//! 中のブロックを並べ（行は入っている群の id を持つ）、BS では経路の文字で選んだ口の先へ進む。往路を戻る鏡で
//! 戻ったら、BS で口 D へ出るときだけ D の先へ続く。合流（join）で終わる。
//!
//! 行は文書から毎回作る見え方で、保存しない（文書はブロックの木だけ）。状態ごとの値は、状態を当てた
//! プロジェクト（[`Project::with_state`]）から作る。
//!
//! 行にならないブロック: 空気（前の行の後ろの空気か、並びの頭の空気）、検出器、最上位の頭の id の無い絞り
//! （系の入射の絞り。その後の空気は最初の行の前の空気）

use crate::model::{Block, Project};
use crate::{NodePath, NodeStep};

/// 空気のブロック 1 つ（行の後ろ・前の空気）
#[derive(Debug, Clone, PartialEq)]
pub struct Air {
    /// 空気のブロックの id（無ければ空）
    pub id: String,
    pub t: f64,
    /// 間隔を満たす媒質（空なら空気）
    pub medium: String,
    /// 木の中の場所
    pub node: NodePath,
}

/// 行: 経路に沿った要素のブロック 1 つ
#[derive(Debug, Clone)]
pub struct Row {
    /// ブロックの id
    pub id: String,
    /// 木の中の場所
    pub node: NodePath,
    pub block: Block,
    /// BS: 光が出る口（0 = B（透過）, 1 = C（反射））
    pub port: Option<usize>,
    /// 入っている群の id（外から内）
    pub groups: Vec<String>,
    /// 後ろの空気（往路を戻る鏡・合流には無い）。分岐のある BS は、出る口の先の頭の空気
    pub air: Option<Air>,
    /// 前の空気のうち、ほかの行の後ろの空気でないもの（最初の行の前の空気、BS の口 D の先の頭の空気）
    pub lead: Option<Air>,
    /// 分岐のある BS: 出る口の先で往路を戻り、BS を通って口 D へ出る（2 回目に通った後の間隔は D の先の頭の空気）
    pub back_to_d: bool,
}

impl Row {
    /// ON か（[`is_on`]）
    pub fn on(&self) -> bool {
        is_on(&self.block)
    }

    /// 後ろの空気の厚さ（無ければ None）
    pub fn air_t(&self) -> Option<f64> {
        self.air.as_ref().map(|a| a.t)
    }
}

/// ブロックが ON か（ON/OFF を持たないブロックはいつも ON）
pub fn is_on(b: &Block) -> bool {
    match b {
        Block::Lens { place, .. }
        | Block::Surfaces { place, .. }
        | Block::Import { place, .. }
        | Block::Splitter { place, .. }
        | Block::Mirror { place, .. } => place.on,
        _ => true,
    }
}

/// 最上位の頭の id の無い絞り（系の入射の絞り）があるか
pub fn lead_stop(p: &Project) -> bool {
    matches!(p.blocks.first(), Some(Block::Stop { id, .. }) if id.is_empty())
}

/// プロジェクトの行（状態は当てない。状態ごとの値は [`Project::with_state`] を当ててから）
pub fn rows(p: &Project) -> Vec<Row> {
    let letters: Vec<char> = p
        .path
        .as_deref()
        .unwrap_or("")
        .chars()
        .map(|c| c.to_ascii_uppercase())
        .filter(|c| matches!(c, 'T' | 'R'))
        .collect();
    let mut w = Walker {
        letters: letters.into_iter(),
        out: Vec::new(),
        open: None,
        lead: None,
    };
    let skip = usize::from(lead_stop(p));
    let mut passed = 0;
    let mut pre = Vec::new();
    w.list(&p.blocks, skip, &mut pre, None, &[], &mut passed);
    w.out
}

enum Flow {
    On,
    /// 往路を戻る鏡で戻り始めた
    Back,
}

struct Walker {
    letters: std::vec::IntoIter<char>,
    out: Vec<Row>,
    /// 後ろの空気を受け取れる行（直前に並べた行）
    open: Option<usize>,
    /// 次の行の前の空気（並びの頭の空気）
    lead: Option<Air>,
}

fn air_of(b: &Block, node: &[NodeStep]) -> Option<Air> {
    match b {
        Block::Air { id, t, medium } => Some(Air {
            id: id.clone(),
            t: *t,
            medium: medium
                .as_ref()
                .map(crate::MediumSpec::text)
                .unwrap_or_default(),
            node: NodePath(node.to_vec()),
        }),
        _ => None,
    }
}

impl Walker {
    fn letter(&mut self, default_r: bool) -> char {
        self.letters
            .next()
            .unwrap_or(if default_r { 'R' } else { 'T' })
    }

    fn push(&mut self, b: &Block, node: &[NodeStep], groups: &[String], port: Option<usize>) {
        self.out.push(Row {
            id: crate::model::block_id(b).to_string(),
            node: NodePath(node.to_vec()),
            block: b.clone(),
            port,
            groups: groups.to_vec(),
            air: None,
            lead: self.lead.take(),
            back_to_d: false,
        });
    }

    /// 並び v（skip 番目から）をたどる。arm は BS の腕の中なら腕の番号。passed は並びの中で通った分岐の無い BS の数
    fn list(
        &mut self,
        v: &[Block],
        skip: usize,
        pre: &mut Vec<NodeStep>,
        arm: Option<u8>,
        groups: &[String],
        passed: &mut usize,
    ) -> Flow {
        for (i, b) in v.iter().enumerate().skip(skip) {
            pre.push(match arm {
                Some(a) => NodeStep::Arm(a, i),
                None => NodeStep::Block(i),
            });
            let flow = self.block(b, pre, groups, passed);
            pre.pop();
            match flow {
                Some(f) => return f,
                None => continue,
            }
        }
        Flow::On
    }

    /// ブロック 1 つ。Some なら並びをそこで終える
    fn block(
        &mut self,
        b: &Block,
        node: &mut Vec<NodeStep>,
        groups: &[String],
        passed: &mut usize,
    ) -> Option<Flow> {
        match b {
            Block::Air { .. } => {
                let a = air_of(b, node);
                match self.open.take() {
                    Some(k) => self.out[k].air = a,
                    None => self.lead = a,
                }
                None
            }
            Block::Detector(_) => None,
            Block::Group { id, blocks, .. } => {
                let mut g = groups.to_vec();
                g.push(id.clone());
                match self.list(blocks, 0, node, None, &g, passed) {
                    Flow::On => None,
                    Flow::Back => Some(Flow::Back),
                }
            }
            Block::Splitter { spec, .. } => {
                let port = usize::from(self.letter(spec.arm == crate::splitter::Arm::R) == 'R');
                self.open = None;
                self.push(b, node, groups, Some(port));
                let k = self.out.len() - 1;
                let arms = [&spec.ports.b, &spec.ports.c, &spec.ports.d];
                if arms.iter().all(|a| a.is_empty()) {
                    *passed += 1;
                    self.open = Some(k);
                    return None;
                }
                // 分岐のある BS: 出る口の先へ（頭の空気は BS の後ろの空気）
                self.open = Some(k);
                let mut sub = 0;
                match self.list(arms[port], 0, node, Some(port as u8), groups, &mut sub) {
                    Flow::On => Some(Flow::On),
                    Flow::Back => {
                        // 戻る途中で通る分岐の無い BS の文字（A へ戻るとする）
                        for _ in 0..sub {
                            self.letters.next();
                        }
                        // B から戻る: 透過で A・反射で D。C から戻る: 透過で D・反射で A
                        let l = self.letter(spec.arm == crate::splitter::Arm::R);
                        if (port == 0) == (l == 'R') {
                            self.out[k].back_to_d = true;
                            self.open = None;
                            self.lead = None;
                            let mut d = 0;
                            self.list(arms[2], 0, node, Some(2), groups, &mut d);
                            Some(Flow::On)
                        } else {
                            Some(Flow::Back)
                        }
                    }
                }
            }
            Block::Mirror { back: true, .. } => {
                self.open = None;
                self.push(b, node, groups, None);
                Some(Flow::Back)
            }
            Block::Join { .. } => {
                self.open = None;
                self.push(b, node, groups, None);
                Some(Flow::On)
            }
            _ => {
                self.open = None;
                self.push(b, node, groups, None);
                self.open = Some(self.out.len() - 1);
                None
            }
        }
    }
}
