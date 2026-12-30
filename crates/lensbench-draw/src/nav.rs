//! 図・グラフの上の拡大・移動の操作の決まり（ツールキットに依らない所）。
//!
//! ツールキットの側（当て板）は、そのフレームの入力を [`Input`] に直して [`read`] に渡し、返った [`PanZoom`] を図に
//! 当てる。囲んで拡大の途中の状態 [`BoxZoom`] と戻る・進むの履歴 [`History`] は図ごとに当て板が持って毎フレーム
//! 渡す。右下の道具の場所は [`tool_rects`]、押せるかは当て板が [`BoxZoom::tools_shown`] を見てから聞く。
//!
//! 操作: Ctrl（Mac は ⌘）＋ホイールかピンチ＝ポインタの所で拡大縮小（Ctrl＋Shift は横だけ、Ctrl＋Alt は縦だけ）。素の
//! ホイールはパネルいっぱいの図（[`NavOpts::full`]）では拡大縮小、スクロールの中の図ではスクロール（拡大の仕方を一瞬
//! 出す）。中ドラッグと Space+左ドラッグ＝移動、ダブルクリック・Home・0・F＝全体、＋・－＝拡大縮小、矢印＝移動、
//! Backspace・Alt＋← / Alt＋→＝前の表示に戻る / 進む。右下の道具＝＋・－（押すたびに [`ZOOM_STEP`] 倍）・囲んで拡大・
//! 全体。囲んで拡大は Ctrl（⌘）＋左ドラッグでも。タッチ: 2 本指のドラッグ＝移動、ピンチ＝指の中心で拡大縮小、
//! ダブルタップ＝全体。1 本指のドラッグは left_pans の図では移動

use crate::geom::{v2, Rect2, V2};

/// 図・グラフの上の拡大・移動の操作（1 フレーム分）。図は `pan` を先に足し、それから `at` を中心に `zoom` 倍する
/// （囲んで拡大は、囲んだ所の中心を図の中心へ動かして拡大する）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanZoom {
    /// 拡大の倍率（1 は変えない、1 より大きいと拡大）
    pub zoom: f32,
    /// 横・縦の拡大の倍率（Ctrl＋Shift／Alt＋ホイールでは片方だけ。ほかは zoom と同じ）。縦横を別に決められる
    /// 図（グラフ・ガラスマップ）はこちらを使う
    pub zoom_xy: V2,
    /// 拡大の中心（画面の座標）
    pub at: Option<V2>,
    /// 移動（画面の px）
    pub pan: V2,
    /// 全体表示に戻す
    pub reset: bool,
    /// 囲んで拡大で囲んだ枠（画面）。縦横を別に決められる図（ガラスマップ）は pan・zoom の代わりにこれを使う
    pub area: Option<Rect2>,
    /// 前の表示に戻る・進む（[`History::step`] で当てる）
    pub back: bool,
    pub forward: bool,
    /// 右クリックのメニューで選んだ、描く側がする操作
    pub menu: Option<FigMenu>,
}

impl PanZoom {
    /// 何もしない操作
    pub const NONE: PanZoom = PanZoom {
        zoom: 1.0,
        zoom_xy: V2::splat(1.0),
        at: None,
        pan: V2::ZERO,
        reset: false,
        area: None,
        back: false,
        forward: false,
        menu: None,
    };

    /// 表示を変えるか（戻る・進む・メニューは除く）
    pub fn changes(&self) -> bool {
        self.at.is_some() || self.pan != V2::ZERO || self.reset || self.area.is_some()
    }

    /// 点 at を中心に f 倍する操作
    fn zoom_at(&mut self, f: f32, at: V2) {
        self.zoom = f;
        self.zoom_xy = V2::splat(f);
        self.at = Some(at);
    }
}

/// ＋・－のボタン 1 回の倍率
pub const ZOOM_STEP: f32 = 1.25;

/// 図ごとの操作の決め事
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NavOpts {
    /// 左ドラッグでも移動する（ガラスマップ・グラフなど、左ドラッグにほかの役が無い図）
    pub left_pans: bool,
    /// パネルいっぱいの図（スクロールの中に無い）。素のホイールで拡大縮小する。false の図（スクロールの中）では
    /// 素のホイールはスクロールに残し、拡大の仕方を一瞬出す
    pub full: bool,
    /// 矢印キーで移動する（3D は回すので false）
    pub arrows: bool,
    /// ＋・－・0・F・矢印・戻るのキーを受ける（レイアウト図は要素・寸法を選んでいる間は、そのキーの役に譲って false）
    pub keys: bool,
    /// グラフ（右クリックのメニューに「軸の範囲」と「データを写す」を出す）
    pub graph: bool,
    /// 画像を画面の外で描き直せる図（右クリックのメニューに「画像の背景」を出す）
    pub redraws: bool,
}

impl NavOpts {
    /// スクロールの中の図の既定
    pub const FIGURE: NavOpts = NavOpts {
        left_pans: false,
        full: false,
        arrows: true,
        keys: true,
        graph: false,
        redraws: false,
    };
}

/// 右クリックのメニューで選んだ、図を描く側がする操作
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FigMenu {
    /// 軸の範囲を数で決める
    AxisRange,
    /// 曲線の点を CSV で写す
    CopyData,
}

/// 図の右下の道具
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    In,
    Out,
    Area,
    Fit,
}

/// 道具のボタンの場所（右下から左へ。右上はグラフの凡例）。図が狭すぎるときは出さない。touch なら指で押せる大きさ
pub fn tool_rects(rect: Rect2, touch: bool) -> Vec<(Tool, Rect2)> {
    let h: f32 = if touch { 34.0 } else { 22.0 };
    const GAP: f32 = 2.0;
    let widths = [
        (Tool::In, h),
        (Tool::Out, h),
        (Tool::Area, h),
        (Tool::Fit, 2.0 * h),
    ];
    let total: f32 = widths.iter().map(|w| w.1).sum::<f32>() + GAP * 3.0;
    if rect.width() < total + 16.0 || rect.height() < h + 16.0 {
        return Vec::new();
    }
    let mut x = rect.right() - 8.0 - total;
    widths
        .iter()
        .map(|&(t, w)| {
            let r = Rect2::from_min_size(v2(x, rect.bottom() - 8.0 - h), v2(w, h));
            x += w + GAP;
            (t, r)
        })
        .collect()
}

/// 囲んで拡大の状態（図ごとに当て板が持つ）
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BoxZoom {
    /// 「囲んで拡大」を押した（次の左ドラッグで囲む。1 回囲んだら戻る）
    pub armed: bool,
    /// 囲んでいる間: 始めた所と今の所
    pub drag: Option<(V2, V2)>,
    /// 囲む途中で Esc を押した（ボタンを離すまでのドラッグは何もしない）
    pub cancelled: bool,
}

impl BoxZoom {
    /// 道具を出すか（ポインタが図の上にあるか、囲んで拡大を待っているとき。タッチの画面では常に）
    pub fn tools_shown(&self, hovered: bool, touch: bool) -> bool {
        self.armed || self.drag.is_some() || hovered || touch
    }

    /// 囲んでいる枠（Esc で止めた間は無し）
    pub fn shown_box(&self) -> Option<Rect2> {
        self.drag
            .filter(|_| !self.cancelled)
            .map(|(a, b)| Rect2::from_two_pos(a, b))
    }
}

/// 囲んだ所 b を図の場所 rect いっぱいに広げる操作（b の中心を rect の中心へ動かし、rect の中心で拡大）
pub fn zoom_to_box(rect: Rect2, b: Rect2) -> Option<PanZoom> {
    if b.width() < 4.0 || b.height() < 4.0 {
        return None;
    }
    let zoom = (rect.width() / b.width()).min(rect.height() / b.height());
    Some(PanZoom {
        zoom,
        zoom_xy: V2::splat(zoom),
        at: Some(rect.center()),
        pan: rect.center() - b.center(),
        area: Some(b),
        ..PanZoom::NONE
    })
}

/// 押している修飾キー
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    /// Ctrl（Mac は ⌘）
    pub command: bool,
    pub alt: bool,
    /// 修飾キーを何も押していない
    pub none: bool,
}

/// このフレームに押したキー（図がキーを受けるときだけ当て板が埋める）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Keys {
    /// 図がキーを受ける（ポインタが図の上にあるか図にフォーカスがあり、ほかの欄がキーを取っていない）
    pub active: bool,
    pub home: bool,
    /// ＋ か ＝
    pub plus: bool,
    pub minus: bool,
    /// 0 か F
    pub fit: bool,
    pub backspace: bool,
    /// 矢印（左・右・上・下）
    pub arrows: [bool; 4],
}

/// 図の上のドラッグ（移動になるかを決める分）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Drag {
    /// どれかのボタン（か指）でドラッグしている
    pub any: bool,
    pub primary: bool,
    pub middle: bool,
    /// Space を押している
    pub space: bool,
    /// 2 本以上の指で触っている
    pub multi_touch: bool,
}

/// 移動のドラッグか（中ドラッグ、Space+左ドラッグ、`left_pans` なら左ドラッグも。囲んで拡大の間は除く。
/// 右ボタンはメニュー）。2 本指で触っている間も移動（図は 1 本目の指のドラッグでほかの役をしない）
pub fn pans(d: Drag, left_pans: bool, box_zooming: bool) -> bool {
    (d.any && d.multi_touch) || d.middle || (d.primary && (left_pans || d.space) && !box_zooming)
}

/// そのフレームの入力（当て板がツールキットの入力から作る）
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Input {
    /// 図の場所（画面）
    pub rect: Rect2,
    /// ポインタが図の上にある
    pub hovered: bool,
    /// ポインタの場所（図の上にあるとき）
    pub hover: Option<V2>,
    /// 押した右下の道具
    pub tool: Option<Tool>,
    /// Esc を押した
    pub escape: bool,
    /// 左ボタンのドラッグを始めた
    pub drag_started: bool,
    /// 押し始めた所
    pub press_origin: Option<V2>,
    /// 操作しているポインタの場所
    pub pointer: Option<V2>,
    pub drag: Drag,
    /// このフレームのドラッグの動き [px]
    pub drag_delta: V2,
    pub double_clicked: bool,
    /// 2 本以上の指で触っている間の、指の中心の場所と動き
    pub multi: Option<(V2, V2)>,
    pub mods: Mods,
    pub keys: Keys,
    /// Ctrl（⌘）＋ホイールとピンチの拡大の倍率（無ければ 1）と、その横・縦
    pub zoom_delta: f32,
    pub zoom_delta_2d: V2,
    /// 素のホイールのスクロールの量
    pub scroll: V2,
}

/// [`read`] の結果
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Read {
    pub pz: PanZoom,
    /// ホイールを拡大に使ったので、外のスクロールに渡さない
    pub eat_scroll: bool,
    /// スクロールの中の図で素のホイールを回した（拡大の仕方を一瞬出す）
    pub hint: bool,
    /// 囲んで拡大を待っている・囲んでいる（ポインタを十字にする）
    pub crosshair: bool,
}

/// そのフレームの入力を操作に直す。st は図ごとの囲んで拡大の状態（読んで書き換える）
pub fn read(inp: &Input, st: &mut BoxZoom, opts: NavOpts) -> Read {
    let mut out = PanZoom::NONE;
    let rect = inp.rect;
    match inp.tool {
        Some(Tool::In) => out.zoom_at(ZOOM_STEP, rect.center()),
        Some(Tool::Out) => out.zoom_at(1.0 / ZOOM_STEP, rect.center()),
        Some(Tool::Area) => st.armed = !st.armed,
        Some(Tool::Fit) => out.reset = true,
        None => {}
    }
    if (st.armed || st.drag.is_some()) && inp.escape {
        st.armed = false;
        st.cancelled = st.drag.is_some();
    }
    // 囲んで拡大（「囲んで拡大」を押した後か Ctrl・⌘ を押しての左ドラッグ）
    if inp.drag_started && (st.armed || inp.mods.command) {
        let p0 = inp.press_origin.or(inp.pointer);
        st.drag = p0.map(|p| (p, inp.pointer.unwrap_or(p)));
    } else if let Some((p0, p1)) = st.drag {
        if inp.drag.primary {
            st.drag = Some((p0, inp.pointer.unwrap_or(p1)));
        } else {
            let p1 = inp.pointer.unwrap_or(p1);
            let cancelled = st.cancelled;
            *st = BoxZoom::default();
            if let Some(z) = zoom_to_box(rect, Rect2::from_two_pos(p0, p1)).filter(|_| !cancelled) {
                out = z;
            }
        }
    }
    let multi = inp.multi.filter(|(c, _)| rect.contains(*c));
    if let Some((_, d)) = multi {
        // 2 本指: 指の中心の動きで移動（拡大縮小はピンチの zoom_delta を下で）
        out.pan = d;
    } else if st.drag.is_none() && pans(inp.drag, opts.left_pans, false) {
        out.pan = inp.drag_delta;
    }
    out.reset |= inp.double_clicked;
    read_keys(inp, opts, &mut out);
    let (mut eat_scroll, mut hint) = (false, false);
    if let Some(p) = multi.map(|m| m.0).or(inp.hover) {
        if (inp.zoom_delta - 1.0).abs() > 1e-6 {
            eat_scroll = true;
            out.zoom = inp.zoom_delta;
            out.zoom_xy = inp.zoom_delta_2d;
            out.at = Some(p);
        } else if let Some(h) = inp.hover {
            // 素のホイール（Ctrl・⌘ なし）
            let d = inp.scroll;
            if d != V2::ZERO && !inp.mods.command {
                if opts.full {
                    // egui の Ctrl＋ホイールと同じくらいの効き（1 目盛り 50 点ほどで 1.28 倍）
                    eat_scroll = true;
                    out.zoom_at(((d.y + d.x) / 200.0).exp(), h);
                } else {
                    hint = true;
                }
            }
        }
    }
    Read {
        pz: out,
        eat_scroll,
        hint,
        crosshair: (st.armed || st.drag.is_some()) && inp.hovered,
    }
}

/// ＋・－・0・F・Home・矢印・Backspace・Alt＋←→ を out に足す
fn read_keys(inp: &Input, opts: NavOpts, out: &mut PanZoom) {
    let k = inp.keys;
    // Home は前から（選んでいる間も）全体表示
    if k.active && k.home {
        out.reset = true;
    }
    if !(k.active && opts.keys) {
        return;
    }
    let rect = inp.rect;
    let m = inp.mods;
    // ＋ は多くの配列で Shift が要るので Shift は見ない
    let plain = !m.command && !m.alt;
    if plain && k.plus {
        out.zoom_at(ZOOM_STEP, rect.center());
    }
    if plain && k.minus {
        out.zoom_at(1.0 / ZOOM_STEP, rect.center());
    }
    if m.none && k.fit {
        out.reset = true;
    }
    let [left, right, up, down] = k.arrows;
    if (m.none && k.backspace) || (m.alt && left) {
        out.back = true;
    }
    if m.alt && right {
        out.forward = true;
    }
    if opts.arrows && m.none {
        // 地図と同じく、矢印の向きの先が見えるように中身を逆へ（見えている幅の 1 割）
        let s = rect.size() * 0.1;
        let mut d = V2::ZERO;
        if left {
            d.x += s.x;
        }
        if right {
            d.x -= s.x;
        }
        if up {
            d.y += s.y;
        }
        if down {
            d.y -= s.y;
        }
        out.pan += d;
    }
}

// ---- 戻る・進む ----

/// 図の表示の履歴（図ごとに当て板が持つ）
#[derive(Debug, Clone)]
pub struct History<T> {
    back: Vec<T>,
    fwd: Vec<T>,
    /// 最後に表示が変わった時刻 [s]
    last: f64,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        History {
            back: Vec::new(),
            fwd: Vec::new(),
            last: f64::NEG_INFINITY,
        }
    }
}

/// 戻れる数
const HIST_MAX: usize = 50;
/// 前の操作からこれだけ空いたら、新しい操作として今の表示を覚える [s]（ドラッグやホイールの続きは 1 つに）
const HIST_GAP: f64 = 0.5;

impl<T: Clone> History<T> {
    /// 戻る・進む。図の表示 `view` を pz で変える前に呼ぶ（now は今の時刻 [s]）。戻る・進むなら view を入れ替えて
    /// true を返す（このフレームは pz のほかの操作を当てない）。表示を変える操作が始まる所で、変える前の view を覚える
    pub fn step(&mut self, pz: &PanZoom, view: &mut T, now: f64) -> bool {
        if pz.back {
            if let Some(v) = self.back.pop() {
                self.fwd.push(std::mem::replace(view, v));
                return true;
            }
        } else if pz.forward {
            if let Some(v) = self.fwd.pop() {
                self.back.push(std::mem::replace(view, v));
                return true;
            }
        } else if pz.changes() {
            if now - self.last > HIST_GAP {
                self.remember(view);
            }
            self.last = now;
        }
        false
    }

    /// pz 以外で表示を変える前（数で決めた軸の範囲・回すドラッグの始めなど）に、今の表示を覚える
    pub fn push(&mut self, view: &T) {
        self.remember(view);
        self.last = f64::NEG_INFINITY;
    }

    fn remember(&mut self, view: &T) {
        self.back.push(view.clone());
        if self.back.len() > HIST_MAX {
            self.back.remove(0);
        }
        self.fwd.clear();
    }
}

#[cfg(test)]
#[path = "nav_tests.rs"]
mod tests;
