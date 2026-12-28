//! 図・グラフの操作の続き（[`super::pan_zoom`] から使う）: 右クリックのメニュー、戻る・進むの履歴を図ごとに持つ所、
//! 図の画像の写し・保存、スクロールの中の図で素のホイールを回したときの案内。決まりは [`lensbench_draw::nav`]

use super::{FigMenu, NavOpts, PanZoom};
use egui::{Response, Ui};
use lensbench_draw::nav::History;
use lensbench_gui_base::i18n::tr;

/// スクロールの中の図で素のホイールを回した: 拡大の仕方を一瞬出す（[`paint_hint`]）
pub(super) fn show_hint(ui: &Ui, resp: &Response) {
    let now = ui.input(|i| i.time);
    ui.data_mut(|dd| dd.insert_temp(hint_id(resp), now));
}

fn hint_id(resp: &Response) -> egui::Id {
    resp.id.with("wheel_hint")
}

/// 案内を出す時間 [s]
const HINT_SECS: f64 = 1.5;

/// スクロールの中の図で素のホイールを回したときの案内（図の上の中ほど）
pub(super) fn paint_hint(ui: &Ui, resp: &Response) {
    let Some(t) = ui.data(|d| d.get_temp::<f64>(hint_id(resp))) else {
        return;
    };
    let left = HINT_SECS - (ui.input(|i| i.time) - t);
    if left <= 0.0 || !ui.rect_contains_pointer(resp.rect) {
        return;
    }
    let p = ui.painter_at(resp.rect);
    let font = egui::FontId::proportional(12.0);
    let col = ui.visuals().strong_text_color();
    let g = p.layout_no_wrap(
        tr("Ctrl+wheel (⌘ on Mac) or pinch to zoom").to_owned(),
        font,
        col,
    );
    let c = egui::pos2(
        resp.rect.center().x,
        resp.rect.top() + 12.0 + g.size().y / 2.0,
    );
    let r = egui::Rect::from_center_size(c, g.size() + egui::vec2(16.0, 8.0));
    p.rect_filled(r, 6.0, ui.visuals().extreme_bg_color.gamma_multiply(0.92));
    p.galley(r.center() - g.size() / 2.0, g, col);
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs_f64(left));
}

/// 右クリックのメニュー。全体・戻る・進む・画像を写す・保存するはここで、軸の範囲とデータは描く側へ返す
pub(super) fn context_menu(resp: &Response, opts: NavOpts, out: &mut PanZoom) {
    crate::widgets::menu::context_menu(resp, |ui| {
        if ui.button(tr("Fit all")).clicked() {
            out.reset = true;
            ui.close();
        }
        if ui.button(tr("Back to the previous view")).clicked() {
            out.back = true;
            ui.close();
        }
        if ui.button(tr("Forward")).clicked() {
            out.forward = true;
            ui.close();
        }
        if opts.graph && ui.button(tr("Axis range…")).clicked() {
            out.menu = Some(FigMenu::AxisRange);
            ui.close();
        }
        ui.separator();
        // 書き出しを止めた図（解析の粗い格子の下書き。[`set_exports`]）は画像・データを写さない
        let on = exports(ui.ctx());
        let why = tr("Coarse grid while editing: copy, save and print wait for the full result");
        let item = |ui: &mut Ui, t: &str| {
            ui.add_enabled(on, egui::Button::new(t))
                .on_disabled_hover_text(why)
        };
        if item(ui, tr("Copy image")).clicked() {
            request_shot(ui.ctx(), resp, true);
            ui.close();
        }
        if item(ui, tr("Save image…")).clicked() {
            request_shot(ui.ctx(), resp, false);
            ui.close();
        }
        if opts.graph && item(ui, tr("Copy data (CSV)")).clicked() {
            out.menu = Some(FigMenu::CopyData);
            ui.close();
        }
    });
}

fn exports_id() -> egui::Id {
    egui::Id::unique("lensbench-fig-exports-off")
}

/// これから描く図の右クリックで画像・データを写せるか（描く前に false、描いた後に true に戻す）
pub fn set_exports(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(exports_id(), !on));
}

fn exports(ctx: &egui::Context) -> bool {
    !ctx.data(|d| d.get_temp::<bool>(exports_id()).unwrap_or(false))
}

fn owner_id() -> egui::Id {
    egui::Id::unique("lensbench-fig-owner")
}

/// これから描く図のあるパネルの番号（右クリックで写す画像に、そのパネルの注意を付けるため。描いた後に None に戻す）
pub fn set_owner(ctx: &egui::Context, id: Option<u64>) {
    ctx.data_mut(|d| d.insert_temp(owner_id(), id));
}

// ---- 戻る・進む ----

/// 戻る・進む（[`History::step`]、履歴は図ごとに egui の一時データ）。図の表示 `view` を pz で変える前に呼ぶ。
/// 戻る・進むなら view を入れ替えて true を返す（このフレームは pz のほかの操作を当てない）
pub fn history<T: Clone + Send + Sync + 'static>(
    ui: &Ui,
    resp: &Response,
    pz: &PanZoom,
    view: &mut T,
) -> bool {
    let id = resp.id.with("view_hist");
    let now = ui.input(|i| i.time);
    let mut h: History<T> = ui.data_mut(|d| d.get_temp(id)).unwrap_or_default();
    let swapped = h.step(pz, view, now);
    ui.data_mut(|d| d.insert_temp(id, h));
    swapped
}

/// pz 以外で表示を変える前（数で決めた軸の範囲など）に、今の表示を覚える（[`History::push`]）
pub fn history_push<T: Clone + Send + Sync + 'static>(ui: &Ui, resp: &Response, view: &T) {
    let id = resp.id.with("view_hist");
    let mut h: History<T> = ui.data_mut(|d| d.get_temp(id)).unwrap_or_default();
    h.push(view);
    ui.data_mut(|d| d.insert_temp(id, h));
}

// ---- 図の画像 ----

/// 図の画像を写す・保存する頼み（全体で 1 つ）。メニューが閉じた後のフレームで画面の写しを頼み、届いたら
/// アプリ（`App::take_shot`）が図の所を切り出す
#[derive(Debug, Clone)]
pub struct FigShot {
    /// 図（Response の id）
    pub fig: egui::Id,
    /// 図のあるパネル（[`set_owner`]）
    pub owner: Option<u64>,
    /// 図の場所（画面の点。毎フレーム新しくする）
    pub rect: egui::Rect,
    /// true なら写す、false なら PNG で保存する
    pub copy: bool,
    /// 写しを頼んだ
    pub requested: bool,
    /// 画面の写しの代わりに、描き直した画像（[`redraw`]）
    pub drawn: Option<std::sync::Arc<egui::ColorImage>>,
}

fn shot_id() -> egui::Id {
    egui::Id::unique("lensbench-fig-shot")
}

fn request_shot(ctx: &egui::Context, resp: &Response, copy: bool) {
    let s = FigShot {
        fig: resp.id,
        owner: ctx.data(|d| d.get_temp(owner_id())).flatten(),
        rect: resp.rect,
        copy,
        requested: false,
        drawn: None,
    };
    ctx.data_mut(|d| d.insert_temp(shot_id(), s));
    ctx.request_repaint();
}

/// この図の写しの頼みがあれば、画面の写しを待たずに `make` で描き直した画像を渡す（図の操作の後に毎フレーム呼ぶ）。
/// 小さく出す図で、画面の写しでは軸の数字の入らない物に
pub fn redraw(ui: &Ui, resp: &Response, make: impl FnOnce() -> egui::ColorImage) {
    let Some(mut s) = pending_shot(ui.ctx()).filter(|s| s.fig == resp.id && s.drawn.is_none())
    else {
        return;
    };
    s.drawn = Some(std::sync::Arc::new(make()));
    ui.ctx().data_mut(|d| d.insert_temp(shot_id(), s));
    ui.ctx().request_repaint();
}

/// 描き直した画像があれば、頼みごと取り出す
pub fn take_drawn(ctx: &egui::Context) -> Option<(FigShot, std::sync::Arc<egui::ColorImage>)> {
    let s = pending_shot(ctx)?;
    let img = s.drawn.clone()?;
    ctx.data_mut(|d| d.remove::<FigShot>(shot_id()));
    Some((s, img))
}

/// この図の写しの頼みがあれば、画面の写しを頼む。写す間は道具・案内を描かないので true
pub(super) fn tick_shot(ui: &Ui, resp: &Response) -> bool {
    let Some(mut s) = pending_shot(ui.ctx()).filter(|s| s.fig == resp.id) else {
        return false;
    };
    s.rect = resp.rect;
    if !s.requested {
        s.requested = true;
        crate::image_util::request_screenshot(ui.ctx());
    }
    ui.ctx().data_mut(|d| d.insert_temp(shot_id(), s));
    true
}

/// 図の写しの頼み（無ければ None）
pub fn pending_shot(ctx: &egui::Context) -> Option<FigShot> {
    ctx.data(|d| d.get_temp::<FigShot>(shot_id()))
}

/// 写す図: パネルの頼み `app`（図の場所, 写すか, 保存の名前）が無ければ、画面の写しを頼み終えた図の右クリックの頼み。
/// 最後の値は図の右クリックの頼みを使ったか（[`clear_shot`] に渡す）
pub fn shot_or(
    ctx: &egui::Context,
    app: Option<(Option<egui::Rect>, bool, String)>,
) -> Option<(Option<egui::Rect>, bool, String, bool)> {
    match app {
        Some((r, copy, name)) => Some((r, copy, name, false)),
        None => pending_shot(ctx)
            .filter(|s| s.requested)
            .map(|s| (Some(s.rect), s.copy, "figure".to_owned(), true)),
    }
}

/// 写しが届いて切り出した後に呼ぶ。図の右クリックの頼みを使ったなら消す。パネルの頼みが同じ写しを使ったなら、
/// 図の頼みは残して次の写しを頼み直す（同じフレームに 2 つの頼みが重なっても片方が消えないように）
pub fn clear_shot(ctx: &egui::Context, used_fig: bool) {
    if used_fig {
        ctx.data_mut(|d| d.remove::<FigShot>(shot_id()));
    } else if let Some(mut s) = pending_shot(ctx).filter(|s| s.requested) {
        s.requested = false;
        ctx.data_mut(|d| d.insert_temp(shot_id(), s));
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 書き出しを止めるのは描く間だけ（既定は写せる）
    #[test]
    fn exports_are_on_unless_turned_off() {
        let ctx = egui::Context::default();
        assert!(exports(&ctx));
        set_exports(&ctx, false);
        assert!(!exports(&ctx));
        set_exports(&ctx, true);
        assert!(exports(&ctx));
    }

    fn requested(ctx: &egui::Context) {
        let s = FigShot {
            fig: egui::Id::unique("fig"),
            owner: None,
            rect: egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(100.0, 50.0)),
            copy: true,
            requested: true,
            drawn: None,
        };
        ctx.data_mut(|d| d.insert_temp(shot_id(), s));
    }

    #[test]
    fn panel_shot_first_keeps_the_figure_shot_for_the_next_screenshot() {
        let ctx = egui::Context::default();
        requested(&ctx);
        // 同じ写しをパネルの頼みが使う: 図の頼みは残り、写しを頼み直す
        let app = Some((None, false, "layout".to_owned()));
        let got = shot_or(&ctx, app).unwrap();
        assert_eq!((got.2.as_str(), got.3), ("layout", false));
        clear_shot(&ctx, got.3);
        let s = pending_shot(&ctx).expect("figure shot kept");
        assert!(!s.requested);
        // 次の写しが届いたら図の頼みを使って消す
        requested(&ctx);
        let got = shot_or(&ctx, None).unwrap();
        assert_eq!((got.0, got.1, got.3), (Some(s.rect), true, true));
        clear_shot(&ctx, got.3);
        assert!(pending_shot(&ctx).is_none());
    }
}
