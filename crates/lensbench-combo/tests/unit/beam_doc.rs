//! `lensbench_combo::beam_doc` の試験: 光束・仕上げの一覧の読み口と操作が、組合せに書いて書き出した文書と同じになる
//! （前の当て方、例題の全部）

use lensbench_combo::beam_doc::{beam_ops, elem_ids, finish_ops, finishes, lens_ids};
use lensbench_combo::combo::Combo;
use lensbench_project::doc_ops::apply;
use lensbench_project::edit_ops::BlockFace;
use lensbench_project::finish::FinishSpec;
use lensbench_project::{Beam, BeamRole, Block};
use serde_json::Value;

fn face(block: &str, surface: usize) -> BlockFace {
    BlockFace {
        block: block.into(),
        surface,
        coordbrk: false,
        back: false,
        pass: 0,
    }
}

/// 例題と BS の照合の系で、要素・玉の id と仕上げの一覧が組合せと同じ。光束・仕上げを変える操作を当てた文書が、
/// 組合せに書いて書き出した文書と同じ
#[test]
fn beam_and_finish_ops_match_the_combination() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files: Vec<std::path::PathBuf> = ["examples/projects", "tests/splitter"]
        .iter()
        .flat_map(|d| std::fs::read_dir(root.join(d)).unwrap())
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    files.push(root.join("crates/lensbench-combo/tests/data/bs_in_group.json"));
    let (mut same, mut systems) = (0, 0);
    for file in files {
        let f = file.file_stem().unwrap().to_string_lossy().into_owned();
        let Ok(v) = serde_json::from_str::<Value>(&std::fs::read_to_string(&file).unwrap()) else {
            continue;
        };
        let Ok(mut c) = Combo::from_project(&v, file.parent().unwrap()) else {
            continue;
        };
        c.freeze_ids();
        let Ok(p) = c.to_project() else { continue };
        systems += 1;
        let ids_all = c.ids_all();
        let ids: Vec<String> = ids_all
            .iter()
            .map(|x| x.1.clone())
            .filter(|id| !id.is_empty())
            .collect();
        assert_eq!(elem_ids(&p), ids, "{f}");
        let lenses: Vec<String> = ids_all
            .iter()
            .filter(|(l, id)| {
                !id.is_empty()
                    && c.get(l)
                        .is_some_and(|k| matches!(k.typed_block(), Block::Lens { .. }))
            })
            .map(|x| x.1.clone())
            .collect();
        assert_eq!(lens_ids(&p), lenses, "{f}");
        let now: Vec<FinishSpec> = serde_json::from_value(Value::Array(c.finishes())).unwrap();
        assert_eq!(finishes(&p).unwrap(), now, "{f}");
        let doc = |c: &Combo| serde_json::to_value(c.to_project().unwrap()).unwrap();
        let check = |a: &Combo, ops: Vec<lensbench_project::doc_ops::DocOp>, what: &str| {
            let y = serde_json::to_value(apply(&p, &ops).unwrap()).unwrap();
            assert!(doc(a) == y, "{f} {what}");
        };
        // 光束: 1 つ足す・先頭を消す・全部消す
        let mut more = p.beams.clone();
        more.push(Beam {
            name: "beam_t".into(),
            path: Some("TR".into()),
            state: p.states.first().map(|s| s.name.clone()),
            role: Some(BeamRole::Sample),
            source: None,
            turn: lenses.first().map(|l| vec![face(l, 1)]).unwrap_or_default(),
            analyze: false,
        });
        let fewer: Vec<Beam> = p.beams.iter().skip(1).cloned().collect();
        for (what, b) in [("more", more), ("fewer", fewer), ("none", Vec::new())] {
            let mut a = c.clone();
            a.sys.beams = b.clone();
            check(&a, beam_ops(&p, &b).unwrap(), what);
            same += 1;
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
        if let Some(m) = c.sys.mechanics.first() {
            list.push(FinishSpec {
                mech: Some(m.name.clone()),
                reflect: Some(0.1),
                ..Default::default()
            });
        }
        for (what, l) in [("add", list), ("clear", Vec::new())] {
            let mut a = c.clone();
            a.set_finishes(l.iter().map(|x| serde_json::to_value(x).unwrap()).collect());
            let (ops, back) = finish_ops(&p, &l).unwrap();
            let want: Vec<FinishSpec> = serde_json::from_value(Value::Array(a.finishes())).unwrap();
            assert_eq!(back, want, "{f} {what}");
            check(&a, ops, what);
            same += 1;
        }
    }
    eprintln!("systems {systems} same {same}");
    assert!(systems > 20, "{systems}");
}
