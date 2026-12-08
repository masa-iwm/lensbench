//! 試験の系の組み立て: BS と鏡の輪（lensbench-project の join と lensbench-nsc の試験で共用。lensbench-nsc は `#[path]` で読む）

use lensbench_project::Project;

/// BS1 から出て鏡 3 枚の輪を回り BS1 へ戻る系。t の腕は口 B から出て口 port_t へ、r の腕（あれば）は口 C から出て
/// 口 B へ戻る。s は鏡の傾きの符号（+1 で輪は +y の側、−1 で −y の側）。輪の辺は BS の中心の高さで閉じる長さ
pub(crate) fn ring(s: f64, port_t: &str, with_r_loop: bool) -> Project {
    let m = |id: &str, a: f64| {
        format!(
            r#"{{"type": "mirror", "id": "{id}", "fold": [{a}, 0], "surface": {{ "semi": 15 }} }}"#
        )
    };
    let air = |t: f64| format!(r#"{{"type": "air", "t": {t}}}"#);
    let t = [
        air(45.0),
        m("M1", 45.0 * s),
        air(50.0),
        m("M2", 45.0 * s),
        air(50.0),
        m("M3", 45.0 * s),
        air(45.0),
        format!(r#"{{"type": "join", "splitter": "BS1", "port": "{port_t}"}}"#),
    ]
    .join(", ");
    let r = if with_r_loop {
        [
            air(45.0),
            m("N1", -45.0 * s),
            air(50.0),
            m("N2", -45.0 * s),
            air(50.0),
            m("N3", -45.0 * s),
            air(45.0),
            r#"{"type": "join", "splitter": "BS1", "port": "b"}"#.to_string(),
        ]
        .join(", ")
    } else {
        air(20.0)
    };
    let txt = format!(
        r#"{{"wavelengths": [{{"um": 0.6328}}], "glass_catalogs": ["SCHOTT"], "aperture": {{"type": "epd", "value": 4}},
          "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 20}},
            {{"type": "splitter", "id": "BS1", "form": "cube", "size": 10, "thickness": 3, "glass": "N-BK7", "semi": 12,
              "ports": {{"b": [{t}], "c": [{r}], "d": [{}]}}}}]}}"#,
        air(20.0)
    );
    Project::from_json(&txt).unwrap()
}
