//! ビームスプリッタのあるプロジェクトのゴーストの一覧（系を 2 つに区切って追う）が、1 組ずつ展開した系と同じ

use lensbench_analysis::ghost;
use lensbench_core::coating::Coatings;
use lensbench_project::scene::expansions;
use lensbench_project::{Env, Project};
use std::path::PathBuf;

/// 45° の膜で反射すると光軸が横へ出るので、反射する 2 面の後の光の向きは、もう 1 つの面が膜か玉かで変わる。
/// 近軸の量は同じビット、強度は丸めの差まで
#[test]
fn the_survey_matches_one_unfolded_system_per_pair() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let glass = [root.join("tests/glass")];
    let mut checked = 0;
    for name in ["P16_", "P21_", "P25_", "P27_"] {
        let f = std::fs::read_dir(root.join("examples/projects"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.file_name().unwrap().to_string_lossy().starts_with(name))
            .unwrap();
        let env = Env::for_file(&f, &glass, None);
        for (path, x) in expansions(&Project::load(&f).unwrap(), &env).unwrap() {
            let s = &x.system;
            let co = Coatings::default();
            let fast = ghost::survey(s, 1, s.image(), &co).unwrap();
            let slow = ghost::survey_unfolded(s, 1, s.image(), &co).unwrap();
            assert_eq!(fast.len(), slow.len());
            for (f, g) in fast.iter().zip(&slow) {
                let (p, q) = (&f.par, &g.par);
                let at = format!("{name} {path} {}-{}", q.a, q.b);
                let bits = |p: &ghost::GhostParaxial| {
                    [p.marginal_y, p.marginal_u, p.focus, p.wfno].map(f64::to_bits)
                };
                assert_eq!((p.a, p.b, bits(p)), (q.a, q.b, bits(q)), "{at}");
                match (&f.intensity, &g.intensity) {
                    (Ok(x), Ok(y)) => assert!((x - y).abs() <= 1e-12 * y.abs(), "{at}: {x} {y}"),
                    (x, y) => assert_eq!(x, y, "{at}"),
                }
                checked += 1;
            }
        }
    }
    assert!(checked > 100, "{checked}");
}
