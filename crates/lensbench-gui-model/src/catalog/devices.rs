//! 一覧のカメラ・光源の品（検出器のセンサと光源の欄が選ぶ）

use lensbench_core::text::fmt_num;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::device_item::{CameraItem, LightItem};
use lensbench_project::light::{Channel, PixelPitch, Sensor, Spectrum};
use serde_json::{json, Value};

use super::rows::{LensRow, RowKind};

/// カタログのカメラか光源の品 1 つ
#[derive(Debug, Clone, PartialEq)]
pub struct Device {
    pub vendor: String,
    pub part: String,
    pub title: String,
    /// カメラ（センサは品に入れた形。`sensor_model` は引いた後）
    pub camera: Option<CameraItem>,
    pub light: Option<LightItem>,
}

/// 置いた欄が読むカタログのカメラ・光源の一覧（`loaded` はカタログを読み終えたか）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Devices {
    pub list: Vec<Device>,
    pub loaded: bool,
}

impl Device {
    /// 一覧の行から（カメラ・光源でない行、読めない行は None）
    pub fn of(r: &LensRow) -> Option<Device> {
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
    pub fn name(&self) -> String {
        format!("{} {}", self.vendor, self.part)
    }

    /// 参照 `{"vendor", "part"}`
    pub fn part_ref(&self) -> Value {
        json!({"vendor": self.vendor, "part": self.part})
    }

    /// カメラのモードの名前（名前の中の数は大きさの順: "ISO 800" は "ISO 1600" の前）と既定のモード
    pub fn modes(&self) -> (Vec<String>, String) {
        let Some(c) = &self.camera else {
            return (Vec::new(), String::new());
        };
        let mut names: Vec<String> = c.modes.keys().cloned().collect();
        names.sort_by_cached_key(|n| number_key(n));
        let def = c
            .mode_of(None)
            .ok()
            .flatten()
            .map(|(k, _)| k.to_string())
            .unwrap_or_default();
        (names, def)
    }

    /// 使える解析が限られる品の印（QE の無いカメラは「QE なし」、公称の波長だけの光源は「幅なし」）。無ければ None
    pub fn limit(&self) -> Option<&'static str> {
        if let Some(s) = self.camera.as_ref().and_then(|c| c.sensor.as_ref()) {
            return s.qe.is_none().then(|| tr("no QE"));
        }
        self.light
            .as_ref()
            .filter(|l| matches!(l.spectrum, Spectrum::Nominal { .. }))
            .map(|_| tr("no width"))
    }

    /// 欄と一覧に出す名前（印があれば後ろに付ける）
    pub fn label(&self) -> String {
        match self.limit() {
            Some(m) => format!("{} ({m})", self.name()),
            None => self.name(),
        }
    }

    /// カラーのセンサ（色 `channel` を選ぶ）か
    pub fn color(&self) -> bool {
        self.camera
            .as_ref()
            .and_then(|c| c.sensor.as_ref())
            .is_some_and(|s| s.filter.is_color())
    }

    /// 検出器に入るセンサの値と注意（モード mode、色 channel。省略は既定）
    pub fn sensor(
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
    pub fn summary(&self) -> String {
        if let Some(s) = self.camera.as_ref().and_then(|c| c.sensor.as_ref()) {
            let pitch = match &s.pixel_um {
                PixelPitch::Square(p) => fmt_num(*p),
                PixelPitch::Rect([x, y]) => {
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

impl Devices {
    /// 一覧の行から（カメラ・光源の行だけ）
    pub fn of(rows: &[LensRow], loaded: bool) -> Devices {
        Devices {
            list: (lensbench_core::par::map(rows, Device::of).into_iter())
                .flatten()
                .collect(),
            loaded,
        }
    }

    /// 品（メーカー・型番。大小を区別しない）
    pub fn find(&self, vendor: &str, part: &str) -> Option<&Device> {
        self.list.iter().find(|d| {
            d.vendor.eq_ignore_ascii_case(vendor.trim()) && d.part.eq_ignore_ascii_case(part.trim())
        })
    }

    /// カメラ（camera）か光源の品
    pub fn of_kind(&self, camera: bool) -> impl Iterator<Item = &Device> {
        self.list
            .iter()
            .filter(move |d| d.camera.is_some() == camera)
    }
}

/// 一覧の行の仕様 specs から、使える解析が限られる品の印（[`Device::limit`] と同じ。表の「仕様」の列の頭に出す）。
/// 印が無ければ空
pub(super) fn spec_limit(specs: &[(&str, &Value)]) -> Vec<String> {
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
        "bayer" | "xtrans" => tr("color"),
        "polarizer" => tr("polarized"),
        "bayer_polarizer" => tr("color polarized"),
        _ => tr("mono"),
    }
}

/// 名前を、数でない所と数の並びに分けた並べ替えの鍵（"ISO 800" → [("ISO ", 800)]）
fn number_key(name: &str) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    let mut rest = name;
    while !rest.is_empty() {
        let digit = |c: char| c.is_ascii_digit();
        let (text, tail) = rest.split_at(rest.find(digit).unwrap_or(rest.len()));
        let (num, tail) = tail.split_at(tail.find(|c| !digit(c)).unwrap_or(tail.len()));
        out.push((text.to_string(), num.parse().unwrap_or(0)));
        rest = tail;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::number_key;

    #[test]
    fn numbers_in_mode_names_sort_by_size() {
        let mut v = [
            "ISO 12800",
            "ISO 100",
            "ISO 800",
            "ISO 1600",
            "base ISO",
            "12bit",
            "8bit",
        ];
        v.sort_by_cached_key(|n| number_key(n));
        assert_eq!(
            v,
            [
                "8bit",
                "12bit",
                "ISO 100",
                "ISO 800",
                "ISO 1600",
                "ISO 12800",
                "base ISO"
            ]
        );
    }
}
