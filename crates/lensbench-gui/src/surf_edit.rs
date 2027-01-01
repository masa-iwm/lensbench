//! 面の詳細設定: 面の表で選んだ面の、表に無い項目を編集する欄（表の「詳細設定」で出す）。
//!
//! 種類・曲率半径・厚さ・ガラス・膜・半径・コーニック・面タイプのパラメータ・ソルブ・ピックアップ・絞り・無視は
//! 面の表で変える（OpticStudio の Lens Data のように。屈折率のずれ dn・分散の変化 disp・複屈折はガラスのセルの [...]）。
//! ここは表に出ない面タイプの非球面と、
//! 開口（種類と数）・面の前後の傾き偏心（5 つの数と順序）の専用の欄、Zernike の項の表、バイコーニックの断面と XY 多項式の項の表と、面タイプの形のデータ（Grid Sag・Binary 2・
//! Cylinder Fresnel・GRIN・利用者定義の面）を JSON で。
//! 値は serve の `surface_data` で読み、「全項目（JSON）」では面のデータをそのまま書き換えられる。書き換えは [`Act`] で GUI に返す。
//!
//! どの欄を出すかと値の読み書きは [`lensbench_gui_model::surf_fields`]、ここは描きだけ。

use lensbench_gui_base::num::Step;
use std::collections::HashMap;

use egui::{RichText, Ui};
use serde_json::{Map, Value};

use crate::lens_data::Act;
use crate::state_table::mark;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::fields::{check, check_marked, note, row, row_marked, section};
use lensbench_gui_model::surf_fields::{self as sf, figure, After, Bire, TextKind, Tilt};

/// 面の設定の状態
#[derive(Debug, Clone, Default)]
pub(crate) struct Inspector {
    /// 読んだ面と、serve の surface_data の結果。書いた値は、読み直すまで重ねておく（[`Inspector::put`]）
    pub data: Option<(usize, Value)>,
    /// data は前の値（書いた後か、系を組み直した後）で、読み直しがまだ
    old: bool,
    /// 書いたが、まだ系に入っていない値
    put: Map<String, Value>,
    /// 頼んだ面（結果を待っている）
    pub asked: Option<usize>,
    /// 系を組み直したとき、解析より先に頼んだ面（面の表の返事の前。[`Inspector::ask_ahead`]）
    ahead: Option<usize>,
    /// 入力欄の文字（項目ごと。値を読み直したら捨てる）
    bufs: HashMap<String, String>,
    /// 全項目（JSON）の文字
    all: Option<String>,
}

impl Inspector {
    /// 系を組み直した: 値を読み直す。読むまでは前の値で描く（欄が消えると、引いている途中のドラッグが切れる）。same は、
    /// 読んだ面が今も同じ番号の同じ面か（違えば、別の面の値を見せないように捨てる）
    pub(crate) fn stale(&mut self, same: bool) {
        self.asked = self.ahead.take();
        self.old = true;
        if !same {
            self.data = None;
            self.put.clear();
        }
    }

    /// 読み直しを待っているか
    pub(crate) fn is_old(&self) -> bool {
        self.old
    }

    /// 系を組み直した（面の表はこれから届く）: 見せている面が選んだ面 cur のままで、組み直した系の面の数 n に入るなら、
    /// 面の表のすぐ後に読む番号を返す。面の表を待ってから頼むと、先に頼んだ解析が全部終わるまで値が届かない
    pub(crate) fn ask_ahead(&mut self, cur: Option<usize>, n: usize) -> Option<usize> {
        let shown = self.data.as_ref().map(|d| d.0);
        self.ahead = cur.filter(|j| shown == Some(*j) && *j < n);
        self.ahead
    }

    /// 面 j の値を serve に頼むなら true（頼んだ印を付ける）。built は、系が今の文書のものか（組み直す前に読むと、書く前の
    /// 値が返る）
    pub(crate) fn ask(&mut self, j: usize, built: bool) -> bool {
        let read = self.data.as_ref().is_some_and(|d| d.0 == j);
        let go = self.asked != Some(j) && (!read || (self.old && built));
        if go {
            self.asked = Some(j);
        }
        go
    }

    /// 面 j に書く値を、読み直すまで重ねる
    pub(crate) fn put<'a>(
        &mut self,
        j: usize,
        vals: impl IntoIterator<Item = (&'a String, &'a Value)>,
    ) {
        let Some((_, v)) = self.data.as_mut().filter(|d| d.0 == j) else {
            return;
        };
        for (k, x) in vals {
            sf::overlay(&mut v["data"], k, x);
            // 誤差は変えた項目だけが来るので、続けて変えた物も残るよう、重ねた後の全部を持つ
            let x = match k.as_str() {
                figure::KEY => figure::whole(&v["data"]),
                _ => x.clone(),
            };
            self.put.insert(k.clone(), x);
            self.old = true;
            self.all = None;
        }
    }

    /// 頼んだ値 v を受け取る。built は、今の文書の系の値か（書いた値がまだ入っていない系の値なら、書いた値を重ねる）
    pub(crate) fn set(&mut self, j: usize, mut v: Value, built: bool) {
        self.asked = None;
        self.old = !built;
        if built || self.data.as_ref().is_none_or(|d| d.0 != j) {
            self.put.clear();
        }
        for (k, x) in &self.put {
            sf::overlay(&mut v["data"], k, x);
        }
        let now = Some((j, v));
        // 書いた値を読み直しただけなら、打ちかけの字は残す
        if self.data != now {
            self.bufs.clear();
            self.all = None;
            self.data = now;
        }
    }
}

/// 開口の欄（種類と数）。変えたら新しい開口の値。d は面のデータ
fn ap_ui(ui: &mut Ui, dj: usize, d: &Value) -> Option<Value> {
    let mut cur = d["ap"].clone();
    let kind = sf::ap_parts(&cur).0;
    let mut k = kind;
    let mut changed = false;
    let mark = |ui: &mut Ui| mark::face(ui, "aperture");
    row_marked(ui, tr("Aperture type"), "", mark, |ui, _| {
        egui::ComboBox::from_id_salt(("ap_kind", dj))
            .selected_text(sf::ap_kind_label(k))
            .show_ui(ui, |ui| {
                for (name, _, _) in sf::AP_KINDS {
                    ui.selectable_value(&mut k, name, sf::ap_kind_label(name));
                }
            })
            .response
            .accessible_name(tr("Aperture"));
    });
    if k != kind {
        changed = true;
        cur = sf::ap_changed(d, k);
    }
    let vals = sf::ap_parts(&cur).1;
    for key in sf::ap_keys(k) {
        let mut x = vals.get(*key).and_then(Value::as_f64).unwrap_or(0.0);
        if num_row(ui, sf::ap_field_label(key), None, &mut x, "", Step::Digits).changed() {
            cur = sf::ap_with(&cur, key, x);
            changed = true;
        }
    }
    changed.then_some(cur)
}

/// 数の欄 1 行（読み上げの名前 full は、無ければ欄の名前）
fn num_row(
    ui: &mut Ui,
    name: &str,
    full: Option<&str>,
    x: &mut f64,
    unit: &str,
    step: Step,
) -> egui::Response {
    row(ui, name, |ui, _| {
        ui.add(
            lensbench_gui_kit::widgets::Num::new(x)
                .step(step)
                .max_decimals(8)
                .suffix(unit),
        )
        .accessible_name(full.unwrap_or(name))
    })
}

/// 傾き偏心の 5 つの数と順序の欄（salt で区別）。変えたら新しい値
fn tilt_fields(ui: &mut Ui, salt: (&'static str, usize), mut t: Tilt) -> Option<Tilt> {
    let was = t.order;
    let mut changed = false;
    for (i, n) in sf::TILT_NAMES.iter().enumerate() {
        let full = format!("{} {n}", tr(salt.0));
        let unit = if i < 2 { " mm" } else { "°" };
        changed |= num_row(ui, n, Some(&full), &mut t.d[i], unit, Step::Offset).changed();
    }
    row(ui, tr("Tilt order"), |ui, _| {
        let labels = sf::tilt_orders();
        egui::ComboBox::from_id_salt((salt.0, salt.1, "order"))
            .selected_text(labels[usize::from(t.order != 0)])
            .show_ui(ui, |ui| {
                for (o, label) in (0u8..).zip(labels) {
                    ui.selectable_value(&mut t.order, o, label);
                }
            })
            .response
            .accessible_name(format!("{} {}", tr(salt.0), tr("Tilt order")));
    });
    (changed || t.order != was).then_some(t)
}

/// 面の前の傾き偏心の欄（無し・有り）。変えたら新しい before の値（無しは null）
fn before_ui(ui: &mut Ui, dj: usize, d: &Value) -> Option<Value> {
    let cur = sf::before(d);
    let mut on = cur.is_some();
    if check(ui, &mut on, tr("Tilt/decenter before the surface")).changed() {
        return Some(sf::before_value(on.then(Tilt::default)));
    }
    let t = tilt_fields(ui, ("Tilt/decenter before", dj), cur?)?;
    Some(sf::before_value(Some(t)))
}

/// 面の後の傾き偏心の欄（無し・前を戻す・値）。変えたら新しい after の値
fn after_ui(ui: &mut Ui, dj: usize, d: &Value) -> Option<Value> {
    let cur = After::of(d);
    let mut k = cur.index();
    row(ui, tr("After the surface"), |ui, _| {
        for (i, a) in After::ALL.iter().enumerate() {
            ui.selectable_value(&mut k, i, a.label());
        }
    });
    if k != cur.index() {
        return Some(After::ALL[k].value());
    }
    let After::Tilt(t) = cur else {
        return None;
    };
    let t = tilt_fields(ui, ("Tilt/decenter after", dj), t)?;
    Some(After::Tilt(t).value())
}

/// Zernike の項 z の欄（正規化半径・偏心・項の数・係数）。変えた値を、面の値の名前で
fn zern_ui(ui: &mut Ui, z: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    for f in sf::ZERN_NUMS {
        let mut x = z[f.item].as_f64().unwrap_or(0.0);
        let norm = f.item == "norm";
        let step = if norm { Step::Digits } else { Step::Offset };
        // 正規化半径は 0 にできない
        if num_row(ui, tr(f.name), None, &mut x, " mm", step).changed() && !(norm && x <= 0.0) {
            out.insert(f.key.into(), x.into());
        }
    }
    let (key, item) = sf::ZERN_EXTRAPOLATE;
    let mut on = z[item] == true;
    if check(ui, &mut on, sf::extrapolate_label()).changed() {
        out.insert(key.into(), on.into());
    }
    let coef = sf::zern_coefs(z);
    let mut n = coef.len();
    let count = tr("Number of terms");
    let r = row(ui, count, |ui, _| {
        let num = lensbench_gui_kit::widgets::Num::new(&mut n).range(0..=sf::zern_max(z));
        ui.add(num).accessible_name(count)
    });
    if r.changed() && n != coef.len() {
        out.insert("zern_coef".into(), sf::zern_resized(z, n));
    }
    for (i, mut x) in coef.into_iter().enumerate() {
        let (name, what) = sf::zern_term(z, i);
        let r = num_row(ui, &name, None, &mut x, " mm", Step::Sag).on_hover_text(what);
        if r.changed() {
            out.insert("zern_coef".into(), sf::zern_with(z, i, x));
        }
    }
    out
}

/// 回折格子・Binary 1 の面のデータ d の欄（溝の密度・次数・位相の正規化半径と係数）。変えた値を、面の値の名前で
fn phase_ui(ui: &mut Ui, d: &Value, nums: Vec<sf::PhaseNum>) -> Map<String, Value> {
    let mut out = Map::new();
    for f in nums {
        let mut x = f.value;
        let unit = match f.unit {
            "" => String::new(),
            u => format!(" {u}"),
        };
        let changed = num_row(ui, &f.name, None, &mut x, &unit, Step::Digits).changed();
        // 正規化半径は 0 にできない
        if changed && !(f.key == "binary1_norm" && x <= 0.0) {
            out.extend(sf::phase_with(d, &f, x));
        }
    }
    out
}

/// バイコーニックの面のデータ d の欄（x の向きの断面・正規化半径・項の係数）。変えた値を、面の値の名前で
fn biconic_ui(
    ui: &mut Ui,
    bufs: &mut HashMap<String, String>,
    d: &Value,
    b: sf::Biconic,
    err: &mut Option<String>,
) -> Map<String, Value> {
    let mut out = Map::new();
    let mut own = b.own;
    if check(ui, &mut own, sf::own_x_label()).changed() {
        out.insert("bic_free".into(), own.into());
    }
    if b.own {
        let mut r = b.rx;
        if num_row(ui, tr("X radius"), None, &mut r, " mm", Step::Digits).changed() {
            out.extend(sf::rx_value(r));
        }
        let mut k = b.kx;
        if num_row(ui, tr("X conic"), None, &mut k, "", Step::Digits).changed() {
            out.insert("bic_kx".into(), k.into());
        }
    }
    let mut n = b.norm;
    let name = tr("Normalization radius");
    // 正規化半径は 0 にできない
    if num_row(ui, name, None, &mut n, " mm", Step::Digits).changed() && n > 0.0 {
        out.insert("xy_norm".into(), n.into());
    }
    for t in sf::XyText::ALL {
        let new = row_marked(
            ui,
            t.label(),
            t.hint(),
            |_| {},
            |ui, _| text_field(ui, bufs, t.id(), t.label(), t.text(d)),
        );
        match new.as_deref().map(|x| t.read(d, x)) {
            Some(Ok(m)) => out.extend(m),
            Some(Err(e)) => *err = Some(e),
            None => {}
        }
    }
    for (i, mut x) in b.coef.into_iter().enumerate() {
        let name = lensbench_docedit::names::xy_name(i);
        if num_row(ui, &name, None, &mut x, " mm", Step::Sag).changed() {
            out.extend(sf::xy_with(d, i, x));
        }
    }
    out
}

/// 測ったデータを選ぶボタン。選んだら読んで、面のデータ d の誤差の格子にする値を返す
fn figure_file(
    ui: &mut Ui,
    dj: usize,
    d: &Value,
    err: &mut Option<String>,
) -> Option<Map<String, Value>> {
    let go = ui
        .button(figure::load_label())
        .on_hover_text(figure::load_hint())
        .clicked();
    let p = crate::files::open(&format!("figure-error-{dj}"), go, || {
        crate::files::FileDialog::new().add_filter(tr("Grid Sag data"), &["dat"])
    })?;
    match figure::read_grid(d, &p) {
        Ok(m) => Some(m),
        Err(e) => {
            *err = Some(e);
            None
        }
    }
}

/// 面のデータ d の誤差の形を名前で選ぶボタン（誤差が無いか、まだ平らなとき）
fn shapes_ui(ui: &mut Ui, d: &Value) -> Option<Map<String, Value>> {
    ui.horizontal_wrapped(|ui| {
        let mut out = None;
        for (name, term) in figure::SHAPES {
            if (ui.button(tr(name)).on_hover_text(figure::shape_hint())).clicked() {
                out = Some(figure::with_shape(d, term));
            }
        }
        out
    })
    .inner
}

/// 面の誤差の欄（面のデータ d）。変えた値を、面の値の名前で
fn figure_ui(ui: &mut Ui, dj: usize, d: &Value, err: &mut Option<String>) -> Map<String, Value> {
    let mut out = Map::new();
    let Some(f) = figure::figure(d) else {
        note(ui, figure::about());
        out.extend(shapes_ui(ui, d).into_iter().flatten());
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Add Zernike terms")).clicked() {
                out.extend(figure::with_terms(d));
            }
            out.extend(figure_file(ui, dj, d, err).into_iter().flatten());
        });
        return out;
    };
    let mut got = |r: Result<Map<String, Value>, String>| match r {
        Ok(m) => out.extend(m),
        Err(e) => *err = Some(e),
    };
    let face = |field: &'static str| move |ui: &mut Ui| mark::face(ui, field);
    let mut on = f.on;
    let r = check_marked(ui, &mut on, figure::on_label(), Some(face("err_on")));
    if r.on_hover_text(figure::about()).changed() {
        got(Ok(figure::with_on(on)));
    }
    let mut b = f.basis;
    row(ui, figure::basis_name(), |ui, _| {
        for x in figure::Basis::ALL {
            ui.selectable_value(&mut b, x, x.label());
        }
    });
    if b != f.basis {
        got(figure::with_basis(d, b));
    }
    if f.flat {
        got(Ok(shapes_ui(ui, d).unwrap_or_default()));
    }
    let num = |ui: &mut Ui, n: figure::Num| {
        let mut x = n.value;
        let mark = |ui: &mut Ui| {
            if let Some(k) = n.field {
                mark::face(ui, k);
            }
        };
        let r = row_marked(ui, n.name, n.hint, mark, |ui, _| {
            let w = lensbench_gui_kit::widgets::Num::new(&mut x);
            let w = w.step(n.step).max_decimals(8).suffix(n.suffix());
            ui.add(w).accessible_name(n.name)
        });
        (r.changed() && x != n.value).then_some(x)
    };
    for n in f.nums() {
        if let Some(x) = num(ui, n) {
            got(Ok(f.with_num(n.item, x)));
        }
        if n.item == figure::Item::Value && f.basis != figure::Basis::Scale {
            let mut u = f.unit;
            row(ui, tr("Unit"), |ui, _| {
                for x in figure::UNITS {
                    ui.selectable_value(&mut u, x, figure::unit_label(x));
                }
            });
            if u != f.unit {
                got(figure::with_unit(d, u));
            }
        }
    }
    if f.added {
        note(ui, figure::added_note());
    }
    if let Some(t) = &f.grid {
        row(ui, tr("Measured data"), |ui, _| ui.label(t));
    }
    ui.horizontal_wrapped(|ui| {
        let mut bad = None;
        let m = figure_file(ui, dj, d, &mut bad);
        got(bad.map_or_else(|| Ok(m.unwrap_or_default()), Err));
        if f.grid.is_some() && ui.button(tr("Remove the data")).clicked() {
            got(Ok(figure::without(d, "grid")));
        }
        match f.terms {
            None if ui.button(tr("Add Zernike terms")).clicked() => {
                got(Ok(figure::with_terms(d)));
            }
            Some(_) if ui.button(tr("Remove the Zernike terms")).clicked() => {
                got(Ok(figure::without(d, "zernike")));
            }
            _ => {}
        }
        if ui.button(tr("Remove the figure error")).clicked() {
            got(Ok(figure::removed()));
        }
    });
    if f.terms.is_some() {
        let mut fringe = f.fringe;
        row(ui, tr("Order of the terms"), |ui, _| {
            for (x, name) in figure::ORDERS {
                ui.selectable_value(&mut fringe, x, name);
            }
        });
        if fringe != f.fringe {
            got(figure::with_order(d, fringe));
        }
        for (key, v) in zern_ui(ui, &d[figure::KEY]["zernike"]) {
            got(Ok(figure::with_term(d, &key, v)));
        }
    }
    out
}

/// 複屈折材の板の欄（入口: mode・結晶軸、出口）。変えたら面のデータの bire の値
pub(crate) fn bire_ui(ui: &mut Ui, dj: usize, cur: &Value) -> Option<Value> {
    let was = Bire::of(cur);
    let mut now = was;
    ui.vertical(|ui| {
        let mut k = was.index();
        ui.horizontal(|ui| {
            for (i, b) in Bire::ALL.iter().enumerate() {
                ui.selectable_value(&mut k, i, b.label());
            }
        });
        if k != was.index() {
            now = Bire::ALL[k];
        }
        if let Bire::In { mode, axis } = &mut now {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Mode"));
                for (m, l) in sf::bire_modes() {
                    ui.selectable_value(mode, m, l);
                }
                ui.label(tr("Crystal axis"));
                for (i, a) in axis.iter_mut().enumerate() {
                    ui.add(
                        lensbench_gui_kit::widgets::Num::new(a)
                            .max_decimals(6)
                            .prefix(["x ", "y ", "z "][i]),
                    )
                    .accessible_name(format!("{} {}", tr("Crystal axis"), ["x", "y", "z"][i]));
                }
            });
            ui.label(
                RichText::new(trf(
                    "The material after surface {} is the ordinary ray and material-E the extraordinary ray (must be in the catalog). Use with an Out surface.",
                    &[&dj],
                ))
                .small()
                .color(theme::weak_text(ui.visuals())),
            );
        }
    });
    (now != was).then(|| now.value())
}

/// 入力欄（Enter・フォーカスを外したときに、今の値と違えば新しい文字を返す。Esc で元の字に戻す）。
/// bufs に持つのは打ちかけの字だけ。打っていない欄はいつも今の値を見せ、ほかの欄で変えた値を古い字で書き戻さない
fn text_field(
    ui: &mut Ui,
    bufs: &mut HashMap<String, String>,
    key: &str,
    name: &str,
    cur: String,
) -> Option<String> {
    let typed = bufs.remove(key);
    let mut buf = typed.clone().unwrap_or_else(|| cur.clone());
    let r = ui
        .add(egui::TextEdit::singleline(&mut buf).desired_width(f32::INFINITY))
        .accessible_name(name);
    let typed = typed.is_some() || r.changed();
    if r.lost_focus() {
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        return (typed && !esc && buf.trim() != cur.trim()).then_some(buf);
    }
    // 離れたことを見られずに残った字（節を畳んだなど）は捨てる
    if typed && (r.has_focus() || r.changed()) {
        bufs.insert(key.to_string(), buf);
    }
    None
}

/// 面 j の設定の欄。read_only は変えられない理由（ロック・組合せの要素の設定で変える面など）
/// last は像面の番号
pub(crate) fn ui(
    ui: &mut Ui,
    st: &mut Inspector,
    j: usize,
    last: usize,
    read_only: Option<String>,
) -> Vec<Act> {
    let mut acts = Vec::new();
    let weak = theme::weak_text(ui.visuals());
    // 描く間だけ取り出す（測った格子は大きいので、描くたびに写さない）
    let Some((dj, v)) = st.data.take_if(|d| d.0 == j) else {
        ui.weak(tr("Reading the surface…"));
        return acts;
    };
    let d = &v["data"];
    if let Some(why) = &read_only {
        ui.label(RichText::new(why).color(ui.visuals().warn_fg_color));
    }
    if read_only.is_some() {
        ui.disable();
    }
    let mut fields = Map::new();
    let mut data = Map::new();
    let mut err: Option<String> = None;
    let bufs = &mut st.bufs;
    section(ui, "surf-shape", tr("Surface"), true, |ui| {
        row(ui, tr("Type"), |ui, _| ui.label(sf::type_name(d)));
        for f in sf::text_fields(d) {
            let name = tr(f.name);
            let t = row(ui, name, |ui, _| {
                text_field(ui, bufs, f.key, name, f.text(&d[f.key]))
            });
            match t.as_deref().map(|t| f.read(t)) {
                Some(Ok(v)) => match f.act(dj, v) {
                    Act::Fields { fields: m, .. } => fields.extend(m),
                    Act::Data { data: m, .. } => data.extend(m),
                    _ => {}
                },
                Some(Err(e)) if f.kind == TextKind::Json => err = Some(format!("{name}: {e}")),
                Some(Err(e)) => err = Some(e),
                None => {}
            }
        }
    });
    if let Some(z) = sf::zern(d) {
        section(ui, "surf-zern", tr("Zernike terms"), true, |ui| {
            data.extend(zern_ui(ui, z));
        });
    }
    if let Some(b) = sf::biconic(d) {
        let title = tr("Biconic + XY polynomial");
        section(ui, "surf-biconic", title, true, |ui| {
            data.extend(biconic_ui(ui, bufs, d, b, &mut err));
        });
    }
    let nums = sf::phase_nums(d);
    if !nums.is_empty() {
        section(ui, "surf-phase", sf::phase_title(d), true, |ui| {
            data.extend(phase_ui(ui, d, nums));
        });
    }
    if j > 0 && j != last && figure::takes(d) {
        section(ui, "surf-figure", tr("Figure error"), true, |ui| {
            data.extend(figure_ui(ui, dj, d, &mut err));
        });
    }
    section(ui, "surf-aperture", tr("Aperture"), true, |ui| {
        if let Some(x) = ap_ui(ui, dj, d) {
            data.insert("ap".into(), x);
        }
    });
    section(ui, "surf-tilt", tr("Tilt/decenter"), true, |ui| {
        if let Some(x) = before_ui(ui, dj, d) {
            data.insert("before".into(), x);
        }
        if let Some(x) = after_ui(ui, dj, d) {
            data.insert("after".into(), x);
        }
    });
    ui.label(
        RichText::new(tr(
            "Press Enter or click outside to apply the text fields. Shape data is JSON (see All fields)",
        ))
        .small()
        .color(weak),
    );

    // 全項目（JSON）
    section(ui, "surf-json", tr("All fields (JSON)"), false, |ui| {
        let pretty = sf::all_fields(d);
        let text = st
            .all
            .get_or_insert_with(|| serde_json::to_string_pretty(&pretty).unwrap_or_default());
        ui.add(
            egui::TextEdit::multiline(text)
                .code_editor()
                .desired_rows(8)
                .desired_width(f32::INFINITY),
        )
        .accessible_name(tr("All fields (JSON)"));
        let (apply, reset) = ui
            .horizontal(|ui| {
                (
                    ui.button(tr("Apply")).clicked(),
                    ui.button(tr("Revert")).clicked(),
                )
            })
            .inner;
        if apply {
            match sf::changed_fields(&pretty, text) {
                Ok(m) => data.extend(m),
                Err(e) => err = Some(e),
            }
        }
        if reset {
            st.all = None;
        }
    });

    if let Some(e) = err {
        acts.push(Act::Refused(e));
    }
    st.data = Some((dj, v));
    st.put(dj, fields.iter().chain(&data));
    if !fields.is_empty() {
        acts.push(Act::Fields { j: dj, fields });
    }
    if !data.is_empty() {
        acts.push(Act::Data { j: dj, data });
    }
    acts
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ap(x: f64) -> Value {
        json!({"data": {"ap": x, "before": null}})
    }

    fn write(st: &mut Inspector, x: f64) {
        st.put(3, &Map::from_iter([("ap".to_string(), json!(x))]));
    }

    fn shown(st: &Inspector) -> Option<f64> {
        st.data.as_ref().and_then(|d| d.1["data"]["ap"].as_f64())
    }

    /// 書いた値は、その値を入れた系で読み直すまで残る。書く前の系の返事では戻らない。断られた値は読み直しで戻る
    #[test]
    fn a_written_value_stays_until_it_is_read_back() {
        let mut st = Inspector::default();
        assert!(st.ask(3, false) && !st.ask(3, false));
        st.set(3, ap(1.0), true);
        assert!(!st.ask(3, true));
        write(&mut st, 2.0);
        assert_eq!(shown(&st), Some(2.0));
        // 組み直すまでは読みに行かず、前の系の返事が来ても書いた値のまま
        assert!(!st.ask(3, false));
        st.set(3, ap(1.0), false);
        assert_eq!(shown(&st), Some(2.0));
        st.stale(true);
        assert_eq!(shown(&st), Some(2.0));
        assert!(st.ask(3, true));
        st.set(3, ap(2.0), true);
        assert_eq!(shown(&st), Some(2.0));
        assert!(!st.ask(3, true));
        // 断られて文書が変わらなかった
        write(&mut st, 9.0);
        assert!(st.ask(3, true));
        st.set(3, ap(2.0), true);
        assert_eq!(shown(&st), Some(2.0));
    }

    /// 組み直しで別の面になったら前の値を捨て、読むまで欄を出さない。書いた値を別の面に重ねない
    #[test]
    fn another_surface_does_not_show_the_old_values() {
        let mut st = Inspector::default();
        st.set(3, ap(1.0), true);
        write(&mut st, 2.0);
        st.stale(false);
        assert!(st.data.is_none() && st.ask(3, false));
        st.set(3, ap(5.0), false);
        assert_eq!(shown(&st), Some(5.0));
        write(&mut st, 6.0);
        st.set(4, ap(7.0), false);
        assert_eq!(shown(&st), Some(7.0));
    }

    /// 字の欄: 打っていない字は、ほかの欄で値が変わった後に離れても書き戻さない。打った字は離れたときに書き、Esc で戻す
    #[test]
    fn an_untouched_text_field_never_writes_an_old_value() {
        use egui_kittest::kittest::{by, Queryable};
        #[derive(Default)]
        struct S {
            cur: String,
            bufs: HashMap<String, String>,
            wrote: Vec<String>,
        }
        let _g = crate::serve_lock();
        let mut h = egui_kittest::Harness::builder()
            .allow_missing_glyphs()
            .with_size(egui::vec2(400.0, 100.0))
            .build_ui_state(
                |ui, s: &mut S| {
                    let new = text_field(ui, &mut s.bufs, "k", "Terms", s.cur.clone());
                    s.wrote.extend(new);
                },
                S {
                    cur: "x2 1".into(),
                    ..S::default()
                },
            );
        type H<'a> = egui_kittest::Harness<'a, S>;
        let focus = |h: &mut H| {
            h.get(by().role(egui::accesskit::Role::TextInput)).focus();
            h.run_steps(2);
        };
        let leave = |h: &mut H, k: egui::Key| {
            h.key_press(k);
            h.run_steps(2);
        };
        let write = |h: &mut H, t: &str| {
            let at = h.get(by().role(egui::accesskit::Role::TextInput));
            at.type_text(t);
            h.run_steps(2);
        };
        h.run_steps(2);
        h.state_mut().cur = "x2 5".into();
        focus(&mut h);
        leave(&mut h, egui::Key::Enter);
        assert!(h.state().wrote.is_empty(), "{:?}", h.state().wrote);
        // 見ている間に変わっても同じ
        focus(&mut h);
        h.state_mut().cur = "x2 6".into();
        h.run_steps(2);
        leave(&mut h, egui::Key::Enter);
        assert!(h.state().wrote.is_empty(), "{:?}", h.state().wrote);
        // 打った字は残り、離れたときに書く
        focus(&mut h);
        write(&mut h, "; y2 3");
        assert!(h.state().wrote.is_empty());
        leave(&mut h, egui::Key::Enter);
        assert_eq!(h.state().wrote, ["x2 6; y2 3"]);
        focus(&mut h);
        write(&mut h, "9");
        leave(&mut h, egui::Key::Escape);
        assert_eq!(h.state().wrote.len(), 1);
        assert!(h.state().bufs.is_empty());
    }
}
