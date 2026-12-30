//! レイアウトの書き出しの確かめ: 場面の中身、各形式の構造、立体が閉じていて体積が正しいこと。

use std::collections::HashMap;

use lensbench_core::math::*;
use lensbench_core::surface::Aperture;
use lensbench_core::System;
use lensbench_export::d2::{self, Options2D};
use lensbench_export::mesh::{self, Options3D};
use lensbench_export::scene::{self, Options, SolidKind};
use lensbench_export::step;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn zmx(name: &str) -> System {
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![format!("{ROOT}/tests/glass").into()],
        ..Default::default()
    };
    lensbench_formats::zmx::load_with(
        format!("{ROOT}/tests/refs/{name}/system.zmx").as_ref(),
        &opt,
    )
    .unwrap()
}

fn project(name: &str) -> System {
    project_with(name, |t| t)
}

/// 見本のプロジェクトの文を `edit` で書き換えてから組み立てる（相対パスは見本のフォルダから引く）
fn project_with(name: &str, edit: impl FnOnce(String) -> String) -> System {
    let path = format!("{ROOT}/examples/projects/{name}.json");
    // Windows の取り出しでは見本が CRLF になる。試験の置き換えは "\n" の行の終わりで探すのでそろえる
    let txt = edit(
        std::fs::read_to_string(&path)
            .unwrap()
            .replace("\r\n", "\n"),
    );
    lensbench_project::Project::from_json(&txt)
        .and_then(|q| {
            lensbench_project::expand(
                &q,
                &lensbench_project::Env::for_file(
                    path.as_ref(),
                    &[format!("{ROOT}/tests/glass").into()],
                    None,
                ),
                &lensbench_project::ExpandOpts::default(),
            )
            .map_err(Into::into)
        })
        .map(|x| x.system)
        .unwrap()
}

#[test]
fn triplet_scene() {
    let s = zmx("A0");
    let sc = scene::build(&s, &Options::default()).unwrap();
    assert_eq!(sc.solids.len(), 3);
    assert!(sc
        .solids
        .iter()
        .all(|x| x.kind == SolidKind::Glass && x.coaxial()));
    assert_eq!(sc.plates.len(), 1);
    assert_eq!(sc.rays.len(), s.fields.len() * 7);
    // 光線は像面まで届き、最後の点は像面の上
    let img = s.frames().surf[s.image()].unwrap();
    for r in &sc.rays {
        let p = *r.points.last().unwrap();
        let z = dot(sub(p, img.o), col(&img.r, 2));
        assert!(z.abs() < 1e-9, "{z}");
    }
    // 波長をすべて
    let o = Options {
        waves: Some((0..s.wavelengths.len()).collect()),
        fields: Some(vec![0]),
        ..Default::default()
    };
    let sc = scene::build(&s, &o).unwrap();
    assert_eq!(sc.rays.len(), s.wavelengths.len() * 7);
}

/// 遠い有限の物体（面 1〜像面の長さの 10 倍より先）でも、面 1 の手前の光線を図に収まる長さだけ描く。物体が遠くなった
/// とたんに光線が面 1 から始まって、物体が無限遠のように見えない。始めの面を面 1 と決めたら、これまでどおり面 1 から
#[test]
fn rays_from_a_far_finite_object_reach_surface_1() {
    let at = |k: f64| {
        let mut s = zmx("A0");
        let n = s.image();
        let track: f64 = s.surfaces[1..n].iter().map(|d| d.t.abs()).sum();
        s.edit_raw(|p| {
            p.surfaces[0].t = k * track;
            Ok(())
        })
        .unwrap();
        (s, track)
    };
    let z = |s: &System, p: V3| {
        let f = s.frames().surf[1..].iter().find_map(|f| *f).unwrap();
        dot(sub(p, f.o), col(&f.r, 2))
    };
    let (s, track) = at(9.0);
    let near = scene::build(&s, &Options::default()).unwrap();
    assert!(near.plates.iter().any(|p| p.name == "OBJ"));
    assert!((z(&s, near.rays[0].points[0]) + 9.0 * track).abs() < 1e-6);
    // 近くても、重ね描きで遠い物体と始めの所をそろえるときは同じ描き方
    let near = Options {
        far: true,
        ..Default::default()
    };
    for (k, opt) in [(11.0, Options::default()), (9.0, near)] {
        let (s, track) = at(k);
        let sc = scene::build(&s, &opt).unwrap();
        assert!(sc.plates.iter().all(|p| p.name != "OBJ"));
        let o = s.frames().surf[0].unwrap().o;
        for r in &sc.rays {
            let (a, b) = (r.points[0], r.points[1]);
            assert!((norm(sub(b, a)) - 0.5 * track).abs() < 1e-9);
            assert!(z(&s, b) > -1e-9 && z(&s, a) < 0.0);
            // 物点の方から来る
            assert!(dot(sub(b, a), sub(b, o)) > 0.0);
        }
        let from1 = Options {
            first: Some(1),
            ..Default::default()
        };
        let one = scene::build(&s, &from1).unwrap();
        for (r, q) in one.rays.iter().zip(&sc.rays) {
            assert_eq!(r.points, q.points[1..]);
        }
    }
    // 虚物体（面 1 の先の点へ集まる光）でも、足す点は面 1 の手前。面 1 が無視する面・座標ブレークでも、入って来る向きに足す
    let lead = |s: &System, opt: &Options, track: f64, sign: f64| {
        let sc = scene::build(s, opt).unwrap();
        let o = s.frames().surf[0].unwrap().o;
        assert!(!sc.rays.is_empty());
        for r in &sc.rays {
            let (a, b) = (r.points[0], r.points[1]);
            assert!((norm(sub(b, a)) - 0.5 * track).abs() < 1e-9);
            assert!(sub(b, a)[2] > 0.0 && z(s, a) < 0.0);
            assert!(sign * dot(sub(b, a), sub(b, o)) > 0.0);
        }
    };
    for k in [-11.0, -3.0] {
        let (s, track) = at(k);
        lead(&s, &Options::default(), track, -1.0);
    }
    for cb in [false, true] {
        for unfold in [false, true] {
            let (mut s, track) = at(11.0);
            s.edit_raw(|p| {
                let mut d = p.surfaces[p.surfaces.len() - 1].clone();
                (d.t, d.ignore) = (0.0, !cb);
                if cb {
                    d.form = lensbench_core::surface::Form::of(
                        lensbench_core::surface::SurfType::CoordBrk,
                    );
                }
                p.surfaces.insert(1, d);
                Ok(())
            })
            .unwrap();
            let opt = Options {
                unfold,
                ..Default::default()
            };
            lead(&s, &opt, track, 1.0);
        }
    }
    // 無限遠の物体は面 1 から
    let (s, _) = at(f64::INFINITY);
    assert!(s.infinite());
    let sc = scene::build(&s, &Options::default()).unwrap();
    assert!(!sc.rays.is_empty());
    assert!(sc.rays.iter().all(|r| z(&s, r.points[0]) > -1e-9));
}

/// 検出器のセンサの外形: 像面の頂点の接平面の長方形（局所の x・y の大きさ）。像面まで描かなければ無い
#[test]
fn sensor_outline_on_the_image_plane() {
    use lensbench_export::scene::{PlateKind, Sensor};
    let s = zmx("A0");
    let o = Options {
        sensor: Some(Sensor {
            name: "cam".into(),
            size: [6.0, 4.0],
        }),
        ..Default::default()
    };
    let sc = scene::build(&s, &o).unwrap();
    let p = sc
        .plates
        .iter()
        .find(|p| p.kind == PlateKind::Sensor)
        .unwrap();
    assert_eq!((p.name.as_str(), p.face.surf), ("cam", s.image()));
    let img = s.frames().surf[s.image()].unwrap();
    for (q, (x, y)) in
        p.corners()
            .unwrap()
            .into_iter()
            .zip([(3.0, 2.0), (-3.0, 2.0), (-3.0, -2.0), (3.0, -2.0)])
    {
        let d = sub(q, img.o);
        let l = [
            dot(d, col(&img.r, 0)),
            dot(d, col(&img.r, 1)),
            dot(d, col(&img.r, 2)),
        ];
        assert!((l[0] - x).abs() < 1e-12 && (l[1] - y).abs() < 1e-12 && l[2].abs() < 1e-12);
    }
    // 断面は両端の 2 点、範囲は隅まで
    assert_eq!(p.section(false, 48).len(), 2);
    let (lo, hi) = sc.bounds();
    assert!(hi[0] >= img.o[0] + 3.0 - 1e-9 && lo[1] <= img.o[1] - 2.0 + 1e-9);
    // 3D の網は両面の 4 三角形
    let ms = mesh::meshes(&sc, &Options3D::default(), None);
    assert_eq!(ms.iter().find(|m| m.name == "cam").unwrap().tris.len(), 4);
    // 像面の手前で止めると描かない
    let o2 = Options {
        last: Some(s.image() - 1),
        ..o
    };
    let sc = scene::build(&s, &o2).unwrap();
    assert!(sc.plates.iter().all(|p| p.kind != PlateKind::Sensor));
}

#[test]
fn double_pass_lens_is_drawn_once() {
    let s = project("P4_double_pass");
    let sc = scene::build(&s, &Options::default()).unwrap();
    let k: Vec<SolidKind> = sc.solids.iter().map(|x| x.kind).collect();
    assert_eq!(k, vec![SolidKind::Glass, SolidKind::Mirror]);
}

/// 網の三角形を位置で結び、各辺がちょうど 2 つの三角形に向きを逆にして使われているかと、体積
fn closed_volume(m: &mesh::Mesh) -> f64 {
    let key = |p: V3| p.map(|v| v.to_bits());
    let mut id: HashMap<[u64; 3], usize> = HashMap::new();
    let idx: Vec<usize> = m
        .pos
        .iter()
        .map(|&p| {
            let n = id.len();
            *id.entry(key(p)).or_insert(n)
        })
        .collect();
    let mut edges: HashMap<(usize, usize), i32> = HashMap::new();
    let mut vol = 0.0;
    for t in &m.tris {
        let v = t.map(|i| idx[i as usize]);
        for k in 0..3 {
            let (a, b) = (v[k], v[(k + 1) % 3]);
            *edges.entry((a.min(b), a.max(b))).or_insert(0) += if a < b { 1 } else { -1 };
        }
        let [a, b, c] = t.map(|i| m.pos[i as usize]);
        vol += dot(a, cross(b, c)) / 6.0;
    }
    assert!(
        edges.values().all(|&c| c == 0),
        "{}: 閉じていないか向きがそろわない",
        m.name
    );
    vol
}

/// 面の誤差を足しても、図・立体は設計の形のまま（自由曲面の面でも）
#[test]
fn figure_errors_do_not_change_the_drawing() {
    use lensbench_core::figure::{Data, FigureError};
    use lensbench_core::freeform::ZernSag;
    use lensbench_core::surface::SurfType;
    use std::sync::Arc;
    let terms = |a: f64| {
        let coef = vec![0.0, 0.0, 0.0, 0.0, a, 0.0, a];
        Arc::new(ZernSag::new(true, 10.0, coef, true))
    };
    let error = FigureError::new(Data {
        zern: Some(terms(0.3)),
        added: None,
        grid: None,
        size: None,
        scale: 1.0,
        angle: 0.0,
        on: true,
    })
    .unwrap();
    let base = zmx("E0");
    let j = (1..base.image())
        .find(|&j| base.surfaces[j].c != 0.0)
        .unwrap();
    for free in [false, true] {
        let make = |figured: bool| {
            let mut rx = base.clone().into_prescription();
            // 自動の半径は実光線で決まるので、固定して形だけを比べる
            rx.surfaces.iter_mut().for_each(|d| d.semi_auto = false);
            let d = &mut rx.surfaces[j];
            if free {
                d.set_type(SurfType::ZernikeFringe);
                *d.zern_mut().unwrap() = Some(terms(0.1));
            }
            d.figure_error = figured.then(|| Arc::new(error.clone()));
            let mut sc = scene::build(&rx.build_raw().unwrap(), &Options::default()).unwrap();
            sc.rays.clear();
            let m = mesh::meshes(&sc, &Options3D::default(), None);
            let m: Vec<_> = m.into_iter().map(|m| (m.name, m.pos)).collect();
            (sc.solids.len(), m)
        };
        let (plain, figured) = (make(false), make(true));
        assert!(plain.0 > 0);
        assert_eq!(plain, figured, "free {free}");
    }
}

fn sag(r: f64, c: f64, k: f64, a: &[f64]) -> f64 {
    let mut z = c * r * r / (1.0 + (1.0 - (1.0 + k) * c * c * r * r).sqrt());
    for (i, ai) in a.iter().enumerate() {
        z += ai * r.powi(2 * (i as i32 + 1));
    }
    z
}

/// 非球面の玉（E0 の面 1–2）の体積を、断面の積分で
fn e0_volume(semi1: f64, semi2: f64, rim: f64) -> f64 {
    let n = 200_000;
    let mut v = 0.0;
    for i in 0..n {
        let r = (i as f64 + 0.5) / n as f64 * rim;
        let zf = sag(r.min(semi1), 1.0 / 30.0, -0.6, &[0.0, -1e-6, 3e-9, -2e-12]);
        let zb = 8.0 + sag(r.min(semi2), -1.0 / 120.0, 0.0, &[0.0, 4e-6]);
        v += 2.0 * std::f64::consts::PI * r * (zb - zf) * rim / n as f64;
    }
    v
}

#[test]
fn meshes_are_closed_with_the_right_volume() {
    let s = zmx("E0");
    let sc = scene::build(&s, &Options::default()).unwrap();
    let sd = &sc.solids[0];
    let exact = e0_volume(sd.front.semi, sd.back.semi, sd.rim);
    let o = Options3D {
        segments: 256,
        rings: 64,
        ..Default::default()
    };
    let ms = mesh::meshes(&sc, &o, None);
    let v = closed_volume(&ms[0]);
    // 円を内接多角形にした分だけ小さい
    assert!(v > 0.0 && (v / exact - 1.0).abs() < 3e-4, "{v} {exact}");
    // 傾き偏心のある系・折り返しの鏡も閉じている
    for sys in [zmx("C0"), project("P3_fold"), project("P4_double_pass")] {
        let sc = scene::build(&sys, &Options::default()).unwrap();
        for m in mesh::meshes(&sc, &Options3D::default(), None) {
            if matches!(m.kind, mesh::MeshKind::Glass | mesh::MeshKind::Mirror) {
                assert!(closed_volume(&m) > 0.0, "{}", m.name);
            }
        }
    }
}

/// チップゾーンの分だけ面の形が外へ延び、固定した機械半径が外径になる
#[test]
fn chip_zone_and_mech_semi_shape_the_solid() {
    let mut s = zmx("E0");
    let base = scene::build(&s, &Options::default()).unwrap().solids[0].clone();
    s.edit(|p| {
        p.surfaces[1].chip_zone = 0.5;
        p.surfaces[2].mech_semi = Some(base.rim + 2.0);
        Ok(())
    })
    .unwrap();
    let sc = scene::build(&s, &Options::default()).unwrap();
    let sd = &sc.solids[0];
    assert_eq!(sd.front.semi, base.front.semi + 0.5);
    assert_eq!(sd.back.semi, base.back.semi);
    assert_eq!(sd.rim, base.rim + 2.0);
    let o = Options3D {
        segments: 256,
        rings: 64,
        ..Default::default()
    };
    let v = closed_volume(&mesh::meshes(&sc, &o, None)[0]);
    let exact = e0_volume(sd.front.semi, sd.back.semi, sd.rim);
    assert!((v / exact - 1.0).abs() < 3e-4, "{v} {exact}");
}

#[test]
fn files_have_the_expected_structure() {
    let s = zmx("A0");
    let sc = scene::build(&s, &Options::default()).unwrap();
    let o2 = Options2D {
        width: 800,
        ..Default::default()
    };
    let o3 = Options3D::default();
    // SVG: 立体 3 つの多角形と、像面・絞りの印（両側に 1 本ずつ）・光線の折れ線
    let mut b = Vec::new();
    d2::write_svg(&mut b, &sc, &o2).unwrap();
    let t = String::from_utf8(b).unwrap();
    assert!(t.starts_with("<?xml") && t.trim_end().ends_with("</svg>"));
    assert_eq!(t.matches("<polygon").count(), 3);
    assert_eq!(t.matches("<polyline").count(), 1 + 2 + sc.rays.len());
    // PNG: 指定の幅で読める
    let mut b = Vec::new();
    d2::write_png(&mut b, &sc, &o2).unwrap();
    let dec = png::Decoder::new(std::io::Cursor::new(b));
    let r = dec.read_info().unwrap();
    assert_eq!(r.info().width, 800);
    // DXF: 図形ごとに POLYLINE
    let mut b = Vec::new();
    d2::write_dxf(&mut b, &sc, &o2).unwrap();
    let t = String::from_utf8(b).unwrap();
    assert_eq!(t.matches("\nPOLYLINE\n").count(), 3 + 1 + 2 + sc.rays.len());
    assert!(t.trim_end().ends_with("EOF"));
    // STL: 50 バイト × 三角形
    let mut b = Vec::new();
    mesh::write_stl(&mut b, &sc, &o3).unwrap();
    let n = u32::from_le_bytes(b[80..84].try_into().unwrap()) as usize;
    assert_eq!(b.len(), 84 + 50 * n);
    // glb: ヘッダの長さと JSON
    let mut b = Vec::new();
    mesh::write_gltf(&mut b, &sc, &o3, true).unwrap();
    assert_eq!(&b[0..4], b"glTF");
    assert_eq!(
        u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize,
        b.len()
    );
    let jl = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    let j: serde_json::Value = serde_json::from_slice(&b[20..20 + jl]).unwrap();
    // 立体 3・像面 1・光線（視野ごと）
    assert_eq!(
        j["meshes"].as_array().unwrap().len(),
        3 + 1 + s.fields.len()
    );
    // gltf: バッファを埋め込む
    let mut b = Vec::new();
    mesh::write_gltf(&mut b, &sc, &o3, false).unwrap();
    let j: serde_json::Value = serde_json::from_slice(&b).unwrap();
    assert!(j["buffers"][0]["uri"]
        .as_str()
        .unwrap()
        .starts_with("data:application/octet-stream;base64,"));
    // OBJ: 光線は線
    let mut b = Vec::new();
    mesh::write_obj(&mut b, &sc, &o3).unwrap();
    let t = String::from_utf8(b).unwrap();
    assert_eq!(
        t.lines().filter(|l| l.starts_with("o ")).count(),
        3 + 1 + s.fields.len()
    );
    assert!(t.lines().any(|l| l.starts_with("l ")));
}

/// STEP の DATA の行がすべて `#n=...;` で、参照する番号がすべてあるか
fn check_step(t: &str) -> HashMap<String, usize> {
    assert!(t.starts_with("ISO-10303-21;") && t.trim_end().ends_with("END-ISO-10303-21;"));
    let data = &t[t.find("DATA;").unwrap() + 5..t.rfind("ENDSEC;").unwrap()];
    let mut ids = std::collections::HashSet::new();
    let mut kinds: HashMap<String, usize> = HashMap::new();
    for l in data.lines().filter(|l| !l.trim().is_empty()) {
        assert!(l.starts_with('#') && l.ends_with(';'), "{l}");
        let (id, body) = l.split_once('=').unwrap();
        ids.insert(id[1..].parse::<usize>().unwrap());
        let k: String = body.chars().take_while(|c| *c != '(').collect();
        *kinds.entry(k).or_insert(0) += 1;
    }
    for l in data.lines() {
        let body = l.split_once('=').map(|x| x.1).unwrap_or("");
        // 文字列（'…'）の中の # は参照でない
        let mut quoted = false;
        for (i, c) in body.char_indices() {
            if c == '\'' {
                quoted = !quoted;
            }
            if c == '#' && !quoted {
                let n: String = body[i + 1..]
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                assert!(
                    ids.contains(&n.parse::<usize>().unwrap()),
                    "#{n} がない: {l}"
                );
            }
        }
    }
    kinds
}

#[test]
fn step_has_solids_and_rays() {
    for (s, solids) in [(zmx("A0"), 3), (zmx("C0"), 4), (zmx("E0"), 1)] {
        let sc = scene::build(&s, &Options::default()).unwrap();
        let mut b = Vec::new();
        let rep = step::write_step(&mut b, &sc, &Default::default()).unwrap();
        assert_eq!(rep.solids, solids);
        assert_eq!(rep.rays, sc.rays.len());
        let k = check_step(&String::from_utf8(b).unwrap());
        assert_eq!(k["MANIFOLD_SOLID_BREP"], solids);
        assert_eq!(k["POLYLINE"], sc.rays.len());
    }
}

/// 書いた STEP を読み直し、非球面の回転面（SURFACE_OF_REVOLUTION の断面の B スプライン）の点がサグと
/// 許容差の中で合う。読みは lensbench-step（品の STEP の読み手と同じ）
#[test]
fn step_revolved_asphere_follows_the_sag() {
    let s = zmx("E0");
    let sc = scene::build(&s, &Options::default()).unwrap();
    let f = &sc.solids[0].front;
    assert!(!f.is_spherical());
    for tol in [1e-6, 1e-9] {
        let o = step::OptionsStep {
            profile_tol: tol,
            ..Default::default()
        };
        let mut b = Vec::new();
        step::write_step(&mut b, &sc, &o).unwrap();
        let t = String::from_utf8(b).unwrap();
        let k = check_step(&t);
        assert!(
            !k.contains_key("RATIONAL_B_SPLINE_SURFACE")
                && !t.contains("RATIONAL_B_SPLINE_SURFACE")
        );
        let file = lensbench_step::StepFile::parse(&t).unwrap();
        let one = |id: u64| -> &[lensbench_step::Arg] { &file.parts(id).unwrap()[0].1 };
        let nums = |a: &lensbench_step::Arg| -> Vec<f64> {
            a.list().unwrap().iter().map(|x| x.num().unwrap()).collect()
        };
        let point = |id: u64| -> V3 {
            let v = nums(&one(id)[1]);
            [v[0], v[1], v[2]]
        };
        // 面 1（頂点が f の頂点）の回転面
        let revs: Vec<&[lensbench_step::Arg]> = file
            .iter()
            .filter(|(_, p)| p[0].0 == "SURFACE_OF_REVOLUTION")
            .map(|(id, _)| one(id))
            .filter(|rv| {
                let axis = one(rv[2].r().unwrap());
                norm(sub(point(axis[1].r().unwrap()), f.frame.o)) < 1e-9
            })
            .collect();
        assert_eq!(revs.len(), 1);
        let rv = revs[0];
        let (curve, axis) = (one(rv[1].r().unwrap()), one(rv[2].r().unwrap()));
        let o0 = point(axis[1].r().unwrap());
        let az = nums(&one(axis[2].r().unwrap())[1]);
        let az = [az[0], az[1], az[2]];
        let ctrl3: Vec<V3> = curve[2]
            .list()
            .unwrap()
            .iter()
            .map(|x| point(x.r().unwrap()))
            .collect();
        // 断面の面の中の向き（軸に垂直）: 端の制御点から
        let last = sub(*ctrl3.last().unwrap(), o0);
        let xr = normalize(sub(last, scale(az, dot(last, az))));
        let ctrl: Vec<[f64; 2]> = ctrl3
            .iter()
            .map(|p| {
                let d = sub(*p, o0);
                // 制御点は軸を含む面の中
                assert!(norm(sub(d, add(scale(xr, dot(d, xr)), scale(az, dot(d, az))))) < 1e-9);
                [dot(d, xr), dot(d, az)]
            })
            .collect();
        let mults = nums(&curve[6]);
        let kv = nums(&curve[7]);
        let knots: Vec<f64> = kv
            .iter()
            .zip(&mults)
            .flat_map(|(k, m)| std::iter::repeat_n(*k, *m as usize))
            .collect();
        assert_eq!(knots.len(), ctrl.len() + 4);
        let mut worst: f64 = 0.0;
        for i in 0..=4000 {
            let p = step::bspline_eval(&ctrl, &knots, i as f64 / 4000.0);
            worst = worst.max((p[1] - f.sag(p[0].clamp(0.0, f.semi))).abs());
        }
        // 区間の中点で確かめた許容差（間の点でも同じ桁）
        assert!(worst < 2.0 * tol, "tol {tol}: {worst}");
        assert!((ctrl.last().unwrap()[0] - f.semi).abs() < 1e-12);
    }
}

/// 円柱レンズ（トロイダル面）: 立体は閉じて体積が合い、STEP も書ける
#[test]
fn cylinder_lens_mesh_and_step() {
    let txt = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 8\nFTYP 0 0 1 1 0 0 0\n\
XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE TOROIDAL\n  CURV 0.05\n  PARM 1 0\n  XDAT 1 0 0 0 1 0 0 \"\"\n  XDAT 2 100 0 0 1 0 0 \"\"\n  DISZ 4\n  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n  DIAM 6 1 0 0 1 \"\"\n\
SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 30\n  DIAM 6 1 0 0 1 \"\"\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let raw = lensbench_formats::zmx::parse_text(txt).unwrap();
    let s = lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap();
    let sc = scene::build(&s, &Options::default()).unwrap();
    let sd = &sc.solids[0];
    assert!(sd.front.toroidal && !sd.back.toroidal);
    assert_eq!((sd.front.semi, sd.back.semi), (6.0, 6.0));
    // 面の上の点: x には曲がらない
    let p = sd.front.point(3.0, 4.0);
    let z = 0.05 * 16.0 / (1.0 + (1.0 - 0.0025 * 16.0f64).sqrt());
    assert!((dot(sub(p, sd.front.frame.o), sd.front.axis()) - z).abs() < 1e-12);
    // 体積: 円の中で厚さ 4 − z(y) を積分
    let n = 4000;
    let mut exact = 0.0;
    for i in 0..n {
        let y = -6.0 + 12.0 * (i as f64 + 0.5) / n as f64;
        let zy = 0.05 * y * y / (1.0 + (1.0 - 0.0025 * y * y).sqrt());
        exact += 2.0 * (36.0 - y * y).sqrt() * (4.0 - zy) * 12.0 / n as f64;
    }
    let o = Options3D {
        segments: 256,
        rings: 64,
        ..Default::default()
    };
    let v = closed_volume(&mesh::meshes(&sc, &o, None)[0]);
    assert!((v / exact - 1.0).abs() < 3e-4, "{v} {exact}");
    // STEP: 面は B スプライン曲面、縁は B スプライン曲線
    let mut b = Vec::new();
    let rep = step::write_step(&mut b, &sc, &Default::default()).unwrap();
    assert_eq!(rep.solids, 1);
    let k = check_step(&String::from_utf8(b).unwrap());
    assert_eq!(k["MANIFOLD_SOLID_BREP"], 1);
    assert_eq!(k["ADVANCED_FACE"], 3);
    assert_eq!(k["B_SPLINE_SURFACE_WITH_KNOTS"], 3);
}

const TOR_HEAD: &str =
    "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 8\nFTYP 0 0 1 1 0 0 0\n\
XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n";
const TOR_X: &str = "  XDAT 1 0 0 0 1 0 0 \"\"\n  XDAT 2 100 0 0 1 0 0 \"\"\n";

/// トロイダル面の立体の STEP: 傾いた円柱面と大きい外径（輪あり）、回転半径のある両面トロイダル。
/// 立体の妥当性（BRepCheck）と体積は OpenCASCADE で別に確かめた（2026-11-07、体積はメッシュの閉じた体積と 1e-4 以内）
#[test]
fn toroidal_step_solids() {
    let cases = [
        format!(
            "{TOR_HEAD}SURF 1\n  TYPE COORDBRK\n  PARM 1 0.5\n  PARM 3 3\n  PARM 5 30\n  DISZ 0\n\
SURF 2\n  STOP\n  TYPE TOROIDAL\n  CURV -0.04\n  CONI -1.5\n  PARM 1 0\n  PARM 2 1e-4\n{TOR_X}  DISZ 5\n  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n  DIAM 5 1 0 0 1 \"\"\n\
SURF 3\n  TYPE STANDARD\n  CURV -0.02\n  DISZ 30\n  DIAM 7 1 0 0 1 \"\"\n\
SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
        ),
        format!(
            "{TOR_HEAD}SURF 1\n  STOP\n  TYPE TOROIDAL\n  CURV 0.03\n  PARM 1 40\n{TOR_X}  DISZ 6\n  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n  DIAM 8 1 0 0 1 \"\"\n\
SURF 2\n  TYPE TOROIDAL\n  CURV 0.02\n  PARM 1 -60\n{TOR_X}  DISZ 30\n  DIAM 8 1 0 0 1 \"\"\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
        ),
    ];
    for (i, txt) in cases.iter().enumerate() {
        let raw = lensbench_formats::zmx::parse_text(txt).unwrap();
        let s = lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap();
        let sc = scene::build(&s, &Options::default()).unwrap();
        assert_eq!(sc.solids.len(), 1);
        let mut b = Vec::new();
        step::write_step(&mut b, &sc, &Default::default()).unwrap();
        let t = String::from_utf8(b).unwrap();
        let k = check_step(&t);
        assert_eq!(k["MANIFOLD_SOLID_BREP"], 1, "{i}");
        // 輪のある面は 1 つ多い
        assert_eq!(k["ADVANCED_FACE"], if i == 0 { 4 } else { 3 }, "{i}");
        let o = Options3D {
            segments: 512,
            rings: 128,
            ..Default::default()
        };
        let v = closed_volume(&mesh::meshes(&sc, &o, None)[0]);
        println!("場合 {i}: メッシュの体積 {v}");
    }
}

/// Fresnel・Cylinder Fresnel・Binary 2の描き方: Fresnel は平面、Cylinder Fresnel は基板（y だけ）、
/// Binary 2 は偶数次非球面の形。立体は閉じ、STEP も書ける
#[test]
fn fresnel_and_binary_faces() {
    for name in ["F1", "C2", "B2"] {
        let opt = lensbench_formats::zmx::LoadOptions {
            catalog_dirs: vec![format!("{ROOT}/tests/glass").into()],
            ..Default::default()
        };
        let s = lensbench_formats::zmx::load_with(
            format!("{ROOT}/tests/surftypes/{name}/system.zmx").as_ref(),
            &opt,
        )
        .unwrap();
        let sc = scene::build(&s, &Options::default()).unwrap();
        let sd = sc.solids.last().unwrap();
        let b = &sd.back;
        let d = &s.surfaces[2];
        let (x, y) = (0.6 * b.semi, 0.5 * b.semi);
        let z = dot(sub(b.point(x, y), b.frame.o), b.axis());
        let want = match name {
            "F1" => 0.0,
            "C2" => lensbench_core::trace::sag(d.c, d.k, d.asph(), y * y).0,
            _ => lensbench_core::trace::sag(d.c, d.k, d.asph(), x * x + y * y).0,
        };
        assert!((z - want).abs() < 1e-12, "{name}: {z} {want}");
        assert_eq!(b.toroidal, name == "C2", "{name}");
        let v = closed_volume(&mesh::meshes(&sc, &Options3D::default(), None)[0]);
        assert!(v > 0.0, "{name}");
        let mut out = Vec::new();
        let rep = step::write_step(&mut out, &sc, &Default::default()).unwrap();
        assert_eq!(rep.solids, sc.solids.len(), "{name}");
    }
}

/// 重ね描き: BS の経路を重ねると共通の玉は 1 つ、ずらすと構成ごとに描く。光線の色分けは構成ごと
#[test]
fn overlay_splitter_paths() {
    let txt =
        std::fs::read_to_string(format!("{ROOT}/examples/projects/P16_twyman_green.json")).unwrap();
    let p = lensbench_project::Project::from_json(&txt).unwrap();
    let env = lensbench_project::Env {
        step_files: None,
        base: format!("{ROOT}/examples/projects").into(),
        glass_dirs: vec![format!("{ROOT}/tests/glass").into()],
        catalog: None,
    };
    let ps = lensbench_project::paths(&p, &env).unwrap();
    let scenes = |off: V3| {
        let parts: Vec<(String, scene::Scene)> = ps
            .iter()
            .map(|q| {
                let s = lensbench_project::expand(
                    &p,
                    &env,
                    &lensbench_project::ExpandOpts {
                        path: Some(q),
                        ..Default::default()
                    },
                )
                .map(|x| (x.system, x.notes))
                .unwrap()
                .0;
                (q.clone(), scene::build(&s, &Options::default()).unwrap())
            })
            .collect();
        let total: usize = parts.iter().map(|x| x.1.solids.len()).sum();
        let nrays: usize = parts.iter().map(|x| x.1.rays.len()).sum();
        (scene::overlay(parts, off).unwrap(), total, nrays)
    };
    let (sc, total, nrays) = scenes([0.0; 3]);
    assert_eq!(sc.configs, ps);
    assert_eq!(sc.rays.len(), nrays);
    // 被検レンズ・キューブの入口側・鏡は経路をまたいで 1 つ
    assert!(sc.solids.len() < total, "{} {total}", sc.solids.len());
    let mut keys: Vec<Vec<i64>> = sc.solids.iter().map(|x| x.key()).collect();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), sc.solids.len());
    assert!(sc.solids[0].name.starts_with("TT "));
    assert_eq!(sc.rays.iter().map(|r| r.cfg).max(), Some(ps.len() - 1));
    // ずらすと全部の立体を描き、構成 k の光線は k 倍ずれる
    let (sc2, total2, _) = scenes([0.0, 0.0, 100.0]);
    assert_eq!(sc2.solids.len(), total2);
    for (a, b) in sc.rays.iter().zip(&sc2.rays) {
        let d = sub(b.points[0], a.points[0]);
        assert!((d[2] - 100.0 * a.cfg as f64).abs() < 1e-9 && d[0].abs() + d[1].abs() < 1e-9);
    }
    // 2D の光線の色は構成ごと
    let o = Options2D {
        color: d2::ColorBy::Config,
        ..Default::default()
    };
    let sh = d2::shapes(&sc, &o);
    let rays: Vec<_> = sh.iter().filter(|x| x.layer == d2::Layer::Rays).collect();
    assert!(rays.iter().any(|x| x.name.starts_with("RR ")));
    assert_ne!(rays.first().unwrap().stroke, rays.last().unwrap().stroke);
}

/// 重ねた 16 状態の 2D の図: どの 2 つも光線の色か線の種類が違う。12 までは実線で、その先は SVG・DXF・PNG とも同じ色の破線
#[test]
fn sixteen_overlaid_states_look_different() {
    let s = zmx("A0");
    let one = || scene::build(&s, &Options::default()).unwrap();
    let draw = |n: usize| {
        let parts = (0..n).map(|k| (format!("s{k}"), one())).collect();
        scene::overlay(parts, [0.0, 1.0, 0.0]).unwrap()
    };
    let o = Options2D {
        color: d2::ColorBy::Config,
        width: 400,
        ..Default::default()
    };
    let sc = draw(16);
    let mut looks = Vec::new();
    for k in 0..16 {
        let head = format!("s{k} ");
        let sh = d2::shapes(&sc, &o);
        let r = sh
            .iter()
            .find(|x| x.layer == d2::Layer::Rays && x.name.starts_with(&head))
            .unwrap();
        assert_eq!(r.dash.is_some(), k >= 12, "{k}");
        assert!(!looks.contains(&(r.stroke, r.dash)), "{k}");
        looks.push((r.stroke, r.dash));
    }
    let text = |sc: &scene::Scene, dxf: bool| {
        let mut b = Vec::new();
        if dxf {
            d2::write_dxf(&mut b, sc, &o).unwrap();
        } else {
            d2::write_svg(&mut b, sc, &o).unwrap();
        }
        String::from_utf8(b).unwrap()
    };
    let dashed = sc.rays.iter().filter(|r| r.cfg >= 12).count();
    let svg = text(&sc, false);
    assert_eq!(svg.matches(r#"stroke-dasharray="6 3""#).count(), dashed);
    let dxf = text(&sc, true);
    // 線の種類の表に 1 つと、光線ごとに 1 つ
    assert_eq!(dxf.matches("\nDASH6\n").count(), 1 + dashed);
    let few = draw(12);
    assert!(!text(&few, false).contains("dasharray"));
    assert!(!text(&few, true).contains("LTYPE"));
    // PNG: 12 番（破線）の光線 1 本は、0 番（同じ色の実線）のおよそ 6/9 を塗る（線の端のぼかしの分だけ多い）
    let ink = |k: usize| {
        let mut one = one();
        one.solids.clear();
        one.plates.clear();
        one.rays.truncate(1);
        one.rays[0].cfg = k;
        let r = d2::rasterize(
            &one,
            &Options2D {
                width: 1600,
                ..o.clone()
            },
        );
        r.px.iter().map(|p| 1.0 - f64::from(p[0])).sum::<f64>()
    };
    let ratio = ink(12) / ink(0);
    assert!((0.6..0.85).contains(&ratio), "{ratio}");
}

/// BS のキューブ（一辺 20 mm）は直角プリズム 2 つ: 2D の外形は三角形、3D は閉じて体積が一辺³/2、STEP は平面だけの立体。
/// 反射側へ進む経路、分ける面を逆向き（−45°）にしたものでも同じ
#[test]
fn splitter_cube_is_two_prisms() {
    let txt =
        std::fs::read_to_string(format!("{ROOT}/examples/projects/P16_twyman_green.json")).unwrap();
    for (flip, path) in [(false, "TR"), (false, "RT"), (true, "RT")] {
        let mut v: serde_json::Value = serde_json::from_str(&txt).unwrap();
        if flip {
            v["blocks"][2]["angle"] = serde_json::json!([-45.0, 0.0]);
        }
        let p = lensbench_project::Project::from_json(&v.to_string()).unwrap();
        let env = lensbench_project::Env {
            step_files: None,
            base: format!("{ROOT}/examples/projects").into(),
            glass_dirs: vec![format!("{ROOT}/tests/glass").into()],
            catalog: None,
        };
        let s = lensbench_project::expand(
            &p,
            &env,
            &lensbench_project::ExpandOpts {
                path: Some(path),
                ..Default::default()
            },
        )
        .map(|x| (x.system, x.notes))
        .unwrap()
        .0;
        let sc = scene::build(&s, &Options::default()).unwrap();
        let prisms: Vec<_> = sc.solids.iter().filter(|x| x.poly.is_some()).collect();
        assert!(prisms.len() >= 2, "{path} {flip}");
        for sd in &prisms {
            let p = sd.poly.as_ref().unwrap();
            assert_eq!(p.pts.len(), 6, "{}", sd.name);
            assert_eq!(p.faces.len(), 5, "{}", sd.name);
            let outline = scene::solid_section(sd, 64);
            assert_eq!(outline.len(), 3, "{} {outline:?}", sd.name);
            let o = Options3D::default();
            let one = scene::Scene {
                solids: vec![(*sd).clone()],
                plates: vec![],
                rays: vec![],
                ..sc.clone()
            };
            let vol = closed_volume(&mesh::meshes(&one, &o, None)[0]);
            assert!((vol.abs() - 4000.0).abs() < 1e-6, "{} {vol}", sd.name);
        }
        let mut buf = Vec::new();
        step::write_step(&mut buf, &sc, &step::OptionsStep::default()).unwrap();
        let t = String::from_utf8(buf).unwrap();
        assert!(t.contains("LINE("), "{path}");
    }
}

/// 反射側の口だけを通る BS のキューブ: 通る半分（入る面〜分ける面〜反射側の出る面）は同じ直角プリズムなので、
/// もう 1 つは分ける面で折り返した透過側の半分にする。2 つ合わせて一辺の正方形（体積は一辺³）
#[test]
fn splitter_reflect_only_draws_whole_cube() {
    let v = serde_json::json!({
        "name": "BS reflect only",
        "wavelengths": [{"um": 0.6328}],
        "aperture": {"type": "na", "value": 0.02},
        "fields": {"type": "object_height", "points": [[0, 0]]},
        "object_distance": 100,
        "blocks": [
            {"type": "stop", "semi": 3},
            {"type": "air", "t": 20},
            {"type": "splitter", "id": "BS", "form": "cube", "size": 20, "glass": "N-BK7",
             "ratio": 0.5, "arm": "r", "ports": {"c": [{"type": "air", "t": 30}]}}
        ]
    });
    for flip in [false, true] {
        let mut v = v.clone();
        if flip {
            v["blocks"][2]["angle"] = serde_json::json!([-45.0, 0.0]);
        }
        let p = lensbench_project::Project::from_json(&v.to_string()).unwrap();
        let env = lensbench_project::Env {
            step_files: None,
            base: format!("{ROOT}/examples/projects").into(),
            glass_dirs: vec![format!("{ROOT}/tests/glass").into()],
            catalog: None,
        };
        let s = lensbench_project::expand(
            &p,
            &env,
            &lensbench_project::ExpandOpts {
                path: None,
                ..Default::default()
            },
        )
        .map(|x| (x.system, x.notes))
        .unwrap()
        .0;
        let sc = scene::build(&s, &Options::default()).unwrap();
        let prisms: Vec<_> = sc.solids.iter().filter(|x| x.poly.is_some()).collect();
        assert_eq!(prisms.len(), 2, "{flip}");
        // 2 つの直角プリズムは重ならない: 頂点の重心が違い、合わせた頂点は立方体の 8 角
        let center = |sd: &scene::Solid| {
            let p = sd.poly.as_ref().unwrap();
            let n = p.pts.len() as f64;
            p.pts
                .iter()
                .fold([0.0; 3], |a, q| add(a, *q))
                .map(|x| x / n)
        };
        let (c0, c1) = (center(prisms[0]), center(prisms[1]));
        assert!(norm(sub(c0, c1)) > 1.0, "{flip} {c0:?} {c1:?}");
        let mut all: Vec<V3> = Vec::new();
        for sd in &prisms {
            for &q in &sd.poly.as_ref().unwrap().pts {
                if !all.iter().any(|&r| norm(sub(q, r)) < 1e-9) {
                    all.push(q);
                }
            }
        }
        assert_eq!(all.len(), 8, "{flip}");
        let o = Options3D::default();
        let mut total = 0.0;
        for sd in &prisms {
            let one = scene::Scene {
                solids: vec![(*sd).clone()],
                plates: vec![],
                rays: vec![],
                ..sc.clone()
            };
            let vol = closed_volume(&mesh::meshes(&one, &o, None)[0]);
            assert!((vol.abs() - 4000.0).abs() < 1e-6, "{} {vol}", sd.name);
            total += vol.abs();
        }
        assert!((total - 8000.0).abs() < 1e-6);
        // 2D の断面も三角形 2 つ
        for sd in &prisms {
            assert_eq!(scene::solid_section(sd, 64).len(), 3);
        }
        let mut buf = Vec::new();
        step::write_step(&mut buf, &sc, &step::OptionsStep::default()).unwrap();
        assert_eq!(
            String::from_utf8(buf)
                .unwrap()
                .matches("MANIFOLD_SOLID_BREP")
                .count(),
            sc.solids.len()
        );
    }
}

/// 素子の表が外に出たマウント: 光が本体の側を通る光路では、本体の奥を中まで詰まった形に描かず、裏の 2 本の脚を描く。
/// 表で反射するだけの光路では、本体を奥まで描く
#[test]
fn exposed_mount_is_drawn_open_where_light_passes() {
    let rings = |path: &str| {
        let p = lensbench_project::Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 6}}, "path": "{path}",
            "blocks": [{{"type": "stop"}}, {{"type": "air", "t": 60}},
              {{"type": "splitter", "id": "BS", "form": "ideal", "angle": [45, 0], "semi": 12.7}}, {{"type": "air", "t": 60}}],
            "mechanics": [{{"name": "A", "mech": {{"bores": [{{"z0": 0, "z1": 6, "diameter": 25.5}}], "length": 25.7,
              "outer_diameter": 29.5, "holds": {{"diameter": 25.5, "seat_z": 6, "seat_back": true}}, "incidence": 45,
              "rear": {{"forward": {{"y": -6, "bores": [{{"z0": 16, "z1": 20, "diameter": 16}}]}},
                "back": {{"y": 0, "bores": [{{"z0": 14, "z1": 22, "diameter": 12}}]}}}}}},
              "holds": ["BS"], "seat": true}}]}}"#
        ))
        .unwrap();
        let env = lensbench_project::Env::for_file(std::path::Path::new(ROOT), &[], None);
        let s = lensbench_project::expand(&p, &env, &Default::default())
            .unwrap()
            .system;
        let sc = scene::build(&s, &Options::default()).unwrap();
        sc.mechs.iter().map(|m| m.rings.clone()).collect::<Vec<_>>()
    };
    let body = [0.0, 6.0, 12.75, 14.75];
    let legs = [[16.0, 20.0, 8.0, 14.75], [14.0, 22.0, 6.0, 14.75]];
    assert_eq!(rings("T"), [vec![body], vec![legs[0]], vec![legs[1]]]);
    assert_eq!(rings("R"), [vec![body, [6.0, 25.7, 0.0, 14.75]]]);
}

/// 機構部品: 場面の輪、閉じた網の体積、STEP の輪の立体（辺は 2 回、逆向きに使う）、2D の MECH
#[test]
fn mechanics_are_drawn() {
    let s = project("P19_tube_cage");
    let sc = scene::build(&s, &Options::default()).unwrap();
    assert_eq!(sc.mechs.len(), 2);
    assert_eq!(sc.mechs[0].rings, vec![[0.0, 30.0, 12.7, 15.25]]);
    // ケージ板は L1 の後面（絞りから 25）から 25 mm、厚さ 8
    let z = sc.mechs[1].frame.o[2];
    assert!((z - 50.0).abs() < 1e-9, "{z}");
    let o = Options3D::default();
    let ms = mesh::meshes(&sc, &o, None);
    let n = o.segments as f64;
    let area = |r: f64| 0.5 * n * r * r * (2.0 * std::f64::consts::PI / n).sin();
    for (m, sh) in ms
        .iter()
        .filter(|m| m.kind == mesh::MeshKind::Mech)
        .zip(&sc.mechs)
    {
        let want: f64 = sh
            .rings
            .iter()
            .map(|q| (area(q[3]) - area(q[2])) * (q[1] - q[0]))
            .sum();
        let v = closed_volume(m);
        assert!((v - want).abs() < 1e-9 * want, "{}: {v} {want}", m.name);
    }
    let mut b = Vec::new();
    let rep = step::write_step(&mut b, &sc, &Default::default()).unwrap();
    assert_eq!(rep.mechs, 2);
    let t = String::from_utf8(b).unwrap();
    let k = check_step(&t);
    assert_eq!(k["MANIFOLD_SOLID_BREP"], rep.solids + 2);
    // 輪の立体の辺: 各辺を 2 回、逆の向きで使う
    let data = &t[t.find("DATA;").unwrap() + 5..t.rfind("ENDSEC;").unwrap()];
    let mut uses: HashMap<String, (i32, i32)> = HashMap::new();
    for l in data.lines() {
        if let Some(i) = l.find("ORIENTED_EDGE('',*,*,#") {
            let rest = &l[i + 22..];
            let id: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            let e = uses.entry(id).or_insert((0, 0));
            e.0 += 1;
            e.1 += if rest.contains(".T.") { 1 } else { -1 };
        }
    }
    assert!(uses.values().all(|&(n, s)| n == 2 && s == 0), "{uses:?}");
    let v = d2::shapes(&sc, &Options2D::default());
    assert_eq!(v.iter().filter(|x| x.layer == d2::Layer::Mech).count(), 4);
    let mut svg = Vec::new();
    d2::write_dxf(&mut svg, &sc, &Options2D::default()).unwrap();
    assert!(String::from_utf8(svg).unwrap().contains("MECH"));
    // 部品の外径が箱に入る
    let (lo, hi) = sc.bounds();
    assert!(lo[1] <= -20.5 && hi[1] >= 20.5);
}

/// 素子を受ける段（保持径より細い穴）は、場面の輪・STEP の円筒・側面図のどれでも書いてある径のまま
#[test]
fn the_lip_that_holds_the_lens_is_drawn() {
    let p = lensbench_project::Project::from_json(
        r#"{"wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 5},
        "blocks": [{"type": "stop"}, {"type": "air", "t": 20},
          {"type": "lens", "id": "L1", "source": {"surfaces": [{"radius": 60, "t": 5, "medium": "N-BK7", "semi": 12.7}, {"radius": -60, "semi": 12.7}]}},
          {"type": "air", "t": 50}],
        "mechanics": [{"name": "tube", "holds": ["L1"], "seat": true, "mech": {"length": 25.4, "outer_diameter": 30.48,
          "bores": [{"z0": 0, "z1": 3.81, "diameter": 24.003}, {"z0": 3.81, "z1": 4.572, "diameter": 27.305},
            {"z0": 4.572, "z1": 25.4, "diameter": 26.289}],
          "holds": {"diameter": 25.4, "seat_z": 3.81}}}]}"#,
    )
    .unwrap();
    let env = lensbench_project::Env::for_file(
        std::path::Path::new(ROOT),
        &[format!("{ROOT}/tests/glass").into()],
        None,
    );
    let s = lensbench_project::expand(&p, &env, &Default::default())
        .unwrap()
        .system;
    let sc = scene::build(&s, &Options::default()).unwrap();
    let inner: Vec<f64> = sc.mechs[0].rings.iter().map(|q| q[2]).collect();
    assert_eq!(inner, [12.0015, 13.6525, 13.1445]);
    let mut b = Vec::new();
    step::write_step(&mut b, &sc, &Default::default()).unwrap();
    let t = String::from_utf8(b).unwrap();
    let cylinders: Vec<f64> = t
        .lines()
        .filter(|l| l.contains("CYLINDRICAL_SURFACE("))
        .filter_map(|l| {
            l.rsplit(',')
                .next()?
                .trim_end_matches([')', ';'])
                .parse()
                .ok()
        })
        .collect();
    for r in [12.0015, 13.6525, 13.1445, 15.24] {
        assert!(
            cylinders.iter().any(|c| (c - r).abs() < 1e-9),
            "{r}: {cylinders:?}"
        );
    }
    // 側面図: 段の内側の縁（軸から 12.0015）の点がある
    let v = d2::shapes(&sc, &Options2D::default());
    let side = v
        .iter()
        .filter(|x| x.layer == d2::Layer::Mech)
        .any(|x| format!("{x:?}").contains("12.0015"));
    assert!(side);
}

/// ガラスの立体・鏡の名前は、面を含むプロジェクトの要素の id（id の無い要素は L1 … のまま）
#[test]
fn solids_are_named_after_project_elements() {
    let txt = r#"{"wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 5},
        "blocks": [{"type": "stop", "semi": 3}, {"type": "air", "t": 5},
        {"type": "lens", "id": "front", "source": {"surfaces": [{ "radius": 30, "t": 3, "medium": "N-BK7", "semi": 6 }, {"radius": -30, "semi": 6}]}},
        {"type": "air", "t": 5},
        {"type": "lens", "source": {"surfaces": [{ "radius": 40, "t": 3, "medium": "N-BK7", "semi": 6 }, {"radius": 0, "semi": 6}]}},
        {"type": "air", "t": 20}, {"type": "mirror", "id": "fold", "surface": { "semi": 8 } }, {"type": "air", "t": 10}]}"#;
    let q = lensbench_project::Project::from_json(txt).unwrap();
    let env = lensbench_project::Env::in_dir(
        std::path::Path::new(ROOT),
        &[format!("{ROOT}/tests/glass").into()],
        None,
    );
    let s = lensbench_project::expand(&q, &env, &Default::default())
        .unwrap()
        .system;
    let sc = scene::build(&s, &Options::default()).unwrap();
    let names: Vec<&str> = sc.solids.iter().map(|x| x.name.as_str()).collect();
    assert!(names[0].starts_with("front S"), "{names:?}");
    assert!(names[1].starts_with("L2 S"), "{names:?}");
    assert!(names[2].starts_with("fold S"), "{names:?}");
}

/// 折れ線を閉じた多角形（点の (z, y) へ投影）が自分自身と交差しないか（隣り合う辺どうしは見ない）
fn simple_polygon(pts: &[V3]) -> bool {
    let p: Vec<(f64, f64)> = pts.iter().map(|q| (q[2], q[1])).collect();
    let n = p.len();
    let cr = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| {
        (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
    };
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        for j in i + 2..n {
            if (j + 1) % n == i {
                continue;
            }
            let (c, d) = (p[j], p[(j + 1) % n]);
            let (d1, d2) = (cr(a, b, c), cr(a, b, d));
            let (d3, d4) = (cr(c, d, a), cr(c, d, b));
            if d1 * d2 < -1e-12 && d3 * d4 < -1e-12 {
                return false;
            }
        }
    }
    true
}

/// ダブルパスの系の展開: 鏡で折り返した後（鏡映で左手系になった座標）の玉も、断面が交差しない玉の形になり、
/// 往きの玉を鏡の面で鏡映した形になる
#[test]
fn unfolded_return_lens_keeps_its_shape() {
    // P4 は球面の鏡、その鏡を傾けた平面鏡にしたもの（P12 と同じ形、P12 はカタログの玉なのでここでは組めない）、
    // 折り曲げの鏡の後ろに玉がある P3
    let tilted = |t: String| {
        t.replace("\"radius\": -80,", "").replace(
            "\"back\": true,",
            "\"back\": true, \"tilt\": [0.5, -0.3, 0],",
        )
    };
    let systems = [
        ("P4_double_pass", project("P4_double_pass")),
        ("P4 tilted flat", project_with("P4_double_pass", tilted)),
        ("P3_fold", project("P3_fold")),
    ];
    for (name, s) in systems {
        let opt = Options {
            unfold: true,
            ..Default::default()
        };
        let sc = scene::build(&s, &opt).unwrap();
        let glass: Vec<_> = sc
            .solids
            .iter()
            .filter(|x| x.kind == SolidKind::Glass)
            .collect();
        // ダブルパスは往きと戻りの 2 つ（展開では戻りの玉が鏡の後ろに別の場所に描かれる）
        let want = if name.starts_with("P4") { 2 } else { 1 };
        assert!(glass.len() >= want, "{name}: {} glass solids", glass.len());
        for sd in &glass {
            assert!(
                simple_polygon(&scene::solid_section(sd, 24)),
                "{name}: {} crosses itself",
                sd.name
            );
            assert!(
                simple_polygon(&scene::solid_section_xz(sd, 24)),
                "{name}: {} (xz) crosses itself",
                sd.name
            );
            // 前の面の縁 y = +r と、後ろの面の y = +r の点は同じ側（軸から同じ向き）
            let r = sd.rim;
            let (fp, bp) = (sd.front.point(0.0, r), sd.back_point(0.0, r));
            let fy = col(&sd.front.frame.r, 1);
            let side = |p: V3| dot(sub(p, sd.front.frame.o), fy);
            assert!(side(fp) > 0.0 && side(bp) > 0.0, "{name}: {}", sd.name);
        }
    }
}

/// 機構部品に切られる光線: 部品で切る設定（既定）なら切られる点で終わり、切なら最後まで描いて切られる点から
/// 後ろを薄く（P19 の 20°）。0° は切られない。2D の書き出しは薄い部分を別の線にする
#[test]
fn rays_clipped_by_mechanics_stop_or_turn_faint() {
    let on = project("P19_tube_cage");
    let off = project_with("P19_tube_cage", |t| {
        t.replacen("\"fields\"", "\"mech_clip\": false, \"fields\"", 1)
    });
    assert!(on.mech_clip && !off.mech_clip);
    let opt = Options {
        fields: Some(vec![0, 2]),
        ..Options::default()
    };
    let a = scene::build(&on, &opt).unwrap();
    let b = scene::build(&off, &opt).unwrap();
    assert_eq!(a.rays.len(), b.rays.len());
    // 部品の穴の最小の半径（チューブ 11.5・ケージ板 11）
    let rmin = on
        .mechanics
        .iter()
        .flat_map(|m| m.bores.iter().map(|b| b.radius))
        .fold(f64::MAX, f64::min);
    let mut cut = 0;
    for (x, y) in a.rays.iter().zip(&b.rays) {
        if x.field == 0 {
            assert_eq!((x.faint, y.faint), (None, None));
            assert_eq!(x.points, y.points);
            continue;
        }
        let k = y.faint.expect("20° は部品に切られる");
        assert_eq!(
            x.faint,
            Some(x.points.len() - 1),
            "入なら切られる点で終わる"
        );
        assert!(y.points.len() > k + 1, "切なら後ろも描く");
        assert_eq!(x.points[..], y.points[..=k]);
        // 切られる点は軸から穴の半径より外
        let p = y.points[k];
        assert!(p[0].hypot(p[1]) >= rmin - 1e-9, "{p:?}");
        cut += 1;
    }
    assert!(cut > 0);
    let thin = |sc: &scene::Scene| {
        d2::shapes(sc, &Options2D::default())
            .iter()
            .filter(|s| s.layer == d2::Layer::Rays)
            .count()
    };
    assert_eq!(thin(&b), thin(&a) + cut);
}

/// 像面まで届く光線だけを描く設定: 面の開口・機構部品（部品で切らない設定でも）・途中の面を外れて止まる光線は無くなり、
/// 数だけが残る。届く光線と玉の形は変わらず、描き終える面より後ろで止まる光線も描かない
#[test]
fn only_rays_that_reach_the_image() {
    let whole = |s: &System, o: &Options| {
        let o = Options {
            whole_rays: true,
            ..o.clone()
        };
        scene::build(s, &o).unwrap()
    };
    let check = |s: &System, name: &str| {
        let o = Options {
            rays: 21,
            ..Options::default()
        };
        let all = scene::build(s, &o).unwrap();
        let got = whole(s, &o);
        let reach: Vec<_> = (all.rays.iter())
            .filter(|r| r.vig == 0 && r.err == 0 && r.faint.is_none())
            .cloned()
            .collect();
        assert_eq!(all.hidden_rays, 0, "{name}");
        assert_eq!(got.rays, reach, "{name}");
        assert_eq!(got.hidden_rays, all.rays.len() - reach.len(), "{name}");
        let rims = |sc: &scene::Scene| sc.solids.iter().map(|x| x.rim).collect::<Vec<_>>();
        assert_eq!(rims(&got), rims(&all), "{name}");
        // 絞りの手前で描き終えても、後ろで止まる光線は描かない
        let front = Options { last: Some(2), ..o };
        let short = whole(s, &front);
        assert_eq!(short.hidden_rays, got.hidden_rays, "{name}");
        for (a, b) in short.rays.iter().zip(&reach) {
            assert!(b.points.starts_with(&a.points), "{name}");
        }
        (got.rays.len(), got.hidden_rays)
    };
    let mut s = zmx("A0");
    assert_eq!(check(&s, "nothing stops").1, 0);
    let j = s.image() - 1;
    let semi = 0.7 * s.surfaces[j].semi;
    s.edit_raw(|p| {
        p.surfaces[j].ap = Aperture::Circular {
            min: 0.0,
            max: semi,
            dx: 0.0,
            dy: 0.0,
            hdx: 0.0,
            hdy: 0.0,
        };
        Ok(())
    })
    .unwrap();
    let (n, cut) = check(&s, "aperture");
    assert!(n > 0 && cut > 0, "{n} {cut}");
    for clip in [true, false] {
        let s = project_with("P19_tube_cage", |t| {
            let with = format!("\"mech_clip\": {clip}, \"fields\"");
            t.replacen("\"fields\"", &with, 1)
        });
        let (n, cut) = check(&s, "mechanics");
        assert!(n > 0 && cut > 0, "{clip}: {n} {cut}");
    }
    // 止まる光線の無い系は、どの面で描き終えても入・切で同じ（直交する鏡の組の途中でも）
    let s = project_with("P25_delay_line", |t| t);
    for unfold in [false, true] {
        for last in 1..=s.image() {
            let o = Options {
                last: Some(last),
                unfold,
                ..Options::default()
            };
            let got = whole(&s, &o);
            assert_eq!(got.hidden_rays, 0, "P25 {last} {unfold}");
            let all = scene::build(&s, &o).unwrap();
            assert_eq!(got.rays, all.rays, "P25 {last} {unfold}");
        }
    }
    // 重ね描きでは合わせた数
    let o = Options::default();
    let one = whole(&s, &o);
    let k = one.hidden_rays;
    let two = vec![("a".to_string(), one.clone()), ("b".to_string(), one)];
    assert_eq!(scene::overlay(two, [0.0; 3]).unwrap().hidden_rays, 2 * k);
}

/// プリズムのブロックは本当の形の凸多面体で描く: 中実は立体 1 つ（直角プリズムは三角柱、体積は a²/2 × 稜の長さ）、
/// 中空は反射面ごとの鏡の板。プリズムの面は玉・鏡の円板として描かない。光線がプリズムに当たる点は立体・板の中にある
/// （反射面を切らない形では、光線は面を延ばした所で反射することがあるので、clip を立てて見る）。
/// STEP にも書ける
#[test]
fn prisms_draw_their_real_shapes() {
    let cases = [
        (
            r#"{"type": "prism", "kind": "right_angle", "size": 10, "length": 8, "glass": "N-BK7"}"#,
            1,
            Some(400.0),
        ),
        (
            r#"{"type": "prism", "kind": "right_angle", "mode": "retro", "size": 6, "length": 8, "glass": "N-BK7", "offset": [0, 3], "clip": true}"#,
            1,
            Some(0.5 * 6.0 * 6.0 * 8.0),
        ),
        (
            r#"{"type": "prism", "kind": "corner_cube", "size": 12, "glass": "N-BK7", "offset": [0.3, 0.2], "roll": 10, "clip": true}"#,
            1,
            None,
        ),
        (
            r#"{"type": "prism", "kind": "corner_cube", "size": 12, "offset": [0.3, 0.2], "clip": true}"#,
            3,
            None,
        ),
        (
            r#"{"type": "prism", "kind": "roof", "size": 6, "length": 8, "offset": [0, 1], "clip": true}"#,
            2,
            None,
        ),
        (
            r#"{"type": "prism", "kind": "knife_edge", "size": 10, "offset": [0, -3]}"#,
            2,
            None,
        ),
        // 斜面の外側が鏡: 光の入らない三角柱 1 つを鏡の色で
        (
            r#"{"type": "prism", "kind": "hypotenuse_mirror", "size": 10, "length": 12}"#,
            1,
            Some(0.5 * 10.0 * 10.0 * 12.0),
        ),
    ];
    // 戻る鏡（`back`）の後ろでもう 1 度通る面も、プリズムの形に入る（円板として重ねて描かない）
    for ((prism, pieces, volume), back) in cases.iter().flat_map(|&c| [(c, false), (c, true)]) {
        let tail = if back {
            r#", {"type": "mirror", "back": true, "surface": {"semi": 30}}"#
        } else {
            ""
        };
        let txt = format!(
            r#"{{"wavelengths": [{{"um": 0.5875618}}], "aperture": {{"type": "epd", "value": 4}},
              "fields": {{"type": "angle", "points": [[0, 0], [0, 1.5]]}},
              "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 20}}, {prism}, {{"type": "air", "t": 10}}{tail}]}}"#
        );
        let p = lensbench_project::Project::from_json(&txt).unwrap();
        let env = lensbench_project::Env {
            step_files: None,
            base: format!("{ROOT}/examples/projects").into(),
            glass_dirs: vec![format!("{ROOT}/tests/glass").into()],
            catalog: None,
        };
        let s = lensbench_project::expand(&p, &env, &Default::default())
            .unwrap()
            .system;
        assert_eq!(s.solids.len(), pieces, "{prism}");
        let sc = scene::build(&s, &Options::default()).unwrap();
        // プリズムの形だけ（ほかの玉・鏡の円板は無い。戻る鏡は 1 枚）
        let names: Vec<&String> = sc.solids.iter().map(|x| &x.name).collect();
        assert_eq!(
            sc.solids.len(),
            pieces + usize::from(back),
            "{prism} {back}: {names:?}"
        );
        for sd in sc.solids.iter().filter(|x| x.poly.is_some()) {
            let poly = sd.poly.as_ref().unwrap();
            assert_eq!(
                sd.kind == SolidKind::Mirror,
                pieces > 1 || prism.contains("hypotenuse_mirror"),
                "{prism}"
            );
            let o = Options3D::default();
            let one = scene::Scene {
                solids: vec![sd.clone()],
                plates: vec![],
                rays: vec![],
                ..sc.clone()
            };
            let vol = closed_volume(&mesh::meshes(&one, &o, None)[0]).abs();
            if let Some(v) = volume {
                assert!((vol - v).abs() < 1e-6 * v, "{prism}: {vol}");
            }
            assert!(vol > 0.0 && poly.faces.len() >= 4, "{prism}");
        }
        // 光線がプリズムの面に当たる点は、どれかの立体・板の中（面の上を含む）
        let inside = |q: V3| {
            sc.solids.iter().filter(|x| x.poly.is_some()).any(|sd| {
                let pl = sd.poly.as_ref().unwrap();
                pl.faces
                    .iter()
                    .all(|(n, ix)| dot(*n, sub(q, pl.pts[ix[0]])) <= 1e-7)
            })
        };
        let mut n = 0;
        for r in &sc.rays {
            if r.vig != 0 || r.err != 0 {
                continue;
            }
            for &j in &s.solids[0].surfaces {
                if s.surfaces[j].is_coord_break() {
                    continue;
                }
                let t = s
                    .try_trace(
                        lensbench_core::FieldSel::Index(r.field),
                        &[r.px],
                        &[r.py],
                        None,
                        Some(j),
                        false,
                    )
                    .unwrap();
                if !t.traced(0) {
                    continue;
                }
                assert!(
                    inside(t.rays[0].p),
                    "{prism}: surface {j} at {:?}",
                    t.rays[0].p
                );
                n += 1;
            }
        }
        assert!(n > 4, "{prism}: {n}");
        let mut buf = Vec::new();
        step::write_step(&mut buf, &sc, &step::OptionsStep::default()).unwrap();
        assert!(
            String::from_utf8(buf).unwrap().contains("CLOSED_SHELL"),
            "{prism}"
        );
    }
}

/// 遅延線（例題 P25）: もう 1 度通った V ブロック（`pass`）の面も 1 回目の形に入り、描く立体は V ブロックの鏡の板 2 枚と
/// 直角プリズムミラー 1 つだけ
#[test]
fn delay_line_draws_each_prism_once() {
    let s = project("P25_delay_line");
    let sc = scene::build(&s, &Options::default()).unwrap();
    let names: Vec<&str> = sc.solids.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, ["V1 a", "V1 b", "R1"]);
}

/// 反射面を切らない直交する鏡（コーナーキューブ・ダハ・直角プリズム（retro））の光線は、光線ごとに本当に当たる順で
/// 描く。追跡は 1 つの順で面の延長の上を通るので、そのまま描くと光線が頂点・稜より奥まで行って戻って見えた。
/// 出る光線（像面の点）は変わらない
#[test]
fn free_order_mirrors_draw_rays_inside_the_prism() {
    let s2 = std::f64::consts::FRAC_1_SQRT_2;
    let cases = [
        (
            r#"{"type": "prism", "kind": "corner_cube", "size": 15.2}"#,
            15.2 * s2,
        ),
        (
            r#"{"type": "prism", "kind": "corner_cube", "size": 15.2, "offset": [0.4, -0.7], "roll": 17}"#,
            15.2 * s2,
        ),
        (
            r#"{"type": "prism", "kind": "corner_cube", "size": 12, "glass": "N-BK7", "offset": [0.3, 0.2]}"#,
            12.0 * s2,
        ),
        (
            r#"{"type": "prism", "kind": "roof", "size": 8, "length": 10, "roll": 30}"#,
            8.0 * s2,
        ),
        (
            r#"{"type": "prism", "kind": "right_angle", "mode": "retro", "size": 8, "glass": "N-BK7", "offset": [0, 0.5]}"#,
            8.0 * s2,
        ),
    ];
    for (prism, depth) in cases {
        let txt = format!(
            r#"{{"wavelengths": [{{"um": 0.5875618}}], "aperture": {{"type": "epd", "value": 5}},
              "fields": {{"type": "angle", "points": [[0, 0], [0, 5], [3, -2]]}},
              "blocks": [{{"type": "stop", "semi": 2.5}}, {{"type": "air", "t": 20}}, {prism}, {{"type": "air", "t": 10}}]}}"#
        );
        let p = lensbench_project::Project::from_json(&txt).unwrap();
        let env = lensbench_project::Env {
            step_files: None,
            base: format!("{ROOT}/examples/projects").into(),
            glass_dirs: vec![format!("{ROOT}/tests/glass").into()],
            catalog: None,
        };
        let s = lensbench_project::expand(&p, &env, &Default::default())
            .unwrap()
            .system;
        assert_eq!(s.mirror_sets.len(), 1, "{prism}");
        let opt = Options {
            fan: scene::Fan::Grid,
            rays: 9,
            ..Default::default()
        };
        // 入口（絞りから 20）から頂点・稜までの奥行きより奥へ行かない
        let deepest = |sc: &scene::Scene| {
            sc.rays
                .iter()
                .flat_map(|r| r.points.iter().map(|p| p[2]))
                .fold(f64::MIN, f64::max)
        };
        let sc = scene::build(&s, &opt).unwrap();
        assert!(sc.rays.len() > 50, "{prism}");
        let z = deepest(&sc);
        assert!(z <= 20.0 + depth + 1e-9, "{prism}: {z} > {}", 20.0 + depth);
        // 組を外すと（追跡の順のまま描くと）奥へ出る: 試験が効いていること
        let mut bare = s.clone();
        bare.edit_raw(|rx| {
            rx.mirror_sets.clear();
            Ok(())
        })
        .unwrap();
        let old = scene::build(&bare, &opt).unwrap();
        assert!(deepest(&old) > 20.0 + depth + 0.1, "{prism}");
        // 像面の点（出る光線）は同じ
        for (a, b) in sc.rays.iter().zip(&old.rays) {
            let (pa, pb) = (a.points.last().unwrap(), b.points.last().unwrap());
            assert!(norm(sub(*pa, *pb)) < 1e-12, "{prism}");
        }
    }
}

/// プリズムの前後の空気の寸法線は、光軸がプリズムに入る点・出る点（基準の点）から測る。面の頂点（頂点・稜）から
/// 測ると、前の空気 10 が頂点までの 20.75 の長さになり、`offset` で戻りの光軸がずれると斜めの寸法線になった
#[test]
fn prism_dims_are_measured_from_the_ports() {
    for prism in [
        r#"{"type": "prism", "kind": "corner_cube", "size": 15.2}"#,
        r#"{"type": "prism", "kind": "corner_cube", "size": 15.2, "offset": [0, 2]}"#,
        r#"{"type": "prism", "kind": "roof", "size": 8, "offset": [0, 1.5]}"#,
        r#"{"type": "prism", "kind": "right_angle", "mode": "retro", "size": 8, "glass": "N-BK7", "offset": [0, 1]}"#,
    ] {
        let txt = format!(
            r#"{{"wavelengths": [{{"um": 0.5875618}}], "aperture": {{"type": "epd", "value": 2}},
              "fields": {{"type": "angle", "points": [[0, 0]]}},
              "blocks": [{{"type": "stop", "semi": 1}}, {{"type": "air", "t": 5}},
                {{"type": "surfaces", "surfaces": [{{"action": {{"paraxial": {{"f": 100}}}}}}]}},
                {{"type": "air", "t": 10}}, {prism}, {{"type": "air", "t": 12}}]}}"#
        );
        let p = lensbench_project::Project::from_json(&txt).unwrap();
        let env = lensbench_project::Env {
            step_files: None,
            base: format!("{ROOT}/examples/projects").into(),
            glass_dirs: vec![format!("{ROOT}/tests/glass").into()],
            catalog: None,
        };
        let s = lensbench_project::expand(&p, &env, &Default::default())
            .unwrap()
            .system;
        assert_eq!(s.ports.len(), 2, "{prism}");
        let sc = scene::build(&s, &Options::default()).unwrap();
        let notes = lensbench_export::notes::Notes {
            gaps: true,
            ..Default::default()
        };
        let base = d2::shapes(&sc, &Options2D::default());
        let (_, texts) = lensbench_export::notes::annotate(&sc, d2::Plane::YZ, &base, &notes, 1600);
        let mut got: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
        got.sort_unstable();
        assert!(
            got.contains(&"10.00") && got.contains(&"12.00"),
            "{prism}: {got:?}"
        );
        // ほかは、絞りから理想レンズまでの 5 と全長
        assert_eq!(got.len(), 4, "{prism}: {got:?}");
    }
}

/// 偏心・チルトしたレンズの前後の寸法の数字は空気の厚さ（頂点の間の直線の長さで書いていて、偏心の分だけ長かった）。
/// 間隔より偏心が大きくても横の寸法線で、全長も光軸に沿った長さ
#[test]
fn dims_do_not_include_a_decenter() {
    for (place, total) in [
        (r#""decenter": [2, 5]"#, "Total track 23.00"),
        (
            r#""decenter": [2, 5], "tilt": [3, 0, 0]"#,
            "Total track 23.00",
        ),
    ] {
        let txt = format!(
            r#"{{"wavelengths": [{{"um": 0.5875618}}], "aperture": {{"type": "epd", "value": 2}},
              "fields": {{"type": "angle", "points": [[0, 0]]}}, "glass_catalogs": ["SCHOTT"],
              "blocks": [{{"type": "stop", "semi": 1}}, {{"type": "air", "t": 4}},
                {{"type": "lens", "id": "L1", {place}, "source": {{"surfaces": [
                  {{"radius": 60, "semi": 6, "t": 3, "medium": "N-BK7"}}, {{"radius": -60, "semi": 6}}]}}}},
                {{"type": "air", "t": 16}}]}}"#
        );
        let p = lensbench_project::Project::from_json(&txt).unwrap();
        let env = lensbench_project::Env {
            step_files: None,
            base: format!("{ROOT}/examples/projects").into(),
            glass_dirs: vec![format!("{ROOT}/tests/glass").into()],
            catalog: None,
        };
        let s = lensbench_project::expand(&p, &env, &Default::default())
            .unwrap()
            .system;
        for plane in [d2::Plane::YZ, d2::Plane::XZ] {
            let sc = scene::build(&s, &Options::default()).unwrap();
            let notes = lensbench_export::notes::Notes {
                gaps: true,
                ..Default::default()
            };
            let o = Options2D {
                plane,
                ..Default::default()
            };
            let base = d2::shapes(&sc, &o);
            let (lines, texts) = lensbench_export::notes::annotate(&sc, plane, &base, &notes, 1600);
            let mut got: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
            got.sort_unstable();
            assert_eq!(got, ["16.00", "4.00", total], "{place} {plane:?}");
            // 線は横（寸法線）か縦（引き出し線）だけ
            for l in lines.iter().filter(|l| l.pts.len() == 2) {
                let (a, b) = (l.pts[0], l.pts[1]);
                assert!(a[0] == b[0] || a[1] == b[1], "{place} {plane:?}: {l:?}");
            }
        }
    }
}

/// 寸法は絞りからも測り、図には絞りの印が出る。先頭の絞りがレンズの後ろにある系（負の間隔）の全長は、
/// 絞りからでなく一番手前の面から
#[test]
fn dims_and_marks_include_the_stop() {
    let lens = r#"{"type": "surfaces", "surfaces": [{"action": {"paraxial": {"f": 50}}}]}"#;
    let stop = r#"{"type": "stop", "semi": 4}"#;
    let air = |t: f64| format!(r#"{{"type": "air", "t": {t}}}"#);
    for (blocks, want) in [
        (
            [
                lens.into(),
                air(12.0),
                stop.into(),
                air(20.0),
                lens.into(),
                air(30.0),
            ],
            ["12.00", "20.00", "30.00", "Total track 62.00"].as_slice(),
        ),
        (
            [
                stop.into(),
                air(-10.0),
                lens.into(),
                air(15.0),
                lens.into(),
                air(30.0),
            ],
            &["10.00", "15.00", "30.00", "Total track 45.00"],
        ),
    ] {
        let txt = format!(
            r#"{{"wavelengths": [{{"um": 0.5875618}}], "aperture": {{"type": "epd", "value": 2}},
              "fields": {{"type": "angle", "points": [[0, 0]]}}, "blocks": [{}]}}"#,
            blocks.join(",")
        );
        let p = lensbench_project::Project::from_json(&txt).unwrap();
        let env = lensbench_project::Env {
            step_files: None,
            base: format!("{ROOT}/examples/projects").into(),
            glass_dirs: vec![format!("{ROOT}/tests/glass").into()],
            catalog: None,
        };
        let s = lensbench_project::expand(&p, &env, &Default::default())
            .unwrap()
            .system;
        let sc = scene::build(&s, &Options::default()).unwrap();
        let notes = lensbench_export::notes::Notes {
            gaps: true,
            ..Default::default()
        };
        let base = d2::shapes(&sc, &Options2D::default());
        let marks: Vec<_> = base.iter().filter(|x| x.name == "STO").collect();
        assert_eq!(marks.len(), 2, "{want:?}");
        assert!(marks.iter().all(|x| x.pts[0][1].abs() == 4.0), "{marks:?}");
        let (_, texts) = lensbench_export::notes::annotate(&sc, d2::Plane::YZ, &base, &notes, 1600);
        let mut got: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
        got.sort_unstable();
        assert_eq!(got, want);
    }
}

/// 全長の注記の字と、寸法線の上の字か（図の下に字だけなら左端が図の左端）
fn total_track(s: &System) -> (String, bool) {
    let sc = scene::build(s, &Options::default()).unwrap();
    let notes = lensbench_export::notes::Notes {
        gaps: true,
        ..Default::default()
    };
    let base = d2::shapes(&sc, &Options2D::default());
    let left = (base.iter().flat_map(|x| &x.pts)).fold(f64::INFINITY, |m, p| m.min(p[0]));
    let (_, texts) = lensbench_export::notes::annotate(&sc, d2::Plane::YZ, &base, &notes, 1600);
    let t = (texts.iter().find(|t| t.text.starts_with("Total track"))).expect("a total track");
    (t.text.clone(), (t.pos[0] - left).abs() > 1e-9)
}

/// 往復する系（絞りと像面が同じ所）でも全長が出て、寸法線にはしない。折り返す系の先頭の絞りがレンズの後ろにあれば、
/// 戻る間隔は足さない
#[test]
fn total_track_of_return_and_folded_systems() {
    assert_eq!(
        total_track(&project("P4_double_pass")),
        ("Total track 108.00".to_string(), false)
    );
    // P3 の間隔は 10 + 84。絞りの後を −8 にすると、絞りは最初の面の 8 後ろ
    let with = |t: &str| {
        project_with("P3_fold", |txt| {
            let v = txt.replacen("\"t\": 10", &format!("\"t\": {t}"), 1);
            assert!(t == "10" || v != txt);
            v
        })
    };
    assert_eq!(total_track(&with("10")).0, "Total track 94.00");
    assert_eq!(total_track(&with("-8")).0, "Total track 84.00");
}

/// ガラスの中で折り返す系（裏面鏡）の全長は、往きと戻りの区間の長さの和（絞りからの 20 と 5 + 5 + 50。両端の間の長さにしていた）
#[test]
fn total_track_counts_both_ways_through_a_back_mirror() {
    let surf = |curv: f64, t: &str, glass: &str| {
        format!("  TYPE STANDARD\n  CURV {curv}\n  DISZ {t}\n  DIAM 6 1 0 0 1\n{glass}")
    };
    let faces = [
        surf(0.0, "INFINITY", ""),
        format!("  STOP\n{}", surf(0.0, "20", "")),
        surf(-0.01, "5", "  GLAS N-BK7 0 0 1.5 60\n"),
        surf(-0.0067, "-5", "  GLAS MIRROR 0 0 1.5 60\n"),
        surf(-0.01, "-50", ""),
        surf(0.0, "0", ""),
    ];
    let mut txt = String::from(
        "VERS 140124 0 0\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 5.0\nGCAT SCHOTT\n\
         FTYP 0 0 1 1 0 0 0\nXFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5875618 1\nPWAV 1\n",
    );
    for (j, f) in faces.iter().enumerate() {
        txt += &format!("SURF {j}\n{f}");
    }
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![format!("{ROOT}/tests/glass").into()],
        ..Default::default()
    };
    let s = lensbench_formats::zmx::load_text_with(&txt, "mangin.zmx".as_ref(), &opt).unwrap();
    let sc = scene::build(&s, &Options::default()).unwrap();
    let notes = lensbench_export::notes::Notes {
        gaps: true,
        ..Default::default()
    };
    let base = d2::shapes(&sc, &Options2D::default());
    let (_, texts) = lensbench_export::notes::annotate(&sc, d2::Plane::YZ, &base, &notes, 1600);
    let total = texts.iter().find(|t| t.text.starts_with("Total track"));
    assert_eq!(total.unwrap().text, "Total track 80.00");
}

/// 折り返して 2 回通るレンズと、2 回当たるミラーは、往路と復路の大きい方の半径で 1 つだけ描く（先に出てくる往路の
/// 半径だけで描くと、復路の光線がレンズの縁の外を通って見える）。前後の面が入れ替わっても、面ごとの半径を取り違えない
#[test]
fn a_part_passed_twice_is_drawn_as_large_as_both_passes() {
    // 往路の面 2-3・凹面鏡 4・復路の面 5-6、像の側の平面鏡 1 と 7（同じ所）
    let surf = |c: f64, t: f64, glass: &str, semi: f64| {
        format!("  TYPE STANDARD\n  CURV {c}\n  DISZ {t}\n  DIAM {semi} 1 0 0 1\n{glass}")
    };
    let (g, m) = ("  GLAS N-BK7 0 0 1.5 60\n", "  GLAS MIRROR 0 0 1.5 60\n");
    let system = |out: [f64; 2], back: [f64; 2], first: f64, last: f64| {
        let faces = [
            "  TYPE STANDARD\n  CURV 0\n  DISZ INFINITY\n".to_string(),
            format!("  STOP\n{}", surf(0.0, 10.0, "", 3.0)),
            surf(0.02, 5.0, g, out[0]),
            surf(-0.01, 20.0, "", out[1]),
            surf(-0.01, -20.0, m, first),
            surf(-0.01, -5.0, g, back[1]),
            surf(0.02, -8.0, "", back[0]),
            surf(0.0, 8.0, m, 9.0),
            surf(0.02, 5.0, g, 4.0),
            surf(-0.01, 20.0, "", 4.0),
            surf(-0.01, -20.0, m, last),
            surf(0.0, 0.0, "", 3.0),
        ];
        let mut txt = String::from(
            "VERS 140124 0 0\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 5.0\nGCAT SCHOTT\n\
             FTYP 0 0 1 1 0 0 0\nXFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5875618 1\nPWAV 1\n",
        );
        for (j, f) in faces.iter().enumerate() {
            txt += &format!("SURF {j}\n{f}");
        }
        let opt = lensbench_formats::zmx::LoadOptions {
            catalog_dirs: vec![format!("{ROOT}/tests/glass").into()],
            ..Default::default()
        };
        lensbench_formats::zmx::load_text_with(&txt, "twice.zmx".as_ref(), &opt).unwrap()
    };
    // 往路 / 復路 の半径（前の面、後ろの面）と、凹面鏡の 1 回目 / 2 回目
    for (out, back, first, last) in [
        ([6.0, 7.0], [11.0, 9.0], 8.0, 12.0),
        ([11.0, 9.0], [6.0, 7.0], 12.0, 8.0),
        ([6.0, 9.0], [11.0, 7.0], 12.0, 12.0),
    ] {
        let sc = scene::build(&system(out, back, first, last), &Options::default()).unwrap();
        let glass: Vec<_> = (sc.solids.iter())
            .filter(|s| s.kind == SolidKind::Glass)
            .collect();
        assert_eq!(glass.len(), 1);
        let sd = glass[0];
        assert_eq!([sd.front.surf, sd.back.surf], [2, 3]);
        assert_eq!(
            [sd.front.semi, sd.back.semi, sd.rim],
            [11.0, 9.0, 11.0],
            "{out:?} {back:?}"
        );
        let mirrors: Vec<_> = (sc.solids.iter())
            .filter(|s| s.kind == SolidKind::Mirror)
            .collect();
        assert_eq!(mirrors.len(), 2);
        let md = mirrors[0];
        assert_eq!(
            (md.front.surf, md.front.semi, md.back.semi, md.rim),
            (4, 12.0, 12.0, 12.0)
        );
        // 裏の平面は、広げた縁より後ろ
        let depth = |p: V3| dot(sub(p, md.front.frame.o), md.front.axis());
        let gap = depth(md.back.point(0.0, 0.0)) - depth(md.front.point(0.0, 12.0)).max(0.0);
        assert!((gap - 1.2).abs() < 1e-9, "{gap}");
        // 2D の断面・3D の網・STEP の立体
        let top = |pts: &[V3]| pts.iter().map(|p| p[1].abs()).fold(0.0, f64::max);
        assert!((top(&scene::solid_section(sd, 48)) - 11.0).abs() < 1e-9);
        assert!((top(&scene::solid_section(md, 48)) - 12.0).abs() < 1e-9);
        let ms = mesh::meshes(&sc, &Options3D::default(), None);
        for (name, r) in [(&sd.name, 11.0), (&md.name, 12.0)] {
            let m = ms.iter().find(|m| m.name == *name).unwrap();
            assert!((top(&m.pos) - r).abs() < 1e-9, "{name}");
            assert!(closed_volume(m) > 0.0);
        }
        let mut b = Vec::new();
        assert_eq!(
            step::write_step(&mut b, &sc, &Default::default())
                .unwrap()
                .solids,
            3
        );
        let t = String::from_utf8(b).unwrap();
        check_step(&t);
        for r in [11.0, 12.0] {
            let rim = format!(",{})", step::real(r));
            let side = |l: &str| l.contains("CYLINDRICAL_SURFACE") && l.contains(&rim);
            assert!(t.lines().any(side), "{rim}");
        }
    }
    // 往路と復路で開口が違っても、同じレンズは 1 つ。片道だけの開口ならその形、両方なら囲む形
    let none = Aperture::None;
    let (big, small) = (rect(6.0, 4.0, 0.0, 0.0), rect(5.0, 4.5, 0.0, 0.0));
    let round = rect(6.0, 6.0, 0.0, 0.0);
    let oval = ellipse(6.0, 4.0, 0.0, 0.0);
    let boxed = |h| scene::Outline::Rect(h);
    for (out, back, want) in [
        (big, big, boxed([6.0, 4.0])),
        (big, none, boxed([6.0, 4.0])),
        (none, big, boxed([6.0, 4.0])),
        (big, small, boxed([6.0, 4.5])),
        (small, big, boxed([6.0, 4.5])),
        (big, rect(5.0, 4.0, 1.0, 0.0), boxed([6.0, 4.0])),
        (oval, none, scene::Outline::Ellipse([6.0, 4.0])),
        // 種類が違えば大きい方
        (oval, round, boxed([6.0, 6.0])),
    ] {
        let mut s = system([7.0, 7.0], [7.0, 7.0], 9.0, 9.0);
        for (i, ap) in [(2, out), (3, out), (5, back), (6, back)] {
            s.edit_raw(|p| {
                p.surfaces[i].ap = ap;
                Ok(())
            })
            .unwrap();
        }
        // 3 回目の通過は往路と同じ
        for i in [8, 9] {
            s.edit_raw(|p| {
                p.surfaces[i].ap = out;
                Ok(())
            })
            .unwrap();
        }
        let sc = scene::build(&s, &Options::default()).unwrap();
        let glass: Vec<_> = (sc.solids.iter())
            .filter(|s| s.kind == SolidKind::Glass)
            .collect();
        assert_eq!(glass.len(), 1, "{out:?} {back:?}");
        for f in [&glass[0].front, &glass[0].back] {
            let (h, w) = (f.outline.half().unwrap(), want.half().unwrap());
            assert_eq!(
                std::mem::discriminant(&f.outline),
                std::mem::discriminant(&want),
                "{out:?} {back:?}"
            );
            assert!(
                (0..2).all(|i| (h[i] - w[i]).abs() < 1e-9),
                "{out:?} {back:?} {h:?}"
            );
        }
    }
    // 1 つの親の面の離れた所を切り出した往路と復路は、別の部品
    let mut s = system([7.0, 7.0], [7.0, 7.0], 9.0, 9.0);
    for (i, x) in [(2, 4.0), (3, 4.0), (5, -4.0), (6, -4.0), (8, 4.0), (9, 4.0)] {
        s.edit_raw(|p| {
            p.surfaces[i].ap = rect(2.0, 2.0, x, 0.0);
            Ok(())
        })
        .unwrap();
    }
    let sc = scene::build(&s, &Options::default()).unwrap();
    let glass = sc.solids.iter().filter(|s| s.kind == SolidKind::Glass);
    assert_eq!(glass.count(), 2);
}

/// 軸外放物面鏡は親の面の大きな円板でなく、切り出し（中心 off_axis・半径 semi の円）だけを描く。
/// 2D の断面・3D の網・STEP のどれも、切り出しの中心から半径（と厚さ）の中に収まる
#[test]
fn off_axis_mirror_is_drawn_as_its_cut_out() {
    // 90° の軸外放物面鏡: 反射焦点距離 50.8、親の焦点距離 25.4、軸外の距離 50.8、半径 12.7
    let (pfl, oad, semi) = (25.4, 50.8, 12.7);
    for off in [[0.0, oad], [oad, 0.0], [0.6 * oad, -0.8 * oad]] {
        let txt = format!(
            r#"{{"wavelengths": [{{"um": 0.55}}], "aperture": {{"type": "epd", "value": 10}}, "blocks": [
                {{"type": "stop"}}, {{"type": "air", "t": 20}},
                {{"type": "mirror", "off_axis": [{}, {}], "surface": {{"radius": {}, "conic": -1, "semi": {semi}}}}},
                {{"type": "air", "t": 50.8}}]}}"#,
            off[0],
            off[1],
            -2.0 * pfl
        );
        let p = lensbench_project::Project::from_json(&txt).unwrap();
        let env = lensbench_project::Env::for_file(
            format!("{ROOT}/examples/projects/x.json").as_ref(),
            &[],
            None,
        );
        let s = lensbench_project::expand(&p, &env, &Default::default())
            .unwrap()
            .system;
        let sc = scene::build(&s, &Options::default()).unwrap();
        let mirrors: Vec<_> = sc
            .solids
            .iter()
            .filter(|sd| sd.kind == SolidKind::Mirror)
            .collect();
        assert_eq!(mirrors.len(), 1, "{off:?}");
        let sd = mirrors[0];
        assert!((sd.rim - semi).abs() < 1e-9, "{off:?}: rim {}", sd.rim);
        assert_eq!(sd.front.off, off);
        // 描く円の中心は、主光線（軸上の視野の瞳の中心）が鏡に当たる点
        let center = sd.front.point(0.0, 0.0);
        let chief = sc.rays.iter().find(|r| r.px == 0.0 && r.py == 0.0).unwrap();
        let hit = chief
            .points
            .iter()
            .map(|&p| norm(sub(p, center)))
            .fold(f64::INFINITY, f64::min);
        assert!(hit < 1e-9, "{off:?}: {hit}");
        // 光線は鏡の向こうへはみ出して戻らない（切り出しの中心の座標ブレークの点を描かない）
        for r in &sc.rays {
            for w in r.points.windows(3) {
                let (u, v) = (sub(w[1], w[0]), sub(w[2], w[1]));
                let (nu, nv) = (norm(u), norm(v));
                assert!(
                    nu.min(nv) < 1e-9 || dot(u, v) > -0.5 * nu * nv,
                    "{off:?}: {:?}",
                    r.points
                );
            }
        }
        // 鏡の厚さは半径の 1/10 + 縁の矢高の差。網の点は中心から半径と厚さの中
        let (zlo, zhi) = sd.front.z_range();
        let reach = semi.hypot(zhi - zlo + semi / 10.0) + 1e-9;
        let far = |pts: &[V3]| {
            pts.iter()
                .map(|&p| norm(sub(p, center)))
                .fold(0.0, f64::max)
        };
        let ms = mesh::meshes(&sc, &Options3D::default(), None);
        let m = ms
            .iter()
            .find(|m| m.kind == mesh::MeshKind::Mirror)
            .unwrap();
        assert!(far(&m.pos) <= reach, "{off:?}: {} > {reach}", far(&m.pos));
        assert!(closed_volume(m) > 0.0, "{off:?}");
        // 体積は切り出しの円の面積 × 厚さの幅の中
        let area = std::f64::consts::PI * semi * semi;
        let v = closed_volume(m);
        assert!(
            v > area * semi / 10.0 * 0.95 && v < area * (zhi - zlo + semi / 10.0),
            "{off:?}: {v}"
        );
        // 2D の断面
        for sec in [
            scene::solid_section(sd, 64),
            scene::solid_section_xz(sd, 64),
        ] {
            assert!(far(&sec) <= reach, "{off:?}");
        }
        // STEP は B スプラインの立体 1 つ（面の点は切り出しの中）
        let mut b = Vec::new();
        let rep = step::write_step(&mut b, &sc, &Default::default()).unwrap();
        assert_eq!(rep.solids, 1);
        let t = String::from_utf8(b).unwrap();
        let k = check_step(&t);
        assert_eq!(k["MANIFOLD_SOLID_BREP"], 1);
        assert!(k.contains_key("B_SPLINE_SURFACE_WITH_KNOTS"), "{off:?}");
        // 場面の箱も切り出しの大きさ（親の円板なら軸外の距離 + 半径に広がる）
        let (lo, hi) = sc.bounds();
        let span = norm(sub(hi, lo));
        assert!(span < 20.0 + 50.8 + 4.0 * semi, "{off:?}: {span}");
    }
}

/// 前の空気 20・軸外の放物面か平面の鏡（鏡は `tilt` だけ傾ける）・後ろの空気・像面の系。`edit` で面の値を変える
fn mirror_system(
    curved: bool,
    edit: impl FnOnce(&mut Vec<lensbench_core::surface::Surface>),
) -> System {
    let radius = if curved { -120.0 } else { 0.0 };
    let txt = format!(
        r#"{{"wavelengths": [{{"um": 0.55}}], "aperture": {{"type": "epd", "value": 4}}, "blocks": [
            {{"type": "stop"}}, {{"type": "air", "t": 20}},
            {{"type": "mirror", "surface": {{"radius": {radius}, "conic": -1, "semi": 40}}, "tilt": [20, 0, 0]}},
            {{"type": "air", "t": 30}}]}}"#
    );
    let txt = if curved {
        txt
    } else {
        txt.replace("\"radius\": 0, \"conic\": -1, ", "")
    };
    let p = lensbench_project::Project::from_json(&txt).unwrap();
    let env = lensbench_project::Env::for_file(
        format!("{ROOT}/examples/projects/x.json").as_ref(),
        &[],
        None,
    );
    let mut s = lensbench_project::expand(&p, &env, &Default::default())
        .unwrap()
        .system;
    s.edit_raw(|rx| {
        edit(&mut rx.surfaces);
        Ok(())
    })
    .unwrap();
    s
}

/// 点の並びの、面の局所座標（切り出しの中心から）での |x|・|y| の最大
fn local_reach(f: &scene::Face, pts: &[V3]) -> [f64; 2] {
    let mut m = [0.0f64; 2];
    for &p in pts {
        let l = mtv(&f.frame.r, sub(p, f.frame.o));
        for i in 0..2 {
            m[i] = m[i].max((l[i] - f.off[i]).abs());
        }
    }
    m
}

/// 楕円・矩形の開口の鏡は、開口の形（偏心も）で描く。2D の 2 つの断面・3D の網・STEP・場面の箱のどれも、
/// 開口の x・y の半幅と一致する
#[test]
fn mirrors_are_drawn_in_the_shape_of_their_aperture() {
    let (hx, hy) = (15.0, 5.0);
    for curved in [false, true] {
        for (dx, dy) in [(0.0, 0.0), (3.0, 18.0)] {
            for rect in [false, true] {
                let ap = if rect {
                    Aperture::Rect { hx, hy, dx, dy }
                } else {
                    Aperture::Ellipse { hx, hy, dx, dy }
                };
                let at = format!("curved {curved}, {ap:?}");
                let s = mirror_system(curved, |v| {
                    v.iter_mut().find(|d| d.is_mirror()).unwrap().ap = ap;
                });
                let sc = scene::build(&s, &Options::default()).unwrap();
                let sd = &sc.solids[0];
                assert_eq!((sc.solids.len(), sd.kind), (1, SolidKind::Mirror), "{at}");
                assert_eq!(sd.front.off, [dx, dy], "{at}");
                let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{at}: {a} {b}");
                near(local_reach(&sd.front, &scene::solid_section(sd, 48))[1], hy);
                near(
                    local_reach(&sd.front, &scene::solid_section_xz(sd, 48))[0],
                    hx,
                );
                let ms = mesh::meshes(&sc, &Options3D::default(), None);
                let m = ms
                    .iter()
                    .find(|m| m.kind == mesh::MeshKind::Mirror)
                    .unwrap();
                let [x, y] = local_reach(&sd.front, &m.pos);
                near(x, hx);
                near(y, hy);
                // 面積 × 厚さの幅
                let area = if rect { 4.0 } else { std::f64::consts::PI } * hx * hy;
                let (zlo, zhi) = sd.front.z_range();
                let th = sd.rim / 10.0;
                let v = closed_volume(m);
                let top = area * (zhi - zlo + th) * (1.0 + 1e-9);
                assert!(v > area * th * 0.99 && v < top, "{at}: {v}");
                // 矩形の角は網の点にある
                if rect {
                    let c = sd.front.to_global([dx + hx, dy + hy, 0.0]);
                    let ax = sd.front.axis();
                    let d = (m.pos.iter())
                        .map(|&p| norm(cross(sub(p, c), ax)))
                        .fold(f64::INFINITY, f64::min);
                    assert!(d < 1e-9, "{at}: {d}");
                }
                // 場面の箱は網の点を囲む
                let (lo, hi) = sc.bounds();
                for p in &m.pos {
                    assert!(
                        (0..3).all(|i| p[i] > lo[i] - 1e-3 && p[i] < hi[i] + 1e-3),
                        "{at}"
                    );
                }
                let mut b = Vec::new();
                step::write_step(&mut b, &sc, &Default::default()).unwrap();
                let k = check_step(&String::from_utf8(b).unwrap());
                assert_eq!(k["MANIFOLD_SOLID_BREP"], 1, "{at}");
                if rect {
                    // 面 6 枚・辺 12 本・頂点 8 つ
                    let n = ["ADVANCED_FACE", "EDGE_CURVE", "VERTEX_POINT"].map(|q| k[q]);
                    assert_eq!(n, [6, 12, 8], "{at}");
                    assert_eq!(k["PLANE"], if curved { 5 } else { 6 }, "{at}");
                }
            }
        }
    }
}

/// 半球を超える矩形の開口は、サグの決まる大きさまで縮めて描く（値の無い点を作らない）
#[test]
fn an_aperture_past_the_hemisphere_is_drawn_as_far_as_the_surface_goes() {
    let s = mirror_system(true, |v| {
        let d = v.iter_mut().find(|d| d.is_mirror()).unwrap();
        (d.k, d.c) = (0.0, -1.0 / 30.0);
        d.ap = Aperture::Rect {
            hx: 40.0,
            hy: 10.0,
            dx: 0.0,
            dy: 5.0,
        };
    });
    let sc = scene::build(&s, &Options::default()).unwrap();
    let f = &sc.solids[0].front;
    let ms = mesh::meshes(&sc, &Options3D::default(), None);
    let m = ms
        .iter()
        .find(|m| m.kind == mesh::MeshKind::Mirror)
        .unwrap();
    assert!(m.pos.iter().flatten().all(|v| v.is_finite()));
    let far = (m.pos.iter())
        .map(|&p| mtv(&f.frame.r, sub(p, f.frame.o)))
        .map(|l| l[0].hypot(l[1]))
        .fold(0.0, f64::max);
    assert!(far <= 30.0 && far > 29.0, "{far}");
}

/// サグの決まらない所へ出る開口を縮めた後に、値の無い点が残らない: x の限界が y のサグで狭くなるトロイダル面の矩形と、
/// 縁のいちばん遠い所が標本の点の間にある楕円（網の分割の数を変えて）
#[test]
fn a_shrunk_aperture_has_no_undefined_points() {
    use lensbench_core::form::Form;
    type Edit = fn(&mut lensbench_core::surface::Surface);
    let toroid: Edit = |d| {
        d.form = Form::Toroidal {
            cx: 1.0 / 40.0,
            asph: vec![],
        };
        (d.c, d.k) = (0.04, 0.0);
        d.ap = Aperture::Rect {
            hx: 13.69,
            hy: 18.28,
            dx: -7.77,
            dy: 6.71,
        };
    };
    let waist: Edit = |d| {
        d.form = Form::Toroidal {
            cx: -1.0 / 30.0,
            asph: vec![],
        };
        (d.c, d.k) = (0.03, 0.0);
        d.ap = Aperture::Rect {
            hx: 25.0,
            hy: 30.0,
            dx: 12.0,
            dy: 9.0,
        };
    };
    let ellipse: Edit = |d| {
        (d.c, d.k) = (-0.05, 0.4);
        d.ap = Aperture::Ellipse {
            hx: 14.16,
            hy: 36.0,
            dx: -8.88,
            dy: 0.05,
        };
    };
    for (name, edit) in [("toroid", toroid), ("waist", waist), ("ellipse", ellipse)] {
        let s = mirror_system(true, |v| {
            edit(v.iter_mut().find(|d| d.is_mirror()).unwrap())
        });
        let sc = scene::build(&s, &Options::default()).unwrap();
        let sd = sc
            .solids
            .iter()
            .find(|s| s.kind == SolidKind::Mirror)
            .expect(name);
        assert!(sd.rim > 5.0, "{name}: {}", sd.rim);
        for segments in [24, 48, 50, 64, 72, 97, 360] {
            let o = Options3D {
                segments,
                ..Default::default()
            };
            let ms = mesh::meshes(&sc, &o, None);
            let m = ms
                .iter()
                .find(|m| m.kind == mesh::MeshKind::Mirror)
                .unwrap();
            assert!(
                m.pos.iter().chain(&m.nrm).flatten().all(|v| v.is_finite()),
                "{name} {segments}"
            );
            assert!(closed_volume(m) > 0.0, "{name} {segments}");
        }
        let mut b = Vec::new();
        step::write_step(&mut b, &sc, &Default::default()).unwrap();
        let t = String::from_utf8(b).unwrap();
        check_step(&t);
        assert!(!t.contains("NaN") && !t.contains("inf"), "{name}");
    }
}

/// 中心厚 4 のガラス 1 枚の系。前の面は半径 1 / c の円柱面（y だけに曲がる）で、`turn` [dx, ay, az] だけ中で動かした平面が続く
fn cylinder_system(c: f64, turn: [f64; 3], front: Aperture, back: Aperture) -> System {
    let [dx, ay, az] = turn;
    let txt = format!(
        "{TOR_HEAD}SURF 1\n  STOP\n  TYPE TOROIDAL\n  CURV {c}\n  PARM 1 0\n{TOR_X}  DISZ 4\n  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n  DIAM 13 1 0 0 1 \"\"\n\
SURF 2\n  TYPE COORDBRK\n  PARM 1 {dx}\n  PARM 4 {ay}\n  PARM 5 {az}\n  DISZ 0\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 30\n  DIAM 13 1 0 0 1 \"\"\n\
SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    );
    let raw = lensbench_formats::zmx::parse_text(&txt).unwrap();
    let mut s = lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap();
    s.edit_raw(|rx| {
        (rx.surfaces[1].ap, rx.surfaces[3].ap) = (front, back);
        Ok(())
    })
    .unwrap();
    s
}

/// 平面の鏡 2 枚（z = 20 と z = 0）の間を往復して、z = 20 の鏡に 2 回当たる系。1 回目と 2 回目の開口が a・b
fn twice_mirror(a: Aperture, b: Aperture) -> System {
    let m = "  GLAS MIRROR 0 0 1.5 60\n";
    let mut txt = String::from(
        "VERS 140124 0 0\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 5.0\nGCAT SCHOTT\n\
         FTYP 0 0 1 1 0 0 0\nXFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5875618 1\nPWAV 1\n",
    );
    for (j, (t, semi, glass)) in [
        ("INFINITY", 3.0, ""),
        ("20", 3.0, "  STOP\n"),
        ("-20", 15.0, m),
        ("20", 15.0, m),
        ("-20", 15.0, m),
        ("0", 3.0, ""),
    ]
    .iter()
    .enumerate()
    {
        txt += &format!(
            "SURF {j}\n{glass}  TYPE STANDARD\n  CURV 0\n  DISZ {t}\n  DIAM {semi} 1 0 0 1\n"
        );
    }
    let mut s = lensbench_formats::zmx::load_text_with(&txt, "m.zmx".as_ref(), &Default::default())
        .unwrap();
    s.edit_raw(|rx| {
        (rx.surfaces[2].ap, rx.surfaces[4].ap) = (a, b);
        Ok(())
    })
    .unwrap();
    s
}

fn rect(hx: f64, hy: f64, dx: f64, dy: f64) -> Aperture {
    Aperture::Rect { hx, hy, dx, dy }
}

fn ellipse(hx: f64, hy: f64, dx: f64, dy: f64) -> Aperture {
    Aperture::Ellipse { hx, hy, dx, dy }
}

/// 2 面とも楕円・矩形の開口の玉は、開口の形で描く。辺の向きがそろった 2 面は両方の開口を囲む 1 つの柱、
/// 傾けた・回した面は面ごとの開口の形で、2D の 2 つの断面・3D の網・場面の箱が同じ大きさになる
#[test]
fn lenses_are_drawn_in_the_shape_of_their_aperture() {
    type Half = ([f64; 2], [f64; 2]);
    let same = |h: [f64; 2]| -> Half { (h, h) };
    // 中の面の動き、前後の開口、描く前後の面の半幅（面ごとの局所座標）・前の面の中心
    let cases = [
        (
            [0.0; 3],
            rect(10.0, 5.0, 0.0, 0.0),
            rect(10.0, 5.0, 0.0, 0.0),
            same([10.0, 5.0]),
            [0.0; 2],
        ),
        (
            [0.0; 3],
            ellipse(10.0, 5.0, 0.0, 0.0),
            ellipse(9.0, 6.0, 0.0, 0.0),
            same([10.0, 6.0]),
            [0.0; 2],
        ),
        (
            [0.0; 3],
            rect(6.0, 5.0, 1.0, 2.0),
            rect(6.0, 4.0, 1.0, 2.5),
            same([6.0, 5.0]),
            [1.0, 2.0],
        ),
        // 後ろの面の x・y が入れ替わる
        (
            [0.0, 0.0, 90.0],
            rect(10.0, 5.0, 0.0, 0.0),
            rect(5.0, 9.0, 0.0, 0.0),
            ([10.0, 5.0], [5.0, 10.0]),
            [0.0; 2],
        ),
        // 後ろの面が x に 1 だけずれている: 両方を囲む
        (
            [1.0, 0.0, 0.0],
            rect(8.0, 5.0, 0.0, 0.0),
            rect(8.0, 5.0, 0.0, 0.0),
            same([8.5, 5.0]),
            [0.5, 0.0],
        ),
        // 傾けた・回した面は、それぞれの開口のまま
        (
            [0.0, 5.0, 0.0],
            rect(10.0, 5.0, 0.0, 0.0),
            rect(9.0, 4.0, 0.0, 0.0),
            ([10.0, 5.0], [9.0, 4.0]),
            [0.0; 2],
        ),
        (
            [0.0, 0.0, 20.0],
            ellipse(10.0, 5.0, 0.0, 0.0),
            ellipse(9.0, 4.0, 0.0, 0.0),
            ([10.0, 5.0], [9.0, 4.0]),
            [0.0; 2],
        ),
    ];
    for (turn, a, b, (ha, hb), off) in cases {
        let at = format!("{turn:?} {a:?} {b:?}");
        let sc = scene::build(&cylinder_system(0.05, turn, a, b), &Options::default()).unwrap();
        assert_eq!(sc.solids.len(), 1, "{at}");
        let sd = &sc.solids[0];
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{at}: {a} {b}");
        near(sd.front.off[0], off[0]);
        near(sd.front.off[1], off[1]);
        for (f, h) in [(&sd.front, ha), (&sd.back, hb)] {
            let got = f.outline.half().expect(&at);
            near(got[0], h[0]);
            near(got[1], h[1]);
        }
        // 断面の点の並びは、前の面 49 点と後ろの面 49 点
        let (yz, xz) = (
            scene::solid_section(sd, 48),
            scene::solid_section_xz(sd, 48),
        );
        near(local_reach(&sd.front, &yz[..49])[1], ha[1]);
        near(local_reach(&sd.front, &xz[..49])[0], ha[0]);
        assert!(simple_polygon(&yz) && simple_polygon(&xz), "{at}");
        let ms = mesh::meshes(&sc, &Options3D::default(), None);
        let m = ms.iter().find(|m| m.kind == mesh::MeshKind::Glass).unwrap();
        assert!(closed_volume(m) > 0.0, "{at}");
        // 辺の向きのそろった柱は、どの点も前の面の開口の中
        if turn[1] == 0.0 && turn[2] % 90.0 == 0.0 {
            let [x, y] = local_reach(&sd.front, &m.pos);
            near(x, ha[0]);
            near(y, ha[1]);
        }
        let (lo, hi) = sc.bounds();
        for p in &m.pos {
            assert!(
                (0..3).all(|i| p[i] > lo[i] - 1e-3 && p[i] < hi[i] + 1e-3),
                "{at}"
            );
        }
        let mut w = Vec::new();
        step::write_step(&mut w, &sc, &Default::default()).unwrap();
        let k = check_step(&String::from_utf8(w).unwrap());
        assert_eq!(k["MANIFOLD_SOLID_BREP"], 1, "{at}");
        if matches!(a, Aperture::Rect { .. }) {
            let n = ["ADVANCED_FACE", "EDGE_CURVE", "VERTEX_POINT"].map(|q| k[q]);
            assert_eq!(n, [6, 12, 8], "{at}");
        }
    }
}

/// 前後の矩形の開口が互いに大きく回った玉の側面はねじれる。3D の網は閉じて全部外を向き、体積は線織面の側面の値
/// （STEP の立体と同じもの）になる
#[test]
fn a_strongly_twisted_side_faces_outward() {
    let h = 6.0;
    for deg in [-44.0f64, 20.0, 30.0, 44.0] {
        let q = rect(h, h, 0.0, 0.0);
        let sys = cylinder_system(0.0, [0.0, 0.0, deg], q, q);
        let sc = scene::build(&sys, &Options::default()).unwrap();
        let sd = &sc.solids[0];
        let t = norm(sub(sd.back.frame.o, sd.front.frame.o));
        // 高さ u の断面は、角を (1 - u) : u で混ぜた正方形。面積は 4h²·((1-u)² + u² + 2u(1-u)·cos θ)
        let want = 4.0 * h * h * t * (2.0 + deg.to_radians().cos()) / 3.0;
        for (segments, tol) in [(64, 0.02), (256, 0.005)] {
            let o = Options3D {
                segments,
                ..Default::default()
            };
            let ms = mesh::meshes(&sc, &o, None);
            let m = ms.iter().find(|m| m.kind == mesh::MeshKind::Glass).unwrap();
            let v = closed_volume(m);
            assert!((v / want - 1.0).abs() < tol, "{deg} {segments}: {v} {want}");
            // 三角形の表と、頂点の法線の向きが合う
            for t in &m.tris {
                let [a, b, c] = t.map(|i| m.pos[i as usize]);
                let g = cross(sub(b, a), sub(c, a));
                for &i in t {
                    assert!(dot(g, m.nrm[i as usize]) > 0.0, "{deg} {segments}");
                }
            }
        }
    }
    // 前の面が曲がっていて縁の薄い玉: 側面の三角形が、前の面の外向きとは反対へ傾く
    for (c, deg, hx, back) in [
        (0.06, 20.0, 5.0, [5.0, 10.0]),
        (0.06, 30.0, 10.0, [5.0, 10.0]),
        (-0.05, -44.0, 5.0, [10.0, 5.0]),
        (-0.05, 45.0, 10.0, [10.0, 5.0]),
    ] {
        let (a, b) = (rect(hx, 10.0, 0.0, 0.0), rect(back[0], back[1], 0.0, 0.0));
        let sys = cylinder_system(c, [0.0, 0.0, deg], a, b);
        let sc = scene::build(&sys, &Options::default()).unwrap();
        let v = [64, 256].map(|segments| {
            let o = Options3D {
                segments,
                rings: segments / 4,
                ..Default::default()
            };
            closed_volume(&mesh::meshes(&sc, &o, None)[0])
        });
        assert!(v[1] > 0.0, "{c} {deg}");
        assert!((v[0] / v[1] - 1.0).abs() < 0.03, "{c} {deg}: {v:?}");
    }
}

/// 同じ鏡に 2 回当たり、開口が回ごとに違うとき、1 つだけ描く。1 つの親の面に並べた別の鏡は 2 つのまま
#[test]
fn a_mirror_hit_twice_with_two_apertures_is_drawn_once() {
    let round = |max: f64, min: f64, dy: f64| Aperture::Circular {
        min,
        max,
        dx: 0.0,
        dy,
        hdx: 0.0,
        hdy: 0.0,
    };
    // 1 回目と 2 回目の開口、描く鏡の (中心, 形, 穴)
    let shape = |o: scene::Outline| o.half();
    let (r1, r2) = (rect(10.0, 4.0, 0.0, 0.0), rect(8.0, 6.0, 0.0, 0.0));
    let cases = [
        (r1, r2, vec![([0.0; 2], Some([10.0, 6.0]), false)]),
        (
            r1,
            Aperture::None,
            vec![([0.0; 2], Some([10.0, 4.0]), false)],
        ),
        (
            Aperture::None,
            r1,
            vec![([0.0; 2], Some([10.0, 4.0]), false)],
        ),
        // 穴のある鏡は、穴のある円のまま
        (round(12.0, 2.0, 0.0), r1, vec![([0.0; 2], None, true)]),
        (r1, round(12.0, 2.0, 0.0), vec![([0.0; 2], None, true)]),
        // 片方の回だけ偏心した開口: 中心を含めばその形、含まなければ別の所に当たるので 2 つ
        (
            Aperture::None,
            round(12.0, 0.0, 5.0),
            vec![([0.0, 5.0], None, false)],
        ),
        (
            Aperture::None,
            round(4.0, 0.0, -10.0),
            vec![([0.0; 2], None, false), ([0.0, -10.0], None, false)],
        ),
        // 並べた 2 つの鏡
        (
            round(4.0, 0.0, 10.0),
            round(4.0, 0.0, -10.0),
            vec![([0.0, 10.0], None, false), ([0.0, -10.0], None, false)],
        ),
    ];
    for (a, b, want) in cases {
        let s = twice_mirror(a, b);
        let sc = scene::build(&s, &Options::default()).unwrap();
        let got: Vec<_> = (sc.solids.iter())
            .filter(|d| d.kind == SolidKind::Mirror && d.front.frame.o[2].abs() > 15.0)
            .map(|d| (d.front.off, shape(d.front.outline), d.hole.is_some()))
            .collect();
        assert_eq!(got, want, "{a:?} {b:?}");
        for m in mesh::meshes(&sc, &Options3D::default(), None) {
            if m.kind == mesh::MeshKind::Mirror {
                assert!(closed_volume(&m) > 0.0, "{a:?} {b:?}");
            }
        }
    }
}

/// 凹面鏡の上下に 1 回ずつ当たる Offner は、片方の回だけに偏心した開口があっても、光線の当たる所に鏡がある
#[test]
fn an_offner_mirror_is_drawn_where_both_passes_hit() {
    let m = "  GLAS MIRROR 0 0 1.5 60\n";
    let stop = format!("  STOP\n{m}");
    let cut = |dy: f64| Aperture::Circular {
        min: 0.0,
        max: 12.0,
        dx: 0.0,
        dy,
        hdx: 0.0,
        hdy: 0.0,
    };
    let none = Aperture::None;
    for (a, b, count) in [
        (none, none, 1),
        (none, cut(-20.0), 2),
        (cut(20.0), none, 2),
        (none, rect(12.0, 12.0, 0.0, -20.0), 2),
        (cut(20.0), cut(-20.0), 2),
    ] {
        let mut txt = String::from(
            "VERS 140124 0 0\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nFLOA\nGCAT SCHOTT\n\
             FTYP 1 0 1 1 0 0 0\nXFLN 0\nYFLN 20\nFWGN 1\nWAVM 1 0.5875618 1\nPWAV 1\n",
        );
        for (j, (c, t, semi, g)) in [
            (0.0, 100, 25.0, ""),
            (-0.01, -50, 40.0, m),
            (-0.02, 50, 8.0, stop.as_str()),
            (-0.01, -100, 40.0, m),
            (0.0, 0, 25.0, ""),
        ]
        .into_iter()
        .enumerate()
        {
            txt += &format!(
                "SURF {j}\n{g}  TYPE STANDARD\n  CURV {c}\n  DISZ {t}\n  DIAM {semi} 1 0 0 1\n"
            );
        }
        let mut s =
            lensbench_formats::zmx::load_text_with(&txt, "o.zmx".as_ref(), &Default::default())
                .unwrap();
        s.edit_raw(|rx| {
            (rx.surfaces[1].ap, rx.surfaces[3].ap) = (a, b);
            Ok(())
        })
        .unwrap();
        let sc = scene::build(&s, &Options::default()).unwrap();
        let concave: Vec<_> = (sc.solids.iter())
            .filter(|d| d.front.surf != 2)
            .map(|d| &d.front)
            .collect();
        assert_eq!(concave.len(), count, "{a:?} {b:?}");
        // 面 1・3 で折れる点は、どれかの鏡の描く範囲にある（像面まで届く光線で）
        let through: Vec<_> = sc.rays.iter().filter(|r| r.points.len() == 5).collect();
        assert!(!through.is_empty(), "{a:?} {b:?}");
        for r in through {
            for p in [r.points[1], r.points[3]] {
                let on = concave.iter().any(|f| {
                    let q = mtv(&f.frame.r, sub(p, f.frame.o));
                    let d = [(q[0] - f.off[0]).abs(), (q[1] - f.off[1]).abs()];
                    match f.outline.half() {
                        Some(h) => d[0] <= h[0] && d[1] <= h[1],
                        None => d[0].hypot(d[1]) <= f.semi,
                    }
                });
                assert!(on, "{a:?} {b:?}: {p:?}");
            }
        }
    }
}

/// 外形の決まらない玉は円のまま: 片方の面だけの開口、種類の違う開口、角で縁の厚みが無くなる開口
#[test]
fn lenses_without_one_shape_stay_round() {
    let q = rect(10.0, 5.0, 0.0, 0.0);
    for (c, a, b) in [
        (0.05, q, Aperture::None),
        (0.05, Aperture::None, q),
        (0.05, q, ellipse(10.0, 5.0, 0.0, 0.0)),
        // y = 12 のサグは 4 を超える
        (0.06, rect(5.0, 12.0, 0.0, 0.0), rect(5.0, 12.0, 0.0, 0.0)),
    ] {
        let sc = scene::build(&cylinder_system(c, [0.0; 3], a, b), &Options::default()).unwrap();
        let sd = &sc.solids[0];
        let round = [&sd.front, &sd.back].map(|f| f.outline == scene::Outline::Circle);
        assert_eq!((round, sd.rim), ([true; 2], 13.0), "{a:?} {b:?}");
    }
}

/// 広げるとサグの決まらない所へ出る面は、広げずに面ごとの開口の形で描く
#[test]
fn a_strong_cylinder_is_not_widened_past_its_radius() {
    let (a, b) = (rect(10.0, 2.9, 0.0, 0.0), rect(10.0, 3.5, 0.0, 0.0));
    let sc = scene::build(
        &cylinder_system(1.0 / 3.0, [0.0; 3], a, b),
        &Options::default(),
    )
    .unwrap();
    let sd = &sc.solids[0];
    let half = [&sd.front, &sd.back].map(|f| f.outline.half().unwrap());
    assert_eq!(half, [[10.0, 2.9], [10.0, 3.5]]);
    let ms = mesh::meshes(&sc, &Options3D::default(), None);
    assert!(closed_volume(&ms[0]) > 0.0);
}

/// 物体面・像面も、偏心した円・楕円・矩形の開口の形で描く
#[test]
fn object_and_image_are_drawn_in_the_shape_of_their_aperture() {
    let circular = Aperture::Circular {
        min: 0.0,
        max: 4.0,
        dx: 1.0,
        dy: 9.0,
        hdx: 0.0,
        hdy: 0.0,
    };
    for (ap, off, half) in [
        (circular, [1.0, 9.0], [4.0, 4.0]),
        (
            Aperture::Ellipse {
                hx: 7.0,
                hy: 2.0,
                dx: 0.0,
                dy: 6.0,
            },
            [0.0, 6.0],
            [7.0, 2.0],
        ),
        (
            Aperture::Rect {
                hx: 7.0,
                hy: 2.0,
                dx: 0.0,
                dy: 6.0,
            },
            [0.0, 6.0],
            [7.0, 2.0],
        ),
        (
            Aperture::Rect {
                hx: 7.0,
                hy: 2.0,
                dx: 0.0,
                dy: 0.0,
            },
            [0.0, 0.0],
            [7.0, 2.0],
        ),
    ] {
        let s = mirror_system(true, |v| {
            v[0].t = 50.0;
            v[0].ap = ap;
            v.last_mut().unwrap().ap = ap;
        });
        let opt = Options {
            first: Some(0),
            ..Default::default()
        };
        let sc = scene::build(&s, &opt).unwrap();
        let ms = mesh::meshes(&sc, &Options3D::default(), None);
        for (kind, name) in [
            (scene::PlateKind::Object, "OBJ"),
            (scene::PlateKind::Image, "IMA"),
        ] {
            let p = sc.plates.iter().find(|p| p.kind == kind).expect(name);
            assert_eq!(p.face.off, off, "{name} {ap:?}");
            let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{name} {ap:?}: {a} {b}");
            near(local_reach(&p.face, &p.section(false, 48))[1], half[1]);
            near(local_reach(&p.face, &p.section(true, 48))[0], half[0]);
            let m = ms.iter().find(|m| m.name == name).unwrap();
            let [x, y] = local_reach(&p.face, &m.pos);
            near(x, half[0]);
            near(y, half[1]);
        }
        let mut b = Vec::new();
        step::write_step(&mut b, &sc, &Default::default()).unwrap();
        check_step(&String::from_utf8(b).unwrap());
    }
}

/// 2 面が同じ偏心した円の開口の玉は、切り出しの円柱で描き、外径に親の頂点からの機械半径を混ぜない
#[test]
fn off_axis_lens_cut_out_ignores_the_parent_mech_semi() {
    let txt = r#"{"wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4}, "blocks": [
        {"type": "stop"}, {"type": "air", "t": 10},
        {"type": "lens", "id": "L", "source": {"surfaces": [
            {"radius": 60, "t": 4, "medium": "N-BK7", "semi": 20, "aperture": {"type": "circular", "max": 5, "dy": 8}},
            {"radius": -60, "semi": 20, "aperture": {"type": "circular", "max": 5, "dy": 8}}]}},
        {"type": "air", "t": 40}]}"#;
    let p = lensbench_project::Project::from_json(txt).unwrap();
    let env = lensbench_project::Env::for_file(
        format!("{ROOT}/examples/projects/x.json").as_ref(),
        &[format!("{ROOT}/tests/glass").into()],
        None,
    );
    let mut s = lensbench_project::expand(&p, &env, &Default::default())
        .unwrap()
        .system;
    s.edit_raw(|rx| {
        for d in rx.surfaces.iter_mut() {
            if !d.mat.is_air() {
                d.mech_semi = Some(25.0);
            }
        }
        Ok(())
    })
    .unwrap();
    assert!(s.fixed_mech(3) >= 25.0 || s.fixed_mech(2) >= 25.0);
    let sc = scene::build(&s, &Options::default()).unwrap();
    let glass: Vec<_> = sc
        .solids
        .iter()
        .filter(|sd| sd.kind == SolidKind::Glass)
        .collect();
    assert_eq!(glass.len(), 1);
    let sd = glass[0];
    assert!((sd.rim - 5.0).abs() < 1e-9, "rim {}", sd.rim);
    assert_eq!(sd.front.off, [0.0, 8.0]);
    let c = sd.front.point(0.0, 0.0);
    let ms = mesh::meshes(&sc, &Options3D::default(), None);
    let m = ms.iter().find(|m| m.kind == mesh::MeshKind::Glass).unwrap();
    let far = m.pos.iter().map(|&p| norm(sub(p, c))).fold(0.0, f64::max);
    assert!(far < 5.0f64.hypot(5.0), "{far}");
    assert!(closed_volume(m) > 0.0);
    let mut b = Vec::new();
    let rep = step::write_step(&mut b, &sc, &Default::default()).unwrap();
    assert_eq!(rep.solids, 1);
    check_step(&String::from_utf8(b).unwrap());
}

/// 穴あきの鏡（円形の開口の min、中心をずらした穴）は、断面を穴で 2 つに分け、面の網に穴を開けて描く
#[test]
fn holed_mirror_is_drawn_with_its_hole() {
    let s = project_with("P3_fold", |t| {
        t.replacen(
            "\"semi\": 10\n",
            "\"semi\": 10, \"aperture\": {\"type\": \"circular\", \"min\": 1.5, \"max\": 10, \"hole_dy\": 7}\n",
            1,
        )
    });
    let sc = scene::build(&s, &Options::default()).unwrap();
    let m: Vec<_> = sc
        .solids
        .iter()
        .filter(|x| x.material == "MIRROR")
        .collect();
    assert_eq!(m.len(), 1);
    let (c, rh) = m[0].hole.unwrap();
    assert!(c[0].abs() < 1e-12 && (c[1] - 7.0).abs() < 1e-12, "{c:?}");
    assert_eq!(rh, 1.5);
    // 穴の中心を通る YZ の断面は 2 つ、穴を通らない XZ の断面は 1 つ
    assert_eq!(scene::solid_sections(m[0], 48, false).len(), 2);
    assert_eq!(scene::solid_sections(m[0], 48, true).len(), 1);
    // 網の三角形は穴の中に無い（前の面の局所座標で重心を見る）
    let ms = mesh::meshes(&sc, &Options3D::default(), None);
    let mm = ms.iter().find(|x| x.name == m[0].name).unwrap();
    let f = &m[0].front;
    let inside = mm.tris.iter().filter(|t| {
        let g = t.iter().fold([0.0; 3], |a, &i| {
            let p = mm.pos[i as usize];
            [a[0] + p[0] / 3.0, a[1] + p[1] / 3.0, a[2] + p[2] / 3.0]
        });
        let l = mtv(&f.frame.r, sub(g, f.frame.o));
        let (dx, dy) = (l[0] - f.off[0] - c[0], l[1] - f.off[1] - c[1]);
        (dx * dx + dy * dy).sqrt() < rh * 0.9
    });
    assert_eq!(inside.count(), 0);
}

/// 穴あきの鏡の STEP: 平面・球面の鏡は前後の面に穴の縁の内側の輪郭、穴の壁の面が 1 つ増える。
/// 回転面（円錐・非球面）の鏡は継ぎ目が穴を通るので穴を開けない（中心の穴でも、元と同じ形）。
/// 立体の妥当性（BRepCheck）と体積は OpenCASCADE で別に確かめた（2026-12-19、平面・球面は穴の体積だけ減る）
#[test]
fn holed_mirror_step_has_the_hole() {
    for (shape, cut) in [
        ("", true),
        ("\"radius\": -200, ", true),
        ("\"radius\": -200, \"conic\": -1, ", false),
    ] {
        let mk = |hole: bool| {
            project_with("P3_fold", |t| {
                let ap = if hole {
                    "\"aperture\": {\"type\": \"circular\", \"min\": 1.5, \"max\": 10, \"hole_dy\": 7}"
                } else {
                    "\"aperture\": {\"type\": \"circular\", \"max\": 10}"
                };
                t.replacen("\"semi\": 10\n", &format!("{shape}\"semi\": 10, {ap}\n"), 1)
            })
        };
        let step_of = |s: &System| {
            let sc = scene::build(s, &Options::default()).unwrap();
            let mut b = Vec::new();
            step::write_step(&mut b, &sc, &Default::default()).unwrap();
            String::from_utf8(b).unwrap()
        };
        let (plain, holed) = (step_of(&mk(false)), step_of(&mk(true)));
        let (a, b) = (check_step(&plain), check_step(&holed));
        let n = usize::from(cut);
        // 前後の面の内側の輪郭 2 つと、穴の壁の面（外と内の輪郭）
        assert_eq!(b["ADVANCED_FACE"], a["ADVANCED_FACE"] + n, "{shape}");
        assert_eq!(
            b.get("FACE_BOUND").copied().unwrap_or(0),
            a.get("FACE_BOUND").copied().unwrap_or(0) + 3 * n,
            "{shape}"
        );
        assert_eq!(b["MANIFOLD_SOLID_BREP"], a["MANIFOLD_SOLID_BREP"]);
    }
}

/// 六角柱の BS は 2 つの半分の立体（閉じていて、合わせた体積は六角柱）で、透過・反射のどちらの光路でも同じ
#[test]
fn hex_splitter_is_two_closed_halves() {
    let txt = r#"{"glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}], "primary": 1,
      "aperture": {"type": "epd", "value": 4}, "fields": {"type": "angle", "points": [[0, 0]]},
      "blocks": [{"type": "stop", "semi": 2}, {"type": "air", "t": 10},
        {"type": "splitter", "id": "BS", "form": "hex", "size": 10, "glass": "N-BK7", "angle": [56.25, 0]},
        {"type": "air", "t": 30}]}"#;
    let (a, l) = (10.0f64, 10.0 * 56.25f64.to_radians().tan());
    let d = 67.5f64.to_radians();
    // 六角形の面積: A・B の面の間の長方形 a·l と、その上下の三角形（底辺 l、高さ a·cos δ）2 つ
    let hexagon = a * l * (1.0 + d.cos());
    for path in ["T", "R"] {
        let q = lensbench_project::Project::from_json(txt).unwrap();
        let s = lensbench_project::expand(
            &q,
            &lensbench_project::Env::for_file(
                format!("{ROOT}/examples/projects/x.json").as_ref(),
                &[format!("{ROOT}/tests/glass").into()],
                None,
            ),
            &lensbench_project::ExpandOpts {
                path: Some(path),
                ..Default::default()
            },
        )
        .unwrap()
        .system;
        // 重ねる（構成が 1 つでも同じ立体をまとめる）と半分が消えていた
        let sc = scene::overlay(
            vec![(
                String::new(),
                scene::build(&s, &Options::default()).unwrap(),
            )],
            [0.0; 3],
        )
        .unwrap();
        let names: Vec<&str> = sc.solids.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["BS a", "BS b"], "{path}");
        let v: f64 = mesh::meshes(&sc, &Options3D::default(), None)
            .iter()
            .filter(|m| m.kind == mesh::MeshKind::Glass)
            .map(closed_volume)
            .sum();
        assert!(
            (v / (hexagon * a) - 1.0).abs() < 1e-9,
            "{path} {v} {}",
            hexagon * a
        );
    }
}

/// 重ねても、同じ面に置いた別の立体（中空のコーナーキューブの 3 枚の鏡）は 1 つにまとめない
#[test]
fn overlay_keeps_pieces_on_one_face() {
    let txt = r#"{"glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}], "primary": 1,
      "aperture": {"type": "epd", "value": 4}, "fields": {"type": "angle", "points": [[0, 0]]},
      "blocks": [{"type": "stop", "semi": 2}, {"type": "air", "t": 10},
        {"type": "prism", "id": "P1", "kind": "corner_cube", "size": 15.2}, {"type": "air", "t": 30}]}"#;
    let q = lensbench_project::Project::from_json(txt).unwrap();
    let s = lensbench_project::expand(
        &q,
        &lensbench_project::Env::for_file(
            format!("{ROOT}/examples/projects/x.json").as_ref(),
            &[format!("{ROOT}/tests/glass").into()],
            None,
        ),
        &lensbench_project::ExpandOpts::default(),
    )
    .unwrap()
    .system;
    let one = scene::build(&s, &Options::default()).unwrap();
    let sc = scene::overlay(vec![(String::new(), one)], [0.0; 3]).unwrap();
    let names: Vec<&str> = sc.solids.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, ["P1 a", "P1 b", "P1 c"]);
}

/// PNG の注記: 等幅のフォントに無い字は、渡したフォントの字で描く
#[test]
fn png_notes_fall_back_to_the_given_font() {
    let sc = scene::build(&project("P19_tube_cage"), &Options::default()).unwrap();
    let o = Options2D {
        width: 800,
        notes: Some(lensbench_export::notes::Notes {
            labels: vec![lensbench_export::notes::NoteLabel {
                text: "😀".into(),
                surfs: vec![[1, 2]],
                mech: None,
            }],
            ..Default::default()
        }),
        ..Default::default()
    };
    let font = || {
        Some(lensbench_core::fonts::Found {
            path: String::new(),
            bytes: epaint_default_fonts::NOTO_EMOJI_REGULAR.to_vec(),
            index: 0,
        })
    };
    let with = d2::rasterize_with(&sc, &o, &font);
    let without = d2::rasterize_with(&sc, &o, &|| None);
    assert_eq!((with.w, with.h), (without.w, without.h));
    assert!(with.px != without.px);
}

/// 最初の要素を偏心させる厚さ 0 の座標ブレークを先頭に入れても、光線を描き始める点と図の範囲は変わらない。座標ブレークの
/// 平面との交点から描いていて、視野 78° の光線が軸から離れた所から始まり、図の範囲が広がっていた
#[test]
fn a_leading_coordinate_break_does_not_stretch_the_drawing() {
    use lensbench_core::surface::{SurfType, Surface};
    // 自動の半直径はエイミングの収束（相対 4e-7）だけ違うので、固定して比べる
    let load = || {
        let f = format!("{ROOT}/tests/aim_wide/W2/system.zmx");
        let mut s = lensbench_formats::zmx::load(f.as_ref()).unwrap();
        s.edit_raw(|p| {
            p.surfaces.iter_mut().for_each(|d| d.semi_auto = false);
            Ok(())
        })
        .unwrap();
        s
    };
    let base = scene::build(&load(), &Options::default()).unwrap();
    let with = |t: f64| {
        let mut s = load();
        let mut cb = Surface {
            t,
            ..Default::default()
        };
        cb.set_type(SurfType::CoordBrk);
        s.insert_surface(1, cb).unwrap();
        scene::build(&s, &Options::default()).unwrap()
    };
    let b = with(0.0);
    assert_eq!(base.rays.len(), b.rays.len());
    for (p, q) in base.rays.iter().zip(&b.rays) {
        assert_eq!(p.points.len(), q.points.len());
        for (x, y) in p.points.iter().zip(&q.points) {
            assert!(norm(sub(*x, *y)) < 1e-6, "{x:?} {y:?}");
        }
    }
    let ((l0, h0), (l1, h1)) = (base.bounds(), b.bounds());
    assert!(norm(sub(l0, l1)) < 1e-6 && norm(sub(h0, h1)) < 1e-6);
    // 手前に離して置いた座標ブレークからは、そこから描く（光が入って来る区間を見せる）
    let c = with(20.0);
    let r = c.rays.iter().find(|r| r.points.len() > 2).unwrap();
    assert!(r.points.len() > base.rays[0].points.len(), "{:?}", r.points);
}

/// 後ろの面が y のまわりに 90° 傾いた立体（前の面の x と後ろの面の軸が平行）も、長さ 0 の向きを書かない
#[test]
fn a_face_turned_by_90_degrees_has_a_direction() {
    for turn in ["[0, 90, 0]", "[0, -90, 0]", "[90, 0, 0]"] {
        let p = lensbench_project::Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5875618}}], "glass_catalogs": ["SCHOTT"],
              "aperture": {{"type": "epd", "value": 1}}, "blocks": [
              {{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}},
              {{"type": "lens", "source": {{"surfaces": [{{"medium": "N-BK7", "t": 5, "semi": 3}},
                {{"coordinate_break": {{"tilt": {turn}}}}}, {{"semi": 3}}]}}}},
              {{"type": "air", "t": 10}}]}}"#
        ))
        .unwrap();
        let env = lensbench_project::Env {
            step_files: None,
            base: ROOT.into(),
            glass_dirs: vec![format!("{ROOT}/tests/glass").into()],
            catalog: None,
        };
        let s = lensbench_project::expand(&p, &env, &Default::default())
            .unwrap()
            .system;
        let sc = scene::build(&s, &Options::default()).unwrap();
        let sd = &sc.solids[0];
        let (bx, by) = sd.back_basis();
        let one = |v: V3| (dot(v, v) - 1.0).abs() < 1e-12;
        assert!(one(bx) && one(by) && dot(bx, by).abs() < 1e-12, "{turn}");
        let mut b = Vec::new();
        step::write_step(&mut b, &sc, &Default::default()).unwrap();
        let t = String::from_utf8(b).unwrap();
        check_step(&t);
        assert!(!t.contains("DIRECTION('',(0.,0.,0.))"), "{turn}");
    }
}

/// 品の STEP の立体を途中まで写して失敗したら、写しかけの実体を残さずに簡易外形で書く
#[test]
fn a_part_that_can_not_be_copied_leaves_nothing_behind() {
    use lensbench_export::detail::{Detail, Details, Fold};
    use std::sync::Arc;
    let mut sc = scene::build(&project("P19_tube_cage"), &Options::default()).unwrap();
    let write = |sc: &scene::Scene, o: &step::OptionsStep| {
        let mut b = Vec::new();
        step::write_step(&mut b, sc, o).unwrap();
        String::from_utf8(b).unwrap()
    };
    let simple = write(&sc, &Default::default());
    sc.mechs[0].step = Some(("part.step".into(), false));
    let file = lensbench_step::StepFile::parse(
        "DATA;\n#1=CARTESIAN_POINT('left over',(1.,2.,3.));\n#2=CLOSED_SHELL('',(#1));\nENDSEC;",
    )
    .unwrap();
    let id = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ];
    // 2 つ目の殻は無い
    let part = Arc::new(Detail {
        tris: Vec::new(),
        step: Some(lensbench_export::step_embed::StepSource {
            file: Arc::new(file),
            unit_mm: 1.0,
            shells: vec![(2, id), (9, id)],
        }),
        missing: 0,
    });
    let load = move |_: &str, _: Option<f64>, _: Option<Fold>| Some(part.clone());
    let o = step::OptionsStep {
        mech_detail: Some(Details::new(load)),
        ..Default::default()
    };
    let t = write(&sc, &o);
    assert!(!t.contains("left over"));
    assert_eq!(check_step(&t), check_step(&simple));
}

/// 地を透明にした PNG を白の上に重ねると、白い地の PNG と丸めの差（1/255）しか違わない。貼り合わせ・注記・重なる
/// レンズ（少しずらした重ね描き）でも同じ。白い地の PNG は RGB のまま
#[test]
fn a_transparent_background_looks_the_same_over_white() {
    let one = || scene::build(&zmx("A0"), &Options::default()).unwrap();
    let parts = |n: usize| (0..n).map(|k| (format!("s{k}"), one())).collect::<Vec<_>>();
    let read = |sc: &scene::Scene, background: d2::Background| {
        let o = Options2D {
            width: 900,
            notes: Some(Default::default()),
            background,
            ..Default::default()
        };
        let mut b = Vec::new();
        d2::write_png(&mut b, sc, &o).unwrap();
        let mut r = png::Decoder::new(std::io::Cursor::new(b))
            .read_info()
            .unwrap();
        let mut px = vec![0; r.output_buffer_size().unwrap()];
        let i = r.next_frame(&mut px).unwrap();
        let mut svg = Vec::new();
        d2::write_svg(&mut svg, sc, &o).unwrap();
        (i.color_type, px, String::from_utf8(svg).unwrap())
    };
    for (n, dy) in [(1, 0.0), (3, 0.0), (3, 2.0)] {
        let sc = scene::overlay(parts(n), [0.0, dy, 0.7 * dy]).unwrap();
        let (kind, white, svg) = read(&sc, d2::Background::White);
        assert_eq!(kind, png::ColorType::Rgb);
        assert!(svg.contains(r#"fill="white""#) && !svg.contains("opacity"));
        let (kind, clear, svg) = read(&sc, d2::Background::Transparent);
        assert_eq!(kind, png::ColorType::Rgba);
        let (mut empty, mut half) = (0, 0);
        for (w, c) in white.chunks(3).zip(clear.chunks(4)) {
            let a = f64::from(c[3]) / 255.0;
            empty += usize::from(c[3] == 0);
            half += usize::from(c[3] > 0 && c[3] < 255);
            for i in 0..3 {
                let over = f64::from(c[i]) * a + 255.0 * (1.0 - a);
                // 丸めは、白い地の画素で 0.5、透明な地の色で 0.5 まで
                assert!(
                    (over - f64::from(w[i])).abs() <= 1.01,
                    "{n} {dy}: {w:?} {c:?}"
                );
            }
        }
        assert!(empty > white.len() / 10 && half > 1000, "{empty} {half}");
        // SVG: 地の四角は書かず、ガラスは半透明。後から塗るガラスに隠れる線は切り抜く（重なるときだけ）
        let body = svg.rsplit("</mask>").next().unwrap();
        assert!(!body.contains(r#"fill="white""#) && body.contains("fill-opacity"));
        assert_eq!(svg.contains("<mask"), dy > 0.0, "{n} {dy}");
    }
}

/// 透明な SVG: 輪郭がちょうど同じガラス（BS のキューブの 2 つのプリズムを横から見た図）は、下の物を切り抜いて、
/// 半透明の塗りを 2 回重ねない
#[test]
fn a_transparent_svg_does_not_paint_the_same_outline_twice() {
    let dir = format!("{ROOT}/examples/projects");
    let txt = std::fs::read_to_string(format!("{dir}/P16_twyman_green.json")).unwrap();
    let p = lensbench_project::Project::from_json(&txt).unwrap();
    let env = lensbench_project::Env {
        step_files: None,
        base: dir.into(),
        glass_dirs: vec![format!("{ROOT}/tests/glass").into()],
        catalog: None,
    };
    let opts = lensbench_project::ExpandOpts {
        path: Some("TR"),
        ..Default::default()
    };
    let s = lensbench_project::expand(&p, &env, &opts).unwrap().system;
    let sc = scene::build(&s, &Options::default()).unwrap();
    let o = Options2D {
        plane: d2::Plane::XZ,
        background: d2::Background::Transparent,
        ..Default::default()
    };
    let mut b = Vec::new();
    d2::write_svg(&mut b, &sc, &o).unwrap();
    let t = String::from_utf8(b).unwrap();
    let glass: Vec<&str> = t.lines().filter(|l| l.contains("fill-opacity")).collect();
    let outline = |l: &str| l.split('"').nth(1).unwrap().to_string();
    let mut twice = 0;
    for (i, a) in glass.iter().enumerate() {
        if glass[i + 1..].iter().any(|b| outline(a) == outline(b)) {
            twice += 1;
            assert!(a.contains("mask="), "{a}");
        }
    }
    assert!(twice > 0, "no two prisms with the same outline");
}
