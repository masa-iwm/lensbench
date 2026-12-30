//! 2D の書き出し（SVG・PNG・DXF）の注記: 品の名前・型番の引き出し線つきの文字と、空気の間隔・全長の寸法線。
//!
//! 文字は図の外（上と下）に置き、文字の箱が重ならないよう段を下げて振り分ける（品は上下に交互に、寸法は図の下か右）。
//! 寸法は場面の面の頂点の間の、光軸に沿った長さ（光の通る順に隣り合う面で、ガラスの中でない所。偏心の分は入れない）。
//! 全長は描いた最初の面から最後の面までの、光軸に沿った長さ（折り返す系では区間ごとの長さの和）

use lensbench_core::math::{dot, norm, sub, V3};

use crate::d2::{Layer, Plane, Shape};
use crate::scene::{PlateKind, Scene};
use crate::Rgb;

/// 注記の設定（[`crate::d2::Options2D::notes`]）
#[derive(Debug, Clone, PartialEq)]
pub struct Notes {
    /// 品の名前・型番を引き出し線で書く品
    pub labels: Vec<NoteLabel>,
    /// 空気の間隔と全長を寸法線で書く
    pub gaps: bool,
    /// 文字の高さ [px]（横幅 1600 px の図のときの大きさ。図の横幅に合わせて変わる）
    pub size: f64,
    /// 寸法の小数の桁
    pub digits: usize,
    /// 決まった語（全長）も英語で書く（日本語のフォントの無い所の PNG。[`crate::d2::rasterize`] が決める）
    pub english: bool,
}

impl Default for Notes {
    fn default() -> Self {
        Notes {
            labels: Vec::new(),
            gaps: false,
            size: 14.0,
            digits: 2,
            english: false,
        }
    }
}

/// 引き出し線で書く品 1 つ: 文字と、描いた形の見つけ方（系の面の範囲か機構部品の名前）
#[derive(Debug, Clone, PartialEq)]
pub struct NoteLabel {
    pub text: String,
    /// 系の面の範囲 [最初, 最後]（この範囲の面を持つ玉・鏡・面の形に引き出し線を付ける）
    pub surfs: Vec<[usize; 2]>,
    /// 機構部品の名前（[`crate::scene::MechShape::name`]）
    pub mech: Option<String>,
}

/// 図の文字（座標は [横, 縦] mm。`pos` は文字の箱の左下で、縦は上向きが正）
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    pub pos: [f64; 2],
    pub text: String,
    /// 文字の高さ [mm]
    pub h: f64,
}

/// 等幅の字の幅（高さに対する割合、Hack の字送り 0.602 em）
pub const CHAR_W: f64 = 0.602;

/// 文字列の幅（高さに対する割合。全角の字は 1、ほかは [`CHAR_W`]）
fn text_width(s: &str) -> f64 {
    let wide = s.chars().filter(|c| *c as u32 >= 0x1100).count();
    wide as f64 + (s.chars().count() - wide) as f64 * CHAR_W
}

impl Text {
    /// 文字の箱 [左, 下, 右, 上]
    pub fn bounds(&self) -> [f64; 4] {
        let w = text_width(&self.text) * self.h;
        [
            self.pos[0],
            self.pos[1],
            self.pos[0] + w,
            self.pos[1] + self.h,
        ]
    }
}

/// 注記の線の色
const INK: Rgb = Rgb(60, 60, 60);

/// 置いた文字の箱と寸法線の段
struct Board {
    boxes: Vec<[f64; 4]>,
    /// (向き 0 横・1 縦, 段, 線の範囲)
    lines: Vec<(u8, usize, [f64; 2])>,
    margin: f64,
}

impl Board {
    fn free(&self, b: [f64; 4]) -> bool {
        let m = self.margin;
        !self
            .boxes
            .iter()
            .any(|q| b[0] < q[2] + m && q[0] < b[2] + m && b[1] < q[3] + m && q[1] < b[3] + m)
    }
    fn line_free(&self, dir: u8, level: usize, r: [f64; 2]) -> bool {
        let m = self.margin;
        !self
            .lines
            .iter()
            .any(|(d, l, q)| *d == dir && *l == level && r[0] < q[1] + m && q[0] < r[1] + m)
    }
}

fn line(pts: Vec<[f64; 2]>) -> Shape {
    Shape {
        layer: Layer::Notes,
        pts,
        closed: false,
        fill: None,
        stroke: INK,
        width: 0.8,
        dash: None,
        name: String::new(),
        surfs: None,
    }
}

/// a に先を置き、b の向きから来る矢じり（長さ len）
fn arrow(a: [f64; 2], b: [f64; 2], len: f64) -> Shape {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = dx.hypot(dy).max(1e-12);
    let (ux, uy) = (dx / l, dy / l);
    let w = len * 0.35;
    let base = [a[0] + ux * len, a[1] + uy * len];
    Shape {
        layer: Layer::Notes,
        pts: vec![
            a,
            [base[0] - uy * w, base[1] + ux * w],
            [base[0] + uy * w, base[1] - ux * w],
        ],
        closed: true,
        fill: Some(INK),
        stroke: INK,
        width: 0.5,
        dash: None,
        name: String::new(),
        surfs: None,
    }
}

/// 寸法の数の文字
fn fmt_len(v: f64, digits: usize) -> String {
    format!("{v:.digits$}")
}

/// 注記の図形と文字。base は注記の無い図の図形（[`crate::d2::shapes`]）、px_w は図の横幅 [px]
pub fn annotate(
    sc: &Scene,
    plane: Plane,
    base: &[Shape],
    n: &Notes,
    px_w: u32,
) -> (Vec<Shape>, Vec<Text>) {
    let pr = |p: V3| -> [f64; 2] {
        match plane {
            Plane::YZ => [p[2], p[1]],
            Plane::XZ => [p[2], p[0]],
        }
    };
    let (lo, hi) = crate::d2::bbox(base);
    // 文字の高さ: 図の長い方の辺を 1600 px としたときの size px（余白 4% ずつを入れる）。縦長の図（折り返して縦に
    // 進む系）でも、図に対する文字の大きさは横長の図と同じ
    let _ = px_w;
    let side = (hi[0] - lo[0]).max(hi[1] - lo[1]) * 1.08;
    let h = (n.size * side / 1600.0).max(1e-6);
    let gap = 1.2 * h;
    let step = 1.7 * h;
    let mut b = Board {
        boxes: Vec::new(),
        lines: Vec::new(),
        margin: 0.25 * h,
    };
    let mut shapes = Vec::new();
    let mut texts = Vec::new();
    let width = |s: &str| text_width(s) * h;

    if n.gaps && sc.configs.len() <= 1 {
        // 面の頂点（玉・鏡・面の形の面・絞り、同じ面は 1 つ）と、ガラス・鏡の中の面の範囲
        let mut verts: Vec<(usize, V3)> = Vec::new();
        let mut inside: Vec<[usize; 2]> = Vec::new();
        let put = |j: usize, p: V3, verts: &mut Vec<(usize, V3)>| {
            if !verts.iter().any(|(k, _)| *k == j) {
                verts.push((j, p));
            }
        };
        for s in &sc.solids {
            put(s.front.surf, s.front.frame.o, &mut verts);
            if s.back.surf != s.front.surf {
                put(s.back.surf, s.back.frame.o, &mut verts);
                inside.push([s.front.surf, s.back.surf]);
            }
        }
        for p in (sc.plates.iter()).filter(|p| p.kind != PlateKind::Evaluation) {
            put(p.face.surf, p.face.frame.o, &mut verts);
        }
        for f in &sc.stops {
            put(f.surf, f.frame.o, &mut verts);
        }
        // プリズムは、光軸が入る点・出る点を端にする（面の頂点は頂点・稜にあり、空気の値と長さがずれる）。その間は測らない
        // （全長にも入れない）
        let mut prisms: Vec<[usize; 2]> = Vec::new();
        for q in &sc.ports {
            verts.retain(|(j, _)| *j != q.surf);
            verts.push((q.surf, q.p));
            if !q.out {
                if let Some(x) = sc.ports.iter().find(|x| x.out && x.surf >= q.surf) {
                    prisms.push([q.surf, x.surf]);
                }
            }
        }
        verts.retain(|(j, _)| *j > 0);
        verts.sort_by_key(|(j, _)| *j);
        // 光の進む向きに進めた位置（負の間隔では戻る）と、その最小・最大。全長は最小から最大まで
        let mut at = 0.0;
        let mut range = [0.0_f64; 2];
        // 端 2 つ・光軸の向き・長さ
        let mut dims: Vec<([f64; 2], [f64; 2], V3, f64)> = Vec::new();
        // ガラスの外の光軸の向き（みな同じなら折り返さない系）
        let mut outer: Vec<V3> = Vec::new();
        for w in verts.windows(2) {
            let ((j, a), (k, c)) = (w[0], w[1]);
            let glass = inside.iter().any(|r| r[0] <= j && k <= r[1]);
            // ガラスの中は頂点の間の長さ（面の偏心・傾きは要素の中の形）、外は光軸に沿った長さ
            let v = sub(c, a);
            let axis = (!glass).then(|| sc.gap_axis(j, k)).flatten();
            let along = axis.map_or_else(|| norm(v), |u| dot(v, u));
            let d = along.abs();
            // プリズムの入る点から出る点までは光軸の長さでないので、全長にも入れない
            if prisms.iter().any(|r| r[0] <= j && k <= r[1]) {
                continue;
            }
            at += along;
            range = [range[0].min(at), range[1].max(at)];
            if let Some(u) = axis.filter(|_| d > 1e-6) {
                dims.push((pr(a), pr(c), u, d));
                outer.push(u);
            }
        }
        let tol = 1e-6 * (hi[0] - lo[0]).abs().max(hi[1] - lo[1]).max(1.0);
        let level_line = |b: &Board, dir: u8, r: [f64; 2], tb: &dyn Fn(usize) -> [f64; 4]| {
            (0..64)
                .find(|&l| b.line_free(dir, l, r) && b.free(tb(l)))
                .unwrap_or(63)
        };
        let draw_dim = |b: &mut Board,
                        shapes: &mut Vec<Shape>,
                        texts: &mut Vec<Text>,
                        p: [f64; 2],
                        q: [f64; 2],
                        u: V3,
                        s: String| {
            // 光軸の向きが横に近ければ横、縦に近ければ縦の寸法（端は偏心で光軸から外れるので、端を結んだ向きは見ない）
            let u = pr(u);
            let across = u[0].abs() >= u[1].abs();
            let i = if across { 0 } else { 1 };
            if (q[i] - p[i]).abs() < tol {
                return;
            }
            let w = width(&s);
            if across {
                // 横の寸法: 図の下の段
                let (x0, x1) = (p[0].min(q[0]), p[0].max(q[0]));
                let mx = 0.5 * (x0 + x1);
                let y_of = |l: usize| lo[1] - gap - l as f64 * step;
                // 寸法より文字が広ければ、文字は線の右の外に
                let outside = w + 0.8 * h > x1 - x0;
                let tb = |l: usize| {
                    let y = y_of(l);
                    if outside {
                        [x1 + 0.4 * h, y - 0.5 * h, x1 + 0.4 * h + w, y + 0.5 * h]
                    } else {
                        [mx - w / 2.0, y + 0.2 * h, mx + w / 2.0, y + 1.2 * h]
                    }
                };
                let reach = if outside { x1 + 0.4 * h + w } else { x1 };
                let l = level_line(b, 0, [x0, reach], &tb);
                let y = y_of(l);
                shapes.push(line(vec![p, [p[0], y - 0.3 * h]]));
                shapes.push(line(vec![q, [q[0], y - 0.3 * h]]));
                shapes.push(line(vec![[x0, y], [x1, y]]));
                let al = (0.6 * h).min(0.45 * (x1 - x0));
                shapes.push(arrow([x0, y], [x1, y], al));
                shapes.push(arrow([x1, y], [x0, y], al));
                let t = tb(l);
                b.boxes.push(t);
                b.lines.push((0, l, [x0, reach]));
                texts.push(Text {
                    pos: [t[0], t[1]],
                    text: s,
                    h,
                });
            } else {
                // 縦の寸法: 図の右の段
                let (y0, y1) = (p[1].min(q[1]), p[1].max(q[1]));
                let my = 0.5 * (y0 + y1);
                let x_of = |l: usize| hi[0] + gap + l as f64 * (step + w);
                // 寸法より文字が高ければ、文字は線の下の外に
                let outside = 1.6 * h > y1 - y0;
                let tb = |l: usize| {
                    let x = x_of(l);
                    if outside {
                        [x - w / 2.0, y0 - 1.4 * h, x + w / 2.0, y0 - 0.4 * h]
                    } else {
                        [x + 0.3 * h, my - h / 2.0, x + 0.3 * h + w, my + h / 2.0]
                    }
                };
                let reach = if outside { y0 - 1.4 * h } else { y0 };
                let l = level_line(b, 1, [reach, y1], &tb);
                let x = x_of(l);
                shapes.push(line(vec![p, [x + 0.3 * h, p[1]]]));
                shapes.push(line(vec![q, [x + 0.3 * h, q[1]]]));
                shapes.push(line(vec![[x, y0], [x, y1]]));
                let al = (0.6 * h).min(0.45 * (y1 - y0));
                shapes.push(arrow([x, y0], [x, y1], al));
                shapes.push(arrow([x, y1], [x, y0], al));
                let t = tb(l);
                b.boxes.push(t);
                b.lines.push((1, l, [reach, y1]));
                texts.push(Text {
                    pos: [t[0], t[1]],
                    text: s,
                    h,
                });
            }
        };
        for (p, q, u, d) in &dims {
            draw_dim(
                &mut b,
                &mut shapes,
                &mut texts,
                *p,
                *q,
                *u,
                fmt_len(*d, n.digits),
            );
        }
        if let (Some(f), Some(l)) = (verts.first(), verts.last()) {
            if verts.len() > 2 {
                let (mut p, mut q) = (pr(f.1), pr(l.1));
                let mut total = range[1] - range[0];
                let u0 = outer.first().copied().or_else(|| sc.gap_axis(f.0, l.0));
                let straight = u0.filter(|u| {
                    let flat = pr(*u)[1].abs() < 1e-6;
                    flat && outer.iter().all(|v| dot(*u, *v).abs() > 1.0 - 1e-9)
                });
                // 戻らない系は両端の間の長さ（チルトしたレンズの中は光軸に沿った長さが頂点の間より短い）。ガラスの中で
                // 折り返す系（裏面鏡）もあるので、ガラスの中も含めて見る
                let ahead = |u: &V3| {
                    let mut steps = sc.axes[f.0..l.0].iter().flatten();
                    steps.all(|x| dot(*u, x.dir) > 0.0)
                };
                // 光軸がみな横で同じ向きなら寸法線、ほか（折り返す系・往復する系）は図の下に文字だけ。往復する系の両端の間は
                // 全長でなく、同じ所に来ることもある
                let straight = straight.filter(ahead);
                if let Some(u) = straight.filter(|_| prisms.is_empty()) {
                    // 絞りがレンズの中や後ろにある系（先頭の面の後に戻る負の間隔）もあるので、端は並びでなく位置で決める
                    let at = |v: &&(usize, V3)| dot(v.1, u);
                    let ends = verts.iter().min_by(|a, b| at(a).total_cmp(&at(b)));
                    let ends = ends.zip(verts.iter().max_by(|a, b| at(a).total_cmp(&at(b))));
                    if let Some((a, b)) = ends {
                        (p, q) = (pr(a.1), pr(b.1));
                        total = dot(sub(b.1, a.1), u);
                    }
                }
                let word = match n.english {
                    true => "Total track".to_string(),
                    false => lensbench_core::i18n::tr("Total track"),
                };
                let s = format!("{word} {}", fmt_len(total, n.digits));
                if let Some(u) = straight {
                    draw_dim(&mut b, &mut shapes, &mut texts, p, q, u, s);
                } else {
                    let low = b.boxes.iter().map(|q| q[1]).fold(lo[1], f64::min);
                    let w = width(&s);
                    let t = (0..64)
                        .map(|k| {
                            let y = low - gap - h - k as f64 * step;
                            [lo[0], y, lo[0] + w, y + h]
                        })
                        .find(|t| b.free(*t))
                        .unwrap_or([lo[0], low - gap - h, lo[0] + w, low - gap]);
                    b.boxes.push(t);
                    texts.push(Text {
                        pos: [t[0], t[1]],
                        text: s,
                        h,
                    });
                }
            }
        }
    }

    // 品の名前・型番: 図の上と下へ交互に（空いた段を探す）
    let mut labels: Vec<(f64, [f64; 2], [f64; 2], &NoteLabel)> = Vec::new();
    for lb in &n.labels {
        // 玉・鏡の形を先に。無ければ面の形（範囲が像面まで続くビームスプリッターの枝で像面を指さない）
        let hit = |s: &&Shape, layers: &[Layer]| match &lb.mech {
            Some(m) => s.layer == Layer::Mech && &s.name == m,
            None => {
                layers.contains(&s.layer)
                    && s.surfs
                        .is_some_and(|r| lb.surfs.iter().any(|q| r[0] <= q[1] && q[0] <= r[1]))
            }
        };
        let mut mine: Vec<&Shape> = base
            .iter()
            .filter(|s| hit(s, &[Layer::Lens, Layer::Mirror]))
            .collect();
        if mine.is_empty() {
            mine = base.iter().filter(|s| hit(s, &[Layer::Surface])).collect();
        }
        let pts: Vec<[f64; 2]> = mine
            .iter()
            .flat_map(|s| s.pts.iter().copied())
            .filter(|p| p[0].is_finite() && p[1].is_finite())
            .collect();
        if pts.is_empty() {
            continue;
        }
        let cx = pts.iter().map(|p| p[0]).sum::<f64>() / pts.len() as f64;
        // 縦の線 x = cx が形の縁と交わる高さ（斜めの鏡でも縁から引き出す）。交わらなければ最も上・下の点の高さ
        let mut ys: Vec<f64> = Vec::new();
        for s in &mine {
            let k = s.pts.len();
            let m = if s.closed { k } else { k.saturating_sub(1) };
            for i in 0..m {
                let (a, c) = (s.pts[i], s.pts[(i + 1) % k]);
                if (a[0] - cx) * (c[0] - cx) <= 0.0 && a[0] != c[0] {
                    ys.push(a[1] + (c[1] - a[1]) * (cx - a[0]) / (c[0] - a[0]));
                } else if a[0] == cx {
                    ys.push(a[1]);
                }
            }
        }
        ys.retain(|y| y.is_finite());
        let all = || pts.iter().map(|p| p[1]);
        let top = ys
            .iter()
            .copied()
            .reduce(f64::max)
            .unwrap_or_else(|| all().fold(f64::MIN, f64::max));
        let bot = ys
            .iter()
            .copied()
            .reduce(f64::min)
            .unwrap_or_else(|| all().fold(f64::MAX, f64::min));
        labels.push((cx, [cx, top], [cx, bot], lb));
    }
    labels.sort_by(|a, c| a.0.total_cmp(&c.0));
    let low = b.boxes.iter().map(|q| q[1]).fold(lo[1], f64::min);
    for (i, (cx, top, bot, lb)) in labels.into_iter().enumerate() {
        let w = width(&lb.text);
        let up = |l: usize| {
            let y = hi[1] + gap + l as f64 * step;
            [cx - w / 2.0, y, cx + w / 2.0, y + h]
        };
        let down = |l: usize| {
            let y = low - gap - l as f64 * step;
            [cx - w / 2.0, y - h, cx + w / 2.0, y]
        };
        // 近い側へ。上下の近さが同じくらいなら交互に
        let (du, dd) = (hi[1] - top[1], bot[1] - lo[1]);
        let first_up = if (du - dd).abs() < 0.25 * (hi[1] - lo[1]) {
            i % 2 == 0
        } else {
            du < dd
        };
        let mut pick = None;
        'find: for l in 0..64 {
            for upward in [first_up, !first_up] {
                let t = if upward { up(l) } else { down(l) };
                if b.free(t) {
                    pick = Some((t, upward));
                    break 'find;
                }
            }
        }
        let (t, upward) = pick.unwrap_or((up(64), true));
        b.boxes.push(t);
        let (anchor, end) = if upward {
            (top, [cx, t[1] - 0.15 * h])
        } else {
            (bot, [cx, t[3] + 0.15 * h])
        };
        shapes.push(line(vec![anchor, end]));
        texts.push(Text {
            pos: [t[0], t[1]],
            text: lb.text.clone(),
            h,
        });
    }
    (shapes, texts)
}
