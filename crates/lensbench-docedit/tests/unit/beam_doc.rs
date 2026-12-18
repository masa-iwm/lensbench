//! `lensbench_docedit::beam_doc` の試験: 光束・仕上げの一覧の読み口と操作の結果が期待値（`tests/data/expect/
//! beam_ops.txt`。組合せに書いて書き出した前の当て方と同じだったもの）と同じ（例題の全部）

use super::expect::{digest, docs, outcome, Expect};
use lensbench_docedit::beam_doc::{beam_ops, elem_ids, finish_ops, finishes, lens_ids};
use lensbench_project::doc_ops::apply;
use lensbench_project::edit_ops::BlockFace;
use lensbench_project::finish::FinishSpec;
use lensbench_project::{Beam, BeamRole};

fn face(block: &str, surface: usize) -> BlockFace {
    BlockFace {
        block: block.into(),
        surface,
        coordbrk: false,
        back: false,
        pass: 0,
    }
}

/// 例題と BS の照合の系で、要素・玉の id と仕上げの一覧、光束・仕上げを変える操作を当てた文書が期待値と同じ
#[test]
fn beam_and_finish_ops_give_the_expected_documents() {
    let mut ex = Expect::new("beam_ops");
    let mut systems = 0;
    for (f, p) in docs(
        &["examples/projects", "tests/splitter"],
        &["crates/lensbench-docedit/tests/data/bs_in_group.json"],
    ) {
        systems += 1;
        let ids = elem_ids(&p);
        let lenses = lens_ids(&p);
        let now = finishes(&p).unwrap();
        ex.line(format!("{f} elements"), ids.join(" "));
        ex.line(format!("{f} lenses"), lenses.join(" "));
        ex.line(format!("{f} finishes"), digest(&now));
        // 光束: 1 つ足す・先頭を消す・全部消す
        let mut more = p.beams.clone();
        more.push(Beam {
            name: "beam_t".into(),
            path: Some("TR".into()),
            state: p.states.first().map(|s| s.name.clone()),
            role: Some(BeamRole::Sample),
            source: None,
            turn: lenses
                .first()
                .map(|l| vec![lensbench_project::TurnFace::lens(l.as_str(), 1)])
                .unwrap_or_default(),
            analyze: false,
        });
        let fewer: Vec<Beam> = p.beams.iter().skip(1).cloned().collect();
        for (what, b) in [("more", more), ("fewer", fewer), ("none", Vec::new())] {
            let r = apply(&p, &beam_ops(&p, &b).unwrap());
            ex.line(format!("{f} beams {what}"), outcome(&r));
        }
        // 仕上げ: 玉の縁・最初の要素の面・機構部品に足す、全部消す
        let mut list = now.clone();
        if let Some(l) = lenses.first() {
            list.push(FinishSpec {
                edge: Some(face(l, 0)),
                reflect: Some(0.04),
                ..Default::default()
            });
        }
        if let Some(b) = ids.first() {
            list.push(FinishSpec {
                face: Some(face(b, 0)),
                reflect: Some(0.5),
                ..Default::default()
            });
        }
        if let Some(m) = p.mechanics.first() {
            list.push(FinishSpec {
                mech: Some(m.name.clone()),
                reflect: Some(0.1),
                ..Default::default()
            });
        }
        for (what, l) in [("add", list), ("clear", Vec::new())] {
            let (ops, back) = finish_ops(&p, &l).unwrap();
            ex.line(format!("{f} finishes {what} list"), digest(&back));
            ex.line(format!("{f} finishes {what}"), outcome(&apply(&p, &ops)));
        }
    }
    assert!(systems > 20, "{systems}");
    ex.check();
}
