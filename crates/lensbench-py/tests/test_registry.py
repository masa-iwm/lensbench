"""解析の登録簿を Python から使う（System.run・analyses・defaults）と、Python の関数の既定値が設定の型の
既定値（CLI・serve・GUI と同じ 1 か所）と合うこと。"""

import inspect
from pathlib import Path

import numpy as np
import pytest

import lensbench as lb

ROOT = Path(__file__).resolve().parents[3]
GLASS = [str(ROOT / "tests" / "glass")]


def system():
    return lb.System.load(str(ROOT / "tests" / "refs" / "A0" / "system.zmx"), glass_dirs=GLASS)


# 手書きの Python の関数 → (登録簿の解析か "optimize"・"zoom", {Python の引数: 設定の鍵})。登録簿の解析のメソッドは
# 定義から作るので、test_analysis.py の test_every_analysis_is_a_method で確かめる
SAME_DEFAULTS = {
    lb.System.optimize: ("optimize", {"reference": "reference", "rings": "rings", "iters": "iters", "jac": "jac",
                                      "qr": "qr", "gtol": "gtol", "active_set": "active_set",
                                      "stopped_as_vignetted": "stopped_as_vignetted", "starts": "starts",
                                      "seed": "seed", "keep": "keep", "spread": "spread", "glass": "glass"}),
    lb.zoom: ("zoom", {"steps": "steps", "merit": "merit", "reference": "reference", "rings": "rings",
                       "iters": "iters", "tol": "tol", "method": "method", "qr": "qr", "gtol": "gtol",
                       "active_set": "active_set", "stopped_as_vignetted": "stopped_as_vignetted"}),
}


@pytest.mark.parametrize("func", list(SAME_DEFAULTS), ids=lambda f: f.__name__)
def test_python_defaults_are_the_definitions(func):
    name, keys = SAME_DEFAULTS[func]
    d = lb.defaults(name)
    sig = inspect.signature(func)
    for arg, key in keys.items():
        assert sig.parameters[arg].default == d[key], f"{func.__name__}({arg}) vs {name}.{key}"


def test_analyses_lists_settings():
    a = {x["name"]: x for x in lb.analyses()}
    for n in ("spot", "psf", "mtf", "rms", "wavefront", "rays", "info"):
        assert n in a
    p = {x["name"]: x for x in a["psf"]["params"]}
    assert p["image"]["default"] == 128 and p["image"]["type"] == "count"
    with pytest.raises(ValueError, match="no analysis"):
        lb.defaults("no-such")


def test_run_by_name_matches_the_method():
    s = system()
    r = s.run("psf", field=1, image=32)
    m = s.psf(1, image=32)
    assert r["sampling"][0]["peak"] == m["sampling"][0]["peak"]
    # 省いた鍵は既定値、知らない鍵は誤り
    assert s.run("spot", field=1)["unit"] == "mm"
    with pytest.raises(Exception, match="unknown field"):
        s.run("spot", ring=3)
    with pytest.raises(ValueError, match="no analysis"):
        s.run("no-such")


def test_coating_curve_by_name():
    # 膜の角度・波長特性（coating-curve）: 膜のない A0 の面 1 はフレネルで、損失がない（R + T = 1）
    s = system()
    r = s.run("coating-curve", surface=1, points=5)
    assert r["surface"] == 1 and r["vs"] == "angle"
    assert r["x"] == pytest.approx([0.0, 22.5, 45.0, 67.5, 90.0])
    for i in range(4):
        assert r["r_s"][i] + r["t_s"][i] == pytest.approx(1.0, abs=1e-12)
        assert r["a_p"][i] == pytest.approx(0.0, abs=1e-12)
    w = s.run("coating-curve", surface="1", vs="wavelength", angle=30.0, points=3)
    assert w["angle"] == 30.0 and len(w["n_out"]) == 3


def test_surface_shape_by_name():
    # 面の形の図・断面・Sag Table: 中心の矢高は 0、クリア半径の外は None、Sag Table の差は矢高 − 球
    s = system()
    m = s.run("surface-map", surface=1, sampling=5)
    assert len(m["values"]) == 5 and m["values"][2][2] == pytest.approx(0.0, abs=1e-15)
    assert np.isnan(m["values"][0, 0])  # クリア半径の外（JSON の null）は NaN
    c = s.run("surface-section", surface=1, data="slope", angle=90.0, sampling=5)
    assert c["values"][2] == pytest.approx(0.0, abs=1e-12) and c["x"][0] == pytest.approx(0.0, abs=1e-12)
    t = s.run("sag-table", surface=1, bfs="min-rms")
    assert len(t["y"]) == 31
    for i in range(31):
        assert t["deviation"][i] == pytest.approx(t["sag"][i] - t["bfs_sag"][i], abs=1e-15)


def test_polarization_analyses_by_name():
    # 偏光の解析: 膜のない A0 の透過率は 0〜1、扇は 2n + 1 点、主光線の位相収差は 0
    s = system()
    t = s.run("transmission", sampling=8)
    assert 0 < t["fields"][0]["total"] < 1 and len(t["fields"][0]["chief_total"][0]) == len(t["fields"][0]["chief_relative"][0])
    f = s.run("transmission-fan", field=1, points=3)
    assert len(f["p"]) == 7 and len(f["fans"]) == len(t["wavelengths"])
    m = s.run("pol-pupil-map", sampling=5)
    assert len(m["px"]) == 13 and 0 < m["transmission"] < 1
    ph = s.run("pol-phase", points=4, jx=1.0, jy=1.0)
    assert ph["sagittal_y"][4] == 0.0
    r = s.run("pol-ray-trace", hy=1.0, py=0.5, jx=1.0, jy=1.0)
    assert r["total"] == pytest.approx(r["surfaces"][-1]["i_after"]) and 0 < r["total"] < 1


def test_encircled_and_line_spread():
    s = system()
    r = s.run("encircled", field=1, method="geometric", points=11)
    c = r["curves"][0]
    assert c["fraction"][0] == 0 and c["fraction"][-1] == pytest.approx(1.0)
    r = s.run("encircled", field=1, image=32, diff_limit=True, shape="square", points=5)
    assert len(r["curves"][0]["diff_limit"]) == 5 and r["shape"] == "square"
    ls = s.run("line-spread", field=1, image=32, points=7)["rows"][0]
    assert len(ls["lsf_x"]) == 7 and ls["esf_y"][3] == pytest.approx(0.5, abs=0.05)
