//! Web 版: 解析以外のパネルも、別の窓が元のタブの写しを持って自分で描く。
//!
//! - 系の写しは解析の窓と同じ（[`super::calc_panel`]）。組合せを見るパネルには、組合せ（プロジェクトと `gui.view`）と、その後の
//!   組合せの書き換え（[`super::edit::Edit`]: 文書の操作と見え方）と見え方（選んだ要素・面の表の今のセル。[`ViewCopy`]）も送る
//!   （[`CopySync`]）。履歴のパネルには元に戻す段の一覧を送る（[`HistCopy`]）
//! - 別の窓でした操作は自分では当てず、[`Fwd`] にして元のタブへ送る。文書を変えるのは元のタブだけで、当てた結果
//!   （組合せの書き換え・系の読み込みと変更）がまた写しとして全部の別の窓に届く。元に戻す段・保存・ファイルの窓も
//!   元のタブ
//! - 別の窓の中で当てるのは、文書を変えない操作（解析の計算・表の候補の読み込み・選び方）だけ（[`local`]）

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use super::*;
use lensbench_docedit::selection::Pick;

/// 組合せの写しも要るパネルか（解析のパネルは系の写しだけで描ける）。どのパネルも別の窓は元のタブの写しを持って
/// 自分で描き、実行のパネルは設定と実行の履歴も写す（[`super::tool_copy`]）
pub(super) fn needs_combo(kind: &Kind) -> bool {
    !matches!(kind, Kind::Analysis(_))
}

/// 別の窓から元のタブへ送る操作（[`Msg`] のうち文書・元のタブの状態を変えるもの）
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub(super) enum Fwd {
    /// 組合せの欄の書き換え
    Edit {
        edit: super::edit::Edit,
    },
    /// 文書の操作（窓が写しに描いて差から作った操作）
    DocOps {
        ops: Vec<lensbench_project::doc_ops::DocOp>,
    },
    /// 面の表の操作
    LensData {
        act: lens_data::Act,
    },
    /// 元に戻す（back）・やり直す
    Undo {
        back: bool,
        steps: usize,
    },
    SetParam {
        param: String,
        value: f64,
    },
    AddParam {
        param: String,
    },
    RemoveParam {
        index: usize,
    },
    /// マルチコンフィグの次・前（back）の構成
    CycleConfig {
        back: bool,
    },
    New,
    Open,
    /// 最近のファイル（元のタブと同じ置き場のパス）
    OpenFile {
        path: PathBuf,
    },
    /// 保存（as_new は名前を付けて保存）
    Save {
        as_new: bool,
    },
    /// 今の組合せで系を作る
    Build,
    /// 像面を近軸の焦点へ
    FocusImage,
    /// 要素 index の面を面の表で見る（図の要素のダブルクリック）
    OpenElement {
        index: usize,
    },
    /// 要素 index（から始まる範囲）をユーザーカタログに保存する
    SaveToCatalog {
        index: usize,
    },
    /// その種類のパネルを表に出す
    FocusKind {
        kind: Kind,
    },
    /// ガラスのパネルを出し、その名前のガラスを見せる
    ShowGlass {
        name: String,
    },
    /// 右の設定のガラスの欄に名前を入れる
    UseGlass {
        to: Box<crate::glass_edit::Field>,
        name: String,
    },
    /// 選択を外して右の設定にシステムの設定を出す
    SystemSettings,
    /// 光束・光源を選んで右の設定に出す
    Pick {
        pick: Pick,
    },
    /// ガラス・レンズのフォルダの窓を開く
    Folders,
    /// 足した玉の系ができたら像面を近軸の焦点へ（カタログから足したときの印）
    Refocus,
    /// 見え方（選んだ要素・面の表の今のセル・自動で作り直すか）が変わった
    View {
        view: ViewCopy,
    },
    /// 実行の設定が変わった（[`super::tool_copy`]、4 つのパネルの serde の形）
    Tool {
        set: Value,
    },
    /// 実行の操作（始める・止める・反映する・戻す・履歴）
    Run {
        act: RunAct,
    },
}

/// 窓の間で写す見え方: 選んだ物（結果のカードと実行の選びは窓ごと。写すときは None）、面の表の今のセル、組合せを変えたら自動で系を作り直すか、
/// ガラスの一覧の「使う」の行き先の欄（右の設定を描く窓が決める）、レポートの並び
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct ViewCopy {
    pub pick: Pick,
    pub cur: Option<(usize, lens_data::Col)>,
    pub auto: bool,
    pub glass_to: Option<crate::glass_edit::Field>,
    /// レポートの並び（文書のもの）
    pub report: Option<lensbench_project::report_layout::ReportLayout>,
    /// レポートの並び（アプリの既定、設定の字のまま）
    pub report_order: String,
}

/// 窓の間で写す選びか
fn shared(p: &Pick) -> bool {
    !matches!(p, Pick::Card(_) | Pick::Run)
}

impl ViewCopy {
    pub(super) fn of(c: &Core) -> ViewCopy {
        ViewCopy {
            pick: Some(c.d.p.sel.pick())
                .filter(|p| shared(p))
                .cloned()
                .unwrap_or_default(),
            cur: c.d.p.ld.cur,
            auto: c.s.auto_build,
            glass_to: c.d.p.glass_to.clone(),
            report: c.d.p.report.clone(),
            report_order: c.s.report_order.clone(),
        }
    }

    /// 見え方を当てる（選択に。図と表へは描く前に写る）
    pub(super) fn apply(&self, c: &mut Core) {
        let view = c.d.doc.view();
        let ids = view.ids();
        let spans = lens_data::elem_spans(
            &view.span_ids(),
            &c.d.sys.elem_blocks,
            view.lead_stop,
            &c.d.sys.ld_rows,
        );
        // 選んだ物が無いという写しで、この窓だけの選び（カード・実行）は外さない
        if self.pick != Pick::None || shared(c.d.p.sel.pick()) {
            c.d.p.sel.set_pick(self.pick.clone());
        }
        c.d.p.sel.set_face_row(self.cur.map(|x| x.0), &ids, &spans);
        c.d.p.ld.cur = self.cur;
        c.s.auto_build = self.auto;
        c.d.p.glass_to.clone_from(&self.glass_to);
        c.d.p.report.clone_from(&self.report);
        c.s.report_order.clone_from(&self.report_order);
    }
}

impl Fwd {
    /// 元のタブへ送る操作なら、その形
    pub(super) fn from_msg(m: &Msg) -> Option<Fwd> {
        Some(match m {
            Msg::Edit(e) => Fwd::Edit { edit: e.clone() },
            Msg::DocOps(ops) => Fwd::DocOps { ops: ops.clone() },
            Msg::LensData(a) if !local(m) => Fwd::LensData { act: a.clone() },
            Msg::Undo(back, steps) => Fwd::Undo {
                back: *back,
                steps: *steps,
            },
            Msg::SetParam(p, x) => Fwd::SetParam {
                param: p.clone(),
                value: *x,
            },
            Msg::AddParam(p) => Fwd::AddParam { param: p.clone() },
            Msg::RemoveParam(i) => Fwd::RemoveParam { index: *i },
            Msg::CycleConfig(back) => Fwd::CycleConfig { back: *back },
            Msg::New => Fwd::New,
            Msg::Open => Fwd::Open,
            Msg::OpenFile(p) => Fwd::OpenFile { path: p.clone() },
            Msg::Save(as_new) => Fwd::Save { as_new: *as_new },
            Msg::Combo(combo::Act::Build) => Fwd::Build,
            Msg::Combo(combo::Act::Focus) | Msg::FocusImage => Fwd::FocusImage,
            Msg::Combo(combo::Act::Open(k)) => Fwd::OpenElement { index: *k },
            Msg::Combo(combo::Act::SaveToCatalog(k)) => Fwd::SaveToCatalog { index: *k },
            Msg::FocusKind(k) => Fwd::FocusKind { kind: k.clone() },
            Msg::ShowGlass(name) => Fwd::ShowGlass { name: name.clone() },
            Msg::UseGlass(to, name) => Fwd::UseGlass {
                to: to.clone(),
                name: name.clone(),
            },
            Msg::Folders | Msg::Catalog(catalog::Action::Settings) => Fwd::Folders,
            Msg::SystemSettings => Fwd::SystemSettings,
            Msg::Pick(p) => Fwd::Pick { pick: p.clone() },
            Msg::Run(a) if !local(m) => Fwd::Run { act: a.clone() },
            _ => return None,
        })
    }

    /// 元のタブで当てる操作（操作の列を通さずに当てるもの（[`Core::take_fwd`]）は None）
    pub(super) fn into_msg(self) -> Option<Msg> {
        Some(match self {
            Fwd::Edit { edit } => Msg::Edit(edit),
            Fwd::DocOps { ops } => Msg::DocOps(ops),
            Fwd::LensData { act } => Msg::LensData(act),
            Fwd::Undo { back, steps } => Msg::Undo(back, steps),
            Fwd::SetParam { param, value } => Msg::SetParam(param, value),
            Fwd::AddParam { param } => Msg::AddParam(param),
            Fwd::RemoveParam { index } => Msg::RemoveParam(index),
            Fwd::CycleConfig { back } => Msg::CycleConfig(back),
            Fwd::New => Msg::New,
            Fwd::Open => Msg::Open,
            Fwd::OpenFile { path } => Msg::OpenFile(path),
            Fwd::Save { as_new } => Msg::Save(as_new),
            Fwd::Build => Msg::Combo(combo::Act::Build),
            Fwd::FocusImage => Msg::FocusImage,
            Fwd::OpenElement { index } => Msg::Combo(combo::Act::Open(index)),
            Fwd::SaveToCatalog { index } => Msg::Combo(combo::Act::SaveToCatalog(index)),
            Fwd::FocusKind { kind } => Msg::FocusKind(kind),
            Fwd::ShowGlass { name } => Msg::ShowGlass(name),
            Fwd::UseGlass { to, name } => Msg::UseGlass(to, name),
            Fwd::SystemSettings => Msg::SystemSettings,
            Fwd::Pick { pick } => Msg::Pick(pick),
            Fwd::Folders => Msg::Folders,
            Fwd::Run { act } => Msg::Run(act),
            Fwd::Refocus | Fwd::View { .. } | Fwd::Tool { .. } => return None,
        })
    }
}

/// ガラスの欄と一覧の間の、1 回だけの頼み。その区画を描く別の窓へ元のタブが送る（[`Core::glass_for`]）
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum GlassAsk {
    /// 一覧でこの名前のガラスを見せる
    Show(String),
    /// 欄に名前を入れる
    Put(crate::glass_edit::Field, String),
}

impl Core {
    /// 元のタブ: 種類 kind の区画を描く別の窓へ渡すガラスの頼み。渡した頼みは元のタブには残さない（同じ名前を
    /// 2 つの窓で入れない）
    pub(super) fn glass_for(&mut self, kind: &Kind) -> Option<GlassAsk> {
        match kind {
            Kind::Glasses => self.browser.take_glass_want().map(GlassAsk::Show),
            Kind::Settings => (self.d.p.glass_put.take()).map(|(f, g)| GlassAsk::Put(f, g)),
            _ => None,
        }
    }

    /// 別の窓: 元のタブから届いたガラスの頼みを、次に区画を描くときに当てる
    pub(super) fn take_glass(&mut self, a: GlassAsk) {
        match a {
            GlassAsk::Show(name) => self.browser.pick_glass(&name),
            GlassAsk::Put(f, g) => self.d.p.glass_put = Some((f, g)),
        }
    }

    /// 元のタブ: 別の窓 id から届いた操作を当てる（操作の列に入れるか、見え方・印はここで当てる）
    pub(super) fn take_fwd(&mut self, id: u64, f: Fwd) {
        match f {
            Fwd::Refocus => self.d.doc.refocus = true,
            Fwd::View { view } => {
                view.apply(self);
                // 送ってきた窓には送り返さない（ほかの窓には送る）
                self.d.popup_doc.copies.sync.view.insert(id, view);
            }
            Fwd::Tool { set } => {
                self.d.p.set_tool_sets(&set);
                // 送ってきた窓には送り返さない
                self.d.popup_doc.copies.sync.tool.got(id, set);
            }
            f => {
                if let Some(m) = f.into_msg() {
                    self.msgs.push(m);
                }
            }
        }
    }
}

/// 別の窓の中で当てる操作か（文書を変えない: 解析の計算、カタログの一覧の読み直し、表の選び方・候補と面のデータの
/// 読み込み・断る理由、実行の設定のファイルの読み書きと結果の保存）
pub(super) fn local(m: &Msg) -> bool {
    use lens_data::Act as L;
    match m {
        Msg::Run(a) => a.local(),
        Msg::Analyze(_) | Msg::Catalog(catalog::Action::Refresh) => true,
        Msg::LensData(a) => matches!(
            a,
            L::Select(_) | L::NeedData(_) | L::NeedGlasses | L::NeedCoatings | L::Refused(_)
        ),
        _ => false,
    }
}

/// 履歴の 1 段の写し
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct StepCopy {
    pub title: String,
    pub details: Vec<String>,
    /// 送ったときに何秒前の段か
    pub ago: f64,
    pub doc: bool,
}

/// 元に戻す・やり直す段の一覧の写し（履歴のパネル）
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct HistCopy {
    pub undo: Vec<StepCopy>,
    pub redo: Vec<StepCopy>,
    /// 元に戻せるか・やり直せるか
    pub can: [bool; 2],
}

impl HistCopy {
    pub(super) fn of(c: &Core) -> HistCopy {
        let now = web_time::Instant::now();
        let steps = |back: bool| -> Vec<StepCopy> {
            c.undo_list(back)
                .into_iter()
                .map(|s| StepCopy {
                    ago: now.saturating_duration_since(s.at).as_secs_f64(),
                    title: s.title,
                    details: s.details,
                    doc: s.doc,
                })
                .collect()
        };
        HistCopy {
            undo: steps(true),
            redo: steps(false),
            can: [c.can_undo(true), c.can_undo(false)],
        }
    }

    /// 前に送ったものと同じか（何秒前かは比べない）
    fn same(&self, o: &HistCopy) -> bool {
        let key = |v: &[StepCopy]| -> Vec<(String, Vec<String>, bool)> {
            v.iter()
                .map(|s| (s.title.clone(), s.details.clone(), s.doc))
                .collect()
        };
        self.can == o.can && key(&self.undo) == key(&o.undo) && key(&self.redo) == key(&o.redo)
    }

    /// 写しの段（受けた時刻から何秒前かを戻す）
    pub(super) fn steps(&self, back: bool, got: web_time::Instant) -> Vec<super::history::Step> {
        let v = if back { &self.undo } else { &self.redo };
        v.iter()
            .map(|s| super::history::Step {
                title: s.title.clone(),
                details: s.details.clone(),
                at: got
                    .checked_sub(std::time::Duration::from_secs_f64(s.ago.max(0.0)))
                    .unwrap_or(got),
                doc: s.doc,
            })
            .collect()
    }
}

/// 写しを持つ別の窓の受け渡しの状態（[`super::calc_panel::PopupDoc`] が持つ）
#[derive(Default)]
pub(super) struct Copies {
    /// 元のタブ: 窓ごとに送った組合せ・履歴
    pub sync: CopySync,
    /// 別の窓: 受けた組合せ・履歴の写し
    pub recv: CopyRecv,
    /// 元のタブ: 窓ごとの、ポインタを押しているか欄が入力を受けているか・その欄
    pub busy: HashMap<u64, (bool, Option<u64>)>,
    /// 別の窓（元のタブの写しを持つ）: 文書を自分では変えない（組合せの手直し・作り直しをしない）
    pub follower: bool,
}

/// 元のタブ: 別の窓ごとに送った組合せと履歴
#[derive(Default)]
pub(super) struct CopySync {
    /// 窓 id → 送った文書の版（[`crate::combo_doc::ComboDoc::rev`]）と中身
    combo: HashMap<u64, (u64, crate::combo_doc::DocMark)>,
    /// 窓 id → 送った履歴
    hist: HashMap<u64, HistCopy>,
    /// 窓 id → 送った（窓から受けた）見え方
    view: HashMap<u64, ViewCopy>,
    /// 実行の設定と履歴
    pub tool: super::tool_copy::ToolSync,
}

impl CopySync {
    /// keep に無い窓の覚えを捨てる
    pub(super) fn retain(&mut self, keep: &[u64]) {
        self.combo.retain(|id, _| keep.contains(id));
        self.hist.retain(|id, _| keep.contains(id));
        self.view.retain(|id, _| keep.contains(id));
        self.tool.retain(keep);
    }

    /// 窓 id が始まり直した・写しが続かなかった: 次は全部を送る
    pub(super) fn restart(&mut self, id: u64) {
        self.combo.remove(&id);
        self.hist.remove(&id);
        self.view.remove(&id);
        self.tool.restart(id);
    }

    /// 窓 id に送る文書（版 rev の doc）。前に送った版と同じなら None。前に送っていれば変わった所だけ
    /// （`from` は前に送った版）、でなければ全部
    pub(super) fn combo_for(
        &mut self,
        id: u64,
        rev: u64,
        doc: &crate::combo_doc::ComboDoc,
    ) -> Option<Value> {
        let now = match self.combo.get(&id) {
            Some((r, _)) if *r == rev => return None,
            _ => doc.mark_ref(),
        };
        let v = match self.combo.get(&id) {
            Some((r, m)) => match super::edit::Edit::of_marks(m, &now) {
                Some(e) => json!({ "seq": rev, "from": r, "edit": e }),
                // 版だけ進んで中身は同じ: 窓の版を進める（空の書き換え）
                None if doc.is_at(m) => json!({ "seq": rev, "from": r, "edit": {} }),
                // 違うのに書き換えにできない（差が操作にならない）: 全部を送り直す
                None => full(rev, &now),
            },
            None => full(rev, &now),
        };
        self.combo.insert(id, (rev, now));
        Some(v)
    }

    /// 窓 id に送る見え方（前に送った・窓から受けたものと同じなら None）
    pub(super) fn view_for(&mut self, id: u64, v: ViewCopy) -> Option<Value> {
        if self.view.get(&id) == Some(&v) {
            return None;
        }
        let j = serde_json::to_value(&v).ok();
        self.view.insert(id, v);
        j
    }

    /// 窓 id に送る履歴（前に送ったものと同じなら None）
    pub(super) fn hist_for(&mut self, id: u64, h: HistCopy) -> Option<Value> {
        if self.hist.get(&id).is_some_and(|o| o.same(&h)) {
            return None;
        }
        let v = serde_json::to_value(&h).ok();
        self.hist.insert(id, h);
        v
    }
}

/// 文書の全部の写し（プロジェクトと `gui.view`）
fn full(rev: u64, m: &crate::combo_doc::DocMark) -> Value {
    json!({ "seq": rev, "full": m.file() })
}

/// 別の窓: 受けた組合せの写し
#[derive(Default)]
pub(super) struct CopyRecv {
    /// 当てた組合せの版（元のタブの版）
    rev: Option<u64>,
    /// 受けた履歴と受けた時刻
    pub hist: Option<(HistCopy, web_time::Instant)>,
    /// 元のタブと揃っている見え方（受けたか、送ったもの）
    pub view: Option<ViewCopy>,
    /// 実行の設定と進み具合
    pub tool: super::tool_copy::ToolRecv,
}

impl CopyRecv {
    /// 組合せの写しを受けたか
    pub(super) fn ready(&self) -> bool {
        self.rev.is_some()
    }

    /// 文書の写し v を doc に当てる。前の写しと続かない・当てられないなら false（全部を送り直してもらう）
    pub(super) fn combo(&mut self, doc: &mut crate::combo_doc::ComboDoc, v: &Value) -> bool {
        let seq = v["seq"].as_u64();
        if !v["full"].is_null() {
            let full = crate::combo_doc::DocMark::of_file(&v["full"]);
            return match full.and_then(|m| doc.put_mark(m)) {
                Ok(()) => {
                    self.rev = seq;
                    true
                }
                Err(_) => {
                    self.rev = None;
                    false
                }
            };
        }
        let e = serde_json::from_value::<super::edit::Edit>(v["edit"].clone());
        match (self.rev, v["from"].as_u64(), e) {
            (Some(r), Some(from), Ok(e))
                if r == from
                    && (e.ops.is_empty() && e.view.is_none()
                        || doc.apply_ops(&e.ops, e.view.as_ref()).is_ok()) =>
            {
                self.rev = seq;
                true
            }
            _ => {
                self.rev = None;
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::combo_doc::ComboDoc;

    /// 前の絞りと玉 2 枚の文書
    fn sample() -> ComboDoc {
        let mut d = ComboDoc::default();
        d.put_doc(
            crate::combo::lens_doc(2.5, 2.0, &[5.0, 5.0]),
            &Default::default(),
        )
        .unwrap();
        d
    }

    /// 前の絞りの後の間隔を t に（文書の操作で）
    fn gap(d: &mut ComboDoc, t: f64) {
        d.edit_truth(|p| {
            let mut b = serde_json::to_value(&p.blocks).unwrap();
            b[1]["t"] = json!(t);
            p.blocks = serde_json::from_value(b).unwrap();
        });
    }

    /// 送る操作は JSON を通しても同じ操作に戻る。文書を変えない操作は送らない
    #[test]
    fn fwd_round_trips_and_keeps_local_ops() {
        let a = sample();
        let mut b = ComboDoc::of_mark(a.mark_ref());
        gap(&mut b, 3.5);
        let e = super::super::edit::Edit::between(&a, &b).unwrap();
        let msgs = [
            Msg::Edit(e),
            Msg::Undo(true, 2),
            Msg::SetParam("3.t".into(), 1.5),
            Msg::AddParam("2.r".into()),
            Msg::RemoveParam(1),
            Msg::CycleConfig(true),
            Msg::Save(true),
            Msg::OpenFile("/uploads/a.zmx".into()),
            Msg::LensData(lens_data::Act::Lock("L1".into(), true)),
            Msg::Combo(combo::Act::Build),
            Msg::FocusImage,
            Msg::Combo(combo::Act::Open(2)),
            Msg::Combo(combo::Act::SaveToCatalog(1)),
            Msg::SystemSettings,
            Msg::ShowGlass("N-BK7".into()),
            Msg::Folders,
            Msg::Run(RunAct::Start(RunKind::Zoom)),
            Msg::Run(RunAct::Evaluate),
            Msg::Run(RunAct::Stop(RunKind::Tolerance)),
            Msg::Run(RunAct::Apply(3, Some(2))),
            Msg::Run(RunAct::Revert(3)),
            Msg::Run(RunAct::Compare(None)),
        ];
        for m in msgs {
            let f = Fwd::from_msg(&m).unwrap_or_else(|| panic!("{m:?}"));
            let j = serde_json::to_value(&f).unwrap();
            let back: Fwd = serde_json::from_value(j).unwrap();
            assert_eq!(back, f);
            assert_eq!(Fwd::from_msg(&back.into_msg().unwrap()), Some(f));
        }
        for m in [
            Msg::Analyze(3),
            Msg::LensData(lens_data::Act::NeedData(2)),
            Msg::LensData(lens_data::Act::Select(None)),
            Msg::TogglePalette,
            Msg::Run(RunAct::Load(RunKind::Optimize)),
            Msg::Run(RunAct::SaveCsv(1)),
            Msg::Run(RunAct::Save(RunKind::Swap)),
        ] {
            assert_eq!(Fwd::from_msg(&m), None, "{m:?}");
        }
        // 見え方と印は操作の列を通さない
        let v = Fwd::View {
            view: ViewCopy {
                pick: Pick::Element("L1".into()),
                cur: Some((3, lens_data::Col::R)),
                auto: false,
                glass_to: None,
                report: None,
                report_order: String::new(),
            },
        };
        let j = serde_json::to_value(&v).unwrap();
        assert_eq!(serde_json::from_value::<Fwd>(j).unwrap(), v);
        assert!(v.into_msg().is_none());
        assert!(Fwd::Refocus.into_msg().is_none());
        assert!(local(&Msg::Analyze(1)));
        // カタログの一覧の読み直しは窓が自分でする（送らずに捨てない）
        let refresh = Msg::Catalog(catalog::Action::Refresh);
        assert!(local(&refresh) && Fwd::from_msg(&refresh).is_none());
        assert!(!local(&Msg::Undo(true, 1)));
    }

    /// 組合せの写し: 初めは全部、後は変わった所だけ。窓は続かない写しを断る
    #[test]
    fn combo_copy_sends_edits_after_the_first() {
        let mut sync = CopySync::default();
        let mut recv = CopyRecv::default();
        let mut d = sample();
        let add = [lensbench_project::doc_ops::DocOp::AddState {
            state: "S".into(),
            from: None,
            after: None,
        }];
        d.apply_ops(&add, None).unwrap();
        let mut v = d.gui_view().clone();
        v.state = None;
        v.sys_own.insert("S".into());
        d.apply_ops(&[], Some(&v)).unwrap();
        let mut win = ComboDoc::default();
        let same = |w: &ComboDoc, d: &ComboDoc| w.is_at(&d.mark_ref());
        let v = sync.combo_for(7, 1, &d).unwrap();
        assert!(v["full"].is_object());
        assert!(recv.combo(&mut win, &v));
        assert!(same(&win, &d));
        assert!(win.gui_view().sys_own.contains("S"));
        assert_eq!(sync.combo_for(7, 1, &d), None);
        gap(&mut d, 2.0);
        let v = sync.combo_for(7, 2, &d).unwrap();
        assert!(v["full"].is_null() && v["edit"].is_object());
        assert!(recv.combo(&mut win, &v));
        assert!(same(&win, &d));
        // 版だけ進んだ: 空の書き換えで窓の版を合わせる
        let v = sync.combo_for(7, 3, &d).unwrap();
        assert!(recv.combo(&mut win, &v));
        // 間の写しが抜けた: 断る（全部を送り直してもらう）
        gap(&mut d, 4.0);
        let _lost = sync.combo_for(7, 4, &d).unwrap();
        gap(&mut d, 5.0);
        let v = sync.combo_for(7, 5, &d).unwrap();
        assert!(!recv.combo(&mut win, &v));
        sync.restart(7);
        let v = sync.combo_for(7, 5, &d).unwrap();
        assert!(recv.combo(&mut win, &v));
        assert!(same(&win, &d));
    }

    /// 見え方は変わったときだけ、窓から受けたものは送り返さない
    #[test]
    fn view_copy_is_sent_on_change() {
        let mut sync = CopySync::default();
        let v = ViewCopy {
            pick: Pick::Element("L1".into()),
            cur: None,
            auto: true,
            glass_to: None,
            report: None,
            report_order: String::new(),
        };
        assert!(sync.view_for(4, v.clone()).is_some());
        assert!(sync.view_for(4, v.clone()).is_none());
        let w = ViewCopy {
            pick: Pick::Beam("b".into()),
            ..v
        };
        sync.view.insert(4, w.clone());
        assert!(sync.view_for(4, w).is_none());
    }

    /// 履歴の写しは中身が変わったときだけ送る（何秒前かは比べない）
    #[test]
    fn hist_copy_is_sent_on_change() {
        let mut sync = CopySync::default();
        let step = |t: &str, ago: f64| StepCopy {
            title: t.into(),
            details: vec![],
            ago,
            doc: false,
        };
        let h = HistCopy {
            undo: vec![step("a", 1.0)],
            redo: vec![],
            can: [true, false],
        };
        assert!(sync.hist_for(1, h.clone()).is_some());
        let mut later = h.clone();
        later.undo[0].ago = 9.0;
        assert!(sync.hist_for(1, later).is_none());
        let mut more = h.clone();
        more.undo.insert(0, step("b", 0.0));
        assert!(sync.hist_for(1, more.clone()).is_some());
        let got = web_time::Instant::now();
        let s = more.steps(true, got);
        assert_eq!(s.len(), 2);
        assert_eq!(s[1].title, "a");
        assert!(s[1].at <= got);
    }
}
