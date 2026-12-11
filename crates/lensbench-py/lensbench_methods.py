"""Methods of lensbench.System made from the analysis registry (lensbench.analyses()).

Each analysis of the registry becomes a method with its name's hyphens as underscores (``s.mtf(field=1)`` is
``s.run("mtf", field=1)``). The arguments are the settings of the analysis in the order of its definition, with the
defaults, units and descriptions of the one definition that the CLI, serve and the GUI also use, plus the keyword-only
``threads``, ``figure`` and ``raw`` of ``System.run``. Only the arguments given are passed: the others take the defaults
of the definition. A method that System already has (trace, ghost, image_sim, ...) is kept; ``run(name)`` reaches the
analysis of that name. A setting whose name is a Python keyword takes a trailing underscore (``global_``).

The module is run once when lensbench is imported (embedded in the extension); it is not imported on its own.
"""

from __future__ import annotations

import inspect
import keyword
import warnings

# 設定の型 → 型スタブ・signature の注釈（tools/gen_stubs.py も使う）
ANNOTATIONS = {
    "count": "int",
    "num": "float",
    "nums": "Sequence[float]",
    "flag": "bool",
    "choice": "str",
    "str": "str",
    "path": "str | PathLike[str]",
    "surface": "int | str",
}


def py_name(name: str) -> str:
    """The Python name of a setting or an analysis (hyphens as underscores, keywords with a trailing underscore)."""
    n = name.replace("-", "_")
    return n + "_" if keyword.iskeyword(n) else n


def annotation(p: dict) -> str:
    """The annotation of a setting (None allowed when its default is None)."""
    t = ANNOTATIONS.get(p["type"], "Any")
    if p.get("repeat"):
        t = f"Sequence[{t}]"
    if p["type"] == "choice" and p.get("choices"):
        t = "Literal[" + ", ".join(f'"{c}"' for c in p["choices"]) + "]"
    return t + " | None" if p.get("default") is None else t


def doc(a: dict) -> str:
    """The docstring of the method of analysis a: about, help and one line per setting."""
    lines = [a["about"]]
    if a.get("help"):
        lines += ["", a["help"]]
    if a["params"]:
        lines += ["", "Settings (only the ones given are passed; the others take the defaults of the definition):"]
        for p in a["params"]:
            unit = f" [{p['unit']}]" if p.get("unit") else ""
            lines.append(f"    {py_name(p['name'])}{unit}: {p['doc']}")
    lines += [
        "",
        f'The same as System.run("{a["name"]}", ...): threads is the number of threads, figure=True adds the figure',
        "description, raw=True returns the lists of the CLI's --json instead of NumPy arrays.",
    ]
    return "\n".join(lines)


def signature(a: dict) -> inspect.Signature:
    """The signature of the method of analysis a (self, the settings, then the keyword-only threads, figure and raw)."""
    P = inspect.Parameter
    ps = [P("self", P.POSITIONAL_OR_KEYWORD)]
    for p in a["params"]:
        ps.append(P(py_name(p["name"]), P.POSITIONAL_OR_KEYWORD, default=p.get("default"), annotation=annotation(p)))
    ps += [
        P("threads", P.KEYWORD_ONLY, default=None, annotation="int | None"),
        P("figure", P.KEYWORD_ONLY, default=False, annotation="bool"),
        P("raw", P.KEYWORD_ONLY, default=False, annotation="bool"),
    ]
    return inspect.Signature(ps, return_annotation="dict[str, Any]")


def method(a: dict):
    """The method of analysis a."""
    name = a["name"]
    sig = signature(a)
    keys = {py_name(p["name"]): p["name"] for p in a["params"]}

    def run(self, *args, **kw):
        b = sig.bind(self, *args, **kw)
        opts = {k: b.arguments.pop(k) for k in ("threads", "figure", "raw") if k in b.arguments}
        b.arguments.pop("self")
        settings = {keys[k]: v for k, v in b.arguments.items()}
        return self.run(name, **opts, **settings)

    run.__name__ = py_name(name)
    run.__qualname__ = "System." + run.__name__
    run.__doc__ = doc(a)
    run.__signature__ = sig
    run.__module__ = "lensbench"
    # tools/gen_stubs.py が型スタブを書くときの印（登録簿の解析の名前）
    run.__lensbench_analysis__ = name
    return run


def _analyze(self, name: str, **kw):
    """Deprecated (API 3.0): System.run(name, raw=True, ...), the same lists as before."""
    warnings.warn("System.analyze is deprecated: use System.run (raw=True for lists)", DeprecationWarning, stacklevel=2)
    return self.run(name, raw=True, **kw)


def _analyze_file(path, name: str, **kw):
    """Deprecated (API 3.0): System.run_file(path, name, raw=True, ...), the same lists as before."""
    warnings.warn("System.analyze_file is deprecated: use System.run_file (raw=True for lists)", DeprecationWarning,
                  stacklevel=2)
    from lensbench import System

    return System.run_file(path, name, raw=True, **kw)


def attach(system, analyses) -> list[str]:
    """Add the method of each analysis that system does not have yet, and the deprecated analyze and analyze_file;
    returns the names of the analysis methods added."""
    if not hasattr(system, "analyze"):
        system.analyze = _analyze
        system.analyze_file = staticmethod(_analyze_file)
    added = []
    for a in analyses:
        n = py_name(a["name"])
        if hasattr(system, n):
            continue
        setattr(system, n, method(a))
        added.append(n)
    return added
