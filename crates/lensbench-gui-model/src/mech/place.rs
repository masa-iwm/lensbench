//! 機構部品の名前・置く所・保持する要素の書き換えの決まり

use lensbench_docedit::elem::{MechExt, MechPlacement};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::Project;

use crate::catalog::stale_id;

/// 置く所
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// 系の面 1
    First,
    /// 要素（ブロックの id）
    Element(String),
    /// 前の機構部品の後ろにつなぐ
    After(String),
    /// 間隔環として、id のある空気の中（空気の厚さを決める）
    Gap(String),
}

impl Place {
    /// 部品 m を置いている所
    pub fn of(m: &MechPlacement) -> Place {
        if let Some(a) = m.gap.as_deref().filter(|a| !a.is_empty()) {
            Place::Gap(a.to_string())
        } else if !m.after_name().is_empty() {
            Place::After(m.after_name().to_string())
        } else if !m.at().is_empty() {
            Place::Element(m.at().to_string())
        } else {
            Place::First
        }
    }

    /// 部品 m をここに置く（面の番号は残す。つなぐ・空気の中では座に合わせない）
    pub fn put(&self, m: &mut MechPlacement) {
        let (at, after, gap) = match self {
            Place::First => ("", "", ""),
            Place::Element(id) => (id.as_str(), "", ""),
            Place::After(n) => ("", n.as_str(), ""),
            Place::Gap(a) => ("", "", a.as_str()),
        };
        let face = m.face();
        m.set_on(at, face);
        m.set_after(after);
        m.gap = (!gap.is_empty()).then(|| gap.to_string());
        if !after.is_empty() || !gap.is_empty() {
            m.seat = false;
        }
    }

    /// 選びの名前
    pub fn label(&self) -> String {
        match self {
            Place::First => tr("(surface 1)").to_string(),
            Place::Element(id) => id.clone(),
            Place::After(n) => trf("Connect after {}", &[n]),
            Place::Gap(a) => trf("Spacer in air {}", &[a]),
        }
    }

    pub fn hint(&self) -> &'static str {
        match self {
            Place::Gap(_) => tr("A spacer ring in this air: the air thickness is solved so that the ring's length is the edge thickness where it touches the lenses (give the air an id to list it here)"),
            Place::After(_) => tr("Connects to the back end of the earlier part. If both ends have threads, checks that they mate and overlaps by the male thread length"),
            _ => tr("Element to place at"),
        }
    }
}

/// 部品を置ける所の元: 要素の id、間隔環を置ける空気、並びで前にある機構部品の名前
#[derive(Debug, Clone, Copy)]
pub struct Places<'a> {
    pub ids: &'a [String],
    pub airs: &'a [String],
    pub prev: &'a [String],
}

impl Places<'_> {
    pub fn all(&self) -> Vec<Place> {
        std::iter::once(Place::First)
            .chain(self.ids.iter().cloned().map(Place::Element))
            .chain(self.prev.iter().cloned().map(Place::After))
            .chain(self.airs.iter().cloned().map(Place::Gap))
            .collect()
    }

    /// 消した・名前の変わった物を指しているか（選び直してもらう）
    pub fn stale(&self, p: &Place) -> bool {
        match p {
            Place::First => false,
            Place::Element(id) => stale_id(id, self.ids),
            Place::After(n) => !self.prev.contains(n),
            Place::Gap(a) => !self.airs.contains(a),
        }
    }
}

/// 置く面の番号を選べるか（系の面 1・空気の中では無い）
pub fn takes_face(m: &MechPlacement) -> bool {
    !m.at().is_empty() && m.gap.is_none()
}

/// 保持する要素に座を合わせられるか
pub fn takes_seat(m: &MechPlacement) -> bool {
    !m.holds.is_empty() && m.after_name().is_empty() && m.gap.is_none()
}

/// 要素 id を保持する・しない。足した要素は並びの最後に入る（座に合わせるのは最初の要素）
pub fn hold(m: &mut MechPlacement, id: &str, on: bool) {
    m.holds.retain(|h| h != id);
    if on {
        m.holds.push(id.to_string());
    }
}

/// 保持する要素の欄に出す要素: 今の要素と、保持しているのに今は無い要素
pub fn holdable(m: &MechPlacement, ids: &[String]) -> Vec<String> {
    let gone = m.holds.iter().filter(|h| stale_id(h, ids));
    ids.iter().chain(gone).cloned().collect()
}

/// i 番目の部品の名前を to にする。名前で指す所（後ろにつないだ部品の `after`・部品表の利用者の欄）も付け替える
pub fn rename(p: &mut Project, i: usize, to: &str) -> Result<(), String> {
    let old = match p.mechanics.get(i) {
        Some(m) => m.name.clone(),
        None => return Err(format!("no mechanical part {i}")),
    };
    if old == to {
        return Ok(());
    }
    if let Some(e) = name_error(&p.mechanics, to) {
        return Err(e);
    }
    p.mechanics[i].name = to.to_string();
    for m in &mut p.mechanics[i + 1..] {
        if m.after.as_deref() == Some(&old) {
            m.after = Some(to.to_string());
        }
    }
    for x in p.parts.iter_mut().filter(|x| x.at == old) {
        x.at = to.to_string();
    }
    Ok(())
}

/// 部品の名前を n にできない理由。選択・ほかの部品の「後ろ」は名前で指すので、空・ほかの部品と重なる名前は断る
pub fn name_error(ms: &[MechPlacement], n: &str) -> Option<String> {
    if n.is_empty() {
        return Some(tr("Give the mechanical part a name").to_string());
    }
    (ms.iter().any(|m| m.name == n)).then(|| trf("Another mechanical part is named {}", &[&n]))
}
