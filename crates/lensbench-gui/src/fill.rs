//! 未完のカタログ品（厚さ・径の足りない品）を補う窓。
//!
//! 未完の品を足そうとすると開き、品ページを 1 件だけ開く（Windows はアプリ内のブラウザ `lensbench-browser`、
//! ほかは既定のブラウザ）。アプリ内のブラウザはページの文字を送ってくるので、仕様表（`Thickness (mm):` など）を
//! 読んで欄に入れる。CAD 欄から STEP を落とせば測って入れる。既定のブラウザのときは、ページの文字を写して
//! 貼り付けるか、落とした STEP を選ぶ。ユーザーが値を確かめて確定すると、serve の `catalog_fill` で
//! 補足のカタログ（設定のフォルダの `catalog-fill/<メーカー>.json`）に普通の品として保存する。
//!
//! ページは選んだ品の 1 件だけを開き、裏でまとめて取りに行かない。ボットの判定・captcha はそのまま見せる。

use egui::{Color32, RichText, Ui};
use lensbench_catalog::fill::FillFrom;
use lensbench_engine::CatalogFillReq as FillReq;
use serde_json::Value;
use std::path::PathBuf;

use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_model::catalog::auto_fill::{self, AutoOut, Handover, Page, PageMsg};
use lensbench_gui_model::catalog::fill::{supplement_name, value_text, Draft, Timings, Values};
use lensbench_gui_model::catalog::LensRow;

/// 補足のカタログを置くフォルダ（ネイティブは設定のフォルダの `catalog-fill`）
#[cfg(not(target_arch = "wasm32"))]
static FILL_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// 補足のカタログのフォルダを決める（起動時に 1 回）
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn set_fill_dir(settings_dir: Option<PathBuf>) {
    if let Some(d) = settings_dir {
        load_timings(Some(&d));
        let _ = FILL_DIR.set(d.join("catalog-fill"));
    }
}

/// 補足のカタログのフォルダ（レンズのフォルダに足す）
pub(crate) fn fill_dir() -> Option<PathBuf> {
    #[cfg(target_arch = "wasm32")]
    return Some(PathBuf::from(crate::web_store::USER_CATALOGS));
    #[cfg(not(target_arch = "wasm32"))]
    FILL_DIR.get().cloned()
}

/// メーカーの補足のカタログのファイル
pub(crate) fn fill_file(vendor: &str) -> Option<PathBuf> {
    let safe = supplement_name(vendor);
    #[cfg(target_arch = "wasm32")]
    return fill_dir().map(|d| d.join(format!("fill-{safe}.json")));
    #[cfg(not(target_arch = "wasm32"))]
    fill_dir().map(|d| d.join(format!("{safe}.json")))
}

/// アプリ内のブラウザがあるか（Windows のアプリ版だけ）
#[cfg(not(target_arch = "wasm32"))]
const IN_APP: bool = lensbench_browser::AVAILABLE;
#[cfg(target_arch = "wasm32")]
const IN_APP: bool = false;

/// 品ページをアプリ内のブラウザで開く（hidden は見せずに）
fn open_in_app(r: &LensRow, hidden: bool) -> Result<Box<dyn Page>, String> {
    #[cfg(not(target_arch = "wasm32"))]
    return lensbench_browser::open_part(r, hidden);
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (r, hidden);
        Err("no in-app browser on the web".into())
    }
}

/// 設定のフォルダのタイミングの設定（起動時に読む。無ければ組込みの値、読めなければ組込みの値と誤り）
#[cfg(not(target_arch = "wasm32"))]
static TIMINGS: std::sync::OnceLock<(Timings, Option<String>)> = std::sync::OnceLock::new();

#[cfg(not(target_arch = "wasm32"))]
fn load_timings(settings_dir: Option<&std::path::Path>) {
    let r = match settings_dir.map(|d| d.join(lensbench_gui_model::catalog::fill::TIMING_FILE)) {
        Some(f) if f.is_file() => match std::fs::read_to_string(&f)
            .map_err(|e| format!("{}: {e}", f.display()))
            .and_then(|t| Timings::parse(&t))
        {
            Ok(t) => (t, None),
            Err(e) => (Timings::default(), Some(e)),
        },
        _ => (Timings::default(), None),
    };
    let _ = TIMINGS.set(r);
}

/// 使うタイミングの設定と、読めなかったときの誤り
pub(crate) fn timings() -> (Timings, Option<String>) {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(t) = TIMINGS.get() {
        return t.clone();
    }
    (Timings::default(), None)
}

/// catalog_fill の要求
fn fill_params(r: &LensRow, v: Values) -> Option<FillReq> {
    let v = v.request(r, &fill_file(&r.vendor)?)?;
    serde_json::from_value(v).ok()
}

/// 裏の読み取りの結果（保存は catalog_fill の要求に）
pub(crate) enum FillOut {
    Save(Box<FillReq>),
    Show(Box<Handover>),
}

/// 裏の読み取り（決まりは [`auto_fill::AutoFill`]）を、画面の時計で動かす
#[derive(Default)]
pub(crate) struct AutoRead {
    read: auto_fill::AutoFill,
    /// タイミングの設定を読んだ
    set: bool,
    /// タイミングの設定の誤りを知らせた
    warned: bool,
}

impl AutoRead {
    /// 毎フレーム: 選んでいる行（未完の品なら）を見て、開く・読む・保存する
    pub(crate) fn tick(&mut self, ctx: &egui::Context, sel: Option<&LensRow>) -> Option<FillOut> {
        if !IN_APP {
            return None;
        }
        if !std::mem::replace(&mut self.set, true) {
            self.read.timings = timings().0;
        }
        let sel = sel.filter(|r| fill_file(&r.vendor).is_some());
        let now = ctx.input(|i| i.time);
        let (out, next) = (self.read).tick(now, sel, |r| open_in_app(r, true).ok());
        if let Some(t) = next {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((t - now).max(0.0)));
        }
        match out? {
            AutoOut::Save(x) => fill_params(&x.0, x.1).map(|p| FillOut::Save(Box::new(p))),
            AutoOut::Show(h) => Some(FillOut::Show(h)),
        }
    }

    /// タイミングの設定が読めなかったときの誤り（1 度だけ）
    pub(crate) fn take_timing_error(&mut self) -> Option<String> {
        if self.warned {
            return None;
        }
        self.warned = true;
        timings().1
    }

    /// 補う窓を開いた品は裏で読まない（読んでいれば止める）
    pub(crate) fn forget(&mut self, r: &LensRow) {
        self.read.forget(r);
    }
}

/// STEP で分けた寸法を仕様表の値と突き合わせて見せ、STEP で分からない値を仕様で補う
fn spec_ui(ui: &mut Ui, d: &mut Draft, warn: Color32) {
    let Some(cmp) = d.compare() else { return };
    let num = crate::json_view::fmt_num;
    let mut use_t = None;
    ui.label(RichText::new(tr("Comparison with the spec table")).strong());
    egui::Grid::new("fill_spec_grid")
        .num_columns(4)
        .striped(true)
        .show(ui, |ui| {
            ui.weak(tr("Item"));
            ui.weak("STEP");
            ui.weak(tr("Spec table"));
            ui.weak("");
            ui.end_row();
            for c in &cmp.rows {
                ui.label(tr(c.label()));
                ui.label(format!("{} mm", num(c.step)));
                ui.label(format!("{} mm", num(c.spec)));
                if c.ok() {
                    ui.label("✔");
                } else {
                    ui.colored_label(warn, trf("Off by {} mm", &[&num(c.step - c.spec)]));
                    if c.key == "thickness"
                        && ui
                            .small_button(tr("Use spec value"))
                            .on_hover_text(tr("Sets the glass thickness to the spec table value"))
                            .clicked()
                    {
                        use_t = Some(c.spec);
                    }
                }
                ui.end_row();
            }
        });
    if cmp.rows.iter().any(|c| c.spec_key != c.key) {
        ui.weak(tr(
                "The spec table \"thickness\" / \"diameter\" match the mount length / outer diameter, so they were compared as mount values.",
            ));
    }
    if cmp.rows.iter().any(|c| !c.ok()) {
        ui.colored_label(
                warn,
                tr("Mismatched items are recorded in the saved item's notes. Check them against the drawing on the product page."),
            );
    }
    let mut use_d = None;
    if let Some(g) = cmp.glass_diameter {
        let seen = match &d.step {
            Some((_, Ok(s))) => s.diameter.to_string(),
            _ => String::new(),
        };
        ui.horizontal_wrapped(|ui| {
                ui.label(trf(
                    "The STEP models the glass and mount as one solid, so the glass diameter {} mm is the visible diameter. The spec table diameter is {} mm.",
                    &[&seen, &num(g)],
                ));
                if ui.small_button(tr("Use spec glass diameter")).clicked() {
                    use_d = Some(g);
                }
            });
    }
    if let Some(t) = use_t {
        d.use_spec_thickness(t);
    }
    if let Some(g) = use_d {
        d.use_spec_diameter(g);
    }
}

/// 窓の状態
#[derive(Default)]
pub(crate) struct FillWin {
    pub open: bool,
    /// 補う品と欄
    pub draft: Option<Draft>,
    /// 貼り付けたページの文字
    paste: String,
    /// 最後の操作の結果（誤りなら true）
    note: Option<(String, bool)>,
    /// 確定を頼んで返事を待っている
    pub pending: bool,
    /// 品ページを開いたか（開くのは 1 回だけ）
    opened: bool,
    /// アプリ内のブラウザ
    child: Option<Box<dyn Page>>,
}

impl FillWin {
    /// 未完の品を選んで開く
    pub(crate) fn start(&mut self, r: LensRow) {
        *self = FillWin {
            open: true,
            draft: Some(Draft::new(r)),
            ..Default::default()
        };
    }

    /// 裏の読み取り（[`AutoRead`]）で値が決まらなかった品を、開いているページのまま引き継ぐ
    pub(crate) fn adopt(&mut self, h: Handover) {
        self.start(h.row);
        self.opened = true;
        let mut child = h.page;
        child.show();
        self.child = Some(child);
        if let (Some(d), Some((url, t))) = (&mut self.draft, h.text) {
            d.take_page(url, &t);
        }
        self.note = Some((
            tr("The values could not be decided from the page, so the window is shown").to_string(),
            false,
        ));
    }

    /// serve の `catalog_fill` の結果（この窓の品でなければ何もしない。裏の読み取りの保存も同じ結果で来る）
    pub(crate) fn done(&mut self, v: &Value) {
        if self.draft.as_ref().map(|d| d.row().part.as_str()) != v["item"].as_str() {
            return;
        }
        self.pending = false;
        self.note = Some((
            trf(
                "Saved to {}. It is now listed as a normal part",
                &[&v["catalog"].as_str().unwrap_or_default()],
            ),
            false,
        ));
        self.draft = None;
        self.open = false;
        self.child = None;
    }

    pub(crate) fn failed(&mut self, e: &str) {
        self.pending = false;
        self.note = Some((lensbench_core::i18n::tr(e), true));
    }

    /// `catalog_step` で測るよう頼む STEP のファイル（毎フレーム呼ぶ）
    pub(crate) fn take_step_call(&mut self) -> Option<String> {
        self.draft.as_mut()?.take_step_call()
    }

    /// ファイル file の `catalog_step` の結果
    pub(crate) fn stepped(&mut self, file: &str, r: Result<&Value, &str>) {
        if let Some(d) = &mut self.draft {
            d.stepped(file, r);
        }
    }

    /// 品ページを開く（Windows はアプリ内のブラウザ、開けなければ既定のブラウザ）
    fn open_page(&mut self, ctx: &egui::Context) {
        let Some(r) = self.draft.as_ref().map(Draft::row) else {
            return;
        };
        if r.url().is_empty() {
            return;
        }
        self.opened = true;
        if IN_APP {
            match open_in_app(r, false) {
                Ok(c) => {
                    self.child = Some(c);
                    return;
                }
                Err(e) => {
                    self.note = Some((
                        trf(
                            "Cannot open the in-app browser, opening the default browser: {}",
                            &[&e],
                        ),
                        true,
                    ));
                }
            }
        }
        ctx.open_url(egui::OpenUrl::new_tab(r.url()));
    }

    /// 窓を描く。確定したら serve の `catalog_fill` の params を返す
    pub(crate) fn window(&mut self, ctx: &egui::Context) -> Option<FillReq> {
        let r = self.draft.as_ref()?.row().clone();
        if !self.opened {
            self.open_page(ctx);
        }
        if let Some(c) = &mut self.child {
            let mut closed = false;
            for m in c.poll() {
                match m {
                    PageMsg::Text { url, text } => {
                        if let Some(d) = &mut self.draft {
                            d.take_page(url, &text);
                        }
                    }
                    PageMsg::Download(Some(p)) => {
                        if let Some(d) = &mut self.draft {
                            d.take_step(p.display().to_string());
                        }
                    }
                    PageMsg::Download(None) => {}
                    PageMsg::Closed => closed = true,
                }
            }
            if closed {
                self.child = None;
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
        let mut open = self.open;
        let mut req = None;
        egui::Window::new(trf("Complete part — {} {}", &[&r.vendor, &r.part]))
            .id(egui::Id::unique("catalog_fill"))
            .open(&mut open)
            // 品のページの窓が右に並ぶ
            .default_pos(ctx.content_rect().left_top() + egui::vec2(8.0, 40.0))
            .default_width(520.0)
            .show(ctx, |ui| {
                req = self.body(ui, &r);
            });
        if !open {
            self.open = false;
            self.draft = None;
            self.child = None;
        }
        req
    }

    fn body(&mut self, ui: &mut Ui, r: &LensRow) -> Option<FillReq> {
        let warn = ui.visuals().warn_fg_color;
        if let Some(t) = r.rest["title"].as_str() {
            ui.label(t);
        }
        ui.colored_label(
            warn,
            trf(
                "Missing: {}. Enter the values and confirm to make it placeable.",
                &[&r.missing_text()],
            ),
        );
        if let Some(n) = r.rest["notes"].as_array() {
            for x in n.iter().filter_map(Value::as_str) {
                ui.weak(lensbench_core::i18n::tr(x));
            }
        }
        ui.horizontal_wrapped(|ui| {
            if !r.url().is_empty() {
                if ui.button(tr("🌐 Reopen the product page")).clicked() {
                    self.child = None;
                    self.open_page(ui.ctx());
                }
                ui.add(
                    egui::Hyperlink::from_label_and_url(tr("Open in the default browser"), r.url())
                        .open_in_new_tab(true),
                );
            }
        });
        ui.weak(auto_fill::page_hint(IN_APP, self.child.is_some()));
        let draft = self.draft.as_mut()?;
        ui.separator();
        ui.collapsing(tr("Paste the page text"), |ui| {
            egui::ScrollArea::vertical()
                .max_height(120.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.paste)
                            .desired_rows(4)
                            .desired_width(f32::INFINITY)
                            .hint_text("Thickness (mm): 3.00"),
                    );
                });
            if ui.button(tr("Read the spec table")).clicked() {
                let t = std::mem::take(&mut self.paste);
                draft.take_page(tr("Pasted text").to_string(), &t);
            }
        });
        #[cfg(not(target_arch = "wasm32"))]
        {
            let start = ui.button(tr("📂 Choose a STEP file to measure…")).clicked();
            // 窓は別のスレッドで出すので、選んだファイルは後のフレームで受ける
            if let Some(p) = crate::files::open("fill_step", start, || {
                crate::files::FileDialog::new().add_filter("STEP", &["step", "stp", "STEP", "STP"])
            }) {
                draft.take_step(p.display().to_string());
            }
        }
        // 読んだ値（仕様表と STEP を並べて見比べる）
        if let Some((url, pr)) = &draft.read {
            ui.label(RichText::new(trf("Spec table ({})", &[url])).strong());
            if pr.found.is_empty() {
                ui.colored_label(warn, tr("No thickness or diameter field found"));
            }
            for l in draft.read_lines() {
                ui.label(l);
            }
        }
        if let Some(name) = &draft.step_wait {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(trf("Measuring the STEP ({})…", &[name]));
            });
        }
        if let Some((name, res)) = &draft.step {
            ui.label(RichText::new(trf("STEP ({})", &[name])).strong());
            match res {
                Ok(s) => {
                    ui.label(trf(
                        "Thickness {} mm, diameter {} mm",
                        &[
                            &crate::json_view::fmt_num(s.thickness),
                            &value_text(&s.diameter),
                        ],
                    ));
                    ui.weak(&s.note);
                    if s.frame.is_some() {
                        ui.label(tr("Measured as a mounted item, with the glass and the mount separated (the thickness and diameter are those of the glass)."));
                    } else {
                        // ガラスと枠を見分けられない STEP は、外形の寸法になる
                        ui.colored_label(warn, tr("If the STEP of a mounted item does not separate the glass from the mount, the thickness and diameter are those of the outer shape including the mount, not of the glass. Check them against the spec table or the drawing on the product page."));
                    }
                }
                Err(e) => {
                    ui.colored_label(
                        lensbench_gui_kit::theme::error(ui.visuals()),
                        lensbench_core::i18n::tr(e),
                    );
                }
            }
        }
        if let Some(t) = draft.frame_text() {
            ui.label(RichText::new(tr("Mount")).strong());
            ui.label(t);
            ui.checkbox(
                &mut draft.keep_frame,
                tr("Also save the mount (placed as a mechanical part when the item is added to a system)"),
            );
            ui.checkbox(&mut draft.frame_reversed, tr("Light enters from the other end of the mount"))
                .on_hover_text(tr("The mount from the STEP keeps the STEP's coordinate direction, with light entering from the low-z end (the \"mount end\" above). Check this if the drawing's arrow shows the opposite"));
        }
        spec_ui(ui, draft, warn);
        ui.separator();
        let mut changed = false;
        egui::Grid::new("fill_grid").num_columns(2).show(ui, |ui| {
            if draft.asks("thickness") {
                ui.label(tr("Thickness [mm]"));
                changed |= ui.text_edit_singleline(&mut draft.thickness).changed();
                ui.end_row();
            }
            if draft.asks("diameter") {
                ui.label(tr("Diameter [mm]"));
                changed |= ui
                    .add(egui::TextEdit::singleline(&mut draft.diameter).hint_text("25 / 25 x 35"))
                    .changed();
                ui.end_row();
            }
        });
        if changed {
            draft.from = FillFrom::Manual;
        }
        let values = draft.values();
        let out = fill_file(&r.vendor);
        let mut req = None;
        ui.horizontal(|ui| {
            let can = values.is_some() && !self.pending && out.is_some() && r.source.is_some();
            if ui
                .add_enabled(can, egui::Button::new(tr("✔ Confirm and save")))
                .on_hover_text(tr("Check the values before confirming. They are saved to a supplement catalog; the original catalog is not changed"))
                .clicked()
            {
                req = values.and_then(|v| fill_params(r, v));
                self.pending = req.is_some();
            }
            if self.pending {
                ui.spinner();
            }
            ui.weak(draft.from_text());
        });
        if out.is_none() {
            ui.colored_label(
                lensbench_gui_kit::theme::error(ui.visuals()),
                tr("No settings folder for the supplement catalog"),
            );
        }
        if let Some((n, err)) = &self.note {
            ui.colored_label(
                if *err {
                    lensbench_gui_kit::theme::error(ui.visuals())
                } else {
                    ui.visuals().text_color()
                },
                n,
            );
        }
        req
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(missing: &[&str]) -> LensRow {
        let raw = json!({
            "vendor": "V", "part": "F-1", "incomplete": true, "missing": missing,
            "url": "", "specs": { "diameter": 25 }, "source": { "catalog": "/x/V.json", "item": "F-1" },
        });
        crate::catalog::parse_full(&json!({ "lenses": [raw] })).remove(0)
    }

    /// 頼みの JSON は serve の型でそのまま読める
    #[test]
    fn request_fits_the_engine() {
        let mut d = Draft::new(row(&["thickness"]));
        d.thickness = "3".into();
        let v = d.values().unwrap().request(d.row(), "/x/V.json".as_ref());
        let r: FillReq = serde_json::from_value(v.unwrap()).unwrap();
        assert_eq!((r.item.as_str(), r.from.as_str()), ("F-1", "manual"));
        assert_eq!(r.thickness, Some(3.0));
    }

    #[test]
    fn incomplete_row_is_not_placed() {
        let mut b = crate::catalog::Browser::default();
        let d = crate::catalog::ComboDoc::default();
        let r = row(&["thickness"]);
        assert!(r.is_incomplete() && !r.placeable());
        b.add_pick(&d, &r);
        assert!(b.edits.is_empty());
        assert!(d.view().is_empty());
        assert_eq!(b.fill_req.as_ref().map(|x| x.part.as_str()), Some("F-1"));
    }
}
