//! 文書の選択（[`lensbench_docedit::selection::Selection`]、文書に 1 つ）を、パネルを描く前に図・要素の札・面の表・
//! 機構部品の欄へ写し（[`Core::sel_in`]）、描いた後にパネルが選び直した分を選択へ書き戻す（[`Core::sel_out`]）。
//! 選択はパネルが持たないので、どのパネルを開いているか・描く順に依らずに同じ物を指す

use super::*;
use lensbench_docedit::selection::{Names, Pick};

/// 写した値（描いた後にパネルの値と比べ、変わった分だけ書き戻す）
pub(super) struct SelShot {
    elem: Option<usize>,
    lead: bool,
    dim: Option<usize>,
    row: Option<usize>,
    mech: Option<String>,
}

/// 選択を経路の上の番号に直すための並び（文書の行と系の写しが変わったときだけ作り直す。パネルごとに写すので）
pub(super) struct SelPath {
    /// 作ったときの文書の行（持っておき、同じ物かを `Rc::ptr_eq` で見る）と系の写しの版
    view: std::rc::Rc<lensbench_docedit::doc_view::DocView>,
    rev: u64,
    ids: Vec<String>,
    spans: Vec<Option<[usize; 2]>>,
    names: Names,
}

impl Core {
    fn sel_path(&mut self) -> std::rc::Rc<SelPath> {
        let view = self.d.doc.view();
        let rev = self.d.rev;
        let same = |p: &&std::rc::Rc<SelPath>| p.rev == rev && std::rc::Rc::ptr_eq(&p.view, &view);
        if let Some(p) = self.d.p.sel_path.as_ref().filter(same) {
            return p.clone();
        }
        let spans = lens_data::elem_spans(
            &view.span_ids(),
            &self.d.sys.elem_blocks,
            view.lead_stop,
            &self.d.sys.ld_rows,
        );
        let names = Names::of(self.d.doc.truth_ref());
        // 名前だけを変えた光束・光源を選んだままにする
        if let Some(old) = &self.d.p.sel_path {
            self.d.p.sel.follow(&old.names, &names);
        }
        let p = std::rc::Rc::new(SelPath {
            ids: view.ids(),
            view,
            rev,
            spans,
            names,
        });
        self.d.p.sel_path = Some(p.clone());
        p
    }

    /// 名前だけが変わった物を追い、今の経路に無い要素・消えた物の選びを外す
    pub(super) fn settle_selection(&mut self) {
        let p = self.sel_path();
        self.d.p.sel.resolve(&p.ids, &p.names);
    }

    /// 選択をパネルへ写す（パネルを描く前）。今の経路に無い要素・無い機構部品の選択は外す
    pub(super) fn sel_in(&mut self, ctx: &egui::Context) -> SelShot {
        let p = self.sel_path();
        let s = &mut self.d.p.sel;
        s.resolve(&p.ids, &p.names);
        let elem = s.elem_index(&p.ids);
        let (lead, dim) = (s.lead(), s.gap_index(&p.ids));
        let row = s.face_row(&p.ids, &p.spans);
        let mech = s.mech().map(str::to_string);
        self.d.p.combo_view.show_sel(elem, lead, dim);
        // 選んだ群: 図では群の要素（経路の上の）を目立たせる
        let group = &mut self.d.p.combo_view.group;
        group.clear();
        if let Some(g) = self.d.p.sel.group() {
            let rows = p.view.rows.iter().enumerate();
            group.extend(
                rows.filter(|(_, r)| r.groups.iter().any(|x| x == g))
                    .map(|(k, _)| k),
            );
        }
        self.d.p.combo_view.hl_surf = row;
        // 面の表の最上位のブロックの選び: 表のブロックのある要素・群を選んでいればそのブロック。表のブロックの無い要素（BS・
        // 先頭の絞り）は面の行の印（`ld.hl`）で見せる。要素でも群でもないブロックの選びは残す。表で選び直したのは
        // 表の知らせ（`lens_data::Act::Select`）で選択に入る
        let block = (self.d.p.sel.elem().or(self.d.p.sel.group()))
            .filter(|id| self.d.sys.ld_blocks.iter().any(|b| b.name == *id))
            .map(str::to_string);
        let ld = &mut self.d.p.ld;
        if ld.scope.is_empty() {
            match block {
                Some(id) => ld.sel = Some(id),
                None if (ld.sel.as_ref())
                    .is_some_and(|n| p.ids.contains(n) || p.names.groups.contains(n)) =>
                {
                    ld.sel = None
                }
                None => {}
            }
        }
        // 今のセル: 行を選んだ面に（列はそのまま）
        if ld.cur.map(|c| c.0) != row {
            ld.cur = row.map(|j| (j, ld.cur.map_or(lens_data::Col::R, |c| c.1)));
        }
        if crate::combo::mech::selected(ctx) != mech {
            crate::combo::mech::select(ctx, mech.as_deref());
        }
        SelShot {
            elem,
            lead,
            dim,
            row,
            mech,
        }
    }

    /// パネルが選び直した分を選択へ書き戻す（パネルを描いた後）
    pub(super) fn sel_out(&mut self, ctx: &egui::Context, shot: SelShot) {
        let p = self.sel_path();
        let cv = &self.d.p.combo_view;
        let picked = cv.picked;
        let (elem, lead, dim) = (cv.sel(), cv.lead(), cv.dim);
        let s = &mut self.d.p.sel;
        // 図・札・キー: 要素・先頭の絞り・寸法。同じ物の選び直しでも、右の設定は面の詳細・光束からその物に戻る
        if picked || (elem, lead, dim) != (shot.elem, shot.lead, shot.dim) {
            let changed = if lead {
                s.set_pick(Pick::Lead)
            } else if let Some(g) = dim {
                s.set_gap_index(g, &p.ids)
            } else {
                s.set_elem_index(elem, &p.ids)
            };
            s.show_pick();
            // 別の要素・先頭の絞りを選んだら、その外の面の選びは外す（図の目立たせと表を合わせる）
            if changed {
                let inside = |k: usize| {
                    let row = s.face_row(&p.ids, &p.spans);
                    let span = p.spans.get(k).copied().flatten();
                    matches!((row, span), (Some(j), Some(r)) if r[0] <= j && j <= r[1])
                };
                if lead || elem.is_some_and(|k| !inside(k)) {
                    s.set_face(None);
                }
            }
        }
        // 面の表の今のセル
        let ld = &mut self.d.p.ld;
        let row = ld.cur.map(|c| c.0);
        let picked = std::mem::take(&mut ld.picked) && row.is_some();
        if picked || row != shot.row {
            s.set_face_row(row, &p.ids, &p.spans);
        }
        if picked {
            s.show_face();
        }
        // 機構部品の欄・図
        let mech = crate::combo::mech::selected(ctx);
        if mech != shot.mech {
            s.set_mech(mech.as_deref());
        }
    }
}

impl Core {
    /// 別の系を開いた: 選択と面の表の階層を戻す
    pub(super) fn reset_selection(&mut self) {
        self.d.p.ld.reset();
        self.d.p.sel = Default::default();
    }

    /// 要素 id を選ぶ（今の経路にあれば。寸法・先頭の絞りの選びは外れる）
    pub(super) fn select_id(&mut self, id: String) {
        if self.d.doc.view().ids().contains(&id) {
            self.d.p.sel.set_pick(Pick::Element(id));
        }
    }

    /// 物 p を選んで右の設定に出す（構造の木から）。図で選んだときと同じく、別の物の面・機構部品の選びは外す
    pub(super) fn choose(&mut self, p: Pick) {
        let s = &mut self.d.p.sel;
        s.choose(p);
        if s.face().is_some_and(|f| f.elem.as_deref() != s.elem()) {
            s.set_face(None);
        }
        s.set_mech(None);
    }

    /// 機構部品を選ぶ（構造の木から）。図で壁を押したときと同じく要素・面の選びは外し、カタログの欄をその行まで送る
    pub(super) fn choose_mech(&mut self, ctx: &egui::Context, name: &str) {
        let s = &mut self.d.p.sel;
        s.clear();
        s.set_mech(Some(name));
        ctx.data_mut(|d| d.insert_temp(crate::combo::mech::scroll_id(), true));
    }

    /// 経路の上の番号 k の要素を選ぶ（通し確認の段・試験の筋書き）
    pub(super) fn select_elem(&mut self, k: usize) {
        let p = self.sel_path();
        self.d.p.sel.set_elem_index(Some(k), &p.ids);
    }
}

/// 試験の筋書きが選ぶ口（画面の操作と同じく選択を書き換える）
#[cfg(test)]
impl Core {
    /// 番号 g の寸法を選ぶ
    pub(super) fn select_gap(&mut self, g: usize) {
        let p = self.sel_path();
        self.d.p.sel.set_gap_index(g, &p.ids);
    }

    /// 先頭に自動で置く絞りを選ぶ
    pub(super) fn select_lead(&mut self) {
        self.d.p.sel.set_pick(Pick::Lead);
    }

    /// 系の面の番号 j の面を選ぶ
    pub(super) fn select_row(&mut self, j: usize) {
        let p = self.sel_path();
        self.d.p.sel.set_face_row(Some(j), &p.ids, &p.spans);
    }

    /// 機構部品を選ぶ
    pub(super) fn select_mech(&mut self, name: &str) {
        self.d.p.sel.set_mech(Some(name));
    }
}
