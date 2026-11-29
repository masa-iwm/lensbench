//! `lensbench serve --http <port>`: Web 版の画面（wasm）を配り、ブラウザの窓に serve の系を写す（埋め込み）。
//!
//! 別アプリ（Python など）は `gui_url` で URL を受けてブラウザ（埋め込みのブラウザ部品でもよい）で開く。開いた窓は
//! Web 版の「別の窓」と同じ作り（`web_tabs::Calc`）で、運びだけを BroadcastChannel から WebSocket に替えたもの。
//! 窓は自分の Web Worker で計算して描き、serve は系の写しを送るだけ（画面を送らない）。書式は docs/serve.md。
//!
//! - 静的ファイル: `--web-dir`（既定は exe の隣の `web/`。scripts/build_web.sh の出力）を GET で配る
//! - `/ws?main=<token>`: WebSocket。token は起動ごとの乱数で、`gui_url` の URL にだけ入る（知らない者はつなげない）。
//!   窓 → serve はテキスト（JSON、`{sid, from, hello}` など窓の知らせ）、serve → 窓はバイナリ（`LBD1` の頭の系の写し:
//!   平たい系ファイルと、そのガラスのカタログのファイル）。系を変えるたび（[`Session::rev`]）と、窓が始まった・
//!   送り直しを頼んだときに送る
//! - Host を確かめる（`--allow-remote` でなければ localhost の名前だけ。DNS の付け替えでよそのページから読ませない）。
//!   WebSocket は Origin も確かめる（同じ Host から開いたページだけ）

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::OnceLock;
use std::time::Duration;

use crate::Session;
use serde_json::{json, Value};

/// 待ち受けている所（`gui_url` が URL を作る）
struct Listen {
    host: String,
    port: u16,
    token: String,
}

static LISTEN: OnceLock<Listen> = OnceLock::new();
/// `gui_url` で配った窓の番号
static NEXT_PANEL: AtomicU64 = AtomicU64::new(1);

/// 系の写しのバイト列の印（web_tabs と同じ）
const DOC: &[u8; 4] = b"LBD1";
/// 窓から受ける 1 つのメッセージの上限 [bytes]
const MAX_MSG: usize = 1 << 20;

/// `--web-dir` を省いたときの置き場（exe の隣の web/）
pub(crate) fn default_web_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("web")))
        .unwrap_or_else(|| PathBuf::from("web"))
}

/// 待ち受けを始める（裏のスレッドで受ける）。選んだポートを返す
pub(crate) fn start(
    sess: &'static Session,
    host: &str,
    port: u16,
    web_dir: PathBuf,
    allow_remote: bool,
) -> std::io::Result<u16> {
    let l = TcpListener::bind((host, port))?;
    let port = l.local_addr()?.port();
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    let _ = LISTEN.set(Listen {
        host,
        port,
        token: token(),
    });
    std::thread::spawn(move || {
        for c in l.incoming() {
            let Ok(c) = c else { continue };
            let dir = web_dir.clone();
            std::thread::spawn(move || {
                if let Err(e) = connection(sess, c, &dir, allow_remote) {
                    eprintln!("lensbench serve --http: {e}");
                }
            });
        }
    });
    Ok(port)
}

/// `gui_url` の答え: params の `panel`（解析のサブコマンドの名前、既定 layout）の窓を開く URL
pub(crate) fn gui_url(params: &Value) -> Result<Value, String> {
    let l = LISTEN
        .get()
        .ok_or("gui_url needs the web server (start with lensbench serve --http <port>)")?;
    let cmd = params["panel"].as_str().unwrap_or("layout");
    if cmd.is_empty()
        || !cmd
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(format!("panel {cmd:?} is not an analysis name"));
    }
    let id = NEXT_PANEL.fetch_add(1, Ordering::Relaxed);
    let url = format!(
        "http://{}:{}/?panel={id}&main={}&ws=1&cmd={cmd}",
        l.host, l.port, l.token
    );
    Ok(json!({ "url": url }))
}

/// 推し量れない 128 ビットの token（標準の HashMap の鍵の種は OS の乱数）
fn token() -> String {
    use std::hash::{BuildHasher, Hasher};
    (0..2)
        .map(|i| {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u64(i);
            h.write_u128(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos()),
            );
            format!("{:016x}", h.finish())
        })
        .collect()
}

/// 要求の頭（要求行と見出し）
struct Head {
    method: String,
    path: String,
    query: String,
    headers: Vec<(String, String)>,
}

impl Head {
    fn get(&self, k: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(k))
            .map(|(_, v)| v.as_str())
    }

    fn param(&self, k: &str) -> Option<&str> {
        self.query
            .split('&')
            .find_map(|kv| kv.strip_prefix(k)?.strip_prefix('='))
    }
}

fn read_head(r: &mut impl BufRead) -> std::io::Result<Option<Head>> {
    let mut lines = Vec::new();
    let mut total = 0;
    loop {
        let mut l = String::new();
        if r.read_line(&mut l)? == 0 {
            return Ok(None);
        }
        total += l.len();
        if total > 16 << 10 {
            return Err(std::io::Error::other("request head too large"));
        }
        let l = l.trim_end().to_string();
        if l.is_empty() {
            break;
        }
        lines.push(l);
    }
    let Some(first) = lines.first() else {
        return Ok(None);
    };
    let mut it = first.split(' ');
    let method = it.next().unwrap_or("").to_string();
    let target = it.next().unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let headers = lines[1..]
        .iter()
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    Ok(Some(Head {
        method,
        path: path.to_string(),
        query: query.to_string(),
        headers,
    }))
}

/// Host（と Origin）の名前が受けてよいものか: --allow-remote でなければ localhost の名前だけ
fn host_ok(host: &str, allow_remote: bool) -> bool {
    if allow_remote {
        return true;
    }
    let name = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => host.rsplit_once(':').map_or(host, |(n, _)| n),
    };
    matches!(name, "127.0.0.1" | "localhost" | "::1")
}

fn connection(sess: &Session, c: TcpStream, dir: &Path, allow_remote: bool) -> std::io::Result<()> {
    c.set_nodelay(true).ok();
    let mut r = BufReader::new(c.try_clone()?);
    let mut w = c;
    while let Some(h) = read_head(&mut r)? {
        let host = h.get("host").unwrap_or("");
        if !host_ok(host, allow_remote) {
            return respond(&mut w, 403, "text/plain", b"forbidden host");
        }
        let ws = h
            .get("upgrade")
            .is_some_and(|u| u.eq_ignore_ascii_case("websocket"));
        if h.path == "/ws" && ws {
            return websocket(sess, &h, r, w);
        }
        if h.method != "GET" && h.method != "HEAD" {
            respond(&mut w, 405, "text/plain", b"method not allowed")?;
            continue;
        }
        match static_file(dir, &h.path) {
            // HEAD は本体を送らず、Content-Length は GET と同じ長さ（HTTP の決まり）
            Some((body, ty)) => send(&mut w, 200, ty, &body, h.method != "HEAD")?,
            None => respond(&mut w, 404, "text/plain", b"not found")?,
        }
        if h.get("connection")
            .is_some_and(|v| v.eq_ignore_ascii_case("close"))
        {
            break;
        }
    }
    Ok(())
}

fn respond(w: &mut impl Write, code: u16, ty: &str, body: &[u8]) -> std::io::Result<()> {
    send(w, code, ty, body, true)
}

/// 答えを書く。with_body が false（HEAD）なら見出しだけ（Content-Length は本体の長さ）
fn send(
    w: &mut impl Write,
    code: u16,
    ty: &str,
    body: &[u8],
    with_body: bool,
) -> std::io::Result<()> {
    let reason = match code {
        200 => "OK",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "Method Not Allowed",
    };
    // COOP・COEP: ページを cross-origin isolated にして、計算の Web Worker がスレッドを使えるように（docs/web.md）
    write!(
        w,
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {ty}\r\nContent-Length: {}\r\n\
         Cache-Control: no-cache\r\nCross-Origin-Opener-Policy: same-origin\r\n\
         Cross-Origin-Embedder-Policy: require-corp\r\nX-Content-Type-Options: nosniff\r\n\r\n",
        body.len()
    )?;
    if with_body {
        w.write_all(body)?;
    }
    w.flush()
}

/// Windows の予約名（`CON`・`NUL`・`COM1` など。拡張子があっても装置を開く）。どの OS でも断る（段は ASCII の英数字と
/// `-` `_` `.` だけなので、`CONIN$`・上付き数字の `COM¹` は先に断っている）
fn windows_device(seg: &str) -> bool {
    let stem = seg
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    match stem.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" => true,
        _ => {
            let (head, tail) = stem.split_at(stem.len().min(3));
            matches!(head, "COM" | "LPT")
                && tail.len() == 1
                && tail
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, 0xB9 | 0xB2 | 0xB3))
        }
    }
}

/// 置き場の中のファイル（`..`・隠しファイルは断る）と、その Content-Type
fn static_file(dir: &Path, path: &str) -> Option<(Vec<u8>, &'static str)> {
    let rel = path.trim_start_matches('/');
    let rel = if rel.is_empty() || rel.ends_with('/') {
        format!("{rel}index.html")
    } else {
        rel.to_string()
    };
    // 段は英数字と `-` `_` `.` だけ（`:`・`\\` を通すと Windows では `C:/...` がドライブのパスになり置き場の外を返す）。
    // 念のため、つないだ後も置き場の下の普通の名前だけかを確かめる
    let safe = |s: &str| {
        !s.is_empty()
            && !s.starts_with('.')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            && !windows_device(s)
    };
    if !rel.split('/').all(safe)
        || !Path::new(&rel)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return None;
    }
    let p = dir.join(&rel);
    let ty = match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript",
        "wasm" => "application/wasm",
        "css" => "text/css",
        "json" | "webmanifest" => "application/json",
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        _ => "application/octet-stream",
    };
    std::fs::read(p).ok().map(|b| (b, ty))
}

/// WebSocket の 1 本: 窓の知らせを受け、系の写しを送る
fn websocket(
    sess: &Session,
    h: &Head,
    r: BufReader<TcpStream>,
    mut w: TcpStream,
) -> std::io::Result<()> {
    let l = LISTEN.get().expect("listening");
    let host = h.get("host").unwrap_or("");
    let origin_ok = h
        .get("origin")
        .is_none_or(|o| o.split_once("://").is_some_and(|(_, a)| a == host));
    let key = h.get("sec-websocket-key").unwrap_or("");
    if h.param("main") != Some(l.token.as_str()) || !origin_ok || key.is_empty() {
        return respond(&mut w, 403, "text/plain", b"forbidden");
    }
    let accept = base64(&sha1(
        format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes(),
    ));
    write!(
        w,
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    )?;
    w.flush()?;
    // 受けるのは別のスレッドで（送るのはこのスレッド。系の版を見て送る）
    let (tx, rx) = mpsc::channel::<In>();
    std::thread::spawn(move || {
        let mut r = r;
        loop {
            let m = read_frame(&mut r);
            let end = !matches!(m, Ok(In::Text(_)));
            if tx.send(m.unwrap_or(In::Close)).is_err() || end {
                break;
            }
        }
    });
    let mut panel: Option<u64> = None;
    let mut sent_rev: Option<u64> = None;
    loop {
        let mut again = false;
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(In::Text(t)) => {
                let Ok(m) = serde_json::from_str::<Value>(&t) else {
                    continue;
                };
                if m["sid"].as_str() != Some(l.token.as_str()) {
                    continue;
                }
                if m["bye"].as_bool() == Some(true) {
                    break;
                }
                if let Some(id) = m["from"].as_u64() {
                    if panel != Some(id) {
                        panel = Some(id);
                        again = true;
                    }
                }
                again |= ["hello", "resend", "flat"]
                    .iter()
                    .any(|k| m[*k].as_bool() == Some(true));
            }
            Ok(In::Close) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let Some(id) = panel else { continue };
        let rev = sess.rev();
        if again || sent_rev != Some(rev) {
            if let Some(doc) = doc_frame(sess, &l.token, id) {
                write_frame(&mut w, 0x2, &doc)?;
            }
            sent_rev = Some(rev);
        }
    }
    let _ = write_frame(&mut w, 0x8, &[]);
    Ok(())
}

/// 系の写し: `LBD1` の頭・JSON の長さ・JSON（読み方と、後ろに続くファイル）・系ファイル・カタログのファイル。
/// 窓は相対パスを自分の一時フォルダの下に置く（web_tabs）。系が無ければ None
fn doc_frame(sess: &Session, token: &str, to: u64) -> Option<Vec<u8>> {
    let (txt, cats) = match sess.system_file() {
        Ok(Some(x)) => x,
        Ok(None) => return None,
        Err(e) => {
            eprintln!("lensbench serve --http: {e}");
            return None;
        }
    };
    let mut files = vec![json!(["system.json", txt.len()])];
    let mut body = txt.into_bytes();
    for p in cats {
        let (Some(name), Ok(b)) = (
            p.file_name().and_then(|n| n.to_str()),
            lensbench_core::vfs::read(&p),
        ) else {
            continue;
        };
        files.push(json!([format!("glass/{name}"), b.len()]));
        body.extend(b);
    }
    let how = json!({
        "load": crate::LoadReq {
            file: "system.json".into(),
            glass_dirs: vec!["glass".into()],
            ..Default::default()
        },
        "ops": [],
        "flat": true,
        "files": files,
    })
    .to_string();
    let mut out = DOC.to_vec();
    out.push(token.len().min(255) as u8);
    out.extend_from_slice(&token.as_bytes()[..token.len().min(255)]);
    out.extend_from_slice(&to.to_le_bytes());
    out.extend_from_slice(&(how.len() as u32).to_le_bytes());
    out.extend_from_slice(how.as_bytes());
    out.extend(body);
    Some(out)
}

/// 窓から受けたもの
enum In {
    Text(String),
    Close,
}

/// 窓からのメッセージを 1 つ読む（分けて送られたものはつなぐ。バイナリは使わないので捨てる）
fn read_frame(r: &mut impl Read) -> std::io::Result<In> {
    let mut msg = Vec::new();
    let mut kind = None;
    loop {
        let mut h = [0u8; 2];
        r.read_exact(&mut h)?;
        let fin = h[0] & 0x80 != 0;
        let op = h[0] & 0x0F;
        let masked = h[1] & 0x80 != 0;
        let mut len = (h[1] & 0x7F) as u64;
        if len == 126 {
            let mut b = [0u8; 2];
            r.read_exact(&mut b)?;
            len = u16::from_be_bytes(b) as u64;
        } else if len == 127 {
            let mut b = [0u8; 8];
            r.read_exact(&mut b)?;
            len = u64::from_be_bytes(b);
        }
        // 窓（ブラウザ）から来るものは必ずマスクされている
        if !masked || len as usize > MAX_MSG || msg.len() + len as usize > MAX_MSG {
            return Ok(In::Close);
        }
        let mut mask = [0u8; 4];
        r.read_exact(&mut mask)?;
        let mut data = vec![0u8; len as usize];
        r.read_exact(&mut data)?;
        for (i, b) in data.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
        match op {
            0x8 => return Ok(In::Close),
            // ping・pong はブラウザからは来ない（来ても捨てる）
            0x9 | 0xA => continue,
            0x0 => {}
            _ => kind = Some(op),
        }
        msg.extend(data);
        if fin {
            return Ok(match kind {
                Some(0x1) => In::Text(String::from_utf8_lossy(&msg).into_owned()),
                _ => In::Text(String::new()),
            });
        }
    }
}

/// 1 つのフレームを送る（serve から窓へはマスクしない）
fn write_frame(w: &mut impl Write, op: u8, data: &[u8]) -> std::io::Result<()> {
    let mut h = vec![0x80 | op];
    match data.len() {
        n if n < 126 => h.push(n as u8),
        n if n <= 0xFFFF => {
            h.push(126);
            h.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            h.push(127);
            h.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    w.write_all(&h)?;
    w.write_all(data)?;
    w.flush()
}

/// SHA-1（WebSocket の握手の Sec-WebSocket-Accept だけに使う。安全のための hash ではない）
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut m = data.to_vec();
    m.push(0x80);
    while m.len() % 64 != 56 {
        m.push(0);
    }
    m.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for chunk in m.chunks(64) {
        let mut w = [0u32; 80];
        for (wi, b) in w.iter_mut().zip(chunk.as_chunks::<4>().0) {
            *wi = u32::from_be_bytes(*b);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let t = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = t;
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 20];
    for (i, x) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&x.to_be_bytes());
    }
    out
}

fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                s.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handshake_accept() {
        // RFC 6455 の例
        let k = "dGhlIHNhbXBsZSBub25jZQ==258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
        assert_eq!(base64(&sha1(k.as_bytes())), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
        assert_eq!(base64(b"ab"), "YWI=");
        assert_eq!(base64(b"a"), "YQ==");
    }

    #[test]
    fn frames_roundtrip() {
        let mut out = Vec::new();
        write_frame(&mut out, 0x2, &vec![7u8; 70000]).unwrap();
        assert_eq!(out[1], 127);
        assert_eq!(out.len(), 10 + 70000);
        // ブラウザの形（マスクつき・2 つに分けたテキスト）
        let masked = |op: u8, fin: bool, d: &[u8]| {
            let mask = [1u8, 2, 3, 4];
            let mut f = vec![if fin { 0x80 } else { 0 } | op, 0x80 | d.len() as u8];
            f.extend(mask);
            f.extend(d.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
            f
        };
        let mut b = masked(0x1, false, b"{\"a\":");
        b.extend(masked(0x9, true, b"p"));
        b.extend(masked(0x0, true, b"1}"));
        let mut r = std::io::Cursor::new(b);
        assert!(matches!(read_frame(&mut r).unwrap(), In::Text(t) if t == "{\"a\":1}"));
        // マスクの無いものは閉じる
        let mut r = std::io::Cursor::new(vec![0x81, 0x01, b'x']);
        assert!(matches!(read_frame(&mut r).unwrap(), In::Close));
    }

    #[test]
    fn hosts_and_files() {
        assert!(host_ok("127.0.0.1:7011", false));
        assert!(host_ok("localhost:7011", false));
        assert!(host_ok("[::1]:7011", false));
        assert!(!host_ok("evil.example:7011", false));
        assert!(host_ok("evil.example:7011", true));
        let d = std::env::temp_dir();
        assert!(static_file(&d, "/../etc/passwd").is_none());
        assert!(static_file(&d, "/.hidden").is_none());
        assert!(static_file(&d, "/a//b").is_none());
        // Windows のドライブ・UNC・区切りの \\ は置き場の外を指せるので断る
        assert!(static_file(&d, "/C:/Windows/win.ini").is_none());
        assert!(static_file(&d, "/C:").is_none());
        assert!(static_file(&d, "/a\\..\\b").is_none());
        assert!(static_file(&d, "/%2e%2e/x").is_none());
        for dev in [
            "CON",
            "nul",
            "con.txt",
            "a/Com1.js",
            "LPT9.html",
            "aux.tar.gz",
        ] {
            assert!(windows_device(dev.rsplit('/').next().unwrap()), "{dev}");
            assert!(static_file(&d, &format!("/{dev}")).is_none(), "{dev}");
        }
        for ok in ["console.js", "com10.js", "index.html", "lpt.css", "COM.js"] {
            assert!(!windows_device(ok), "{ok}");
        }
    }

    /// HEAD の答えは本体を送らず、Content-Length は本体の長さ
    #[test]
    fn head_sends_the_length_without_the_body() {
        let mut out = Vec::new();
        send(&mut out, 200, "text/plain", b"hello", false).unwrap();
        let t = String::from_utf8(out).unwrap();
        assert!(t.contains("Content-Length: 5\r\n"), "{t}");
        assert!(t.ends_with("\r\n\r\n"), "{t}");
        let mut out = Vec::new();
        send(&mut out, 200, "text/plain", b"hello", true).unwrap();
        assert!(String::from_utf8(out).unwrap().ends_with("\r\n\r\nhello"));
    }
}
