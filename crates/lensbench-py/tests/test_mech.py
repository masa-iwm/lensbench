"""機構部品のケラレ: System.mech_check は CLI の mech-check と同じ値を返す。"""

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
P19 = ROOT / "examples" / "projects" / "P19_tube_cage.json"


def cli():
    p = os.environ.get("LENSBENCH_CLI")
    if p:
        return p
    exe = "lensbench.exe" if sys.platform == "win32" else "lensbench"
    p = ROOT / "target" / "release" / exe
    return p if p.exists() else None


def test_p19_matches_cli():
    s = lb.System.load(str(P19), glass_dirs=GLASS)
    r = s.mech_check(raw=True)
    assert r["pupil_rays"] > 300
    assert [p["name"] for p in r["parts"]] == ["tube", "cage"]
    assert len(r["results"]) == 3
    # 軸上は切れない。各行で、最初に切った部品 + 開口 + 止まった + 通過 = 100 %
    assert r["results"][0]["passed_pct"] == 100.0
    for row in r["results"]:
        first = sum(p["first_pct"] for p in row["parts"])
        assert abs(first + row["optical_pct"] + row["failed_pct"] + row["passed_pct"] - 100.0) < 1e-9
    assert r["results"][2]["parts"][0]["first_pct"] > 0.0
    # 瞳の点ごとの結果: 0 = 通る、-1 = 開口、-2 = 止まる、k = 部品 k が最初に切った
    assert len(r["pupil"]["px"]) == len(r["pupil"]["py"]) == r["pupil_rays"]
    for row in r["results"]:
        st = row["state"]
        assert len(st) == r["pupil_rays"]
        assert abs(100.0 * st.count(0) / len(st) - row["passed_pct"]) < 1e-9
        for k, p in enumerate(row["parts"]):
            assert abs(100.0 * st.count(k + 1) / len(st) - p["first_pct"]) < 1e-9
    assert all(q >= 1 for q in r["results"][2]["state"])
    # 配置の確認: チューブはレンズを保持径に収める
    assert r["fit"] == []
    assert r["mech_clip"] is True
    # 視野・波長・光線の数の指定
    one = s.mech_check(fields=[3], waves=[1], rays=100)
    assert len(one["results"]) == 1 and one["results"][0]["field"] == 3
    exe = cli()
    if exe is None:
        pytest.skip("CLI がない（cargo build --release -p lensbench-cli）")
    out = subprocess.run(
        [str(exe), "mech-check", str(P19), "--glass-dir", GLASS[0], "--json"],
        check=True, capture_output=True, text=True,
    ).stdout
    assert json.loads(out) == r


def test_errors():
    s = lb.System.load(str(P19), glass_dirs=GLASS)
    with pytest.raises(ValueError):
        s.mech_check(fields=[4])
    with pytest.raises(ValueError):
        s.mech_check(waves=[2])
    with pytest.raises(ValueError):
        s.mech_check(rays=0)
    plain = json.loads(P19.read_text())
    plain.pop("mechanics")
    t = lb.System.from_project(plain, base=str(P19.parent), glass_dirs=GLASS)
    with pytest.raises(ValueError):
        t.mech_check()


def test_fit():
    # 内径 20 の筒にレンズ（半径 12.7）: 前後の面の縁が壁に当たる
    p = json.loads(P19.read_text())
    p["mechanics"] = [{"name": "narrow", "mech": {"bores": [{"z0": 0, "z1": 40, "diameter": 20}], "outer_diameter": 30},
                       "on": {"block": "stop"}}]
    s = lb.System.from_project(p, base=str(P19.parent), glass_dirs=GLASS)
    fit = s.mech_check(rays=20)["fit"]
    # 行（数・文字列だけの dict の並び）は鍵ごとの列になる
    assert fit["kind"] == ["collision", "collision"] and fit["part"] == ["narrow", "narrow"]
    assert all(fit["error"]) and np.allclose(fit["value"], 2.7, atol=1e-9)
