"""図の記述を Python で受ける（analyze(..., figure=True)）と、lensbench.plot_figure で matplotlib に描く。"""

from pathlib import Path

import pytest

import lensbench as lb

ROOT = Path(__file__).resolve().parents[3]
GLASS = [str(ROOT / "tests" / "glass")]
ZMX = str(ROOT / "tests" / "refs" / "A0" / "system.zmx")


def system():
    return lb.System.load(ZMX, glass_dirs=GLASS)


def test_figure_is_added_only_when_asked():
    s = system()
    assert "figure" not in s.analyze("mtf", field=1)
    f = s.analyze("mtf", field=1, figure=True)["figure"]
    assert f["title"]["key"]
    assert f["views"] and f["views"][0]["panels"][0]["series"]
    # 解析の結果そのものは同じ
    assert s.analyze("mtf", field=1, figure=True)["mtf"] == s.analyze("mtf", field=1)["mtf"]


def test_figure_params_are_added():
    # 波面の図は格子（map）が要る。与えなければ足す
    r = system().analyze("wavefront", field=1, figure=True)
    p = r["figure"]["views"][0]["panels"][0]
    assert p["image"]["w"] > 1 and len(p["image"]["values"]) == p["image"]["w"] * p["image"]["h"]


def test_analysis_without_figure_gives_none():
    assert system().analyze("info", figure=True)["figure"] is None


def test_analyze_file_figure():
    r = lb.System.analyze_file(ZMX, "seidel", glass_dirs=GLASS, figure=True)
    assert r["figure"]["views"][0]["panels"][0]["bars"]


def test_text_fills_args():
    import lensbench_plot

    t = {"key": "Field {} ({})", "args": ["1", {"key": "{} mm", "args": ["2"]}]}
    assert lensbench_plot.text(t) == "Field 1 (2 mm)"
    assert lensbench_plot.text(t, tr=lambda k: k.replace("Field", "視野")) == "視野 1 (2 mm)"
    assert lensbench_plot.text({"key": "{}", "args": ["x"]}) == "x"


def test_axis_label_has_the_unit_once():
    import lensbench_plot

    # label carries the unit; unit is for the GUI cursor
    assert lensbench_plot._axis_label({"label": {"key": "Position [mm]"}, "unit": "mm"}, None) == "Position [mm]"
    assert lensbench_plot._axis_label({"label": None, "unit": "mm"}, None) == "mm"


@pytest.mark.parametrize("cmd", ["mtf", "wavefront", "psf", "seidel", "zernike", "system-summary", "spot"])
def test_plot_figure(cmd):
    mpl = pytest.importorskip("matplotlib")
    mpl.use("Agg")
    r = system().analyze(cmd, field=1, figure=True) if cmd not in ("seidel", "system-summary") else system().analyze(cmd, figure=True)
    figs = lb.plot_figure(r)
    assert len(figs) == len(r["figure"]["views"])
    one = lb.plot_figure(r["figure"], view=0, log=True)
    assert one.axes
    import matplotlib.pyplot as plt

    plt.close("all")
