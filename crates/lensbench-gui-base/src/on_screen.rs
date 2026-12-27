//! 窓を画面に収める: 起こしたときと、表示の拡大率・モニター・タスクバーの場所が変わったときに、窓をタスクバーを除いた範囲
//! （作業領域）の中へ動かし、入らなければ縮める。GUI のツールキットに依らない。
//!
//! 変わったときだけ直すので、利用者がわざと画面の外へはみ出させた窓は、そのままにする。拡大率を戻したら（その間に
//! 利用者が窓を動かしも大きさを変えもしなければ）、直す前の大きさと位置に戻す

/// `[左, 上, 右, 下]`
pub type Rect = [f32; 4];

/// 変わった後、この秒数の間は見直す。大きさは OS と画面の部品が何度かに分けて変えるので、1 回では決まらない
const SETTLE: f64 = 1.0;

/// これより小さいずれは直さない（拡大率の割り算の丸め）
const SLACK: f32 = 2.0;

/// 今の窓。`outer`・`inner`・`work` は、同じ画面の座標（画素でも論理座標でもよい）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// 枠を含む窓。Windows の枠には、左右と下の見えない縁が入る
    pub outer: Rect,
    /// 中身
    pub inner: Rect,
    /// 窓のあるモニターの作業領域
    pub work: Rect,
    /// 表示の拡大率
    pub scale: f32,
}

/// 拡大率を変える前の窓と、直した後の窓
#[derive(Debug, Clone, Copy)]
struct Before {
    scale: f32,
    work: Rect,
    outer: Rect,
    fitted: Rect,
}

/// 窓 1 つの見張り
#[derive(Debug, Default)]
pub struct Keeper {
    /// 前に見た作業領域と拡大率、そのときの窓
    last: Option<Place>,
    before: Option<Before>,
    /// 見直しを終える時刻
    until: f64,
    /// 戻す先（拡大率を戻したとき）
    back: Option<Rect>,
    /// 利用者が窓を引きずっている間に変わった: 置いた所から動かさず、大きさだけ収める
    by_hand: bool,
}

fn size(r: Rect) -> [f32; 2] {
    [r[2] - r[0], r[3] - r[1]]
}

fn near(a: &[f32], b: &[f32]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= SLACK)
}

/// 窓 p を作業領域に収めた枠。by_hand なら左上を動かさない
fn fit(p: &Place, by_hand: bool) -> Rect {
    // 見えない縁は、画面の外に出ていてよい
    let edge = ((size(p.outer)[0] - size(p.inner)[0]) / 2.0).max(0.0);
    let seen = [
        p.outer[0] + edge,
        p.outer[1],
        p.outer[2] - edge,
        p.outer[3] - edge,
    ];
    let (s, w) = (size(seen), size(p.work));
    let mut to = [0.0; 4];
    for k in 0..2 {
        let len = s[k].min(w[k]);
        let at = if by_hand {
            seen[k]
        } else {
            seen[k].min(p.work[k + 2] - len).max(p.work[k])
        };
        (to[k], to[k + 2]) = (at, at + len);
    }
    [to[0] - edge, to[1], to[2] + edge, to[3] + edge]
}

impl Keeper {
    /// 画面を描くたび（窓の様子が変わるたび）に呼ぶ。窓を動かすなら、動かした後の枠。最大化・最小化・全画面の間は呼ばない。
    /// now は時刻（秒）、dragged は利用者が窓を引きずっている（かもしれない）間
    pub fn look(&mut self, p: Place, now: f64, dragged: bool) -> Option<Rect> {
        let same = |a: &Place| near(&a.work, &p.work) && (a.scale - p.scale).abs() < 1e-3;
        let old = self.last.filter(|a| !same(a));
        if self.last.is_none() || old.is_some() {
            if dragged {
                self.by_hand = true;
                return None;
            }
            self.until = now + SETTLE;
            self.back = None;
            if let Some(old) = old {
                self.changed(old, &p);
            }
        } else if now >= self.until {
            (self.back, self.by_hand) = (None, false);
            self.last = Some(p);
            return None;
        } else if dragged {
            // 見直しの間に動かし始めた: 利用者に任せる
            self.until = now;
            return None;
        }
        let to = self.back.unwrap_or_else(|| fit(&p, self.by_hand));
        self.last = Some(Place { outer: to, ..p });
        if let Some(b) = &mut self.before {
            b.fitted = to;
        }
        (!near(&to, &p.outer)).then_some(to)
    }

    /// 次の [`Keeper::look`] で見る変わり方は、利用者が窓を動かしたためか。引きずっている間かどうかが分からない部品で、
    /// `dragged` の代わりに使う
    pub fn by_hand(&mut self, yes: bool, now: f64) {
        if yes || now >= self.until {
            self.by_hand = yes;
        }
    }

    /// 見直しの途中か（途中なら、続けて [`Keeper::look`] を呼ぶ）
    pub fn settling(&self, now: f64) -> bool {
        self.by_hand || now < self.until
    }

    /// 前に見た所 old から、拡大率か作業領域が変わった
    fn changed(&mut self, old: Place, p: &Place) {
        // 直した後に利用者が窓を動かすか大きさを変えていれば、直す前には戻さない
        let kept = (self.before).filter(|b| near(&b.fitted, &old.outer) && !self.by_hand);
        let b = kept.unwrap_or(Before {
            scale: old.scale,
            work: old.work,
            outer: old.outer,
            fitted: old.outer,
        });
        if (b.scale - p.scale).abs() < 1e-3 && near(&b.work, &p.work) {
            (self.back, self.before) = (Some(b.outer), None);
        } else {
            self.before = (!self.by_hand).then_some(b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1920×1080 の画面の、下 48 点（論理）がタスクバー
    fn work(scale: f32) -> Rect {
        [0.0, 0.0, 1920.0, 1080.0 - 48.0 * scale]
    }

    /// 左右と下に 8 画素の見えない縁、上に 31 画素の題の帯
    fn at(outer: Rect, scale: f32) -> Place {
        let [l, t, r, b] = outer;
        let inner = [l + 8.0, t + 31.0, r - 8.0, b - 8.0];
        Place {
            outer,
            inner,
            work: work(scale),
            scale,
        }
    }

    /// 縁を除いた、見えている窓
    fn seen(r: Rect) -> Rect {
        [r[0] + 8.0, r[1], r[2] - 8.0, r[3] - 8.0]
    }

    fn inside(r: Rect, w: Rect) -> bool {
        let s = seen(r);
        s[0] >= w[0] && s[1] >= w[1] && s[2] <= w[2] && s[3] <= w[3]
    }

    /// 起こしたとき: 画面の外にはみ出した窓は中へ、大きすぎる窓は縮める。入っている窓は動かさない
    #[test]
    fn a_window_starts_inside_the_work_area() {
        for (scale, r, size_kept) in [
            // 150 % で起こすと右下へ出た位置
            (1.5, [461.0, 150.0, 2389.0, 1247.0], false),
            (1.25, [375.0, 125.0, 2242.0, 1200.0], false),
            (1.0, [900.0, 300.0, 2100.0, 900.0], true),
        ] {
            let to = Keeper::default().look(at(r, scale), 0.0, false).unwrap();
            assert!(inside(to, work(scale)), "{scale} {to:?}");
            assert_eq!(size(to) == size(r), size_kept, "{scale} {to:?}");
        }
        for r in [
            [300.0, 100.0, 1500.0, 900.0],
            // 左端に寄せた窓（見えない縁は画面の外）
            [-8.0, 0.0, 968.0, 1040.0],
        ] {
            assert_eq!(Keeper::default().look(at(r, 1.0), 0.0, false), None);
        }
    }

    /// 起こしたまま 100 → 150 → 100 %: 150 % では中に収まり、戻すと元の大きさと位置になる
    #[test]
    fn a_scale_change_and_back() {
        let mut k = Keeper::default();
        let r = [100.0, 60.0, 1616.0, 959.0];
        assert_eq!(k.look(at(r, 1.0), 0.0, false), None);
        assert_eq!(k.look(at(r, 1.0), 5.0, false), None);
        for (n, scale) in [(1.0, 1.25), (2.0, 1.5)] {
            // OS が拡大率の分だけ広げた窓
            let big = [100.0, 60.0, 2374.0, 1390.0];
            let to = k.look(at(big, scale), 10.0 * n, false).unwrap();
            assert!(inside(to, work(scale)));
            assert_eq!(k.look(at(to, scale), 10.0 * n + 0.1, false), None);
            // 部品が後から大きさを送り直しても、もう 1 度収める
            assert_eq!(k.look(at(big, scale), 10.0 * n + 0.2, false), Some(to));
            assert_eq!(k.look(at(to, scale), 10.0 * n + 5.0, false), None);
        }
        let small = [0.0, 0.0, 1296.0, 700.0];
        assert_eq!(k.look(at(small, 1.0), 30.0, false), Some(r));
        assert_eq!(k.look(at(r, 1.0), 30.1, false), None);
    }

    /// 収めた後に利用者が大きさを変えたら、拡大率を戻しても前の大きさにはしない
    #[test]
    fn a_size_chosen_by_hand_stays() {
        let mut k = Keeper::default();
        let r = [100.0, 60.0, 1616.0, 959.0];
        k.look(at(r, 1.0), 0.0, false);
        k.look(at(r, 1.0), 5.0, false);
        k.look(at([100.0, 60.0, 2374.0, 1390.0], 1.5), 10.0, false);
        let mine = [50.0, 50.0, 1200.0, 800.0];
        assert_eq!(k.look(at(mine, 1.5), 20.0, false), None);
        let back = [50.0, 50.0, 820.0, 550.0];
        assert_eq!(k.look(at(back, 1.0), 30.0, false), None);
    }

    /// タスクバーが高くなった間に利用者が窓を動かしたら、タスクバーが戻っても、前の位置へは飛ばない
    #[test]
    fn a_window_moved_by_hand_stays_when_the_work_area_comes_back() {
        let bar = |outer: Rect, bar: f32| Place {
            work: [0.0, 0.0, 1920.0, 1080.0 - bar],
            ..at(outer, 1.0)
        };
        let r = [100.0, 60.0, 1100.0, 760.0];
        for mine in [[800.0, 200.0, 1800.0, 900.0], r] {
            let mut k = Keeper::default();
            for (outer, b, t) in [
                (r, 48.0, 0.0),
                (r, 48.0, 5.0),
                (r, 90.0, 10.0),
                (r, 90.0, 15.0),
                (mine, 90.0, 100.0),
            ] {
                assert_eq!(k.look(bar(outer, b), t, false), None);
            }
            assert_eq!(k.look(bar(mine, 48.0), 200.0, false), None);
        }
    }

    /// 画面の端で離したタブの窓（大半が画面の外）は、大きさを保ったまま中へ動かす。その後に利用者が外へ動かしたらそのまま
    #[test]
    fn a_window_released_at_the_edge_moves_inside() {
        let mut k = Keeper::default();
        let r = [1880.0, 990.0, 2616.0, 1590.0];
        let to = k.look(at(r, 1.0), 3.0, false).unwrap();
        assert!(inside(to, work(1.0)), "{to:?}");
        assert_eq!(size(to), size(r));
        assert_eq!(k.look(at(to, 1.0), 9.0, false), None);
        assert_eq!(k.look(at(r, 1.0), 12.0, false), None);
    }

    /// 何も変わらなければ、画面の外へ引きずった窓はそのまま。引きずって別のモニターへ移したときは、離してから大きさだけ収める
    #[test]
    fn a_window_dragged_by_the_user_stays_where_it_is() {
        let mut k = Keeper::default();
        k.look(at([100.0, 60.0, 1616.0, 959.0], 1.0), 0.0, false);
        let out = [1200.0, 500.0, 2716.0, 1399.0];
        for (t, held) in [(5.0, true), (6.0, false), (7.0, false)] {
            assert_eq!(k.look(at(out, 1.0), t, held), None);
        }
        let big = [700.0, 300.0, 2974.0, 1650.0];
        assert_eq!(k.look(at(big, 1.5), 8.0, true), None);
        assert!(k.settling(8.0));
        let to = k.look(at(big, 1.5), 9.0, false).unwrap();
        assert_eq!([to[0], to[1]], [700.0, 300.0]);
        assert!(near(&size(seen(to)), &size(work(1.5))));
        assert_eq!(k.look(at(to, 1.5), 9.5, false), None);
        assert_eq!(k.look(at(to, 1.5), 20.0, false), None);
        assert!(!k.settling(20.0));
    }
}
