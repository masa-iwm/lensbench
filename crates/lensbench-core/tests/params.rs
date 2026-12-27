//! 系を作り直さずにパラメータを変える: 変えた系の追跡が、同じ値の .zmx を読み直した系の追跡とビット一致する。

use crate::common::root;
use lensbench_core::param::{Kind, Param};
use lensbench_core::system::{FieldSel, PolIn};
use lensbench_core::System;
use lensbench_formats::zmx::{self, LoadOptions};
use lensbench_formats::zmx_write;
use std::time::Instant;

fn load(name: &str) -> System {
    zmx::load_with(
        &root().join("tests/refs").join(name).join("system.zmx"),
        &LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap()
}

/// .zmx に書いて同じガラスで読み直す
fn reload(s: &System) -> System {
    let txt = zmx_write::write(s).unwrap();
    let raw = zmx::parse_text(&txt).unwrap();
    zmx::build(
        &raw,
        &LoadOptions {
            cfg: 1,
            glasses: Some((*s.glasses).clone()),
            ..Default::default()
        },
        &[],
        None,
    )
    .unwrap()
}

fn grid() -> (Vec<f64>, Vec<f64>) {
    let mut px = Vec::new();
    let mut py = Vec::new();
    for i in 0..9 {
        for j in 0..9 {
            let (x, y) = (i as f64 / 4.0 - 1.0, j as f64 / 4.0 - 1.0);
            if x * x + y * y <= 1.0 {
                px.push(x);
                py.push(y);
            }
        }
    }
    (px, py)
}

/// 全視野・全波長の追跡のビット列
fn bits(s: &System) -> Vec<u64> {
    let (px, py) = grid();
    let mut out = Vec::new();
    for f in 0..s.fields.len() {
        for w in 0..s.wavelengths.len() {
            let t = s
                .try_trace(FieldSel::Index(f), &px, &py, Some(w), None, false)
                .unwrap();
            for r in &t.rays {
                out.extend(r.xyz.iter().chain(&r.lmn).map(|v| v.to_bits()));
                out.push(r.opl.to_bits());
                out.push(r.status.code() as u64);
                out.push(r.vig as u64);
            }
        }
    }
    out
}

fn same(a: &System, b: &System, what: &str) {
    let (x, y) = (bits(a), bits(b));
    assert_eq!(x.len(), y.len());
    let diff = x.iter().zip(&y).filter(|(p, q)| p != q).count();
    assert_eq!(diff, 0, "{what}: {diff} 個の値が違う");
}

fn changes(s: &System) -> Vec<Vec<(Param, f64)>> {
    let p = |t: &str| s.param(t).unwrap();
    vec![
        vec![(p("2.c"), -3.1e-3)],
        vec![(p("4.r"), 20.5)],
        vec![(p("1.k"), -0.3)],
        vec![(p("1.a4"), 2.5e-6), (p("1.a6"), -1e-8)],
        vec![(p("3.t"), 1.25)],
        vec![(p("7.t"), 19.7)],
        // 傾き偏心: 既にある面（前・後とも）、まだない面、鏡
        vec![(p("2.dy"), 0.35), (p("2.tx"), 1.2)],
        vec![(p("3.tz"), 2.5), (p("3.dx"), 0.1)],
        vec![(p("4.dx"), 0.05), (p("4.ty"), -0.3)],
        vec![(p("8.tx"), 30.2)],
        vec![(p("6.tz"), 1.0), (p("7.dy"), -0.02), (p("2.c"), -2.5e-3)],
    ]
}

#[test]
fn changed_system_traces_bit_identical_to_reloaded_zmx() {
    for name in ["C0", "C1", "A0", "E1"] {
        let base = load(name);
        let list = if name.starts_with('C') {
            changes(&base)
        } else {
            let p = |t: &str| base.param(t).unwrap();
            vec![
                vec![(p("2.c"), base.surfaces[2].c * 1.01)],
                vec![(p("3.t"), base.surfaces[3].t + 0.1)],
            ]
            .into_iter()
            // 厚さのソルブで決まる厚さは変えられない（E1 の面 3）
            .filter(|ch| {
                ch.iter().all(|(q, _)| {
                    base.pickup_of(*q).is_none()
                        && !(q.name().ends_with(".t")
                            && base.solves.iter().any(|z| z.surf == q.index()))
                })
            })
            .chain([vec![(p("1.t"), base.surfaces[1].t + 0.1)]])
            .chain([vec![(p("2.dx"), 0.05), (p("2.tx"), 0.2)]])
            .collect()
        };
        // 追跡してキャッシュを作ってから変える（残したキャッシュが正しいことも確かめる）
        bits(&base);
        for ch in list {
            let names: Vec<String> = ch
                .iter()
                .map(|(p, v)| format!("{}={v}", p.name()))
                .collect();
            let what = format!("{name} {}", names.join(" "));
            let a = base.with_params(&ch).unwrap();
            let r = reload(&a);
            same(&a, &r, &what);
            let mut b = base.clone();
            bits(&b);
            b.set_params(&ch).unwrap();
            same(&b, &r, &format!("{what}（set）"));
            // 値を読み返せる
            for (p, v) in &ch {
                let got = a.get_param(*p).unwrap();
                assert!(
                    (got - v).abs() <= 1e-15 * v.abs(),
                    "{what}: {} = {got}",
                    p.name()
                );
            }
        }
    }
}

#[test]
fn surfaces_by_name_and_errors() {
    let mut s = load("C0");
    s.edit_raw(|p| {
        p.surfaces[3].comment = "L1 back".into();
        p.surfaces[6].comment = "dup".into();
        p.surfaces[7].comment = "DUP".into();
        Ok(())
    })
    .unwrap();
    assert_eq!(s.find_surface("3").unwrap(), 3);
    assert_eq!(s.find_surface(" l1 BACK ").unwrap(), 3);
    assert_eq!(s.param("L1 back.t").unwrap(), Param::new(3, Kind::Thick));
    assert!(s.find_surface("dup").is_err());
    assert!(s.find_surface("99").is_err());
    assert!(s.param("3.xx").is_err());
    assert!(s.param("2.a4").is_err(), "標準面に非球面係数");
    assert!(s.param("8.dn").is_err(), "鏡の媒質");
    assert_eq!(s.param("objx").unwrap(), Param::obj_x());
    assert!(s.set_param(Param::obj_x(), 1.0).is_err());
    // 途中にエラーがあれば何も変えない（キャッシュも元のまま使える）
    let before = bits(&s);
    let t3 = s.surfaces[3].t;
    assert!(s
        .set_params(&[
            (s.param("3.t").unwrap(), t3 + 1.0),
            (s.param("2.c").unwrap(), f64::NAN)
        ])
        .is_err());
    assert_eq!(s.surfaces[3].t, t3);
    assert_eq!(bits(&s), before);
}

#[test]
fn index_offsets() {
    let base = load("C0");
    let wp = base.primary;
    // 面 1 の後の媒質（N-SK16）
    let a = base
        .with_params(&[
            (base.param("1.dn").unwrap(), 1e-3),
            (base.param("1.disp").unwrap(), 0.02),
        ])
        .unwrap();
    for w in 0..base.wavelengths.len() {
        let b0 = base.n(1)[w];
        let want = b0 + 1e-3 + 0.02 * (b0 - base.n(1)[wp]);
        assert_eq!(a.n(1)[w], want);
        assert_eq!(a.base_index(1, w), b0);
    }
    // 追跡は変わる
    assert_ne!(bits(&a), bits(&base));
    // 0 に戻すと元とビット一致
    let mut b = a.clone();
    b.set_params(&[
        (b.param("1.dn").unwrap(), 0.0),
        (b.param("1.disp").unwrap(), 0.0),
    ])
    .unwrap();
    assert_eq!(b.base_index(1, 0), b.n(1)[0]);
    same(&b, &base, "dn を 0 に戻す");
    // 鏡の後は前の媒質を引き継ぐ: 鏡の前の空気（面 7 の後）にずれを与えると鏡（面 8）の n も変わる
    let c = base
        .with_params(&[(base.param("7.dn").unwrap(), 2e-4)])
        .unwrap();
    assert_eq!(c.n(8), c.n(7));
    assert_eq!(c.n(8)[wp], base.n(8)[wp] + 2e-4);
    // ずれをかける前の値は、鏡の後でもずれを含まない
    assert_eq!(c.base_index(8, wp), base.n(8)[wp]);
    // .zmx には書けない
    assert!(zmx_write::write(&c).is_err());
}

/// 変更 1 回のコスト（変更＋最初の追跡に要る前処理）。値は表示のみ
#[test]
fn change_cost() {
    let base = load("C1");
    let (px, py) = grid();
    base.try_trace(FieldSel::Index(1), &px, &py, None, None, false)
        .unwrap();
    let n = 2000;
    for (label, p) in [
        ("曲率", base.param("2.c").unwrap()),
        ("厚さ", base.param("3.t").unwrap()),
        ("傾き", base.param("4.tx").unwrap()),
        ("dn", base.param("1.dn").unwrap()),
    ] {
        let v0 = base.get_param(p).unwrap();
        let t0 = Instant::now();
        for i in 0..n {
            let s = base.with_params(&[(p, v0 + 1e-6 * i as f64)]).unwrap();
            std::hint::black_box(s.frames());
        }
        let dt = t0.elapsed().as_secs_f64() / n as f64;
        let t1 = Instant::now();
        for i in 0..n / 10 {
            let s = base.with_params(&[(p, v0 + 1e-6 * i as f64)]).unwrap();
            std::hint::black_box(
                s.try_trace(FieldSel::Index(1), &px[..1], &py[..1], None, None, false)
                    .unwrap(),
            );
        }
        let dt1 = t1.elapsed().as_secs_f64() / (n / 10) as f64;
        println!(
            "{label}: 複製＋変更＋座標系 {:.1} µs、主光線 1 本まで（エイミング込み） {:.1} µs",
            dt * 1e6,
            dt1 * 1e6
        );
    }
}

/// 曲率を変えると面の交点の求め方（平面・曲面）も変わる: 平面にして追跡してから曲面に戻した系の偏光追跡
/// （座標系のキャッシュを引き継ぐ経路）が、キャッシュを捨てた系とビット一致する（のレビュー）
#[test]
fn surface_shape_cache_follows_curvature_changes() {
    use lensbench_core::coating::{Coatings, C64};
    let one = C64::new(1.0, 0.0);
    let zero = C64::new(0.0, 0.0);
    let pols = [[one, zero], [zero, one]];
    let (px, py) = (vec![0.0, 0.3, -0.5, 0.7], vec![0.0, 0.6, 0.2, -0.4]);
    for name in ["C0", "C1"] {
        let base = load(name);
        let p = Param::new(2, Kind::Curv);
        let c0 = base.get_param(p).unwrap();
        assert!(c0 != 0.0, "{name}: 面 2 が平面");
        let flat = base.with_params(&[(p, 0.0)]).unwrap();
        let coat = Coatings::for_system(&flat).unwrap_or_default();
        let f = FieldSel::Index(1.min(flat.fields.len() - 1));
        flat.try_trace_pol(f, &px, &py, None, PolIn::new(&pols, &coat))
            .unwrap();
        let back = flat.with_params(&[(p, c0)]).unwrap();
        let fresh = back.prescription().clone().build_raw().unwrap();
        let a = back
            .try_trace_pol(f, &px, &py, None, PolIn::new(&pols, &coat))
            .unwrap();
        let b = fresh
            .try_trace_pol(f, &px, &py, None, PolIn::new(&pols, &coat))
            .unwrap();
        for (i, (ra, rb)) in a.trace.rays.iter().zip(&b.trace.rays).enumerate() {
            for k in 0..3 {
                assert_eq!(
                    ra.xyz[k].to_bits(),
                    rb.xyz[k].to_bits(),
                    "{name} 光線 {i}: {:?} と {:?}",
                    ra.xyz,
                    rb.xyz
                );
            }
        }
    }
}

/// パラメータの付く先は種類から決まり、番号の意味は付く先で決まる。食い違う付く先は使えない
#[test]
fn params_carry_their_target() {
    use lensbench_core::param::Target;
    use lensbench_core::units::UnitKind;
    assert_eq!(Param::new(3, Kind::Thick).target, Target::Surf(3));
    assert_eq!(
        Param::new(2, Kind::Unit(UnitKind::Tx)).target,
        Target::Unit(2)
    );
    assert_eq!(Param::obj_x().target, Target::System);
    assert_eq!(Param::new(3, Kind::Thick).surface(), Some(3));
    assert_eq!(Param::unit(2, UnitKind::Tx).surface(), None);
    assert_eq!(Param::unit(2, UnitKind::Tx).unit_index(), Some(2));
    let s = load("A0");
    let p = s.param("2.t").unwrap();
    assert_eq!(p, Param::new(2, Kind::Thick));
    let bad = Param {
        target: Target::System,
        kind: Kind::Thick,
    };
    assert!(s.check_param(bad).is_err());
    // ピックアップ・マクロのソルブだけの量（PARM の番号）はパラメータにならない
    assert!(s.param("2.p1").is_err());
    // 半直径・面の無視・開口の最大の半径・面の前後の傾き偏心の値・膜・熱膨張係数はマルチコンフィグの表の行だけ（最適化の変数・微分には
    // 使えない）
    for n in [
        "2.semi",
        "2.ignore",
        "2.apmax",
        "2.before0",
        "2.after3",
        "2.coating",
        "2.tce",
    ] {
        assert!(s.param(n).unwrap().kind.is_table_only(), "{n}");
    }
}

/// 厚みと後ろの媒質だけの面の並び（面 1 が絞り。edit で面を直す）
fn simple(
    rows: &[(f64, lensbench_core::material::Material)],
    edit: impl Fn(&mut Vec<lensbench_core::surface::Surface>),
) -> System {
    let mut s = load("A0");
    s.edit(|p| {
        p.units.clear();
        p.solves.clear();
        p.pickups.clear();
        p.surfaces.truncate(rows.len());
        for (d, (t, m)) in p.surfaces.iter_mut().zip(rows) {
            *d = lensbench_core::surface::Surface {
                t: *t,
                mat: m.clone(),
                ..Default::default()
            };
        }
        p.surfaces[1].stop = true;
        p.glrs = 1;
        edit(&mut p.surfaces);
        Ok(())
    })
    .unwrap();
    s
}

/// 負のガラスの厚みは光の進む向きで見る: 裏面鏡の戻り（系の厚みは負）は正しく、往路か復路が逆なら挙げる
#[test]
fn negative_glass_follows_the_light() {
    use lensbench_core::material::Material;
    let glass = || Material::Glass("N-BK7".into());
    let of = |rows: &[(f64, Material)]| simple(rows, |_| {}).negative_glass();
    let air = || Material::Air;
    let back = |go: f64, ret: f64| {
        let mirror = (ret, Material::Mirror);
        of(&[
            (10.0, air()),
            (go, glass()),
            mirror,
            (-20.0, air()),
            (0.0, air()),
        ])
    };
    assert!(back(5.0, -5.0).is_empty());
    assert_eq!(back(-5.0, -5.0), [(1, -5.0)]);
    assert_eq!(back(5.0, 5.0), [(2, -5.0)]);
    // ガラスの中の境でない面は、足した厚みで見る
    let inner = |a: f64, b: f64| {
        of(&[
            (10.0, air()),
            (a, glass()),
            (b, glass()),
            (20.0, air()),
            (0.0, air()),
        ])
    };
    assert!(inner(8.0, -3.0).is_empty());
    assert_eq!(inner(3.0, -8.0), [(1, -5.0)]);
}

/// 無視した面は光が通らないので、厚みも材料も数えない（構成ごとに光路を切り替える系の、使わない側の面）
#[test]
fn ignored_surfaces_are_not_glass_or_lenses() {
    use lensbench_core::material::Material;
    let (air, glass) = (|| Material::Air, || Material::Glass("N-BK7".into()));
    // 玉（厚み 3）・空気 10 の後に、鏡で戻る側の面（鏡・負の厚みの玉）、その後ろに玉と像
    let rows = [
        (10.0, air()),
        (3.0, glass()),
        (10.0, air()),
        (-20.0, Material::Mirror),
        (-4.0, glass()),
        (-5.0, air()),
        (3.0, glass()),
        (20.0, air()),
        (0.0, air()),
    ];
    let of = |ignore: std::ops::Range<usize>| {
        let s = simple(&rows, |v| {
            v[ignore.clone()].iter_mut().for_each(|d| d.ignore = true)
        });
        (s.negative_glass(), s.overlaps())
    };
    assert_eq!(of(3..6), (vec![], vec![]));
    // 無視した玉の材料は、後ろの面の媒質にもならない（面 5 を残しても、空気どうしの境）
    assert_eq!(of(3..5), (vec![], vec![]));
    // 鏡だけを無視すると、残った玉は裏返っている
    assert_eq!(of(3..4).0, [(4, -4.0)]);
    // 無視しなければ、鏡の後の玉は正しい向きで、使わない側の玉（面 6）だけが裏返る
    assert_eq!(of(0..0).0, [(6, -3.0)]);
}

/// 構成ごとに光路を切り替えるビームスプリッターの系（使わない側の面を無視する .zmx）は、どの構成でも作れる系
#[test]
fn switched_beam_splitters_have_no_negative_glass() {
    // tests/bs_configs の .zmx はガラスのカタログ LBSCH（試験の SCHOTT.AGF と同じもの）を使う
    let lb = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("params_lbsch");
    std::fs::create_dir_all(&lb).unwrap();
    std::fs::copy(root().join("tests/glass/SCHOTT.AGF"), lb.join("LBSCH.AGF")).unwrap();
    let opt = LoadOptions {
        catalog_dirs: vec![root().join("tests/glass"), lb],
        ..Default::default()
    };
    for name in ["cube", "plate_back", "p16"] {
        let f = root().join(format!("tests/bs_configs/{name}.zmx"));
        for (k, s) in zmx::load_configs(&f, &opt, &[]).unwrap().iter().enumerate() {
            assert!(s.surfaces.iter().any(|d| d.ignore), "{name} {k}");
            assert_eq!(s.negative_glass(), [], "{name} {k}");
            assert_eq!(s.overlaps(), [], "{name} {k}");
        }
    }
}

/// 玉・鏡の間の空気は合計で見る: 間の仮の面・絞りの手前が負でも、次の玉が先にあれば挙げない。物体と像面までは見ない
#[test]
fn overlaps_look_at_the_whole_air_between_lenses() {
    use lensbench_core::material::Material;
    use lensbench_core::surface::Tilt;
    let (air, glass) = (|| Material::Air, || Material::Glass("N-BK7".into()));
    // 玉（厚み 3）・空気 a・仮の面・空気 b・玉・像まで c
    let two = |a: f64, b: f64, c: f64, tilt: f64| {
        let rows = [
            (10.0, air()),
            (3.0, glass()),
            (a, air()),
            (b, air()),
            (3.0, glass()),
            (c, air()),
            (0.0, air()),
        ];
        let turn = |v: &mut Vec<lensbench_core::surface::Surface>| {
            let d = [0.0, 0.0, tilt, 0.0, 0.0];
            v[3].before = (tilt != 0.0).then_some(Tilt { d, order: 0 });
        };
        simple(&rows, turn).overlaps()
    };
    assert!(two(-4.0, 14.0, 40.0, 0.0).is_empty());
    assert!(two(14.0, -4.0, -40.0, 0.0).is_empty());
    assert!(two(-4.0, 4.0, 40.0, 0.0).is_empty());
    assert_eq!(two(-4.0, 1.0, 40.0, 0.0), [(2, 4, -3.0)]);
    // 間で傾いても同じ
    assert!(two(-4.0, 14.0, 40.0, 5.0).is_empty());
    assert_eq!(two(-4.0, 1.0, 40.0, 5.0).len(), 1);
    // 鏡の後ろは負の厚みが光の向き
    let back = |t: f64| {
        let rows = [
            (10.0, air()),
            (3.0, glass()),
            (40.0, air()),
            (t, Material::Mirror),
            (-3.0, glass()),
            (-20.0, air()),
            (0.0, air()),
        ];
        simple(&rows, |_| {}).overlaps()
    };
    assert!(back(-10.0).is_empty());
    assert_eq!(back(10.0), [(3, 4, -10.0)]);
}
