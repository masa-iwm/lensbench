"""lensbench serve の薄いクライアント（標準ライブラリだけで動く。numpy があれば配列は numpy で返す）。

別のプロセスで動く lensbench に系を読み込ませたまま、値を変えて解析を繰り返す::

    from lensbench_client import Client

    with Client.spawn("sys.zmx", glass_dirs=["glass"], threads=1) as lb:
        for t in [1.0, 1.2, 1.4]:
            lb.set({"3.t": t})
            print(t, lb.analyze("spot", field=1)["spot"][0]["rms_centroid"])
        r = lb.trace(px, py, field=2)        # r["x"], r["y"], ... は numpy の配列

TCP の代わりにパイプ（Windows は名前付きパイプ、ほかは Unix ドメインソケット）でつなぐなら spawn(..., pipe=True)、
大きい配列を共有メモリで渡すなら use_shm(バイト数)（numpy が要る）。

GUI のスクリプトのパネルから流すスクリプトは Client.from_env() で窓につなぐ。Client.connect(file, ...) は GUI から
流せば窓（file は新しいタブ）に、窓の外なら spawn でつなぐので、同じスクリプトがどちらでも動く。

プロセスの中で速く呼ぶなら Python バインディング（import lensbench）を使う。書式は docs/serve.md。
"""

from __future__ import annotations

import io
import json
import os
import secrets
import socket
import subprocess
import sys
import time
import warnings
from array import array

try:  # numpy は無くてもよい
    import numpy as _np
except ImportError:  # pragma: no cover
    _np = None

__all__ = ["Client", "RpcError", "show", "progress", "table", "figure", "record", "jobs"]

_ITEM = {"<f8": ("d", 8), "<i4": ("i", 4), "|u1": ("B", 1), "|b1": ("B", 1), "<c16": ("d", 16)}
_WIN = sys.platform == "win32"


class RpcError(RuntimeError):
    """サーバーが返したエラー（code は JSON-RPC のエラー番号、kind は計算の誤りの種類
    "invalid"・"not_implemented"・"io"・"cancelled"。それ以外は None）"""

    def __init__(self, code: int, message: str, kind: str | None = None):
        super().__init__(f"{message} (code {code})")
        self.code = code
        self.message = message
        self.kind = kind


def _to_bytes(v):
    """配列を (dtype, shape, bytes) にする"""
    if _np is not None and isinstance(v, _np.ndarray):
        if v.dtype.kind == "b":
            a = _np.ascontiguousarray(v, dtype="|b1")
            return "|b1", list(a.shape), a.tobytes()
        if v.dtype.kind == "c":
            a = _np.ascontiguousarray(v, dtype="<c16")
            return "<c16", list(a.shape), a.tobytes()
        if v.dtype.kind == "f":
            a = _np.ascontiguousarray(v, dtype="<f8")
            return "<f8", list(a.shape), a.tobytes()
        if v.dtype.kind in "iub" and v.dtype.itemsize == 1 and v.dtype.kind != "i":
            a = _np.ascontiguousarray(v, dtype="|u1")
            return "|u1", list(a.shape), a.tobytes()
        if v.dtype.kind not in "iu":
            raise TypeError(f"arrays of dtype {v.dtype} can't be sent")
        if v.size and not (-(2**31) <= int(v.min()) and int(v.max()) < 2**31):
            raise ValueError("integer arrays must fit in 32 bits (send them as float64)")
        a = _np.ascontiguousarray(v, dtype="<i4")
        return "<i4", list(a.shape), a.tobytes()
    if isinstance(v, (bytes, bytearray)):
        return "|u1", [len(v)], bytes(v)
    if isinstance(v, array) and v.typecode in ("i", "l") and v.itemsize == 4:
        a = v
        if sys.byteorder != "little":
            a = array(v.typecode, v)
            a.byteswap()
        return "<i4", [len(v)], a.tobytes()
    a = array("d", v)
    if sys.byteorder != "little":
        a.byteswap()
    return "<f8", [len(a)], a.tobytes()


def _from_bytes(dtype, shape, b):
    if _np is not None:
        return _np.frombuffer(b, dtype=dtype).reshape(shape)
    code, _ = _ITEM[dtype]
    a = array(code)
    a.frombytes(b)
    if sys.byteorder != "little" and code != "B":
        a.byteswap()
    return a


class Client:
    """lensbench serve への 1 本の接続。要求は順に 1 つずつ（スレッド間で共有しない）"""

    def __init__(
        self, host: str = "127.0.0.1", port: int = 7010, timeout: float | None = None, *, pipe: str | None = None
    ):
        """host・port の TCP か、pipe（serve --pipe の名前かパス）につなぐ"""
        self._addr = {"host": host, "port": port, "timeout": timeout, "pipe": pipe}
        self._sock = None
        self._f = None
        if pipe is not None and _WIN:
            self._f = _open_win_pipe(pipe, 5.0 if timeout is None else timeout)
            self._r = io.BufferedReader(self._f, buffer_size=1 << 16)
        else:
            if pipe is not None:
                self._sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
                self._sock.settimeout(timeout)
                self._sock.connect(os.fspath(pipe))
            else:
                self._sock = socket.create_connection((host, port), timeout=timeout)
                self._sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            self._r = self._sock.makefile("rb", buffering=1 << 16)
        self._id = 0
        self._proc: subprocess.Popen | None = None
        self._pipe_path: str | None = None
        self._shm = None
        #: 直前の要求のサーバー内の処理時間 [ms]（通信を除く）
        self.elapsed_ms: float | None = None
        #: 要求を送る文書の id（None は既定の文書。open_doc・with_doc の接続で決まる）
        self.doc: str | None = None

    # ---- 起動 ----

    @classmethod
    def spawn(
        cls,
        file: str | os.PathLike | None = None,
        *,
        exe: str | os.PathLike | None = None,
        threads: int | None = None,
        glass_dirs=None,
        lens_catalogs=None,
        cfg: int | None = None,
        state: str | None = None,
        beam_path: str | None = None,
        args=(),
        startup_timeout: float = 30.0,
        pipe: bool | str = False,
    ) -> "Client":
        """lensbench serve を空いているポートで起動してつなぐ。閉じる（close・with を抜ける）とサーバーも止める。

        exe を省くと環境変数 LENSBENCH_EXE、無ければ PATH の lensbench を使う。pipe=True（か名前・パス）なら
        TCP の代わりにパイプ（Windows は名前付きパイプ、ほかは一時フォルダの Unix ドメインソケット）でつなぐ。
        """
        exe = os.fspath(exe or os.environ.get("LENSBENCH_EXE") or "lensbench")
        cmd = [exe]
        if threads is not None:
            cmd += ["--threads", str(threads)]
        pipe_name = None
        if pipe:
            pipe_name = pipe if isinstance(pipe, str) else f"lensbench-{os.getpid()}-{secrets.token_hex(4)}"
            if not _WIN and os.sep not in pipe_name:
                import tempfile

                pipe_name = os.path.join(tempfile.gettempdir(), pipe_name + ".sock")
            cmd += ["serve", "--pipe", pipe_name]
        else:
            cmd += ["serve", "--port", "0"]
        if file is not None:
            cmd.append(os.fspath(file))
        for g in _paths(glass_dirs):
            cmd += ["--glass-dir", g]
        for g in _paths(lens_catalogs):
            cmd += ["--lens-catalog", g]
        if cfg is not None:
            cmd += ["--cfg", str(cfg)]
        if state is not None:
            cmd += ["--state", state]
        if beam_path is not None:
            cmd += ["--beam-path", beam_path]
        cmd += list(args)
        p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=None)
        try:
            line = _readline_timeout(p, startup_timeout)
            if not line:
                p.wait(timeout=5)
                raise RuntimeError(f"lensbench serve が起動しない（終了コード {p.returncode}）: {' '.join(cmd)}")
            head = json.loads(line)
            c = cls(pipe=head["pipe"]) if pipe_name else cls("127.0.0.1", head["port"])
        except BaseException:
            # つなげなかった serve を残さない
            p.kill()
            p.wait()
            p.stdout.close()
            raise
        c._proc = p
        if pipe_name and not _WIN:
            c._pipe_path = head["pipe"]
        return c

    @classmethod
    def from_env(cls, timeout: float | None = None) -> "Client":
        """GUI のスクリプトのパネルから流したスクリプトで、その窓の serve につなぐ（環境変数 LENSBENCH_GUI のパイプ）。

        窓の 1 つ目の文書が既定の文書（set・edit・analyze は窓の系に効き、open_doc の文書は窓のタブに出る）。
        閉じても窓は残る。窓の外で流したとき（環境変数が無い）は RuntimeError
        """
        pipe = os.environ.get("LENSBENCH_GUI")
        if not pipe:
            raise RuntimeError("LENSBENCH_GUI is not set (run the script from lensbench-gui (run type Script))")
        return cls(pipe=pipe, timeout=timeout)

    @classmethod
    def connect(cls, file: str | os.PathLike | None = None, **kw) -> "Client":
        """同じスクリプトを GUI からでも窓の外からでも流せるようにつなぐ。

        GUI のスクリプトのパネルから流したとき（LENSBENCH_GUI がある）は窓につなぎ、file を与えれば新しい文書
        （窓のタブ）に読み込む（キーワードは glass_dirs・lens_catalogs・cfg・state・beam_path を使う）。窓の外では
        spawn(file, **kw) で serve を起こす（閉じると止まる）
        """
        if not os.environ.get("LENSBENCH_GUI"):
            return cls.spawn(file, **kw)
        c = cls.from_env()
        if file is None:
            return c
        keys = ("glass_dirs", "lens_catalogs", "cfg", "state", "beam_path")
        try:
            return c.open_doc(file, **_gui_folders({k: kw[k] for k in keys if k in kw}))
        finally:
            c.close()

    # ---- 共有メモリ ----

    def use_shm(self, size: int):
        """大きさ size [バイト] の共有メモリを作り、以後の配列の受け渡しに使う（numpy が要る）。要求の配列が
        収まれば共有メモリに置き、応答の配列も収まればサーバーがそこに書く（収まらなければ今までどおり送る）。
        use_shm(0) でやめる。同じ PC のサーバー（--allow-remote なし）だけ"""
        from multiprocessing import shared_memory

        if _np is None:
            raise RuntimeError("共有メモリには numpy が要る")
        self._close_shm()
        if size > 0:
            self._shm = shared_memory.SharedMemory(create=True, size=int(size))

    def _close_shm(self):
        if self._shm is not None:
            self._shm.close()
            try:
                self._shm.unlink()
            except FileNotFoundError:  # pragma: no cover
                pass
            self._shm = None

    # ---- 低水準 ----

    def call(self, method: str, params: dict | None = None, arrays: dict | None = None):
        """要求を送り (result, 配列の dict) を返す。arrays は {名前: 配列}（バイナリで送る）"""
        self._id += 1
        params = dict(params or {})
        if self.doc is not None and method not in ("doc_open", "doc_list"):
            params.setdefault("doc", self.doc)
        head = {"jsonrpc": "2.0", "id": self._id, "method": method, "params": params}
        chunks = []
        if arrays:
            bins = []
            items = [(k, _to_bytes(v)) for k, v in arrays.items()]
            shm = self._shm
            if shm is not None and sum(len(b) + 64 for _, (_, _, b) in items) > shm.size:
                shm = None
            off = 0
            for k, (dt, shape, b) in items:
                e = {"name": k, "dtype": dt, "shape": shape}
                if shm is not None:  # 共有メモリに置く（64 バイトそろえ）
                    off = (off + 63) // 64 * 64
                    shm.buf[off : off + len(b)] = b
                    e["offset"] = off
                    off += len(b)
                else:
                    chunks.append(b)
                bins.append(e)
            head["bin"] = bins
        if self._shm is not None:
            head["shm"] = {"name": self._shm.name}
        data = json.dumps(head, separators=(",", ":")).encode() + b"\n"
        if sum(len(c) for c in chunks) < 1 << 16:
            self._send(data + b"".join(chunks))
        else:  # 大きい配列は写さずに送る
            self._send(data)
            for c in chunks:
                self._send(c)
        line = self._r.readline()
        if not line:
            raise ConnectionError("サーバーが接続を閉じた")
        h = json.loads(line)
        out = {}
        for b in h.get("bin", []):
            n = 1
            for s in b["shape"]:
                n *= s
            if "offset" in b:  # 共有メモリから写す（次の要求で上書きされるので）
                a = _np.frombuffer(self._shm.buf, dtype=b["dtype"], count=n, offset=b["offset"])
                out[b["name"]] = a.reshape(b["shape"]).copy()
            else:
                out[b["name"]] = self._read_array(b["dtype"], b["shape"], n)
        self.elapsed_ms = h.get("elapsed_ms")
        if "error" in h:
            e = h["error"]
            raise RpcError(e.get("code", -32000), e.get("message", ""), (e.get("data") or {}).get("kind"))
        return h.get("result"), out

    def _send(self, data):
        if self._sock is not None:
            self._sock.sendall(data)
            return
        m = memoryview(data)
        while len(m):
            k = self._f.write(m)
            m = m[k:]

    def _read_array(self, dtype: str, shape: list, n: int):
        nb = n * _ITEM[dtype][1]
        if _np is not None:
            a = _np.empty(shape, dtype=dtype)
            buf = memoryview(a.reshape(-1).view(_np.uint8))
        else:
            a = None
            buf = memoryview(bytearray(nb))
        got = 0
        while got < nb:  # 大きい配列は直接受け取る（写さない）
            k = self._r.readinto(buf[got:])
            if not k:
                raise ConnectionError("配列の途中で接続が切れた")
            got += k
        return a if a is not None else _from_bytes(dtype, shape, bytes(buf))

    # ---- 系 ----

    def ping(self) -> dict:
        return self.call("ping")[0]

    def describe(self) -> dict:
        """serve の版（version）・書式の版（protocol）・method の一覧（methods）・解析の一覧（analyses）"""
        return self.call("describe")[0]

    def gui_url(self, panel: str = "layout") -> str:
        """``serve --http`` で配っている Web 版の画面で、解析 panel（``spot`` など）のパネルを開く URL。
        ブラウザで開くと、serve のシステムを追って解析を出す（docs/serve.md の「ブラウザに出す」）"""
        return self.call("gui_url", {"panel": panel})[0]["url"]

    def __getattr__(self, name: str):
        """包みの無い method（undo・history・layout・optimize・swap など）は ``c.undo(steps=2)`` のように
        キーワード引数で呼べる（結果の dict を返す。配列を受け渡すものは call を使う）"""
        if name.startswith("_") or "_r" not in self.__dict__:
            raise AttributeError(name)
        if "_methods" not in self.__dict__:
            try:
                self._methods = set(self.describe()["methods"])
            except RpcError:
                self._methods = set()  # describe の無い古い serve
        if name not in self._methods:
            raise AttributeError(f"serve に method {name} はない")
        return lambda **params: self.call(name, params)[0]

    def load(self, file, *, cfg=None, state=None, beam_path=None, glass_dirs=None, lens_catalogs=None) -> dict:
        """系を読み込む（前の系と set で変えた値は捨てる）"""
        p = {"file": os.fspath(file), "glass_dirs": _paths(glass_dirs), "lens_catalogs": _paths(lens_catalogs)}
        if cfg is not None:
            p["cfg"] = cfg
        if state is not None:
            p["state"] = state
        if beam_path is not None:
            p["beam_path"] = beam_path
        return self.call("load", p)[0]

    def reload(self) -> dict:
        """同じ読み方でファイルを読み直す（別アプリが系のファイルを書き換えた後に）"""
        return self.call("reload")[0]

    def system(self) -> dict:
        return self.call("system")[0]

    def get(self, *specs: str):
        """パラメータ（"3.t"・"STOP.r"・"G1.shift" など）の値。1 つなら数、複数なら並び"""
        v = self.call("get", {"params": list(specs)})[0]["values"]
        return v[0] if len(specs) == 1 else v

    def set(self, values: dict | None = None, **kw) -> list:
        """パラメータを変える: set({"3.t": 1.5, "5.dx": 0.01})。変えた名前の並びを返す"""
        v = dict(values or {})
        v.update(kw)
        return self.call("set", {"values": v})[0]["changed"]

    def write(self, path, current_state: bool = False) -> str:
        """系を .zmx に書き出す（別アプリに渡す）。状態のあるプロジェクトは全部の状態を構成として書く
        （current_state=True なら今の状態だけ）。書けなかったものは warnings で知らせる"""
        r = self.call("write", {"path": os.fspath(path), "current_state": current_state})[0]
        for n in r["notes"]:
            warnings.warn(n, stacklevel=2)
        return r["written"]

    def save(self, path) -> dict:
        """今の系を系ファイル（.json）に書く。written・system_hash を返す"""
        return self.call("save", {"path": os.fspath(path)})[0]

    def edit(self, *ops: dict) -> dict:
        """系を編集する: edit({"op": "insert_surface", "at": 3, "surface": {"t": 0}}, ...)。
        どれかが失敗すれば系は変えない。notes・surfaces・system_hash を返す"""
        return self.call("edit", {"ops": list(ops)})[0]

    def surface(self, surface=None) -> dict:
        """面の値（surface は番号か名前、省くと全部の面）"""
        p = {} if surface is None else {"surface": surface}
        return self.call("surface", p)[0]

    # ---- 解析 ----

    def analyze(self, cmd: str, **kw) -> dict:
        """CLI の解析のサブコマンドを実行する。引数の名前は CLI の旗の - を _ にしたもの、値は JSON の型のまま
        （数の並びはリスト、旗は True）: analyze("mtf", field=2, freqs=[10, 20]) は
        lensbench mtf <系> --field 2 --freqs 10,20 と同じ結果。知らない名前・型違いは誤り"""
        p = {"cmd": cmd}
        p.update(kw)
        return self.call("analyze", p)[0]

    def info(self) -> dict:
        return self.analyze("info")

    def trace(self, px, py, *, field=None, hx=None, hy=None, wave=None, last=None, globals=False) -> dict:
        """正規化瞳座標 (px, py) の光線を追う。field（1 始まり）か (hx, hy)、wave は 1 始まり（省くと主波長）。
        返す dict: x y z l m n opl（最後の面の局所座標、globals なら大域）、err vig（0 なら通った）と
        rays・ok・hx・hy・wave・last"""
        p = {"global": bool(globals)}
        for k, v in (("field", field), ("hx", hx), ("hy", hy), ("wave", wave), ("last", last)):
            if v is not None:
                p[k] = v
        res, arr = self.call("trace", p, {"px": px, "py": py})
        res.update(arr)
        return res

    def echo(self, **arrays):
        """配列をそのまま返してもらう（通信の時間を測る）"""
        return self.call("echo", {}, arrays)[1]

    def plugins(self) -> list:
        """登録された解析・検出器のプラグインの一覧（name・kind・doc・config・inputs・outputs）"""
        return self.call("plugins")[0]["plugins"]

    def plugin(self, name: str, config: dict | None = None, **inputs) -> dict:
        """解析・検出器のプラグインを読み込んだ系で 1 回呼ぶ。config は設定（数・文字列・数の並び）、
        inputs は入力の配列（numpy なら float64・complex128・bool のまま送る）。出力の配列の dict を返す"""
        res, arr = self.call("plugin", {"name": name, "config": config or {}}, inputs)
        return arr

    def interference(self, **kw) -> dict:
        """単色の干渉縞（CLI の interference と同じ引数・結果）。光束は beam1・beam2"""
        return self.analyze("interference", **kw)

    # ---- 終わり ----

    # ---- 進み具合・中断（処理している要求を待たずに答える。回している接続とは別の接続から送る） ----

    def another(self) -> "Client":
        """同じサーバー・同じ文書への別の接続（長い要求を回している間に progress・cancel・stop を送るため）。閉じてもサーバーは止めない"""
        a = self._addr
        c = Client(a["host"], a["port"], a["timeout"], pipe=a["pipe"])
        c.doc = self.doc
        return c

    # ---- 文書（1 つの serve で複数の系） ----

    def with_doc(self, doc: str | None) -> "Client":
        """文書 doc（open_doc の id、None は既定の文書）へ要求を送る別の接続。閉じてもサーバー・文書は残る"""
        c = self.another()
        c.doc = doc
        return c

    def open_doc(self, file=None, **load) -> "Client":
        """新しい文書を作り、その文書へ要求を送る別の接続を返す（id は ``.doc``）。file を与えれば読み込む
        （キーワードは load と同じ）。別の接続なので、この接続の要求と並行に回る"""
        p = {}
        if file is not None:
            p = {"file": os.fspath(file)}
            for k in ("glass_dirs", "lens_catalogs"):
                if k in load:
                    p[k] = _paths(load.pop(k))
            p.update({k: v for k, v in load.items() if v is not None})
        doc = self.call("doc_open", p)[0]["doc"]
        return self.with_doc(doc)

    def close_doc(self, doc: str | None = None):
        """文書を閉じる（省くとこの接続の文書）。閉じた文書への要求は誤りになる"""
        d = doc if doc is not None else self.doc
        if d is None:
            raise ValueError("the default document can't be closed")
        self.call("doc_close", {"doc": d})

    def doc_list(self) -> list:
        """開いている文書（doc・default・file・rev・running）"""
        return self.call("doc_list")[0]["docs"]

    def progress(self) -> dict:
        """running（要求を処理しているか）・optimize（反復ごとの評価関数の値）・tolerance・swap（(終えた数, 全体の数)、走っていなければ None）"""
        return self.call("progress")[0]

    def cancel(self) -> bool:
        """処理している解析に途中でやめるよう頼む（解析は「中断した」の誤りで返る）。最適化・公差・差し替え探索は stop で止める"""
        return self.call("cancel")[0]

    def stop(self, what: str) -> bool:
        """最適化（"optimize"）・公差（"tolerance"）・差し替え探索（"swap"）を止め、そこまでの結果を返させる"""
        return self.call("stop", {"what": what})[0]

    def shutdown(self):
        """サーバーを止める"""
        try:
            self.call("shutdown")
        except (ConnectionError, OSError):
            pass

    def close(self):
        if self._proc is not None:
            self.shutdown()
        try:
            self._r.close()
            if self._sock is not None:
                self._sock.close()
            if self._f is not None:
                self._f.close()
        except OSError:
            pass
        self._close_shm()
        if self._proc is not None:
            try:
                self._proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                self._proc.kill()
                self._proc.wait()
            if self._proc.stdout:
                self._proc.stdout.close()
            self._proc = None
        if self._pipe_path:
            try:
                os.remove(self._pipe_path)
            except OSError:
                pass
            self._pipe_path = None

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()


# ---- GUI のスクリプトのパネルから流したときだけ効く（窓の外では何もしない） ----

_GUI: "Client | None" = None
_SHOWN: dict = {}
#: 進み具合の行の頭（パネルがこの行をログに出さずに進み具合として読む）
PROGRESS_MARK = "\x1elensbench-progress "


def _in_gui() -> bool:
    return bool(os.environ.get("LENSBENCH_GUI"))


#: ジョブの行の頭（jobs が子ごとに書く状態と、子の progress。パネルがジョブの表に出す）
JOB_MARK = "\x1elensbench-job "


def _job() -> str | None:
    """jobs から流した子なら、そのジョブの名前（環境変数 LENSBENCH_JOB）"""
    return os.environ.get("LENSBENCH_JOB") or None


def _tag(obj: dict) -> dict:
    """ジョブの子が窓に出す結果・系は、名前の頭にジョブの名前を付けて "job" も書く（ジョブ同士で同じ名前でも並ぶ）"""
    j = _job()
    return {**obj, "name": f"{j}/{obj['name']}", "job": j} if j else obj


def _job_mark(obj: dict) -> None:
    sys.stdout.write(JOB_MARK + json.dumps(obj, ensure_ascii=False, allow_nan=False) + "\n")
    sys.stdout.flush()


def _safe(name: str) -> str:
    """名前をファイル名に使える形に（``lensbench_gui_model::script::safe`` と同じ）。字を置き換えたときは元の名前の
    FNV-1a（32 ビット、UTF-8）を 16 進で足し、"t/1" と "t_1" が同じファイルを指さないようにする"""
    s = "".join(ch if ch.isalnum() or ch in "-_ ." else "_" for ch in name).strip() or "script"
    if s == name:
        return s
    h = 0x811C9DC5
    for b in name.encode("utf-8"):
        h = ((h ^ b) * 0x01000193) & 0xFFFFFFFF
    return f"{s}~{h:08x}"


def _gui_folders(kw: dict) -> dict:
    """窓の文書を開く引数に、書いていないガラス・レンズカタログのフォルダーを窓のもの（GUI のスクリプトのパネルが
    環境変数 LENSBENCH_GUI_FOLDERS で渡す）で足す"""
    try:
        f = json.loads(os.environ.get("LENSBENCH_GUI_FOLDERS") or "null") or {}
    except ValueError:
        f = {}
    out = dict(kw)
    for k in ("glass_dirs", "lens_catalogs"):
        if out.get(k) is None and f.get(k):
            out[k] = list(f[k])
    return out


def show(system, name: str = "script", *, glass_dirs=None, panel: str | None = None, params: dict | None = None) -> str | None:
    """スクリプトの中の系（``lensbench.System``、か系のファイルのパス）を窓のタブに出す。同じ name は前のタブを置き換える。

    GUI のスクリプトのパネルから流したときだけ窓に出し、窓の外では出さない（None を返す）ので、同じスクリプトが窓の外でも動く。
    System は ``to_json()`` の系のファイルにして窓が開く（ガラスはカタログの名前で探し直す。glass_dirs を省けば窓の
    ガラスのフォルダー）。panel に解析の名前（"spot" など）を与えるとそのパネルも出し、params（serve の analyze と
    同じ引数の dict）でパネルの設定を置き換える（同じ解析のパネルがあればそれを）。record() で残しているときは、窓の外でも
    系のファイルを（panel・params と一緒に）束に書く。返すのは窓の文書の id
    """
    if params is not None and panel is None:
        raise ValueError("params needs panel (the analysis whose panel takes the settings)")
    extra = {k: v for k, v in (("panel", panel), ("params", params)) if v is not None}
    global _GUI
    text = None if isinstance(system, (str, os.PathLike)) else system.to_json()
    if _REC:
        dst = os.path.join(_REC["dir"], "systems", _safe(name) + ".json")
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        if text is None:
            import shutil

            shutil.copyfile(os.fspath(system), dst)
        else:
            with open(dst, "w", encoding="utf-8") as f:
                f.write(text)
        _rec_put("systems", name, os.path.relpath(dst, _REC["dir"]), extra)
    if not _in_gui():
        return None
    if _GUI is None:
        _GUI = Client.from_env()
    if text is None:
        path = os.path.abspath(os.fspath(system))
    else:
        d = os.environ.get("LENSBENCH_GUI_TMP") or os.path.join(
            __import__("tempfile").gettempdir(), f"lensbench-show-{os.getpid()}"
        )
        os.makedirs(d, exist_ok=True)
        path = os.path.join(d, _safe(_tag({"name": name})["name"]) + ".json")
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)
    old = _SHOWN.pop(name, None)
    if old is not None and any(x.get("doc") == old for x in _GUI.doc_list()):
        _GUI.close_doc(old)
    kw = _gui_folders({"glass_dirs": glass_dirs} if glass_dirs is not None else {})
    c = _GUI.open_doc(path, **kw)
    doc = c.doc
    c.close()
    _SHOWN[name] = doc
    # パネルは実行ごとに出した系を覚える（実行を束に保存するとき・前の実行の系を開き直すとき）
    mark = _tag({"kind": "system", "name": name, "path": path, **extra})
    sys.stdout.write(RESULT_MARK + json.dumps(mark, allow_nan=False) + "\n")
    sys.stdout.flush()
    try:  # 窓を前に出す（タブは文書を開いたときに窓が足す。窓が追い始める前の最初の一瞬は断られることがある）
        _GUI.gui_open(doc=doc, **extra)
    except RpcError as e:
        if extra:  # パネルの名前・設定の誤りは知らせる（窓が追い始める前に断られたときは、パネルだけ出し直す）
            time.sleep(0.2)
            try:
                _GUI.gui_open(doc=doc, **extra)
            except RpcError:
                raise e from None
    return doc


def progress(fraction: float | None, text: str = "") -> None:
    """GUI のスクリプトのパネルに進み具合（0〜1、None は割合なし）と短い文を出す。窓の外では何もしない"""
    if not _in_gui():
        return
    t = " ".join(str(text).split())
    if _job():  # jobs の子はジョブの表の行に
        f = None if fraction is None else max(0.0, min(1.0, float(fraction)))
        _job_mark({"job": _job(), "fraction": None if f is None else round(f, 4), "text": t})
        return
    f = "-" if fraction is None else f"{max(0.0, min(1.0, float(fraction))):.4f}"
    sys.stdout.write(f"{PROGRESS_MARK}{f} {t}\n")
    sys.stdout.flush()


# ---- 実行の束（結果と系を 1 つのフォルダに残し、後で GUI のスクリプトのパネルで開く） ----

_REC: dict = {}


def record(folder, *, script: str | None = None, args=None) -> str:
    """この実行の結果（table・figure）と系（show）を、フォルダ folder に実行の束として書く（GUI の有無によらない。MC の抽選
    ごとに別のフォルダにすれば、後で GUI のスクリプトのパネルの「実行を開く…」で 1 抽選ずつ系ごと開ける）。

    中身は run.json（スクリプト・引数・結果と系の名前とファイル）、results/<名前>.json（表・図）、systems/<名前>.json（系の
    ファイル）。返すのはフォルダの絶対パス
    """
    import time

    d = os.path.abspath(os.fspath(folder))
    os.makedirs(d, exist_ok=True)
    _REC.clear()
    _REC.update(
        {
            "dir": d,
            "manifest": {
                "lensbench_run": 1,
                "script": script if script is not None else os.path.basename(sys.argv[0] or ""),
                "args": list(sys.argv[1:] if args is None else args),
                "started": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
                "results": [],
                "systems": [],
            },
        }
    )
    _rec_write()
    return d


def _rec_put(kind: str, name: str, rel: str, extra: dict | None = None) -> None:
    items = _REC["manifest"][kind]
    items[:] = [x for x in items if x["name"] != name] + [{"name": name, "file": rel.replace(os.sep, "/"), **(extra or {})}]
    _rec_write()


def _rec_write() -> None:
    with open(os.path.join(_REC["dir"], "run.json"), "w", encoding="utf-8") as f:
        json.dump(_REC["manifest"], f, ensure_ascii=False, indent=1)


def _rec_result(obj: dict) -> None:
    if not _REC:
        return
    dst = os.path.join(_REC["dir"], "results", _safe(obj["name"]) + ".json")
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    with open(dst, "w", encoding="utf-8") as f:
        json.dump(obj, f, ensure_ascii=False, allow_nan=False)
    _rec_put("results", obj["name"], os.path.relpath(dst, _REC["dir"]))


#: 結果の行の頭（パネルがこの行をログに出さずに表・図として読む）
RESULT_MARK = "\x1elensbench-result "


def _cell(v) -> str:
    if isinstance(v, float):
        return f"{v:.6g}"
    return str(v)


def _finite(v):
    """JSON に書けない NaN・無限大を null に（図の点の切れ目・透明な画素として読まれる）"""
    if isinstance(v, float):
        return v if v == v and v not in (float("inf"), float("-inf")) else None
    if isinstance(v, dict):
        return {k: _finite(x) for k, x in v.items()}
    if isinstance(v, (list, tuple)):
        return [_finite(x) for x in v]
    if _np is not None and isinstance(v, _np.ndarray):
        return _finite(v.tolist())
    if _np is not None and isinstance(v, _np.generic):
        return _finite(v.item())
    return v


#: これより大きい結果は一時フォルダのファイルに書き、行にはそのパスだけを書く（パネルが読んで消す）
_BIG = 1 << 20
_SEQ = [0]


def _emit(obj: dict) -> None:
    text = json.dumps(obj, ensure_ascii=False, allow_nan=False)
    d = os.environ.get("LENSBENCH_GUI_TMP")
    if len(text) > _BIG and d:
        os.makedirs(d, exist_ok=True)
        _SEQ[0] += 1
        path = os.path.join(d, f"result-{os.getpid()}-{_SEQ[0]}.json")
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)
        text = json.dumps({"kind": "file", "path": path})
    sys.stdout.write(RESULT_MARK + text + "\n")
    sys.stdout.flush()


def table(rows, name: str = "table", columns=None) -> None:
    """表を GUI のスクリプトのパネルに出す（同じ name は置き換え）。rows は dict の並び（鍵が列）か並びの並び（columns で列の名前）。
    数は有効数字 6 桁の文字にする。窓の外では標準出力にタブ区切りで書く
    """
    rows = list(rows)
    if columns is None:
        columns = []
        for r in rows:
            if isinstance(r, dict):
                columns += [k for k in r if k not in columns]
    columns = [str(c) for c in columns]
    body = [[_cell(r.get(c, "")) for c in columns] if isinstance(r, dict) else [_cell(x) for x in r] for r in rows]
    obj = {"kind": "table", "name": name, "columns": columns, "rows": body}
    _rec_result(obj)
    if not _in_gui():
        print("\t".join(columns))
        for r in body:
            print("\t".join(r))
        return
    _emit(_tag(obj))


def figure(fig: dict, name: str = "figure") -> None:
    """図の記述（``System.run(..., figure=True)["figure"]`` か同じ形の dict。書式は docs/serve.md の「図の記述」）を GUI の
    スクリプトのパネルに出す（同じ name は置き換え）。文は文字だけでもよく、NaN は線の切れ目。窓の外では出さない（record() の束には書く）
    """
    obj = {"kind": "figure", "name": name, "figure": _finite(fig)}
    _rec_result(obj)
    if not _in_gui():
        return
    _emit(_tag(obj))


# ---- ジョブ（同じスクリプトを抽選ごとなどに並べて流し、パネルのジョブの表で進みを見る） ----


_KILL_JOB = None  # Windows: 子を入れるジョブオブジェクト（親のプロセスが終わると閉じ、中の子も終わる）


def _kill_on_close_job():
    """Windows の、親が終わると中のプロセスも終わるジョブオブジェクト（JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE）。プロセスに
    1 つ作って閉じずに持つ（親が外から強制終了されても OS がハンドルを閉じ、子も止まる）。作れなければ None"""
    global _KILL_JOB
    if _KILL_JOB is not None or not _WIN:
        return _KILL_JOB or None
    import ctypes
    from ctypes import wintypes

    class Basic(ctypes.Structure):
        _fields_ = [
            ("PerProcessUserTimeLimit", ctypes.c_int64),
            ("PerJobUserTimeLimit", ctypes.c_int64),
            ("LimitFlags", wintypes.DWORD),
            ("MinimumWorkingSetSize", ctypes.c_size_t),
            ("MaximumWorkingSetSize", ctypes.c_size_t),
            ("ActiveProcessLimit", wintypes.DWORD),
            ("Affinity", ctypes.c_size_t),
            ("PriorityClass", wintypes.DWORD),
            ("SchedulingClass", wintypes.DWORD),
        ]

    class Extended(ctypes.Structure):
        _fields_ = [
            ("BasicLimitInformation", Basic),
            ("IoInfo", ctypes.c_uint64 * 6),
            ("ProcessMemoryLimit", ctypes.c_size_t),
            ("JobMemoryLimit", ctypes.c_size_t),
            ("PeakProcessMemoryUsed", ctypes.c_size_t),
            ("PeakJobMemoryUsed", ctypes.c_size_t),
        ]

    try:
        k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        k32.CreateJobObjectW.restype = wintypes.HANDLE
        k32.CreateJobObjectW.argtypes = [ctypes.c_void_p, wintypes.LPCWSTR]
        k32.SetInformationJobObject.restype = wintypes.BOOL
        k32.SetInformationJobObject.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD]
        k32.AssignProcessToJobObject.restype = wintypes.BOOL
        k32.AssignProcessToJobObject.argtypes = [wintypes.HANDLE, wintypes.HANDLE]
        h = k32.CreateJobObjectW(None, None)
        if not h:
            _KILL_JOB = False
            return None
        info = Extended()
        info.BasicLimitInformation.LimitFlags = 0x2000  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        # 9 = JobObjectExtendedLimitInformation
        if not k32.SetInformationJobObject(h, 9, ctypes.byref(info), ctypes.sizeof(info)):
            k32.CloseHandle(h)
            _KILL_JOB = False
            return None
        _KILL_JOB = (k32, h)
    except (OSError, AttributeError):
        _KILL_JOB = False
    return _KILL_JOB or None


def _tie_to_parent(p: subprocess.Popen) -> None:
    """子 p を、親（このプロセス）が終わると一緒に終わるようにする（Windows だけ。入れられなくても流す）。シェルで流した
    コマンドの孫も、ジョブの中で作られるので入る"""
    j = _kill_on_close_job()
    if j is not None:
        k32, h = j
        k32.AssignProcessToJobObject(h, int(p._handle))  # type: ignore[attr-defined]


def jobs(commands, *, parallel: int | None = None, names=None, env: dict | None = None, cwd=None) -> dict:
    """コマンドの並びを、同時に parallel 本まで子のプロセスで流して全部終わるまで待つ（MC の抽選を並べて流すときなど）。

    commands の 1 つは引数の並び（``[sys.executable, "run_one.py", "DG", "11"]``）か文字（シェルで流す）か、dict
    （"cmd" に前の 2 つ、ほかに "name"・"env"（足す環境変数）・"cwd"・"log"（子の出力を書き足すファイル））。名前は
    dict の "name"、names、"job1"〜 の順。parallel を省くと CPU の数（コマンドの数まで）。

    GUI のスクリプトのパネルから流すと、ジョブごとの状態（待ち・実行中・終わり・失敗）と、子が progress で知らせた
    進み具合がパネルのジョブの表に出る。子のログの行は頭に「[名前] 」を付けてパネルのログに、子が table・figure・show
    で出した結果・系は名前の頭に「名前/」を付けて結果に出る（ジョブの表で選ぶと、そのジョブの結果とログだけになる）。
    窓の外でも同じように流し、ログを「[名前] 」付きで書く。パネルの停止は子も止める。Windows では、親の Python が
    外から強制終了されても子は一緒に終わる（ジョブオブジェクトに入れる）。返すのはジョブの名前から終了コードへの dict
    （始める前に止まったものは None）
    """
    import threading

    items = []
    for i, c in enumerate(commands):
        d = dict(c) if isinstance(c, dict) else {"cmd": c}
        if "cmd" not in d:
            raise ValueError("a job needs cmd")
        name = d.get("name") or (names[i] if names is not None else None) or f"job{i + 1}"
        d["name"] = str(name)
        items.append(d)
    seen = set()
    for d in items:
        if d["name"] in seen:
            raise ValueError(f"duplicate job name: {d['name']}")
        seen.add(d["name"])
    if not items:
        return {}
    n = max(1, int(parallel)) if parallel else max(1, min(len(items), os.cpu_count() or 1))
    gui = _in_gui()
    outer = _job()
    lock = threading.Lock()
    codes: dict = {d["name"]: None for d in items}
    procs: dict = {}
    stop = threading.Event()
    marks = (RESULT_MARK, JOB_MARK, PROGRESS_MARK)

    def full(name: str) -> str:
        return f"{outer}/{name}" if outer else name

    def state(name: str, st: str, code=None) -> None:
        with lock:
            if gui:
                _job_mark({"job": full(name), "state": st, **({"code": code} if code is not None else {})})
            elif st in ("done", "failed"):
                sys.stdout.write(f"[{full(name)}] {'finished' if st == 'done' else f'failed ({code})'}\n")
                sys.stdout.flush()

    def pump(name, stream, out, log):
        for raw in iter(stream.readline, b""):
            line = raw.decode("utf-8", "replace").rstrip("\r\n")
            with lock:
                # 標準出力と標準エラーの 2 本のスレッドが同じ log に書くので、鍵の中で
                if log is not None and not line.startswith(marks):
                    log.write(line + "\n")
                    log.flush()
                if out is sys.stdout and line.startswith(marks):
                    out.write(line + "\n")  # 子の結果・ジョブの行はそのまま窓へ
                else:
                    out.write(f"[{full(name)}] {line}\n")
                out.flush()
        stream.close()

    def one(d) -> None:
        name = d["name"]
        e = dict(os.environ)
        e.update({k: str(v) for k, v in (env or {}).items()})
        e.update({k: str(v) for k, v in (d.get("env") or {}).items()})
        e.update({"LENSBENCH_JOB": full(name), "PYTHONUNBUFFERED": "1", "PYTHONIOENCODING": "utf-8"})
        cmd = d["cmd"]
        shell = isinstance(cmd, str)
        args = cmd if shell else [os.fspath(x) for x in cmd]
        log = None
        try:
            log = open(d["log"], "a", encoding="utf-8") if d.get("log") else None  # 開けなければ失敗（-1）に
            with lock:
                if stop.is_set():
                    return
                kw = {"creationflags": 0x08000000} if _WIN else {}  # CREATE_NO_WINDOW
                p = subprocess.Popen(
                    args,
                    shell=shell,
                    cwd=d.get("cwd", cwd),
                    env=e,
                    stdin=subprocess.DEVNULL,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                    **kw,
                )
                procs[name] = p
                _tie_to_parent(p)
            state(name, "running")
            ts = [
                threading.Thread(target=pump, args=(name, p.stdout, sys.stdout, log), daemon=True),
                threading.Thread(target=pump, args=(name, p.stderr, sys.stderr, log), daemon=True),
            ]
            for t in ts:
                t.start()
            code = p.wait()
            for t in ts:
                t.join()
            codes[name] = code
            state(name, "done" if code == 0 else "failed", code)
        except OSError as x:
            with lock:
                sys.stderr.write(f"[{full(name)}] {x}\n")
            codes[name] = -1
            state(name, "failed", -1)
        finally:
            if log is not None:
                log.close()

    for d in items:
        state(d["name"], "waiting")
    queue = list(items)

    def worker() -> None:
        while not stop.is_set():
            with lock:
                if not queue:
                    return
                d = queue.pop(0)
            one(d)

    ws = [threading.Thread(target=worker, daemon=True) for _ in range(min(n, len(items)))]
    for w in ws:
        w.start()
    try:
        for w in ws:
            while w.is_alive():
                w.join(0.2)
    finally:
        if any(w.is_alive() for w in ws):  # 止められた（Ctrl+C・例外）: 子も止める
            stop.set()
            with lock:
                ps = list(procs.values())
            for p in ps:
                if p.poll() is None:
                    p.kill()
    return codes


def _open_win_pipe(name: str, timeout: float):
    """Windows の名前付きパイプを開く（口が空くまで待つ）"""
    path = name if name.startswith("\\\\.\\pipe\\") else "\\\\.\\pipe\\" + name
    t0 = time.monotonic()
    while True:
        try:
            return open(path, "r+b", buffering=0)
        except OSError:
            # 口がふさがっている（ERROR_PIPE_BUSY、前の接続の直後）か、まだ作っていない。少し待って開き直す
            if time.monotonic() - t0 > timeout:
                raise
            time.sleep(0.01)


def _paths(v) -> list:
    if v is None:
        return []
    if isinstance(v, (str, os.PathLike)):
        return [os.fspath(v)]
    return [os.fspath(x) for x in v]


def _readline_timeout(p: subprocess.Popen, timeout: float) -> bytes:
    """起動した serve の最初の行（ポート）を待つ"""
    import threading

    box = []
    t = threading.Thread(target=lambda: box.append(p.stdout.readline()), daemon=True)
    t.start()
    t.join(timeout)
    if not box:
        raise RuntimeError(f"lensbench serve が {timeout} 秒で起動しない")
    return box[0]


def timed(f, n: int = 100) -> float:
    """f() を n 回呼んだ 1 回あたりの時間 [ms]"""
    t0 = time.perf_counter()
    for _ in range(n):
        f()
    return (time.perf_counter() - t0) / n * 1e3
