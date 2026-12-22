//! `notices` {}: 読み込んだ文書の注意を 1 つの一覧に集める（GUI の注意の一覧の中身。画面に依らない）。
//!
//! 注意は出る所ごとに散らばっている（合わせた値の判定、カタログの品の値の出どころ、QE の無いセンサ、公称の波長だけの
//! 光源、機構部品の当たり、読んだときの注意）。ここで文書から全部を集め、注意ごとに指す物（ブロック・光源・光束・
//! 機構部品）を付ける。画面はそれを並べ、押せば指す物を選ぶ。文は英語で、画面が訳す（`lensbench_core::i18n::tr`）

use super::*;
use lensbench_project::light::{Sensor, Spectrum};

/// 注意 1 つ（[`notices`] の `notices` の 1 行。GUI が型で読む）
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Notice {
    /// 種類: `fit`（ボタンで合わせた値が今の光源・カメラに合っていない）・`catalog`（カタログの品の値の出どころ、
    /// 引けない品）・`no_qe`（QE の無いセンサ）・`nominal_spectrum`（公称の波長だけの光源）・`mech`（機構部品の当たり・
    /// はみ出し・重なりなど）・`load`（読んだときの注意: ガラスの波長の範囲・マクロ・取り込み）
    pub kind: String,
    /// 誤り（true）か注意（false）。誤りは結果が出ない・正しくないもの（引けない品、部品の当たり）
    pub error: bool,
    /// 文（英語）
    pub text: String,
    /// 指す物（無ければ文書の全体）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Target>,
}

/// 注意が指す物
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// ブロック（要素・検出器）の id
    Block(String),
    /// 光源（プロジェクトの `sources`）の id
    Source(String),
    /// 光束（プロジェクトの `beams`）の名前
    Beam(String),
    /// 機構部品の名前
    Mech(String),
}

/// `notices` の結果（[`notices`]）
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NoticesView {
    pub notices: Vec<Notice>,
}

fn notice(kind: &str, error: bool, text: String, target: Option<Target>) -> Notice {
    Notice {
        kind: kind.into(),
        error,
        text,
        target,
    }
}

/// 文 msg の頭に、指す物の名前 head を付ける（もう付いていれば（`head: `・`head (品): `）そのまま）
fn headed(head: &str, msg: &str) -> String {
    let rest = msg.strip_prefix(head).unwrap_or("");
    if rest.starts_with(": ") || rest.starts_with(" (") {
        msg.to_string()
    } else {
        format!("{head}: {msg}")
    }
}

/// `notices` {}: 読み込んだ文書の注意の一覧（[`NoticesView`]）。並びは 合わせた値 → 光源 → 検出器 → 機構部品 →
/// 読んだとき。同じ文は 1 つにまとめる。システムは変えない
pub(super) fn notices(sess: &Session, p: &Value) -> Result<Value, RpcErr> {
    known_keys(p, &[])?;
    let mut out = Vec::new();
    // ボタンで合わせた値（serve の fit_check と同じ判定。系の版ごとに覚えたものを使う）
    let fit = sess.fit();
    for c in &fit.checks {
        if c["ok"] == true {
            continue;
        }
        if let Some(t) = c["note"].as_str() {
            let target = c["beam"].as_str().map(|b| Target::Beam(b.into()));
            out.push(notice("fit", false, t.into(), target));
        }
    }
    // 判定そのものができなかった（印ごとの checks が無い）ときの注意。checks があるときの notes の残り（QE の無い
    // カメラで重みを作った注意）は、検出器の `no_qe` が同じことをカメラを指して出すので使わない
    if fit.checks.is_empty() {
        out.extend(
            fit.notes
                .iter()
                .map(|t| notice("fit", false, t.clone(), None)),
        );
    }
    // 光源と検出器（プロジェクトだけ）
    let proj = with_file_source(sess, |fs| -> Result<_, RpcErr> {
        let f = fs.file()?;
        Ok(f.project().map(|p| (p.clone(), fs.c.lens_catalog.clone())))
    })??;
    if let Some((p, cats)) = proj {
        let doc = serde_json::to_value(&p).map_err(|e| RpcErr::app(e.to_string()))?;
        // カタログは参照があるときだけ 1 度読む
        let mut reg: Option<Result<lensbench_project::Registered, String>> = None;
        let mut cat = || -> lensbench_core::Result<lensbench_project::Registered> {
            let r = reg.get_or_insert_with(|| {
                lensbench_project::Registered::load(&cats).map_err(|e| e.to_string())
            });
            r.clone().map_err(Into::into)
        };
        for s in doc["sources"].as_array().into_iter().flatten() {
            source_notices(s, &mut cat, &mut out);
        }
        let mut dets = Vec::new();
        detectors(&doc["blocks"], &mut dets);
        for (id, s) in dets {
            sensor_notices(id.as_deref(), s, &mut cat, &mut out);
        }
    }
    // 機構部品の当たり・はみ出し・重なり（読み込んだ系の標準の状態・経路で）
    let sys = sess.current_system()?;
    if !sys.mechanics.is_empty() {
        match lensbench_core::mech::fit_check(&sys, &sys.mechanics) {
            Ok(fs) => out.extend(fs.iter().map(|f| {
                // 展開した枝（出る側・裏の脚）は文書に無いので、本体を指す
                let name = lensbench_core::mech::owner(&sys.mechanics, f.part).to_string();
                notice("mech", f.error, f.message.clone(), Some(Target::Mech(name)))
            })),
            Err(e) => out.push(notice(
                "mech",
                true,
                format!("can't check the mechanical parts: {e}"),
                None,
            )),
        }
    }
    // 読んだときの注意
    let load = sess
        .served()
        .as_ref()
        .map(|x| x.notes.clone())
        .unwrap_or_default();
    out.extend(load.into_iter().map(|t| notice("load", false, t, None)));
    let mut seen = std::collections::HashSet::new();
    out.retain(|n| seen.insert((n.kind.clone(), n.text.clone(), n.target.clone())));
    serde_json::to_value(NoticesView { notices: out }).map_err(|e| RpcErr::app(e.to_string()))
}

/// 光源 s の注意: カタログの品の値の出どころ・引けない品（`catalog`）と、公称の波長だけのスペクトル（`nominal_spectrum`）
fn source_notices(
    s: &Value,
    cat: &mut dyn FnMut() -> lensbench_core::Result<lensbench_project::Registered>,
    out: &mut Vec<Notice>,
) {
    let id = s["id"].as_str().unwrap_or_default().to_string();
    let head = format!("source {id}");
    let target = Some(Target::Source(id.clone()));
    // 参照の品の値に置き換えた写し（参照でなければそのまま）
    let mut v = json!({ "sources": [s] });
    let mut notes = Vec::new();
    if let Err(e) = lensbench_project::device_ref::resolve_value(&mut v, &mut *cat, &mut notes) {
        out.push(notice(
            "catalog",
            true,
            headed(&head, &e.to_string()),
            target,
        ));
        return;
    }
    out.extend(
        notes
            .into_iter()
            .map(|n| notice("catalog", false, headed(&head, &n), target.clone())),
    );
    let sp = serde_json::from_value::<Spectrum>(v["sources"][0]["spectrum"].clone());
    if let Ok(Spectrum::Nominal { center_um, .. }) = sp {
        let t = format!(
            "the source has only the nominal wavelength {center_um} µm (no width): computed as a single wavelength, or with an assumed width where a width is needed"
        );
        out.push(notice("nominal_spectrum", false, headed(&head, &t), target));
    }
}

/// 検出器（id, センサ）s の注意: カタログのカメラの値の出どころ・引けない品（`catalog`）と、QE の無いセンサ（`no_qe`）
fn sensor_notices(
    id: Option<&str>,
    s: &Value,
    cat: &mut dyn FnMut() -> lensbench_core::Result<lensbench_project::Registered>,
    out: &mut Vec<Notice>,
) {
    // id の無い検出器は指す物なし（文の頭は「detector」だけ）
    let head = id.map_or_else(|| "detector".to_string(), |id| format!("detector {id}"));
    let target = id.map(|id| Target::Block(id.to_string()));
    let mut v = json!({ "sensor": s });
    let mut notes = Vec::new();
    if let Err(e) = lensbench_project::device_ref::resolve_value(&mut v, &mut *cat, &mut notes) {
        out.push(notice(
            "catalog",
            true,
            headed(&head, &e.to_string()),
            target,
        ));
        return;
    }
    out.extend(
        notes
            .into_iter()
            .map(|n| notice("catalog", false, headed(&head, &n), target.clone())),
    );
    if let Ok(sn) = serde_json::from_value::<Sensor>(v["sensor"].clone()) {
        if let Some(n) = sn.no_qe_note() {
            out.push(notice("no_qe", false, headed(&head, &n), target));
        }
    }
}

/// ブロックの木 v（群・BS の口の先も）の、センサを持つブロックの (id, センサ)
fn detectors<'a>(v: &'a Value, out: &mut Vec<(Option<String>, &'a Value)>) {
    match v {
        Value::Object(m) => {
            if let Some(s) = m.get("sensor").filter(|s| !s.is_null()) {
                let id = m.get("id").and_then(Value::as_str).map(str::to_string);
                out.push((id, s));
            }
            for (k, x) in m {
                if k != "sensor" {
                    detectors(x, out);
                }
            }
        }
        Value::Array(a) => {
            for x in a {
                detectors(x, out);
            }
        }
        _ => {}
    }
}
