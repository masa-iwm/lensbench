//! 続けて押したと数える間の長さ。egui の既定は 0.3 秒で、OS の決まり（Windows の既定は 0.5 秒）より短く、ほかのアプリでは
//! ダブルクリックになる速さの押しが、別々の 2 回になる

/// 窓を作ったときに 1 度呼ぶ
pub(crate) fn follow_os(ctx: &egui::Context) {
    ctx.options_mut(|o| o.input_options.max_double_click_delay = delay());
}

/// [秒]。Windows は利用者の設定。ほかは OS に聞く口が無いので、Windows の既定と同じにする
fn delay() -> f64 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
        // SAFETY: 引数も前提も無く、設定の値 [ms] を返すだけ
        f64::from(unsafe { GetDoubleClickTime() }) / 1000.0
    }
    #[cfg(not(windows))]
    0.5
}
