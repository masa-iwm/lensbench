//! 表のエリアのタブ「定義」: 名前や設定で要素・解析から使う物（コーティング、膜の実測表のファイル、ガラス置換の
//! テンプレート）。左の一覧で選んだ 1 つを右で直す。値はプロジェクトの `coatings`・`coating_tables`・`glass_template` で、
//! 変えたら文書の操作にする

use super::*;
use crate::coat_defs;
use lensbench_project::doc_ops::DocOp;
use lensbench_project::Project;

/// 一覧で選んだ物
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum DefSel {
    /// 最初のコーティング（無ければ案内）
    #[default]
    First,
    /// コーティング（名前）
    Coat(String),
    /// システムの表のコーティングを写す一覧
    System,
    /// 実測表のファイル
    Tables,
    /// ガラス置換のテンプレート
    Template,
}

/// 一覧の列の幅
const LIST: f32 = 200.0;

/// プロジェクトの最上位の項目 key を v にする操作
fn set(key: &str, v: impl serde::Serialize) -> Option<DocOp> {
    let v = serde_json::to_value(v).ok()?;
    let fields = serde_json::Map::from_iter([(key.to_string(), v)]);
    Some(DocOp::SetProject { fields, rows: None })
}

/// 一覧の 1 行（名前と、弱い字の説明）
fn item(ui: &mut Ui, on: bool, name: &str, note: &str) -> bool {
    let weak = theme::weak_text(ui.visuals());
    let mut text = egui::text::LayoutJob::default();
    let font = egui::TextStyle::Button.resolve(ui.style());
    let color = egui::Color32::PLACEHOLDER;
    text.append(name, 0.0, egui::TextFormat::simple(font.clone(), color));
    if !note.is_empty() {
        text.append(note, 6.0, egui::TextFormat::simple(font, weak));
    }
    let b = egui::Button::selectable(on, text).truncate();
    ui.add(b).accessible_name(name).clicked()
}

fn head(ui: &mut Ui, name: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(name).small().strong());
}

impl Core {
    /// タブの中身
    pub(super) fn definitions_ui(&mut self, ui: &mut Ui) {
        if self.d.sys.summary.is_none() && self.d.loc.combo_path.is_none() {
            return self.system_empty_ui(ui);
        }
        let p = self.d.doc.truth_ref();
        let was = shown(&self.d.p.def_sel, p);
        let sel = &mut was.clone();
        let tables = &mut self.d.p.sys_tables;
        let mut op = None;
        let full = ui.available_rect_before_wrap();
        let w = LIST.min(full.width() * 0.4);
        let (left, right) = full.split_left_right_at_x(full.left() + w);
        ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("definitions-list")
                .auto_shrink([false, false])
                .show(ui, |ui| op = list(ui, p, sel));
        });
        ui.painter().vline(
            right.left(),
            right.y_range(),
            ui.visuals().widgets.noninteractive.bg_stroke,
        );
        let right = right.with_min_x(right.left() + 8.0);
        ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
            let area = egui::ScrollArea::both()
                .id_salt(("definitions", format!("{was:?}")))
                .auto_shrink([false, false]);
            let margin = super::frame_ui::PANE_MARGIN.rightf();
            lensbench_gui_kit::widgets::scroll_beside(ui, margin, area, |ui| {
                op = op.take().or(detail(ui, p, &was, sel, tables));
            });
        });
        // 「システムの表」の一覧は開くたびに読み直す
        tables.open = *sel == DefSel::System;
        if tables.open && was != DefSel::System {
            tables.want = true;
            tables.list = None;
        }
        // 出している物から選び直したときだけ書く。文書にまだ無い名前の選びは残す（別のウィンドウでは、足した・名前を
        // 変えた文書が届くのが後になる）
        if *sel != was {
            self.d.p.def_sel = sel.clone();
        }
        if let Some(op) = op {
            if let Err(e) = self.apply_doc_ops(&[op]) {
                self.fail(e);
            }
        }
        self.ask_sys_tables();
    }

    /// 「システムの表」の一覧を頼まれていれば読む
    fn ask_sys_tables(&mut self) {
        if std::mem::take(&mut self.d.p.sys_tables.want) {
            self.calc(
                Tag::Coatings,
                serde_json::json!({ "cmd": "coatings", "table_rows": true }),
            );
        }
    }
}

/// 選び sel で出す物: 文書 p に無いコーティングなら最初の物
fn shown(sel: &DefSel, p: &Project) -> DefSel {
    match sel {
        DefSel::Coat(n) if p.coatings.contains_key(n) => sel.clone(),
        DefSel::First | DefSel::Coat(_) => {
            (p.coatings.keys().next()).map_or(DefSel::First, |n| DefSel::Coat(n.clone()))
        }
        _ => sel.clone(),
    }
}

/// 左の一覧: 選ぶか、コーティングを足す
fn list(ui: &mut Ui, p: &Project, sel: &mut DefSel) -> Option<DocOp> {
    let mut op = None;
    head(ui, tr("Coatings"));
    for (n, spec) in &p.coatings {
        let on = matches!(sel, DefSel::Coat(x) if x == n);
        if item(ui, on, n, coat_defs::kind_label(spec)) {
            *sel = DefSel::Coat(n.clone());
        }
    }
    if ui.button(tr("＋ Add coating")).clicked() {
        let mut v = p.coatings.clone();
        let n = coat_defs::add(&mut v);
        op = set("coatings", v);
        *sel = DefSel::Coat(n);
    }
    let copy = tr("Copy from the system's tables");
    let r = ui.selectable_label(*sel == DefSel::System, copy).on_hover_text(tr(
        "Copy a TABLE coating of the system (the coating file of a .zmx, or the measured coating tables) into the definitions, to edit it here",
    ));
    if r.clicked() {
        *sel = DefSel::System;
    }
    head(ui, tr("Files"));
    let n = p.coating_tables.len();
    let count = if n == 0 { String::new() } else { n.to_string() };
    if item(
        ui,
        *sel == DefSel::Tables,
        tr("Measured coating tables"),
        &count,
    ) {
        *sel = DefSel::Tables;
    }
    head(ui, tr("Glass"));
    let on = if p.glass_template.enabled {
        tr("On")
    } else {
        ""
    };
    let name = tr("Glass substitution template");
    if item(ui, *sel == DefSel::Template, name, on) {
        *sel = DefSel::Template;
    }
    op
}

/// 右の欄: 選んだ物 what を直す。名前を変えたら選びも sel に移す
fn detail(
    ui: &mut Ui,
    p: &Project,
    what: &DefSel,
    sel: &mut DefSel,
    tables: &mut coat_defs::SysTables,
) -> Option<DocOp> {
    match what {
        DefSel::First => {
            ui.weak(tr("No coatings are defined"));
            None
        }
        DefSel::Coat(n) => {
            let old = p.coatings.get(n)?;
            let mut spec = old.clone();
            let act = coat_defs::detail(ui, n, &mut spec, &p.coatings);
            if spec == *old && act.is_none() {
                return None;
            }
            let mut v = p.coatings.clone();
            v.insert(n.clone(), spec);
            match act {
                Some(coat_defs::Act::Remove) => {
                    v.remove(n);
                }
                Some(coat_defs::Act::Rename(to)) => {
                    let s = v.remove(n)?;
                    v.insert(to.clone(), s);
                    // ほかの物を選んでいなければ、新しい名前を選んだままにする
                    if sel == what {
                        *sel = DefSel::Coat(to);
                    }
                }
                None => {}
            }
            set("coatings", v)
        }
        DefSel::System => {
            let mut v = None;
            tables.ui(ui, &p.coatings, &mut v);
            let (n, spec) = v?;
            let mut all = p.coatings.clone();
            all.insert(n, spec);
            set("coatings", all)
        }
        DefSel::Tables => {
            let mut v = p.coating_tables.clone();
            coat_defs::table_files(ui, &mut v);
            (v != p.coating_tables).then(|| set("coating_tables", v))?
        }
        DefSel::Template => {
            let mut g = p.glass_template;
            crate::sysset::glass_tpl::ui(ui, &mut g);
            (g != p.glass_template).then(|| set("glass_template", g))?
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 文書に無いコーティングの選びは最初の物を出し、選びそのものは変えない（文書が届けばその物に）
    #[test]
    fn missing_coating_shows_first() {
        let mut p = Project::from_json(
            r#"{"name": "t", "wavelengths": [{"um": 0.55}], "blocks": [],
                "aperture": {"type": "epd", "value": 1.0}}"#,
        )
        .unwrap();
        let sel = DefSel::Coat("B".into());
        assert!(shown(&sel, &p) == DefSel::First);
        let add = |p: &mut Project| coat_defs::add(&mut p.coatings);
        let a = add(&mut p);
        assert!(shown(&sel, &p) == DefSel::Coat(a.clone()));
        let b = add(&mut p);
        assert!(shown(&DefSel::Coat(b.clone()), &p) == DefSel::Coat(b));
        assert!(shown(&DefSel::Tables, &p) == DefSel::Tables);
    }
}
