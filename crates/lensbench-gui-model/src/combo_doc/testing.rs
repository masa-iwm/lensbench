//! 試験だけの口（このクレートと、feature `testing` を付けた使う側の試験）: 文書を直に書き換える・試験用の文書を作る
#![allow(clippy::panic, clippy::unwrap_used)]

use super::*;

impl ComboDoc {
    /// 試験だけ: 正の写しを f で書き換え、今の正との差の操作にして当てる（見え方は操作に合わせる）。差が操作に
    /// できない・当たらないなら panic
    pub fn edit_truth(&mut self, f: impl FnOnce(&mut lensbench_project::Project)) {
        let t = self.truth();
        let mut d = t.clone();
        f(&mut d);
        let ops = lensbench_project::doc_ops::diff(&t, &d).unwrap_or_else(|e| panic!("{e}"));
        self.apply_ops(&ops, None).unwrap_or_else(|e| panic!("{e}"));
    }

    /// 試験だけ: 今の文書の写し（書き換えて差を送る・前と比べる）
    pub fn copy(&self) -> ComboDoc {
        ComboDoc::of_mark(self.mark_ref())
    }

    /// 試験だけ: 見え方を f で変える
    pub fn edit_view(&mut self, f: impl FnOnce(&mut lensbench_docedit::gui_view::GuiView)) {
        let mut v = self.doc.view.clone();
        f(&mut v);
        self.apply_ops(&[], Some(&v))
            .unwrap_or_else(|e| panic!("{e}"));
    }

    /// 試験だけ: 並びの要素の読み口（id の順）
    pub fn picks(&self) -> Vec<lensbench_docedit::elem::Block> {
        let t = self.truth_ref();
        let ids = self.view().ids();
        ids.iter()
            .filter_map(|id| lensbench_docedit::doc_edit::pick_in(t, id))
            .collect()
    }

    /// 試験だけ: 前の絞りの径（開口が EPD なら入射瞳径）
    pub fn lead_dia(&self) -> f64 {
        let v = self.view();
        2.0 * self.win(&v).lead_semi()
    }

    /// 試験だけ: 前の絞りの径を d に（開口が EPD なら入射瞳径、文書の操作で）
    pub fn set_lead_dia(&mut self, d: f64) {
        use lensbench_core::system::ApertureKind;
        self.edit_truth(|p| match (&p.aperture.kind, p.blocks.first_mut()) {
            (ApertureKind::Epd, _) => p.aperture.value = d,
            (_, Some(lensbench_project::Block::Stop { semi, .. })) => *semi = d / 2.0,
            _ => panic!("no lead stop"),
        });
    }

    /// 試験だけ: 前の絞りから最初の要素までの間隔を t に（図の寸法と同じ操作で）
    pub fn set_stop_gap(&mut self, t: f64) {
        use lensbench_docedit::fig_edit::{fig_ops, FigEdit};
        let p = self.truth();
        let st = self.doc.view.state.clone();
        let ops = fig_ops(&p, st.as_deref(), &FigEdit::Gap { k: None, t })
            .expect("a stop gap")
            .unwrap_or_else(|e| panic!("{e}"));
        self.apply_ops(&ops, None).unwrap_or_else(|e| panic!("{e}"));
    }

    /// 試験だけ: プロジェクトの JSON v を開いた文書（GUI が開くのと同じ [`lensbench_docedit::doc::Doc::open`]、見え方は
    /// `gui.view`）。work は相対パスの元。開けなければ panic
    pub fn of_json(v: &serde_json::Value, work: &std::path::Path) -> Self {
        let m = lensbench_docedit::doc::Doc::open(v, work, None).unwrap_or_else(|e| panic!("{e}"));
        let mut d = ComboDoc::blank();
        d.open(m).unwrap_or_else(|e| panic!("{e}"));
        d
    }

    /// 試験だけ: カタログの編集 e を文書の操作で当てる（GUI と同じ操作、[`Target::ops`]）。足した要素を選ぶ
    /// （続けて足すとその後ろへ）。当てられなければ panic
    pub fn apply_cat(&mut self, e: crate::catalog::CatEdit) {
        let (ops, sel, locks) = self.target().ops(&e).unwrap_or_else(|e| panic!("{e}"));
        let v = self.doc.view.locking(&locks);
        self.apply_ops(&ops, Some(&v))
            .unwrap_or_else(|e| panic!("{e}"));
        if let Some(k) = sel.and_then(|id| self.view().ids().iter().position(|x| *x == id)) {
            (self.place, self.picked) = (Place::After(k), Some(k));
        }
        if let crate::catalog::CatEdit::Fig { refocus: true, .. } = e {
            self.refocus = Some(crate::refocus::Refocus::Added);
        }
    }
}

/// 試験だけ: 前の絞り（半径 semi、後の間隔 gap）の後に、自作の玉（L1・L2…）をそれぞれ後の空気 airs で並べた
/// 開いた文書（EPD は前の絞りの径）
pub fn lens_doc(semi: f64, gap: f64, airs: &[f64]) -> lensbench_project::Project {
    use serde_json::json;
    let mut blocks = vec![
        json!({"type": "stop", "semi": semi}),
        json!({"type": "air", "t": gap}),
    ];
    for (k, t) in airs.iter().enumerate() {
        blocks.push(test_lens(&format!("L{}", k + 1)));
        blocks.push(json!({"type": "air", "t": t}));
    }
    test_doc(json!({"type": "epd", "value": 2.0 * semi}), blocks)
}

/// 試験だけ: 自作の玉のブロック（新しい玉と同じ、両凸 R50・N-BK7）
pub fn test_lens(id: &str) -> serde_json::Value {
    serde_json::json!({"type": "lens", "id": id, "source": {"surfaces": [
        {"radius": 50.0, "semi": 12.7, "t": 4.0, "medium": "N-BK7"},
        {"radius": -50.0, "semi": 12.7}]}})
}

/// 試験だけ: 開口 aperture、ブロック blocks の、開いた文書（新しい組合せと同じ系の値）
pub fn test_doc(
    aperture: serde_json::Value,
    blocks: Vec<serde_json::Value>,
) -> lensbench_project::Project {
    let v = serde_json::json!({
        "name": "Catalog lens system",
        "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.4861327}, {"um": 0.5875618}, {"um": 0.6562725}],
        "primary": 2,
        "aperture": aperture,
        "fields": {"type": "angle", "points": [[0.0, 0.0], [0.0, 1.0], [0.0, 2.0]]},
        "blocks": blocks,
    });
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    lensbench_docedit::doc_open::open(&v, &root).unwrap_or_else(|e| panic!("{e}"))
}
