//! `notices` {}: 読み込んだ文書の注意を 1 つの一覧に集める（GUI の注意の一覧の中身。画面に依らない）。
//!
//! 注意は出る所ごとに散らばっている（合わせた値の判定、カタログの品の値の出どころ、QE の無いセンサ、公称の波長だけの
//! 光源、機構部品の当たり、カタログに無いガラスの代わりのモデルガラス、読んだときの注意）。ここで文書から全部を集め、注意ごとに指す物（ブロック・光源・光束・
//! 機構部品）を付ける。画面はそれを並べ、押せば指す物を選ぶ。文は英語で、画面が訳す（`lensbench_core::i18n::tr`）

use super::*;
use lensbench_project::light::{Sensor, Spectrum};
use lensbench_project::notices::{surface_in, Notice, NoticesView, Target};
use lensbench_project::{medium_text, MediumSpec, Project};

/// 光束と部品の大きさの注意
#[derive(Debug, Clone, Default)]
pub(crate) struct BeamNotes {
    /// 光束が玉や鏡より太く、光線の多くが届かない（[`lensbench_analysis::footprint::overfill_note`]）
    overfill: Option<String>,
    /// ミラーのクリア半径の外で反射する光がある（[`lensbench_analysis::footprint::spill_notes`]）
    spill: Vec<String>,
}

impl Session {
    /// 今の系の、光束と部品の大きさの注意（系の版ごとに覚えて使い回す）
    pub(crate) fn beam_notes(&self) -> BeamNotes {
        let rev = self.rev();
        if let Some((r, n)) = &*self.beam_notes.lock_ok() {
            if *r == rev {
                return n.clone();
            }
        }
        let Ok(sys) = self.shown_system() else {
            return BeamNotes::default();
        };
        let n = BeamNotes {
            overfill: lensbench_analysis::footprint::overfill_note(&sys),
            spill: lensbench_analysis::footprint::spill_notes(&sys),
        };
        *self.beam_notes.lock_ok() = Some((rev, n.clone()));
        n
    }

    /// 解析の結果に足す、解析の外の注意（[`Session::fit`]・[`from_source::glass_notes`]・[`from_source::overlap_notes`]・[`from_source::temperature_note`]・[`Session::beam_notes`]）
    pub(crate) fn system_notes(&self) -> Vec<String> {
        let mut out = self.fit().notes.clone();
        if let Ok(sys) = self.current_system() {
            out.extend(from_source::glass_notes(&sys));
            out.extend(from_source::overlap_notes(&sys));
            out.extend(from_source::temperature_note(&sys));
        }
        let beam = self.beam_notes();
        out.extend(beam.overfill);
        out.extend(beam.spill);
        out
    }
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

/// `notices` {}: 読み込んだ文書の注意の一覧（[`NoticesView`]）。並びは 合わせた値 → 動き → 光源 → 検出器 → 機構部品 →
/// 代わりのモデルガラス → データの無い膜 → 厚みが負のガラス → 重なる玉や鏡 → 室温から遠い温度 → 光束が玉より太い → ミラーの縁の外の光 → マクロのソルブ → 読んだとき。同じ文は 1 つにまとめる。システムは変えない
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
    // 動きの値が効かない量と、動きの表と印の状態のずれ
    let now = sess.current_system()?;
    let drift = with_file_source(sess, |fs| -> Result<_, RpcErr> {
        Ok(crate::motion::motion_notes(&*fs.file()?, fs.c, &now)?)
    })?;
    match drift {
        Ok(v) => out.extend(v.into_iter().map(|t| notice("motion", false, t, None))),
        Err(e) => out.push(notice(
            "motion",
            true,
            format!("can't check the motions: {why}", why = e.msg),
            None,
        )),
    }
    // 光源と検出器（プロジェクトだけ。今の状態を当てた値で: 状態がセンサを替えていれば、替えたセンサの注意）
    let proj = with_file_source(sess, |fs| -> Result<_, RpcErr> {
        let f = fs.file()?;
        let Some(p) = f.project() else {
            return Ok(None);
        };
        let p = match &fs.c.state {
            Some(st) => p.with_state(st)?,
            None => p.clone(),
        };
        let doc = serde_json::to_value(&p).map_err(|e| RpcErr::app(e.to_string()))?;
        Ok(Some((p, doc, fs.c.lens_catalog.clone())))
    })??;
    if let Some((_, doc, cats)) = &proj {
        // カタログは参照があるときだけ 1 度読む
        let mut reg: Option<Result<lensbench_project::Registered, String>> = None;
        let mut cat = || -> lensbench_core::Result<lensbench_project::Registered> {
            let r = reg.get_or_insert_with(|| {
                lensbench_project::Registered::load(cats).map_err(|e| e.to_string())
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
    if let Some((p, doc, _)) = &proj {
        stand_in_notices(p, doc, &sys, &mut out);
        coating_notices(doc, &sys, &mut out);
    }
    let (load, blocks) = sess
        .served()
        .as_ref()
        .map(|x| (x.notes.clone(), x.blocks.clone()))
        .unwrap_or_default();
    for t in from_source::glass_notes(&sys) {
        let at = placed(&t, &blocks).map(|id| Target::Block(id.into()));
        out.push(notice("glass_thickness", false, t, at));
    }
    for t in from_source::overlap_notes(&sys) {
        let at = placed(&t, &blocks).map(|id| Target::Block(id.into()));
        out.push(notice("overlap", false, t, at));
    }
    // 室温から遠い温度（ガラスの屈折率の外挿）
    if let Some(t) = from_source::temperature_note(&sys) {
        out.push(notice("temperature", false, t, None));
    }
    // 光束が玉や鏡より太い（光線を一番止める面の要素を指す）
    let beam = sess.beam_notes();
    if let Some(t) = beam.overfill {
        let at = placed(&t, &blocks).map(|id| Target::Block(id.into()));
        out.push(notice("overfill", false, t, at));
    }
    // ミラーの縁の外で反射する光がある（そのミラーを指す）
    for t in beam.spill {
        let at = placed(&t, &blocks).map(|id| Target::Block(id.into()));
        out.push(notice("spill", false, t, at));
    }
    // 止まる・外したマクロのソルブ（値が書いた式のものでない）。読んだときでなく、今の系で見る
    let macros = sys.macro_warnings();
    for t in &macros {
        let at = placed(t, &blocks).map(|id| Target::Block(id.into()));
        out.push(notice("macro", true, t.clone(), at));
    }
    // 読んだときの注意
    let load = load.into_iter().filter(|t| !macros.contains(t));
    out.extend(load.map(|t| {
        let at = placed(&t, &blocks).map(|id| Target::Block(id.into()));
        notice("load", false, t, at)
    }));
    let mut seen = std::collections::HashSet::new();
    out.retain(|n| seen.insert((n.kind.clone(), n.text.clone(), n.target.clone())));
    serde_json::to_value(NoticesView { notices: out }).map_err(|e| RpcErr::app(e.to_string()))
}

/// 読んだときの注意 t が言う要素。取り込んだファイルの注意（`import 名前: `）は、その取り込み。系の面の番号
/// （`surface N`）を言う注意は、その面を持つ一番内のブロック
fn placed<'a>(t: &str, blocks: &'a [BlockSpans]) -> Option<&'a str> {
    if let Some(rest) = t.strip_prefix("import ") {
        let of = |b: &&BlockSpans| {
            let tail = rest.strip_prefix(b.id.as_str());
            tail.is_some_and(|x| x.starts_with(": "))
        };
        // 長い id を先に（id に `: ` があっても取り違えない）
        let b = blocks.iter().filter(of).max_by_key(|b| b.id.len())?;
        return Some(&b.id);
    }
    let k = surface_in(t)?;
    let spans = |b: &BlockSpans| b.forward.iter().chain(&b.back).copied().collect::<Vec<_>>();
    let has = |b: &&BlockSpans| spans(b).iter().any(|r| (r[0]..=r[1]).contains(&k));
    let faces = |b: &&BlockSpans| spans(b).iter().map(|r| r[1] - r[0] + 1).sum::<usize>();
    Some(&blocks.iter().filter(has).min_by_key(faces)?.id)
}

/// カタログに無いガラスの代わりに入れたモデルガラスのうち、今も使っているもの。使っている要素を指す（要素の値に無く、
/// 取り込んだファイルの面だけが使うなら、指す物なし）
fn stand_in_notices(p: &Project, doc: &Value, sys: &System, out: &mut Vec<Notice>) {
    for g in &p.glass_stand_ins {
        let Ok(m) = g.medium.material() else { continue };
        let holder = holder(&doc["blocks"], &m, None);
        if holder.is_none() && !sys.surfaces.iter().any(|s| s.mat == m) {
            continue;
        }
        let t = format!(
            "a model glass ({}) stands in for glass {}, which was not in the catalogs",
            g.medium.text(),
            g.glass
        );
        let target = holder.flatten().map(|id| Target::Block(id.into()));
        out.push(notice("model_glass", false, t, target));
    }
}

/// ブロックに名前を書いた膜のうち、データがどこにも無いもの。その名前を書いた最初の要素を指す（取り込んだファイルの中の膜は、
/// 読んだときの注意が言う）
fn coating_notices(doc: &Value, sys: &System, out: &mut Vec<Notice>) {
    let mut named = Vec::new();
    coat_names(&doc["blocks"], None, &mut named);
    if named.is_empty() {
        return;
    }
    // 膜ファイルが読めないときは、読んだときの注意と計算の誤りが言う
    let Ok(c) = crate::load::coat_interfaces(sys, &[]) else {
        return;
    };
    let gone: Vec<&str> = (c.needs.iter())
        .map(|k| k.split('|').next().unwrap_or_default())
        .collect();
    // 取れなかった理由ごとに、膜の名前と最初の要素（部品ごとに名前の違う膜が並んでも、理由が同じなら 1 行に）
    let mut lost: Vec<Lost<'_>> = Vec::new();
    for (name, id) in named {
        if !gone.iter().any(|g| g.eq_ignore_ascii_case(name)) {
            continue;
        }
        let why = c.unfetched.iter().find(|x| x.0.eq_ignore_ascii_case(name));
        // 目録にはある（別の膜を選ばせない）
        if let Some((_, why)) = why {
            add_lost(&mut lost, why, name, id);
            continue;
        }
        let t = format!(
            "coating {name} has no data, so transmittance and polarization can't be calculated (choose a coating from the list, define it in the system's coatings, or set a coating file that has it)"
        );
        out.push(notice(
            "coating",
            false,
            t,
            id.map(|id| Target::Block(id.into())),
        ));
    }
    for (why, names, id) in lost {
        let t = format!(
            "the models of these coatings can't be fetched ({why}), so transmittance and polarization can't be calculated: {}. Connect to the network, wait a minute and load the system again, or choose other coatings",
            names.join(", ")
        );
        out.push(notice(
            "coating",
            false,
            t,
            id.map(|id| Target::Block(id.into())),
        ));
    }
}

/// 取れなかった理由と、その理由で取れなかった膜の名前・最初の要素
type Lost<'a> = (&'a str, Vec<&'a str>, Option<&'a str>);

/// 理由 why で取れなかった膜 name（要素 id）を、同じ理由の並びに足す
fn add_lost<'a>(lost: &mut Vec<Lost<'a>>, why: &'a str, name: &'a str, id: Option<&'a str>) {
    match lost.iter_mut().find(|x| x.0 == why) {
        Some(x) => x.1.push(name),
        None => lost.push((why, vec![name], id)),
    }
}

/// ブロックの木 v に書いてある膜の名前と、書いた要素の id（同じ名前は最初の 1 つ）
fn coat_names<'a>(v: &'a Value, id: Option<&'a str>, out: &mut Vec<(&'a str, Option<&'a str>)>) {
    match v {
        Value::Object(o) => {
            let id = o.get("id").and_then(Value::as_str).or(id);
            for (k, x) in o {
                match x.as_str() {
                    Some(n) if matches!(k.as_str(), "coat" | "coating" | "coating_back") => {
                        if !n.is_empty() && !out.iter().any(|x| x.0.eq_ignore_ascii_case(n)) {
                            out.push((n, id));
                        }
                    }
                    _ => coat_names(x, id, out),
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|x| coat_names(x, id, out)),
        _ => {}
    }
}

/// ブロックの木 v で、媒質 m を使う最初の要素の id（id の無い要素なら Some(None)、使っていなければ None）
fn holder<'a>(
    v: &'a Value,
    m: &lensbench_core::material::Material,
    id: Option<&'a str>,
) -> Option<Option<&'a str>> {
    match v {
        Value::Object(o) => {
            let id = o.get("id").and_then(Value::as_str).or(id);
            let uses = ["medium", "glass"]
                .iter()
                .filter_map(|k| o.get(*k))
                .any(|x| {
                    let x = MediumSpec::from_text(&medium_text(x));
                    x.material().is_ok_and(|x| x == *m)
                });
            if uses {
                return Some(id);
            }
            o.values().find_map(|x| holder(x, m, id))
        }
        Value::Array(a) => a.iter().find_map(|x| holder(x, m, id)),
        _ => None,
    }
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
