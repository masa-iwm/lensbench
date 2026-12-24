//! 「はい・いいえ」の確かめ。パネルを描いている途中で OS の窓を開かず、答えは後で続き（`then`）に渡す。
//! 窓は egui のモーダルで、すべてのパネルを描いた後に出す。人の答えを待たない運転（`--tour`）では聞かずに「いいえ」

use super::*;

/// 答え（true が「はい」）を受けて続ける処理
type Then = Box<dyn FnOnce(&mut Core, bool)>;

/// 答えを待っている確かめ
pub(super) struct Ask {
    title: String,
    text: String,
    /// 答え（true が「はい」）を受けて続ける
    then: Then,
    /// 作ったフレームか（そのフレームの Enter は答えに取らない）
    fresh: bool,
    /// Web 版: 確かめを出した別の窓のパネル（その窓に出す）
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    from: Option<u64>,
}

impl Core {
    /// 確かめる（使っている光源・Web 版のブラウザに残したファイルを消すとき）。答えは後で `then` に渡す（待たない運転では今すぐ「いいえ」）。前の確かめが残っていれば「いいえ」で閉じる
    pub(super) fn ask(
        &mut self,
        title: &str,
        text: &str,
        then: impl FnOnce(&mut Core, bool) + 'static,
    ) {
        if let Some(a) = self.d.ask.take() {
            (a.then)(self, false);
        }
        if crate::files::unattended() {
            then(self, false);
            return;
        }
        self.d.ask = Some(Ask {
            title: title.to_string(),
            text: text.to_string(),
            then: Box::new(then),
            fresh: true,
            from: self.drawing_in,
        });
        // メニューの名前・項目に打つつもりの Enter を、答えに取らない
        self.fx.push(msg::Effect::LeaveMenus);
        // 窓は本体に出る。別の窓から頼んだ確かめに気付けるように、本体を（裏の文書の窓からなら、その文書のタブで）
        // 前に出す。Web 版は頼んだ窓に出す
        if cfg!(not(target_arch = "wasm32")) {
            self.doc_req = Some(super::doc::DocAct::Switch(self.d.id));
            self.fx.push(msg::Effect::Front);
        }
    }

    /// 答えを待っている確かめを出した別の窓のパネル
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(super) fn ask_from(&self) -> Option<u64> {
        self.d.ask.as_ref().and_then(|a| a.from)
    }

    /// 確かめの窓（すべてのパネルを描いた後に呼ぶ）
    pub(super) fn ask_ui(&mut self, ctx: &egui::Context) {
        let Some(a) = &self.d.ask else {
            return;
        };
        let fresh = a.fresh;
        let mut answer = None;
        let r = egui::Modal::new(egui::Id::unique("lensbench-ask")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.heading(&a.title);
            ui.add_space(4.0);
            ui.label(&a.text);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let yes = ui.button(tr("yes"));
                if yes.clicked() || (!fresh && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    answer = Some(true);
                }
                if ui.button(tr("no")).clicked() {
                    answer = Some(false);
                }
            });
        });
        // 外のクリック・Esc は「いいえ」
        if answer.is_none() && r.should_close() {
            answer = Some(false);
        }
        if let Some(a) = &mut self.d.ask {
            a.fresh = false;
        }
        if let Some(yes) = answer {
            if let Some(a) = self.d.ask.take() {
                (a.then)(self, yes);
            }
        }
    }
}
