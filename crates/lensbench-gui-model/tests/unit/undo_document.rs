//! 元に戻すの段（文書の操作と見え方）の試験: 例題の全部で、要素・群・見え方を変えて 1 段ずつ積み、全部戻すと
//! 開いたときの文書（正と見え方）に、全部やり直すと最後の文書に戻る（段ごとの正は 段 を当てるときに試験だけで
//! 比べる）

use std::path::{Path, PathBuf};

use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::elem::Block;
use lensbench_docedit::elem_doc::ElemDoc;
use lensbench_gui_model::combo_doc::ComboDoc;
use lensbench_gui_model::undo::ComboHist;
use serde_json::{json, Value};

/// 例題とその系の変え方: 要素（先頭の 3 つまで）の置き方・向き・絞り、群の移動、ロック・今の状態・状態だけの値・
/// マルチコンフィグのコメント
#[test]
fn undo_steps_restore_each_document() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files: Vec<PathBuf> = ["examples/projects", "tests/splitter"]
        .iter()
        .flat_map(|d| std::fs::read_dir(root.join(d)).unwrap())
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    type Edit = fn(&mut Block);
    type Change = Box<dyn Fn(&mut ComboDoc)>;
    let picks: [Edit; 6] = [
        |p| p.set_decenter([0.3, -0.1]),
        |p| p.set_tilt([1.0, 0.0, 0.5]),
        |p| p.set_on(!p.on()),
        |p| p.set_off_air(!p.off_air()),
        |p| p.set_stop_front(!p.stop_front()),
        |p| p.set_reversed(!p.reversed()),
    ];
    // 見え方を f で変える
    fn view(d: &mut ComboDoc, f: impl FnOnce(&mut lensbench_docedit::gui_view::GuiView)) {
        let mut v = d.gui_view().clone();
        f(&mut v);
        d.apply_ops(&[], Some(&v)).unwrap();
    }
    let (mut opened, mut steps) = (0, 0);
    for file in files {
        let f = file.file_stem().unwrap().to_string_lossy().into_owned();
        let Ok(v) = serde_json::from_str::<Value>(&std::fs::read_to_string(&file).unwrap()) else {
            continue;
        };
        let work = file.parent().unwrap();
        if lensbench_docedit::doc::Doc::open(&v, work, None).is_err() {
            continue;
        }
        let mut d = ComboDoc::of_json(&v, work);
        opened += 1;
        let mut h = ComboHist::default();
        h.track(&mut d, (false, false, None));
        let mut changes: Vec<Change> = Vec::new();
        let ids = d.view().ids();
        for id in ids.into_iter().filter(|x| !x.is_empty()).take(3) {
            // 要素の欄と同じ: 下書きの変更を文書の操作に（操作にできない変更は飛ばす）
            for e in picks {
                let id = id.clone();
                changes.push(Box::new(move |d| {
                    let t = d.truth();
                    let st = d.gui_view().state.clone();
                    let Some(before) = ElemDoc::read(&t, st.as_deref(), &id) else {
                        return;
                    };
                    let mut after = before.clone();
                    e(&mut after.pick);
                    if let Ok(ops) = after.ops(&before, &t, st.as_deref()) {
                        d.apply_ops(&ops, None).unwrap();
                    }
                }));
            }
            changes.push(Box::new(move |d| {
                view(d, |v| {
                    let (l, p) = (v.is_locked(&id), v.place_locked(&id));
                    v.set_lock(&id, !l, p);
                })
            }));
        }
        // 最初の群の移動
        if !d.view().groups().is_empty() {
            changes.push(Box::new(|d| {
                d.edit_truth(|p| {
                    let mut b = serde_json::to_value(&p.blocks).unwrap();
                    if let Some(g) = b
                        .as_array_mut()
                        .unwrap()
                        .iter_mut()
                        .find(|b| b["type"] == "group")
                    {
                        g["shift"] = json!(g["shift"].as_f64().unwrap_or(0.0) + 0.5);
                    }
                    p.blocks = serde_json::from_value(b).unwrap();
                })
            }));
        }
        let first = d.truth_ref().states.first().map(|s| s.name.clone());
        if let Some(s) = first {
            let t = s.clone();
            changes.push(Box::new(move |d| view(d, |v| v.state = Some(t.clone()))));
            changes.push(Box::new(move |d| {
                view(d, |v| {
                    v.sys_own.insert(s.clone());
                })
            }));
        }
        changes.push(Box::new(|d| {
            view(d, |v| {
                v.mc_comments.push(lensbench_docedit::elem::McComment {
                    base: "note".into(),
                    ..Default::default()
                })
            })
        }));
        let now = |d: &mut ComboDoc| {
            let m = d.mark();
            (serde_json::to_value(m.project).unwrap(), m.view.to_map())
        };
        let mut docs = vec![now(&mut d)];
        for e in &changes {
            e(&mut d);
            h.commit(&mut d);
            let x = now(&mut d);
            // 見ている状態だけの違いは段にならず、今の段の見え方が替わる
            let last = docs.last_mut().unwrap();
            let (mut p, mut q) = (last.clone(), x.clone());
            p.1.remove("state");
            q.1.remove("state");
            if p == q {
                *last = x;
            } else {
                docs.push(x);
            }
        }
        let n = docs.len() - 1;
        assert_eq!(h.local_len(true), n, "{f}");
        for k in (0..n).rev() {
            let (moved, err) = h.step(&mut d, true, 1);
            assert!(moved == 1 && err.is_none(), "{f} undo {k}: {err:?}");
            assert_eq!(now(&mut d), docs[k], "{f} undo to {k}");
            steps += 1;
        }
        let (moved, err) = h.step(&mut d, false, n);
        assert!(moved == n && err.is_none(), "{f} redo: {err:?}");
        assert_eq!(now(&mut d), docs[n], "{f} redo");
    }
    assert!(opened >= 30 && steps >= 350, "{opened} {steps}");
}

/// 速さ（ci の組み方で `--ignored undo_step_speed`）: 249 面・16 構成の組合せで、空気を変えて段を積む（区切り）・
/// 1 段戻す・やり直すの 1 回の時間
#[test]
#[ignore]
fn undo_step_speed() {
    let airs = vec![5.0; 124];
    let mut v =
        serde_json::to_value(lensbench_gui_model::combo_doc::lens_doc(2.5, 2.0, &airs)).unwrap();
    // 空気に id（A0…）を付け、状態 C1〜C16 がそれぞれ 1 つの空気を変える
    let mut n = 0;
    for b in v["blocks"].as_array_mut().unwrap() {
        if b["type"] == "air" {
            b["id"] = json!(format!("A{n}"));
            n += 1;
        }
    }
    v["states"] = (1..=16usize)
        .map(|i| json!({"name": format!("C{i}"), "set": {format!("A{}", i * 7): {"t": 3.0 + i as f64}}}))
        .collect();
    let mut d = ComboDoc::of_json(&v, Path::new(""));
    let mut h = ComboHist::default();
    h.track(&mut d, (false, false, None));
    let n = 20;
    let (mut commit, mut back, mut fwd) = (0.0, 0.0, 0.0);
    let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1e3;
    for k in 0..n {
        d.edit_truth(|p| {
            let mut b = serde_json::to_value(&p.blocks).unwrap();
            b.as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|b| b["id"] == "A3")
                .unwrap()["t"] = json!(10.0 + k as f64);
            p.blocks = serde_json::from_value(b).unwrap();
        });
        let t = std::time::Instant::now();
        h.commit(&mut d);
        commit += ms(t);
        let t = std::time::Instant::now();
        assert_eq!(h.step(&mut d, true, 1).0, 1);
        back += ms(t);
        let t = std::time::Instant::now();
        assert_eq!(h.step(&mut d, false, 1).0, 1);
        fwd += ms(t);
    }
    let k = n as f64;
    eprintln!(
        "commit {:.2} ms, undo {:.2} ms, redo {:.2} ms",
        commit / k,
        back / k,
        fwd / k
    );
}
