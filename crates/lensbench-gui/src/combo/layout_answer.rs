//! serve の `layout` の返事: 図の形に読んだもの（[`LayoutData`]）と、返事そのもの

use lensbench_draw::layout::{LayoutData, MeshIn};
use lensbench_draw::rays::RayTag;
use lensbench_engine::{Answer, Layout3d};
use serde_json::Value;
use std::sync::Arc;

/// serve の `layout` の返事
#[derive(Debug, Clone)]
pub(crate) struct LayoutAnswer {
    pub data: LayoutData,
    /// 返事そのもの（図のコピーメニューの JSON・表）
    reply: Reply,
}

/// serve の `layout` の返事そのもの: Web 版と断面図は JSON、同じプロセスの 3D の図は型のまま（JSON にするのは
/// コピーメニューで写すときだけ）
#[derive(Debug, Clone)]
enum Reply {
    Json(Arc<Value>),
    D3(Arc<Layout3d>),
}

impl LayoutAnswer {
    /// 返事を受け取る: 同じプロセスの 3D の図（`typed`）は JSON を通さずに場面へ、ほか（Web 版・断面図）は JSON `v` から。
    /// 返事そのものは複製しない
    pub(crate) fn new(v: Value, typed: Option<Answer>) -> LayoutAnswer {
        match typed {
            Some(Answer::Layout3d(t)) => LayoutAnswer {
                data: read_3d(&t),
                reply: Reply::D3(Arc::from(t)),
            },
            _ => LayoutAnswer {
                data: LayoutData::parse(&v),
                reply: Reply::Json(Arc::new(v)),
            },
        }
    }

    /// コピーメニューの JSON（serve の返事と同じ形）
    pub(crate) fn json(&self) -> Arc<Value> {
        match &self.reply {
            Reply::Json(v) => v.clone(),
            Reply::D3(t) => Arc::new(t.to_json()),
        }
    }
}

/// 型のままの 3D の図を読む（視野・波長の番号は JSON と同じ 1 始まりに）
fn read_3d(t: &Layout3d) -> LayoutData {
    let meshes: Vec<MeshIn<'_>> = t
        .meshes
        .iter()
        .map(|m| MeshIn {
            kind: m.kind,
            name: &m.name,
            surfaces: m.surfaces,
            pos: &m.pos,
            tris: &m.tris,
        })
        .collect();
    let rays: Vec<(RayTag, &[[f64; 3]])> = t
        .rays
        .iter()
        .map(|r| {
            let tag = RayTag {
                field: r.field + 1,
                wave: r.wave + 1,
                cfg: r.cfg,
                faint: r.faint,
            };
            (tag, r.points.as_slice())
        })
        .collect();
    LayoutData::of_3d(&t.rest, &meshes, &rays)
}
