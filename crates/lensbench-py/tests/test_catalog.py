"""カタログの検索（catalog_search）とカメラの品のセンサ（camera_sensor）"""

from pathlib import Path

import lensbench as lb
import pytest

LBD = Path(__file__).resolve().parents[3] / "examples" / "lenses" / "LBD"


def test_catalog_search_by_kind_and_qe():
    rows = lb.catalog_search([LBD], kinds=["camera"], specs=["qe@633>0.5"])
    parts = sorted(r["part"] for r in rows)
    assert parts == ["CAM-5M-GE", "CAM-5M-U3"]
    assert all(r["category"] == "camera" for r in rows)
    src = lb.catalog_search([LBD], kinds=["source"], specs=["wavelength_nm>800"])
    assert [r["part"] for r in src] == ["SLD-840"]
    with pytest.raises(ValueError):
        lb.catalog_search([LBD], kinds=["nothing"])


def test_camera_sensor_of_a_mode():
    r = lb.camera_sensor(LBD / "devices.json", "CAM-5M-GE", mode="8bit")
    s = r["sensor"]
    assert (s["bits"], s["full_well"], s["pixels"]) == (8, 10200.0, [2448, 2048])
    assert r["notes"] == []
    g = lb.camera_sensor(LBD / "devices.json", "CAM-5C-GE", channel="g")
    assert any("graph" in n for n in g["notes"])
    # 色を選ばなければ色の格子のまま（色ごとの QE）
    a = lb.camera_sensor(LBD / "devices.json", "CAM-5C-GE")["sensor"]
    assert a["filter"]["bayer"] == "RGGB" and set(a["qe"]) == {"r", "g", "b"}
    with pytest.raises(ValueError):
        lb.camera_sensor(LBD / "devices.json", "CAM-5C-GE", channel="x")
