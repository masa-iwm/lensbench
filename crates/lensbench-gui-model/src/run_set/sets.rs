//! 文書 1 つの、実行（最適化・差し替え探索・ズーム軌跡・公差・熱の構成）の設定の組: 保存する形（プロジェクトの `design`）と、
//! 種類ごとの計算に渡す JSON・回せない理由。設定を別々に持つ画面は借りて（[`SetsRef`]）、まとめて持つ画面は [`Sets`] で使う

use lensbench_docedit::runs::RunKind;
use lensbench_gui_base::i18n::tr;
use lensbench_project::ZoomSaved;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use super::names::Sys;
use super::opt::OptSet;
use super::swap::SwapSet;
use super::thermal::ThermalSet;
use super::tol::TolSet;
use super::var_names;
use super::zoom::{self, Cand};

/// この組に設定のある種類（解析の種類とスクリプトは入らない）
pub const KINDS: [RunKind; 5] = [
    RunKind::Optimize,
    RunKind::Tolerance,
    RunKind::Swap,
    RunKind::Zoom,
    RunKind::Thermal,
];

/// 変数を文書のブロックの名前で持つ種類（[`SetMuts::block_vars`]）
pub const BLOCK_KINDS: [RunKind; 2] = [RunKind::Optimize, RunKind::Zoom];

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

    /// 種類 k の変数の名前のうち、文書のブロックの名前で持つ物（最適化・ズーム。結果を文書に当てる種類）
    pub fn block_vars(&mut self, k: RunKind) -> Vec<&mut String> {
        match k {
            RunKind::Optimize => self.opt.vars.iter_mut().map(|v| &mut v.name).collect(),
            RunKind::Zoom => self.zoom.vars.iter_mut().map(|v| &mut v.name).collect(),
            _ => Vec::new(),
        }
    }

    /// [`Self::block_vars`] のうち、面の番号で始まる名前（系が組めたら [`Self::to_blocks`] で直す物）
    pub fn numbered(&mut self) -> Vec<String> {
        let number = |n: &&mut String| n.trim_start().starts_with(|c: char| c.is_ascii_digit());
        let mut all = Vec::new();
        for k in BLOCK_KINDS {
            all.extend(
                self.block_vars(k)
                    .into_iter()
                    .filter(number)
                    .map(|n| n.clone()),
            );
        }
        all
    }

    /// [`Self::block_vars`] の面の番号の名前を、今の系 sys のブロックの名前に直す（面の並びが変わっても同じ所を指す）。
    /// 直したか
    pub fn to_blocks(&mut self, sys: &Sys) -> bool {
        let mut done = false;
        for k in BLOCK_KINDS {
            for n in self.block_vars(k) {
                if let Some(b) = var_names::to_block(sys, n) {
                    done |= *n != b;
                    *n = b;
                }
            }
        }
        done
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

    /// 種類 k を回すのに足りない物（あれば理由。書いた字の誤りは [`SetsRef::params`] が返す）
    pub fn lacks(&self, k: RunKind) -> Option<&'static str> {
        match k {
            RunKind::Optimize if !self.opt.has_vars() => Some(tr(
                "Add at least one variable (a name like 4.t in the Variables tab, or pick with […])",
            )),
            RunKind::Swap if !self.swap.has_slots() => Some(tr("Add at least one lens to swap")),
            _ => None,
        }
    }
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
