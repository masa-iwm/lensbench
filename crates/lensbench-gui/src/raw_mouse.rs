//! 生のマウスの移動（Windows の Raw Input）を受け取らないようにする。winit が初めに頼み、eframe は届くたびに egui に渡して
//! 描き直す。GUI は使わず、題の行をつかんで本体の窓を動かす間も届くので、GPU の無い PC では描き直しで窓の動きが粗くなる。
//! ポインタの位置は `WM_MOUSEMOVE` から来るので、ほかの操作は変わらない

/// winit がイベントループを作った後に 1 度呼ぶ
pub(crate) fn off() {
    use windows_sys::Win32::UI::Input::{RegisterRawInputDevices, RAWINPUTDEVICE, RIDEV_REMOVE};
    // HID の「Generic Desktop」の「Mouse」
    let mouse = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 2,
        dwFlags: RIDEV_REMOVE,
        hwndTarget: std::ptr::null_mut(),
    };
    // SAFETY: 渡す構造体 1 つはこの関数の中で生きていて、大きさはその型の大きさ。RIDEV_REMOVE では窓は null にする決まり。
    // 断られても、前のとおり描き直すだけ
    unsafe { RegisterRawInputDevices(&mouse, 1, size_of::<RAWINPUTDEVICE>() as u32) };
}
