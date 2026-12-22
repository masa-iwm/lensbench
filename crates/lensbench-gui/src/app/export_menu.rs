//! 結果をクリップボードに写す・ファイルに保存するメニュー（解析のグラフとレイアウト図）

use egui::Ui;
use lensbench_gui_base::i18n::tr;
use serde_json::Value;

/// 解析の結果のメニューから頼むこと
pub(super) enum ResOut {
    /// 図を画像にする（true は写す、false は PNG で保存）
    Shot(bool),
    /// 保存先を選んで書く（書く中身はメニューを押したときの結果）
    Save(crate::files::FileDialog, String),
}

/// 結果をクリップボードに写す欄（図の画像・JSON・テキスト（タブ区切り）・CSV）。解析のグラフの「コピー」とレイアウト図の
/// 「…」で同じ並び。図の画像を頼まれたら true（画面の写しを待って切り出すのは呼ぶ側）。写す中身 `v` は押したときに求める
pub(super) fn copy_items<V: std::ops::Deref<Target = Value>>(
    ui: &mut Ui,
    v: impl Fn() -> V,
    fig: bool,
) -> bool {
    use crate::export_table::{delimited, tables};
    let mut shot = false;
    if fig && ui.button(tr("Figure as image")).clicked() {
        shot = true;
        ui.close();
    }
    if ui.button(tr("JSON")).clicked() {
        ui.ctx()
            .copy_text(serde_json::to_string_pretty(&*v()).unwrap_or_default());
        ui.close();
    }
    if ui
        .button(tr("Text (tab-separated)"))
        .on_hover_text(tr(
            "Pastes into a spreadsheet. Multiple tables are separated by \"# name\" lines",
        ))
        .clicked()
    {
        ui.ctx().copy_text(delimited(&tables(&v()), '\t'));
        ui.close();
    }
    if ui.button(tr("CSV")).clicked() {
        ui.ctx().copy_text(delimited(&tables(&v()), ','));
        ui.close();
    }
    shot
}

/// 解析の結果を写す・保存するメニュー（JSON・テキスト（タブ区切り）・CSV。図の画像）
pub(super) fn result_export_menu(ui: &mut Ui, cmd: &str, v: &Value, fig: bool) -> Option<ResOut> {
    use crate::export_table::{delimited, tables};
    let copy = lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Copy ▼"), |ui| {
        copy_items(ui, || v, fig)
    });
    let mut out = (copy.inner == Some(true)).then_some(ResOut::Shot(true));
    lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Save ▼"), |ui| {
        for (label, ext) in [(tr("JSON…"), "json"), (tr("CSV…"), "csv")] {
            if ui.button(label).clicked() {
                ui.close();
                let text = if ext == "json" {
                    serde_json::to_string_pretty(v).unwrap_or_default()
                } else {
                    delimited(&tables(v), ',')
                };
                let d = crate::files::FileDialog::new()
                    .add_filter(ext.to_uppercase(), &[ext])
                    .set_file_name(format!("{cmd}.{ext}"));
                out = Some(ResOut::Save(d, text));
            }
        }
        if fig && ui.button(tr("Figure as image (PNG)…")).clicked() {
            ui.close();
            out = Some(ResOut::Shot(false));
        }
    });
    out
}

/// レイアウトの書き出しの形式（窓に出す名前・拡張子）。2D は断面、3D は立体
pub(crate) const LAYOUT_EXPORT_FORMATS: [(&str, &str); 8] = [
    ("SVG (2D)", "svg"),
    ("PNG (2D)", "png"),
    ("DXF (2D)", "dxf"),
    ("STEP (3D)", "step"),
    ("GLB (3D)", "glb"),
    ("glTF (3D)", "gltf"),
    ("OBJ (3D)", "obj"),
    ("STL (3D)", "stl"),
];

#[cfg(test)]
mod tests {
    use super::LAYOUT_EXPORT_FORMATS;
    use lensbench_export::LayoutFormat;
    use std::path::Path;

    /// 書き出しの窓の形式は全部書き出せて、名前の 2D・3D が書き出しの側と合う
    #[test]
    fn layout_export_formats_are_writable() {
        for (name, ext) in LAYOUT_EXPORT_FORMATS {
            let f = LayoutFormat::from_path(Path::new(&format!("a.{ext}")))
                .unwrap_or_else(|| panic!("{ext} を書き出せない"));
            assert_eq!(f.is_2d(), name.ends_with("(2D)"), "{name}");
        }
    }
}
