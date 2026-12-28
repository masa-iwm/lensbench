//! 品ページの窓を出す所。GUI の窓の左の端（補う欄がある所）を残して、右に出す

/// 画面の中の四角 [px]（左・上・右・下）
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// GUI の窓の左から、隠さずに残す幅
const KEEP: f64 = 600.0;
/// ページを読める最小の幅
const LEAST: f64 = 640.0;

/// 作業領域 `area` の中で、GUI の窓 `main` の左の端を隠さない所。`size` は出したい大きさ、`scale` は拡大率。
/// 右に出せなければ GUI の窓の左、それも無理なら画面の右の端に狭くして出す
pub(crate) fn beside(area: Rect, main: Rect, size: [f64; 2], scale: f64) -> Rect {
    let least = LEAST * scale;
    let edge = main.left.min(area.right);
    let from = main.left.max(area.left) + KEEP * scale;
    let (left, width) = if area.right - from >= least {
        let w = size[0].min(area.right - from);
        (main.right.clamp(from, area.right - w), w)
    } else if edge - area.left >= least {
        let w = size[0].min(edge - area.left);
        (edge - w, w)
    } else {
        let w = least.min(area.right - area.left);
        (area.right - w, w)
    };
    let height = size[1].min(area.bottom - area.top);
    let top = main.top.max(area.top).min(area.bottom - height);
    Rect {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = rect(0.0, 0.0, 1920.0, 1040.0);
    const SIZE: [f64; 2] = [1116.0, 889.0];

    const fn rect(left: f64, top: f64, right: f64, bottom: f64) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn the_left_of_the_main_window_stays_in_sight() {
        // 最大化した窓・左上の窓
        let max = beside(AREA, AREA, SIZE, 1.0);
        assert_eq!(max, rect(804.0, 0.0, 1920.0, 889.0));
        let at = beside(AREA, rect(0.0, 0.0, 1600.0, 860.0), SIZE, 1.0);
        assert_eq!(at, rect(804.0, 0.0, 1920.0, 889.0));
        // 右が狭いときは幅を縮める
        let at = beside(AREA, rect(500.0, 300.0, 1900.0, 1000.0), SIZE, 1.0);
        assert_eq!(at, rect(1100.0, 151.0, 1920.0, 1040.0));
        // 隣が空いていれば、GUI の窓に重ねない
        let wide = rect(0.0, 0.0, 3840.0, 1040.0);
        let at = beside(wide, rect(0.0, 0.0, 1600.0, 860.0), SIZE, 1.0);
        assert_eq!(at, rect(1600.0, 0.0, 2716.0, 889.0));
        // 右に寄った窓では左に出す
        let at = beside(AREA, rect(900.0, 0.0, 1900.0, 800.0), SIZE, 1.0);
        assert_eq!(at, rect(0.0, 0.0, 900.0, 889.0));
    }

    #[test]
    fn it_stays_in_the_screen() {
        // 150 % の小さい画面、左の画面、画面より大きい窓
        for (area, scale) in [
            (rect(0.0, 0.0, 1920.0, 1040.0), 1.5),
            (rect(-1920.0, -200.0, 0.0, 840.0), 1.0),
            (rect(0.0, 0.0, 800.0, 560.0), 1.0),
        ] {
            for x in [-300.0, 0.0, 400.0, 1200.0] {
                let l = area.left + x;
                let main = rect(l, area.top - 8.0, l + 1400.0, area.top + 900.0);
                let size = SIZE.map(|v| v * scale);
                let r = beside(area, main, size, scale);
                assert!(r.left >= area.left && r.right <= area.right, "{r:?}");
                assert!(r.top >= area.top && r.bottom <= area.bottom, "{r:?}");
                assert!(r.right - r.left >= (640.0 * scale).min(area.right - area.left));
            }
        }
    }
}
