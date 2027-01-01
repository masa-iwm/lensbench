"""ズーム軌跡・カタログレンズの差し替え探索の Python API。CLI の --json と同じ結果を返すこと。"""

import json
import os
import subprocess
import sys
from pathlib import Path

import pytest

import lensbench as lb

ROOT = Path(__file__).resolve().parents[3]
GLASS = [str(ROOT / "tests" / "glass")]
ZOOM = str(ROOT / "examples" / "projects" / "P17_zoom_three_groups.json")
SWAP = str(ROOT / "examples" / "projects" / "P18_swap_two.json")
LB = [str(ROOT / "examples" / "lenses" / "LB")]


def cli(*args):
    p = os.environ.get("LENSBENCH_CLI")
    if not p:
        exe = "lensbench.exe" if sys.platform == "win32" else "lensbench"
        p = ROOT / "target" / "release" / exe
        if not p.exists():
            pytest.skip("CLI がない（cargo build --release -p lensbench-cli）")
    out = subprocess.run(
        [str(p), *args, "--glass-dir", GLASS[0], "--json"],
        capture_output=True,
        text=True,
        check=True,
    )
    return json.loads(out.stdout)


def states():
    return [lb.System.load(ZOOM, glass_dirs=GLASS, state=n) for n in ("wide", "mid", "tele")]


def test_zoom_reaches_targets_and_matches_cli():
    r = lb.zoom(states(), ["G2.shift", ("G3.shift", -10.0, 30.0)], efl=[95.0, None, 130.0], steps=1)
    assert r["quantity"] == "efl"
    assert r["names"] == ["G2.shift", "G3.shift"]
    assert len(r["path"]) == 5
    assert [p["state"] for p in r["path"]] == [1, None, 2, None, 3]
    assert [p["pos"] for p in r["path"]] == [1.0, 1.5, 2.0, 2.5, 3.0]
    assert r["path"][2]["target"] is None
    for p in (r["path"][0], r["path"][4]):
        assert abs(p["value"] - p["target"]) < 1e-8 * p["target"]
    assert len(r["systems"]) == 3
    assert r["systems"][2].system_data()["effl"] == r["path"][4]["value"]
    c = cli("zoom", ZOOM, "--var", "G2.shift", "--var", "G3.shift=-10:30", "--efl", "95,-,130", "--steps", "1")
    for a, b in zip(r["path"], c["path"]):
        assert a["value"] == b["efl"]
        assert a["x"] == [b["G2.shift"], b["G3.shift"]]
        assert a["merit"] == b["merit"]
        assert a["pos"] == b["pos"]


def test_zoom_errors():
    with pytest.raises(ValueError):
        lb.zoom(states(), ["G2.shift"], efl=[95.0])
    with pytest.raises(ValueError):
        lb.zoom(states(), ["G2.shift"], efl=[1, 2, 3], pmag=[1, 2, 3])
    with pytest.raises(ValueError):
        lb.zoom([], ["G2.shift"])
    with pytest.raises(ValueError):
        lb.zoom(states(), ["G2.shift"], method="exact")
    with pytest.raises(ValueError):
        lb.zoom(states(), ["G2.shift"], gtol=-1.0)


def test_zoom_method_and_dls_options_match_cli():
    v = ["G2.shift", ("G3.shift", -10.0, 30.0)]
    r = lb.zoom(states(), v, efl=[95.0, 110.0, 130.0], method="lagrange", qr=True, active_set=True)
    for p in r["path"]:
        assert abs(p["value"] - p["target"]) < 1e-8 * p["target"]
    c = cli("zoom", ZOOM, "--var", "G2.shift", "--var", "G3.shift=-10:30", "--efl", "95,110,130",
            "--method", "lagrange", "--qr", "--active-set")
    for a, b in zip(r["path"], c["path"]):
        assert a["value"] == b["efl"]
        assert a["x"] == [b["G2.shift"], b["G3.shift"]]


def test_gap_limits_match_cli():
    """動く要素の間隔の下限 min_gap は、CLI の --min-gap と同じ"""
    v = ["G2.shift", "G3.shift"]
    r = lb.zoom(states(), v, efl=[95.0, 97.0, 99.0], min_gap=20.0)
    c = cli("zoom", ZOOM, "--var", v[0], "--var", v[1], "--efl", "95,97,99", "--min-gap", "20")
    assert [p["x"] for p in r["path"]] == [[p[n] for n in v] for p in c["path"]]
    free = lb.zoom(states(), v, efl=[95.0, 97.0, 99.0])
    assert r["path"][0]["x"] != free["path"][0]["x"] and r["path"][2]["x"] == free["path"][2]["x"]
    a = dict(near=3000, points=3, state="mid", min_gap=12.0)
    f = lb.focus_curve(ZOOM, v, glass_dirs=GLASS, **a)
    assert f == cli(
        "focus-curve", ZOOM, "--var", v[0], "--var", v[1], "--near", "3000", "--points", "3", "--state", "mid",
        "--min-gap", "12",
    )  # fmt: skip
    for bad in (lambda: lb.zoom(states(), v, min_gap=-1.0), lambda: lb.focus_curve(ZOOM, v, near=3000, min_gap=-1.0)):
        with pytest.raises(ValueError):
            bad()


def test_swap_search_matches_cli(tmp_path):
    spec = {
        "slots": [
            {"block": "A", "filter": {"efl": [40, None]}, "flip": True},
            {"block": "B", "parts": [{"vendor": "LB", "part": "ACH-45"}, {"vendor": "LB", "part": "BCX-50"}]},
        ],
        "vars": ["gap.t=0.5:20", "bfl.t=1:200"],
        "iters": 15,
    }
    r = lb.swap_search(SWAP, spec, glass_dirs=GLASS, lens_catalogs=LB, top=5)
    assert len(r) == 5
    m = [x["merit"] for x in r]
    assert m == sorted(m)
    assert r[0]["lenses"][0]["block"] == "A"
    f = tmp_path / "spec.json"
    f.write_text(json.dumps(spec))
    c = cli("swap", SWAP, "--lens-catalog", LB[0], "--spec", str(f), "--top", "5")
    assert c["results"] == r
    # JSON の文字列でも
    assert lb.swap_search(SWAP, json.dumps(spec), glass_dirs=GLASS, lens_catalogs=LB, top=5, threads=1) == r
    # out の JSONL に書き出し、続きから（全部書いてある）でも同じ
    out = tmp_path / "r.jsonl"
    assert lb.swap_search(SWAP, spec, glass_dirs=GLASS, lens_catalogs=LB, top=5, out=str(out)) == r
    assert lb.swap_search(SWAP, spec, glass_dirs=GLASS, lens_catalogs=LB, top=5, out=str(out)) == r
    with pytest.raises(ValueError):
        lb.swap_search(SWAP, {"slots": [{"block": "X"}]}, glass_dirs=GLASS, lens_catalogs=LB)


def test_swap_search_writes_the_best_project_of_an_ideal_lens_pair(tmp_path):
    proj = str(ROOT / "examples" / "projects" / "P22_swap_ideal_pair.json")
    spec = json.loads(Path(proj).read_text())["design"]["swap"]
    best = tmp_path / "best.json"
    r = lb.swap_search(proj, spec, glass_dirs=GLASS, lens_catalogs=LB, write=str(best))
    assert r[0]["lenses"][0]["second"]["part"] == "PCX-100"
    w = json.loads(best.read_text())
    g = next(b for b in w["blocks"] if b.get("id") == "L")
    assert g["type"] == "group"
    assert [b["id"] for b in g["blocks"]] == ["L-1", "L-gap", "L-2"]
    gap = next(v["x"] for v in r[0]["vars"] if v["name"] == "L-gap.t")
    assert g["blocks"][1]["t"] == gap


def test_motion_from_states_matches_cli(tmp_path):
    a = dict(vars=["G2.shift", ("G3.shift", -40, 40)], name="Z", role="zoom", axis="efl", steps=2, min_gap=0.5)
    r = lb.motion_from_states(ZOOM, glass_dirs=GLASS, **a)
    m = r["motion"]
    assert (m["name"], m["role"], m["axis"]) == ("Z", "zoom", "efl")
    assert len(m["at"]) == 7 and r["solved"] == ["G2.shift", "G3.shift"]
    assert r == cli(
        "motion", ZOOM, "--name", "Z", "--role", "zoom", "--axis", "efl", "--steps", "2",
        "--var", "G2.shift", "--var", "G3.shift=-40:40", "--min-gap", "0.5",
    )  # fmt: skip
    # 返った動きは、そのままプロジェクトの motions に入る
    p = json.loads(Path(ZOOM).read_text())
    p["motions"] = [m]
    f = tmp_path / "z.json"
    f.write_text(json.dumps(p))
    lb.System.load(str(f), glass_dirs=GLASS)
    for bad in ({"role": "iris"}, {"axis": "x"}, {"states": ["wide"]}, {"min_gap": -1}):
        with pytest.raises(ValueError):
            lb.motion_from_states(ZOOM, glass_dirs=GLASS, **bad)


def test_focus_curve_matches_cli(tmp_path):
    a = dict(near=1000, points=3, state="wide", linked={"G2.shift": 0.1}, name="F")
    r = lb.focus_curve(ZOOM, [("G3.shift", -40, 40)], glass_dirs=GLASS, **a)
    m = r["motion"]
    assert (m["name"], m["role"], m["axis"]) == ("F", "focus", "object_distance")
    assert m["at"] == [None, 2000.0, 1000.0] and r["moved"] == ["G3.shift", "G2.shift"]
    assert r == cli(
        "focus-curve", ZOOM, "--var", "G3.shift=-40:40", "--linked", "G2.shift=0.1", "--near", "1000",
        "--points", "3", "--state", "wide", "--name", "F",
    )  # fmt: skip
    far = lb.focus_curve(ZOOM, ["G3.shift"], distances=[float("inf"), 1000], focus="paraxial", glass_dirs=GLASS)
    assert far["motion"]["at"] == [None, 1000.0]
    for bad in ({"focus": "x"}, {"near": None}, {"near": -1}):
        with pytest.raises(ValueError):
            lb.focus_curve(ZOOM, ["G3.shift"], **{"near": 1000, "glass_dirs": GLASS, **bad})
