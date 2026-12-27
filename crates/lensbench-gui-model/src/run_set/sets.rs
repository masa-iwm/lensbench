//! 文書 1 つの、実行（最適化・差し替え探索・ズーム軌跡・公差・熱の構成）の設定の組: 保存する形（プロジェクトの `design`）と、
//! 種類ごとの計算に渡す JSON・回せない理由。設定を別々に持つ画面は借りて（[`SetsRef`]）、まとめて持つ画面は [`Sets`] で使う

use lensbench_docedit::runs::RunKind;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::ZoomSaved;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use super::names::Sys;
use super::opt::OptSet;
use super::swap::SwapSet;
use super::thermal::ThermalSet;
use super::tol::TolSet;
use super::zoom::{self, Cand};

/// この組に設定のある種類（解析の種類とスクリプトは入らない）
pub const KINDS: [RunKind; 5] = [
    RunKind::Optimize,
    RunKind::Tolerance,
    RunKind::Swap,
    RunKind::Zoom,
    RunKind::Thermal,
];

/// 設定のファイルの種類の名前
pub fn settings_label(k: RunKind) -> &'static str {
    match k {
        RunKind::Optimize => tr("Optimization settings"),
        RunKind::Swap => tr("Lens swap settings"),
        RunKind::Zoom => tr("Zoom curves settings"),
        RunKind::Tolerance => tr("Tolerance settings"),
        RunKind::Thermal => tr("Thermal states settings"),
        RunKind::Nsc => tr("Non-sequential trace settings"),
        RunKind::Pst => tr("Stray light PST settings"),
        RunKind::Ghost => tr("Ghost settings"),
        RunKind::Script => tr("Script settings"),
    }
}

/// 種類ごとの設定
#[derive(Debug, Clone, PartialEq)]
pub struct Sets {
    pub opt: OptSet,
    pub swap: SwapSet,
    pub zoom: ZoomSaved,
    pub tol: TolSet,
    pub thermal: ThermalSet,
}

impl Default for Sets {
    fn default() -> Sets {
        Sets {
            opt: OptSet::new(),
            swap: SwapSet::default(),
            zoom: ZoomSaved::default(),
            tol: TolSet::default(),
            thermal: ThermalSet::default(),
        }
    }
}

/// 種類ごとの設定を借りた物
#[derive(Clone, Copy)]
pub struct SetsRef<'a> {
    pub opt: &'a OptSet,
    pub swap: &'a SwapSet,
    pub zoom: &'a ZoomSaved,
    pub tol: &'a TolSet,
    pub thermal: &'a ThermalSet,
}

/// 種類ごとの設定を、書き換えるために借りた物（元に戻す・やり直す設定を入れる）
pub struct SetMuts<'a> {
    pub opt: &'a mut OptSet,
    pub swap: &'a mut SwapSet,
    pub zoom: &'a mut ZoomSaved,
    pub tol: &'a mut TolSet,
    pub thermal: &'a mut ThermalSet,
}

impl SetMuts<'_> {
    pub fn view(&self) -> SetsRef<'_> {
        SetsRef {
            opt: self.opt,
            swap: self.swap,
            zoom: self.zoom,
            tol: self.tol,
            thermal: self.thermal,
        }
    }

    /// 全部の種類を s にする
    pub fn put(self, s: Sets) {
        *self.opt = s.opt;
        *self.swap = s.swap;
        *self.zoom = s.zoom;
        *self.tol = s.tol;
        *self.thermal = s.thermal;
    }
}

impl SetsRef<'_> {
    /// 写し
    pub fn to_sets(&self) -> Sets {
        Sets {
            opt: self.opt.clone(),
            swap: self.swap.clone(),
            zoom: self.zoom.clone(),
            tol: self.tol.clone(),
            thermal: self.thermal.clone(),
        }
    }

    /// プロジェクトの `design` に残す分（種類の名前 → 設定）。既定のままの種類と、読めない字のある種類は入れない
    pub fn design(&self) -> Map<String, Value> {
        let opt = (self.opt.has_vars() || !self.opt.terms.is_empty())
            .then(|| self.opt.params().ok())
            .flatten();
        let changed = |now: Result<Value, String>, first: Result<Value, String>| {
            now.ok().filter(|p| first.as_ref() != Ok(p))
        };
        let all = [
            (RunKind::Optimize, opt),
            (
                RunKind::Tolerance,
                changed(self.tol.spec(), TolSet::default().spec()),
            ),
            (
                RunKind::Swap,
                changed(self.swap.spec(), SwapSet::default().spec()),
            ),
            (RunKind::Zoom, zoom::saved(self.zoom)),
            (
                RunKind::Thermal,
                (!self.thermal.is_empty())
                    .then(|| self.thermal.params().ok())
                    .flatten(),
            ),
        ];
        (all.into_iter())
            .filter_map(|(k, v)| Some((k.name().to_owned(), v?)))
            .collect()
    }

    /// .zmx の書き出しの答え v の注意（`notes`）に、書かれない設定（[`lensbench_project::zmx_notes`]）を足す
    pub fn zmx_notes_into(&self, v: &mut Value) {
        let d = self.design();
        let has = |k: RunKind| d.contains_key(k.name());
        let mut notes = v["notes"].as_array().cloned().unwrap_or_default();
        for n in lensbench_project::zmx_notes(has(RunKind::Optimize), has(RunKind::Tolerance)) {
            if !notes.iter().any(|x| x == n) {
                notes.push(n.into());
            }
        }
        v["notes"] = notes.into();
    }

    /// 種類 k の今の設定（serve の params。保存するファイルと同じ形）。`cands` はズームで選べる状態。この組に設定の無い種類は
    /// 誤り
    pub fn params(&self, k: RunKind, cands: &[Cand]) -> Result<Value, String> {
        match k {
            RunKind::Optimize => self.opt.params(),
            RunKind::Swap => self.swap.spec(),
            RunKind::Tolerance => self.tol.spec(),
            RunKind::Zoom => zoom::params(self.zoom, cands),
            RunKind::Thermal => self.thermal.params(),
            RunKind::Nsc | RunKind::Pst | RunKind::Ghost | RunKind::Script => {
                Err(format!("{}: no settings here", k.name()))
            }
        }
    }

    /// 種類 k を回せない理由（足りない物、今の文書 sys に無い物を指す名前。書いた字の誤りは [`SetsRef::params`] が返す）
    pub fn lacks(&self, k: RunKind, sys: &Sys) -> Option<String> {
        match k {
            RunKind::Optimize if !self.opt.has_vars() => {
                return Some(tr(
                    "Add at least one variable (a name like 4.t in the Variables tab, or pick with […])",
                ).into());
            }
            RunKind::Swap if !self.swap.has_slots() => {
                return Some(tr("Add at least one lens to swap").into());
            }
            _ => {}
        }
        let lost = self.to_sets().muts().lost(k, sys);
        (!lost.is_empty()).then(|| gone_note(&[k], &lost))
    }
}

/// 種類 kinds の設定の名前 lost が、今の文書に無い物を指すことの知らせと直し方
pub fn gone_note(kinds: &[RunKind], lost: &[String]) -> String {
    let of: Vec<&str> = kinds.iter().map(|k| tr(k.label())).collect();
    trf(
        "{} (change or remove the settings marked with ?)",
        &[&gone_in(&of, lost)],
    )
}

/// 設定の持ち主の名前 of（実行の種類・カードの解析）と、今の文書に無い物を指す名前 lost の知らせ
pub fn gone_in(of: &[&str], lost: &[String]) -> String {
    trf(
        "{}: the settings point at what is no longer in the system: {}",
        &[&of.join(", "), &lost.join(", ")],
    )
}

/// 要素を消したときに、その要素に置いてあったので一緒に消えた機構部品 names の知らせ
pub fn dropped_mechs(names: &[String]) -> String {
    trf(
        "Mechanical parts placed on it were removed too: {} (Ctrl+Z to undo)",
        &[&names.join(", ")],
    )
}

/// 無くなった群と、一緒に消えた置き方・状態の値 groups の知らせ
pub fn lost_groups(groups: &[(String, String)]) -> String {
    let of = |(g, what): &(String, String)| format!("{g} ({what})");
    let l: Vec<String> = groups.iter().map(of).collect();
    trf(
        "Groups removed with their settings: {} (Ctrl+Z to undo)",
        &[&l.join(", ")],
    )
}

/// BS の分岐をやめたときに一緒に消えた、ほかの口の先の要素 ids の知らせ
pub fn lost_elems(ids: &[String]) -> String {
    trf(
        "Elements beyond the other ports were removed: {} (Ctrl+Z to undo)",
        &[&ids.join(", ")],
    )
}

impl Sets {
    /// 書き換えるために借りる
    pub fn muts(&mut self) -> SetMuts<'_> {
        SetMuts {
            opt: &mut self.opt,
            swap: &mut self.swap,
            zoom: &mut self.zoom,
            tol: &mut self.tol,
            thermal: &mut self.thermal,
        }
    }

    pub fn view(&self) -> SetsRef<'_> {
        SetsRef {
            opt: &self.opt,
            swap: &self.swap,
            zoom: &self.zoom,
            tol: &self.tol,
            thermal: &self.thermal,
        }
    }

    /// プロジェクトの `design` から（読めない種類は既定のまま）
    pub fn of_design(design: &Value) -> Sets {
        let mut s = Sets::default();
        for k in KINDS {
            if let Some(v) = design.get(k.name()) {
                let _ = s.load(k, v);
            }
        }
        s
    }

    /// 種類 k の設定を、保存した形 v（[`SetsRef::params`]。ズームは画面の持つ形）から読む。読めなければ何も変えない
    pub fn load(&mut self, k: RunKind, v: &Value) -> Result<(), String> {
        match k {
            RunKind::Optimize => self.opt.set_params(v),
            RunKind::Swap => self.swap.set_spec(v),
            RunKind::Tolerance => self.tol.set_spec(v),
            RunKind::Zoom => read(v).map(|z| self.zoom = z),
            RunKind::Thermal => self.thermal.set_params(v),
            RunKind::Nsc | RunKind::Pst | RunKind::Ghost | RunKind::Script => Ok(()),
        }
    }

    /// 種類 k の設定を書いたままの字で写した物（履歴に残し、[`Sets::put_back`] で戻す）
    pub fn copy(&self, k: RunKind) -> Value {
        match k {
            RunKind::Optimize => serde_json::to_value(&self.opt),
            RunKind::Swap => serde_json::to_value(&self.swap),
            RunKind::Tolerance => serde_json::to_value(&self.tol),
            RunKind::Zoom => serde_json::to_value(&self.zoom),
            RunKind::Thermal => serde_json::to_value(&self.thermal),
            RunKind::Nsc | RunKind::Pst | RunKind::Ghost | RunKind::Script => return Value::Null,
        }
        .unwrap_or_default()
    }

    /// 写した物 v（[`Sets::copy`]）に戻す
    pub fn put_back(&mut self, k: RunKind, v: &Value) -> Result<(), String> {
        match k {
            RunKind::Optimize => read(v).map(|x| self.opt = x),
            RunKind::Swap => read(v).map(|x| self.swap = x),
            RunKind::Tolerance => read(v).map(|x| self.tol = x),
            RunKind::Zoom => read(v).map(|x| self.zoom = x),
            RunKind::Thermal => read(v).map(|x| self.thermal = x),
            RunKind::Nsc | RunKind::Pst | RunKind::Ghost | RunKind::Script => Ok(()),
        }
    }
}

fn read<T: DeserializeOwned>(v: &Value) -> Result<T, String> {
    T::deserialize(v).map_err(|e| e.to_string())
}
