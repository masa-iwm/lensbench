//! モバイルのソフトキーボードの種類（Web 版）。数の欄に入力している間は数字のキーボードを出す。
//! egui の Web 版は文字の入力を隠した `<input>`（canvas の次）で受けるので、その inputmode を変える。
//! iOS の数字のキーボード（decimal）には「−」が無く負の数を打てないので、iOS では変えない

/// このフレームで数の欄に入力しているなら呼ぶ（フォーカスのある数の欄が毎フレーム）
pub(crate) fn want_numeric(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(id(), true));
}

/// フレームの終わりに呼ぶ: 数の欄に入力していれば数字のキーボード、ほかは普通のキーボードにする
pub(crate) fn end_frame(ctx: &egui::Context) {
    let numeric = ctx
        .data_mut(|d| d.remove_temp::<bool>(id()))
        .unwrap_or(false);
    #[cfg(target_arch = "wasm32")]
    web::set(numeric);
    #[cfg(not(target_arch = "wasm32"))]
    let _ = numeric;
}

fn id() -> egui::Id {
    egui::Id::unique("lensbench-soft-kbd-numeric")
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::Cell;

    thread_local! {
        /// 今の inputmode（変わったときだけ DOM に書く）。None はまだ書いていない
        static NOW: Cell<Option<bool>> = const { Cell::new(None) };
    }

    pub(super) fn set(numeric: bool) {
        if NOW.with(|n| n.get()) == Some(numeric) {
            return;
        }
        NOW.with(|n| n.set(Some(numeric)));
        let Some(w) = web_sys::window() else {
            return;
        };
        if ios(&w) {
            return;
        }
        let Some(input) = w
            .document()
            .and_then(|d| d.query_selector("canvas + input").ok().flatten())
        else {
            return;
        };
        let _ = if numeric {
            input.set_attribute("inputmode", "decimal")
        } else {
            input.remove_attribute("inputmode")
        };
    }

    /// iPhone・iPad（iPadOS は Mac の名乗りでタッチの点を持つ）
    fn ios(w: &web_sys::Window) -> bool {
        let n = w.navigator();
        let ua = n.user_agent().unwrap_or_default();
        ua.contains("iPhone")
            || ua.contains("iPad")
            || (ua.contains("Macintosh") && n.max_touch_points() > 1)
    }
}
