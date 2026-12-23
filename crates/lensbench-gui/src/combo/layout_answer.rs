//! serve の `layout` の返事: 図の形に読んだもの（[`LayoutData`]）と、返事そのもの

use lensbench_draw::layout::LayoutData;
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

/// serve の `layout` の返事そのもの: 断面図は JSON、3D の図は型のまま（JSON にするのはコピーメニューで写すときだけ）
#[derive(Debug, Clone)]
enum Reply {
    Json(Arc<Value>),
    D3(Arc<Layout3d>),
}

impl LayoutAnswer {
    /// 返事を受け取る: 3D の図（`typed`）は JSON を通さずに場面へ、断面図は JSON `v` から。
    /// 返事そのものは複製しない
    pub(crate) fn new(v: Value, typed: Option<Answer>) -> LayoutAnswer {
        match typed {
            Some(Answer::Layout3d(t)) => LayoutAnswer {
                data: t.figure(),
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
