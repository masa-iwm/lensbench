"""光源から波長と重み（解析 source-waves）: Python の run_file・CLI・serve（GUI の「光源から」の waves_from_source）が同じ値を返す。"""

import json
import os
import subprocess
import sys
from pathlib import Path

import pytest

import lensbench as lb

ROOT = Path(__file__).resolve().parents[3]
LBD = str(ROOT / "examples" / "lenses" / "LBD")

# カタログの光源（SLD-840）→ 理想レンズ → カタログのカメラ
PROJECT = {
    "wavelengths": [{"um": 0.6328}],
    "aperture": {"type": "na", "value": 0.05},
    "fields": {"type": "object_height", "points": [[0, 0]]},
    "object_distance": 50,
    "sources": [{"id": "sld", "catalog": {"vendor": "LB", "part": "SLD-840"}, "power_w": 0.01}],
    "blocks": [
        {"type": "stop", "semi": 10},
        {"type": "air", "t": 5},
        {"type": "surfaces", "id": "L", "surfaces": [{"action": {"paraxial": {"f": 25}}}]},
        {"type": "air", "t": 50},
        {"type": "camera", "id": "cam", "sensor": {"catalog": {"vendor": "LB", "part": "CAM-5M-GE"}, "mode": "8bit"}},
    ],
}

KEYS = ["wavelengths", "primary", "source", "detector"]


def exe():
    p = os.environ.get("LENSBENCH_CLI")
    if p:
        return p
    p = ROOT / "target" / "release" / ("lensbench.exe" if sys.platform == "win32" else "lensbench")
    if not p.exists():
        pytest.skip("CLI がない（cargo build --release -p lensbench-cli）")
    return str(p)


@pytest.fixture
def project(tmp_path):
    f = tmp_path / "p.json"
    f.write_text(json.dumps(PROJECT), encoding="utf-8")
    return str(f)


def test_run_file(project):
    def run(**kw):
        return lb.System.run_file(project, "source-waves", lens_catalogs=[LBD], raw=True, **kw)

    r = run(count=5)
    assert (r["source"], r["detector"]) == ("sld", "cam")
    assert len(r["wavelengths"]) == 5
    # 重みの最大は 1 で、その波長が主波長
    w = [x.get("weight", 1.0) for x in r["wavelengths"]]
    assert max(w) == 1.0 and w.index(1.0) + 1 == r["primary"]
    # QE を掛けなければ検出器を使わない
    p = run(count=3, qe=False)
    assert p["detector"] is None and len(p["wavelengths"]) == 3
    with pytest.raises(lb.InvalidError, match="1 to 24"):
        run(count=0)
    with pytest.raises(lb.InvalidError, match="no beam x"):
        run(beam="x")


def test_python_cli_and_serve_agree(project):
    py = lb.System.run_file(project, "source-waves", lens_catalogs=[LBD], count=5, raw=True)
    out = subprocess.run(
        [exe(), "source-waves", project, "--lens-catalog", LBD, "--count", "5", "--json"],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    cli = json.loads(out)
    assert [py[k] for k in KEYS] == [cli[k] for k in KEYS]
    import lensbench_client

    with lensbench_client.Client.spawn(project, exe=exe(), lens_catalogs=[LBD]) as c:
        gui, _ = c.call("waves_from_source", {"count": 5})
    assert [py[k] for k in KEYS] == [gui[k] for k in KEYS]
