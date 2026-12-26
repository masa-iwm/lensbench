//! 品の STEP の共有の置き場の設定（アプリ版。`lensbench_cad::Store`）と、カタログのフォルダの窓の欄
#[cfg(not(target_arch = "wasm32"))]
use egui::{RichText, Ui};
#[cfg(not(target_arch = "wasm32"))]
use lensbench_gui_base::i18n::tr;
#[cfg(not(target_arch = "wasm32"))]
use lensbench_gui_model::catalog::cad::store_note;
use lensbench_gui_model::catalog::cad::CadStore;

/// 取るときに使う置き場に決める（アプリ版。URL が空なら環境変数か組み込みの置き場）
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn apply(st: &CadStore) {
    let [url, id, secret] = st.used();
    lensbench_cad::set_store(Some(lensbench_cad::Store {
        url,
        id,
        secret,
        read_only: false,
    }));
}

/// 品の STEP の共有の置き場の欄（カタログのフォルダの窓）。変えたらすぐ使う
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn cad_store_ui(ui: &mut Ui, st: &mut CadStore) {
    ui.label(tr("Shared store for item STEP files"));
    let before = st.clone();
    egui::Grid::new("cad_store").num_columns(2).show(ui, |ui| {
        let lbl = ui.label(tr("URL"));
        ui.add(
            egui::TextEdit::singleline(&mut st.url)
                .hint_text("https://….pages.dev/cad")
                .desired_width(360.0),
        )
        .labelled_by(lbl.id);
        ui.end_row();
        let lbl = ui.label(tr("Client ID"));
        ui.add(egui::TextEdit::singleline(&mut st.id).desired_width(360.0))
            .labelled_by(lbl.id);
        ui.end_row();
        let lbl = ui.label(tr("Client Secret"));
        ui.add(
            egui::TextEdit::singleline(&mut st.secret)
                .password(true)
                .desired_width(360.0),
        )
        .labelled_by(lbl.id);
        ui.end_row();
    });
    ui.label(RichText::new(store_note()).small().weak());
    if lensbench_cad::has_default_store() && st.url.trim().is_empty() {
        ui.label(
            RichText::new(tr("When empty, the store built into this edition is used."))
                .small()
                .weak(),
        );
    }
    if *st != before {
        apply(st);
    }
}

#[cfg(test)]
mod tests {
    use super::CadStore;

    /// 置き場の Client Secret は設定ファイルに書かず、読まない（前の版の設定に書いてあっても捨てる）
    #[test]
    fn secret_is_not_saved() {
        let st = CadStore {
            url: "https://x/cad".into(),
            id: "cid".into(),
            secret: "s3cret".into(),
        };
        let t = ron::to_string(&st).unwrap();
        assert!(t.contains("cid") && !t.contains("s3cret"), "{t}");
        let back: CadStore = ron::from_str(&t).unwrap();
        assert!(back.secret.is_empty());
        let old: CadStore = ron::from_str(r#"(url: "u", id: "i", secret: "old")"#).unwrap();
        assert!(old.secret.is_empty() && old.id == "i");
    }
}
