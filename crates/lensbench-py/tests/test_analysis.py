"""登録簿の解析の Python の口: System.run と、登録簿から作るメソッド（lensbench_methods.py）。
結果は CLI の --json と同じ値で、数の並びは NumPy、点の並びは列の dict になることを確かめる。"""

import inspect
import json
import os
import subprocess
import sys
from pathlib import Path

import numpy as np
import pytest

import lensbench as lb

ROOT = Path(__file__).resolve().parents[3]
GLASS = [str(ROOT / "tests" / "glass")]


def zmx(name):
    return str(ROOT / "tests" / "refs" / name / "system.zmx")


def cli(*args):
    p = os.environ.get("LENSBENCH_CLI")
    if not p:
        exe = "lensbench.exe" if sys.platform == "win32" else "lensbench"
        p = ROOT / "target" / "release" / exe
        if not p.exists():
            pytest.skip("CLI がない（cargo build --release -p lensbench-cli）")
    out = subprocess.run(
        [str(p), *args, "--glass-dir", GLASS[0], "--json"],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    return json.loads(out)


@pytest.fixture(scope="module")
def b0():
    return lb.System.load(zmx("B0"), glass_dirs=GLASS)


def test_every_analysis_is_a_method():
    # 手書きのメソッドがある名前（ghost・image_sim など）のほかは、登録簿の解析が全部メソッドになる
    for a in lb.analyses():
        m = getattr(lb.System, a["name"].replace("-", "_"))
        if hasattr(m, "__lensbench_analysis__"):
            assert m.__lensbench_analysis__ == a["name"]
            ps = list(inspect.signature(m).parameters)
            assert ps[0] == "self" and ps[-3:] == ["threads", "figure", "raw"]
            assert len(ps) == len(a["params"]) + 4
            assert m.__doc__.startswith(a["about"])
    for n in ("mtf", "psf", "rms", "cardinal", "mtf_focus", "mtf_field", "geo_mtf", "huygens_mtf", "mech_check"):
        assert hasattr(getattr(lb.System, n), "__lensbench_analysis__"), n


def test_method_is_run_and_cli(b0):
    # メソッド・run・raw・CLI が同じ値。位置引数は定義の順（mtf は field, wave, freqs, ...）
    m = b0.mtf(2, freqs=[20.0, 50.0])
    r = b0.run("mtf", field=2, freqs=[20.0, 50.0], raw=True)
    c = cli("mtf", zmx("B0"), "--field", "2", "--freqs", "20,50")
    assert r == c
    t = m["mtf"][0]["tangential"]
    assert isinstance(t, np.ndarray) and t.dtype == np.float64
    assert np.array_equal(t, c["mtf"][0]["tangential"])
    assert m["mtf"][0]["field"] == 2
    assert b0.mtf(2, None, [20.0, 50.0], raw=True) == c


@pytest.mark.parametrize(
    "name,kw,args",
    [
        ("mtf-focus", {"field": 2, "freqs": [20.0, 50.0], "range": 0.01, "points": 3},
         ["--field", "2", "--freqs", "20,50", "--range", "0.01", "--points", "3"]),
        ("mtf-field", {"freqs": [50.0], "points": 3}, ["--freqs", "50", "--points", "3"]),
        ("geo-mtf", {"field": 2, "freqs": [0.0, 50.0], "diff_limit": True},
         ["--field", "2", "--freqs", "0,50", "--diff-limit"]),
        ("rms", {"vs": "field", "points": 3, "reference": "chief"},
         ["--vs", "field", "--points", "3", "--reference", "chief"]),
        ("cardinal", {}, []),
    ],
)
def test_same_as_cli(b0, name, kw, args):
    assert getattr(b0, name.replace("-", "_"))(raw=True, **kw) == cli(name, zmx("B0"), *args)


def test_psf_points_become_columns(b0):
    p = b0.psf(1, wave=2, pupil=32, image=64)
    c = cli("psf", zmx("B0"), "--field", "1", "--wave", "2", "--pupil", "32", "--image", "64")
    cols = p["psf"]
    assert set(cols) == {"field", "x", "y", "i"}
    assert cols["i"].shape == (64 * 64,) and cols["field"].dtype == np.int64
    assert np.array_equal(cols["i"], [q["i"] for q in c["psf"]])
    assert np.array_equal(cols["i"].reshape(64, 64), np.array([q["i"] for q in c["psf"]]).reshape(64, 64))
    # 数だけでない並び（axes の点）は dict の並びのまま、中の数の並びは NumPy
    assert isinstance(p["axes"], list) and isinstance(p["axes"][0]["e1"], np.ndarray)
    h = b0.psf(1, wave=2, pupil=32, image=64, huygens=True, raw=True)
    assert h["method"] == "huygens"


def test_errors(b0):
    with pytest.raises(TypeError):
        b0.mtf(nosuch=1)
    with pytest.raises(TypeError):
        b0.mtf(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16)
    with pytest.raises(ValueError):
        b0.mtf(2, freqs=[20.0], method="x")
    with pytest.raises(ValueError):
        b0.run("nosuch")


def test_keyword_setting_takes_an_underscore(b0):
    # 設定 global（Python の予約語）は global_
    assert "global_" in inspect.signature(lb.System.pol_ray_trace).parameters
    a = b0.pol_ray_trace(hy=1.0, global_=True, raw=True)
    assert a == b0.run("pol-ray-trace", hy=1.0, **{"global": True}, raw=True)


def test_figure(b0):
    r = b0.wavefront(field=1, figure=True)
    assert r["figure"] is not None


def test_image_sim(b0):
    # 画像を配列で渡す image_sim は手書きのまま。一様な画像は軸上で 1（収差なし・相対照度なし）、RGB は (高さ, 幅, 3)
    g = b0.image_sim(np.ones((16, 16)), psf_grid=(1, 1), map_grid=3, aberrations="none", relative_illumination=False)
    assert g["image"].shape == (16, 16)
    assert g["image"][8, 8] == pytest.approx(1.0, abs=1e-2)
    r = b0.image_sim(np.ones((8, 8, 3)), psf_grid=(1, 1), map_grid=3)
    assert r["image"].shape == (8, 8, 3)
    with pytest.raises(ValueError):
        b0.image_sim(np.ones((4, 4, 2)))
    with pytest.raises(ValueError):
        b0.image_sim(np.ones((4, 4)), aberrations="x")


def test_chart_image(b0):
    # 組み込みの図は配列で取り出せて、そのまま image_sim に渡せる
    g = lb.chart_image("grid")
    assert g.shape == (512, 512) and g.min() == 0 and g.max() == 1
    p = lb.chart_image("points", height=64)
    assert p.shape == (64, 64, 3)
    r = b0.image_sim(p, psf_grid=(1, 1), map_grid=3)
    assert r["image"].shape == (64, 64, 3) and r["source_pixel"] == r["pixel"]
    # 正方形でない図は、省いた field_height で画像の角が最大の視野に届く
    c = lb.chart_image("iso-12233-style", height=90)
    assert c.shape == (90, 160)
    shapes = {"cipa-style": (90, 135), "sine-star": (90, 97), "slanted-star": (90, 135)}
    assert all(lb.chart_image(k, height=90).shape == v for k, v in shapes.items())
    a, b = (b0.image_sim(x, psf_grid=(1, 1), map_grid=3, aberrations="none") for x in (c, p))
    assert a["field_height"] / b["field_height"] == pytest.approx(np.sqrt(2) / np.hypot(16 / 9, 1))
    with pytest.raises(ValueError):
        lb.chart_image("x")


def test_image_at():
    """途中の面を像面にする: run の image_at と System.image_at が同じ値、元の系は変わらない"""
    s = lb.System.load(zmx("A0"), glass_dirs=GLASS)
    n = s.surface_count
    a = s.run("spot", image_at={"surface": 4, "offset": 2.5})["spot"]
    t = s.image_at(4, 2.5)
    b = t.run("spot")["spot"]
    assert [q["rms_centroid"] for q in a] == [q["rms_centroid"] for q in b]
    assert s.surface_count == n and t.surface_count < n
    f = s.image_at(4, "focus").run("zernike", field=2)["zernike"][0]["pv"]
    assert f == pytest.approx(s.run("zernike", field=2, image_at={"surface": 4, "offset": "focus"})["zernike"][0]["pv"], rel=1e-9)
    with pytest.raises(ValueError):
        s.image_at(4, "far")
    with pytest.raises(ValueError):
        s.run("cardinal", image_at={"surface": 4})
