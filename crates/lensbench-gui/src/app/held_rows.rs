//! 面の表で打った値を、組み直しが終わるまで待たせる所。「自動で更新」を切っていて反映していない変更があると、表の行は
//! 古い文書のもので、行の番号から書くと違う面に当たることがある。断ると打った値が消えるので、行を要素と面の番号で覚え、
//! 組み直した系の同じ面に当てる

use super::*;
use lens_data::Act;
use std::collections::BTreeMap;

/// 待たせている値の変更
pub(in crate::app) struct Held {
    act: Act,
    /// 打ったときの表の、面の番号 → 面の名前（変更が触る面の分）
    faces: BTreeMap<usize, Face>,
    /// その表を組んだ文書（要素の中の面が並び替わっていないかを見る）
    from: Option<lensbench_docedit::doc::Doc>,
}

/// 組み直しても変わらない面の名前
#[derive(Clone, PartialEq)]
enum Face {
    Object,
    Image,
    Of(FaceOf),
}

/// 要素の面
#[derive(Clone, PartialEq)]
struct FaceOf {
    /// 要素のブロックの id
    id: String,
    /// 何回目に通る範囲か
    pass: usize,
    /// 範囲の何番目の面か
    face: usize,
    /// 範囲の面の数
    len: usize,
}

/// 右の設定の面の欄に読んだ面（組み直した後も同じ番号の同じ面かを見る）
pub(in crate::app) struct ReadFace {
    j: usize,
    face: Face,
    from: Option<lensbench_docedit::doc::Doc>,
}

impl ReadFace {
    /// 文書の名前を steps で付け替えた
    pub(in crate::app) fn rename(
        &mut self,
        steps: &[(String, String)],
    ) -> Option<&mut lensbench_docedit::doc::Doc> {
        self.face.rename(steps);
        self.from.as_mut()
    }
}

impl Face {
    fn rename(&mut self, steps: &[(String, String)]) {
        if let Face::Of(f) = self {
            lensbench_docedit::trail::follow(steps, &mut f.id);
        }
    }
}

impl Held {
    /// 文書の名前を steps で付け替えた。打ったときの文書も付け替えるよう返す
    pub(in crate::app) fn rename(
        &mut self,
        steps: &[(String, String)],
    ) -> Option<&mut lensbench_docedit::doc::Doc> {
        for f in self.faces.values_mut() {
            f.rename(steps);
        }
        self.from.as_mut()
    }
}

/// ブロック（か、取り込みの `set` で中のブロックを変える値）b の、面の並びを決める欄: 種類・向き・品。面を直接並べた玉は、
/// 値が変わっても同じ並びなので面の数だけ
fn order_of(b: &Map<String, Value>) -> Value {
    let mut out = Map::new();
    for k in ["type", "reversed", "source", "groups"] {
        let Some(v) = b.get(k) else { continue };
        let n = v.get("surfaces").and_then(Value::as_array).map(Vec::len);
        out.insert(k.into(), n.map_or_else(|| v.clone(), Value::from));
    }
    Value::Object(out)
}

/// 要素 id の中の面の並びを決める値（要素が文書に無ければ None）。取り込みの中の要素（道 `T/L2`）は、取り込みのブロックで見る
fn order_in(p: &lensbench_project::Project, id: &str) -> Option<Value> {
    use lensbench_project::doc_ops::find_block;
    let outer = id.split('/').next()?;
    let b = find_block(&p.blocks, id).or_else(|| find_block(&p.blocks, outer))?;
    let b = serde_json::to_value(b).ok()?;
    let b = b.as_object()?;
    // 中のブロックの値だけの変更（空の並び）は数えない
    let set: Map<String, Value> = (b
        .get("set")
        .and_then(Value::as_object)
        .into_iter()
        .flatten())
    .filter_map(|(k, v)| Some((k.clone(), order_of(v.as_object()?))))
    .filter(|(_, v)| *v != json!({}))
    .collect();
    Some(json!([order_of(b), set]))
}

/// 要素 id の中の面の並びが、同じ状態の文書 a と b で同じか（値だけの変更か）。品・向き・面の数・経路が変わると、同じ番号でも
/// 別の面になる。状態で変える品・向きもあるので、状態を当てた文書で比べる。分からなければ同じとしない
fn same_faces(a: &lensbench_docedit::doc::Doc, b: &lensbench_docedit::doc::Doc, id: &str) -> bool {
    let of = |d: &lensbench_docedit::doc::Doc| {
        let p = match d.view.shown() {
            Some(n) => std::borrow::Cow::Owned(d.project.with_state(n).ok()?),
            None => std::borrow::Cow::Borrowed(&*d.project),
        };
        Some((p.path.clone(), order_in(&p, id)?))
    };
    of(a).is_some_and(|x| of(b) == Some(x))
}

/// 面の値だけの変更なら、触る面の番号を集める（ほかの操作が混じれば None）
fn rows_of(a: &Act, out: &mut Vec<usize>) -> Option<()> {
    match a {
        Act::Edit { j, .. } | Act::Fields { j, .. } | Act::Data { j, .. } => out.push(*j),
        Act::Batch(v) => v.iter().try_for_each(|x| rows_of(x, out))?,
        _ => return None,
    }
    Some(())
}

/// 変更 a の面の番号を to で付け替える
fn renumber(a: &mut Act, to: &BTreeMap<usize, usize>) {
    match a {
        Act::Edit { j, .. } | Act::Fields { j, .. } | Act::Data { j, .. } => {
            *j = to.get(j).copied().unwrap_or(*j);
        }
        Act::Batch(v) => v.iter_mut().for_each(|x| renumber(x, to)),
        _ => {}
    }
}

impl Core {
    /// 面の表・状態の表の値の変更が、組み直しを待っているか
    pub(in crate::app) fn rows_waiting(&self) -> bool {
        !self.d.sys.held_rows.is_empty() || !self.d.p.states.pending.is_empty()
    }

    /// 面の表の行が、今の文書を組んだ系のものか
    pub(in crate::app) fn rows_at_doc(&self) -> bool {
        (self.d.sys.gaps.as_ref()).is_none_or(|g| self.d.doc.is_at(&g.mark))
    }

    /// [`Self::rows_at_doc`] で、当てるのを待っている値も無いか
    pub(in crate::app) fn rows_built_now(&mut self) -> bool {
        self.d.doc.sync();
        self.d.sys.held_rows.is_empty() && self.rows_at_doc()
    }

    /// 右の設定に面 j の値を読んだ
    pub(in crate::app) fn note_read_face(&mut self, j: usize) {
        let from = (self.d.sys.gaps.as_ref()).map(|g| g.mark.clone());
        let face = self.face_at(j);
        self.d.sys.read_face = face.map(|face| ReadFace { j, face, from });
    }

    /// 右の設定に読んだ面が、今の表でも同じ番号の同じ面か（状態を替えていれば、書く先が違うので同じとしない）
    pub(in crate::app) fn same_read_face(&self) -> bool {
        let shown = self.d.doc.gui_view().shown();
        self.d.sys.read_face.as_ref().is_some_and(|r| {
            r.from.as_ref().is_none_or(|d| d.view.shown() == shown)
                && self.row_of(&r.face, r.from.as_ref()) == Some(r.j)
        })
    }

    /// 今の表の面 j の名前（どの要素の面でもなければ None）
    fn face_at(&self, j: usize) -> Option<Face> {
        let sys = &self.d.sys;
        if j == 0 {
            return Some(Face::Object);
        }
        if j + 1 == sys.ld_rows.len() {
            return Some(Face::Image);
        }
        // 入れ子なら、いちばん内側
        let at = sys.elem_blocks.iter().flat_map(|(id, spans)| {
            let on = move |(n, s): (usize, &[usize; 2])| (id, n, *s);
            spans.iter().enumerate().map(on)
        });
        at.filter(|(_, _, s)| s[0] <= j && j <= s[1])
            .min_by_key(|(_, _, s)| s[1] - s[0])
            .map(|(id, pass, s)| {
                Face::Of(FaceOf {
                    id: id.clone(),
                    pass,
                    face: j - s[0],
                    len: s[1] - s[0],
                })
            })
    }

    /// 文書 from を組んだ表で名前 f だった面の、今の表の番号（無くなった・要素の面が並び替わったなら None）
    fn row_of(&self, f: &Face, from: Option<&lensbench_docedit::doc::Doc>) -> Option<usize> {
        let sys = &self.d.sys;
        if let (Face::Of(f), Some(from)) = (f, from) {
            if !same_faces(from, &self.d.doc.mark_ref(), &f.id) {
                return None;
            }
        }
        match f {
            Face::Object => Some(0),
            Face::Image => sys.ld_rows.len().checked_sub(1),
            Face::Of(f) => {
                let b = sys.elem_blocks.iter().find(|b| b.0 == f.id)?;
                let s = b.1.get(f.pass).filter(|s| s[1] - s[0] == f.len)?;
                Some(s[0] + f.face)
            }
        }
    }

    /// 組み直しを待つ間の値の変更 a を預かる。預かれない操作なら false
    pub(in crate::app) fn hold_rows(&mut self, a: &Act) -> bool {
        self.sync_names();
        let mut rows = Vec::new();
        if rows_of(a, &mut rows).is_none() {
            return false;
        }
        let named = |j: usize| Some((j, self.face_at(j)?));
        let Some(faces) = rows.into_iter().map(named).collect() else {
            return false;
        };
        let act = a.clone();
        let from = (self.d.sys.gaps.as_ref()).map(|g| g.mark.clone());
        // 引いている間に続けて来る値は、最後の物だけでよい（1 つ当てるたびに組み直すので、溜めると遅れる）
        let held = &mut self.d.sys.held_rows;
        if (held.last()).is_some_and(|h| h.act.replaced_by(&act) && h.faces == faces) {
            held.pop();
        }
        self.d.sys.held_rows.push(Held { act, faces, from });
        true
    }

    /// 組み直しが終わっていれば、待たせた変更を同じ面に当てる
    pub(in crate::app) fn held_rows_tick(&mut self) {
        if self.d.sys.held_rows.is_empty() {
            return;
        }
        self.sync_names();
        let waiting = self.busy_core() || self.busy_short() || self.d.load_stale;
        if waiting || self.d.sys.asked_back.is_some() || self.d.sys.paste.is_some() {
            return;
        }
        // 組めない系なら理由を出してやめる。まだ組んでいなければ rows_ready が組みに行く
        if let Err(why) = self.rows_ready() {
            if !self.rebuilding() {
                self.d.sys.held_rows.clear();
                self.drop_waiting();
                self.refuse_rows(why);
            }
            return;
        }
        let Held {
            mut act,
            faces,
            from,
        } = self.d.sys.held_rows.remove(0);
        // 書けなければ、待たせた保存・元に戻すもやめる（保存の知らせで、値が入らなかったことが隠れる）。
        // 状態を替えた後は、同じ面でも書く先が違う
        let shown = self.d.doc.gui_view().shown();
        if from.as_ref().is_some_and(|d| d.view.shown() != shown) {
            self.drop_waiting();
            let why = tr("The state was switched before the update, so the typed value was not entered. Type it again in the updated table");
            return self.refuse_rows(why.into());
        }
        let now = |(j, f): (&usize, &Face)| Some((*j, self.row_of(f, from.as_ref())?));
        let Some(to) = faces.iter().map(now).collect::<Option<BTreeMap<_, _>>>() else {
            let why =
                tr("The surface was removed or renumbered by the update, so the typed value was not entered. Type it again in the updated table");
            self.drop_waiting();
            return self.refuse_rows(why.into());
        };
        renumber(&mut act, &to);
        let fails = self.fails;
        self.write_rows(act);
        if self.fails != fails {
            self.drop_waiting();
        }
    }

    /// 組み直しを待つ間の操作を、行が古いので断る（理由 why は、組み直しの知らせで消えないように残す）
    pub(in crate::app) fn refuse_rows(&mut self, why: String) {
        self.fail(why.clone());
        self.keep_refusal(why);
    }
}
