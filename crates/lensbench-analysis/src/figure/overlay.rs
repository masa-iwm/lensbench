//! 2 つ目の結果を図に重ねる（[`Figure::overlay`]）。値を変える前の結果（GUI の前の結果）と、ほかの文書の同じ解析
//! （比べる相手）を同じ口で重ねる。解析ごとには書かない

use super::{Figure, Layer, Series, Stroke, Text};

/// 何を重ねるか
#[derive(Debug, Clone, PartialEq)]
pub enum Overlay {
    /// 値を変える前の結果（全部の線を点線で。描く側が薄くする）
    Prev,
    /// 比べる相手（名前は凡例に出す文書の名前）。合う線（同じ名前・色・線の種類）だけ重ね、合わない線は注意に出す
    Other(Text),
}

/// 線の見分けの鍵（名前・色・線の種類・点の印）と、同じ鍵の何本目か
fn keys(series: &[Series]) -> Vec<(String, usize)> {
    let mut seen: Vec<String> = Vec::new();
    series
        .iter()
        .map(|s| {
            let k = format!("{:?}|{:?}|{:?}|{}", s.name, s.tone, s.stroke, s.dots);
            let n = seen.iter().filter(|x| **x == k).count();
            seen.push(k.clone());
            (k, n)
        })
        .collect()
}

/// 比べる相手の線の種類（今の線と見分ける。実線は点線、破線・点線は一点鎖線）
fn other_stroke(s: Stroke) -> Stroke {
    match s {
        Stroke::Solid => Stroke::Dotted,
        _ => Stroke::DashDot,
    }
}

impl Figure {
    /// other（同じ解析の 2 つ目の結果の図）を重ねた図。折れ線を同じ見方・同じ位置のグラフに重ねる
    /// （色の図・棒・表は重ねない）。見方・グラフの数が違えば重ねず、比べる相手なら注意に出す
    pub fn overlay(&self, other: &Figure, how: &Overlay) -> Figure {
        let mut f = self.clone();
        if other.views.len() != f.views.len() {
            if let Overlay::Other(name) = how {
                f.notes.push(Text::of(
                    "Can't overlay {}: the figures have different views",
                    vec![name.clone().into()],
                ));
            }
            return f;
        }
        let mut missing = 0;
        for (v, ov) in f.views.iter_mut().zip(&other.views) {
            if ov.panels.len() != v.panels.len() {
                if let Overlay::Other(name) = how {
                    v.notes.push(Text::of(
                        "Can't overlay {}: the figures have different graphs",
                        vec![name.clone().into()],
                    ));
                }
                continue;
            }
            let keyed = !v.key.is_empty();
            let mut any = false;
            for (p, op) in v.panels.iter_mut().zip(&ov.panels) {
                if p.image.is_some() || !p.table.is_empty() {
                    continue;
                }
                let now = keys(&p.series);
                let add: Vec<Series> = match how {
                    Overlay::Prev => op
                        .series
                        .iter()
                        .map(|s| Series {
                            stroke: Stroke::Dotted,
                            legend: false,
                            layer: Layer::Prev,
                            ..s.clone()
                        })
                        .collect(),
                    Overlay::Other(name) => {
                        let theirs = keys(&op.series);
                        let mut out = Vec::new();
                        for (s, k) in op.series.iter().zip(&theirs) {
                            if !now.contains(k) {
                                missing += 1;
                                continue;
                            }
                            out.push(Series {
                                name: Text::of(
                                    "{} — {}",
                                    vec![s.name.clone().into(), name.clone().into()],
                                ),
                                stroke: if s.dots {
                                    s.stroke
                                } else {
                                    other_stroke(s.stroke)
                                },
                                legend: s.legend && !keyed,
                                layer: Layer::Other,
                                ..s.clone()
                            });
                        }
                        out
                    }
                };
                any |= !add.is_empty();
                p.series.extend(add);
            }
            if let (Overlay::Other(name), true, true) = (how, keyed, any) {
                v.key.push(super::Key::stroke(Stroke::Dotted, name.clone()));
            }
        }
        if let (Overlay::Other(name), true) = (how, missing > 0) {
            f.notes.push(Text::of(
                "{} curves of {} have no match here (different fields, wavelengths or settings)",
                vec![super::Arg::Raw(missing.to_string()), name.clone().into()],
            ));
        }
        f
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::figure::{Axis, FigureCx, Panel, Tone, View};

    fn fig(curves: &[(&str, Stroke)]) -> Figure {
        let mut p = Panel::new(Axis::new(Text::raw("x")), Axis::new(Text::raw("y")));
        for (n, s) in curves {
            p.series.push(
                Series::xy(Text::raw(*n), Tone::Field(1), &[0.0, 1.0], &[1.0, 0.5]).stroke(*s),
            );
        }
        Figure::new(Text::raw("t"), &FigureCx::default(), vec![View::single(p)])
    }

    #[test]
    fn other_overlays_matching_curves_only() {
        let a = fig(&[("F1", Stroke::Solid), ("F1", Stroke::Dashed)]);
        let b = fig(&[
            ("F1", Stroke::Solid),
            ("F1", Stroke::Dashed),
            ("F2", Stroke::Solid),
        ]);
        let o = a.overlay(&b, &Overlay::Other(Text::raw("B")));
        let s = &o.views[0].panels[0].series;
        assert_eq!(s.len(), 4);
        assert_eq!(s[2].layer, Layer::Other);
        assert_eq!(s[2].stroke, Stroke::Dotted);
        assert_eq!(s[3].stroke, Stroke::DashDot);
        assert_eq!(s[2].name.english(), "F1 — B");
        assert_eq!(o.notes.len(), 1, "{:?}", o.notes);
        assert!(o.notes[0].english().starts_with("1 curves of B"));
        // 前の結果は全部を点線で
        let p = a.overlay(&b, &Overlay::Prev);
        let s = &p.views[0].panels[0].series;
        assert_eq!(s.len(), 5);
        assert!(s[2..]
            .iter()
            .all(|x| x.layer == Layer::Prev && x.stroke == Stroke::Dotted && !x.legend));
        // 見方の数が違えば重ねない
        let mut c = b.clone();
        c.views.push(View::default());
        let o = a.overlay(&c, &Overlay::Other(Text::raw("B")));
        assert_eq!(o.views[0].panels[0].series.len(), 2);
        assert_eq!(o.notes.len(), 1);
    }
}
