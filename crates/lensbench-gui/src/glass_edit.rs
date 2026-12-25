//! ガラスの名前の欄: 名前の欄の補完（[`lensbench_gui_kit::widgets::name_edit`]）に、ガラスカタログの候補と、カタログに無い
//! 名前の ⚠ を足したもの。
//!
//! 右の設定の欄には「カタログで探す…」が付き、ガラスの一覧（下の表の区画の「ガラス」）で選んだ名前が戻る（[`fields_of`]）。
//!
//! ガラスの候補は App が画面ごとに egui の記憶に置き（[`set_glasses`]）、欄はそこから読む（要素の欄まで
//! ガラスの一覧を引数で渡さない）。まだ読んでいなければ、欄に入ったときに頼み（[`take_glass_request`]）、App が読む

use std::sync::Arc;

use egui::{Id, Response, Ui};

use lensbench_docedit::selection::Pick;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::widgets::name_edit::name_edit;
use lensbench_gui_model::lens_data::{glass_known, glass_name, GlassChoice};

fn glass_id() -> Id {
    Id::unique("lensbench-glass-names")
}

fn want_id() -> Id {
    Id::unique("lensbench-glass-wanted")
}

/// 画面ごとに App が置くガラスの候補
pub(crate) fn set_glasses(ctx: &egui::Context, glasses: Arc<Vec<GlassChoice>>) {
    ctx.data_mut(|d| d.insert_temp(glass_id(), glasses));
}

/// ガラスの欄が候補を頼んだか（頼みは取り消す）
pub(crate) fn take_glass_request(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(want_id()))
        .unwrap_or(false)
}

/// 右の設定のガラスの欄（ガラスの一覧の「使う」の行き先）
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Field {
    /// 欄のある物
    pub owner: Pick,
    /// その物のガラスの欄の何番目か
    k: usize,
    /// 間隔の媒質の欄
    medium: bool,
    /// 描いたときの欄の字
    pub text: String,
}

/// 右の設定を描く間、ガラスの欄が自分の番号を数え、頼みと返事を受け渡す所（egui の記憶に置く）
#[derive(Debug, Clone, Default)]
struct Desk {
    owner: Pick,
    /// 描いた欄
    fields: Vec<Field>,
    /// 「カタログで探す…」を押した欄
    ask: Option<Field>,
    /// 欄に入れる名前
    put: Option<(Field, String)>,
}

/// 右の設定の 1 回分で分かったこと
#[derive(Default)]
pub(crate) struct Drawn {
    /// 描いたガラスの欄
    fields: Vec<Field>,
    /// 「カタログで探す…」を押した欄
    pub ask: Option<Field>,
    /// 入れる名前の行き先の欄が無かった
    pub lost: bool,
}

impl Drawn {
    /// 「使う」の行き先: 前の行き先 was の欄がまだあればその欄、無ければ初めの玉のガラスの欄。間隔の媒質の欄は
    /// 「カタログで探す…」で頼まれたときだけ（一覧を見ていて押しただけで、空気がガラスで埋まらないように）
    pub(crate) fn keep(self, was: Option<Field>) -> Option<Field> {
        let same = |f: &&Field| was.as_ref().is_some_and(|w| f.same(w));
        let v = &self.fields;
        let glass = v.iter().find(|f| !f.medium);
        v.iter().find(same).or(glass).cloned()
    }
}

impl Field {
    /// ガラスの一覧のボタンの字（name は欄のある物の名前）。間隔の媒質の欄は、そうと分かるように
    pub(crate) fn use_text(&self, name: &str) -> String {
        if self.medium {
            trf("Use for the medium after {}", &[&name])
        } else {
            trf("Use for {}", &[&name])
        }
    }

    /// 字のほかが同じ（同じ欄）
    fn same(&self, o: &Field) -> bool {
        (&self.owner, self.k, self.medium) == (&o.owner, o.k, o.medium)
    }
}

fn desk_id() -> Id {
    Id::unique("lensbench-glass-desk")
}

/// 物 owner の設定を body で描き、その中のガラスの欄に「カタログで探す…」を付ける。put は欄に入れる名前
pub(crate) fn fields_of(
    ui: &mut Ui,
    owner: Pick,
    put: Option<(Field, String)>,
    body: impl FnOnce(&mut Ui),
) -> Drawn {
    let desk = Desk {
        owner,
        put,
        ..Default::default()
    };
    ui.data_mut(|d| d.insert_temp(desk_id(), desk));
    body(ui);
    let desk = (ui.data_mut(|d| d.remove_temp::<Desk>(desk_id()))).unwrap_or_default();
    Drawn {
        fields: desk.fields,
        ask: desk.ask,
        lost: desk.put.is_some(),
    }
}

/// 欄 s の番号を数え、入れる名前があれば入れ（true）、「カタログで探す…」を出す。右の設定の外の欄では何もしない
fn desk_ui(ui: &mut Ui, s: &mut String, medium: bool) -> bool {
    let Some(mut desk) = ui.data(|d| d.get_temp::<Desk>(desk_id())) else {
        return false;
    };
    if !ui.is_enabled() {
        return false;
    }
    let at = Field {
        owner: desk.owner.clone(),
        k: desk.fields.len(),
        medium,
        text: s.clone(),
    };
    let put = desk.put.take_if(|(f, _)| f.same(&at));
    let hit = (ui.small_button("🔍"))
        .on_hover_text(tr(
            "Search the glass catalog… (opens the glass list and map)",
        ))
        .accessible_name(tr("Search the glass catalog…"))
        .clicked();
    if hit {
        desk.ask = Some(at.clone());
    }
    desk.fields.push(at);
    ui.data_mut(|d| d.insert_temp(desk_id(), desk));
    let Some((_, name)) = put else { return false };
    *s = name;
    true
}

/// ガラスの名前の欄。候補はガラスカタログ。モデルガラス nd,νd も受け、medium なら屈折率の数も受ける
/// （間隔の媒質）。カタログに無い名前は ⚠
pub(crate) fn glass_edit(
    ui: &mut Ui,
    s: &mut String,
    width: f32,
    hint: &str,
    medium: bool,
) -> Response {
    let glasses: Arc<Vec<GlassChoice>> = ui.data(|d| d.get_temp(glass_id())).unwrap_or_default();
    let known = |t: &str| glass_known(t, &glasses, medium);
    let unknown = if medium {
        tr("Not in the glass catalogs (write a glass name, a refractive index, or a model glass as nd,νd like 1.5,60)")
    } else {
        tr("Not in the glass catalogs (write a model glass as nd,νd like 1.5,60; add catalogs in File > Catalog folders…)")
    };
    // 文書に入れるのは、打った字のガラスの名前（文書のガラスカタログに無いガラスは `名前@カタログ`）。打っている間は、欄には
    // 打った字のまま出す
    let typed_id = ui.next_auto_id().with("glass_typed");
    let typed: Option<(String, String)> = ui.data_mut(|d| d.remove_temp(typed_id));
    let shown = typed
        .filter(|x| x.1 == *s)
        .map_or_else(|| s.clone(), |x| x.0);
    let mut t = shown.clone();
    let mut r = name_edit(ui, &mut t, width, hint, &glasses, known, unknown);
    if t != shown {
        *s = glass_name(&t, &glasses, &[]).unwrap_or_else(|_| t.clone());
    }
    if r.has_focus() && t != *s {
        ui.data_mut(|d| d.insert_temp(typed_id, (t, s.clone())));
    }
    if desk_ui(ui, s, medium) {
        r.mark_changed();
    }
    // 候補が無ければ、欄に入ったときに頼む（欄を出しただけではカタログを読まない。表のガラスの欄と同じ）
    if r.has_focus() && glasses.is_empty() {
        ui.data_mut(|d| d.insert_temp(want_id(), true));
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, Rect};

    /// 1 フレーム回す
    fn frame(ctx: &egui::Context, events: Vec<Event>, mut body: impl FnMut(&mut Ui)) {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(600.0, 400.0))),
            events,
            ..Default::default()
        };
        let _ = ctx.run_ui(raw, |root| {
            egui::CentralPanel::default().show(root, |ui| body(ui));
        });
    }

    /// ガラスの欄: 出しただけでは頼まず、候補が無いまま欄に入ったら頼む。カタログに無い名前を見分ける
    /// （モデルガラス・媒質の屈折率は受ける）
    #[test]
    fn glass_edit_requests_and_checks_names() {
        let ctx = egui::Context::default();
        let t = std::cell::RefCell::new(String::from("N-BK7"));
        let rect = std::cell::Cell::new(Rect::NOTHING);
        let glass = |ui: &mut Ui| {
            rect.set(glass_edit(ui, &mut t.borrow_mut(), 80.0, "", false).rect);
        };
        frame(&ctx, Vec::new(), glass);
        assert!(!take_glass_request(&ctx));
        let p = rect.get().center();
        frame(&ctx, vec![Event::PointerMoved(p)], glass);
        for pressed in [true, false] {
            let e = Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(&ctx, vec![e], glass);
        }
        assert!(take_glass_request(&ctx));
        assert!(!take_glass_request(&ctx));
        let g = vec![GlassChoice {
            name: "N-BK7".into(),
            ..Default::default()
        }];
        // 読む前（候補が空）は何でも受ける
        assert!(glass_known("XX", &[], false));
        assert!(glass_known("n-bk7", &g, false));
        assert!(glass_known("1.5,60", &g, false));
        assert!(!glass_known("N-BK8", &g, false));
        assert!(!glass_known("1.33", &g, false));
        assert!(glass_known("1.33", &g, true));
        set_glasses(&ctx, Arc::new(g));
        frame(&ctx, Vec::new(), glass);
        assert!(!take_glass_request(&ctx));
    }
}
