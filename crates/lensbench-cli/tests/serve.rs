//! serve・watch: 外のプロセスから系を開き、間隔を変えて再解析を繰り返す。1 回の往復の時間も測る
//! （`cargo test --release -p lensbench-cli --test it serve:: -- --nocapture` で表示）。

use lensbench_core::Waves;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use lensbench_analysis::analysis;
use lensbench_core::system::Launch;
use lensbench_core::{FieldSel, System};
use lensbench_formats::zmx;
use lensbench_formats::zmx_write;
use serde_json::{json, Value};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const ZMX: &str = "tests/refs/A0/system.zmx";

fn exe() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_lensbench"));
    c.current_dir(ROOT).env_remove("LENSBENCH_GLASSCAT");
    c
}

fn core_system(path: &Path) -> System {
    let opt = zmx::LoadOptions {
        catalog_dirs: vec![Path::new(ROOT).join("tests/glass")],
        ..Default::default()
    };
    zmx::load_with(path, &opt).unwrap()
}

pub(crate) struct Server {
    child: Child,
    r: BufReader<TcpStream>,
    w: TcpStream,
    id: u64,
}

impl Server {
    pub(crate) fn start(args: &[&str]) -> Server {
        let mut child = exe()
            .args(["--threads", "1", "serve", "--port", "0"])
            .args(args)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.as_mut().unwrap())
            .read_line(&mut line)
            .unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        let port = v["port"].as_u64().unwrap() as u16;
        let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_nodelay(true).unwrap();
        Server {
            child,
            r: BufReader::with_capacity(1 << 16, s.try_clone().unwrap()),
            w: s,
            id: 0,
        }
    }

    /// 要求を送り (ヘッダ, 配列) を返す。配列は f64 は f64、i32 は f64 に直して返す
    fn call_bin(
        &mut self,
        method: &str,
        params: Value,
        bins: &[(&str, &[f64])],
    ) -> (Value, Vec<(String, Vec<f64>)>) {
        self.id += 1;
        let mut h = json!({ "jsonrpc": "2.0", "id": self.id, "method": method, "params": params });
        if !bins.is_empty() {
            h["bin"] = Value::Array(
                bins.iter()
                    .map(|(n, v)| json!({ "name": n, "dtype": "<f8", "shape": [v.len()] }))
                    .collect(),
            );
        }
        let mut out = serde_json::to_vec(&h).unwrap();
        out.push(b'\n');
        for (_, v) in bins {
            for x in *v {
                out.extend_from_slice(&x.to_le_bytes());
            }
        }
        self.w.write_all(&out).unwrap();
        let mut line = String::new();
        self.r.read_line(&mut line).unwrap();
        let h: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(h["id"], json!(self.id));
        let mut arrs = Vec::new();
        if let Some(list) = h["bin"].as_array() {
            for b in list {
                let n = b["shape"][0].as_u64().unwrap() as usize;
                let v = match b["dtype"].as_str().unwrap() {
                    "<f8" => {
                        let mut buf = vec![0u8; n * 8];
                        self.r.read_exact(&mut buf).unwrap();
                        buf.as_chunks::<8>()
                            .0
                            .iter()
                            .map(|c| f64::from_le_bytes(*c))
                            .collect()
                    }
                    "<i4" => {
                        let mut buf = vec![0u8; n * 4];
                        self.r.read_exact(&mut buf).unwrap();
                        buf.as_chunks::<4>()
                            .0
                            .iter()
                            .map(|c| i32::from_le_bytes(*c) as f64)
                            .collect()
                    }
                    d => panic!("dtype {d}"),
                };
                arrs.push((b["name"].as_str().unwrap().to_string(), v));
            }
        }
        (h, arrs)
    }

    pub(crate) fn call(&mut self, method: &str, params: Value) -> Value {
        let (h, _) = self.call_bin(method, params, &[]);
        if let Some(e) = h.get("error") {
            panic!("{method}: {e}");
        }
        h["result"].clone()
    }

    fn error(&mut self, method: &str, params: Value) -> String {
        let (h, _) = self.call_bin(method, params, &[]);
        h["error"]["message"]
            .as_str()
            .expect("エラーになるはず")
            .to_string()
    }

    pub(crate) fn stop(mut self) {
        self.call("shutdown", json!({}));
        let st = self.child.wait().unwrap();
        assert!(st.success());
    }
}

impl Drop for Server {
    /// 失敗したテストでもサーバーを残さない
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-14 * (1.0 + a.abs().max(b.abs()))
}

fn ms(t: Instant, n: usize) -> f64 {
    t.elapsed().as_secs_f64() * 1e3 / n as f64
}

/// 完了条件: 外部プロセスから系を開き、間隔を変えて再解析を繰り返す。結果は同じ値で読み直した系と一致する
#[test]
fn loop_thickness() {
    let mut sv = Server::start(&[]);
    // 系がないうちは解析できない
    assert!(sv
        .error("analyze", json!({ "cmd": "spot" }))
        .contains("load"));
    let sum = sv.call(
        "load",
        json!({ "file": ZMX, "glass_dirs": ["tests/glass"] }),
    );
    assert_eq!(sum["image_surface"], 9);
    // 名前は Python と同じ glass_dirs。知らない鍵（前の名前 glass_dir・path・ref も）は誤り
    assert!(sv
        .error("load", json!({ "file": ZMX, "glass_dir": ["tests/glass"] }))
        .contains("unknown key glass_dir (one of file, glass_dirs"));
    assert!(sv
        .error("load", json!({ "file": ZMX, "path": "TR" }))
        .contains("beam_path"));
    let e = sv.error("analyze", json!({ "cmd": "rms", "ref": "chief" }));
    assert!(e.contains("ref"), "{e}");
    assert!(sv
        .error("glasses", json!({ "glass_dir": ["tests/glass"] }))
        .contains("unknown key glass_dir"));
    let base = core_system(&Path::new(ROOT).join(ZMX));
    let p = base.param("3.t").unwrap();
    let t0 = sv.call("get", json!({ "param": "3.t" }))["value"]
        .as_f64()
        .unwrap();
    assert_eq!(t0, base.get_param(p).unwrap());

    let t = Instant::now();
    let n = 25;
    for k in 0..n {
        let v = t0 + 0.1 * (k as f64 - 12.0);
        sv.call("set", json!({ "values": { "3.t": v } }));
        assert_eq!(
            sv.call("get", json!({ "params": ["3.t"] }))["values"][0],
            json!(v)
        );
        let r = sv.call("analyze", json!({ "cmd": "spot", "field": 3 }));
        let got = r["spot"][0]["rms_centroid"].as_f64().unwrap();
        let s = base.with_params(&[(p, v)]).unwrap();
        let want = analysis::spot(&s, FieldSel::Index(2), Waves::All, 6)
            .unwrap()
            .rms_centroid;
        assert!(close(got, want), "t = {v}: {got} {want}");
    }
    eprintln!("set + get + spot の 1 往復: {:.3} ms", ms(t, n));

    // 解析の引数は CLI と同じ（厚さは最後に set した値そのもの: 0.1 × 12 は 1.2 と 1 ulp 違う）
    let r = sv.call(
        "analyze",
        json!({ "cmd": "wavefront", "field": 2, "wave": 2, "n": 32 }),
    );
    let wf = analysis::wavefront(
        &base
            .with_params(&[(p, t0 + 0.1 * (n - 1 - 12) as f64)])
            .unwrap(),
        FieldSel::Index(1),
        Some(1),
        32,
        false,
    )
    .unwrap();
    assert!(close(r["wavefront"][0]["rms"].as_f64().unwrap(), wf.rms));
    assert!(r["wavefront"][0]["map"].is_null());
    // map: 波面の格子（GUI の波面図）。瞳の外は null
    let r = sv.call(
        "analyze",
        json!({ "cmd": "wavefront", "field": 2, "wave": 2, "n": 32, "map": true }),
    );
    let m = r["wavefront"][0]["map"].as_array().unwrap();
    assert_eq!(m.len(), 32);
    assert_eq!(r["wavefront"][0]["p"].as_array().unwrap().len(), 32);
    for (iy, row) in m.iter().enumerate() {
        for (ix, x) in row.as_array().unwrap().iter().enumerate() {
            match x.as_f64() {
                Some(v) => assert!(close(v, wf.w[iy][ix])),
                None => assert!(wf.w[iy][ix].is_nan()),
            }
        }
    }
    assert!(sv
        .error("analyze", json!({ "cmd": "spot", "cfg": 2 }))
        .contains("load"));
    let e = sv.error("analyze", json!({ "cmd": "catalog-list" }));
    assert!(e.contains("is not an analyze analysis"), "{e}");
    // 解析の値の誤りは文だけ（「不正: 」を付けない・重ねない）
    let e = sv.error("analyze", json!({ "cmd": "mech-check" }));
    assert!(e.starts_with("no mechanical parts"), "{e}");
    let e = sv.error("analyze", json!({ "cmd": "interference", "beam1": "9" }));
    assert!(!e.contains("不正") && !e.contains("invalid:"), "{e}");
    assert!(!sv
        .error("set", json!({ "values": { "99.t": 1.0 } }))
        .is_empty());
    assert!(sv.error("nothing", json!({})).contains("nothing"));

    // reload はファイルの値に戻す
    sv.call("reload", json!({}));
    assert_eq!(
        sv.call("get", json!({ "param": "3.t" }))["value"]
            .as_f64()
            .unwrap(),
        t0
    );
    sv.stop();
}

/// undo・redo は set・edit を 1 段ずつ戻す・やり直す。同じパラメータの set が続けば 1 段、load で空になる
#[test]
fn undo_redo_history() {
    let mut sv = Server::start(&[ZMX, "--glass-dir", "tests/glass"]);
    let get = |sv: &mut Server, p: &str| {
        sv.call("get", json!({ "param": p }))["value"]
            .as_f64()
            .unwrap()
    };
    let (t3, t2) = (get(&mut sv, "3.t"), get(&mut sv, "2.t"));
    assert!(sv.error("undo", json!({})).contains("no change to undo"));
    // 同じ名前の set が続けば 1 段にまとめる
    sv.call("set", json!({ "values": { "3.t": t3 + 1.0 } }));
    let r = sv.call("set", json!({ "values": { "3.t": t3 + 2.0 } }));
    assert_eq!((r["undo"].as_u64(), r["redo"].as_u64()), (Some(1), Some(0)));
    let r = sv.call(
        "edit",
        json!({ "ops": [{ "op": "set_surface", "surface": 2, "fields": { "t": t2 + 0.5 } }] }),
    );
    assert_eq!(r["undo"].as_u64(), Some(2));
    // 段の一覧（新しい順）: edit の操作と set の名前
    let h = sv.call("history", json!({}));
    assert_eq!(
        h["undo_list"][0]["edit"][0],
        json!({ "op": "set_surface", "surface": 2, "fields": ["t"] })
    );
    assert_eq!(h["undo_list"][1], json!({ "set": ["3.t"] }));
    // steps でまとめて戻す・やり直す
    let r = sv.call("undo", json!({ "steps": 2 }));
    assert_eq!((r["undo"].as_u64(), r["redo"].as_u64()), (Some(0), Some(2)));
    assert_eq!(r["redo_list"][0], json!({ "set": ["3.t"] }));
    assert_eq!(get(&mut sv, "3.t"), t3);
    sv.call("redo", json!({ "steps": 2 }));
    assert_eq!(get(&mut sv, "2.t"), t2 + 0.5);
    let r = sv.call("undo", json!({}));
    assert_eq!((r["undo"].as_u64(), r["redo"].as_u64()), (Some(1), Some(1)));
    assert_eq!(get(&mut sv, "2.t"), t2);
    assert_eq!(get(&mut sv, "3.t"), t3 + 2.0);
    sv.call("undo", json!({}));
    assert_eq!(get(&mut sv, "3.t"), t3);
    assert!(sv.error("undo", json!({})).contains("no change to undo"));
    sv.call("redo", json!({}));
    sv.call("redo", json!({}));
    assert_eq!(
        (get(&mut sv, "3.t"), get(&mut sv, "2.t")),
        (t3 + 2.0, t2 + 0.5)
    );
    assert!(sv.error("redo", json!({})).contains("no change to redo"));
    // 戻した後に変えるとやり直す段は消える
    sv.call("undo", json!({}));
    let r = sv.call("set", json!({ "values": { "2.t": t2 + 0.25 } }));
    assert_eq!((r["undo"].as_u64(), r["redo"].as_u64()), (Some(2), Some(0)));
    sv.call("reload", json!({}));
    let h = sv.call("history", json!({}));
    assert_eq!((h["undo"].as_u64(), h["redo"].as_u64()), (Some(0), Some(0)));

    // history: "push" の開く・読み直すは 1 段（戻すと前の系・変えた値・前の段に戻る）、"keep" は段を変えない
    sv.call("set", json!({ "values": { "3.t": t3 + 1.0 } }));
    let r = sv.call(
        "load",
        json!({ "file": "tests/refs/A1/system.zmx", "glass_dirs": ["tests/glass"], "history": "push" }),
    );
    assert_eq!(r["undo"].as_u64(), Some(2));
    assert_eq!(r["undo_list"][0], json!({ "open": "system.zmx" }));
    let r = sv.call("undo", json!({}));
    assert!(r["loaded"]["file"]
        .as_str()
        .unwrap()
        .ends_with("A0/system.zmx"));
    assert_eq!(get(&mut sv, "3.t"), t3 + 1.0);
    let r = sv.call("redo", json!({}));
    assert!(r["loaded"]["file"].as_str().unwrap().contains("A1"));
    sv.call("undo", json!({}));
    let r = sv.call("reload", json!({ "history": "push" }));
    assert_eq!(r["undo_list"][0], json!({ "reload": "system.zmx" }));
    assert_eq!(get(&mut sv, "3.t"), t3);
    sv.call("undo", json!({}));
    assert_eq!(get(&mut sv, "3.t"), t3 + 1.0);
    let r = sv.call(
        "load",
        json!({ "file": ZMX, "glass_dirs": ["tests/glass"], "history": "keep" }),
    );
    assert_eq!((r["undo"].as_u64(), r["redo"].as_u64()), (Some(1), Some(1)));
    assert!(sv
        .error("load", json!({ "file": ZMX, "history": "x" }))
        .contains("history"));
    // 無いファイルは誤りの種類 io
    let (h, _) = sv.call_bin("load", json!({ "file": "nosuch.zmx" }), &[]);
    assert_eq!(h["error"]["data"]["kind"], "io", "{h}");
    sv.stop();
}

/// trace は配列をバイナリで受け渡し、コアの追跡とビット一致する。往復の時間を測る
#[test]
fn trace_binary_and_timing() {
    let mut sv = Server::start(&[ZMX, "--glass-dir", "tests/glass"]);
    let s = core_system(&Path::new(ROOT).join(ZMX));
    let n = 100_000;
    let (px, py): (Vec<f64>, Vec<f64>) = (0..n)
        .map(|i| {
            let a = i as f64 * 2.399963;
            let r = ((i as f64 + 0.5) / n as f64).sqrt();
            (r * a.cos(), r * a.sin())
        })
        .unzip();
    sv.call(
        "set",
        json!({ "values": { "5.t": s.get_param(s.param("5.t").unwrap()).unwrap() + 0.05 } }),
    );
    let s = s
        .with_params(&[(
            s.param("5.t").unwrap(),
            s.get_param(s.param("5.t").unwrap()).unwrap() + 0.05,
        )])
        .unwrap();
    let t = Instant::now();
    let (h, arr) = sv.call_bin(
        "trace",
        json!({ "field": 4, "wave": 1 }),
        &[("px", &px), ("py", &py)],
    );
    let t_trace = ms(t, 1);
    assert_eq!(h["result"]["rays"], json!(n));
    let (hx, hy) = s.hxhy(3);
    let launch = Launch::Pupil {
        spec: s.object_spec(hx, hy).unwrap(),
        signed: false,
        px: &px,
        py: &py,
        vig: Some(s.vig_factors(hx, hy).unwrap()),
        hxy: Some((hx, hy)),
    };
    let tr = s.trace_launch(&launch, 0, None, false);
    let get = |k: &str| &arr.iter().find(|(n, _)| n == k).unwrap().1;
    for (i, r) in tr.rays.iter().enumerate() {
        for (k, want) in [
            ("x", r.xyz[0]),
            ("y", r.xyz[1]),
            ("l", r.lmn[0]),
            ("n", r.lmn[2]),
            ("opl", r.opl),
        ] {
            let g = get(k)[i];
            assert!(
                g.to_bits() == want.to_bits() || (g.is_nan() && want.is_nan()),
                "{k}[{i}] {g} {want}"
            );
        }
        assert_eq!(get("vig")[i], r.vig as f64);
        assert_eq!(get("err")[i], r.status.code() as f64);
    }
    assert_eq!(
        h["result"]["ok"],
        json!(tr
            .rays
            .iter()
            .filter(|r| r.status.is_ok() && r.vig == 0)
            .count())
    );
    // JSON の配列でも渡せる
    let (h, arr) = sv.call_bin(
        "trace",
        json!({ "hy": 0.5, "px": [0.0, 0.3], "py": [0.0, 0.3], "global": true }),
        &[],
    );
    assert_eq!(h["result"]["frame"], "global");
    assert_eq!(arr[0].1.len(), 2);

    // 往復の時間
    let k = 200;
    let t = Instant::now();
    for _ in 0..k {
        sv.call("ping", json!({}));
    }
    let t_ping = ms(t, k);
    let big: Vec<f64> = (0..500_000).map(|i| i as f64).collect(); // 4 MB
    let k = 20;
    let t = Instant::now();
    for _ in 0..k {
        let (_, a) = sv.call_bin("echo", json!({}), &[("a", &big)]);
        assert_eq!(a[0].1.len(), big.len());
    }
    let t_echo = ms(t, k);
    let t = Instant::now();
    let k = 50;
    for _ in 0..k {
        sv.call("analyze", json!({ "cmd": "spot", "field": 1 }));
    }
    let t_spot = ms(t, k);
    eprintln!(
        "往復: ping {t_ping:.3} ms, echo 4 MB {t_echo:.2} ms, spot {t_spot:.3} ms, trace {n} 本（入 1.6 MB・出 7.2 MB）{t_trace:.2} ms"
    );
    sv.stop();
}

fn wait_for(p: &Path, f: impl Fn(&Value) -> bool) -> Value {
    let t = Instant::now();
    loop {
        if let Ok(s) = std::fs::read_to_string(p) {
            if let Ok(v) = serde_json::from_str::<Value>(&s) {
                if f(&v) {
                    return v;
                }
            }
        }
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "{} を待ちきれない",
            p.display()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// watch: 系のファイルが書き換わるたびに再解析して結果を書く
#[test]
fn watch_file() {
    let dir: PathBuf = std::env::temp_dir().join(format!("lensbench-watch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let zmx_path = dir.join("sys.zmx");
    let base = core_system(&Path::new(ROOT).join(ZMX));
    zmx_write::save(&zmx_path, &base).unwrap();
    let out = dir.join("out.json");
    let status = dir.join("status.json");
    let g = Path::new(ROOT).join("tests/glass");
    let mut child = exe()
        .args(["watch", "--interval", "0.05", "--max-runs", "2", "--status"])
        .arg(&status)
        .args(["--", "spot"])
        .arg(&zmx_path)
        .arg("--glass-dir")
        .arg(&g)
        .args(["--field", "3", "--save"])
        .arg(&out)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    wait_for(&status, |v| v["run"] == 1);
    let first: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    // 別アプリが系を書き換える
    let p = base.param("3.t").unwrap();
    let changed = base
        .with_params(&[(p, base.get_param(p).unwrap() + 0.5)])
        .unwrap();
    std::thread::sleep(Duration::from_millis(20));
    zmx_write::save(&zmx_path, &changed).unwrap();
    let st = wait_for(&status, |v| v["run"] == 2);
    assert_eq!(st["ok"], true, "{st}");
    assert!(child.wait().unwrap().success());
    let mut so = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut so)
        .unwrap();
    assert_eq!(so.lines().count(), 2, "{so}");
    let second: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    let want = |s: &System| {
        analysis::spot(s, FieldSel::Index(2), Waves::All, 6)
            .unwrap()
            .rms_centroid
    };
    let rms = |v: &Value| v["spot"][0]["rms_centroid"].as_f64().unwrap();
    let reread = core_system(&zmx_path);
    assert!(close(rms(&first), want(&base)));
    assert!(close(rms(&second), want(&reread)));
    assert!((rms(&first) - rms(&second)).abs() > 1e-6);
    std::fs::remove_dir_all(&dir).ok();
}

/// watch: プロジェクトが参照する .zmx も、--also で並べなくても見張る
#[test]
fn watch_follows_files_read_by_the_project() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("lensbench-watch-proj-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let zmx_path = dir.join("sys.zmx");
    let base = core_system(&Path::new(ROOT).join(ZMX));
    zmx_write::save(&zmx_path, &base).unwrap();
    let mut proj: Value = serde_json::from_str(
        &std::fs::read_to_string(Path::new(ROOT).join("examples/projects/P7_zmx_groups.json"))
            .unwrap(),
    )
    .unwrap();
    proj["blocks"] = json!([{ "type": "import", "id": "A", "source": {"file": {"path": "sys.zmx"}}, "stop": 4 }]);
    proj.as_object_mut().unwrap().remove("states");
    let proj_path = dir.join("proj.json");
    std::fs::write(&proj_path, proj.to_string()).unwrap();
    let status = dir.join("status.json");
    let g = Path::new(ROOT).join("tests/glass");
    let mut child = exe()
        .args(["watch", "--interval", "0.05", "--max-runs", "2", "--status"])
        .arg(&status)
        .args(["--", "spot"])
        .arg(&proj_path)
        .arg("--glass-dir")
        .arg(&g)
        .args(["--field", "1"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let st = wait_for(&status, |v| v["run"] == 1);
    assert_eq!(st["ok"], true, "{st}");
    let p = base.param("3.t").unwrap();
    let changed = base
        .with_params(&[(p, base.get_param(p).unwrap() + 0.5)])
        .unwrap();
    std::thread::sleep(Duration::from_millis(20));
    zmx_write::save(&zmx_path, &changed).unwrap();
    let st = wait_for(&status, |v| v["run"] == 2);
    assert_eq!(st["ok"], true, "{st}");
    assert!(child.wait().unwrap().success());
    std::fs::remove_dir_all(&dir).ok();
}

/// 要求をヘッダだけ送り、応答のヘッダを読む（配列のバイト列は送らない）
fn send_head(sv: &mut Server, h: Value) -> Value {
    let mut out = serde_json::to_vec(&h).unwrap();
    out.push(b'\n');
    sv.w.write_all(&out).unwrap();
    let mut line = String::new();
    sv.r.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

/// 配列の大きさは上限を確かめてから確保する。超えたら断って接続を閉じる
#[test]
fn request_size_is_limited() {
    let mut sv = Server::start(&["--max-request-bytes", "1000"]);
    // 上限の内なら通る
    let small = vec![1.0; 100];
    let (h, a) = sv.call_bin("echo", json!({}), &[("a", &small)]);
    assert!(h.get("error").is_none(), "{h}");
    assert_eq!(a[0].1, small);
    let h = send_head(
        &mut sv,
        json!({ "jsonrpc": "2.0", "id": 9, "method": "echo",
                "bin": [{ "name": "a", "dtype": "<f8", "shape": [1000] }] }),
    );
    assert!(
        h["error"]["message"]
            .as_str()
            .unwrap()
            .contains("too large"),
        "{h}"
    );
    let mut rest = String::new();
    assert_eq!(sv.r.read_line(&mut rest).unwrap(), 0, "接続は閉じる");
    // 積があふれる形も断る（新しい接続で）
    let mut sv = Server::start(&[]);
    let h = send_head(
        &mut sv,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "echo",
                "bin": [{ "name": "a", "dtype": "<f8", "shape": [1u64 << 40, 1u64 << 40] }] }),
    );
    assert!(
        h["error"]["message"]
            .as_str()
            .unwrap()
            .contains("too large"),
        "{h}"
    );
}

/// --allow-remote では要求でファイルを読み書きしない（起動時に与えた系は読める）
#[test]
fn remote_does_not_touch_files() {
    let mut sv = Server::start(&["--allow-remote", ZMX, "--glass-dir", "tests/glass"]);
    let deny = |m: String| assert!(m.contains("--allow-remote"), "{m}");
    deny(sv.error(
        "load",
        json!({ "file": ZMX, "glass_dirs": ["tests/glass"] }),
    ));
    deny(sv.error("write", json!({ "path": "x.zmx" })));
    deny(sv.error("analyze", json!({ "cmd": "spot", "save": "out.json" })));
    deny(sv.error("layout_export", json!({ "file": "a.svg" })));
    deny(sv.error("report", json!({ "file": "r.html" })));
    deny(sv.error("drawing", json!({ "file": "d.html" })));
    // 差し替え探索のプロジェクトは中のパスを確かめられないので受けない
    deny(sv.error(
        "swap",
        json!({ "slots": [{"block": "A"}], "project": {"blocks": [{"type": "lens", "id": "A", "source": {"file": {"path": "/etc/x.zmx"}}}]} }),
    ));
    assert!(!Path::new(ROOT).join("x.zmx").exists());
    // ファイルを使わない解析と、起動時の読み方での reload はできる
    sv.call("analyze", json!({ "cmd": "spot", "field": 1 }));
    sv.call("reload", json!({}));
    sv.stop();
}

/// --root の下だけ読み書きする（相対パスは --root から）
#[test]
fn root_limits_files() {
    let dir = std::env::temp_dir().join(format!("lensbench-root-{}", std::process::id()));
    let root = dir.join("root");
    std::fs::create_dir_all(root.join("glass")).unwrap();
    std::fs::copy(Path::new(ROOT).join(ZMX), root.join("sys.zmx")).unwrap();
    for g in ["OHARA.AGF", "SCHOTT.AGF"] {
        std::fs::copy(
            Path::new(ROOT).join("tests/glass").join(g),
            root.join("glass").join(g),
        )
        .unwrap();
    }
    let r = root.display().to_string();
    let mut sv = Server::start(&["--allow-remote", "--root", &r]);
    sv.call(
        "load",
        json!({ "file": "sys.zmx", "glass_dirs": ["glass"] }),
    );
    // 外のパス、または無いファイル・フォルダ（OS のエラー）
    let out = |m: String| {
        assert!(
            m.contains("outside --root") || m.contains("os error"),
            "{m}"
        )
    };
    let outside = |m: String| assert!(m.contains("outside --root"), "{m}");
    // 外のファイル・フォルダは読まない
    outside(sv.error(
        "load",
        json!({ "file": Path::new(ROOT).join(ZMX).display().to_string() }),
    ));
    outside(sv.error("load", json!({ "file": "sys.zmx", "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()] })));
    // 無いファイルは読めない（外か内かを明かさない）
    out(sv.error("load", json!({ "file": "../root/../../x.zmx" })));
    // 書き出しも下だけ
    sv.call("write", json!({ "path": "copy.zmx" }));
    assert!(root.join("copy.zmx").exists());
    outside(sv.error("write", json!({ "path": "../escape.zmx" })));
    outside(sv.error(
        "write",
        json!({ "path": dir.join("escape2.zmx").display().to_string() }),
    ));
    assert!(!dir.join("escape.zmx").exists() && !dir.join("escape2.zmx").exists());
    out(sv.error("write", json!({ "path": "nofolder/x.zmx" })));
    // フォルダを作る書き出しは、まだ無いフォルダにもできる（下だけ）
    sv.call(
        "analyze",
        json!({ "cmd": "ghost", "first": 1, "last": 3, "out": "new/ghosts" }),
    );
    assert!(root.join("new/ghosts").is_dir());
    outside(sv.error("analyze", json!({ "cmd": "ghost", "out": "../new/ghosts" })));
    assert!(!dir.join("new").exists());
    // 先の無いシンボリックリンクの先へも書かない
    #[cfg(unix)]
    for (link, to) in [("l.zmx", "escape3.zmx"), ("d", "escape4")] {
        std::os::unix::fs::symlink(dir.join(to), root.join(link)).unwrap();
        let p = if link == "d" { "d/x.zmx" } else { link };
        outside(sv.error("write", json!({ "path": p })));
        assert!(!dir.join(to).exists());
    }
    sv.call("analyze", json!({ "cmd": "spot", "save": "spot.json" }));
    assert!(root.join("spot.json").exists());
    outside(sv.error("analyze", json!({ "cmd": "spot", "save": "../spot.json" })));
    // 評価関数の zplm のマクロも下だけ。既定の場所（LENSBENCH_MACROS・今のフォルダ）は探さない
    std::fs::write(root.join("ZPL01.ZPL"), "OPTRETURN 0, 1\n").unwrap();
    std::fs::write(dir.join("ZPL02.ZPL"), "OPTRETURN 0, 1\n").unwrap();
    let term = |t: Value| json!({ "vars": [], "merit": "none", "terms": [t], "iters": 0 });
    sv.call(
        "optimize",
        term(json!({"type": "zplm", "file": "ZPL01.ZPL"})),
    );
    sv.call(
        "optimize",
        term(json!({"type": "zplm", "macro": 1, "macro_dirs": ["."]})),
    );
    let zp = dir.join("ZPL02.ZPL").display().to_string();
    outside(sv.error("optimize", term(json!({"type": "zplm", "file": zp}))));
    let d = dir.display().to_string();
    outside(sv.error(
        "optimize",
        term(json!({"type": "zplm", "macro": 2, "macro_dirs": [d]})),
    ));
    let e = sv.error("optimize", term(json!({"type": "zplm", "macro": 1})));
    assert!(e.contains("not found"), "{e}");
    let tol = json!({ "trials": 1, "merit": "none", "tols": [{"param": "1.t", "pm": 0.01}],
        "terms": [{"type": "zplm", "file": zp}] });
    outside(sv.error("tolerance", tol));
    // optimize・tolerance・layout は analyze では受けない（専用のメソッドで）
    for c in ["optimize", "tolerance", "layout"] {
        let e = sv.error("analyze", json!({ "cmd": c }));
        assert!(e.contains("is not an analyze analysis"), "{e}");
    }
    sv.stop();
    std::fs::remove_dir_all(&dir).ok();
}

/// 系の編集と系ファイル: edit で面を足して save し、読み直した系の解析が同じ
#[test]
fn edit_and_save() {
    let dir = std::env::temp_dir().join(format!("lb_serve_edit_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut sv = Server::start(&[]);
    sv.call(
        "load",
        json!({ "file": ZMX, "glass_dirs": ["tests/glass"] }),
    );
    let n0 = sv.call("surface", json!({}))["surfaces"]
        .as_array()
        .unwrap()
        .len();
    let r = sv.call(
        "edit",
        json!({ "ops": [
            {"op": "insert_surface", "at": 1, "surface": {"t": 0.0, "comment": "D"}},
            {"op": "set_surface", "surface": "D", "fields": {"semi": 4.0}},
        ]}),
    );
    assert_eq!(r["surfaces"].as_u64().unwrap() as usize, n0 + 1);
    let f = sv.call("surface", json!({ "surface": "D" }));
    assert_eq!(f["surface"], json!(1));
    assert_eq!(f["fields"]["semi"], json!(4.0));
    // 失敗する操作の列は何も変えない
    let e = sv.error(
        "edit",
        json!({ "ops": [{"op": "delete_surface", "surface": "D"}, {"op": "nope"}] }),
    );
    assert!(e.contains("operation 2"), "{e}");
    assert_eq!(
        sv.call("surface", json!({ "surface": "D" }))["surface"],
        json!(1)
    );
    let spot = |sv: &mut Server| sv.call("analyze", json!({ "cmd": "spot", "field": 2 }));
    let a = spot(&mut sv);
    let p = dir.join("edited.json");
    let w = sv.call("save", json!({ "path": p.to_str().unwrap() }));
    assert_eq!(w["system_hash"], r["system_hash"]);
    sv.call("load", json!({ "file": p.to_str().unwrap() }));
    let b = spot(&mut sv);
    assert_eq!(a, b);
    // 選んだ範囲（面 2〜3）だけの書き出し: 物体面・像面と 2 面
    let curv = |sv: &mut Server, j: usize| {
        sv.call("surface", json!({ "surface": j }))["fields"]["c"].clone()
    };
    let (c2, c3) = (curv(&mut sv, 2), curv(&mut sv, 3));
    let q = dir.join("range.json");
    let w = sv.call(
        "save_range",
        json!({ "path": q.to_str().unwrap(), "from": 2, "to": 3 }),
    );
    assert_eq!(w["surfaces"], json!(4));
    sv.call("load", json!({ "file": q.to_str().unwrap() }));
    assert_eq!((curv(&mut sv, 1), curv(&mut sv, 2)), (c2, c3));
    assert_eq!(
        sv.call("surface", json!({}))["surfaces"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert!(sv
        .error(
            "save_range",
            json!({ "path": q.to_str().unwrap(), "from": 0, "to": 1 })
        )
        .contains("surfaces to write"));
    sv.stop();
    std::fs::remove_dir_all(&dir).unwrap();
}

/// layout: 玉の断面・光線・面の頂点・玉の範囲（GUI のレイアウト図）
#[test]
fn layout_of_combo() {
    let mut sv = Server::start(&[]);
    sv.call(
        "load",
        json!({
            "file": Path::new(ROOT).join("examples/projects/P8_catalog_two.json").display().to_string(),
            "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
            "lens_catalogs": [Path::new(ROOT).join("examples/lenses/LB").display().to_string()],
        }),
    );
    let v = sv.call("layout", json!({ "rays": 5 }));
    let solids = v["solids"].as_array().unwrap();
    assert!(solids.len() >= 2, "{v}");
    assert!(solids
        .iter()
        .all(|s| s["pts"].as_array().unwrap().len() > 4));
    assert!(v["plates"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["kind"] == "image"));
    let surfaces = v["surfaces"].as_array().unwrap();
    assert_eq!(surfaces.iter().filter(|s| s["stop"] == true).count(), 1);
    // 視野 4 × 光線 5（主波長）
    assert_eq!(v["rays"].as_array().unwrap().len(), 20);
    // 玉の範囲は面の番号
    for u in v["units"].as_array().unwrap() {
        for sp in u["spans"].as_array().unwrap() {
            let (a, b) = (
                sp[0].as_u64().unwrap() as usize,
                sp[1].as_u64().unwrap() as usize,
            );
            assert!(a <= b && b < surfaces.len(), "{u}");
        }
    }
    // 範囲外の視野はエラー
    assert!(sv
        .error("layout", json!({ "fields": 99 }))
        .contains("field"));
    sv.stop();
}

/// report: 読み込んだシステム（set の後）のレポートを HTML で書く。プロジェクトのカタログ品の表も
#[test]
fn report_writes_html() {
    let dir = std::env::temp_dir().join(format!("lensbench-report-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut sv = Server::start(&[]);
    sv.call(
        "load",
        json!({
            "file": Path::new(ROOT).join("examples/projects/P10_catalog_four.json").display().to_string(),
            "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
            "lens_catalogs": [Path::new(ROOT).join("examples/lenses/LB").display().to_string()],
        }),
    );
    let f = dir.join("r.html");
    let v = sv.call(
        "report",
        json!({ "file": f.display().to_string(), "title": "Relay", "date": "2026-12-01" }),
    );
    assert_eq!(v["parts"], 4, "{v}");
    assert_eq!(v["notes"], json!([]), "{v}");
    let h = std::fs::read_to_string(&f).unwrap();
    assert!(h.contains("<h1>Relay</h1>") && h.contains("2026-12-01"));
    assert!(
        h.contains("<td>PCX-100</td>") && h.contains("LB ACH-45"),
        "parts and lens sources"
    );
    assert!(sv.error("report", json!({})).contains("file"));
    assert!(sv
        .error("report", json!({ "file": "x.html", "pages": 2 }))
        .contains("pages"));
    sv.stop();
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 書き出すファイルに、読んだファイル・ガラス・コーティングのあるフォルダ（PC の利用者の名前が入りうる）を書かない。
/// レポートの「ファイル」と題は名前だけで、画面が渡した文書の名前（source）があればそれ、空なら書かない
#[test]
fn exports_do_not_name_the_folders() {
    use std::io::Read as _;
    let user = "lb-secret-user";
    let dir = std::env::temp_dir().join(format!("{user}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let from = Path::new(ROOT).join("tests/projects/P0");
    std::fs::copy(from.join("template.zmx"), dir.join("template.zmx")).unwrap();
    for f in std::fs::read_dir(Path::new(ROOT).join("tests/glass")).unwrap() {
        let f = f.unwrap();
        std::fs::copy(f.path(), dir.join(f.file_name())).unwrap();
    }
    std::fs::write(
        dir.join("coat.dat"),
        "MATE FILM\nWAVE 0.55 1.38 0\n\nCOAT AR\nFILM 0.25\n",
    )
    .unwrap();
    let t = std::fs::read_to_string(from.join("project.json")).unwrap();
    let mut p: Value = serde_json::from_str(&t).unwrap();
    // 画面が計算に読ませる一時ファイルと同じく、ファイルは絶対パスで指す
    p["blocks"][3]["source"]["file"]["path"] = json!(dir.join("template.zmx"));
    p["coating_file"] = json!(dir.join("coat.dat"));
    p["blocks"][1]["source"]["surfaces"][0]["coating"] = json!("AR");
    // 取り込んだプロジェクトの中の品の場所も
    std::fs::write(dir.join("inner.json"), &t).unwrap();
    let inner =
        json!({ "type": "import", "source": { "file": { "path": dir.join("inner.json") } } });
    p["blocks"].as_array_mut().unwrap().push(inner);
    let doc = dir.join("doc-0.json");
    std::fs::write(&doc, p.to_string()).unwrap();
    let mut sv = Server::start(&[]);
    sv.call("load", json!({ "file": doc, "glass_dirs": [dir] }));
    // 中身の字（.xlsx は中の全部のシート）
    let text = |f: &Path| -> String {
        let b = std::fs::read(f).unwrap();
        if f.extension().is_some_and(|e| e == "xlsx") {
            let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).unwrap();
            let mut out = String::new();
            for i in 0..z.len() {
                let mut e = z.by_index(i).unwrap();
                let mut b = Vec::new();
                e.read_to_end(&mut b).unwrap();
                out += &String::from_utf8_lossy(&b);
            }
            return out;
        }
        // .zmx は UTF-16
        String::from_utf8_lossy(&b).replace('\0', "")
    };
    for (i, ext) in ["html", "xlsx"].into_iter().enumerate() {
        let f = dir.join(format!("r{i}.{ext}"));
        for (source, want) in [(None, true), (Some("doc-0.json"), true), (Some(""), false)] {
            let mut r = json!({ "file": f });
            if let Some(x) = source {
                r["source"] = json!(x);
            }
            sv.call("report", r);
            let t = text(&f);
            assert!(!t.contains(user), "{ext} {source:?}");
            assert_eq!(t.contains("doc-0"), want, "{ext} {source:?}");
        }
    }
    let mut files = vec![dir.join("d.html"), dir.join("w.zmx")];
    sv.call("drawing", json!({ "file": files[0] }));
    sv.call("write", json!({ "path": files[1] }));
    for ext in ["svg", "dxf", "gltf", "glb", "obj", "stl", "step"] {
        let f = dir.join(format!("l.{ext}"));
        let plane = if ["svg", "dxf"].contains(&ext) {
            "yz"
        } else {
            "3d"
        };
        sv.call("layout_export", json!({ "file": f, "plane": plane }));
        files.push(f);
    }
    for f in &files {
        let t = text(f);
        assert!(!t.contains(user) && !t.contains("doc-0"), "{}", f.display());
    }
    // 「注意」の節の誤りの文も（元の画像が無い画像シミュレーション、状態が取り込む .zmx が無い）
    p["blocks"][3]["id"] = json!("I");
    let mut gone = p["blocks"][3]["source"]["file"].clone();
    gone["path"] = json!(dir.join("gone.zmx"));
    p["states"] =
        json!([{ "name": "a", "set": { "I": { "source": { "file": gone } } } }, { "name": "b" }]);
    std::fs::write(&doc, p.to_string()).unwrap();
    sv.call("load", json!({ "file": doc, "glass_dirs": [dir] }));
    let sim = json!({ "kind": "analysis", "name": "image-sim", "params": { "input": dir.join("no.png") } });
    let layout = json!({ "items": [{ "kind": "summary" }, sim, { "kind": "states" }] });
    for (ext, wants) in [("html", &["no.png"][..]), ("xlsx", &["no.png", "gone.zmx"])] {
        let f = dir.join(format!("n.{ext}"));
        sv.call("report", json!({ "file": f, "layout": layout }));
        let t = text(&f);
        assert!(!t.contains(user), "{ext}");
        assert!(wants.iter().all(|w| t.contains(w)), "{ext}");
    }
    sv.stop();
    std::fs::remove_dir_all(&dir).unwrap();
}

/// report の .xlsx: 状態のあるプロジェクトは状態のシートつきのブック
#[test]
fn report_writes_xlsx() {
    use std::io::Read as _;
    let dir = std::env::temp_dir().join(format!("lensbench-report-xlsx-sv-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut sv = Server::start(&[]);
    sv.call(
        "load",
        json!({
            "file": Path::new(ROOT).join("examples/projects/P17_zoom_three_groups.json").display().to_string(),
            "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
        }),
    );
    let f = dir.join("s.xlsx");
    let v = sv.call("report", json!({ "file": f.display().to_string() }));
    assert_eq!(v["parts"], 3, "{v}");
    // 状態を別に読む解析も
    let v = sv.call(
        "report",
        json!({ "file": dir.join("c.html"), "analyses": ["state-compare"] }),
    );
    assert!(!v["notes"].to_string().contains("system file"), "{v}");
    let mut z = zip::ZipArchive::new(std::fs::File::open(&f).unwrap()).unwrap();
    let mut wb = String::new();
    z.by_name("xl/workbook.xml")
        .unwrap()
        .read_to_string(&mut wb)
        .unwrap();
    assert!(
        wb.contains("name=\"States\"") && wb.contains("name=\"Surfaces\""),
        "{wb}"
    );
    let mut st = String::new();
    z.by_name("xl/worksheets/sheet2.xml")
        .unwrap()
        .read_to_string(&mut st)
        .unwrap();
    assert!(st.contains(">tele<") && st.contains("<v>45</v>"), "{st}");
    // HTML の状態の節も同じ値
    let hf = dir.join("s.html");
    sv.call(
        "report",
        json!({ "file": hf.display().to_string(), "no_analyses": true }),
    );
    let h = std::fs::read_to_string(&hf).unwrap();
    assert!(h.contains("<h2 id=\"states\">") && h.contains("<th>tele</th>"));
    assert!(h.contains("<td>45</td>"), "{h}");
    // 並び（layout）: その順のシートだけ。analyses と一緒には書けない
    let lay = json!({"items": [{"kind": "surfaces"}, {"kind": "states"}]});
    sv.call(
        "report",
        json!({ "file": f.display().to_string(), "layout": lay }),
    );
    let mut z = zip::ZipArchive::new(std::fs::File::open(&f).unwrap()).unwrap();
    let mut wb = String::new();
    z.by_name("xl/workbook.xml")
        .unwrap()
        .read_to_string(&mut wb)
        .unwrap();
    let at = |n: &str| wb.find(&format!("name=\"{n}\"")).unwrap_or(usize::MAX);
    assert!(
        at("Surfaces") < at("States") && at("States") < usize::MAX,
        "{wb}"
    );
    assert!(
        !wb.contains("name=\"System summary\"") && !wb.contains("name=\"MTF\""),
        "{wb}"
    );
    let e = sv.error(
        "report",
        json!({ "file": f.display().to_string(), "layout": lay, "analyses": ["mtf"] }),
    );
    assert!(e.contains("either layout or analyses"), "{e}");
    let e = sv.error(
        "report",
        json!({ "file": f.display().to_string(), "layout": {"items": [{"kind": "nope"}]} }),
    );
    assert!(e.contains("report layout item 1"), "{e}");
    sv.stop();
    std::fs::remove_dir_all(&dir).unwrap();
}

/// drawing: 特注の要素の図面（ISO 10110）。公差の設定はオブジェクトで、カタログ品は catalog のときだけ
#[test]
fn drawing_writes_sheets() {
    let dir = std::env::temp_dir().join(format!("lensbench-drawing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut sv = Server::start(&[]);
    sv.call(
        "load",
        json!({
            "file": Path::new(ROOT).join("tests/projects/P0/template.zmx").display().to_string(),
            "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
        }),
    );
    let f = dir.join("d.svg");
    let v = sv.call(
        "drawing",
        json!({ "file": f.display().to_string(), "tolerance": { "preset": "high" } }),
    );
    let w = v["written"].as_array().unwrap();
    assert_eq!(w.len(), 3, "one svg per element: {v}");
    let svg = std::fs::read_to_string(dir.join("d-lens3.svg")).unwrap();
    assert!(svg.contains("EVENASPH") && svg.contains("BFS R") && svg.contains("4 ± 0.025"));
    let v = sv.call(
        "drawing",
        json!({ "file": dir.join("d.html").display().to_string(), "elements": ["lens1"] }),
    );
    assert_eq!(v["elements"][0]["surfaces"], json!([1, 2]), "{v}");
    assert!(sv
        .error(
            "drawing",
            json!({ "file": dir.join("d.txt").display().to_string() })
        )
        .contains("html or svg"));
    sv.stop();
    std::fs::remove_dir_all(&dir).unwrap();
}

/// layout_export: 拡張子の形式で書き出す（GUI のレイアウトの書き出し）。2D・3D・STEP、重ね描き
#[test]
fn layout_export_writes_formats() {
    let dir = std::env::temp_dir().join(format!("lensbench-lexp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut sv = Server::start(&[]);
    sv.call(
        "load",
        json!({
            "file": Path::new(ROOT).join("examples/projects/P16_twyman_green.json").display().to_string(),
            "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
        }),
    );
    for (name, extra, fmt) in [
        ("a.svg", json!({ "plane": "3d" }), "svg"),
        ("a.png", json!({ "unfold": true }), "png"),
        ("a.glb", json!({ "unfold": true }), "glb"),
        (
            "a.step",
            json!({ "beam_paths": "all", "offset": [0, 0, 0] }),
            "step",
        ),
    ] {
        let f = dir.join(name);
        let mut p = extra.clone();
        p["file"] = json!(f.display().to_string());
        let v = sv.call("layout_export", p);
        assert_eq!(v["format"], fmt, "{v}");
        assert!(v["solids"].as_u64().unwrap() >= 2, "{v}");
        assert!(std::fs::metadata(&f).unwrap().len() > 100, "{name}");
    }
    let svg = std::fs::read_to_string(dir.join("a.svg")).unwrap();
    assert!(
        svg.starts_with("<?xml") || svg.starts_with("<svg"),
        "{}",
        &svg[..40]
    );
    assert!(std::fs::read_to_string(dir.join("a.step"))
        .unwrap()
        .contains("ISO-10303-21"));
    // 注記（品の名前と間隔）は 2D の書き出しに
    let f = dir.join("n.svg");
    sv.call(
        "layout_export",
        json!({ "file": f.display().to_string(), "notes": "all", "note_size": 10, "note_digits": 1 }),
    );
    let svg = std::fs::read_to_string(&f).unwrap();
    assert!(
        svg.contains("<g id=\"notes-text\"") && svg.contains(">BS<"),
        "{svg}"
    );
    assert!(sv
        .error(
            "layout_export",
            json!({ "file": f.display().to_string(), "notes": "all", "note_digits": 9 })
        )
        .contains("note_digits"));
    // 背景: 透明なら SVG に地の四角を書かない（切り抜きの `<mask>` の中の白い四角は地ではない）。知らない背景は誤り
    let mut ground = |b: &str| {
        sv.call(
            "layout_export",
            json!({ "file": f.display().to_string(), "background": b }),
        );
        let svg = std::fs::read_to_string(&f).unwrap();
        let mut masks = 0;
        let white = svg.lines().any(|l| {
            masks += l.matches("<mask").count();
            let ground = masks == 0 && l.contains(r#"fill="white""#);
            masks -= l.matches("</mask>").count();
            ground
        });
        white
    };
    assert!(!ground("transparent"));
    assert!(ground("white"));
    assert!(sv
        .error(
            "layout_export",
            json!({ "file": f.display().to_string(), "background": "red" })
        )
        .contains("background red"));
    assert!(sv
        .error(
            "layout_export",
            json!({ "file": dir.join("a.txt").display().to_string() })
        )
        .contains("extension"));
    assert!(sv.error("layout_export", json!({})).contains("file"));
    sv.stop();
    std::fs::remove_dir_all(&dir).unwrap();
}

/// preview_layout: 読み込んだ系を変えずに、load＋layout と同じ図を返す（GUI の下書き）
#[test]
fn preview_layout_matches_load_and_layout() {
    let load = json!({
        "file": Path::new(ROOT).join("examples/projects/P8_catalog_two.json").display().to_string(),
        "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
        "lens_catalogs": [Path::new(ROOT).join("examples/lenses/LB").display().to_string()],
    });
    let pre = lensbench_engine::Session::new()
        .preview_layout(&load, &json!({ "rays": 5 }))
        .unwrap();
    let sv = lensbench_engine::Session::new();
    sv.call("load", &load, None).unwrap();
    let v = sv.call("layout", &json!({ "rays": 5 }), None).unwrap();
    assert_eq!(pre, v);
    assert!(lensbench_engine::Session::new()
        .preview_layout(&json!({}), &json!({}))
        .is_err());
}

/// layout の見る面: xz 面は [z, x]。回転対称な玉の断面は yz 面と同じで、光線の扇の既定は x
#[test]
fn layout_plane_xz() {
    let load = json!({
        "file": Path::new(ROOT).join("examples/projects/P8_catalog_two.json").display().to_string(),
        "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
        "lens_catalogs": [Path::new(ROOT).join("examples/lenses/LB").display().to_string()],
    });
    let yz = lensbench_engine::Session::new()
        .preview_layout(&load, &json!({ "rays": 5 }))
        .unwrap();
    let xz = lensbench_engine::Session::new()
        .preview_layout(&load, &json!({ "rays": 5, "plane": "xz" }))
        .unwrap();
    assert_eq!(yz["plane"], "yz");
    assert_eq!(xz["plane"], "xz");
    let close = |a: &Value, b: &Value| {
        let (a, b) = (a.as_array().unwrap(), b.as_array().unwrap());
        a.len() == b.len()
            && a.iter().zip(b).all(|(p, q)| {
                (0..2).all(|i| (p[i].as_f64().unwrap() - q[i].as_f64().unwrap()).abs() < 1e-9)
            })
    };
    for (a, b) in yz["solids"]
        .as_array()
        .unwrap()
        .iter()
        .zip(xz["solids"].as_array().unwrap())
    {
        assert!(close(&a["pts"], &b["pts"]), "{a} {b}");
    }
    assert_eq!(yz["surfaces"], xz["surfaces"]);
    // 視野 1〜3 は y だけ（主光線は xz 面では縦 0）、視野 4 は x 1.5° で縦が x に出る
    let rays = xz["rays"].as_array().unwrap();
    assert_eq!(rays.len(), yz["rays"].as_array().unwrap().len());
    let end_x = |r: &Value| {
        r["pts"].as_array().unwrap().last().unwrap()[1]
            .as_f64()
            .unwrap()
    };
    for r in rays.iter().filter(|r| r["px"] == 0.0 && r["py"] == 0.0) {
        if r["field"] == 4 {
            assert!(end_x(r) > 0.1, "{r}");
        } else {
            assert!(end_x(r).abs() < 1e-9, "{r}");
        }
    }
    assert!(lensbench_engine::Session::new()
        .preview_layout(&load, &json!({ "plane": "xy" }))
        .is_err());
}

/// layout の重ね描き: configs で BS の経路を知り、paths で重ねる。ずらすと構成 k の光線は k 倍ずれる
#[test]
fn layout_overlay_paths() {
    let load = json!({
        "file": Path::new(ROOT).join("examples/projects/P16_twyman_green.json").display().to_string(),
        "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
    });
    let mut sv = Server::start(&[]);
    sv.call("load", load);
    let c = sv.call("configs", json!({}));
    let paths: Vec<String> = c["paths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    assert!(paths.len() >= 2, "{c}");
    let one = sv.call("layout", json!({ "rays": 3 }));
    assert_eq!(one["configs"], json!([]));
    let v = sv.call("layout", json!({ "rays": 3, "beam_paths": "all" }));
    assert_eq!(v["configs"], json!(paths));
    let rays = v["rays"].as_array().unwrap();
    let ncfg = rays.iter().map(|r| r["cfg"].as_u64().unwrap()).max();
    assert_eq!(ncfg, Some(paths.len() as u64 - 1));
    // with_current: 選んだ経路に今の系が無いときだけ、今の系を最初に足す
    let with = |sv: &mut Server, p: &str| {
        let v = sv.call(
            "layout",
            json!({ "rays": 3, "beam_paths": [p], "with_current": "now" }),
        );
        let n = |k: u64| {
            (v["rays"].as_array().unwrap().iter())
                .filter(|r| r["cfg"] == k)
                .count()
        };
        let c = v["configs"].as_array().unwrap().clone();
        assert!((0..c.len() as u64).all(|k| n(k) > 0), "{c:?}");
        assert_eq!(c.last().unwrap(), p);
        c.len()
    };
    let n: Vec<usize> = paths.iter().map(|p| with(&mut sv, p)).collect();
    assert_eq!(n.iter().filter(|k| **k == 1).count(), 1, "{n:?}");
    assert!(n.iter().all(|k| *k <= 2), "{n:?}");
    // 並びで 2 つ選び、z に 50 mm ずらす
    let two = json!([paths[0], paths[1]]);
    let a = sv.call("layout", json!({ "rays": 3, "beam_paths": two }));
    let b = sv.call(
        "layout",
        json!({ "rays": 3, "beam_paths": two, "offset": [0, 0, 50] }),
    );
    let ra = a["rays"].as_array().unwrap();
    let rb = b["rays"].as_array().unwrap();
    assert_eq!(ra.len(), rb.len());
    for (x, y) in ra.iter().zip(rb) {
        let k = x["cfg"].as_f64().unwrap();
        let dz = y["pts"][0][0].as_f64().unwrap() - x["pts"][0][0].as_f64().unwrap();
        assert!((dz - 50.0 * k).abs() < 1e-9, "{dz} {k}");
    }
    // プロジェクトに .zmx の構成は無い・offset は 3 つ
    assert!(sv
        .error("layout", json!({ "cfgs": "all" }))
        .contains("cfgs"));
    assert!(sv
        .error("layout", json!({ "beam_paths": "all", "offset": [1, 2] }))
        .contains("offset"));
    // 読み込んだ後の set は、ファイルから読み直した経路にも当てる
    let before = sv.call(
        "layout",
        json!({ "rays": 3, "beam_paths": [paths[0].clone()] }),
    );
    let t = sv.call("get", json!({ "param": "1.t" }))["value"]
        .as_f64()
        .unwrap();
    sv.call("set", json!({ "values": { "1.t": t + 3.0 } }));
    let after = sv.call(
        "layout",
        json!({ "rays": 3, "beam_paths": [paths[0].clone()] }),
    );
    assert_ne!(before["rays"], after["rays"]);
    assert!(after.get("notes").is_none(), "{}", after["notes"]);
    sv.stop();
}

/// preview_layout でも構成を重ねられる（GUI の組合せの図）
#[test]
fn preview_layout_overlay() {
    let load = json!({
        "file": Path::new(ROOT).join("examples/projects/P16_twyman_green.json").display().to_string(),
        "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
    });
    let v = lensbench_engine::Session::new()
        .preview_layout(&load, &json!({ "rays": 3, "beam_paths": "all" }))
        .unwrap();
    assert!(
        v["configs"].as_array().unwrap().len() >= 2,
        "{}",
        v["configs"]
    );
}

/// `whole_rays`: 途中で止まる光線を除き、数を `hidden_rays` に書く。2D・3D（型のままの答えも）・書き出しで同じ
#[test]
fn layout_without_the_stopped_rays() {
    let load = json!({
        "file": Path::new(ROOT).join("examples/projects/P19_tube_cage.json").display().to_string(),
        "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
    });
    let call = |o: Value| lensbench_engine::Session::new().preview_layout(&load, &o);
    let count = |v: &Value| v["rays"].as_array().unwrap().len();
    for plane in ["yz", "xz", "3d"] {
        let o = json!({ "plane": plane, "fan": "cross" });
        let all = call(o.clone()).unwrap();
        assert!(all.get("hidden_rays").is_none());
        let mut o = o;
        o["whole_rays"] = json!(true);
        let v = call(o).unwrap();
        let hidden = v["hidden_rays"].as_u64().unwrap() as usize;
        assert!(hidden > 0 && count(&v) > 0, "{plane}: {hidden}");
        assert_eq!(count(&v) + hidden, count(&all), "{plane}");
    }
    assert!(call(json!({ "whole_rays": 1 })).is_err());

    let mut sv = Server::start(&[]);
    sv.call("load", load);
    let dir = std::env::temp_dir().join(format!("lensbench-whole-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for ext in ["svg", "glb"] {
        let file = dir.join(format!("a.{ext}")).display().to_string();
        let all = sv.call("layout_export", json!({ "file": file }));
        let v = sv.call("layout_export", json!({ "file": file, "whole_rays": true }));
        let n = |v: &Value, k: &str| v[k].as_u64().unwrap();
        assert!(n(&v, "hidden_rays") > 0, "{v}");
        assert_eq!(n(&v, "rays") + n(&v, "hidden_rays"), n(&all, "rays"));
    }
    sv.stop();
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 断面図の `points`: 物体空間の点は面 1 の頂点から、像空間の点は像面の頂点から、軸の向きへ `value` だけ進んだ所。折り返しの系の
/// 展開した図でも同じ。基点の波長は描く波長、瞳は主波長
#[test]
fn layout_points_on_the_axis() {
    let at = |v: &Value| {
        let f = |i: usize| v[i].as_f64().unwrap();
        [f(0), f(1)]
    };
    for (file, planes) in [
        (
            "P3_fold.json",
            vec![("yz", false), ("xz", false), ("yz", true)],
        ),
        ("P5_triplet_blocks.json", vec![("yz", false)]),
    ] {
        let load = json!({
            "file": Path::new(ROOT).join("examples/projects").join(file).display().to_string(),
            "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
        });
        let call = |o: Value| lensbench_engine::Session::new().preview_layout(&load, &o);
        for (plane, unfold) in planes {
            let v = call(json!({ "plane": plane, "unfold": unfold })).unwrap();
            let sf = v["surfaces"].as_array().unwrap();
            let points = v["points"].as_array().unwrap();
            assert_eq!(points.len(), 10, "{file}");
            for p in points {
                let base = if p["image_side"] == true {
                    sf.len() - 1
                } else {
                    1
                };
                let base = if p["kind"] == "stop" {
                    p["surface"].as_u64().unwrap() as usize
                } else {
                    base
                };
                assert_eq!(p["surface"], json!(base), "{p}");
                let Some(z) = p["value"].as_f64() else {
                    assert!(p["at"].is_null(), "{p}");
                    continue;
                };
                let (o, u, q) = (at(&sf[base]["vertex"]), at(&p["axis"]), at(&p["at"]));
                for i in 0..2 {
                    let want = o[i] + z * u[i];
                    assert!(
                        (q[i] - want).abs() < 1e-9 * (1.0 + z.abs()),
                        "{file} {plane} {unfold}: {p}"
                    );
                }
            }
        }
        assert!(call(json!({ "plane": "3d" }))
            .unwrap()
            .get("points")
            .is_none());
        let v = call(json!({ "waves": [1] })).unwrap();
        let primary = v["points"].as_array().unwrap().iter();
        let wave = |k: &str| primary.clone().find(|p| p["kind"] == k).unwrap()["wave"].clone();
        assert_eq!(wave("focal"), json!(1));
        let all = call(json!({ "waves": "all" })).unwrap();
        let focal = all["points"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["kind"] == "focal");
        assert_eq!(focal.unwrap()["wave"], wave("pupil"));
    }
}

/// layout の展開: 折り曲げの系で、展開した図では光線が光軸の向きへだけ進み（z が減らない）、
/// 立体・面の数は同じ。3D（plane "3d"）は立体と面の網（面の番号つき）と 3 次元の光線
#[test]
fn layout_unfold_and_3d() {
    let load = json!({
        "file": Path::new(ROOT).join("examples/projects/P3_fold.json").display().to_string(),
        "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
    });
    let call = |o: Value| lensbench_engine::Session::new().preview_layout(&load, &o);
    let yz = call(json!({ "rays": 5 })).unwrap();
    let un = call(json!({ "rays": 5, "unfold": true })).unwrap();
    assert_eq!(un["unfold"], true);
    assert_eq!(
        yz["solids"].as_array().unwrap().len(),
        un["solids"].as_array().unwrap().len()
    );
    let forward = |v: &Value| {
        v["rays"].as_array().unwrap().iter().all(|r| {
            let z: Vec<f64> = r["pts"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p[0].as_f64().unwrap())
                .collect();
            z.windows(2).all(|w| w[1] >= w[0] - 1e-9)
        })
    };
    assert!(forward(&un));
    // 縦の広がり: 折れた図では光路が縦へ伸びる、展開した図では光束の太さだけ
    let span = |v: &Value| {
        let y: Vec<f64> = v["rays"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|r| {
                r["pts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|p| p[1].as_f64().unwrap())
            })
            .collect();
        y.iter().cloned().fold(f64::MIN, f64::max) - y.iter().cloned().fold(f64::MAX, f64::min)
    };
    assert!(span(&yz) > 3.0 * span(&un), "{} {}", span(&yz), span(&un));
    // 面の頂点も展開した位置（光軸の上、z は増えていく）
    let vz: Vec<[f64; 2]> = un["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| Some([s["vertex"][0].as_f64()?, s["vertex"][1].as_f64()?]))
        .collect();
    assert!(vz.iter().all(|v| v[1].abs() < 1e-9), "{vz:?}");
    assert!(vz.windows(2).all(|w| w[1][0] >= w[0][0] - 1e-9), "{vz:?}");

    let d3 = call(json!({ "plane": "3d" })).unwrap();
    assert_eq!(d3["plane"], "3d");
    let ms = d3["meshes"].as_array().unwrap();
    assert!(ms.iter().any(|m| m["kind"] == "mirror"));
    assert!(ms.iter().any(|m| m["kind"] == "image"));
    for m in ms {
        let np = m["pos"].as_array().unwrap().len();
        assert_eq!(np % 3, 0);
        assert!(m["tris"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| (i.as_u64().unwrap() as usize) < np / 3));
        assert_eq!(m["surfaces"].as_array().unwrap().len(), 2);
    }
    let r = d3["rays"].as_array().unwrap();
    assert!(!r.is_empty() && r.iter().all(|r| r["pts"][0].as_array().unwrap().len() == 3));
    assert!(d3["surfaces"][1]["vertex"].as_array().unwrap().len() == 3);
    // xz 面でも展開できる（縦は x）
    let ux = call(json!({ "plane": "xz", "unfold": true })).unwrap();
    assert_eq!(
        (ux["plane"].as_str(), ux["unfold"].as_bool()),
        (Some("xz"), Some(true))
    );
    assert!(forward(&ux));
    assert!(call(json!({ "plane": "3d", "unfold": true })).is_err());
    assert!(call(json!({ "unfold": 1 })).is_err());
}

/// layout: 機構部品の断面（2D の四角形）と 3D の網（kind "mech"）も返す
#[test]
fn layout_has_mechanics() {
    let load = json!({
        "file": Path::new(ROOT).join("examples/projects/P19_tube_cage.json").display().to_string(),
        "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
    });
    let call = |o: Value| {
        lensbench_engine::Session::new()
            .preview_layout(&load, &o)
            .unwrap()
    };
    let v = call(json!({ "rays": 3 }));
    let ms = v["mechs"].as_array().unwrap();
    let names: Vec<&str> = ms.iter().map(|m| m["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["tube", "cage"]);
    for m in ms {
        let q = m["quads"].as_array().unwrap();
        assert!(!q.is_empty());
        assert!(q.iter().all(|q| q.as_array().unwrap().len() == 4));
    }
    let d3 = call(json!({ "plane": "3d" }));
    let n = d3["meshes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["kind"] == "mech")
        .count();
    assert_eq!(n, 2);
}

/// analyze の coatings: 読み込んだ系（プロジェクトの膜の定義も）の膜の境界
#[test]
fn coatings_of_loaded_project() {
    let mut sv = Server::start(&[]);
    sv.call(
        "load",
        json!({
            "file": Path::new(ROOT).join("tests/filter_os/bp_nd.json").display().to_string(),
            "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
        }),
    );
    let r = sv.call("analyze", json!({ "cmd": "coatings" }));
    let ifs = r["interfaces"].as_array().unwrap();
    let kind = |c: &str| {
        ifs.iter()
            .find(|x| x["key"].as_str().unwrap().starts_with(&format!("{c}|")))
            .map(|x| x["kind"].as_str().unwrap().to_string())
    };
    assert_eq!(kind("BP550").as_deref(), Some("table"), "{r}");
    assert_eq!(kind("ND05").as_deref(), Some("table"), "{r}");
    assert_eq!(r["needs_table"], json!([]));
    // 系で使える膜（GUI の膜の欄の候補）: プロジェクトで定義した膜は由来 system
    let avail = r["available"].as_array().unwrap();
    for c in ["BP550", "ND05"] {
        assert!(
            avail
                .iter()
                .any(|x| x["coat"] == c && x["origin"] == "system"),
            "{r}"
        );
    }
    // 表の行は table_rows を付けたときだけ（GUI の「系の表の膜を写す」）
    assert!(r.get("tables").is_none());
    let r = sv.call("analyze", json!({ "cmd": "coatings", "table_rows": true }));
    let t = r["tables"].as_array().unwrap();
    let bp = t.iter().find(|x| x["coat"] == "BP550").unwrap();
    assert_eq!(bp["origin"], "system");
    assert_eq!(bp["phase"], json!([]));
    let rows = bp["rows"].as_array().unwrap();
    assert!(!rows.is_empty() && rows.iter().all(|x| x.as_array().unwrap().len() == 6));
    assert!(sv
        .error("analyze", json!({ "cmd": "coatings", "table_rows": 1 }))
        .contains("table_rows"));
    assert!(sv
        .error("analyze", json!({ "cmd": "coatings", "field": 1 }))
        .contains("field"));
    sv.stop();
}

#[test]
fn zoom_of_loaded_project() {
    let mut sv = Server::start(&[]);
    sv.call(
        "load",
        json!({
            "file": Path::new(ROOT).join("examples/projects/P17_zoom_three_groups.json").display().to_string(),
            "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
        }),
    );
    let p = json!({
        "vars": ["G2.shift", { "name": "G3.shift", "lo": -10.0, "hi": 30.0 }],
        "efl": [140.0, 160.0, 175.0],
        "steps": 1,
    });
    let r = sv.call("zoom", p.clone());
    let path = r["path"].as_array().unwrap();
    // 3 状態と間の 2 点
    assert_eq!(path.len(), 5, "{r}");
    assert_eq!(r["vars"], json!(["G2.shift", "G3.shift"]));
    for (k, e) in [(0, 140.0), (2, 160.0), (4, 175.0)] {
        assert!((path[k]["efl"].as_f64().unwrap() - e).abs() < 1e-5, "{r}");
    }
    assert_eq!(path[4]["state"], json!("tele"));
    // CLI と同じ値
    let cli: Value = {
        let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
            .current_dir(ROOT)
            .args([
                "zoom",
                "examples/projects/P17_zoom_three_groups.json",
                "--glass-dir",
                "tests/glass",
                "--var",
                "G2.shift",
                "--var",
                "G3.shift=-10:30",
                "--efl",
                "140,160,175",
                "--steps",
                "1",
                "--json",
            ])
            .output()
            .unwrap();
        serde_json::from_slice(&o.stdout).unwrap()
    };
    assert_eq!(cli["path"], r["path"]);
    // 目標の満たし方と DLS の設定（CLI の --method・--qr・--active-set と同じ値）
    let mut m = p.clone();
    m["method"] = json!("lagrange");
    m["qr"] = json!(true);
    m["active_set"] = json!(true);
    let r = sv.call("zoom", m.clone());
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(ROOT)
        .args([
            "zoom",
            "examples/projects/P17_zoom_three_groups.json",
            "--glass-dir",
            "tests/glass",
            "--var",
            "G2.shift",
            "--var",
            "G3.shift=-10:30",
            "--efl",
            "140,160,175",
            "--steps",
            "1",
            "--method",
            "lagrange",
            "--qr",
            "--active-set",
            "--json",
        ])
        .output()
        .unwrap();
    let cli: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(cli["path"], r["path"]);
    for k in [0, 2, 4] {
        let e = r["path"][k]["efl"].as_f64().unwrap();
        let t = [140.0, 160.0, 175.0][k / 2];
        assert!((e - t).abs() < 1e-8 * t, "{r}");
    }
    m["method"] = json!("exact");
    assert!(sv.error("zoom", m.clone()).contains("method"));
    m["method"] = json!("penalty");
    m["qr"] = json!(1);
    assert!(sv.error("zoom", m.clone()).contains("qr"));
    m["qr"] = json!(false);
    m["gtol"] = json!(-1.0);
    assert!(sv.error("zoom", m).contains("gtol"));
    // 状態を選ぶ・目標の数が違えば誤り
    let mut q = p.clone();
    q["configs"] = json!(["wide", "tele"]);
    assert!(sv.error("zoom", q.clone()).contains("targets"));
    q["efl"] = json!([140.0, null]);
    assert_eq!(sv.call("zoom", q)["path"].as_array().unwrap().len(), 3);
    assert!(sv.error("zoom", json!({ "vars": [] })).contains("vars"));
    sv.stop();
}

/// 登録簿の解析の analyze: 前の受け方（数の文字列・カンマ区切り・ハイフンの鍵・json）も受け、設定の誤りは要求の誤り（−32602）。
/// save の provenance は今の系（set の後なら編集後）の hash
#[test]
fn analyze_registered_params_and_save_hash() {
    let mut sv = Server::start(&[]);
    sv.call(
        "load",
        json!({ "file": ZMX, "glass_dirs": ["tests/glass"] }),
    );
    let a = sv.call(
        "analyze",
        json!({ "cmd": "mtf", "field": 2, "freqs": [10, 20] }),
    );
    let b = sv.call(
        "analyze",
        json!({ "cmd": "mtf", "field": 2, "freqs": [10, 20], "json": true }),
    );
    assert_eq!(a, b);
    let c = sv.call(
        "analyze",
        json!({ "cmd": "mtf", "field": 2, "max-freq": 20, "freq-steps": 1 }),
    );
    assert_eq!(a["mtf"][0]["freqs"].as_array().unwrap().len(), 2);
    assert_eq!(c["mtf"][0]["freqs"], json!([0.0, 20.0]));
    for bad in [
        json!({ "cmd": "spot", "nope": 1 }),
        json!({ "cmd": "spot", "rings": "x" }),
        // 数の文字列・カンマ区切りの文字列は受けない（値は JSON の型で）
        json!({ "cmd": "mtf", "field": "2" }),
        json!({ "cmd": "mtf", "freqs": "10,20" }),
    ] {
        let (h, _) = sv.call_bin("analyze", bad, &[]);
        assert_eq!(h["error"]["code"], json!(-32602), "{h}");
    }
    let dir = std::env::temp_dir().join(format!("lensbench-hash-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("s.json");
    let hash = |sv: &mut Server| {
        sv.call(
            "analyze",
            json!({ "cmd": "spot", "field": 1, "save": p.to_str().unwrap() }),
        );
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        v["provenance"]["system_hash"].clone()
    };
    let h0 = hash(&mut sv);
    assert!(h0.is_string(), "{h0}");
    let t = sv.call("get", json!({ "param": "3.t" }))["value"]
        .as_f64()
        .unwrap();
    sv.call("set", json!({ "values": { "3.t": t + 0.1 } }));
    let h1 = hash(&mut sv);
    assert!(h1.is_string() && h1 != h0, "{h0} {h1}");
    std::fs::remove_dir_all(&dir).ok();
}

/// describe の method の一覧はどれも serve が知っている（-32601 にならない）。ヘッダの行が上限を超えると接続を切る
#[test]
fn describe_lists_every_method() {
    let mut sv = Server::start(&[]);
    let d = sv.call("describe", json!({}));
    assert_eq!(d["protocol"], 1);
    assert!(d["analyses"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a == "spot"));
    for m in d["methods"].as_array().unwrap() {
        let m = m.as_str().unwrap();
        if m != "shutdown" {
            let (h, _) = sv.call_bin(m, json!({}), &[]);
            assert_ne!(h["error"]["code"], -32601, "{m}: {h}");
        }
    }
    let (h, _) = sv.call_bin("no_such_method", json!({}), &[]);
    assert_eq!(h["error"]["code"], -32601);
    // docs/serve.md の method の表に全部ある（表の行の頭の `名前`・`名前`）
    let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/serve.md"))
        .unwrap();
    let heads: Vec<&str> = doc.lines().filter_map(|l| l.strip_prefix("| `")).collect();
    for m in lensbench_engine::session::METHODS {
        let tick = format!("`{m}`");
        assert!(
            heads.iter().any(|h| h
                .split(" |")
                .next()
                .is_some_and(|c| format!("`{c}").contains(&tick))),
            "docs/serve.md の表に {m} が無い"
        );
    }
    let _ = sv.w.write_all(&vec![b'a'; (1 << 20) + 16]); // 先に切られれば失敗してよい
    let mut line = String::new();
    assert_eq!(sv.r.read_line(&mut line).unwrap_or(0), 0, "{line}");
}

/// プロジェクトの別の状態は、読んだときのプロジェクトから展開する（読み込んだ後にファイルを書き換えても、reload まで
/// 前のまま）
#[test]
fn project_states_come_from_the_loaded_file() {
    let dir = std::env::temp_dir().join(format!("lb-serve-states-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let zmx = Path::new(ROOT).join("tests/refs/A0/system.zmx");
    let txt = std::fs::read_to_string(
        Path::new(ROOT).join("examples/projects/P6_states_focus_group.json"),
    )
    .unwrap()
    // JSON の文字列として入れる（Windows のパスの \ を逃がす）
    .replace(
        "\"../../tests/refs/A0/system.zmx\"",
        &serde_json::to_string(zmx.to_str().unwrap()).unwrap(),
    );
    let f = dir.join("p6.json");
    std::fs::write(&f, &txt).unwrap();
    let mut sv = Server::start(&[]);
    sv.call(
        "load",
        json!({
            "file": f.display().to_string(),
            "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
        }),
    );
    // id のあるブロック・群ごとの面の範囲（群 front が中の玉より先）
    let sys = sv.call("system", json!({}));
    let ids: Vec<&str> = sys["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["front", "L1", "L2", "L3"], "{sys}");
    let l1 = &sys["blocks"][1]["forward"][0];
    assert_eq!(sys["blocks"][0]["forward"][0][0], l1[0]);
    // 面を足すと番号がずれるので空、元に戻せば戻る
    sv.call(
        "edit",
        json!({ "ops": [{ "op": "insert_surface", "at": 1, "surface": { "t": 1.0 } }] }),
    );
    assert_eq!(sv.call("system", json!({}))["blocks"], json!([]));
    sv.call("undo", json!({}));
    assert_eq!(sv.call("system", json!({}))["blocks"], sys["blocks"]);
    let states = sv.call("configs", json!({}))["states"].clone();
    assert!(
        states.as_array().unwrap().contains(&json!("near")),
        "{states}"
    );
    let all = sv.call("layout", json!({ "rays": 3, "states": "all" }));
    std::fs::write(&f, txt.replace("\"near\"", "\"close\"")).unwrap();
    assert_eq!(sv.call("configs", json!({}))["states"], states);
    let again = sv.call("layout", json!({ "rays": 3, "states": "all" }));
    assert_eq!(again["configs"], all["configs"]);
    assert_eq!(again["rays"], all["rays"]);
    sv.call("reload", json!({}));
    let now = sv.call("configs", json!({}))["states"].clone();
    assert!(now.as_array().unwrap().contains(&json!("close")), "{now}");
    sv.stop();
}

/// 別の状態の系へは、読み込んだ後の変更を面の名前で当て直す: 状態で前の玉を外して面の番号がずれても、変えた玉の
/// 面に当たる。外した玉の面への変更は当てずに notes に出す
#[test]
fn edits_follow_the_surface_into_other_states() {
    let dir = std::env::temp_dir().join(format!("lb-serve-retarget-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let project = |r2: f64| {
        let lens = |id: &str, r: f64| {
            format!(
                r#"{{"type": "lens", "id": "{id}", "source": {{"surfaces": [{{ "radius": {r}, "t": 4, "medium": "N-BK7", "semi": 8 }}, {{"radius": -60, "semi": 8}}]}}}}"#
            )
        };
        format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 6}},
            "fields": {{"points": [[0, 0], [0, 3]]}},
            "blocks": [{{"type": "stop"}}, {{"type": "air", "t": 5}}, {l1}, {{"type": "air", "t": 5}}, {l2}, {{"type": "air", "t": 30}}],
            "states": [{{"name": "no L1", "set": {{"L1": {{"on": false, "off": "air"}}}}}}]}}"#,
            l1 = lens("L1", 60.0),
            l2 = lens("L2", r2),
        )
    };
    let load = |f: &Path| {
        json!({
            "file": f.display().to_string(),
            "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
        })
    };
    let (fa, fb) = (dir.join("a.json"), dir.join("b.json"));
    std::fs::write(&fa, project(60.0)).unwrap();
    std::fs::write(&fb, project(40.0)).unwrap();
    // 読み込んだ系（L1 あり）で L2 の前の面（面 4）を変える。L1 の無い状態では L2 の前の面は面 2
    let mut sv = Server::start(&[]);
    sv.call("load", load(&fa));
    sv.call(
        "edit",
        json!({ "ops": [{ "op": "set_surface", "surface": 4, "fields": { "r": 40.0 } }] }),
    );
    let got = sv.call("layout", json!({ "rays": 3, "states": "all" }));
    let mut want = Server::start(&[]);
    want.call("load", load(&fb));
    let exp = want.call("layout", json!({ "rays": 3, "states": "all" }));
    want.stop();
    assert_eq!(got["rays"], exp["rays"]);
    assert!(got.get("notes").is_none(), "{}", got["notes"]);
    // L1 の面を変えても、L1 の無い状態には当たらない（注意だけ）。set の名前の面の番号も読み替える
    sv.call("set", json!({ "values": { "4.t": 6.0 } }));
    sv.call(
        "edit",
        json!({ "ops": [{ "op": "set_surface", "surface": 2, "fields": { "r": 50.0 } }] }),
    );
    let got = sv.call("layout", json!({ "rays": 3, "states": "all" }));
    let notes = got["notes"].to_string();
    assert!(
        notes.contains("no L1") && notes.contains("set_surface is not applied"),
        "{notes}"
    );
    std::fs::write(
        &fb,
        project(40.0).replace(r#""radius": 40, "t": 4"#, r#""radius": 40, "t": 6"#),
    )
    .unwrap();
    let mut want = Server::start(&[]);
    want.call("load", load(&fb));
    let exp = want.call("layout", json!({ "rays": 3, "states": "no L1" }));
    want.stop();
    let got1 = sv.call("layout", json!({ "rays": 3, "states": "no L1" }));
    assert_eq!(got1["rays"], exp["rays"]);
    sv.stop();
    std::fs::remove_dir_all(&dir).ok();
}

/// save_project: 読み込んだ後の面の変更をブロックへ書き戻して保存すると、保存したプロジェクトを読んだ系が
/// 変更した系と同じ
#[test]
fn save_project_writes_surface_edits_to_blocks() {
    let dir = std::env::temp_dir().join(format!("lb-serve-saveproj-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let lens = |id: &str| {
        format!(
            r#"{{"type": "lens", "id": "{id}", "source": {{"surfaces": [{{ "radius": 60, "t": 4, "medium": "N-BK7", "semi": 8 }}, {{"radius": -60, "semi": 8}}]}}}}"#
        )
    };
    let txt = format!(
        r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 6}},
        "blocks": [{{"type": "stop"}}, {{"type": "air", "t": 5}}, {a}, {{"type": "air", "t": 5}}, {b}, {{"type": "air", "t": 30}}]}}"#,
        a = lens("A"),
        b = lens("B"),
    );
    let f = dir.join("p.json");
    std::fs::write(&f, txt).unwrap();
    let load = |f: &Path| {
        json!({
            "file": f.display().to_string(),
            "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
        })
    };
    let mut sv = Server::start(&[]);
    sv.call("load", load(&f));
    // 面 2・3 は A、面 4・5 は B
    sv.call("set", json!({ "values": { "2.c": 0.02 } }));
    sv.call(
        "edit",
        json!({ "ops": [
            { "op": "set_surface", "surface": 4, "fields": { "r": 45.0 } },
            { "op": "add_pickup", "dst": 5, "src": 3, "what": "c" },
            { "op": "set_surface", "surface": 5, "fields": { "t": 25.0 } },
        ] }),
    );
    let out = dir.join("saved.json");
    let r = sv.call("save_project", json!({ "path": out.display().to_string() }));
    // 最後の面の厚さは後ろの空気のブロックに書き戻す
    assert!(r["notes"].as_array().is_none_or(Vec::is_empty), "{r}");
    let edited = sv.call("surface", json!({}));
    // edit で置いたピックアップは置く操作だけ（ブロックの元に無いので外す操作は置かない）
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    let b = saved["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == "B")
        .unwrap();
    assert_eq!(b["surface_ops"].as_array().map(Vec::len), Some(1), "{b}");
    let mut sv2 = Server::start(&[]);
    let loaded = sv2.call("load", load(&out));
    assert!(
        !loaded["notes"].to_string().contains("nothing to remove"),
        "{loaded}"
    );
    let again = sv2.call("surface", json!({}));
    sv2.stop();
    sv.stop();
    let s = |v: &Value| v["surfaces"].as_array().unwrap().clone();
    let (a, b) = (s(&edited), s(&again));
    assert_eq!(a, b);
    std::fs::remove_dir_all(&dir).ok();
}

/// write_back: 面の操作をブロックへ書き戻した結果を返し、保存も読み込んだ系の変更もしない。同じ面・量のソルブは
/// 1 つにまとめ、ブロックに無いソルブを外すと外す操作を置く
#[test]
fn write_back_returns_changed_blocks() {
    let dir = std::env::temp_dir().join(format!("lb-serve-writeback-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let lens = |id: &str| {
        format!(
            r#"{{"type": "lens", "id": "{id}", "source": {{"surfaces": [{{ "radius": 60, "t": 4, "medium": "N-BK7", "semi": 8 }}, {{"radius": -60, "semi": 8}}]}}}}"#
        )
    };
    let txt = format!(
        r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 6}},
        "blocks": [{{"type": "stop"}}, {{"type": "air", "t": 5}}, {a}, {{"type": "air", "t": 5}}, {b}, {{"type": "air", "t": 30}}]}}"#,
        a = lens("A"),
        b = lens("B"),
    );
    let f = dir.join("p.json");
    std::fs::write(&f, txt).unwrap();
    let mut sv = Server::start(&[]);
    sv.call(
        "load",
        json!({
            "file": f.display().to_string(),
            "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
        }),
    );
    // 面 2・3 は A、面 4・5 は B
    let solve =
        |v: f64| json!({ "op": "add_solve", "surface": 2, "kind": "marginal_height", "value": v });
    let r = sv.call(
        "write_back",
        json!({ "ops": [solve(1.0), solve(2.0), { "op": "remove_solve", "surface": 4, "what": "t" }] }),
    );
    let blocks = r["blocks"].as_array().unwrap();
    let ids: Vec<&str> = blocks.iter().map(|b| b["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["A", "B"], "{r}");
    let ops = |k: usize| {
        blocks[k]["faces"]["surface_ops"]
            .as_array()
            .unwrap()
            .clone()
    };
    assert_eq!(ops(0).len(), 1, "{r}");
    assert_eq!(ops(0)[0]["value"], json!(2.0), "{r}");
    assert_eq!(ops(1).len(), 1, "{r}");
    assert_eq!(ops(1)[0]["op"], "remove_solve", "{r}");
    assert_eq!(blocks[0]["last_surface"], 1, "{r}");
    // 読み込んだ系は変わらない
    let d = sv.call("surface_data", json!({ "surface": 2 }));
    assert_eq!(d["solves"], json!([]), "{d}");
    sv.stop();
    std::fs::remove_dir_all(&dir).ok();
}

/// write_back の set_param: 厚さ・半径・コーニック以外の面のパラメータ（非球面係数）も、変わった面のデータの項目を
/// ブロックの面の上書きにする
#[test]
fn write_back_set_param_of_aspheric() {
    let dir = std::env::temp_dir().join(format!("lb-serve-writeback-asph-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let txt = r#"{"wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 6},
        "blocks": [{"type": "stop"}, {"type": "air", "t": 5},
          {"type": "lens", "id": "A", "source": {"surfaces": [{ "radius": 60, "t": 4, "medium": "N-BK7", "semi": 8, "asph": [0, 1e-6] }, {"radius": -60, "semi": 8}]}},
          {"type": "air", "t": 30}]}"#;
    let f = dir.join("p.json");
    std::fs::write(&f, txt).unwrap();
    let mut sv = Server::start(&[]);
    sv.call(
        "load",
        json!({
            "file": f.display().to_string(),
            "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
        }),
    );
    // 面 2 は A の前の面（偶数次非球面）
    let r = sv.call(
        "write_back",
        json!({ "ops": [{ "op": "set_param", "param": "2.a6", "value": 3e-9 }] }),
    );
    let b = &r["blocks"][0];
    assert_eq!(b["id"], "A", "{r}");
    let e = &b["faces"]["surface_edits"][0];
    assert_eq!(e["surface"], 0, "{r}");
    let fields = e["set"].as_object().unwrap();
    assert_eq!(fields.len(), 1, "{r}");
    assert!(
        fields.values().next().unwrap().to_string().contains("3e-9"),
        "{r}"
    );
    // 面のパラメータでないものは書き戻さずに notes
    let r = sv.call(
        "write_back",
        json!({ "ops": [{ "op": "set_param", "param": "objy", "value": 1.0 }] }),
    );
    assert!(
        r["notes"][0]
            .as_str()
            .unwrap()
            .contains("only surface parameters"),
        "{r}"
    );
    // 保存: set で変えた 2 つの係数（同じ項目）がどちらも残る
    sv.call("set", json!({ "values": { "2.a4": 2e-6, "2.a6": 5e-9 } }));
    let out = dir.join("saved.json");
    let r = sv.call("save_project", json!({ "path": out.display().to_string() }));
    assert!(r["notes"].as_array().is_none_or(Vec::is_empty), "{r}");
    let saved = std::fs::read_to_string(&out).unwrap();
    assert!(saved.contains("2e-6") && saved.contains("5e-9"), "{saved}");
    // 同じ面の同じ項目を先に別の操作で変えていても、その値を残す（write_back・edit → set → save_project）
    let load = json!({
        "file": f.display().to_string(),
        "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
    });
    sv.call("load", load.clone());
    let asph = json!({ "op": "set_surface_data", "surface": 2, "data": { "asph": [0.0, 2e-6] } });
    let r = sv.call(
        "write_back",
        json!({ "ops": [asph, { "op": "set_param", "param": "2.a6", "value": 3e-9 }] }),
    );
    assert!(r["notes"].as_array().is_none_or(Vec::is_empty), "{r}");
    let edits = r["blocks"][0]["faces"]["surface_edits"].to_string();
    assert!(edits.contains("2e-6") && edits.contains("3e-9"), "{r}");
    // 今と同じ値は書くものが無い（注意も出さない）
    let r = sv.call(
        "write_back",
        json!({ "ops": [{ "op": "set_param", "param": "2.a4", "value": 1e-6 }] }),
    );
    assert!(r["notes"].as_array().is_none_or(Vec::is_empty), "{r}");
    assert!(
        r["blocks"][0]["faces"].get("surface_edits").is_none(),
        "{r}"
    );
    sv.call("load", load);
    sv.call("edit", json!({ "ops": [asph] }));
    sv.call("set", json!({ "values": { "2.a6": 3e-9 } }));
    let r = sv.call("save_project", json!({ "path": out.display().to_string() }));
    assert!(r["notes"].as_array().is_none_or(Vec::is_empty), "{r}");
    let saved = std::fs::read_to_string(&out).unwrap();
    assert!(saved.contains("2e-6") && saved.contains("3e-9"), "{saved}");
    sv.stop();
    std::fs::remove_dir_all(&dir).ok();
}

/// 展開で断る上書き（往復するブロックの面の前後の偏心、鏡のブロックの面の dn）は書き戻さずに notes。保存した
/// プロジェクトは必ず読める
#[test]
fn save_project_keeps_the_project_expandable() {
    let dir = std::env::temp_dir().join(format!("lb-serve-saveproj2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let txt = r#"{"wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 6},
        "blocks": [{"type": "stop"}, {"type": "air", "t": 5},
          {"type": "lens", "id": "L", "source": {"surfaces": [{ "radius": 60, "t": 4, "medium": "N-BK7", "semi": 8 }, {"radius": -60, "semi": 8}]}},
          {"type": "air", "t": 20}, {"type": "mirror", "id": "M", "back": true}]}"#;
    let f = dir.join("p.json");
    std::fs::write(&f, txt).unwrap();
    let load = |f: &Path| {
        json!({
            "file": f.display().to_string(),
            "glass_dirs": [Path::new(ROOT).join("tests/glass").display().to_string()],
        })
    };
    let mut sv = Server::start(&[]);
    sv.call("load", load(&f));
    // 面 2・3 は L の往路、面 4 は鏡
    sv.call(
        "edit",
        json!({ "ops": [
            { "op": "set_surface_data", "surface": 2, "data": { "before": { "d": [0.1, 0.0, 0.0, 0.0, 0.0], "order": 0 } } },
            { "op": "set_surface_data", "surface": 4, "data": { "dn": 0.001 } },
            { "op": "set_surface", "surface": 2, "fields": { "r": 50.0 } },
        ] }),
    );
    let out = dir.join("saved.json");
    let r = sv.call("save_project", json!({ "path": out.display().to_string() }));
    sv.stop();
    let notes: Vec<String> = serde_json::from_value(r["notes"].clone()).unwrap();
    let has = |k: &str, w: &str| notes.iter().any(|n| n.contains(k) && n.contains(w));
    assert!(has("edit 1", "would not expand"), "{notes:?}");
    assert!(has("edit 2", "would not expand"), "{notes:?}");
    assert!(has("edit 3", "return path"), "{notes:?}");
    let mut sv2 = Server::start(&[]);
    sv2.call("load", load(&out));
    let again = sv2.call("surface", json!({}));
    sv2.stop();
    let c = again["surfaces"][2]["c"].as_f64().unwrap();
    assert!((c - 0.02).abs() < 1e-12, "{c}");
    std::fs::remove_dir_all(&dir).ok();
}
