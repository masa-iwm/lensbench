//! カタログで選んだ品を組合せに足す・組合せの要素と機構部品を差し替える（id・間隔・置き方などは残す）編集を
//! 返す。catalog.rs から分けた

use super::*;

impl Browser {
    /// 素子 `lens` に合わせて機構部品を足す（[`ComboDoc::add_mech_for`]）
    pub(crate) fn add_mech_for(&mut self, doc: &ComboDoc, mech: &LensRow, lens: &LensRow) {
        if mech.is_incomplete() {
            self.fill_req = Some(mech.clone());
            return;
        }
        self.edits.push(doc.add_mech_for(mech, lens, &self.lenses));
    }

    /// 組合せに足す。未完の品は置かず、補う窓を開く
    pub(crate) fn add_pick(&mut self, doc: &ComboDoc, r: &LensRow) {
        if r.is_incomplete() {
            self.fill_req = Some(r.clone());
            return;
        }
        // ステージは置かない（プロジェクトの範囲が品を引く）
        if r.kind == RowKind::Stage {
            return;
        }
        if r.is_device() {
            self.pending = Some(Action::UseDevice {
                vendor: r.vendor.clone(),
                part: r.part.clone(),
                camera: r.kind == RowKind::Camera,
            });
            return;
        }
        self.edits.push(doc.add_row(r, &self.lenses));
    }
}

/// 選んだ品 `r` で、組合せの図で選んでいる玉（`doc.insert_after`）か、選んでいる機構部品を差し替えるボタン
pub(super) fn replace_ui(
    ui: &mut Ui,
    doc: &ComboDoc,
    r: &LensRow,
    lenses: &[LensRow],
    edits: &mut Vec<crate::combo_doc::CatEdit>,
) -> Option<Action> {
    if r.error.is_some() || r.is_incomplete() {
        return None;
    }
    let res = match r.kind {
        RowKind::Lens => {
            let k = doc.insert_after?;
            let v = doc.view();
            let el = v.rows.get(k).filter(|_| v.lens_like(k))?;
            let name = if el.id.is_empty() {
                v.label(k)
            } else {
                el.id.clone()
            };
            let b = ui
                .button(trf("⇄ Replace {}", &[&name]))
                .on_hover_text(tr("Replaces the lens selected in the layout figure with this lens. Its id, the gaps before and after, its group and its place are kept (undo with Ctrl+Z)"));
            if !b.clicked() {
                return None;
            }
            doc.replace_row(k, r).map(|(t, e)| {
                edits.push(e);
                t
            })
        }
        RowKind::Mech => {
            let name = crate::combo::mech::selected(ui.ctx())
                .filter(|n| doc.truth_ref().mechanics.iter().any(|m| &m.name == n))?;
            let b = ui
                .button(trf("⇄ Replace {}", &[&name]))
                .on_hover_text(tr("Replaces the item of the mechanical part selected in the layout figure (or in the mechanical parts list) with this part. Placement, held elements, seat, connection and reversal are kept (undo with Ctrl+Z)"));
            if !b.clicked() {
                return None;
            }
            doc.replace_mech(&name, r).map(|(mut t, e)| {
                edits.push(e);
                // 保持する要素が新しい品の保持径に入らなければ一言（欄の「品を変える…」の ⚠ と同じ判定。保持する
                // 要素は差し替えで変わらないので、今の文書で見る）
                let p = doc.truth_ref();
                let d = p
                    .mechanics
                    .iter()
                    .position(|m| m.name == name)
                    .and_then(|k| {
                        mech_rows::held_diameters(p, lenses)
                            .get(k)
                            .copied()
                            .flatten()
                    });
                if d.is_some_and(|d| !lensbench_catalog::spec::fits_row(&r.raw, d)) {
                    t.push_str(" ⚠ ");
                    t.push_str(tr("The held element does not fit the holding diameter"));
                }
                t
            })
        }
        _ => return None,
    };
    Some(match res {
        Ok(t) => Action::Notice(t),
        Err(e) => Action::Fail(e),
    })
}
