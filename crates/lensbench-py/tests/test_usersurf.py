"""Python の関数の利用者定義の面（register_surface、種類 USER）: 位相板は同じ位相の Binary 2 の面と、波長板は Jones の面・
解析の式と、格子の補間の誤差の範囲で合う。結果はスレッド数によらない。"""

import json
from pathlib import Path

import numpy as np
import pytest

import lensbench as lb

ROOT = Path(__file__).resolve().parents[3]
GLASS = [str(ROOT / "tests" / "glass")]
B2 = str(ROOT / "tests" / "surftypes" / "B2" / "system.zmx")

# B2 の回折面の位相 Σ A_i (r / norm)^(2i) [rad]（1 次）
COEF, NORM = [-120.0, 5.0, -0.8], 6.0


def flat_system(action):
    """無限遠の物体、絞り（平面）、空気 2 mm の後に action の平面、空気 40 mm で像面"""
    s = lb.System.load(B2, glass_dirs=GLASS)
    j = json.loads(s.to_json())
    j.pop("hash", None)
    S = j["system"]["surfaces"]
    S[1] = {"semi": "auto", "stop": True, "t": 2.0}
    S[2] = {"action": action, "semi": "auto", "t": 40.0}
    return lb.System.from_json(json.dumps(j), glass_dirs=GLASS)


def binary2():
    s = lb.System.load(B2, glass_dirs=GLASS)
    return flat_system(json.loads(s.to_json())["system"]["surfaces"][2]["action"])


def user(model, **config):
    return flat_system({"user": {"model": model, "config": config}})


@pytest.fixture
def b2_plate():
    lam = lb.System.load(B2, glass_dirs=GLASS).wavelengths[1] * 1e-3

    def plate(config, x, y):
        """the phase of the B2 surface at its primary wavelength"""
        r2 = (x * x + y * y) / NORM**2
        k = lam / (2 * np.pi)
        phi = sum(a * r2 ** (i + 1) for i, a in enumerate(COEF))
        d = sum(a * (i + 1) * r2**i for i, a in enumerate(COEF)) * 2 / NORM**2
        return {"opd": k * phi, "opd_x": k * d * x, "opd_y": k * d * y}

    lb.register_surface("py_b2", plate)
    yield
    assert lb.unregister_surface("py_b2")


def test_phase_plate_matches_binary2(b2_plate):
    a, u = binary2(), user("py_b2", radius=5.0, grid=129)
    # 近軸の焦点距離は頂点の位相の 2 階から
    assert u.system_data()["effl"] == pytest.approx(a.system_data()["effl"], rel=1e-8)
    px, py = np.array([0.0, 0.5, -0.7, 0.9]), np.array([0.0, 0.3, 0.6, -0.2])
    for f in (1, 2, 3):
        ra, ru = a.trace(f, px, py, waves=[2]), u.trace(f, px, py, waves=[2])
        for k in ("x", "y", "l", "m"):
            assert np.allclose(ra[k], ru[k], atol=1e-8), (f, k)
        # 位相は OPD に足す光路長（Binary 2 は opl、利用者定義の面は lens_opd に入る）
        assert np.allclose(ra["opl"] + ra["lens_opd"], ru["opl"] + ru["lens_opd"], atol=1e-9)
    # 波面の解析（結果の行は列の dict）
    wa, wu = a.wavefront(field=2, wave=2)["wavefront"], u.wavefront(field=2, wave=2)["wavefront"]
    assert wu["rms"][0] == pytest.approx(wa["rms"][0], abs=1e-6)
    assert wu["pv"][0] == pytest.approx(wa["pv"][0], abs=1e-5)


def test_after_a_mirror(b2_plate):
    # 鏡の後に置くと core が面を z について裏返す（位相と Jones は面内の量なので同じ）。Binary 2 と同じ光線
    def project(action):
        blocks = [{"type": "stop", "semi": 5}, {"type": "air", "t": 20}, {"type": "mirror"}, {"type": "air", "t": 10},
                  {"type": "surfaces", "surfaces": [{"row": {"t": 30, "action": action}}]}]
        return lb.System.from_project({"wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 8},
                                       "fields": {"type": "angle", "points": [[0, 0], [0, 1]]}, "blocks": blocks})

    b2 = json.loads(lb.System.load(B2, glass_dirs=GLASS).to_json())["system"]["surfaces"][2]["action"]
    a = project(b2)
    u = project({"user": {"model": "py_b2", "config": {"radius": 5.0, "grid": 129}}})
    px, py = np.array([0.0, 0.5, -0.4]), np.array([0.3, -0.2, 0.6])
    ra, ru = a.trace(2, px, py), u.trace(2, px, py)
    for k in ("x", "y", "l", "m"):
        assert np.allclose(ra[k], ru[k], atol=1e-8), k
    assert np.allclose(ra["opl"] + ra["lens_opd"], ru["opl"] + ru["lens_opd"], atol=1e-9)


def test_threads_do_not_change_the_result(b2_plate):
    u = user("py_b2", radius=5.0, grid=65)
    px = np.linspace(-0.9, 0.9, 41)
    py = px[::-1].copy()
    a, b = u.trace(2, px, py, threads=1), u.trace(2, px, py, threads=4)
    for k in ("x", "y", "l", "m", "lens_opd"):
        assert np.array_equal(a[k], b[k], equal_nan=True), k


def test_vortex_bends_by_the_phase_gradient():
    # 渦の位相 W = m λ θ / 2π: 光線は ∇W = m λ / 2π · (−y, x) / r² だけ面内に曲がる（中心は格子に入れない: 偶数の点）
    lam, m = 0.55e-3, 4

    def vortex(config, x, y):
        k = config["m"] * lam / (2 * np.pi)
        r2 = x * x + y * y
        return {"opd": k * np.arctan2(y, x), "opd_x": -k * y / r2, "opd_y": k * x / r2}

    lb.register_surface("py_vortex", vortex, params={"m": 1.0})
    try:
        u = user("py_vortex", m=float(m), radius=5.0, grid=256)
        px, py = np.array([0.5, -0.3, 0.0, 0.8]), np.array([0.2, 0.6, -0.7, 0.0])
        r = u.trace(1, px, py, waves=[2], record=[2])
        x, y = r["rec_x"][0, 0], r["rec_y"][0, 0]
        k = m * lam / (2 * np.pi)
        r2 = x * x + y * y
        assert np.allclose(r["l"][0], -k * y / r2, rtol=1e-4, atol=1e-9)
        assert np.allclose(r["m"][0], k * x / r2, rtol=1e-4, atol=1e-9)
    finally:
        lb.unregister_surface("py_vortex")


def test_waveplates():
    # 一様な λ/4（軸 30°）は同じ行列の Jones の面とビットまで近く、軸が場所で変わる λ/2（軸 = 方位角 / 2）は
    # 当たった点の行列 [[cos θ, sin θ], [sin θ, −cos θ]] と双 1 次の補間の誤差で合う
    a = np.radians(30.0)
    c, s = np.cos(a), np.sin(a)
    qwp = np.array([[c * c + 1j * s * s, (1 - 1j) * c * s], [(1 - 1j) * c * s, s * s + 1j * c * c]])

    def uniform(config, x, y):
        return {"jones": qwp}

    def radial(config, x, y):
        th = np.arctan2(y, x)
        j = np.empty((len(x), 2, 2), complex)
        j[:, 0, 0], j[:, 0, 1], j[:, 1, 0], j[:, 1, 1] = np.cos(th), np.sin(th), np.sin(th), -np.cos(th)
        return {"jones": j}

    lb.register_surface("py_qwp", uniform)
    lb.register_surface("py_radial", radial)
    try:
        px, py = np.array([0.0, 0.5, -0.7, 0.3]), np.array([0.0, 0.3, 0.6, -0.9])
        u = user("py_qwp", radius=5.0, grid=9)
        ju = u.trace(1, px, py, pol=True)["jones"]
        flat = [v for z in qwp.ravel() for v in (z.real, z.imag)]
        jm = flat_system({"jones": {"matrix": flat}}).trace(1, px, py, pol=True)["jones"]
        assert np.allclose(ju, jm, atol=1e-14)
        v = user("py_radial", radius=5.0, grid=256)
        r = v.trace(1, px[1:], py[1:], waves=[2], pol=True, record=[2])
        th = np.arctan2(r["rec_y"][0, 0], r["rec_x"][0, 0])
        want = np.stack([np.stack([np.cos(th), np.sin(th)], -1), np.stack([np.sin(th), -np.cos(th)], -1)], -2)
        assert np.allclose(r["jones"], want, atol=1e-3)
        # 位相は 0（光線は曲がらない）
        assert np.allclose(r["l"][0], 0.0, atol=1e-15) and np.allclose(r["m"][0], 0.0, atol=1e-15)
    finally:
        lb.unregister_surface("py_qwp")
        lb.unregister_surface("py_radial")


def test_errors(b2_plate):
    with pytest.raises(ValueError):
        lb.register_surface("py_bad", lambda c, x, y: {}, params={"radius": 1.0})
    with pytest.raises(TypeError):
        lb.register_surface("py_bad", 3)
    lb.register_surface("py_half", lambda c, x, y: {"opd": 0.0 * x})
    try:
        with pytest.raises(ValueError, match="opd_x"):
            user("py_half")
    finally:
        lb.unregister_surface("py_half")
    with pytest.raises(ValueError, match="grid"):
        user("py_b2", grid=3.0)
