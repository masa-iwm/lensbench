//! 系の値（開口・視野・波長・物体など）と状態の系の値の読み書きの規則。文書の正の写しに系の窓の下書きを足したもの
//! （[`crate::sys_doc::SysDoc`]）が読み書きする

use crate::elem::state_sys::{snap_of, SNAP_KEYS};
use crate::elem::DetectorBlock;
use crate::i18n::{tr, trf};
use crate::sysset::{
    field_kind_label, Aiming, ApertureField, ApertureKind, Choice, FieldKind, FieldPt, FieldSolve,
    SolveCond, StopAt, SysDiff, SysSnap,
};
use lensbench_core::projection::Projection;
use lensbench_core::system::AfocalUnit;
use lensbench_core::text::fmt_num;
use lensbench_project::state_picks::StatePick;
use lensbench_project::{Project, State};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// 欄で変えている視野・波長の行の出どころ: 今の行ごとの、下書きを作ったときの行の番号（0 始まり、None は足した行）。
/// 足した行は隣の行と同じ値になることがあり、値だけでは同じ行を見分けられない。行の数が合わなければ
/// （並びをまるごと替えた）使わずに、値から決める
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RowFrom {
    pub fields: Vec<Option<usize>>,
    pub waves: Vec<Option<usize>>,
}

impl RowFrom {
    /// 視野 nf 行・波長 nw 行をまだ動かしていない
    pub fn still(nf: usize, nw: usize) -> RowFrom {
        let all = |n: usize| (0..n).map(Some).collect();
        RowFrom {
            fields: all(nf),
            waves: all(nw),
        }
    }
}

/// 系の値と状態を持つもの。持ち物（系の値・視野の条件の下書き・状態・この状態だけの値を使う状態・検出器・前の
/// 絞りの半径・絞りの場所）を返せば、読み書きの規則は既定のメソッドが持つ
pub trait SysParts {
    /// 系の値（ブロック・状態を除いたプロジェクトの項目）
    fn sys(&self) -> &Project;
    fn sys_mut(&mut self) -> &mut Project;
    /// 条件で定める視野の条件（面の欄は打った文字のまま持つ下書き）
    fn field_solve(&self) -> &FieldSolve;
    fn field_solve_mut(&mut self) -> &mut FieldSolve;
    /// 状態（プロジェクトの states）
    fn states(&self) -> &[State];
    fn states_mut(&mut self) -> &mut Vec<State>;
    /// 状態の系の値を使うと選んだ状態（見え方の `gui.view.sys_own`）
    fn sys_own(&self) -> &BTreeSet<String>;
    fn sys_own_mut(&mut self) -> &mut BTreeSet<String>;
    /// 今の経路の光が終わる所（最上位の並びか、BS の口の先の並びの最後）の検出器
    fn detector(&self) -> Option<&DetectorBlock>;
    /// 今の経路の終わりに検出器を置けない理由（終わりに並びが無い: BS の口 A へ戻って出る・`turn` で折り返す光束）
    fn detector_blocked(&self) -> Option<&'static str>;
    /// 前の絞りの半径（開口が EPD なら入射瞳径の半分）
    fn lead_semi(&self) -> f64;
    /// 絞りの場所（今の状態の経路の上で）
    fn stop_at(&self) -> StopAt;

    /// [`SysParts::sys_own`] を替える
    fn set_sys_own(&mut self, v: BTreeSet<String>) {
        *self.sys_own_mut() = v;
    }

    /// 状態ごとに変えられる系の値
    fn snap(&self) -> SysSnap {
        SysSnap {
            aperture: self.sys().aperture,
            apodization: self.sys().apodization,
            field_kind: self.sys().fields.kind,
            field_solve: self.field_solve().clone(),
            fields: self.fields().clone(),
            waves: self.sys().wavelengths.clone(),
            primary: self.sys().primary,
            object_distance: self.sys().object_distance,
            telecentric: self.sys().telecentric,
            aiming: self.sys().aiming,
            afocal: self.afocal(),
            environment: self.sys().environment,
        }
    }

    /// [`Self::snap`] の値を当てる
    fn apply_snap(&mut self, s: &SysSnap) {
        self.sys_mut().aperture = s.aperture;
        self.sys_mut().apodization = s.apodization;
        self.sys_mut().fields.kind = s.field_kind;
        *self.field_solve_mut() = s.field_solve.clone();
        self.set_fields(&s.fields);
        self.sys_mut().wavelengths = s.waves.clone();
        self.sys_mut().primary = s.primary;
        self.sys_mut().object_distance = s.object_distance;
        self.sys_mut().telecentric = s.telecentric;
        self.sys_mut().aiming = s.aiming;
        self.set_afocal(s.afocal);
        self.sys_mut().environment = s.environment;
    }

    /// 系の値を s にして f を回し、状態で変えられる値は元に戻す（ほかの値を f が変えたら残る）。f の後の値を返す。
    /// 戻すときは文書の書き方のまま（全部 1 の重みを書いてあれば、書いたまま）にする
    fn with_snap(&mut self, s: &SysSnap, f: impl FnOnce(&mut Self)) -> SysSnap {
        let base = self.snap();
        let sys = self.sys();
        let (weights, vignetting) = (sys.fields.weights.clone(), sys.fields.vignetting.clone());
        let unit = sys.afocal_unit;
        self.apply_snap(s);
        f(self);
        let now = self.snap();
        self.apply_snap(&base);
        let sys = self.sys_mut();
        (sys.fields.weights, sys.fields.vignetting) = (weights, vignetting);
        sys.afocal_unit = unit;
        now
    }

    /// 視野の点（系の値の `fields` の点・重み・ケラレ係数）
    fn fields(&self) -> Vec<FieldPt> {
        let f = &self.sys().fields;
        f.points
            .iter()
            .enumerate()
            .map(|(i, p)| FieldPt {
                vig: f.vignetting.get(i).copied().unwrap_or_default(),
                ..FieldPt::xyw(p[0], p[1], f.weights.get(i).copied().unwrap_or(1.0))
            })
            .collect()
    }

    /// 視野の点を置き換える（今と同じ点なら書かない: 欄は描くたびに書き戻すので、書いてある重み 1 を落とさない）
    fn set_fields(&mut self, pts: &[FieldPt]) {
        if self.fields() == pts {
            return;
        }
        let f = &mut self.sys_mut().fields;
        f.points = pts.iter().map(|p| [p.x, p.y]).collect();
        f.weights = if pts.iter().any(|p| p.w != 1.0) {
            pts.iter().map(|p| p.w).collect()
        } else {
            Vec::new()
        };
        f.vignetting = if pts.iter().any(FieldPt::has_vig) {
            pts.iter().map(|p| p.vig).collect()
        } else {
            Vec::new()
        };
    }

    /// 視野の種類
    fn field_kind(&self) -> FieldKind {
        self.sys().fields.kind
    }

    /// BS を通る順の透過 T・反射 R の並び（プロジェクトの `path`、打った文字のまま。足りない文字は BS の既定の口）
    fn path(&self) -> &str {
        self.sys().path.as_deref().unwrap_or_default()
    }

    /// アフォーカルの単位（アフォーカルでなければ None）
    fn afocal(&self) -> Option<AfocalUnit> {
        self.sys().afocal.then_some(self.sys().afocal_unit)
    }

    fn set_afocal(&mut self, u: Option<AfocalUnit>) {
        self.sys_mut().afocal = u.is_some();
        self.sys_mut().afocal_unit = u.unwrap_or_default();
    }

    /// プロジェクトの系の値（系の値を書く形にそろえ、視野の条件の下書きを読んだもの。ブロック・状態は
    /// 含まない）。視野が条件で決まる（solve）のに条件の面の下書きが読めなければ誤り
    fn settings_project(&self) -> Result<Project, String> {
        settings_of(self.sys(), self.field_solve())
    }

    /// 系の値の JSON（[`Self::settings_project`] の、ブロック・機構部品・状態を除いた項目）を v に足す。状態の
    /// `system` と比べる形で、重み 1 の波長は重みを書かない。条件の面の下書きが読めなければ条件を書かない
    fn put_settings(&self, v: &mut Value) {
        let s = match self.settings_project() {
            Ok(s) => s,
            Err(_) => {
                let mut q = self.sys().clone();
                q.fields.kind = FieldKind::Angle;
                let mut s = settings_of(&q, self.field_solve()).unwrap_or(q);
                s.fields.kind = FieldKind::Solve;
                s
            }
        };
        if let (Value::Object(o), Value::Object(to)) =
            (serde_json::to_value(&s).unwrap_or_default(), &mut *v)
        {
            for (k, x) in o {
                if !matches!(
                    k.as_str(),
                    "blocks"
                        | "mechanics"
                        | "states"
                        | "path"
                        | "format"
                        | "format_version"
                        | "name"
                ) {
                    to.insert(k, x);
                }
            }
        }
        v["wavelengths"] = json!(s
            .wavelengths
            .iter()
            .map(|w| if w.weight == 1.0 {
                json!({ "um": w.um })
            } else {
                json!({ "um": w.um, "weight": w.weight })
            })
            .collect::<Vec<_>>());
    }

    /// 設定の一行の要約（開口・視野・波長・物体）
    fn settings_summary(&self) -> String {
        let ap = match self.sys().aperture.kind {
            ApertureKind::Epd => format!("EPD {} mm", fmt_num(self.sys().aperture.value)),
            ApertureKind::Float => format!(
                "{} {} mm",
                tr("Stop diameter"),
                fmt_num(2.0 * self.lead_semi())
            ),
            k => format!(
                "{} {}{}",
                k.label(),
                fmt_num(self.sys().aperture.value),
                k.unit()
            ),
        };
        let obj = match self.sys().object_distance {
            None => tr("Infinity").to_string(),
            Some(d) => format!("{} {} mm", tr("Object"), fmt_num(d)),
        };
        trf(
            "{} · {} {} points · {} wavelengths · {}",
            &[
                &ap,
                &field_kind_label(self.sys().fields.kind, &self.sys().projection),
                &self.fields().len(),
                &self.sys().wavelengths.len(),
                &obj,
            ],
        )
    }

    /// 系を作れない設定の説明（作る前に画面で示す）
    fn settings_problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(Err(e)) = self.detector().map(|d| d.check()) {
            out.push(trf("Detector settings: {}", &[&e.to_string()]));
        }
        if self.sys().wavelengths.is_empty() {
            out.push(tr("No wavelengths").to_string());
        }
        if self.fields().is_empty() {
            out.push(tr("No fields").to_string());
        }
        if self.sys().object_distance.is_none() {
            if self.sys().aperture.kind.needs_finite() {
                out.push(tr("This aperture type needs a finite object").to_string());
            }
            if self.sys().fields.kind == FieldKind::ObjectHeight {
                out.push(tr("Object-height fields need a finite object. Change the field type to angle or image height (the values are converted so that the chief rays stay the same)").to_string());
            }
        }
        if self.sys().telecentric && self.sys().object_distance.is_some() {
            if !self.sys().projection.is_tan() {
                out.push(
                    tr("Object-space telecentricity has no field angle: set the projection to f tan θ").to_string(),
                );
            }
            if self.sys().aiming != Aiming::Off {
                out.push(
                    tr("Ray aiming cannot be used with object-space telecentricity").to_string(),
                );
            }
            if !self.sys().aperture.kind.needs_finite() {
                out.push(
                    tr("Object-space telecentricity needs an object space NA or object cone angle aperture").to_string(),
                );
            }
        }
        if self.sys().fields.kind == FieldKind::Solve
            && (self.field_solve().s1.trim().is_empty()
                || (self.field_solve().cond != SolveCond::Position
                    && self.field_solve().s2.trim().is_empty()))
        {
            out.push(tr("Enter the surfaces for the field condition").to_string());
        }
        match self.stop_at() {
            StopAt::Many(ks) => out.push(trf(
                "{} stop elements on the path (keep only one)",
                &[&ks.len()],
            )),
            StopAt::Off => out.push(
                tr("No stop on the path (the stops are on other arms of the beam splitter)")
                    .to_string(),
            ),
            StopAt::Lead | StopAt::Pick(_) => {}
        }
        out
    }

    /// 状態の名前（並びの順）
    fn state_names(&self) -> impl Iterator<Item = &str> {
        self.states().iter().map(|s| s.name.as_str())
    }

    /// 状態の名前の並び
    fn state_list(&self) -> Vec<String> {
        self.state_names().map(str::to_string).collect()
    }

    /// 状態の数
    fn state_count(&self) -> usize {
        self.states().len()
    }

    /// 状態 n があるか
    fn has_state(&self, n: &str) -> bool {
        self.states().iter().any(|s| s.name == n)
    }

    /// 値の無い状態 n を最後に足す（今の状態は変えない。同じ名前があれば何もしない）
    fn push_state(&mut self, n: &str) {
        if !self.has_state(n) {
            self.states_mut().push(State {
                name: n.to_string(),
                ..Default::default()
            });
        }
    }

    /// 状態の名前を並びごと置き換える（値の無い状態。試験・例の組み立て）
    fn set_state_names(&mut self, names: &[&str]) {
        *self.states_mut() = names
            .iter()
            .map(|n| State {
                name: n.to_string(),
                ..Default::default()
            })
            .collect();
    }

    /// 状態 n（組合せが持つ形。要素・空気・群の値は書いたまま）
    fn state_ref(&self, n: &str) -> Option<&State> {
        self.states().iter().find(|s| s.name == n)
    }

    fn state_mut(&mut self, n: &str) -> Option<&mut State> {
        self.states_mut().iter_mut().find(|s| s.name == n)
    }

    /// 状態 n の系の値の項目（状態の `system`）
    fn state_system(&self, n: &str) -> Option<&Map<String, Value>> {
        self.state_ref(n).map(|s| &s.system)
    }

    /// 状態 n が自分の系の値（[`SNAP_KEYS`]）を使うか
    fn state_has_sys(&self, n: &str) -> bool {
        self.sys_own().contains(n)
            || self
                .state_ref(n)
                .is_some_and(|s| SNAP_KEYS.iter().any(|k| s.system.contains_key(*k)))
    }

    /// 状態 n が自分の視野（種類・点）を持つか
    fn state_has_fields(&self, n: &str) -> bool {
        self.state_system(n)
            .is_some_and(|s| s.contains_key("fields"))
    }

    /// 状態 n が自分の系の値を使うか決める（やめると状態の系の値を消す）
    fn set_state_has_sys(&mut self, n: &str, on: bool) {
        if on {
            self.sys_own_mut().insert(n.to_string());
        } else {
            self.sys_own_mut().remove(n);
            if let Some(s) = self.state_mut(n) {
                s.system.retain(|k, _| !SNAP_KEYS.contains(&k.as_str()));
            }
        }
    }

    /// どれかの状態が自分の系の値を使うか
    fn any_state_sys(&self) -> bool {
        self.states().iter().any(|s| self.state_has_sys(&s.name))
    }

    /// 状態 n の系の値（状態で変えていない値は基本の値）。状態で系の値を持たなければ None
    fn state_snap(&self, n: &str) -> Option<SysSnap> {
        if !self.state_has_sys(n) {
            return None;
        }
        let base = self.snap();
        let sys = &self.state_ref(n)?.system;
        Some(snap_of(&base, sys).unwrap_or(base))
    }

    /// 状態 n の系の値を s に（基本と違う項目だけを持つ）
    fn set_state_snap(&mut self, n: &str, s: &SysSnap) {
        // 今と同じ値なら書かない（欄は描くたびに書き戻すので、開いただけで「この状態だけの値」の印を付けない）
        if self.state_snap(n).as_ref() == Some(s) {
            return;
        }
        let base = self.snap().items();
        let items = s.items();
        self.sys_own_mut().insert(n.to_string());
        if let Some(st) = self.state_mut(n) {
            for k in SNAP_KEYS {
                if items[k] == base[k] {
                    st.system.remove(k);
                } else {
                    st.system.insert(k.into(), items[k].clone());
                }
            }
        }
    }

    /// 状態 n の系の値 was を当てて f を回し、状態ごとに変えられる値は状態 n に、ほかは共通の値に書く。射影方式
    /// （システムに 1 つ）を変えて、状態 n が自分の視野を持たなければ、f が換算した視野は基本の視野なので、基本に書く
    fn edit_state(&mut self, n: &str, was: &SysSnap, f: impl FnOnce(&mut Self)) {
        let projection = self.sys().projection.clone();
        let now = self.with_snap(was, f);
        if self.sys().projection != projection && !self.state_has_fields(n) {
            let before = self.snap();
            let mut base = before.clone();
            base.fields.clone_from(&now.fields);
            self.apply_snap(&base);
            self.base_sys_changed(&before, &projection);
        }
        if now != *was {
            self.set_state_snap(n, &now);
        }
    }

    /// 基本の系の値を変えた後（before・projection は変える前の基本と射影方式）: 状態が持つ値のうち前の基本と同じものは
    /// 新しい基本に付いていかせ、視野・波長を足す・消す・入れ替えたら、状態で変えた点を同じ点に付いていかせる。
    /// 視野の種類か射影方式を変えたときの基本の視野は換算した値なので、自分の視野を持つ状態の視野は種類ごと書いてあるまま残す
    /// （焦点距離が状態で違うことがあり、一部の点だけ付いていくと換算した点としていない点が混ざる）
    fn base_sys_changed(&mut self, before: &SysSnap, projection: &Projection) {
        let now = self.snap();
        if now == *before {
            return;
        }
        let converted = self.sys().projection != *projection || now.field_kind != before.field_kind;
        let fm = crate::sysset::diff::list_map(&before.fields, &now.fields);
        let wm = crate::sysset::diff::list_map(&before.waves, &now.waves);
        let names: Vec<String> = self
            .states()
            .iter()
            .filter(|s| SNAP_KEYS.iter().any(|k| s.system.contains_key(*k)))
            .map(|s| s.name.clone())
            .collect();
        for n in names {
            let Some(sys) = self.state_system(&n) else {
                continue;
            };
            let Ok(old) = snap_of(before, sys) else {
                continue;
            };
            let mut d = SysDiff::of(before, &old);
            if let Some(m) = &fm {
                d.fields.remap(m, before.fields.len(), now.fields.len());
            }
            if let Some(m) = &wm {
                d.waves.remap(m, before.waves.len(), now.waves.len());
            }
            let mut s = d.apply(&now);
            if converted && self.state_has_fields(&n) {
                s.field_kind = old.field_kind;
                s.field_solve = old.field_solve;
                s.fields = old.fields;
            }
            self.set_state_snap(&n, &s);
        }
    }

    /// [`Self::apply_snap`] で基本の系の値を s にし、状態の値を付いていかせる（[`Self::base_sys_changed`]）
    fn set_base_snap(&mut self, s: &SysSnap) {
        let before = self.snap();
        let projection = self.sys().projection.clone();
        self.apply_snap(s);
        self.base_sys_changed(&before, &projection);
    }

    /// 状態 n の BS の経路（無ければ None で基本の経路）
    fn state_path(&self, n: &str) -> Option<String> {
        let x = self.state_ref(n)?.system.get("path")?;
        Some(x.as_str().unwrap_or_default().to_string())
    }

    /// 状態 n の BS の経路を p に（None は基本の経路に従う）
    fn set_state_path(&mut self, n: &str, p: Option<String>) {
        if let Some(s) = self.state_mut(n) {
            match p {
                Some(p) => s.system.insert("path".into(), json!(p)),
                None => s.system.remove("path"),
            };
        }
    }

    /// どれかの状態が BS の経路を持つか
    fn any_state_path(&self) -> bool {
        self.states().iter().any(|s| s.system.contains_key("path"))
    }

    /// 状態 n が、欄の無い系の値（GLRS、像面など）を持つか
    fn has_state_more(&self, n: &str) -> bool {
        self.state_ref(n).is_some_and(|s| {
            s.system
                .keys()
                .any(|k| k != "path" && !SNAP_KEYS.contains(&k.as_str()))
        })
    }

    /// 状態 n のピックアップ（プロジェクトの `states[].picks` のうち、GUI の行にしていないもの）
    fn state_picks(&self, n: &str) -> &[StatePick] {
        self.state_ref(n).map_or(&[], |s| &s.picks)
    }

    /// 状態のピックアップを全部取り出す（状態の名前 → ピックアップ）
    fn take_state_picks(&mut self) -> BTreeMap<String, Vec<StatePick>> {
        self.states_mut()
            .iter_mut()
            .filter(|s| !s.picks.is_empty())
            .map(|s| (s.name.clone(), std::mem::take(&mut s.picks)))
            .collect()
    }

    /// 状態 n のピックアップを v に
    fn set_state_picks(&mut self, n: &str, v: Vec<StatePick>) {
        if let Some(s) = self.state_mut(n) {
            s.picks = v;
        }
    }

    /// 状態 n の系の値を基本と比べ、違う項目をプロジェクトの状態の `system` の形で返す（欄の無い項目はそのまま）
    fn state_project(&self, n: &str) -> Map<String, Value> {
        let mut out = Map::new();
        let Some(st) = self.state_ref(n) else {
            return out;
        };
        if let Some(s) = self.state_snap(n) {
            let (a, b) = (self.snap().file_items(), s.file_items());
            for k in SNAP_KEYS {
                if a[k] != b[k] {
                    out.insert(k.into(), b[k].clone());
                }
            }
        }
        if let Some(p) = self.state_path(n) {
            let p: String = p
                .chars()
                .map(|c| c.to_ascii_uppercase())
                .filter(|c| matches!(c, 'T' | 'R'))
                .collect();
            let base: String = self
                .path()
                .chars()
                .map(|c| c.to_ascii_uppercase())
                .collect();
            if p != base {
                out.insert(
                    "path".into(),
                    if p.is_empty() { Value::Null } else { json!(p) },
                );
            }
        }
        for (k, x) in &st.system {
            if k != "path" && !SNAP_KEYS.contains(&k.as_str()) {
                out.insert(k.clone(), x.clone());
            }
        }
        out
    }
}

/// 系の窓が読み書きする、要素の並びに関わる系の項目（前の絞り・その後の空気・最初の空気・絞りの要素・検出器）
pub trait SysHead {
    /// 系の入射の絞り（id の無い先頭の絞り）を置いている
    fn lead_stop(&self) -> bool;
    /// 前の絞りの半径（開口が EPD なら使わない）
    fn stop_semi(&self) -> f64;
    fn set_stop_semi(&mut self, r: f64);
    /// 前の絞りから最初の要素までの間隔 [mm]（図の寸法と同じ、今の状態の面の間の長さ。群の移動なども入る）
    fn stop_gap(&self) -> f64;
    /// 間隔を t にする（図の寸法と同じ空気に書く）
    fn set_stop_gap(&mut self, t: f64) -> Result<(), String>;
    /// 最初の要素の前の空気 [mm]（前の絞りが無いとき）
    fn front_air(&self) -> Option<f64>;
    fn set_front_air(&mut self, t: Option<f64>);
    /// 前の絞りを並びの先頭の絞りの要素にする
    fn make_stop_element(&mut self) -> Option<usize>;
    /// [`StopAt::Pick`] の番号の要素の名前
    fn stop_label(&self, k: usize) -> String;
    /// 絞りが絞りのブロックか（レンズや面の並びの面を絞りにした物は、その面の半直径も光線を切りうる）
    fn stop_is_block(&self) -> bool;
    /// 今の経路の光が終わる所の検出器を替える
    fn set_detector(&mut self, d: Option<DetectorBlock>);
    /// 今の状態（あるものだけ。None は基本）
    fn active_state(&self) -> Option<&str>;
    /// 欄が見せている視野・波長の行の出どころ
    fn row_from(&self) -> &RowFrom;
    fn set_row_from(&mut self, r: RowFrom);
    /// 要素の面の操作を全部読む（マクロのソルブが指すマクロを数える）
    fn each_op(&self, f: &mut dyn FnMut(&lensbench_project::edit_ops::SurfaceOp));
    /// 要素の面の操作を全部書き換える（マクロの名前・番号を付け替える）
    fn each_op_mut(&mut self, f: &mut dyn FnMut(&mut lensbench_project::edit_ops::SurfaceOp));
}

/// 系の値 sys を書く形にそろえ、視野の条件の下書き fs を読んだもの（[`SysParts::settings_project`]）
fn settings_of(sys: &Project, fs: &FieldSolve) -> Result<Project, String> {
    let mut s = sys.clone();
    s.primary = s.primary.clamp(1, s.wavelengths.len().max(1));
    if s.object_distance.is_none() {
        s.telecentric = false;
    }
    s.glass_catalogs = s
        .glass_catalogs
        .iter()
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .collect();
    if s.glass_catalogs.is_empty() {
        s.glass_catalogs = crate::elem::default_sys().glass_catalogs;
    }
    if s.aperture.kind == ApertureKind::Float {
        s.aperture.value = 0.0;
    }
    s.fields.solve = match s.fields.kind {
        FieldKind::Solve => Some(fs.spec()?),
        _ => None,
    };
    Ok(s)
}
