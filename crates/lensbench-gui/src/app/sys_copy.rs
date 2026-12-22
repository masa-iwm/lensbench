//! serve の系の写し（文書モデルの 1 段目）。serve から読んだ結果で、GUI はこれを見て描く。
//! 書き換えるのは返事を受けたとき（[`Core::take`]）と、系を開き直す・新規にするときだけ

use super::*;

/// serve の系の写し
#[derive(Default)]
pub(super) struct SysCopy {
    /// load の結果（系の概要）
    pub(super) summary: Option<Value>,
    /// info の結果
    pub(super) info: Option<Value>,
    /// パラメータの今の値
    pub(super) param_vals: HashMap<String, f64>,
    /// 面の表の行・玉と群・ブロック
    pub(super) ld_rows: Vec<lens_data::Row>,
    pub(super) ld_units: Vec<lens_data::Unit>,
    pub(super) ld_blocks: Vec<lens_data::Block>,
    /// 組合せの要素のブロックの id と往路の面の範囲（load の `blocks`。要素の行の範囲）
    pub(super) elem_blocks: Vec<(String, Vec<[usize; 2]>)>,
    /// 同じブロックの復路の面の範囲（load の `blocks` の back。復路の行の値を往路の面へ書く）
    pub(super) elem_back: Vec<(String, Vec<[usize; 2]>)>,
    /// 光束の `turn` で玉の中で折り返しながらたどった面: [系の面, 要素の面の番号]（load の `blocks` の turned）
    pub(super) elem_turned: Vec<(String, Vec<[usize; 2]>)>,
    /// 文書と、その文書を組んだ面の表の行の厚み（最後にそろって分かったもの。行の厚みのうち空気の分を読む）。組合せから
    /// 組んだ系でなければ None で、今の文書と今の行から読む
    pub(super) gaps: Option<GapBase>,
    /// 頼んでいる読み込みの文書
    pub(super) loading: Loading,
    /// 読み込みの返事が来て、面の表の返事を待っている間の、読んだ文書
    pub(super) loaded: Loading,
    /// 選んだ機構部品の札に出す mech-check の結果: 頼んだときの系の世代と、結果（None は待っている）
    pub(super) mech_check: Option<(u64, Option<std::sync::Arc<Value>>)>,
}

/// [`SysCopy::gaps`]
pub(super) struct GapBase {
    pub(super) mark: crate::combo_doc::DocMark,
    /// 面の表の行の厚み
    pub(super) t: Vec<f64>,
}

/// 読み込んだ中身がどの文書のものか
#[derive(Default)]
pub(super) enum Loading {
    /// 読み込みは無い、または待っている間に組合せのファイルを書き直したので、どの文書を読んだか決まらない（続けて
    /// 読み直すので、それまで前の [`SysCopy::gaps`] を使う）
    #[default]
    Unknown,
    /// 組合せの文書
    Combo(Box<crate::combo_doc::DocMark>),
    /// 組合せでない系
    Other,
}

impl SysCopy {
    /// 面の表の行を入れ替える。読み込みの後の最初の返事なら、読んだ文書と組にして覚える（文書だけ先に入れ替えると、
    /// 間に打った厚みの差が古い行から取られる）
    pub(super) fn put_rows(&mut self, rows: Vec<lens_data::Row>) {
        match std::mem::take(&mut self.loaded) {
            Loading::Unknown => {}
            Loading::Combo(mark) => {
                self.gaps = Some(GapBase {
                    mark: *mark,
                    t: rows.iter().map(|r| r.t).collect(),
                });
            }
            Loading::Other => self.gaps = None,
        }
        self.ld_rows = rows;
    }

    /// mech-check の返事（誤りなら {"error": …}）を受ける
    pub(super) fn took_mech_check(&mut self, v: Value) {
        if let Some((_, r)) = &mut self.mech_check {
            *r = Some(std::sync::Arc::new(v));
        }
    }
}

impl Core {
    /// 機構部品を選んでいる間、今の系の mech-check を（無ければ）頼み、結果を図の札へ渡す（[`crate::combo::mech::check`]）
    pub(super) fn mech_check_tick(&mut self, ctx: &egui::Context) {
        let want = crate::combo::mech::selected(ctx).is_some()
            && !self.d.doc.truth_ref().mechanics.is_empty()
            && self.d.sys.summary.is_some();
        if !want {
            return;
        }
        if self
            .d
            .sys
            .mech_check
            .as_ref()
            .is_none_or(|(g, _)| *g != self.d.sys_gen)
        {
            self.d.sys.mech_check = Some((self.d.sys_gen, None));
            self.calc(Tag::MechCheck, serde_json::json!({ "cmd": "mech-check" }));
        }
        let r = self.d.sys.mech_check.as_ref().and_then(|(_, r)| r.clone());
        crate::combo::mech::put_check(ctx, r);
    }
}
