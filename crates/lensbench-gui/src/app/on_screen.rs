//! 窓をタスクバーを除いた範囲に収める（決め方は `lensbench_gui_base::on_screen`）。eframe は、起こすときに画面全体の大きさまで
//! 縮めるだけで、タスクバーを見ない。起こしたまま拡大率が変わったときは、winit が窓を拡大率の分だけ広げて、はみ出す。
//! 作業領域を OS に聞けるのは Windows だけ（Linux は窓を置くのがウィンドウマネージャーの仕事、Web 版に OS の窓は無い）

use egui::{Rect, ViewportCommand};
use lensbench_gui_base::on_screen::{Keeper, Place, Rect as Bounds};

/// 今の窓（viewport）を収める。毎フレーム、その窓の中で呼ぶ
pub(super) fn keep(ctx: &egui::Context, k: &mut Keeper) {
    // 人の答えを待たない運転（画面の通し確認）は、決めた大きさのまま
    if crate::files::unattended() {
        return;
    }
    let ppp = ctx.pixels_per_point();
    let (v, now) = ctx.input(|i| (i.viewport().clone(), i.time));
    // 引きずっている間は描かないので、離した後の最初の 1 回で、利用者が動かしたことを見張りに伝える（収める先を決める前に）
    let ends = os::drag_ends();
    let id = egui::Id::unique(("drag ends", ctx.viewport_id()));
    let seen = ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or(id, ends), ends));
    if seen != ends {
        k.by_hand(true, now);
    }
    let Some(p) = place(&v, ppp, |r| os::work_area(k.anchor(r))) else {
        return;
    };
    os::watch_moves(ctx);
    if let Some(to) = k.look(p, now, os::dragging()) {
        for c in commands(&p, to, ppp) {
            ctx.send_viewport_cmd(c);
        }
    }
    if k.settling(now) {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

/// 引きずって今離した所に出す窓の見張り
pub(super) fn dropped() -> Keeper {
    os::cursor().map_or_else(Keeper::default, Keeper::dropped)
}

/// 窓の様子（画素）。最大化・最小化・全画面の間と、場所の分からない所では None
fn place(
    v: &egui::ViewportInfo,
    ppp: f32,
    work: impl Fn(Bounds) -> Option<Bounds>,
) -> Option<Place> {
    if [v.maximized, v.minimized, v.fullscreen].contains(&Some(true)) {
        return None;
    }
    let px = |r: Rect| [r.min.x, r.min.y, r.max.x, r.max.y].map(|x| (x * ppp).round());
    let (outer, inner) = (px(v.outer_rect?), px(v.inner_rect?));
    Some(Place {
        outer,
        inner,
        work: work(outer)?,
        scale: v.native_pixels_per_point?,
    })
}

/// 窓 p を枠 to にする命令（egui の大きさは中身の大きさ）
fn commands(p: &Place, to: Bounds, ppp: f32) -> [ViewportCommand; 2] {
    let frame = |k: usize| (p.outer[k + 2] - p.outer[k]) - (p.inner[k + 2] - p.inner[k]);
    let size = egui::vec2(to[2] - to[0] - frame(0), to[3] - to[1] - frame(1));
    [
        ViewportCommand::OuterPosition(egui::pos2(to[0], to[1]) / ppp),
        ViewportCommand::InnerSize(size / ppp),
    ]
}

#[cfg(windows)]
mod os {
    use super::Bounds;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
    use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_MOVESIZEEND, OBJID_WINDOW,
        WINEVENT_OUTOFCONTEXT,
    };

    /// 窓が動いたときに描き直す画面
    static MOVED: OnceLock<egui::Context> = OnceLock::new();

    /// 窓の引きずり（題の帯・縁）が終わった回数
    static ENDS: AtomicU32 = AtomicU32::new(0);

    pub(super) fn drag_ends() -> u32 {
        ENDS.load(Ordering::Relaxed)
    }

    /// 窓が動いたら描き直すようにする（1 度だけ）。egui は、窓が動いただけでは描き直さない。見張りが動いた後の位置を
    /// 見ないうちに拡大率が変わると、戻したときに、動かす前の位置へ戻してしまう
    pub(super) fn watch_moves(ctx: &egui::Context) {
        MOVED.get_or_init(|| {
            // SAFETY: 渡す関数は静的で、この画面のスレッドの窓の出来事だけを、このスレッドがメッセージを受け取るときに呼ぶ。
            // 解除はスレッドの終わりに OS がする
            for event in [EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_MOVESIZEEND] {
                unsafe {
                    SetWinEventHook(
                        event,
                        event,
                        std::ptr::null_mut(),
                        Some(moved),
                        GetCurrentProcessId(),
                        GetCurrentThreadId(),
                        WINEVENT_OUTOFCONTEXT,
                    )
                };
            }
            ctx.clone()
        });
    }

    unsafe extern "system" fn moved(
        _: HWINEVENTHOOK,
        event: u32,
        _: HWND,
        object: i32,
        child: i32,
        _: u32,
        _: u32,
    ) {
        // マウスと文字のカーソルが動いたときも来る。引きずっている間は描かず（GPU の無い PC では窓の動きが粗くなる）、
        // 引きずり終わりの知らせで描く
        let ended = event == EVENT_SYSTEM_MOVESIZEEND;
        if object != OBJID_WINDOW || child != 0 {
            return;
        }
        if ended {
            ENDS.fetch_add(1, Ordering::Relaxed);
        }
        if ended || !dragging() {
            if let Some(ctx) = MOVED.get() {
                // キーで動かす間などは何度も来るので、間を空ける
                let wait = std::time::Duration::from_millis(100);
                ctx.request_repaint_after_for(wait, egui::ViewportId::ROOT);
            }
        }
    }

    /// ポインタの位置（画素）
    pub(super) fn cursor() -> Option<[f32; 2]> {
        let mut p = POINT::default();
        // SAFETY: 構造体はこの関数の中で生きている
        (unsafe { GetCursorPos(&mut p) } != 0).then_some([p.x as f32, p.y as f32])
    }

    /// 窓 r がいちばん多く載っているモニターの、タスクバーを除いた範囲（画素）
    pub(super) fn work_area(r: Bounds) -> Option<Bounds> {
        let [left, top, right, bottom] = r.map(|v| v as i32);
        let r = RECT {
            left,
            top,
            right,
            bottom,
        };
        let mut m = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: どちらの構造体もこの関数の中で生きていて、cbSize は渡す型の大きさ。DEFAULTTONEAREST は無効な値を返さない
        let ok = unsafe { GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mut m) };
        let w = m.rcWork;
        (ok != 0).then(|| [w.left, w.top, w.right, w.bottom].map(|v| v as f32))
    }

    /// マウスのボタンを押している（窓を引きずっているかもしれない。その間、egui には押した出来事が来ない）
    pub(super) fn dragging() -> bool {
        // SAFETY: 引数はキーの番号だけで、キーの今の様子を返す
        let down = |k: u16| unsafe { GetAsyncKeyState(i32::from(k)) } < 0;
        down(VK_LBUTTON) || down(VK_RBUTTON)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::sync::atomic::AtomicBool;
        use std::sync::Arc;
        use windows_sys::Win32::UI::Accessibility::NotifyWinEvent;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, PeekMessageW, SetWindowPos, MSG,
            PM_REMOVE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, WS_POPUP, WS_VISIBLE,
        };

        /// 頼みの済んだところまで描く。描くまでは同じ間の頼みは重ねて届かず、新しい Context は初めの何回かを続けて描く
        fn draw(ctx: &egui::Context) {
            for _ in 0..4 {
                let mut out = ctx.run_ui(Default::default(), |_| {});
                out.textures_delta.clear();
            }
        }

        /// 窓を動かすだけで、描き直しを頼む。引きずり終わったときも
        #[test]
        fn a_moved_window_asks_for_a_repaint() {
            let (ctx, asked) = (egui::Context::default(), Arc::new(AtomicBool::new(false)));
            let a = asked.clone();
            ctx.set_request_repaint_callback(move |_| a.store(true, Ordering::Relaxed));
            watch_moves(&ctx);
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let null = std::ptr::null_mut;
            // SAFETY: 文字の並びと MSG はこの関数の中で生きていて、窓は作ったスレッドで動かして閉じる
            unsafe {
                let style = WS_POPUP | WS_VISIBLE;
                let (name, title) = (class.as_ptr(), std::ptr::null());
                let w = CreateWindowExW(
                    0,
                    name,
                    title,
                    style,
                    100,
                    100,
                    40,
                    40,
                    null(),
                    null(),
                    null(),
                    null(),
                );
                assert!(!w.is_null());
                let pump = || {
                    for _ in 0..50 {
                        let mut m = MSG::default();
                        while PeekMessageW(&mut m, null(), 0, 0, PM_REMOVE) != 0 {
                            DispatchMessageW(&m);
                        }
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                };
                pump();
                draw(&ctx);
                asked.store(false, Ordering::Relaxed);
                pump();
                assert!(!asked.load(Ordering::Relaxed), "asked without a move");
                let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
                SetWindowPos(w, null(), 160, 140, 0, 0, flags);
                pump();
                assert!(asked.load(Ordering::Relaxed), "moved");
                draw(&ctx);
                asked.store(false, Ordering::Relaxed);
                pump();
                assert!(!asked.load(Ordering::Relaxed), "asked without a drag");
                let ends = drag_ends();
                NotifyWinEvent(EVENT_SYSTEM_MOVESIZEEND, w, OBJID_WINDOW, 0);
                pump();
                assert_ne!(drag_ends(), ends, "not counted");
                DestroyWindow(w);
            }
            assert!(asked.load(Ordering::Relaxed), "dragged");
        }
    }
}

#[cfg(not(windows))]
mod os {
    use super::Bounds;

    pub(super) fn work_area(_: Bounds) -> Option<Bounds> {
        None
    }

    pub(super) fn cursor() -> Option<[f32; 2]> {
        None
    }

    pub(super) fn dragging() -> bool {
        false
    }

    pub(super) fn drag_ends() -> u32 {
        0
    }

    pub(super) fn watch_moves(_: &egui::Context) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 拡大率 150 %・タスクバー 72 画素の画面で、はみ出した窓への命令は、中身を作業領域の中に収める（単位は論理座標）
    #[test]
    fn commands_put_the_window_inside_the_work_area() {
        let ppp = 1.5;
        let rect = |l: f32, t: f32, r: f32, b: f32| {
            Some(Rect::from_min_max(egui::pos2(l, t), egui::pos2(r, b)) / ppp)
        };
        let v = egui::ViewportInfo {
            outer_rect: rect(100.0, 60.0, 2366.0, 1390.0),
            inner_rect: rect(108.0, 91.0, 2358.0, 1382.0),
            native_pixels_per_point: Some(ppp),
            ..Default::default()
        };
        let work = |_| Some([0.0, 0.0, 1920.0, 1008.0]);
        let p = place(&v, ppp, work).unwrap();
        let to = Keeper::default().look(p, 0.0, false).unwrap();
        let [ViewportCommand::OuterPosition(at), ViewportCommand::InnerSize(size)] =
            commands(&p, to, ppp)
        else {
            panic!("位置と大きさの命令でない");
        };
        // 見えない縁 8 画素は画面の外。中身の上に題の帯 31 画素
        assert!((at * ppp - egui::pos2(-8.0, 0.0)).length() < 0.1, "{at:?}");
        assert!((size * ppp - egui::vec2(1920.0, 1008.0 - 31.0)).length() < 0.1);
        let max = egui::ViewportInfo {
            maximized: Some(true),
            ..v
        };
        assert_eq!(place(&max, ppp, work), None);
    }
}
