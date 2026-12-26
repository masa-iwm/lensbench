//! 部品表: プロジェクトに置いた品（玉・鏡・BS・波長板・偏光子・フィルタ・検出器・機構部品、群・取り込みの中も）の一覧。
//! 品の並べ方は lensbench-project の `bom`、ここでは系から質量・大域の座標を足し、品ごとにまとめ、状態をまたぐ

use std::collections::BTreeMap;

use lensbench_core::{Error, Result, System};
use lensbench_project::bom::{Item, Origin};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use lensbench_analysis::{Analysis, Cx, Meta, Variant};

/// 行の単位
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BomBy {
    /// 品ごとに 1 行（同じメーカー・型番をまとめて個数を数える。特注の品は置いた所ごと）
    #[default]
    Part,
    /// 置いた品ごとに 1 行（大域の頂点と向き）
    Placement,
}

/// 部品表の設定
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BomParams {
    /// Rows: part (one row per part with its count) or placement (one row per placed item with its global vertex and axis)
    pub by: BomBy,
    /// All states: the rows of each state and of the union of all states (state *)
    pub all_states: bool,
}

/// 部品表の 1 行
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BomRow {
    /// 状態の名前（全部の状態の和集合は `*`。状態を選ばずに読んだ系は空）
    pub state: String,
    /// 種類（lens・mirror・splitter・waveplate・polarizer・filter・window・prism・detector・camera・source・paraxial・assembly、
    /// 機構部品は tube・cage_plate・mount・rod・adapter など）
    pub kind: String,
    /// 出所: catalog（カタログの品）か custom（特注。カタログに無い玉・その場で書いた品・取り込んだ .zmx）
    pub origin: Origin,
    /// メーカー（特注は空）
    pub vendor: String,
    /// 注文の型番（特注は空）
    pub part: String,
    /// 個数（置いた品ごとの行は 1）
    pub count: usize,
    /// 品の名前・説明（カタログから。検出器は種類）
    pub title: String,
    /// 置いた所: ブロックの id か機構部品の名前（取り込みの中は `外/中`）。id の無いブロックは木の中の位置（各段の id か
    /// 「#番号」、BS の腕は口の名前 b・c・d。例 `#3`・`G1/#2`）。品ごとの行は置いた所をカンマで並べる
    pub at: String,
    /// `at` が木の中の位置（id の無いブロック。レイアウト図の注記に書かない。書き出さない）
    #[serde(skip)]
    #[schemars(skip)]
    pub positional: bool,
    /// 1 つの質量 [g]（ガラスの要素の体積と密度から。密度の分からないガラス・鏡の面・機構部品は無し）
    pub mass_g: Option<f64>,
    /// 製品ページ
    pub url: String,
    /// 裏返して置いた（置いた品ごとの行だけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reversed: Option<bool>,
    /// 系の面の範囲（置いた品ごとの行だけ。例 `3–4, 9–10`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surfaces: Option<String>,
    /// 大域の頂点 [x, y, z]（レンズの単位。玉は最初の面、機構部品は部品の座標の原点。置いた品ごとの行で、分かるものだけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertex: Option<[f64; 3]>,
    /// 系の面の範囲（レポートの玉の表の出所。書き出さない）
    #[serde(skip)]
    #[schemars(skip)]
    pub spans: Vec<[usize; 2]>,
    /// 大域の向き（光の進む向きの単位ベクトル: 局所の z 軸、鏡で奇数回折り返した後は逆向き）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<[f64; 3]>,
    /// 1 つの価格（プロジェクトの `parts` から。無ければ空）
    pub price: Option<f64>,
    /// 価格の通貨
    pub currency: String,
    /// 価格 × 個数
    pub amount: Option<f64>,
    /// 納期（プロジェクトの `parts` から）
    pub lead_time: String,
    /// メモ（プロジェクトの `parts` から）
    pub note: String,
}

/// 通貨ごとの価格の和（[`BomOut::total_price`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PriceTotal {
    /// 通貨（書いていない品は空）
    pub currency: String,
    /// 価格 × 個数の和
    pub amount: f64,
}

/// 部品表の結果
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BomOut {
    /// 行の単位
    pub by: BomBy,
    pub rows: Vec<BomRow>,
    /// 行に出した状態（和集合の `*` も）
    pub states: Vec<String>,
    /// 品の数（品ごとの行の個数の和、特注も含む）
    pub total_count: usize,
    /// 質量の和 [g]（質量の分かる品だけ。鏡・機構部品・検出器は数えず、密度の分からないガラスの品は注意に出す）
    pub total_mass_g: f64,
    /// 価格の和（通貨ごと、価格を書いた品だけ。最後の表の品から）
    pub total_price: Vec<PriceTotal>,
    /// 読んだときの注意
    pub notes: Vec<String>,
}

pub(super) struct Bom;

/// 読み込んだ系（選んだ状態）の、置いた品ごとの行（レポートの表）。.zmx・系ファイルなら空
pub fn placements(src: &dyn lensbench_analysis::Source) -> Result<Vec<BomRow>> {
    if !src.is_project() {
        return Ok(Vec::new());
    }
    Ok(build(
        src,
        &BomParams {
            by: BomBy::Placement,
            all_states: false,
        },
    )?
    .rows)
}

/// 置いた品 1 つ（座標と質量を足したもの）
#[derive(Debug, Clone)]
struct Placed {
    item: Item,
    mass: Option<f64>,
    /// ガラスの要素はあるが、密度の分からないガラスがあって質量を出せない
    no_density: bool,
    vertex: Option<[f64; 3]>,
    axis: Option<[f64; 3]>,
}

/// 凸多面体（点を囲む形、mm）の体積 [cm³]（面ごとの錐の和。処方の要素の体積と同じ単位。点が足りない・平らなら NaN）
fn solid_volume(pts: &[[f64; 3]]) -> f64 {
    use lensbench_core::math::{cross, dot, sub};
    let Some(p) = lensbench_export::scene::Poly::hull(pts) else {
        return f64::NAN;
    };
    p.faces
        .iter()
        .map(|(n, ix)| {
            // 面の多角形の面積（頂点は法線のまわりに並ぶ。最初の頂点からの扇）× 原点からの高さ / 3
            let o = p.pts[ix[0]];
            let area = ix
                .windows(2)
                .skip(1)
                .map(|w| dot(*n, cross(sub(p.pts[w[0]], o), sub(p.pts[w[1]], o))))
                .sum::<f64>()
                / 2.0;
            area * dot(*n, p.pts[ix[0]]) / 3.0
        })
        .sum::<f64>()
        .abs()
        / 1000.0
}

/// ガラスの密度 [g/cm³]（ガラスカタログの値、無ければ NaN）
fn glass_density(s: &System, glass: &str) -> f64 {
    s.glasses
        .get(glass)
        .and_then(|g| g.props)
        .map_or(f64::NAN, |p| p.density)
}

/// 系 s の品の質量・大域の座標を足す
fn place(s: &System, items: Vec<Item>) -> Vec<Placed> {
    let els = lensbench_analysis::defs::presc::glass_elements(s);
    let frames = s.frames();
    let mechs = lensbench_core::mech::frames(s, &s.mechanics).unwrap_or_default();
    // 面 j に入る光の進む向きの、局所の z 軸に対する符号（鏡で奇数回折り返した後は逆向き）
    let sign = |j: usize| -> f64 {
        let k = (1..j.min(s.surfaces.len()))
            .filter(|&i| s.surfaces[i].is_mirror() && !s.surfaces[i].ignore)
            .count();
        if k % 2 == 1 {
            -1.0
        } else {
            1.0
        }
    };
    let dir = |r: &[[f64; 3]; 3], k: f64| [k * r[0][2], k * r[1][2], k * r[2][2]];
    items
        .into_iter()
        .map(|item| {
            let inside = |j: usize| item.spans.iter().any(|r| r[0] <= j && j <= r[1]);
            // 面の並びで形の決まらない立体（プリズム）は描く形（凸多面体）の体積で、その面の要素は数えない
            let solids: Vec<_> = s
                .solids
                .iter()
                .filter(|d| inside(d.surface) || d.surfaces.iter().any(|&j| inside(j)))
                .collect();
            let in_solid = |j: usize| solids.iter().any(|d| d.surfaces.contains(&j));
            let mine: Vec<f64> = els
                .iter()
                .filter(|e| inside(e.first) && !in_solid(e.first))
                .map(|e| e.mass)
                .chain(
                    solids
                        .iter()
                        .filter(|d| !d.glass.is_empty())
                        .map(|d| solid_volume(&d.pts) * glass_density(s, &d.glass)),
                )
                .collect();
            let mass = (!mine.is_empty())
                .then(|| mine.iter().sum::<f64>())
                .filter(|m| m.is_finite());
            let no_density = !mine.is_empty() && mass.is_none();
            let (vertex, axis) = if let Some(name) = &item.mech {
                s.mechanics
                    .iter()
                    .position(|m| &m.name == name)
                    .and_then(|k| mechs.get(k).map(|f| (k, f)))
                    .map(|(k, (o, r))| (Some(*o), Some(dir(r, sign(s.mechanics[k].surface)))))
                    .unwrap_or((None, None))
            } else {
                // 最初の範囲の、座標ブレークでない最初の面
                item.spans
                    .first()
                    .and_then(|r| {
                        (r[0]..=r[1])
                            .find(|&j| j < s.surfaces.len() && !s.surfaces[j].is_coord_break())
                    })
                    .and_then(|j| frames.surf.get(j).copied().flatten().map(|f| (j, f)))
                    .map(|(j, f)| (Some(f.o), Some(dir(&f.r, sign(j)))))
                    .unwrap_or((None, None))
            };
            Placed {
                item,
                mass,
                no_density,
                vertex,
                axis,
            }
        })
        .collect()
}

fn surfaces_text(spans: &[[usize; 2]]) -> Option<String> {
    (!spans.is_empty()).then(|| {
        spans
            .iter()
            .map(|r| {
                if r[0] == r[1] {
                    r[0].to_string()
                } else {
                    format!("{}–{}", r[0], r[1])
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    })
}

fn row(state: &str, p: &Placed, by: BomBy) -> BomRow {
    let it = &p.item;
    let mut r = BomRow {
        state: state.to_string(),
        kind: it.kind.clone(),
        origin: it.origin,
        vendor: it.vendor.clone(),
        part: it.part.clone(),
        title: it.title.clone(),
        count: 1,
        at: it.at.clone(),
        positional: it.positional,
        mass_g: p.mass,
        url: it.url.clone(),
        reversed: None,
        surfaces: None,
        vertex: None,
        axis: None,
        spans: it.spans.clone(),
        price: it.info.price,
        currency: it.info.currency.clone(),
        amount: it.info.price,
        lead_time: it.info.lead_time.clone(),
        note: it.info.note.clone(),
    };
    if by == BomBy::Placement {
        r.reversed = Some(it.reversed);
        r.surfaces = surfaces_text(&it.spans);
        r.vertex = p.vertex;
        r.axis = p.axis;
    }
    r
}

/// 置いた品をまとめる鍵: カタログの品はメーカー・型番、特注は置いた所ごと
fn part_key(kind: &str, origin: Origin, vendor: &str, part: &str, at: &str) -> [String; 4] {
    match origin {
        Origin::Catalog => [
            kind.to_string(),
            vendor.to_uppercase(),
            part.to_uppercase(),
            String::new(),
        ],
        Origin::Custom => [
            kind.to_string(),
            String::new(),
            String::new(),
            at.to_string(),
        ],
    }
}

fn item_key(it: &Item) -> [String; 4] {
    part_key(&it.kind, it.origin, &it.vendor, &it.part, &it.at)
}

/// 品ごとの行にまとめる鍵: [`part_key`] と利用者の欄（置いた所ごとに違う価格を書いた品は別の行）
fn row_key(p: &BomRow) -> (String, [String; 4], [String; 4]) {
    (
        p.state.clone(),
        part_key(&p.kind, p.origin, &p.vendor, &p.part, &p.at),
        [
            p.price.map(|x| format!("{x:?}")).unwrap_or_default(),
            p.currency.clone(),
            p.lead_time.clone(),
            p.note.clone(),
        ],
    )
}

/// 置いた品ごとの行（[`BomBy::Placement`]）を品ごとの行にまとめる（状態ごと。並びは最初に出た品の位置、
/// 個数を数え、置いた所をカンマで並べる）
pub fn parts(placed: &[BomRow]) -> Vec<BomRow> {
    let mut out: Vec<BomRow> = Vec::new();
    let mut index: BTreeMap<(String, [String; 4], [String; 4]), usize> = BTreeMap::new();
    for p in placed {
        let k = row_key(p);
        match index.get(&k) {
            Some(&i) => {
                let r = &mut out[i];
                r.count += p.count;
                r.amount = r.price.map(|x| x * r.count as f64);
                if !p.at.is_empty() {
                    if !r.at.is_empty() {
                        r.at.push_str(", ");
                    }
                    r.at.push_str(&p.at);
                }
                if r.mass_g.is_none() {
                    r.mass_g = p.mass_g;
                }
                r.spans.extend(p.spans.iter().copied());
            }
            None => {
                index.insert(k, out.len());
                let mut r = p.clone();
                r.reversed = None;
                r.surfaces = None;
                r.vertex = None;
                r.axis = None;
                out.push(r);
            }
        }
    }
    out
}

/// 全部の状態の和集合: 置いた所と品が同じものは 1 つ（最初の状態のもの）。座標は状態で違うので書かない
fn union(tables: &[(String, Vec<Placed>)]) -> Vec<Placed> {
    let mut out: Vec<Placed> = Vec::new();
    for (_, v) in tables {
        for p in v {
            let same = |q: &Placed| {
                q.item.at == p.item.at
                    && item_key(&q.item) == item_key(&p.item)
                    && q.item.info == p.item.info
            };
            if !out.iter().any(same) {
                let mut q = p.clone();
                q.vertex = None;
                q.axis = None;
                out.push(q);
            }
        }
    }
    out
}

impl Analysis for Bom {
    type Params = BomParams;
    type Output = BomOut;
    fn meta(&self) -> Meta {
        Meta {
            name: "bom",
            about: "Parts list: every part placed in a project (blocks and mechanical parts) with its maker, part number, count, place and mass",
            help: "Parts list (bill of materials) of a project file: every placed part (lenses, mirrors, beam splitters, waveplates, polarizers, filters, detectors (a catalog camera when the detector sensor refers to one), light sources taken from a catalog and mechanical parts, also inside groups, beam splitter branches and imported projects) with its kind, maker, part number, title, product page, count, place (block id or mechanical part name) and the mass of one piece from its glass volume and density. Parts that are not in a catalog (custom lenses, mirrors and parts written in place) get origin custom. by placement gives one row per placed part with its surfaces and global vertex and axis. all_states gives the rows of every state and of the union of all states (state *)",
        }
    }
    fn run(&self, cx: &Cx<'_>, a: &BomParams) -> Result<BomOut> {
        build(cx.source()?, a)
    }
}

/// 部品表（[`Bom`] の解析）
fn build(src: &dyn lensbench_analysis::Source, a: &BomParams) -> Result<BomOut> {
    let mut notes = Vec::new();
    let names: Vec<Option<String>> = if a.all_states {
        let v = src.states()?;
        if v.is_empty() {
            vec![None]
        } else {
            v.into_iter().map(Some).collect()
        }
    } else {
        vec![None]
    };
    let mut tables: Vec<(String, Vec<Placed>)> = Vec::new();
    for n in &names {
        let v = Variant {
            beam: n.clone(),
            ..Default::default()
        };
        let Some((rows, s)) = src.bom_items(&v, &mut notes)? else {
            return Err(Error::Invalid(
                "the parts list is only for project files (.json)".into(),
            ));
        };
        let items: Vec<Item> = rows
            .into_iter()
            .map(serde_json::from_value)
            .collect::<std::result::Result<_, _>>()
            .map_err(|e| Error::Invalid(format!("parts list: {e}")))?;
        let label = n.clone().or_else(|| src.state()).unwrap_or_default();
        tables.push((label, place(&s, items)));
    }
    if tables.len() > 1 {
        let u = union(&tables);
        tables.push(("*".into(), u));
    }
    let mut rows: Vec<BomRow> = tables
        .iter()
        .flat_map(|(st, v)| v.iter().map(|p| row(st, p, BomBy::Placement)))
        .collect();
    if a.by == BomBy::Part {
        rows = parts(&rows);
    }
    // 合計は最後の表（状態が 1 つならその表、全部の状態なら和集合）
    let last = tables.last().map(|t| t.1.as_slice()).unwrap_or_default();
    let total_count = last.len();
    let total_mass_g = last.iter().filter_map(|p| p.mass).sum::<f64>() + 0.0;
    let unknown: Vec<&Placed> = last.iter().filter(|p| p.no_density).collect();
    if !unknown.is_empty() {
        let mut at: Vec<&str> = unknown
            .iter()
            .map(|p| {
                if p.item.at.is_empty() {
                    p.item.kind.as_str()
                } else {
                    p.item.at.as_str()
                }
            })
            .collect();
        // 並びの順のまま重なりを消す（隣り合わない重なりも。dedup は隣どうしだけ）
        let mut seen = std::collections::HashSet::new();
        at.retain(|a| seen.insert(*a));
        notes.push(format!(
            "the total mass leaves out {} part(s) whose glass has no density in the glass catalogs ({})",
            unknown.len(),
            at.join(", ")
        ));
    }
    let mut total_price: Vec<PriceTotal> = Vec::new();
    for p in last {
        let Some(x) = p.item.info.price else { continue };
        let c = &p.item.info.currency;
        match total_price.iter_mut().find(|t| &t.currency == c) {
            Some(t) => t.amount += x,
            None => total_price.push(PriceTotal {
                currency: c.clone(),
                amount: x,
            }),
        }
    }
    let unpriced = last.iter().filter(|p| p.item.info.price.is_none()).count();
    if !total_price.is_empty() && unpriced > 0 {
        notes.push(format!(
            "the total price leaves out {unpriced} part(s) without a price"
        ));
    }
    notes.sort();
    notes.dedup();
    Ok(BomOut {
        by: a.by,
        rows,
        states: tables.iter().map(|t| t.0.clone()).collect(),
        total_count,
        total_mass_g,
        total_price,
        notes,
    })
}
