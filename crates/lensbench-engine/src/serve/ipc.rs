//! serve の TCP 以外の受け渡し: 名前付きパイプ（Windows）・Unix ドメインソケット（Linux など）と、
//! 配列を置く共有メモリ。
//!
//! - `--pipe NAME`: Windows は `\\.\pipe\NAME` の名前付きパイプ（同じ PC からだけ。リモートの接続は断る。作った利用者と管理者だけが
//!   読み書きできる）、
//!   ほかは NAME のパスの Unix ドメインソケット（作った利用者だけが読み書きできる 0600）。書式は TCP と同じ
//! - 共有メモリ: 要求のヘッダの `"shm": {"name": 名前}` と、bin の `"offset"`（バイト）で、配列をストリームでなく
//!   共有メモリから読む。応答の配列も、収まれば同じ共有メモリ（`"out"` のバイト位置から）に書く。
//!   名前は Python の `multiprocessing.shared_memory.SharedMemory` の name（Windows は名前付きのファイル
//!   マッピング、Linux は /dev/shm のファイル）

use std::io::{Read, Write};

/// 共有メモリ（名前で開いた区画）
pub(crate) struct Shm {
    #[cfg(target_os = "linux")]
    f: std::fs::File,
    #[cfg(windows)]
    view: win::View,
    size: u64,
}

/// 共有メモリの名前（英数字と _ . - だけ。パスにならないように）
fn check_name(name: &str) -> lensbench_core::Result<()> {
    if name.is_empty()
        || name.len() > 200
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        || name.starts_with('.')
    {
        return Err(format!("shared memory name {name:?} (only letters, digits, _ . -)").into());
    }
    Ok(())
}

impl Shm {
    /// 名前で開く（作るのはクライアント）
    pub(crate) fn open(name: &str) -> lensbench_core::Result<Shm> {
        check_name(name)?;
        #[cfg(target_os = "linux")]
        {
            let p = std::path::Path::new("/dev/shm").join(name);
            let f = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&p)
                .map_err(lensbench_core::Error::io_at(format!(
                    "shared memory {name}"
                )))?;
            let size = f.metadata()?.len();
            Ok(Shm { f, size })
        }
        #[cfg(windows)]
        {
            let view = win::View::open(name)?;
            let size = view.size as u64;
            Ok(Shm { view, size })
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            Err("shared memory is only for Windows and Linux".into())
        }
    }

    pub(crate) fn size(&self) -> u64 {
        self.size
    }

    fn check(&self, off: u64, n: usize) -> lensbench_core::Result<()> {
        match off.checked_add(n as u64) {
            Some(e) if e <= self.size => Ok(()),
            _ => Err(format!(
                "outside the shared memory (offset {off}, {n} bytes, size {})",
                self.size
            )
            .into()),
        }
    }

    /// off からの n バイトを buf に読む（区画に収まることを確かめてから確保する）
    pub(crate) fn read(&self, off: u64, n: usize, buf: &mut Vec<u8>) -> lensbench_core::Result<()> {
        self.check(off, n)?;
        buf.resize(n, 0);
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::FileExt;
            self.f
                .read_exact_at(buf, off)
                .map_err(lensbench_core::Error::io_at("shared memory"))
        }
        #[cfg(windows)]
        {
            self.view.read(off as usize, buf);
            Ok(())
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = buf;
            Err("shared memory is only for Windows and Linux".into())
        }
    }

    /// off からバイト列を書く
    pub(crate) fn write(&self, off: u64, data: &[u8]) -> lensbench_core::Result<()> {
        self.check(off, data.len())?;
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::FileExt;
            self.f
                .write_all_at(data, off)
                .map_err(lensbench_core::Error::io_at("shared memory"))
        }
        #[cfg(windows)]
        {
            self.view.write(off as usize, data);
            Ok(())
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = data;
            Err("shared memory is only for Windows and Linux".into())
        }
    }
}

/// 接続そのものへの操作（読み書きの口とは別に持つ）
pub(crate) trait Link {
    /// 応答を書いた後、相手が読み終える前に閉じても失われないようにする（shutdown で止める前）
    fn hard_flush(&self) {}
    /// 読むのを待つ時間の上限（None は待ち続ける）。同じ PC だけのパイプには付けない
    fn stall(&self, _: Option<std::time::Duration>) -> std::io::Result<()> {
        Ok(())
    }
}

impl Link for std::net::TcpStream {
    fn stall(&self, t: Option<std::time::Duration>) -> std::io::Result<()> {
        self.set_read_timeout(t)
    }
}

#[cfg(unix)]
impl Link for std::os::unix::net::UnixStream {}

#[cfg(windows)]
impl Link for std::fs::File {
    fn hard_flush(&self) {
        // 名前付きパイプでは FlushFileBuffers が、相手が読み終えるまで待つ
        let _ = self.sync_all();
    }
}

/// パイプの名前から、待ち受けるパス（Windows は \\.\pipe\ を前に付ける）
pub(crate) fn pipe_path(name: &str) -> String {
    #[cfg(windows)]
    {
        if name.starts_with(r"\\.\pipe\") {
            name.to_string()
        } else {
            format!(r"\\.\pipe\{name}")
        }
    }
    #[cfg(not(windows))]
    {
        name.to_string()
    }
}

/// 本人だけがつなげるソケットを path に作る。前に止まったサーバーの残りのソケットなら置き換える（動いているサーバーや、
/// ソケットでないファイルがあれば断る）。作ってから権限を絞ると、その間にほかの利用者がつなげるので、本人だけのフォルダの
/// 中で作って絞ってから、path の名前を付ける
#[cfg(unix)]
fn private_socket(path: &str) -> lensbench_core::Result<std::os::unix::net::UnixListener> {
    use std::os::unix::fs::{DirBuilderExt, FileTypeExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::sync::atomic::{AtomicU32, Ordering};
    let at = || lensbench_core::Error::io_at(format!("--pipe {path}"));
    if let Ok(m) = std::fs::symlink_metadata(path) {
        if !m.file_type().is_socket() {
            return Err(format!("--pipe {path} has a file that is not a socket").into());
        }
        if UnixStream::connect(path).is_ok() {
            return Err(format!("--pipe {path} is used by another server").into());
        }
        std::fs::remove_file(path).map_err(at())?;
    }
    static SEQ: AtomicU32 = AtomicU32::new(0);
    // ソケットのパスには長さの上限があるので短い名前で
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::path::Path::new(path).with_file_name(format!(".lb{}-{n}", std::process::id()));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .map_err(at())?;
    let made = (|| {
        let tmp = dir.join("s");
        let l = UnixListener::bind(&tmp)?;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        // 名前の変更と違い、確かめた後にほかのサーバーが作っていれば断る
        std::fs::hard_link(&tmp, path)?;
        Ok(l)
    })();
    let _ = std::fs::remove_file(dir.join("s"));
    let _ = std::fs::remove_dir(&dir);
    made.map_err(at())
}

/// パイプで待ち受ける。待ち受けを始めたら ready を呼び、接続ごとにスレッドで conn を呼ぶ
#[cfg(unix)]
pub(crate) fn listen_pipe(
    path: &str,
    ready: impl FnOnce() -> lensbench_core::Result<()>,
    conn: impl Fn(Box<dyn Read + Send>, Box<dyn Write + Send>, Box<dyn Link + Send>)
        + Send
        + Sync
        + 'static,
) -> lensbench_core::Result<()> {
    let l = private_socket(path)?;
    ready()?;
    let conn = std::sync::Arc::new(conn);
    for c in l.incoming() {
        match c.and_then(|c| Ok((c.try_clone()?, c.try_clone()?, c))) {
            Ok((r, w, f)) => {
                let conn = conn.clone();
                std::thread::spawn(move || conn(Box::new(r), Box::new(w), Box::new(f)));
            }
            Err(e) => eprintln!("lensbench serve: {e}"),
        }
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn listen_pipe(
    path: &str,
    ready: impl FnOnce() -> lensbench_core::Result<()>,
    conn: impl Fn(Box<dyn Read + Send>, Box<dyn Write + Send>, Box<dyn Link + Send>)
        + Send
        + Sync
        + 'static,
) -> lensbench_core::Result<()> {
    let conn = std::sync::Arc::new(conn);
    let mut ready = Some(ready);
    loop {
        let f = win::pipe_instance(path, ready.is_some())?;
        if let Some(r) = ready.take() {
            r()?;
        }
        let f = match win::connect(f) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("lensbench serve: {e}");
                continue;
            }
        };
        match (f.try_clone(), f.try_clone()) {
            (Ok(r), Ok(w)) => {
                let conn = conn.clone();
                std::thread::spawn(move || conn(Box::new(r), Box::new(w), Box::new(f)));
            }
            (Err(e), _) | (_, Err(e)) => eprintln!("lensbench serve: {e}"),
        }
    }
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn listen_pipe(
    path: &str,
    _ready: impl FnOnce() -> lensbench_core::Result<()>,
    _conn: impl Fn(Box<dyn Read + Send>, Box<dyn Write + Send>, Box<dyn Link + Send>)
        + Send
        + Sync
        + 'static,
) -> lensbench_core::Result<()> {
    Err(format!("--pipe {path} can't be used on this OS"))
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::fs::File;
    use std::os::windows::io::{FromRawHandle, RawHandle};
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, ERROR_PIPE_CONNECTED, HANDLE};
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX,
    };
    use windows_sys::Win32::System::Memory::{
        MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, VirtualQuery, FILE_MAP_READ,
        FILE_MAP_WRITE, MEMORY_BASIC_INFORMATION, MEMORY_MAPPED_VIEW_ADDRESS,
    };
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
        PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// パイプに付ける権利（SDDL）: SYSTEM・管理者・持ち主（作った利用者）だけが読み書きできる。既定では、だれでも（匿名も）
    /// 読む権利を持つ
    const ACCESS: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)";

    /// [`ACCESS`] のセキュリティ記述子
    struct Access(*mut c_void);

    impl Access {
        fn new() -> std::io::Result<Access> {
            let text = wide(ACCESS);
            let mut p = std::ptr::null_mut();
            // SAFETY: text は 0 で終わる UTF-16。p は呼び出しの間生きている（大きさは要らないので null でよい）
            let ok = unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    text.as_ptr(),
                    SDDL_REVISION_1,
                    &mut p,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(Access(p))
        }
    }

    impl Drop for Access {
        fn drop(&mut self) {
            // SAFETY: new で受けた、ほかで使っていない領域（LocalFree で返す決まり）
            unsafe { LocalFree(self.0) };
        }
    }

    /// パイプの口を 1 つ作る（最初の口は、同じ名前のパイプが既にあれば断る）
    pub(super) fn pipe_instance(path: &str, first: bool) -> lensbench_core::Result<File> {
        let name = wide(path);
        let mode = PIPE_ACCESS_DUPLEX
            | if first {
                FILE_FLAG_FIRST_PIPE_INSTANCE
            } else {
                0
            };
        let at = || lensbench_core::Error::io_at(format!("can't listen on --pipe {path}"));
        let access = Access::new().map_err(at())?;
        let attrs = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: access.0,
            bInheritHandle: 0,
        };
        // SAFETY: name は 0 で終わる UTF-16。attrs と中の記述子は呼び出しの間生きている
        let h = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                mode,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                1 << 16,
                1 << 16,
                0,
                &attrs,
            )
        };
        if h.is_null() || h as isize == -1 {
            return Err(at()(std::io::Error::last_os_error()));
        }
        // SAFETY: h は今作った、ほかで使っていないハンドル（File が閉じる）
        Ok(unsafe { File::from_raw_handle(h as RawHandle) })
    }

    /// 相手がつなぐまで待つ
    pub(super) fn connect(f: File) -> lensbench_core::Result<File> {
        use std::os::windows::io::AsRawHandle;
        // SAFETY: f はパイプの口のハンドル。同期の待ち（overlapped なし）
        let ok = unsafe { ConnectNamedPipe(f.as_raw_handle() as HANDLE, std::ptr::null_mut()) };
        if ok == 0 {
            let e = std::io::Error::last_os_error();
            if e.raw_os_error() != Some(ERROR_PIPE_CONNECTED as i32) {
                return Err(lensbench_core::Error::io_at("pipe connection")(e));
            }
        }
        Ok(f)
    }

    /// 名前付きのファイルマッピングの全体を写した区画
    pub(super) struct View {
        h: HANDLE,
        p: *mut u8,
        pub(super) size: usize,
    }

    impl View {
        pub(super) fn open(name: &str) -> lensbench_core::Result<View> {
            let w = wide(name);
            // SAFETY: w は 0 で終わる UTF-16
            let h = unsafe { OpenFileMappingW(FILE_MAP_READ | FILE_MAP_WRITE, 0, w.as_ptr()) };
            if h.is_null() {
                return Err(lensbench_core::Error::io_at(format!(
                    "shared memory {name}"
                ))(std::io::Error::last_os_error()));
            }
            // SAFETY: h は開いたマッピング。0 バイトで全体を写す
            let p = unsafe { MapViewOfFile(h, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, 0) }.Value;
            if p.is_null() {
                let e = std::io::Error::last_os_error();
                // SAFETY: h は開いたハンドル
                unsafe { CloseHandle(h) };
                return Err(lensbench_core::Error::io_at(format!(
                    "shared memory {name}"
                ))(e));
            }
            // SAFETY: 写した区画の先頭で問い合わせる
            let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
            let n = unsafe {
                VirtualQuery(p, &mut mbi, std::mem::size_of::<MEMORY_BASIC_INFORMATION>())
            };
            let size = if n == 0 { 0 } else { mbi.RegionSize };
            Ok(View {
                h,
                p: p as *mut u8,
                size,
            })
        }

        pub(super) fn read(&self, off: usize, buf: &mut [u8]) {
            // 呼ぶ側（Shm::check）でも確かめるが、安全な関数なので中でも範囲を確かめる
            assert!(off.checked_add(buf.len()).is_some_and(|e| e <= self.size));
            // SAFETY: 範囲は上で size の中と確かめた
            unsafe { std::ptr::copy_nonoverlapping(self.p.add(off), buf.as_mut_ptr(), buf.len()) }
        }

        pub(super) fn write(&self, off: usize, data: &[u8]) {
            assert!(off.checked_add(data.len()).is_some_and(|e| e <= self.size));
            // SAFETY: 範囲は上で size の中と確かめた
            unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), self.p.add(off), data.len()) }
        }
    }

    impl Drop for View {
        fn drop(&mut self) {
            // SAFETY: open で写した区画と開いたハンドル
            unsafe {
                UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                    Value: self.p as *mut c_void,
                });
                CloseHandle(self.h);
            }
        }
    }
}
