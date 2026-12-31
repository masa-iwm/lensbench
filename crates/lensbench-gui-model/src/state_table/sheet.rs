//! 状態の表の中身（[`lensbench_gui_base::sheet::Sheet`]）: 列 = 値の名前・基本・状態（構成）、行 = 状態で変えた値。
//! セルの書き換えと見出し・セルの右クリックの操作は貯めて、表を描いた後に当てる（[`View::apply`]）

use std::cell::RefCell;
use std::ops::RangeInclusive;

use super::*;
use lensbench_docedit::elem::McPick;
use lensbench_gui_base::sheet::{Cell, Kind, Sheet};

/// 表の 1 行
#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    It(Item),
    /// 表に行の無い系の値（温度・気圧など）を状態で変えたか（見るだけ）
    More,
}

/// 表を描いた後に当てる操作
#[derive(Debug, Clone)]
pub enum Act {
    Head(HeadAct),
    /// 列（None は基本）を今の状態に
    Current(Option<String>),
    /// 行・状態の値を基本の値に
    Clear(usize, String),
    Pick(usize, String, PickAct),
    Remove(RangeInclusive<usize>),
    /// 行 a と a+1 を入れ替える
    Swap(usize),
    /// 行を足す（None はコメントの行）
    Add(Option<Item>),
    /// 行・列（None は基本）の値を変える
    Set(usize, Option<String>, Val),
}

/// 表が読む物
#[derive(Clone, Copy)]
pub struct Source<'a> {
    /// 値を読む文書
    pub read: &'a dyn McRead,
    /// 今の系の面の値（面の行の基本の値）
    pub now: FaceNow<'a>,
    /// 絞りにできる要素の面（今の系の要素の面）
    pub stops: &'a [(Id, usize)],
    pub surf_no: SurfNo<'a>,
    /// 面の値の、文書と今の系の符号の比
    pub sign: FaceSign<'a>,
    /// 行を足せない理由
    pub refused: Refused<'a>,
    /// 行の値の、今の系で決まる性質
    pub row_now: RowsNow<'a>,
    /// 動かす量の範囲（プロジェクトの `ranges`）。外の値のセルに注意を出す
    pub ranges: &'a [lensbench_project::ranges::Range],
    /// 文書で選んでいる物（その要素・群の行を目立たせる）
    pub sel: &'a Pick,
}

/// 型番の行の候補 1 つ（カタログのカメラか光源の品）
#[derive(Debug, Clone, PartialEq)]
pub struct PartChoice {
    pub part: Part,
    /// 使える解析が限られる品の印（無ければ空）
    pub limit: &'static str,
}

impl PartChoice {
    /// 一覧 devs のカメラ（camera）か光源の品
    pub fn of(devs: &crate::catalog::Devices, camera: bool) -> Vec<PartChoice> {
        (devs.of_kind(camera))
            .map(|d| PartChoice {
                part: Part {
                    vendor: d.vendor.clone(),
                    part: d.part.clone(),
                    color: d.color(),
                },
                limit: d.limit().unwrap_or_default(),
            })
            .collect()
    }
}

/// 型番の行の候補（true はカメラ、false は光源）
pub type Parts<'a> = &'a dyn Fn(bool) -> Vec<PartChoice>;

/// 状態の表（[`View::sheet`] で作る）
pub struct McSheet<'a> {
    pub src: Source<'a>,
    pub rows: Vec<Row>,
    /// 列 1.. の状態（None は基本）
    pub cols: Vec<Option<String>>,
    /// 覚えてある面の基本の値
    pub cache: &'a HashMap<Face, Value>,
    pub parts: Parts<'a>,
    pub acts: RefCell<Vec<Act>>,
    /// 今のセルにして見せるセル（行・列）
    pub aim: Option<(usize, usize)>,
}

/// 表を描いた後の行と、貯めた操作（[`View::apply`] に渡す）
pub struct Done {
    pub rows: Vec<Item>,
    pub acts: Vec<Act>,
}

impl Done {
    /// 行 i の要素・群（文書の選択にする）
    pub fn pick(&self, i: usize, c: &dyn McRead) -> Option<Pick> {
        self.rows.get(i).and_then(|it| it.pick(c))
    }
}

impl McSheet<'_> {
    fn r(&self) -> &dyn McRead {
        self.src.read
    }

    /// 今のセルにして見せるセル（足した行を今の状態の列で見せるとき）
    pub fn aim(&self) -> Option<(usize, usize)> {
        self.aim
    }

    /// 描き終わり: 行と貯めた操作
    pub fn done(self) -> Done {
        let it = |r| match r {
            Row::It(it) => Some(it),
            Row::More => None,
        };
        Done {
            rows: self.rows.into_iter().filter_map(it).collect(),
            acts: self.acts.into_inner(),
        }
    }

    /// 列 col の状態（値の名前の列は None、基本は Some(None)）
    pub fn state(&self, col: usize) -> Option<Option<&str>> {
        self.col(col).map(Option::as_deref)
    }

    /// 列 col（基本か状態）を今の状態に
    pub fn make_current(&self, col: usize) {
        if let Some(st) = self.col(col).filter(|st| self.r().active() != **st) {
            self.act(Act::Current(st.clone()));
        }
    }

    /// 状態の列の見出しの右クリックの操作
    pub fn head(&self, h: HeadAct) {
        self.act(Act::Head(h));
    }

    /// セル（状態の列）の右クリックの項目。状態の値のセルでなければ None
    pub fn cell_menu(&self, row: usize, col: usize) -> Option<CellMenu<'_>> {
        let (Some(Row::It(it)), Some(Some(n))) = (self.rows.get(row), self.col(col)) else {
            return None;
        };
        let c = self.r();
        let pick = c.pick(it, n).map(|m| self.turn_pick(it, m));
        let pickable = !it.locked(c) && picks::pickable(c, it);
        // 同じ持ち主（要素か組合せ）の別の行、組合せの行（系の値）
        let rows = (self.rows.iter().filter(|_| pickable))
            .filter_map(|r| match r {
                Row::It(r) => picks::row_key(c, it, r)
                    .filter(|k| !k.is_empty())
                    .map(|k| (r.label(c), k)),
                Row::More => None,
            })
            .collect();
        Some(CellMenu {
            sheet: self,
            row,
            it,
            state: n,
            can_clear: c.own(it, n) && pick.is_none(),
            pickable,
            pick,
            rows,
        })
    }

    /// 行 it の状態 st の値を決めているソルブ・ピックアップと、その値。ソルブは文書のものなので、どの状態でも決めている
    /// （状態が自分のソルブを持つときは、今の状態のほかは分からない）が、値が分かるのは今の系の状態だけ（ほかは None）
    fn solved(&self, it: &Item, st: Option<&str>) -> Option<(Solved, Option<Val>)> {
        let s = (self.src.row_now)(it).solved?;
        let c = self.r();
        let active = c.active();
        if active.as_deref() == st {
            let v = s.value.clone();
            return Some((s, Some(v)));
        }
        let same = !c.own_solves(st) && !c.own_solves(active.as_deref());
        same.then_some((s, None))
    }

    /// 消す行 gone のうち、残る行がピックアップの元にしているものと、その残る行
    fn picked_from(&self, gone: &[&Item]) -> Option<(Item, Item)> {
        let c = self.r();
        let states = c.states();
        let left = self.rows.iter().filter_map(|r| match r {
            Row::It(it) if !gone.contains(&it) => Some(it),
            _ => None,
        });
        left.flat_map(|it| states.iter().map(move |n| (it, n)))
            .find_map(|(it, n)| {
                let m = c.pick(it, n).filter(|m| !m.row.is_empty())?;
                let (owner, _) = picks::key_of(it);
                let src = picks::src_item(owner.as_deref(), &m)?;
                gone.contains(&&src).then(|| (src, it.clone()))
            })
    }

    /// 行 it の値 v を、文書の符号と表の符号（今の系の行の符号）の間で直す（どちらの向きも同じ）
    fn turn(&self, it: &Item, v: Val) -> Val {
        match v {
            Val::Num(x) if x.is_finite() => Val::Num(x * self.sign(it) + 0.0),
            v => v,
        }
    }

    fn sign(&self, it: &Item) -> f64 {
        match it {
            Item::Face(f) => (self.src.sign)(f),
            _ => 1.0,
        }
    }

    /// 行 it のピックアップの倍率とオフセットを、文書の符号と表の符号の間で直す（どちらの向きも同じ。元の行と符号が
    /// 違えば倍率の符号も変わる）
    fn turn_pick(&self, it: &Item, mut m: McPick) -> McPick {
        let (owner, _) = picks::key_of(it);
        let to = self.sign(it);
        let from = picks::src_item(owner.as_deref(), &m).map_or(to, |r| self.sign(&r));
        m.scale = m.scale * to * from + 0.0;
        m.offset = m.offset * to + 0.0;
        m
    }

    fn cx(&self) -> Cx<'_> {
        Cx {
            now: self.src.now,
            cache: self.cache,
        }
    }
    fn col(&self, k: usize) -> Option<&Option<String>> {
        k.checked_sub(1).and_then(|i| self.cols.get(i))
    }
    fn act(&self, a: Act) {
        self.acts.borrow_mut().push(a);
    }
    /// 行 it の型番の候補（カメラの行はカタログのカメラ、光源の行は光源。ほかの行は空）
    fn choices(&self, it: &Item) -> Vec<PartChoice> {
        match it {
            Item::Sensor(_) => (self.parts)(true),
            Item::Source(_) => (self.parts)(false),
            _ => Vec::new(),
        }
    }
    /// 絞りの面の候補（表示の名前・値）
    fn stop_items(&self, base: bool) -> Vec<(String, Option<(Id, usize)>)> {
        let mut v = Vec::new();
        // 先頭に自動で置く絞りは基本だけ（状態から指せるブロックが無い）
        if base {
            v.push((stop_label(self.r(), &None), None));
        }
        for f in self.src.stops {
            let x = Some(f.clone());
            v.push((stop_label(self.r(), &x), x));
        }
        v
    }
    /// [`Self::addable`] に OpticStudio の演算子（[`Item::zmx_op`]、無ければ空）を添えたもの
    pub fn addable_ops(&self) -> Vec<(String, String, Option<Item>)> {
        self.addable()
            .into_iter()
            .map(|(l, it)| {
                let op = it
                    .as_ref()
                    .and_then(|it| it.zmx_op(self.src.surf_no))
                    .unwrap_or_default();
                (l, op, it)
            })
            .collect()
    }
    /// 最後の空の行に書いて足せる行（表示の名前, 行。None はコメントの行）。表にある行は除く。
    /// 「+ 行」の欄（[`add`]）と同じ（面は今の系から読めた面）
    pub fn addable(&self) -> Vec<(String, Option<Item>)> {
        let c = self.r();
        let mut v = vec![(tr("Comment row").to_string(), None)];
        let mut push = |it: Item| {
            if !self.rows.contains(&Row::It(it.clone())) {
                v.push((it.label(c), Some(it)));
            }
        };
        for q in SysQ::all(c) {
            push(Item::Sys(q));
        }
        push(Item::Stop);
        for (id, _, rows) in add::elem_rows(c, self.src.refused) {
            rows.into_iter().for_each(|(it, _)| push(it));
            if c.locked(&id) {
                continue;
            }
            let Source {
                now,
                surf_no,
                sign,
                refused,
                ..
            } = self.src;
            let faces = (0..add::faces(c, &id, now, sign).len())
                .flat_map(|i| add::face_rows_of(&id, i, surf_no, refused));
            let cbs = (0..add::cb_count(c, &id, now)).flat_map(|i| add::cb_rows_of(&id, i));
            faces.chain(cbs).for_each(|(f, _)| push(Item::Face(f)));
        }
        let rest = add::group_rows(c).into_iter().chain(add::part_rows(c));
        rest.for_each(|(it, _)| push(it));
        // 同じ名前の要素があると名前が重なるので、2 つ目からは (2)・(3)… を付けて見分ける
        let mut seen: HashMap<String, usize> = HashMap::new();
        for (l, _) in &mut v {
            let k = seen.entry(l.clone()).or_default();
            *k += 1;
            if *k > 1 {
                *l = format!("{l} ({k})");
            }
        }
        v
    }
}

/// 打った文字を、今の値と同じ種類の値に
fn parse_as(
    old: &Val,
    t: &str,
    what: &str,
    stops: &[(String, Option<(Id, usize)>)],
    parts: &[PartChoice],
) -> Result<Val, String> {
    let num = |t: &str| -> Result<f64, String> {
        // 平面の曲率半径などは inf と出るので、打つ・貼り戻すのも受ける
        match t.trim().to_ascii_lowercase().as_str() {
            "inf" | "+inf" | "∞" | "infinity" => return Ok(f64::INFINITY),
            "-inf" | "-∞" | "-infinity" => return Ok(f64::NEG_INFINITY),
            _ => {}
        }
        lensbench_gui_base::num::parse_num(t, what)?
            .ok_or_else(|| trf("Enter a value for {}", &[&what]))
    };
    Ok(match old {
        Val::Bool(_) => match t.to_ascii_lowercase().as_str() {
            "true" | "1" => Val::Bool(true),
            "false" | "0" => Val::Bool(false),
            _ => return Err(trf("{} is not one of {}", &[&t, &"true, false"])),
        },
        Val::Num(_) => Val::Num(num(t)?),
        Val::Int(_) => {
            let x = num(t)?;
            if x < 0.0 || x.fract() != 0.0 {
                return Err(trf("{} must be a whole number 0 or more", &[&what]));
            }
            Val::Int(x as usize)
        }
        Val::Text(_) => Val::Text(t.to_string()),
        Val::Choice(_, keys) => match keys.iter().position(|k| *k == t) {
            Some(k) => Val::Choice(k, keys),
            None => return Err(trf("{} is not one of {}", &[&t, &keys.join(", ")])),
        },
        Val::Stop(_) => match stops.iter().find(|(l, _)| l == t) {
            Some((_, at)) => Val::Stop(at.clone()),
            None => return Err(trf("No surface {}", &[&t])),
        },
        // 品はカタログにあるものだけ（メーカーと型番、大文字小文字は問わない）
        Val::Part(_) => match parts.iter().find(|p| p.part.name().eq_ignore_ascii_case(t)) {
            Some(p) => Val::Part(Some(p.part.clone())),
            None => return Err(trf("{} is not in the catalogs", &[&t])),
        },
        // 読めない値も打ち込めば値になる（数・true/false・文字）
        Val::Unknown => match (t.parse::<f64>(), t) {
            (Ok(x), _) => Val::Num(x),
            (_, "true") => Val::Bool(true),
            (_, "false") => Val::Bool(false),
            _ => Val::Text(t.to_string()),
        },
    })
}

/// 行が受け付けない値の理由（受け付けない値を黙って捨てない）
pub fn check(it: &Item, v: &Val, what: &str) -> Result<(), String> {
    let range = |lo: f64, hi: f64| {
        trf(
            "{} must be from {} to {}",
            &[
                &what,
                &lensbench_core::text::fmt_num(lo),
                &lensbench_core::text::fmt_num(hi),
            ],
        )
    };
    match (it, v) {
        // 無限大は面の曲率半径（平面）だけ
        (it, Val::Num(x)) if x.is_infinite() && !matches!(it, Item::Face(f) if f.field == "r") => {
            Err(trf("{} must be finite", &[&what]))
        }
        (Item::Sys(SysQ::Wave(_)), Val::Num(x)) if !(0.1..=30.0).contains(x) => {
            Err(range(0.1, 30.0))
        }
        (Item::Sys(SysQ::Temperature), Val::Num(x)) if *x < super::ABS_ZERO => {
            Err(trf("{} must be {} or more", &[&what, &super::ABS_ZERO]))
        }
        (Item::Sys(SysQ::WaveW(_) | SysQ::FieldW(_) | SysQ::Pressure), Val::Num(x)) if *x < 0.0 => {
            Err(trf("{} must be 0 or more", &[&what]))
        }
        (Item::Sys(SysQ::ApValue), Val::Num(x)) if *x <= 0.0 => {
            Err(trf("{} must be more than 0", &[&what]))
        }
        (Item::Sys(SysQ::ObjDist), Val::Text(t)) => {
            let t = t.trim();
            if t.is_empty() || t.eq_ignore_ascii_case("inf") || t == "∞" || t.parse::<f64>().is_ok()
            {
                Ok(())
            } else {
                Err(trf("Value of {} is not a number: {}", &[&what, &t]))
            }
        }
        (Item::Config(_), Val::Int(0)) => Err(trf("{} must be more than 0", &[&what])),
        _ => Ok(()),
    }
}

impl McSheet<'_> {
    /// セル (row, col) に text を書くときの（状態, 値）。値が None なら状態の値を消して基本の値に戻す
    fn read_cell(
        &self,
        row: usize,
        col: usize,
        text: &str,
    ) -> Result<(Option<String>, Option<Val>), String> {
        let (Row::It(it), Some(st)) = (&self.rows[row], self.col(col)) else {
            return Err(String::new());
        };
        let t = text.trim();
        if t.is_empty() {
            return match st {
                Some(_) => Ok((st.clone(), None)),
                None => Err(trf("Enter a value for {}", &[&it.label(self.r())])),
            };
        }
        let old = it
            .shown(self.r(), st.as_deref(), &self.cx())
            .unwrap_or(Val::Unknown);
        let what = it.label(self.r());
        let v = parse_as(
            &old,
            t,
            &what,
            &self.stop_items(st.is_none()),
            &self.choices(it),
        )?;
        check(it, &v, &what)?;
        let v = self.turn(it, v);
        if matches!(v, Val::Num(x) if x < 0.0) && (self.src.row_now)(it).glass {
            return Err(lensbench_docedit::face_edit::negative_glass());
        }
        Ok((st.clone(), Some(v)))
    }
}

impl Sheet for McSheet<'_> {
    fn rows(&self) -> usize {
        self.rows.len()
    }
    fn cols(&self) -> usize {
        self.cols.len() + 1
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        match self.col(col) {
            None => tr("Value").into(),
            Some(st) => {
                let name = st.clone().unwrap_or_else(|| tr("Base").to_string());
                if self.r().active() == *st {
                    format!("▶ {name}")
                } else {
                    name
                }
            }
        }
    }
    fn col_name(&self, col: usize) -> String {
        match self.col(col) {
            None => tr("Value").into(),
            Some(st) => st.clone().unwrap_or_else(|| tr("Base").to_string()),
        }
    }
    fn key_col(&self) -> Option<usize> {
        Some(0)
    }
    fn header_tip(&self, col: usize, _cur: Option<usize>) -> String {
        match self.col(col) {
            Some(Some(n)) => trf(
                "Double-click to make {} the current state; right-click to copy, insert, move, rename or delete",
                &[n],
            ),
            Some(None) => tr("Double-click to show the base values (no state)").into(),
            None => String::new(),
        }
    }
    /// 今の状態の列を、条件の帯の状態と同じ色に
    fn col_active(&self, col: usize) -> bool {
        self.col(col).is_some_and(|n| n == &self.r().active())
    }
    fn lit(&self, row: usize) -> bool {
        matches!(&self.rows[row], Row::It(it) if it.is_of(self.r(), self.src.sel))
    }
    fn width(&self, col: usize) -> f32 {
        if col == 0 {
            170.0
        } else {
            90.0
        }
    }
    fn step(&self, row: usize, col: usize) -> Step {
        match (&self.rows[row], self.cell(row, col).kind) {
            (Row::It(it), Kind::Num { int: false }) => it.step(),
            (_, kind) => Step::of(matches!(kind, Kind::Num { int: true })),
        }
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let ro = || Some(String::new());
        let it = match &self.rows[row] {
            Row::More => {
                return match self.col(col) {
                    None => Cell::text(tr("Other system settings")).ro(ro()),
                    Some(st) => {
                        let own = st.as_ref().is_some_and(|n| self.r().has_more(n));
                        Cell::text(if own { tr("changed") } else { "—" }).ro(ro())
                    }
                };
            }
            Row::It(it) => it,
        };
        let Some(st) = self.col(col) else {
            return Cell::text(it.label(self.r())).ro(ro());
        };
        let st = st.as_deref();
        let cx = self.cx();
        let Some(v) = it.shown(self.r(), st, &cx) else {
            return Cell::empty();
        };
        let v = self.turn(it, v);
        let own = st.is_some_and(|n| self.r().own(it, n));
        if let Some((s, now)) = self.solved(it, st) {
            let now = now.map_or_else(|| "—".into(), |v| val_text(self.r(), &v));
            let why = trf(
                "{} decides this value, so the value written here ({}) is not used. To use it, remove it in the Lens Data table (right-click the cell)",
                &[&s.what, &val_text(self.r(), &v)],
            );
            let cell = Cell::text(format!("{now} {}", s.mark));
            return cell.mark(own).ro(Some(why));
        }
        if let Some(m) = st.and_then(|n| self.r().pick(it, n)) {
            let m = self.turn_pick(it, m);
            let mut from = if m.from.is_empty() {
                tr("Base").to_string()
            } else {
                m.from.clone()
            };
            let (owner, _) = picks::key_of(it);
            if let Some(r) = (!m.row.is_empty())
                .then(|| picks::src_item(owner.as_deref(), &m))
                .flatten()
            {
                from = format!("{from} {}", r.label(self.r()));
            }
            let why = trf(
                "Pickup: {} × {} + {}",
                &[
                    &from,
                    &lensbench_core::text::fmt_num(m.scale),
                    &lensbench_core::text::fmt_num(m.offset),
                ],
            );
            return Cell::text(format!("{} P", val_text(self.r(), &v))).ro(Some(why));
        }
        let locked = it
            .locked(self.r())
            .then(|| tr("The contents of the element are locked").to_string());
        let cell = match &v {
            Val::Bool(b) => Cell::boolean(*b),
            Val::Num(x) => Cell::value(*x),
            Val::Int(k) => Cell::int(k.to_string()),
            // 物体までの距離（数か inf）は、見せる字だけ短く
            Val::Text(t) => match t.parse::<f64>() {
                Ok(x) if *it == Item::Sys(SysQ::ObjDist) && x.is_finite() => {
                    Cell::text(t.clone()).shown(lensbench_core::text::fmt_num(x))
                }
                _ => Cell::text(t.clone()),
            },
            Val::Choice(k, keys) => Cell::list(
                keys.get(*k).copied().unwrap_or_default(),
                keys.iter()
                    .map(|k| (k.to_string(), String::new()))
                    .collect(),
                false,
            ),
            Val::Stop(at) => Cell::list(
                stop_label(self.r(), at),
                self.stop_items(st.is_none())
                    .into_iter()
                    .map(|(l, _)| (l, String::new()))
                    .collect(),
                false,
            ),
            Val::Part(p) => {
                // QE の無いカメラ・幅の無い光源は印を候補の説明と升の説明に
                let all = self.choices(it);
                let limit = p.as_ref().and_then(|p| {
                    all.iter()
                        .find(|x| x.part.is(p))
                        .filter(|x| !x.limit.is_empty())
                });
                let cell = Cell::list(
                    part_text(p.as_ref()),
                    all.iter()
                        .map(|x| (x.part.name(), x.limit.to_string()))
                        .collect(),
                    false,
                );
                match limit {
                    Some(x) => cell.tip(x.limit),
                    None => cell,
                }
            }
            Val::Unknown => Cell::text("").hint("—").tip(tr(
                "The base value is read from the built system; select Base once to read it",
            )),
        };
        let cell = match it.out_of_range(self.r(), self.src.ranges, &v) {
            Some(why) => cell.warn(why),
            None => cell,
        };
        cell.mark(own).ro(locked)
    }
    fn check(&self, row: usize, col: usize, text: &str) -> Result<String, String> {
        match self.read_cell(row, col, text) {
            Ok(_) => Ok(text.trim().to_string()),
            Err(e) if e.is_empty() => Err(tr("This cell cannot be changed").into()),
            Err(e) => Err(e),
        }
    }
    fn set(&mut self, row: usize, col: usize, text: &str) -> Result<(), String> {
        let (st, v) = self.read_cell(row, col, text)?;
        // 状態の列を空にすると基本の値に戻す
        self.act(match (st, v) {
            (Some(n), None) => Act::Clear(row, n),
            (st, Some(v)) => Act::Set(row, st, v),
            (None, None) => return Err(String::new()),
        });
        Ok(())
    }
    fn can_insert(&self) -> bool {
        false
    }
    fn rows_editable(&self) -> bool {
        true
    }
    fn remove(&mut self, rows: RangeInclusive<usize>) -> Result<(), String> {
        let gone: Vec<&Item> = (rows.clone())
            .filter_map(|i| match self.rows.get(i)? {
                Row::It(it) => Some(it),
                Row::More => None,
            })
            .collect();
        if gone.is_empty() {
            return Err(tr(
                "This row only shows that states change other settings, so it cannot be deleted",
            )
            .into());
        }
        // 残る行のピックアップの元を消すと、その行の値が黙って変わる
        if let Some((it, by)) = self.picked_from(&gone) {
            let c = self.r();
            return Err(trf(
                "{} cannot be deleted: {} picks it up (remove the pickup first, or delete both rows)",
                &[&it.label(c), &by.label(c)],
            ));
        }
        self.act(Act::Remove(rows));
        Ok(())
    }
    fn swap(&mut self, a: usize) -> bool {
        self.act(Act::Swap(a));
        true
    }
    fn can_move_col(&self, col: usize) -> bool {
        matches!(self.col(col), Some(Some(_)))
    }
    fn move_col(&mut self, from: usize, to: usize) -> bool {
        match (self.col(from), self.col(to)) {
            (Some(Some(n)), Some(Some(_))) => {
                let d = to as isize - from as isize;
                self.act(Act::Head(HeadAct::Move(n.clone(), d)));
                true
            }
            _ => false,
        }
    }
    fn new_row(&self, full: bool) -> Option<Cell> {
        // 候補の説明に OpticStudio の演算子（THIC 5 など）を添える（演算子名でも絞り込める）
        let items = if full {
            self.addable_ops()
                .into_iter()
                .map(|(l, op, _)| (l, op))
                .collect()
        } else {
            Vec::new()
        };
        Some(Cell::list("", items, false))
    }
    fn add_row(&mut self, text: &str) -> Result<(), String> {
        let t = text.trim();
        let all = self.addable_ops();
        // 名前の完全一致、無ければ演算子と番号の一致（大小を問わない。THIC 5 など）
        let hit = all.iter().position(|(l, _, _)| l == t).or_else(|| {
            let mut m = all
                .iter()
                .enumerate()
                .filter(|(_, (_, op, _))| !op.is_empty() && op.eq_ignore_ascii_case(t));
            match (m.next(), m.next()) {
                (Some((k, _)), None) => Some(k),
                // 座標ブレークで終わる面の並びでは、後の空気と最後の面の厚さが同じ THIC j になる: 空気の行にする
                (Some(x), Some(y)) => {
                    let mut all_hits = vec![x, y];
                    all_hits.extend(m);
                    let air: Vec<usize> = all_hits
                        .iter()
                        .filter(|(_, (_, _, it))| matches!(it, Some(Item::Air(_))))
                        .map(|(k, _)| *k)
                        .collect();
                    match air.as_slice() {
                        [k] => Some(*k),
                        _ => None,
                    }
                }
                _ => None,
            }
        });
        match hit.map(|k| all[k].2.clone()) {
            Some(it) => {
                self.act(Act::Add(it));
                Ok(())
            }
            None => Err(trf("No row {}", &[&t])),
        }
    }
}

/// 状態の値のセルの右クリックの項目
pub struct CellMenu<'a> {
    sheet: &'a McSheet<'a>,
    row: usize,
    it: &'a Item,
    state: &'a str,
    /// 基本の値に戻せるか
    pub can_clear: bool,
    /// ピックアップにできる行か
    pub pickable: bool,
    /// 今のピックアップ
    pub pick: Option<McPick>,
    /// 元にできる別の行（表示の名前・行の名前）
    pub rows: Vec<(String, String)>,
}

impl CellMenu<'_> {
    /// 行 row（空は同じ行）の元にできる状態（None は基本）と、今のピックアップの元か。輪になる元（自分自身・
    /// 自分からピックアップしている値）は出さない
    pub fn sources(&self, row: &str) -> Vec<(Option<&str>, bool)> {
        let (owner, _) = picks::key_of(self.it);
        let src = if row.is_empty() {
            Some(self.it.clone())
        } else {
            picks::row_item(owner.as_deref(), row)
        };
        let Some(src) = src else {
            return Vec::new();
        };
        let c = self.sheet.r();
        (self.sheet.cols.iter())
            .map(Option::as_deref)
            .filter(|col| !picks::would_loop(c, self.it, self.state, &src, col.unwrap_or("")))
            .map(|col| {
                let on = (self.pick.as_ref())
                    .is_some_and(|m| m.from == col.unwrap_or("") && m.row == row);
                (col, on)
            })
            .collect()
    }

    /// 基本の値に戻す
    pub fn clear(&self) {
        self.sheet.act(Act::Clear(self.row, self.state.to_string()));
    }

    /// 行 row（空は同じ行）の状態 from（None は基本）からのピックアップにする（倍率とオフセットは今のまま）
    pub fn pick_from(&self, row: &str, from: Option<&str>) {
        let (scale, offset) = (self.pick.as_ref()).map_or((1.0, 0.0), |m| (m.scale, m.offset));
        let src = picks::Src {
            from: from.unwrap_or_default().to_string(),
            row: row.to_string(),
        };
        self.put(Some((src, scale, offset)));
    }

    /// 今のピックアップの倍率とオフセットを変える
    pub fn scale(&self, scale: f64, offset: f64) {
        if let Some(m) = &self.pick {
            let src = picks::Src {
                from: m.from.clone(),
                row: m.row.clone(),
            };
            self.put(Some((src, scale, offset)));
        }
    }

    /// ピックアップをやめる
    pub fn unpick(&self) {
        self.put(None);
    }

    /// a は表の符号
    fn put(&self, a: PickAct) {
        let a = a.map(|(src, scale, offset)| {
            let m = McPick {
                key: picks::key_of(self.it).1,
                to: self.state.to_string(),
                from: src.from.clone(),
                row: src.row.clone(),
                scale,
                offset,
            };
            let m = self.sheet.turn_pick(self.it, m);
            (src, m.scale, m.offset)
        });
        (self.sheet).act(Act::Pick(self.row, self.state.to_string(), a));
    }
}

impl Item {
    /// OpticStudio のマルチコンフィグの演算子と番号（`WAVE 1`・`THIC 5`・`PRAM 7 2`）。.zmx に書き出すときの演算子
    /// （lensbench-formats の zmx_write の config_op）と同じ。面の番号は系の通しの面番号。対応の無い行・面番号の
    /// 分からない行は None
    pub fn zmx_op(&self, surf_no: SurfNo) -> Option<String> {
        let n1 = |i: usize| i + 1;
        Some(match self {
            Item::Sys(q) => match *q {
                SysQ::Wave(i) => format!("WAVE {}", n1(i)),
                SysQ::WaveW(i) => format!("WLWT {}", n1(i)),
                SysQ::Primary => "PRWV".into(),
                SysQ::ApType => "SATP".into(),
                SysQ::ApValue => "APER".into(),
                SysQ::FieldType => "FLTP".into(),
                SysQ::FieldX(i) => format!("XFIE {}", n1(i)),
                SysQ::FieldY(i) => format!("YFIE {}", n1(i)),
                SysQ::FieldW(i) => format!("FLWT {}", n1(i)),
                SysQ::ObjDist => "THIC 0".into(),
                SysQ::Temperature => "TEMP".into(),
                SysQ::Pressure => "PRES".into(),
                SysQ::Telecentric | SysQ::AdjustIndex => return None,
            },
            Item::Stop => "STPS".into(),
            Item::Face(f) => {
                let (cb, field) = match f.field.strip_prefix(CB_FIELD) {
                    Some(k) => (true, k),
                    None => (false, f.field.as_str()),
                };
                let j = surf_no(&f.id, f.surf, cb)?;
                match (cb, field, f.idx) {
                    (true, "cb", Some(k)) if k < PLACE.len() => format!("PRAM {j} {}", k + 1),
                    (true, "ignore", _) | (false, "ignore", _) => format!("IGNR {j}"),
                    (false, "r", _) => format!("CRVT {j}"),
                    (false, "t", _) => format!("THIC {j}"),
                    (false, "k", _) => format!("CONN {j}"),
                    (false, "asph", Some(i)) => format!("PRAM {j} {}", i + 1),
                    (false, "semi", _) => format!("SDIA {j}"),
                    (false, "material", _) => format!("GLSS {j}"),
                    (false, "nd", _) => format!("MIND {j}"),
                    (false, "vd", _) => format!("MABB {j}"),
                    (false, "dpgf", _) => format!("MDPG {j}"),
                    (false, "coating", _) => format!("COTN {j}"),
                    (false, "aperture", _) => format!("APMX {j}"),
                    _ => return None,
                }
            }
            // 要素の後の空気は要素の最後の面の厚さ
            Item::Air(l) => {
                let last = (0..999)
                    .take_while(|&i| surf_no(l, i, false).is_some())
                    .last()?;
                format!("THIC {}", surf_no(l, last, false)?)
            }
            _ => return None,
        })
    }
}
