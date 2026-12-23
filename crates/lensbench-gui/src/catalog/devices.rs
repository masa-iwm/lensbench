//! カタログのカメラ・光源の品（serve の `lenses` の `kind` が `camera`・`source` の行）を、検出器のセンサと光源の欄から
//! 選ぶための写し。App が画面ごとに egui の記憶に置き（[`share`]）、欄はそこから読む（系の設定・光量の通し計算の
//! パネルまで一覧を引数で渡さない）。まだ読んでいなければ、欄が頼み（[`request`]）、App が読む

use std::sync::Arc;

use egui::Id;
use lensbench_project::device_item::{CameraItem, LightItem};
use lensbench_project::light::Channel;
use lensbench_project::light::Sensor;
use serde_json::{json, Value};

use super::{LensRow, RowKind};
use crate::json_view::fmt_num;
use lensbench_gui_base::i18n::{tr, trf};

/// カタログのカメラか光源の品 1 つ
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Device {
    pub vendor: String,
    pub part: String,
    pub title: String,
    /// カメラ（センサは品に入れた形。`sensor_model` は引いた後）
    pub camera: Option<CameraItem>,
    pub light: Option<LightItem>,
}

/// 置いた欄が読むカタログのカメラ・光源の一覧（`loaded` はカタログを読み終えたか）
#[derive(Debug, Clone, Default)]
pub(crate) struct Devices {
    pub list: Vec<Device>,
    pub loaded: bool,
}

impl Device {
    /// 一覧の行から（カメラ・光源でない行、読めない行は None）
    pub(crate) fn of(r: &LensRow) -> Option<Device> {
        // カメラ・光源の行だけ、残りの欄を読む（全部の行を通して見るので覚えない）
        if !matches!(r.kind, RowKind::Camera | RowKind::Source) {
            return None;
        }
        let rest = r.rest.parse();
        let (camera, light) = match r.kind {
            RowKind::Camera => {
                let mut c: CameraItem = serde_json::from_value(rest["camera"].clone()).ok()?;
                // 品が sensor_model で引くセンサは、行の `sensor`（serve が引いたもの）を品に入れる
                if c.sensor.is_none() {
                    c.sensor = Some(Box::new(
                        serde_json::from_value(rest["sensor"].clone()).ok()?,
                    ));
                    c.sensor_model.clear();
                }
                (Some(c), None)
            }
            RowKind::Source => (
                None,
                Some(serde_json::from_value(rest["light"].clone()).ok()?),
            ),
            _ => return None,
        };
        Some(Device {
            vendor: r.vendor.clone(),
            part: r.part.clone(),
            title: rest["title"].as_str().unwrap_or_default().to_string(),
            camera,
            light,
        })
    }

    /// 欄に出す名前（メーカーと型番）
    pub(crate) fn name(&self) -> String {
        format!("{} {}", self.vendor, self.part)
    }

    /// 参照 `{"vendor", "part"}`
    pub(crate) fn part_ref(&self) -> Value {
        json!({"vendor": self.vendor, "part": self.part})
    }

    /// カメラのモードの名前と既定のモード
    pub(crate) fn modes(&self) -> (Vec<String>, String) {
        let Some(c) = &self.camera else {
            return (Vec::new(), String::new());
        };
        let names: Vec<String> = c.modes.keys().cloned().collect();
        let def = c
            .mode_of(None)
            .ok()
            .flatten()
            .map(|(k, _)| k.to_string())
            .unwrap_or_default();
        (names, def)
    }

    /// 使える解析が限られる品の印（QE の無いカメラは「QE なし」、公称の波長だけの光源は「幅なし」）。無ければ None
    pub(crate) fn limit(&self) -> Option<&'static str> {
        if let Some(s) = self.camera.as_ref().and_then(|c| c.sensor.as_ref()) {
            return s.qe.is_none().then(|| tr("no QE"));
        }
        self.light
            .as_ref()
            .filter(|l| {
                matches!(
                    l.spectrum,
                    lensbench_project::light::Spectrum::Nominal { .. }
                )
            })
            .map(|_| tr("no width"))
    }

    /// 欄と一覧に出す名前（印があれば後ろに付ける）
    pub(crate) fn label(&self) -> String {
        match self.limit() {
            Some(m) => format!("{} ({m})", self.name()),
            None => self.name(),
        }
    }

    /// カラーのセンサ（色 `channel` を選ぶ）か
    pub(crate) fn color(&self) -> bool {
        self.camera
            .as_ref()
            .and_then(|c| c.sensor.as_ref())
            .is_some_and(|s| s.filter.bayer().is_some())
    }

    /// 検出器に入るセンサの値と注意（モード mode、色 channel。省略は既定）
    pub(crate) fn sensor(
        &self,
        mode: Option<&str>,
        channel: Option<Channel>,
    ) -> Result<(Sensor, Vec<String>), String> {
        let c = self
            .camera
            .as_ref()
            .ok_or_else(|| trf("{} is not a camera", &[&self.name()]))?;
        c.sensor(&Default::default(), mode, channel)
    }

    /// 品の要の値を 1 行で（カメラは画素・画素数・フィルタ・量子効率の最大、光源は中心と幅・最大の出力）
    pub(crate) fn summary(&self) -> String {
        if let Some(s) = self.camera.as_ref().and_then(|c| c.sensor.as_ref()) {
            let pitch = match &s.pixel_um {
                lensbench_project::light::PixelPitch::Square(p) => fmt_num(*p),
                lensbench_project::light::PixelPitch::Rect([x, y]) => {
                    format!("{} × {}", fmt_num(*x), fmt_num(*y))
                }
            };
            let mut t = trf(
                "{} µm pixels, {} × {}, {}",
                &[
                    &pitch,
                    &s.pixels[0],
                    &s.pixels[1],
                    &filter_name(s.filter.name()),
                ],
            );
            match s.qe.as_ref().map(|q| q.peak()) {
                Some((q, l)) if q.is_finite() => t.push_str(&match l {
                    Some(l) => trf(", QE {} at {} µm", &[&fmt_num(q), &fmt_num(l)]),
                    None => trf(", QE {}", &[&fmt_num(q)]),
                }),
                Some(_) => {}
                // QE の資料が無い品（解析は QE = 1 として計算し注意を出す）
                None => {
                    t.push_str(", ");
                    t.push_str(tr("no QE"));
                }
            }
            return t;
        }
        if let Some(l) = &self.light {
            let (c, w) = l.center_fwhm_um();
            let mut t = if w.is_finite() {
                trf(
                    "{} µm, FWHM {} µm",
                    &[
                        &fmt_num((c * 1e4).round() / 1e4),
                        &fmt_num((w * 1e4).round() / 1e4),
                    ],
                )
            } else {
                // 公称の波長だけの品
                trf("{} µm, no width", &[&fmt_num((c * 1e4).round() / 1e4)])
            };
            if let Some(p) = l.power_max_w {
                t.push_str(&trf(", up to {} mW", &[&fmt_num(p * 1e3)]));
            }
            return t;
        }
        String::new()
    }
}

/// 一覧の行の仕様 specs から、使える解析が限られる品の印（[`Device::limit`] と同じ。表の「仕様」の列の頭に出す）。
/// 印が無ければ空
pub(crate) fn spec_limit(specs: &[(&str, &Value)]) -> Vec<String> {
    let is = |k: &str, v: &str| specs.iter().any(|(n, x)| *n == k && x.as_str() == Some(v));
    let mark = if is("qe_from", "none") {
        tr("no QE")
    } else if is("spectrum_from", "nominal") {
        tr("no width")
    } else {
        return Vec::new();
    };
    vec![mark.to_string()]
}

/// センサのフィルタの表示名
fn filter_name(k: &str) -> &'static str {
    match k {
        "bayer" => tr("color"),
        "polarizer" => tr("polarized"),
        "bayer_polarizer" => tr("color polarized"),
        _ => tr("mono"),
    }
}

impl Devices {
    /// 一覧の行から（カメラ・光源の行だけ）
    pub(crate) fn of(rows: &[LensRow], loaded: bool) -> Devices {
        Devices {
            list: (lensbench_core::par::map(rows, Device::of).into_iter())
                .flatten()
                .collect(),
            loaded,
        }
    }

    /// 品（メーカー・型番。大小を区別しない）
    pub(crate) fn find(&self, vendor: &str, part: &str) -> Option<&Device> {
        self.list.iter().find(|d| {
            d.vendor.eq_ignore_ascii_case(vendor.trim()) && d.part.eq_ignore_ascii_case(part.trim())
        })
    }

    /// カメラ（camera）か光源の品
    pub(crate) fn of_kind(&self, camera: bool) -> impl Iterator<Item = &Device> {
        self.list
            .iter()
            .filter(move |d| d.camera.is_some() == camera)
    }
}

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

/// カタログの一覧で選んだカメラ・光源の品を使うボタン（押したら true）。ステージは置かないので案内だけ
pub(crate) fn use_button(ui: &mut egui::Ui, r: &LensRow) -> bool {
    let (t, hint) = match r.kind {
        RowKind::Camera => (tr("📷 Use as the detector's sensor"), tr("Puts a camera detector at the image surface whose sensor refers to this catalog camera (also by double-click). The mode is chosen in the system properties")),
        RowKind::Source => (tr("💡 Add as a light source"), tr("Adds a light source of the project that refers to this catalog item (also by double-click). The power is set in the power budget panel")),
        _ => {
            ui.weak(tr("Stage: not placed. Give it as the stage of a range (ranges) in the project file"));
            return false;
        }
    };
    ui.button(t).on_hover_text(hint).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(d.of_kind(true).count(), 7);
        assert_eq!(d.of_kind(false).count(), 4);
        let cam = d.find("lb", "cam-5m-ge").unwrap();
        assert_eq!(
            cam.modes(),
            (vec!["12bit".into(), "8bit".into()], "12bit".into())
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
