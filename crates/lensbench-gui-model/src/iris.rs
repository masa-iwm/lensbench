//! 絞りのスライダー: F 値の目盛り（1/3 段）と、serve の返事の `iris` の読み方・見せ方。つまみは対数で、左の端が開放

use lensbench_core::iris::Stopped;
use lensbench_core::text::fmt_sig;
use lensbench_gui_base::i18n::trf;
use lensbench_project::doc_ops::DocOp;
use lensbench_project::value_at::ValueAt;
use lensbench_project::Project;
use serde_json::Value;

/// 絞りの様子（serve の `load`・`system`・`motion_at` の返事の `iris`）
#[derive(Debug, Clone, PartialEq)]
pub struct Iris {
    /// 当てている F 値
    pub f_number: f64,
    /// 開放の F 値
    pub open: f64,
    /// 開放より明るい値を頼んで開放で止まっているか
    pub clamped: bool,
    /// 絞った開口（文書の `aperture` の形）
    pub aperture: Value,
    /// 絞って求め直したケラレ係数（変わらなければ null）
    pub vignetting: Value,
    /// 絞って直したアポダイゼーション（変わらなければ null）
    pub apodization: Value,
}

impl Iris {
    /// 返事 v から。F 値の無いシステム（アフォーカルなど）は None
    pub fn read(v: &Value) -> Option<Iris> {
        let i = &v["iris"];
        Some(Iris {
            f_number: i["f_number"].as_f64()?,
            open: i["open"].as_f64()?,
            clamped: i["clamped"] == true,
            aperture: i["aperture"].clone(),
            vignetting: i["vignetting"].clone(),
            apodization: i["apodization"].clone(),
        })
    }

    /// 物体側の NA・コーン角で書いたシステムの、絞った値（ほかの書き方では None）
    pub fn own_unit(&self) -> Option<String> {
        let v = fmt_sig(self.aperture["value"].as_f64()?, 4);
        match self.aperture["type"].as_str()? {
            "na" => Some(format!("NA {v}")),
            "cone" => Some(format!("{v}°")),
            _ => None,
        }
    }
}

/// 状態 from（None は基本）の後に、システムの値 fields と絞り i の値を持つ状態 name を足す操作。スライダーで絞った系と同じ計算に
/// なるように、開口のほか、絞って変わったケラレ係数・アポダイゼーションも書く。moved は、動きの位置の値をこの後で書く量か
pub(crate) fn state_ops(
    p: &Project,
    (from, name): (Option<&str>, &str),
    i: Option<&Iris>,
    mut fields: serde_json::Map<String, Value>,
    moved: impl Fn(&ValueAt) -> bool,
) -> Result<Vec<DocOp>, String> {
    if let Some(i) = i {
        fields.insert("aperture".into(), i.aperture.clone());
        if !i.apodization.is_null() {
            fields.insert("apodization".into(), i.apodization.clone());
        }
        if !i.vignetting.is_null() {
            if !fields.contains_key("fields") {
                // 視野は丸ごと置き換わるので、from での視野に係数だけを入れる
                let spec = match from {
                    Some(s) => p.with_state(s).map_err(|e| e.to_string())?.fields,
                    None => p.fields.clone(),
                };
                let v = serde_json::to_value(spec).map_err(|e| e.to_string())?;
                fields.insert("fields".into(), v);
            }
            fields["fields"]["vignetting"] = i.vignetting.clone();
        }
    }
    let mut ops = vec![DocOp::AddState {
        state: name.into(),
        from: from.map(str::to_string),
        after: from.map(str::to_string),
    }];
    // from から写した、書く値を上書きするピックアップは外す
    let old = p.states.iter().find(|s| Some(s.name.as_str()) == from);
    let old = old.map_or(&[][..], |s| &s.picks);
    let written = |at: &ValueAt| {
        if moved(at) {
            return true;
        }
        let ValueAt::System(x) = at else { return false };
        let mut k = x.system.split('/');
        match k.next() {
            Some("fields") => {
                fields.contains_key("fields") && matches!(k.next(), None | Some("vignetting"))
            }
            Some(top) => fields.contains_key(top),
            None => false,
        }
    };
    if old.iter().any(|k| written(&k.to)) {
        ops.push(DocOp::SetPicks {
            state: name.into(),
            picks: old.iter().filter(|k| !written(&k.to)).cloned().collect(),
        });
    }
    if !fields.is_empty() {
        ops.push(DocOp::SetState {
            state: name.into(),
            block: None,
            fields,
            rows: None,
        });
    }
    Ok(ops)
}

/// F 値の字（F/5.6）
pub fn label(f: f64) -> String {
    format!("F/{}", fmt_sig(f, 4))
}

/// 欄に打った F 値 f を読む。開放の値を丸めて書いて開放より少し明るくなった値（表示の字のままなど）は、開放とみなす
pub fn typed(open: f64, f: f64) -> f64 {
    if f < open && !Stopped::of(open, f).clamped {
        open
    } else {
        f
    }
}

/// 開放で止まっているか、頼んだ値を開放とみなしたときの断り
pub fn clamped_note(i: &Iris, f: f64) -> Option<String> {
    let (open, asked) = (label(i.open), label(f));
    if i.clamped {
        return Some(trf(
            "Fully open at {}: this system does not reach {}",
            &[&open, &asked],
        ));
    }
    // 丸めて書いた開放の値は、開放に寄せる（今の答えがまだ前の値のものでも、頼んだ値だけで決まる）
    let rounded = Stopped::of(i.open, f).f_number == i.open;
    (rounded && open != asked).then(|| {
        trf(
            "Fully open at {}: {} is taken as fully open",
            &[&open, &asked],
        )
    })
}

/// 1/3 段ごとの呼びの F 値（F/1 から。カメラの目盛りの値）
const THIRDS: [f64; 49] = [
    1.0, 1.1, 1.2, 1.4, 1.6, 1.8, 2.0, 2.2, 2.5, 2.8, 3.2, 3.5, 4.0, 4.5, 5.0, 5.6, 6.3, 7.1, 8.0,
    9.0, 10.0, 11.0, 13.0, 14.0, 16.0, 18.0, 20.0, 22.0, 25.0, 29.0, 32.0, 36.0, 40.0, 45.0, 51.0,
    57.0, 64.0, 72.0, 80.0, 90.0, 100.0, 115.0, 128.0, 144.0, 160.0, 180.0, 200.0, 230.0, 256.0,
];

/// F/1 から k 番目（1/3 段ごと、負も）の呼びの値。表の外は 3 桁に丸める
fn third(k: i32) -> f64 {
    match usize::try_from(k).ok().and_then(|k| THIRDS.get(k)) {
        Some(&f) => f,
        None => {
            let f = 2f64.powf(f64::from(k) / 6.0);
            let d = 10f64.powi(2 - f.log10().floor() as i32);
            (f * d).round() / d
        }
    }
}

/// f の近くの番号
fn index(f: f64) -> i32 {
    (6.0 * f.log2()).round() as i32
}

/// つまみの目盛り: 開放から、開放の 6 段先（F/22 より明るければ F/22）まで
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale {
    pub open: f64,
    pub end: f64,
}

/// 隣り合う 2 つの値を同じと見る比
const SAME: f64 = 1.0 + 1e-6;

impl Scale {
    pub fn new(open: f64) -> Scale {
        // 1 段ごとの値に切り上げる
        let k = 3 * (6.0 * (open * 8.0).max(22.0).log2() / 3.0 - 0.1).ceil() as i32;
        Scale {
            open,
            end: third(k),
        }
    }

    /// F 値 f のつまみの位置（0 = 開放、1 = 端）
    pub fn t(&self, f: f64) -> f64 {
        ((f / self.open).ln() / (self.end / self.open).ln()).clamp(0.0, 1.0)
    }

    /// つまみの位置 t の F 値。1/3 段に吸い付く
    pub fn at(&self, t: f64) -> f64 {
        let f = self.open * (self.end / self.open).powf(t.clamp(0.0, 1.0));
        self.thirds()
            .min_by(|a, b| (a / f).ln().abs().total_cmp(&(b / f).ln().abs()))
            .unwrap_or(self.open)
    }

    /// 開放と、それより暗い 1/3 段ごとの値
    fn thirds(&self) -> impl Iterator<Item = f64> + '_ {
        let ks = index(self.open) - 1..=index(self.end) + 1;
        std::iter::once(self.open).chain(
            ks.map(third)
                .filter(|&f| f > self.open * SAME && f <= self.end * SAME),
        )
    }

    /// 印を付ける値（開放の後の、2・2.8・4 などの 1 段ごと）
    pub fn marks(&self) -> Vec<f64> {
        self.thirds()
            .skip(1)
            .filter(|&f| index(f) % 3 == 0)
            .collect()
    }

    /// f から n 目盛り動かした値（正は絞る向き）。端より暗い値からは、絞る向きには動かず、開ける向きには端へ
    pub fn step(&self, f: f64, n: i32) -> f64 {
        if n > 0 && f >= self.end {
            return f;
        }
        let v: Vec<f64> = self.thirds().collect();
        let i = match n > 0 {
            // 目盛りの間の値からは、その向きの最初の目盛りへ
            true => v.iter().rposition(|&x| x <= f * SAME).unwrap_or(0) as i32,
            false => v.iter().position(|&x| x * SAME >= f).unwrap_or(v.len()) as i32,
        };
        v[(i + n).clamp(0, v.len() as i32 - 1) as usize]
    }
}
