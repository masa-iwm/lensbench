//! 解析 1 つの欄の値から、計算に渡す引数（serve の `analyze` の JSON）を組み立てる。
//!
//! 計算の側が知っていること（引数の一覧・図のために足す引数）は、呼ぶ側が渡す。

use std::collections::BTreeMap;

use lensbench_core::text::fmt_sig;
use serde_json::{json, Map, Value};

use crate::argform::{nest, to_map, value_text, ArgSpec};
use crate::i18n::{tr, trf};

/// 解析 1 つの設定
#[derive(Debug, Clone)]
pub struct Input<'a> {
    /// 解析の名前（serve の `analyze` の `cmd`）
    pub cmd: &'a str,
    /// 視野・波長の番号（1 始まり、0 は全視野・多色）。選べない解析（[`crate::analyses`]）は None
    pub conds: Option<[usize; 2]>,
    /// 途中の面に置いた像面（設定 `image_at` の値。像面のまま・受けない解析は None）
    pub image: Option<Value>,
    /// 引数の欄の一覧（[`crate::argform::analysis_specs`]）
    pub specs: &'a [ArgSpec],
    /// 引数の欄の値（名前 → 文字列）
    pub args: &'a BTreeMap<String, String>,
    /// 設定のオブジェクトの欄（拡張の解析。欄に何も書いていなければ None でよい）
    pub object: Option<Object<'a>>,
    /// 追加の引数（JSON のオブジェクトの文字。欄の値より後に当てる）
    pub extra: &'a str,
}

/// 設定のオブジェクトの欄（センサの設定など）
#[derive(Debug, Clone, Copy)]
pub struct Object<'a> {
    /// 入れる引数の名前
    pub arg: &'a str,
    pub specs: &'a [ArgSpec],
    /// 欄の値（入れ子を「.」でつないだ名前 → 文字列）
    pub vals: &'a BTreeMap<String, String>,
}

/// 解析の引数（`cmd`・視野・波長と、欄の値、追加の引数）。図に要る引数は [`figure_params`] で足す
pub fn analysis_params(a: &Input) -> Result<Map<String, Value>, String> {
    let mut m = Map::new();
    m.insert("cmd".into(), json!(a.cmd));
    let mut args = a.args.clone();
    if let Some([field, wave]) = a.conds {
        if field > 0 {
            m.insert("field".into(), json!(field));
        }
        if wave > 0 {
            m.insert("wave".into(), json!(wave));
        }
        // 視野・波長は上の選択で
        args.remove("field");
        args.remove("wave");
    }
    if let Some(v) = &a.image {
        m.insert("image_at".into(), v.clone());
    }
    // 周波数を書いたら上限・分割数は使わない（CLI では一緒に使えない）
    if args.contains_key("freqs") {
        args.remove("max_freq");
        args.remove("freq_steps");
    }
    args.retain(|k, _| !unused(a.cmd, k, |n| a.args.get(n).cloned()));
    m.extend(to_map(a.specs, &args)?);
    if let Some(o) = &a.object {
        let sm = to_map(o.specs, o.vals)?;
        if !sm.is_empty() {
            m.remove(o.arg);
            m.insert(o.arg.into(), nest(&sm));
        }
    }
    let t = a.extra.trim();
    if !t.is_empty() {
        if !t.starts_with('{') {
            return Err(
                tr("Extra arguments must be a JSON object (e.g. {\"freqs\": [10, 20]})").into(),
            );
        }
        let v: Value = serde_json::from_str(t).map_err(|e| trf("Extra arguments: {}", &[&e]))?;
        if let Value::Object(o) = v {
            m.extend(o);
        }
    }
    Ok(m)
}

/// 画面が自分で描く光線の絵の図（spot は図の記述もある（CLI の --plot）が、画面は同じ点を Airy 円・拡大のある絵で描く）
pub fn own_figure(cmd: &str) -> bool {
    matches!(cmd, "spot" | "nsc" | "pst")
}

/// 図で見せるときに計算の側から要るもの
pub struct Figure<'a> {
    /// 図のために引数を足す（解析の登録簿の解析の `figure_params`）
    pub add: &'a dyn Fn(&mut Map<String, Value>),
    /// 非順次のゴーストの系を書くフォルダ（書けない所では None）
    pub ghost_dir: Option<String>,
}

/// 図に要る引数（`figure` があるとき）と、省けない引数の既定を足す（利用者が与えた引数はそのまま）。
/// cutoff は主波長の遮断周波数 [cycles/mm]
pub fn figure_params(
    cmd: &str,
    m: &mut Map<String, Value>,
    cutoff: Option<f64>,
    figure: Option<&Figure>,
) {
    if let Some(f) = figure {
        (f.add)(m);
    }
    match (cmd, figure) {
        // レイアウト図に重ねる枝
        ("nsc", Some(f)) => {
            m.entry("layout_rays").or_insert(json!(NSC_LAYOUT_RAYS));
            // 経路の表の行ごとの順次の系（ゴーストの系は一時フォルダに書いて開く）
            m.entry("sequential").or_insert(json!(true));
            if let Some(d) = &f.ghost_dir {
                m.entry("out").or_insert(json!(d));
            }
        }
        // 周波数が要る解析は遮断周波数の 1/10・1/4・1/2（無ければ 10・20・40）
        (c, _) if takes_cutoff(c) => {
            m.entry("freqs")
                .or_insert_with(|| json!(default_freqs(cutoff)));
        }
        _ => {}
    }
}

/// 頼まれていない周波数を遮断周波数から決める解析か（F 値が分かってから回す）
pub fn takes_cutoff(cmd: &str) -> bool {
    matches!(cmd, "mtf-field" | "mtf-focus" | "mtf-map")
}

/// 非順次の図で、レイアウト図に枝を描くために追い直す光源の光線の数
const NSC_LAYOUT_RAYS: usize = 100;

/// 回折の遮断周波数 [cycles/mm]（像側の作動 F 値と波長 [µm] から）
pub fn cutoff(wfno: f64, um: f64) -> Option<f64> {
    (wfno > 0.0 && um > 0.0).then(|| 1.0 / (um * 1e-3 * wfno))
}

/// 周波数を頼まれていないときの既定（有効数字 2 桁）
pub fn default_freqs(cutoff: Option<f64>) -> Vec<f64> {
    match cutoff {
        Some(c) if c.is_finite() && c > 0.0 => [0.1, 0.25, 0.5]
            .iter()
            .map(|k| fmt_sig(c * k, 2).parse().unwrap_or(c * k))
            .collect(),
        _ => vec![10.0, 20.0, 40.0],
    }
}

/// 引数 `name` が、ほかの欄の今の値（`now`）では使わないものか（計算の側は、使わない引数を渡されると断る）。欄に出さず、
/// 渡さない。値は残すので、選びを戻せば前の値に戻る
pub fn unused(cmd: &str, name: &str, now: impl Fn(&str) -> Option<String>) -> bool {
    cmd == "iris-table"
        && matches!(name, "freq" | "nyquist" | "n" | "axes" | "pixel_mtf")
        && now("quantity").is_some_and(|q| !q.is_empty() && q != "mtf")
}

/// 計算に渡す引数 m から、使わないものを除く（[`unused`]）
pub fn drop_unused(cmd: &str, m: &mut Map<String, Value>) {
    let now = m.clone();
    m.retain(|k, _| !unused(cmd, k, |n| now.get(n).map(value_text)));
}

/// 欄に並べる引数の番号（`specs` の中の）。視野・波長を別に選ぶ解析（`sel`）はそれを、図のときは図のために足す引数を、
/// `covered` は設定のオブジェクトの欄で受ける引数を除く
pub fn shown_args(
    cmd: &str,
    specs: &[ArgSpec],
    sel: bool,
    figure: bool,
    covered: impl Fn(&str) -> bool,
) -> Vec<usize> {
    specs
        .iter()
        .enumerate()
        // 結果の書き出し（save）は「JSON をコピー」で足りるので出さない
        .filter(|(_, s)| s.name != "save" && !covered(&s.name))
        .filter(|(_, s)| !(sel && (s.name == "field" || s.name == "wave")))
        .filter(|(_, s)| {
            !(figure
                && matches!(
                    (cmd, s.name.as_str()),
                    ("wavefront", "map")
                        | ("spot", "best_focus")
                        | ("interference" | "pop" | "pop-beam", "grid")
                        | ("pop-beam", "zernike")
                ))
        })
        .map(|(i, _)| i)
        .collect()
}

/// 画面が既定で足す周波数を既定値にした `freqs` の欄（薄い字に出る）。周波数を足さない解析は None
pub fn freqs_spec(cmd: &str, specs: &[ArgSpec], cutoff: Option<f64>) -> Option<ArgSpec> {
    let s = matches!(cmd, "mtf-field" | "mtf-focus")
        .then(|| specs.iter().find(|s| s.name == "freqs"))
        .flatten()?;
    Some(ArgSpec {
        default: json!(default_freqs(cutoff)),
        required: false,
        ..s.clone()
    })
}

/// アフォーカル像空間（角度の単位 `angle`）の系で、周波数の欄の単位を cycles/角度の単位 にする。像の位置が mm の系では
/// そのまま。`own` は一覧の代わりに使う欄で、変えた欄をここに足す
pub fn angle_freqs(specs: &[ArgSpec], own: &mut Vec<ArgSpec>, angle: Option<&str>) {
    let Some(angle) = angle else {
        return;
    };
    let freq = |s: &ArgSpec| s.unit_text() == "cycles/mm";
    for s in specs.iter().filter(|s| freq(s)) {
        if !own.iter().any(|o| o.name == s.name) {
            own.push(s.clone());
        }
    }
    for s in own.iter_mut().filter(|s| freq(s)) {
        s.unit = format!("cycles/{angle}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn specs() -> Vec<ArgSpec> {
        let v = [
            ("field", "count"),
            ("freqs", "nums"),
            ("max_freq", "num"),
            ("grid", "flag"),
            ("save", "path"),
        ]
        .map(|(n, t)| json!({ "name": n, "type": t }));
        crate::argform::analysis_specs("mtf-focus", v.to_vec())
    }

    fn vals(v: &[(&str, &str)]) -> BTreeMap<String, String> {
        v.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    /// 選んだ視野は欄の値より優先し、周波数を書けば上限は渡さず、追加の引数は最後に当たる
    #[test]
    fn params_from_fields() {
        let (specs, args) = (
            specs(),
            vals(&[("field", "3"), ("freqs", "10 20"), ("max_freq", "50")]),
        );
        let mut a = Input {
            cmd: "mtf-focus",
            conds: Some([2, 0]),
            image: None,
            specs: &specs,
            args: &args,
            object: None,
            extra: "",
        };
        let v = Value::Object(analysis_params(&a).unwrap());
        assert_eq!(
            v,
            json!({ "cmd": "mtf-focus", "field": 2, "freqs": [10, 20] })
        );
        // 選べない解析は欄の値のまま
        a.conds = None;
        a.extra = r#"{"freqs": [5]}"#;
        let v = Value::Object(analysis_params(&a).unwrap());
        assert_eq!(v, json!({ "cmd": "mtf-focus", "field": 3, "freqs": [5] }));
        a.extra = "[1]";
        assert!(analysis_params(&a).is_err());
    }

    /// 設定のオブジェクトの欄は入れ子の JSON で入る（空なら入れない）
    #[test]
    fn object_goes_nested() {
        let args = BTreeMap::new();
        let os = ArgSpec::parse_list(&json!([{ "name": "a.b", "type": "num" }]));
        let v = |t: &[(&str, &str)]| {
            let vals = vals(t);
            let a = Input {
                cmd: "x",
                conds: None,
                image: None,
                specs: &[],
                args: &args,
                object: Some(Object {
                    arg: "sensor",
                    specs: &os,
                    vals: &vals,
                }),
                extra: "",
            };
            Value::Object(analysis_params(&a).unwrap())
        };
        assert_eq!(
            v(&[("a.b", "2.5")]),
            json!({ "cmd": "x", "sensor": { "a": { "b": 2.5 } } })
        );
        assert_eq!(v(&[]), json!({ "cmd": "x" }));
    }

    #[test]
    fn figure_and_default_frequencies() {
        let add = |m: &mut Map<String, Value>| {
            m.entry("grid").or_insert(json!(true));
        };
        let fig = Figure {
            add: &add,
            ghost_dir: Some("/g".into()),
        };
        let p = |cmd: &str, f: Option<&Figure>| {
            let mut m = Map::new();
            figure_params(cmd, &mut m, Some(325.4), f);
            Value::Object(m)
        };
        assert_eq!(p("pop", Some(&fig)), json!({ "grid": true }));
        assert_eq!(p("pop", None), json!({}));
        // 画面が自分で描く図にも登録簿の引数を足す
        assert_eq!(p("spot", Some(&fig)), json!({ "grid": true }));
        assert_eq!(
            p("nsc", Some(&fig)),
            json!({ "grid": true, "layout_rays": 100, "sequential": true, "out": "/g" })
        );
        assert_eq!(p("mtf-map", None), json!({ "freqs": [33.0, 81.0, 160.0] }));
        assert_eq!(default_freqs(None), vec![10.0, 20.0, 40.0]);
    }

    #[test]
    fn shown_fields() {
        let s = specs();
        assert_eq!(
            shown_args("mtf-focus", &s, true, true, |_| false),
            [1, 2, 3]
        );
        assert_eq!(
            shown_args("pop", &s, false, true, |n| n == "max_freq"),
            [0, 1]
        );
        assert_eq!(shown_args("pop", &s, false, false, |_| false), [0, 1, 2, 3]);
        let f = freqs_spec("mtf-focus", &s, None).unwrap();
        assert_eq!(f.default_text(), "10.0, 20.0, 40.0");
        assert!(freqs_spec("mtf", &s, None).is_none());
    }

    /// 周波数の欄の単位は、像の位置を角度で表す系では cycles/角度の単位。ほかの欄と、像が mm の系はそのまま
    #[test]
    fn frequencies_are_per_angle_in_afocal_image_space() {
        let v = [
            ("freqs", "cycles/mm"),
            ("max_freq", "cycles/mm"),
            ("r", "mm"),
        ]
        .map(|(n, u)| json!({ "name": n, "type": "num", "unit": u }));
        let s = crate::argform::analysis_specs("mtf-focus", v.to_vec());
        let units = |own: &[ArgSpec]| -> Vec<String> {
            let of = |s: &ArgSpec| {
                own.iter()
                    .find(|o| o.name == s.name)
                    .unwrap_or(s)
                    .unit_text()
            };
            s.iter().map(of).collect()
        };
        // 既定の周波数を入れた欄（own にすでにある）の単位も変える
        let mut own = vec![freqs_spec("mtf-focus", &s, None).unwrap()];
        angle_freqs(&s, &mut own, None);
        assert_eq!(units(&own), ["cycles/mm", "cycles/mm", "mm"]);
        angle_freqs(&s, &mut own, Some("mrad"));
        assert_eq!(units(&own), ["cycles/mrad", "cycles/mrad", "mm"]);
        assert_eq!(
            (own.len(), own[0].default_text().as_str()),
            (2, "10.0, 20.0, 40.0")
        );
    }
}
