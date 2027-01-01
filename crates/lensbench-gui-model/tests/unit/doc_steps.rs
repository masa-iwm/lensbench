//! 文書の芯（[`DocCore`]）の元に戻す・やり直すの試験: 画面も計算も無しで、serve の段は手元の写し [`Serve`] で動かす

use std::path::Path;

use lensbench_gui_model::combo_doc::lens_doc;
use lensbench_gui_model::doc_core::{norm_serialized, DocCore, Moved, Next, Say, StepsAs};
use lensbench_project::doc_ops::DocOp;
use serde_json::{json, Value};

const WORK: &str = "/work";

/// serve の場の文書と段（新しい段が後ろ）
#[derive(Default)]
struct Serve {
    now: Value,
    undo: Vec<(Value, String)>,
    redo: Vec<(Value, String)>,
}

impl Serve {
    fn push(&mut self, project: Value, name: &str) {
        let was = std::mem::replace(&mut self.now, project);
        self.undo.push((was, name.into()));
        self.redo.clear();
    }

    /// 返事の段の一覧（次に動かす順）
    fn history(&self) -> Value {
        let list = |v: &[(Value, String)]| -> Vec<Value> {
            v.iter().rev().map(|x| json!({ "gui": x.1 })).collect()
        };
        json!({ "undo_list": list(&self.undo), "redo_list": list(&self.redo), "project": self.now })
    }

    fn step(&mut self, back: bool, n: usize) -> Value {
        for _ in 0..n {
            let (from, to) = match back {
                true => (&mut self.undo, &mut self.redo),
                false => (&mut self.redo, &mut self.undo),
            };
            let (p, name) = from.pop().expect("a step of serve");
            to.push((std::mem::replace(&mut self.now, p), name));
        }
        self.history()
    }
}

/// 芯と serve
struct Rig {
    c: DocCore,
    s: Serve,
    /// 頼んで返事を待っている読み込みの文書
    out: Option<Value>,
}

impl Rig {
    /// 玉 L1・L2 の文書を開いて組んだ所
    fn new() -> Rig {
        let mut c = DocCore::default();
        let p = lens_doc(2.5, 2.0, &[5.0, 5.0]);
        c.doc.put_doc(p, &Default::default()).unwrap();
        c.track(false, false, None);
        let mut r = Rig {
            c,
            s: Serve::default(),
            out: None,
        };
        r.build();
        r
    }

    /// 今の文書を書いて読み込みを頼む。読ませ方を返す
    fn ask(&mut self) -> StepsAs {
        let c = &mut self.c;
        c.commit();
        let p = c.doc.project();
        let path = c.build_path(Path::new(WORK));
        c.building();
        c.built_to(p.clone(), Some(norm_serialized(&p)), &path);
        let (plan, passed) = c.begin_load(&path);
        for s in passed {
            let p = serde_json::from_str(&s.project).unwrap();
            self.s.push(p, &s.name);
        }
        match plan.steps {
            StepsAs::Clear => {
                self.s = Serve {
                    now: p.clone(),
                    ..Default::default()
                }
            }
            StepsAs::Push => self.s.push(p.clone(), &plan.step.unwrap()),
            StepsAs::Keep | StepsAs::Draft => self.s.now = p.clone(),
        }
        self.out = Some(p);
        plan.steps
    }

    /// 読み込みの返事
    fn land(&mut self) {
        self.out.take().expect("a load");
        let v = self.s.history();
        self.c.took_serve_steps(&v, false);
        self.c.sync();
        self.c.end_load();
        self.c.loc.file = self.c.loc.combo_path.clone();
    }

    fn build(&mut self) -> StepsAs {
        let how = self.ask();
        self.land();
        how
    }

    /// 玉 id を y だけずらす（1 段）
    fn shift(&mut self, id: &str, y: f64) {
        let fields = json!({ "decenter": [0.0, y] });
        let op = DocOp::SetBlock {
            block: id.into(),
            fields: fields.as_object().unwrap().clone(),
        };
        self.c.doc.apply_ops(&[op], None).unwrap();
        self.c.commit();
    }

    /// 玉 id のずらし
    fn y(&self, id: &str) -> f64 {
        let p = serde_json::to_value(self.c.doc.truth_ref()).unwrap();
        let b = p["blocks"].as_array().unwrap().iter();
        let b = b.clone().find(|b| b["id"] == id).expect("the lens");
        b["decenter"][1].as_f64().unwrap_or(0.0)
    }

    fn at(&self) -> [f64; 2] {
        [self.y("L1"), self.y("L2")]
    }

    fn undo(&mut self, back: bool, n: usize) -> Moved {
        self.c.undo_steps(back, n, self.out.is_some())
    }

    /// 待たせた分を続ける
    fn send(&mut self) -> Moved {
        self.c.send_undo(self.out.is_some())
    }

    /// serve に頼んだ分の返事を渡し、頼まれれば組み直す
    fn answer(&mut self, m: Moved) -> Moved {
        let Some(Next::Serve { back, steps }) = m.next else {
            panic!("not sent to serve: {m:?}");
        };
        let v = self.s.step(back, steps);
        self.c.took_serve_steps(&v, true);
        let m = self.c.undone(&v["project"], Path::new(WORK), back);
        if m.next == Some(Next::Build) {
            self.build();
        }
        m
    }
}

trait Sync {
    fn sync(&mut self);
}

impl Sync for DocCore {
    fn sync(&mut self) {
        self.doc.sync();
        self.sync_names();
    }
}

fn said(m: &Moved) -> String {
    let text = |s: &Say| match s {
        Say::Info(t) => t.clone(),
        Say::Fail(t) => format!("error: {t}"),
    };
    m.said.iter().map(text).collect::<Vec<_>>().join("|")
}

/// 組む前の変更はその場で、組んだ後の変更は serve に頼んで戻す。やり直しも同じ
#[test]
fn a_step_is_undone_here_until_it_is_built_and_by_serve_after() {
    let mut r = Rig::new();
    r.shift("L1", 0.1);
    let m = r.undo(true, 1);
    assert_eq!(
        (r.y("L1"), m.next, said(&m).as_str()),
        (0.0, None, "Undone")
    );
    let m = r.undo(false, 1);
    assert_eq!((r.y("L1"), said(&m).as_str()), (0.1, "Redone"));
    assert_eq!(r.build(), StepsAs::Push);
    assert_eq!((r.c.combo_hist.local_len(true), r.c.depth()), (0, 1));
    for (back, y) in [(true, 0.0), (false, 0.1)] {
        let m = r.undo(back, 1);
        assert_eq!(m, Moved::default(), "waits for the next frame");
        let m = r.send();
        assert_eq!(m.next, Some(Next::Serve { back, steps: 1 }));
        assert_eq!(r.c.undo_sent(true), Some((back, 1)));
        let m = r.answer(m);
        assert_eq!(m.next, Some(Next::Build));
        assert_eq!((r.y("L1"), r.c.undo_sent(true)), (y, None));
    }
    // 戻した文書を組んでも段は増えない
    assert_eq!((r.c.depth(), r.s.undo.len()), (1, 1));
}

/// 状態の表の行の並び・コメント行は文書の値を変えないが、serve の段になった後も 1 段ずつ元に戻せる・やり直せる
/// （直す前は、同じ文書の最後の見え方のままになり、段だけが動いた）
#[test]
fn rows_of_the_state_table_come_back_from_serve() {
    let mut r = Rig::new();
    let rows = |r: &Rig| {
        let v = r.c.doc.gui_view();
        (v.mc_order.len(), v.mc_comments.len())
    };
    for k in 0..2 {
        let mut v = r.c.doc.gui_view().clone();
        match k {
            0 => v.mc_order = vec![(Some("L2".into()), "on".into())],
            _ => v.mc_comments.push(Default::default()),
        }
        r.c.doc.apply_ops(&[], Some(&v)).unwrap();
        r.c.commit();
        assert_eq!(r.build(), StepsAs::Push);
    }
    assert_eq!((rows(&r), r.c.depth()), ((1, 1), 2));
    assert_eq!(r.c.steps(true)[0].title, "Rows of the state table");
    for (back, want) in [
        (true, (1, 0)),
        (true, (0, 0)),
        (false, (1, 0)),
        (false, (1, 1)),
    ] {
        r.undo(back, 1);
        let m = r.send();
        r.answer(m);
        assert_eq!(rows(&r), want, "back: {back}");
    }
    // 2 段をまとめて
    r.undo(true, 2);
    let m = r.send();
    r.answer(m);
    assert_eq!(rows(&r), (0, 0));
}

/// 続けて押すと、手元の段・serve の段と層を越えて、押した数だけ戻る
#[test]
fn undo_goes_on_through_the_layers() {
    let mut r = Rig::new();
    r.shift("L1", 0.1);
    r.build();
    r.shift("L2", 0.2);
    r.ask();
    // 読み込みの返事が来るまで、どの層になるか決まらない
    assert_eq!(r.undo(true, 1), Moved::default());
    assert_eq!(r.undo(true, 1), Moved::default());
    assert_eq!(r.c.pending_undo, Some((true, 2)));
    assert_eq!(r.send(), Moved::default());
    // 読み込みが誤り: 1 段は手元に戻り、もう 1 段は serve に
    r.out = None;
    r.s.step(true, 1);
    r.s.redo.clear();
    assert!(r.c.fail_load());
    let v = r.s.history();
    r.c.took_serve_steps(&v, false);
    let m = r.send();
    assert_eq!((r.at(), said(&m).as_str()), ([0.1, 0.0], "Undone"));
    assert_eq!((m.next, r.c.pending_undo), (None, Some((true, 1))));
    r.c.building();
    let m = r.send();
    r.answer(m);
    assert_eq!((r.at(), r.c.pending_undo), ([0.0, 0.0], None));
}

/// 待つ間に逆向きを押すと差し引く
#[test]
fn opposite_presses_cancel_out_while_waiting() {
    let mut r = Rig::new();
    r.shift("L1", 0.1);
    r.ask();
    r.undo(true, 1);
    r.undo(false, 1);
    assert_eq!(r.c.pending_undo, None);
    r.undo(true, 1);
    r.undo(false, 3);
    assert_eq!(r.c.pending_undo, Some((false, 2)));
    assert_eq!(r.c.reach(true, true), usize::MAX);
}

/// serve の返事を待つ間の編集は、戻した文書に当て直し、1 段として残る
#[test]
fn an_edit_made_while_serve_undoes_is_kept_on_top() {
    let mut r = Rig::new();
    r.shift("L1", 0.1);
    r.build();
    r.undo(true, 1);
    let m = r.send();
    r.shift("L2", 0.2);
    let m = r.answer(m);
    assert_eq!((r.at(), said(&m).as_str()), ([0.0, 0.2], "Undone"));
    assert_eq!(r.s.undo.len(), 1);
    // 送る前（待たせた後）の編集は、先に戻る
    r.undo(true, 1);
    r.shift("L2", 0.3);
    let m = r.undo(true, 1);
    assert_eq!((r.at(), said(&m).as_str()), ([0.0, 0.2], "Undone"));
    assert_eq!(r.c.pending_undo, Some((true, 1)));
    r.shift("L2", 0.4);
    assert_eq!(said(&r.undo(false, 1)), "Nothing to redo");
}

/// serve に初めて読ませる前の変更は、serve の段が尽きてから手元で戻す。その先は文書を替えた段
#[test]
fn steps_before_the_first_load_come_after_those_of_serve() {
    let mut r = Rig::new();
    r.c.combo_hist.serve_keep = false;
    r.shift("L1", 0.1);
    assert_eq!(r.build(), StepsAs::Clear);
    r.shift("L2", 0.2);
    assert_eq!(r.build(), StepsAs::Push);
    assert_eq!((r.s.undo.len(), r.c.depth()), (1, 2));
    r.undo(true, 1);
    let m = r.send();
    r.answer(m);
    assert_eq!(r.at(), [0.1, 0.0]);
    assert_eq!(r.c.reach(true, false), 1);
    r.undo(true, 1);
    assert_eq!((r.at(), r.c.depth()), ([0.0, 0.0], 0));
    assert_eq!(r.build(), StepsAs::Clear);
    let m = r.undo(true, 1);
    assert_eq!(
        m.next,
        Some(Next::Doc {
            back: true,
            rest: 0
        })
    );
    // 2 段とも、同じ順でやり直せる
    r.undo(false, 1);
    assert_eq!(r.at(), [0.1, 0.0]);
}

/// 読み込みを待つ間に続けた変更は、次の読み込みで 1 つずつの段になる。待っているファイルは書き直さない
#[test]
fn edits_made_during_a_load_become_steps_of_their_own() {
    let mut r = Rig::new();
    r.shift("L1", 0.1);
    r.ask();
    let path = r.c.loc.combo_path.clone().unwrap();
    r.shift("L1", 0.2);
    r.shift("L2", 0.3);
    assert_ne!(r.c.build_path(Path::new(WORK)), path);
    r.land();
    r.build();
    assert_eq!(r.s.undo.len(), 3);
    for at in [[0.2, 0.0], [0.1, 0.0], [0.0, 0.0]] {
        r.undo(true, 1);
        let m = r.send();
        r.answer(m);
        assert_eq!(r.at(), at);
    }
}

/// serve の外で変えた文書は、画面の段に 1 つ積み、serve の段には積まない。頼んだ後に組んだ文書があれば追わない
#[test]
fn a_change_made_through_serve_is_one_step_here() {
    let mut r = Rig::new();
    let asked = r.c.loc.built_key.clone();
    let mut other = Rig::new();
    other.shift("L2", 0.5);
    let v = json!({ "project": other.c.doc.project() });
    let work = Path::new(WORK);
    assert!(r.c.follow(&v, work, None).is_empty());
    assert_eq!(r.at(), [0.0, 0.0]);
    let notes = json!({ "project": v["project"], "notes": ["x"] });
    assert_eq!(r.c.follow(&notes, work, asked.as_ref()).len(), 1);
    assert_eq!(r.at(), [0.0, 0.0]);
    let m = Moved {
        said: r.c.follow(&v, work, asked.as_ref()),
        ..Default::default()
    };
    assert_eq!(said(&m), "The system was changed through serve");
    assert_eq!((r.at(), r.c.steps(true).len()), ([0.0, 0.5], 1));
    assert_eq!(r.build(), StepsAs::Keep);
}

/// 組合せに書けない所まで戻ったら、文書は変えずに知らせる
#[test]
fn undo_to_a_system_that_is_not_a_combination_keeps_the_document() {
    let mut r = Rig::new();
    r.shift("L1", 0.1);
    r.build();
    r.undo(true, 1);
    r.send();
    let m = r.c.undone(&Value::Null, Path::new(WORK), true);
    assert!(said(&m).contains("not built from these elements"), "{m:?}");
    assert_eq!((r.y("L1"), m.next, m.stayed), (0.1, None, true));
}

/// 文書を替えると段も一緒に移り、戻した文書は serve の段を空から読ませる
#[test]
fn the_steps_leave_and_come_back_with_the_document() {
    let mut r = Rig::new();
    r.shift("L1", 0.1);
    r.ask();
    r.undo(true, 1);
    r.c.settle_steps();
    let left = r.c.leave();
    assert!(left.is_combo() && r.c.doc.view().is_empty());
    assert_eq!((r.c.depth(), r.c.pending_undo), (0, None));
    r.out = None;
    let (file, done) = r.c.rejoin(left);
    done.unwrap();
    r.c.loc.file = file;
    assert_eq!((r.y("L1"), r.c.depth()), (0.1, 1));
    assert_eq!(r.build(), StepsAs::Clear);
    r.undo(true, 1);
    assert_eq!(r.y("L1"), 0.0);
}

/// 要素を消すと戻し方を知らせる。元に戻して減ったときは知らせない
#[test]
fn removing_an_element_says_how_to_get_it_back() {
    let mut r = Rig::new();
    assert_eq!(r.c.lost_text(), None);
    let op = DocOp::RemoveBlock {
        block: "L2".into(),
        air: true,
    };
    r.c.doc.apply_ops(&[op], None).unwrap();
    let text = r.c.lost_text().expect("a note");
    assert!(text.starts_with("Removed 1 elements"), "{text}");
    r.undo(true, 1);
    assert_eq!(r.c.lost_text(), None);
    r.undo(false, 1);
    assert_eq!(r.c.lost_text(), None);
}

/// 元に戻すの返事を待つ間に文書を替えたら、その印は替えた文書に付いて行かず、後から届いた返事も入れない
#[test]
fn an_undo_on_its_way_does_not_reach_the_next_document() {
    for open in [false, true] {
        let mut r = Rig::new();
        r.shift("L1", 0.1);
        r.build();
        r.undo(true, 1);
        assert_eq!(
            r.send().next,
            Some(Next::Serve {
                back: true,
                steps: 1
            })
        );
        if open {
            r.c.forget_steps();
        } else {
            r.c.settle_steps();
            r.c.leave();
        }
        assert_eq!(r.c.waiting_steps(true), (Vec::new(), 0));
        let was = r.c.doc.mark();
        let v = r.s.step(true, 1);
        let m = r.c.undone(&v["project"], Path::new(WORK), true);
        assert!(m == Moved::default() && r.c.doc.mark() == was, "{m:?}");
    }
}
