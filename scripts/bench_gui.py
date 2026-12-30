#!/usr/bin/env python3
"""2 つの版の GUI（起動・1 フレーム・値を変えてから結果まで）の速さを、同じマシンで交互に測って比べる
（.github/workflows/bench.yml の suite gui から使う。CLI の比べは bench_cli.py）。

    python3 scripts/bench_gui.py --base base/lensbench-gui --head head/lensbench-gui \
        --root . --rounds 3 --out gui.json

各ラウンドで系ごとに base → head（奇数ラウンドは head → base）の順に 1 回ずつ `lensbench-gui --perf OUT 系` を起こし、
書かれた JSON の値のラウンドの中央値（値を変えてから結果までと変えた後の画面を組むは全部の回の平均）で比（head ÷ base、1 より小さいと head が速い）を出す。

- 最初のフレーム・落ち着くまで: 起動から最初の図まで、開いた系の解析が出そろうまで
- 画面を組む: 何もしない 1 フレームの画面を組む時間（描画は入らない。面数に比例して重くなっていないかを見る）
- 1 フレーム: フレームの始まりから次の始まりまで（描画を含む。GPU の無いランナーではソフトウェア描画の時間が大半）
- 値を変えてから結果まで（平均）: レンズデータの欄の編集と同じ道で面の値を 1 つ変えてから、開いている解析が出そろうまで。
  1 回に 20 回変え、全部の回の平均（小さい系では 3 フレームか 4 フレームかの 2 つの山になり、中央値は跳ぶため）。
  フレームの数の平均も並べる
- 変えた後の画面を組む（1 回の合計の平均）: 値を変えてから結果が出そろうまでの、画面を組む時間の編集 1 回ごとの合計の平均
  （解析の結果を受け取るたびに作り直す見え方が、面数に比例して重くなっていないかを見る。フレームの中央値で比べると、
  結果が 1 フレーム早く出そろったときに軽い最後のフレームが無くなり、速くなったのに重く見える）。
  JSON に `edit.settled_ui_ms` の無い古い版は「測れない」と書く
- 同 95 %（フレームごと）: 同じ間のフレームの画面を組む時間の 95 % 点（最も重いフレームを見る）

- 図を引く間に図が追うまで（平均）・更新されたカード: レイアウトの図の要素を 4 秒引いて動かす間の、値を変えてからその値の図を
  描き終えるまでの平均と、1 秒あたりに更新された解析のカードの数（多いほどよく追う）。JSON に `pull` の無い古い版は「測れない」と書く

系は 9 面（tests/refs/A0）と、scripts/bench_systems.py が作る 249 面・489 面（板を並べた系。面の多い測定系の代わり）と、
ブロックと状態のプロジェクト 249 面（組合せの編集の道を通る）。
小さい系だけでは、面数に比例する画面の重さが見えない。
画面の無い Linux では xvfb-run で包む（無ければそのまま起こす）。`--perf` の無い古い版は「測れない」と書く。
"""
import argparse
import json
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

GLASS = ["--glass-dir", "tests/glass"]
# 名前、系（{p80}・{p160}・{b16} は作業用のフォルダに作る）
SYSTEMS = [("A0 9 面", "tests/refs/A0/system.zmx"), ("板 80 枚 249 面", "{p80}"), ("板 160 枚 489 面", "{p160}"),
           ("ブロック 16 状態 249 面", "{b16}")]
# 表の列: 名前、1 回の JSON からの値の並び、単位（s は秒、ms はミリ秒、回はフレームの数）、ラウンドをまとめる方
# （median: 1 回ごとの値のラウンドの中央値、mean: 全部の回の値の平均）。
# 値を変えてから結果までは、小さい系では 3 フレームか 4 フレームかの 2 つの山になり、中央値は山の間で 1 フレーム分
# 跳ぶので、全部の編集の平均で比べ、フレームの数の平均も出す
METRICS = [
    ("最初のフレーム", lambda j: [j["first_frame_s"]], "s", "median"),
    ("落ち着くまで", lambda j: [j["settled_s"]], "s", "median"),
    ("画面を組む", lambda j: [j["idle"]["ui_ms"]["med"]], "ms", "median"),
    ("1 フレーム", lambda j: [j["idle"]["frame_ms"]["med"]], "ms", "median"),
    ("値を変えてから結果まで（平均）", lambda j: j["edit"]["settled_ms"], "ms", "mean"),
    ("同 フレームの数（平均）", lambda j: j["edit"].get("settled_frames", []), "回", "mean"),
    ("変えた後の画面を組む（1 回の合計の平均）", lambda j: j["edit"].get("settled_ui_ms", []), "ms", "mean"),
    ("同 95 %（フレームごと）", lambda j: [j["edit"]["frames"]["ui_ms"]["p95"]], "ms", "median"),
    ("図を引く間に図が追うまで（平均）", lambda j: pull(j, "follow_ms", "mean"), "ms", "median"),
    ("図を引く間に更新されたカード（1 秒あたり）", lambda j: pull(j, "cards"), "枚", "median"),
]


def pull(j, *keys):
    """図の要素を引く段（`pull`）の値 1 つの並び。カードの数は 1 秒あたり。段の無い版は空"""
    p = j.get("pull")
    if not p or not p["follow_ms"]:
        return []
    v = p
    for k in keys:
        v = v[k]
    return [v / p["seconds"] if keys == ("cards",) else v]


# ガラスの探し場所は旗で渡す。環境の LENSBENCH_GLASSCAT・LENSBENCH_THREADS は使わない
ENV = {k: v for k, v in os.environ.items() if k not in ("LENSBENCH_GLASSCAT", "LENSBENCH_THREADS")}


def wrap():
    """画面の無い Linux では仮の画面（xvfb）の中で起こす"""
    if sys.platform.startswith("linux") and not os.environ.get("DISPLAY") and not os.environ.get("WAYLAND_DISPLAY"):
        if shutil.which("xvfb-run"):
            return ["xvfb-run", "-a", "-s", "-screen 0 1920x1200x24"]
    return []


def perf(exe, system, root, out, timeout):
    """1 回起こして JSON を読む。戻り値は (JSON か None, 測れなかった理由)"""
    out.unlink(missing_ok=True)
    cmd = [*wrap(), exe, "--perf", str(out), *GLASS, system]
    try:
        p = subprocess.run(cmd, cwd=root, env=ENV, capture_output=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        return None, f"{timeout} 秒で終わらない"
    if not out.exists():
        tail = (p.stderr or p.stdout).decode("utf-8", "replace").strip().splitlines()
        return None, f"結果のファイルが無い（終了コード {p.returncode}: {tail[-1] if tail else '出力なし'}）"
    j = json.loads(out.read_text(encoding="utf-8"))
    if not j.get("ok"):
        return None, f"途中で止まった（{j.get('stopped_in')}）"
    return j, None


def fmt(v, unit):
    return {"s": f"{v:.3f} s", "ms": f"{v:.2f} ms"}.get(unit, f"{v:.2f} {unit}")


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    ap = argparse.ArgumentParser()
    ap.add_argument("--base", required=True, help="base の lensbench-gui の実行ファイル")
    ap.add_argument("--head", required=True, help="head の lensbench-gui の実行ファイル")
    ap.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent,
                    help="系・ガラス（tests/refs・tests/glass）のあるリポジトリ")
    ap.add_argument("--rounds", type=int, default=3)
    ap.add_argument("--timeout", type=int, default=400, help="1 回の時間切れ（秒）")
    ap.add_argument("--base-label", default="base")
    ap.add_argument("--head-label", default="head")
    ap.add_argument("--out", type=Path)
    a = ap.parse_args()

    root = a.root.resolve()
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import bench_systems as bs

    work = Path(tempfile.mkdtemp(prefix="lb-bench-gui-"))
    subst = {}
    for n in (80, 160):
        subst[f"{{p{n}}}"] = str(work / f"p{n}.zmx")
        bs.make_plates(root, n, work / f"p{n}.zmx")
    subst["{b16}"] = str(work / "b16.json")
    bs.make_blocks(16, work / "b16.json")
    exes = {"base": str(Path(a.base).resolve()), "head": str(Path(a.head).resolve())}

    samples = {}  # (系, 版) → JSON の並び
    skipped = {}  # (系, 版) → 理由
    gl = {}
    try:
        for rnd in range(a.rounds):
            for name, system in SYSTEMS:
                order = ["base", "head"] if rnd % 2 == 0 else ["head", "base"]
                for w in order:
                    if (name, w) in skipped:
                        continue
                    print(f"[{rnd + 1}/{a.rounds}] {name} ({w})", file=sys.stderr)
                    j, why = perf(exes[w], subst.get(system, system), root, work / "perf.json", a.timeout)
                    if j is None:
                        skipped[(name, w)] = why
                        continue
                    samples.setdefault((name, w), []).append(j)
                    gl[w] = j.get("gl")
    finally:
        shutil.rmtree(work, ignore_errors=True)

    rows = []
    for name, _ in SYSTEMS:
        for label, get, unit, agg in METRICS:
            v = {}
            for w in ("base", "head"):
                runs = [get(j) for j in samples.get((name, w), [])]
                xs = [x for r in runs for x in r] if agg == "mean" else [x for r in runs for x in r[:1]]
                if xs and (name, w) not in skipped:
                    v[w] = statistics.fmean(xs) if agg == "mean" else statistics.median(xs)
            rows.append({"system": name, "metric": label, "unit": unit, "base": v.get("base"), "head": v.get("head"),
                         "ratio": v["head"] / v["base"] if len(v) == 2 and v["base"] > 0 else None})

    out = [f"## GUI の時間: {a.head_label} ÷ {a.base_label}\n",
           f"{a.rounds} ラウンドの中央値（「平均」と書いた項目は全部の回の平均。base と head を交互に `--perf` で起こす）。比は 1 より小さいと head が速い。"
           f"描画: {gl.get('head') or gl.get('base') or '不明'}"
           "（llvmpipe などのソフトウェア描画では、1 フレームの大半が描画の時間）。\n",
           "| 系 | 項目 | base | head | 比 |", "|---|---|---|---|---|"]
    for x in rows:
        b = fmt(x["base"], x["unit"]) if x["base"] is not None else "測れない"
        h = fmt(x["head"], x["unit"]) if x["head"] is not None else "測れない"
        r = f"{x['ratio']:.3f}" if x["ratio"] is not None else "—"
        out.append(f"| {x['system']} | {x['metric']} | {b} | {h} | {r} |")
    if skipped:
        out.append("\n測れなかったもの:\n")
        for (name, w), why in skipped.items():
            out.append(f"- {name}（{w}）: {why}")
    print("\n".join(out))

    if a.out:
        a.out.write_text(json.dumps({
            "base": a.base_label, "head": a.head_label, "rounds": a.rounds, "gl": gl, "rows": rows,
            "skipped": [{"system": n, "exe": w, "why": why} for (n, w), why in skipped.items()],
        }, ensure_ascii=False, indent=1), encoding="utf-8")
    # 両方の版が 1 つも測れなければ失敗（道具が壊れているのに緑にならないように）
    if not any(x["base"] is not None or x["head"] is not None for x in rows):
        sys.exit("どの系も測れませんでした")


if __name__ == "__main__":
    main()
