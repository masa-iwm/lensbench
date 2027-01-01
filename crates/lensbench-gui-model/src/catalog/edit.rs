//! 選んだ品を文書に足す・文書の要素と機構部品を差し替える（id・間隔・置き方などは残す）編集

use std::rc::Rc;

use lensbench_docedit::doc::Doc;
use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::elem::mech::{self, MechExt};
use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::elem::Block;
use lensbench_docedit::fig_edit::FigEdit;
use lensbench_docedit::selection::Place;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::{MechPlacement, Project};
use serde_json::Value;

use super::held::held_diameter;
use super::pick::pick_from;
use super::rows::{LensRow, RowKind};
use crate::refocus::Refocus;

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
    /// 機構部品を足した・差し替えた後の文書と、その部品の名前（当てた後に選ぶ）
    Mech(Box<Project>, String),
    /// 経路の k 番目の要素を pick に差し替える（id が空なら品の型番から付け直す）
    Replace(usize, Box<Block>),
}

/// 文書 p の要素 at がカタログの玉で、機構部品の品 raw の保持径に入るか（入れば保持して座に合わせる）
fn seats_on(p: &Project, at: &str, raw: &Value, lenses: &[LensRow]) -> bool {
    (lensbench_docedit::doc_edit::find_block(&p.blocks, at))
        .and_then(lensbench_docedit::row_view::part)
        .and_then(|(vendor, part)| {
            lenses
                .iter()
                .find(|l| l.vendor == vendor && l.part == part && l.kind != RowKind::Mech)
        })
        .is_some_and(|l| lensbench_catalog::spec::fits_row(raw, l.diameter))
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
        self.replace_mech(&x.name, r, lenses)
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
            let mut d = (*self.doc.project).clone();
            let name = mech::free_name(&d.mechanics, &r.part);
            // 登録されたカタログの品をメーカーと型番で（パスを書かない）
            let mut m = mech::new_mech(&name, &r.vendor, "", &r.part);
            // 置く要素がカタログの玉で、その径が部品の保持径に入るなら、その玉を保持して座に合わせる
            if seats_on(&d, &at, &r.raw, lenses) {
                m.holds = vec![at.clone()];
                m.seat = true;
            }
            m.set_on(&at, 0);
            d.mechanics.push(m);
            return CatEdit::Mech(Box::new(d), name);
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
        // 間隔は残すので、像面は前の玉の焦点のまま。続けてすることを言う
        let msg = trf(
            "Replaced {} with {} (the gaps were kept: use \"{}\" to refocus)",
            &[&label, &p.label(), &Refocus::Asked.label()],
        );
        Ok((msg, CatEdit::Replace(k, Box::new(p))))
    }

    /// 機構部品 `name` の品をカタログの行 `r`（機構部品）に差し替える編集（[`Target::swap_mech`]）
    pub fn replace_mech(
        &self,
        name: &str,
        r: &LensRow,
        lenses: &[LensRow],
    ) -> Result<(String, CatEdit), String> {
        if r.kind != RowKind::Mech {
            return Err(tr("Only a mechanical part can replace a mechanical part").into());
        }
        let Some(cat) = r.source.clone() else {
            return Err(trf("{} has no catalog file", &[&r.part]));
        };
        self.swap_mech(name, (&r.vendor, &cat, &r.part), Some(&r.raw), lenses)
    }

    /// 機構部品 `name` の品を (メーカー, ファイル, 品番)（`raw` はその品の JSON、無ければ品を引く）に差し替える編集と、状態の行に出す文。
    /// 置く所・保持・座・つなぎ・反転は残す。型番から付いた名前は新しい型番に付け直し、名前で指す所も直す。保持する要素が
    /// 無かったのが前の品に入らないためなら、新しい品に入るときは足したときと同じく保持して座に合わせる。保持する要素が
    /// 新しい品の保持径に入らなければ、文に注意を付ける
    pub fn swap_mech(
        &self,
        name: &str,
        (vendor, file, item): (&str, &str, &str),
        raw: Option<&Value>,
        lenses: &[LensRow],
    ) -> Result<(String, CatEdit), String> {
        let mut p = (*self.doc.project).clone();
        let k = (p.mechanics.iter())
            .position(|m| m.name == name)
            .ok_or_else(|| trf("No mechanical part {}", &[&name]))?;
        let old = p.mechanics[k].clone();
        let mut msg = trf(
            "Replaced {} with {}",
            &[&format!("{name} ({})", old.item()), &item],
        );
        let json = |m: &MechPlacement| {
            let it = m.lookup().ok()?;
            serde_json::to_value(it).ok()
        };
        let mut new = old.clone();
        new.set_part(vendor, file, item);
        let raw = (raw.cloned().or_else(|| json(&new))).unwrap_or_default();
        let was = json(&old);
        let held_before = was.is_some_and(|w| seats_on(&p, old.at(), &w, lenses));
        // 足したときの置き方のまま（要素の最初の面、ずれ・傾きなし）
        let plain = old.gap.is_none()
            && old.after.is_none()
            && old.face() == 0
            && old.offset == [0.0; 3]
            && old.tilt == [0.0; 3];
        let hold =
            old.holds.is_empty() && plain && !held_before && seats_on(&p, old.at(), &raw, lenses);
        if hold {
            new.holds = vec![old.at().to_string()];
            new.seat = true;
        }
        p.mechanics[k] = new;
        let mut to = name.to_string();
        if mech::is_item_name(name, old.item()) && !mech::is_item_name(name, item) {
            to = mech::free_name(&p.mechanics, item);
            crate::mech::place::rename(&mut p, k, &to)?;
        }
        let d = held_diameter(&p, &p.mechanics[k], lenses);
        if d.is_some_and(|d| !lensbench_catalog::spec::fits_row(&raw, d)) {
            msg.push_str(" ⚠ ");
            msg.push_str(tr("The held element does not fit the holding diameter"));
        }
        Ok((msg, CatEdit::Mech(Box::new(p), to)))
    }

    /// 経路の k 番目の要素（文書の基本のブロックと後の空気から。状態は当てない）
    fn pick_at(&self, k: usize) -> Option<Block> {
        let id = self.rows.span_ids().get(k).cloned()?;
        lensbench_docedit::doc_edit::pick_in(&self.doc.project, &id)
    }

    /// カタログの編集 e の文書の操作（今の正に当てる形）、足した要素の id（当てた後に選ぶ）と、当てた後に中身を
    /// ロックする要素の id（カタログの玉、見え方）。玉を足すのは図の編集（[`lensbench_docedit::fig_edit::fig_ops`] を
    /// 当てた文書に順に積む）、機構部品は文書の差、差し替えは要素のブロックの置き換え（`replace_block`、id を型番から
    /// 付け直すなら `rename_block`）。操作にできない形は断る
    pub fn ops(&self, e: &CatEdit) -> Result<CatOps, String> {
        use lensbench_docedit::fig_edit::part_rename_op;
        use lensbench_project::doc_ops::{apply, diff, DocOp};
        let cant = || tr("This value cannot be changed here").to_string();
        let t = &self.doc.project;
        match e {
            CatEdit::Fig { edits, .. } => {
                let p = self.doc.place(edits)?;
                Ok((p.ops, p.added, p.locks))
            }
            CatEdit::Mech(d, _) => Ok((diff(t, d)?, None, Vec::new())),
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
                let old = self.pick_at(*k).ok_or_else(cant)?;
                ops.extend(part_rename_op(&apply(t, &ops)?, &old, p));
                // 差し替えた先はカタログの玉なので中身をロックする（位置のロックは元のまま。見え方は操作の前に当てる
                // ので前の id で、付け直した id に付いていく）
                Ok((ops, None, vec![id]))
            }
        }
    }
}
