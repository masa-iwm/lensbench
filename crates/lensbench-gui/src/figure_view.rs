//! 図の記述（[`lensbench_analysis::figure`]）を egui で描く。折れ線の図の解析（MTF の系統・包囲エネルギー・収差図など）は
//! 解析が作った記述をここで描くだけ（レポート・CLI の `--plot` の SVG と同じ記述）。
//!
//! 描くのは [`lensbench_draw::plot`]（ツールキットに依らない）で、ここは操作（拡大・移動・凡例・右クリックのメニュー）と
//! 値の表・図の作り置きを受け持つ（見方の選びはカードの題の行、見せ方の欄は設定に出す: [`Head`]）。比較の基準が
//! 変更前なら前の結果を薄い点線で、ほかの文書・控えならその結果を点線・一点鎖線で重ねる（どちらも [`Figure::overlay`]）。PSF は対数、波面は干渉縞でも見せる。

use egui::{RichText, Sense, Ui};
use lensbench_analysis::figure::{Figure, FigureCx, Overlay, Panel, Text};
use lensbench_analysis::Typed;
use lensbench_draw::plot::{Drawn, Graph, Look, Plot, Zoom};

use crate::draw_egui as de;
use crate::figures::{Cmp, FigState, Out};
use lensbench_gui_base::i18n::tr;
use lensbench_gui_kit::plot_tools;

/// 結果の画面が置く、図の記述に渡す系の情報（[`FigureCx`]、ui の一時データの鍵）
pub(crate) const FIGURE_CX: &str = "lensbench-figure-cx";

/// 解析 cmd が図の記述を作るか（登録簿の解析。拡張の解析も）
pub(crate) fn has_figure(cmd: &str) -> bool {
    lensbench_engine::analyses()
        .get(cmd)
        .is_some_and(|d| d.has_figure())
}

/// 図の記述の作り置き 1 つ
struct Made {
    gen: u64,
    ja: bool,
    fx: FigureCx,
    fig: Option<std::sync::Arc<Figure>>,
}

/// 作った図の記述を、結果の世代で覚えておく置き場（解析 1 つに 1 つ）。新しい結果が来ると今の結果は前の結果になるので、
/// 今の図として作った記述を前の図に使い回す（値を変えるたびに前の図を作り直さない）
#[derive(Default)]
struct FigCache(Vec<Made>);

impl FigCache {
    /// 今・1 つ前・その前（新しい結果の今の図を足した直後に、前になる図がまだ残っているだけの数）
    const KEEP: usize = 3;

    /// 世代 gen の図。無ければ make で作る。same_fx なら系の情報（視野・波長の名前）も同じものだけを使う
    fn get(
        &mut self,
        (gen, ja, same_fx): (u64, bool, bool),
        fx: &FigureCx,
        make: impl FnOnce() -> Option<Figure>,
    ) -> Option<std::sync::Arc<Figure>> {
        let hit = |m: &Made| m.gen == gen && m.ja == ja && (!same_fx || m.fx == *fx);
        // 使ったものを後ろへ（あふれたら使っていないものから捨てる）
        let m = match self.0.iter().position(hit) {
            Some(i) => self.0.remove(i),
            None => Made {
                gen,
                ja,
                fx: fx.clone(),
                fig: make().map(std::sync::Arc::new),
            },
        };
        let fig = m.fig.clone();
        self.0.push(m);
        if self.0.len() > Self::KEEP {
            self.0.remove(0);
        }
        fig
    }
}

/// 覚えておく図の文字の数（鍵は穴のあるままの英語なので、ふつうはこれより少ない）
const WORDS: usize = 1000;

/// 図の文字の鍵の、今の言語の文字。訳は 1 つごとに表を引くので覚えておく（値を変えるたびに、同じ文字の図を作り直す）
fn word(k: &str) -> String {
    use std::collections::HashMap;
    thread_local! {
        static JA: std::cell::RefCell<HashMap<String, String>> = Default::default();
    }
    if !lensbench_core::i18n::is_ja() {
        return k.to_string();
    }
    JA.with_borrow_mut(|m| {
        if let Some(t) = m.get(k) {
            return t.clone();
        }
        if m.len() >= WORDS {
            m.clear();
        }
        let t = lensbench_core::i18n::tr(k);
        m.insert(k.to_string(), t.clone());
        t
    })
}

/// 図の記述にする結果
#[derive(Clone, Copy, PartialEq)]
enum Role {
    Now,
    Prev,
    Other,
}

/// 結果の図の記述（今の言語に訳したもの）。結果の世代 gen と言語ごとに 1 度だけ作る（[`FigCache`]）
fn figure_of(
    ui: &Ui,
    (id, cmd, role): (u64, &str, Role),
    gen: u64,
    (out, theirs): (Out<'_>, Option<&FigureCx>),
) -> Option<std::sync::Arc<Figure>> {
    // 系の情報は結果の文書のもの（比べる相手の結果は相手の系から）
    let fx: FigureCx = match theirs {
        Some(f) => f.clone(),
        None => ui
            .data(|d| d.get_temp(egui::Id::unique(FIGURE_CX)))
            .unwrap_or_default(),
    };
    let key = ui.make_persistent_id(("figures", id, cmd, role == Role::Other));
    let cache = crate::card_memo::slot::<egui::mutex::Mutex<FigCache>>(ui.ctx(), id, key);
    // 前の結果の視野・波長の名前は今の系のもので出すので、変わっていれば作り直す
    let want = (gen, lensbench_core::i18n::is_ja(), role == Role::Prev);
    let fig = cache.lock().get(want, &fx, || {
        let def = lensbench_engine::analyses().get(cmd).cloned()?;
        let f = match out.t {
            Some(t) => def.figure(t, &fx),
            None => def.figure(&Typed::json(def.meta().name, out.v.clone()), &fx),
        }?;
        Some(f.localized(&word))
    });
    fig
}

/// 図を描く。図の記述を作れない結果なら false（呼び手は表で見せる）。st の選んだ見方・対数・干渉縞を使う。
/// 比較の基準（変更前の結果 prev か、比べる相手 cmp）があれば重ねる
pub(crate) fn show(
    ui: &mut Ui,
    id: u64,
    gen: u64,
    cmd: &str,
    (out, prev, cmp): (Out<'_>, Option<(Out<'_>, u64)>, Option<Cmp<'_>>),
    st: &mut FigState,
) -> bool {
    let Some(now) = figure_of(ui, (id, cmd, Role::Now), gen, (out, None)) else {
        return false;
    };
    if !now.has_content() {
        return false;
    }
    let other = cmp.and_then(|c| {
        let f = figure_of(ui, (id, cmd, Role::Other), c.gen, (c.out, Some(c.fx)))?;
        Some((f, c))
    });
    let before = match other {
        Some(_) => None,
        None => prev.and_then(|(p, g)| figure_of(ui, (id, cmd, Role::Prev), g, (p, None))),
    };
    // 重ねた図（結果・相手・前の結果が変わったときだけ作る）
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (
            gen,
            other.as_ref().map(|o| (o.1.gen, o.1.name)),
            before.is_some(),
        )
            .hash(&mut h);
        lensbench_core::i18n::is_ja().hash(&mut h);
        h.finish()
    };
    let f = crate::figures::memo(ui, id, ("overlay", id, cmd), key, || {
        let mut f = match (&other, &before) {
            // 重ねて足した文も訳す（訳した文はそのまま残る）
            (Some((o, c)), _) => {
                (now.overlay(o, &Overlay::Other(Text::raw(c.name)))).localized(&word)
            }
            (None, Some(b)) => now.overlay(b, &Overlay::Prev).localized(&word),
            _ => (*now).clone(),
        };
        // 解析の注意は結果から出すので、重ねて増えた分だけ残す
        debug_assert!(f.warnings.starts_with(&now.warnings));
        f.warnings.drain(..now.warnings.len());
        Parts::new(f)
    });
    draw(ui, (id, cmd, key), &f, st)
}

/// スクリプトが渡した図の記述（[`Figure`]、英語の鍵）を描く。gen が変わったら訳し直す。名前 name は図の状態の鍵
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn show_given(
    ui: &mut Ui,
    (id, name): (u64, &str),
    gen: u64,
    f: &Figure,
    st: &mut FigState,
) -> bool {
    let ja = lensbench_core::i18n::is_ja();
    let f = crate::figures::memo(ui, id, ("given", id, name, ja), gen, || {
        let mut f = f.localized(&word);
        // 題の行に印の無い所なので、注意も図の上の文に
        f.notes.append(&mut f.warnings);
        Parts::new(f)
    });
    if !f.content {
        return false;
    }
    // 言語も描いた形の鍵に入れる（切り替えたら字を描き直す）
    draw(ui, (id, name, gen.wrapping_mul(2) + u64::from(ja)), &f, st)
}

/// 描く図: グラフと、字を選んで写せるように egui の部品で出す表（見方ごと）に分けたもの
struct Parts {
    fig: Figure,
    tables: Vec<Vec<Panel>>,
    content: bool,
}

impl Parts {
    fn new(mut fig: Figure) -> Parts {
        let content = fig.has_content();
        let tables = fig.views.iter_mut().map(|v| {
            let (t, g) = std::mem::take(&mut v.panels)
                .into_iter()
                .partition(|p| !p.table.is_empty());
            v.panels = g;
            t
        });
        Parts {
            tables: tables.collect(),
            content,
            fig,
        }
    }
}

/// 図ごとに覚える見え方（拡大した範囲・凡例で隠した系列）
#[derive(Clone, Default)]
struct Shown {
    zoom: Zoom,
    hidden: std::collections::BTreeSet<String>,
}

/// 描いた図の見せ方の選び。カードの題の行（見方）と設定の欄（色の図・スポット）が次のフレームで読む
/// （[`head`]。図の中には操作の行を置かない）
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Head {
    /// 解析
    pub cmd: String,
    /// 見方の名前（視野・量など）。2 つ以上なら題の行で選ぶ
    pub views: Vec<String>,
    /// 今の見方の色の図を対数・干渉縞でも見せられるか
    pub log: bool,
    pub fringes: bool,
    /// スポット図の枠の幅の単位（スポット図でなければ空）
    pub spot: String,
    /// 図を重ねて分かった、比べる相手との違いの注意（訳した文）
    pub notes: Vec<String>,
    /// 非順次の図か（結果に、レイアウト図に重ねる枝があるか）
    pub nsc: Option<bool>,
}

fn head_id(id: u64) -> egui::Id {
    egui::Id::unique(("figure-head", id))
}

/// パネル id が最後に描いた、解析 cmd の図の選び（まだ描いていなければ無し）
pub(crate) fn head(ctx: &egui::Context, id: u64, cmd: &str) -> Option<std::sync::Arc<Head>> {
    ctx.data(|d| d.get_temp::<std::sync::Arc<Head>>(head_id(id)))
        .filter(|h| h.cmd == cmd)
}

/// 描いた図の選びを知らせる。変わったら題の行を描き直す
pub(crate) fn set_head(ui: &Ui, id: u64, h: Head) {
    let was = ui.data(|d| d.get_temp::<std::sync::Arc<Head>>(head_id(id)));
    if was.as_deref() != Some(&h) {
        ui.data_mut(|d| d.insert_temp(head_id(id), std::sync::Arc::new(h)));
        ui.ctx().request_repaint();
    }
}

/// 訳した図の記述を描く（stamp は図の中身の世代）
fn draw(ui: &mut Ui, (id, cmd, stamp): (u64, &str, u64), p: &Parts, st: &mut FigState) -> bool {
    let f = &p.fig;
    if st.view >= f.views.len() {
        st.view = 0;
    }
    let view = st.view;
    let Some(v) = f.views.get(view) else {
        return false;
    };
    let image = v.panels.iter().find_map(|p| p.image.as_ref());
    set_head(
        ui,
        id,
        Head {
            cmd: cmd.to_string(),
            views: match f.views.len() {
                0 | 1 => Vec::new(),
                _ => (f.views.iter())
                    .map(|v| v.label.english().to_string())
                    .collect(),
            },
            log: image.is_some_and(|i| i.log),
            fringes: image.is_some_and(|i| i.fringes),
            spot: String::new(),
            notes: (f.warnings.iter())
                .map(|t| t.english().to_string())
                .collect(),
            nsc: None,
        },
    );
    let tables = &p.tables[view];
    let ask = page_id(id, "ask");
    if ui.data_mut(|d| d.remove_temp::<bool>(ask)).is_some() {
        let salt = graphs_id(ui, (id, cmd, view));
        let shown = ui.data(|d| d.get_temp(salt)).unwrap_or_default();
        let svg = page(p, st, &shown);
        ui.data_mut(|d| d.insert_temp(page_id(id, "svg"), svg));
    }
    let room = ui.available_height();
    let room = if room.is_finite() { room } else { 300.0 };
    let parts = tables.len() + usize::from(!v.panels.is_empty());
    // 1 枚なら残りの高さいっぱい（余らせると、下へ送った文の 1 行目の上の端だけがカードの下に見える）
    let gaps = ui.spacing().item_spacing.y * parts.saturating_sub(1) as f32;
    let h = ((room - gaps) / parts.max(1) as f32).max(120.0);
    let words = f.notes.len() + v.notes.len() > 0;
    if !v.panels.is_empty() || words {
        let h = if v.panels.is_empty() { 0.0 } else { h };
        graphs(ui, (id, cmd, view), stamp, f, h, st);
    }
    for (i, t) in tables.iter().enumerate() {
        table_panel(ui, (id, view, i), t, h);
    }
    true
}

fn page_id(id: u64, what: &str) -> egui::Id {
    egui::Id::unique(("figure-page", what, id))
}

/// 図 id を次に描くとき、紙に刷る SVG も作る（[`take_page`] で受け取る）
pub(crate) fn ask_page(ctx: &egui::Context, id: u64) {
    ctx.data_mut(|d| d.insert_temp(page_id(id, "ask"), true));
}

/// できた紙の図（一度受け取ると消える）
pub(crate) fn take_page(ctx: &egui::Context, id: u64) -> Option<String> {
    ctx.data_mut(|d| {
        d.remove_temp::<bool>(page_id(id, "ask"));
        d.remove_temp(page_id(id, "svg"))
    })
}

/// 今の見方を紙に刷る SVG: 画面の拡大・隠した系列のまま、明るいテーマの色で、値の表も入れる
fn page(p: &Parts, st: &FigState, shown: &Shown) -> String {
    let mut f = p.fig.clone();
    if let (Some(v), Some(t)) = (f.views.get_mut(st.view), p.tables.get(st.view)) {
        // 拡大はグラフの番号で覚えているので、表は後ろに
        v.panels.extend(t.iter().cloned());
    }
    let look = Look {
        view: st.view,
        log: st.psf_log,
        fringes: st.fringe.look(),
        hidden: shown.hidden.clone(),
        full_legend: true,
    };
    let plot = Plot {
        fig: &f,
        look: &look,
        style: lensbench_gui_base::colors::style_plot(false),
    };
    lensbench_engine::report::plot::plot_svg(&plot, &shown.zoom)
}

/// 見方のグラフの見え方（[`Shown`]）を覚える鍵
fn graphs_id(ui: &Ui, salt: (u64, &str, usize)) -> egui::Id {
    ui.make_persistent_id(("graphs", salt))
}

/// 見方のグラフ全部（注意の文・題・凡例も）を、少なくとも高さ h の所に描く
fn graphs(ui: &mut Ui, salt: (u64, &str, usize), stamp: u64, f: &Figure, h: f32, st: &FigState) {
    let id = graphs_id(ui, salt);
    let mut shown: Shown = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    // 画像（コピー・PNG）にも、紙と同じく凡例を全部入れる
    let full_legend = lensbench_gui_kit::image_util::off_screen(ui.ctx());
    let look = |s: &Shown| Look {
        view: salt.2,
        log: st.psf_log,
        fringes: st.fringe.look(),
        hidden: s.hidden.clone(),
        full_legend,
    };
    let style = lensbench_gui_base::colors::style_plot(ui.visuals().dark_mode);
    let mut now = look(&shown);
    let plot = Plot {
        fig: f,
        look: &now,
        style,
    };
    let w = ui.available_width();
    let size = egui::vec2(w, plot.needed(w, h, &mut measure(ui)));
    let (rect, area) = ui.allocate_exact_size(size, Sense::hover());
    lensbench_gui_kit::widgets::name_figure(&area, || plot.words());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let d = drawn(ui, (salt.0, id), stamp, &plot, &shown, rect.size());
    let at = |r: lensbench_draw::geom::Rect2| de::rect(r).translate(rect.min.to_vec2());
    let mut changed = false;
    for (i, (r, name)) in d.toggles.iter().enumerate() {
        let r = ui.interact(at(*r), id.with(("legend", i)), Sense::click());
        r.widget_info(|| {
            let on = !shown.hidden.contains(name);
            egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, name)
        });
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            if !shown.hidden.remove(name) {
                shown.hidden.insert(name.clone());
            }
            changed = true;
        }
    }
    let mut frames = Vec::new();
    let mut read = None;
    for g in &d.graphs {
        let r = ui.interact(
            at(g.rect),
            id.with(("graph", g.panel)),
            Sense::click_and_drag(),
        );
        let free = f.views[salt.2]
            .panels
            .get(g.panel)
            .is_some_and(|p| !p.equal);
        changed |= operate(ui, &r, (&plot, &d, g), (at(g.outer), free), &mut shown.zoom);
        read = read.or(lensbench_gui_kit::image_util::pointed(&r));
        frames.push(r);
    }
    let d = if changed {
        ui.data_mut(|m| m.insert_temp(id, shown.clone()));
        now = look(&shown);
        let plot = Plot {
            fig: f,
            look: &now,
            style,
        };
        drawn(ui, (salt.0, id), stamp, &plot, &shown, rect.size())
    } else {
        d
    };
    let plot = Plot {
        fig: f,
        look: &now,
        style,
    };
    let p = ui.painter_at(rect);
    for g in &d.graphs {
        p.rect_filled(at(g.rect), 0.0, ui.visuals().extreme_bg_color);
    }
    for im in &d.images {
        let tex = texture(ui, (salt, im.panel), stamp, &plot, im.panel);
        let [x, y, w, h] = im.part;
        let uv = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h));
        p.image(tex.id(), at(im.rect), uv, egui::Color32::WHITE);
    }
    let read = read.map(|q| {
        let q = de::v(q - rect.min.to_vec2());
        plot.readout(&d, q, de::vv(rect.size()), &mut measure(ui))
    });
    de::paint2_at(&p, rect.min.to_vec2(), d.prims.clone());
    for r in &frames {
        lensbench_gui_kit::widgets::paint_zoom_tools(ui, r);
    }
    // 値は道具より手前に（道具を指している間は出ない）
    if let Some(prims) = read {
        de::paint2_at(&p, rect.min.to_vec2(), prims);
    }
}

/// グラフ 1 枚の操作を zoom に当てる。変えたら true
fn operate(
    ui: &Ui,
    r: &egui::Response,
    (plot, d, g): (&Plot, &Drawn, &Graph),
    (outer, free): (egui::Rect, bool),
    zoom: &mut Zoom,
) -> bool {
    let off = outer.min.to_vec2() - egui::vec2(g.outer.min.x, g.outer.min.y);
    let was = zoom.get(&g.panel).copied();
    let set = |zoom: &mut Zoom, v: Option<[f64; 4]>| match v {
        Some(v) => zoom.insert(g.panel, v),
        None => zoom.remove(&g.panel),
    };
    let mut pz = plot_tools::pan_zoom(ui, r);
    let mut now = was;
    if lensbench_gui_kit::widgets::fig_nav::history(ui, r, &pz, &mut now) {
        set(zoom, now);
        return now != was;
    }
    let home = [g.x[0], g.x[1], g.y[0], g.y[1]];
    if let Some(v) = plot_tools::axis_range(ui, r, &pz, home) {
        lensbench_gui_kit::widgets::fig_nav::history_push(ui, r, &was);
        set(zoom, Some(v));
        return true;
    }
    if pz.menu == Some(lensbench_gui_kit::widgets::FigMenu::CopyData) {
        if let Some(t) = plot.csv(g.panel) {
            ui.ctx().copy_text(t);
        }
    }
    if free {
        if let Some(a) = plot_tools::axis_bands(ui, r, outer) {
            pz = a;
        }
    }
    if !pz.changes() {
        return false;
    }
    // 図の座標（左上が原点）に
    let o = de::vv(off);
    pz.at = pz.at.map(|p| p - o);
    pz.area = pz.area.map(|a| a.translate(-o));
    plot.navigate(d, zoom, &pz, Some(g.rect.center()));
    zoom.get(&g.panel).copied() != was
}

/// 字の大きさを測る口
pub(crate) fn measure(
    ui: &Ui,
) -> impl FnMut(&str, lensbench_draw::prim::Font) -> lensbench_draw::geom::V2 + '_ {
    |t, f| {
        let g = ui.fonts_mut(|x| x.layout_no_wrap(t.to_owned(), de::font(f), egui::Color32::WHITE));
        de::vv(g.size())
    }
}

/// 塗る形。図・見え方・大きさ・字体が変わったときだけ作る
fn drawn(
    ui: &Ui,
    (owner, id): (u64, egui::Id),
    stamp: u64,
    plot: &Plot,
    shown: &Shown,
    size: egui::Vec2,
) -> std::sync::Arc<Drawn> {
    use std::hash::{Hash, Hasher};
    let mut m = measure(ui);
    let key = {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let l = plot.look;
        (stamp, l.log, l.fringes.map(|f| f.map(f64::to_bits))).hash(&mut h);
        (&shown.hidden, ui.visuals().dark_mode).hash(&mut h);
        for (k, z) in &shown.zoom {
            (k, z.map(f64::to_bits)).hash(&mut h);
        }
        // 字体は後から読まれることがある（画面の倍率でも幅が変わる）
        let font = m("0.8 µm 視野", lensbench_draw::prim::Font::Prop(11.0));
        for x in [size.x, size.y, font.x, font.y] {
            x.to_bits().hash(&mut h);
        }
        h.finish()
    };
    crate::figures::memo(ui, owner, ("drawn", id), key, || {
        plot.draw(&shown.zoom, de::vv(size), &mut m)
    })
}

/// 色の図の画素。値か見せ方が変わったときだけ作り直す
fn texture(
    ui: &Ui,
    salt: ((u64, &str, usize), usize),
    stamp: u64,
    plot: &Plot,
    panel: usize,
) -> std::sync::Arc<egui::TextureHandle> {
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let l = plot.look;
        (stamp, l.log, l.fringes.map(|f| f.map(f64::to_bits))).hash(&mut h);
        h.finish()
    };
    crate::figures::memo(ui, salt.0 .0, ("fig-tex", salt), key, || {
        let im = plot
            .view()
            .and_then(|v| v.panels.get(panel)?.image.as_ref());
        let (w, h, px) = im.map(|i| plot.pixels(i)).unwrap_or_default();
        ui.ctx().load_texture(
            format!("fig-{salt:?}"),
            de::image(w, h, lensbench_draw::raster::unmultiplied(&px)),
            egui::TextureOptions::NEAREST,
        )
    })
}

/// 表のパネル（[`Panel::table`]）: 名前と値の列（比べる相手の値と差の列も。値は選んで写せる）
fn table_panel(ui: &mut Ui, salt: (u64, usize, usize), p: &Panel, h: f32) {
    let area = egui::ScrollArea::both().max_height(h);
    lensbench_gui_kit::widgets::scrolled(ui, area.id_salt(("figure-table-scroll", salt)), |ui| {
        let cols = 2 + p.table.iter().map(|r| r.more.len()).max().unwrap_or(0);
        egui::Grid::new(("figure-table", salt))
            .num_columns(cols)
            .striped(true)
            .spacing([16.0, 2.0])
            .show(ui, |ui| {
                // 見出し（比べる相手の値と差の列があるとき）
                if !p.head.is_empty() {
                    for h in &p.head {
                        ui.label(RichText::new(h.english()).strong());
                    }
                    ui.end_row();
                }
                for r in &p.table {
                    ui.label(r.label.english());
                    for v in std::iter::once(&r.value).chain(&r.more) {
                        ui.add(
                            egui::Label::new(RichText::new(v.english()).monospace())
                                .selectable(true),
                        );
                    }
                    ui.end_row();
                }
            });
    });
}

/// 図の見せ方の欄（設定の中）: 色の図の対数（[`lensbench_analysis::figure::Image::log`]）・干渉縞（[`lensbench_analysis::figure::Image::fringes`]）、スポット図の枠の幅、
/// 非順次の図の見せ方。欄を 1 つも出さなければ false
pub(crate) fn fields(ui: &mut Ui, h: &Head, st: &mut FigState) -> bool {
    use lensbench_gui_kit::widgets::Num;
    if h.log {
        ui.checkbox(&mut st.psf_log, tr("Log (log10)"));
    }
    if h.fringes {
        let f = &mut st.fringe;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut f.on, false, tr("Wavefront"));
            ui.selectable_value(&mut f.on, true, tr("Fringes"))
                .on_hover_text(tr(
                "Interference with the reference sphere (I = (1 + cos 2πΔ)/2, Δ = scale·W + tilt)",
            ));
        });
        if f.on {
            egui::Grid::new("fringes").num_columns(2).show(ui, |ui| {
                let lbl = ui.label(tr("Scale"));
                ui.add(Num::new(&mut f.scale).range(0.0..=10.0))
                    .on_hover_text(tr("Factor applied to the OPD (2 for double pass)"))
                    .labelled_by(lbl.id);
                ui.end_row();
                let lbl = ui.label(tr("Tilt x"));
                ui.add(Num::new(&mut f.xtilt).range(-200.0..=200.0))
                    .on_hover_text(tr("Fringes across the pupil diameter"))
                    .labelled_by(lbl.id);
                ui.end_row();
                let lbl = ui.label(tr("Tilt y"));
                ui.add(Num::new(&mut f.ytilt).range(-200.0..=200.0))
                    .labelled_by(lbl.id);
                ui.end_row();
            });
        }
    }
    if !h.spot.is_empty() {
        crate::plots::box_width(ui, &h.spot, st);
    }
    if let Some(rays) = h.nsc {
        crate::nsc_view::fields(ui, &mut st.nsc, rays, st.view);
    }
    h.log || h.fringes || !h.spot.is_empty() || h.nsc.is_some()
}

#[cfg(test)]
mod tests {
    /// 新しい結果が来たら、今の図だった記述を前の図に使い回す。視野・波長が変わっていれば前の図だけ作り直す
    #[test]
    fn the_previous_figure_is_not_rebuilt() {
        use super::{FigCache, Figure, FigureCx};
        let made = std::cell::Cell::new(0);
        let mut c = FigCache::default();
        let mut get = |gen: u64, prev: bool, wave: f64| {
            let fx = FigureCx {
                wavelengths: vec![wave],
                fields: vec![],
            };
            c.get((gen, false, prev), &fx, || {
                made.set(made.get() + 1);
                Some(Figure::default())
            })
            .expect("figure")
        };
        let one = get(1, false, 0.5);
        for gen in 2..6 {
            // 1 つの結果を何フレームも描く
            for _ in 0..3 {
                get(gen, false, 0.5);
                get(gen - 1, true, 0.5);
            }
        }
        assert_eq!(made.get(), 5, "one figure per result");
        drop(one);
        get(5, false, 0.6);
        assert_eq!(made.get(), 5);
        get(4, true, 0.6);
        assert_eq!(made.get(), 6);
    }
}
