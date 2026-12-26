//! `lensbench_docedit::split` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

mod tests {
    use lensbench_core::solves::SolveKind;
    use lensbench_docedit::elem::prelude::*;
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    use super::super::doc_look::{
        elems, has_state_sys, kinds, picks, put, split_up, state_air, state_edit, state_item, zmx,
        Elem,
    };
    use lensbench_docedit::elem::ElemKind;
    use lensbench_docedit::elem::SurfKind;
    use lensbench_docedit::split::*;
    use lensbench_project::edit_ops::{BlockRef, SurfaceOp};
    use lensbench_project::Project;
    use serde_json::{json, Value};

    fn root() -> PathBuf {
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
    }

    /// A0（3 枚玉）: 玉 3 つ・絞りの面・像の前のダミー面に分かれ、最後の厚さのソルブは 3 枚目の玉の操作になる
    #[test]
    fn a0_splits_into_elements() {
        let glass = vec![root().join("tests/glass")];
        let c = zmx(&root().join("tests/refs/A0/system.zmx"), &glass);
        let kinds: Vec<ElemKind> = kinds(&c);
        assert_eq!(
            kinds,
            [
                ElemKind::Lens,
                ElemKind::Lens,
                ElemKind::Surfaces,
                ElemKind::Lens,
                ElemKind::Surfaces
            ]
        );
        let mut l3 = picks(&c).swap_remove(3);
        assert!(
            l3.ops().iter().any(|o| matches!(o, SurfaceOp::AddSolve(q) if q.surface == BlockRef::Sys(lensbench_project::edit_ops::Ref::Index(1)))),
            "{:?}",
            l3.ops()
        );
        // 外すと要素の操作が消える（上書きにならない）
        lensbench_project::surface_ops::drop_solve(
            l3.ops_mut().unwrap(),
            1,
            lensbench_project::edit_ops::SolveWhat::T,
        );
        assert!(l3.ops().is_empty());
    }

    /// 条件で定める視野（solve）の .zmx も要素に分かれ、条件の面は分けたブロックの面（物体面・像面はそのまま）
    #[test]
    fn a_solve_field_splits_with_block_faces() {
        use lensbench_core::system::{FieldCond, FieldType};
        let glass = vec![root().join("tests/glass")];
        let f = root().join("tests/refs/A0/system.zmx");
        let o = lensbench_project::open::OpenSpec {
            glass_dirs: &glass,
            cfg: 1,
            ..Default::default()
        };
        let base = lensbench_project::open::open(&f, &o).unwrap().system;
        let env = lensbench_project::Env::in_dir(f.parent().unwrap(), &glass, None);
        let with = |cond: FieldCond| {
            let mut s = base.clone();
            s.edit_raw(|rx| {
                rx.field_type = FieldType::Solve(cond);
                Ok(())
            })
            .unwrap();
            // 自動の半直径を条件の視野で求め直した系にしてから分ける
            let p = lensbench_project::zmx_project(std::slice::from_ref(&s), "system.zmx").unwrap();
            let q = lensbench_project::Project::from_json(&p.to_string()).unwrap();
            let s = lensbench_project::expand(&q, &env, &Default::default())
                .unwrap()
                .system;
            let p = lensbench_project::zmx_project(std::slice::from_ref(&s), "system.zmx").unwrap();
            (s, p)
        };
        let (s, p) = with(FieldCond::Position { surf: 3 });
        let c = split(&s, &p, f.parent().unwrap(), &glass).expect("split");
        assert_eq!(lensbench_docedit::beam_doc::elem_ids(&c).len(), 5);
        assert_eq!(
            serde_json::to_value(&c).unwrap()["fields"]["solve"],
            json!({"cond": "position", "surface": {"block": "L2", "surface": 0}})
        );
        // 物体面・像面はそのまま（この条件は解けないので、分けた並びの値だけを見る）
        let (s, p) = with(FieldCond::DirSum {
            s1: 0,
            s2: base.image(),
        });
        let a = split_parts(&s, &p, Merge::Plain).unwrap();
        assert_eq!(
            a.v["fields"]["solve"],
            json!({"cond": "dir_sum", "s1": "object", "s2": "image"})
        );
    }

    /// 自由曲面の鏡（G3 の Grid Sag・Z2 の Zernike Standard Sag）も要素に分かれ、鏡は行の鏡になる
    #[test]
    fn freeform_mirrors_split() {
        let glass = vec![root().join("tests/glass")];
        for d in ["G3", "Z2"] {
            let f = root().join(format!("tests/refs/{d}/system.zmx"));
            let c = zmx(&f, &glass);
            assert!(split_up(&c), "{d}");
            let m: Vec<lensbench_docedit::elem::Block> = picks(&c)
                .into_iter()
                .filter(|p| p.kind() == ElemKind::Mirror)
                .collect();
            assert_eq!(m.len(), 1, "{d}");
            assert!(m[0].mirror_shaped().is_some(), "{d}");
            // 書き出したブロックは行の鏡（半径・半直径の欄は書かない）
            let b = m[0].block("M1");
            assert!(
                b.get("radius").is_none() && b.get("semi").is_none(),
                "{d}: {b}"
            );
        }
    }

    /// tests/refs の .zmx はどれも要素に分かれ、元の系と同じ（split の中で確かめる）。面の傾き偏心
    /// （C0・C1 の玉の面と折り返しの鏡）も行で書く
    #[test]
    fn refs_split_or_import() {
        let glass = vec![root().join("tests/glass")];
        let mut n = [0, 0];
        for d in std::fs::read_dir(root().join("tests/refs")).unwrap() {
            let f = d.unwrap().path().join("system.zmx");
            if !f.is_file() {
                continue;
            }
            let Ok((c, _)) = lensbench_docedit::doc_from::zmx_doc(&f, &glass, &[]) else {
                continue;
            };
            let split = !picks(&c).iter().any(|p| p.kind() == ElemKind::ZmxRange);
            n[usize::from(split)] += 1;
            eprintln!("{} {}", f.display(), if split { "split" } else { "import" });
        }
        assert!(n[1] > 0 && n[0] == 0, "{n:?}");
    }

    /// 座標ブレークを挟んだ BS の板・キューブ（透過・反射の道、ガラスの中の鏡）・膜ファイルのある .zmx、OPD のソルブのある
    /// .zmx も要素に分かれる。膜ファイルはプロジェクトの coating_file に、玉の中の座標ブレーク・鏡は玉の面に
    #[test]
    fn coordbrk_coating_and_opd_split() {
        let glass = vec![root().join("tests/glass")];
        for f in [
            "tests/splitter/cube_T.zmx",
            "tests/splitter/plate_T.zmx",
            "tests/splitter/plate_R.zmx",
            "tests/splitter/cube_R.zmx",
            "tests/splitter/plate_back_R.zmx",
            "tests/splitter/mich_RT.zmx",
            "tests/splitter/mich_TR.zmx",
            "tests/splitter/tg_TR.zmx",
            "tests/opd_solve/o2.zmx",
            "tests/opd_solve/o4.zmx",
            "tests/opd_solve/o4z.zmx",
        ] {
            let c = zmx(&root().join(f), &glass);
            assert!(split_up(&c), "{f}");
        }
        let c = zmx(&root().join("tests/splitter/cube_T.zmx"), &glass);
        // .zmx のフォルダの膜ファイルは、組合せでは絶対パス（組合せは作業用のフォルダで系を作る）
        // （開くと .zmx のフォルダに膜ファイルの名前を足す。Windows では区切りが `\` になる）
        let cof = root()
            .join("tests/splitter")
            .join("LBBS.DAT")
            .display()
            .to_string();
        assert_eq!(c.coating_file.as_deref(), Some(cof.as_str()));
        let v = serde_json::to_value(&c).unwrap();
        assert_eq!(v["coating_file"], cof);
        let lens = v["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["type"] == "lens")
            .unwrap();
        let cbs = lens["source"]["surfaces"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x.get("coordinate_break").is_some())
            .count();
        assert_eq!(cbs, 2, "{lens}");
    }

    /// マクロのソルブ（曲率・厚さ・円錐など）のある .zmx も要素に分け、マクロ（名前と文）はプロジェクトの macros に入れる。
    /// 分けたプロジェクトはマクロのファイルが無くても開ける
    #[test]
    fn a_zmx_with_macro_solves_splits_and_keeps_the_macros() {
        let tmp = std::env::temp_dir().join(format!("lb_gui_zpl_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(
            tmp.join("LBMIRR.ZPL"),
            "s = SOSO(0)\nSOLVERETURN -CURV(s - 1)\n",
        )
        .unwrap();
        std::fs::write(tmp.join("LBCONI.ZPL"), "SOLVERETURN -0.5\n").unwrap();
        let f = tmp.join("m.zmx");
        std::fs::write(
            &f,
            "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\n\
    XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\n\
    SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
    SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n  DIAM 5 1 0 0 1 \"\"\n\
    SURF 2\n  TYPE STANDARD\n  CURV 0.02\n  CONI 0\n  KZPL \"LBCONI\"\n  DISZ 5\n  GLAS N-BK7 0 0 1.5168 64.17 0 0 0 0 0\n  DIAM 6 1 0 0 1 \"\"\n\
    SURF 3\n  TYPE STANDARD\n  CURV -1e-3 12 0 0 0 \"LBMIRR\"\n  DISZ 45\n  DIAM 6 1 0 0 1 \"\"\n\
    SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
        )
        .unwrap();
        let glass = vec![root().join("tests/glass")];
        let c = zmx(&f, &glass);
        std::fs::remove_dir_all(&tmp).ok();
        assert!(split_up(&c), "{:?}", kinds(&c));
        assert_eq!(c.macros.len(), 2);
        // マクロのファイルを消した後もプロジェクトから開け、ソルブが解ける。ソルブはマクロを名前で指す
        let v = serde_json::to_value(&c).unwrap();
        let t = v.to_string();
        assert!(
            t.contains(r#""macro":"LBMIRR""#) && t.contains(r#""macro":"LBCONI""#),
            "{t}"
        );
        let p = lensbench_project::Project::from_json(&v.to_string()).unwrap();
        let s = lensbench_project::expand(
            &p,
            &lensbench_project::Env::in_dir(&root(), &glass, None),
            &Default::default(),
        )
        .unwrap()
        .system;
        assert!(s
            .solves
            .iter()
            .any(|q| matches!(q.kind, SolveKind::MacroCurv { .. })));
        assert!(
            (s.surfaces[3].c + 0.02).abs() < 1e-15,
            "{}",
            s.surfaces[3].c
        );
        assert_eq!(s.macro_parms.len(), 1);
        assert_eq!(s.surfaces[2].k, -0.5);
    }

    /// 材料の検索フォルダで見つけた膜ファイルは、絶対パスでなく検索フォルダからの相対パスでプロジェクトに書き、
    /// 開くときも検索フォルダから引く（保存したプロジェクトを別の所へ持っていっても引ける）
    #[test]
    fn a_coating_file_found_in_a_search_folder_is_written_relative_to_it() {
        let tmp = std::env::temp_dir().join(format!("lb_gui_cofn_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let f = tmp.join("cube_T.zmx");
        std::fs::copy(root().join("tests/splitter/cube_T.zmx"), &f).unwrap();
        let glass = vec![root().join("tests/glass"), root().join("tests/splitter")];
        let c = zmx(&f, &glass);
        std::fs::remove_dir_all(&tmp).ok();
        assert!(split_up(&c), "{:?}", kinds(&c));
        assert_eq!(c.coating_file.as_deref(), Some("LBBS.DAT"));
        // 検索フォルダが相対パス（設定のフォルダ・ポータブル設定）でも絶対パスを残さない。試験は crate のフォルダで回る。
        // 直す前は "/…/crates/lensbench-docedit/../../tests/splitter/LBBS.DAT"
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::copy(root().join("tests/splitter/cube_T.zmx"), &f).unwrap();
        let rel = vec![
            PathBuf::from("../../tests/glass"),
            PathBuf::from("../../tests/splitter"),
        ];
        let c = zmx(&f, &rel);
        std::fs::remove_dir_all(&tmp).ok();
        assert_eq!(c.coating_file.as_deref(), Some("LBBS.DAT"));
    }

    /// マルチコンフィグの .zmx（ズームのように間隔・曲率・厚さ・材料・波長・絞りの面を構成で変える）は、構成 1 で
    /// 要素に分かれ、構成の違いは状態の値（要素の後の空気・面の上書き・絞りの面・系の値）になる。状態 k は構成 k の系と同じ
    #[test]
    fn a_multi_config_zmx_splits_with_state_values() {
        let tmp = std::env::temp_dir().join(format!("lb_gui_mce_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let f = tmp.join("zoom.zmx");
        std::fs::write(
            &f,
            "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\n\
    XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\n\
    SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
    SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 5\n  DIAM 5 0 0 0 1 \"\"\n\
    SURF 2\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 4\n  GLAS N-BK7 0 0 1.5168 64.17 0 0 0 0 0\n  DIAM 8 0 0 0 1 \"\"\n\
    SURF 3\n  TYPE STANDARD\n  CURV -0.01\n  DISZ 20\n  DIAM 8 0 0 0 1 \"\"\n\
    SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 3\n  DIAM 5 0 0 0 1 \"\"\n\
    SURF 5\n  TYPE STANDARD\n  CURV 0.015\n  DISZ 3\n  GLAS N-BK7 0 0 1.5168 64.17 0 0 0 0 0\n  DIAM 8 0 0 0 1 \"\"\n\
    SURF 6\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 40\n  DIAM 8 0 0 0 1 \"\"\n\
    SURF 7\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n\
    MNUM 2 1\n\
    THIC 3 1 20 0 0 0 1 1 1 0 0 \"\" 0\nTHIC 3 2 12 0 0 0 1 1 1 0 0 \"\" 0\n\
    THIC 2 1 4 0 0 0 1 1 1 0 0 \"\" 0\nTHIC 2 2 5 0 0 0 1 1 1 0 0 \"\" 0\n\
    CRVT 5 1 0.015 0 0 0 1 1 1 0 0 \"\" 0\nCRVT 5 2 0.02 0 0 0 1 1 1 0 0 \"\" 0\n\
    GLSS 5 1 N-BK7 0 0 0 1 1 0 0.0 \"\" 0\nGLSS 5 2 F2 0 0 0 1 1 0 0.0 \"\" 0\n\
    WAVE 1 1 0.5876 0 0 0 1 1 1 0 0 \"\" 0\nWAVE 1 2 0.6563 0 0 0 1 1 1 0 0 \"\" 0\n\
    STPS 0 1 1 0 0 0 1 1 1 0 0 \"\" 0\nSTPS 0 2 4 0 0 0 1 1 1 0 0 \"\" 0\n\
    MCOM 0 1 \"wide\" 0 0 0 1 1 0 0.0 \"\" 0\nMCOM 0 2 \"tele  end\" 0 0 0 1 1 0 0.0 \"\" 0\n\
    LTTL 0 1 \"m=-1.1000 D=7.9\" 0 0 0 1 1 0 0.0 \"\" 0\nLTTL 0 2 Tele 0 0 0 1 1 0 0.0 \"\" 0\n",
        )
        .unwrap();
        let glass = vec![root().join("tests/glass")];
        let r = lensbench_docedit::doc_from::zmx_doc(&f, &glass, &[]);
        std::fs::remove_dir_all(&tmp).ok();
        let (c, comments) = r.unwrap();
        assert!(split_up(&c), "{:?}", kinds(&c));
        // LTTL は構成（状態）の名前
        assert_eq!(c.state_names(), ["m=-1.1000 D=7.9", "Tele"]);
        let n = "Tele";
        // 玉 1 の後の空気・玉 1 の厚さ・玉 2 の曲率と材料は状態の値。絞りは面 S2 へ移る
        let e = elems(&c);
        let (l1, l2, s2) = (&e[1].pick, &e[3].pick, &e[2].pick);
        assert_eq!(
            (l1.kind(), s2.kind(), l2.kind()),
            (ElemKind::Lens, ElemKind::Surfaces, ElemKind::Lens)
        );
        assert_eq!(state_air(&c, &e[1], n), Some(12.0));
        assert_eq!(state_edit(&c, &e[1], n, 0, "t"), Some(json!(5.0)));
        assert_eq!(state_edit(&c, &e[3], n, 0, "r"), Some(json!(50.0)));
        assert_eq!(state_edit(&c, &e[3], n, 0, "material"), Some(json!("F2")));
        assert_eq!(state_item(&c, n, &e[2].id, "stop"), Some(&json!(0)));
        assert!(has_state_sys(&c, n));
        assert!(!has_state_sys(&c, "m=-1.1000 D=7.9"));
        // MCOM はコメント行（構成ごとの文。空白を含む文も）
        assert_eq!(comments.len(), 1);
        assert_eq!(comments[0].values["m=-1.1000 D=7.9"], "wide");
        assert_eq!(comments[0].values["Tele"], "tele  end");
    }

    /// 鏡の後の面（裏返して書く面）を構成で変えるマルチコンフィグの .zmx も要素に分かれ、鏡の後の間隔・面の値が状態の値になる
    /// （系の面の値は鏡の後で符号が逆）。状態 k は構成 k の系と同じ（split_configs の中で確かめる）
    #[test]
    fn a_multi_config_zmx_after_a_mirror_splits() {
        let tmp = std::env::temp_dir().join(format!("lb_gui_mce_m_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let f = tmp.join("fold.zmx");
        std::fs::write(
            &f,
            "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\n\
    XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\n\
    SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
    SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n  DIAM 5 0 0 0 1 \"\"\n\
    SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 30\n  DIAM 8 0 0 0 1 \"\"\n\
    SURF 3\n  TYPE STANDARD\n  CURV -0.005\n  DISZ -20\n  GLAS MIRROR 0 0 0 0 0 0 0 0 0\n  DIAM 10 0 0 0 1 \"\"\n\
    SURF 4\n  TYPE STANDARD\n  CURV -0.02\n  DISZ -4\n  GLAS N-BK7 0 0 1.5168 64.17 0 0 0 0 0\n  DIAM 8 0 0 0 1 \"\"\n\
    SURF 5\n  TYPE STANDARD\n  CURV 0.01\n  DISZ -30\n  DIAM 8 0 0 0 1 \"\"\n\
    SURF 6\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n\
    MNUM 2 1\n\
    THIC 3 1 -20 0 0 0 1 1 1 0 0 \"\" 0\nTHIC 3 2 -15 0 0 0 1 1 1 0 0 \"\" 0\n\
    CRVT 4 1 -0.02 0 0 0 1 1 1 0 0 \"\" 0\nCRVT 4 2 -0.025 0 0 0 1 1 1 0 0 \"\" 0\n\
    THIC 5 1 -30 0 0 0 1 1 1 0 0 \"\" 0\nTHIC 5 2 -35 0 0 0 1 1 1 0 0 \"\" 0\n",
        )
        .unwrap();
        let glass = vec![root().join("tests/glass")];
        let r = lensbench_docedit::doc_from::zmx_doc(&f, &glass, &[]).map(|x| x.0);
        std::fs::remove_dir_all(&tmp).ok();
        let c = r.unwrap();
        let kinds: Vec<ElemKind> = kinds(&c);
        assert!(
            !kinds
                .iter()
                .any(|k| matches!(k, ElemKind::ZmxRange | ElemKind::Raw)),
            "{kinds:?}"
        );
        let n = "Config 2";
        let m = picks(&c)
            .iter()
            .position(|p| p.kind() == ElemKind::Mirror)
            .unwrap();
        // 鏡の後の空気と、鏡の後の玉の面の上書きは光の進む向きの符号（系の値は符号が逆）
        assert_eq!(state_air(&c, &elems(&c)[m], n), Some(15.0));
        let l = &picks(&c)[m + 1].clone();
        assert_eq!(l.kind(), ElemKind::Lens);
        assert_eq!(state_air(&c, &elems(&c)[m + 1], n), Some(35.0));
        assert_eq!(
            state_edit(&c, &elems(&c)[m + 1], n, 0, "r"),
            Some(json!(40.0))
        );
    }

    /// 座標ブレークの値のピックアップ（P0 の傾けて戻す座標ブレーク）は、座標ブレークの番号で指す操作にして要素に分ける
    #[test]
    fn coordinate_break_pickups_split() {
        let glass = vec![root().join("tests/glass")];
        for n in ["expanded", "template"] {
            let f = root().join(format!("tests/projects/P0/{n}.zmx"));
            let c = zmx(&f, &glass);
            assert!(split_up(&c), "{n}");
            let cb_pick = picks(&c).iter().flat_map(|p| p.ops()).any(|o| {
                matches!(o, SurfaceOp::AddPickup(q)
                    if matches!(&q.dst, BlockRef::Block(b) if b.coordbrk)
                        && matches!(&q.src, BlockRef::Block(b) if b.coordbrk))
            });
            assert!(cb_pick, "{n}");
        }
    }

    /// 前後を同じ傾きの座標ブレークで挟んだ鏡は、折り曲げの角を持つ鏡 1 つになる（傾きが 0 の鏡と座標ブレークに
    /// ならない）。鏡にできない並びは今までどおり座標ブレークのまま
    #[test]
    fn a_mirror_between_equal_coordinate_breaks_becomes_a_folding_mirror() {
        let tmp = std::env::temp_dir().join(format!("lb_split_fold_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        // 傾いた鏡（前後の座標ブレークの PARM 3・4・6 と後の座標ブレークの追記、曲率、後の厚さ）を並べた系
        type Fold<'a> = ([f64; 3], [f64; 3], &'a str, f64, f64);
        let open = |name: &str, folds: &[Fold], tail: &str| {
            let mut z = String::from(
                "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 8\nFTYP 0 0 1 1 0 0 0\n\
                 XFLN 0\nYFLN 1\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\n\
                 SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
                 SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 40\n",
            );
            let mut j = 2;
            for &(a, b, more, curv, t) in folds {
                let cb = |j: usize, p: [f64; 3], more: &str, t: f64| {
                    let [x, y, order] = p;
                    format!(
                        "SURF {j}\n  TYPE COORDBRK\n  PARM 3 {x}\n  PARM 4 {y}\n  PARM 6 {order}\n{more}  DISZ {t}\n"
                    )
                };
                z += &cb(j, a, "", 0.0);
                z += &format!(
                    "SURF {}\n  TYPE STANDARD\n  CURV {curv}\n  DISZ 0\n  GLAS MIRROR 0 0\n",
                    j + 1
                );
                z += &cb(j + 2, b, more, t);
                j += 3;
            }
            z += &format!("SURF {j}\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n{tail}");
            let f = tmp.join(format!("{name}.zmx"));
            std::fs::write(&f, z).unwrap();
            zmx(&f, &[])
        };
        let mirrors = |c: &Project| -> Vec<[f64; 2]> {
            let l = picks(c).into_iter();
            l.filter(|p| p.kind() == ElemKind::Mirror)
                .map(|p| p.mirror_tilt())
                .collect()
        };
        let breaks = |c: &Project| {
            let l = picks(c).into_iter();
            l.filter(|p| p.kind() == ElemKind::Surfaces).count()
        };
        let x8 = [8.0, 0.0, 0.0];
        let one = open("one", &[(x8, x8, "", -0.0025, -80.0)], "");
        assert_eq!((mirrors(&one), breaks(&one)), (vec![[8.0, 0.0]], 1));
        // 鏡 2 枚（奇数枚の鏡の後の折り曲げも同じ角）と、2 軸の傾き（後の座標ブレークは傾きから先に当てる）
        let xy = |order| [30.0, -5.0, order];
        let two = open(
            "two",
            &[
                (x8, x8, "", -0.0025, -80.0),
                (xy(0.0), xy(1.0), "", 0.0, 50.0),
            ],
            "",
        );
        assert_eq!(
            (mirrors(&two), breaks(&two)),
            (vec![[8.0, 0.0], [30.0, -5.0]], 1)
        );
        // 後の座標ブレークが前のピックアップ（OpticStudio の「折り曲げミラーを追加」の形）
        let pick = "  PPAR 3 2 1 0 0\n  PPAR 4 2 1 0 0\n";
        let picked = open("picked", &[(x8, x8, pick, 0.0, -80.0)], "");
        assert_eq!((mirrors(&picked), breaks(&picked)), (vec![[8.0, 0.0]], 1));
        // 戻す向きの傾き・順のそろわない 2 軸の傾きは、折り曲げの角 1 つでは書けない
        let back = open("back", &[(x8, [-8.0, 0.0, 1.0], "", 0.0, -80.0)], "");
        assert_eq!(mirrors(&back), [[0.0; 2]]);
        let both = open("both", &[(xy(0.0), xy(0.0), "", 0.0, -80.0)], "");
        assert_eq!(mirrors(&both), [[0.0; 2]]);
        // マルチコンフィグ: 鏡の後の間隔は状態の値に。傾きが変わる系は開け、鏡の傾きを黙って 1 つにしない
        let mc = |op: &str, a: f64, b: f64| {
            format!(
                "MNUM 2 1\n{op} 1 {a} 0 0 0 1 1 1 0 0 \"\" 0\n{op} 2 {b} 0 0 0 1 1 1 0 0 \"\" 0\n"
            )
        };
        let gap = open(
            "gap",
            &[(x8, x8, "", 0.0, -80.0)],
            &mc("THIC 4", -80.0, -60.0),
        );
        assert_eq!((mirrors(&gap), breaks(&gap)), (vec![[8.0, 0.0]], 1));
        let turn = |j: usize| {
            let row = |k: usize, v: f64| format!("PRAM {j} {k} {v} 0 3 0 1 1 1 0 0 \"\" 0\n");
            row(1, 8.0) + &row(2, 10.0)
        };
        let rows = format!("MNUM 2 1\n{}{}", turn(2), turn(4));
        let turned = open("turned", &[(x8, x8, "", 0.0, -80.0)], &rows);
        assert_eq!(mirrors(&turned), [[0.0; 2]]);
        std::fs::remove_dir_all(&tmp).ok();
    }

    /// 開口（浮動の開口も）のある座標ブレーク（玉の中も）は要素に分ける
    #[test]
    fn a_coordinate_break_with_an_aperture_splits() {
        let tmp = std::env::temp_dir().join(format!("lb_gui_cbap_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let f = tmp.join("cb.zmx");
        std::fs::write(
            &f,
            "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\n\
    XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\n\
    SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
    SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n  DIAM 5 0 0 0 1 \"\"\n\
    SURF 2\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 3\n  GLAS N-BK7 0 0 1.5168 64.17 0 0 0 0 0\n  DIAM 8 0 0 0 1 \"\"\n\
    SURF 3\n  TYPE COORDBRK\n  PARM 1 0\n  PARM 2 0.1\n  PARM 3 0\n  PARM 4 0\n  PARM 5 0\n  PARM 6 0\n  DISZ 2\n  SQAP 3 3 0 0\n\
    SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 20\n  DIAM 8 0 0 0 1 \"\"\n\
    SURF 5\n  TYPE COORDBRK\n  PARM 1 0\n  PARM 2 0\n  PARM 3 0\n  PARM 4 0\n  PARM 5 0\n  PARM 6 0\n  DISZ 30\n  FLAP 0 4 0\n\
    SURF 6\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
        )
        .unwrap();
        let glass = vec![root().join("tests/glass")];
        let r = lensbench_docedit::doc_from::zmx_doc(&f, &glass, &[]).map(|x| x.0);
        std::fs::remove_dir_all(&tmp).ok();
        let c = r.unwrap();
        assert!(split_up(&c), "{:?}", kinds(&c));
        // 玉の中の座標ブレークは座標ブレークの行（開口を持つ）で、面に数えない。その後の面を変えると系のその面が変わる
        let Elem {
            id, pick: mut lens, ..
        } = elems(&c)
            .into_iter()
            .find(|e| e.pick.kind() == ElemKind::Lens)
            .unwrap();
        let rows: Vec<SurfKind> = lens.lens_rows().iter().map(|r| r.kind).collect();
        assert_eq!(
            rows,
            [SurfKind::Standard, SurfKind::Coordbrk, SurfKind::Standard],
            "{rows:?}"
        );
        assert!(lens.lens_rows()[1].more.contains_key("aperture"));
        lens.write_face(1, "r", json!(-80.0)).unwrap();
        let q = put(&c, &id, &lens);
        let s = lensbench_project::expand(
            &q,
            &lensbench_project::Env::in_dir(&root(), &glass, None),
            &Default::default(),
        )
        .unwrap()
        .system;
        assert_eq!(s.surfaces[4].c, -1.0 / 80.0);
        assert_eq!(s.surfaces[2].c, 0.02);
        assert!(s.surfaces[3].ap != lensbench_core::surface::Aperture::None);
        // 空気中の座標ブレークの浮動の開口もそのまま
        assert!(matches!(
            s.surfaces[5].ap,
            lensbench_core::surface::Aperture::Floating { .. }
        ));
    }

    /// どの f64 の逆数にもならない曲率（1/半径 で戻らない）は最も近い半径に。曲率は最後の桁だけ違う
    #[test]
    fn a_curvature_with_no_exact_radius_takes_the_nearest() {
        let c = 6.5564346019e-3;
        let r = radius_of(c);
        assert!((1.0 / r - c).abs() <= c * f64::EPSILON, "{r}");
        for r2 in [r.next_up(), r.next_down()] {
            assert!((1.0 / r2 - c).abs() >= (1.0 / r - c).abs());
        }
        assert_eq!(1.0 / radius_of(0.02), 0.02);
        assert_eq!(radius_of(0.0), 0.0);
    }

    /// 機械半径の行（MCSD）・チップゾーンの行（CHZN）のあるマルチコンフィグの .zmx も要素に分かれ、構成 1 の値はブロックの
    /// 面の上書き、構成 2 の違いは状態の値になる。1/半径 で戻らない曲率の面があっても分かれる
    #[test]
    fn a_multi_config_zmx_with_mech_and_chip_rows_splits() {
        let tmp = std::env::temp_dir().join(format!("lb_gui_mcsd_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let f = tmp.join("mech.zmx");
        std::fs::write(
            &f,
            "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\n\
    XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\n\
    SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
    SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 5\n  DIAM 5 0 0 0 1 \"\"\n\
    SURF 2\n  TYPE STANDARD\n  CURV 6.556434601900000200E-03\n  DISZ 4\n  GLAS N-BK7 0 0 1.5168 64.17 0 0 0 0 0\n  DIAM 8 0 0 0 1 \"\"\n\
    SURF 3\n  TYPE STANDARD\n  CURV -0.01\n  DISZ 20\n  DIAM 8 0 0 0 1 \"\"\n\
    SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n\
    MNUM 2 1\n\
    MCSD 2 1 9 0 0 0 1 1 1 0 0 \"\" 0\nMCSD 2 2 10 0 0 0 1 1 1 0 0 \"\" 0\n\
    CHZN 3 1 0 0 0 0 1 1 1 0 0 \"\" 0\nCHZN 3 2 0.5 0 0 0 1 1 1 0 0 \"\" 0\n",
        )
        .unwrap();
        let glass = vec![root().join("tests/glass")];
        let r = lensbench_docedit::doc_from::zmx_doc(&f, &glass, &[]).map(|x| x.0);
        std::fs::remove_dir_all(&tmp).ok();
        let c = r.unwrap();
        let kinds: Vec<ElemKind> = kinds(&c);
        assert_eq!(kinds, [ElemKind::Surfaces, ElemKind::Lens], "{kinds:?}");
        let l = &picks(&c)[1].clone();
        assert_eq!(l.base_edit(0, "mech"), Some(json!(9.0)));
        assert_eq!(l.base_edit(1, "chip"), None);
        let n = &c.state_names()[1];
        assert_eq!(
            state_edit(&c, &elems(&c)[1], n, 0, "mech"),
            Some(json!(10.0))
        );
        assert_eq!(
            state_edit(&c, &elems(&c)[1], n, 1, "chip"),
            Some(json!(0.5))
        );
    }

    /// ダブルパスの .zmx（鏡で折り返して同じ玉を戻る）は、往きの玉と「往路を戻る」鏡の組合せになる（split の中で元の系と
    /// 同じことも確かめる）。鏡の傾き（前後の座標ブレーク）は鏡の傾きに、戻りの面へのピックアップは消える。
    /// 座標ブレークで挟んだ玉は置き方つきの玉に。戻りが往きと違う系は今までどおり別の要素
    #[test]
    fn a_double_pass_zmx_splits_into_the_forward_lens_and_a_returning_mirror() {
        let glass = vec![root().join("tests/glass")];
        let open = |f: &str| zmx(&root().join("tests/double_pass").join(f), &glass);
        let mirror = |c: &Project| {
            picks(c)
                .into_iter()
                .find(|p| p.kind() == ElemKind::Mirror)
                .unwrap()
        };
        for (f, tilt) in [
            ("P11_flat_double_pass.zmx", [0.0, 0.0]),
            ("pickups.zmx", [0.0, 0.0]),
            ("P12_tilted_flat_double_pass.zmx", [0.5, -0.3]),
            ("P14_tilted_spherical_double_pass.zmx", [-0.4, 0.6]),
        ] {
            let c = open(f);
            assert_eq!(kinds(&c), [ElemKind::Lens, ElemKind::Mirror], "{f}");
            let m = mirror(&c);
            assert!(m.mirror().back, "{f}");
            assert_eq!(m.mirror_tilt(), tilt, "{f}");
            // 戻りの面へのピックアップは往路を戻る鏡が受け持つので、操作に残らない
            assert!(
                !picks(&c)
                    .iter()
                    .any(|p| p.ops().iter().any(|o| matches!(o, SurfaceOp::AddPickup(_)))),
                "{f}"
            );
        }
        // 戻りの玉の曲率が往きと違う: まとめず、戻りの玉も別の要素
        let c = open("return_differs.zmx");
        assert_eq!(
            kinds(&c),
            [ElemKind::Lens, ElemKind::Mirror, ElemKind::Lens],
            "{:?}",
            kinds(&c)
        );
        assert!(!mirror(&c).mirror().back);
        // 偏心・傾けた玉（座標ブレークで挟む）: 置き方つきの往きの玉と往路を戻る鏡（戻りは置き方ごと戻る）
        let c = open("P4_double_pass.zmx");
        // 絞りは空気中の面（面の並び）
        assert_eq!(
            kinds(&c),
            [ElemKind::Surfaces, ElemKind::Lens, ElemKind::Mirror]
        );
        assert!(mirror(&c).mirror().back);
        assert_eq!(picks(&c)[1].tilt(), [1.5, -0.7, 3.0]);
        assert_eq!(picks(&c)[1].decenter(), [0.2, -0.1]);
    }

    /// 公差: 往路を戻る鏡にまとめた系では玉は往復で 1 つで、玉の公差の組が往きと戻りに同じ誤差を入れる（曲率・厚さ・
    /// 偏心・傾き。中身は lensbench-design の double_pass_lens_errors_on_both_passes）。別の要素＋ピックアップで開くと戻りの
    /// 玉が別の玉になり、偏心・傾き・くさびは往きと別の誤差になる（ピックアップは面の値しか戻りへ写さない）
    #[test]
    fn a_folded_double_pass_tolerances_both_passes_as_one_lens() {
        let glass = vec![root().join("tests/glass")];
        let labels = |v: &Value| -> Vec<String> {
            let q = lensbench_project::Project::from_json(&v.to_string()).unwrap();
            let env =
                lensbench_project::Env::in_dir(&root().join("tests/double_pass"), &glass, None);
            let sys = lensbench_project::expand(&q, &env, &Default::default())
                .unwrap()
                .system;
            let m = lensbench_design::tolerance::spec_from_json(
                &json!({}),
                vec![sys],
                &Default::default(),
            )
            .unwrap();
            m.tols.into_iter().map(|t| t.label).collect()
        };
        for f in ["pickups.zmx", "P4_double_pass.zmx"] {
            let path = root().join("tests/double_pass").join(f);
            let s = lensbench_formats::zmx::load_with(
                &path,
                &lensbench_formats::zmx::LoadOptions {
                    catalog_dirs: glass.clone(),
                    ..Default::default()
                },
            )
            .unwrap();
            let p = lensbench_project::zmx_project(std::slice::from_ref(&s), f).unwrap();
            let lenses = |how: Merge| -> BTreeSet<String> {
                let a = split_parts(&s, &p, how).unwrap();
                labels(&a.v)
                    .iter()
                    .filter_map(|l| l.split(' ').next().map(str::to_string))
                    .collect()
            };
            // まとめた系: 往きの玉 L1 だけ。戻りの面にも同じ誤差が入る
            assert_eq!(
                lenses(Merge::Back),
                BTreeSet::from(["L1".to_string()]),
                "{f}"
            );
            // 別の要素で開いた系: 戻りの玉が別の玉になる（往きと別に引く）
            assert_eq!(
                lenses(Merge::Plain).len(),
                2,
                "{f}: {:?}",
                lenses(Merge::Plain)
            );
        }
    }

    /// マルチコンフィグのダブルパス: 鏡までの空気を構成で変えると、往きの空気の状態の値になり（戻りは往路を戻る鏡が受け持つ）、
    /// 戻りの面の値・鏡の厚さは状態の値にしない
    #[test]
    fn a_multi_config_double_pass_zmx_splits_with_a_returning_mirror() {
        let tmp = std::env::temp_dir().join(format!("lb_gui_mce_dp_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let f = tmp.join("dp.zmx");
        let src =
            std::fs::read_to_string(root().join("tests/double_pass/P11_flat_double_pass.zmx"))
                .unwrap();
        std::fs::write(
            &f,
            format!(
                "{src}\nMNUM 2 1\n\
    THIC 3 1 20 0 0 0 1 1 1 0 0 \"\" 0\nTHIC 3 2 25 0 0 0 1 1 1 0 0 \"\" 0\n\
    THIC 4 1 -20 0 0 0 1 1 1 0 0 \"\" 0\nTHIC 4 2 -25 0 0 0 1 1 1 0 0 \"\" 0\n"
            ),
        )
        .unwrap();
        let glass = vec![root().join("tests/glass")];
        let r = lensbench_docedit::doc_from::zmx_doc(&f, &glass, &[]).map(|x| x.0);
        std::fs::remove_dir_all(&tmp).ok();
        let c = r.unwrap();
        let kinds: Vec<ElemKind> = kinds(&c);
        assert_eq!(kinds, [ElemKind::Lens, ElemKind::Mirror], "{kinds:?}");
        assert!(picks(&c)[1].mirror().back);
        assert_eq!(state_air(&c, &elems(&c)[0], "Config 2"), Some(25.0));
        assert_eq!(state_air(&c, &elems(&c)[1], "Config 2"), None);
    }
}
mod back_solve_tests {
    use lensbench_docedit::elem::prelude::*;

    use std::path::PathBuf;

    use super::super::doc_look::{kinds, picks, zmx};
    use lensbench_docedit::elem::ElemKind;
    // 往路を戻る鏡にまとめるダブルパスの、戻りの面のソルブ

    use lensbench_project::edit_ops::{BlockRef, SurfaceOp};

    /// 戻りの最後の面に厚さのソルブ（周辺光線の高さ）のある .zmx も往路を戻る鏡にまとめ、ソルブは往きの玉の面 0 の
    /// 復路の面（ブロックの面の back）の操作になる（split の中で元の系と同じことも確かめる）
    #[test]
    fn a_solve_on_a_return_face_folds_into_the_returning_mirror() {
        let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let glass = vec![root.join("tests/glass")];
        let c = zmx(&root.join("tests/double_pass/return_solve.zmx"), &glass);
        let kinds: Vec<ElemKind> = kinds(&c);
        assert_eq!(kinds, [ElemKind::Lens, ElemKind::Mirror], "{kinds:?}");
        assert!(picks(&c)[1].mirror().back);
        let e = picks(&c);
        let solves: Vec<&SurfaceOp> = e[0]
            .ops()
            .iter()
            .filter(|o| matches!(o, SurfaceOp::AddSolve(_)))
            .collect();
        assert_eq!(solves.len(), 1, "{:?}", e[0].ops());
        let SurfaceOp::AddSolve(q) = solves[0] else {
            unreachable!()
        };
        assert!(
            matches!(&q.surface, BlockRef::Block(f) if f.back && f.surface == 0),
            "{:?}",
            q.surface
        );
    }

    /// OpticStudio で作ったダブルパス（tests/double_pass/os_dp_*.zmx）: 往きの玉と往路を戻る鏡（傾けた鏡は座標ブレークの
    /// 傾きを鏡の傾きに）にまとまる。戻りの後のダミー面とその厚さのソルブは面の並びに残る（split の中で元の系と同じことも
    /// 確かめる）
    #[test]
    fn opticstudio_double_pass_samples_fold_into_the_returning_mirror() {
        let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let glass = vec![root.join("tests/glass")];
        for (f, tilt) in [("os_dp_singlet.zmx", 2.0), ("os_dp_return_solve.zmx", 0.0)] {
            let c = zmx(&root.join("tests/double_pass").join(f), &glass);
            let kinds: Vec<ElemKind> = kinds(&c);
            assert_eq!(
                kinds,
                [ElemKind::Lens, ElemKind::Mirror, ElemKind::Surfaces],
                "{f}"
            );
            assert!(picks(&c)[1].mirror().back, "{f}");
            assert_eq!(picks(&c)[1].mirror_tilt()[0], tilt, "{f}");
            assert!(
                picks(&c)[2]
                    .ops()
                    .iter()
                    .any(|o| matches!(o, SurfaceOp::AddSolve(_))),
                "{f}: {:?}",
                picks(&c)[2].ops()
            );
        }
    }
}
