//! 要素・群の名前の付け替えの跡。名前を変える前の文書を見て頼んだ変更（計算を待つ間の操作・組み直しを待つ値）を、付け替えた後の
//! 同じ物に当てるのに使う。前の名前をほかの物が使っていても取り違えない

use crate::doc::Doc;
use lensbench_project::doc_ops::DocOp;
use std::sync::Arc;

/// 開いてから当てた付け替え（前の名前, 新しい名前。当てた順）。元に戻した文書は、戻した先の跡を持つ
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Trail(Arc<Vec<(String, String)>>);

/// 付け替えの並び
pub type Steps = Vec<(String, String)>;

impl Trail {
    /// 操作 ops を当てた後の跡
    pub fn with(&self, ops: &[DocOp]) -> Trail {
        let mut new = ops.iter().filter_map(|o| match o {
            DocOp::RenameBlock { block, to } if block != to => Some((block.clone(), to.clone())),
            _ => None,
        });
        match new.next() {
            None => self.clone(),
            Some(x) => Trail(Arc::new(
                self.0.iter().cloned().chain([x]).chain(new).collect(),
            )),
        }
    }

    /// この跡の文書の名前を、跡 `to` の文書の名前にする付け替え（枝分かれした所まで戻し、そこから当てる）
    pub fn to(&self, to: &Trail) -> Steps {
        if Arc::ptr_eq(&self.0, &to.0) {
            return Vec::new();
        }
        let same = self.0.iter().zip(to.0.iter()).take_while(|(a, b)| a == b);
        let n = same.count();
        let back = self.0[n..]
            .iter()
            .rev()
            .map(|(a, b)| (b.clone(), a.clone()));
        back.chain(to.0[n..].iter().cloned()).collect()
    }
}

/// 名前 `id`（取り込みの中の要素は `T/L2` の形）を `steps` で付け替える
pub fn follow(steps: &[(String, String)], id: &mut String) {
    for (a, b) in steps {
        if let Some(rest) = id.strip_prefix(a.as_str()) {
            if rest.is_empty() || rest.starts_with('/') {
                *id = format!("{b}{rest}");
            }
        }
    }
}

impl Doc {
    /// 名前を `steps` で付け替えた文書（無くなった物の分は飛ばす）
    pub fn renamed(&self, steps: &[(String, String)]) -> Result<Doc, String> {
        let mut d = self.clone();
        for (a, b) in steps {
            let v = serde_json::to_value(&*d.project).map_err(|e| e.to_string())?;
            if lensbench_project::refs::ids(&v).contains(a) {
                d = d.apply(&[DocOp::RenameBlock {
                    block: a.clone(),
                    to: b.clone(),
                }])?;
            }
        }
        Ok(d)
    }
}
