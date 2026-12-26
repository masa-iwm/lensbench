//! 未完の品の裏の読み取り（[`lensbench_gui_model::catalog::auto_fill`]）

use std::cell::Cell;
use std::rc::Rc;

use lensbench_gui_model::catalog::auto_fill::{AutoFill, AutoOut, Page, PageMsg};
use lensbench_gui_model::catalog::{parse_lenses, LensRow};
use serde_json::json;

struct Fake {
    got: Vec<PageMsg>,
    open: Rc<Cell<usize>>,
}

impl Page for Fake {
    fn show(&mut self) {}

    fn poll(&mut self) -> Vec<PageMsg> {
        std::mem::take(&mut self.got)
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.open.set(self.open.get() - 1);
    }
}

fn rows() -> Vec<LensRow> {
    let row = |part: &str, site: &str| {
        json!({"vendor": "V", "part": part, "kind": "lens", "diameter": 25.0, "incomplete": true,
            "missing": ["thickness"], "catalog": 0, "rest": json!({"url": format!("https://{site}/{part}")}).to_string()})
    };
    let all = [row("A", "a.com"), row("B", "a.com"), row("C", "c.com")];
    parse_lenses(json!({"catalogs": ["/v.json"], "lenses": all}))
}

/// 行に止まってから開き、値が一通りに決まれば返して窓を閉じる。同じサイトの次は間を空け、同じ品は 1 度だけ
#[test]
fn a_page_is_read_after_the_row_rests() {
    let (mut a, all, open) = (AutoFill::default(), rows(), Rc::new(Cell::new(0)));
    let page = |text: &str| {
        let text = PageMsg::Text {
            url: "u".into(),
            text: text.into(),
        };
        open.set(open.get() + 1);
        let got = vec![text];
        Some(Box::new(Fake {
            got,
            open: open.clone(),
        }) as Box<dyn Page>)
    };
    let none = |_: &LensRow| -> Option<Box<dyn Page>> { panic!("opened a page") };
    // 流しただけの行は開かない
    assert_eq!(a.tick(0.0, Some(&all[0]), none).1, Some(1.5));
    assert_eq!(a.tick(1.0, Some(&all[1]), none).1, Some(2.5));
    assert_eq!(a.tick(1.2, Some(&all[0]), none).1, Some(2.7));
    let (out, next) = a.tick(2.7, Some(&all[0]), |_| page("Thickness (mm): 3.50"));
    assert!(out.is_none() && next > Some(2.7) && open.get() == 1);
    let Some(AutoOut::Save(saved)) = a.tick(3.0, Some(&all[0]), none).0 else {
        panic!("no value");
    };
    let (r, v) = *saved;
    assert_eq!((r.part.as_str(), v.thickness), ("A", Some(3.5)));
    assert_eq!(open.get(), 0);
    assert_eq!(a.tick(3.1, Some(&all[0]), none).1, None);
    // 同じサイトは、前に開いてから 5 秒
    assert_eq!(a.tick(4.0, Some(&all[1]), none).1, Some(7.7));
    // 決まらないページは、待った後に窓ごと渡す
    a.tick(5.0, Some(&all[2]), none);
    a.tick(6.5, Some(&all[2]), |_| page("Are you a robot?"));
    assert!(a.tick(20.0, None, none).0.is_none());
    let Some(AutoOut::Show(h)) = a.tick(26.5, None, none).0 else {
        panic!("not handed over");
    };
    assert_eq!((h.row.part.as_str(), open.get()), ("C", 1));
    assert_eq!(h.text.unwrap().1, "Are you a robot?");
}

/// 補う窓を開いた品は、読んでいれば止め、後でも読まない
#[test]
fn a_forgotten_part_is_not_read() {
    let (mut a, all, open) = (AutoFill::default(), rows(), Rc::new(Cell::new(1)));
    a.tick(0.0, Some(&all[0]), |_| None);
    a.tick(2.0, Some(&all[0]), |_| {
        Some(Box::new(Fake {
            got: Vec::new(),
            open: open.clone(),
        }))
    });
    a.forget(&all[0]);
    assert_eq!(open.get(), 0);
    let none = |_: &LensRow| -> Option<Box<dyn Page>> { panic!("opened a page") };
    assert_eq!(a.tick(50.0, Some(&all[0]), none).1, None);
}
