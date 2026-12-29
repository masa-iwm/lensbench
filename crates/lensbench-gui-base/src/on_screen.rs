//! 窓を画面に収める: 起こしたときと、表示の拡大率・モニター・タスクバーの場所が変わったときに、窓をタスクバーを除いた範囲
//! （作業領域）の中へ動かし、入らなければ縮める。GUI のツールキットに依らない。
//!
//! 変わったときだけ直すので、利用者がわざと画面の外へはみ出させた窓は、そのままにする。拡大率を戻したら（その間に
//! 利用者が窓を動かしも大きさを変えもしなければ）、直す前の大きさと位置に戻す

/// `[左, 上, 右, 下]`
pub type Rect = [f32; 4];

/// 変わった後、この秒数の間は見直す。大きさは OS と画面の部品が何度かに分けて変えるので、1 回では決まらない
const SETTLE: f64 = 1.0;

/// 見直しを終えた後、この秒数の間に初めて見た窓は、直した結果とみる（後から見たときは、利用者が動かしたかもしれない）
const LANDED: f64 = 0.5;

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
    /// 見直しの間に縮めた向き（横・縦）と、そのときの枠の厚み
    cut: [bool; 2],
    frame: [f32; 2],
    /// 見直しの途中（終わったときの窓をまだ見ていない）
    open: bool,
    /// 引きずって離した所（出した直後の見直しの間だけ）
    spot: Option<[f32; 2]>,
}

/// 枠の厚み（横・縦）
fn frame(p: &Place) -> [f32; 2] {
    let (o, i) = (size(p.outer), size(p.inner));
    [o[0] - i[0], o[1] - i[1]]
}

fn size(r: Rect) -> [f32; 2] {
    [r[2] - r[0], r[3] - r[1]]
}

fn near(a: &[f32], b: &[f32]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= SLACK)
}

/// 長さ len の物の始まり at を、範囲 lo〜hi の中へ（入らなければ頭を揃える）
fn into(at: f32, len: f32, lo: f32, hi: f32) -> f32 {
    at.min(hi - len).max(lo)
}

/// 左上 at・大きさ size の窓を、大きさのまま作業領域 work の中へ動かした左上
pub fn move_in(at: [f32; 2], size: [f32; 2], work: Rect) -> [f32; 2] {
    [0, 1].map(|k| into(at[k], size[k], work[k], work[k + 2]))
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
            into(seen[k], len, p.work[k], p.work[k + 2])
        };
        (to[k], to[k + 2]) = (at, at + len);
    }
    [to[0] - edge, to[1], to[2] + edge, to[3] + edge]
}

impl Keeper {
    /// 引きずって離した所 at に出す窓の見張り。at は画面の座標
    pub fn dropped(at: [f32; 2]) -> Keeper {
        Keeper {
            spot: Some(at),
            ..Keeper::default()
        }
    }

    /// 収める先のモニターを決める範囲。出した直後は、窓の大半が隣のモニターに載っていても、離した所のあるモニターに収める
    pub fn anchor(&self, outer: Rect) -> Rect {
        self.spot.map_or(outer, |[x, y]| [x, y, x + 1.0, y + 1.0])
    }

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
            (self.cut, self.frame, self.open) = ([false; 2], frame(&p), true);
            if let Some(old) = old {
                self.changed(old, &p);
            }
        } else if now >= self.until {
            // OS が決めた枠は、送った枠と少し違うことがある。落ち着いた枠を、利用者が動かしたかを見る元にする
            if let Some(b) =
                (self.before.as_mut()).filter(|_| self.open && now < self.until + LANDED)
            {
                b.fitted = p.outer;
            }
            (self.back, self.by_hand, self.open) = (None, false, false);
            self.spot = None;
            self.last = Some(p);
            return None;
        } else if dragged {
            // 見直しの間に動かし始めた: 利用者に任せる
            (self.until, self.open, self.spot) = (now, false, None);
            return None;
        }
        let to = self.back.unwrap_or_else(|| self.fit(&p));
        self.last = Some(Place { outer: to, ..p });
        if let Some(b) = &mut self.before {
            b.fitted = to;
        }
        (!near(&to, &p.outer)).then_some(to)
    }

    /// 窓 p を収めた枠。起こした直後は OS の枠がまだあり、その厚みの分まで縮めているので、枠が外れたら、縮めた向きは
    /// 作業領域いっぱいに取り直す
    fn fit(&mut self, p: &Place) -> Rect {
        let mut q = *p;
        let thin = frame(p);
        if !near(&thin, &self.frame) {
            for k in (0..2).filter(|k| self.cut[*k]) {
                q.outer[k + 2] = q.outer[k] + size(p.work)[k] + thin[k];
                q.inner[k + 2] = q.outer[k + 2] - (p.outer[k + 2] - p.inner[k + 2]);
            }
        }
        self.frame = thin;
        let to = fit(&q, self.by_hand);
        for k in 0..2 {
            self.cut[k] |= size(to)[k] < size(q.outer)[k] - SLACK;
        }
        to
    }

    /// 次の [`Keeper::look`] で見る変わり方は、利用者が窓を動かしたためか。引きずっている間かどうかが分からない部品で、
    /// `dragged` の代わりに使う
    pub fn by_hand(&mut self, yes: bool, now: f64) {
        if yes {
            self.spot = None;
        }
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

    /// OS が、送った枠と少し違う枠に決めても、拡大率を戻すと元の大きさと位置になる。落ち着いた後に利用者が動かしたら戻さない
    #[test]
    fn a_frame_set_by_the_os_is_not_a_move_by_hand() {
        let r = [1150.0, 420.0, 1886.0, 1020.0];
        for by_hand in [false, true] {
            let mut k = Keeper::default();
            k.look(at(r, 1.0), 0.0, false);
            k.look(at(r, 1.0), 5.0, false);
            let big = [1150.0, 420.0, 2254.0, 1310.0];
            let to = k.look(at(big, 1.5), 10.0, false).unwrap();
            let landed = [to[0], to[1] + 12.0, to[2], to[3] + 12.0];
            for t in [10.1, 10.5, 10.95] {
                assert!(k.look(at(landed, 1.5), t, false).is_some());
            }
            assert_eq!(k.look(at(landed, 1.5), 11.05, false), None);
            let mine = landed.map(|x| x - 100.0);
            let now = if by_hand { mine } else { landed };
            assert_eq!(k.look(at(now, 1.5), 14.0, false), None);
            let small = [900.0, 441.0, 1636.0, 1041.0];
            let to = k.look(at(small, 1.0), 20.0, false);
            assert_eq!(to == Some(r), !by_hand, "{to:?}");
        }
    }

    /// 起こした直後に枠（題の帯と縁）ごと収めて縮めた窓は、枠が外れたら作業領域いっぱいの高さに取り直す。縮めていない窓は
    /// そのまま
    #[test]
    fn the_height_is_taken_back_when_the_frame_goes() {
        let bare = |outer: Rect, scale: f32| Place {
            inner: outer,
            ..at(outer, scale)
        };
        let mut k = Keeper::default();
        let to = (k.look(at([100.0, 60.0, 1600.0, 1200.0], 1.25), 0.0, false)).unwrap();
        // 枠が外れると、中身の大きさのままになる
        let left = [to[0], to[1], to[2] - 16.0, to[3] - 39.0];
        let to = k.look(bare(left, 1.25), 0.1, false).unwrap();
        assert_eq!([to[1], to[3]], [0.0, 1020.0]);
        assert_eq!(to[2] - to[0], 1484.0);
        assert_eq!(k.look(bare(to, 1.25), 0.2, false), None);
        let mut k = Keeper::default();
        assert_eq!(
            k.look(at([100.0, 60.0, 900.0, 700.0], 1.25), 0.0, false),
            None
        );
        let left = [100.0, 60.0, 884.0, 661.0];
        assert_eq!(k.look(bare(left, 1.25), 0.1, false), None);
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

    /// 左の画面の右端の近くで離した窓は、大半が右の画面に載っていても、離した左の画面に収める。その後に利用者が右の画面へ
    /// 動かしたらそのまま
    #[test]
    fn a_window_dropped_near_a_screen_edge_stays_on_that_screen() {
        let screens = [[0.0, 0.0, 1920.0, 1032.0], [1920.0, 0.0, 3840.0, 1032.0]];
        // 範囲 r がいちばん多く載っている画面
        let on = |r: Rect| {
            let wide = |w: &Rect| r[2].min(w[2]) - r[0].max(w[0]);
            screens
                .into_iter()
                .max_by(|a, b| wide(a).total_cmp(&wide(b)))
                .unwrap()
        };
        let r = [1870.0, 288.0, 2592.0, 880.0];
        let put = |w: Rect| move_in([r[0], r[1]], size(r), w);
        assert_eq!(put(screens[0]), [1198.0, 288.0]);
        assert_eq!(put(screens[1]), [1920.0, 288.0]);
        let look = |k: &mut Keeper, outer: Rect, t: f64, held: bool| {
            let work = on(k.anchor(outer));
            let p = Place {
                work,
                ..at(outer, 1.0)
            };
            k.look(p, t, held)
        };
        let to = look(&mut Keeper::default(), r, 0.0, false).unwrap();
        assert!(inside(to, screens[1]), "{to:?}");
        let mut k = Keeper::dropped([1910.0, 300.0]);
        let to = look(&mut k, r, 0.0, false).unwrap();
        assert!(inside(to, screens[0]), "{to:?}");
        assert_eq!(size(to), size(r));
        for t in [0.5, 1.5, 3.0] {
            assert_eq!(look(&mut k, to, t, false), None);
        }
        let right = [2500.0, 200.0, 3222.0, 792.0];
        for (t, held) in [(4.0, true), (5.0, false), (9.0, false)] {
            assert_eq!(look(&mut k, right, t, held), None);
        }
        // 引きずっている間に 1 度も描かず、離した後に初めて見たときも、境にまたがって置いた窓を動かさない
        let mut t = 20.0;
        for left in [1420.0, 1720.0, 1500.0] {
            let across = [left, 200.0, left + 722.0, 792.0];
            k.by_hand(true, t);
            for wait in [0.0, 0.3, 2.0] {
                assert_eq!(look(&mut k, across, t + wait, false), None, "{left}");
            }
            t += 10.0;
        }
    }

    /// 離してすぐ（見直しの間に）つかんで境にまたがって置いた窓も、置いた所に残る。引いている間は 1 度も見ない
    #[test]
    fn a_dropped_window_taken_at_once_stays_where_it_is_put() {
        let left = [0.0, 0.0, 1920.0, 1032.0];
        let right = [1920.0, 0.0, 3840.0, 1032.0];
        let on = |r: Rect| if r[0] + r[2] < 3840.0 { left } else { right };
        for released in [0.9, 3.0] {
            let mut k = Keeper::dropped([1910.0, 300.0]);
            let look = |k: &mut Keeper, outer: Rect, t: f64| {
                let work = on(k.anchor(outer));
                let p = Place {
                    work,
                    ..at(outer, 1.0)
                };
                k.look(p, t, false)
            };
            let to = look(&mut k, [1870.0, 288.0, 2592.0, 880.0], 0.0).unwrap();
            assert!(inside(to, left), "{to:?}");
            assert_eq!(look(&mut k, to, 0.3), None);
            let across = [1720.0, 200.0, 2442.0, 792.0];
            k.by_hand(true, released);
            for wait in [0.0, 0.1, 0.5, 2.0] {
                assert_eq!(look(&mut k, across, released + wait), None, "{released}");
            }
        }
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
