//! 選んだ品を文書に足す・文書の要素と機構部品を差し替える（id・間隔・置き方などは残す）編集

use std::rc::Rc;

use lensbench_docedit::doc::Doc;
use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::elem::mech::MechExt;
use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::elem::Block;
use lensbench_docedit::fig_edit::FigEdit;
use lensbench_docedit::selection::Place;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::MechPlacement;

use super::held::held_diameter;
use super::pick::pick_from;
use super::rows::{LensRow, RowKind};

/// カタログの編集の文書の操作、足した要素の id（選ぶ）、中身をロックする要素の id（[`Target::ops`]）
pub type CatOps = (
    Vec<lensbench_project::doc_ops::DocOp>,
    Option<String>,
    Vec<String>,
);

/// カタログのパネルから組合せへの編集（文書の操作は [`Target::ops`]）
#[derive(Clone, Debug)]
pub enum CatEdit {
    /// 図の編集（玉を足す）。refocus なら系ができたら像面を近軸の焦点へ動かす
    Fig { edits: Vec<FigEdit>, refocus: bool },
    /// 機構部品の並び（足した・差し替えた後）
    Mechanics(Vec<MechPlacement>),
    /// 経路の k 番目の要素を pick に差し替える（id が空なら品の型番から付け直す）
    Replace(usize, Box<Block>),
}

/// 品を足す・差し替える相手: 文書と行、足す所、選んでいる要素
pub struct Target<'a> {
    pub doc: &'a Doc,
    /// doc の行
    pub rows: Rc<DocView>,
    /// 足す所（文書の選択から、[`lensbench_docedit::selection::Selection::place`]）
    pub place: Place,
    /// 選んでいる要素（経路の上の番号。カタログの玉に差し替える相手）
    pub picked: Option<usize>,
}

/// 品を「足す」とすること
#[derive(Clone, Debug)]
pub enum AddAct {
    /// 文書の編集
    Edit(CatEdit),
    /// 未完の品なので、足りない値を補う
    Fill,
    /// カメラ（camera）は検出器のセンサ、光源はプロジェクトの光源に入れる
    Device { camera: bool },
    /// 置かない（ステージ。プロジェクトの範囲が品を引く）
    Nothing,
}

/// 差し替える相手（[`Target::to_replace`]）
#[derive(Clone, Debug, PartialEq)]
pub struct Replaced {
    /// 画面に出す名前
    pub name: String,
    /// 玉の番号。None は機構部品（name の部品）
    lens: Option<usize>,
}

impl Replaced {
    /// 差し替えのボタンの説明
    pub fn hint(&self) -> &'static str {
        if self.lens.is_some() {
            tr("Replaces the selected lens with this lens. Its id, the gaps before and after, its group and its place are kept (undo with Ctrl+Z)")
        } else {
            tr("Replaces the item of the selected mechanical part with this part. Placement, held elements, seat, connection and reversal are kept (undo with Ctrl+Z)")
        }
    }
}

/// 「足す」のボタン（字と説明）。置かない品は None
pub fn add_button(t: &Target, r: &LensRow) -> Option<(&'static str, String)> {
    if r.is_incomplete() {
        return Some((
            tr("🌐 Complete from product page…"),
            tr("Opens the product page and fills the missing values from the spec table or STEP (also by double-click)").into(),
        ));
    }
    match r.kind {
        RowKind::Camera => Some((tr("📷 Use as the detector's sensor"), tr("Puts a camera detector at the image surface whose sensor refers to this catalog camera (also by double-click). The mode is chosen in the system properties").into())),
        RowKind::Source => Some((tr("💡 Add as a light source"), tr("Adds a light source of the project that refers to this catalog item (also by double-click). The power is set in the power budget panel").into())),
        RowKind::Stage => None,
        _ => Some((tr("➕ Add"), t.place_hint(r))),
    }
}

/// [`add_button`] の無い品に代わりに出す文
pub fn not_placed_text() -> &'static str {
    tr("Stage: not placed. Give it as the stage of a range (ranges) in the project file")
}

impl Target<'_> {
    /// 品 r を足すとすること。`lenses` は機構部品が保持する玉を探す一覧
    pub fn add(&self, r: &LensRow, lenses: &[LensRow]) -> AddAct {
        if r.is_incomplete() {
            return AddAct::Fill;
        }
        match r.kind {
            RowKind::Stage => AddAct::Nothing,
            RowKind::Camera | RowKind::Source => AddAct::Device {
                camera: r.kind == RowKind::Camera,
            },
            _ => AddAct::Edit(self.add_row(r, lenses)),
        }
    }

    /// 品 r を足すとどこに入るか（「足す」のホバー）
    fn place_hint(&self, r: &LensRow) -> String {
        let v = &self.rows;
        match self.place {
            Place::After(k) if r.kind == RowKind::Mech => trf("Places it at {}", &[&v.label(k)]),
            Place::After(k) => trf("Adds it after {}", &[&v.label(k)]),
            Place::Front if r.kind != RowKind::Mech => {
                tr("Adds it before the first element").into()
            }
            _ if r.kind == RowKind::Mech => tr("Places it at the first element").into(),
            _ => tr("Adds it at the end").into(),
        }
    }

    /// 品 r で差し替えられる相手: 選んでいる玉か、選んでいる機構部品 mech。無ければ None
    pub fn to_replace(&self, r: &LensRow, mech: Option<&str>) -> Option<Replaced> {
        if r.error.is_some() || r.is_incomplete() {
            return None;
        }
        match r.kind {
            RowKind::Lens => {
                let k = self.picked?;
                let v = &self.rows;
                let el = v.rows.get(k).filter(|_| v.lens_like(k))?;
                let name = if el.id.is_empty() {
                    v.label(k)
                } else {
                    el.id.clone()
                };
                Some(Replaced {
                    name,
                    lens: Some(k),
                })
            }
            RowKind::Mech => {
                let name = mech
                    .filter(|n| (self.doc.project.mechanics.iter()).any(|m| m.name == *n))?
                    .to_string();
                Some(Replaced { name, lens: None })
            }
            _ => None,
        }
    }

    /// 相手 x を品 r に差し替える編集と、状態の行に出す文（保持する要素が新しい品の保持径に入らなければ注意を付ける）
    pub fn replace(
        &self,
        x: &Replaced,
        r: &LensRow,
        lenses: &[LensRow],
    ) -> Result<(String, CatEdit), String> {
        if let Some(k) = x.lens {
            return self.replace_row(k, r);
        }
        let (mut t, e) = self.replace_mech(&x.name, r)?;
        // 機構部品の欄の「品を変える…」の ⚠ と同じ判定。保持する要素は差し替えで変わらないので、今の文書で見る
        let p = &self.doc.project;
        let d = (p.mechanics.iter())
            .find(|m| m.name == x.name)
            .and_then(|m| held_diameter(p, m, lenses));
        if d.is_some_and(|d| !lensbench_catalog::spec::fits_row(&r.raw, d)) {
            t.push_str(" ⚠ ");
            t.push_str(tr("The held element does not fit the holding diameter"));
        }
        Ok((t, e))
    }

    /// 素子 `lens` に合わせて機構部品を足す編集: 組合せにその素子があれば、そこに置いて保持する
    pub fn add_mech_for(&self, mech: &LensRow, lens: &LensRow, lenses: &[LensRow]) -> CatEdit {
        let view = &self.rows;
        let same = |k: usize| view.catalog_part(k) == Some((&lens.vendor, &lens.part));
        // 同じ玉が 2 つ以上あれば、選んでいる方を優先
        let k = self
            .picked
            .filter(|&k| same(k))
            .or_else(|| (0..view.len()).find(|&k| same(k)));
        self.add_row_at(k.map_or(self.place, Place::After), mech, lenses)
    }

    /// カタログの行を足す編集（未完の品は呼び手が除く）。`lenses` は機構部品が保持する玉を探す一覧
    pub fn add_row(&self, r: &LensRow, lenses: &[LensRow]) -> CatEdit {
        self.add_row_at(self.place, r, lenses)
    }

    /// [`Target::add_row`] の、足す所を place とした形
    pub fn add_row_at(&self, place: Place, r: &LensRow, lenses: &[LensRow]) -> CatEdit {
        // 機構部品は要素の並びでなく「機構部品」へ（選んでいる要素に置く。無ければ最初の要素）
        if r.kind == RowKind::Mech {
            let ids = self.rows.ids();
            let at = match place {
                Place::After(k) => ids.get(k).cloned(),
                _ => None,
            }
            .or_else(|| ids.iter().find(|x| !x.is_empty()).cloned())
            .unwrap_or_default();
            // 名前は文書の中で別々に（つなぐ相手を名前で選ぶので）
            let mut ms = self.mechanics();
            let mut name = r.part.clone();
            let mut n = 2;
            while ms.iter().any(|m| m.name == name) {
                name = format!("{} {n}", r.part);
                n += 1;
            }
            // 置く要素がカタログの玉で、その径が部品の保持径に入るなら、その玉を保持して座に合わせる
            let view = &self.rows;
            let held = ids
                .iter()
                .position(|x| !at.is_empty() && *x == at)
                .and_then(|k| view.catalog_part(k))
                .and_then(|(vendor, part)| {
                    lenses
                        .iter()
                        .find(|l| l.vendor == vendor && l.part == part && l.kind != RowKind::Mech)
                })
                .is_some_and(|l| lensbench_catalog::spec::fits_row(&r.raw, l.diameter));
            // 登録されたカタログの品をメーカーと型番で（パスを書かない）
            let mut m = lensbench_docedit::elem::mech::new_mech(&name, &r.vendor, "", &r.part);
            m.holds = if held { vec![at.clone()] } else { Vec::new() };
            m.seat = held;
            m.set_on(&at, 0);
            ms.push(m);
            return CatEdit::Mechanics(ms);
        }
        let (pick, air, lock) = pick_from(r);
        let (edits, refocus) =
            lensbench_docedit::fig_edit::add_edits(&self.rows, place, pick, air, lock);
        CatEdit::Fig { edits, refocus }
    }

    /// 経路の k 番目の玉をカタログの玉の行 `r` に差し替える編集（id・前後の間隔・反転・群は残す）と、状態の行に
    /// 出す文
    pub fn replace_row(&self, k: usize, r: &LensRow) -> Result<(String, CatEdit), String> {
        let old = self
            .pick_at(k)
            .filter(|p| p.is_lens_like())
            .ok_or_else(|| tr("Only a lens can be replaced with a catalog lens").to_string())?;
        let (new, ..) = pick_from(r);
        if !new.is_lens_like() || r.kind != RowKind::Lens {
            return Err(tr("Only a catalog lens can replace a lens").into());
        }
        let label = old.label();
        let p = old.replaced_by(new);
        let msg = trf("Replaced {} with {}", &[&label, &p.label()]);
        Ok((msg, CatEdit::Replace(k, Box::new(p))))
    }

    /// 機構部品 `name` の品をカタログの行 `r`（機構部品）に差し替える編集（置く所・保持・座・つなぎ・反転は残す）
    pub fn replace_mech(&self, name: &str, r: &LensRow) -> Result<(String, CatEdit), String> {
        if r.kind != RowKind::Mech {
            return Err(tr("Only a mechanical part can replace a mechanical part").into());
        }
        let Some(cat) = r.source.clone() else {
            return Err(trf("{} has no catalog file", &[&r.part]));
        };
        let mut ms = self.mechanics();
        let m = ms
            .iter_mut()
            .find(|m| m.name == name)
            .ok_or_else(|| trf("No mechanical part {}", &[&name]))?;
        let msg = trf(
            "Replaced {} with {}",
            &[&format!("{name} ({})", m.item()), &r.part],
        );
        let vendor = m.vendor().to_string();
        m.set_part(&vendor, &cat, &r.part);
        Ok((msg, CatEdit::Mechanics(ms)))
    }

    /// 文書の機構部品の並び
    fn mechanics(&self) -> Vec<MechPlacement> {
        self.doc.project.mechanics.clone()
    }

    /// 経路の k 番目の要素（文書の基本のブロックと後の空気から。状態は当てない）
    fn pick_at(&self, k: usize) -> Option<Block> {
        let id = self.rows.span_ids().get(k).cloned()?;
        lensbench_docedit::doc_edit::pick_in(&self.doc.project, &id)
    }

    /// カタログの編集 e の文書の操作（今の正に当てる形）、足した要素の id（当てた後に選ぶ）と、当てた後に中身を
    /// ロックする要素の id（カタログの玉、見え方）。玉を足すのは図の編集（[`lensbench_docedit::fig_edit::fig_ops`] を
    /// 当てた文書に順に積む）、機構部品は並びの差、差し替えは要素のブロックの置き換え（`replace_block`、id を型番から
    /// 付け直すなら `rename_block`）。操作にできない形は断る
    pub fn ops(&self, e: &CatEdit) -> Result<CatOps, String> {
        use lensbench_docedit::fig_edit::new_id;
        use lensbench_project::doc_ops::{apply, diff, DocOp};
        let cant = || tr("This value cannot be changed here").to_string();
        let t = &self.doc.project;
        match e {
            CatEdit::Fig { edits, .. } => {
                let p = self.doc.place(edits)?;
                Ok((p.ops, p.added, p.locks))
            }
            CatEdit::Mechanics(ms) => {
                let mut d = (**t).clone();
                d.mechanics.clone_from(ms);
                Ok((diff(t, &d)?, None, Vec::new()))
            }
            CatEdit::Replace(k, p) => {
                // id の無い要素（開いた文書の要素はいつも id を持つ）は断る
                let id = self.rows.span_ids().get(*k).cloned().unwrap_or_default();
                if id.is_empty() {
                    return Err(cant());
                }
                let mut ops = vec![DocOp::ReplaceBlock {
                    block: id.clone(),
                    with: Box::new(p.out_block(&id)),
                }];
                // 型番を id にしていた玉は、新しい品の型番（使われていれば `型番#2`…）に付け直す
                if p.id().is_empty() && lensbench_docedit::fig_edit::part_id(&p.part_no()) != id {
                    let d = apply(t, &ops)?;
                    let to = new_id(&d, p);
                    if to != id {
                        ops.push(DocOp::RenameBlock {
                            block: id.clone(),
                            to,
                        });
                    }
                }
                // 差し替えた先はカタログの玉なので中身をロックする（位置のロックは元のまま。見え方は操作の前に当てる
                // ので前の id で、付け直した id に付いていく）
                Ok((ops, None, vec![id]))
            }
        }
    }
}
