//! 文書を図に読む所: 文書の行をレイアウトの 2D の図（[`lensbench_draw::view2d`]）の要素と寸法線にし、図の上の動き
//! （ドラッグ・矢印）を文書の量に直す。形・当たり・塗る形は lensbench-draw、書き換えの操作は [`crate::fig_edit`]

use crate::block_read::BlockRead;
use crate::doc_view::DocView;
use crate::elem::{ApShape, BsForm, ElemKind, STOP_SEMI};
use crate::i18n::{tr, trf};
use crate::selection::{FRONT_GAP, OBJECT_GAP};
use lensbench_core::text::fmt_num;
use lensbench_draw::geom::{v2, V2};
use lensbench_draw::layout::LayoutData;
use lensbench_draw::view2d::{Elem, Gap, Kind};
use lensbench_project::{Block, Project};

/// 動きの位置が決めている値の印（表のセルと寸法）
pub const MOVED: char = 'M';

/// ソルブか動きの位置で決まる寸法（図・欄・キーでは変えない）
#[derive(Debug, Clone, PartialEq)]
pub struct SolvedGap {
    /// 寸法の番号（[`crate::selection::Gap::index`]）
    pub gap: usize,
    /// 系の今の値（ソルブが決めた厚み）[mm]
    pub value: f64,
    /// 表の印（ソルブ 'S'・ピックアップ 'P'・動きの位置 [`MOVED`]）と説明（レンズデータの表と同じ）
    pub mark: char,
    pub what: String,
}

impl SolvedGap {
    /// 寸法 g がソルブで決まっていれば、その寸法
    pub fn find(all: &[SolvedGap], g: usize) -> Option<&SolvedGap> {
        all.iter().find(|x| x.gap == g)
    }

    /// 変えられない理由
    pub fn reason(&self) -> String {
        if self.mark == MOVED {
            return self.what.clone();
        }
        trf(
            "{} decides this gap. To change it, remove it in the Lens Data table (right-click the thickness cell)",
            &[&self.what],
        )
    }
}

/// 先頭に自動で置く絞りの面。系の絞りとは限らない（レンズの面を絞りにした系では、ただの平面として残る）
const LEAD_SURFACE: usize = 1;

/// レイアウト図の寸法のうち、系の厚みがソルブ・ピックアップで決まるもの（要素 g の後の空気は要素の最後の面の厚み、
/// 先頭に自動で置く絞りから最初の要素までは絞りの面の厚み、有限の物体からは物体面の厚み。レンズデータの表で変えられないのと同じ）。
/// spans は行ごとの面の範囲、at は面の厚みがソルブで決まっていれば（値、印、説明）
pub fn solved_gaps(
    view: &DocView,
    spans: &[Option<[usize; 2]>],
    at: impl Fn(usize) -> Option<(f64, char, String)>,
) -> Vec<SolvedGap> {
    let of = |gap: usize, j: usize| {
        let (value, mark, what) = at(j)?;
        Some(SolvedGap {
            gap,
            value,
            mark,
            what,
        })
    };
    let mut out: Vec<SolvedGap> = spans
        .iter()
        .enumerate()
        .filter(|(k, _)| *k < view.len() && view.kind(*k) != ElemKind::Splitter)
        .filter_map(|(k, sp)| of(k, (*sp)?[1]))
        .collect();
    if view.lead_stop {
        out.extend(of(FRONT_GAP, LEAD_SURFACE));
    }
    if view.gap(OBJECT_GAP).is_some() {
        out.extend(of(OBJECT_GAP, 0));
    }
    out
}

/// 寸法に入れられる値の範囲 [mm]。負は、仮の面・虚像・虚物体の側
pub fn gap_range(g: usize) -> [f64; 2] {
    match g {
        OBJECT_GAP => [-1e9, 1e9],
        _ => [-1e5, 1e5],
    }
}

/// ドラッグ・矢印で値 from の寸法を動かせる範囲。引いたはずみで面が入れ替わらないように 0 で止め、もう負なら負のまま
/// （0 をまたぐ値は打って入れる）
pub fn gap_bounds(from: f64) -> [f64; 2] {
    match from < 0.0 {
        true => [f64::NEG_INFINITY, 0.0],
        false => [0.0, f64::INFINITY],
    }
}

/// [`gap_bounds`] の中に止める
pub fn within([lo, hi]: [f64; 2], t: f64) -> f64 {
    t.max(lo).min(hi)
}

/// 要素 k の前の寸法（最初の要素の前は [`FRONT_GAP`]）
pub fn gap_before(k: usize) -> usize {
    k.checked_sub(1).unwrap_or(FRONT_GAP)
}

/// 前の絞りの半径 [mm]（開口が EPD なら入射瞳径の半分）。前の絞りが無ければ、図の縦の寸法線の離れの下限に
/// 使うだけなので [`STOP_SEMI`]
pub fn lead_semi(p: &Project) -> f64 {
    use lensbench_core::system::ApertureKind;
    match (&p.aperture.kind, p.blocks.first()) {
        (ApertureKind::Epd, _) => p.aperture.value / 2.0,
        (_, Some(Block::Stop { id, semi, .. })) if id.is_empty() => *semi,
        _ => STOP_SEMI,
    }
}

/// 行 k の後の寸法線を描かない: 後の空気の無い行（往路を戻る鏡・合流）と、次の行の前の空気が別のもの（戻って
/// 口 D へ）。最後の行は空気のブロックが無くても像面までを描く（値は 0、選ぶと空気を足せる）
pub fn skips_gap(dv: &DocView, k: usize) -> bool {
    let rows = &dv.rows;
    let turns = matches!(
        rows[k].block,
        Block::Mirror { back: true, .. } | Block::Join { .. }
    );
    (rows[k].air.is_none() && (turns || k + 1 < rows.len()))
        || rows.get(k + 1).is_some_and(|n| n.lead.is_some())
}

/// 寸法線 g の今の値（行の後ろの空気。前の絞りの後は最初の行の前の空気）。今の状態を当てた行から読む
pub fn gap_of(dv: &DocView, g: usize) -> f64 {
    dv.gap(g).unwrap_or(0.0)
}

/// 文書の行（今の経路に沿った並び）を図の要素に読む。s は図の 1 mm の画面の長さ（開口の縁の外の区間に使う）
pub fn elems(dv: &DocView, spans: &[Option<[usize; 2]>], xz: bool, s: f64) -> Vec<Elem> {
    dv.rows
        .iter()
        .enumerate()
        .map(|(k, row)| {
            let p = &row.block;
            let kind = match dv.kind(k) {
                ElemKind::Splitter => Kind::Splitter,
                ElemKind::Mirror => Kind::Mirror,
                ElemKind::Stop => Kind::Stop,
                ElemKind::Aperture => Kind::Aperture,
                _ => Kind::Other,
            };
            let span = spans[k];
            // 名前は図に出る要素だけ組む
            let label = match span {
                None => String::new(),
                Some(_) if dv.locked(k) => format!("{} [{}]", dv.label(k), tr("contents locked")),
                Some(_) => dv.label(k),
            };
            let aperture = kind == Kind::Aperture;
            Elem {
                kind,
                span,
                label,
                semi: p.drawn_semi(),
                ap_extent: if aperture { p.ap_extent() } else { 0.0 },
                bs_size: if kind == Kind::Splitter {
                    p.bs().length()
                } else {
                    0.0
                },
                cube: kind == Kind::Splitter && p.bs().form == BsForm::Cube,
                ap: if aperture {
                    ap_segments(p, if xz { 0 } else { 1 }, s)
                } else {
                    Vec::new()
                },
            }
        })
        .collect()
}

/// 寸法線 g に出す数（ソルブ・ピックアップで決まる寸法は系の今の値に「S」・「P」。レンズデータの表の印と同じ）
pub fn gap_text(dv: &DocView, solved: &[SolvedGap], g: usize) -> String {
    let by = SolvedGap::find(solved, g);
    let val = by.map_or_else(|| gap_of(dv, g), |x| x.value);
    let num = fmt_num((val * 1e3).round() / 1e3);
    match by {
        Some(x) => format!("{num} {}", x.mark),
        None => num,
    }
}

/// 寸法線（有限の物体から最初の面まで、前の絞りから最初の要素まで、要素の後の空気。最後は像面まで）の両端
pub fn gaps(dv: &DocView, d: &LayoutData, spans: &[Option<[usize; 2]>]) -> Vec<Gap> {
    let mut out = Vec::new();
    if dv.gap(OBJECT_GAP).is_some() {
        // 前の絞りか、最初に系に入る要素まで
        let first = match dv.lead_stop {
            true => d.vertex(LEAD_SURFACE).map(|p| (LEAD_SURFACE, p)),
            false => spans
                .iter()
                .flatten()
                .next()
                .and_then(|&sp| Some((sp[0], d.port(sp, false)?))),
        };
        out.extend(first.and_then(|to| d.object_gap(OBJECT_GAP, to)));
    }
    if dv.lead_stop {
        if let Some(sp) = spans.first().copied().flatten() {
            if let (Some(a), Some(b)) = (d.vertex(LEAD_SURFACE), d.port(sp, false)) {
                out.extend(d.gap(FRONT_GAP, (LEAD_SURFACE, a), (sp[0], b)));
            }
        }
    }
    let rows = &dv.rows;
    for k in 0..rows.len() {
        let Some(sp) = spans[k] else { continue };
        // 後の間隔の無い要素（往路を戻る鏡）・後の要素の前の間隔が別のもの（戻って口 D へ）は描かない
        if skips_gap(dv, k) {
            continue;
        }
        // 間隔の両端は、光軸が要素を出る点と次の要素に入る点（プリズムは面の頂点でなく基準の点）
        let a = d.port(sp, true);
        let b = if k + 1 < rows.len() {
            spans[k + 1].and_then(|n| Some((n[0], d.port(n, false)?)))
        } else {
            d.image_surface().and_then(|j| Some((j, d.vertex(j)?)))
        };
        if let (Some(a), Some(b)) = (a, b) {
            out.extend(d.gap(k, (sp[1], a), b));
        }
    }
    out
}

/// 開口・遮蔽が断面（縦 iv: 0 = x, 1 = y）で光を遮る区間 [mm]（要素の真ん中から縦の向き）。
/// 開口は縁から外へ 14 pt（s は図の 1 mm の画面の長さ）
fn ap_segments(p: &Block, iv: usize, s: f64) -> Vec<(f64, f64)> {
    let dy = p.ap_dec()[iv];
    let (ap, semi) = (p.ap(), p.ap_semi());
    match ap.shape {
        ApShape::Obscuration => {
            let (lo, hi) = (ap.min.max(0.0), semi);
            if lo <= 0.0 {
                vec![(dy - hi, dy + hi)]
            } else {
                vec![(dy + lo, dy + hi), (dy - hi, dy - lo)]
            }
        }
        ApShape::Spider => {
            // 中心の腕の幅と、断面の向きに沿う腕（半径 semi まで）
            let hw = ap.spider_width.max(0.0) / 2.0;
            let mut v = vec![(dy - hw, dy + hw)];
            let n = ap.spider_arms.max(1);
            for k in 0..n {
                let a = 2.0 * std::f64::consts::PI * k as f64 / n as f64;
                let (c, s) = (a.cos(), a.sin());
                let (along, across) = if iv == 0 { (c, s) } else { (s, c) };
                if across.abs() < 1e-9 {
                    v.push(if along > 0.0 {
                        (dy, dy + semi)
                    } else {
                        (dy - semi, dy)
                    });
                }
            }
            v
        }
        _ => {
            let h = match ap.shape {
                ApShape::Circle => semi,
                _ => ap.half[iv],
            };
            let edge = 14.0 / s;
            let mut v = vec![(dy + h, dy + h + edge), (dy - h - edge, dy - h)];
            // 輪帯（内径）は真ん中を遮る
            if ap.shape == ApShape::Circle && ap.min > 0.0 {
                v.push((dy - ap.min, dy + ap.min));
            }
            v
        }
    }
}

/// 図の上で偏心を動かせる種類か（鏡・絞りは動かさない。傾きは変えられる）
pub fn can_decenter(kind: ElemKind) -> bool {
    !matches!(kind, ElemKind::Mirror | ElemKind::Stop)
}

/// 画面の向き d（矢印キー・ドラッグ）を、画面の光軸の向き u に沿う量と、それに垂直な量（画面で光軸の左手、
/// 折り曲げなしなら上）に分ける
pub fn along(u: V2, d: V2) -> (f32, f32) {
    (d.dot(u), d.dot(v2(u.y, -u.x)))
}

/// 図の上の動き（画面の長さ）を mm に（0.01 mm で丸める。s は図の 1 mm の画面の長さ）
pub fn drag_mm(d: f32, s: f64) -> f64 {
    (d as f64 / s * 100.0).round() / 100.0
}

/// 矢印キー d を、光軸に沿う向き（±1）か垂直な向き（±1）のどちらか一方に割り当てる。光軸の画面の向きが横に近ければ
/// ← → が光軸に沿う（45° ちょうどでも ← →）、縦に近ければ ↑ ↓。符号は画面の向きに合わせる
fn along_key(u: V2, d: V2) -> (f32, f32) {
    let horiz = u.x.abs() + 1e-3 >= u.y.abs();
    let (a, n) = along(u, d);
    let on_axis = if horiz { d.x != 0.0 } else { d.y != 0.0 };
    if on_axis {
        (a.signum(), 0.0)
    } else {
        (0.0, if n == 0.0 { 1.0 } else { n.signum() })
    }
}

/// 選んだ要素の上の矢印キーの意味
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ElemArrow {
    /// 光軸に沿って動かす [mm]
    Slide(f64),
    /// 図の縦の偏心 [mm]
    Decenter(f64),
    /// 傾き [°]
    Tilt(f64),
}

/// 選んだ要素の上の矢印キー d（画面の向き）。光軸 u に近い向きの矢印で光軸に沿って動かし、もう一方で偏心（tilt なら傾き）。
/// step はそのときの修飾キーの刻み、fine は Shift を数えない刻み（傾きの Shift は刻みに効かない。1 目は偏心の 10 倍）
pub fn elem_arrow(u: V2, d: V2, tilt: bool, step: f64, fine: f64) -> ElemArrow {
    let (a, n) = along_key(u, d);
    if a != 0.0 {
        ElemArrow::Slide(step * a as f64)
    } else if tilt {
        ElemArrow::Tilt(fine * n as f64 * 10.0)
    } else {
        ElemArrow::Decenter(fine * n as f64)
    }
}

/// 選んだ寸法の上の矢印キー d（画面の向き）の増減: 右・上で広げる
pub fn gap_arrow(d: V2, step: f64) -> f64 {
    if d.x > 0.0 || d.y < 0.0 {
        step
    } else {
        -step
    }
}
