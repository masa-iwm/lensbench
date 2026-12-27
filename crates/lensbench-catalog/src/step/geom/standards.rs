//! STEP の測りで当てる規格の表（光学部品のねじ・ケージのロッドの間隔）。
//!
//! 同梱の表は `standards.json`。環境変数 `LENSBENCH_STEP_STANDARDS` に同じ形の JSON のファイルを与えると、
//! そのねじ（同じ名前は置き換え）とロッドの間隔を足す。読めなければ測りは誤りになる。
use serde::Deserialize;
use std::sync::OnceLock;

/// 光学部品のねじ（名前、ねじの外径（メスの谷の径）[mm]、ピッチ [mm]、入る素子の径 [mm]（0 は素子を入れない
/// ねじ）、メスを外径の円柱でも判定するか（C マウントの外径 25.4 mm は 1 インチの素子の穴と区別できないので、
/// 端のねじで、奥にねじの逃げの溝（外径より太い短い穴）のあるときだけ））、メスを山の径（内径）の円柱でも判定するか
/// （M26.25×0.75 の内径は、1 インチの素子の素の穴と区別できない）
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[doc(hidden)]
pub struct Thread {
    pub name: String,
    #[serde(rename = "major_mm")]
    pub major: f64,
    #[serde(rename = "pitch_mm")]
    pub pitch: f64,
    #[serde(rename = "holds_mm", default)]
    pub holds: f64,
    #[serde(default = "yes")]
    pub female_major: bool,
    #[serde(default = "yes")]
    pub female_minor: bool,
}

fn yes() -> bool {
    true
}

/// 規格の表
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
#[doc(hidden)]
pub struct Standards {
    /// ケージのロッドの間隔 [mm]（16・30・60 は Thorlabs、26.87 は Edmund の 25・30 mm のケージ（ロッドの円の
    /// 直径 38 mm））
    #[serde(default)]
    pub rod_spacings_mm: Vec<f64>,
    #[serde(default)]
    pub threads: Vec<Thread>,
}

impl Standards {
    #[doc(hidden)]
    pub fn parse(txt: &str, what: &str) -> Result<Standards, String> {
        let s: Standards = serde_json::from_str(txt).map_err(|e| format!("{what}: {e}"))?;
        for t in &s.threads {
            if !(t.major > 0.0 && t.pitch > 0.0 && t.holds >= 0.0) {
                return Err(format!(
                    "{what}: thread {} needs major_mm and pitch_mm over 0 and holds_mm of 0 or more",
                    t.name
                ));
            }
        }
        if s.rod_spacings_mm.iter().any(|&x| x.is_nan() || x <= 0.0) {
            return Err(format!("{what}: rod_spacings_mm must be over 0"));
        }
        Ok(s)
    }

    /// 足す表を重ねる（同じ名前のねじは置き換え）
    #[doc(hidden)]
    pub fn extend(&mut self, o: Standards) {
        for t in o.threads {
            match self.threads.iter_mut().find(|x| x.name == t.name) {
                Some(x) => *x = t,
                None => self.threads.push(t),
            }
        }
        for r in o.rod_spacings_mm {
            if !self.rod_spacings_mm.iter().any(|&x| (x - r).abs() < 1e-9) {
                self.rod_spacings_mm.push(r);
            }
        }
    }
}

/// 同梱の表に、`LENSBENCH_STEP_STANDARDS` のファイルを重ねた表（プロセスで 1 回だけ読む）
pub(super) fn standards() -> lensbench_core::Result<&'static Standards> {
    static S: OnceLock<Result<Standards, String>> = OnceLock::new();
    S.get_or_init(|| {
        let mut s = Standards::parse(include_str!("standards.json"), "standards.json")
            .map_err(|e| format!("the built-in STEP standards: {e}"))?;
        if let Some(p) = std::env::var_os("LENSBENCH_STEP_STANDARDS").filter(|p| !p.is_empty()) {
            let p = std::path::PathBuf::from(p);
            // 起動した人が決めたファイルなので、要求のファイルを限る口（serve --root）を通さない
            let txt = lensbench_core::vfs::with(lensbench_core::vfs::default_fs(), || {
                lensbench_core::vfs::read_to_string(&p)
            })
            .map_err(|e| format!("LENSBENCH_STEP_STANDARDS {}: {e}", p.display()))?;
            s.extend(Standards::parse(
                &txt,
                &format!("LENSBENCH_STEP_STANDARDS {}", p.display()),
            )?);
        }
        Ok(s)
    })
    .as_ref()
    .map_err(|e| lensbench_core::Error::Invalid(e.clone()))
}
