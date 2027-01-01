"""Draw lensbench figure descriptions with matplotlib.

A figure description is what ``System.run(name, figure=True)["figure"]`` (or serve's ``analyze`` with
``figure: true``) returns: the same figure the GUI, the report and ``lensbench <analysis> --plot`` draw. The format is
described in docs/serve.md ("figure descriptions"). ``lensbench.plot_figure`` is this module's ``plot_figure``.

Only the standard library is needed to import this module; matplotlib is imported when a figure is drawn.
"""

from __future__ import annotations

import math
import textwrap
from typing import Any, Callable, Mapping, Optional, Sequence

__all__ = ["plot_figure", "text"]

# Colours of fields and the index tone (the same order as the report: blue, green, red, ...)
_PALETTE = [
    (0, 0, 255), (0, 160, 0), (220, 0, 0), (230, 170, 0), (200, 0, 200), (0, 170, 190),
    (110, 60, 0), (110, 110, 110), (0, 0, 120), (0, 90, 0), (120, 0, 0), (120, 90, 0),
]
_STROKES = {"solid": "-", "dashed": "--", "dotted": ":"}
_CMAPS = {"viridis": "viridis", "cool_warm": "coolwarm", "gray": "gray"}


def text(t: Any, tr: Optional[Callable[[str], str]] = None) -> str:
    """The string of a figure text ``{"key": ..., "args": [...]}``: ``key`` (translated by ``tr`` if given) with each ``{}``
    filled in order by ``args`` (strings or nested texts). ``None`` gives an empty string"""
    if t is None:
        return ""
    if isinstance(t, str):
        return t
    args = [text(a, tr) for a in t.get("args", [])]
    key = t.get("key", "")
    if key == "{}":
        return args[0] if args else ""
    s = tr(key) if tr else key
    out, rest = [], s
    it = iter(args)
    while True:
        i = rest.find("{}")
        if i < 0:
            break
        out.append(rest[:i])
        out.append(next(it, "{}"))
        rest = rest[i + 2:]
    out.append(rest)
    return "".join(out)


def _rgb(c: Sequence[int]) -> tuple:
    return (c[0] / 255.0, c[1] / 255.0, c[2] / 255.0)


def _wave_rgb(um: float) -> tuple:
    t = min(max((um - 0.45) / (0.68 - 0.45), 0.0), 1.0)
    st = [(30, 80, 220), (20, 150, 60), (215, 150, 0), (215, 30, 30)]
    x = t * 3.0
    i = min(int(math.floor(x)), 2)
    f = x - i
    a, b = st[i], st[i + 1]
    return _rgb([a[k] + (b[k] - a[k]) * f for k in range(3)])


def _color(tone: Optional[Mapping[str, Any]], waves: Sequence[float]) -> tuple:
    if not tone:
        return (0.55, 0.55, 0.55)
    kind, n = tone.get("kind"), tone.get("n", 0)
    if kind == "field":
        return _rgb(_PALETTE[max(n - 1, 0) % len(_PALETTE)])
    if kind == "wave":
        if 1 <= n <= len(waves):
            return _wave_rgb(waves[n - 1])
        return _rgb(_PALETTE[max(n - 1, 0) % len(_PALETTE)])
    if kind == "index":
        return _rgb(_PALETTE[n % len(_PALETTE)])
    if kind == "ink":
        return (0.0, 0.0, 0.0)
    return (0.55, 0.55, 0.55)


def _axis_label(a: Mapping[str, Any], tr) -> str:
    # label already carries the unit (``unit`` is the unit of the GUI cursor)
    return text(a.get("label"), tr) or a.get("unit", "")


def _num(v: Any) -> float:
    return float("nan") if v is None else float(v)


def _image(ax, im: Mapping[str, Any], fig, tr, log: bool):
    import numpy as np

    w, h = im["w"], im["h"]
    x0, x1, y0, y1 = im["extent"]
    if im.get("rgb"):
        a = np.asarray(im["rgb"], dtype=float).reshape(h, w, 3).clip(0.0, 1.0)
        ax.imshow(a, extent=(x0, x1, y0, y1), origin="upper", aspect="auto", interpolation="nearest")
        return
    v = np.asarray([_num(x) for x in im["values"]], dtype=float).reshape(h, w)
    lo, hi = im.get("range", [float(np.nanmin(v)), float(np.nanmax(v))])
    label = text(im.get("value"), tr)
    if log and im.get("log"):
        top = hi if hi > 0 else float(np.nanmax(v))
        with np.errstate(divide="ignore", invalid="ignore"):
            v = np.log10(np.maximum(v / top, 1e-6))
        lo, hi = -6.0, 0.0
        label = f"log10 {label}"
    m = ax.imshow(v, extent=(x0, x1, y0, y1), origin="upper", aspect="auto", interpolation="nearest",
                  cmap=_CMAPS.get(im.get("colors", "viridis"), "viridis"), vmin=lo, vmax=hi)
    fig.colorbar(m, ax=ax, label=label)


def _table(ax, p: Mapping[str, Any], tr):
    ax.axis("off")
    rows = [[text(r["label"], tr), text(r["value"], tr)] for r in p["table"]]
    t = ax.table(cellText=rows, loc="center", cellLoc="left", colWidths=[0.62, 0.38])
    t.auto_set_font_size(False)
    t.set_fontsize(8)
    for (_, c), cell in t.get_celld().items():
        cell.set_edgecolor("0.85")
        if c == 1:
            cell.set_text_props(ha="right")
    if p.get("title"):
        ax.set_title(text(p["title"], tr), fontsize="medium")


def _panel(ax, p: Mapping[str, Any], fig, waves, tr, log: bool):
    if p.get("table"):
        _table(ax, p, tr)
        return
    if p.get("image"):
        _image(ax, p["image"], fig, tr, log)
    for b in p.get("bars", []):
        xs = [q[0] for q in b["bars"]]
        hs = [q[1] for q in b["bars"]]
        ax.bar(xs, hs, width=b.get("width", 0.8), color=_color(b.get("tone"), waves), label=text(b.get("name"), tr))
        if b.get("labels"):
            ax.set_xticks(xs, [text(t, tr) for t in b["labels"]], rotation=90)
    shown = False
    for s in p.get("series", []):
        xs = [_num(q[0]) for q in s["points"]]
        ys = [_num(q[1]) for q in s["points"]]
        # above the frame (zorder 2.5): a line on the edge of the axes stays visible
        kw = {"color": _color(s.get("tone"), waves), "zorder": 3}
        if s.get("legend", True):
            kw["label"] = text(s.get("name"), tr)
            shown = True
        if s.get("dots"):
            ax.plot(xs, ys, linestyle="none", marker="o", markersize=2.5 if len(xs) > 50 else 5, **kw)
        else:
            ax.plot(xs, ys, linestyle=_STROKES.get(s.get("stroke", "solid"), "-"), **kw)
    for r in p.get("rules", []):
        f = ax.axvline if r.get("vertical") else ax.axhline
        f(r["at"], color=_color(r.get("tone"), waves), linestyle=_STROKES.get(r.get("stroke", "solid"), "-"),
          linewidth=0.8)
    for name, a, lim, set_ticks in (
        ("x", p["x"], ax.set_xlim, ax.set_xticks),
        ("y", p["y"], ax.set_ylim, ax.set_yticks),
    ):
        (ax.set_xlabel if name == "x" else ax.set_ylabel)(_axis_label(a, tr))
        if a.get("range"):
            lim(*a["range"])
        elif a.get("include"):
            lo, hi = (ax.get_xlim() if name == "x" else ax.get_ylim())
            lim(min([lo] + a["include"]), max([hi] + a["include"]))
        if a.get("log"):
            # the points are log10 of the values; the ticks show the values
            (ax.xaxis if name == "x" else ax.yaxis).set_major_formatter(lambda v, _: f"{10.0**v:.4g}")
        if a.get("ticks"):
            set_ticks([t["at"] for t in a["ticks"]], [text(t["label"], tr) for t in a["ticks"]])
    if p.get("equal"):
        ax.set_aspect("equal", adjustable="datalim")
    if p.get("title"):
        ax.set_title(text(p["title"], tr), fontsize="medium")
    if p.get("legend", True) and (shown or p.get("bars")):
        ax.legend(fontsize="small")
    ax.grid(True, linewidth=0.3, alpha=0.5)


def _view(f: Mapping[str, Any], v: Mapping[str, Any], tr, log: bool, multi: bool):
    import matplotlib.pyplot as plt
    from matplotlib.lines import Line2D
    from matplotlib.patches import Patch

    panels = v.get("panels", [])
    cols = max(1, min(v.get("columns", 1), len(panels) or 1))
    rows = max(1, math.ceil(len(panels) / cols))
    fig, axes = plt.subplots(rows, cols, figsize=(5.0 * cols, 3.6 * rows), squeeze=False)
    waves = f.get("wavelengths", [])
    for i, ax in enumerate(axes.flat):
        if i < len(panels):
            _panel(ax, panels[i], fig, waves, tr, log)
        else:
            ax.set_visible(False)
    title = text(f.get("title"), tr)
    if multi and v.get("label"):
        title = f"{title}: {text(v['label'], tr)}"
    notes = f.get("notes", []) + f.get("warnings", []) + v.get("notes", [])
    notes = [text(n, tr) for n in notes]
    width = int(12 * 5.0 * cols)
    lines = [title] + [w for n in notes for w in textwrap.wrap(n, width) or [""]]
    fig.suptitle("\n".join(lines), fontsize="medium")
    if v.get("key"):
        handles = []
        for k in v["key"]:
            c = _color(k.get("tone"), waves)
            if k.get("stroke"):
                handles.append(Line2D([], [], color=c, linestyle=_STROKES.get(k["stroke"], "-"),
                                      label=text(k["label"], tr)))
            else:
                handles.append(Patch(color=c, label=text(k["label"], tr)))
        ncol = min(len(handles), 6)
        fig.legend(handles=handles, loc="lower center", ncol=ncol, fontsize="small")
        rows = math.ceil(len(handles) / ncol)
        fig.tight_layout(rect=(0, min((0.15 + 0.25 * rows) / fig.get_figheight(), 0.4), 1, 1))
    else:
        fig.tight_layout()
    return fig


def plot_figure(figure: Mapping[str, Any], view: Optional[int] = None, log: bool = False,
                tr: Optional[Callable[[str], str]] = None):
    """Draw a figure description with matplotlib. ``figure`` is the ``figure`` of ``System.run(name, figure=True)``
    (or the result itself). Each view (the tabs of the GUI) is drawn on its own matplotlib figure: returns the list of
    figures, or only the figure of view ``view`` (from 0) if given. ``log`` shows images that allow it (PSF) in log10.
    ``tr`` translates the English texts (the keys)"""
    if "views" not in figure and isinstance(figure.get("figure"), Mapping):
        figure = figure["figure"]
    if not figure:
        raise ValueError("this analysis has no figure")
    views = figure.get("views", [])
    multi = len(views) > 1
    if view is not None:
        return _view(figure, views[view], tr, log, multi)
    return [_view(figure, v, tr, log, multi) for v in views]


# The type stubs (tools/gen_stubs.py) read the signature from here, as for the functions written in Rust
plot_figure.__text_signature__ = "(figure, view=None, log=False, tr=None)"  # type: ignore[attr-defined]
