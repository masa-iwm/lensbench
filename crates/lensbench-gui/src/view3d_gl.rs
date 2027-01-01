//! 3D のレイアウトを GPU で描く egui の当て板（eframe の OpenGL、Web 版は WebGL2）。
//!
//! 頂点の束（網の頂点は三角形どうしで分け合う）・塗る順・写す値は [`lensbench_draw::gpu3`] が作り、ここは GL に
//! 置いて描くだけ。網は場面・色・選択が
//! 変わったときだけ GPU に送り直し、回したときは塗る順（三角形の番号の束）だけ、動かす・拡大するだけなら uniform
//! だけを送る。GL 3 / GLSL 1.40（Web は GLSL ES 3.00）が無いとき・`LB_GUI_3D=cpu` のときは入れず、図は CPU の
//! 描き手（[`lensbench_draw::view3d::frame`] の形を egui の網で塗る）のまま。

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui_glow;
use eframe::glow::{self, HasContext as _};
use egui::mutex::Mutex;
use lensbench_draw::gpu3::{self, Batch, Xform};
use lensbench_draw::stray::StrayLines;
use lensbench_draw::view3d::{Cam, Look, Scene3};

/// 使わない図の GPU の束を捨てるまでのフレームの数
const KEEP_PASSES: u64 = 600;

/// 図ごとの束と、共通の陰の付け方
pub(crate) struct Gl3d {
    prog: glow::Program,
    loc: Locs,
    attrs: [Option<u32>; 3],
    figs: HashMap<egui::Id, Fig>,
    /// 捨てる束（次に描くときに GL から消す）
    gone: Vec<FigGl>,
}

// SAFETY: atomics の wasm（Web 版の計算の Worker のスレッドありの版）では、web-sys の GL の型が Send で
// なくなり、egui の置き場と描く関数の境界（Arc<Mutex<Gl3d>> が Send・Sync）を満たさない。その版は
// lensbench-web の gui の feature なしで組むので画面の入口（start_web → install）が無く、Gl3d は作られない。
// 画面の wasm は atomics なしで組むので、Gl3d がスレッドをまたぐことはない
#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
unsafe impl Send for Gl3d {}

struct Locs {
    rot: Option<glow::UniformLocation>,
    ndc: Option<glow::UniformLocation>,
    light: Option<glow::UniformLocation>,
    px: Option<glow::UniformLocation>,
    ppp: Option<glow::UniformLocation>,
}

/// 1 つの図の束（CPU の側）
struct Fig {
    /// 束を作った場面と重ねる枝（同じ物を指している間は作り直さない）
    scene: Arc<Scene3>,
    stray: Arc<StrayLines>,
    look: Look,
    batch: Batch,
    /// 塗る順を決めた向き（yaw・pitch）
    turned: Option<[f32; 2]>,
    idx: Vec<u32>,
    /// GPU へ送り直すもの
    send_verts: bool,
    send_idx: bool,
    used: u64,
    gl: Option<FigGl>,
}

/// 1 つの図の GL の物
struct FigGl {
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    ibo: glow::Buffer,
}

fn state_id() -> egui::Id {
    egui::Id::unique("lensbench-view3d-gl")
}

/// 起動のときに GL の陰の付け方を組んで置く（使えなければ置かない）
pub(crate) fn install(cc: &eframe::CreationContext<'_>) {
    if std::env::var("LB_GUI_3D").is_ok_and(|v| v == "cpu") {
        return;
    }
    let Some(gl) = &cc.gl else {
        return;
    };
    match Gl3d::new(gl) {
        Ok(g) => {
            let g = Arc::new(Mutex::new(g));
            cc.egui_ctx.data_mut(|d| d.insert_temp(state_id(), g));
        }
        Err(e) => eprintln!("lensbench-gui: the 3D layout is drawn without the GPU ({e})"),
    }
}

/// GPU で描けるなら共通の状態
pub(crate) fn get(ctx: &egui::Context) -> Option<Arc<Mutex<Gl3d>>> {
    if lensbench_gui_kit::image_util::off_screen(ctx) {
        return None;
    }
    ctx.data(|d| d.get_temp(state_id()))
}

/// シェーダを作って prog につなぐ。作ったシェーダは、途中でできなくなっても shaders に入れて返す（消すのは呼ぶ側）
///
/// # Safety
/// gl はこのスレッドで今のコンテキスト、prog はそこで作った物
unsafe fn link(
    gl: &glow::Context,
    prog: glow::Program,
    head: &str,
    shaders: &mut Vec<glow::Shader>,
) -> Result<(), String> {
    // SAFETY: 呼ぶ側の約束のとおり
    unsafe {
        for (kind, src) in [
            (glow::VERTEX_SHADER, gpu3::GLSL_VERTEX),
            (glow::FRAGMENT_SHADER, gpu3::GLSL_FRAGMENT),
        ] {
            let s = gl.create_shader(kind)?;
            gl.attach_shader(prog, s);
            shaders.push(s);
            gl.shader_source(s, &format!("{head}{src}"));
            gl.compile_shader(s);
            if !gl.get_shader_compile_status(s) {
                return Err(gl.get_shader_info_log(s));
            }
        }
        gl.link_program(prog);
        if !gl.get_program_link_status(prog) {
            return Err(gl.get_program_info_log(prog));
        }
    }
    Ok(())
}

impl Gl3d {
    fn new(gl: &glow::Context) -> Result<Gl3d, String> {
        let ver = egui_glow::ShaderVersion::get(gl);
        if !ver.is_new_shader_interface() {
            return Err(format!("{ver:?} has no GLSL 1.40 or ES 3.00"));
        }
        let head = format!(
            "{}{}",
            ver.version_declaration(),
            if ver.is_embedded() {
                "precision highp float;\n"
            } else {
                ""
            }
        );
        // SAFETY: eframe が作って渡した GL のコンテキストは、このスレッド（主スレッド）で今のもの。
        // 作った物はこの関数の中か Gl3d が持ち、消すのも同じコンテキストで行う
        unsafe {
            let prog = gl.create_program()?;
            let mut shaders = Vec::new();
            let linked = link(gl, prog, &head, &mut shaders);
            // できてもできなくても、作ったシェーダは消す
            for s in shaders {
                gl.detach_shader(prog, s);
                gl.delete_shader(s);
            }
            if let Err(e) = linked {
                gl.delete_program(prog);
                return Err(e);
            }
            let u = |n: &str| gl.get_uniform_location(prog, n);
            let loc = Locs {
                rot: u("u_rot"),
                ndc: u("u_ndc"),
                light: u("u_light"),
                px: u("u_px"),
                ppp: u("u_ppp"),
            };
            let attrs = gpu3::ATTRIBUTES.map(|a| gl.get_attrib_location(prog, a.0));
            Ok(Gl3d {
                prog,
                loc,
                attrs,
                figs: HashMap::new(),
                gone: Vec::new(),
            })
        }
    }

    /// UI を組むときに: 図 `id` の束を場面・塗り・向きに合わせる（変わった所だけ作り直す）
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare(
        &mut self,
        id: egui::Id,
        pass: u64,
        sc: &Arc<Scene3>,
        stray: &Arc<StrayLines>,
        look: Look,
        cam: &Cam,
    ) {
        let same =
            |f: &Fig| Arc::ptr_eq(&f.scene, sc) && Arc::ptr_eq(&f.stray, stray) && f.look == look;
        match self.figs.get_mut(&id) {
            Some(f) if same(f) => {}
            Some(f) => {
                f.batch = Batch::new(sc, &look, stray);
                f.scene = sc.clone();
                f.stray = stray.clone();
                f.look = look;
                f.turned = None;
                f.send_verts = true;
            }
            None => {
                self.figs.insert(
                    id,
                    Fig {
                        batch: Batch::new(sc, &look, stray),
                        scene: sc.clone(),
                        stray: stray.clone(),
                        look,
                        turned: None,
                        idx: Vec::new(),
                        send_verts: true,
                        send_idx: true,
                        used: pass,
                        gl: None,
                    },
                );
            }
        }
        let f = self.figs.get_mut(&id).expect("inserted above");
        f.used = pass;
        // 正射影なので、塗る順は回したときだけ変わる
        if f.turned != Some([cam.yaw, cam.pitch]) {
            f.idx = f.batch.order(cam);
            f.turned = Some([cam.yaw, cam.pitch]);
            f.send_idx = true;
        }
        // 長く描いていない図（閉じたタブなど）の束は捨てる
        let gone: Vec<egui::Id> = self
            .figs
            .iter()
            .filter(|(_, f)| pass.saturating_sub(f.used) > KEEP_PASSES)
            .map(|(k, _)| *k)
            .collect();
        for k in gone {
            if let Some(g) = self.figs.remove(&k).and_then(|f| f.gl) {
                self.gone.push(g);
            }
        }
    }

    /// 描くときに（egui の描画の中、`viewport` は図の矩形）: 図 `id` を写す値 `x` で描く
    pub(crate) fn paint(
        &mut self,
        id: egui::Id,
        x: &Xform,
        info: &egui::PaintCallbackInfo,
        p: &egui_glow::Painter,
    ) {
        let gl = p.gl();
        // SAFETY: egui の描画の中で呼ばれ、GL のコンテキストはこのスレッドで今のもの。egui の頂点の配列は先に
        // 自分の配列に替えてから束を結び、描いた後の GL の状態は egui が戻す（egui_glow の paint_primitives）
        unsafe {
            for g in self.gone.drain(..) {
                gl.delete_vertex_array(g.vao);
                gl.delete_buffer(g.vbo);
                gl.delete_buffer(g.ibo);
            }
            let Some(f) = self.figs.get_mut(&id) else {
                return;
            };
            if f.gl.is_none() {
                let (Ok(vao), Ok(vbo), Ok(ibo)) = (
                    gl.create_vertex_array(),
                    gl.create_buffer(),
                    gl.create_buffer(),
                ) else {
                    return;
                };
                gl.bind_vertex_array(Some(vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
                for (a, (_, n, ty, off)) in self.attrs.iter().zip(gpu3::ATTRIBUTES) {
                    let Some(a) = *a else {
                        continue;
                    };
                    let (ty, norm) = match ty {
                        gpu3::Attr::F32 => (glow::FLOAT, false),
                        gpu3::Attr::U8Norm => (glow::UNSIGNED_BYTE, true),
                        gpu3::Attr::I16Norm => (glow::SHORT, true),
                    };
                    gl.vertex_attrib_pointer_f32(a, n, ty, norm, gpu3::VERT_BYTES as i32, off);
                    gl.enable_vertex_attrib_array(a);
                }
                gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ibo));
                f.gl = Some(FigGl { vao, vbo, ibo });
                f.send_verts = true;
                f.send_idx = true;
            }
            let g = f.gl.as_ref().expect("made above");
            gl.bind_vertex_array(Some(g.vao));
            if f.send_verts {
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(g.vbo));
                gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &f.batch.verts, glow::STATIC_DRAW);
                f.send_verts = false;
            }
            if f.send_idx {
                gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(g.ibo));
                // 番号は u32 のまま（GL はこの機械の並びの byte で読む）
                let bytes =
                    std::slice::from_raw_parts(f.idx.as_ptr().cast::<u8>(), f.idx.len() * 4);
                gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes, glow::DYNAMIC_DRAW);
                f.send_idx = false;
            }
            let vp = info.viewport_in_pixels();
            gl.use_program(Some(self.prog));
            gl.uniform_matrix_3_f32_slice(self.loc.rot.as_ref(), false, &x.rot);
            let [a, b, c, d] = x.ndc;
            gl.uniform_4_f32(self.loc.ndc.as_ref(), a, b, c, d);
            let [l0, l1, l2] = x.light;
            gl.uniform_3_f32(self.loc.light.as_ref(), l0, l1, l2);
            gl.uniform_2_f32(
                self.loc.px.as_ref(),
                vp.width_px.max(1) as f32,
                vp.height_px.max(1) as f32,
            );
            gl.uniform_1_f32(self.loc.ppp.as_ref(), info.pixels_per_point);
            gl.draw_elements(glow::TRIANGLES, f.idx.len() as i32, glow::UNSIGNED_INT, 0);
            gl.bind_vertex_array(None);
        }
    }
}

/// 図の矩形 `rect` に、図 `id` を写す値 `x` で描く形
pub(crate) fn callback(
    st: Arc<Mutex<Gl3d>>,
    id: egui::Id,
    rect: egui::Rect,
    x: Xform,
) -> egui::Shape {
    egui::Shape::Callback(egui::PaintCallback {
        rect,
        callback: Arc::new(egui_glow::CallbackFn::new(move |info, p| {
            st.lock().paint(id, &x, &info, p);
        })),
    })
}
