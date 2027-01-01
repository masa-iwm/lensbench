//! 組合せの系の面の値の変更を、組合せの要素に当てる（GUI の面の表の編集と、serve の `set`・`edit` で同じ当て方）。
//!
//! 系の面の番号から要素と要素の面を引くのに、組んだ系の面の表の要るところ（[`FaceAt`]）と、要素のブロックの面の範囲
//! （serve の `blocks`）を使う。

use crate::elem::ElemKind;
use crate::i18n::tr;
use lensbench_project::turn_edits::Coefs;
use lensbench_project::{Block, Project};
use serde_json::{Map, Value};

/// 組んだ系の面の表の 1 行のうち、要素への当て方に要るところ
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FaceAt {
    /// 座標ブレーク
    pub cb: bool,
    /// 絞り
    pub stop: bool,
    /// 次の面までの厚さ（鏡の後は負）
    pub t: f64,
    /// 鏡の面
    pub mirror: bool,
    /// 後ろの厚さがガラスの厚み（ガラスに入る面と出る面の間。[`FaceMap::write_of`] で負を断る）
    pub glass: bool,
    /// `asph` の並びの読み方（面の種類から）
    pub coefs: Coefs,
}

/// 負のガラスの厚みを断る文
pub fn negative_glass() -> String {
    tr("The thickness of a glass must be 0 or more").into()
}

/// 位置が前の空気によらない要素（合流・プリズムの 2 回目の通り・大域の座標に置いた BS）の id
fn placed_ids<'p>(blocks: &'p [Block], out: &mut std::collections::HashSet<&'p str>) {
    for b in blocks {
        match b {
            Block::Join { .. } | Block::Pass { .. } => {
                out.insert(b.id());
            }
            Block::Group { blocks, .. } => placed_ids(blocks, out),
            Block::Splitter { spec, .. } => {
                if spec.at.is_some() {
                    out.insert(b.id());
                }
                for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    placed_ids(l, out);
                }
            }
            _ => {}
        }
    }
}

/// 系の面 j の値 key と、要素（ブロックを光が進む向き）の値の符号の比（±1）: j の前の鏡の数が奇数なら曲率・非球面の
/// 係数の符号、鏡の面の後と合わせて奇数なら厚さの符号が逆（[`lensbench_project::surface_edit::signs_at`] と同じ）。
/// idx は並びの値の 1 つ（`asph` は、面の並びの読み方 coefs で項ごとに決まる。並びの全部は [`block_signed`]）。mirror は系の
/// 面が鏡か
pub fn block_sign(
    j: usize,
    (key, idx): (&str, Option<usize>),
    coefs: Coefs,
    mirror: impl Fn(usize) -> bool,
) -> f64 {
    let odd = match key {
        "r" | "c" | "cx" | "bic_cx" | "asph" | "zern_coef" | "xy_coef" => {
            (0..j).filter(|&i| mirror(i)).count() % 2 == 1
        }
        "t" => (0..=j).filter(|&i| mirror(i)).count() % 2 == 1,
        _ => false,
    };
    let s = if odd { -1.0 } else { 1.0 };
    match key {
        "asph" => coefs.asph_sign(idx, s),
        _ => s,
    }
}

/// 系の面 j の値 key（並びは全部）に、[`block_sign`] の符号を掛ける
pub fn block_signed(
    j: usize,
    key: &str,
    v: Value,
    coefs: Coefs,
    mirror: impl Fn(usize) -> bool,
) -> Value {
    let s = block_sign(j, (key, None), coefs, mirror);
    match v {
        Value::Array(a) if key == "asph" => (a.into_iter().enumerate())
            .map(|(i, x)| with_sign(x, coefs.asph_sign(Some(i), s)))
            .collect(),
        v => with_sign(v, s),
    }
}

/// 値（並びは中の数も）に符号 s（[`block_sign`]）を掛ける。0 は 0 のまま（-0 にしない）
pub fn with_sign(v: Value, s: f64) -> Value {
    if s == 1.0 {
        return v;
    }
    let turn = |x: Value| match x.as_f64() {
        Some(f) => serde_json::json!(f * s + 0.0),
        None => x,
    };
    match v {
        Value::Array(a) => Value::Array(a.into_iter().map(turn).collect()),
        v => turn(v),
    }
}

/// 今 now の間隔（うち空気のブロックが air）を t にするときの空気の値。ほかの分（群の移動など）は残すので、空気だけ負に
/// なることもある
pub fn air_part(t: f64, now: f64, air: f64) -> f64 {
    let other = now - air;
    if other.abs() <= 1e-9 {
        return t;
    }
    // 引き算の丸めの端を文書に残さない
    crate::doc_view::clean(t - other)
}

impl FaceMap {
    /// 系の面 j の値を、要素（ブロックを光が進む向き）の値に（[`block_sign`]）
    pub fn block_value(&self, j: usize, key: &str, v: Value) -> Value {
        let mirror = |i: usize| self.rows.get(i).is_some_and(|r| r.mirror);
        if key == crate::face_items::FIGURE {
            // 係数と格子の値だけが光の向きで符号の変わる値。読めない値はそのまま（当てるときに断る）
            let s = block_sign(j, ("zern_coef", None), Coefs::Power, mirror);
            return lensbench_project::surface_edit::figure_signed(&v, s).unwrap_or(v);
        }
        let coefs = self.rows.get(j).map_or(Coefs::Power, |r| r.coefs);
        block_signed(j, key, v, coefs, mirror)
    }
}

/// 組んだ系の面と組合せの要素の対応
#[derive(Debug, Clone, Default)]
pub struct FaceMap {
    pub rows: Vec<FaceAt>,
    /// 経路に沿った要素ごとの往路の面の範囲（lensbench-draw の `blocks::spans_in`）
    pub spans: Vec<Option<[usize; 2]>>,
    /// 要素のブロックの id
    pub ids: Vec<String>,
    /// serve の `blocks` の往路・復路の範囲
    pub fwd: Vec<(String, Vec<[usize; 2]>)>,
    pub back: Vec<(String, Vec<[usize; 2]>)>,
    /// 光束の `turn` で折り返しながらたどった面: [系の面, 要素の面の番号]（同じく `block_turned`）
    pub turned: Vec<(String, Vec<[usize; 2]>)>,
    /// 傾けた・偏心した群の最後の要素 k と、群の後の間隔を持つ座標ブレークの行（[`FaceMap::with_doc`]）
    pub tails: Vec<(usize, usize)>,
    /// 後の間隔が次の要素の位置（合流先・プリズムの 2 回目・大域の座標に置いた BS）で決まり、空気が効かない要素
    pub placed: Vec<usize>,
}

impl FaceMap {
    /// 経路に沿った要素ごとの、今の系の面の数（座標ブレークを除く）
    pub fn counts(&self) -> Vec<usize> {
        let count = |s: &Option<[usize; 2]>| match s {
            Some([a, b]) => (*a..=*b)
                .filter(|&j| self.rows.get(j).is_some_and(|r| !r.cb))
                .count(),
            None => 0,
        };
        self.spans.iter().map(count).collect()
    }

    /// 文書 p から [`FaceMap::tails`]・[`FaceMap::placed`] を求めて入れる
    pub fn with_doc(mut self, p: &Project) -> FaceMap {
        self.tails = self.tails_of(p);
        let mut at = std::collections::HashSet::new();
        placed_ids(&p.blocks, &mut at);
        if !at.is_empty() {
            self.placed = (1..self.ids.len())
                .filter(|&k| at.contains(self.ids[k].as_str()))
                .map(|k| k - 1)
                .collect();
        }
        self
    }

    /// 傾けた・偏心した要素と群の面の範囲（戻しの座標ブレークで終わる範囲）
    pub fn moved_ranges(&self) -> impl Iterator<Item = [usize; 2]> + '_ {
        let runs = self.fwd.iter().flat_map(|(_, runs)| runs);
        runs.copied()
            .filter(|r| self.rows.get(r[1]).is_some_and(|x| x.cb))
    }

    /// 当て先 w の厚さが、傾けた・偏心した要素か群の中の長さか。中の長さを変えると、後ろの座標の行の間隔のうち空気の
    /// ほかの分（傾けた軸に沿った長さと、元の軸に沿った長さの差）が変わる
    pub fn inside_moved(&self, w: &FaceWrite) -> bool {
        let (k, gap) = match w {
            FaceWrite::Face { k, key, .. } if key == "t" => (*k, false),
            FaceWrite::Gap { k, .. } | FaceWrite::BackGap { k, .. } => (*k, true),
            _ => return false,
        };
        let Some([a, b]) = self.spans.get(k).copied().flatten() else {
            return false;
        };
        let cb = |j: usize| self.rows.get(j).is_some_and(|r| r.cb);
        // 間隔は、範囲の中に後の要素があるときだけ
        self.moved_ranges()
            .any(|r| r[0] <= a && b <= r[1] && (!gap || !(b + 1..=r[1]).all(cb)))
    }

    /// 要素 k の後の間隔を変えられない理由（[`FaceMap::placed`]）
    pub fn placed_after(&self, k: usize) -> Option<&'static str> {
        (self.placed.contains(&k)).then(|| {
            tr("The position of the next element sets this spacing, so it can't be changed here")
        })
    }

    /// [`FaceMap::tails`] を文書 p から求める: 要素の後の空気が群の後ろの空気で、群の範囲が
    /// 要素の後に座標ブレークだけを足して終わるもの
    fn tails_of(&self, p: &Project) -> Vec<(usize, usize)> {
        let cb = |j: usize| self.rows.get(j).is_some_and(|r| r.cb);
        let mut out: Vec<(usize, usize)> = Vec::new();
        for (name, runs) in &self.fwd {
            for r in runs.iter().filter(|r| cb(r[1])) {
                let k = self.spans.iter().position(|s| {
                    s.is_some_and(|s| r[0] <= s[0] && s[1] < r[1] && (s[1] + 1..=r[1]).all(cb))
                });
                let after = k.and_then(|k| {
                    let (_, at) = crate::doc_edit::air_after(&p.blocks, self.ids.get(k)?)?;
                    (at == name).then_some(k)
                });
                out.extend(after.map(|k| (k, r[1])));
            }
        }
        out
    }

    /// 面 j の後の間隔が、後ろの座標ブレークの行にある理由（傾けた・偏心した要素の最後の面と、傾けた・偏心した群の最後の
    /// 要素。その面の厚さは 0。面の並びが自分で持つ座標ブレークの前の面は、自分の厚さを変えられる）
    pub fn behind_cb(&self, j: usize, field: &str) -> Option<&'static str> {
        if field != "t"
            || self.rows.get(j).is_none_or(|r| r.t != 0.0)
            || !self.rows.get(j + 1).is_some_and(|r| r.cb)
        {
            return None;
        }
        // 要素・群（インポートの中の群も）の範囲が、面 j の後に座標ブレークだけを足して終わる
        let cb = |i: usize| self.rows.get(i).is_some_and(|r| r.cb);
        let ends = |r: &[usize; 2]| r[0] <= j && j < r[1] && (j + 1..=r[1]).all(cb);
        (self.fwd.iter().any(|(_, r)| r.iter().any(ends)))
            .then(|| tr("The spacing after this surface is on the coordinate row after it"))
    }

    /// 間隔の当て先 writes（[`FaceMap::route`] が面 j の行の厚さで作ったもの）を空気の値にする。行の厚さには空気のほかの分
    /// （要素の最後の面の自分の厚さ・群の移動・外した要素の後の空気・プリズムや BS の入口まで）も入るので、変えた分だけ
    /// 空気を動かす。loaded は面 j の行の厚さが row だった文書（その経路で見た写し）、state はその状態
    pub fn to_air(
        &self,
        j: usize,
        row: f64,
        writes: Vec<FaceWrite>,
        loaded: &Project,
        state: Option<&str>,
    ) -> Result<Vec<FaceWrite>, String> {
        for w in &writes {
            if let FaceWrite::Gap { k, .. } = w {
                if let Some(why) = self.placed_after(*k) {
                    return Err(why.into());
                }
            }
        }
        let row = (self.block_value(j, "t", Value::from(row)).as_f64()).unwrap_or(row);
        (writes.into_iter())
            .map(|mut w| {
                let Some(air) = crate::doc_edit::air_now(loaded, &self.ids, state, &w) else {
                    return Ok(w);
                };
                if let FaceWrite::Gap { t, .. }
                | FaceWrite::BackGap { t, .. }
                | FaceWrite::StopGap(t) = &mut w
                {
                    *t = air_part(*t, row, air);
                }
                Ok(w)
            })
            .collect()
    }

    /// 面 j を含む要素（経路に沿った番号）
    pub fn elem_at(&self, j: usize) -> Option<usize> {
        self.spans
            .iter()
            .position(|s| s.is_some_and(|s| s[0] <= j && j <= s[1]))
    }

    /// 面 j の要素と、要素の面の番号（座標ブレークを除く）
    pub fn face_of(&self, j: usize) -> Option<(usize, usize)> {
        let k = self.elem_at(j)?;
        let a = self.spans[k]?[0];
        if !self.rows.get(j).is_some_and(|r| !r.cb) {
            return None;
        }
        Some((k, self.rel(a, j)))
    }

    /// 面 a から j の前までの、座標ブレークでない面の数
    fn rel(&self, a: usize, j: usize) -> usize {
        (a..j).filter(|&i| !self.rows[i].cb).count()
    }

    /// 面 j が光束の `turn` で折り返しながらたどった面なら、要素の面の番号
    fn turned_face(&self, id: &str, j: usize) -> Option<usize> {
        let (_, v) = self.turned.iter().find(|(n, _)| n == id)?;
        v.iter().find(|x| x[0] == j).map(|x| x[1])
    }

    /// 面 j が光束の折り返す面（鏡として入る玉の面）か。後ろの媒質・間隔は手前のもの
    pub fn is_turn(&self, j: usize) -> bool {
        self.rows.get(j).is_some_and(|r| r.mirror)
            && (self.turned.iter()).any(|(_, v)| v.iter().any(|x| x[0] == j))
    }

    /// 面 j の欄 field を、折り返しのために当てられない理由（復路の最初の面の後ろ・折り返した後の媒質と間隔、光束が中で
    /// 折り返す、面を直接持たない玉の厚さと材料）。kind は経路に沿った要素の種類
    pub fn blocked(
        &self,
        j: usize,
        field: &str,
        kind: &dyn Fn(usize) -> Option<ElemKind>,
    ) -> Option<&'static str> {
        if !BEHIND.contains(&field) {
            return None;
        }
        let p = self.pass_row(j);
        // 要素の後ろへ出る行の厚さは要素の後の空気
        if field == "t" && p.is_some_and(|p| p.exit) {
            return None;
        }
        if self.is_turn(j) || p.is_some_and(|p| p.turned) {
            return Some(tr("After the beam turns back inside an element, change the medium and spacing on the rows before the turn"));
        }
        // 面を直接持たない玉（カタログ・ファイル）は、展開が中の厚さと材料の上書きを受けない
        let k = self.elem_at(j);
        if k.is_some_and(|k| {
            self.turned_face(&self.ids[k], j).is_some() && kind(k) != Some(ElemKind::Lens)
        }) {
            return Some(tr("The thickness and material of this lens can't be changed while the beam turns back inside it (change the lens itself)"));
        }
        p.filter(|p| p.row_for(field).is_none()).map(|_| {
            tr("On the return pass, the medium and spacing after the first surface of an element are those in front of it (change them there)")
        })
    }

    /// 面 j が要素の往路の範囲の外で、同じ要素のブロックを往路でもう一度通る範囲か復路の範囲（範囲の面を往路の逆の順に
    /// 通る）にあれば、同じ面の往路の行。座標ブレークの行・範囲の中の行・どの要素にも無い行は None
    pub fn pass_row(&self, j: usize) -> Option<PassRow> {
        let rows = &self.rows;
        if !rows.get(j).is_some_and(|r| !r.cb)
            || self.spans.iter().flatten().any(|s| s[0] <= j && j <= s[1])
        {
            return None;
        }
        let faces = |r: [usize; 2]| -> Vec<usize> {
            (r[0]..=r[1].min(rows.len().saturating_sub(1)))
                .filter(|&i| !rows[i].cb)
                .collect()
        };
        // 面 j を含む範囲だけを先に選ぶ（面の表は毎フレーム全部の行で引く。要素ごとに全部の範囲を探すと要素の数の 2 乗）
        let near = |v: &[(String, Vec<[usize; 2]>)]| -> Vec<(usize, [usize; 2])> {
            (v.iter().enumerate())
                .flat_map(|(i, (_, r))| r.iter().map(move |r| (i, *r)))
                .filter(|(_, r)| r[0] <= j && j <= r[1])
                .collect()
        };
        let (fwd, back) = (near(&self.fwd), near(&self.back));
        let turned = (self.turned.iter()).any(|(_, v)| v.iter().any(|x| x[0] == j));
        if fwd.is_empty() && back.is_empty() && !turned {
            return None;
        }
        let run = |near: &[(usize, [usize; 2])], v: &[(String, Vec<[usize; 2]>)], id: &str| {
            near.iter().find(|(i, _)| v[*i].0 == id).map(|&(_, r)| r)
        };
        for (k, id) in self.ids.iter().enumerate() {
            let Some(s) = self.spans.get(k).copied().flatten() else {
                continue;
            };
            if id.is_empty() {
                continue;
            }
            // 玉の中で折り返した範囲は玉の途中から始まる・途中で終わるので、面の番号で引く
            if let Some(i) = self.turned_face(id, j) {
                let fwd = run(&fwd, &self.fwd, id).is_some();
                return Some(PassRow {
                    own: *faces(s).get(i)?,
                    prev: None,
                    back: !fwd,
                    turned: true,
                    exit: fwd && !rows[j].mirror && self.turned_face(id, j + 1).is_none(),
                });
            }
            if let Some(r) = run(&fwd, &self.fwd, id) {
                let i = faces(r).iter().position(|&x| x == j)?;
                return Some(PassRow {
                    own: *faces(s).get(i)?,
                    prev: None,
                    back: false,
                    turned: false,
                    exit: false,
                });
            }
            if let Some(r) = run(&back, &self.back, id) {
                let f = faces(r);
                let q = f.iter().position(|&x| x == j)?;
                let i = f.len() - 1 - q;
                let own = faces(s);
                return Some(PassRow {
                    own: *own.get(i)?,
                    prev: i.checked_sub(1).and_then(|p| own.get(p).copied()),
                    back: true,
                    turned: false,
                    exit: false,
                });
            }
        }
        None
    }
}

/// 往路の 2 回目以降・復路の行を、要素の往路の範囲の面の行へ写したもの（[`FaceMap::pass_row`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PassRow {
    /// 同じ面の往路（要素の範囲）の行
    pub own: usize,
    /// 復路の行の後ろの媒質・間隔を持つ往路の行（往路の 1 つ前の面。要素の最初の面なら None）
    pub prev: Option<usize>,
    /// 復路の行
    pub back: bool,
    /// 光束の `turn` で玉の中で折り返した範囲の行（後ろの媒質・間隔は折り返す前の行で変える）
    pub turned: bool,
    /// turned の行のうち、要素の後ろへ出る最後の行（厚さは要素の後の空気）
    pub exit: bool,
}

/// 面の後ろの媒質・間隔の欄
const BEHIND: [&str; 7] = ["t", "material", "dn", "disp", "nd", "vd", "dpgf"];

impl PassRow {
    /// 欄 field を書く往路の行（復路の行の媒質・間隔は 1 つ前の面）。書けなければ None
    pub fn row_for(&self, field: &str) -> Option<usize> {
        if self.turned && BEHIND.contains(&field) {
            None
        } else if self.back && BEHIND.contains(&field) {
            self.prev
        } else {
            Some(self.own)
        }
    }
}

/// [`FaceMap::route`] の結果
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FaceEdit {
    /// 知らせ（往路・復路のほかの通りにも当たる、など）
    pub notes: Vec<String>,
}

/// 面の表の値の変更の当て先（[`FaceMap::route`]。間隔は表の行の厚さで、[`FaceMap::to_air`] で空気の値にする。文書の操作にするのは [`crate::doc_edit::face_ops`]）
#[derive(Debug, Clone, PartialEq)]
pub enum FaceWrite {
    /// 物体面（image でない）・像面の値。row_t は今の系の物体面の厚さ
    End {
        image: bool,
        j: usize,
        row_t: f64,
        fields: Map<String, Value>,
    },
    /// 前の絞りから最初の要素までの間隔
    StopGap(f64),
    /// 経路に沿った要素 k の後の空気（0 以上）
    Gap { k: usize, t: f64 },
    /// 経路に沿った要素 k（分岐した BS）を 2 回目に通った後の空気（口 D の先の頭、0 以上）
    BackGap { k: usize, t: f64 },
    /// 要素 k の面 rel（座標ブレークを除く、系の並びの向き）の値。値はブロックを光が進む向きの符号
    Face {
        k: usize,
        rel: usize,
        key: String,
        value: Value,
    },
    /// ガラスの変更で要素を分け直す（glass が空なら自作の玉の中を空気に）
    Reshape { k: usize, rel: usize, glass: String },
}

/// 材料の名前が鏡（`MIRROR`）か
pub fn is_mirror_name(v: &Value) -> bool {
    v.as_str()
        .is_some_and(|g| g.trim().eq_ignore_ascii_case("MIRROR"))
}

/// ガラスの変更が要素の分け直しになるか（kind は要素 k の種類）: 面の並びにガラスか鏡（`MIRROR`）を入れる・途中を空気にする
/// （ガラスのある面の並びは分けずに媒質だけが変わる。[`crate::reshape::reshape_doc`]）、自作の玉の
/// 最後でない面の後を空気にする、または鏡を空気の面に戻す
pub fn material_reshapes(
    kind: Option<ElemKind>,
    m: &FaceMap,
    k: usize,
    j: usize,
    value: &Value,
) -> bool {
    let air = value.as_str().is_none_or(|g| g.trim().is_empty());
    let last = m.spans[k].is_some_and(|s| s[1] == j);
    match kind {
        Some(ElemKind::Surfaces) => !air || !last,
        Some(ElemKind::Lens) => air && !last,
        // 折り曲げの座標ブレークの行は面ではない
        Some(ElemKind::Mirror) => air && m.rows.get(j).is_some_and(|r| !r.cb),
        _ => false,
    }
}

fn only_air_to_mirror() -> String {
    tr("Only a surface in air can be turned into a mirror with MIRROR. To add a mirror, use Add > Mirror").into()
}

impl FaceMap {
    /// 組んだ系の面 j の値 fields の当て先（往路の 2 回目以降・復路の行は、同じ面の往路の行へ）。solved は面の行と
    /// 値の名前から、ソルブ・ピックアップで決まっていて変えられない理由、kind は経路に沿った要素の種類。当てられ
    /// なければ理由の誤り
    pub fn route(
        &self,
        j: usize,
        mut fields: Map<String, Value>,
        solved: &dyn Fn(usize, &str) -> Option<String>,
        kind: &dyn Fn(usize) -> Option<ElemKind>,
    ) -> Result<(Vec<FaceWrite>, FaceEdit), String> {
        // 種類も一緒に替えるなら、`asph` の並びは新しい種類のもの
        let typ = fields.get("type").and_then(Value::as_str);
        let typed = typ.filter(|_| fields.contains_key("asph")).map(|t| {
            let mut m = self.clone();
            for i in [Some(j), self.pass_row(j).map(|p| p.own)] {
                if let Some(r) = i.and_then(|i| m.rows.get_mut(i)) {
                    r.coefs = Coefs::of_type(t);
                }
            }
            m
        });
        let m = typed.as_ref().unwrap_or(self);
        let mut out = FaceEdit::default();
        // 面のデータの Zernike の項は、項目ごとの値に（係数だけが光の向きで符号の変わる値）
        if let (false, Some(z)) = (m.is_end(j), fields.remove("zern")) {
            for (k, v) in lensbench_project::surface_edit::zern_fields(&z) {
                fields.insert(k.into(), v);
            }
        }
        // バイコーニックの x の向きの断面と XY 多項式も
        for k in ["x", "xy"] {
            if let (false, Some(v)) = (m.is_end(j), fields.remove(k)) {
                fields.extend(lensbench_project::surface_edit::biconic_fields(k, &v)?);
            }
        }
        // 回折の面の溝・位相も
        for k in ["grating", "bin1"] {
            if let (false, Some(v)) = (m.is_end(j), fields.remove(k)) {
                fields.extend(lensbench_project::surface_edit::phase_data_fields(k, &v)?);
            }
        }
        // 物体面・像面はプロジェクトの object・image と物体距離
        if m.is_end(j) {
            if fields.get("material").is_some_and(is_mirror_name) {
                return Err(only_air_to_mirror());
            }
            return Ok((vec![m.end_write(j, fields)], out));
        }
        // 鏡の材料に MIRROR: もう鏡なので変えない
        let own = m.pass_row(j).map_or(j, |p| p.own);
        if m.elem_at(own).and_then(kind) == Some(ElemKind::Mirror) {
            fields.retain(|k, v| k != "material" || !is_mirror_name(v));
        }
        let mut to: Vec<(usize, String, Value)> = Vec::new();
        // 行 j の後ろの間隔のうち、往路の行へ写さずに当てるもの
        let mut after = None;
        let why = |k: &String| m.blocked(j, k, kind).or_else(|| m.behind_cb(j, k));
        if let Some(why) = fields.keys().find_map(why) {
            return Err(why.into());
        }
        match m.pass_row(j) {
            None => to.extend(fields.into_iter().map(|(k, v)| (j, k, v))),
            Some(p) => {
                for (key, value) in fields {
                    // 折り返して要素の後ろへ出る行の厚さは、要素の後の空気
                    if let (true, "t", Some(x)) = (p.exit, key.as_str(), value.as_f64()) {
                        let k = m.elem_at(p.own).ok_or("no element")?;
                        after = Some(FaceWrite::Gap {
                            k,
                            t: m.gap_of(j, x)?,
                        });
                        continue;
                    }
                    let Some(row) = p.row_for(&key) else {
                        return Err(tr("This value cannot be changed here").into());
                    };
                    let last = m.spans.iter().position(|s| s.is_some_and(|s| s[1] == row));
                    if let Some(k) = last.filter(|_| !p.back && key == "t") {
                        // 分岐した BS を戻りに通った後の間隔は、1 回目の後とは別の空気（口 D の先）
                        if let (Some(ElemKind::Splitter), Some(x)) = (kind(k), value.as_f64()) {
                            after = Some(FaceWrite::BackGap {
                                k,
                                t: m.gap_of(j, x)?,
                            });
                            continue;
                        }
                        return Err(
                            tr("Change the spacing after an element on its first pass").into()
                        );
                    }
                    // 復路の間隔は往路と符号が逆
                    let value = match (p.back, key.as_str(), value.as_f64()) {
                        (true, "t", Some(t)) => Value::from(-t),
                        _ => value,
                    };
                    to.push((row, key, value));
                }
                if !to.is_empty() {
                    out.notes.push(
                        tr("The value also applies to the other passes through the element").into(),
                    );
                }
            }
        }
        if to.len() > 1 {
            let fields: Vec<(usize, &str, &Value)> =
                to.iter().map(|(r, k, v)| (*r, k.as_str(), v)).collect();
            m.reshape_alone(&fields, kind)?;
        }
        if let Some(why) = to.iter().find_map(|(row, k, _)| solved(*row, k)) {
            return Err(why);
        }
        if after.is_some() {
            if let Some(why) = solved(j, "t") {
                return Err(why);
            }
        }
        // 種類を替えると前の種類の値が外れるので、種類を先に
        to.sort_by_key(|(_, key, _)| key != "type");
        let mut writes = to
            .into_iter()
            .map(|(row, key, value)| m.write_of(row, &key, value, kind))
            .collect::<Result<Vec<_>, _>>()?;
        writes.extend(after);
        Ok((writes, out))
    }

    /// 物体面か像面か
    fn is_end(&self, j: usize) -> bool {
        let last = self.rows.len().saturating_sub(1);
        j == 0 || (j == last && last > 0)
    }

    /// 物体面・像面 j の値の当て先（プロジェクトの object・image と物体距離）
    fn end_write(&self, j: usize, fields: Map<String, Value>) -> FaceWrite {
        FaceWrite::End {
            image: j != 0,
            j,
            row_t: self.rows.get(j).map_or(0.0, |r| r.t),
            fields,
        }
    }

    /// 表の行 j に打った厚さ x を間隔に（奇数回反射した後は符号が逆）。空気なら負にもなる（仮の面・虚像）
    fn gap_of(&self, j: usize, x: f64) -> Result<f64, String> {
        let t = self.block_value(j, "t", Value::from(x));
        let t = t.as_f64().unwrap_or(x);
        if t < 0.0 && self.rows.get(j).is_some_and(|r| r.glass) {
            return Err(negative_glass());
        }
        Ok(t)
    }

    /// 系の面 j の値 key の当て先（物体面・像面はプロジェクトの値、要素の最後の面の厚さは後の空気、ほかは要素の中身か面の
    /// 上書き）。往路の 2 回目以降・復路の行の写し替えとソルブの確かめはしない（[`FaceMap::route`]）
    pub fn write_of(
        &self,
        j: usize,
        key: &str,
        value: Value,
        kind: &dyn Fn(usize) -> Option<ElemKind>,
    ) -> Result<FaceWrite, String> {
        let m = self;
        let cannot = || tr("This value cannot be changed here").to_string();
        let row = m.rows.get(j).ok_or_else(cannot)?;
        if m.is_end(j) {
            return Ok(m.end_write(j, Map::from_iter([(key.to_string(), value)])));
        }
        let k = m.elem_at(j);
        let x = value.as_f64();
        Ok(match (k, key, x) {
            // 前の絞りの厚さ = 絞りから最初の要素まで
            (None, "t", Some(x)) if x >= 0.0 && row.stop => FaceWrite::StopGap(x),
            (Some(k), "t", Some(x)) if m.spans[k].is_some_and(|s| s[1] == j) => {
                // 要素の最後の面の厚さ = 後の空気
                FaceWrite::Gap {
                    k,
                    t: m.gap_of(j, x)?,
                }
            }
            // 傾けた・偏心した群の後の間隔
            (None, "t", Some(x)) if m.tails.iter().any(|t| t.1 == j) => FaceWrite::Gap {
                k: m.tails.iter().find(|t| t.1 == j).map_or(0, |t| t.0),
                t: m.gap_of(j, x)?,
            },
            (Some(k), "material", _) if material_reshapes(kind(k), m, k, j, &value) => {
                // 面の並びにガラスを入れる・自作の玉の中を空気にする: 要素を玉と面の並びに分け直す（11/16 決定）
                let a = m.spans[k].map(|s| s[0]).unwrap_or(j);
                let glass = value
                    .as_str()
                    .map(str::trim)
                    .unwrap_or_default()
                    .to_string();
                FaceWrite::Reshape {
                    k,
                    rel: m.rel(a, j),
                    glass,
                }
            }
            // 玉・平板・取り込みなどの面は鏡にできない（書くと無いガラスの名前になり、系を組めない）
            (Some(_), "material", _) if is_mirror_name(&value) => {
                return Err(only_air_to_mirror());
            }
            // 座標ブレークの行・面の値を持たない要素（プリズム・合流・2 回目の通り）
            (Some(k), _, _)
                if row.cb || matches!(kind(k), Some(ElemKind::Prism | ElemKind::Raw)) =>
            {
                return Err(cannot());
            }
            (Some(k), _, _) => {
                let a = m.spans[k].map(|s| s[0]).unwrap_or(j);
                // 表の値は系の符号、要素の値はブロックを光が進む向きの符号
                let value = m.block_value(j, key, value);
                if key == "t" && row.glass && value.as_f64().is_some_and(|t| t < 0.0) {
                    return Err(negative_glass());
                }
                FaceWrite::Face {
                    k,
                    rel: m.rel(a, j),
                    key: key.to_string(),
                    value,
                }
            }
            _ => return Err(cannot()),
        })
    }

    /// 面の値の変更の並び（系の面の番号・値の名前・値）に、要素を分け直すガラスの変更（[`material_reshapes`]）が
    /// あれば誤り（分け直すと要素の番号と面の範囲が変わり、続く値が別の要素に当たるので、分け直しは 1 つの値だけで）
    pub fn reshape_alone(
        &self,
        changes: &[(usize, &str, &Value)],
        kind: &dyn Fn(usize) -> Option<ElemKind>,
    ) -> Result<(), String> {
        let reshape = changes.iter().any(|(j, key, v)| {
            *key == "material"
                && self
                    .elem_at(*j)
                    .is_some_and(|k| material_reshapes(kind(k), self, k, *j, v))
        });
        if reshape && changes.len() > 1 {
            return Err(tr("A glass change that splits an element must be made alone (change the other values separately)").into());
        }
        Ok(())
    }
}
