//! serve の待ち受け（`lensbench serve` と、serve --gui の GUI の exe が使う）: 系を読み込んだまま待ち受け、外から JSON-RPC で系の変更・解析を繰り返す。
//!
//! 毎回の起動・読み込み・前処理を省いて「解析 → 別アプリで系を更新 → 再解析」のループを速くする。
//! 書式は docs/serve.md。要点:
//!
//! - TCP で 1 行 1 要求の JSON-RPC 2.0（改行で終わる JSON）。既定は 127.0.0.1 だけで待ち受ける
//! - 配列は JSON に入れず、ヘッダの `"bin": [{"name", "dtype", "shape"}, ...]` に並べ、改行の直後に
//!   その順で生のバイト列（リトルエンディアン、C 順）を続ける。要求・応答とも同じ形
//! - 要求を処理する場（系・変更の記録）は lensbench-engine の [`Session`]。1 プロセスに文書（場）を複数開ける
//!   （[`docs::Docs`]。params の `doc` で選び、省けば既定の文書）。系を変える要求は文書ごとに 1 つずつ、読むだけの要求は並行に
//! - 解析（`analyze`）は CLI のサブコマンドと同じ引数・同じ結果。系はファイルを読まず、読み込んだ系を使う

pub mod docs;
pub mod gui;
#[doc(hidden)]
pub mod http;
mod ipc;

use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use web_time::Instant;

use crate::{Bin, CallError, Data, Files, Session, SysSpec};
use lensbench_core::coating::C64;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// 待ち受けの設定（CLI の `lensbench serve` の引数。意味は docs/serve.md）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServeOpts {
    /// 最初に読む系
    pub file: Option<PathBuf>,
    pub glass_dir: Vec<PathBuf>,
    pub lens_catalog: Vec<PathBuf>,
    /// マルチコンフィグの番号（1 から）
    pub cfg: usize,
    pub state: Option<String>,
    /// ビームスプリッターの道（T・R の並び）
    pub path: Option<String>,
    pub host: String,
    pub port: u16,
    pub port_file: Option<PathBuf>,
    pub allow_remote: bool,
    pub root: Option<PathBuf>,
    pub max_request_bytes: u64,
    pub pipe: Option<String>,
    pub http: Option<u16>,
    pub web_dir: Option<PathBuf>,
}

impl Default for ServeOpts {
    fn default() -> Self {
        ServeOpts {
            file: None,
            glass_dir: Vec::new(),
            lens_catalog: Vec::new(),
            cfg: 1,
            state: None,
            path: None,
            host: "127.0.0.1".into(),
            port: 7010,
            port_file: None,
            allow_remote: false,
            root: None,
            max_request_bytes: 2 << 30,
            pipe: None,
            http: None,
            web_dir: None,
        }
    }
}

/// 共有メモリを使ってよいか（--allow-remote では使わない）
static SHM_OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// ヘッダの "bin" から配列の並びと大きさを読む
/// 配列の名前・dtype・形・バイト数・共有メモリの位置
type Layout = Vec<(String, String, Vec<usize>, usize, Option<u64>)>;

#[doc(hidden)]
pub fn bin_layout(h: &Value, limit: u64) -> lensbench_core::Result<Layout> {
    let Some(list) = h.get("bin") else {
        return Ok(Vec::new());
    };
    let list = list.as_array().ok_or("bin must be an array")?;
    let mut total: u64 = 0;
    list.iter()
        .map(|b| {
            let name = b["name"].as_str().ok_or("bin has no name")?.to_string();
            let dtype = b["dtype"].as_str().ok_or("bin has no dtype")?.to_string();
            let shape: Vec<usize> = match &b["shape"] {
                Value::Array(a) => a
                    .iter()
                    .map(|x| {
                        x.as_u64()
                            .map(|x| x as usize)
                            .ok_or("shape must be integers")
                    })
                    .collect::<Result<_, _>>()?,
                Value::Number(n) => vec![n.as_u64().ok_or("shape must be integers")? as usize],
                _ => return Err("bin has no shape".to_string()),
            };
            let item = match dtype.as_str() {
                "<f8" | "f8" | "float64" => 8,
                "<i4" | "i4" | "int32" => 4,
                "|u1" | "u1" | "uint8" | "|b1" | "b1" | "bool" => 1,
                "<c16" | "c16" | "complex128" => 16,
                d => {
                    return Err(format!(
                        "dtype {d} can't be used (<f8, <i4, |u1, |b1, <c16)"
                    ))
                }
            };
            // 積のあふれと、要求の合計の上限を確かめてから確保する
            let too_big =
                || format!("bin is too large (total limit {limit} bytes, --max-request-bytes)");
            let nb = shape
                .iter()
                .try_fold(item as u64, |a, &d| a.checked_mul(d as u64))
                .ok_or_else(too_big)?;
            total = total.checked_add(nb).ok_or_else(too_big)?;
            if total > limit {
                return Err(too_big());
            }
            let nb = usize::try_from(nb).map_err(|_| too_big())?;
            let off = match b.get("offset") {
                None | Some(Value::Null) => None,
                Some(v) => Some(
                    v.as_u64()
                        .ok_or("bin offset must be an integer 0 or more")?,
                ),
            };
            Ok((name, dtype, shape, nb, off))
        })
        .collect::<Result<_, String>>()
        .map_err(Into::into)
}

fn decode(dtype: &str, b: &[u8]) -> Data {
    match dtype {
        "<f8" | "f8" | "float64" => Data::F64(
            b.as_chunks::<8>()
                .0
                .iter()
                .map(|c| f64::from_le_bytes(*c))
                .collect(),
        ),
        "<i4" | "i4" | "int32" => Data::I32(
            b.as_chunks::<4>()
                .0
                .iter()
                .map(|c| i32::from_le_bytes(*c))
                .collect(),
        ),
        "<c16" | "c16" | "complex128" => Data::C64(
            b.as_chunks::<8>()
                .0
                .as_chunks::<2>()
                .0
                .iter()
                .map(|[re, im]| C64::new(f64::from_le_bytes(*re), f64::from_le_bytes(*im)))
                .collect(),
        ),
        "|b1" | "b1" | "bool" => Data::Bool(b.iter().map(|&x| x != 0).collect()),
        _ => Data::U8(b.to_vec()),
    }
}

/// 1 つのメッセージ（ヘッダの JSON と配列）
#[doc(hidden)]
pub struct Msg {
    pub head: Value,
    pub bins: Vec<Bin>,
    /// 共有メモリの配列が読めなかった（ストリームは続けられる）
    pub shm_err: Option<lensbench_core::Error>,
}

/// ヘッダの共有メモリの名前と、応答を書き始める位置
fn shm_spec(head: &Value) -> Option<(String, u64)> {
    let s = head.get("shm")?;
    let name = s.get("name")?.as_str()?.to_string();
    let out = s.get("out").and_then(Value::as_u64).unwrap_or(0);
    Some((name, out))
}

fn open_shm(head: &Value) -> lensbench_core::Result<ipc::Shm> {
    if !SHM_OK.get().copied().unwrap_or(false) {
        return Err("shared memory can't be used (--allow-remote, or outside serve)".into());
    }
    let (name, _) = shm_spec(head).ok_or("bin has an offset but no shm name")?;
    ipc::Shm::open(&name)
}

/// ヘッダ（JSON の 1 行）の長さの上限 [バイト]
const HEAD_MAX: u64 = 1 << 20;

/// メッセージを読む（接続が閉じたら None）。JSON が読めないときは Err（配列の長さが分からないので続けられない）
#[doc(hidden)]
pub fn read_msg(
    r: &mut impl BufRead,
    limit: u64,
) -> std::io::Result<Option<lensbench_core::Result<Msg>>> {
    let mut line = Vec::new();
    loop {
        line.clear();
        // ヘッダの行は HEAD_MAX まで（改行の無い巨大な入力でメモリを使い切らない。続きは読めないので接続を切る）
        if std::io::Read::take(&mut *r, HEAD_MAX).read_until(b'\n', &mut line)? == 0 {
            return Ok(None);
        }
        if line.last() != Some(&b'\n') && line.len() as u64 >= HEAD_MAX {
            let e = format!("a header line is longer than {HEAD_MAX} bytes");
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, e));
        }
        if line.iter().any(|c| !c.is_ascii_whitespace()) {
            break;
        }
    }
    let head: Value = match serde_json::from_slice(&line) {
        Ok(v) => v,
        Err(e) => return Ok(Some(Err(format!("JSON can't be read: {e}").into()))),
    };
    let layout = match bin_layout(&head, limit) {
        Ok(l) => l,
        Err(e) => return Ok(Some(Err(e))),
    };
    let mut bins = Vec::with_capacity(layout.len());
    let mut buf = Vec::new();
    let mut shm = None;
    let mut shm_err = None;
    for (name, dtype, shape, nb, off) in layout {
        buf.clear();
        match off {
            // ヘッダの大きさは相手の言い値なので先に確保せず、届いた分だけ伸ばす
            None => {
                let n = std::io::Read::take(&mut *r, nb as u64).read_to_end(&mut buf)?;
                if n < nb {
                    let e = format!("bin {name} ended after {n} of {nb} bytes");
                    return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, e));
                }
            }
            Some(_) if shm_err.is_some() => continue,
            Some(off) => {
                if shm.is_none() {
                    match open_shm(&head) {
                        Ok(m) => shm = Some(m),
                        Err(e) => {
                            shm_err = Some(e);
                            continue;
                        }
                    }
                }
                let Some(m) = shm.as_ref() else { continue };
                if let Err(e) = m.read(off, nb, &mut buf) {
                    shm_err = Some(e);
                    continue;
                }
            }
        }
        bins.push(Bin {
            name,
            shape,
            data: decode(&dtype, &buf),
        });
    }
    Ok(Some(Ok(Msg {
        head,
        bins,
        shm_err,
    })))
}

/// 次のメッセージを読む（[`read_msg`]）。始まりの空白は飛ばして待ち、1 バイト目が届いてから読み終わるまでの間だけ
/// `in_msg(true)` にする（要求の間が空くのは普通のことで、途中で黙るのは相手が止まっている）
#[doc(hidden)]
pub fn next_msg(
    r: &mut impl BufRead,
    limit: u64,
    in_msg: impl Fn(bool) -> std::io::Result<()>,
) -> std::io::Result<Option<lensbench_core::Result<Msg>>> {
    loop {
        let b = match r.fill_buf() {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if b.is_empty() {
            return Ok(None);
        }
        let (n, len) = (
            b.iter().take_while(|c| c.is_ascii_whitespace()).count(),
            b.len(),
        );
        r.consume(n);
        if n < len {
            break;
        }
    }
    in_msg(true)?;
    let m = read_msg(r, limit).map_err(|e| match e.kind() {
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => {
            std::io::Error::new(std::io::ErrorKind::TimedOut, "a request stopped partway")
        }
        _ => e,
    })?;
    in_msg(false)?;
    Ok(m)
}

/// 要求を送りかけたまま黙った相手を切るまでの時間（TCP）
const STALL_READ: std::time::Duration = std::time::Duration::from_secs(60);
/// 応答を受け取らない相手を切るまでの時間（TCP。1 バイトも進まない間）。要求を先に送り、応答は後でまとめて読む
/// クライアントがあるので長め
const STALL_WRITE: std::time::Duration = std::time::Duration::from_secs(600);

/// 応答の配列を共有メモリに書く（out から 64 バイトそろえで）。収まらなければ書かずに false
fn write_shm(head: &mut Value, bins: &[Bin], shm: &ipc::Shm, out: u64) -> bool {
    let mut off = out;
    let mut list = Vec::with_capacity(bins.len());
    let mut buf = Vec::new();
    let mut place = Vec::with_capacity(bins.len());
    for b in bins {
        off = off.div_ceil(64) * 64;
        let item = match b.data {
            Data::F64(_) => 8,
            Data::I32(_) => 4,
            Data::U8(_) | Data::Bool(_) => 1,
            Data::C64(_) => 16,
        };
        let n: u64 = b.shape.iter().map(|&d| d as u64).product::<u64>() * item;
        place.push(off);
        off += n;
    }
    if off > shm.size() {
        return false;
    }
    for (b, &at) in bins.iter().zip(&place) {
        buf.clear();
        b.write_to(&mut buf);
        if shm.write(at, &buf).is_err() {
            return false;
        }
        let mut h = b.header();
        h["offset"] = json!(at);
        list.push(h);
    }
    head["bin"] = Value::Array(list);
    true
}

/// メッセージを書く（ヘッダに "bin" を足す）
#[doc(hidden)]
pub fn write_msg(w: &mut impl Write, mut head: Value, bins: &[Bin]) -> std::io::Result<()> {
    if !bins.is_empty() {
        head["bin"] = Value::Array(bins.iter().map(Bin::header).collect());
    }
    let mut out = serde_json::to_vec(&head)?;
    out.push(b'\n');
    for b in bins {
        b.write_to(&mut out);
    }
    w.write_all(&out)?;
    w.flush()
}

/// 待ち受ける（止めるまで返らない。誤りのときだけ返る）。host_gui は serve --gui の GUI の exe の中で動くとき
/// （[`gui::host`]）: 待ち受けを作ったら知らせる
pub fn serve(
    a: ServeOpts,
    threads: Option<usize>,
    host_gui: Option<std::sync::mpsc::Sender<()>>,
) -> lensbench_core::Result<()> {
    let loopback = matches!(a.host.as_str(), "127.0.0.1" | "localhost" | "::1");
    if !loopback && !a.allow_remote {
        return Err(format!(
            "--host {} is not localhost (there is no authentication; use --allow-remote to accept it)",
            a.host
        ).into());
    }
    let files = match (&a.root, a.allow_remote) {
        (Some(r), remote) => Files::Root {
            dir: r
                .canonicalize()
                .map_err(lensbench_core::Error::io_at(format!(
                    "--root {}",
                    r.display()
                )))?,
            remote,
        },
        (None, true) => Files::Deny,
        (None, false) => Files::Any,
    };
    // 前に kill された serve の作業のフォルダを片付ける
    crate::session::sweep_work_dirs();
    // プロセスで共通の場（同じプロセスの GUI（serve --gui）も同じ系を見る）
    let sess: &'static Session = crate::init_global(files)?;
    // 文書の表（既定の文書は共通の場。doc_open の文書はこの表だけが持つ）
    let docs: &'static docs::Docs = docs::install(crate::global().clone());
    let _ = SHM_OK.set(!a.allow_remote);
    let limit = a.max_request_bytes;
    if let Some(f) = &a.file {
        let spec = SysSpec {
            file: f.clone(),
            glass_dir: a.glass_dir.clone(),
            lens_catalog: a.lens_catalog.clone(),
            cfg: a.cfg,
            state: a.state.clone(),
            path: a.path.clone(),
            ..Default::default()
        };
        sess.open(spec, threads)?;
    }
    // --http: Web 版の画面を配り、その窓へ系を写す（serve_http）。ポートは準備ができた知らせに足す
    let http = match a.http {
        Some(p) => Some(
            http::start(
                sess,
                &a.host,
                p,
                a.web_dir.clone().unwrap_or_else(http::default_web_dir),
                a.allow_remote,
            )
            .map_err(lensbench_core::Error::io_at(format!(
                "can't listen on {}:{p}",
                a.host
            )))?,
        ),
        None => None,
    };
    if let Some(name) = &a.pipe {
        let path = ipc::pipe_path(name);
        let ready = || {
            gui::gate(sess, host_gui.as_ref(), a.file.is_some());
            println!(
                "{}",
                json!({ "listening": path, "pipe": path, "http": http, "version": lensbench_core::VERSION })
            );
            std::io::stdout().flush().ok();
            Ok(())
        };
        return pipe_loop(docs, &path, threads, limit, false, ready);
    }
    let l = TcpListener::bind((a.host.as_str(), a.port)).map_err(lensbench_core::Error::io_at(
        format!("can't listen on {}:{}", a.host, a.port),
    ))?;
    let addr = l.local_addr()?;
    if let Some(p) = &a.port_file {
        lensbench_core::vfs::write(p, format!("{}\n", addr.port()))
            .map_err(lensbench_core::Error::io_at(p.display()))?;
    }
    gui::gate(sess, host_gui.as_ref(), a.file.is_some());
    println!(
        "{}",
        json!({ "listening": addr.to_string(), "port": addr.port(), "http": http, "version": lensbench_core::VERSION })
    );
    std::io::stdout().flush().ok();
    static SLOTS: Slots = Slots::new();
    for c in l.incoming() {
        match c {
            Ok(mut c) => {
                let Some(slot) = SLOTS.take() else {
                    let e = json!({ "code": -32000, "message": "too many connections" });
                    let h = json!({ "jsonrpc": "2.0", "id": null, "error": e });
                    // 読まない相手で受け付けを止めない（短い 1 行は送りの置き場に入る）
                    c.set_nonblocking(true).ok();
                    write_msg(&mut c, h, &[]).ok();
                    continue;
                };
                std::thread::spawn(move || {
                    let _slot = slot;
                    if let Err(e) = tcp_connection(docs, c, threads, limit) {
                        eprintln!(
                            "{}",
                            lensbench_core::i18n::tr(&format!("lensbench serve: connection: {e}"))
                        );
                    }
                });
            }
            Err(e) => eprintln!("lensbench serve: {e}"),
        }
    }
    Ok(())
}

/// 同時の接続の数の上限（TCP・パイプ・--http のそれぞれ。接続ごとにスレッドを 1 つ使う）
#[doc(hidden)]
pub const MAX_CONNECTIONS: usize = 256;

/// 今の接続の数（[`MAX_CONNECTIONS`] まで）
#[doc(hidden)]
pub struct Slots(std::sync::atomic::AtomicUsize);

/// 接続 1 本の分（捨てると返る）
#[doc(hidden)]
pub struct Slot(&'static Slots);

impl Slots {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Slots {
        Slots(std::sync::atomic::AtomicUsize::new(0))
    }

    /// 1 本分を取る（上限なら None）
    pub fn take(&'static self) -> Option<Slot> {
        use std::sync::atomic::Ordering::AcqRel;
        if self.0.fetch_add(1, AcqRel) >= MAX_CONNECTIONS {
            self.0.fetch_sub(1, AcqRel);
            return None;
        }
        Some(Slot(self))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0 .0.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

/// パイプで待ち受け、接続ごとに要求を処理する（scripts は GUI が流すスクリプト向けの待ち受け: shutdown を受けない）
fn pipe_loop(
    docs: &'static docs::Docs,
    path: &str,
    threads: Option<usize>,
    limit: u64,
    scripts: bool,
    ready: impl FnOnce() -> lensbench_core::Result<()>,
) -> lensbench_core::Result<()> {
    static SLOTS: Slots = Slots::new();
    ipc::listen_pipe(path, ready, move |r, mut w, f| {
        let Some(_slot) = SLOTS.take() else {
            let e = json!({ "code": -32000, "message": "too many connections" });
            write_msg(
                &mut w,
                json!({ "jsonrpc": "2.0", "id": null, "error": e }),
                &[],
            )
            .ok();
            f.hard_flush();
            return;
        };
        let r = BufReader::with_capacity(1 << 16, r);
        let w = BufWriter::with_capacity(1 << 16, w);
        if let Err(e) = connection(docs, r, w, &*f, threads, limit, scripts) {
            eprintln!(
                "{}",
                lensbench_core::i18n::tr(&format!("lensbench serve: connection: {e}"))
            );
        }
    })
}

fn tcp_connection(
    docs: &docs::Docs,
    c: TcpStream,
    threads: Option<usize>,
    limit: u64,
) -> std::io::Result<()> {
    c.set_nodelay(true).ok();
    c.set_write_timeout(Some(STALL_WRITE))?;
    // 写し（try_clone）で読むと、Windows では c に付けた読む時間の上限が効かない
    let r = BufReader::with_capacity(1 << 16, &c);
    let w = BufWriter::with_capacity(1 << 16, &c);
    connection(docs, r, w, &c, threads, limit, false)
}

/// 1 本の接続の要求を順に処理する（TCP・パイプで共通）
fn connection(
    docs: &docs::Docs,
    mut r: impl BufRead,
    mut w: impl Write,
    link: &dyn ipc::Link,
    threads: Option<usize>,
    limit: u64,
    scripts: bool,
) -> std::io::Result<()> {
    while let Some(m) = next_msg(&mut r, limit, |on| link.stall(on.then_some(STALL_READ)))? {
        let m = match m {
            Ok(m) => m,
            Err(e) => {
                let h = json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": String::from(e) } });
                write_msg(&mut w, h, &[])?;
                return Ok(());
            }
        };
        let id = m.head.get("id").cloned().unwrap_or(Value::Null);
        let method = m.head["method"].as_str().unwrap_or("").to_string();
        let params = m.head.get("params").cloned().unwrap_or(json!({}));
        let t0 = Instant::now();
        let res = match m.shm_err {
            Some(e) => Err(CallError {
                code: -32602,
                message: String::from(e),
                kind: None,
                data_code: None,
            }),
            // GUI が流すスクリプトは窓のプロセスを終えない（窓は利用者が閉じる）
            None if scripts && method == "shutdown" => Err(CallError {
                code: -32000,
                message:
                    "shutdown can't be used from a script run by the GUI (close the window instead)"
                        .into(),
                kind: None,
                data_code: None,
            }),
            // --http の窓の URL は serve が答える（場は知らない）
            None if method == "gui_url" => {
                http::gui_url(&params)
                    .map(|v| (v, Vec::new()))
                    .map_err(|message| CallError {
                        code: -32000,
                        message,
                        kind: None,
                        data_code: None,
                    })
            }
            None => docs.handle(&method, &params, m.bins, threads),
        };
        let ms = t0.elapsed().as_secs_f64() * 1e3;
        match res {
            Ok((v, bins)) => {
                let mut h = json!({ "jsonrpc": "2.0", "id": id, "result": v, "elapsed_ms": ms });
                // 要求が共有メモリを使っていれば、応答の配列も収まる限りそこに書く
                let shm = match shm_spec(&m.head) {
                    Some((_, out)) if !bins.is_empty() => open_shm(&m.head).ok().map(|s| (s, out)),
                    _ => None,
                };
                if let Some((s, out)) = shm {
                    if write_shm(&mut h, &bins, &s, out) {
                        write_msg(&mut w, h, &[])?;
                        continue;
                    }
                }
                write_msg(&mut w, h, &bins)?;
            }
            Err(e) => {
                let mut er = json!({ "code": e.code, "message": e.message });
                if let Some(k) = e.kind {
                    er["data"] =
                        json!({ "kind": k, "code": e.data_code.unwrap_or_else(|| k.clone()) });
                }
                let h = json!({ "jsonrpc": "2.0", "id": id, "error": er });
                write_msg(&mut w, h, &[])?;
            }
        }
        if method == "shutdown" && !scripts {
            w.flush()?;
            link.hard_flush();
            docs.remove_work_files();
            gui::exit(0);
        }
    }
    Ok(())
}
