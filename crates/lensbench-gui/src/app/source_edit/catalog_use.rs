//! カタログのカメラ・光源の品を入れる: カメラは最後の検出器のセンサの参照に、光源はプロジェクトの光源の参照に
//! （カタログのパネルのボタン・ダブルクリック。[`crate::catalog::Action::UseDevice`]）

use super::*;
use lensbench_docedit::selection::Pick;
use lensbench_docedit::sys_parts::{SysHead, SysParts};
use lensbench_gui_model::catalog::Device;

impl Lights {
    /// カタログの光源の品 d を参照する光源を足す（id は空いている `S1`・`S2`…、パワーは品の最大か 1 mW の小さい方）
    pub(in crate::app) fn add_catalog(&mut self, d: &Device) -> String {
        self.add();
        let max = d.light.as_ref().and_then(|l| l.power_max_w);
        let s = self.sources.last_mut().expect("just added");
        s.catalog = Some(lensbench_project::PartRef {
            vendor: d.vendor.clone(),
            part: d.part.clone(),
        });
        s.power_w = Some(max.map_or(1e-3, |m| m.min(1e-3)));
        s.id.clone()
    }
}

impl Core {
    /// カタログのカメラ（camera）か光源の品を入れる
    pub(in crate::app) fn use_device(&mut self, vendor: &str, part: &str, camera: bool) {
        let Some(d) = self.browser.list.devices.find(vendor, part).cloned() else {
            self.fail(trf(
                "{} {}: no such item in the catalogs",
                &[&vendor, &part],
            ));
            return;
        };
        let r = if camera {
            self.use_camera(&d)
        } else {
            self.use_source(&d)
        };
        match r {
            Ok(t) => self.info(t),
            Err(e) => self.fail(e),
        }
    }

    /// 最後の検出器のセンサをカメラ d の参照に（検出器が無いかセンサを持たない種類なら、カメラの検出器を置く）
    fn use_camera(&mut self, d: &Device) -> Result<String, String> {
        use lensbench_docedit::sys_doc::SysDoc;
        let v = self.d.doc.gui_view();
        let mut sd = SysDoc::new(self.d.doc.truth_ref(), v.state.as_deref(), &v.sys_own)
            .on_beam(v.beam.as_deref());
        if let Some(b) = sd.detector_blocked() {
            return Err(tr(b).to_string());
        }
        let mut det = match sd.detector() {
            Some(x) if crate::ext::takes_sensor(&x.kind) => x.clone(),
            _ => crate::combo::new_detector(lensbench_project::light::CAMERA),
        };
        let mut r = serde_json::Map::new();
        r.insert("catalog".into(), d.part_ref());
        // カラーのセンサは色を選ばずに全部の色の画素（系の設定で 1 色を選べる）
        det.params.insert("sensor".into(), Value::Object(r));
        sd.set_detector(Some(det));
        self.apply_sys_doc(&sd)?;
        self.msgs.push(Msg::SystemSettings);
        Ok(trf(
            "The detector's sensor refers to {} (mode and color in the system properties)",
            &[&d.name()],
        ))
    }

    /// 光源 d を参照する光源を足す
    fn use_source(&mut self, d: &Device) -> Result<String, String> {
        let p = self.d.doc.truth();
        let mut l = Lights::of(&p);
        let id = l.add_catalog(d);
        let l = l.checked(&p)?;
        self.msgs.push(Msg::DocOps(l.ops()));
        self.msgs.push(Msg::Pick(Pick::Source(id.clone())));
        Ok(trf(
            "Added light source {} ({}). Set its power in the properties",
            &[&id, &d.name()],
        ))
    }
}
