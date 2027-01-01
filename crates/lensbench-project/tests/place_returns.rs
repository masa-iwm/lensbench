//! 傾けた玉・群の中の厚み・間隔を系のパラメータで変えた系が、その値で書いたプロジェクトを開き直した系と同じ
//! （後ろの要素は、元の光軸の上の、今の長さの所へ戻る）
use lensbench_core::param::Kind;
use lensbench_core::System;
use lensbench_project::{expand, sysfile, Env, ExpandOpts, Project};
use serde_json::{json, Value};

fn env() -> Env<'static> {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    Env {
        step_files: None,
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    }
}

fn open(p: &Value) -> System {
    let q = Project::from_json(&p.to_string()).unwrap();
    expand(&q, &env(), &ExpandOpts::default())
        .unwrap_or_else(|e| panic!("{p}: {e}"))
        .system
}

fn air(id: &str, t: f64) -> Value {
    json!({"type": "air", "id": id, "t": t})
}

fn lens(id: &str, place: Value) -> Value {
    let mut b = json!({"type": "lens", "id": id, "source": {"surfaces": [
        {"radius": 60, "semi": 12, "t": 4, "medium": "N-BK7"}, {"radius": -60, "semi": 12}]}});
    merge(&mut b, place);
    b
}

fn group(id: &str, place: Value, blocks: Vec<Value>) -> Value {
    let mut b = json!({"type": "group", "id": id, "blocks": blocks});
    merge(&mut b, place);
    b
}

fn merge(b: &mut Value, more: Value) {
    let m = b.as_object_mut().unwrap();
    m.extend(more.as_object().unwrap().clone());
}

/// 傾けたもの blocks を、絞りと後ろの玉の間に置いた系。fold なら前に折り曲げミラー、back なら後ろの玉の先で往復
fn project(blocks: Vec<Value>, fold: bool, back: bool) -> Value {
    let mut b = vec![
        json!({"type": "stop", "id": "st", "semi": 3}),
        air("a0", 5.0),
    ];
    if fold {
        let m = json!({"type": "mirror", "id": "F", "fold": [30, 0], "surface": {"semi": 40}});
        b.extend([m, air("af", 40.0)]);
    }
    b.extend(blocks);
    b.extend([air("a9", 20.0), lens("K", json!({})), air("a8", 25.0)]);
    if back {
        let m = json!({"type": "mirror", "id": "M", "back": true, "surface": {"radius": -200, "semi": 25}});
        b.extend([m, air("z", 30.0)]);
    }
    json!({"wavelengths": [{"um": 0.55}], "glass_catalogs": ["SCHOTT"],
        "aperture": {"type": "epd", "value": 4}, "fields": {"type": "angle", "points": [[0, 0], [1, 2]]}, "blocks": b})
}

fn t5() -> Value {
    json!({"tilt": [5, 0, 0]})
}

fn t3() -> Value {
    json!({"tilt": [3, -2, 10], "decenter": [0.3, -0.2]})
}

/// 名前・ブロック・変える値（パラメータの名前）
fn layouts() -> Vec<(&'static str, Vec<Value>, Vec<&'static str>)> {
    let l = || lens("L", json!({}));
    let n = || lens("N", json!({}));
    vec![
        ("lens", vec![lens("L", t5())], vec!["L:0.t", "a9.t"]),
        ("lens3", vec![lens("L", t3())], vec!["L:0.t", "a9.t"]),
        (
            "group",
            vec![group("G", t5(), vec![l(), air("g", 10.0), n()])],
            vec!["L:0.t", "g.t", "N:0.t", "a9.t"],
        ),
        (
            "group with air at both ends",
            vec![group(
                "G",
                t3(),
                vec![air("g0", 3.0), l(), air("g", 10.0), n(), air("g1", 4.0)],
            )],
            vec!["a0.t", "g0.t", "L:0.t", "g.t", "g1.t", "a9.t"],
        ),
        (
            "nested",
            vec![group(
                "H",
                t3(),
                vec![
                    lens("Q", json!({})),
                    air("h", 6.0),
                    group("G", t5(), vec![lens("L", t3()), air("g", 10.0), n()]),
                    air("h2", 3.0),
                ],
            )],
            vec!["Q:0.t", "h.t", "L:0.t", "g.t", "N:0.t", "h2.t", "a9.t"],
        ),
        (
            "nested at the end",
            vec![group(
                "H",
                t3(),
                vec![
                    lens("Q", json!({})),
                    air("h", 6.0),
                    group("G", t5(), vec![air("g", 10.0), lens("L", t3())]),
                ],
            )],
            vec!["Q:0.t", "h.t", "L:0.t", "g.t", "a9.t"],
        ),
    ]
}

/// プロジェクトの値 name（`L:0.t`・`g.t`）に d を足す
fn edit(p: &Value, name: &str, d: f64) -> Value {
    fn find<'a>(v: &'a mut Value, id: &str) -> Option<&'a mut Value> {
        for b in v.as_array_mut()? {
            if b["id"] == id {
                return Some(b);
            }
            if let Some(x) = b.get_mut("blocks").and_then(|x| find(x, id)) {
                return Some(x);
            }
        }
        None
    }
    let mut p = p.clone();
    let id = name.split([':', '.']).next().unwrap();
    let b = find(&mut p["blocks"], id).unwrap();
    let t = if name.contains(':') {
        &mut b["source"]["surfaces"][0]["t"]
    } else {
        &mut b["t"]
    };
    *t = json!(t.as_f64().unwrap() + d);
    p
}

/// 面の並び（厚さ・座標ブレークの値・曲率）が同じ
fn same(a: &System, b: &System, what: &str) {
    assert_eq!(a.surfaces.len(), b.surfaces.len(), "{what}");
    for (j, (x, y)) in a.surfaces.iter().zip(&b.surfaces).enumerate() {
        let near = |u: f64, v: f64| u == v || (u - v).abs() < 1e-12 * (1.0 + v.abs());
        let cb = |s: &lensbench_core::surface::Surface| s.is_coord_break().then(|| s.cb());
        let (p, q) = (cb(x).unwrap_or_default(), cb(y).unwrap_or_default());
        assert!(
            near(x.t, y.t) && near(x.c, y.c) && p.iter().zip(q).all(|(u, v)| near(*u, v)),
            "{what} 面 {j}: t {} {}, {p:?} {q:?}",
            x.t,
            y.t
        );
    }
}

/// s の値 name を、光が進む向きに d だけ変えた系
fn moved(s: &System, name: &str, d: f64) -> System {
    let q = s.param(name).unwrap_or_else(|e| panic!("{name}: {e}"));
    let v = s.get_param(q).unwrap();
    s.with_params(&[(q, v + d * v.signum())]).unwrap()
}

fn each(f: impl Fn(&str, &Value, &str)) {
    for (n, blocks, vars) in layouts() {
        for (fold, back) in [(false, false), (true, false), (false, true)] {
            let p = project(blocks.clone(), fold, back);
            for v in &vars {
                f(&format!("{n} fold {fold} back {back}: {v}"), &p, v);
            }
        }
    }
}

#[test]
fn a_changed_thickness_inside_a_tilted_block_is_the_reopened_project() {
    each(|what, p, v| {
        let want = open(&edit(p, v, 2.5));
        let s = open(p);
        same(&moved(&s, v, 2.5), &want, what);
        // 何度変えても、元の値へ戻せば元の面の並び
        let back = moved(&moved(&moved(&s, v, 2.5), v, -1.0), v, -1.5);
        same(&back, &s, what);
        // 値は後ろの間隔（戻りの分は入らない）
        let q = s.param(v).unwrap();
        let t = s.get_param(q).unwrap();
        assert!((t - t.round()).abs() < 1e-12, "{what}: {t}");
    });
}

/// 2 つの値を一緒に変える・ピックアップ・面の番号で変えても同じ
#[test]
fn several_values_and_pickups_move_the_return_too() {
    let (_, blocks, _) = layouts().swap_remove(4);
    let p = project(blocks, false, false);
    let s = open(&p);
    let id = |n: &str| s.param(n).unwrap();
    let both = s
        .with_params(&[(id("L:0.t"), 6.0), (id("h.t"), 9.0)])
        .unwrap();
    same(
        &both,
        &open(&edit(&edit(&p, "L:0.t", 2.0), "h.t", 3.0)),
        "two values",
    );
    // Q の厚みに L の厚みが付いてくる
    let (q, l) = (
        id("Q:0.t").surface().unwrap(),
        id("L:0.t").surface().unwrap(),
    );
    let mut t = s.clone();
    t.edit_raw(|rx| {
        rx.pickups.push(lensbench_core::pickup::Pickup::new(
            l,
            q,
            Kind::Thick,
            1.0,
            0.0,
        ));
        Ok(())
    })
    .unwrap();
    same(
        &moved(&t, "Q:0.t", 1.0),
        &open(&edit(&edit(&p, "Q:0.t", 1.0), "L:0.t", 1.0)),
        "pickup",
    );
}

/// 間隔環で決まる群の中の空気も、その厚さを書いた系と同じ
#[test]
fn a_gap_set_by_a_spacer_moves_the_return() {
    let l = |id| lens(id, json!({}));
    let g = |t| {
        project(
            vec![group("G", t3(), vec![l("L"), air("g", t), l("N")])],
            false,
            false,
        )
    };
    let mut p = g(10.0);
    p["mechanics"] = json!([{"name": "spacer", "gap": "g", "mech": {
        "bores": [{"z0": 0, "z1": 4, "diameter": 11}], "length": 4, "outer_diameter": 14}}]);
    let s = open(&p);
    // ソルブで決まる空気は名前で引かない
    let t = s.surfaces[s.param("L:0.t").unwrap().surface().unwrap() + 1].t;
    assert!((t - 10.0).abs() > 1.0, "{t}");
    same(&s, &open(&g(t)), "spacer");
}

/// システムファイルは関係ごと残る。関係を書けない .zmx には値で書く
#[test]
fn the_return_is_kept_in_a_system_file_and_written_as_values_in_a_zmx() {
    let zmx = std::env::temp_dir().join(format!("lb_place_returns_{}.zmx", std::process::id()));
    each(|what, p, v| {
        let s = open(p);
        let t = sysfile::from_str(&sysfile::to_string(&s).unwrap())
            .unwrap()
            .0;
        assert_eq!(t.place_returns, s.place_returns, "{what}");
        let q = s.param(v).unwrap();
        let to = s.get_param(q).unwrap() * 1.25;
        let (a, b) = (
            s.with_params(&[(q, to)]).unwrap(),
            t.with_params(&[(q, to)]).unwrap(),
        );
        same(&b, &a, what);
        lensbench_formats::zmx_write::save(&zmx, &a).unwrap();
        let o = lensbench_formats::zmx::LoadOptions {
            cfg: 1,
            catalog_dirs: env().glass_dirs,
            ..Default::default()
        };
        let f = lensbench_formats::zmx::load_with(&zmx, &o).unwrap();
        assert!(f.place_returns.is_empty());
        same(&f, &a, what);
    });
    std::fs::remove_file(&zmx).ok();
}

/// システムファイルの戻りの値がおかしければ誤り（黙って読まない）。誤りと注意には訳がある
#[test]
fn a_system_file_with_a_bad_return_is_refused() {
    lensbench_lang::register();
    let s = open(&project(vec![lens("L", t5())], false, false));
    let v: Value = serde_json::from_str(&sysfile::to_string(&s).unwrap()).unwrap();
    for (at, x, want) in [
        ("axis", json!([0, 0, 2]), "単位ベクトル"),
        ("span", json!([3, 3]), "座標ブレーク"),
        ("gap", json!(1), "間隔の値"),
    ] {
        let mut v = v.clone();
        v["system"]["place_returns"]["list"][0][at] = x;
        let e = sysfile::from_str(&v.to_string()).unwrap_err().to_string();
        let ja = lensbench_core::i18n::translate(&e);
        assert!(ja.contains(want), "{at}: {e} / {ja}");
    }
}

/// 傾けた範囲の前・中・後ろに面を足す・消すと、範囲の番号も動く。端の座標ブレークを消したら関係は外れて値が残る
#[test]
fn inserting_and_deleting_surfaces_keeps_the_return() {
    let p = project(vec![lens("L", t5())], false, false);
    let s = open(&p);
    let l = s.param("L:0.t").unwrap().surface().unwrap();
    let want = open(&edit(&p, "L:0.t", 2.5));
    for at in [1, l, l + 1, l + 2, l + 3] {
        let mut t = s.clone();
        t.insert_surface(at, Default::default()).unwrap();
        let v = t.param("L:0.t").unwrap();
        let mut t = t.with_params(&[(v, 6.5)]).unwrap();
        t.delete_surface(at).unwrap();
        // 媒質の境に足した面はガラスを切るので、厚さと座標ブレークだけを見る
        same(&t, &want, &format!("insert {at}"));
    }
    for cb in [l - 1, l + 2] {
        let mut t = s.clone();
        assert!(t.surfaces[cb].is_coord_break());
        let notes = t.delete_surface(cb).unwrap();
        assert!(t.place_returns.is_empty(), "{cb}");
        lensbench_lang::register();
        assert!(
            (notes.iter())
                .any(|n| lensbench_core::i18n::translate(n).contains("従わなくなりました")),
            "{notes:?}"
        );
    }
}

/// 傾けたブロックのあるプロジェクトを取り込むと、同じブロックを群に入れたのと同じ（傾けた取り込みでも、中の戻りは今の向きで
/// 置き直す）。折り曲げミラーの後ろでは、取り込みは中身を丸ごと鏡に映すので、x・y の傾きを逆に書いた群と同じ。
/// 取り込んだ系の中の厚みを変えても同じ
#[test]
fn an_imported_project_is_the_same_as_a_group() {
    let dir = std::env::temp_dir().join(format!("lb_place_returns_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let e = Env {
        base: dir.clone(),
        ..env()
    };
    let read = |p: &Value| {
        let q = Project::from_json(&p.to_string()).unwrap();
        expand(&q, &e, &ExpandOpts::default()).unwrap().system
    };
    for inner in [t5(), t3()] {
        let blocks = |d: f64, mirrored: bool| {
            let mut inner = inner.clone();
            for i in (0..2).filter(|_| mirrored) {
                inner["tilt"][i] = json!(-inner["tilt"][i].as_f64().unwrap());
            }
            let mut l = lens("L", inner);
            l["source"]["surfaces"][0]["t"] = json!(4.0 + d);
            vec![
                lens("Q", json!({})),
                air("h", 6.0),
                l,
                air("h2", 7.0),
                lens("N", json!({})),
                air("e", 1.0),
            ]
        };
        let mut f = project(vec![], false, false);
        let mut b = vec![json!({"type": "stop", "id": "s0", "semi": 30})];
        b.extend(blocks(0.0, false));
        f["blocks"] = json!(b);
        std::fs::write(dir.join("in.json"), f.to_string()).unwrap();
        for outer in [json!({}), t5(), t3()] {
            for fold in [false, true] {
                let mut i = json!({"type": "import", "id": "T", "source": {"file": {"path": "in.json", "from": 2}}});
                merge(&mut i, outer.clone());
                let a = read(&project(vec![i], fold, false));
                let g = |d| {
                    open(&project(
                        vec![group("T", outer.clone(), blocks(d, fold))],
                        fold,
                        false,
                    ))
                };
                let what = format!("{inner} in {outer} fold {fold}");
                let v = |s: &System, d: f64| {
                    let j = (1..s.surfaces.len())
                        .filter(|&j| s.surfaces[j].t.abs() == 4.0)
                        .nth(1)
                        .unwrap();
                    let q = lensbench_core::param::Param::new(j, Kind::Thick);
                    let t = s.get_param(q).unwrap();
                    s.with_params(&[(q, t + d * t.signum())]).unwrap()
                };
                same(&a, &g(0.0), &what);
                same(&v(&a, 1.5), &g(1.5), &what);
            }
        }
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// 傾きの無い系・偏心だけの系には戻りを付けない（計算の道は前のまま）
#[test]
fn untilted_systems_have_no_returns() {
    for place in [json!({}), json!({"decenter": [0, 1]})] {
        assert!(open(&project(vec![lens("L", place)], true, false))
            .place_returns
            .is_empty());
    }
}

/// 取り込んだプロジェクトの中で、空気で始まる傾けた群の前の間隔を変えると、取り込みの面の上書きに頭の空気も足して書き戻り、
/// 開き直した系は編集した系と同じ
#[test]
fn the_air_in_front_of_a_tilted_group_in_an_import_is_written_back() {
    use lensbench_project::writeback::{write_back, Edited};
    let dir = std::env::temp_dir().join(format!("lb_front_air_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let e = Env {
        base: dir.clone(),
        ..env()
    };
    for place in [json!({}), t5(), t3()] {
        let mut f = project(vec![], false, false);
        f["blocks"] = json!([
            {"type": "stop", "id": "s0", "semi": 30},
            lens("Q", json!({})),
            air("h", 6.0),
            group("G", place.clone(), vec![air("g0", 1.4), lens("L", json!({}))]),
            air("h2", 7.0),
            lens("N", json!({})),
            air("e", 1.0)
        ]);
        std::fs::write(dir.join("in.json"), f.to_string()).unwrap();
        let i = json!({"type": "import", "id": "T", "source": {"file": {"path": "in.json", "from": 2}}});
        let mut p = Project::from_json(&project(vec![i], false, false).to_string()).unwrap();
        let open = |p: &Project| expand(p, &e, &ExpandOpts::default()).unwrap();
        let x = open(&p);
        let q = x.system.param("T:1.t").unwrap();
        let want = x.system.with_params(&[(q, 9.0)]).unwrap();
        let ops: Vec<lensbench_project::edit_spec::EditOp> = serde_json::from_value(
            json!([{"op": "set_param", "param": format!("{}.t", q.index()), "value": 9.0}]),
        )
        .unwrap();
        let faces: Vec<_> = x.map.iter().map(|o| o.face.clone()).collect();
        let ed = Edited {
            system: &want,
            faces: &faces,
            before: &x.system,
            turned: &Default::default(),
        };
        let notes = write_back(&mut p, ed, &ops, &|_| Ok(()));
        assert!(notes.is_empty(), "{place}: {notes:?}");
        same(&open(&p).system, &want, &place.to_string());
    }
    std::fs::remove_dir_all(&dir).ok();
}
