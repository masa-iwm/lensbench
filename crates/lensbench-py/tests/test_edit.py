"""Python から系を編集する: 面の挿入・削除・種類・材料、ピックアップ・ソルブ、マルチコンフィグの表。"""

import warnings
from pathlib import Path

import numpy as np
import pytest

import lensbench as lb

ROOT = Path(__file__).resolve().parents[3]
GLASS = [str(ROOT / "tests" / "glass")]
REFS = ROOT / "tests" / "refs"

EMPTY = {
    "glass_catalogs": ["SCHOTT"],
    "wavelengths": [{"um": 0.4861327}, {"um": 0.5875618}, {"um": 0.6562725}],
    "primary": 2,
    "aperture": {"type": "epd", "value": 10},
    "fields": {"type": "angle", "points": [[0, 0], [0, 3]]},
    "blocks": [{"type": "stop"}, {"type": "air", "t": 10}],
}


def empty():
    return lb.System.from_project(EMPTY, glass_dirs=GLASS)


def image_y(s, py=0.5):
    r = s.trace(1, np.array([0.0]), np.array([py]))
    return float(r["y"][1, 0])


def test_build_singlet_and_solve():
    s = empty()
    n0 = s.surface_count
    st = s.stop
    s.insert_surface(st + 1, r=50.0, t=5.0, material="N-BK7", semi=8.0, comment="L1 front")
    s.insert_surface(st + 2, r=-50.0, t=40.0, comment="L1 back")
    assert s.surface_count == n0 + 2
    d = s.surface("L1 front")
    assert d["type"] == "STANDARD" and d["material"] == "N-BK7"
    assert abs(d["n"][1] - 1.5168) < 1e-3
    assert s.surface("L1 back")["n"] == [1.0, 1.0, 1.0]
    # 像面の手前の厚さを近軸の焦点に解く
    back = s.find_surface("L1 back")
    last = s.image - 1
    if last != back:
        s.set_surface(last, t=0.0)
    s.add_solve(back, value=0.0)
    assert s.solves()[0]["surf"] == back and s.solves()[0]["kind"] == "marginal_height"
    assert abs(image_y(s, 0.1)) < 1e-3
    with pytest.raises(ValueError):
        s.set_param(f"{back}.t", 30.0)
    s.remove_solve(back)
    s.set_param(f"{back}.t", 30.0)


def test_pickup_tilt_decenter():
    """面の前・後の傾き偏心（before0〜4・after0〜4）をピックアップの元・先にできる（往き・戻りの展開系）"""
    s = empty()
    st = s.stop
    a, b, c = st + 1, st + 2, st + 3
    s.insert_surface(a, t=5.0)
    s.insert_surface(b, t=5.0)
    s.insert_surface(c, t=40.0)
    s.set_param(f"{a}.dx", 0.01)
    for i in range(5):
        s.add_pickup(b, a, f"before{i}", -1.0)
    assert s.get_param(f"{b}.dx") == -0.01
    t = s.with_params({f"{a}.dx": 0.02, f"{a}.ty": 0.5})
    assert t.get_param(f"{b}.dx") == -0.02 and t.get_param(f"{b}.ty") == -0.5
    assert s.get_param(f"{b}.dx") == -0.01
    # 先はピックアップで決まるので直接は動かせない
    with pytest.raises(ValueError):
        s.set_param(f"{b}.dx", 0.1)
    # 面の後を元の面の前から引く
    s.add_pickup(c, a, "after0", src_what="before0")
    assert {
        "dst": c, "src": a, "what": "after0", "scale": 1.0, "offset": 0.0, "src_what": "before0"
    } in s.pickups()


def test_pickup_and_delete():
    s = empty()
    st = s.stop
    s.insert_surface(st + 1, c=0.02, t=5.0, material="1.5,0")
    s.insert_surface(st + 2, t=40.0)
    s.add_pickup(st + 2, st + 1, "c", scale=-1.0)
    assert s.surface(st + 2)["c"] == -0.02
    s.set_param(f"{st + 1}.c", 0.03)
    assert s.surface(st + 2)["c"] == -0.03
    assert s.pickups() == [
        {"dst": st + 2, "src": st + 1, "what": "c", "scale": -1.0, "offset": 0.0}
    ]
    with warnings.catch_warnings(record=True) as w:
        warnings.simplefilter("always")
        notes = s.delete_surface(st + 1)
    assert len(notes) == 1 and len(w) == 1
    assert s.pickups() == []
    with pytest.raises(ValueError):
        s.delete_surface(s.stop)


def test_type_material_aperture():
    s = empty()
    st = s.stop
    s.insert_surface(st + 1, t=5.0, material="1.5,0")
    s.insert_surface(st + 2, type="COORDBRK", cb=[0.0, 0.5, 0.0, 0.0, 0.0])
    d = s.surface(st + 2)
    assert d["type"] == "COORDBRK" and d["n"] == [1.5, 1.5, 1.5]
    assert d["cb"][1] == 0.5
    s.set_surface_type(st + 2, "standard")
    assert s.surface(st + 2)["n"] == [1.0, 1.0, 1.0]
    s.set_material(st + 2, "MIRROR")
    assert s.surface(st + 2)["mirror"]
    s.set_material(st + 2, "")
    s.set_surface(st + 1, aperture={"type": "circular", "max": 2.0})
    assert s.surface(st + 1)["aperture"] == {
        "type": "circular", "min": 0.0, "max": 2.0, "dx": 0.0, "dy": 0.0
    }
    r = s.trace(1, np.array([0.0, 0.0]), np.array([0.0, 1.0]))
    assert r["ok"][1, 0] and not r["ok"][1, 1]
    s.set_surface(st + 1, aperture=None)
    assert s.surface(st + 1)["aperture"] is None
    with pytest.raises(ValueError):
        s.set_material(st + 1, "NO-SUCH-GLASS")
    # 失敗しても系は元のまま
    assert s.surface(st + 1)["material"] == "1.5,0"


def test_glass_catalog():
    s = empty()
    st = s.stop
    s.insert_surface(st + 1, t=5.0)
    assert s.add_glass_catalogs(["NOPE"], dirs=GLASS) == ["NOPE"]
    s.set_material(st + 1, "N-BK7")
    # 材料の屈折率を名前で引く: 面に置いた材料の n と同じ。波長を与えればその波長で
    assert s.material_index("N-BK7") == s.surface(st + 1)["n"]
    n = s.material_index("N-BK7", [0.5875618])
    assert n[0] == pytest.approx(1.5168, abs=1e-5)
    assert s.material_index("1.6,40", [0.5875618])[0] == pytest.approx(1.6, abs=1e-5)
    assert s.material_index("AIR") == [1.0] * len(s.wavelengths)
    with pytest.raises(ValueError, match="no glass"):
        s.material_index("NO-SUCH-GLASS")


def test_make_thermal():
    s = lb.System.load(str(REFS / "A0" / "system.zmx"), glass_dirs=GLASS)
    t, warns = s.make_thermal([-20.0, 60.0], [1.0, 0.5])
    assert t.config_count == 3 and s.config_count == 1
    rows = dict(t.configs())
    assert rows["temp"] == [20.0, -20.0, 60.0] and rows["pres"] == [1.0, 1.0, 0.5]
    # N-SK16 の厚さは TCE 6.3e-6 で伸び縮みする（OpticStudio の Make Thermal と同じ）
    assert rows["1.t"][1] == pytest.approx(3.5 * (1 - 40 * 6.3e-6), rel=1e-12)
    assert any("solve" in w for w in warns)
    with pytest.raises(Exception):
        s.make_thermal([20.0], [1.0, 1.0])


def test_configs_and_original_unchanged():
    s = lb.System.load(str(REFS / "A0" / "system.zmx"), glass_dirs=GLASS)
    base = s.trace(2, np.array([0.0]), np.array([0.7]))
    t = s.with_params({})
    j = t.image - 1
    th = t.get_param(f"{j}.t")
    t.set_config_count(2)
    t.set_config_row(f"{j}.t", [th, th + 1.0])
    assert t.config_count == 2 and t.configs() == [(f"{j}.t", [th, th + 1.0])]
    c2 = t.config(2)
    assert c2.active_config == 2 and c2.get_param(f"{j}.t") == th + 1.0
    t.set_config(2)
    assert t.get_param(f"{j}.t") == th + 1.0
    t.set_config(1)
    r = t.trace(2, np.array([0.0]), np.array([0.7]))
    assert np.array_equal(r["x"], base["x"]) and np.array_equal(r["y"], base["y"])
    # 前に面を入れると表の面番号が付け替わる
    t.insert_surface(1, t=0.0)
    assert t.configs() == [(f"{j + 1}.t", [th, th + 1.0])]
    # 元の系は変わらない
    assert s.config_count == 1 and s.surface_count + 1 == t.surface_count
    t.set_config_count(1)
    assert t.configs() == []


def test_config_material_and_coating_rows():
    s = lb.System.load(str(REFS / "A0" / "system.zmx"), glass_dirs=GLASS)
    j = next(i for i in range(1, s.image) if s.surface(i)["material"])
    m = s.surface(j)["material"]
    s.set_config_count(3)
    s.set_config_names(f"{j}.material", [m, "N-BK7", m])
    s.set_config_names(f"{j}.coating", ["", "AR", "AR"])
    assert s.config_names(f"{j}.material") == [m, "N-BK7", m]
    assert s.config_names(f"{j}.coating") == ["", "AR", "AR"]
    # configs() は名前の番号
    assert dict(s.configs())[f"{j}.coating"] == [0.0, 1.0, 1.0]
    assert s.config(2).surface(j)["material"] == "N-BK7"
    with pytest.raises(ValueError):
        s.set_config_names(f"{j}.t", ["1", "2", "3"])
    with pytest.raises(ValueError):
        s.config_names(f"{j}.t")


def test_curvature_solve():
    s = empty()
    st = s.stop
    s.insert_surface(st + 1, c=0.02, t=5.0, material="1.5,0")
    s.insert_surface(st + 2, t=40.0)
    s.add_solve(st + 2, kind="concentric_surface", other=st + 1)
    assert abs(s.surface(st + 2)["c"] + 0.2) < 1e-12
    q = s.solves()[0]
    assert (q["what"], q["kind"], q["other"]) == ("c", "concentric_surface", st + 1)
    with pytest.raises(ValueError):
        s.set_surface(st + 2, c=0.1)
    s.insert_surface(1, t=0.0)
    assert s.solves()[0]["other"] == st + 2
    s.remove_solve(st + 3, what="c")
    assert s.solves() == []
    with pytest.raises(ValueError):
        s.add_solve(st + 2, kind="nope")


def test_a_system_of_another_configuration_reads_its_own_coatings(tmp_path):
    """膜を読んだ後に別の構成の系を作ると、その構成の膜を読む（前は元の系の膜をそのまま使い、膜が無いと言った）"""
    f = tmp_path / "COATING.DAT"
    f.write_text("MATE M1\n0.4 1.38 0\n0.7 1.38 0\nCOAT AR1\nM1 0.25 0\nCOAT AR2\nM1 0.5 0\n")
    s = lb.System.load(str(REFS / "A0" / "system.zmx"), glass_dirs=GLASS, coating_file=str(f))
    s.set_surface(1, coating="AR1")
    s.set_config_count(2)
    s.set_config_names("1.coating", ["AR1", "AR2"])
    first = s.transmission()["fields"][0]["total"]
    second = s.config(2).transmission()["fields"][0]["total"]
    assert first != second
