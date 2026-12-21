//! serve の `layout` の返事を図の形に読んだもの（[`LayoutData`]）

use serde_json::Value;

use super::{block_spans, ports, spans_in, Solid};
use lensbench_docedit::elem::layout_json::pts;

/// serve の `layout` の結果
#[derive(Debug, Clone, Default)]
pub(crate) struct LayoutData {
    pub solids: Vec<Solid>,
    /// 像面・物体面などの線
    pub plates: Vec<(String, usize, Vec<[f64; 2]>)>,
    /// 機構部品の名前と、壁の断面の四角
    pub mechs: Vec<(String, Vec<Vec<[f64; 2]>>)>,
    /// 光線の色の番号（1 始まり。視野、構成を重ねたときは構成。機構部品に切られた後ろの部分は
    /// [`lensbench_draw::rays::FAINT`] の印付き）と点
    pub rays: Vec<(usize, Vec<[f64; 2]>)>,
    /// 重ねた構成の名前（2 つ以上のとき光線は構成ごとの色）
    pub configs: Vec<String>,
    /// 面の頂点 [z, y]
    pub vertices: Vec<Option<[f64; 2]>>,
    /// 光軸がブロック（プリズム）に入る点・出る点 [z, y]（面の番号、出る点か。serve の `ports`）。寸法線の端
    pub ports: Vec<(usize, bool, [f64; 2])>,
    pub stop: Option<usize>,
    /// 絞りの面の半径 [mm]（layout の surfaces の semi。無ければ組合せの epd/2）
    pub stop_semi: Option<f64>,
    /// id のあるブロック・群と、その往路の面の範囲（serve の `blocks`。要素の面の範囲は id でここから引く）
    pub blocks: Vec<(String, Vec<[usize; 2]>)>,
    /// xz 面の図（縦は x）。偏心・傾きの操作も x の向き
    pub xz: bool,
    /// 光路に沿って展開した図。光軸に沿う操作だけ（偏心・傾きは向きが裏返る区間があるので止める）
    pub unfold: bool,
    /// 3D 表示の場面（`plane: "3d"`）。このときの solids・rays は空
    pub d3: Option<std::sync::Arc<crate::view3d::Scene3>>,
    /// serve の返事そのもの（図のコピーメニューの JSON・表）
    pub reply: Reply,
}

/// serve の `layout` の返事そのもの: Web 版と断面図は JSON、同じプロセスの 3D の図は型のまま（JSON にするのは
/// コピーメニューで写すときだけ）
#[derive(Debug, Clone)]
pub(crate) enum Reply {
    Json(std::sync::Arc<Value>),
    D3(std::sync::Arc<lensbench_engine::Layout3d>),
}

impl Default for Reply {
    fn default() -> Self {
        Reply::Json(Default::default())
    }
}

impl LayoutData {
    /// [`LayoutData::parse`] して、返事そのものもコピー用に持つ（複製しない）
    pub(crate) fn from_value(v: Value) -> LayoutData {
        let mut d = LayoutData::parse(&v);
        d.reply = Reply::Json(std::sync::Arc::new(v));
        d
    }

    /// 返事を受け取る: 同じプロセスの 3D の図（`typed`）は JSON を通さずに場面へ、ほか（Web 版・断面図）は JSON `v` から
    pub(crate) fn from_answer(v: Value, typed: Option<lensbench_engine::Answer>) -> LayoutData {
        let Some(lensbench_engine::Answer::Layout3d(t)) = typed else {
            return LayoutData::from_value(v);
        };
        let by_cfg = t.rest["configs"].as_array().is_some_and(|c| c.len() > 1);
        let mut d = LayoutData::parse(&t.rest);
        // 像面などは網に（要素と面の対応に像面の番号が要る。JSON の網から読むときと同じ）
        d.plates = t
            .meshes
            .iter()
            .filter(|m| !matches!(m.kind, "glass" | "mirror"))
            .map(|m| (m.kind.to_string(), m.surfaces[0], Vec::new()))
            .collect();
        d.d3 = Some(std::sync::Arc::new(crate::view3d::scene_of(
            &t,
            t.rest["color"].as_str().unwrap_or_default(),
            by_cfg,
        )));
        d.reply = Reply::D3(std::sync::Arc::from(t));
        d
    }

    /// コピーメニューの JSON（serve の返事と同じ形）
    pub(crate) fn json(&self) -> std::sync::Arc<Value> {
        match &self.reply {
            Reply::Json(v) => v.clone(),
            Reply::D3(t) => std::sync::Arc::new(t.to_json()),
        }
    }

    pub(crate) fn parse(v: &Value) -> LayoutData {
        let arr = |k: &str| v[k].as_array().cloned().unwrap_or_default();
        let us = |x: &Value| x.as_u64().unwrap_or(0) as usize;
        let configs: Vec<String> = arr("configs")
            .iter()
            .map(|x| x.as_str().unwrap_or_default().to_string())
            .collect();
        let by_cfg = configs.len() > 1;
        let color = v["color"].as_str().unwrap_or_default();
        LayoutData {
            solids: arr("solids")
                .iter()
                .map(|s| Solid {
                    mirror: s["kind"] == "mirror",
                    surfaces: [us(&s["surfaces"][0]), us(&s["surfaces"][1])],
                    pts: pts(&s["pts"]),
                })
                .collect(),
            plates: arr("plates")
                .iter()
                .map(|p| {
                    (
                        p["kind"].as_str().unwrap_or_default().to_string(),
                        us(&p["surface"]),
                        pts(&p["pts"]),
                    )
                })
                // 3D: 像面などは網に（要素と面の対応に像面の番号が要る）
                .chain(
                    arr("meshes")
                        .iter()
                        .filter(|m| !matches!(m["kind"].as_str(), Some("glass" | "mirror")))
                        .map(|m| {
                            (
                                m["kind"].as_str().unwrap_or_default().to_string(),
                                us(&m["surfaces"][0]),
                                Vec::new(),
                            )
                        }),
                )
                .collect(),
            mechs: arr("mechs")
                .iter()
                .map(|m| {
                    (
                        m["name"].as_str().unwrap_or_default().to_string(),
                        m["quads"]
                            .as_array()
                            .map(|a| a.iter().map(pts).collect())
                            .unwrap_or_default(),
                    )
                })
                .collect(),
            // 3D の光線は場面（d3）に
            rays: arr(if v["plane"] == "3d" { "" } else { "rays" })
                .iter()
                .flat_map(|r| {
                    let tag = lensbench_draw::rays::RayTag::read(r);
                    let c = lensbench_draw::rays::ray_class(&tag, color, by_cfg);
                    lensbench_draw::rays::split_faint(tag.faint, c, pts(&r["pts"]))
                })
                .collect(),
            configs,
            vertices: arr("surfaces")
                .iter()
                .map(|s| ports::pt2(&s["vertex"]))
                .collect(),
            ports: ports::parse(v),
            stop: arr("surfaces").iter().position(|s| s["stop"] == true),
            stop_semi: arr("surfaces")
                .iter()
                .find(|s| s["stop"] == true)
                .and_then(|s| s["semi"].as_f64())
                .filter(|r| r.is_finite() && *r > 0.0),
            blocks: block_spans(v),
            xz: v["plane"] == "xz",
            unfold: v["unfold"] == true,
            // 型の 3D の答え（[`LayoutData::from_answer`]）は網が無く、場面を後で入れる
            d3: (v["plane"] == "3d" && v.get("meshes").is_some())
                .then(|| std::sync::Arc::new(crate::view3d::Scene3::parse(v, by_cfg))),
            reply: Default::default(),
        }
    }

    /// 要素ごとの面の範囲（最初・最後）。要素のブロックの id で serve の `blocks` から引く（前後の面からの推定は
    /// しない）。往路で同じブロックを 2 度通る系は、前の要素より後の通りを当てる
    pub(crate) fn spans_for(&self, ids: &[String], lead_stop: bool) -> Vec<Option<[usize; 2]>> {
        spans_in(&self.blocks, self.stop, ids, lead_stop)
    }

    /// 物体が最初の面より後ろ（虚物体）のとき、入る光を最初の面の前から描く。
    /// 光線の最初の点（後ろの物点）を、最初の面に当たる点から前へ物点までの距離の半分だけ伸ばした点に替え、物体面の線は消す
    pub(crate) fn virtual_object_from_front(&mut self) {
        let (Some(Some(o)), Some(Some(s1))) = (self.vertices.first(), self.vertices.get(1)) else {
            return;
        };
        let d = o[0] - s1[0];
        if d <= 1e-9 {
            return;
        }
        let len = 0.5 * d;
        for (c, p) in &mut self.rays {
            // 機構部品に切られた後ろの部分は物点から始まらない
            if p.len() < 2 || lensbench_draw::rays::class_of(*c).1 {
                continue;
            }
            let (a, b) = (p[0], p[1]);
            if (a[0] - b[0]).abs() < 1e-12 {
                continue;
            }
            let k = (a[1] - b[1]) / (a[0] - b[0]);
            p[0] = [b[0] - len, b[1] - k * len];
        }
        self.plates.retain(|x| x.0 != "object");
    }

    /// 像面の面の番号
    pub(crate) fn image_surface(&self) -> Option<usize> {
        self.plates.iter().find(|p| p.0 == "image").map(|p| p.1)
    }

    pub(super) fn image_vertex(&self) -> Option<[f64; 2]> {
        let (_, j, _) = self.plates.iter().find(|p| p.0 == "image")?;
        self.vertices.get(*j).copied().flatten()
    }
}
