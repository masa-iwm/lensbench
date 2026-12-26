//! 解析の途中で中断を頼むと、終わりまで回らずにすぐ戻る。GUI の計算のスレッドは 1 本で、系を変えると回っている解析に
//! 中断を頼み、戻るまで次の読み込みを待つ（戻るのが遅い解析は、そのまま操作の待ちになる）。
//! 回折 MTF は lensbench-analysis の tests/cancel.rs

use lensbench_core::par::{with_cancel, CancelToken};
use lensbench_engine::Session;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// 要求 m（解析は analyze）を回し、全部回す時間の 1 割で中断を頼む: (頼んでから戻るまで, 全部回す時間)
fn wait_after_cancel(s: &Session, m: &str, q: &Value) -> (Duration, Duration) {
    let t0 = Instant::now();
    s.call(m, q, None).unwrap();
    let full = t0.elapsed();
    let token = CancelToken::new();
    std::thread::scope(|sc| {
        let h = sc.spawn(|| {
            std::thread::sleep(full / 10);
            token.cancel();
            Instant::now()
        });
        let r = with_cancel(Some(&token), || s.call(m, q, None));
        let end = Instant::now();
        let asked = h.join().unwrap();
        match r {
            Err(_) => (end.saturating_duration_since(asked), full),
            // 終わりまで回った（中断を見ていない）
            Ok(_) => (full, full),
        }
    })
}

/// 戻るまでが全部回す時間の 4 割より短い（区切りの無い計算なら残りの 9 割を待つ。混んだ機械の揺れは 3 回の最小で除く）
fn stops_soon(s: &Session, q: Value) {
    call_stops_soon(s, "analyze", q);
}

/// [`stops_soon`] の、解析でない要求 m
fn call_stops_soon(s: &Session, m: &str, q: Value) {
    let w: Vec<_> = (0..3).map(|_| wait_after_cancel(s, m, &q)).collect();
    assert!(
        w.iter().any(|(wait, full)| *wait < *full * 4 / 10),
        "{m} {q}: {w:?}"
    );
}

/// A0 を読んだ場
fn a0() -> Session {
    let s = Session::new();
    let f = root().join("tests/refs/A0/system.zmx");
    let q = json!({ "file": f, "glass_dirs": [root().join("tests/glass")] });
    s.call("load", &q, None).unwrap();
    s
}

/// 中断を頼まれた掃引は、点の欠けた結果を成功で返さず「中断した」の誤りにする
#[test]
fn cancelled_sweeps_are_errors() {
    let s = a0();
    let token = CancelToken::new();
    token.cancel();
    for q in [
        json!({ "cmd": "mtf-field", "freqs": [10, 30] }),
        json!({ "cmd": "mtf-focus", "freqs": [10, 30] }),
        json!({ "cmd": "mtf-map", "freqs": [10, 30] }),
        json!({ "cmd": "rms" }),
    ] {
        assert!(s.call("analyze", &q, None).is_ok(), "{q}");
        let r = with_cancel(Some(&token), || s.call("analyze", &q, None));
        assert_eq!(r.unwrap_err().message, "cancelled", "{q}");
    }
}

/// 光線の束・像の格子・枝を大きな塊で回す解析
#[test]
fn heavy_analyses_stop_soon() {
    let s = a0();
    stops_soon(&s, json!({ "cmd": "encircled" }));
    stops_soon(&s, json!({ "cmd": "image-sim" }));
    stops_soon(&s, json!({ "cmd": "nsc" }));
}

/// 物理光学の伝搬（面の間 1 回の積分・FFT が全体の大半になる、像面の手前を 10 mm ずらした A0）
#[test]
fn propagation_stops_soon() {
    let b = std::fs::read(root().join("tests/refs/A0/system.zmx")).unwrap();
    let u: Vec<u16> = b
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let t = String::from_utf16(&u).unwrap();
    let (head, tail) = t.split_once("SURF 8").unwrap();
    let t = format!("{head}SURF 8{}", tail.replacen("DISZ 0", "DISZ 10", 1));
    let dir = std::env::temp_dir().join(format!("lensbench_cancel_pop_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("defocus.zmx");
    std::fs::write(&f, t.trim_start_matches('\u{feff}')).unwrap();
    let s = Session::new();
    let q = json!({ "file": f, "glass_dirs": [root().join("tests/glass")] });
    s.call("load", &q, None).unwrap();
    stops_soon(&s, json!({ "cmd": "pop" }));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 平行平板に近い、面の数が n + 3 の系を読んだ場
fn plates(n: usize) -> Session {
    let mut t = String::from(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\n\
XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\nGCAT SCHOTT\nSURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 1\n",
    );
    for i in 0..n {
        let glass = if i % 2 == 0 {
            "  GLAS N-BK7 0 0 1.5 64 0\n"
        } else {
            ""
        };
        t += &format!(
            "SURF {}\n  TYPE STANDARD\n  CURV 0.001\n  DISZ 2\n{glass}",
            i + 2
        );
    }
    t += &format!("SURF {}\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n", n + 2);
    let dir = std::env::temp_dir().join(format!("lensbench_cancel_{n}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("plates.zmx");
    std::fs::write(&f, t).unwrap();
    let s = Session::new();
    s.call("load", &json!({ "file": f }), None).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    s
}

/// 面の多い系のゴースト（組の数は面の数の 2 乗）
#[test]
fn ghosts_of_many_surfaces_stop_soon() {
    stops_soon(&plates(160), json!({ "cmd": "ghost" }));
}

/// 熱の構成（面と温度の多い系。行は面の数の数倍、構成は温度の数）
#[test]
fn thermal_states_stop_soon() {
    let temps: Vec<f64> = (0..200).map(|k| -40.0 + 0.5 * f64::from(k)).collect();
    call_stops_soon(&plates(100), "thermal", json!({ "temps": temps }));
}

/// ズームカーブは、点の途中でも止まる。どこで止めても、解きかけの点を成功で返さない
#[test]
fn zoom_curves_stop_soon_and_never_keep_a_half_solved_point() {
    let s = Session::new();
    let f = root().join("examples/projects/P17_zoom_three_groups.json");
    let q = json!({ "file": f, "glass_dirs": [root().join("tests/glass")] });
    s.call("load", &q, None).unwrap();
    let q = json!({ "vars": ["G1.shift", "G2.shift"], "steps": 60 });
    call_stops_soon(&s, "zoom", q);
    let q =
        json!({ "vars": ["G1.shift", "G2.shift", "G3.shift"], "configs": ["wide"], "rings": 20 });
    let t0 = Instant::now();
    let whole = s.call("zoom", &q, None).unwrap();
    let full = t0.elapsed();
    for k in 1..20 {
        let token = CancelToken::new();
        let r = std::thread::scope(|sc| {
            sc.spawn(|| {
                std::thread::sleep(full * k / 20);
                token.cancel();
            });
            with_cancel(Some(&token), || s.call("zoom", &q, None))
        });
        match r {
            // 頼む前に終わった
            Ok(v) => assert_eq!(v, whole, "{k}"),
            // 画面は符号で「停止」と見分ける
            Err(e) => assert_eq!(e.data_code.as_deref(), Some("cancelled"), "{k}"),
        }
    }
}
