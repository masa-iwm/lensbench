//! 元に戻すの段（文書の操作と見え方）の試験: 例題の全部で、要素・群・見え方を変えて 1 段ずつ積み、全部戻すと
//! 開いたときの文書と組合せに、全部やり直すと最後の文書と組合せに戻る（段ごとの組合せは [`Undo`] を当てるときに
//! 試験だけで比べる）

use super::*;
use crate::combo::Pick;
use crate::combo_doc::ComboDoc;
use lensbench_combo::sys_parts::SysParts;

/// 例題とその系の変え方: 要素（先頭の 3 つまで）の置き方・向き・絞り、群の移動、ロック・今の状態・状態だけの値・
/// 多重構成のコメント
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
    type Edit = fn(&mut Pick);
    type Change = Box<dyn Fn(&mut Combo)>;
    let picks: [Edit; 6] = [
        |p| p.set_decenter([0.3, -0.1]),
        |p| p.set_tilt([1.0, 0.0, 0.5]),
        |p| p.set_on(!p.on()),
        |p| p.set_off_air(!p.off_air()),
        |p| p.set_stop_front(!p.stop_front()),
        |p| p.set_reversed(!p.reversed()),
    ];
    let (mut opened, mut steps) = (0, 0);
    for file in files {
        let f = file.file_stem().unwrap().to_string_lossy().into_owned();
        let Ok(v) = serde_json::from_str::<Value>(&std::fs::read_to_string(&file).unwrap()) else {
            continue;
        };
        let Ok(mut c) = Combo::from_project(&v, file.parent().unwrap()) else {
            continue;
        };
        doc_file::apply_view(&mut c, v.get("gui"));
        let work = file.parent().unwrap();
        let mut d = ComboDoc::new(c);
        d.sync();
        if d.truth().is_none() {
            continue;
        }
        opened += 1;
        let mut h = ComboHist::default();
        h.track(&mut d, (false, None));
        let mut changes: Vec<Change> = Vec::new();
        for l in d.combo().all().into_iter().take(3) {
            for e in picks {
                let l = l.clone();
                changes.push(Box::new(move |c| {
                    if let Some(p) = c.get_mut(&l) {
                        e(p)
                    }
                }));
            }
            let l = l.clone();
            changes.push(Box::new(move |c| {
                if let Some(p) = c.get_mut(&l) {
                    p.set_locked(!p.locked())
                }
            }));
        }
        if !d.combo().groups().is_empty() {
            changes.push(Box::new(|c| c.group_at_mut(0).unwrap().shift += 0.5));
        }
        if let Some(s) = d.combo().state_names().next().map(str::to_string) {
            let t = s.clone();
            changes.push(Box::new(move |c| c.state = Some(t.clone())));
            changes.push(Box::new(move |c| c.set_state_has_sys(&s, true)));
        }
        changes.push(Box::new(|c| {
            c.mc_comments.push(crate::combo::McComment {
                base: "note".into(),
                ..Default::default()
            })
        }));
        let json = |d: &mut ComboDoc| d.truth().map(|p| serde_json::to_value(p).unwrap());
        let mut docs = vec![(json(&mut d), d.combo().clone())];
        for e in &changes {
            e(d.combo_mut());
            d.sync();
            h.commit(&mut d);
            let x = (json(&mut d), d.combo().clone());
            if x.1 != docs.last().unwrap().1 {
                docs.push(x);
            }
        }
        let n = docs.len() - 1;
        assert_eq!(h.hist.len(true), n, "{f}");
        for k in (0..n).rev() {
            let (moved, err) = h.step(&mut d, work, true, 1);
            assert!(moved == 1 && err.is_none(), "{f} undo {k}: {err:?}");
            assert_eq!(json(&mut d), docs[k].0, "{f} undo to {k}");
            steps += 1;
        }
        let (moved, err) = h.step(&mut d, work, false, n);
        assert!(moved == n && err.is_none(), "{f} redo: {err:?}");
        assert_eq!(json(&mut d), docs[n].0, "{f} redo");
    }
    assert!(opened >= 30 && steps >= 350, "{opened} {steps}");
}

/// 速さ（ci の組み方で `--ignored undo_step_speed`）: 249 面・16 構成の組合せで、空気を変えて段を積む（区切り）・
/// 1 段戻す・やり直すの 1 回の時間
#[test]
#[ignore]
fn undo_step_speed() {
    let mut c = Combo::default();
    for _ in 0..124 {
        c.push_elem(Pick::new(crate::combo::ElemKind::Plate));
    }
    let names: Vec<String> = (1..=16).map(|i| format!("C{i}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    c.set_state_names(&refs);
    for (i, n) in names.iter().enumerate() {
        c.set_state_air(&[i * 7], n, Some(3.0 + i as f64));
    }
    crate::combo_doc::SKIP_ROUND_TRIP.with(|s| s.set(true));
    let mut d = ComboDoc::new(c);
    d.sync();
    let mut h = ComboHist::default();
    h.track(&mut d, (false, None));
    let n = 20;
    let w = Path::new(".");
    let (mut commit, mut back, mut fwd) = (0.0, 0.0, 0.0);
    let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1e3;
    for k in 0..n {
        if let Some(mut t) = d.combo_mut().air_at_mut(&[3], None) {
            *t = 10.0 + k as f64;
        }
        d.sync();
        let t = std::time::Instant::now();
        h.commit(&mut d);
        commit += ms(t);
        let t = std::time::Instant::now();
        assert_eq!(h.step(&mut d, w, true, 1).0, 1);
        back += ms(t);
        let t = std::time::Instant::now();
        assert_eq!(h.step(&mut d, w, false, 1).0, 1);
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
