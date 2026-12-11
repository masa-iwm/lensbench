"""系ファイル: 保存・読込・hash・pickle。"""

import json
import pickle
from pathlib import Path

import numpy as np

import lensbench as lb

ROOT = Path(__file__).resolve().parents[3]
GLASS = [str(ROOT / "tests" / "glass")]
REFS = ROOT / "tests" / "refs"


def rays(s):
    px = np.linspace(-0.9, 0.9, 7)
    r = s.trace(2, px, px[::-1])
    return np.concatenate([r[k].ravel() for k in ("x", "y", "z", "l", "m", "n", "opl")])


def test_save_load_edited(tmp_path):
    s = lb.System.load(str(REFS / "A0" / "system.zmx"), glass_dirs=GLASS)
    h0 = s.hash
    assert h0.startswith("sha256:")
    s.set_param("2.dn", 1e-4)
    s.insert_surface(1, t=0.0, comment="dummy")
    j = s.image - 1
    s.set_config_count(2)
    t = s.get_param(f"{j}.t")
    s.set_config_row(f"{j}.t", [t, t + 0.5])
    assert s.hash != h0
    p = tmp_path / "a0.json"
    s.save(str(p))
    d = json.loads(p.read_text(encoding="utf-8"))
    assert d["format"] == "lensbench-system" and d["hash"] == s.hash
    # 版 3: ガラスは名前とカタログの hash だけ、求めた屈折率は書かない
    assert d["format_version"] == 3 and "glasses" not in d["system"]
    assert all(c["hash"].startswith("sha256:") for c in d["system"]["glass_catalogs"])
    assert all("n" not in r for r in d["system"]["surfaces"])
    assert d["lensbench"] == lb.__version__
    r = lb.System.load(str(p))
    assert r.hash == s.hash
    assert np.array_equal(rays(r), rays(s), equal_nan=True)
    assert np.array_equal(rays(r.config(2)), rays(s.config(2)), equal_nan=True)
    assert r.surface("dummy")["t"] == 0.0
    # 文字列でも
    q = lb.System.from_json(s.to_json())
    assert q.hash == s.hash


def test_pickle_is_system_file():
    s = lb.System.load(str(REFS / "B0" / "system.zmx"), glass_dirs=GLASS)
    s.set_param("3.t", s.get_param("3.t") + 0.1)
    b = pickle.dumps(s)
    assert b"lensbench-system" in b
    r = pickle.loads(b)
    assert r.hash == s.hash
    assert np.array_equal(rays(r), rays(s), equal_nan=True)


def _coat_project(tmp_path, tables):
    """面 1 に膜 MEAS（膜ファイルに無い）を付けた単レンズのプロジェクトと、位相のある実測表"""
    import math

    (tmp_path / "coat").mkdir(exist_ok=True)
    t = "LBCT 1\nKEY MEAS|AIR|N-BK7\nWAVE 0.55\n"
    for a in range(81):
        ps, pp = 0.3 + 0.002 * a, -0.4 + 0.004 * a
        m, n = 0.97, 0.96 - 0.0005 * a
        t += f"{float(a)} {m * math.cos(ps)} {m * math.sin(ps)} {n * math.cos(pp)} {n * math.sin(pp)}\n"
    (tmp_path / "coat" / "meas.lbct").write_text(t, encoding="utf-8")
    p = {
        "format": "lensbench-project",
        "format_version": 2,
        "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0], [0, 5]]},
        "coating_tables": tables,
        "blocks": [
            {"type": "stop", "semi": 2},
            {"type": "air", "t": 5},
            {"type": "lens", "id": "L", "source": {"surfaces": [
                {"radius": 50.0, "semi": 5.0, "t": 4.0, "medium": "N-BK7", "coating": "MEAS"},
                {"radius": -50.0, "semi": 5.0},
            ]}},
            {"type": "air", "t": 40},
        ],
    }
    f = tmp_path / ("with.json" if tables else "without.json")
    f.write_text(json.dumps(p), encoding="utf-8")
    return f


def _same_surfaces(a, b):
    assert len(a) == len(b)
    for x, y in zip(a, b):
        assert x.keys() == y.keys()
        for k in x:
            u, v = np.asarray(x[k]), np.asarray(y[k])
            assert np.array_equal(u, v, equal_nan=u.dtype.kind in "fc"), k


def test_project_coating_tables(tmp_path, monkeypatch):
    """プロジェクトの coating_tables は開くだけで使い、coatings= で渡したのと同じ。保存・pickle にも残る"""
    monkeypatch.delenv("LENSBENCH_COATINGS", raising=False)
    w = lb.System.load(str(_coat_project(tmp_path, ["coat/meas.lbct"])), glass_dirs=GLASS)
    o = lb.System.load(
        str(_coat_project(tmp_path, [])),
        glass_dirs=GLASS,
        coatings=[str(tmp_path / "coat" / "meas.lbct")],
    )
    a = w.pol_ray_trace(py=0.7)["surfaces"]
    _same_surfaces(a, o.pol_ray_trace(py=0.7)["surfaces"])
    t = a[1]["ray_t"]
    assert t[0][1] > 0.28 and t[1][1] < -0.35
    # 系ファイルの coating_tables に残り、読み直しても pickle しても同じ
    f = tmp_path / "sys.json"
    w.save(str(f))
    d = json.loads(f.read_text(encoding="utf-8"))
    # 書く先のフォルダからの相対パス
    assert d["system"]["coating_tables"] == ["coat/meas.lbct"]
    assert "coatings" not in d
    _same_surfaces(lb.System.load(str(f), glass_dirs=GLASS).pol_ray_trace(py=0.7)["surfaces"], a)
    _same_surfaces(pickle.loads(pickle.dumps(w)).pol_ray_trace(py=0.7)["surfaces"], a)
