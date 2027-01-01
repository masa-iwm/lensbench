//! 文書の見え方: 保存の形（ブロックと `gui.view`）から作る行（経路に沿った要素 1 つと後ろの空気）の並び。
//!
//! 読むだけの所（図・要素の木・面の表・差し替え・状態の行など）は行を読む。状態・光束を選んでいれば、それを当てた
//! ブロックから、その経路に沿って作る（当てる側は [`GuiView::on_path`] の写しで同じ番号を引く）。作り直す時は画面が決める

use crate::elem::ElemKind;
use crate::gui_view::GuiView;
use crate::selection::{FRONT_GAP, OBJECT_GAP};
use lensbench_draw::blocks::Inside;
use lensbench_project::rows::{self, GapPart, PartOf, Row};
use lensbench_project::{Block, OffMode};

/// 文書の行と、行ごとの見え方
#[derive(Default)]
pub struct DocView {
    pub rows: Vec<Row>,
    /// 当てた状態（光束を当てたらその光束の状態。基本の値なら None）
    pub state: Option<String>,
    /// 当てた状態が向きを基本と変える要素の id（面の上書きは基本の向きの番号と値なので、見ている面と違う）
    pub turned: std::collections::BTreeSet<String>,
    labels: Vec<String>,
    kinds: Vec<ElemKind>,
    /// ロックした行・位置もロックした行（`gui.view`）
    locked: Vec<bool>,
    lock_place: Vec<bool>,
    /// 最上位の頭に系の入射の絞りがある（その後の空気は最初の行の前の空気）
    pub lead_stop: bool,
    /// 前の絞りの後の空気（要素が 1 つも無い文書の [`FRONT_GAP`]）
    lead_air: f64,
    /// 有限の物体面から最初の面まで（[`DocView::gap`]）
    object: Option<f64>,
    /// インポートの中にある前後の長さ（[`DocView::with_inside`]）
    inside: Vec<Inside>,
    /// 行ごとの基本（状態を当てる前）のブロックの面の上書き（レンズデータの表の印。状態の上書きはマルチコンフィグの表）
    base_edits: Vec<Vec<crate::elem::SurfEdit>>,
    /// 行ごとの BS の口の先の場所（「BS1:C › BS2:B」。最上位は空）
    wheres: Vec<String>,
    /// 木の群（[`DocView::groups`]）
    groups: Vec<DocGroup>,
    /// 行ごとの入っている群の id（外から内、行の並びの中だけ。[`DocView::group_path`]）
    group_paths: Vec<Vec<String>>,
    /// 木（経路の外の口の先も）に BS がある
    has_bs: bool,
}

/// 木の群 1 つ（組合せの窓の上の並びと要素の欄の「群」）
#[derive(Debug, Clone, PartialEq)]
pub struct DocGroup {
    /// 群のブロックの id（群の名前として出す）
    pub id: String,
    /// 役割（`zoom`・`focus`・`fixed`、無ければ空）
    pub role: String,
    /// 基本の移動 [mm]
    pub shift: f64,
    /// 今の状態の移動（状態が書いていなければ None）
    pub state_shift: Option<f64>,
    /// 今の状態の ON/OFF（状態が書いていなければ None）
    pub state_on: Option<bool>,
    /// 基本の置き方（ON/OFF・偏心・チルト）
    pub place: lensbench_project::Place,
}

/// 要素の最後の面から次の面までの間隔の内訳（[`DocView::gap_makeup`]）
#[derive(Debug, Clone, PartialEq)]
pub struct GapMakeup {
    /// 後ろに ON の要素が無い（像面まで）
    pub to_image: bool,
    /// 和 [mm]（光の進む向き）。空気で残した要素が間にあれば None
    pub total: Option<f64>,
    /// 並びの順の内訳
    pub parts: Vec<(Makeup, Option<f64>)>,
}

/// 間隔の内訳の種類
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Makeup {
    /// 要素の後ろの空気のブロック（変えられる「後ろの間隔」）
    This,
    /// 後ろの空気のブロックが OFF の群の中にあって、系に無い
    Off,
    /// 要素（id）の後に続くほかの空気（外した要素の後の空気も）
    Air(String),
    /// 群の移動
    Shift(String),
    /// 面の並びの最後の面の厚み
    Tail(String),
    /// 取り込みの中の、端の面までの長さ
    Inside(String),
    /// 外して空気で残した要素の長さ
    Kept(String),
}

/// 木を見て、群（並びごとに、並びの群を前から入れ子ごと、その後に並びの BS の口の先）・BS の有無・面の並びの
/// 表のいちばん多い行の数・id ごとの口の先の場所を集める。群の順は組合せの `groups` と同じ
struct TreeScan<'a> {
    state: Option<&'a lensbench_project::State>,
    groups: Vec<DocGroup>,
    has_bs: bool,
    wheres: std::collections::HashMap<String, String>,
    /// id ごとの入っている群（同じ並びの中だけ）
    group_paths: std::collections::HashMap<String, Vec<String>>,
}

impl TreeScan<'_> {
    fn list(&mut self, blocks: &[lensbench_project::Block], at: &[String]) {
        self.groups_in(blocks);
        self.elems_in(blocks, at, &[]);
    }

    fn groups_in(&mut self, blocks: &[lensbench_project::Block]) {
        for b in blocks {
            if let lensbench_project::Block::Group {
                id,
                role,
                shift,
                blocks,
                place,
                ..
            } = b
            {
                let role = role
                    .and_then(|r| serde_json::to_value(r).ok())
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_default();
                let own = |k: &str| {
                    self.state
                        .and_then(|s| s.set.get(id))
                        .and_then(|m| m.get(k))
                };
                let state_shift = own("shift").and_then(serde_json::Value::as_f64);
                let state_on = own("on").and_then(serde_json::Value::as_bool);
                self.groups.push(DocGroup {
                    id: id.clone(),
                    role,
                    shift: *shift,
                    state_shift,
                    state_on,
                    place: place.clone(),
                });
                self.groups_in(blocks);
            }
        }
    }

    /// 並びの要素（gp は並びの中で入っている群、BS の口の先で空に戻る）
    fn elems_in(&mut self, blocks: &[lensbench_project::Block], at: &[String], gp: &[String]) {
        for b in blocks {
            if !b.id().is_empty() {
                self.wheres.insert(b.id().to_string(), at.join(" › "));
                self.group_paths.insert(b.id().to_string(), gp.to_vec());
            }
            match b {
                Block::Group { id, blocks, .. } => {
                    let mut g = gp.to_vec();
                    g.push(id.clone());
                    self.elems_in(blocks, at, &g);
                }
                Block::Splitter { id, spec, .. } => {
                    self.has_bs = true;
                    let ports = [&spec.ports.b, &spec.ports.c, &spec.ports.d];
                    for (i, list) in ports.into_iter().enumerate() {
                        let mut sub = at.to_vec();
                        sub.push(format!("{id}:{}", crate::face_items::PORTS[i]));
                        self.list(list, &sub);
                    }
                }
                _ => {}
            }
        }
    }
}

/// 有限の物体面から最初の面まで（レンズデータの表の物体面の厚さ）
pub(crate) fn object_t(p: &lensbench_project::Project) -> Option<f64> {
    Some(p.object_distance? + rows::front(p)?)
}

/// 足し引きの丸めの端を落とす
pub(crate) fn clean(t: f64) -> f64 {
    (t * 1e12).round() / 1e12
}

impl DocView {
    /// 文書 p（文書の正）から作る。on は当てる状態か光束の名前（[`GuiView::shown`]、None は基本）、
    /// ロックは見え方 view から
    pub fn build(p: &lensbench_project::Project, on: Option<&str>, view: &GuiView) -> DocView {
        let q = on.and_then(|n| p.with_state(n).ok());
        let rows = rows::rows(q.as_ref().unwrap_or(p));
        use crate::block_read::BlockRead;
        let base_edits = match &q {
            // 状態を当てたら、基本のブロックの上書きを id で引く
            Some(_) => {
                let base: std::collections::HashMap<String, lensbench_project::Block> =
                    rows::rows(p).into_iter().map(|r| (r.id, r.block)).collect();
                rows.iter()
                    .map(|r| base.get(&r.id).map(|b| b.edits()).unwrap_or_default())
                    .collect()
            }
            None => rows.iter().map(|r| r.block.edits()).collect(),
        };
        let labels = rows.iter().map(crate::row_view::label).collect();
        // 光束を当てたら、群の移動の状態の値は光束の状態から
        let state = match on.and_then(|n| p.beam(n)) {
            Some(b) => b.state.as_deref(),
            None => on,
        };
        let mut scan = TreeScan {
            state: state.and_then(|n| p.states.iter().find(|s| s.name == n)),
            groups: Vec::new(),
            has_bs: false,
            wheres: Default::default(),
            group_paths: Default::default(),
        };
        scan.list(&p.blocks, &[]);
        let mut groups: Vec<DocGroup> = Vec::new();
        for g in scan.groups {
            if !groups.iter().any(|x| x.id == g.id) {
                groups.push(g);
            }
        }
        DocView {
            turned: lensbench_project::turn_edits::turned_ids(p, on),
            state: state.map(str::to_owned),
            wheres: rows
                .iter()
                .map(|r| scan.wheres.get(&r.id).cloned().unwrap_or_default())
                .collect(),
            group_paths: rows
                .iter()
                .map(|r| scan.group_paths.get(&r.id).cloned().unwrap_or_default())
                .collect(),
            groups,
            has_bs: scan.has_bs,
            labels,
            kinds: rows
                .iter()
                .map(|r| crate::row_view::kind(&r.block))
                .collect(),
            locked: rows.iter().map(|r| view.is_locked(&r.id)).collect(),
            lock_place: rows.iter().map(|r| view.place_locked(&r.id)).collect(),
            rows,
            lead_stop: rows::lead_stop(p),
            lead_air: match q.as_ref().unwrap_or(p).blocks.get(1) {
                Some(lensbench_project::Block::Air { t, .. }) => *t,
                _ => 0.0,
            },
            object: object_t(q.as_ref().unwrap_or(p)),
            inside: Vec::new(),
            base_edits,
        }
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// 最上位の並び（BS の口の先でない）の行の数（行の頭から続く）
    pub fn top_len(&self) -> usize {
        self.rows
            .iter()
            .take_while(|r| {
                !r.node
                    .0
                    .iter()
                    .any(|s| matches!(s, lensbench_project::NodeStep::Arm(..)))
            })
            .count()
    }

    /// 行のブロックの id（経路の順）
    pub fn ids(&self) -> Vec<String> {
        self.rows.iter().map(|r| r.id.clone()).collect()
    }

    /// 要素と系の玉の対応に使う id（OFF の行は空）
    pub fn span_ids(&self) -> Vec<String> {
        self.rows
            .iter()
            .map(|r| if r.on() { r.id.clone() } else { String::new() })
            .collect()
    }

    pub fn label(&self, k: usize) -> String {
        self.labels.get(k).cloned().unwrap_or_default()
    }

    /// 行 k の要素の種類（範囲の外は [`ElemKind::Raw`]）
    pub fn kind(&self, k: usize) -> ElemKind {
        self.kinds.get(k).copied().unwrap_or(ElemKind::Raw)
    }

    /// 玉（カタログの玉・自作の玉・.zmx の玉。差し替えられる）
    pub fn lens_like(&self, k: usize) -> bool {
        matches!(
            self.kind(k),
            ElemKind::Catalog | ElemKind::Lens | ElemKind::Zmx
        )
    }

    /// 行 k がカタログの玉（メーカーと型番）なら、その組
    pub fn catalog_part(&self, k: usize) -> Option<(&str, &str)> {
        match &self.rows.get(k)?.block {
            lensbench_project::Block::Lens {
                source: lensbench_project::LensSource::Catalog { vendor, part },
                ..
            } => Some((vendor, part)),
            _ => None,
        }
    }

    /// 行 k の基本（状態を当てる前）の面の上書き
    pub fn base_edits(&self, k: usize) -> &[crate::elem::SurfEdit] {
        self.base_edits.get(k).map_or(&[], Vec::as_slice)
    }

    /// 中身をロックしている
    pub fn locked(&self, k: usize) -> bool {
        self.locked.get(k).copied().unwrap_or(false)
    }

    /// 位置もロックしている（図・キーで動かせない）
    pub fn fixed(&self, k: usize) -> bool {
        self.locked(k) && self.lock_place.get(k).copied().unwrap_or(false)
    }

    /// 行 k の玉を反転して置いている
    pub fn reversed(&self, k: usize) -> bool {
        matches!(
            self.rows.get(k).map(|r| &r.block),
            Some(
                lensbench_project::Block::Lens { reversed: true, .. }
                    | lensbench_project::Block::Import { reversed: true, .. }
            )
        )
    }

    /// 行 k を反転できるか（`Block` の `can_reverse`）
    pub fn reversible(&self, k: usize) -> bool {
        use crate::elem::prelude::*;
        self.rows.get(k).is_some_and(|r| r.block.can_reverse())
    }

    /// 行 k が口の先に並びを持つ BS（分岐の先は組合せの図・要素の設定で）
    pub fn branched(&self, k: usize) -> bool {
        match self.rows.get(k).map(|r| &r.block) {
            Some(lensbench_project::Block::Splitter { spec, .. }) => {
                [&spec.ports.b, &spec.ports.c, &spec.ports.d]
                    .iter()
                    .any(|l| !l.is_empty())
            }
            _ => false,
        }
    }

    /// 要素 k が、出る口の先で往路を戻って口 D へ出る分岐した BS か
    pub fn back_to_d(&self, k: usize) -> bool {
        self.rows.get(k).is_some_and(|r| r.back_to_d)
    }

    /// 行 k の入れ子の深さ（BS の口の先に入るたびに 1）
    pub fn depth(&self, k: usize) -> usize {
        self.rows.get(k).map_or(0, |r| {
            r.node
                .0
                .iter()
                .filter(|s| matches!(s, lensbench_project::NodeStep::Arm(..)))
                .count()
        })
    }

    /// 行 k の後ろの空気の厚さ（今の状態の値。空気のブロックが無ければ 0）。空気を持てない行（往路を戻る鏡・合流・
    /// 口の先に並びを持つ BS。BS の空気は口の先の頭の空気で、組合せの図・要素の設定で）は None
    pub fn air(&self, k: usize) -> Option<f64> {
        let r = self.rows.get(k)?;
        let none = self.branched(k)
            || matches!(
                r.block,
                Block::Mirror { back: true, .. } | Block::Join { .. }
            );
        (!none).then(|| r.air_t().unwrap_or(0.0))
    }

    /// 行 k の後の間隔の今の値（状態の値。図の寸法 k）。分岐した BS は出る口の先の頭の空気、空気のブロックが
    /// 無ければ 0。往路を戻る鏡・合流は間隔が無いので None
    pub fn gap_after(&self, k: usize) -> Option<f64> {
        let r = self.rows.get(k)?;
        match r.block {
            Block::Mirror { back: true, .. } | Block::Join { .. } => None,
            _ if self.branched(k) => r.air_t(),
            _ => Some(r.air_t().unwrap_or(0.0)),
        }
    }

    /// 像面までの間隔を変えるときに動かす、後ろの空気を持つ行: 像面にいちばん近い行（外した要素も。外した要素の置き場所を
    /// 変えない）。後ろの空気が詰めて外した群の中にあって系に無い行と、外したミラー・合流で後ろに空気を置けない行は飛ばす。
    /// ON の行より前へは戻らない
    pub fn image_row(&self) -> Option<usize> {
        let last_on = self.rows.iter().rposition(Row::on).unwrap_or(0);
        (last_on..self.rows.len()).rev().find(|&k| {
            let r = &self.rows[k];
            let here = |a: &rows::Air| {
                (r.after_parts.iter()).any(|p| matches!(&p.what, PartOf::Air(at) if *at == a.node))
            };
            let ends = matches!(
                r.block,
                Block::Mirror { back: true, .. } | Block::Join { .. }
            );
            r.air.as_ref().map_or(!ends, here)
        })
    }

    /// 前の絞りから最初の要素までの間隔（前の絞りが無ければ None）
    pub fn stop_gap(&self) -> Option<f64> {
        if !self.lead_stop {
            return None;
        }
        Some(
            self.rows
                .first()
                .and_then(|r| r.lead.as_ref())
                .map_or(0.0, |a| a.t),
        )
    }

    /// 図の寸法 g の今の値（状態の値。[`FRONT_GAP`] は前の絞りから最初の要素まで、[`OBJECT_GAP`] は有限の物体面から
    /// 最初の面まで、ほかは要素 g の後の間隔。空気のほかに群の移動も入る、面の間の長さ）。その寸法が無ければ None
    pub fn gap(&self, g: usize) -> Option<f64> {
        match g {
            OBJECT_GAP => self.object,
            FRONT_GAP => self
                .stop_gap()
                .map(|_| (self.rows.first()).map_or(self.lead_air, |r| clean(r.before))),
            k => self.gap_after(k).map(|_| clean(self.rows[k].after)),
        }
    }

    /// インポートの中にある前後の長さ inside を、行の間の長さに足す。文書には無い長さで、系を組んだ答えから入れる
    /// （[`lensbench_draw::blocks::block_inside`]）。OFF のインポートには足さない
    pub fn with_inside(mut self, inside: &[Inside]) -> DocView {
        self.inside = inside.to_vec();
        self.object = self.object.map(|t| t + self.inside_gap(OBJECT_GAP));
        for k in 0..self.rows.len() {
            let [head, tail] = self.ends(k);
            self.rows[k].before += head;
            self.rows[k].after += tail;
            if let Some(b) = k.checked_sub(1) {
                self.rows[b].after += head;
            }
            if let Some(n) = self.rows.get_mut(k + 1) {
                n.before += tail;
            }
        }
        self
    }

    /// 行 k の最後の面から、次に光が当たる面（無ければ像面）までの間隔の内訳。行 k の後ろの空気のブロックの値と違わなければ
    /// None（内訳を出すまでもない）。行 k か、入っている群が OFF のときも None
    pub fn gap_makeup(&self, k: usize) -> Option<GapMakeup> {
        let row = self.rows.get(k).filter(|r| r.on())?;
        let own = self
            .gap_after(k)
            .map(|_| row.air.as_ref().map(|a| &a.node))?;
        let mut m = GapMakeup {
            to_image: true,
            total: Some(0.0),
            parts: Vec::new(),
        };
        let mut more = false;
        // すぐ後ろの空気が、詰めて外した群の頭にあれば、間隔には入らない
        let here = |p: &GapPart| matches!(&p.what, PartOf::Air(at) if own == Some(at));
        if own.is_some() && !row.after_parts.iter().any(here) {
            more = row.air_t().is_some_and(|t| t != 0.0);
            m.parts.push((Makeup::Off, None));
        }
        for (i, r) in self.rows.iter().enumerate().skip(k) {
            if i > k && r.on() {
                m.to_image = false;
                break;
            }
            let mut add = |what: Makeup, t: f64| {
                more |= !matches!(what, Makeup::This) && t != 0.0;
                if t != 0.0 || matches!(what, Makeup::This) {
                    m.parts.push((what, Some(t)));
                }
                if let Some(s) = m.total.as_mut() {
                    *s += t;
                }
            };
            if i == k && own.is_none() {
                add(Makeup::This, 0.0);
            }
            for p in &r.after_parts {
                let what = match &p.what {
                    PartOf::Air(at) if own == Some(at) => Makeup::This,
                    PartOf::Air(_) => Makeup::Air(r.id.clone()),
                    PartOf::Shift(g) => Makeup::Shift(g.clone()),
                    PartOf::Tail(id) => Makeup::Tail(id.clone()),
                };
                add(what, p.t);
            }
            add(Makeup::Inside(r.id.clone()), self.ends(i)[1]);
            if let Some(n) = self.rows.get(i + 1) {
                add(Makeup::Inside(n.id.clone()), self.ends(i + 1)[0]);
            }
            // 空気で残した要素の長さは、系を組まないと決まらない
            if i > k && r.off == Some(OffMode::Air) {
                more = true;
                m.total = None;
                m.parts.push((Makeup::Kept(r.id.clone()), None));
            }
        }
        m.total = m.total.map(clean);
        more.then_some(m)
    }

    /// 行 k の入っている群のうち、OFF の物の id（いちばん外の群。無ければ None）
    pub fn off_group(&self, k: usize) -> Option<&str> {
        let r = self.rows.get(k)?;
        let off = |g: &&DocGroup| !g.state_on.unwrap_or(g.place.on);
        let of = |id: &String| self.groups.iter().filter(off).find(|g| g.id == *id);
        r.groups.iter().find_map(of).map(|g| g.id.as_str())
    }

    /// 入れた [`DocView::with_inside`]（同じ系の別の写しへ渡す）
    pub fn inside(&self) -> &[Inside] {
        &self.inside
    }

    /// 行 k のインポートの中にある前・後ろの長さ [mm]
    fn ends(&self, k: usize) -> [f64; 2] {
        let import =
            |r: &&Row| matches!(r.block, lensbench_project::Block::Import { .. }) && r.on();
        let of = |r: &Row| self.inside.iter().find(|x| x.id == r.id);
        let x = self.rows.get(k).filter(import).and_then(of);
        x.map_or([0.0; 2], |x| [x.head, x.tail])
    }

    /// 寸法 g（[`DocView::gap`]）のうち、両側のインポートの中にある分 [mm]
    pub fn inside_gap(&self, g: usize) -> f64 {
        match g {
            // 前の絞りがあれば絞りの面まで、無ければ ON の最初の行まで
            OBJECT_GAP if self.lead_stop => 0.0,
            OBJECT_GAP => {
                let first = self.rows.iter().position(Row::on);
                first.map_or(0.0, |k| self.ends(k)[0])
            }
            FRONT_GAP => self.ends(0)[0],
            k => self.ends(k)[1] + self.ends(k + 1)[0],
        }
    }

    /// 行 k の BS の口の先の場所（「BS1:C › BS2:B」。最上位は空）
    pub fn where_label(&self, k: usize) -> &str {
        self.wheres.get(k).map_or("", String::as_str)
    }

    /// 行 k の入っている群の id（外から内）。行の並びの中の群だけ（BS の口の先の要素に、BS を入れた外の群は
    /// 入れない。要素の欄の「群」の役割・移動に出す群）
    pub fn group_path(&self, k: usize) -> &[String] {
        self.group_paths.get(k).map_or(&[], Vec::as_slice)
    }

    /// 木の群（外の群から、出てくる順に 1 回ずつ。BS の口の先の群も）
    pub fn groups(&self) -> &[DocGroup] {
        &self.groups
    }

    /// 木（経路の外の口の先も）に BS がある
    pub fn has_bs(&self) -> bool {
        self.has_bs
    }

    /// 行 k を同じ並び（最上位か、同じ BS の同じ口の先。群は行の範囲なので越えられる）の前（-1）・後（+1）の行と
    /// 入れ替えられるか。口の先に並びを持つ BS は動かさない
    pub fn can_swap(&self, k: usize, dir: i32) -> bool {
        let Some(j) = k.checked_add_signed(dir as isize) else {
            return false;
        };
        let list = |k: usize| {
            self.rows.get(k).map(|r| {
                let s = &r.node.0;
                let end = s
                    .iter()
                    .rposition(|x| matches!(x, lensbench_project::NodeStep::Arm(..)));
                match end {
                    Some(e) => {
                        let mut v = s[..e].to_vec();
                        if let lensbench_project::NodeStep::Arm(a, _) = s[e] {
                            v.push(lensbench_project::NodeStep::Arm(a, 0));
                        }
                        v
                    }
                    None => Vec::new(),
                }
            })
        };
        // 往路を戻る鏡・合流の後ろには何も来ない
        let ends = matches!(
            self.rows.get(k.max(j)).map(|r| &r.block),
            Some(Block::Mirror { back: true, .. } | Block::Join { .. })
        );
        !ends && list(k).is_some() && list(k) == list(j) && !self.branched(k) && !self.branched(j)
    }
}
