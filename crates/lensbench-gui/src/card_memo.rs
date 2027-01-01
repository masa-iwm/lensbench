//! カードごとの作り置き: 図の記述・描く形・色の図のテクスチャ・表・JSON の文字など、結果から 1 度だけ作って毎フレーム使う物。
//! 作った物は持ち主（パネル・実行の図の番号）ごとにまとめて持ち、持ち主が無くなったら [`sweep`] が捨てる
//! （egui の一時データに 1 つずつ入れると、閉じたカードの図が終わるまで残る）。

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::Arc;

use egui::mutex::Mutex;

/// 1 つの持ち主の作り置き
#[derive(Default)]
struct Owned {
    /// 前の [`sweep`] の後に使ったか
    used: bool,
    slots: HashMap<(egui::Id, TypeId), Arc<dyn Any + Send + Sync>>,
}

/// 全部の持ち主の作り置き（egui の一時データに 1 つ）
type Store = Arc<Mutex<HashMap<u64, Owned>>>;

fn store(ctx: &egui::Context) -> Store {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Store>(egui::Id::unique("card-memo"))
            .clone()
    })
}

/// 持ち主 owner の、鍵 id の置き場（無ければ空で作る）
pub(crate) fn slot<T: Default + Send + Sync + 'static>(
    ctx: &egui::Context,
    owner: u64,
    id: egui::Id,
) -> Arc<T> {
    // 画面の外の紙では、画面の作り置き（テクスチャは画面の物で、紙では読めない）を使わず、足しもしない
    if lensbench_gui_kit::image_util::off_screen(ctx) {
        return Arc::new(T::default());
    }
    let store = store(ctx);
    let mut all = store.lock();
    let o = all.entry(owner).or_default();
    o.used = true;
    let s = (o.slots.entry((id, TypeId::of::<T>()))).or_insert_with(|| Arc::new(T::default()));
    // 鍵に型が入っているので、いつも T
    s.clone().downcast().unwrap_or_default()
}

/// 結果の世代 gen ごとに 1 度だけ作る（図の格子など。毎フレーム JSON から作り直さない）。owner は出しているパネルの番号
pub(crate) fn memo<T: Send + Sync + 'static>(
    ui: &egui::Ui,
    owner: u64,
    key: impl std::hash::Hash + std::fmt::Debug,
    gen: u64,
    f: impl FnOnce() -> T,
) -> Arc<T> {
    struct Made<T>(Mutex<Option<(u64, Arc<T>)>>);
    impl<T> Default for Made<T> {
        fn default() -> Self {
            Made(Mutex::new(None))
        }
    }
    let id = ui.make_persistent_id(("memo", key));
    let s = slot::<Made<T>>(ui.ctx(), owner, id);
    if let Some((g, v)) = &*s.0.lock() {
        if *g == gen {
            return v.clone();
        }
    }
    // f は egui や別の作り置きを使うので、鍵を握らずに作る
    let v = Arc::new(f());
    *s.0.lock() = Some((gen, v.clone()));
    v
}

/// 無くなった持ち主の作り置きを捨てる（毎フレーム、描く前に呼ぶ）。前に呼んだ後に描いた物は、alive が知らなくても
/// 残す（描いている物を毎フレーム作り直さない）
pub(crate) fn sweep(ctx: &egui::Context, alive: impl Fn(u64) -> bool) {
    let store = store(ctx);
    // テクスチャを捨てると egui に触るので、鍵を放してから捨てる
    let gone: Vec<Owned> = {
        let mut all = store.lock();
        all.extract_if(|k, o| !std::mem::take(&mut o.used) && !alive(*k))
            .map(|(_, o)| o)
            .collect()
    };
    drop(gone);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 持ち主が無くなると捨てる。隠れているだけの物と、描いている物は残す
    #[test]
    fn only_gone_owners_are_dropped() {
        let ctx = egui::Context::default();
        let draw = |owners: &[u64]| {
            let mut made = 0;
            let _ = ctx.run_ui(Default::default(), |ui| {
                for &o in owners {
                    memo(ui, o, "x", 1, || made += 1);
                }
            });
            made
        };
        assert_eq!(draw(&[1, 2, 3]), 3);
        sweep(&ctx, |_| false);
        assert_eq!(draw(&[1]), 0, "drawn since the last sweep");
        sweep(&ctx, |o| o == 2);
        // 1 は描いたばかり、2 は隠れているだけ、3 は無くなった
        assert_eq!(draw(&[1, 2, 3]), 1);
    }
}
