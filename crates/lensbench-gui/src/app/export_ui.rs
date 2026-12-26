//! ファイルへの書き出し（.zmx・系のレポートと Excel のブック・要素の図面）。熱の構成の .zmx は実行のパネルから
//! （[`super::run_ops`]）

use super::*;

impl Core {
    /// 系を .zmx に書き出す。状態は全部を構成として、current_state なら今の状態だけ
    pub(super) fn write_zmx(&mut self, current_state: bool) {
        let d = crate::files::FileDialog::new().add_filter("Zemax", &["zmx"]);
        self.save_as(d, move |c, p| {
            c.call(
                Tag::Write,
                Call::Write {
                    path: p,
                    thermal: None,
                    current_state,
                },
            )
        });
    }

    /// 系のレポート（HTML）か系のまとめの Excel のブックを書き出す（保存先を選ぶ）
    pub(super) fn write_report(&mut self, xlsx: bool) {
        let d = if xlsx {
            crate::files::FileDialog::new()
                .add_filter("Excel", &["xlsx"])
                .set_file_name("system.xlsx")
        } else {
            crate::files::FileDialog::new()
                .add_filter("HTML", &["html"])
                .set_file_name("report.html")
        };
        self.save_as(d, move |c, mut p| {
            // 拡張子で HTML と Excel を分けるので、無ければ付ける（Linux の窓は補わない）
            if p.extension().is_none() {
                p.set_extension(if xlsx { "xlsx" } else { "html" });
            }
            let r = c.report_req(&p);
            c.call(Tag::Report, Call::Report(Box::new(r)))
        });
    }

    /// レポートを `to` に書く頼み。計算が読むのは一時ファイルなので、文書の名前を渡す（保存していなければ空）
    pub(super) fn report_req(&mut self, to: &Path) -> lensbench_engine::ReportReq {
        let name = self.d.loc.shown().and_then(|p| p.file_name());
        let source = name.map_or_else(String::new, |n| n.to_string_lossy().into());
        lensbench_engine::ReportReq {
            file: to.display().to_string(),
            layout: Some(self.report_layout_to_write()),
            source: Some(source),
            ..Default::default()
        }
    }

    /// 要素の図面（ISO 10110、特注の要素）を HTML に書き出す（保存先を選ぶ）
    pub(super) fn write_drawings(&mut self) {
        let d = crate::files::FileDialog::new()
            .add_filter("HTML", &["html"])
            .set_file_name("drawings.html");
        self.save_as(d, |c, p| {
            c.call(
                Tag::Drawing,
                Call::Drawing(Box::new(lensbench_engine::DrawingReq {
                    file: p.display().to_string(),
                    ..Default::default()
                })),
            )
        });
    }
}
