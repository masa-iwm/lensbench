//! 組合せをレイアウト図で組む画面（図・要素の欄・寸法）。組合せの値とプロジェクトへの書き出しは lensbench-combo。
//!
//! 図は serve の `layout`（断面の図形・面の頂点・玉の範囲）で描き、要素のブロックの id（= 玉・群の名前）で
//! 図の玉と組合せの要素を結ぶ。間隔は CAD 風の寸法線で示し、選んだときだけ入力欄とスライダーを出す。

use egui::{Color32, Key, Modifiers, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use serde_json::Value;

use crate::doc_view::ViewCache;
use crate::i18n::{n_, tr, trf};
use crate::json_view::fmt_num;
use crate::theme;
/// 組合せの値（要素・系の条件）とプロジェクトへの書き出し
pub(crate) use lensbench_combo::combo::*;

pub(crate) mod beams;
mod custom_lens;
mod element;
mod figure;
pub(crate) mod join;
pub(crate) mod mech;
mod paths;
mod raw;
mod solved_gap;
use custom_lens::semi_edit;
use figure::figure;
#[cfg(test)]
use figure::{cube_of_prism, inside};
use paths::path_select;
pub(crate) use solved_gap::SolvedGap;

/// serve の `layout` の結果
#[derive(Debug, Clone, Default)]
pub(crate) struct LayoutData {
    pub solids: Vec<Solid>,
    /// 像面・物体面などの線
    pub plates: Vec<(String, usize, Vec<[f64; 2]>)>,
    /// 機構部品の名前と、壁の断面の四角
    pub mechs: Vec<(String, Vec<Vec<[f64; 2]>>)>,
    /// 光線の色の番号（1 始まり。視野、構成を重ねたときは構成。機構部品に切られた後ろの部分は
    /// [`crate::layout_rays::FAINT`] の印付き）と点
    pub rays: Vec<(usize, Vec<[f64; 2]>)>,
    /// 重ねた構成の名前（2 つ以上のとき光線は構成ごとの色）
    pub configs: Vec<String>,
    /// 面の頂点 [z, y]
    pub vertices: Vec<Option<[f64; 2]>>,
    pub stop: Option<usize>,
    /// 絞りの面の半径 [mm]（layout の surfaces の semi。無ければ組合せの epd/2）
    pub stop_semi: Option<f64>,
    /// id のあるブロック・群と、その往路の面の範囲（serve の `blocks`。要素の面の範囲は id でここから引く）
    pub blocks: Vec<(String, Vec<[usize; 2]>)>,
    /// xz 面の図（縦は x）。偏心・傾きの操作も x の向き
    pub xz: bool,
    /// 光路に沿って展開した図。光軸に沿う操作だけ（偏心・傾きは向きが裏返る区間があるので止める）
    pub unfold: bool,
    /// 3D 表示の場面（`plane: "3d"`）。このときの solids・rays は空
    pub d3: Option<std::sync::Arc<crate::view3d::Scene3>>,
    /// serve の返事そのもの（図のコピーメニューの JSON・表。[`LayoutData::from_value`] で入れる）
    pub json: std::sync::Arc<Value>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Solid {
    pub mirror: bool,
    pub surfaces: [usize; 2],
    pub pts: Vec<[f64; 2]>,
}

impl LayoutData {
    /// [`LayoutData::parse`] して、返事そのものもコピー用に持つ（複製しない）
    pub(crate) fn from_value(v: Value) -> LayoutData {
        let mut d = LayoutData::parse(&v);
        d.json = std::sync::Arc::new(v);
        d
    }

    pub(crate) fn parse(v: &Value) -> LayoutData {
        let arr = |k: &str| v[k].as_array().cloned().unwrap_or_default();
        let us = |x: &Value| x.as_u64().unwrap_or(0) as usize;
        let configs: Vec<String> = arr("configs")
            .iter()
            .map(|x| x.as_str().unwrap_or_default().to_string())
            .collect();
        let by_cfg = configs.len() > 1;
        let color = v["color"].as_str().unwrap_or_default();
        LayoutData {
            solids: arr("solids")
                .iter()
                .map(|s| Solid {
                    mirror: s["kind"] == "mirror",
                    surfaces: [us(&s["surfaces"][0]), us(&s["surfaces"][1])],
                    pts: pts(&s["pts"]),
                })
                .collect(),
            plates: arr("plates")
                .iter()
                .map(|p| {
                    (
                        p["kind"].as_str().unwrap_or_default().to_string(),
                        us(&p["surface"]),
                        pts(&p["pts"]),
                    )
                })
                // 3D: 像面などは網に（要素と面の対応に像面の番号が要る）
                .chain(
                    arr("meshes")
                        .iter()
                        .filter(|m| !matches!(m["kind"].as_str(), Some("glass" | "mirror")))
                        .map(|m| {
                            (
                                m["kind"].as_str().unwrap_or_default().to_string(),
                                us(&m["surfaces"][0]),
                                Vec::new(),
                            )
                        }),
                )
                .collect(),
            mechs: arr("mechs")
                .iter()
                .map(|m| {
                    (
                        m["name"].as_str().unwrap_or_default().to_string(),
                        m["quads"]
                            .as_array()
                            .map(|a| a.iter().map(pts).collect())
                            .unwrap_or_default(),
                    )
                })
                .collect(),
            rays: arr("rays")
                .iter()
                .flat_map(|r| {
                    let c = crate::layout_rays::ray_class(r, color, by_cfg);
                    crate::layout_rays::split_faint(r, c, pts(&r["pts"]))
                })
                .collect(),
            configs,
            vertices: arr("surfaces")
                .iter()
                .map(|s| {
                    let a = s["vertex"].as_array()?;
                    // 3D の頂点 [x, y, z] は [z, y] に
                    if a.len() == 3 {
                        Some([a[2].as_f64()?, a[1].as_f64()?])
                    } else {
                        Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])
                    }
                })
                .collect(),
            stop: arr("surfaces").iter().position(|s| s["stop"] == true),
            stop_semi: arr("surfaces")
                .iter()
                .find(|s| s["stop"] == true)
                .and_then(|s| s["semi"].as_f64())
                .filter(|r| r.is_finite() && *r > 0.0),
            blocks: block_spans(v),
            xz: v["plane"] == "xz",
            unfold: v["unfold"] == true,
            d3: (v["plane"] == "3d")
                .then(|| std::sync::Arc::new(crate::view3d::Scene3::parse(v, by_cfg))),
            json: Default::default(),
        }
    }

    /// 要素ごとの面の範囲（最初・最後）。要素のブロックの id で serve の `blocks` から引く（前後の面からの推定は
    /// しない）。往路で同じブロックを 2 度通る系は、前の要素より後の通りを当てる
    pub(crate) fn spans_for(&self, ids: &[String], lead_stop: bool) -> Vec<Option<[usize; 2]>> {
        spans_in(&self.blocks, self.stop, ids, lead_stop)
    }

    /// 物体が最初の面より後ろ（虚物体）のとき、入る光を最初の面の前から描く。
    /// 光線の最初の点（後ろの物点）を、最初の面に当たる点から前へ物点までの距離の半分だけ伸ばした点に替え、物体面の線は消す
    pub(crate) fn virtual_object_from_front(&mut self) {
        let (Some(Some(o)), Some(Some(s1))) = (self.vertices.first(), self.vertices.get(1)) else {
            return;
        };
        let d = o[0] - s1[0];
        if d <= 1e-9 {
            return;
        }
        let len = 0.5 * d;
        for (c, p) in &mut self.rays {
            // 機構部品に切られた後ろの部分は物点から始まらない
            if p.len() < 2 || crate::layout_rays::class_of(*c).1 {
                continue;
            }
            let (a, b) = (p[0], p[1]);
            if (a[0] - b[0]).abs() < 1e-12 {
                continue;
            }
            let k = (a[1] - b[1]) / (a[0] - b[0]);
            p[0] = [b[0] - len, b[1] - k * len];
        }
        self.plates.retain(|x| x.0 != "object");
    }

    /// 像面の面の番号
    pub(crate) fn image_surface(&self) -> Option<usize> {
        self.plates.iter().find(|p| p.0 == "image").map(|p| p.1)
    }

    fn image_vertex(&self) -> Option<[f64; 2]> {
        let (_, j, _) = self.plates.iter().find(|p| p.0 == "image")?;
        self.vertices.get(*j).copied().flatten()
    }
}

/// 像面の前の面から近軸の焦点までの空気（光の進む向きに正）。v は像面の前の面までの cardinal の結果: 後側焦点距離
/// `bfl` は面の局所の z（鏡が奇数枚なら像の空間の屈折率が負で、z は光の進む向きと逆）。無限（アフォーカル）なら None
pub(crate) fn paraxial_focus(v: &Value) -> Option<f64> {
    let bfl = v.get("bfl")?.as_f64()?;
    let n = v.pointer("/index/image")?.as_f64()?;
    (bfl.is_finite() && n != 0.0).then(|| if n < 0.0 { -bfl } else { bfl })
}

/// レイアウト図の画面の状態（選んだ要素・寸法）
#[derive(Default)]
pub(crate) struct View {
    /// 選んだ要素（[`View::sel`]・[`View::set_sel`]。変えると [`View::take_moved`] が知らせる）
    sel: Option<usize>,
    /// 最後に描いた図が低い（[`figure::LOW_FIGURE`] 未満。寸法の数字は選んだ・指した要素だけなので案内を替える）
    low: bool,
    /// 選んだ要素を変えた（面の表が受け取るまで）
    moved: bool,
    /// 先頭に自動で置く絞り（要素ではない）を選んだ（[`View::select_lead`]。要素を選ぶと外れる）
    lead: bool,
    /// 足す状態の名前の欄
    pub new_state: String,
    /// 選んだ寸法（要素 k の後の空気。usize::MAX は絞りから最初の要素）
    pub dim: Option<usize>,
    /// ドラッグの始まりの組合せ（ドラッグ中の動きを始まりからの差で決める）
    drag0: Option<(Pos2, Combo)>,
    /// 寸法の数字をその場で書き換え中（寸法、文字、入力欄にフォーカスを渡したか）
    edit: Option<(usize, String, bool)>,
    /// 要素ごとの画面の上の光軸の向き（単位ベクトル、画面の座標）
    axes: Vec<Vec2>,
    /// 要素ごとの画面の上の真ん中（カタログから落としたときの差し込み位置を決める）
    mids: Vec<Option<Pos2>>,
    /// 面の表で見る要素（図の要素をダブルクリックした）
    open: Option<usize>,
    /// ユーザーカタログに保存する要素
    save: Option<usize>,
    /// 図が xz 面（[`LayoutData::xz`]）
    xz: bool,
    /// 偏心・傾きの操作を止める（展開した図・3D）
    fixed: bool,
    /// 3D 表示（矢印キーは図を回す）
    d3: bool,
    /// 2D の図の拡大縮小・移動を使う（レイアウトのパネルの図。カタログのプレビューは使わない）
    pub nav: bool,
    /// 2D の図の拡大率の対数（0 で全体表示）と、画面の上の移動 [pt]
    zoom_log: f32,
    pan: Vec2,
    /// 面の表で選んだ面（図で目立たせる）
    pub hl_surf: Option<usize>,
    /// ポインタの下の玉の面の範囲（開いた系の図のクリックで面の表の行を選ぶ）
    pub hover_surfs: Option<[usize; 2]>,
    /// 面の頂点の画面の位置（開いた系の図へカタログから落とすとき、差し込む間隔を決める）
    pub surf_pos: Vec<Option<Pos2>>,
    /// 図の矩形（図を画像でコピー・保存するときに切り出す）
    pub fig_rect: Option<egui::Rect>,
    /// ソルブ・ピックアップで決まる寸法。図・欄・キーでは変えず、系の今の値を出す
    pub solved: Vec<SolvedGap>,
}

/// カタログの行をレイアウト図へドラッグするときの荷物
pub(crate) struct DropPick(pub Pick);

impl View {
    /// 要素 k の図の上の真ん中（試験の筋書きがポインタで押す）
    #[cfg(test)]
    pub(crate) fn mid(&self, k: usize) -> Option<Pos2> {
        self.mids.get(k).copied().flatten()
    }

    /// 2D の図を画面の点 c を中心に f 倍する（c の下の図の点は動かない）。fit_center は全体表示の中心
    fn zoom_about(&mut self, fit_center: Pos2, c: Pos2, f: f32) {
        let old = self.zoom_log;
        self.zoom_log = (self.zoom_log + f.ln()).clamp(-3.0, 8.0);
        let k = (self.zoom_log - old).exp();
        let o = fit_center + self.pan;
        self.pan = (o - c) * k + c.to_vec2() - fit_center.to_vec2();
    }

    /// 図の縦の向きの偏心の番号（yz 面は y、xz 面は x）
    fn vert(&self) -> usize {
        if self.xz {
            0
        } else {
            1
        }
    }

    /// 図の縦の向きの偏心 d mm と傾き（縦へ光軸を向ける向き）a° を足す。xz 面では y 軸まわりの傾き
    /// （yz 面の x 軸まわりと、画面で同じ向きに回るよう符号を変える）
    /// 状態 st を選んでいれば、その状態の値を変える
    fn nudge(&self, p: &mut Pick, st: Option<&str>, d: f64, a: f64) {
        if self.fixed || (d == 0.0 && a == 0.0) {
            return;
        }
        // 開口・遮蔽の偏心は面の開口の値（状態ごとには変えない）
        let (dec, tilt) = if p.kind == ElemKind::Aperture {
            (&mut p.decenter, &mut p.tilt)
        } else {
            p.place_mut(st)
        };
        if a != 0.0 {
            if self.xz {
                tilt[1] -= a;
            } else {
                tilt[0] += a;
            }
        }
        if d != 0.0 {
            dec[self.vert()] += d;
        }
    }

    /// 画面の向き d（矢印キー・ドラッグ）を、要素 k の光軸に沿う量と、それに垂直な量（画面で光軸の左手、
    /// 折り曲げなしなら上）に分ける
    fn along(&self, k: usize, d: Vec2) -> (f32, f32) {
        let u = self.axes.get(k).copied().unwrap_or(Vec2::X);
        let n = Vec2::new(u.y, -u.x);
        (d.dot(u), d.dot(n))
    }
}

impl View {
    /// 矢印キー dv を、光軸に沿う量か垂直な量のどちらか一方に割り当てる。光軸の画面の向きが横に近ければ
    /// ← → が光軸に沿う（45° ちょうどでも ← →）、縦に近ければ ↑ ↓。符号は画面の向きに合わせる
    fn along_key(&self, k: usize, dv: Vec2) -> (f32, f32) {
        let u = self.axes.get(k).copied().unwrap_or(Vec2::X);
        let horiz = u.x.abs() + 1e-3 >= u.y.abs();
        let (a, n) = self.along(k, dv);
        let on_axis = if horiz { dv.x != 0.0 } else { dv.y != 0.0 };
        if on_axis {
            (a.signum(), 0.0)
        } else {
            (0.0, if n == 0.0 { 1.0 } else { n.signum() })
        }
    }

    /// 選んだ要素
    pub(crate) fn sel(&self) -> Option<usize> {
        self.sel
    }

    /// 選ぶ要素を変える（違えば [`View::take_moved`] で知らせる）
    pub(crate) fn set_sel(&mut self, k: Option<usize>) {
        self.moved |= self.sel != k || self.lead;
        self.sel = k;
        self.lead = false;
    }

    /// 先頭に自動で置く絞りを選ぶ（要素の選択は外す）
    pub(crate) fn select_lead(&mut self) {
        self.set_sel(None);
        self.moved |= !self.lead;
        self.lead = true;
        self.dim = None;
        self.edit = None;
    }

    /// 先頭に自動で置く絞りを選んでいる
    pub(crate) fn lead(&self) -> bool {
        self.lead
    }

    /// 前に聞いてから選んだ要素を変えたか（聞くと消える）
    pub(crate) fn take_moved(&mut self) -> bool {
        std::mem::take(&mut self.moved)
    }

    /// 要素 k を選ぶ
    pub(crate) fn select(&mut self, k: usize) {
        self.set_sel(Some(k));
        self.dim = None;
        self.edit = None;
    }

    pub(crate) fn start_edit(&mut self, combo: &mut Combo, g: usize) {
        let v = gap_get(combo, g).unwrap_or(0.0);
        self.dim = Some(g);
        self.set_sel(None);
        // ソルブで決まる寸法は選ぶだけ（欄に理由を出す）
        if SolvedGap::find(&self.solved, g).is_some() {
            self.edit = None;
            return;
        }
        self.edit = Some((g, fmt_num((v * 1e4).round() / 1e4), false));
    }
}

/// 画面から GUI に頼むこと
#[derive(Clone, Debug)]
pub(crate) enum Act {
    /// カタログのパネルを出す
    Catalog,
    /// 像面を近軸の焦点に合わせる
    Focus,
    /// 今の組合せで系を作る
    Build,
    /// 要素 k の面を面の表で見る（図の要素のダブルクリック）
    Open(usize),
    /// 要素 k（から始まる範囲）をユーザーカタログに保存する
    SaveToCatalog(usize),
}

pub(crate) const STOP_GAP: usize = usize::MAX;

/// 要素を足すボタンの並び・図・選んだ要素の設定
#[allow(clippy::too_many_arguments)]
pub(crate) fn ui(
    ui: &mut Ui,
    combo: &mut Combo,
    data: Option<&LayoutData>,
    view: &mut View,
    auto: &mut bool,
    building: bool,
    accent: Color32,
    paths: &[String],
    views: &ViewCache,
) -> Option<Act> {
    let mut act = None;
    let weak = theme::weak_text(ui.visuals());
    combo.normalize();
    // 要素のパレット: 足すものは 1 つのメニューに（図の高さを取らない）
    const ZMX: [ElemKind; 2] = [ElemKind::Zmx, ElemKind::ZmxRange];
    let mut zmx_start = [false; 2];
    ui.horizontal_wrapped(|ui| {
        crate::widgets::menu::menu_button(ui, trf("+ {}", &[&tr("Add")]), |ui| {
            if ui
                .button(trf("{}…", &[&tr("Catalog element")]))
                .on_hover_text(tr(
                    "Double-click a row in the catalog panel, or drag it onto the layout",
                ))
                .clicked()
            {
                act = Some(Act::Catalog);
                ui.close();
            }
            for k in [
                ElemKind::Lens,
                ElemKind::Plate,
                ElemKind::Mirror,
                ElemKind::Stop,
                ElemKind::Aperture,
                ElemKind::Splitter,
                ElemKind::Surfaces,
            ] {
                if ui.button(k.label()).clicked() {
                    insert(combo, view, Pick::new(k));
                    ui.close();
                }
            }
            ui.separator();
            let hints = [
                tr("The k-th lens of a .zmx"),
                tr("Insert a range of .zmx surfaces as is (default: surface 1 to the one before the image), e.g. a lens under test inside a measurement setup"),
            ];
            for (i, kind) in ZMX.into_iter().enumerate() {
                if ui.button(trf("{}…", &[&kind.label()])).on_hover_text(hints[i]).clicked() {
                    zmx_start[i] = true;
                    ui.close();
                }
            }
        });
        ui.separator();
        if ui
            .add_enabled(
                !combo.is_empty(),
                egui::Button::new(tr("Image at paraxial focus")),
            )
            .on_hover_text(tr("Set the last air gap to where a thin on-axis ray crosses the axis"))
            .clicked()
        {
            act = Some(Act::Focus);
        }
        // 経路を変えたら、選んでいた要素を新しい経路の中で探し直す（無ければ外す）
        let sel_id = view.sel.and_then(|k| combo.ids().get(k).cloned());
        if path_select(ui, combo, paths) {
            view.set_sel(sel_id.and_then(|id| combo.ids().iter().position(|x| *x == id)));
            view.dim = None;
        }
        // 光束の組（名前を付けた経路・部分反射で戻る光束）と面の仕上げ（散乱・反射率）
        if !combo.is_empty() {
            let _ = beams::menu(ui, combo) | beams::finishes::menu(ui, combo);
        }
        ui.checkbox(auto, tr("Rebuild on every change"));
        if (!*auto || (data.is_none() && !building)) && ui.button(tr("▶ Build system")).clicked()
        {
            act = Some(Act::Build);
        }
    });
    // .zmx を選ぶ窓（閉じた後も毎フレーム見る）
    for (i, kind) in ZMX.into_iter().enumerate() {
        let key = format!("combo-zmx-{:?}", kind);
        if let Some(p) = crate::files::open(&key, zmx_start[i], || {
            // lensbench の系（系ファイル・プロジェクトの .json）も取り込める
            crate::files::FileDialog::new()
                .add_filter(tr("System (.zmx / .json)"), &["zmx", "json"])
        }) {
            let mut e = Pick::new(kind);
            e.path = p.display().to_string();
            insert(combo, view, e);
        }
    }
    if !combo.picks.is_empty() {
        ui.horizontal_wrapped(|ui| states_ui(ui, combo, views, view, weak));
        ui.horizontal_wrapped(|ui| groups_ui(ui, combo, weak, None));
    }
    ui.separator();
    if combo.picks.is_empty() {
        let r = ui
            .weak(tr(
                "Add elements to see the layout here (light travels left to right).",
            ))
            .union(ui.allocate_response(ui.available_size(), Sense::hover()));
        if let Some(p) = r.dnd_release_payload::<DropPick>() {
            combo.picks.push(p.0.clone());
            view.set_sel(Some(0));
        } else if r.dnd_hover_payload::<DropPick>().is_some() {
            ui.painter().rect_stroke(
                r.rect,
                4.0,
                Stroke::new(1.5_f32, accent),
                egui::StrokeKind::Inside,
            );
        }
        return act;
    }
    // 図の下に、選んだ要素・寸法の設定。欄の高さは選んだ要素ではなく組合せ全体で決める（選ぶたびに図の高さ＝全体表示の縮尺が変わらないように。
    // 欄に収まらなければスクロール）
    let editor_h = editor_height(combo);
    // 図と設定に残りを分ける（パネルが低くても設定が押し出されないように。横に広く低いと左右に並べる）
    let avail = ui.available_height().max(1.0);
    let (mut top, mut bottom) = crate::split::two(
        ui,
        "combo_fig",
        // 図は少なくとも 200 px
        (
            ((avail - editor_h).max(200.0) / avail).clamp(0.5, 0.85),
            0.6,
        ),
        80.0,
    );
    let ui = &mut top;
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    view.fig_rect = Some(rect);
    crate::widgets::name_figure(&resp, || {
        fig_name(data.as_ref().is_some_and(|d| d.d3.is_some())).to_owned()
    });
    let id = resp.id;
    if resp.clicked() || resp.drag_started() {
        resp.request_focus();
    }
    let focused = resp.has_focus();
    if let Some(d) = data {
        view.nav = true;
        figure(ui, rect, &resp, Some((combo, views)), d, view, accent);
    } else {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            if building {
                tr("Building the system…")
            } else {
                tr("Press \"▶ Build system\" to see the layout")
            },
            egui::FontId::proportional(14.0),
            weak,
        );
    }
    if focused {
        // 矢印キーは図の中で使う（パネルの間の移動に取られない）
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    tab: false,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            )
        });
        keys(ui, combo, view);
        ui.painter().rect_stroke(
            rect,
            4.0,
            Stroke::new(1.0_f32, accent.gamma_multiply(0.6)),
            egui::StrokeKind::Inside,
        );
    }
    // カタログの行を落とす: 一番近い要素の前か後ろへ差し込む
    // 別のウィジェット（カタログの行）をドラッグ中は hover_pos が無いので、ポインタの位置を直に見る
    if let Some(q) = ui.ctx().pointer_latest_pos().filter(|q| rect.contains(*q)) {
        if resp.dnd_hover_payload::<DropPick>().is_some() {
            let at = drop_index(view, q, combo.len());
            drop_marker(ui, rect, view, at, accent);
        }
        if let Some(p) = resp.dnd_release_payload::<DropPick>() {
            let at = drop_index(view, q, combo.len());
            insert_at(combo, view, at, p.0.clone());
        }
    }
    let opened = egui::ScrollArea::both()
        .id_salt("combo_editor")
        .auto_shrink([false, false])
        .show(&mut bottom, |ui| {
            let opened = editor(ui, combo, views, view);
            // 横のスクロールバーが最後の要素に重ならない
            crate::widgets::scroll_gap(ui);
            opened
        })
        .inner;
    if let Some(k) = opened.or(view.open.take()) {
        act = Some(Act::Open(k));
    }
    if let Some(k) = view.save.take() {
        act = Some(Act::SaveToCatalog(k));
    }
    act
}

/// 先頭に自動で置く絞り（図でクリックして選んだ）の設定: 最初の要素までの間隔と、要素にするボタン
/// （径・偏心・傾きを変えるには要素にする。システムの設定の「開口絞り」と同じ）
fn lead_stop_settings(ui: &mut Ui, combo: &mut Combo, view: &mut View) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(tr("Aperture stop")).strong());
        ui.label(tr("Before the first element (automatic)"));
        if let Some(sv) = SolvedGap::find(&view.solved, STOP_GAP) {
            sv.show(ui, tr("Gap"));
        } else {
            let lbl = ui.label(tr("Gap"));
            ui.add(
                crate::widgets::Num::new(&mut combo.stop_gap)
                    .range(0.0..=1e5)
                    .suffix(" mm")
                    .max_decimals(4),
            ).labelled_by(lbl.id);
        }
        if ui
            .button(tr("Make the stop an element"))
            .on_hover_text(tr(
                "Put a \"Stop\" element at the head of the sequence. Drag it in the figure to move it anywhere",
            ))
            .clicked()
        {
            if let Some(k) = combo.make_stop_element() {
                view.select(k);
            }
        }
    });
}

/// 図の下の要素の設定の欄に取る高さ。いちばん高い欄（BS の欄・面の並びの表）に合わせ、どの要素を選んでも同じ
/// （面の並びの表の行は 8 行まで。それより多ければ欄の中でスクロール）
pub(crate) fn editor_height(combo: &Combo) -> f32 {
    let mut bs = false;
    let mut rows = 0;
    for l in combo.all() {
        if let Some(p) = combo.get(&l) {
            bs |= p.kind == ElemKind::Splitter;
            if p.kind == ElemKind::Surfaces {
                rows = rows.max(p.surfs.len() + 1);
            }
        }
    }
    let base = if bs { 200.0 } else { 96.0 };
    base + 24.0 * rows.min(8) as f32
}

/// レイアウト図の AccessKit の名前（2D か 3D か）
fn fig_name(d3: bool) -> &'static str {
    if d3 {
        tr("Layout figure (3D)")
    } else {
        tr("Layout figure (2D)")
    }
}

/// 組合せでない系のレイアウト図（見るだけ。玉・鏡・像面・光線は組合せの図と同じ描き方。カタログの下見）
pub(crate) fn view_only(ui: &mut Ui, d: &LayoutData, h: f32, accent: Color32) {
    // 3D は回す・拡大の操作を受ける
    let sense = if d.d3.is_some() {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), sense);
    crate::widgets::name_figure(&resp, || fig_name(d.d3.is_some()).to_owned());
    if resp.clicked() || resp.drag_started() {
        resp.request_focus();
    }
    let mut view = View::default();
    figure(ui, rect, &resp, None, d, &mut view, accent);
}

/// 落とす位置 q から差し込む番号: 一番近い要素の真ん中より光軸の先なら後ろ、手前なら前
fn drop_index(view: &View, q: Pos2, n: usize) -> usize {
    let near = view
        .mids
        .iter()
        .enumerate()
        .filter_map(|(k, m)| m.map(|m| (k, m)))
        .min_by(|a, b| (a.1 - q).length().total_cmp(&(b.1 - q).length()));
    match near {
        Some((k, m)) => {
            let (u, _) = view.along(k, q - m);
            if u >= 0.0 {
                k + 1
            } else {
                k
            }
        }
        None => n,
    }
    .min(n)
}

/// 差し込む位置の印（前後の要素の真ん中の間の縦線）
fn drop_marker(ui: &Ui, rect: Rect, view: &View, at: usize, accent: Color32) {
    let m = |k: usize| view.mids.get(k).copied().flatten();
    let pos = match (at.checked_sub(1).and_then(m), m(at)) {
        (Some(a), Some(b)) => a + (b - a) / 2.0,
        (Some(a), None) => a + view.axes.get(at - 1).copied().unwrap_or(Vec2::X) * 24.0,
        (None, Some(b)) => b - view.axes.get(at).copied().unwrap_or(Vec2::X) * 24.0,
        (None, None) => rect.center(),
    };
    let k = at.min(view.axes.len().saturating_sub(1));
    let u = view.axes.get(k).copied().unwrap_or(Vec2::X);
    let n = Vec2::new(u.y, -u.x) * 40.0;
    let p = ui.painter_at(rect);
    p.line_segment([pos - n, pos + n], Stroke::new(2.5_f32, accent));
    p.circle_filled(pos, 4.0, accent);
}

/// 経路に沿った at 番目に差し込む。間に入れるときは前の要素の後ろの空気を半分ずつ分ける。差し込んだ番号を返す
pub(crate) fn insert_pick(combo: &mut Combo, at: usize, p: Pick) -> usize {
    combo.insert_chain(at, p)
}

fn insert_at(combo: &mut Combo, view: &mut View, at: usize, p: Pick) {
    let at = insert_pick(combo, at, p);
    view.select(at);
}

fn insert(combo: &mut Combo, view: &mut View, p: Pick) {
    let n = combo.len();
    let at = view.sel.map(|k| k + 1).unwrap_or(n).min(n);
    // 間に入れても空気は分けない（足した要素の後の空気は初めの値）
    let k = combo.insert_chain_with(at, p, false);
    view.set_sel(Some(k));
    view.dim = None;
}

/// キーボード: [ ] で要素を選ぶ、← → で光軸に沿って動かす（寸法を選んでいればその間隔）、↑ ↓ で偏心、
/// Shift+↑ ↓ で傾き、R で反転、Delete で外す、Ctrl+L でロック（表と同じ）、Esc でやめる。刻みは表と同じ。
/// 寸法を選んで数を打てば書き換えを始める（表のセルと同じ）
fn keys(ui: &mut Ui, combo: &mut Combo, view: &mut View) {
    let n = combo.len();
    // 経路に沿った要素（ロックしていない）。ロックは中身だけを止め、動かすのはできる
    let free = |combo: &Combo, k: usize| combo.el(k).is_some_and(|p| !p.locked);
    let ev: Vec<(Key, Modifiers)> = ui.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => Some((*key, *modifiers)),
                _ => None,
            })
            .collect()
    });
    figure::type_to_edit(ui, combo, view);
    for (key, m) in ev {
        // 刻みは表と同じ（widgets::num::key_step）。Shift は傾きに使う所では刻みに数えない
        let step = crate::widgets::num::key_step(m, false);
        let fine = crate::widgets::num::key_step(Modifiers { shift: false, ..m }, false);
        match key {
            Key::OpenBracket if n > 0 => {
                view.set_sel(Some(view.sel.map(|k| (k + n - 1) % n).unwrap_or(n - 1)));
                view.dim = None;
            }
            Key::CloseBracket if n > 0 => {
                view.set_sel(Some(view.sel.map(|k| (k + 1) % n).unwrap_or(0)));
                view.dim = None;
            }
            Key::Escape => {
                view.set_sel(None);
                view.dim = None;
            }
            Key::Enter | Key::F2 => {
                if let Some(g) = view.dim {
                    view.start_edit(combo, g);
                }
            }
            // PageUp/PageDown は選んだ寸法を矢印の 10 倍で増減する（表と同じ）
            Key::PageUp | Key::PageDown if view.dim.is_some() => {
                let d = crate::widgets::num::PAGE * if key == Key::PageUp { step } else { -step };
                if let Some(v) = view.dim.and_then(|g| gap_mut(combo, &view.solved, g)) {
                    *v = (*v + d).max(0.0);
                }
            }
            // 3D 表示では矢印キーは図を回す（view3d）
            Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown if !view.d3 => {
                // 画面の向き
                let dv = match key {
                    Key::ArrowLeft => Vec2::new(-1.0, 0.0),
                    Key::ArrowRight => Vec2::new(1.0, 0.0),
                    Key::ArrowUp => Vec2::new(0.0, -1.0),
                    _ => Vec2::new(0.0, 1.0),
                };
                if let Some(g) = view.dim {
                    // 寸法: 右・上で広げる
                    let d = if dv.x > 0.0 || dv.y < 0.0 {
                        step
                    } else {
                        -step
                    };
                    if let Some(v) = gap_mut(combo, &view.solved, g) {
                        *v = (*v + d).max(0.0);
                    }
                } else if let Some(k) = view
                    .sel
                    .filter(|&k| combo.el(k).is_some_and(|p| !p.fixed()))
                {
                    // 要素: 光軸に近い向きの矢印（光軸が斜めでも ← → か ↑ ↓ のどちらか一方）で光軸に沿って
                    // 動かし、もう一方で偏心（Shift で傾き）
                    let (a, n) = view.along_key(k, dv);
                    if a != 0.0 {
                        if !view.before_solved(k) {
                            combo.shift(k, step * a.signum() as f64);
                        }
                    } else {
                        let d = fine * n.signum() as f64;
                        let st = combo.active_state().map(str::to_string);
                        let Some(p) = combo.el_mut(k) else { continue };
                        if m.shift {
                            view.nudge(p, st.as_deref(), 0.0, d * 10.0);
                        } else if p.kind != ElemKind::Mirror && p.kind != ElemKind::Stop {
                            view.nudge(p, st.as_deref(), d, 0.0);
                        }
                    }
                }
            }
            Key::L if m.command => {
                if let Some(p) = view.sel.and_then(|k| combo.el_mut(k)) {
                    p.locked = !p.locked;
                }
            }
            Key::R if m.is_none() => {
                if let Some(p) = view
                    .sel
                    .filter(|&k| free(combo, k))
                    .and_then(|k| combo.el_mut(k))
                    .filter(|p| p.can_reverse())
                {
                    p.reversed = !p.reversed;
                }
            }
            Key::F if m.is_none() => {
                if let Some(p) = view
                    .sel
                    .filter(|&k| free(combo, k))
                    .and_then(|k| combo.el_mut(k))
                    .filter(|p| p.kind == ElemKind::Splitter)
                {
                    p.bs_mut().bs_flip = !p.bs_mut().bs_flip;
                }
            }
            Key::Delete => {
                // 外すのは中身だけのロック（カタログの玉の既定）でもできる。「位置も」ロックした要素は外さない
                if let Some(k) = view
                    .sel
                    .filter(|&k| combo.el(k).is_some_and(|p| !p.fixed()))
                {
                    combo.remove_chain(k);
                    view.set_sel(None);
                    view.dim = None;
                }
            }
            _ => {}
        }
    }
}

/// 寸法 g の今の値（今の状態の値）
fn gap_get(combo: &Combo, g: usize) -> Option<f64> {
    if g == STOP_GAP {
        Some(combo.stop_gap)
    } else {
        combo.gap_after_val(g)
    }
}

/// 寸法 g（経路に沿った要素 g の後の空気、[`STOP_GAP`] は絞りから最初の要素）。ソルブで決まる寸法（solved）は
/// 変えない（組合せの値を変えても系ではソルブが値を決め直すので、変えたように見えて図が変わらない）
fn gap_mut<'a>(combo: &'a mut Combo, solved: &[SolvedGap], g: usize) -> Option<&'a mut f64> {
    if SolvedGap::find(solved, g).is_some() {
        None
    } else if g == STOP_GAP {
        Some(&mut combo.stop_gap)
    } else if combo.el(g).is_some_and(|p| p.fixed()) {
        // 位置もロックした要素の後の間隔は変えない
        None
    } else {
        combo.gap_after(g)
    }
}

/// 面の表で選んだ要素 k（ブロック）の設定。図の下の欄と同じで、置き方（偏心 x・y、傾き x・y・z）まで全部出す
pub(crate) fn block_settings(ui: &mut Ui, combo: &mut Combo, k: usize) {
    element::element_settings(ui, combo, k, element::Detail::Full, |_, _| {});
}

const ROLES: [(&str, &str); 4] = [
    ("", n_("No role")),
    ("zoom", n_("Zoom")),
    ("focus", n_("Focus")),
    ("fixed", n_("Fixed")),
];

fn role_combo(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, role: &mut String) {
    let cur = ROLES
        .iter()
        .find(|r| r.0 == role.as_str())
        .map_or(role.clone(), |r| tr(r.1).to_string());
    egui::ComboBox::from_id_salt(id)
        .selected_text(cur)
        .show_ui(ui, |ui| {
            for (k, name) in ROLES {
                ui.selectable_value(role, k.to_string(), tr(name));
            }
        })
        .response
        .accessible_name(tr("Role"));
}

/// .zmx の取り込みの玉モードの群（玉の境を手で直す）
fn zgroups_ui(ui: &mut Ui, p: &mut Pick, weak: Color32) {
    ui.label(RichText::new(tr("Lens groups")).color(weak))
        .on_hover_text(tr(
        "Group .zmx surfaces from–to into one group (lens/group parameters). Without groups, one per lens automatically",
    ));
    let mut remove = None;
    let path = p.path.clone();
    for (i, g) in p.zmx_mut().zgroups.iter_mut().enumerate() {
        ui.add(
            crate::widgets::Num::new(&mut g.from)
                .range(1..=9999)
                .prefix(tr("Surface ")),
        );
        let lbl = ui.label("〜");
        ui.add(crate::widgets::Num::new(&mut g.to).range(1..=9999))
            .labelled_by(lbl.id);
        ui.add(
            egui::TextEdit::singleline(&mut g.name)
                .hint_text(tr("Name"))
                .desired_width(50.0),
        );
        role_combo(ui, ("zg_role", path.as_str(), i), &mut g.role);
        if ui.small_button("✖").on_hover_text(tr("Remove")).clicked() {
            remove = Some(i);
        }
    }
    if let Some(i) = remove {
        p.zmx_mut().zgroups.remove(i);
        crate::state_table::zgroup_removed(p, i);
    }
    if ui.small_button(tr("+ Group")).clicked() {
        let from = p
            .zmx()
            .zgroups
            .last()
            .map_or(p.zmx().range[0].max(1), |g| g.to + 1);
        p.zmx_mut().zgroups.push(ZGroup {
            from,
            to: from,
            ..Default::default()
        });
    }
}

/// 群の役割と移動。群の名前は要素の設定の「群」で付ける。状態を選んでいれば移動はその状態の値。
/// only はその群だけ（面の表の要素の設定: 要素の入っている群）
fn groups_ui(ui: &mut Ui, combo: &mut Combo, weak: Color32, only: Option<&[String]>) {
    let mut names = combo.group_names();
    let ids: Vec<String> = combo.ids_all().into_iter().map(|x| x.1).collect();
    crate::state_table::drop_unused_groups(combo, &names);
    if let Some(o) = only {
        names.retain(|n| o.contains(n));
    }
    if names.is_empty() {
        return;
    }
    let st = combo.active_state().map(str::to_string);
    ui.label(RichText::new(tr("Group")).small().color(weak));
    for n in names {
        if ids.contains(&n) {
            ui.label(
                RichText::new(trf(
                    "{} is the same as an element name (not grouped)",
                    &[&n],
                ))
                .color(ui.visuals().warn_fg_color),
            );
            continue;
        }
        if !combo.groups.iter().any(|d| d.name == n) {
            combo.groups.push(GroupDef {
                name: n.clone(),
                ..Default::default()
            });
        }
        let d = combo.groups.iter_mut().find(|d| d.name == n).unwrap();
        ui.label(RichText::new(&n).strong());
        role_combo(ui, ("g_role", n.as_str()), &mut d.role);
        let cur = st
            .as_deref()
            .and_then(|s| d.state_shift.get(s).copied())
            .unwrap_or(d.shift);
        let mut x = cur;
        ui.add(
            crate::widgets::Num::new(&mut x)
                .max_decimals(4)
                .prefix(tr("Shift "))
                .suffix(" mm"),
        )
        .on_hover_text(tr(
            "Positive along the light. Added to the gap before and subtracted from the gap after",
        ));
        if x != cur {
            match st.as_deref() {
                Some(s) => {
                    d.state_shift.insert(s.to_string(), x);
                }
                None => d.shift = x,
            }
        }
        ui.add_space(8.0);
    }
}

/// 状態（多重構成に当たるプロジェクトの states）を選ぶ・足す・消す。状態を選ぶと、要素の ON/OFF と
/// 後の空気（図の寸法・要素の設定）はその状態の値を変える
fn states_ui(ui: &mut Ui, combo: &mut Combo, views: &ViewCache, view: &mut View, weak: Color32) {
    let lbl = ui.label(RichText::new(tr("State")).small().color(weak));
    let cur = combo.active_state().map(str::to_string);
    egui::ComboBox::from_id_salt("combo_state")
        .selected_text(cur.clone().unwrap_or_else(|| tr("Base").into()))
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut combo.state, None, tr("Base"));
            for n in combo.states.clone() {
                ui.selectable_value(&mut combo.state, Some(n.clone()), n);
            }
        })
        .response
        .labelled_by(lbl.id)
        .on_hover_text(tr(
            "Each state can change element ON/OFF, following air, decenter and tilt, the BS path and system settings (aperture, fields, wavelengths, object distance and so on), e.g. inserting a measurement system or zooming. Base is the system with no state selected",
        ));
    let r = ui
        .add(
            egui::TextEdit::singleline(&mut view.new_state)
                .hint_text(tr("State name"))
                .desired_width(90.0),
        )
        .accessible_name(tr("State name"));
    let name = view.new_state.trim().to_string();
    let ok = !name.is_empty() && !combo.states.contains(&name);
    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let add = ui
        .add_enabled(ok, egui::Button::new(tr("+ State")))
        .clicked();
    if ok && (add || enter) {
        combo.states.push(name.clone());
        combo.state = Some(name);
        view.new_state.clear();
    }
    if let Some(n) = cur {
        if ui
            .button("✖")
            .on_hover_text(trf("Delete state {}", &[&n]))
            .clicked()
        {
            combo.remove_state(&n);
        }
    }
    // OFF の要素は図に出ないので、ここから選ぶ（ON に戻すなど）
    let dv = views.get(combo);
    let off: Vec<usize> = (0..dv.len()).filter(|&k| !dv.rows[k].on()).collect();
    if !off.is_empty() {
        ui.separator();
        ui.label(RichText::new(tr("OFF")).small().color(weak));
        for k in off {
            if ui
                .selectable_label(view.sel == Some(k), dv.label(k))
                .on_hover_text(tr(
                    "Select an OFF element (turn it back ON in the settings below)",
                ))
                .clicked()
            {
                view.set_sel(Some(k));
                view.dim = None;
            }
        }
    }
}

/// 要素の ON/OFF・OFF の残し方・鏡の往路を戻る。状態 st を選んでいれば ON/OFF と後の空気はその状態の値。k は欄の id
/// groups は組合せにある群の名前（群の欄の補完）
pub(crate) fn onoff_ui(
    ui: &mut Ui,
    p: &mut Pick,
    st: Option<&str>,
    k: usize,
    weak: Color32,
    groups: &[String],
) {
    if p.kind.has_on() {
        let mut on = p.on_in(st);
        let hint = match st {
            Some(n) => trf(
                "ON/OFF in state {} (an OFF element is left out of the system)",
                &[&n],
            ),
            None => {
                tr("An OFF element is left out of the system (insert/remove optics)").to_string()
            }
        };
        if ui.checkbox(&mut on, "ON").on_hover_text(hint).changed() {
            match st {
                Some(n) => {
                    p.state_on.insert(n.to_string(), on);
                }
                None => p.on = on,
            }
        }
        if p.kind.has_off_mode() {
            egui::ComboBox::from_id_salt(("off_mode", k))
                .selected_text(if p.off_air {
                    tr("OFF leaves air")
                } else {
                    tr("OFF collapses")
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut p.off_air, false, tr("OFF collapses"));
                    ui.selectable_value(&mut p.off_air, true, tr("OFF leaves air"));
                })
                .response
                .accessible_name(tr("When OFF"));
        }
    }
    // 群
    ui.label(RichText::new(tr("Group")).color(weak));
    // 入れ子の群は外から内へ「/」で区切る（G1/G2）
    let mut text = p.group.join("/");
    let r = crate::widgets::name_edit::name_edit(ui, &mut text, 60.0, tr("Off"), groups, |_| true, "").on_hover_text(tr(
        "Consecutive elements with the same name form one group (role and shift below, or under Groups in the Layout panel). Nested groups go from outer to inner separated by / (G1/G2). In Lens Data, select surfaces with Shift and right-click to make a group",
    ));
    if r.changed() {
        p.group = crate::combo_groups::group_path_of(&text);
    }
    if p.kind == ElemKind::ZmxRange {
        zgroups_ui(ui, p, weak);
    }
    if let Some(n) = st {
        let own = p.has_state_values(n);
        if own {
            ui.label(
                RichText::new(trf("Values of state {}", &[&n]))
                    .small()
                    .color(weak),
            );
            if ui
                .small_button(tr("Use base values"))
                .on_hover_text(tr(
                    "Drop the ON/OFF, following air, decenter, tilt and configuration changed in this state",
                ))
                .clicked()
            {
                p.clear_state(n);
            }
        }
    }
}

/// 偏心（番号 dec）・傾き（番号 tilt）の欄。状態 st を選んでいれば、変えたときだけその状態の値にする
fn place_ui(ui: &mut Ui, p: &mut Pick, st: Option<&str>, dec: &[usize], tilt: &[usize]) {
    let was = p.place_in(st);
    let mut pl = was;
    const DEC: [&str; 2] = [n_("Decenter x"), n_("Decenter y")];
    const TILT: [&str; 3] = [n_("Tilt x"), n_("Tilt y"), n_("Tilt z")];
    for &i in dec {
        num(ui, tr(DEC[i]), &mut pl.decenter[i], " mm");
    }
    for &i in tilt {
        num(ui, tr(TILT[i]), &mut pl.tilt[i], "°");
    }
    if pl != was {
        let (d, t) = p.place_mut(st);
        *d = pl.decenter;
        *t = pl.tilt;
    }
}

/// 要素の数の欄（名前と値）
fn num(ui: &mut Ui, label: &str, v: &mut f64, unit: &str) {
    num_in(ui, label, v, unit, f64::NEG_INFINITY);
}

/// 下限のある数の欄（厚さ ≥ 0・半径 > 0 など。負や 0 を入れて系を作る段で誤りにしない）
fn num_in(ui: &mut Ui, label: &str, v: &mut f64, unit: &str, min: f64) {
    let weak = theme::weak_text(ui.visuals());
    let lbl = ui.label(RichText::new(label).color(weak));
    ui.add(
        crate::widgets::Num::new(v)
            .max_decimals(4)
            .range(min..=f64::INFINITY)
            .suffix(unit),
    )
    .labelled_by(lbl.id);
}

/// 要素の種類ごとの欄（寸法・ガラス・膜など）
fn kind_fields(
    ui: &mut Ui,
    p: &mut Pick,
    st: Option<&str>,
    k: usize,
    weak: Color32,
    coats: &[String],
) {
    match p.kind {
        ElemKind::Lens if p.surfs.len() >= 2 => {
            ui.label(
                RichText::new(trf(
                    "{} surfaces (edit them in the Lens Data table)",
                    &[&p.surfs.len()],
                ))
                .color(weak),
            );
        }
        ElemKind::Lens => {
            num(ui, "R1", &mut p.custom_mut().r1, " mm");
            num(ui, "R2", &mut p.custom_mut().r2, " mm");
            num_in(ui, tr("Thickness"), &mut p.custom_mut().t, " mm", 0.0);
            ui.label(RichText::new(tr("Glass")).color(weak));
            crate::widgets::name_edit::glass_edit(ui, &mut p.custom_mut().glass, 70.0, "", false);
            {
                let mut auto = p.custom().semi_auto;
                semi_edit(ui, &mut p.semi, &mut auto);
                p.custom_mut().semi_auto = auto;
            }
            if ui
                .button(tr("+ Surface"))
                .on_hover_text(tr(
                    "Add surfaces for a cemented doublet, triplet, etc. (edit them in the Lens Data table)",
                ))
                .clicked()
            {
                let mut rows = p.lens_rows();
                rows[1].t = 2.0;
                rows[1].glass = "N-SF5".into();
                rows.push(SurfRow {
                    radius: -2.0 * p.custom().r2,
                    semi: p.semi,
                    ..Default::default()
                });
                p.surfs = rows;
            }
        }
        ElemKind::Surfaces => {
            ui.label(
                RichText::new(trf("{} surfaces (table below)", &[&p.surfs.len()])).color(weak),
            );
        }
        ElemKind::ZmxRange => {
            let lbl = ui.label(RichText::new(tr("Surface")).color(weak));
            ui.add(crate::widgets::Num::new(&mut p.zmx_mut().range[0]).range(0..=9999))
                .on_hover_text(tr("First surface to import (0 is surface 1)"))
                .labelled_by(lbl.id);
            let lbl = ui.label("〜");
            ui.add(crate::widgets::Num::new(&mut p.zmx_mut().range[1]).range(0..=9999))
                .on_hover_text(tr("Last surface to import (0 is the one before the image)"))
                .labelled_by(lbl.id);
            ui.label(RichText::new(tr("Config")).color(weak));
            let mut cfg = p.config_in(st);
            let hint = match st {
                Some(n) => trf("Multi-configuration number of the .zmx in state {}", &[&n]),
                None => tr("Multi-configuration number of the .zmx").to_string(),
            };
            if ui
                .add(crate::widgets::Num::new(&mut cfg).range(1..=999))
                .on_hover_text(hint)
                .changed()
            {
                match st {
                    Some(n) => {
                        p.zmx_mut().state_config.insert(n.to_string(), cfg);
                    }
                    None => p.zmx_mut().config = cfg,
                }
            }
        }
        ElemKind::Plate => {
            num_in(ui, tr("Thickness"), &mut p.custom_mut().t, " mm", 0.0);
            ui.label(RichText::new(tr("Glass")).color(weak));
            crate::widgets::name_edit::glass_edit(ui, &mut p.custom_mut().glass, 70.0, "", false);
            {
                let mut auto = p.custom().semi_auto;
                semi_edit(ui, &mut p.semi, &mut auto);
                p.custom_mut().semi_auto = auto;
            }
        }
        ElemKind::Mirror => {
            let row = p.mirror_row().is_some();
            if row {
                ui.label(tr("Shape, semi-diameter and coating as a system file row"));
            } else {
                num(ui, "R", &mut p.mirror_mut().radius, " mm");
            }
            place_ui(ui, p, st, &[], &[0, 1]);
            if !row {
                num_in(ui, tr("Semi-diameter"), &mut p.semi, " mm", 0.001);
                crate::coat_defs::coat_edit(ui, &mut p.coat, weak, coats);
            }
            ui.checkbox(&mut p.mirror_mut().back, tr("Return along the path")).on_hover_text(tr(
                "Light reflected by the mirror returns along its path (double pass, end of an interferometer arm). Inside a BS branch, the returning light splits again at the BS",
            ));
        }
        ElemKind::Stop => raw::block_num(ui, tr("Semi-diameter"), p, "semi", " mm", 0.001),
        ElemKind::Aperture => {
            egui::ComboBox::from_id_salt(("ap_shape", k))
                .selected_text(p.ap_mut().shape.label())
                .show_ui(ui, |ui| {
                    for a in [
                        ApShape::Circle,
                        ApShape::Rect,
                        ApShape::Ellipse,
                        ApShape::Obscuration,
                        ApShape::Spider,
                    ] {
                        ui.selectable_value(&mut p.ap_mut().shape, a, a.label());
                    }
                })
                .response
                .accessible_name(tr("Aperture shape"));
            match p.ap_mut().shape {
                ApShape::Circle | ApShape::Obscuration => {
                    num_in(ui, tr("Inner radius"), &mut p.ap_mut().min, " mm", 0.0);
                    num_in(ui, tr("Outer radius"), &mut p.semi, " mm", 0.001);
                }
                ApShape::Rect | ApShape::Ellipse => {
                    num_in(
                        ui,
                        tr("Half width x"),
                        &mut p.ap_mut().half[0],
                        " mm",
                        0.001,
                    );
                    num_in(
                        ui,
                        tr("Half width y"),
                        &mut p.ap_mut().half[1],
                        " mm",
                        0.001,
                    );
                }
                ApShape::Spider => {
                    num_in(
                        ui,
                        tr("Arm width (full)"),
                        &mut p.ap_mut().spider_width,
                        " mm",
                        0.0,
                    );
                    let mut n = p.ap_mut().spider_arms as f64;
                    num(ui, tr("Number of arms"), &mut n, "");
                    p.ap_mut().spider_arms = n.round().clamp(1.0, 360.0) as u32;
                    // 腕は無限に伸びる。図ではこの半径まで描く
                    num_in(ui, tr("Drawn radius"), &mut p.semi, " mm", 0.001);
                }
            }
            num(ui, tr("Decenter x"), &mut p.decenter[0], " mm");
            num(ui, tr("Decenter y"), &mut p.decenter[1], " mm");
        }
        ElemKind::Splitter => {
            let was = p.bs_mut().form;
            egui::ComboBox::from_id_salt(("bs_form", k))
                .selected_text(p.bs_mut().form.label())
                .show_ui(ui, |ui| {
                    for f in [BsForm::Cube, BsForm::Plate, BsForm::Ideal] {
                        ui.selectable_value(&mut p.bs_mut().form, f, f.label());
                    }
                })
                .response
                .accessible_name(tr("Beam splitter form"));
            if p.bs_mut().form != was {
                // 形を変えたら寸法を形の初めの値に
                match p.bs_mut().form {
                    BsForm::Cube => p.bs_mut().size = 12.7,
                    BsForm::Plate => p.bs_mut().size = 1.0,
                    BsForm::Ideal => {}
                }
            }
            match p.bs_mut().form {
                BsForm::Cube => num_in(ui, tr("Size"), &mut p.bs_mut().size, " mm", 0.001),
                BsForm::Plate => num_in(ui, tr("Thickness"), &mut p.bs_mut().size, " mm", 0.0),
                BsForm::Ideal => {}
            }
            if p.bs_mut().form != BsForm::Ideal {
                ui.label(RichText::new(tr("Glass")).color(weak));
                crate::widgets::name_edit::glass_edit(ui, &mut p.bs_mut().glass, 70.0, "", false);
            }
            if p.bs_mut().form != BsForm::Cube {
                num_in(ui, tr("Semi-diameter"), &mut p.semi, " mm", 0.001);
            }
            let mut mode = p.split_mode();
            egui::ComboBox::from_id_salt(("bs_split", k))
                .selected_text(mode.label())
                .show_ui(ui, |ui| {
                    for m in [BsSplit::Ratio, BsSplit::Coat, BsSplit::Pbs] {
                        ui.selectable_value(&mut mode, m, m.label());
                    }
                })
                .response
                .accessible_name(tr("Split"))
                .on_hover_text(tr("Splitting face: polarization-independent ratio, coating, or ideal polarizing BS"));
            p.bs_mut().split = Some(mode);
            match mode {
                BsSplit::Ratio => {
                    ui.add(
                        crate::widgets::Num::new(&mut p.bs_mut().ratio)
                            .range(0.0..=1.0)
                            .prefix("T "),
                    )
                    .accessible_name(tr("Transmittance"));
                }
                BsSplit::Coat => crate::coat_defs::coat_edit(ui, &mut p.coat, weak, coats),
                BsSplit::Pbs => {
                    ui.add(
                        crate::widgets::Num::new(&mut p.bs_mut().pbs[0])
                            .range(0.0..=1.0)
                            .prefix("Tp "),
                    )
                    .accessible_name("Tp");
                    ui.add(
                        crate::widgets::Num::new(&mut p.bs_mut().pbs[1])
                            .range(0.0..=1.0)
                            .prefix("Ts "),
                    )
                    .accessible_name("Ts");
                }
            }
            ui.checkbox(&mut p.arm_r, tr("Follow reflected arm"))
                .on_hover_text(tr(
                    "Port to take when the path has no letter for this BS (default: transmitted)",
                ));
            ui.checkbox(&mut p.bs_mut().bs_flip, tr("Flip reflection"))
                .on_hover_text(tr(
                    "Swap the split face so the reflection goes to the other side (F key)",
                ));
        }
        ElemKind::Zmx => {
            let lbl = ui.label(RichText::new(tr("Element no.")).color(weak));
            ui.add(crate::widgets::Num::new(&mut p.zmx_mut().lens).range(1..=999))
                .labelled_by(lbl.id);
            let lbl = ui.label(RichText::new(tr("Config")).color(weak));
            ui.add(crate::widgets::Num::new(&mut p.zmx_mut().config).range(1..=999))
                .on_hover_text(tr(
                    "Which multi-configuration of the .zmx to take the lens from",
                ))
                .labelled_by(lbl.id);
        }
        ElemKind::Catalog => {}
        ElemKind::Raw => raw::raw_fields(ui, p, k),
    }
    if p.kind == ElemKind::ZmxRange {
        if p.range_has_stop() {
            ui.checkbox(&mut p.stop_front, tr("Use the .zmx stop")).on_hover_text(tr(
                "Make the stop of the imported surfaces the system stop. When off, the stop is the automatic stop or a stop element (one stop per system)",
            ));
        } else {
            ui.label(RichText::new(tr("The range has no .zmx stop surface")).color(weak));
        }
    } else if p.can_stop_front() {
        ui.checkbox(&mut p.stop_front, tr("Front is stop"))
            .on_hover_text(tr(
                "Make the front surface of the lens the stop (only one stop per system)",
            ));
    }
}

/// 選んだ寸法（入力欄とスライダー）・要素の設定。面の表で見る要素を返す
fn editor(ui: &mut Ui, combo: &mut Combo, views: &ViewCache, view: &mut View) -> Option<usize> {
    let weak = theme::weak_text(ui.visuals());
    ui.add_space(4.0);
    let dv = views.get(combo);
    let n = dv.len();
    if let Some(g) = view.dim {
        if g != STOP_GAP && g >= n {
            view.dim = None;
            return None;
        }
        let name = if g == STOP_GAP {
            tr("Stop → first element").to_string()
        } else if g + 1 == n {
            trf("{} → image", &[&dv.label(g)])
        } else {
            trf("{} → {}", &[&dv.label(g), &dv.label(g + 1)])
        };
        let Some(v0) = gap_get(combo, g) else {
            view.dim = None;
            return None;
        };
        if let Some(sv) = SolvedGap::find(&view.solved, g) {
            // ソルブで決まる寸法: 系の今の値と、変え方を出す（欄・スライダーは出さない）
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Gap")).color(weak));
                ui.label(RichText::new(name).strong());
                ui.label(format!("{} mm", fmt_num((sv.value * 1e4).round() / 1e4)));
            });
            ui.label(RichText::new(sv.reason()).small().color(weak));
            return None;
        }
        let mut x = v0;
        let v = &mut x;
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Gap")).color(weak));
            let lbl = ui.label(RichText::new(name).strong());
            ui.add(
                crate::widgets::Num::new(v)
                    .range(0.0..=1e5)
                    .suffix(" mm")
                    .max_decimals(4),
            )
            .labelled_by(lbl.id);
            let top = (*v * 2.0).max(10.0);
            ui.add(egui::Slider::new(v, 0.0..=top).show_value(false));
        });
        if x != v0 {
            if let Some(v) = gap_mut(combo, &view.solved, g) {
                *v = x;
            }
        }
        ui.label(
            RichText::new(tr("← → also move it (Shift: 1 mm, Ctrl: 0.01 mm, PageUp/PageDown ×10), or type or drag its number"))
                .small()
                .color(weak),
        );
        return None;
    }
    if view.lead {
        if !combo.lead_stop() {
            view.lead = false;
        } else {
            lead_stop_settings(ui, combo, view);
            return None;
        }
    }
    let Some(k) = view.sel.filter(|&k| k < n) else {
        let t = if view.low {
            tr("Click an element to select it, drag sideways to move it along the axis (Shift: decenter vertically). The figure is low: point at a dimension line to show its value, then click the value (or select it and press Enter) to type a new value. Keys: [ ] select, ← → move, ↑ ↓ decenter, Shift+↑ ↓ tilt, R reverse, F flip the BS reflection, Delete remove, Ctrl+L lock.")
        } else {
            tr("Click an element to select it, drag sideways to move it along the axis (Shift: decenter vertically). Click a dimension's value (or select it and press Enter) to type a new value; click the line to just select it. Keys: [ ] select, ← → move, ↑ ↓ decenter, Shift+↑ ↓ tilt, R reverse, F flip the BS reflection, Delete remove, Ctrl+L lock.")
        };
        ui.label(RichText::new(t).small().color(weak));
        return None;
    };
    let where_ = combo
        .chain()
        .get(k)
        .map(|s| combo.where_label(&s.loc))
        .unwrap_or_default();
    let can_prev = combo.can_swap(k, -1);
    let can_next = combo.can_swap(k, 1);
    let mut remove = false;
    let mut swap: Option<i32> = None;
    let mut open = None;
    let mut save = false;
    element::element_settings(ui, combo, k, element::Detail::Compact, |ui, _| {
        if !where_.is_empty() {
            ui.label(RichText::new(trf("(beyond {})", &[&where_])).color(weak))
                .on_hover_text(tr("An element in the row beyond a BS port"));
        }
        if ui
            .button(tr("Lens Data"))
            .on_hover_text(tr(
                "View and edit this element's surfaces in the Lens Data table (or double-click the element in the figure)",
            ))
            .clicked()
        {
            open = Some(k);
        }
        if ui
            .button(tr("📚 Save to catalog"))
            .on_hover_text(tr(
                "Save this element (or a range) as an item of a user catalog",
            ))
            .clicked()
        {
            save = true;
        }
        if ui
            .add_enabled(can_prev, egui::Button::new("◀"))
            .on_hover_text(tr("Earlier"))
            .clicked()
        {
            swap = Some(-1);
        }
        if ui
            .add_enabled(can_next, egui::Button::new("▶"))
            .on_hover_text(tr("Later"))
            .clicked()
        {
            swap = Some(1);
        }
        if ui.button("✖").on_hover_text(tr("Remove")).clicked() {
            remove = true;
        }
    });
    if save {
        view.save = Some(k);
    }
    if remove {
        combo.remove_chain(k);
        view.set_sel(None);
    } else if let Some(d) = swap {
        view.set_sel(combo.swap_chain(k, d).or(Some(k)));
    }
    open
}

/// BS の残りの項目（形ごとの欄・面ごとの膜）と、口 B・C・D の先の並び
pub(crate) fn bs_fields(ui: &mut Ui, combo: &mut Combo, loc: &[usize], weak: Color32) {
    let coats = crate::coat_defs::candidates(combo.coatings.keys());
    let Some(p) = combo.get_mut(loc) else {
        return;
    };
    ui.horizontal_wrapped(|ui| {
        if p.bs_mut().form != BsForm::Cube {
            num(ui, tr("Splitting face tilt x"), &mut p.bs_mut().bs_angle[0], "°");
            num(ui, tr("Tilt y"), &mut p.bs_mut().bs_angle[1], "°");
        }
        if p.bs_mut().form == BsForm::Plate {
            num(ui, tr("Wedge x"), &mut p.bs_mut().wedge[0], "°");
            num(ui, tr("Wedge y"), &mut p.bs_mut().wedge[1], "°");
            ui.checkbox(&mut p.bs_mut().split_back, tr("Split at the back face"));
        }
        if p.bs_mut().form != BsForm::Ideal {
            ui.label(RichText::new(tr("Other faces' coating")).color(weak));
            crate::widgets::name_edit::name_edit(ui, &mut p.bs_mut().ar, 70.0, tr("no coating"), &coats, |_| true, "")
                .on_hover_text(tr("Default coating of faces other than the splitting face (faces without their own coating)"));
            for f in p.bs_mut().form.faces() {
                let name = match *f {
                    "front" => tr("Table"),
                    "back" => tr("Back"),
                    x => x,
                };
                ui.label(RichText::new(trf("Surface {}", &[&name])).color(weak));
                let mut v = p.bs_mut().faces.get(*f).cloned().unwrap_or_default();
                if crate::widgets::name_edit::name_edit(ui, &mut v, 56.0, tr("Default"), &coats, |_| true, "")
                    .on_hover_text(if p.bs_mut().form == BsForm::Cube {
                        tr("Coating of cube face a (port A), b (B), c (C), d (D). Empty uses the other faces' coating")
                    } else {
                        tr("Coating of the plate's front/back (not applied to the splitting face). Empty uses the other faces' coating")
                    })
                    .changed()
                {
                    if v.trim().is_empty() {
                        p.bs_mut().faces.remove(*f);
                    } else {
                        p.bs_mut().faces.insert(f.to_string(), v);
                    }
                }
            }
        }
    });
    // 分岐
    let mut branched = p.branched;
    ui.horizontal_wrapped(|ui| {
        if ui
            .checkbox(&mut branched, tr("Elements beyond ports (branch)"))
            .on_hover_text(tr("Place elements beyond port B (transmitted), C (reflected) and D (reflection of light returning from B), e.g. interferometer arms. The BS becomes the last in its row and the elements after it move beyond the current port"))
            .changed()
        {
            combo.set_branched(loc, branched);
        }
    });
    let bs_ids = join::splitter_ids(combo);
    let Some(p) = combo.get_mut(loc) else {
        return;
    };
    if !p.branched {
        return;
    }
    let names = [
        tr("Beyond port B (transmitted)"),
        tr("Beyond port C (reflected)"),
        tr("Beyond port D (returning reflection)"),
    ];
    let mut del: Option<(usize, usize)> = None;
    for (port, name) in names.iter().enumerate() {
        let b = &mut p.ports[port];
        ui.horizontal_wrapped(|ui| {
            let lbl = ui.label(RichText::new(*name).color(weak));
            ui.add(
                crate::widgets::Num::new(&mut b.air)
                    .range(0.0..=1e5)
                    .max_decimals(4)
                    .prefix(format!("{} ", tr("air")))
                    .suffix(" mm"),
            )
            .on_hover_text(tr("From the port to the first element (to the image plane if there is none)")).labelled_by(lbl.id);
            for (j, e) in b.picks.iter().enumerate() {
                ui.label("→");
                let mut l = e.label();
                if e.kind == ElemKind::Mirror && e.mirror().back {
                    l = trf("{} (returns)", &[&l]);
                }
                // 札は名前だけで、消すのは隣の ✖（札を押して消してしまわない）
                ui.label(&l);
                let x = ui.small_button("✖").accessible_name(trf("Remove {}", &[&l]));
                if x.on_hover_text(tr("Remove")).clicked() {
                    del = Some((port, j));
                }
            }
            crate::widgets::menu::menu_button(ui, "＋", |ui| join::add_menu(ui, &mut b.picks, &bs_ids))
            .response
            .on_hover_text(tr(
                "Add an element at the end of this port's row (to select and edit it in the figure, set the path through this port)",
            ));
        });
    }
    if let Some((port, j)) = del {
        p.ports[port].picks.remove(j);
    }
}

/// 面の並びの面の並びと種類。半径・コーニック・厚さ・ガラス・半直径はレンズデータの表で編集し、
/// ここでは面の種類・足す・消すと、偏光子・波長板・Jones・座標ブレークの値（表の列に無いもの）だけを出す
/// 面の並びの行の表。行を足す・消す・種類（座標ブレークとほかの面）を変えたら、この要素の上書き・操作の番号を
/// 付け替えて、その付け替えを返す（ほかの要素からの参照は呼ぶ側が [`Combo::shift_row_refs`] で）
fn surf_table(ui: &mut Ui, p: &mut Pick, k: usize, weak: Color32) -> Option<write_face::RowRemap> {
    let n = p.surfs.len();
    let is_cb = |p: &Pick| -> Vec<bool> {
        p.surfs
            .iter()
            .map(|r| r.kind == SurfKind::Coordbrk)
            .collect()
    };
    let before = is_cb(p);
    let (mut del, mut add) = (None, None);
    let drag = |ui: &mut Ui, v: &mut f64, name: egui::Id| {
        ui.add(crate::widgets::Num::new(v).max_decimals(6))
            .labelled_by(name);
    };
    ui.label(
        RichText::new(tr(
            "Radius, conic, thickness and semi-diameter are edited in the Lens Data table (surfaces in air only)",
        ))
        .small()
        .color(weak),
    );
    for (i, r) in p.surfs.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.label(RichText::new((i + 1).to_string()).color(weak));
            egui::ComboBox::from_id_salt(("surf_kind", k, i))
                .selected_text(r.kind.label())
                .show_ui(ui, |ui| {
                    for x in [
                        SurfKind::Standard,
                        SurfKind::Polarizer,
                        SurfKind::Waveplate,
                        SurfKind::Jones,
                        SurfKind::Coordbrk,
                    ] {
                        ui.selectable_value(&mut r.kind, x, x.label());
                    }
                })
                .response
                .accessible_name(tr("Surface type"));
            if r.kind == SurfKind::Standard && r.special().is_some() {
                ui.label(
                    RichText::new(tr("Special surface (values in the Lens Data table)"))
                        .small()
                        .color(weak),
                );
            } else if r.kind == SurfKind::Standard {
                let rad = if r.radius == 0.0 {
                    "∞".to_string()
                } else {
                    format!("{}", r.radius)
                };
                ui.label(
                    RichText::new(format!("R {rad}  t {}", r.t))
                        .small()
                        .color(weak),
                );
            }
            if ui
                .small_button("＋")
                .on_hover_text(tr("Add a surface after"))
                .clicked()
            {
                add = Some(i + 1);
            }
            if ui
                .add_enabled(n > 1, egui::Button::new("✖").small())
                .on_hover_text(tr("Remove surface"))
                .clicked()
            {
                del = Some(i);
            }
        });
        if r.kind == SurfKind::Standard {
            continue;
        }
        // 種類ごとの値は 1 行に 1 つ（波長板の 11 個を横に並べない）
        ui.indent(("surf_vals", k, i), |ui| {
            egui::Grid::new(("surf_vals", k, i))
                .num_columns(2)
                .spacing([8.0, 2.0])
                .show(ui, |ui| {
                    let label = |ui: &mut Ui, t: &str| {
                        ui.label(RichText::new(t).small().color(weak)).id
                    };
                    match r.kind {
                        SurfKind::Standard => {}
                        SurfKind::Jones => {
                            for (j, l) in ["A", "B", "C", "D"].into_iter().enumerate() {
                                let lbl = label(ui, l);
                                ui.horizontal(|ui| {
                                    drag(ui, &mut r.jones[2 * j], lbl);
                                    let lbl = ui.label("+");
                                    ui.add(
                                        crate::widgets::Num::new(&mut r.jones[2 * j + 1])
                                            .max_decimals(6)
                                            .suffix("i"),
                                    ).labelled_by(lbl.id);
                                });
                                ui.end_row();
                            }
                        }
                        SurfKind::Polarizer => {
                            let lbl = label(ui, tr("Transmission axis"));
                            ui.add(crate::widgets::Num::new(&mut r.axis_deg).suffix("°")).labelled_by(lbl);
                            ui.end_row();
                            let lbl = label(ui, tr("Extinction"));
                            ui.add(
                                crate::widgets::Num::new(&mut r.extinction_ratio)
                                    .range(0.0..=f64::MAX),
                            )
                            .on_hover_text(tr("0 means infinite (blocks the orthogonal direction)")).labelled_by(lbl);
                            ui.end_row();
                            let lbl = label(ui, tr("Transmittance"));
                            ui.add(
                                crate::widgets::Num::new(&mut r.transmittance)
                                    .range(0.0..=1.0),
                            ).labelled_by(lbl);
                            ui.end_row();
                        }
                        SurfKind::Waveplate => {
                            let lbl = label(ui, tr("Retardance"));
                            ui.add(crate::widgets::Num::new(&mut r.retardance).suffix(" λ")).labelled_by(lbl);
                            ui.end_row();
                            let lbl = label(ui, tr("Design wavelength"));
                            ui.add(
                                crate::widgets::Num::new(&mut r.wavelength_um)
                                    .range(0.01..=100.0)
                                    .suffix(" µm"),
                            ).labelled_by(lbl);
                            ui.end_row();
                            let lbl = label(ui, tr("Fast axis"));
                            ui.add(crate::widgets::Num::new(&mut r.axis_deg).suffix("°")).labelled_by(lbl);
                            ui.end_row();
                            let lbl = label(ui, tr("Order"));
                            ui.add(crate::widgets::Num::new(&mut r.wp_order)).labelled_by(lbl);
                            ui.end_row();
                            ui.label(RichText::new(tr("Birefringent material")).small().color(weak))
                                .on_hover_text(tr("Ordinary index from the glass of this name, extraordinary from NAME-E (empty for an ideal retarder). A second material makes a two-material pair with crossed fast axes"));
                            let plate = |ui: &mut Ui, m: &mut String, t: &mut f64| {
                                ui.horizontal(|ui| {
                                    ui.add(egui::TextEdit::singleline(m).desired_width(80.0))
                                        .accessible_name(tr("Birefringent material"));
                                    ui.add(
                                        crate::widgets::Num::new(t)
                                            .range(0.0..=100.0)
                                            .suffix(" mm"),
                                    )
                                    .accessible_name(tr("Thickness"))
                                    .on_hover_text(tr("0 derives the thickness from the design retardance (single material)"));
                                });
                            };
                            plate(ui, &mut r.wp_material, &mut r.wp_thickness);
                            ui.end_row();
                            label(ui, "+");
                            plate(ui, &mut r.wp_material2, &mut r.wp_thickness2);
                            ui.end_row();
                        }
                        SurfKind::Coordbrk => {
                            for (j, l) in ["dx", "dy", "tx", "ty", "tz"].into_iter().enumerate() {
                                let lbl = label(ui, l);
                                drag(ui, &mut r.cb[j], lbl);
                                ui.end_row();
                            }
                            let lbl = label(ui, tr("Thickness"));
                            drag(ui, &mut r.t, lbl);
                            ui.end_row();
                            let mut tf = r.order == 1;
                            label(ui, "");
                            if ui.checkbox(&mut tf, tr("Tilt then decenter")).changed() {
                                r.order = tf as u8;
                            }
                            ui.end_row();
                        }
                    }
                });
        });
    }
    if let Some(i) = add {
        let semi = p.surfs.get(i.saturating_sub(1)).map_or(12.7, |r| r.semi);
        p.surfs.insert(
            i,
            SurfRow {
                semi,
                ..Default::default()
            },
        );
    }
    if let Some(i) = del {
        p.surfs.remove(i);
    }
    p.rows_changed(&before, add, del)
}

#[cfg(test)]
#[path = "combo_tests.rs"]
mod tests;
