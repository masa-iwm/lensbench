//! 型で読めたプロジェクトの中身の検査（読み込みと、文書の操作を当てた後の両方で使う）

use crate::Project;

impl Project {
    /// 型で読めたプロジェクトの中身の決まり（id の綴りと重複・面の操作の参照・検出器と分岐の並び・面の仕上げ・光束・
    /// 光源・範囲・動き・状態が変える値）を確かめる。ここを通らないものは、書き出しても [`Project::from_json`] が開かない
    pub fn validate(&self) -> lensbench_core::Result<()> {
        crate::faces::check_op_refs(&self.blocks)?;
        crate::faces::check_state_op_refs(&self.states)?;
        crate::ids::check_ids(&self.blocks)?;
        crate::model::check_detectors(&self.blocks)?;
        crate::model::check_branches(&self.blocks)?;
        crate::finish::specs(self)?;
        self.check_beams()?;
        self.check_sources()?;
        self.check_ranges()?;
        self.check_motions()?;
        // 状態の set・project は当てる先の型で読むときに確かめる（綴りの誤り・変えられない項目を、展開の前に出す）
        for st in &self.states {
            self.state_values(st)?;
        }
        Ok(())
    }
}
