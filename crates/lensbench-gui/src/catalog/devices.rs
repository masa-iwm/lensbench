//! カタログのカメラ・光源の品（serve の `lenses` の `kind` が `camera`・`source` の行）を、検出器のセンサと光源の欄から
//! 選ぶための写し。App が画面ごとに egui の記憶に置き（[`share`]）、欄はそこから読む（系の設定・光量の通し計算の
//! パネルまで一覧を引数で渡さない）。まだ読んでいなければ、欄が頼み（[`request`]）、App が読む

use std::sync::Arc;

use egui::Id;
use lensbench_gui_base::i18n::tr;
use lensbench_gui_model::catalog::{Device, Devices};

fn list_id() -> Id {
    Id::unique("lensbench-catalog-devices")
}

fn want_id() -> Id {
    Id::unique("lensbench-catalog-devices-wanted")
}

/// 画面ごとに App が置く一覧
pub(crate) fn share(ctx: &egui::Context, d: Arc<Devices>) {
    ctx.data_mut(|m| m.insert_temp(list_id(), d));
}

/// 欄が読む一覧（まだ読んでいなければ頼む）
pub(crate) fn get(ui: &egui::Ui) -> Arc<Devices> {
    let d: Arc<Devices> = ui.data(|m| m.get_temp(list_id())).unwrap_or_default();
    if !d.loaded {
        ui.data_mut(|m| m.insert_temp(want_id(), true));
    }
    d
}

/// 欄が一覧を頼んだか（頼みは取り消す）
pub(crate) fn take_request(ctx: &egui::Context) -> bool {
    ctx.data_mut(|m| m.remove_temp::<bool>(want_id()))
        .unwrap_or(false)
}

/// 参照の品の選び（コンボ）。返すのは選び直した品。none は「品を使わない」の文（None なら出さない）
pub(crate) fn pick(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    devs: &Devices,
    camera: bool,
    cur: Option<(&str, &str)>,
    none: Option<&str>,
) -> Option<Option<Device>> {
    let shown = match cur {
        Some((v, p)) => format!("{v} {p}"),
        None => none.unwrap_or_default().to_string(),
    };
    let mut out = None;
    let r = egui::ComboBox::from_id_salt(id)
        .selected_text(shown)
        .width(ui.available_width().clamp(120.0, 200.0))
        .show_ui(ui, |ui| {
            if let Some(n) = none {
                if ui.selectable_label(cur.is_none(), n).clicked() && cur.is_some() {
                    out = Some(None);
                }
            }
            let mut any = false;
            for d in devs.of_kind(camera) {
                any = true;
                let on = cur.is_some_and(|(v, p)| {
                    d.vendor.eq_ignore_ascii_case(v) && d.part.eq_ignore_ascii_case(p)
                });
                let r = ui
                    .selectable_label(on, d.label())
                    .on_hover_text(format!("{}\n{}", d.title, d.summary()));
                if r.clicked() && !on {
                    out = Some(Some(d.clone()));
                }
            }
            if !any {
                ui.weak(if !devs.loaded {
                    tr("Reading the catalogs…")
                } else if camera {
                    tr("No cameras in the catalogs (add catalog folders in File > Catalog folders…)")
                } else {
                    tr("No light sources in the catalogs (add catalog folders in File > Catalog folders…)")
                });
            }
        });
    r.response.accessible_name(label);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use lensbench_gui_base::parts::{LensFilter, LensSort};
    use lensbench_gui_model::catalog::{filter_lenses, KindChoices, LensRow};
    use lensbench_project::light::Channel;
    use serde_json::json;

    fn rows() -> Vec<LensRow> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lenses/LBD");
        let v = lensbench_engine::Session::new()
            .browse("lenses", &json!({ "lens_catalogs": [p] }))
            .unwrap();
        crate::catalog::parse_full(&v)
    }

    #[test]
    fn devices_from_rows() {
        let d = Devices::of(&rows(), true);
        assert_eq!(d.of_kind(true).count(), 8);
        assert_eq!(d.of_kind(false).count(), 4);
        // マウントとセンサの対角で絞る。カメラでない種類に替えると、見えなくなる条件は外れる
        let rows = rows();
        assert_eq!(KindChoices::of(&rows).mounts, ["C", "Fujifilm X"]);
        let mut q = LensFilter::default();
        q.set_kind(Some("camera".into()), None);
        let parts = |q: &LensFilter| -> Vec<String> {
            (filter_lenses(&rows, q, LensSort::Part, false).iter())
                .map(|&i| rows[i].part.clone())
                .collect()
        };
        q.mount = "Fujifilm X".into();
        assert_eq!(parts(&q), ["CAM-24X-ILC"]);
        q.mount.clear();
        q.sensor.min = Some(13.0);
        assert_eq!(parts(&q), ["CAM-24X-ILC", "CAM-2M-SPEC"]);
        q.sensor.max = Some(20.0);
        assert_eq!(parts(&q), ["CAM-2M-SPEC"]);
        assert_eq!(q.active().len(), 1);
        q.set_kind(Some("source".into()), None);
        assert!(q.active().is_empty());
        assert_eq!(parts(&q).len(), 4);
        let cam = d.find("lb", "cam-5m-ge").unwrap();
        assert_eq!(
            cam.modes(),
            (vec!["8bit".into(), "12bit".into()], "12bit".into())
        );
        assert!(!cam.color());
        // 品のセンサは sensor_model で引いたもの（serve の行の sensor）
        let (s, _) = cam.sensor(Some("8bit"), None).unwrap();
        assert_eq!((s.pixels, s.bits), ([2448, 2048], 8));
        let color = d.find("LB", "CAM-5C-GE").unwrap();
        assert!(color.color());
        assert_eq!(color.sensor(None, None).unwrap().0.cells().len(), 3);
        assert!(color.sensor(None, Some(Channel::G)).is_ok());
        let sld = d.find("LB", "SLD-840").unwrap();
        assert!(sld.light.is_some() && sld.summary().contains("0.84"));
        assert_eq!((sld.limit(), cam.limit()), (None, None));
    }

    /// QE の無いカメラ・公称の波長だけの光源は、選ぶ欄・説明・一覧の「仕様」の列に印
    #[test]
    fn items_without_qe_or_width_are_marked() {
        let _g = crate::english();
        let rows = rows();
        let d = Devices::of(&rows, true);
        let cam = d.find("LB", "CAM-2C-NOQE").unwrap();
        assert_eq!(cam.limit(), Some("no QE"));
        assert_eq!(cam.label(), "LB CAM-2C-NOQE (no QE)");
        assert!(cam.summary().ends_with(", no QE"), "{}", cam.summary());
        let (s, _) = cam.sensor(None, Some(Channel::R)).unwrap();
        assert_eq!(s.qe, None);
        let ld = d.find("LB", "LD-785-NOM").unwrap();
        assert_eq!(ld.limit(), Some("no width"));
        assert!(
            ld.summary().starts_with("0.785 µm, no width"),
            "{}",
            ld.summary()
        );
        let row = |p: &str| rows.iter().find(|r| r.part == p).unwrap().spec_summary();
        assert!(
            row("CAM-2C-NOQE").starts_with("no QE"),
            "{}",
            row("CAM-2C-NOQE")
        );
        assert!(
            row("LD-785-NOM").starts_with("no width"),
            "{}",
            row("LD-785-NOM")
        );
        assert!(!row("CAM-5M-GE").contains("no QE"));
    }
}
