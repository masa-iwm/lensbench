//! 速さの計測（`--perf OUT`、開発用）: 引数の系を開いて落ち着くまで待ち、何もしないフレーム、ポインタを動かす
//! フレーム、値を変えてから結果が出るまで、レイアウトの図の要素を引いて動かす間（[`pull`]）を測って OUT に JSON で書き、
//! 窓を閉じる。
//!
//! 窓と描画を含む実際の exe の値を、画面を触らずに取る（GPU のある PC・無い PC、版の前後の比較）。画面の更新の周期は
//! 待たない（main が vsync を切る）。`ui_ms` は画面を組む時間（[`timing::frame_done`] と同じ範囲）、`frame_ms` は
//! フレームの始まりから次のフレームの始まりまで（組む・三角形に分ける・描く・画面に出す）

use super::*;
use web_time::Instant;

mod pull;

/// 落ち着いたと見るまでの、何も待っていないフレームの数
const QUIET: u32 = 10;
/// 何もしないフレーム・ポインタを動かすフレームの数（はじめの [`SKIP`] は数えない）。描画の遅い PC では
/// [`PHASE_LIMIT`] を過ぎたら [`MIN_FRAMES`] で切り上げる（ソフトウェア描画で 1 フレーム 0.5 秒かかっても終わるように）
const FRAMES: usize = 220;
const SKIP: usize = 20;
const MIN_FRAMES: usize = 40;
const PHASE_LIMIT: std::time::Duration = std::time::Duration::from_secs(15);
/// 値を変える回数。小さい系では結果が出そろうまでが 3 フレームか 4 フレームかの 2 つの山になるので、
/// 比べるときは全部の回の平均で見る（中央値は山の間で 1 フレーム分跳ぶ）
pub(super) const EDITS: usize = 20;
/// 全体の時間の上限
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Settle,
    Idle,
    Hover,
    Edit,
    /// 3D の図を回すドラッグ（`LB_PERF_3D=1` のときだけ。値を変えた後）
    Drag,
    /// 2D の図の要素を引いて動かす（`LB_PERF_3D` の無いとき。値を変えた後）
    Pull,
}

/// 1 つの段の、フレームごとの時間 [ms]
#[derive(Default)]
struct Frames {
    ui: Vec<f64>,
    frame: Vec<f64>,
}

impl Frames {
    fn json(&self, skip: usize) -> Value {
        json!({
            "n": self.ui.len().saturating_sub(skip),
            "ui_ms": stats(self.ui.get(skip..).unwrap_or_default()),
            "frame_ms": stats(self.frame.get(skip..).unwrap_or_default()),
        })
    }
}

/// 小数 3 桁に丸める
fn r3(x: f64) -> f64 {
    (x * 1e3).round() / 1e3
}

/// 平均・中央値・95 % 点・最大
fn stats(v: &[f64]) -> Value {
    if v.is_empty() {
        return Value::Null;
    }
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    json!({ "mean": r3(mean), "med": r3(v[v.len() / 2]), "p95": r3(v[v.len() * 95 / 100]), "max": r3(v[v.len() - 1]) })
}

pub(super) struct Probe {
    out: PathBuf,
    phase: Phase,
    /// 何も待っていないフレームが続いた数
    quiet: u32,
    /// 前のフレームの始まり
    last: Option<Instant>,
    /// 起動から最初のフレームの終わりまで・落ち着くまで [s]
    first_frame_s: Option<f64>,
    settled_s: Option<f64>,
    cur: Frames,
    /// 今の段（何もしない・ポインタを動かす）が始まった時刻
    since: Option<Instant>,
    idle: Option<Value>,
    hover: Option<Value>,
    drag: Option<Value>,
    /// 2D の図の要素を引いている間の覚えと、その結果
    pull: Option<pull::Pull>,
    pulled: Option<Value>,
    /// 3D の図を回すドラッグを測る（`LB_PERF_3D=1`。レイアウトの図を 3D にして開く）
    pub(super) d3: bool,
    /// ドラッグの真ん中（図の矩形の中心）
    drag_at: Option<egui::Pos2>,
    /// 値を変える直前の時刻と、その後のフレームの数・画面を組む時間の合計 [ms]
    edit: Option<(Instant, u32, f64)>,
    /// 値を変えるごとの、組合せを作り直す時間と、変えてから落ち着くまで [ms]・フレームの数・その間の画面を組む時間の合計 [ms]
    applies: Vec<f64>,
    edits: Vec<f64>,
    edit_frames: Vec<u32>,
    edit_ui: Vec<f64>,
    /// 値を変える段のフレーム（ドラッグの前に取り分ける）
    edit_tail: Option<Value>,
    /// 描画に使っている OpenGL の実装の名前（GPU かソフトウェア描画か）
    gl: String,
}

impl Probe {
    /// 今の段のフレームがそろったか（数がそろうか、時間の上限を過ぎて最小の数がある）
    fn phase_full(&self) -> bool {
        let n = self.cur.ui.len();
        n >= FRAMES || (n >= MIN_FRAMES && self.since.is_some_and(|t| t.elapsed() > PHASE_LIMIT))
    }

    pub(super) fn new(out: PathBuf, cc: &eframe::CreationContext<'_>) -> Probe {
        Probe {
            out,
            phase: Phase::Settle,
            quiet: 0,
            last: None,
            first_frame_s: None,
            settled_s: None,
            cur: Frames::default(),
            since: None,
            idle: None,
            hover: None,
            drag: None,
            pull: None,
            pulled: None,
            d3: std::env::var("LB_PERF_3D").is_ok_and(|v| v == "1"),
            drag_at: None,
            edit: None,
            applies: Vec::new(),
            edits: Vec::new(),
            edit_frames: Vec::new(),
            edit_ui: Vec::new(),
            edit_tail: None,
            gl: gl_name(cc),
        }
    }

    /// ポインタを動かす段: 窓の中を斜めに巡る位置へ動かす（フレームごとに 1 つ）
    pub(super) fn input(&mut self, raw: &mut egui::RawInput) {
        if self.phase == Phase::Drag {
            // 図の真ん中で押して、左右に 3 px ずつ往復する（1 フレームに 1 つ）
            let Some(c) = self.drag_at else {
                return;
            };
            let k = self.cur.ui.len();
            let x = ((k % 80) as f32 - 40.0).abs() * 3.0 - 60.0;
            let p = egui::pos2(c.x + x, c.y + 0.2 * x);
            if k == 0 {
                raw.events.push(egui::Event::PointerMoved(c));
                raw.events.push(egui::Event::PointerButton {
                    pos: c,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                });
            }
            raw.events.push(egui::Event::PointerMoved(p));
            return;
        }
        if let Some(p) = &mut self.pull {
            return p.input(raw);
        }
        if self.phase != Phase::Hover {
            return;
        }
        let k = self.cur.ui.len() as f32;
        let size = raw
            .screen_rect
            .map_or(egui::vec2(1600.0, 1000.0), |r| r.size());
        let p = egui::pos2(
            0.06 * size.x + (k * 5.3) % (0.65 * size.x),
            0.12 * size.y + (k * 3.1) % (0.6 * size.y),
        );
        raw.events.push(egui::Event::PointerMoved(p));
    }
}

/// OpenGL の実装の名前（"NVIDIA GeForce …"、"llvmpipe …" など。取れなければ空）
fn gl_name(cc: &eframe::CreationContext<'_>) -> String {
    use eframe::glow::HasContext as _;
    let Some(gl) = &cc.gl else {
        return String::new();
    };
    // 描画のコンテキストはこのスレッドで今のもの（eframe が作って渡す）。名前の文字列を読むだけ
    let (vendor, renderer) = unsafe {
        (
            gl.get_parameter_string(eframe::glow::VENDOR),
            gl.get_parameter_string(eframe::glow::RENDERER),
        )
    };
    format!("{vendor} / {renderer}")
}

impl App {
    /// 人の答えを待たない運転（通し確認・速さの計測）か
    pub(super) fn unattended(&self) -> bool {
        self.tour.is_some() || self.perf.is_some()
    }

    /// 速さの計測を 1 フレーム進める（フレームの最後に呼ぶ。t0 はこのフレームの始まり）
    pub(super) fn perf_frame(&mut self, ctx: &egui::Context, t0: Instant) {
        let Some(mut p) = self.perf.take() else {
            return;
        };
        ctx.request_repaint();
        let started = *crate::tour::STARTED.get_or_init(Instant::now);
        let ui = t0.elapsed().as_secs_f64() * 1e3;
        // 3D のドラッグも測るときは、レイアウトの図を 3D にして開く（最初のフレームで）
        if p.d3 && p.last.is_none() {
            self.c.d.ses.view_plane = super::ViewPlane::D3;
        }
        let frame = p.last.map(|l| (t0 - l).as_secs_f64() * 1e3);
        p.last = Some(t0);
        p.first_frame_s
            .get_or_insert(started.elapsed().as_secs_f64());
        let busy = self.c.pending_results() > 0
            || self.c.preview_busy()
            || self.c.catalog_busy()
            || self.c.browser.lenses_pending
            || self.c.browser.glasses_pending;
        p.quiet = if busy { 0 } else { p.quiet + 1 };
        if p.phase != Phase::Settle {
            p.cur.ui.push(ui);
            p.cur.frame.push(frame.unwrap_or(ui));
        }
        let mut done = started.elapsed() > TIMEOUT;
        let timed_out = done;
        match p.phase {
            Phase::Settle if p.quiet >= QUIET => {
                p.settled_s = Some(started.elapsed().as_secs_f64());
                p.phase = Phase::Idle;
                p.since = Some(Instant::now());
            }
            Phase::Idle if p.phase_full() => {
                p.idle = Some(std::mem::take(&mut p.cur).json(SKIP));
                p.phase = Phase::Hover;
                p.since = Some(Instant::now());
            }
            Phase::Hover if p.phase_full() => {
                p.hover = Some(std::mem::take(&mut p.cur).json(SKIP));
                p.phase = Phase::Edit;
            }
            Phase::Edit => match &mut p.edit {
                // 変えた後、3 フレーム以上たって何も待っていなければ結果が出ている
                Some((at, n, sum)) => {
                    *n += 1;
                    *sum += ui;
                    if !busy && *n > 2 {
                        p.edits.push(at.elapsed().as_secs_f64() * 1e3);
                        p.edit_frames.push(*n);
                        p.edit_ui.push(*sum);
                        p.edit = None;
                        if p.edits.len() >= EDITS {
                            p.since = Some(Instant::now());
                            p.edit_tail = Some(std::mem::take(&mut p.cur).json(0));
                            if p.d3 {
                                p.phase = Phase::Drag;
                                p.drag_at = self.c.d.p.combo_view.fig_rect.map(|r| r.center());
                                done |= p.drag_at.is_none();
                            } else {
                                p.phase = Phase::Pull;
                                p.pull = pull::Pull::grab(&self.c);
                                // 動かせる要素が無い
                                done |= p.pull.is_none();
                            }
                        }
                    }
                }
                None => {
                    let k = p.edits.len() as f64 + 1.0;
                    let at = Instant::now();
                    // 像面の前の行の厚みを少し変える（値の欄を書き換えたときと同じ道）
                    let rows = &self.c.d.sys.ld_rows;
                    match rows.len().checked_sub(2).map(|j| (j, rows[j].t)) {
                        Some((j, t)) if t.is_finite() => {
                            let fails = self.c.fails;
                            let act = crate::lens_data::Act::Edit {
                                j,
                                col: crate::lens_data::Col::T,
                                value: json!(t + 0.001 * k),
                            };
                            self.dispatch(ctx, super::Msg::LensData(act));
                            p.applies.push(at.elapsed().as_secs_f64() * 1e3);
                            p.edit = Some((at, 0, 0.0));
                            done |= self.c.fails != fails;
                        }
                        _ => done = true,
                    }
                }
            },
            Phase::Drag if p.phase_full() => {
                p.drag = Some(std::mem::take(&mut p.cur).json(SKIP));
                done = true;
            }
            Phase::Pull => {
                if let Some(q) = &mut p.pull {
                    done |= q.frame(&self.c, t0);
                    if done {
                        p.pulled = Some(q.json(&std::mem::take(&mut p.cur)));
                    }
                }
            }
            _ => {}
        }
        if !done {
            self.perf = Some(p);
            return;
        }
        let c = &self.c;
        // 解析ごとの計算の時間（最後の変更の後の値。設定の「計測を表示」と同じ）
        let mut analysis: Vec<(u64, Value)> =
            c.d.results
                .iter()
                .filter(|(_, r)| r.value.is_some())
                .map(|(id, r)| (*id, json!({ "cmd": r.cmd, "ms": r3(r.ms) })))
                .collect();
        analysis.sort_by_key(|a| a.0);
        let analysis: Vec<Value> = analysis.into_iter().map(|a| a.1).collect();
        let v = json!({
            "ok": !timed_out && p.edits.len() >= EDITS && (!p.d3 || p.drag.is_some()),
            "stopped_in": format!("{:?}", p.phase),
            "version": env!("CARGO_PKG_VERSION"),
            "file": c.d.loc.shown().or(c.d.loc.file.as_ref()).and_then(|f| f.file_name()).map(|f| f.to_string_lossy().into_owned()),
            "gl": p.gl,
            "threads": std::thread::available_parallelism().map_or(0, usize::from),
            "window": ctx.content_rect().size().to_string(),
            "pixels_per_point": ctx.pixels_per_point(),
            "panes": c.d.lay.areas.tabs().count(),
            "analyses": analysis.len(),
            "analysis": analysis,
            "status": c.d.status.text,
            "status_error": c.d.status.error,
            "first_frame_s": p.first_frame_s.map(r3),
            "settled_s": p.settled_s.map(r3),
            "idle": p.idle,
            "hover": p.hover,
            "drag": p.drag,
            "pull": p.pulled,
            "plane": format!("{:?}", c.d.ses.view_plane),
            "triangles": c.d.layout_data.as_ref().and_then(|d| d.data.d3.as_ref()).map(|s| s.meshes.iter().map(|m| m.tris.len()).sum::<usize>()),
            "edit": {
                "apply_ms": p.applies.iter().map(|x| r3(*x)).collect::<Vec<_>>(),
                "settled_ms": p.edits.iter().map(|x| r3(*x)).collect::<Vec<_>>(),
                "settled_frames": p.edit_frames,
                "settled_ui_ms": p.edit_ui.iter().map(|x| r3(*x)).collect::<Vec<_>>(),
                "frames": p.edit_tail.take().unwrap_or_else(|| p.cur.json(0)),
            },
        });
        let text = serde_json::to_string_pretty(&v).unwrap_or_default();
        if lensbench_core::vfs::write(&p.out, &text).is_err() || v["ok"] != json!(true) {
            crate::tour::FAILED.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        println!("{text}");
        // 保存していない変更（計測で変えた値）があっても聞かずに閉じる
        self.c.close_ok = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}
