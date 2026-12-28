//! 状態・光束・経路を重ねた図の、名前と色の一覧（図の上の端）
//!
//! 名前は左から並べて折り返し、図の上に [`ROWS`] 行までの帯を取る。図はこの帯の下に収める（[`crate::view2d::fit`] の
//! `top`、[`crate::view3d::Cam::top`]）ので、数が多くても玉・光線に重ならない。入らない名前は「ほか N」にまとめ、
//! 帯を指している間だけ全部の名前を図の上に広げる。

use crate::color::Rgba;
use crate::geom::{v2, Align, Rect2, V2};
use crate::plot::wrap_in;
use crate::prim::{Font, Prim, Text};
use crate::view2d::{Measure, LABEL_EDGE, LOW_FIGURE};

/// 帯の行の数の上限（低い図では 1 行）
pub const ROWS: usize = 2;

/// 断り 1 つの行の数の上限
const NOTE_LINES: usize = 4;

const FONT: Font = Font::Prop(11.0);
/// 図の端との間・行の高さ・色の線の幅（後ろの間も）・名前どうしの間 [px]
const EDGE: f32 = 10.0;
const LINE: f32 = 15.0;
const MARK: f32 = 18.0;
const GAP: f32 = 12.0;

/// 並べた一覧
#[derive(Debug, Clone, Default)]
pub struct Legend {
    /// 名前の左上（色の線はその左）・色の番号・字
    items: Vec<(V2, usize, String)>,
    /// 「ほか N」の左上と字
    more: Option<(V2, String)>,
    /// 一覧の下の行（[`Legend::with_note`]）の左上と字
    notes: Vec<(V2, String)>,
    /// 全部を広げているときの下地
    back: Option<Rect2>,
    /// 図の上に空ける高さ [px]（重ねていなければ 0）。広げても変わらない
    pub height: f32,
}

impl Legend {
    /// 名前 names を図の矩形 rect に並べる。hover はポインタ、more は入らない数の字（「ほか N」）を作る
    pub fn new(
        names: &[String],
        rect: Rect2,
        hover: Option<V2>,
        measure: &mut Measure,
        more: &dyn Fn(usize) -> String,
    ) -> Legend {
        if names.len() < 2 {
            return Legend::default();
        }
        let rows = if rect.height() < LOW_FIGURE { 1 } else { ROWS };
        let mut out = lay(names, rect, rows, measure, more);
        let strip = Rect2::from_min_size(rect.min, v2(rect.width(), out.height));
        let inside = |q: V2| {
            (strip.left()..strip.right()).contains(&q.x)
                && (strip.top()..strip.bottom()).contains(&q.y)
        };
        if out.more.is_some() && hover.is_some_and(inside) {
            let all = lay(names, rect, usize::MAX, measure, more);
            out.items = all.items;
            out.more = None;
            out.back = Some(Rect2::from_min_size(rect.min, v2(rect.width(), all.height)));
        }
        out
    }

    /// 一覧の下（一覧が無ければ図の上の端）に、断り text を足す（図の幅で折り返し、帯もその分だけ高くする。
    /// 重ねて足せる。図の高さの 1/4 か [`NOTE_LINES`] 行を超える分は …）。rect は [`Legend::new`] と同じ
    pub fn with_note(mut self, text: &str, rect: Rect2, measure: &mut Measure) -> Legend {
        let max = ((rect.height() / 4.0 / LINE) as usize).clamp(1, NOTE_LINES);
        for t in wrap_in(FONT, text, rect.width() - 2.0 * EDGE, max, measure) {
            let top = self.height.max(EDGE);
            self.notes.push((rect.min + v2(EDGE, top), t));
            self.height = top + LINE;
        }
        self
    }

    /// 図の矩形 rect から、一覧の帯を除いた所（要素の名前・寸法を置く範囲。図の端から離す分は、一覧の行の間で足りる）
    pub fn below(&self, rect: Rect2) -> Rect2 {
        let under = (self.height - LABEL_EDGE).max(0.0);
        let top = (rect.top() + under).min(rect.bottom());
        Rect2::from_min_max(v2(rect.left(), top), rect.max)
    }

    /// 塗る形。series は番号の色、ink は字、back は広げたときの下地
    pub fn prims(&self, series: &dyn Fn(usize) -> Rgba, ink: Rgba, back: Rgba) -> Vec<Prim<'_>> {
        let text = |pos: V2, t: &str| {
            Prim::Text(Text {
                pos,
                align: [Align::Min, Align::Min],
                text: t.to_string().into(),
                font: FONT,
                color: ink,
            })
        };
        let notes = self.notes.iter().map(|(p, t)| text(*p, t));
        let mut out: Vec<Prim> = notes.collect();
        out.extend(self.back.map(|r| Prim::Fill(r, back)));
        for (p, k, name) in &self.items {
            let q = *p + v2(-MARK, 6.0);
            let end = q + v2(14.0, 0.0);
            out.push(match crate::rays::dash(*k) {
                None => Prim::Seg([q, end], series(*k), 2.0),
                Some([on, off]) => Prim::Dashed(vec![q, end], series(*k), 2.0, on, off),
            });
            out.push(text(*p, name));
        }
        out.extend(self.more.iter().map(|(p, t)| text(*p, t)));
        out
    }
}

/// rows 行までに並べる。測るのは入る分だけ（状態が何百あっても毎フレームの手間は変わらない）
fn lay(
    names: &[String],
    rect: Rect2,
    rows: usize,
    measure: &mut Measure,
    more: &dyn Fn(usize) -> String,
) -> Legend {
    let left = rect.left() + EDGE;
    let right = (rect.right() - EDGE).max(left + MARK + 1.0);
    let mut out = Legend::default();
    // 次に置く左端と行
    let (mut x, mut row) = (left, 0);
    let y = |row: usize| rect.top() + EDGE + LINE * row as f32;
    for (k, name) in names.iter().enumerate() {
        let name = elide(name, right - left - MARK, measure);
        let w = MARK + measure(&name, FONT).x;
        if x > left && x + w > right {
            if row + 1 == rows {
                break;
            }
            (x, row) = (left, row + 1);
        }
        out.items.push((v2(x + MARK, y(row)), k, name));
        x += w + GAP;
    }
    // 「ほか N」が最後の行に入るまで、後ろの名前を外す
    while out.items.len() < names.len() {
        let t = more(names.len() - out.items.len());
        if x == left || x + measure(&t, FONT).x <= right {
            out.more = Some((v2(x, y(row)), t));
            break;
        }
        let Some((p, ..)) = out.items.pop() else {
            break;
        };
        x = p.x - MARK;
    }
    out.height = EDGE + LINE * (row + 1) as f32;
    out
}

/// 幅 w に入らない名前は後ろを … にする
fn elide(name: &str, w: f32, measure: &mut Measure) -> String {
    if measure(name, FONT).x <= w {
        return name.to_string();
    }
    let cut: Vec<char> = name.chars().collect();
    let short = |n: usize| cut[..n].iter().collect::<String>() + "…";
    // 入る一番長い所
    let (mut lo, mut hi) = (0, cut.len());
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if measure(&short(mid), FONT).x <= w {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    short(lo)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure(t: &str, _: Font) -> V2 {
        v2(6.0 * t.chars().count() as f32, 13.0)
    }

    fn names(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("state {i}")).collect()
    }

    fn legend(names: &[String], w: f32, h: f32, at: Option<V2>) -> Legend {
        let r = Rect2::from_min_size(v2(100.0, 50.0), v2(w, h));
        Legend::new(names, r, at, &mut measure, &|n| format!("{n} more"))
    }

    /// 帯は 2 行（低い図は 1 行）まで。名前は図の幅に収まり、出した数と「ほか N」の和は全部の数
    #[test]
    fn fits_in_the_strip() {
        for n in [2, 3, 16, 200] {
            for (w, h) in [
                (640.0, 400.0),
                (300.0, 400.0),
                (300.0, 100.0),
                (60.0, 300.0),
            ] {
                let l = legend(&names(n), w, h, None);
                let rows = if h < LOW_FIGURE { 1.0 } else { 2.0 };
                assert!(l.height <= EDGE + rows * LINE, "{n} {w} {h}");
                for (p, _, t) in &l.items {
                    assert!(p.x + measure(t, FONT).x <= 100.0 + w - EDGE + 0.1, "{t}");
                    assert!(p.y + LINE <= 50.0 + l.height + 0.1, "{t}");
                }
                let rest = n - l.items.len();
                let more = l.more.as_ref().map(|m| m.1.clone());
                assert_eq!(more, (rest > 0).then(|| format!("{rest} more")));
            }
        }
        assert_eq!(legend(&names(1), 640.0, 400.0, None).height, 0.0);
        assert_eq!(legend(&names(16), 1200.0, 400.0, None).items.len(), 16);
    }

    /// 入らない名前があるときだけ、帯を指すと全部の名前が出る。空ける高さは変わらない（図が動かない）
    #[test]
    fn hovering_the_strip_shows_every_name() {
        let all = names(40);
        let l = legend(&all, 300.0, 400.0, None);
        let on = legend(&all, 300.0, 400.0, Some(v2(120.0, 60.0)));
        assert!(l.items.len() < 40 && l.back.is_none());
        let got: Vec<&String> = on.items.iter().map(|i| &i.2).collect();
        assert_eq!(got, all.iter().collect::<Vec<_>>());
        assert_eq!(on.height, l.height);
        assert!(on.back.is_some_and(|b| b.height() > l.height));
        let under = legend(&all, 300.0, 400.0, Some(v2(120.0, 200.0)));
        assert_eq!(under.items.len(), l.items.len());
        assert!(legend(&names(3), 640.0, 400.0, Some(v2(120.0, 60.0)))
            .back
            .is_none());
    }

    /// 断りの行は一覧の下（無ければ上の端）に出て、帯はその分だけ高い。長い字は図の幅で折り返し、低い図では切る
    #[test]
    fn a_note_goes_under_the_names() {
        let r = Rect2::from_min_size(v2(100.0, 50.0), v2(300.0, 400.0));
        for n in [0, 1, 3, 40] {
            let l = legend(&names(n), 300.0, 400.0, None);
            let low = l.items.iter().map(|i| i.0.y + LINE).fold(50.0, f32::max);
            let old = l.height;
            let l = l.with_note(&"x".repeat(200), r, &mut measure);
            let (p, t) = l.notes[0].clone();
            assert!(p.y >= low && p.y + LINE <= 50.0 + l.height, "{n}");
            assert!(l.height > old && p.x + measure(&t, FONT).x <= 390.0, "{n}");
            let c = Rgba::hex(0);
            let drawn = l.prims(&|_| c, c, c);
            let has = |x: &Prim| matches!(x, Prim::Text(x) if x.text == t);
            assert!(drawn.iter().any(has), "{n}");
            // もう 1 行は、その下に
            let two = l.clone().with_note("y", r, &mut measure);
            let end = &two.notes[l.notes.len()];
            assert!(end.0.y >= l.notes.last().unwrap().0.y + LINE && two.height > l.height);
        }
        let words = ["F 12.3456 mm"; 12].join(", ");
        let l = Legend::default().with_note(&words, r, &mut measure);
        let all: Vec<&str> = l.notes.iter().map(|n| n.1.as_str()).collect();
        assert!(all.len() > 1 && all.join(" ") == words, "{all:?}");
        let low = Rect2::from_min_size(r.min, v2(300.0, 60.0));
        let l = Legend::default().with_note(&words, low, &mut measure);
        assert!(l.notes.len() == 1 && l.notes[0].1.ends_with('…'));
    }

    /// 色の線は図の光線と同じ種類（9 つ目から破線）
    #[test]
    fn marks_are_drawn_like_the_rays() {
        let l = legend(&names(16), 1200.0, 400.0, None);
        let c = Rgba::hex(0);
        for (i, p) in l.prims(&|_| c, c, c).iter().step_by(2).enumerate() {
            let on = crate::rays::dash(i).map(|d| d[0]);
            match p {
                Prim::Seg(..) => assert_eq!(on, None, "{i}"),
                Prim::Dashed(_, _, _, a, _) => assert_eq!(on, Some(*a), "{i}"),
                _ => panic!("{i}: {p:?}"),
            }
        }
    }

    /// 図の幅より長い名前は … で切る
    #[test]
    fn long_names_are_cut() {
        let l = legend(&["x".repeat(500), "b".into()], 300.0, 400.0, None);
        assert!(l.items[0].2.ends_with('…'));
        assert!(measure(&l.items[0].2, FONT).x <= 300.0 - 2.0 * EDGE - MARK);
        assert_eq!(l.items[1].2, "b");
    }
}
