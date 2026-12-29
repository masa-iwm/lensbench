//! serve の `layout` の返事を図の形に読んだもの（[`LayoutData`]）。2D・3D・カタログの下見の図が読む

use serde_json::Value;

use crate::axis_points::{self, AxisPoint};
use crate::blocks::{block_spans, pts, spans_in};
use crate::rays::{self, RayTag};
use crate::shapes::{Ray2, Shapes};
use crate::view2d::{Gap, Solid};
use crate::view3d::{Kind, Mesh3, Scene3};

/// 面を出た後の光軸の向き [z, y, 図の面に垂直な成分] と、次の面まで進む長さ [mm]
pub type AxisStep = ([f64; 3], f64);

/// 図の形に読んだ serve の `layout` の返事
#[derive(Debug, Clone, Default)]
pub struct LayoutData {
    pub solids: Shapes<Solid>,
    /// 像面・物体面などの線
    pub plates: Vec<(String, usize, Vec<[f64; 2]>)>,
    /// 機構部品の名前と、壁の断面の四角
    pub mechs: Vec<(String, Vec<Vec<[f64; 2]>>)>,
    /// 光線の色の番号（1 始まり。視野、構成を重ねたときは構成。機構部品に切られた後ろの部分は
    /// [`crate::rays::FAINT`] の印付き）と点
    pub rays: Shapes<Ray2>,
    /// 重ねた構成の名前（2 つ以上のとき光線は構成ごとの色）
    pub configs: Vec<String>,
    /// 途中で止まるので描いていない光線の数（serve の `hidden_rays`）
    pub hidden_rays: usize,
    /// 光軸の上の点（焦点・瞳など。2D だけ。serve の `points`）
    pub points: Vec<AxisPoint>,
    /// 面の頂点 [z, y]
    pub vertices: Vec<Option<[f64; 2]>>,
    /// 面の頂点の、図の面に垂直な座標 [mm]（yz 面なら x）
    pub depths: Vec<f64>,
    /// 光軸がブロック（プリズム）に入る点・出る点 [z, y, 図の面に垂直な座標]（面の番号、出る点か。serve の `ports`）。寸法線の端
    pub ports: Vec<(usize, bool, [f64; 3])>,
    /// 面ごとの、その面を出た後の光軸の向き（serve の `axis`。[z, y, 図の面に垂直な成分] の単位ベクトル）と進む長さ [mm]
    pub axes: Vec<Option<AxisStep>>,
    pub stop: Option<usize>,
    /// 絞りの面の半径 [mm]（layout の surfaces の semi。無ければ組合せの epd/2）
    pub stop_semi: Option<f64>,
    /// id のあるブロック・群と、その往路の面の範囲（serve の `blocks`。要素の面の範囲は id でここから引く）
    pub blocks: Vec<(String, Vec<[usize; 2]>)>,
    /// xz 面の図（縦は x）。偏心・傾きの操作も x の向き
    pub xz: bool,
    /// 光路に沿って展開した図。光軸に沿う操作だけ（偏心・傾きは向きが裏返る区間があるので止める）
    pub unfold: bool,
    /// 薄く重ねる玉・ミラーの外形（動きの両端の位置）。返事には無く、画面が足す。全体表示の範囲にも入れる
    pub ends: std::sync::Arc<Vec<Vec<[f64; 2]>>>,
    /// 3D 表示の場面（`plane: "3d"`）。このときの solids・rays は空
    pub d3: Option<std::sync::Arc<Scene3>>,
}

/// 今の系に無い面の番号（重ねた別の構成だけにある立体・面。JSON では null）
pub const NO_SURF: usize = u32::MAX as usize;

/// 型のままの 3D の答えの網（座標は大域 [x, y, z] mm）
#[derive(Debug, Clone, Copy)]
pub struct MeshIn<'a> {
    /// glass・mirror・mech・image・object・paraxial・sensor
    pub kind: &'a str,
    pub name: &'a str,
    pub surfaces: [usize; 2],
    pub pos: &'a [[f64; 3]],
    pub tris: &'a [[u32; 3]],
}

impl LayoutData {
    /// JSON を通さない 3D の答えから: 網 `meshes`、光線 `rays`（色分けの欄と点）と、ほかの欄 `rest`（`layout` の返事と
    /// 同じ形）。JSON にした答えを [`LayoutData::parse`] で読んだものと同じ
    pub fn of_3d(
        rest: &Value,
        meshes: &[MeshIn<'_>],
        rays: &[(RayTag, &[[f64; 3]])],
    ) -> LayoutData {
        let by_cfg = rest["configs"].as_array().is_some_and(|c| c.len() > 1);
        let color = rest["color"].as_str().unwrap_or_default();
        let mut d = LayoutData::parse(rest);
        // 像面などは網に（要素と面の対応に像面の番号が要る。JSON の網から読むときと同じ）
        d.plates = meshes
            .iter()
            .filter(|m| !matches!(m.kind, "glass" | "mirror"))
            .map(|m| (m.kind.to_string(), m.surfaces[0], Vec::new()))
            .collect();
        let f = |p: &[f64; 3]| p.map(|x| x as f32);
        let meshes = meshes
            .iter()
            .map(|m| Mesh3 {
                kind: Kind::of(m.kind),
                name: m.name.to_string(),
                surfaces: m.surfaces,
                pos: m.pos.iter().map(f).collect(),
                tris: m
                    .tris
                    .iter()
                    .filter(|c| c.iter().all(|&i| (i as usize) < m.pos.len()))
                    .copied()
                    .collect(),
            })
            .collect();
        let rays = rays
            .iter()
            .flat_map(|(tag, pts)| {
                let c = rays::ray_class(tag, color, by_cfg);
                rays::split_faint(tag.faint, c, pts.iter().map(f).collect())
            })
            .collect();
        d.d3 = Some(std::sync::Arc::new(Scene3 {
            hidden_rays: d.hidden_rays,
            missing_faces: rest["missing_faces"].as_u64().unwrap_or(0) as usize,
            ..Scene3::new(meshes, rays)
        }));
        d
    }

    /// serve の `layout` の返事（JSON）から
    pub fn parse(v: &Value) -> LayoutData {
        let arr = |k: &str| v[k].as_array().cloned().unwrap_or_default();
        // 番号の無い面（重ねた別の構成だけにある面）は、どの面でもない番号に
        let us = |x: &Value| x.as_u64().map_or(NO_SURF, |j| j as usize);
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
                    let tag = RayTag::read(r);
                    let c = rays::ray_class(&tag, color, by_cfg);
                    rays::split_faint(tag.faint, c, pts(&r["pts"]))
                })
                .collect(),
            configs,
            hidden_rays: v["hidden_rays"].as_u64().unwrap_or(0) as usize,
            points: axis_points::parse(&v["points"]),
            vertices: arr("surfaces").iter().map(|s| pt2(&s["vertex"])).collect(),
            depths: arr("surfaces")
                .iter()
                .map(|s| s["depth"].as_f64().unwrap_or(0.0))
                .collect(),
            ports: ports(v),
            axes: arr("surfaces")
                .iter()
                .map(|s| {
                    // 無限遠の物体の厚さは JSON では null
                    let len = s["t"].as_f64().map_or(f64::INFINITY, f64::abs);
                    let u = &s["axis"];
                    Some(([u[0].as_f64()?, u[1].as_f64()?, u[2].as_f64()?], len))
                })
                .collect(),
            stop: arr("surfaces").iter().position(|s| s["stop"] == true),
            stop_semi: arr("surfaces")
                .iter()
                .find(|s| s["stop"] == true)
                .and_then(|s| s["semi"].as_f64())
                .filter(|r| r.is_finite() && *r > 0.0),
            blocks: block_spans(v),
            xz: v["plane"] == "xz",
            unfold: v["unfold"] == true,
            ends: Default::default(),
            // 型の 3D の答え（[`LayoutData::of_3d`]）は網が無く、場面を後で入れる
            d3: (v["plane"] == "3d" && v.get("meshes").is_some())
                .then(|| std::sync::Arc::new(Scene3::parse(v, by_cfg))),
        }
    }

    /// 要素ごとの面の範囲（最初・最後）。要素のブロックの id で serve の `blocks` から引く（前後の面からの推定は
    /// しない）。往路で同じブロックを 2 度通る系は、前の要素より後の通りを当てる
    pub fn spans_for(&self, ids: &[String], lead_stop: bool) -> Vec<Option<[usize; 2]>> {
        spans_in(&self.blocks, self.stop, ids, lead_stop)
    }

    /// 物体が最初の面より後ろ（虚物体）のとき、入る光を最初の面の前から描く。
    /// 光線の最初の点（後ろの物点）を、最初の面に当たる点から前へ物点までの距離の半分だけ伸ばした点に替え、物体面の線は消す
    pub fn virtual_object_from_front(&mut self) {
        let (Some(Some(o)), Some(Some(s1))) = (self.vertices.first(), self.vertices.get(1)) else {
            return;
        };
        let d = o[0] - s1[0];
        if d <= 1e-9 {
            return;
        }
        let len = 0.5 * d;
        for (c, p) in self.rays.items_mut() {
            // 機構部品に切られた後ろの部分は物点から始まらない
            if p.len() < 2 || rays::class_of(*c).1 {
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
    pub fn image_surface(&self) -> Option<usize> {
        self.plates.iter().find(|p| p.0 == "image").map(|p| p.1)
    }

    /// 面 j の点 a から面 k の点 b までの間隔 g の寸法線（点は [`LayoutData::port`]・[`LayoutData::vertex`]）。光軸の
    /// 向きは、間でいちばん長く進む区間のもの（要素の置き方の偏心・傾きで傾かない）
    pub fn gap(
        &self,
        g: usize,
        (j, a): (usize, [f64; 3]),
        (k, b): (usize, [f64; 3]),
    ) -> Option<Gap> {
        let steps = self.axes.get(j..k)?.iter().flatten();
        let u = steps.max_by(|a, b| a.1.total_cmp(&b.1))?.0;
        // 長さは 3 次元で測る（図の面に斜めの光軸では、偏心の写りが光軸の写りの向きの成分を持つ）
        let len: f64 = (0..3).map(|i| (b[i] - a[i]) * u[i]).sum();
        Some(Gap {
            g,
            a: [a[0], a[1]],
            b: [b[0], b[1]],
            along: [u[0] * len, u[1] * len],
            cut: false,
        })
    }

    /// 物体面から面 k の点 b（最初の要素）までの寸法線 g。図が物体面を描いていないとき（遠い物体・虚物体）は、入って
    /// 来る光線を描いた所から始めて、途中で切った印を付ける
    pub fn object_gap(&self, g: usize, (k, b): (usize, [f64; 3])) -> Option<Gap> {
        let full = self.vertex(0).and_then(|a| self.gap(g, (0, a), (k, b)))?;
        let u = self.axes.first().copied().flatten()?.0;
        let ahead = full.along[0] * u[0] + full.along[1] * u[1] >= 0.0;
        if ahead && self.plates.iter().any(|p| p.0 == "object") {
            return Some(full);
        }
        // 光線の始まりのうち、いちばん手前まで
        let len = (self.rays.iter())
            .filter(|r| !rays::class_of(r.0).1)
            .filter_map(|r| r.1.first())
            .map(|p| (b[0] - p[0]) * u[0] + (b[1] - p[1]) * u[1])
            .fold(1e-3, f64::max);
        let along = [u[0] * len, u[1] * len];
        Some(Gap {
            a: [b[0] - along[0], b[1] - along[1]],
            along,
            cut: true,
            ..full
        })
    }

    /// 面 j の頂点 [z, y, 図の面に垂直な座標]
    pub fn vertex(&self, j: usize) -> Option<[f64; 3]> {
        let [h, v] = self.vertices.get(j).copied().flatten()?;
        Some([h, v, self.depths.get(j).copied().unwrap_or(0.0)])
    }

    /// 光軸が面の範囲 sp の要素に入る点（出る点）。プリズムは基準の点、ほかは最初（最後）の面の頂点
    pub fn port(&self, sp: [usize; 2], out: bool) -> Option<[f64; 3]> {
        self.ports
            .iter()
            .find(|(j, o, _)| *o == out && (sp[0]..=sp[1]).contains(j))
            .map(|x| x.2)
            .or_else(|| self.vertex(if out { sp[1] } else { sp[0] }))
    }
}

/// 点 [z, y]（3D の点 [x, y, z] は [z, y] に）
fn pt2(v: &Value) -> Option<[f64; 2]> {
    let a = v.as_array()?;
    if a.len() == 3 {
        Some([a[2].as_f64()?, a[1].as_f64()?])
    } else {
        Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])
    }
}

/// serve の `ports`: (面の番号, 出る点か, 点)
fn ports(v: &Value) -> Vec<(usize, bool, [f64; 3])> {
    v["ports"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|q| {
            let j = q["surface"].as_u64()? as usize;
            let [h, v] = pt2(&q["pt"])?;
            Some((j, q["out"] == true, [h, v, q["depth"].as_f64()?]))
        })
        .collect()
}
