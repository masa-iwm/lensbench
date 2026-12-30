"""lensbench serve の Python クライアント。LENSBENCH_EXE か target/release/lensbench を使う。"""

import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

import numpy as np
import pytest

ROOT = Path(__file__).resolve().parents[3]
# 元は wheel に入れる crates/lensbench-py/lensbench_client.py
sys.path.insert(0, str(ROOT / "crates" / "lensbench-py"))

from lensbench_client import Client, RpcError  # noqa: E402

ZMX = ROOT / "tests" / "refs" / "A0" / "system.zmx"
GLASS = ROOT / "tests" / "glass"


def _exe():
    e = os.environ.get("LENSBENCH_EXE")
    if e:
        return e
    for name in ("lensbench", "lensbench.exe"):
        p = ROOT / "target" / "release" / name
        if p.exists():
            return str(p)
    w = shutil.which("lensbench")
    if w:
        return w
    pytest.skip("lensbench の実行ファイルがない（cargo build --release -p lensbench-cli）")


@pytest.fixture
def lb():
    with Client.spawn(ZMX, exe=_exe(), glass_dirs=[GLASS], threads=1) as c:
        yield c


def test_loop_and_restore(lb):
    t0 = lb.get("3.t")
    first = lb.analyze("spot", field=3)
    seen = []
    for k in range(5):
        lb.set({"3.t": t0 + 0.1 * k})
        assert lb.get("3.t") == t0 + 0.1 * k  # 値は丸めずに届く
        seen.append(lb.analyze("spot", field=3)["spot"][0]["rms_centroid"])
    assert len(set(seen)) == 5
    lb.set({"3.t": t0})
    # 像面距離の解き（ソルブ）は前の値から解き直すので、戻しても 1e-14 程度の差は残りうる
    again = lb.analyze("spot", field=3)["spot"][0]["rms_centroid"]
    assert again == pytest.approx(first["spot"][0]["rms_centroid"], rel=1e-12)
    assert lb.get("3.t", "5.t")[0] == t0


def test_analyze_args_like_cli(lb):
    r = lb.analyze("mtf", field=1, wave=2, freqs=[10, 20])
    exe = _exe()
    out = subprocess.run(
        [exe, "mtf", str(ZMX), "--glass-dir", str(GLASS), "--field", "1", "--wave", "2", "--freqs", "10,20", "--json"],
        capture_output=True,
        check=True,
        text=True,
    ).stdout
    import json

    assert r == json.loads(out)


def test_trace_arrays(lb):
    rng = np.random.default_rng(1)
    px = rng.uniform(-0.7, 0.7, 20000)
    py = rng.uniform(-0.7, 0.7, 20000)
    r = lb.trace(px, py, field=2)
    assert r["rays"] == 20000
    assert r["x"].dtype == np.float64 and r["x"].shape == (20000,)
    assert r["vig"].dtype == np.int32
    ok = (r["err"] == 0) & (r["vig"] == 0)
    assert ok.sum() == r["ok"]
    assert np.allclose(r["l"] ** 2 + r["m"] ** 2 + r["n"] ** 2, 1.0)
    # 主光線（瞳の中心）は 2 回追っても同じ
    a = lb.trace([0.0], [0.0], field=2)
    b = lb.trace(np.zeros(1), np.zeros(1), hx=r["hx"], hy=r["hy"])
    assert a["y"][0] == b["y"][0]
    # 整数の配列もそのまま渡せる。32 bit に入らない整数は黙って切らずに断る
    i = lb.trace(np.array([0, 1]), np.array([0, 0]), field=2)
    f = lb.trace([0.0, 1.0], [0.0, 0.0], field=2)
    assert np.array_equal(i["y"], f["y"])
    with pytest.raises(ValueError):
        lb.trace(np.array([0, 2**40]), np.array([0, 0]))


def test_echo_and_errors(lb):
    a = np.arange(1_000_000, dtype=np.float64)
    i = np.arange(10, dtype=np.int32)
    r = lb.echo(a=a, i=i)
    assert np.array_equal(r["a"], a) and np.array_equal(r["i"], i)
    with pytest.raises(RpcError) as e:
        lb.set({"99.t": 1.0})
    assert e.value.kind == "invalid"  # 計算の誤りの種類（error.data.kind）
    with pytest.raises(RpcError) as e:
        lb.call("nothing")
    assert e.value.kind is None
    assert lb.ping()["version"]


def test_reload_after_external_write(tmp_path):
    p = tmp_path / "sys.zmx"
    with Client.spawn(ZMX, exe=_exe(), glass_dirs=[GLASS]) as lb:
        lb.write(p)
    # 別アプリが書いた系を読み、変えて書き戻す → reload で取り込む
    with Client.spawn(p, exe=_exe(), glass_dirs=[GLASS]) as lb:
        t0 = lb.get("3.t")
        lb.set({"3.t": t0 + 0.5})
        lb.write(p)
        lb.set({"3.t": t0})
        lb.reload()
        assert abs(lb.get("3.t") - (t0 + 0.5)) < 1e-12


def test_watch(tmp_path):
    exe = _exe()
    p = tmp_path / "sys.zmx"
    shutil.copy(ZMX, p)
    out = tmp_path / "out.json"
    st = tmp_path / "status.json"
    w = subprocess.Popen(
        [exe, "watch", "--interval", "0.05", "--max-runs", "2", "--status", str(st), "--",
         "spot", str(p), "--glass-dir", str(GLASS), "--save", str(out)],
        stdout=subprocess.PIPE,
    )
    import json

    def run_no():
        try:
            return json.loads(st.read_text())["run"]
        except (OSError, ValueError):
            return 0

    t = time.time()
    while run_no() < 1:
        assert time.time() - t < 60
        time.sleep(0.02)
    a = json.loads(out.read_text())
    time.sleep(0.05)
    with Client.spawn(p, exe=exe, glass_dirs=[GLASS]) as lb:
        lb.set({"3.t": lb.get("3.t") + 0.3})
        lb.write(p)
    assert w.wait(timeout=60) == 0
    w.stdout.close()
    assert run_no() == 2
    b = json.loads(out.read_text())
    assert a != b


def test_edit_and_save(lb, tmp_path):
    n0 = len(lb.surface()["surfaces"])
    r = lb.edit({"op": "insert_surface", "at": 1, "surface": {"t": 0.0, "comment": "D"}})
    assert r["surfaces"] == n0 + 1 and r["system_hash"].startswith("sha256:")
    assert lb.surface("D")["surface"] == 1
    with pytest.raises(RpcError):
        lb.edit({"op": "delete_surface", "surface": "D"}, {"op": "nope"})
    assert lb.surface("D")["surface"] == 1
    a = lb.analyze("spot", field=2)
    w = lb.save(tmp_path / "s.json")
    assert w["system_hash"] == r["system_hash"]
    lb.load(tmp_path / "s.json")
    assert lb.analyze("spot", field=2) == a


TWO_CFG = (ROOT / "crates" / "lensbench-cli" / "tests" / "serve_ipc.rs").read_text(encoding="utf-8")
TWO_CFG = TWO_CFG[TWO_CFG.index('const TWO_CFG: &str = "') + len('const TWO_CFG: &str = "') :]
TWO_CFG = TWO_CFG[: TWO_CFG.index('";')]


def test_interference_over_serve(tmp_path):
    p = tmp_path / "two_cfg.zmx"
    p.write_text(TWO_CFG)
    with Client.spawn(p, exe=_exe(), threads=1) as lb:
        f = lb.interference(n=16)
        assert f["nx"] == 16 and f["pv_waves"] > 0 and f["notes"] == []
        lb.set({"1.t": 100.5})  # 構成 1 だけの値
        # 構成 2 は読み込んだ系のマルチコンフィグの表から作るので、当て直しの注意は出ない
        g = lb.interference(n=16)
        assert g["notes"] == [] and g["pv_waves"] != f["pv_waves"]


@pytest.mark.parametrize("pipe", [False, True])
def test_pipe_and_shared_memory(pipe):
    px = np.linspace(-1, 1, 200_001)
    py = 0.3 * px
    with Client.spawn(ZMX, exe=_exe(), glass_dirs=[GLASS], threads=1, pipe=pipe) as lb:
        assert lb.ping()["version"]
        want = lb.trace(px, py, field=2)
        if sys.platform not in ("win32", "linux"):
            return
        lb.use_shm(32 << 20)  # 入 3.2 MB・出 14 MB が収まる
        got = lb.trace(px, py, field=2)
        for k in ("x", "y", "z", "l", "m", "n", "opl", "err", "vig"):
            assert got[k].dtype == want[k].dtype and np.array_equal(got[k], want[k]), k
        # 収まらない配列は今までどおり送る
        lb.use_shm(1 << 16)
        got = lb.trace(px, py, field=2)
        assert np.array_equal(got["opl"], want["opl"])
        lb.use_shm(0)
        assert np.array_equal(lb.echo(v=px)["v"], px)


def test_plugin_complex_and_bool(lb):
    n = 7
    rng = np.random.default_rng(1)
    es = rng.normal(size=(n, 2)) + 1j * rng.normal(size=(n, 2))
    s = lb.plugin("spot", field=np.array(2.0))
    assert s["rms_centroid"] == pytest.approx(lb.analyze("spot", field=2)["spot"][0]["rms_centroid"], rel=0, abs=0)
    assert any(p["name"] == "spot" for p in lb.plugins())
    # bool・complex の echo
    m = np.array([True, False, True])
    e = lb.echo(m=m, z=es)
    assert e["m"].dtype == np.bool_ and np.array_equal(e["m"], m)
    assert e["z"].dtype == np.complex128 and np.array_equal(e["z"], es)


def test_progress_and_stop_from_another_connection(lb):
    """長い公差を回している間に、別の接続から進み具合を読み、止める（そこまでの結果が返る）"""
    import threading

    with lb.another() as o:
        assert o.progress()["running"] is False
        assert o.cancel() is False
        out = {}
        t = threading.Thread(
            target=lambda: out.setdefault("r", lb.call("tolerance", {"trials": 100000, "seed": 2, "sensitivity": False, "method": "full"})[0])
        )
        t.start()
        t0 = time.time()
        while o.progress()["tolerance"] is None:
            assert time.time() - t0 < 60, "進み具合が出ない"
            time.sleep(0.01)
        assert o.progress()["running"] is True
        assert o.stop("tolerance") is True
        t.join(60)
        assert out["r"]["cancelled"] is True
        assert o.progress()["running"] is False
        with pytest.raises(RpcError):
            o.stop("foo")


def test_old_argument_names_are_gone():
    """名前をそろえた引数の旧名（glass_dir・lens_catalog・global_）は受けない"""
    with pytest.raises(TypeError):
        Client.spawn(ZMX, exe=_exe(), glass_dir=[GLASS], threads=1)
    with Client.spawn(ZMX, exe=_exe(), glass_dirs=[GLASS], threads=1) as lb:
        with pytest.raises(TypeError):
            lb.load(ZMX, glass_dir=[GLASS])
        with pytest.raises(TypeError):
            lb.trace([0.0], [0.5], field=1, global_=True)
        assert lb.trace([0.0], [0.5], field=1, globals=True)["rays"] == 1


def test_describe_and_unwrapped_methods(lb):
    d = lb.describe()
    assert d["protocol"] == 1 and "undo" in d["methods"] and "spot" in d["analyses"]
    t0 = lb.get("3.t")
    lb.set({"3.t": t0 + 0.1})
    assert lb.history()["undo"] >= 1  # 包みの無い method もキーワード引数で呼べる
    lb.undo(steps=1)
    assert lb.get("3.t") == t0
    with pytest.raises(AttributeError):
        lb.no_such_method()


def test_two_documents(lb):
    """1 つの serve に 2 つの文書: 片方の変更・元に戻すがもう片方に効かない。閉じた文書への要求は誤り"""
    t0 = lb.get("3.t")
    b = lb.open_doc(ZMX, glass_dirs=[GLASS])
    try:
        assert b.doc and b.doc != "default"
        b.set({"3.t": t0 + 1.0})
        assert b.get("3.t") == t0 + 1.0
        assert lb.get("3.t") == t0
        lb.set({"3.t": t0 + 2.0})
        b.undo()
        assert b.get("3.t") == t0
        assert lb.get("3.t") == t0 + 2.0
        docs = lb.doc_list()
        assert [d["doc"] for d in docs] == ["default", b.doc]
        assert docs[1]["file"].endswith("system.zmx")
        # 別の接続から既にある文書へ
        with lb.with_doc(b.doc) as c:
            assert c.get("3.t") == t0
    finally:
        b.close_doc()
    with pytest.raises(RpcError) as e:
        b.get("3.t")
    assert e.value.code == -32602
    b.close()
    assert len(lb.doc_list()) == 1


def test_connect_outside_the_gui_spawns(monkeypatch):
    """GUI の外（LENSBENCH_GUI が無い）では connect が serve を起こす。from_env は誤り"""
    monkeypatch.delenv("LENSBENCH_GUI", raising=False)
    with pytest.raises(RuntimeError, match="LENSBENCH_GUI"):
        Client.from_env()
    with Client.connect(ZMX, exe=_exe(), glass_dirs=[GLASS], threads=1) as c:
        assert c.doc is None
        assert c.surface()["surfaces"]


def test_record_writes_a_run_outside_the_gui(tmp_path, monkeypatch, capsys):
    """窓の外でも record の束に表・図・系を書き、表は標準出力にも出す（窓が無いので show は None）"""
    import json

    import lensbench_client as lc

    monkeypatch.delenv("LENSBENCH_GUI", raising=False)
    d = lc.record(tmp_path / "run1", script="mc.py", args=["--seed", "3"])
    lc.table([{"a": 1, "b": float("nan")}], "t/1")
    lc.figure({"title": "F", "views": [{"panels": [{"series": [{"name": "s", "points": [[0, float("nan")]]}]}]}]}, "fig")
    assert lc.show(ZMX, "true") is None
    m = json.loads((tmp_path / "run1" / "run.json").read_text(encoding="utf-8"))
    assert d == str(tmp_path / "run1")
    assert (m["script"], m["args"]) == ("mc.py", ["--seed", "3"])
    assert [x["name"] for x in m["results"]] == ["t/1", "fig"]
    assert m["systems"] == [{"name": "true", "file": "systems/true.json"}]
    fig = json.loads((tmp_path / "run1" / m["results"][1]["file"]).read_text(encoding="utf-8"))
    assert fig["figure"]["views"][0]["panels"][0]["series"][0]["points"] == [[0, None]]
    assert "a\tb" in capsys.readouterr().out
    # 解析のパネルと設定も束に残す（開き直すとパネルも同じ設定で出る）。params だけは誤り
    assert lc.show(ZMX, "with panel", panel="spot", params={"rings": 3}) is None
    m = json.loads((tmp_path / "run1" / "run.json").read_text(encoding="utf-8"))
    assert m["systems"][1] == {"name": "with panel", "file": "systems/with panel.json", "panel": "spot", "params": {"rings": 3}}
    with pytest.raises(ValueError):
        lc.show(ZMX, "x", params={"rings": 3})
    lc._REC.clear()


def _jobs_run(tmp_path, gui: bool):
    """子 3 本（s2 は失敗、s3 は環境変数を足す）を jobs で 2 本ずつ流す親を、別のプロセスで流した標準出力"""
    (tmp_path / "one.py").write_text(
        "import os, sys, lensbench_client as lc\n"
        "n = int(sys.argv[1])\n"
        "lc.progress(0.5, 'half')\n"
        "print('hello', n, os.environ.get('LENSBENCH_JOB'), os.environ.get('SEED', '-'))\n"
        "lc.table([{'n': n}], 'res')\n"
        "sys.exit(2 if n == 2 else 0)\n",
        encoding="utf-8",
    )
    (tmp_path / "mc.py").write_text(
        "import sys, json, lensbench_client as lc\n"
        "cmds = [[sys.executable, 'one.py', '1'], [sys.executable, 'one.py', '2'],\n"
        "        {'cmd': [sys.executable, 'one.py', '3'], 'name': 'x', 'env': {'SEED': 7}, 'log': 'x.log'}]\n"
        "codes = lc.jobs(cmds, names=['a', 'b', None], parallel=2)\n"
        "print('codes', json.dumps(codes, sort_keys=True))\n",
        encoding="utf-8",
    )
    env = dict(os.environ, PYTHONPATH=str(ROOT / "crates" / "lensbench-py"), PYTHONIOENCODING="utf-8")
    env.pop("LENSBENCH_JOB", None)
    if gui:
        env["LENSBENCH_GUI"] = "unused"  # 窓につながない関数だけを使う
    else:
        env.pop("LENSBENCH_GUI", None)
    p = subprocess.run([sys.executable, "mc.py"], cwd=tmp_path, env=env, capture_output=True, timeout=60)
    # splitlines は \x1e（行の頭の印）でも切るので \n で切る
    return p.stdout.decode("utf-8").replace("\r\n", "\n").split("\n")[:-1], p.stderr.decode("utf-8")


def test_jobs_outside_the_gui(tmp_path):
    """窓の外の jobs: 子のログに「[名前] 」を付け、終わりを書き、終了コードを返す。dict の env・log・name も効く"""
    out, err = _jobs_run(tmp_path, gui=False)
    assert "[a] hello 1 a -" in out, out
    assert "[x] hello 3 x 7" in out, out
    assert "[b] failed (2)" in out and "[a] finished" in out, out
    assert out[-1] == 'codes {"a": 0, "b": 2, "x": 0}', (out, err)
    assert not any("\x1e" in line for line in out), out
    assert (tmp_path / "x.log").read_text(encoding="utf-8").splitlines()[0] == "hello 3 x 7"


def test_jobs_in_the_gui_write_job_lines(tmp_path):
    """窓の中の jobs: 子ごとの状態と子の progress はジョブの行、子の表は「名前/」付きの名前と job で窓へ"""
    import json

    import lensbench_client as lc

    out, err = _jobs_run(tmp_path, gui=True)
    jobs = [json.loads(line[len(lc.JOB_MARK) :]) for line in out if line.startswith(lc.JOB_MARK)]
    res = [json.loads(line[len(lc.RESULT_MARK) :]) for line in out if line.startswith(lc.RESULT_MARK)]
    assert [j["job"] for j in jobs[:3]] == ["a", "b", "x"] and all(j["state"] == "waiting" for j in jobs[:3])
    assert {"job": "b", "state": "failed", "code": 2} in jobs, jobs
    assert {"job": "a", "fraction": 0.5, "text": "half"} in jobs, jobs
    assert sorted((r["name"], r["job"]) for r in res) == [("a/res", "a"), ("b/res", "b"), ("x/res", "x")]
    assert not any(line.startswith(lc.PROGRESS_MARK) for line in out), out
    assert "[x] hello 3 x 7" in out, (out, err)


def _alive(pid: int) -> bool:
    """Windows でプロセス pid が動いているか（tasklist の表に出るか）"""
    out = subprocess.run(["tasklist", "/FI", f"PID eq {pid}", "/NH", "/FO", "CSV"], capture_output=True, text=True).stdout
    return f'"{pid}"' in out


@pytest.mark.skipif(sys.platform != "win32", reason="Windows のジョブオブジェクトだけ")
def test_jobs_children_end_with_a_killed_parent(tmp_path):
    """jobs を流す親の Python を外から強制終了すると、子も終わる（親が終わると閉じるジョブオブジェクトに入れる）"""
    pidf = tmp_path / "pid.txt"
    child = f"import os, time; open(r'{pidf}', 'w').write(str(os.getpid())); time.sleep(120)"
    lib = ROOT / "crates" / "lensbench-py"
    parent = (
        f"import sys; sys.path.insert(0, r'{lib}'); import lensbench_client as lc; "
        f"lc.jobs([[sys.executable, '-c', {child!r}]])"
    )
    p = subprocess.Popen([sys.executable, "-c", parent])
    try:
        t0 = time.monotonic()
        while not (pidf.exists() and pidf.read_text().strip()):
            assert time.monotonic() - t0 < 60, "the child didn't start"
            time.sleep(0.1)
        pid = int(pidf.read_text())
        assert _alive(pid)
    finally:
        p.kill()
        p.wait()
    t0 = time.monotonic()
    while _alive(pid):
        assert time.monotonic() - t0 < 20, f"child {pid} still runs after the parent was killed"
        time.sleep(0.2)


def test_jobs_rejects_duplicate_names():
    import lensbench_client as lc

    with pytest.raises(ValueError, match="duplicate"):
        lc.jobs([["a"], ["b"]], names=["s", "s"])


def test_jobs_unwritable_log_fails_the_job_and_runs_the_rest(tmp_path, monkeypatch):
    """ジョブの log を開けないとそのジョブは失敗（-1）、残りのジョブはそのまま流れる"""
    import lensbench_client as lc

    monkeypatch.delenv("LENSBENCH_GUI", raising=False)
    bad = {"cmd": [sys.executable, "-c", "pass"], "name": "bad", "log": str(tmp_path / "no" / "such" / "x.log")}
    codes = lc.jobs([bad, [sys.executable, "-c", "pass"]], names=[None, "ok"], parallel=1)
    assert codes == {"bad": -1, "ok": 0}


def test_jobs_log_keeps_whole_lines_of_both_streams(tmp_path, monkeypatch):
    """標準出力と標準エラーを同時にたくさん書く子でも、log に全部の行が欠けずに入る"""
    import lensbench_client as lc

    monkeypatch.delenv("LENSBENCH_GUI", raising=False)
    log = tmp_path / "x.log"
    code = (
        "import sys, threading\n"
        "def w(f, c):\n"
        "    for i in range(3000): f.write(c * 40 + str(i) + '\\n')\n"
        "ts = [threading.Thread(target=w, args=a) for a in ((sys.stdout, 'o'), (sys.stderr, 'e'))]\n"
        "[t.start() for t in ts]; [t.join() for t in ts]\n"
    )
    assert lc.jobs([{"cmd": [sys.executable, "-c", code], "name": "x", "log": str(log)}]) == {"x": 0}
    got = log.read_text(encoding="utf-8").splitlines()
    assert sorted(got) == sorted(c * 40 + str(i) for c in "oe" for i in range(3000))


def test_spawn_does_not_leave_a_server_it_can_not_talk_to(tmp_path, monkeypatch):
    """起動の知らせが読めないとき、起こしたプロセスを残さない"""
    if os.name == "nt":
        pytest.skip("sh のスクリプトを exe の代わりにする")
    exe = tmp_path / "fake"
    exe.write_text("#!/bin/sh\necho not-json\nexec sleep 60\n")
    exe.chmod(0o755)
    made = []
    popen = subprocess.Popen

    def keep(*a, **kw):
        made.append(popen(*a, **kw))
        return made[-1]

    monkeypatch.setattr(subprocess, "Popen", keep)
    with pytest.raises(ValueError):
        Client.spawn(ZMX, exe=str(exe))
    assert made[0].poll() is not None
