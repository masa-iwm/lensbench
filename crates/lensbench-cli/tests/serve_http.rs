//! serve --http: Web 版の画面を配り、`gui_url` の窓（WebSocket）に系の写しを送る。token・Host を確かめる

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use serde_json::{json, Value};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

struct Serve {
    child: Child,
    rpc: BufReader<TcpStream>,
    http: Option<u16>,
}

impl Drop for Serve {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start(extra: &[&str]) -> Serve {
    let mut child = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(ROOT)
        .env_remove("LENSBENCH_GLASSCAT")
        .args([
            "--threads",
            "1",
            "serve",
            "tests/refs/A0/system.zmx",
            "--glass-dir",
            "tests/glass",
        ])
        .args(["--port", "0"])
        .args(extra)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.as_mut().unwrap())
        .read_line(&mut line)
        .unwrap();
    let v: Value = serde_json::from_str(&line).unwrap();
    let s = TcpStream::connect(("127.0.0.1", v["port"].as_u64().unwrap() as u16)).unwrap();
    Serve {
        child,
        rpc: BufReader::new(s),
        http: v["http"].as_u64().map(|p| p as u16),
    }
}

impl Serve {
    fn call(&mut self, method: &str, params: Value) -> Value {
        let m = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        writeln!(self.rpc.get_mut(), "{m}").unwrap();
        let mut line = String::new();
        self.rpc.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }
}

/// 生の HTTP 要求を送り、応答の頭（状態行と見出し）と本文を返す
fn http(port: u16, req: &str) -> (String, Vec<u8>, TcpStream) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    s.write_all(req.as_bytes()).unwrap();
    let mut r = BufReader::new(s.try_clone().unwrap());
    let mut head = String::new();
    loop {
        let mut l = String::new();
        r.read_line(&mut l).unwrap();
        if l.trim().is_empty() {
            break;
        }
        head.push_str(&l);
    }
    let n = head
        .lines()
        .find_map(|l| l.strip_prefix("Content-Length: "))
        .map_or(0, |n| n.trim().parse().unwrap());
    let mut body = vec![0; n];
    r.read_exact(&mut body).unwrap();
    (head, body, s)
}

fn get(port: u16, path: &str, host: &str) -> (String, Vec<u8>) {
    let (h, b, _) = http(
        port,
        &format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"),
    );
    (h, b)
}

/// ブラウザの形（マスクつき）でテキストを 1 つ送る
fn send_text(s: &mut TcpStream, t: &str) {
    let mask = [9u8, 8, 7, 6];
    let mut f = vec![0x81, 0x80 | t.len() as u8];
    f.extend(mask);
    f.extend(t.bytes().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    s.write_all(&f).unwrap();
}

/// serve から 1 つのフレームを読む: (op, 中身)
fn read_frame(s: &mut TcpStream) -> (u8, Vec<u8>) {
    let mut h = [0u8; 2];
    s.read_exact(&mut h).unwrap();
    let mut n = (h[1] & 0x7F) as usize;
    if n == 126 {
        let mut b = [0u8; 2];
        s.read_exact(&mut b).unwrap();
        n = u16::from_be_bytes(b) as usize;
    } else if n == 127 {
        let mut b = [0u8; 8];
        s.read_exact(&mut b).unwrap();
        n = u64::from_be_bytes(b) as usize;
    }
    let mut d = vec![0; n];
    s.read_exact(&mut d).unwrap();
    (h[0] & 0x0F, d)
}

/// 系の写しのフレームの (宛先, 読み方の JSON, 後ろのファイルの長さ)
fn doc(d: &[u8], token: &str) -> (u64, Value, usize) {
    assert_eq!(&d[..4], b"LBD1");
    let n = d[4] as usize;
    assert_eq!(std::str::from_utf8(&d[5..5 + n]).unwrap(), token);
    let to = u64::from_le_bytes(d[5 + n..13 + n].try_into().unwrap());
    let j = u32::from_le_bytes(d[13 + n..17 + n].try_into().unwrap()) as usize;
    let how: Value = serde_json::from_slice(&d[17 + n..17 + n + j]).unwrap();
    (to, how, d.len() - 17 - n - j)
}

#[test]
fn http_serves_the_page_and_copies_the_system() {
    let web = std::env::temp_dir().join(format!("lb-serve-http-{}", std::process::id()));
    std::fs::create_dir_all(&web).unwrap();
    std::fs::write(web.join("index.html"), "<p>lensbench</p>").unwrap();
    let mut sv = start(&["--http", "0", "--web-dir", web.to_str().unwrap()]);
    let port = sv.http.expect("http port in the ready line");
    let host = format!("127.0.0.1:{port}");

    // 静的ファイル（COOP・COEP つき）。置き場の外・知らない Host は断る
    let (h, b) = get(port, "/", &host);
    assert!(h.starts_with("HTTP/1.1 200"), "{h}");
    assert!(h.contains("Cross-Origin-Embedder-Policy: require-corp"));
    assert_eq!(b, b"<p>lensbench</p>");
    assert!(get(port, "/../Cargo.toml", &host)
        .0
        .starts_with("HTTP/1.1 404"));
    assert!(get(port, "/", &format!("evil.example:{port}"))
        .0
        .starts_with("HTTP/1.1 403"));

    // gui_url の URL の token でだけ WebSocket につなげる
    let url = sv.call("gui_url", json!({ "panel": "spot" }))["result"]["url"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(url.starts_with(&format!("http://{host}/?panel=")), "{url}");
    assert!(url.ends_with("&ws=1&cmd=spot"), "{url}");
    let token = url
        .split("main=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_string();
    assert!(sv.call("gui_url", json!({ "panel": "a b" }))["error"].is_object());
    let ws = |tok: &str, origin: &str| {
        format!(
            "GET /ws?main={tok} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Origin: {origin}\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
        )
    };
    let origin = format!("http://{host}");
    assert!(http(port, &ws("nope", &origin))
        .0
        .starts_with("HTTP/1.1 403"));
    assert!(http(port, &ws(&token, "http://evil.example"))
        .0
        .starts_with("HTTP/1.1 403"));
    let (h, _, mut s) = http(port, &ws(&token, &origin));
    assert!(h.starts_with("HTTP/1.1 101"), "{h}");
    assert!(
        h.contains("Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo="),
        "{h}"
    );

    // 窓が始まると系の写し（平たい系ファイルとガラスのカタログ）が来る
    send_text(
        &mut s,
        &json!({ "sid": token, "from": 7, "hello": true }).to_string(),
    );
    let (op, d) = read_frame(&mut s);
    assert_eq!(op, 2);
    let (to, how, rest) = doc(&d, &token);
    assert_eq!(to, 7);
    assert_eq!(how["flat"], true);
    assert_eq!(how["load"]["file"], "system.json");
    let files = how["files"].as_array().unwrap();
    assert_eq!(files[0][0], "system.json");
    assert!(files
        .iter()
        .any(|f| f[0].as_str().unwrap().starts_with("glass/")));
    assert_eq!(
        files
            .iter()
            .map(|f| f[1].as_u64().unwrap() as usize)
            .sum::<usize>(),
        rest
    );

    // 系を変えると送り直す
    assert!(sv.call("set", json!({ "values": { "3.t": 12.5 } }))["result"].is_object());
    let (op, d) = read_frame(&mut s);
    assert_eq!(op, 2);
    let start = d.len() - rest;
    let txt = String::from_utf8_lossy(&d[start..]);
    assert!(
        txt.contains("12.5"),
        "the copy should hold the new thickness"
    );

    // 窓が閉じたと知らせれば、こちらが切らなくても serve がつながりを切る（受けるスレッドを残さない）
    send_text(&mut s, &json!({ "sid": token, "bye": true }).to_string());
    assert_eq!(read_frame(&mut s).0, 8);
    s.set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .unwrap();
    assert_eq!(s.read(&mut [0]).unwrap(), 0);
    let _ = std::fs::remove_dir_all(&web);
}

#[test]
fn gui_url_needs_http() {
    let mut sv = start(&[]);
    assert!(sv.http.is_none());
    let e = sv.call("gui_url", json!({}));
    assert!(e["error"]["message"].as_str().unwrap().contains("--http"));
}
