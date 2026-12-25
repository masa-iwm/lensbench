"""型スタブ・版・例題・lensbench run の Python 側"""

import json
import os
import re
import subprocess
import sys
from pathlib import Path

import pytest

import lensbench as lb
from test_trace import RELAY_ZMX

ROOT = Path(__file__).resolve().parents[3]
EXAMPLES = sorted((ROOT / "examples" / "python").glob("[!_]*.py"))


def test_stub_matches_the_module():
    # 関数・引数を足したり変えたりしたら gen_stubs.py で作り直す
    r = subprocess.run(
        [sys.executable, str(ROOT / "crates" / "lensbench-py" / "tools" / "gen_stubs.py"), "--check"],
        capture_output=True, text=True, encoding="utf-8", errors="replace",
    )
    assert r.returncode == 0, r.stderr


def test_api_version():
    assert isinstance(lb.API_VERSION, tuple) and len(lb.API_VERSION) == 2
    assert lb.API_VERSION[0] >= 1
    assert isinstance(lb.__version__, str)


def test_run_settings_reads_the_environment(tmp_path):
    code = "import json, lensbench as lb; print(json.dumps(lb.run_settings()))"
    env = dict(os.environ, LENSBENCH_OUT=str(tmp_path), LENSBENCH_THREADS="2", LENSBENCH_RUN="1",
               LENSBENCH_COATINGS=os.pathsep.join(["a.lbcm", "b.lbct"]))
    r = subprocess.run([sys.executable, "-c", code, "x", "-y"], env=env, capture_output=True, text=True, encoding="utf-8", errors="replace", check=True)
    import json

    v = json.loads(r.stdout)
    assert v["out"] == str(tmp_path) and v["threads"] == 2 and v["under_run"]
    assert v["coatings"] == ["a.lbcm", "b.lbct"]
    assert v["args"] == ["x", "-y"]


def test_progress_line(capfd):
    lb.progress(3, 10, "視野 3")
    lb.progress(4, 10)
    err = capfd.readouterr().err
    assert "lensbench:progress 3/10 視野 3\n" in err and "lensbench:progress 4/10\n" in err


def test_surface_label_in_errors():
    # 膜の表がない面の偏光追跡: エラーに面の番号・種類・膜の名前が入る
    s = lb.System.load(str(ROOT / "tests" / "refs" / "A0" / "system.zmx"), glass_dirs=[str(ROOT / "tests" / "glass")])
    j = 1
    mat = s.surface(j)["material"]
    s.set_surface(j, coating="NOSUCHCOAT")
    with pytest.raises(ValueError) as e:
        s.trace(1, [0.0], [0.0], pol=True)
    assert f"surface {j}(STANDARD, {mat}, coating NOSUCHCOAT)" in str(e.value), str(e.value)


@pytest.mark.parametrize("path", EXAMPLES, ids=lambda p: p.name)
def test_example_runs(path, tmp_path):
    # Windows の既定の標準出力（cp1252 など）では日本語を書けないので、lensbench run と同じく UTF-8 にする
    env = dict(os.environ, LENSBENCH_OUT=str(tmp_path), PYTHONIOENCODING="utf-8")
    r = subprocess.run([sys.executable, str(path)], env=env, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=300)
    assert r.returncode == 0, r.stdout + r.stderr


def cli():
    p = os.environ.get("LENSBENCH_CLI")
    if p:
        return p
    exe = "lensbench.exe" if sys.platform == "win32" else "lensbench"
    p = ROOT / "target" / "release" / exe
    if not p.exists():
        pytest.skip("CLI がない（cargo build --release -p lensbench-cli）")
    return str(p)


def test_lensbench_run_example(tmp_path):
    out = tmp_path / "res"
    r = subprocess.run(
        [cli(), "run", "--python", sys.executable, "--threads", "2", "--out", str(out),
         str(ROOT / "examples" / "python" / "param_sweep.py"), "--n", "3"],
        capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=300,
    )
    assert r.returncode == 0, r.stdout + r.stderr
    rows = (out / "param_sweep.csv").read_text().splitlines()
    assert len(rows) == 4
    log = (out / "run.log").read_text(encoding="utf-8")
    assert "lensbench:progress 3/3" in log and "exit code 0" in log
    # スクリプトが失敗すれば終了コードで分かる
    bad = tmp_path / "bad.py"
    bad.write_text("raise SystemExit(5)\n")
    r = subprocess.run([cli(), "run", "--python", sys.executable, str(bad)], capture_output=True, text=True, encoding="utf-8", errors="replace")
    assert r.returncode == 5


def test_error_classes_type_check(tmp_path):
    """型スタブの例外は BaseException の子として型検査が通る（except・raise）"""
    pytest.importorskip("mypy")
    p = tmp_path / "use_errors.py"
    p.write_text(
        "import lensbench as lb\n"
        "def f() -> None:\n"
        "    try:\n"
        "        raise lb.ReadError('x')\n"
        "    except lb.InvalidError as e:\n"
        "        print(e)\n"
        "    except lb.Error:\n"
        "        pass\n",
        encoding="utf-8",
    )
    r = subprocess.run([sys.executable, "-m", "mypy", "--strict", str(p)], capture_output=True, text=True, encoding="utf-8", errors="replace")
    assert r.returncode == 0, r.stdout + r.stderr


def _typed_dicts():
    """lensbench.pyi の TypedDict: 名前 → (必ずある鍵, 条件で付く鍵)。…Base を継ぐ total=False のクラスは足し合わせる"""
    import ast

    tree = ast.parse((ROOT / "crates" / "lensbench-py" / "lensbench.pyi").read_text(encoding="utf-8"))
    out = {}
    for c in tree.body:
        if not isinstance(c, ast.ClassDef):
            continue
        bases = [b.id for b in c.bases if isinstance(b, ast.Name)]
        keys = {s.target.id for s in c.body if isinstance(s, ast.AnnAssign)}
        if "TypedDict" in bases:
            out[c.name] = (keys, set())
        elif bases and bases[0] in out:
            out[c.name] = (out[bases[0]][0], keys)
    return out


def test_result_typed_dicts_match_the_results(tmp_path):
    """型スタブの結果の TypedDict と、実際の結果の dict の鍵が合う"""
    s = lb.System.load(str(ROOT / "tests" / "refs" / "A0" / "system.zmx"), glass_dirs=[str(ROOT / "tests" / "glass")])
    td = _typed_dicts()
    b0 = lb.System.load(str(ROOT / "tests" / "refs" / "B0" / "system.zmx"), glass_dirs=[str(ROOT / "tests" / "glass")])
    (tmp_path / "relay.zmx").write_text(RELAY_ZMX)
    relay = lb.System.load(str(tmp_path / "relay.zmx"))
    zoom = lb.zoom([s], ["8.t"], iters=1)
    cases = [
        ("_TraceResult", s.trace(1, [0.0], [0.0])),
        ("_TraceResult", s.trace(1, [0.0], [0.0], record=True, pol=True, grad=["8.t"])),
        ("_TraceResult", s.trace(1, [0.0], [0.0], globals=True, dz=0.1, grad=["8.t"], land=True)),
        ("_TraceResult", s.trace(None, [0.0], [0.0], object=(0.0, 0.0, 1.0))),
        ("_TraceResult", s.trace(1, [0.0, 0.5], [0.0, 0.2], pol=True, pol_grid=25)),
        ("_TraceResult", s.trace_rays([[0.0, 0.0, 0.0]], [[0.0, 0.0, 1.0]], globals=True, dz=0.1)),
        ("_OptimizeResult", s.optimize(["8.t"], iters=2)),
        ("_SystemData", s.system_data()),
        ("_Surface", s.surface(1)),
        ("_SolveRay", b0.solve_ray("object", ("position", b0.image, (0.0, -1.0)), field=2)),
        ("_FiberCoupling", relay.fiber_coupling(0.1)),
        ("_FiberCoupling", relay.fiber_coupling(0.1, pol=True)),
        ("_Interferogram", lb.interferogram(s, n=8)),
        ("_InterferenceDetector", lb.interference_detector(s, s, pupil=9, npx=8)),
        ("_PluginSpec", lb.plugin_spec("rms")),
        ("_PluginOutput", lb.plugin_spec("psf")["outputs"][0]),
        ("_RunSettings", lb.run_settings()),
        ("_Zoom", zoom),
        ("_ZoomPoint", zoom["path"][0]),
    ]
    e = lb.System.load(str(ROOT / "tests" / "refs" / "A0" / "system.zmx"), glass_dirs=[str(ROOT / "tests" / "glass")])
    e.add_pickup(3, 2, "before0", -1.0)
    e.add_pickup(4, 2, "after0", src_what="before0")
    cases += [("_Pickup", q) for q in e.pickups()] + [("_Solve", q) for q in e.solves()]
    cases += [("_Unit", q) for q in e.units()]
    cases += [("_TraceResult", r) for r in lb.trace_many([s, e], 1, [0.0], [0.0])]
    assert e.pickups() and e.solves() and e.units()
    cases += [("_PluginParam", q) for name in lb.plugins() for q in lb.plugin_spec(name[0])["config"]]
    # 光束の一覧・光束の表（P16 に光束を足したもの）
    tg = json.loads((ROOT / "examples" / "projects" / "P16_twyman_green.json").read_text(encoding="utf-8"))
    tg["beams"] = [{"name": "t", "path": "TR"}, {"name": "r", "path": "RT", "role": "reference"},
                   {"name": "g", "path": "TR", "turn": {"block": "TEST", "surface": 0}, "analyze": False}]
    (tmp_path / "tg.json").write_text(json.dumps(tg), encoding="utf-8")
    bt = lb.System.beam_table(str(tmp_path / "tg.json"), grid=5, glass_dirs=[str(ROOT / "tests" / "glass")])
    beams = lb.System.beams(str(tmp_path / "tg.json"))
    cases += [("_Beam", b) for b in beams] + [("_BeamTable", bt)]
    cases += [("_BeamRow", r) for r in bt["beams"]]
    for name, r in cases:
        req, opt = td[name]
        keys = set(r)
        assert req <= keys, f"{name}: 無い鍵 {sorted(req - keys)}"
        assert keys <= req | opt, f"{name}: 型スタブに無い鍵 {sorted(keys - req - opt)}"


def test_builtin_errors_are_translated_in_japanese():
    # IndexError・ValueError に直に渡す英語の文も、日本語の表示では訳の表から日本語に
    code = (
        "import lensbench as lb\n"
        f"s = lb.System.load({str(ROOT / 'tests' / 'refs' / 'A0' / 'system.zmx')!r}, glass_dirs=[{str(ROOT / 'tests' / 'glass')!r}])\n"
        "for f in (lambda: s.trace(99, [0.0], [0.0]), lambda: lb.Sampler(s, {'3.t': ('nosuch', 1)})):\n"
        "    try:\n"
        "        f()\n"
        "    except (IndexError, ValueError) as e:\n"
        "        print(type(e).__name__, e)\n"
    )
    # Windows の子プロセスの標準出力は既定で cp1252 なので、UTF-8 にそろえる
    env = dict(os.environ, LENSBENCH_LANG="ja", PYTHONIOENCODING="utf-8")
    out = subprocess.run(
        [sys.executable, "-c", code], env=env, capture_output=True, encoding="utf-8", check=True
    ).stdout
    assert "IndexError 視野 99 は" in out, out
    assert "ValueError 分布" in out and "nosuch" in out, out


def test_argument_types_match_the_implementation(tmp_path):
    """実行時に受け取る引数の形が型検査も通り、受け取らない形は型検査でも誤りになる（型の表の手で書いた所）"""
    pytest.importorskip("mypy")
    s = lb.System.load(str(ROOT / "tests" / "refs" / "A0" / "system.zmx"), glass_dirs=[str(ROOT / "tests" / "glass")])
    got = []
    plan = lb.Grid(s, {"8.t": [1.0, 1.1]})
    lb.run_batch(lambda i, q, seed: i, plan, threads=1, progress=got.append)
    lb.run_batch(lambda i, q, seed: i, plan, threads=1, progress=False)
    assert got and all(set(d) == {"done", "total", "ran", "elapsed", "eta"} for d in got)
    s.optimize([("8.t", None, 200.0)], iters=1)
    s.trace(None, [0.0], [0.0], object=(0.0, 0.0, 1.0))
    with pytest.raises(TypeError):
        s.trace(1, [0.0], [0.0], dz=[0.0, 0.1])
    with pytest.raises(TypeError):
        s.trace(None, [0.0], [0.0], object=[0.0, 0.0, 1.0])
    # 引数の多いメソッドの設定は名前でだけ渡せる
    with pytest.raises(TypeError):
        s.optimize(["8.t"], "spot")
    head = (
        "from typing import Any\n"
        "import lensbench as lb\n"
        "def cb(d: dict[str, Any]) -> None: ...\n"
        "def cb2(done: int, total: int) -> None: ...\n"
        "def f(s: lb.System, plan: lb.Grid) -> None:\n"
    )
    good = (
        "    lb.run_batch(lambda i, q, seed: i, plan, progress=cb)\n"
        "    lb.run_batch(lambda i, q, seed: i, plan, progress=False)\n"
        "    s.optimize([('8.t', None, 200.0)])\n"
        "    s.trace(None, [0.0], [0.0], object=(0.0, 0.0, 1.0))\n"
        "    s.trace(None, [0.0], [0.0], object=(0.0, 1.0), dz=0.1)\n"
    )
    bad = (
        "    lb.run_batch(lambda i, q, seed: i, plan, progress=cb2)\n"
        "    s.trace(1, [0.0], [0.0], dz=[0.0, 0.1])\n"
        "    s.trace(None, [0.0], [0.0], object=[0.0, 0.0, 1.0])\n"
        "    s.optimize(['8.t'], 'spot')\n"
    )
    for name, body, n in (("good", good, 0), ("bad", bad, 4)):
        p = tmp_path / f"use_{name}.py"
        p.write_text(head + body, encoding="utf-8")
        r = subprocess.run([sys.executable, "-m", "mypy", "--strict", str(p)], capture_output=True, text=True, encoding="utf-8", errors="replace")
        # 行番号は ": error:" の直前の数（Windows のパスはドライブ名の ":" を含む）
        lines = set(re.findall(r":(\d+): error:", r.stdout))
        assert len(lines) == n, r.stdout + r.stderr
