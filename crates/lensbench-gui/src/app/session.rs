//! 次に開いたときに戻す文書と画面の様子（app.rs から分けた）

use super::*;

/// 次に開いたときに戻す、開いていた文書と画面の様子（好みの [`Settings`] と分ける）。
/// 保存するときだけ今の文書と画面から作る（毎フレーム写さない）
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Session {
    pub combo: lensbench_docedit::doc::Doc,
    /// 今のパネルの並び（区画ごと。区画の大きさは好みの `frame`）
    pub area_tabs: Option<Layout>,
    /// 系のパネルで見るパラメータ（3.t、G1.shift など）
    pub params: Vec<String>,
    /// レイアウト図の見る面
    pub view_plane: ViewPlane,
    /// 条件の帯の視野・波長（留めていない解析のパネルが従う）
    pub conds: Conds,
    /// 最適化・公差・差し替え・ズームのパネルの設定（serve と同じ形。次に開いたときも残す）
    pub panels: Value,
    /// 結果のボードの比べる相手と控え（[`lensbench_docedit::board::Board`] の JSON。カードは並びの解析のパネル）
    #[serde(skip_serializing_if = "Value::is_null")]
    pub board: Value,
    /// カードの変更を捨てて閉じた: カードも `board`（ファイルのボード）から作る
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub filed_cards: bool,
    /// 控えを残したか消してから、ファイルに保存していない（変更の印）
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub keeps_unsaved: bool,
    /// 系に入らない設定を変えてからファイルに保存していなければ、最後に保存した・開いたときの物
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_sets: Option<lensbench_gui_model::run_set::extras::Extras>,
    /// ほかのタブの文書の様子（タブの並び。前の版の設定には無い）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<Session>,
    /// 今のタブの位置（ほかのタブの間の。0 は先頭）
    #[serde(skip_serializing_if = "is_zero")]
    pub at: usize,
    /// 文書の保存先（Ctrl+S の書き先。タブの名前）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_path: Option<String>,
    /// `doc_path` を開いた・保存したときの中身の印（戻した文書で上書きする前に、書き換わっていないかを見る）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_mark: Option<String>,
    /// 保存先の無い組合せを作った元のファイル（.zmx。タブの名前）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_from: Option<String>,
    /// 最後に保存した・開いた組合せ（戻した文書の変更の印。今の組合せと同じなら印なし）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved: Option<lensbench_docedit::doc::Doc>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl Default for Session {
    fn default() -> Self {
        Session {
            combo: Default::default(),
            area_tabs: None,
            params: Vec::new(),
            view_plane: ViewPlane::Yz,
            conds: Conds::default(),
            panels: Value::Null,
            board: Value::Null,
            filed_cards: false,
            keeps_unsaved: false,
            saved_sets: None,
            others: Vec::new(),
            at: 0,
            doc_path: None,
            doc_mark: None,
            doc_from: None,
            saved: None,
        }
    }
}

impl Core {
    /// 起動で、ファイルに保存していない前回の文書を戻したことを、下の行に出す（閉じるときに聞かずに残した無題の文書など）
    pub(super) fn tell_restored(&mut self) {
        let names: Vec<String> = (self.order.iter())
            .filter_map(|&id| self.doc_label(id))
            .filter_map(|(name, dirty)| dirty.then_some(name))
            .collect();
        if names.is_empty() {
            return;
        }
        let names = names.join(tr(", "));
        let note = trf(
            "Brought back the work of the last session (not saved to a file: {})",
            &[&names],
        );
        self.d.load_note = Some(note.clone());
        self.info(note);
    }
}

impl Session {
    /// 読んだ組合せの相対パスを、設定のフォルダから戻す（ポータブル・--settings のとき）
    pub(super) fn resolve_paths(&mut self) {
        if let Some(b) = crate::portable::base() {
            self.map_combo_paths(&|p: &str| crate::portable::from_stored(p, b));
        }
    }

    /// 組合せのパスを書き換える（ほかのタブの文書も）
    pub(super) fn map_combo_paths(&mut self, f: &dyn Fn(&str) -> String) {
        self.combo.map_paths(f);
        if let Some(c) = &mut self.saved {
            c.map_paths(f);
        }
        for p in [&mut self.doc_path, &mut self.doc_from]
            .into_iter()
            .flatten()
        {
            *p = f(p);
        }
        for o in &mut self.others {
            o.map_combo_paths(f);
        }
    }
}
