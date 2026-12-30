//! 矢高を次の面に足す面（OpticStudio の Composite）を OpticStudio と比べる。
//!
//! 基準は tests/composite_os（OpticStudio 2026 R1.01。どちらも BatchRayTrace の像面の光線と EFFL）:
//! - composite.json: OpticStudio で組んだ系の .zmx（光線に効かない行は除いた）。読んで面の誤差にした系の光線を見る
//! - written.json: ここで組んだ面の誤差のある系（[`written`]）を .zmx に書き、OpticStudio で開いて測った値。近軸の量が
//!   誤差の無い系と同じことも見る

use crate::common::root;
use crate::figure::{data, error, terms};
use crate::figure_zmx::again;
use lensbench_core::figure::{ErrorGrid, FigureError};
use lensbench_core::freeform::GridSag;
use lensbench_core::solves::{Solve, SolveKind};
use lensbench_core::surface::{Material, SurfType, Surface};
use lensbench_core::{glass, FieldSel, System};
use lensbench_formats::zmx::{self, LoadOptions};
use lensbench_formats::zmx_write;
use serde_json::Value;
use std::sync::Arc;

fn refs(name: &str) -> Value {
    let p = root().join("tests/composite_os").join(name);
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn read(txt: &str) -> System {
    let dir = root().join("tests/glass");
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![dir.clone()],
        ..Default::default()
    };
    let dirs = glass::catalog_dirs(&[dir]);
    zmx::build(&zmx::parse_text(txt).unwrap(), &opt, &dirs, None).unwrap()
}

fn text(c: &Value) -> String {
    let l = c["zmx"].as_array().unwrap().iter();
    l.map(|l| l.as_str().unwrap())
        .collect::<Vec<_>>()
        .join("\n")
}

/// 像面の光線の、位置 [mm] と方向の違いの最大
fn miss(s: &System, pupil: &Value, image: &Value) -> (f64, f64) {
    let p = |k: usize| -> Vec<f64> {
        let v = pupil.as_array().unwrap().iter();
        v.map(|p| p[k].as_f64().unwrap()).collect()
    };
    let (px, py) = (p(0), p(1));
    let (mut dx, mut dl, mut n) = (0f64, 0f64, 0);
    for f in 0..s.fields.len() {
        let t = s
            .try_trace(FieldSel::Index(f), &px, &py, None, None, true)
            .unwrap();
        for (i, r) in t.rays.iter().enumerate() {
            let o = &image[f * px.len() + i];
            assert_eq!(o.is_null(), !r.status.is_ok(), "field {f} ray {i}");
            if o.is_null() {
                continue;
            }
            n += 1;
            // 鏡の後の方向は、逆向きの約束のことがある
            let sign = (r.lmn[2] * o[5].as_f64().unwrap()).signum();
            for k in 0..2 {
                dx = dx.max((r.xyz[k] - o[k].as_f64().unwrap()).abs());
                dl = dl.max((sign * r.lmn[k] - o[k + 3].as_f64().unwrap()).abs());
            }
        }
    }
    assert!(n > px.len(), "{n}");
    (dx, dl)
}

/// OpticStudio で組んだ Composite の面のある系を読むと、像面の光線が合う
#[test]
fn composite_surfaces_match_opticstudio() {
    let v = refs("composite.json");
    for (name, c) in v["cases"].as_object().unwrap() {
        // Irregular が混ざると OpticStudio の側の求め方（数値の微分らしい）で 1e-6 mm 違う。足す面を z のまわりに回した系は、
        // OpticStudio が矢高を光線の頂点の平面での位置で求める（受ける面の矢高の分だけ横にずれる）ので違う
        let tol = match name.as_str() {
            n if n.starts_with("c_") || n == "g_to_Irregular" => 2e-6,
            "f_addon_tz" => 3e-4,
            _ => 1e-11,
        };
        let s = read(&text(c));
        let mut all = vec![(s.clone(), &c["image"])];
        for (i, k) in c["configs"].as_array().into_iter().flatten().enumerate() {
            all.push((s.config(i + 1).unwrap(), &k["image"]));
        }
        for (s, image) in all {
            let (dx, dl) = miss(&s, &v["pupil"], image);
            assert!(dx < tol && dl < tol, "{name}: {dx:e} {dl:e}");
        }
    }
}

fn grid(f: impl Fn(f64, f64) -> f64) -> Arc<GridSag> {
    let (nx, ny) = (33, 33);
    let z = |k: usize| {
        let (x, y) = ((k % nx) as f64 - 16.0, (k / nx) as f64 - 16.0);
        [f(0.7 * x, 0.7 * y), 0.0, 0.0, 0.0]
    };
    let mut g = GridSag {
        nx,
        ny,
        dx: 0.7,
        dy: 0.7,
        xdec: 0.0,
        ydec: 0.0,
        z: (0..nx * ny).map(z).collect(),
        nodata: vec![false; nx * ny],
        linear: false,
        cells: Default::default(),
    };
    g.fill_derivs();
    Arc::new(g)
}

/// 面の誤差のある系（名前と、構成ごとの系）。面 2 が玉の前の面
fn written() -> Vec<(&'static str, Vec<System>)> {
    let s = read(&text(&refs("composite.json")["cases"]["a_plain"]));
    let edit = |s: &System, f: &dyn Fn(&mut Vec<Surface>)| {
        let mut p = s.clone().into_prescription();
        f(&mut p.surfaces);
        p.build_raw().unwrap()
    };
    let put = |s: &System, k: usize, e: &Option<Arc<FigureError>>| {
        edit(s, &|v| v[k].figure_error = e.clone())
    };
    let z = |fringe, v: &[(usize, f64)]| error(data(Some(terms(fringe, 11.0, v)), None));
    let std = z(
        false,
        &[
            (2, 1e-4),
            (4, 6e-4),
            (5, 2e-4),
            (8, -1e-4),
            (11, 2e-4),
            (13, 1e-4),
        ],
    );
    let fringe = z(true, &[(4, 5e-4), (6, 2e-4), (7, 1e-4), (9, -2e-4)]);
    let bowl = grid(|x, y| 4e-4 * (0.21 * x).cos() * (0.13 * y).cos() + 1e-5 * x);
    let with_grid = |angle: f64, scale: f64, more: bool| {
        let mut d = data(None, None);
        d.grid = Some(ErrorGrid {
            data: bowl.clone(),
            file: String::new(),
        });
        d.angle = angle;
        d.scale = scale;
        d.added = more.then(|| terms(false, 9.0, &[(4, 3e-4), (6, 2e-4)]));
        error(d)
    };
    let inside = {
        let mut t = (*terms(false, 6.0, &[(5, 3e-4), (7, 2e-4)])).clone();
        t.extrapolate = false;
        error(data(Some(Arc::new(t)), None))
    };
    // 正規化半径で止まる項とグリッドを一緒に回したもの
    let mixed = {
        let mut d = data(None, None);
        d.zern = inside
            .as_ref()
            .and_then(|e| e.parts().zern.first().cloned())
            .map(Arc::new);
        d.grid = Some(ErrorGrid {
            data: bowl.clone(),
            file: String::new(),
        });
        d.angle = -40.0;
        error(d)
    };
    let solved = {
        // 像面は近軸の焦点、絞りは玉の後ろ
        let mut p = s.clone().into_prescription();
        p.surfaces[1].stop = false;
        p.surfaces[3].stop = true;
        p.solves.push(Solve {
            surf: 3,
            kind: SolveKind::MarginalHeight { height: 0.0 },
        });
        p.build().unwrap()
    };
    let of = |t: SurfType| {
        edit(&s, &|v| {
            v[2].set_type(t);
            if t == SurfType::EvenAsph {
                v[2].set_asph(vec![0.0, 1e-6]);
            }
        })
    };
    let mirror = edit(&s, &|v| {
        v[1].t = 40.0;
        v[2].mat = Material::Mirror;
        v[2].c = -1.0 / 300.0;
        v[2].t = -60.0;
        v[3].t = -20.0;
    });
    let one = |s: System| vec![s];
    vec![
        ("std", one(put(&s, 2, &std))),
        ("fringe", one(put(&s, 2, &fringe))),
        ("inside", one(put(&s, 2, &inside))),
        ("grid", one(put(&s, 2, &with_grid(0.0, 1.0, false)))),
        ("grid_terms", one(put(&s, 2, &with_grid(0.0, 1.5, true)))),
        ("grid_turned", one(put(&s, 2, &with_grid(25.0, 1.0, true)))),
        ("solved", one(put(&solved, 2, &std))),
        (
            "solved_grid",
            one(put(&solved, 2, &with_grid(0.0, 1.0, true))),
        ),
        ("both_sides", one(put(&put(&solved, 2, &std), 3, &fringe))),
        ("stop", one(put(&s, 1, &std))),
        ("even_asphere", one(put(&of(SurfType::EvenAsph), 2, &std))),
        ("mirror", one(put(&mirror, 2, &std))),
        // グリッドの無い構成では、回した足す面を無視する
        (
            "configs_turned",
            vec![
                put(&solved, 2, &with_grid(25.0, 1.0, true)),
                put(&solved, 2, &std),
            ],
        ),
        ("turned_inside", one(put(&s, 2, &mixed))),
        (
            "configs",
            vec![put(&s, 2, &std), put(&s, 2, &fringe), s.clone()],
        ),
        (
            "configs_grid",
            vec![
                put(&solved, 2, &with_grid(0.0, 1.0, true)),
                put(&solved, 2, &std),
            ],
        ),
    ]
}

/// 書いた .zmx を OpticStudio で開くと、像面の光線が合い、EFFL は誤差の無い系の値のまま。基準を測り直すときは
/// `LB_COMPOSITE_OUT` のフォルダに .zmx を書く（OpticStudio で測る道具は非公開側）
#[test]
fn written_figure_errors_match_opticstudio() {
    let all = written();
    if let Some(dir) = std::env::var_os("LB_COMPOSITE_OUT") {
        for (name, v) in &all {
            let p = std::path::Path::new(&dir).join(format!("{name}.zmx"));
            zmx_write::save_configs(&p, v, &[]).unwrap();
        }
        return;
    }
    let r = refs("written.json");
    for (name, v) in &all {
        let c = r["cases"][name].as_array().unwrap();
        assert_eq!(c.len(), v.len(), "{name}");
        // 回したグリッドは x・y に沿って取り直すので、元の系とは補間の分だけ違う。書いたファイルの系とは同じ
        let turned = name.contains("turned");
        // グリッドの頂点の曲率は OpticStudio が数値で求めるので、打ち消した残りが 5e-6 mm ほど焦点距離とソルブの厚みに残る
        let solved = matches!(*name, "solved_grid" | "configs_grid");
        let tol = match (turned, solved) {
            (true, _) => 5e-6,
            (_, true) => 1e-6,
            _ => 1e-10,
        };
        if turned && v.len() == 1 {
            let (dx, dl) = miss(&again(&v[0]), &r["pupil"], &c[0]["image"]);
            assert!(dx < 1e-10 && dl < 1e-10, "{name}: {dx:e} {dl:e}");
        }
        for (s, c) in v.iter().zip(c) {
            let (dx, dl) = miss(s, &r["pupil"], &c["image"]);
            assert!(dx < tol && dl < tol, "{name}: {dx:e} {dl:e}");
            let (a, b) = (s.paraxial().efl, c["effl"].as_f64().unwrap());
            assert!((a - b).abs() < 1e-7 * a.abs(), "{name}: EFFL {a} {b}");
        }
    }
}
