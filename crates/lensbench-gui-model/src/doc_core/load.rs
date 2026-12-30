//! 今の文書を組んで読ませる: 書くファイル、段の積み方、返事の受け方。段は serve の 1 本で、文書を変えて組み直すとその段に積む。
//! 書く・頼むのは画面

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{DocCore, DocKey, Loading};
use crate::combo_doc::Snap;

/// 読ませるときの serve の段
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepsAs {
    /// 空から（開いた・作ったばかりの組合せ、組合せでない系）
    Clear,
    /// 変更の名前で 1 段積む
    Push,
    /// そのまま（設定のフォルダが変わった・serve から追ったなど）
    Keep,
    /// 変更の途中の下書き
    Draft,
}

/// 系のファイルの読ませ方
#[derive(Debug, Clone, PartialEq)]
pub struct LoadPlan {
    /// 組合せの今の状態か光束（光束の名前なら、光束の経路・状態・折り返しを当てた系）
    pub state: Option<String>,
    pub steps: StepsAs,
    /// 積む段の名前
    pub step: Option<String>,
}

/// 前の読み込みを待つ間に続けた変更の 1 段
#[derive(Debug, Clone, PartialEq)]
pub struct PassedStep {
    pub name: String,
    /// 変更の後の文書（プロジェクトの JSON）
    pub project: String,
    pub state: Option<String>,
}

impl DocCore {
    /// ファイル p は今の組合せを書いたもの
    fn is_combo(&self, p: &Path) -> bool {
        self.loc.combo_path.as_deref() == Some(p)
    }

    /// 今の文書を書くファイル（作業フォルダ dir の下）。返事を待っている読み込みのファイルは書き直さない（まだ読んで
    /// いなければ、後の編集まで前の段に入る）
    pub fn build_path(&self, dir: &Path) -> PathBuf {
        let keep = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
        let name: String = (self.doc.name().chars())
            .map(|c| if keep(c) { c } else { '_' })
            .collect();
        let name = if name.is_empty() { "combo" } else { &name };
        let path = dir.join(format!("{name}.json"));
        if self.combo_hist.reading() == Some(&*path) {
            return dir.join(format!("{name}~.json"));
        }
        path
    }

    /// 今の文書を組む（書く前に。書けなくても、同じ文書を画面ごとに書き直さない）
    pub fn building(&mut self) {
        self.loc.built_combo = Snap::of(&self.doc);
        self.combo_hist.built(&self.doc);
    }

    /// 組んだ文書 project（key は正規化した鍵。無ければ作る）をファイル path に書いた
    pub fn built_to(&mut self, project: Value, key: Option<DocKey>, path: &Path) {
        let seen = (self.doc.gui_view(), self.doc.trail());
        self.loc.remember_or(&project, key, seen);
        self.loc.built = Some(project);
        if self.serve_doc() {
            // 読み込んである系は同じ組合せ（書くファイルが替わるだけ）
            self.loc.file = Some(path.to_path_buf());
        }
        self.loc.combo_path = Some(path.to_path_buf());
    }

    /// 系のファイル p の読ませ方
    pub fn load_plan(&self, p: &Path) -> LoadPlan {
        let combo = self.is_combo(p);
        let h = &self.combo_hist;
        let step = h.sent_step().filter(|_| combo);
        LoadPlan {
            state: combo
                .then(|| self.doc.gui_view().shown().map(str::to_string))
                .flatten(),
            steps: match (&step, combo && h.serve_keep) {
                (_, false) => StepsAs::Clear,
                _ if h.drafting() => StepsAs::Draft,
                (Some(_), true) => StepsAs::Push,
                (None, true) => StepsAs::Keep,
            },
            step,
        }
    }

    /// 系のファイル p の読み込みを頼む: 返事がどの文書のものかを覚え、まだ積んでいない段を読みに出す（積んだら消し、serve の
    /// 段を空から読むなら serve の段より前の段に移す。どちらも読めたら [`DocCore::end_load`] で）。読ませ方と、前の読み込みを
    /// 待つ間に続けた変更（1 つずつの段として積ませる。まとめて 1 段にすると、最後の変更を戻したときに前の変更まで戻る）を返す
    pub fn begin_load(&mut self, p: &Path) -> (LoadPlan, Vec<PassedStep>) {
        // 別のファイルを開いたら、待たせていた組合せの読み直しはやめる（後から組合せで上書きしない）
        self.load_stale &= self.is_combo(p);
        self.combo_hist.land(false);
        let plan = self.load_plan(p);
        let built = (self.loc.built_combo.get().cloned()).filter(|_| self.is_combo(p));
        let mut passed = Vec::new();
        if let Some(built) = &built {
            let h = &mut self.combo_hist;
            h.sent_to_serve(plan.steps != StepsAs::Clear, p);
            passed = h.passed(built);
            // 開いた・作った・文書の段で戻した組合せは serve の段を空から（その後の組み直しは段を残す）。空から読んだのが
            // 下書きなら、その前の系は serve に無いので、次も空から（段は手元で持つ）
            if !h.serve_keep {
                self.serve_hist.clear();
            }
            h.serve_keep |= !h.drafting();
        } else {
            self.combo_hist.serve_keep = false;
            self.serve_hist.clear();
        }
        let steps = (passed.into_iter())
            .map(|s| {
                let project = serde_json::to_value(&s.mark.project).unwrap_or_default();
                // 戻ったときに、この文書の見え方にする
                (self.loc).passed(&project, (&s.mark.view, &s.mark.trail));
                PassedStep {
                    name: s.name,
                    project: project.to_string(),
                    state: s.mark.view.shown().map(str::to_string),
                }
            })
            .collect();
        let rev = self.loc.built_combo.rev;
        self.sys.loading = built.map_or(Loading::Other, |m| Loading::Combo(Box::new(m), rev));
        (plan, steps)
    }

    /// 読み込みの返事が来た（面の表の返事はまだ）。先に [`DocCore::sync_names`] を呼ぶ
    pub fn end_load(&mut self) {
        self.combo_hist.land(true);
        self.sys.loaded = std::mem::take(&mut self.sys.loading);
        self.rows_built();
    }

    /// 読み込みが誤りになった（段は手元に戻す）。組合せの文書の読み込みだったか
    pub fn fail_load(&mut self) -> bool {
        self.combo_hist.land(false);
        let was = std::mem::take(&mut self.sys.loading);
        matches!(was, Loading::Combo(..))
    }
}
