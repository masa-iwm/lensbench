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
    let Some(p) = place(&v, ppp, os::work_area) else {
        return;
    };
    if let Some(to) = k.look(p, now, os::dragging()) {
        for c in commands(&p, to, ppp) {
            ctx.send_viewport_cmd(c);
        }
    }
    if k.settling(now) {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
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
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON,
    };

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
}

#[cfg(not(windows))]
mod os {
    use super::Bounds;

    pub(super) fn work_area(_: Bounds) -> Option<Bounds> {
        None
    }

    pub(super) fn dragging() -> bool {
        false
    }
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
