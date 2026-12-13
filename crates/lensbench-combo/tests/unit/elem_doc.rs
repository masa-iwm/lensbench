//! `lensbench_combo::elem_doc` の試験: 要素の設定の窓の下書きが組合せと同じ値を読み、変えた所の操作が組合せに
//! 当てて書き出した文書と同じになる（前の当て方、例題の全部）

use lensbench_combo::combo::join::{at_values, clear_at, set_at, splitter_ids};
use lensbench_combo::combo::{Combo, ElemKind, Pick};
use lensbench_combo::elem_doc::ElemDoc;
use lensbench_combo::sys_parts::SysParts;
use lensbench_project::doc_ops::apply;
use serde_json::json;

/// 下書きの 1 つの変更と、組合せに当てる同じ変更
type Edit = (
    &'static str,
    fn(&mut ElemDoc, &Combo, Option<&str>),
    fn(&mut Combo, &[usize], Option<&str>, &ElemDoc),
);

fn edits() -> Vec<Edit> {
    vec![
        (
            "on",
            |d, _, _| d.es.on = !d.es.on,
            |c, l, st, d| match st {
                Some(n) => c.set_state_on(l, n, Some(d.es.on)),
                None => c.get_mut(l).unwrap().set_on(d.es.on),
            },
        ),
        (
            "place",
            |d, _, _| {
                d.es.place.decenter[1] += 0.3;
                d.es.place.tilt[0] += 1.0;
            },
            |c, l, st, d| c.set_place(l, st, d.es.place),
        ),
        (
            "config",
            |d, _, _| d.es.config += 1,
            |c, l, st, d| match st {
                Some(n) => c.set_state_config(l, n, Some(d.es.config)),
                None => c.get_mut(l).unwrap().set_zmx_config(d.es.config),
            },
        ),
        (
            "clear",
            |d, _, _| d.es.clear = true,
            |c, l, st, _| {
                if let Some(n) = st {
                    c.clear_state(l, n);
                }
            },
        ),
        (
            "air",
            |d, _, _| d.air += 1.25,
            |c, l, st, d| {
                if let Some(mut t) = c.air_at_mut(l, st) {
                    *t = d.air;
                }
            },
        ),
        (
            "medium",
            |d, _, _| {
                d.medium = if d.medium.is_empty() {
                    "1.5".into()
                } else {
                    String::new()
                }
            },
            |c, l, _, d| c.set_air_medium_at(l, &d.medium),
        ),
        (
            "ungroup or group",
            |d, c, _| {
                d.group = if d.group.is_empty() {
                    c.group_names()
                        .first()
                        .cloned()
                        .map_or(vec!["GX".into()], |g| vec![g])
                } else {
                    Vec::new()
                }
            },
            |c, l, _, d| c.set_group_path(l, d.group.clone()),
        ),
        (
            "new inner group",
            |d, _, _| d.group.push("GY".into()),
            |c, l, _, d| c.set_group_path(l, d.group.clone()),
        ),
        (
            "reverse",
            |d, _, _| {
                let r = d.pick.reversed();
                d.pick.set_reversed(!r)
            },
            |c, l, _, d| c.get_mut(l).unwrap().set_reversed(d.pick.reversed()),
        ),
        // BS とつなぎの欄（図の下の欄の BS の中身・大域の置き方・合流の先）
        (
            "bs fields",
            |d, _, _| bs_edit(&mut d.pick),
            |c, l, _, _| bs_edit(c.get_mut(l).unwrap()),
        ),
        (
            "bs at",
            |d, _, _| at_edit(&mut d.pick),
            |c, l, _, _| at_edit(c.get_mut(l).unwrap()),
        ),
        (
            "bs detach",
            |d, _, _| detach(&mut d.pick),
            |c, l, _, _| detach(c.get_mut(l).unwrap()),
        ),
        (
            "join",
            |d, c, _| join_edit(&mut d.pick, c),
            |c, l, _, _| {
                let a = c.clone();
                join_edit(c.get_mut(l).unwrap(), &a)
            },
        ),
    ]
}

/// BS の欄の値を変える（分ける面の傾き・くさび・裏で分ける・ほかの面と面ごとの膜・反射の向き・分岐比）
fn bs_edit(p: &mut Pick) {
    if p.kind() != ElemKind::Splitter {
        return;
    }
    let mut b = p.bs();
    b.bs_angle[0] += 1.0;
    b.bs_angle[1] -= 0.5;
    b.wedge[0] += 0.25;
    b.split_back = !b.split_back;
    b.ar = if b.ar.is_empty() {
        "AR1".into()
    } else {
        String::new()
    };
    b.faces.insert("a".into(), "AR2".into());
    b.bs_flip = !b.bs_flip;
    b.ratio = 0.3;
    p.set_bs(&b);
}

/// BS を大域の座標に置く・置いたのを外す
fn at_edit(p: &mut Pick) {
    if p.kind() != ElemKind::Splitter {
        return;
    }
    match at_values(p) {
        Some(_) => clear_at(p),
        None => set_at(p, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]),
    }
}

/// カタログの BS をカタログから外す（読めなければ変えない）
fn detach(p: &mut Pick) {
    let _ = p.detach_splitter();
}

/// 合流の先を最初の BS の口 B にする
fn join_edit(p: &mut Pick, c: &Combo) {
    if !p.is_join() {
        return;
    }
    if let Some(bs) = splitter_ids(c).first() {
        p.set_join(bs, "b");
    }
}

/// 要素の欄の下書きが組合せの値を読み、変更の操作が組合せに当てた文書と同じ（例題と BS の照合の系の、全部の id
/// のある要素・全部の状態）
#[test]
fn elem_doc_matches_the_combination() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files: Vec<std::path::PathBuf> = ["examples/projects", "tests/splitter"]
        .iter()
        .flat_map(|d| std::fs::read_dir(root.join(d)).unwrap())
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    // 分岐した BS を群に入れた系（口の先の要素は外の群に入らない）
    files.push(root.join("crates/lensbench-combo/tests/data/bs_in_group.json"));
    let (mut same, mut both_err, mut unread, mut moved) = (0, 0, 0, 0);
    for file in files {
        let f = file.file_stem().unwrap().to_string_lossy().into_owned();
        let Ok(v) =
            serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&file).unwrap())
        else {
            continue;
        };
        let Ok(mut c) = Combo::from_project(&v, file.parent().unwrap()) else {
            continue;
        };
        c.freeze_ids();
        let Ok(p) = c.to_project() else { continue };
        let p0 = serde_json::to_value(&p).unwrap();
        let states: Vec<Option<String>> = std::iter::once(None)
            .chain(c.state_list().into_iter().map(Some))
            .collect();
        for l in c.all() {
            let Some(pk) = c.get(&l) else { continue };
            let id = pk.id().to_string();
            if id.is_empty() {
                continue;
            }
            for st in &states {
                let st = st.as_deref();
                let Some(d0) = ElemDoc::read(&p, st, &id) else {
                    unread += 1;
                    continue;
                };
                let at = format!("{f} {id} {st:?}");
                // 読む値
                assert_eq!(d0.es.on, c.on_in(&l, st), "{at} on");
                assert_eq!(d0.es.place, c.place_in(&l, st), "{at} place");
                if pk.kind() == ElemKind::ZmxRange {
                    assert_eq!(d0.es.config, c.config_in(&l, st), "{at} config");
                }
                assert_eq!(
                    d0.es.own,
                    st.is_some_and(|n| c.has_state_values(&l, n)),
                    "{at} own"
                );
                if d0.air_gap {
                    assert_eq!(d0.air, c.air_at(&l, st), "{at} air");
                }
                assert_eq!(d0.medium, c.air_medium_at(&l), "{at} medium");
                assert_eq!(d0.group, c.group_path(&l), "{at} group");
                for (what, de, ce) in edits() {
                    if (what == "config" && pk.kind() != ElemKind::ZmxRange)
                        || (what == "clear" && !d0.es.own)
                        || ((what == "air" || what == "medium") && !d0.air_gap)
                        || (what == "reverse" && !pk.can_reverse())
                        || (what == "on" && !pk.kind().has_on())
                    {
                        continue;
                    }
                    let mut d = d0.clone();
                    de(&mut d, &c, st);
                    let mut a = c.clone();
                    a.state = st.map(str::to_string);
                    ce(&mut a, &l, st, &d);
                    a.state = c.state.clone();
                    let x = a.to_project().map(|q| serde_json::to_value(q).unwrap());
                    let y = d
                        .ops(&d0, &p, st)
                        .and_then(|ops| apply(&p, &ops))
                        .map(|q| serde_json::to_value(q).unwrap());
                    match (x, y) {
                        (Ok(x), Ok(y)) => {
                            assert!(x == y, "{at} {what}: {}", first_diff(&x, &y, String::new()));
                            same += 1;
                            moved += usize::from(y != p0);
                        }
                        (Err(_), Err(_)) => both_err += 1,
                        (x, y) => panic!("{at} {what}: {:?} / {:?}", x.err(), y.err()),
                    }
                }
            }
        }
    }
    eprintln!("same {same} (changed {moved}) both refused {both_err} not drafts {unread}");
    assert!(same > 500 && moved > 500, "{same} {moved}");
}

/// 面の並びの行の種類を変える・足す・消すと、ほかの所から座標ブレークを指す参照（ほかの要素のピックアップ・`glrs`・
/// 状態の座標ブレークの上書き）も付け替える（組合せの `shift_row_refs` と同じ文書）
#[test]
fn coordinate_break_references_follow_row_changes() {
    use lensbench_combo::combo::SurfKind;
    let cb = json!({"coordinate_break": {"decenter": [0.5, 0], "tilt": [0, 0, 0]}, "t": 1});
    let v = json!({
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [
            {"type": "stop", "semi": 2},
            {"type": "air", "t": 2},
            {"type": "surfaces", "id": "S", "surfaces": [{"t": 1}, cb, {"t": 1}, cb]},
            {"type": "air", "t": 2},
            {"type": "surfaces", "id": "T", "surfaces": [cb, {"t": 1}],
             "surface_ops": [{"op": "add_pickup",
                 "dst": {"block": "T", "surface": 0, "coordbrk": true},
                 "src": {"block": "S", "surface": 1, "coordbrk": true}, "what": "p1"}]},
            {"type": "air", "t": 2}
        ],
        "glrs": {"block": "S", "surface": 1, "coordbrk": true},
        "states": [{"name": "A", "set": {"S": {"surface_edits": [
            {"coordinate_break": 1, "set": {"t": 0.2}},
            {"surface": 1, "set": {"t": 0.3}}
        ]}}}]
    });
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut c = Combo::from_project(&v, dir).unwrap();
    c.freeze_ids();
    let p = c.to_project().unwrap();
    let l = c.loc_of("S").unwrap();
    // (名前, 行の種類を変える, 足す行, 消す行)
    type Change = (
        &'static str,
        Option<(usize, SurfKind)>,
        Option<usize>,
        Option<usize>,
    );
    let changes: [Change; 4] = [
        ("face to cb", Some((0, SurfKind::Coordbrk)), None, None),
        ("cb to face", Some((1, SurfKind::Standard)), None, None),
        ("remove cb 0", None, None, Some(1)),
        ("add before row 0", None, Some(0), None),
    ];
    for (what, kind, add, del) in changes {
        let mut a = c.clone();
        let pk = a.get_mut(&l).unwrap();
        let before: Vec<bool> = pk
            .surf_rows()
            .iter()
            .map(|r| r.kind == SurfKind::Coordbrk)
            .collect();
        let mut rows = pk.surf_rows();
        if let Some((i, k)) = kind {
            rows[i].kind = k;
        }
        if let Some(i) = add {
            rows.insert(i, rows[i].clone());
            rows[i].kind = SurfKind::Standard;
        }
        if let Some(i) = del {
            rows.remove(i);
        }
        pk.set_surf_rows(&rows);
        let m = pk.rows_changed(&before, add, del).expect(what);
        let pick = pk.clone();
        a.shift_row_refs("S", &m);
        let x = serde_json::to_value(a.to_project().unwrap()).unwrap();
        let d0 = ElemDoc::read(&p, None, "S").unwrap();
        let mut d = d0.clone();
        d.pick = pick;
        d.remap = Some(m);
        let y = d
            .ops(&d0, &p, None)
            .and_then(|ops| apply(&p, &ops))
            .map(|q| serde_json::to_value(q).unwrap())
            .unwrap_or_else(|e| panic!("{what}: {e}"));
        assert!(x == y, "{what}: {}", first_diff(&x, &y, String::new()));
        assert_ne!(y, serde_json::to_value(&p).unwrap(), "{what}");
    }
}

fn first_diff(a: &serde_json::Value, b: &serde_json::Value, at: String) -> String {
    use serde_json::Value as V;
    match (a, b) {
        (V::Object(x), V::Object(y)) => {
            for k in x.keys().chain(y.keys()) {
                match (x.get(k), y.get(k)) {
                    (Some(p), Some(q)) if p == q => {}
                    (Some(p), Some(q)) => return first_diff(p, q, format!("{at}.{k}")),
                    (p, q) => return format!("{at}.{k}: {p:?} / {q:?}"),
                }
            }
            String::new()
        }
        (V::Array(x), V::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                if p != q {
                    return first_diff(p, q, format!("{at}[{i}]"));
                }
            }
            String::new()
        }
        _ => format!("{at}: {a} / {b}"),
    }
}
