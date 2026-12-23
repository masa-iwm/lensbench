//! 実行の結果のカードの中身（[`lensbench_gui_model::run_out`]）を egui で描く

use egui::{RichText, Ui};
use lensbench_gui_base::i18n::tr;
use lensbench_gui_kit::theme;
use lensbench_gui_model::run_out::{Cell, Grid, Look, Part, Plot};

/// 並びを上から描く。表の「使う」を押したらその行の番号
pub(crate) fn show(ui: &mut Ui, parts: &[Part]) -> Option<usize> {
    let mut pick = None;
    for p in parts {
        let hit = match p {
            Part::Line { text, look, tip } => {
                let r = ui.label(styled(ui, text, *look));
                if let Some(t) = tip {
                    r.on_hover_text(t);
                }
                None
            }
            Part::Grid(g) => grid(ui, g),
            Part::Plot(p) => {
                plot(ui, p);
                None
            }
            Part::Fold {
                id,
                title,
                strong,
                open,
                parts,
            } => {
                let mut t = RichText::new(title);
                if *strong {
                    t = t.strong();
                }
                egui::CollapsingHeader::new(t)
                    .id_salt(id)
                    .default_open(*open)
                    .show(ui, |ui| show(ui, parts))
                    .body_returned
                    .flatten()
            }
        };
        pick = hit.or(pick);
    }
    pick
}

fn styled(ui: &Ui, text: &str, look: Look) -> RichText {
    let v = ui.visuals();
    let t = RichText::new(text);
    match look {
        Look::Body => t,
        Look::Strong => t.strong(),
        Look::Weak => t.color(theme::weak_text(v)),
        Look::Small => t.small(),
        Look::Note => t.small().color(theme::weak_text(v)),
        Look::Warn => t.color(v.warn_fg_color),
        Look::SmallWarn => t.small().color(theme::warn(v)),
    }
}

fn grid(ui: &mut Ui, g: &Grid) -> Option<usize> {
    if !g.wide {
        return cells(ui, g);
    }
    egui::ScrollArea::horizontal()
        .id_salt((g.id, "h"))
        .show(ui, |ui| {
            let pick = cells(ui, g);
            lensbench_gui_kit::widgets::scroll_gap(ui);
            pick
        })
        .inner
}

fn cells(ui: &mut Ui, g: &Grid) -> Option<usize> {
    let mut pick = None;
    let mut e = egui::Grid::new(g.id).striped(true);
    if g.fill {
        e = e.num_columns(g.head.len());
    }
    let head = if g.strong { Look::Strong } else { Look::Note };
    e.show(ui, |ui| {
        for h in &g.head {
            ui.label(styled(ui, h, head));
        }
        ui.end_row();
        for (i, row) in g.rows.iter().enumerate() {
            for c in row {
                match c {
                    Cell::Text(t) => {
                        ui.label(t);
                    }
                    Cell::Num(t) => {
                        ui.monospace(t);
                    }
                    Cell::Look(t, l) => {
                        ui.label(styled(ui, t, *l));
                    }
                    Cell::Use(on) => {
                        if ui
                            .add_enabled(*on, egui::Button::new(tr("Use")).small())
                            .on_hover_text(tr("Put this set into the system"))
                            .clicked()
                        {
                            pick = Some(i);
                        }
                    }
                }
            }
            ui.end_row();
        }
    });
    pick
}

fn plot(ui: &mut Ui, p: &Plot) {
    use egui_plot::{Bar, BarChart, Legend, Line, Points, VLine};
    if let Some(t) = &p.title {
        ui.label(RichText::new(t).small().weak());
    }
    let mut e = egui_plot::Plot::new(p.id)
        .height(p.height)
        .x_axis_label(p.x.clone());
    if p.legend {
        e = e.legend(Legend::default());
    }
    if let Some(y) = &p.y {
        e = e.y_axis_label(y.clone());
    }
    lensbench_gui_kit::plot_tools::nav(ui, e, true, |pu| {
        for (i, l) in p.lines.iter().enumerate() {
            let line = Line::new(&l.name, l.points.clone());
            if l.dots {
                let c = theme::series(i);
                pu.line(line.color(c));
                pu.points(Points::new("", l.points.clone()).radius(3.0_f32).color(c));
            } else {
                pu.line(line);
            }
        }
        if let Some(b) = &p.bars {
            let bars = (b.bars.iter())
                .map(|(x0, w, h)| Bar::new(x0 + w / 2.0, *h).width(*w))
                .collect();
            pu.bar_chart(BarChart::new(&b.name, bars));
        }
        if let Some((n, x)) = &p.at {
            pu.vline(VLine::new(n, *x));
        }
    });
}
