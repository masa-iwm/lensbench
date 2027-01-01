//! 動きと絞りの位置（`motion_at`・`load` の `at`）。場の系（`set`・`edit`・保存・最適化が使う物）は位置を当てないまま持ち、
//! 位置を当てた系（[`Shown`]）を別に持つ。解析・レイアウト・レポート・光線・.zmx の書き出しは、当てた系を使う。
//! 位置は文書の値でないので、元に戻す段に積まない

use super::*;
use lensbench_core::iris::Stopped;
use lensbench_core::system::ApertureKind;
use lensbench_project::motions::{self, MotionPos};

/// 位置を当てた系
pub(super) struct Shown {
    /// 動きの位置を当てた系の読み方（絞りは入らない）と、その系に変更を当て直したもの
    moved: Current,
    /// 絞りの F 値
    iris: Option<f64>,
    /// 絞りまで当てた系
    sys: Arc<System>,
    /// 当てたときの注意
    notes: Vec<String>,
    /// 位置の数と違う、当てた系の焦点距離・倍率（動きの名前ごと）
    actual: Value,
    /// 動きの位置が決める量（`moved`。量の住所 → 動きの名前と値）
    values: Value,
    /// 動きの位置が決める面の値の鍵（面ごと。初めて聞かれたときに求める）。位置の値によらないので、同じ動きの位置を変えても使う
    faces: Arc<std::sync::OnceLock<Vec<Vec<String>>>>,
}

impl Shown {
    /// 動きの名前（並びの順によらない）
    fn motions(&self) -> std::collections::BTreeSet<&str> {
        self.moved.spec.at.iter().map(|p| &*p.name).collect()
    }

    /// 位置を当てた系を読む形に
    pub(super) fn current(&self) -> Current {
        Current {
            sys: self.sys.clone(),
            moved: self.moved.sys.clone(),
            iris: self.iris,
            ..self.moved.clone()
        }
    }

    pub(super) fn sys(&self) -> &Arc<System> {
        &self.sys
    }
}

impl Current {
    /// 変更を当て直した別の系（重ね描きの状態・光束など）を、同じ F 値まで絞る
    pub(super) fn stop(
        &self,
        mut s: System,
        label: &str,
        notes: &mut Vec<String>,
    ) -> lensbench_core::Result<System> {
        if let Some(f) = self.iris {
            let mut n = Vec::new();
            motions::stop_iris(&mut s, f, &mut n).map_err(|e| e.at(label))?;
            for t in n {
                let t = format!("{label}: {t}");
                if !notes.contains(&t) {
                    notes.push(t);
                }
            }
        }
        Ok(s)
    }
}

/// 読んだばかりの系（まだ場に置いていない）
pub(super) fn of_read(l: &ReadFile, spec: &LoadSpec) -> Current {
    let sys = Arc::new(l.sys.clone());
    Current {
        moved: sys.clone(),
        sys,
        iris: None,
        spec: spec.clone(),
        src: Arc::new(l.src.clone()),
        faces: Arc::new(l.faces.clone()),
        detector: Arc::new(l.detector.clone()),
        log: Vec::new(),
    }
}

/// 面の値のうち、動きが決めるかを見る鍵。自動で決まる値（`semi_auto`・`mech_auto`）は、光線に付いて変わるだけなので見ない
const MOVED_KEYS: [&str; 15] = [
    "t", "c", "r", "k", "asph", "cx", "semi", "mech", "chip", "aperture", "cb", "focal", "jones",
    "dn", "disp",
];

/// 動きの位置を当てた系 c の、位置が決める面の値の鍵（面ごと）。動きの表をごくわずかにずらして組み直し、変わった値を見る。
/// 群の移動が前後の間隔を変えるのも分かる
fn moved_faces(c: &Current) -> Vec<Vec<String>> {
    let nudged = || -> Option<System> {
        let p = c.src.project()?.with_nudged_motions();
        let src = c.src.with_project(p)?;
        let o = crate::load::load_source_turns(&src, &c.spec).ok()?;
        let faces = (c.faces.as_slice(), o.faces.as_slice());
        replay(o.system, &c.log, faces, "position", &mut Vec::new()).ok()
    };
    let n = c.sys.surfaces.len();
    let Some(s) = nudged().filter(|s| s.surfaces.len() == n) else {
        return vec![Vec::new(); n];
    };
    let distance = (c.src.project().into_iter().flat_map(|p| &p.motions)).any(|m| {
        c.spec.at.iter().any(|a| a.name == m.name) && m.moves().contains("object_distance")
    });
    let one = |s: &System, j| lensbench_project::edit_ops::surf_fields_json(s, j).ok();
    (0..n)
        .map(|j| {
            let (Some(a), Some(b)) = (one(&c.sys, j), one(&s, j)) else {
                return Vec::new();
            };
            let auto = |k: &str| a[format!("{k}_auto")] == true;
            (MOVED_KEYS.into_iter())
                .filter(|k| a[*k] != b[*k] && !auto(k) || distance && j == 0 && *k == "t")
                .map(String::from)
                .collect()
        })
        .collect()
}

/// 動きの位置 moves が決める量（`{"G2.shift": {"motion": "zoom", "value": 1.5}}`）
fn moved_values(c: &Current, moves: &[MotionPos]) -> Result<Value, RpcErr> {
    let Some(p) = c.src.project() else {
        return Ok(json!({}));
    };
    let p = match c.spec.state.as_deref() {
        Some(n) => p.with_state(n)?,
        None => p.clone(),
    };
    let q = p.clone().with_positions(moves, c.spec.state.as_deref())?;
    let m: serde_json::Map<String, Value> = (p.moved_at(moves, &q)?.into_iter())
        .map(|(k, (m, v))| (k, json!({ "motion": m, "value": v })))
        .collect();
    Ok(Value::Object(m))
}

/// 読み込んだ系 c に位置 at を当てる。at が空なら None
pub(super) fn place(c: Current, at: &[MotionPos]) -> Result<Option<Shown>, RpcErr> {
    if at.is_empty() {
        return Ok(None);
    }
    let (moves, iris) = motions::split_iris(at)?;
    let mut notes = Vec::new();
    let values = match moves.is_empty() {
        true => json!({}),
        false => moved_values(&c, &moves)?,
    };
    let moved = if moves.is_empty() {
        c
    } else {
        let spec = LoadSpec {
            at: moves,
            ..c.spec.clone()
        };
        let o = crate::load::load_source_turns(&c.src, &spec)?;
        let s = replay(
            o.system,
            &c.log,
            (&c.faces, &o.faces),
            "position",
            &mut notes,
        )?;
        Current {
            sys: Arc::new(s),
            spec,
            faces: Arc::new(o.faces),
            detector: Arc::new(o.detector.and_then(|d| serde_json::to_value(d).ok())),
            ..c
        }
    };
    let mut actual = json!({});
    // 動きを 2 つ以上当てた系では、フォーカスの分だけ焦点距離が変わるので比べない
    if let [a] = &moved.spec.at[..] {
        let m = moved.src.project().and_then(|p| p.motion(&a.name));
        if let Some((v, t)) = m.and_then(|m| crate::motion::off_axis(&moved.sys, m, a.at)) {
            actual[&a.name] = json!(v);
            notes.push(t);
        }
    }
    let sys = match iris {
        None => moved.sys.clone(),
        Some(f) => {
            let mut s = (*moved.sys).clone();
            motions::stop_iris(&mut s, f, &mut notes)?;
            Arc::new(s)
        }
    };
    Ok(Some(Shown {
        moved,
        iris,
        sys,
        notes,
        actual,
        values,
        faces: Default::default(),
    }))
}

impl Session {
    /// 位置（`motion_at`）を当てた系。位置が無ければ読み込んだ系
    pub(crate) fn shown_system(&self) -> Result<Arc<System>, RpcErr> {
        self.served()
            .as_ref()
            .map(|x| x.shown.as_ref().map_or(&x.sys, |s| s.sys()).clone())
            .ok_or_else(|| RpcErr::app("no system (load first)"))
    }

    /// [`Session::current_full`] の、位置を当てた系の側
    pub(super) fn shown_full(&self) -> Result<Current, RpcErr> {
        self.served()
            .as_ref()
            .map(|x| {
                x.shown
                    .as_ref()
                    .map_or_else(|| x.base_now(), |s| s.current())
            })
            .ok_or_else(|| RpcErr::app("no system (load first)"))
    }
}

impl Session {
    /// 動きの位置が決める面の値（面ごとの、鍵 → 位置での値）。動きの位置が無ければ空
    pub(super) fn moved_faces(&self) -> Vec<serde_json::Map<String, Value>> {
        let shown = (self.served().as_ref())
            .and_then(|x| x.shown.as_ref().map(|s| (s.moved.clone(), s.faces.clone())))
            .filter(|(c, _)| !c.spec.at.is_empty());
        // 組み直す間は、場の鍵を持たない
        let Some((c, f)) = shown else {
            return Vec::new();
        };
        let faces = lensbench_core::par::get_or_make(&f, || moved_faces(&c));
        (faces.iter().enumerate())
            .map(|(j, keys)| {
                if keys.is_empty() {
                    return Default::default();
                }
                let v = lensbench_project::edit_ops::surf_fields_json(&c.sys, j);
                let v = v.unwrap_or_default();
                keys.iter().map(|k| (k.clone(), v[k].clone())).collect()
            })
            .collect()
    }
}

/// 登録簿の解析に渡す系の読み方（load で選んだもの。別に読んだ系にも読み込んだ後の変更と位置を当てる）で f を呼ぶ
pub(crate) fn with_source<R>(
    sess: &Session,
    f: impl FnOnce(&dyn lensbench_analysis::Source) -> R,
) -> Result<R, RpcErr> {
    source_of(sess.shown_full()?, |fs| f(fs))
}

/// 位置を当てない系の読み方（読んだファイルとプロジェクトも引ける。文書の値を見る・作る要求）で f を呼ぶ
pub(crate) fn with_file_source<R>(
    sess: &Session,
    f: impl FnOnce(&crate::source::FileSource) -> R,
) -> Result<R, RpcErr> {
    source_of(sess.current_full()?, f)
}

/// 系 c とその読み方で f を呼ぶ
fn source_of<R>(c: Current, f: impl FnOnce(&crate::source::FileSource) -> R) -> Result<R, RpcErr> {
    let Current {
        sys,
        moved,
        spec,
        src,
        faces,
        detector,
        log,
        ..
    } = &c;
    let r = |s: System, to: &[Option<FaceId>], own_waves: bool, l: &str, n: &mut Vec<String>| {
        let s = if own_waves {
            replay(s, log, (faces, to), l, n)?
        } else {
            replay(s, &replay::without_waves(log), (faces, to), l, n)?
        };
        c.stop(s, l, n)
    };
    let stop = |s: System, l: &str, n: &mut Vec<String>| c.stop(s, l, n);
    let fs = crate::source::FileSource::loaded(spec, src.clone(), sys, &r)
        .with_open(moved, c.iris, &stop)
        .with_detector(detector.clone());
    Ok(f(&fs))
}

impl Served {
    /// 位置を当てない系
    pub(super) fn base_now(&self) -> Current {
        Current {
            sys: self.sys.clone(),
            moved: self.sys.clone(),
            iris: None,
            spec: self.spec.clone(),
            src: self.src.clone(),
            faces: self.faces.clone(),
            detector: self.detector.clone(),
            log: self.log.clone(),
        }
    }

    /// 系が変わった後に、同じ位置を当て直す。当てられなくなった位置（動きが消えたなど）は外して注意を残す
    pub(super) fn replace(&mut self) {
        self.lost.clear();
        if self.at.is_empty() {
            self.shown = None;
            return;
        }
        match place(self.base_now(), &self.at) {
            Ok(s) => self.shown = s,
            Err(e) => {
                let names: Vec<&str> = self.at.iter().map(|p| p.name.as_str()).collect();
                self.lost.push(format!(
                    "the position of {} is no longer set: {why}",
                    names.join(", "),
                    why = e.msg
                ));
                self.at.clear();
                self.shown = None;
            }
        }
    }
}

/// `motion_at` {at}: 位置を at だけにする（空なら全部外す）。当てられなければ誤りで、前の位置のまま
pub(super) fn motion_at(sess: &Session, at: Vec<MotionPos>) -> Result<Value, RpcErr> {
    let c = sess.current_full()?;
    let mut shown = place(c, &at)?;
    if let Some(x) = sess.served().as_mut() {
        if let (Some(new), Some(old)) = (&mut shown, &x.shown) {
            if new.motions() == old.motions() {
                new.faces = old.faces.clone();
            }
        }
        x.at = at;
        x.shown = shown;
        x.lost.clear();
    }
    sess.bump();
    let mut v = json!({ "rev": sess.rev() });
    add_at(sess, &mut v);
    Ok(v)
}

/// 返事に、当てている位置 `at`・絞り `iris`（当てた F 値 `f_number`、開放の F 値 `open`、開放で止めたか `clamped`、絞った
/// 開口 `aperture` と、絞って変わったケラレ係数 `vignetting`・アポダイゼーション `apodization`。F 値の決まらない系は null）・
/// 動きの位置が決める量 `moved`（量の住所 → 動きの名前 `motion` と値 `value`）・
/// 位置の数と違う焦点距離・倍率 `actual`（動きの名前 → 値）・注意 `at_notes` を足す
pub(super) fn add_at(sess: &Session, v: &mut Value) {
    let g = sess.served();
    let Some(x) = g.as_ref() else { return };
    let (moved, sys) = match &x.shown {
        Some(s) => (&s.moved.sys, &s.sys),
        None => (&x.sys, &x.sys),
    };
    v["at"] = motions::to_json(&x.at);
    v["moved"] = (x.shown.as_ref()).map_or_else(|| json!({}), |s| s.values.clone());
    v["actual"] = (x.shown.as_ref()).map_or_else(|| json!({}), |s| s.actual.clone());
    let want = x.shown.as_ref().and_then(|s| s.iris);
    v["iris"] = match lensbench_core::iris::f_number(moved) {
        None => Value::Null,
        Some(open) => {
            let r = Stopped::of(open, want.unwrap_or(open));
            debug_assert!(lensbench_core::iris::f_number(sys)
                .is_some_and(|f| (f / r.f_number - 1.0).abs() < 1e-6));
            // 絞り径で書いた系は、状態に写せるように入射瞳径で
            let (kind, value) = match sys.aperture {
                (ApertureKind::Float, _) => (ApertureKind::Epd, sys.paraxial().epd),
                a => a,
            };
            let mut o = json!({
                "f_number": r.f_number, "open": r.open, "clamped": r.clamped,
                "aperture": { "type": kind, "value": value },
            });
            let vig = |s: &System| -> Vec<[f64; 5]> {
                let row = |f: &lensbench_core::system::Field| [f.vdx, f.vdy, f.vcx, f.vcy, f.van];
                s.fields.iter().map(row).collect()
            };
            if vig(sys) != vig(moved) {
                o["vignetting"] = json!(vig(sys));
            }
            if sys.apodization != moved.apodization {
                o["apodization"] = json!(sys.apodization);
            }
            o
        }
    };
    let mut notes = x.lost.clone();
    if let Some(s) = &x.shown {
        notes.extend(s.notes.iter().cloned());
    }
    v["at_notes"] = json!(notes);
}
