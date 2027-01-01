//! 押したときの修飾キー。`InputState::modifiers` はフレームの終わりの値なので、描画が遅く、Ctrl・Shift を離すのが同じ
//! フレームに届くと落ちる（Ctrl+Enter がただの Enter、Shift+Tab が Tab になる）。出来事に付いた修飾キーを見る

use egui::{Event, InputState, Key, Modifiers};

/// このフレームで最後に押した、keys のどれかの修飾キー（押していなければ、今押している修飾キー）
pub fn of_key(i: &InputState, keys: &[Key]) -> Modifiers {
    let of = |e: &Event| match e {
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } if keys.contains(key) => Some(*modifiers),
        _ => None,
    };
    i.events.iter().rev().find_map(of).unwrap_or(i.modifiers)
}

/// このフレームで最後に押した・離したマウスのボタンの修飾キー（無ければ、今押している修飾キー）
pub fn of_click(i: &InputState) -> Modifiers {
    let of = |e: &Event| match e {
        Event::PointerButton { modifiers, .. } => Some(*modifiers),
        _ => None,
    };
    i.events.iter().rev().find_map(of).unwrap_or(i.modifiers)
}
