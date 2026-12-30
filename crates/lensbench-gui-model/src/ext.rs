//! 拡張の解析と検出器の見せ方: exe に組み込んだ拡張が足す解析を一覧・設定の欄に、検出器をシステムの設定に載せる。
//! 計算は解析の登録簿に足した拡張の解析で、図はその解析が作る図の記述を描く。
//!
//! 表は拡張の表（`lensbench_core::ext::Ext`）の欄 [`GuiExt`]。足す口は `lensbench_gui_run::ext::GuiExtensions`
//! （計算の登録と同じ `lensbench_engine::Extensions` に足す）。

use std::collections::BTreeMap;

use lensbench_docedit::conditions::{Conds, Takes};
use lensbench_gui_base::analyses::{self, ANALYSES};
use lensbench_gui_base::argform::{nest, to_map, ArgSpec};
use lensbench_gui_base::i18n::{tr, trf};
use serde_json::Value;

/// 拡張の解析（[`Analysis::new`] から作る）
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct Analysis {
    /// CLI のサブコマンドの名前（serve の analyze の cmd）
    pub cmd: &'static str,
    /// 一覧の表示名（英語。日本語は `GuiExtensions::gui_translations` で足す）
    pub label: &'static str,
    /// 視野・波長を選べるか（解析が `--field`・`--wave` を受けるか）
    pub select: bool,
    /// 途中の面に置いた像面で計算できるか（解析の `at_image` と同じ）
    pub at_image: bool,
    /// 設定のオブジェクトの欄（センサの設定など）
    pub object: Option<ObjectArg>,
}

/// 設定のオブジェクトの欄: 項目（入れ子を「.」でつないだ名前）を欄に並べ、値は入れ子の JSON にして引数 `arg`
/// （解析の設定の JSON のオブジェクトの項目）に渡す。JSON のファイルに保存・読込できる（[`ObjectArg::new`] から作る）
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct ObjectArg {
    /// 引数の名前（解析の引数の欄からは除く。ファイルで受ける `<arg>_file` の引数も除く）
    pub arg: &'static str,
    /// 欄の見出し
    pub title: &'static str,
    /// 欄の下の説明
    pub note: &'static str,
    /// 項目（`lensbench_engine::params::param_json` と同じ形の JSON の並び）
    pub specs: fn() -> Vec<Value>,
    /// 項目を選んだプラグインの設定から作るときの、プラグインの名前を受ける解析の引数（[`ObjectArg::specs_from`]）
    pub specs_from: Option<&'static str>,
    /// 項目の組（名前の頭, 見出し）。並べた順に、頭が合う項目を組に入れる（どれにも合わない項目は最後の組の後に）
    pub groups: &'static [(&'static str, &'static str)],
    /// 保存するファイルの既定の名前
    pub file_name: &'static str,
}

impl Analysis {
    /// 解析 cmd（CLI のサブコマンド・serve の analyze の cmd）を一覧に label で出す。視野・波長は選べない、図なし
    pub fn new(cmd: &'static str, label: &'static str) -> Self {
        Analysis {
            cmd,
            label,
            select: false,
            at_image: false,
            object: None,
        }
    }
    /// 視野・波長を選べる（解析が `--field`・`--wave` を受ける）
    pub fn select(mut self, yes: bool) -> Self {
        self.select = yes;
        self
    }
    /// 途中の面に置いた像面で計算できる（解析の `at_image` が真）
    pub fn at_image(mut self, yes: bool) -> Self {
        self.at_image = yes;
        self
    }
    /// 設定のオブジェクトの欄
    pub fn object(mut self, o: ObjectArg) -> Self {
        self.object = Some(o);
        self
    }
}

impl ObjectArg {
    /// 引数 arg（解析の引数の欄から除く）の欄を見出し title で。項目は specs が返す
    /// （`lensbench_engine::params::param_json` と同じ形の JSON の並び）
    pub fn new(arg: &'static str, title: &'static str, specs: fn() -> Vec<Value>) -> Self {
        ObjectArg {
            arg,
            title,
            note: "",
            specs,
            specs_from: None,
            groups: &[],
            file_name: "settings.json",
        }
    }
    /// 欄の下の説明
    pub fn note(mut self, note: &'static str) -> Self {
        self.note = note;
        self
    }
    /// 項目の組（名前の頭, 見出し）。並べた順に、頭が合う項目を組に入れる
    pub fn groups(mut self, groups: &'static [(&'static str, &'static str)]) -> Self {
        self.groups = groups;
        self
    }
    /// 保存するファイルの既定の名前
    pub fn file_name(mut self, name: &'static str) -> Self {
        self.file_name = name;
        self
    }
    /// 項目を、解析の引数 arg（値がプラグインの名前）で選んだプラグインの設定の項目にする。引数が空なら解析の
    /// 既定値のプラグイン、プラグインが無ければ new に渡した specs。欄の見出しにはプラグインの名前を添える
    pub fn specs_from(mut self, arg: &'static str) -> Self {
        self.specs_from = Some(arg);
        self
    }
    /// 選んだプラグインの名前（specs_from のときだけ）。`args` は解析の引数の一覧、`given` は引数の欄に書いた字
    pub fn chosen_plugin(
        &self,
        args: &[ArgSpec],
        given: impl Fn(&str) -> Option<String>,
    ) -> Option<String> {
        let from = self.specs_from?;
        let v = match given(from).map(|s| s.trim().to_string()) {
            Some(v) if !v.is_empty() => v,
            _ => args.iter().find(|s| s.name == from)?.default_text(),
        };
        (!v.is_empty()).then_some(v)
    }

    /// 欄の項目。specs_from なら、選んだプラグイン `chosen` の設定の項目（`plugin` が返す。無いプラグインなら new に
    /// 渡した specs）
    pub fn fields(
        &self,
        chosen: Option<&str>,
        plugin: impl Fn(&str) -> Option<Vec<Value>>,
    ) -> Vec<ArgSpec> {
        let chosen = chosen.filter(|_| self.specs_from.is_some());
        let v = chosen.and_then(plugin).unwrap_or_else(self.specs);
        ArgSpec::parse_list(&Value::Array(v))
    }

    /// 解析の引数の欄から除く引数か（オブジェクトそのものと、ファイルで受ける `<arg>_file`）
    pub fn covers(&self, name: &str) -> bool {
        name == self.arg || name.strip_suffix("_file") == Some(self.arg)
    }

    /// 項目 `fields` を組に分ける: 見出しと項目の番号。どの組にも合わない項目は最後に、見出しなし（空）で。
    /// 項目の無い組は出さない
    pub fn grouped(&self, fields: &[ArgSpec]) -> Vec<(&'static str, Vec<usize>)> {
        let mut rest: Vec<usize> = (0..fields.len()).collect();
        let mut out = Vec::new();
        for (prefix, title) in self.groups {
            let (g, r) = rest
                .into_iter()
                .partition(|&k| fields[k].name.starts_with(prefix));
            out.push((*title, g));
            rest = r;
        }
        out.push(("", rest));
        out.retain(|g: &(_, Vec<usize>)| !g.1.is_empty());
        out
    }
}

/// 欄 `fields` の字（項目の名前 → 欄に書いた字、空の欄は省く）から、引数・ブロックに渡す入れ子の JSON。
/// `defaults` が真なら、書いていない項目も既定値で埋める
pub fn object_json(
    fields: &[ArgSpec],
    vals: &BTreeMap<String, String>,
    defaults: bool,
) -> Result<Value, String> {
    let mut all = BTreeMap::new();
    if defaults {
        all.extend(fields.iter().map(|s| (s.name.clone(), s.default_text())));
        all.retain(|_, t| !t.is_empty());
    }
    all.extend(vals.iter().map(|(k, v)| (k.clone(), v.clone())));
    Ok(nest(&to_map(fields, &all)?))
}

/// GUI の見せ方の表（拡張の表 `lensbench_core::ext::Ext` の欄）
#[derive(Clone, Default)]
pub struct GuiExt {
    analyses: Vec<Analysis>,
    detectors: Vec<Detector>,
}

impl GuiExt {
    /// 解析を足す（同じ cmd は置き換える）
    pub fn add_analysis(&mut self, a: Analysis) {
        self.analyses.retain(|x| x.cmd != a.cmd);
        self.analyses.push(a);
    }

    /// 検出器を足す（同じ kind は置き換える）
    pub fn add_detector(&mut self, d: Detector) {
        self.detectors.retain(|x| x.kind != d.kind);
        self.detectors.push(d);
    }
}

/// 表 e に cmd の解析の見せ方があるか（拡張の検査用）
pub fn has_analysis(e: &lensbench_core::ext::Ext, cmd: &str) -> bool {
    e.slot::<GuiExt>()
        .is_some_and(|t| t.analyses.iter().any(|a| a.cmd == cmd))
}

/// 表 e に kind の検出器の欄があるか（拡張の検査用）
pub fn has_detector(e: &lensbench_core::ext::Ext, kind: &str) -> bool {
    e.slot::<GuiExt>()
        .is_some_and(|t| t.detectors.iter().any(|d| d.kind == kind))
}

fn table() -> Option<GuiExt> {
    lensbench_core::ext::current().slot::<GuiExt>().cloned()
}

/// 表を写さずに f で読む（毎フレーム引く `get`・`detector` 用）
fn with_table<R>(f: impl FnOnce(&GuiExt) -> Option<R>) -> Option<R> {
    lensbench_core::ext::current().slot::<GuiExt>().and_then(f)
}

/// 拡張の検出器（組合せの最後に置く検出器のブロック、`lensbench_project::detectors` に登録した種類）の欄
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct Detector {
    /// ブロックの `"type"`
    pub kind: &'static str,
    /// 欄の項目（ブロックの項目。値は入れ子の JSON にしてブロックに入れる）
    pub object: ObjectArg,
}

impl Detector {
    /// ブロックの `"type"` が kind の検出器の欄
    pub fn new(kind: &'static str, object: ObjectArg) -> Self {
        Detector { kind, object }
    }
    /// 欄の項目
    pub fn fields(&self) -> Vec<ArgSpec> {
        self.object.fields(None, |_| None)
    }
}

/// 組み込みの検出器 `camera`（光量の通し計算のセンサ。プロジェクトの camera のブロック）の欄
fn camera() -> Detector {
    Detector::new(
        lensbench_project::light::CAMERA,
        ObjectArg::new("", "Camera", crate::sys_fields::camera_specs)
            .note("Sensor of the power budget. It starts with placeholder values (5 µm, 1000 × 1000, QE 1): set those of your camera. The quantum efficiency is a number or a table [[wavelength µm, QE], …]. Give the exposure time or the exposure target, not both")
            .groups(CAMERA_GROUPS)
            .file_name("camera.json"),
    )
}

/// カメラの欄の組
const CAMERA_GROUPS: &[(&str, &str)] = &[("sensor.", "Sensor"), ("exposure", "Exposure")];

/// 検出器の欄（組み込みのカメラと、拡張が足した順）
pub fn detectors() -> Vec<Detector> {
    let mut v = vec![camera()];
    v.extend(table().map(|t| t.detectors).unwrap_or_default());
    v
}

/// 検出器の種類 kind がセンサ（`sensor.` の欄。カタログのカメラを参照できる）を持つか
pub fn takes_sensor(kind: &str) -> bool {
    detector(kind).is_some_and(|d| {
        let mut f = d.fields().into_iter();
        f.any(|s| s.name.starts_with("sensor."))
    })
}

/// kind の検出器
pub fn detector(kind: &str) -> Option<Detector> {
    if kind == lensbench_project::light::CAMERA {
        return Some(camera());
    }
    with_table(|t| t.detectors.iter().find(|d| d.kind == kind).copied())
}

/// cmd の拡張の解析
pub fn get(cmd: &str) -> Option<Analysis> {
    with_table(|t| t.analyses.iter().find(|a| a.cmd == cmd).copied())
}

/// 解析の一覧（同梱の [`ANALYSES`] と、拡張が足した順）: (cmd, 表示名（英語）, 視野・波長を選べるか)
pub fn analyses() -> Vec<(&'static str, &'static str, bool)> {
    let mut v = ANALYSES.to_vec();
    let more = table().map(|t| t.analyses).unwrap_or_default();
    v.extend(more.iter().map(|a| (a.cmd, a.label, a.select)));
    v
}

/// [`analyses`] の (cmd, 表示名)
pub fn analysis_names() -> Vec<(&'static str, &'static str)> {
    analyses().into_iter().map(|a| (a.0, a.1)).collect()
}

/// cmd の解析（同梱、無ければ拡張）。一覧を作らずに引く（タブの名前などで毎フレーム呼ぶ）
pub fn find_analysis(cmd: &str) -> Option<(&'static str, &'static str, bool)> {
    analyses::find(cmd).or_else(|| get(cmd).map(|a| (a.cmd, a.label, a.select)))
}

/// 解析の表示名（今の言語。無い解析は cmd のまま）
pub fn analysis_label(cmd: &str) -> String {
    find_analysis(cmd).map_or(cmd, |a| tr(a.1)).to_string()
}

/// 視野・波長を選べる解析か
pub fn takes_sel(cmd: &str) -> bool {
    find_analysis(cmd).is_some_and(|a| a.2)
}

/// 解析 cmd が条件の帯のどれを受けるか
pub fn takes(cmd: &str) -> Takes {
    Takes {
        sel: takes_sel(cmd),
        image: analyses::at_image(cmd) || get(cmd).is_some_and(|a| a.at_image),
    }
}

/// 条件の短い字（カードの頭・印刷の見出し）。解析 takes が受ける物だけ
pub fn cond_text(c: &Conds, takes: Takes) -> String {
    let mut out = Vec::new();
    if takes.sel {
        out.push(match c.field {
            0 => tr("All fields").to_owned(),
            n => trf("Field {}", &[&n]),
        });
        out.push(match c.wave {
            0 => tr("Polychromatic").to_owned(),
            n => trf("Wave {}", &[&n]),
        });
    }
    if takes.image {
        // 受けるだけで像面のままなら、視野・波長があれば略す
        match &c.image {
            Some(a) => out.push(image_text(a)),
            None if !takes.sel => out.push(tr("Image surface").to_owned()),
            None => {}
        }
    }
    out.join(" · ")
}

/// 途中の面に置いた像面の短い字
pub fn image_text(a: &lensbench_core::system::ImageAt) -> String {
    let t = a.text(tr("focus"), tr("afocal"));
    format!("@ {t}")
}
