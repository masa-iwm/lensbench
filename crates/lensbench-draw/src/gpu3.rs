//! 3D のレイアウトを GPU で描くための、ツールキットと GPU の口に依らない所。
//!
//! - [`Batch`] は場面の網と光線を頂点の束にしたもの。場面・色・選択（[`Look`]）が変わったときだけ作って GPU に置く
//! - [`Batch::order`] は見る向きで決まる塗る順（三角形の番号の並び）。正射影なので順は向きだけで決まり、
//!   動かす・拡大するだけなら並べ直さない。回したときだけ並べ直して番号の束を送る
//! - [`xform`] は頂点を図の矩形へ写す値（そのフレームの uniform）
//! - [`GLSL_VERTEX`]・[`GLSL_FRAGMENT`] は頂点を写して塗る陰の付け方（GLSL 1.40 と GLSL ES 3.00 に共通の書き方。
//!   版の行は当て板が前に足す）。[`WGSL`] は同じ式を WGSL で書いたもの（wgpu・WebGPU の当て板が使う。uniform の
//!   中身は [`Xform::uniforms`]）。片方の式を変えたら、もう片方も同じに変える
//!
//! 絵は [`crate::view3d::frame`]（CPU で形を並べる描き手）と同じ: 網はどれも半透明なので深度は使わず、三角形と
//! 光線の短い線分を、重心の深さで遠い順に塗る。陰の付け方・色の丸め・線の縁のぼかし（1 px）もそろえる。

use crate::stray::StrayLines;
use crate::view3d::{inner, pieces, unit_normal, Cam, Look, Scene3, RAY_WIDTH};

/// 1 つの頂点の大きさ [byte]
///
/// 並び（little endian）: 位置 `a_pos` f32×3（場面の真ん中からの差）、色 `a_color` u8×4（三角形は premultiply して
/// いない色、光線は premultiplied）、`a_aux` i16×4 を −1〜1 に直したもの（光線は線分の向き（長さ 1）と、線分の片側を
/// 表す符号つきの太さ [点] の 1/[`WIDTH_SCALE`]。三角形は 0）。網の頂点は三角形どうしで分け合い、三角形の法線は
/// 塗るときに画素の微分で求める
pub const VERT_BYTES: usize = 24;

/// `a_aux` の 4 つ目に入れる太さの縮め方（太さ [点] / これ が −1〜1 に入る。[`GLSL_VERTEX`]・[`WGSL`] の `8.0` と同じ）
pub const WIDTH_SCALE: f32 = 8.0;

/// 頂点の属性の型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attr {
    F32,
    /// u8 を 0〜1 に
    U8Norm,
    /// i16 を −1〜1 に
    I16Norm,
}

/// 頂点の属性: 名前、成分の数、型、byte の位置（[`WGSL`] の `@location` はこの並びの番号）
pub const ATTRIBUTES: [(&str, i32, Attr, i32); 3] = [
    ("a_pos", 3, Attr::F32, 0),
    ("a_color", 4, Attr::U8Norm, 12),
    ("a_aux", 4, Attr::I16Norm, 16),
];

/// GPU に置く頂点の束
#[derive(Debug, Clone, Default)]
pub struct Batch {
    /// 頂点（[`VERT_BYTES`] ずつ）
    pub verts: Vec<u8>,
    /// 塗る形ごとの頂点の番号。三角形は 3 つ、光線の線分は最初の頂点（続く 4 つの頂点で 2 つの三角形）
    prims: Vec<[u32; 3]>,
    quad: Vec<bool>,
    /// 塗る形の重心（場面の真ん中からの差）。並べる順を決める
    centers: Vec<[f32; 3]>,
}

impl Batch {
    /// 場面 `sc` を塗り `look` で頂点にする（`stray` はレイアウトに重ねる枝の折れ線、`look.stray` と同じ順）
    pub fn new(sc: &Scene3, look: &Look, stray: &StrayLines) -> Batch {
        let tris: usize = sc.meshes.iter().map(|m| m.tris.len()).sum();
        let verts: usize = sc.meshes.iter().map(|m| m.pos.len()).sum();
        let mut b = Batch::default();
        b.verts.reserve(verts * VERT_BYTES);
        b.prims.reserve(tris);
        b.quad.reserve(tris);
        b.centers.reserve(tris);
        let rel = |p: [f32; 3]| [0, 1, 2].map(|i| p[i] - sc.center[i]);
        for (m, paint) in sc.meshes.iter().zip(&look.meshes) {
            let c = paint.color;
            let color = [c.r(), c.g(), c.b(), paint.alpha];
            let base = b.len() as u32;
            let pos: Vec<[f32; 3]> = m.pos.iter().map(|&p| rel(p)).collect();
            for &p in &pos {
                b.push(p, color, [0.0; 3], 0.0);
            }
            for t in &m.tris {
                let [a, bb, cc] = t.map(|i| pos[i as usize]);
                // 面積の無い三角形は塗らない（CPU の描き手と同じ）
                if unit_normal(a, bb, cc).is_none() {
                    continue;
                }
                b.prims.push(t.map(|i| base + i));
                b.quad.push(false);
                b.centers
                    .push([0, 1, 2].map(|i| (a[i] + bb[i] + cc[i]) / 3.0));
            }
        }
        for (col, dash, pts) in look.lines(sc, stray) {
            for (p0, p1) in pieces(sc, pts, dash) {
                let (p0, p1) = (rel(p0), rel(p1));
                let d = [0, 1, 2].map(|i| p1[i] - p0[i]);
                let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                let d = if l > 0.0 { d.map(|x| x / l) } else { [0.0; 3] };
                let v = b.len() as u32;
                b.prims.push([v, v, v]);
                b.quad.push(true);
                b.centers.push([0, 1, 2].map(|i| (p0[i] + p1[i]) / 2.0));
                // 片側（+）が 0 と 2、反対側（−）が 1 と 3
                for (p, w) in [
                    (p0, RAY_WIDTH),
                    (p0, -RAY_WIDTH),
                    (p1, RAY_WIDTH),
                    (p1, -RAY_WIDTH),
                ] {
                    b.push(p, col.0, d, w);
                }
            }
        }
        b
    }

    fn push(&mut self, p: [f32; 3], color: [u8; 4], dir: [f32; 3], w: f32) {
        let mut v = [0u8; VERT_BYTES];
        for (k, x) in p.iter().enumerate() {
            v[4 * k..4 * k + 4].copy_from_slice(&x.to_le_bytes());
        }
        v[12..16].copy_from_slice(&color);
        for (k, x) in dir.iter().chain([w / WIDTH_SCALE].iter()).enumerate() {
            let q = (x.clamp(-1.0, 1.0) * 32767.0).round() as i16;
            v[16 + 2 * k..18 + 2 * k].copy_from_slice(&q.to_le_bytes());
        }
        self.verts.extend_from_slice(&v);
    }

    /// 頂点の数
    pub fn len(&self) -> usize {
        self.verts.len() / VERT_BYTES
    }

    pub fn is_empty(&self) -> bool {
        self.verts.is_empty()
    }

    /// 向き `cam` で遠い順に塗る三角形の頂点の番号（3 つずつ）。同じ深さなら作った順（[`crate::view3d::frame`] の
    /// 安定な並べ替えと同じ）
    pub fn order(&self, cam: &Cam) -> Vec<u32> {
        let z = [0, 1, 2].map(|i| {
            let mut e = [0.0f32; 3];
            e[i] = 1.0;
            cam.view(e)[2]
        });
        let keys: Vec<u32> = self
            .centers
            .iter()
            .map(|c| sortable(c[0] * z[0] + c[1] * z[1] + c[2] * z[2]))
            .collect();
        let quads = self.quad.iter().filter(|q| **q).count();
        let mut out = Vec::with_capacity(3 * (self.prims.len() + quads));
        for k in radix_order(&keys) {
            let t = self.prims[k as usize];
            if self.quad[k as usize] {
                let v = t[0];
                out.extend_from_slice(&[v, v + 2, v + 3, v, v + 3, v + 1]);
            } else {
                out.extend_from_slice(&t);
            }
        }
        out
    }
}

/// 頂点を図へ写す値（そのフレームの uniform）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Xform {
    /// 場面の座標（真ん中からの差）を見る座標 [右, 上, 手前] に回す行列（列優先、`u_rot`）
    pub rot: [f32; 9],
    /// 見る座標の右・上から GPU の正規化した座標へ: `x·[0] + [2]`、`y·[1] + [3]`（`u_ndc`）
    pub ndc: [f32; 4],
    /// 光の向き（見る座標、長さ 1。`u_light`）
    pub light: [f32; 3],
}

impl Xform {
    /// [`WGSL`] の uniform `U` の中身（`U` と同じ並び。mat3x3 の列は 16 byte おき）。`px` は図の大きさ [画素]、`ppp` は
    /// 1 点あたりの画素の数
    pub fn uniforms(&self, px: [f32; 2], ppp: f32) -> [f32; 24] {
        let r = &self.rot;
        let n = &self.ndc;
        let l = &self.light;
        [
            r[0], r[1], r[2], 0.0, //
            r[3], r[4], r[5], 0.0, //
            r[6], r[7], r[8], 0.0, //
            n[0], n[1], n[2], n[3], //
            l[0], l[1], l[2], 0.0, //
            px[0], px[1], ppp, 0.0,
        ]
    }
}

/// 大きさ `size` [点] の図に、場面 `sc` を向き `cam` で写す値（[`crate::view3d::frame`] の写し方と同じ）
pub fn xform(sc: &Scene3, cam: &Cam, size: [f32; 2]) -> Xform {
    let s = cam.scale(inner(size), sc.half, sc.radius);
    let c0 = [
        size[0] / 2.0 + cam.pan[0] * s * sc.radius,
        size[1] / 2.0 + cam.pan[1] * s * sc.radius,
    ];
    let (w, h) = (size[0].max(1.0), size[1].max(1.0));
    let mut rot = [0.0f32; 9];
    for j in 0..3 {
        let mut e = [0.0f32; 3];
        e[j] = 1.0;
        let v = cam.view(e);
        rot[3 * j..3 * j + 3].copy_from_slice(&v);
    }
    Xform {
        rot,
        ndc: [
            2.0 * s / w,
            2.0 * s / h,
            2.0 * c0[0] / w - 1.0,
            1.0 - 2.0 * c0[1] / h,
        ],
        light: crate::view3d::light(),
    }
}

/// 頂点の陰の付け方（`u_px` は図の大きさ [画素]、`u_ppp` は 1 点あたりの画素の数）。光線の線分は画面の上で太さの
/// 分だけ横へ広げ、縁の 1 px をぼかす（egui の線と同じ）。三角形の陰は塗るときに（[`GLSL_FRAGMENT`]）
pub const GLSL_VERTEX: &str = r#"
uniform mat3 u_rot;
uniform vec4 u_ndc;
uniform vec2 u_px;
uniform float u_ppp;
in vec3 a_pos;
in vec4 a_color;
in vec4 a_aux;
out vec4 v_color;
out vec3 v_view;
out float v_line;
out float v_edge;
out float v_hw;
void main() {
    vec3 v = u_rot * a_pos;
    vec2 p = v.xy * u_ndc.xy + u_ndc.zw;
    v_color = a_color;
    v_view = v;
    float w = a_aux.w * 8.0;
    // 三角形は 0（GL の版で i16 の 0 が厳密に 0 にならないことがあるので、太さ 1 点の半分で見分ける）
    if (abs(w) < 0.5) {
        v_line = 0.0;
        v_edge = 0.0;
        v_hw = 1.0;
    } else {
        vec2 d = (u_rot * a_aux.xyz).xy * u_ndc.xy * u_px * 0.5;
        float l = length(d);
        vec2 n = l > 1e-6 ? vec2(-d.y, d.x) / l : vec2(0.0, 1.0);
        float hw = 0.5 * abs(w) * u_ppp + 0.5;
        float side = w > 0.0 ? 1.0 : -1.0;
        p += n * side * hw * 2.0 / u_px;
        v_line = 1.0;
        v_edge = side * hw;
        v_hw = hw;
    }
    gl_Position = vec4(p, 0.0, 1.0);
}
"#;

/// 塗りの陰の付け方（出すのは premultiplied の色。egui と同じく sRGB のまま混ぜる）。三角形は見る座標の画素の
/// 微分から面の法線を求めて陰を付ける（三角形の中で同じ値、CPU の描き手の面ごとの陰と同じ）
pub const GLSL_FRAGMENT: &str = r#"
uniform vec3 u_light;
in vec4 v_color;
in vec3 v_view;
in float v_line;
in float v_edge;
in float v_hw;
out vec4 o_color;
void main() {
    // 微分は分岐の外で取る
    vec3 n = cross(dFdx(v_view), dFdy(v_view));
    float l = length(n);
    if (v_line < 0.5) {
        float shade = l > 0.0 ? 0.45 + 0.55 * abs(dot(n / l, u_light)) : 1.0;
        o_color = vec4(min(v_color.rgb * shade, vec3(1.0)) * v_color.a, v_color.a);
    } else {
        o_color = v_color * clamp(v_hw - abs(v_edge), 0.0, 1.0);
    }
}
"#;

/// [`GLSL_VERTEX`]・[`GLSL_FRAGMENT`] と同じ陰の付け方の WGSL（入口は `vs` と `fs`）。頂点の属性の番号は
/// [`ATTRIBUTES`] の並び、uniform は group 0・binding 0 の 1 つ（[`Xform::uniforms`]）
pub const WGSL: &str = r#"
struct U {
    rot: mat3x3<f32>,
    ndc: vec4<f32>,
    light: vec4<f32>,
    // 図の大きさ [画素]（x・y）と、1 点あたりの画素の数（z）
    px: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: U;
struct In {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) aux: vec4<f32>,
};
struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) view: vec3<f32>,
    // 線か（1）、線の真ん中からの隔たり、線の半分の太さ [画素]
    @location(2) line: vec3<f32>,
};
@vertex fn vs(i: In) -> Out {
    let v = u.rot * i.pos;
    var p = v.xy * u.ndc.xy + u.ndc.zw;
    var o: Out;
    o.color = i.color;
    o.view = v;
    o.line = vec3<f32>(0.0, 0.0, 1.0);
    let w = i.aux.w * 8.0;
    if (abs(w) >= 0.5) {
        let d = (u.rot * i.aux.xyz).xy * u.ndc.xy * u.px.xy * 0.5;
        let l = length(d);
        var n = vec2<f32>(0.0, 1.0);
        if (l > 1e-6) { n = vec2<f32>(-d.y, d.x) / l; }
        let hw = 0.5 * abs(w) * u.px.z + 0.5;
        let side = select(-1.0, 1.0, w > 0.0);
        p += n * side * hw * 2.0 / u.px.xy;
        o.line = vec3<f32>(1.0, side * hw, hw);
    }
    o.clip = vec4<f32>(p, 0.0, 1.0);
    return o;
}
@fragment fn fs(i: Out) -> @location(0) vec4<f32> {
    // 微分は分岐の外で取る（WGSL の決まり）
    let n = cross(dpdx(i.view), dpdy(i.view));
    let l = length(n);
    if (i.line.x >= 0.5) {
        return i.color * clamp(i.line.z - abs(i.line.y), 0.0, 1.0);
    }
    var shade = 1.0;
    if (l > 0.0) { shade = 0.45 + 0.55 * abs(dot(n / l, u.light.xyz)); }
    return vec4<f32>(min(i.color.rgb * shade, vec3<f32>(1.0)) * i.color.a, i.color.a);
}
"#;

/// f32 を、大小の順が同じ u32 に
fn sortable(x: f32) -> u32 {
    let b = x.to_bits();
    if b >> 31 == 1 {
        !b
    } else {
        b ^ 0x8000_0000
    }
}

/// 鍵の小さい順に並べた番号（安定。8 bit ずつ 4 回の基数の並べ替え）
fn radix_order(keys: &[u32]) -> Vec<u32> {
    let mut idx: Vec<u32> = (0..keys.len() as u32).collect();
    let mut tmp = vec![0u32; keys.len()];
    for pass in 0..4 {
        let shift = pass * 8;
        let mut count = [0usize; 257];
        for &i in &idx {
            count[((keys[i as usize] >> shift) & 0xFF) as usize + 1] += 1;
        }
        if count[1..].contains(&keys.len()) {
            continue;
        }
        for k in 0..256 {
            count[k + 1] += count[k];
        }
        for &i in &idx {
            let d = ((keys[i as usize] >> shift) & 0xFF) as usize;
            tmp[count[d]] = i;
            count[d] += 1;
        }
        std::mem::swap(&mut idx, &mut tmp);
    }
    idx
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Rgba;
    use crate::view3d::{self, Pick, Prim, Style3};
    use serde_json::json;

    fn scene() -> Scene3 {
        // 光軸に並ぶ 2 枚の板（ガラスと機構部品）と、それを貫く光線
        let plate = |z: f64, kind: &str, name: &str| {
            json!({ "kind": kind, "name": name, "surfaces": [1, 1],
                "pos": [-5, -5, z, 5, -5, z, 5, 5, z, -5, 5, z], "tris": [0, 1, 2, 0, 2, 3] })
        };
        Scene3::parse(
            &json!({ "meshes": [plate(0.0, "glass", ""), plate(10.0, "mech", "m")],
                "rays": [{ "field": 1, "pts": [[0, 0, -5], [0, 0, 15]] }] }),
            false,
        )
    }

    fn red(_: usize) -> Rgba {
        Rgba::rgb(200, 30, 30)
    }

    fn style() -> Style3<'static> {
        Style3 {
            glass: Rgba::rgb(100, 150, 250),
            mirror: Rgba::rgb(90, 90, 90),
            plate: Rgba::rgb(10, 10, 10),
            sensor: Rgba::rgb(10, 200, 10),
            mech: Rgba::rgb(120, 120, 120),
            accent: Rgba::rgb(250, 120, 0),
            series: &red,
        }
    }

    fn pick() -> Pick<'static> {
        Pick {
            owner: &|_| Some(0),
            sel: None,
            also: &[],
            mech_sel: None,
            pick_mech: true,
        }
    }

    fn look(sc: &Scene3) -> Look {
        Look::new(sc, &pick(), &style(), &StrayLines::default())
    }

    fn f32_at(b: &[u8], i: usize) -> f32 {
        f32::from_le_bytes(b[i..i + 4].try_into().unwrap())
    }

    fn i16_at(b: &[u8], i: usize) -> i16 {
        i16::from_le_bytes(b[i..i + 2].try_into().unwrap())
    }

    /// 塗る順は CPU の描き手の順と同じ（三角形どうし、三角形と光線の線分の前後）
    #[test]
    fn order_matches_cpu_painter() {
        let sc = scene();
        let lk = look(&sc);
        let b = Batch::new(&sc, &lk, &StrayLines::default());
        let (style, pick) = (style(), pick());
        for (yaw, pitch) in [(-0.5, 0.35), (2.5, -0.3), (0.0, 0.0), (1.2, 1.0)] {
            let cam = Cam {
                yaw,
                pitch,
                ..Cam::default()
            };
            let f = view3d::frame(
                &sc,
                &cam,
                [400.0, 300.0],
                &pick,
                &style,
                &StrayLines::default(),
            );
            // GPU の順の各形の種類（三角形か線分か）と、その最初の頂点の位置
            let ord = b.order(&cam);
            let mut k = 0;
            let mut kinds = Vec::new();
            while k < ord.len() {
                let v = ord[k] as usize;
                let quad = i16_at(&b.verts, v * VERT_BYTES + 22) != 0;
                kinds.push((quad, f32_at(&b.verts, v * VERT_BYTES + 8)));
                k += if quad { 6 } else { 3 };
            }
            let cpu: Vec<bool> = f.prims.iter().map(|p| matches!(p, Prim::Seg(..))).collect();
            assert_eq!(kinds.iter().map(|k| k.0).collect::<Vec<_>>(), cpu);
            assert_eq!(f.prims.len(), kinds.len());
            // 2 枚の板（手前のガラスと奥の機構部品）の前後も同じ（三角形の最初の頂点の z で板を見分ける。場面の真ん中は 2 枚の間）
            let gpu: Vec<Option<bool>> =
                kinds.iter().map(|k| (!k.0).then_some(k.1 > 0.0)).collect();
            let cpu: Vec<Option<bool>> = f
                .prims
                .iter()
                .map(|p| match p {
                    Prim::Tri(_, _, o) => Some(matches!(o, view3d::Owner3::Mech(_))),
                    Prim::Seg(..) => None,
                })
                .collect();
            assert_eq!(gpu, cpu, "yaw {yaw} pitch {pitch}");
        }
    }

    /// 写す値は CPU の描き手の画素の座標と同じ所へ写す
    #[test]
    fn xform_matches_cpu_painter() {
        let sc = scene();
        let cam = Cam {
            pan: [0.1, -0.2],
            zoom: 1.7,
            ..Cam::default()
        };
        let size = [400.0, 300.0];
        let x = xform(&sc, &cam, size);
        let s = cam.scale(inner(size), sc.half, sc.radius);
        let c0 = [
            size[0] / 2.0 + cam.pan[0] * s * sc.radius,
            size[1] / 2.0 + cam.pan[1] * s * sc.radius,
        ];
        for p in [[1.0f32, 2.0, 3.0], [-5.0, 5.0, 10.0]] {
            let r = [0, 1, 2].map(|i| p[i] - sc.center[i]);
            let v = [0, 1, 2].map(|i| (0..3).map(|j| x.rot[3 * j + i] * r[j]).sum::<f32>());
            let ndc = [v[0] * x.ndc[0] + x.ndc[2], v[1] * x.ndc[1] + x.ndc[3]];
            let px = [
                (ndc[0] + 1.0) / 2.0 * size[0],
                (1.0 - ndc[1]) / 2.0 * size[1],
            ];
            let cv = cam.view(r);
            let want = [c0[0] + cv[0] * s, c0[1] - cv[1] * s];
            assert!((px[0] - want[0]).abs() < 1e-3 && (px[1] - want[1]).abs() < 1e-3);
        }
    }

    /// 指す答えは CPU の描き手の [`view3d::Frame::hit`] と同じ
    #[test]
    fn hit_matches_frame() {
        let sc = scene();
        let lk = look(&sc);
        let owners: Vec<_> = lk.meshes.iter().map(|m| m.who).collect();
        let (style, pick) = (style(), pick());
        for yaw in [-0.5f32, 2.6] {
            let cam = Cam {
                yaw,
                ..Cam::default()
            };
            let size = [400.0, 300.0];
            let f = view3d::frame(&sc, &cam, size, &pick, &style, &StrayLines::default());
            for x in (0..400).step_by(13) {
                for y in (0..300).step_by(11) {
                    let p = [x as f32, y as f32];
                    assert_eq!(view3d::hit(&sc, &cam, size, &owners, p), f.hit(p));
                }
            }
        }
    }

    /// 速さの目安（`cargo test --profile ci -p lensbench-draw -- --ignored --nocapture timing`）
    #[test]
    #[ignore]
    fn timing() {
        let n = 300usize;
        let mut pos = Vec::new();
        let mut tris = Vec::new();
        for i in 0..n {
            for j in 0..n {
                pos.extend([i as f64, j as f64, ((i * j) % 7) as f64]);
            }
        }
        for i in 0..n - 1 {
            for j in 0..n - 1 {
                let a = i * n + j;
                tris.extend([a, a + 1, a + n, a + 1, a + n + 1, a + n]);
            }
        }
        let sc = Scene3::parse(
            &json!({ "meshes": [{ "kind": "glass", "surfaces": [1, 1], "pos": pos, "tris": tris }] }),
            false,
        );
        let lk = look(&sc);
        let t = std::time::Instant::now();
        let b = Batch::new(&sc, &lk, &StrayLines::default());
        let t1 = t.elapsed();
        let o = b.order(&Cam::default());
        eprintln!(
            "tris {} new {:?} order {:?}",
            o.len() / 3,
            t1,
            t.elapsed() - t1
        );
    }

    /// 陰の付け方の太さの戻し方は [`WIDTH_SCALE`] と同じ。網の頂点は三角形どうしで分け合う
    #[test]
    fn vertices_are_shared_and_small() {
        assert!(GLSL_VERTEX.contains(&format!("a_aux.w * {WIDTH_SCALE:.1}")));
        // 陰の付け方は太さ 0.5 点より細いものを三角形と見る
        assert!(RAY_WIDTH > 0.5 && GLSL_VERTEX.contains("abs(w) < 0.5"));
        assert!(WGSL.contains(&format!("i.aux.w * {WIDTH_SCALE:.1}")));
        assert!(WGSL.contains("abs(w) >= 0.5"));
        let sc = scene();
        let b = Batch::new(&sc, &look(&sc), &StrayLines::default());
        let mesh_verts: usize = sc.meshes.iter().map(|m| m.pos.len()).sum();
        let segs = b.quad.iter().filter(|q| **q).count();
        assert_eq!(b.len(), mesh_verts + 4 * segs);
        // 光線の頂点の太さは戻すと RAY_WIDTH
        let v = b.prims[b.quad.iter().position(|q| *q).unwrap()][0] as usize;
        let w = i16_at(&b.verts, v * VERT_BYTES + 22) as f32 / 32767.0 * WIDTH_SCALE;
        assert!((w - RAY_WIDTH).abs() < 1e-3, "{w}");
    }

    /// WGSL は検証を通り、頂点の属性の番号と型は [`ATTRIBUTES`]、uniform の並びは [`Xform::uniforms`] と同じ
    #[test]
    fn wgsl_matches_the_batch_and_uniforms() {
        use naga::{Binding, ShaderStage, TypeInner, VectorSize};
        let m = naga::front::wgsl::parse_str(WGSL).unwrap_or_else(|e| panic!("{e}"));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&m)
        .unwrap_or_else(|e| panic!("{e:?}"));
        let entry = |stage| m.entry_points.iter().find(|e| e.stage == stage).unwrap();
        assert_eq!(entry(ShaderStage::Fragment).name, "fs");
        let vs = entry(ShaderStage::Vertex);
        assert_eq!(vs.name, "vs");
        let members = |ty| match &m.types[ty].inner {
            TypeInner::Struct { members, span } => (members, *span),
            t => panic!("{t:?}"),
        };
        let (attrs, _) = members(vs.function.arguments[0].ty);
        assert_eq!(attrs.len(), ATTRIBUTES.len());
        for (k, (a, (name, n, ..))) in attrs.iter().zip(ATTRIBUTES).enumerate() {
            assert_eq!(a.name.as_deref(), name.strip_prefix("a_"));
            assert!(
                matches!(a.binding, Some(Binding::Location { location, .. }) if location == k as u32)
            );
            let size = match m.types[a.ty].inner {
                TypeInner::Vector { size, .. } => size,
                ref t => panic!("{t:?}"),
            };
            assert_eq!(
                size,
                if n == 3 {
                    VectorSize::Tri
                } else {
                    VectorSize::Quad
                }
            );
        }
        // uniform: 目印の値を入れて、WGSL の側の byte の位置から読む
        let (_, u) = m.global_variables.iter().next().unwrap();
        let (fields, span) = members(u.ty);
        let x = Xform {
            rot: [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0],
            ndc: [10.0, 11.0, 12.0, 13.0],
            light: [14.0, 15.0, 16.0],
        };
        let b = x.uniforms([17.0, 18.0], 19.0);
        assert_eq!(span as usize, std::mem::size_of_val(&b));
        let at = |name: &str, n: usize| {
            let f = fields.iter().find(|f| f.name.as_deref() == Some(name));
            let k = f.unwrap().offset as usize / 4;
            b[k..k + n].to_vec()
        };
        let rot = at("rot", 12);
        for c in 0..3 {
            assert_eq!(rot[4 * c..4 * c + 3], x.rot[3 * c..3 * c + 3]);
        }
        assert_eq!(at("ndc", 4), x.ndc);
        assert_eq!(at("light", 3), x.light);
        assert_eq!(at("px", 3), [17.0, 18.0, 19.0]);
    }

    #[test]
    fn radix_order_is_stable() {
        let keys: Vec<u32> = [3.0f32, -1.0, 3.0, 0.0, -0.0, 1e9, -1e9]
            .iter()
            .map(|&x| sortable(x))
            .collect();
        assert_eq!(radix_order(&keys), vec![6, 1, 4, 3, 0, 2, 5]);
    }
}
