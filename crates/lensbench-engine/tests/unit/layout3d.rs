//! `lensbench_engine::Layout3d` のバイト列（Web 版の受け渡し）の試験

use lensbench_engine::session::{Layout3d, Mesh3d};
use lensbench_export::scene::RayPath;
use serde_json::json;

fn sample() -> Layout3d {
    let ray = RayPath {
        field: 1,
        wave: 2,
        px: 0.1,
        py: -0.7,
        points: vec![[0.0, 1.0 / 3.0, -5.0], [1e-9, 2.0, 12345.678901]],
        vig: 3,
        err: 4,
        cfg: 5,
        faint: Some(1),
    };
    let mesh = |kind| Mesh3d {
        name: format!("{kind} レンズ"),
        kind,
        surfaces: [1, 2],
        pos: vec![[0.1, 0.2, 0.3], [f64::MIN_POSITIVE, -1.0, 1e6], [0.0; 3]],
        tris: vec![[0, 1, 2], [2, 1, 0]],
    };
    let kinds = [
        "glass", "mirror", "mech", "image", "object", "paraxial", "sensor",
    ];
    Layout3d {
        meshes: kinds.map(mesh).to_vec(),
        rays: vec![
            ray.clone(),
            RayPath {
                faint: None,
                points: Vec::new(),
                ..ray
            },
        ],
        rest: json!({ "plane": "3d", "surfaces": [{ "vertex": [0.0, 0.1, null], "stop": true }] }),
    }
}

#[test]
fn bytes_give_back_the_same_layout() {
    let l = sample();
    assert_eq!(Layout3d::from_bytes(&l.to_bytes()).unwrap(), l);
    let none = Layout3d {
        meshes: Vec::new(),
        rays: Vec::new(),
        rest: json!({}),
    };
    assert_eq!(Layout3d::from_bytes(&none.to_bytes()).unwrap(), none);
}

#[test]
fn broken_bytes_are_errors() {
    let b = sample().to_bytes();
    for n in 0..b.len() {
        assert!(Layout3d::from_bytes(&b[..n]).is_err(), "{n}");
    }
    assert!(Layout3d::from_bytes(&[&b[..], &[0]].concat()).is_err());
    let odd = Layout3d {
        meshes: vec![Mesh3d {
            kind: "cloud",
            ..sample().meshes.remove(0)
        }],
        ..sample()
    };
    assert!(Layout3d::from_bytes(&odd.to_bytes()).is_err());
}
