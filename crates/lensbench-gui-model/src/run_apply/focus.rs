//! フォーカスカーブの結果を文書に入れる: 解いた動きを `motions` に足す（フォーカスの動きは 1 つだけなので、あれば置き換える）

use lensbench_design::views::FocusView;
use lensbench_project::doc_ops::DocOp;
use lensbench_project::Project;

/// 結果 r の動きを文書 t に入れる操作
pub fn apply_ops(t: &Project, r: &FocusView) -> Vec<DocOp> {
    super::motion::put(t, &r.motion)
}
