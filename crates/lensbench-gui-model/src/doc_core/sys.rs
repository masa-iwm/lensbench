//! 組んだ系の写し: serve から読んだ結果と、それがどの文書のものか。書き換えるのは返事を受けたときと、系を開き直す・新規に
//! するときだけ

use std::collections::HashMap;

use lensbench_docedit::doc::Doc;
use lensbench_docedit::trail::{follow, Trail};
use serde_json::Value;

use super::back::{PasteRest, RowEdits};
use super::held::{Held, ReadFace};
#[cfg(doc)]
use super::DocCore;
use crate::lens_data::{self, TypedRows};
use crate::notices::NoticeCopy;

/// serve の系の写し
#[derive(Default)]
pub struct SysCopy {
    /// load の結果（系の概要）
    pub summary: Option<Value>,
    /// info の結果
    pub info: Option<Value>,
    /// パラメータの今の値
    pub param_vals: HashMap<String, f64>,
    /// 面の表の行・玉と群・ブロック
    pub ld_rows: Vec<lens_data::Row>,
    /// 行がまだ追いついていない、面の表で打った値
    pub typed: TypedRows,
    pub ld_units: Vec<lens_data::Unit>,
    pub ld_blocks: Vec<lens_data::Block>,
    /// 組合せの要素のブロックの id と往路の面の範囲（load の `blocks`。要素の行の範囲）
    pub elem_blocks: Vec<(String, Vec<[usize; 2]>)>,
    /// 同じブロックの復路の面の範囲（load の `blocks` の back。復路の行の値を往路の面へ書く）
    pub elem_back: Vec<(String, Vec<[usize; 2]>)>,
    /// 光束の `turn` で玉の中で折り返しながらたどった面: [系の面, 要素の面の番号]（load の `blocks` の turned）
    pub elem_turned: Vec<(String, Vec<[usize; 2]>)>,
    /// 文書と、その文書を組んだ面の表の行の厚み（最後にそろって分かったもの。行の厚みのうち空気の分を読む）。組合せから
    /// 組んだ系でなければ None で、今の文書と今の行から読む
    pub gaps: Option<GapBase>,
    /// 頼んでいる読み込みの文書
    pub loading: Loading,
    /// 読み込みの返事が来て、面の表の返事を待っている間の、読んだ文書
    pub loaded: Loading,
    /// 行を組んだ文書から、面の表の変更だけで進んだ文書の版の範囲（最初, 最後）。この間は、行の並び・要素との対応・
    /// 空気のほかの分が変わらない（[`DocCore::rows_current`]）
    pub row_revs: (u64, u64),
    /// ソルブ・ピックアップなどを serve の write_back に頼んだときの文書の版
    pub asked_back: Option<u64>,
    /// ズームカーブの設定の初めの値を頼んだときの文書の版
    pub asked_zoom: Option<u64>,
    /// 状態から作る動きを頼んだときの文書の版
    pub asked_motion: Option<u64>,
    /// 組み直しが終わるまで待たせている、面の表で打った値（[`DocCore::hold_rows`]）
    pub held_rows: Vec<Held>,
    /// 右の設定の面の欄に読んだ面
    pub read_face: Option<ReadFace>,
    /// 途中の、ソルブ・ピックアップつきの貼り付け
    pub paste: Option<PasteRest>,
    /// 面の表からの変更で、まだ組めていないもの（[`DocCore::row_edit_done`]）
    pub row_edits: Option<RowEdits>,
    /// 面の範囲・ブロックの名前（[`SysCopy::elem_blocks`] など）が、どの付け替えまで済んだ文書のものか（[`DocCore::sync_names`]）
    pub named: Trail,
    /// serve の系を組んだ文書の、名前の付け替えの跡（返事の名前はこの文書のもの）
    pub built_named: Trail,
    /// 最後に頼んだ文書を組めなかった理由（組めたら消す）
    pub build_failed: Option<String>,
    /// 当てられなかった理由と、そのときの文書（その文書の系を組み終わってから出し直す）
    pub paste_refused: Option<(Doc, String)>,
    /// 選んだ機構部品の札に出す mech-check の結果: 頼んだときの系の世代と、結果（None は待っている）
    pub mech_check: Option<(u64, Option<std::sync::Arc<Value>>)>,
    /// 文書の注意（serve の `notices` の写し）
    pub notices: NoticeCopy,
    /// 要素を全部消した文書に合わせて、画面を空にした（元に戻したら組み直す）
    pub emptied: bool,
    /// 同梱のカタログ（屈折率だけ）から取ったガラスの名前
    pub builtin_glass: Vec<String>,
}

/// [`SysCopy::gaps`]
pub struct GapBase {
    pub mark: Doc,
    /// 文書の版
    pub rev: Option<u64>,
    /// 面の表の行の厚み
    pub t: Vec<f64>,
}

/// 読み込んだ中身がどの文書のものか
#[derive(Default)]
pub enum Loading {
    /// 読み込みは無い、または前の文書のもの
    #[default]
    Unknown,
    /// 組合せの文書
    Combo(Box<Doc>, Option<u64>),
    /// 組合せでない系
    Other,
}

impl SysCopy {
    /// 組んだ系の要素のブロックの面の範囲
    pub fn built(&self) -> lens_data::Built<'_> {
        lens_data::Built {
            fwd: &self.elem_blocks,
            back: &self.elem_back,
            turned: &self.elem_turned,
        }
    }

    /// 面の表の行を入れ替える。読み込みの後の最初の返事なら、読んだ文書と組にして覚える（文書だけ先に入れ替えると、
    /// 間に打った厚みの差が古い行から取られる）
    pub fn put_rows(&mut self, rows: Vec<lens_data::Row>) {
        match std::mem::take(&mut self.loaded) {
            Loading::Unknown => {}
            Loading::Combo(mark, rev) => {
                self.gaps = Some(GapBase {
                    mark: *mark,
                    rev,
                    t: rows.iter().map(|r| r.t).collect(),
                });
            }
            Loading::Other => self.gaps = None,
        }
        self.ld_rows = rows;
    }

    /// mech-check の返事（誤りなら {"error": …}）を受ける
    pub fn took_mech_check(&mut self, v: Value) {
        if let Some((_, r)) = &mut self.mech_check {
            *r = Some(std::sync::Arc::new(v));
        }
    }
}

impl SysCopy {
    /// 読み込んだ系（[`SysCopy::loaded`]）の面の範囲を置いた: 名前を、跡 `now` の今の文書のものにする
    pub fn name_faces(&mut self, now: &Trail) {
        let mark = match &mut self.loaded {
            Loading::Combo(mark, _) => Some(mark),
            _ => None,
        };
        self.built_named = mark.as_ref().map_or(now, |m| &m.trail).clone();
        let steps = self.built_named.to(now);
        if let Some(m) = mark {
            if let Ok(d) = m.renamed(&steps) {
                **m = d;
            }
        }
        let faces = [&mut self.elem_blocks, &mut self.elem_back];
        (faces.into_iter().flatten()).for_each(|x| follow(&steps, &mut x.0));
        (self.elem_turned.iter_mut()).for_each(|x| follow(&steps, &mut x.0));
    }

    /// 面の表の返事のブロックを置く（名前は跡 `now` の今の文書のものに）
    pub fn put_units(&mut self, mut units: Vec<lens_data::Unit>, now: &Trail) {
        let steps = self.built_named.to(now);
        units.iter_mut().for_each(|u| follow(&steps, &mut u.name));
        self.ld_blocks = lens_data::tree(&units);
        self.ld_units = units;
    }

    /// 文書の名前を `steps` で付け替えた: 系の写しの名前も同じに
    pub(super) fn rename(&mut self, steps: &[(String, String)]) {
        let faces = [&mut self.elem_blocks, &mut self.elem_back];
        (faces.into_iter().flatten()).for_each(|x| follow(steps, &mut x.0));
        (self.elem_turned.iter_mut()).for_each(|x| follow(steps, &mut x.0));
        (self.ld_blocks.iter_mut()).for_each(|b| follow(steps, &mut b.name));
        (self.ld_units.iter_mut()).for_each(|u| follow(steps, &mut u.name));
        let marks = (self.gaps.iter_mut().map(|g| &mut g.mark))
            .chain(match &mut self.loaded {
                Loading::Combo(m, _) => Some(&mut **m),
                _ => None,
            })
            .chain(self.held_rows.iter_mut().filter_map(|h| h.rename(steps)))
            .chain(self.read_face.iter_mut().filter_map(|r| r.rename(steps)));
        for m in marks {
            if let Ok(d) = m.renamed(steps) {
                *m = d;
            }
        }
    }

    /// 文書の版が、面の表の変更で from から to に進んだ
    pub fn row_step(&mut self, from: u64, to: u64) {
        if self.row_revs.1 == from {
            self.row_revs.1 = to;
        } else {
            self.row_revs = (from, to);
        }
    }
}
