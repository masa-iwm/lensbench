//! 面の誤差の .zmx の読み書き（矢高を次の面に足す Composite の面）: 往復で光線・近軸・面の番号が変わらないこと、
//! コンフィグで変わる誤差、書けないものの断りと注意

use crate::common::root;
use crate::figure::{a0, data, error, same_rays, terms, trace, wavy, with};
use lensbench_core::figure::{FigureError, Measure, Size, SizeUnit};
use lensbench_core::freeform::GridSag;
use lensbench_core::param::{Kind, Param};
use lensbench_core::pickup::Pickup;
use lensbench_core::surface::{SurfType, Surface};
use lensbench_core::{glass, System};
use lensbench_formats::zmx::merit::MeritRow;
use lensbench_formats::zmx::{self, LoadOptions};
use lensbench_formats::zmx_write;
use std::sync::Arc;

fn read(txt: &str) -> lensbench_core::Result<System> {
    let dir = root().join("tests/glass");
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![dir.clone()],
        ..Default::default()
    };
    zmx::build(
        &zmx::parse_text(txt)?,
        &opt,
        &glass::catalog_dirs(&[dir]),
        None,
    )
}

pub(crate) fn again(s: &System) -> System {
    read(&zmx_write::write(s).unwrap()).unwrap()
}

/// 頂点に、x と y で違う曲率のある格子
fn bowl() -> Arc<GridSag> {
    let mut g = GridSag::clone(&wavy());
    for (k, z) in g.z.iter_mut().enumerate() {
        let (x, y) = ((k % g.nx) as f64 - 20.0, (k / g.nx) as f64 - 20.0);
        *z = [3e-4 * (0.2 * x).cos() * (0.1 * y).cos(), 0.0, 0.0, 0.0];
    }
    g.fill_derivs();
    Arc::new(g)
}

/// 測った大きさ・角度のある、格子と Zernike（円の外で 0 のもの）と、そのまま足す項の誤差
fn mixed() -> Arc<FigureError> {
    let mut z = (*terms(true, 5.0, &[(4, 1e-4), (7, 3e-4)])).clone();
    z.extrapolate = false;
    // 光線が全部グリッドの中に入る広さにする（外は 0 で、縁の段は取り直すと少しずれる）
    let mut g = GridSag::clone(&wavy());
    (g.dx, g.dy) = (0.8, 0.8);
    g.fill_derivs();
    let mut d = data(Some(Arc::new(z)), Some(Arc::new(g)));
    d.size = Some(Size {
        measure: Measure::Pv,
        value: 1.5,
        unit: SizeUnit::Um,
        wavelength: None,
        radius: None,
    });
    d.angle = 25.0;
    d.added = Some(terms(false, 7.0, &[(2, 1e-4), (4, 2e-4), (8, 3e-4)]));
    error(d).unwrap()
}

/// 往復した光線の許容差 [mm]: 回したグリッドは x・y に沿って取り直すので、補間の分だけ違う
fn near(s: &System) -> f64 {
    let e = s.surfaces[1].figure_error.as_ref();
    match e.is_some_and(|e| e.grid().is_some() && e.angle() != 0.0) {
        true => 2e-6,
        false => 1e-10,
    }
}

/// 往復で光線・近軸が変わらず、2 回目からは面の数も変わらない
#[test]
fn a_figure_error_survives_the_round_trip() {
    let s = a0();
    let plain = [
        error(data(
            Some(terms(true, 7.0, &[(4, 2e-4), (5, 3e-4), (9, -1e-4)])),
            None,
        ))
        .unwrap(),
        error(data(None, Some(bowl()))).unwrap(),
        mixed(),
    ];
    for (i, e) in plain.into_iter().enumerate() {
        let s = with(&s, |d| d.figure_error = Some(e));
        let r = again(&s);
        let added = r.surfaces.len() - s.surfaces.len();
        assert!(added >= 1, "{i}");
        assert!(r.surfaces[1..=added].iter().all(|d| d.ignore), "{i}");
        assert!(r.surfaces[1 + added].figure().is_some(), "{i}");
        same_rays(&s, &r, near(&s));
        // 足す面の近軸の曲率は打ち消し合う（正規化半径で止まる Z4 のある 3 つ目だけ残る）
        let moves = r.import_notes.iter().any(|n| n.contains("paraxial"));
        assert_eq!(moves, i == 2, "{i}: {:?}", r.import_notes);
        let p = |s: &System| s.paraxial().efl;
        assert!((p(&s) - p(&r)).abs() < 1e-10, "{i}");
        let r2 = again(&r);
        assert_eq!(r2.surfaces.len(), r.surfaces.len(), "{i}");
        same_rays(&s, &r2, near(&s));
    }
}

/// 効かない誤差は、値を残して効かないまま読み戻る
#[test]
fn a_figure_error_that_is_off_stays_off() {
    let mut e = FigureError::clone(&mixed());
    e.set_on(false);
    let s = with(&a0(), |d| d.figure_error = Some(Arc::new(e)));
    let mut r = again(&s);
    let k = r
        .surfaces
        .iter()
        .position(|d| d.figure_error.is_some())
        .unwrap();
    assert!(r.surfaces[k].figure().is_none());
    same_rays(&s, &r, near(&s));
    r.set_param(Param::new(k, Kind::ErrOn), 1.0).unwrap();
    same_rays(
        &with(&a0(), |d| d.figure_error = Some(mixed())),
        &r,
        near(&s),
    );
}

/// 状態で変わる誤差は、面を 1 組のままコンフィグの行に書く（項の値・有り無し）。格子の違う誤差は、状態ごとの面にする
#[test]
fn a_figure_error_changes_between_the_configurations() {
    let s = a0();
    let set = |e: Option<Arc<FigureError>>| with(&s, |d| d.figure_error = e);
    let z = |v: &[(usize, f64)]| error(data(Some(terms(false, 7.0, v)), None));
    let z2 = |r: f64| error(data(Some(terms(true, r, &[(5, 4e-4), (9, 1e-4)])), None));
    let mut off = FigureError::clone(&mixed());
    off.set_on(false);
    let half = |g| {
        let mut d = data(None, Some(g));
        d.scale = 0.5;
        error(d)
    };
    let both = {
        let mut d = data(None, Some(bowl()));
        d.added = Some(terms(false, 7.0, &[(4, 1e-4), (5, 1e-4)]));
        error(d)
    };
    let cases = [
        (z(&[(5, 3e-4)]), z(&[(5, -1e-4), (8, 2e-4)]), 1),
        (z(&[(5, 3e-4)]), z2(6.0), 1),
        (z(&[(5, 3e-4)]), None, 1),
        (Some(mixed()), Some(Arc::new(off)), 3),
        (Some(mixed()), None, 3),
        // グリッドのある構成と、項だけの構成
        (both, z(&[(4, 1e-4), (5, 3e-4)]), 3),
        (error(data(None, Some(wavy()))), half(wavy()), 0),
        (error(data(None, Some(bowl()))), half(bowl()), 0),
    ];
    for (i, (a, b, adds)) in cases.into_iter().enumerate() {
        let (a, b) = (set(a), set(b));
        let txt = zmx_write::write_configs(&[a.clone(), b.clone()], &[]).unwrap();
        let m = read(&txt).unwrap();
        assert!(m.configs.is_some(), "{i}: {:?}", m.import_notes);
        if adds > 0 {
            assert_eq!(m.surfaces.len(), s.surfaces.len() + adds, "{i}");
        }
        let tol = near(&a);
        same_rays(&a, &m.config(1).unwrap(), tol);
        same_rays(&b, &m.config(2).unwrap(), tol);
        // 表のある系をそのまま書いても同じ
        let m2 = again(&m);
        assert!(
            m2.configs.is_some(),
            "{i}: {:?} {:?}",
            m2.import_notes,
            zmx_write::write_notes(&m)
        );
        assert_eq!(m2.surfaces.len(), m.surfaces.len(), "{i}");
        same_rays(&a, &m2.config(1).unwrap(), tol);
        same_rays(&b, &m2.config(2).unwrap(), tol);
        assert!((trace(&a).rays[3].opl - trace(&b).rays[3].opl).abs() > 1e-6);
    }
}

/// 足す面の後ろの面を指す番号（ソルブ・ピックアップ・絞り・基準面）は付け替わる
#[test]
fn the_other_surfaces_are_renumbered() {
    let s = with(&a0(), |d| {
        d.figure_error = error(data(Some(terms(false, 7.0, &[(5, 3e-4)])), None))
    });
    let r = again(&s);
    assert_eq!(r.stop(), s.stop() + 1);
    let of = |s: &System, n: usize| -> Vec<(usize, Kind)> {
        s.solves
            .iter()
            .map(|q| (q.surf + n, q.kind.param_kind()))
            .collect()
    };
    assert!(!s.solves.is_empty());
    assert_eq!(of(&r, 0), of(&s, 1));
}

/// 受けられない種類の面は、設計の形で書いて注意を出す
#[test]
fn a_surface_that_cannot_take_it_is_noted() {
    let s = with(&a0(), |d| {
        d.set_type(SurfType::Binary2);
        d.figure_error = error(data(Some(terms(false, 7.0, &[(5, 3e-4)])), None));
    });
    let said = |s: &System| {
        let n = zmx_write::write_notes(s);
        n.iter().any(|n| n.contains("nominal shape"))
    };
    assert!(said(&s));
    assert!(!said(&with(&a0(), |d| d.figure_error = Some(mixed()))));
}

fn astigmatic() -> Option<Arc<FigureError>> {
    error(data(Some(terms(false, 7.0, &[(5, 3e-4)])), None))
}

/// 誤差のある面の前の無視した玉・厚さのある面・ピックアップの元の面は、足す面で上書きしない
#[test]
fn ignored_surfaces_with_values_are_kept() {
    let lens = |c: f64, mat: &str| Surface {
        c,
        t: 3.0,
        mat: mat.into(),
        semi: 5.0,
        ignore: true,
        ..Default::default()
    };
    let blank = Surface {
        ignore: true,
        ..Default::default()
    };
    let put = |v: Vec<Surface>, picked: bool| {
        let mut rx = a0().into_prescription();
        let k = v.len() + 1;
        rx.insert_surfaces(1, v);
        rx.surfaces[k].figure_error = astigmatic();
        if picked {
            rx.pickups
                .push(Pickup::new(k + 1, k - 1, Kind::Thick, 1.0, 2.0));
        }
        rx.build_raw().unwrap()
    };
    let s = put(vec![lens(0.02, "N-BK7"), lens(-0.02, "")], false);
    let r = again(&s);
    for k in 1..3 {
        assert_eq!(r.surfaces[k].c, s.surfaces[k].c);
        assert_eq!(r.surfaces[k].t, 3.0);
        assert_eq!(r.surfaces[k].mat, s.surfaces[k].mat);
    }
    same_rays(&s, &r, 1e-10);
    // 何も無い面だけ使う
    for (d, picked, more) in [
        (lens(0.0, ""), false, 1),
        (blank.clone(), true, 1),
        (blank, false, 0),
    ] {
        let s = put(vec![d], picked);
        assert_eq!(again(&s).surfaces.len(), s.surfaces.len() + more);
    }
}

/// 足す面の厚さ・円錐係数は、無視する面に残り、ピックアップの元になる。パラメータが元のものは値だけ読んで注意を出す
#[test]
fn pickups_from_a_composite_surface() {
    let s = with(&a0(), |d| d.figure_error = astigmatic());
    let t = zmx_write::write(&s).unwrap().replace("\r\n", "\n");
    // 面 k の行を書き換える
    let edit = |t: &str, k: usize, f: &dyn Fn(&str) -> String| {
        let (a, b) = t.split_at(t.find(&format!("SURF {k}\n")).unwrap());
        let n = b[1..].find("\nSURF ").map_or(b.len(), |i| i + 2);
        format!("{a}{}{}", f(&b[..n]), &b[n..])
    };
    let thick = |b: &str, v: &str| -> String {
        let l = |l: &str| match l.starts_with("  DISZ ") {
            true => format!("  DISZ {v}\n"),
            false => format!("{l}\n"),
        };
        b.lines().map(l).collect()
    };
    let t = edit(&t, 1, &|b| thick(b, "3\n  CONI 0.5"));
    let t3 = edit(&t, 3, &|b| thick(b, "3.5\n  PZUP 1 1 0.5 0"));
    let r = read(&t3).unwrap();
    assert!(r.surfaces[1].ignore);
    assert_eq!((r.surfaces[1].t, r.surfaces[1].k), (3.0, 0.5));
    assert_eq!(r.surfaces[3].t, 3.5);
    // コンフィグで変わる足す面の厚さにも付いていく
    let m = read(&format!(
        "{t3}MNUM 2 1\nTHIC 1 1 3 0 0 0 1 1 1 0 0 \"\" 0\nTHIC 1 2 4 0 0 0 1 1 1 0 0 \"\" 0\n"
    ))
    .unwrap();
    assert_eq!(m.config(2).unwrap().surfaces[3].t, 4.5);
    // 書いて読んでも残る
    let r2 = again(&r);
    assert_eq!(r2.surfaces[1].t, 3.0);
    assert_eq!(r2.surfaces.last().unwrap().t, r.surfaces.last().unwrap().t);
    same_rays(&r, &r2, 1e-10);
    // 足す面の PARM 2 を元にする厚さ
    let from_parm = edit(&t, 3, &|b| thick(b, "3.5\n  PZUP 1 1 0 7"));
    let r = read(&from_parm).unwrap();
    assert_eq!(r.surfaces[3].t, 3.5);
    assert!(r
        .import_notes
        .iter()
        .any(|n| n.contains("was read as its value")));
}

/// 足す面で面の番号が変わる系では、評価関数の行（面の番号を書く）は書かずに注意を返す
#[test]
fn the_merit_function_is_not_written_with_shifted_surfaces() {
    let s = with(&a0(), |d| d.figure_error = astigmatic());
    let row = MeritRow::new("REAY", [3.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0], 1.0, 1.0);
    let dir = std::env::temp_dir().join(format!("lb_merit_figure_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("out.zmx");
    let rows = |s: &System| {
        let notes = zmx_write::save_with_merit(&path, s, std::slice::from_ref(&row)).unwrap();
        let n = zmx::merit::merit_function(&path).unwrap().rows.len();
        (
            n,
            notes.iter().any(|n| n.contains("figure errors renumber")),
        )
    };
    assert_eq!(rows(&s), (0, true));
    // 足す面の場所がもうあれば、番号は変わらない
    assert_eq!(rows(&again(&s)), (1, false));
    std::fs::remove_dir_all(&dir).ok();
}
