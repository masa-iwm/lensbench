//! BS の経路・状態ごとのマルチコンフィグの .zmxの照合用の系を書く（tests/bs_configs の基準を作るとき用）
//!
//! cargo run --release -p lensbench-project --example bs_configs -- 出力のフォルダ
//!
//! 形だけの照合なので膜は外す。ガラスのカタログは LBSCH（試験の SCHOTT.AGF を OpticStudio の Glasscat に
//! LBSCH.AGF として入れたもの。OpticStudio の SCHOTT は N-BK7 などの値が試験のものと少し違う）
#![allow(clippy::unwrap_used, clippy::panic)] // 試験・例・組み立ての補助は panic で知らせる
use lensbench_core::System;
use lensbench_project::{expand, paths, Env, ExpandOpts, Project};
use std::path::{Path, PathBuf};

/// (名前, プロジェクトのファイル（リポジトリの根から）, 状態で並べるか（偽なら BS の経路）)
#[allow(unreachable_pub)] // 試験からも mod で読む
pub const CASES: [(&str, &str, bool); 9] = [
    ("cube", "tests/splitter/cube_T.json", false),
    ("plate", "tests/splitter/plate_T.json", false),
    ("plate_back", "tests/splitter/plate_back_R.json", false),
    ("tg", "tests/splitter/tg_TR.json", false),
    ("mich", "tests/splitter/mich_TR.json", false),
    ("p16", "examples/projects/P16_twyman_green.json", false),
    ("p6", "examples/projects/P6_states_focus_group.json", true),
    ("p7", "examples/projects/P7_zmx_groups.json", true),
    ("states", "tests/bs_configs/states.json", true),
];

/// 構成の名前と系
#[allow(unreachable_pub)]
pub fn systems(root: &Path, file: &str, states: bool) -> (Vec<String>, Vec<System>) {
    let txt = std::fs::read_to_string(root.join(file)).unwrap();
    let p = Project::from_json(&txt).unwrap();
    let base = root.join(file).parent().unwrap().to_path_buf();
    let env = Env {
        step_files: None,
        base,
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    };
    if states {
        let n: Vec<String> = p.state_names().iter().map(|x| x.to_string()).collect();
        let s = n
            .iter()
            .map(|x| {
                expand(&p.with_state(x).unwrap(), &env, &ExpandOpts::default())
                    .map(|x| x.system)
                    .unwrap()
            })
            .collect();
        (n, s)
    } else {
        let n = paths(&p, &env).unwrap();
        let s = n
            .iter()
            .map(|q| {
                expand(
                    &p,
                    &env,
                    &ExpandOpts {
                        path: Some(q),
                        ..Default::default()
                    },
                )
                .map(|x| (x.system, x.notes))
                .unwrap()
                .0
            })
            .collect();
        (n, s)
    }
}

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = PathBuf::from(std::env::args().nth(1).expect("出力のフォルダ"));
    std::fs::create_dir_all(&out).unwrap();
    let mut list = Vec::new();
    for (name, file, states) in CASES {
        let (names, mut ss) = systems(&root, file, states);
        for s in ss.iter_mut() {
            s.edit_raw(|rx| {
                rx.coating_file = None;
                for d in rx.surfaces.iter_mut() {
                    d.coat.clear();
                }
                for g in std::sync::Arc::make_mut(&mut rx.glasses).values_mut() {
                    if g.catalog.eq_ignore_ascii_case("SCHOTT") {
                        g.catalog = "LBSCH".into();
                    }
                }
                Ok(())
            })
            .unwrap();
        }
        lensbench_formats::zmx_write::save_configs(&out.join(format!("{name}.zmx")), &ss, &names)
            .unwrap();
        println!("{name}: {} 構成 {:?}", ss.len(), names);
        list.push(format!("  \"{name}\": {:?}", names));
    }
    std::fs::write(
        out.join("configs.json"),
        format!("{{\n{}\n}}\n", list.join(",\n")),
    )
    .unwrap();
}
