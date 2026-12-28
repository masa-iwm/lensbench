//! 材料の欄（[`material`]）: 種類の選びと、名前の欄か直接指定の数の欄（nd・νd・ΔPgF）。名前の欄（[`glass_edit`]）は、欄の補完
//! （[`lensbench_gui_kit::widgets::name_edit`]）に、ガラスカタログの候補と、カタログに無い名前の ⚠ を足したもの。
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
use lensbench_gui_kit::widgets::{fields, Num};
use lensbench_gui_model::lens_data::{
    glass_check, glass_name, mat_nums, to_mat_kind, with_mat_num, GlassChoice, MatKind, MatNum,
    MatPlace,
};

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
    /// 面の詳細の欄なら、その面
    #[serde(default)]
    pub face: Option<usize>,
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
    face: Option<usize>,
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
        let of = |f: &Field| (f.face, f.k, f.medium);
        self.owner == o.owner && of(self) == of(o)
    }
}

fn desk_id() -> Id {
    Id::unique("lensbench-glass-desk")
}

/// 物 owner（面の詳細ならその面 face）の設定を body で描き、その中のガラスの欄に「カタログで探す…」を付ける。put は欄に入れる名前
pub(crate) fn fields_of(
    ui: &mut Ui,
    (owner, face): (Pick, Option<usize>),
    put: Option<(Field, String)>,
    body: impl FnOnce(&mut Ui),
) -> Drawn {
    let desk = Desk {
        owner,
        face,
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

/// 欄 s の番号を数え、入れる名前があれば入れ（true）、ボタン button（「カタログで探す…」）を出す。右の設定の外の欄では何もしない
fn desk_ui(
    ui: &mut Ui,
    s: &mut String,
    medium: bool,
    button: impl FnOnce(&mut Ui) -> bool,
) -> bool {
    let Some(mut desk) = ui.data(|d| d.get_temp::<Desk>(desk_id())) else {
        return false;
    };
    if !ui.is_enabled() {
        return false;
    }
    let at = Field {
        owner: desk.owner.clone(),
        face: desk.face,
        k: desk.fields.len(),
        medium,
        text: s.clone(),
    };
    let put = desk.put.take_if(|(f, _)| f.same(&at));
    if button(ui) {
        desk.ask = Some(at.clone());
    }
    desk.fields.push(at);
    ui.data_mut(|d| d.insert_temp(desk_id(), desk));
    let Some((_, name)) = put else { return false };
    *s = name;
    true
}

/// 名前の欄の横の「カタログで探す…」
fn search(ui: &mut Ui) -> bool {
    (ui.small_button("🔍"))
        .on_hover_text(tr(
            "Search the glass catalog… (opens the glass list and map)",
        ))
        .accessible_name(tr("Search the glass catalog…"))
        .clicked()
}

/// 直接指定の数の下の「近いガラス」
fn closest(ui: &mut Ui) -> bool {
    (ui.button(tr("Show candidates…")))
        .on_hover_text(tr(
            "Lists the catalog glasses closest to this nd and νd in the glass list, with the merit function when only the glass is changed",
        ))
        .clicked()
}

/// 今の画面のガラスの候補
fn glasses(ui: &Ui) -> Arc<Vec<GlassChoice>> {
    ui.data(|d| d.get_temp(glass_id())).unwrap_or_default()
}

/// 候補が無ければ頼む
fn want(ui: &Ui, glasses: &[GlassChoice]) {
    if glasses.is_empty() {
        ui.data_mut(|d| d.insert_temp(want_id(), true));
    }
}

/// 所 place のガラスの名前の欄。候補はガラスカタログ。モデルガラス nd,νd も受け、間隔の媒質なら屈折率の数も受ける。カタログに無い名前は入らず、理由が出る（[`glass_check`]）
fn glass_edit(ui: &mut Ui, s: &mut String, width: f32, hint: &str, place: MatPlace) -> Response {
    let glasses = glasses(ui);
    let mut t = s.clone();
    let mut r = name_edit(ui, &mut t, width, hint, &glasses, |t| {
        glass_check(t, &glasses, place)
    });
    // 文書に入れるのは、打った字のガラスの名前（文書のガラスカタログに無いガラスは `名前@カタログ`）
    if t != *s {
        *s = glass_name(&t, &glasses, &[]).unwrap_or(t);
    }
    if desk_ui(ui, s, place == MatPlace::Medium, search) {
        r.mark_changed();
    }
    // 候補が無ければ、欄に入ったときに頼む（欄を出しただけではカタログを読まない。表のガラスの欄と同じ）
    if r.has_focus() {
        want(ui, &glasses);
    }
    r
}

/// 材料の欄の決まり
pub(crate) struct Look<'a> {
    pub place: MatPlace,
    /// 名前の欄の名前
    pub name: &'a str,
    /// 種類の欄の名前
    pub kind: &'a str,
    /// 説明（空なら無し）
    pub hint: &'a str,
    /// 名前が空のときに見せる字
    pub empty: &'a str,
}

/// 材料 s の欄: 種類の選びの行（mark は名前の後ろの印）と、名前の行か、直接指定の数の行（nd・νd・ΔPgF か屈折率）。
/// num_mark は数の名前の後ろの印。数の欄で変えたら、その数の番号を返す
pub(crate) fn material(
    ui: &mut Ui,
    s: &mut String,
    look: &Look,
    mark: impl FnOnce(&mut Ui),
    num_mark: &mut dyn FnMut(&mut Ui, &MatNum),
) -> Option<usize> {
    let was = MatKind::of(s);
    fields::row_marked(ui, look.kind, look.hint, mark, |ui, _| {
        let mut to = was;
        // 要素のガラスが空の形（中空のコーナーキューブ）は空気でない
        let shown = match look.place {
            MatPlace::Glass if was == MatKind::Air => look.empty,
            _ => was.label(),
        };
        let r = egui::ComboBox::from_id_salt(("mat-kind", look.name))
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for &k in look.place.kinds() {
                    ui.selectable_value(&mut to, k, k.label());
                }
            });
        r.response.accessible_name(look.kind);
        let glasses = glasses(ui);
        // 開いたときに候補を頼む（種類を替えるときに、今のガラスの値と近いガラスが要る）
        if r.inner.is_some() {
            want(ui, &glasses);
        }
        if to != was {
            match to_mat_kind(s, to, &glasses) {
                Ok(t) => *s = t,
                Err(e) => lensbench_gui_kit::widgets::refuse(ui.ctx(), e),
            }
        }
    });
    // 種類を替えたフレームは前の種類の行のまま（ガラスの欄の番号がずれない）
    if was.named() {
        fields::row(ui, look.name, |ui, lbl| {
            let wide = crate::rows_ui::hint_width(ui, look.empty, 80.0);
            let r = glass_edit(ui, s, wide, look.empty, look.place);
            let r = if look.empty.is_empty() {
                r.labelled_by(lbl)
            } else {
                r
            };
            if !look.hint.is_empty() {
                r.on_hover_text(look.hint);
            }
        });
        return None;
    }
    let mut hit = None;
    for n in was.nums() {
        let Some(v) = mat_nums(s) else { break };
        let mut x = v[n.i];
        fields::row_marked(
            ui,
            n.name(),
            n.hint(),
            |ui| num_mark(ui, n),
            |ui, _| {
                let num = Num::new(&mut x).range(n.min..=n.max);
                let name = format!("{} {}", look.name, n.name());
                ui.add(num.max_decimals(n.decimals)).accessible_name(name);
            },
        );
        if x != v[n.i] {
            *s = with_mat_num(s, n.i, x);
            hit = Some(n.i);
        }
    }
    if !was.nums().is_empty() {
        fields::row(ui, tr("Closest glasses"), |ui, _| {
            desk_ui(ui, s, look.place == MatPlace::Medium, closest);
        });
    }
    hit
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
        let field = |ui: &mut Ui| {
            rect.set(glass_edit(ui, &mut t.borrow_mut(), 80.0, "", MatPlace::Glass).rect);
        };
        frame(&ctx, Vec::new(), field);
        assert!(!take_glass_request(&ctx));
        let p = rect.get().center();
        frame(&ctx, vec![Event::PointerMoved(p)], field);
        for pressed in [true, false] {
            let e = Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(&ctx, vec![e], field);
        }
        assert!(take_glass_request(&ctx));
        assert!(!take_glass_request(&ctx));
        let g = vec![GlassChoice {
            name: "N-BK7".into(),
            ..Default::default()
        }];
        let (glass, face, medium) = (MatPlace::Glass, MatPlace::Face, MatPlace::Medium);
        let ok = |t: &str, g: &[GlassChoice], at| glass_check(t, g, at).is_ok();
        // 読む前（候補が空）は名前なら何でも受ける
        assert!(ok("XX", &[], glass));
        assert!(ok("n-bk7", &g, glass) && ok("1.5,60", &g, glass));
        for t in ["N-BK8", "1.33", "0", "", "0,0", "1,5", "nan"] {
            assert!(!ok(t, &g, glass), "{t}");
        }
        assert!(!ok("0", &[], glass));
        assert!(ok("1.33", &g, medium) && ok("", &g, medium));
        assert!(!ok("0", &g, medium) && !ok("1e999", &g, medium));
        // 面の材料は空気にできる
        assert!(ok("", &g, face) && !ok("1.33", &g, face));
        set_glasses(&ctx, Arc::new(g));
        frame(&ctx, Vec::new(), field);
        assert!(!take_glass_request(&ctx));
    }
}
