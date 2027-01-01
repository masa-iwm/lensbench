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
/// 「…」で同じ並び。図の画像を頼まれたら true（作るのは呼ぶ側）。写す中身 `v`（解析 cmd の結果）は押したときに求める
pub(super) fn copy_items<V: std::ops::Deref<Target = Value>>(
    ui: &mut Ui,
    cmd: &str,
    v: impl Fn() -> V,
    fig: bool,
) -> bool {
    use lensbench_gui_base::table_io::Sep;
    use lensbench_gui_model::results::sheet::spreadsheet;
    let shot = fig && ui.button(tr("Figure as image")).clicked();
    if fig {
        lensbench_gui_kit::widgets::fig_nav::image_back_menu(ui);
    }
    let mut text = None;
    if ui.button(tr("JSON")).clicked() {
        text = Some(serde_json::to_string_pretty(&*v()).unwrap_or_default());
    }
    if ui
        .button(tr("Text (tab-separated)"))
        .on_hover_text(tr(
            "Pastes into a spreadsheet. Multiple tables are separated by \"# name\" lines",
        ))
        .clicked()
    {
        text = Some(spreadsheet(cmd, &v(), Sep::Tab));
    }
    if ui.button(tr("CSV")).clicked() {
        text = Some(spreadsheet(cmd, &v(), Sep::Comma));
    }
    if shot || text.is_some() {
        ui.close();
    }
    if let Some(t) = text {
        ui.ctx().copy_text(t);
    }
    shot
}

/// 解析の結果を保存する項目（JSON・CSV・図の画像）。中身 `v` は押したときに求める
pub(super) fn save_items(
    ui: &mut Ui,
    cmd: &str,
    v: impl Fn() -> Value,
    fig: bool,
) -> Option<ResOut> {
    let mut out = None;
    for (label, ext) in [(tr("JSON…"), "json"), (tr("CSV…"), "csv")] {
        if ui.button(label).clicked() {
            ui.close();
            let text = if ext == "json" {
                serde_json::to_string_pretty(&v()).unwrap_or_default()
            } else {
                lensbench_gui_model::results::sheet::csv_file(cmd, &v())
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
    if fig {
        lensbench_gui_kit::widgets::fig_nav::image_back_menu(ui);
    }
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

/// 動きに沿った動画（動きのある文書だけ）
pub(crate) const LAYOUT_MOVIE: (&str, &str) = ("GIF (2D)", "gif");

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
