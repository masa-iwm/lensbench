//! カタログで選んだ品を文書に足す・文書の要素と機構部品を差し替える操作（編集を作るのは
//! [`lensbench_gui_model::catalog::Target`]）

use super::*;

impl Browser {
    /// 素子 `lens` に合わせて機構部品を足す（[`Target::add_mech_for`]）
    pub(crate) fn add_mech_for(&mut self, doc: &ComboDoc, mech: &LensRow, lens: &LensRow) {
        if mech.is_incomplete() {
            self.fill_req = Some(mech.clone());
            return;
        }
        let e = doc.target().add_mech_for(mech, lens, &self.list.lenses);
        self.edits.push(e);
    }

    /// 文書に足す（パレットから）。カメラ・光源を系に入れる操作は返す
    pub(crate) fn add_part(&mut self, doc: &ComboDoc, r: &LensRow) -> Option<Action> {
        self.add_pick(doc, r);
        self.pending.take()
    }

    /// 文書に足す。未完の品は置かず、補う窓を開く
    pub(crate) fn add_pick(&mut self, doc: &ComboDoc, r: &LensRow) {
        match doc.target().add(r, &self.list.lenses) {
            AddAct::Edit(e) => self.edits.push(e),
            AddAct::Fill => self.fill_req = Some(r.clone()),
            AddAct::Device { camera } => {
                self.pending = Some(Action::UseDevice {
                    vendor: r.vendor.clone(),
                    part: r.part.clone(),
                    camera,
                });
            }
            AddAct::Nothing => {}
        }
    }
}

/// 選んだ品 `r` で、文書で選んでいる玉（`doc.picked`）か、選んでいる機構部品を差し替えるボタン
pub(super) fn replace_ui(
    ui: &mut Ui,
    doc: &ComboDoc,
    r: &LensRow,
    lenses: &[LensRow],
    edits: &mut Vec<CatEdit>,
) -> Option<Action> {
    let t = doc.target();
    let x = t.to_replace(r, crate::combo::mech::selected(ui.ctx()).as_deref())?;
    let b = ui
        .button(trf("⇄ Replace {}", &[&x.name]))
        .on_hover_text(x.hint());
    if !b.clicked() {
        return None;
    }
    Some(match t.replace(&x, r, lenses) {
        Ok((msg, e)) => {
            edits.push(e);
            Action::Notice(msg)
        }
        Err(e) => Action::Fail(e),
    })
}
