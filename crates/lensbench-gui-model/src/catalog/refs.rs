//! 文書がカタログのカメラ・光源の品を指すときの値: 検出器のセンサの参照（品・モード・色）と、参照を外して写す値、
//! 光源の参照

use lensbench_core::text::fmt_num;
use lensbench_docedit::beam_doc::{new_source, source_ops};
use lensbench_docedit::elem::new_detector;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::device_ref::SensorRef;
use lensbench_project::light::{Channel, LightSource, Sensor, CAMERA};
use lensbench_project::{doc_ops::DocOp, DetectorBlock, PartRef, Project};
use serde_json::{json, Value};

use super::{Device, Devices};

/// センサの色の選び（None は全部の色の画素）
pub const CHANNELS: [Option<Channel>; 4] =
    [None, Some(Channel::R), Some(Channel::G), Some(Channel::B)];

/// 色の選びの名前
pub fn channel_name(c: Option<Channel>) -> &'static str {
    match c {
        Some(Channel::R) => tr("Red"),
        Some(Channel::G) => tr("Green"),
        Some(Channel::B) => tr("Blue"),
        None => tr("All (color pixel grid)"),
    }
}

/// センサの参照の 1 行（品と、選んだモード・色）
pub fn sensor_ref_text(r: &SensorRef) -> String {
    let mut t = format!("{} {}", r.catalog.vendor, r.catalog.part);
    let channel = r.channel.map(|c| channel_name(Some(c)));
    for x in r.mode.as_deref().into_iter().chain(channel) {
        t.push_str(", ");
        t.push_str(x);
    }
    t
}

/// センサの要の値の 1 行
pub fn sensor_text(s: &Sensor) -> String {
    trf(
        "Full well {} e⁻, read noise {} e⁻, {} bits",
        &[&fmt_num(s.full_well), &fmt_num(s.read_noise), &s.bits],
    )
}

/// 参照の品がカタログに無いときの文
pub fn not_listed_text(r: &PartRef) -> String {
    trf(
        "{} {} is not in the catalogs (add its catalog folder in File > Catalog folders…)",
        &[&r.vendor, &r.part],
    )
}

/// 参照の品の値が分からず、写せないときの文（reading: 一覧を読んでいる間）
pub fn unknown_text(r: &PartRef, reading: bool) -> String {
    match reading {
        true => tr("Reading the catalogs…").to_string(),
        false => not_listed_text(r),
    }
}

impl Device {
    /// このカメラを指す検出器の `sensor`（モードは品の既定、カラーは全部の色の画素）
    pub fn sensor_ref(&self) -> Value {
        json!({ "catalog": self.part_ref() })
    }

    /// センサをこのカメラの参照にした検出器。今の検出器 now が無いかセンサを持たない種類（takes_sensor が偽）なら、
    /// 新しいカメラの検出器
    pub fn detector(
        &self,
        now: Option<&DetectorBlock>,
        takes_sensor: impl Fn(&str) -> bool,
    ) -> DetectorBlock {
        let mut det = (now.filter(|x| takes_sensor(&x.kind)).cloned())
            .unwrap_or_else(|| new_detector(CAMERA));
        det.params.insert("sensor".into(), self.sensor_ref());
        det
    }

    /// 光源 s をこの品の参照に（パワーは品の最大か 1 mW の小さい方）
    pub fn refer_from(&self, s: &mut LightSource) {
        let max = self.light.as_ref().and_then(|l| l.power_max_w);
        s.catalog = Some(PartRef {
            vendor: self.vendor.clone(),
            part: self.part.clone(),
        });
        s.power_w = Some(max.map_or(1e-3, |m| m.min(1e-3)));
    }

    /// この品を参照する光源を足す操作と、足した光源の id（空いている `S1`・`S2`…）
    pub fn source_ops(&self, p: &Project) -> Result<(Vec<DocOp>, String), String> {
        let mut v = p.sources.clone();
        let mut s = new_source(&v);
        self.refer_from(&mut s);
        let id = s.id.clone();
        v.push(s);
        Ok((source_ops(p, &v)?, id))
    }
}

impl Devices {
    /// 参照 r の品の値（プロジェクトの `sensor` の形）。品が一覧に無いか読めなければ None
    pub fn sensor_value(&self, r: &SensorRef) -> Option<Value> {
        let d = self.find(&r.catalog.vendor, &r.catalog.part)?;
        let (s, _) = d.sensor(r.mode.as_deref(), r.channel).ok()?;
        serde_json::to_value(s).ok()
    }

    /// 参照をやめて欄の値にするときの `sensor`: 今の参照 now の品の値を写す。品が一覧に無ければ None（参照のまま。
    /// 黙って仮の値にして型番を失わない）。読める参照が無ければ仮の値（新しいカメラと同じ）
    pub fn sensor_without_ref(&self, now: Option<&SensorRef>) -> Option<Value> {
        match now {
            Some(r) => self.sensor_value(r),
            None => Some(new_detector(CAMERA).params["sensor"].clone()),
        }
    }
}
