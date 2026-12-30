//! 3D のレイアウト図（`layout` の plane "3d"）の答え。網と光線は型のまま持ち、JSON（serve の結果）にするのは
//! 要求を運ぶときだけ（同じプロセスの GUI は型のまま、Web 版の画面はバイト列 [`Layout3d::to_bytes`] で受け取る）

use lensbench_core::System;
use lensbench_draw::layout::{LayoutData, MeshIn};
use lensbench_draw::rays::RayTag;
use lensbench_export::scene::{self, Scene};
use serde_json::{json, Value};

mod bytes;

/// 網の種類（[`Mesh3d::kind`]）
const KINDS: [&str; 8] = [
    "glass",
    "mirror",
    "mech",
    "image",
    "object",
    "paraxial",
    "sensor",
    "evaluation",
];

/// 3D のレイアウト図
#[derive(Debug, Clone, PartialEq)]
pub struct Layout3d {
    /// 立体・面・機構部品の網（立体、面、機構部品の順）
    pub meshes: Vec<Mesh3d>,
    /// 光線の折れ線（点が 2 つ以上のもの）
    pub rays: Vec<scene::RayPath>,
    /// 網と光線のほかの欄（`surfaces`・`units`・`configs`・`plane`、あれば `notes`・`color`・`hidden_rays`・`missing_faces`・`blocks`）
    pub rest: Value,
}

/// 1 つの網（座標は大域 [x, y, z] mm）
#[derive(Debug, Clone, PartialEq)]
pub struct Mesh3d {
    pub name: String,
    /// glass・mirror・mech・image・object・paraxial・sensor・evaluation（`KINDS`）
    pub kind: &'static str,
    /// 立体は前と後ろの面、面は 2 つとも同じ面の番号、機構部品は [0, 0]
    pub surfaces: [usize; 2],
    pub pos: Vec<[f64; 3]>,
    pub tris: Vec<[u32; 3]>,
}

impl Layout3d {
    /// 場面 `sc` を網にする（光線は折れ線のまま）。立体と面は面の番号を持ち、組合せの要素の選択に使う
    pub(super) fn build(s: &System, sc: &Scene, mech_detail: bool) -> Layout3d {
        use lensbench_export::mesh::{self, MeshKind};
        let o = mesh::Options3D {
            segments: 32,
            rings: 6,
            mech_detail: mech_detail.then(lensbench_cad::detail::details),
            ..Default::default()
        };
        // 立体と面だけ網に（光線は折れ線で別に）
        let only = Scene {
            name: sc.name.clone(),
            solids: sc.solids.clone(),
            plates: sc.plates.clone(),
            stops: Vec::new(),
            mechs: sc.mechs.clone(),
            rays: Vec::new(),
            fields: sc.fields,
            waves: sc.waves.clone(),
            configs: sc.configs.clone(),
            ports: Vec::new(),
            axes: Vec::new(),
            hidden_rays: 0,
        };
        let (ns, np) = (sc.solids.len(), sc.plates.len());
        let meshes = mesh::meshes(&only, &o, None)
            .into_iter()
            .enumerate()
            .map(|(i, m)| {
                let (surfaces, kind) = if i < ns {
                    let k = if m.kind == MeshKind::Mirror {
                        "mirror"
                    } else {
                        "glass"
                    };
                    ([sc.solids[i].front.surf, sc.solids[i].back.surf], k)
                } else if i >= ns + np {
                    ([0, 0], "mech")
                } else {
                    let pl = &sc.plates[i - ns];
                    let k = match pl.kind {
                        scene::PlateKind::Image => "image",
                        scene::PlateKind::Object => "object",
                        scene::PlateKind::Paraxial => "paraxial",
                        scene::PlateKind::Sensor => "sensor",
                        scene::PlateKind::Evaluation => "evaluation",
                    };
                    ([pl.face.surf, pl.face.surf], k)
                };
                Mesh3d {
                    name: m.name,
                    kind,
                    surfaces,
                    pos: m.pos,
                    tris: m.tris,
                }
            })
            .collect();
        let rays = sc
            .rays
            .iter()
            .filter(|r| r.points.len() >= 2)
            .cloned()
            .collect();
        let fr = s.frames();
        let surfaces: Vec<Value> = (0..s.surfaces.len())
            .map(|j| json!({ "vertex": fr.surf[j].map(|f| f.o), "stop": j == s.stop() }))
            .collect();
        let mut rest = json!({ "surfaces": surfaces, "units": super::layout::units_json(s), "configs": sc.configs, "plane": "3d" });
        // 詳しい形から除いた面の数（除いた面があるときだけ）
        let missing = o.mech_detail.map_or(0, |d| {
            (d.missing(&sc.mechs).iter()).map(|m| m.1).sum::<usize>()
        });
        if missing > 0 {
            rest["missing_faces"] = json!(missing);
        }
        Layout3d { meshes, rays, rest }
    }

    /// 図の形に読む（視野・波長の番号は JSON と同じ 1 始まりに）。JSON にした答えを [`LayoutData::parse`] で読んだものと同じ
    pub fn figure(&self) -> LayoutData {
        let meshes: Vec<MeshIn<'_>> = self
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
        let rays: Vec<(RayTag, &[[f64; 3]])> = self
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
        LayoutData::of_3d(&self.rest, &meshes, &rays)
    }

    /// serve の結果の JSON（座標は大域 [x, y, z] mm を平らに並べ、小数 4 桁（0.1 µm）に丸める）
    pub fn to_json(&self) -> Value {
        let r4 = |v: f64| (v * 1e4).round() / 1e4;
        let meshes: Vec<Value> = self
            .meshes
            .iter()
            .map(|m| {
                json!({
                    "name": m.name,
                    "kind": m.kind,
                    "surfaces": m.surfaces.map(super::layout::face_no),
                    "pos": m.pos.iter().flat_map(|p| p.map(r4)).collect::<Vec<_>>(),
                    "tris": m.tris.iter().flatten().collect::<Vec<_>>(),
                })
            })
            .collect();
        let rays: Vec<Value> = self
            .rays
            .iter()
            .map(|r| {
                let mut o = json!({
                    "field": r.field + 1, "wave": r.wave + 1, "cfg": r.cfg, "px": r.px, "py": r.py,
                    "pts": r.points.iter().map(|q| q.map(r4)).collect::<Vec<_>>(),
                });
                if let Some(k) = r.faint {
                    o["faint"] = json!(k);
                }
                o
            })
            .collect();
        // 網と光線を先に（前の serve の結果と同じ欄の順）
        let mut v = serde_json::Map::new();
        v.insert("meshes".into(), json!(meshes));
        v.insert("rays".into(), json!(rays));
        if let Value::Object(r) = &self.rest {
            v.extend(r.iter().map(|(k, x)| (k.clone(), x.clone())));
        }
        Value::Object(v)
    }
}
