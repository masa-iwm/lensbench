//! `lensbench_project` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

mod retarder_spec_tests {
    use lensbench_project::*;

    fn act(a: SurfAction) -> SurfSpec {
        SurfSpec {
            action: Some(a),
            ..Default::default()
        }
    }

    /// 偏光子・波長板の面を書き戻すと同じ書き方に。遅延 0 の波長板は波長板のまま（設計波長を残す）
    #[test]
    fn surface_spec_round_trip() {
        let wp = |retardance: f64, wavelength_um: f64, axis_deg: f64| WaveplateSpec {
            retardance,
            wavelength_um,
            axis_deg,
            order: 0,
            transmittance: 1.0,
            material: None,
            thickness_mm: None,
            plates: Vec::new(),
        };
        for q in [
            act(SurfAction::Waveplate(wp(0.0, 0.55, 10.0))),
            // 複屈折材の板（1 枚・2 枚の組）は厚さのまま戻る
            act(SurfAction::Waveplate(WaveplateSpec {
                material: Some("QUARTZ".into()),
                thickness_mm: Some(0.5),
                ..wp(0.25, 0.633, 45.0)
            })),
            act(SurfAction::Waveplate(WaveplateSpec {
                plates: vec![
                    PlateSpec {
                        material: "QUARTZ".into(),
                        thickness_mm: 0.4,
                        axis_deg: 0.0,
                    },
                    PlateSpec {
                        material: "MGF2".into(),
                        thickness_mm: 0.3,
                        axis_deg: 90.0,
                    },
                ],
                ..wp(0.0, 0.633, 0.0)
            })),
            act(SurfAction::Polarizer(PolarizerSpec {
                axis_deg: 30.0,
                extinction_ratio: 500.0,
                transmittance: 0.9,
            })),
        ] {
            let s = surf(&q).unwrap();
            let back = surface_spec(&s, false).unwrap();
            match (&back.action, &q.action) {
                (Some(SurfAction::Polarizer(a)), Some(SurfAction::Polarizer(b))) => {
                    assert!((a.extinction_ratio - b.extinction_ratio).abs() < 1e-9);
                    assert!((a.transmittance - b.transmittance).abs() < 1e-12);
                    assert_eq!(a.axis_deg, b.axis_deg);
                }
                (a, b) => assert_eq!(a, b),
            }
        }
        // 面の前の傾き（くさび）は before・after のまま戻る（順序 1 も）
        for order in [0, 1] {
            let q = SurfSpec {
                before: Some(sysfile_v2::Tilt {
                    decenter: [0.0; 2],
                    tilt: [0.5, -0.25, 0.0],
                    order,
                }),
                after: Some(sysfile_v2::After::Reverse(sysfile_v2::Reverse::Reverse)),
                semi: Some(Semi::Value(5.0)),
                ..Default::default()
            };
            let s = surf(&q).unwrap();
            let back = surface_spec(&s, true).unwrap();
            assert_eq!((back.before, back.after), (q.before, q.after));
            assert_eq!(surf(&back).unwrap().before, s.before);
        }
        // 座標ブレークに形は持てない。曲率は radius と c の一方だけ
        let bad = SurfSpec {
            radius: Some(10.0),
            coordinate_break: Some(sysfile_v2::Tilt::default()),
            ..Default::default()
        };
        assert!(surf(&bad).is_err());
        let both = SurfSpec {
            radius: Some(10.0),
            c: Some(0.1),
            ..Default::default()
        };
        assert!(surf(&both).is_err());
    }
}
mod surface_spec_all_tests {
    use lensbench_project::*;

    /// 小さな擬似乱数（試験を毎回同じにする）
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn pick(&mut self, n: u64) -> u64 {
            self.next() % n
        }
        fn val(&mut self) -> f64 {
            (self.pick(2001) as f64 - 1000.0) / 37.0
        }
    }

    /// surf が読める面はすべて surface_spec で書け、書いたものから同じ面に戻る
    #[test]
    fn every_readable_surface_round_trips() {
        let mut r = Rng(0x9e37_79b9_7f4a_7c15);
        let mut kinds = [0usize; 8];
        for _ in 0..4000 {
            // 0 標準・1 Odd Asphere・2 トロイダル・3 Fresnel
            let shape = r.pick(4) as usize;
            let special = r.pick(6);
            let flat = special != 0;
            let mut q = SurfSpec {
                t: r.val(),
                semi: if r.pick(2) == 0 {
                    None
                } else {
                    Some(Semi::Value(r.val().abs() + 0.1))
                },
                coating: ["", "AR"][r.pick(2) as usize].into(),
                comment: ["", "c"][r.pick(2) as usize].into(),
                ..Default::default()
            };
            if !flat {
                match shape {
                    1 => q.shape = ShapeKind::OddAsphere,
                    2 => q.shape = ShapeKind::Toroid,
                    3 => q.action = Some(SurfAction::Fresnel { mirror: false }),
                    _ => {}
                }
                q.radius = (r.pick(3) != 0).then(|| r.val()).filter(|v| *v != 0.0);
                q.conic = if r.pick(2) == 0 { 0.0 } else { r.val() };
                q.asph = (0..r.pick(4)).map(|_| r.val() * 1e-5).collect();
                if shape == 2 && r.pick(2) == 0 {
                    q.toroid = Some(surface::ToroidSpec {
                        radius_x: Some(r.val()).filter(|v| *v != 0.0),
                        cx: None,
                    });
                }
                let model = |n: f64, v: f64, dpgf: f64| {
                    Some(MediumSpec::Model(surface::ModelGlass { n, v, dpgf }))
                };
                q.medium = [
                    None,
                    Some(MediumSpec::from("N-BK7")),
                    Some(MediumSpec::Index(1.6)),
                    model(1.6, 40.0, 0.0),
                    model(1.6, 40.0, 0.01),
                ][r.pick(5) as usize]
                    .clone();
                if r.pick(3) == 0 {
                    q.before = Some(sysfile_v2::Tilt {
                        decenter: [0.0; 2],
                        tilt: [r.val(), if r.pick(2) == 0 { 0.0 } else { r.val() }, 0.0],
                        order: 0,
                    });
                    q.after = Some(sysfile_v2::After::Reverse(sysfile_v2::Reverse::Reverse));
                }
                if r.pick(3) == 0 {
                    q.aperture = Some(SurfAperture::Rect {
                        hx: 2.0,
                        hy: 1.0,
                        dx: r.val(),
                        dy: 0.0,
                    });
                }
            }
            match special {
                1 => {
                    q.action = Some(SurfAction::Jones {
                        matrix: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, r.val(), 0.0],
                        retarder: None,
                        mirror: false,
                    })
                }
                2 => {
                    q.action = Some(SurfAction::Polarizer(PolarizerSpec {
                        axis_deg: r.val(),
                        extinction_ratio: 100.0,
                        transmittance: 0.9,
                    }))
                }
                3 => {
                    q.coordinate_break = Some(sysfile_v2::Tilt {
                        decenter: [r.val(), r.val()],
                        tilt: [r.val(), r.val(), r.val()],
                        order: r.pick(2) as u8,
                    });
                }
                _ => {}
            }
            kinds[if flat { 4 } else { shape }] += 1;
            let s = surf(&q).unwrap_or_else(|e| panic!("{q:?}: {e}"));
            let back = surface_spec(&s, false).unwrap_or_else(|e| panic!("{q:?}: {e}"));
            let s2 = surf(&back).unwrap_or_else(|e| panic!("{back:?}: {e}"));
            assert_eq!(format!("{s:?}"), format!("{s2:?}"), "{q:?}");
            // 書き戻しは変わらない（2 回目も同じ）
            let again = surface_spec(&s2, false).unwrap();
            assert_eq!(
                serde_json::to_value(&back).unwrap(),
                serde_json::to_value(&again).unwrap()
            );
        }
        assert!(kinds.iter().take(5).all(|n| *n > 0), "{kinds:?}");
    }
}
mod surface_row_tests {
    use lensbench_core::surface::Form;
    use lensbench_core::surface::SurfType;
    use lensbench_project::*;

    /// 試験の .zmx のどの面（鏡・ゴーストの反射を除く。Zernike・Grid Sag・Irregular・Tilted・Binary 2・理想レンズ・
    /// GRIN など）も面の書き方で書け、読んで書き直しても同じ
    #[test]
    fn special_surfaces_round_trip() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = Vec::new();
        for d in ["tests/freeform", "tests/surftypes", "tests/grin"] {
            for e in std::fs::read_dir(root.join(d)).unwrap().flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "zmx") {
                    files.push(p);
                } else if p.join("system.zmx").exists() {
                    files.push(p.join("system.zmx"));
                }
            }
        }
        let mut types = std::collections::BTreeSet::new();
        let mut grin = 0;
        for f in &files {
            let opt = lensbench_formats::zmx::LoadOptions {
                cfg: 1,
                catalog_dirs: vec![
                    root.join("tests/glass"),
                    f.parent().unwrap().to_path_buf(),
                    root.join("tests/grin"),
                ],
                ..Default::default()
            };
            let Ok(s) = lensbench_formats::zmx::load_with(f, &opt) else {
                continue;
            };
            let n = s.surfaces.len();
            for (j, a) in s.surfaces.iter().enumerate().take(n - 1).skip(1) {
                let Ok(q) = surface_spec(a, false) else {
                    assert!(
                        a.is_mirror() || a.reflect.is_some(),
                        "{} surface {j}: {:?}",
                        f.display(),
                        surface_spec(a, false).err()
                    );
                    continue;
                };
                types.insert(format!("{:?}", a.typ()));
                grin += usize::from(a.grin().is_some());
                let at = || format!("{} surface {j}", f.display());
                let s1 = surf(&q).unwrap_or_else(|e| panic!("{}: {e}", at()));
                assert_eq!(s1.typ(), a.typ(), "{}", at());
                let q2 = surface_spec(&s1, false).unwrap();
                let s2 = surf(&q2).unwrap();
                assert_eq!(format!("{s1:?}"), format!("{s2:?}"), "{}", at());
                assert_eq!(
                    serde_json::to_value(&q).unwrap(),
                    serde_json::to_value(&q2).unwrap(),
                    "{}",
                    at()
                );
                // 玉の最後の面: 厚さ・媒質は書かない
                let last = surface_spec(a, true).unwrap();
                assert!(last.t == 0.0 && last.medium.is_none(), "{}", at());
            }
        }
        for t in ["ZernikeStd", "ZernikeFringe", "GridSag"] {
            assert!(types.contains(t), "{t} not in {types:?}");
        }
        assert!(grin > 0, "{types:?}");
        // 理想レンズに形は持てない
        let mut q = surface_spec(
            &lensbench_core::surface::Surface {
                form: Form::of(SurfType::Paraxial),
                ..Default::default()
            },
            false,
        )
        .unwrap();
        q.conic = 1.0;
        assert!(surf(&q).is_err());
    }
}
mod read_text_tests {
    use lensbench_project::*;
    use std::io::Write;

    /// gzip の展開は上限まで（展開爆弾はエラー）、上限以内ならそのまま読む
    #[test]
    fn gzip_expansion_is_limited() {
        let dir = std::env::temp_dir().join(format!("lbgzlim-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("big.json.gz");
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        gz.write_all(&vec![b' '; 1 << 20]).unwrap();
        std::fs::write(&f, gz.finish().unwrap()).unwrap();
        let e = read_text_limit(&f, 1000).unwrap_err();
        assert!(
            e.message().unwrap_or_default().contains("when inflated"),
            "{e}"
        );
        assert_eq!(read_text_limit(&f, 1 << 20).unwrap().len(), 1 << 20);
        // .json を指すと .json.gz を読む
        assert_eq!(read_text(&dir.join("big.json")).unwrap().len(), 1 << 20);
        // ユーザーカタログ: .gz の名前へは圧縮して保存、.json.gz だけあれば load_or_new はそれを読む
        let c = UserCatalog::default();
        let g = dir.join("cat.json.gz");
        c.save(&g).unwrap();
        assert!(std::fs::read(&g).unwrap().starts_with(&[0x1f, 0x8b]));
        assert_eq!(
            UserCatalog::load_or_new(&dir.join("cat.json"))
                .unwrap()
                .to_json(),
            c.to_json()
        );
        assert!(UserCatalog::load_or_new(&dir.join("none.json")).is_ok());
        // load_shared は同じファイルなら覚えたものを返し、書き換えれば読み直す（.json.gz だけでも読める）
        assert_eq!(
            UserCatalog::load_shared(&dir.join("cat.json"))
                .unwrap()
                .to_json(),
            c.to_json()
        );
        let p = dir.join("shared.json");
        let mut a = UserCatalog {
            vendor: "A".into(),
            ..Default::default()
        };
        a.save(&p).unwrap();
        let x = UserCatalog::load_shared(&p).unwrap();
        assert!(std::sync::Arc::ptr_eq(
            &x,
            &UserCatalog::load_shared(&p).unwrap()
        ));
        a.vendor = "BB".into();
        a.save(&p).unwrap();
        assert_eq!(UserCatalog::load_shared(&p).unwrap().vendor, "BB");
        std::fs::remove_dir_all(&dir).ok();
    }
}

/// JSON の数は `{"$f": "inf"}` も読む
#[test]
fn json_num_reads_inf() {
    use lensbench_project::edit_ops::json_num;
    use serde_json::json;
    assert_eq!(json_num(&json!(3)), Some(3.0));
    assert_eq!(json_num(&json!({"$f": "inf"})), Some(f64::INFINITY));
    assert_eq!(json_num(&json!({"$f": "-inf"})), Some(f64::NEG_INFINITY));
    assert_eq!(json_num(&json!("x")), None);
}
