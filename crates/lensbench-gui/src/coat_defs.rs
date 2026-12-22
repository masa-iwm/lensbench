//! 膜（フィルタ）の定義: プロジェクトの `coatings`（名前 → フィルタの透過特性、[`CoatSpec`]）を欄で書き、
//! 透過の曲線（0°・45°）を図で見せる（表のエリアのタブ「定義」の中身、`app/definitions_ui.rs`）。面・鏡・BS の膜の欄にその名前を書いて使う。

use std::collections::BTreeMap;

use egui::{RichText, Ui};
use egui_plot::{Legend, Line, LineStyle, Plot};
use lensbench_project::filter::{CoatSpec, Ideal};

use lensbench_gui_base::i18n::{n_, tr, trf};
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::fields;

#[path = "coat_curve.rs"]
mod curve;

/// 種類の名前（serde の type）と表示名
const KINDS: &[(&str, &str)] = &[
    ("longpass", n_("Longpass")),
    ("shortpass", n_("Shortpass")),
    ("bandpass", n_("Bandpass")),
    ("notch", n_("Notch")),
    ("nd", "ND"),
    ("curve", n_("Transmission per wavelength")),
    ("table", n_("Table (per angle and wavelength)")),
];

/// 表示名の表（翻訳の検査用）
#[cfg(test)]
pub(crate) const LABELS: [&str; 7] = [
    n_("Longpass"),
    n_("Shortpass"),
    n_("Bandpass"),
    n_("Notch"),
    "ND",
    n_("Transmission per wavelength"),
    n_("Table (per angle and wavelength)"),
];

fn ideal() -> Ideal {
    Ideal {
        t: 0.95,
        od: 4.0,
        width_nm: None,
        neff: 2.0,
        absorptive: false,
    }
}

/// 種類の表示名
pub(crate) fn kind_label(s: &CoatSpec) -> &'static str {
    let k = kind_of(s);
    tr(KINDS.iter().find(|x| x.0 == k).map_or(k, |x| x.1))
}

fn kind_of(s: &CoatSpec) -> &'static str {
    match s {
        CoatSpec::Longpass { .. } => "longpass",
        CoatSpec::Shortpass { .. } => "shortpass",
        CoatSpec::Bandpass { .. } => "bandpass",
        CoatSpec::Notch { .. } => "notch",
        CoatSpec::Nd { .. } => "nd",
        CoatSpec::Curve { .. } => "curve",
        CoatSpec::Table { .. } => "table",
    }
}

/// 種類を変えた膜（近い値を引き継ぐ）
fn with_kind(s: &CoatSpec, k: &str) -> CoatSpec {
    let (edge, center, fwhm, id) = match s {
        CoatSpec::Longpass { edge_nm, ideal } | CoatSpec::Shortpass { edge_nm, ideal } => {
            (*edge_nm, *edge_nm, 0.1 * edge_nm, ideal.clone())
        }
        CoatSpec::Bandpass {
            center_nm,
            fwhm_nm,
            ideal,
        }
        | CoatSpec::Notch {
            center_nm,
            fwhm_nm,
            ideal,
        } => (*center_nm, *center_nm, *fwhm_nm, ideal.clone()),
        _ => (550.0, 550.0, 40.0, ideal()),
    };
    match k {
        "longpass" => CoatSpec::Longpass {
            edge_nm: edge,
            ideal: id,
        },
        "shortpass" => CoatSpec::Shortpass {
            edge_nm: edge,
            ideal: id,
        },
        "bandpass" => CoatSpec::Bandpass {
            center_nm: center,
            fwhm_nm: fwhm,
            ideal: id,
        },
        "notch" => CoatSpec::Notch {
            center_nm: center,
            fwhm_nm: fwhm,
            ideal: id,
        },
        "nd" => CoatSpec::Nd {
            od: 1.0,
            absorptive: true,
        },
        "curve" => CoatSpec::Curve {
            wavelengths_nm: vec![400.0, 700.0],
            t: vec![0.9, 0.9],
            r: Vec::new(),
        },
        _ => CoatSpec::Table {
            rows: vec![[0.0, 0.55, 0.05, 0.05, 0.95, 0.95]],
            phase: Vec::new(),
        },
    }
}

/// 系で使える表の膜の 1 つ（serve の coatings の `tables`）
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SysTable {
    pub(crate) coat: String,
    /// 由来（`system` は系に書いた表、ほかは膜ファイルの名前）
    pub(crate) origin: String,
    /// 行 [入射角 deg, 波長 µm, Rs, Rp, Ts, Tp]
    pub(crate) rows: Vec<[f64; 6]>,
    /// 行ごとの位相 [rs, rp, ts, tp]（deg。位相の無い表は空）
    pub(crate) phase: Vec<[f64; 4]>,
}

/// 「システムの表から写す」の一覧。開くたびに系から読み直す
#[derive(Debug, Default)]
pub(crate) struct SysTables {
    pub(crate) open: bool,
    /// 系から一覧を読む（App が serve の coatings に `table_rows` を付けて頼む）
    pub(crate) want: bool,
    /// 読んだ一覧（None は読込中）か、読めなかった訳
    pub(crate) list: Option<Result<Vec<SysTable>, String>>,
    /// タブ「定義」を開く（システムの設定のボタン）
    pub(crate) show: bool,
    /// 系の設定の「光源から」（波長と重み）
    pub(crate) waves: crate::sysset::SourceWaves,
}

impl SysTables {
    /// serve の coatings の `tables` を受け取る
    pub(crate) fn took(&mut self, v: &serde_json::Value) {
        let list = v
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| {
                Some(SysTable {
                    coat: t["coat"].as_str()?.to_string(),
                    origin: t["origin"].as_str().unwrap_or_default().to_string(),
                    rows: serde_json::from_value(t["rows"].clone()).ok()?,
                    phase: serde_json::from_value(t["phase"].clone()).unwrap_or_default(),
                })
            })
            .collect();
        self.list = Some(Ok(list));
    }

    /// 読めなかった（開いて待っているときだけ）
    pub(crate) fn failed(&mut self, e: &str) {
        if self.open && self.list.is_none() {
            self.list = Some(Err(e.to_string()));
        }
    }

    /// 一覧の欄。「写す」を押した表を out に（同じ名前の定義は置き換わる）
    pub(crate) fn ui(
        &self,
        ui: &mut Ui,
        coatings: &BTreeMap<String, CoatSpec>,
        out: &mut Option<(String, CoatSpec)>,
    ) {
        let weak = theme::weak_text(ui.visuals());
        let l = match &self.list {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(tr("Reading the system")).color(weak));
                });
                return;
            }
            Some(Err(e)) => {
                ui.colored_label(theme::error(ui.visuals()), lensbench_core::i18n::tr(e));
                return;
            }
            Some(Ok(l)) => l,
        };
        if l.is_empty() {
            ui.label(RichText::new(tr("The system has no table coatings")).color(weak));
        }
        for t in l {
            ui.horizontal_wrapped(|ui| {
                // 位相も写す（表の欄で行の数を変えると位相は外れる）
                let same = coatings.get(&t.coat).is_some_and(
                    |c| matches!(c, CoatSpec::Table { rows, phase } if *rows == t.rows && *phase == t.phase),
                );
                let label = if same {
                    tr("Copied")
                } else if coatings.contains_key(&t.coat) {
                    tr("Overwrite")
                } else {
                    tr("Copy")
                };
                let b = egui::Button::new(label).small();
                if ui.add_enabled(!same, b).clicked() {
                    let (rows, phase) = (t.rows.clone(), t.phase.clone());
                    *out = Some((t.coat.clone(), CoatSpec::Table { rows, phase }));
                }
                let origin = match t.origin.as_str() {
                    "system" => tr("system settings"),
                    o => o,
                };
                ui.label(&t.coat);
                let n = trf("{} ({} rows)", &[&origin, &t.rows.len()]);
                ui.label(RichText::new(n).small().color(weak));
            });
        }
    }
}

/// 新しいコーティング（ロングパス）を空いた名前で足し、名前を返す
pub(crate) fn add(coatings: &mut BTreeMap<String, CoatSpec>) -> String {
    let mut k = 1;
    while coatings.contains_key(&format!("FILTER{k}")) {
        k += 1;
    }
    let name = format!("FILTER{k}");
    let spec = CoatSpec::Longpass {
        edge_nm: 550.0,
        ideal: ideal(),
    };
    coatings.insert(name.clone(), spec);
    name
}

/// 1 つの定義への操作（値のほか）
pub(crate) enum Act {
    Rename(String),
    Remove,
}

/// 1 つの定義の欄: 名前・種類・値と、透過の曲線（幅があれば右に並べる）
pub(crate) fn detail(
    ui: &mut Ui,
    name: &str,
    spec: &mut CoatSpec,
    all: &BTreeMap<String, CoatSpec>,
) -> Option<Act> {
    /// 値の欄の幅と、曲線を右に並べる幅
    const FIELDS: f32 = 270.0;
    const WIDE: f32 = 480.0;
    let id = egui::Id::unique(("coat-def", name));
    let mut act = None;
    let mut left = |ui: &mut Ui, spec: &mut CoatSpec| {
        act = name_row(ui, id, name, all);
        let k = kind_of(spec);
        let mut k2 = k;
        fields::row(ui, tr("Type"), |ui, _| {
            egui::ComboBox::from_id_salt(id.with("kind"))
                .selected_text(kind_label(spec))
                .show_ui(ui, |ui| {
                    for (key, label) in KINDS {
                        ui.selectable_value(&mut k2, key, tr(label));
                    }
                })
                .response
                .accessible_name(tr("Type"));
        });
        if k2 != k {
            *spec = with_kind(spec, k2);
        }
        spec_fields(ui, id, spec);
    };
    if ui.available_width() >= WIDE {
        let h = ui.clip_rect().height().clamp(140.0, 260.0) - 16.0;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(FIELDS);
                left(ui, spec);
            });
            ui.vertical(|ui| curve_plot(ui, id.with("plot"), spec, h));
        });
    } else {
        left(ui, spec);
        curve_plot(ui, id.with("plot"), spec, 140.0);
    }
    act
}

/// 名前の行（打ち終わったら変える）と、消すボタン
fn name_row(
    ui: &mut Ui,
    id: egui::Id,
    name: &str,
    all: &BTreeMap<String, CoatSpec>,
) -> Option<Act> {
    let id = id.with("name");
    let mut n = ui
        .data(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| name.to_string());
    let (done, remove) = fields::row(ui, tr("Coating name"), |ui, lbl| {
        let r = ui
            .add(egui::TextEdit::singleline(&mut n).id(id).desired_width(100.0))
            .labelled_by(lbl)
            .on_hover_text(tr(
                "Use it by writing the name in the coating field of a mirror or BS, or the coating of a surface in the surface table. Takes precedence over the same name in coating files and user catalogs",
            ));
        let b = ui
            .small_button("✖")
            .accessible_name(tr("Delete this coating"));
        let b = b.on_hover_text(tr("Delete this coating"));
        (!r.has_focus(), b.clicked())
    });
    let to = n.trim().to_string();
    let taken = to != name && all.contains_key(&to);
    if taken {
        ui.colored_label(
            theme::error(ui.visuals()),
            trf("Two or more coatings are named {}", &[&to]),
        );
    }
    if done {
        ui.data_mut(|d| d.remove::<String>(id));
    } else {
        ui.data_mut(|d| d.insert_temp(id, n));
    }
    if remove {
        return Some(Act::Remove);
    }
    (done && !taken && !to.is_empty() && to != name).then_some(Act::Rename(to))
}

/// 実測表・モデルのファイル（プロジェクトの `coating_tables`、後のものが勝つ）: 足す・外す
pub(crate) fn table_files(ui: &mut Ui, s: &mut Vec<String>) {
    ui.label(
        RichText::new(tr(
            "Coating tables and models (LBCT, LBCM) with amplitudes and phases per angle and wavelength, used by polarization traces. Later files win",
        ))
        .small()
        .color(theme::weak_text(ui.visuals())),
    );
    let mut drop = None;
    for (k, p) in s.iter().enumerate() {
        ui.horizontal(|ui| {
            let b = ui
                .small_button("✖")
                .accessible_name(tr("Remove the file"))
                .on_hover_text(tr("Remove the file"));
            if b.clicked() {
                drop = Some(k);
            }
            ui.label(p);
        });
    }
    if let Some(k) = drop {
        s.remove(k);
    }
    let start = ui.button(tr("+ Add a file…")).clicked();
    if let Some(p) = crate::files::open("sysset-coat-table", start, || {
        crate::files::FileDialog::new().add_filter(
            tr("Coating table or model"),
            &["lbct", "ctab", "lbcm", "lbcb"],
        )
    }) {
        let p = p.display().to_string();
        if !s.contains(&p) {
            s.push(p);
        }
    }
}

fn num(ui: &mut Ui, label: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>) {
    fields::row(ui, label, |ui, lbl| {
        let n = lensbench_gui_kit::widgets::Num::new(v);
        ui.add(n.range(range).max_decimals(6)).labelled_by(lbl)
    });
}

fn ideal_fields(ui: &mut Ui, i: &mut Ideal) {
    num(ui, tr("In-band transmission"), &mut i.t, 0.0..=1.0);
    num(ui, tr("Out-of-band OD"), &mut i.od, 0.0..=12.0);
    let mut auto = i.width_nm.is_none();
    if fields::check(ui, &mut auto, tr("Automatic edge width"))
        .on_hover_text(tr(
            "Width from 10 % to 90 % transmission. Automatic is 1 % of the edge wavelength, or 10 % of the FWHM for band filters",
        ))
        .changed()
    {
        i.width_nm = if auto { None } else { Some(5.0) };
    }
    if let Some(w) = &mut i.width_nm {
        num(ui, tr("Edge width [nm]"), w, 0.01..=1000.0);
    }
    num(ui, tr("Effective index"), &mut i.neff, 1.0..=5.0);
    fields::check(ui, &mut i.absorptive, tr("Absorptive (no reflection)"));
}

fn spec_fields(ui: &mut Ui, id: egui::Id, spec: &mut CoatSpec) {
    match spec {
        CoatSpec::Longpass { edge_nm, ideal } | CoatSpec::Shortpass { edge_nm, ideal } => {
            num(ui, tr("Edge [nm]"), edge_nm, 1.0..=5000.0);
            ideal_fields(ui, ideal);
        }
        CoatSpec::Bandpass {
            center_nm,
            fwhm_nm,
            ideal,
        }
        | CoatSpec::Notch {
            center_nm,
            fwhm_nm,
            ideal,
        } => {
            num(ui, tr("Center [nm]"), center_nm, 1.0..=5000.0);
            num(ui, tr("FWHM [nm]"), fwhm_nm, 0.01..=5000.0);
            ideal_fields(ui, ideal);
        }
        CoatSpec::Nd { od, absorptive } => {
            num(ui, "OD", od, 0.0..=12.0);
            fields::check(ui, absorptive, tr("Absorptive (no reflection)"));
        }
        CoatSpec::Curve {
            wavelengths_nm,
            t,
            r,
        } => {
            // 行: 波長 [nm]・透過・反射（反射を使わなければ空）
            let use_r = !r.is_empty();
            let mut sh = curve::CurveSheet {
                l: &mut *wavelengths_nm,
                t: &mut *t,
                r: &mut *r,
            };
            lensbench_gui_kit::widgets::sheet::show_temp(ui, id.with("curve"), &mut sh);
            ui.horizontal(|ui| {
                let mut ur = use_r;
                if ui
                    .checkbox(&mut ur, tr("Also give reflection"))
                    .on_hover_text(tr("Without it, reflection is 0 (absorptive)"))
                    .changed()
                {
                    *r = if ur {
                        t.iter().map(|x| (1.0 - x).max(0.0)).collect()
                    } else {
                        Vec::new()
                    };
                }
            });
        }
        CoatSpec::Table { rows, phase } => {
            // 表は JSON の行で（[入射角 deg, 波長 µm, Rs, Rp, Ts, Tp]）
            let key = id.with("table_text");
            let mut txt: String = ui.ctx().data(|d| d.get_temp(key)).unwrap_or_else(|| {
                rows.iter()
                    .map(|r| serde_json::to_string(r).unwrap_or_default())
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            let lbl = ui.label(
                RichText::new(tr(
                    "One row per line: [incidence angle deg, wavelength µm, Rs, Rp, Ts, Tp] (e.g. a vendor table)",
                ))
                .small(),
            );
            let r = ui
                .add(
                    egui::TextEdit::multiline(&mut txt)
                        .code_editor()
                        .desired_rows(4)
                        .desired_width(f32::INFINITY),
                )
                .labelled_by(lbl.id);
            let parsed: Result<Vec<[f64; 6]>, String> = txt
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| {
                    serde_json::from_str::<[f64; 6]>(l.trim().trim_end_matches(','))
                        .map_err(|e| format!("{l}: {e}"))
                })
                .collect();
            match parsed {
                Ok(v) if !v.is_empty() => {
                    if r.changed() {
                        // 行の数が変われば位相（行ごと）は合わないので外す
                        if phase.len() != v.len() {
                            phase.clear();
                        }
                        *rows = v;
                    }
                }
                Ok(_) => {
                    ui.colored_label(ui.visuals().warn_fg_color, tr("No rows"));
                }
                Err(e) => {
                    ui.colored_label(ui.visuals().error_fg_color, lensbench_core::i18n::tr(&e));
                }
            }
            if r.has_focus() {
                ui.ctx().data_mut(|d| d.insert_temp(key, txt));
            } else {
                ui.ctx().data_mut(|d| d.remove::<String>(key));
            }
        }
    }
}

/// 透過の曲線を描く範囲 [nm]。理想フィルタは 45° でエッジが短波長側へずれた所も入れる
fn view_range(spec: &CoatSpec) -> (f64, f64) {
    // 45° のエッジの位置の比 √(1 − (sin45° / neff)²)
    let shift = |i: &Ideal| (1.0 - 0.5 / (i.neff * i.neff)).max(0.0).sqrt();
    match spec {
        CoatSpec::Longpass { edge_nm, ideal } | CoatSpec::Shortpass { edge_nm, ideal } => {
            (edge_nm * 0.9 * shift(ideal), edge_nm * 1.1)
        }
        CoatSpec::Bandpass {
            center_nm,
            fwhm_nm,
            ideal,
        }
        | CoatSpec::Notch {
            center_nm,
            fwhm_nm,
            ideal,
        } => (
            (center_nm - 3.0 * fwhm_nm) * shift(ideal),
            center_nm + 3.0 * fwhm_nm,
        ),
        CoatSpec::Nd { .. } => (400.0, 700.0),
        CoatSpec::Curve { wavelengths_nm, .. } => (
            wavelengths_nm.first().copied().unwrap_or(400.0),
            wavelengths_nm.last().copied().unwrap_or(700.0),
        ),
        CoatSpec::Table { rows, .. } => {
            let (lo, hi) = rows.iter().fold((f64::MAX, f64::MIN), |(a, b), r| {
                (a.min(r[1] * 1e3), b.max(r[1] * 1e3))
            });
            if lo < hi {
                (lo, hi)
            } else {
                (lo - 50.0, lo + 50.0)
            }
        }
    }
}

/// 入射角 a に近い角の行の、波長 [nm] と透過（Ts・Tp の平均）
fn curve_at(spec: &CoatSpec, a: f64) -> Result<Vec<[f64; 2]>, String> {
    let t = spec.table()?;
    let Some((_, rows)) = t
        .iter()
        .min_by(|x, y| (x.0 - a).abs().total_cmp(&(y.0 - a).abs()))
    else {
        return Ok(Vec::new());
    };
    Ok(rows
        .iter()
        .map(|r| [r[0] * 1e3, 0.5 * (r[3] + r[4])])
        .collect())
}

fn curve_plot(ui: &mut Ui, id: egui::Id, spec: &CoatSpec, height: f32) {
    let p0 = match curve_at(spec, 0.0) {
        Ok(p) => p,
        Err(e) => {
            ui.colored_label(ui.visuals().error_fg_color, lensbench_core::i18n::tr(&e));
            return;
        }
    };
    // 角度で変わる膜（理想フィルタ・表）だけ 45° も
    let tilted = matches!(
        spec,
        CoatSpec::Longpass { .. }
            | CoatSpec::Shortpass { .. }
            | CoatSpec::Bandpass { .. }
            | CoatSpec::Notch { .. }
            | CoatSpec::Table { .. }
    );
    let p45 = if tilted {
        curve_at(spec, 45.0).unwrap_or_default()
    } else {
        Vec::new()
    };
    let (lo, hi) = view_range(spec);
    let clip = |p: Vec<[f64; 2]>| -> Vec<[f64; 2]> {
        let m = (hi - lo) * 0.05;
        p.into_iter()
            .filter(|q| q[0] >= lo - m && q[0] <= hi + m)
            .collect()
    };
    let plot = Plot::new(id)
        .height(height)
        .legend(Legend::default())
        .include_y(0.0)
        .include_y(1.0)
        .include_x(lo)
        .include_x(hi)
        .x_axis_label(tr("Wavelength [nm]"))
        .y_axis_label(tr("Transmission"));
    lensbench_gui_kit::plot_tools::nav(ui, plot, true, |pl| {
        pl.line(Line::new(trf("{}°", &[&0]), clip(p0)).color(theme::series(0)));
        if !p45.is_empty() {
            pl.line(
                Line::new(trf("{}°", &[&45]), clip(p45))
                    .color(theme::series(1))
                    .style(LineStyle::Dashed { length: 6.0 }),
            );
        }
    });
}

/// 膜の欄の補完の候補: 「定義」のタブで定義した膜（defined）の後に、拡張が登録した膜の一覧の膜（同じ名前は 1 つ）
pub(crate) fn candidates<'a>(defined: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut v: Vec<String> = defined.cloned().collect();
    for n in lensbench_core::ext::current().coating_names() {
        if !v.iter().any(|d| d.eq_ignore_ascii_case(&n)) {
            v.push(n);
        }
    }
    v
}

/// 膜の名前の欄（鏡・BS の分ける面）
pub(crate) fn coat_edit(ui: &mut Ui, coat: &mut String, coats: &[String]) {
    // 「定義」のタブで定義した膜と登録した膜を補完の候補に（膜のファイル・モデルの名前も書けるので、候補に無くても印は付けない）
    crate::combo::coat_row(ui, tr("Coating"), coat, coats, tr("no coating"), tr(
        "Name of a coating in a coating file (COATING.DAT, etc.), a coating model, a registered coating catalog, or one defined in the Definitions tab. Empty keeps an ideal mirror or the split ratio",
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_add_registered_coatings() {
        use lensbench_core::usercoating::CoatingSet;
        let mut e = lensbench_core::ext::Ext::default();
        e.add_coating_catalog(
            "T",
            CoatingSet::parse_dat("COAT REG_AR\nM 0.25\nCOAT bp\nM 0.1\n").unwrap(),
        );
        let defined = ["BP".to_string()];
        let v = lensbench_core::ext::with(std::sync::Arc::new(e), || candidates(defined.iter()));
        // 定義した膜が先、同じ名前（大文字小文字は問わない）は 1 つ
        assert_eq!(v, ["BP", "REG_AR"]);
    }

    /// serve の coatings の tables を一覧に。読めなかったのは開いて待っているときだけ出す
    #[test]
    fn system_tables_from_serve() {
        let mut t = SysTables::default();
        t.failed("x");
        assert!(t.list.is_none());
        t.took(&serde_json::json!([
            { "coat": "A", "origin": "system", "rows": [[0, 0.55, 0.1, 0.1, 0.9, 0.9]], "phase": [[0, 180, 0, 0]] },
            { "coat": "B", "rows": "bad" },
        ]));
        let l = t.list.clone().unwrap().unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].phase, [[0.0, 180.0, 0.0, 0.0]]);
        assert_eq!(l[0].rows, [[0.0, 0.55, 0.1, 0.1, 0.9, 0.9]]);
        (t.open, t.list) = (true, None);
        t.failed("no system");
        assert_eq!(t.list, Some(Err("no system".to_string())));
    }

    #[test]
    fn kinds_round_trip_and_curves() {
        let s = CoatSpec::Bandpass {
            center_nm: 550.0,
            fwhm_nm: 20.0,
            ideal: ideal(),
        };
        for (k, _) in KINDS {
            let t = with_kind(&s, k);
            assert_eq!(kind_of(&t), *k);
            assert!(t.table().is_ok(), "{k}");
        }
        // 帯域の中心で透過が高く、外で低い。45° では短波長側へずれる
        let c0 = curve_at(&s, 0.0).unwrap();
        let at = |c: &[[f64; 2]], l: f64| {
            c.iter()
                .min_by(|a, b| (a[0] - l).abs().total_cmp(&(b[0] - l).abs()))
                .unwrap()[1]
        };
        assert!(at(&c0, 550.0) > 0.9);
        assert!(at(&c0, 600.0) < 1e-3);
        let c45 = curve_at(&s, 45.0).unwrap();
        assert!(at(&c45, 550.0) < at(&c0, 550.0));
        let (lo, hi) = view_range(&s);
        assert!(
            (lo - 490.0 * (0.875f64).sqrt()).abs() < 1e-9 && hi == 610.0,
            "{lo} {hi}"
        );
    }

    #[test]
    fn project_coatings_json() {
        let mut m = BTreeMap::new();
        m.insert(
            "LP".to_string(),
            CoatSpec::Longpass {
                edge_nm: 600.0,
                ideal: ideal(),
            },
        );
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(v["LP"]["type"], "longpass");
        assert_eq!(v["LP"]["edge_nm"], 600.0);
    }
}
