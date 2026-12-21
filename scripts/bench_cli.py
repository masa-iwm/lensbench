#!/usr/bin/env python3
"""2 つの版の CLI（解析・最適化・公差・swap・起動）の速さを、同じマシンで交互に測って比べる
（.github/workflows/bench.yml から使う。追跡だけの比べは bench_compare.py）。

    python3 scripts/bench_cli.py --base base/lensbench --head head/lensbench \
        --root . --threads 1,4 --rounds 5 --out cli.json

各ラウンドで項目ごと・スレッド数ごとに base → head（奇数ラウンドは head → base）の順に 1 回ずつ測り、
1 回あたりの壁時計の時間の中央値で比（head ÷ base、1 より小さいと head が速い）を出す。
時間はプロセスの起動から終わりまで（系・ガラスの読み込みを含む）。短い項目は reps 回続けて回して割る。
出力（標準出力）が base と head で同じかも見る（数値の桁が変わる直しでは「違う」になる）。
読めない・失敗する項目（古い版に無い旗など）は飛ばして表に書く。

系は tests/refs と examples の公開のもの、swap の候補は examples/lenses/LB（架空のメーカー）の玉を
曲率だけ変えて焦点距離を振った玉を作業用のフォルダに作って使う。面数の多い系（249 面・マルチコンフィグ 16）・
機構部品 20 個のプロジェクト・面の種類ごとの系は scripts/bench_systems.py が作業用のフォルダに作る。
"""
import argparse
import hashlib
import json
import math
import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

C0 = "tests/refs/C0/system.zmx"  # トリプレット＋折り返し。視野 4 は x・y とも 10°（x の成分がある視野）
GLASS = ["--glass-dir", "tests/glass"]
# 広角（画角の大きい系）: 実光線のエイミングの下ごしらえが重い（解析ごとに数十秒）
W2 = "tests/aim_wide/W2/system.zmx"
C0_VARS = [a for v in ["1.c", "2.c", "3.c", "4.c", "6.c", "7.c", "2.t", "4.t", "7.t"] for a in ("--var", v)]
# 重い系（scripts/bench_systems.py が作業用のフォルダに作る）。{p40}: 129 面、{p80}: 249 面、{ps16}: マルチコンフィグ 16（450 面）、
# {mech}・{mech0}: 機構部品 20 個（mech_clip あり・なし）、{kind:X}: 板 40 枚の表を面の種類 X にした系
# 249 面の変数 88: 貼り合わせ 80 組の内側の曲率、トリプレットの曲率 6 つ、厚さ 2 つ
P80_VARS = [a for v in [f"{3 * k + 2}.c" for k in range(80)] + [f"{s}.c" for s in (241, 242, 243, 244, 246, 247)]
            + ["242.t", "247.t"] for a in ("--var", v)]
# マルチコンフィグ 16 の変数 96: 各ブロック（28 面）のトリプレットの曲率 6 つ
PS16_VARS = [a for b in range(16) for i in (1, 2, 3, 4, 6, 7) for a in ("--var", f"{b * 28 + 21 + i}.c")]
SURF_KINDS = ["sphere", "evenasph", "toroidal", "zernstd37", "gridsag129", "fresnel", "cylfresnel", "binary2",
              "tilted", "irregular", "paraxial"]

# name: 表の名前、args: サブコマンドから（{cat} は swap の候補のフォルダ、{spec} は swap の設定）、
# reps: 1 回の測定で続けて回す回数、group: 表の見出し、per: 1 回の中の試行の数（表に 1 試行あたりの時間も出す）、
# heavy: 重い項目。スレッド数は最後の 1 つだけ、ラウンドは 3 まで。one: スレッド数は最初の 1 つだけ（1 本ずつの追跡の時間）、
# timeout: 1 回の時間切れ（秒。切れたら失敗の項目として表に書く）
TASKS = [
    {"name": "version", "group": "起動", "args": ["--version"], "reps": 50},
    {"name": "info A0", "group": "起動", "args": ["info", "tests/refs/A0/system.zmx", *GLASS], "reps": 50},
    {"name": "spot C0", "group": "起動", "args": ["spot", C0, *GLASS], "reps": 10},
    {"name": "mtf C0", "group": "解析", "args": ["mtf", C0, *GLASS]},
    {"name": "mtf C0 f4", "group": "解析", "args": ["mtf", C0, *GLASS, "--field", "4"]},
    {"name": "mtf C0 f2", "group": "解析", "args": ["mtf", C0, *GLASS, "--field", "2"], "reps": 3},
    {"name": "mtf-focus C0", "group": "解析", "args": ["mtf-focus", C0, *GLASS, "--freqs", "20,50"]},
    {"name": "psf C0 f4 w2", "group": "解析", "args": ["psf", C0, *GLASS, "--field", "4", "--wave", "2"]},
    {"name": "huygens-mtf C0 f4 w2", "group": "解析",
     "args": ["huygens-mtf", C0, *GLASS, "--field", "4", "--wave", "2"]},
    {"name": "optimize C0", "group": "設計",
     "args": ["optimize", C0, *GLASS, *C0_VARS, "--merit", "wavefront", "--rings", "12", "--iters", "300"]},
    {"name": "tolerance C0", "group": "設計",
     "args": ["tolerance", C0, *GLASS, "--trials", "150", "--seed", "1", "--set",
              '{"preset":"precision","compensators":["7.t","6.c"],"rings":8,"comp_iters":20}'], "per": 150},
    {"name": "psf W2", "group": "広角", "args": ["psf", W2, *GLASS], "heavy": True},
    {"name": "relative-illumination W2", "group": "広角", "args": ["relative-illumination", W2, *GLASS], "heavy": True},
    {"name": "mtf-focus W2", "group": "広角", "args": ["mtf-focus", W2, *GLASS, "--freqs", "20,50"], "heavy": True},
    {"name": "optimize P80", "group": "面数",
     "args": ["optimize", "{p80}", *GLASS, *P80_VARS, "--iters", "20"], "heavy": True},
    {"name": "optimize PS16 cfgs", "group": "面数",
     "args": ["optimize", "{ps16}", *GLASS, *PS16_VARS, "--cfgs", "all", "--iters", "20"], "heavy": True},
    # 249 面の公差は補償子つきで 1 試行 1 秒強（12/06）なので試行は 30
    {"name": "tolerance P80", "group": "面数",
     "args": ["tolerance", "{p80}", *GLASS, "--trials", "30", "--seed", "1", "--set",
              '{"preset":"precision","compensators":["247.t","246.c"],"rings":8,"comp_iters":20}'],
     "per": 30, "heavy": True},
    {"name": "spot P80", "group": "面数", "args": ["spot", "{p80}", *GLASS]},
    # ゴースト・非順次は面数で急に伸びていた（ghost は面数の 3 乗、nsc の決まった分岐は枝が面数の何乗にも）
    {"name": "ghost P40", "group": "面数", "args": ["ghost", "{p40}", *GLASS]},
    {"name": "ghost P80", "group": "面数", "args": ["ghost", "{p80}", *GLASS]},
    # 0.20.0 より前の nsc は決まった分岐で終わらないので時間切れを付ける
    {"name": "nsc P40", "group": "面数", "args": ["nsc", "{p40}", *GLASS], "heavy": True, "timeout": 120},
    {"name": "nsc P80", "group": "面数", "args": ["nsc", "{p80}", *GLASS], "heavy": True, "timeout": 120},
    {"name": "spot mech20", "group": "機構", "args": ["spot", "{mech}", "--rings", "200"], "one": True},
    {"name": "spot mech20 noclip", "group": "機構", "args": ["spot", "{mech0}", "--rings", "200"], "one": True},
    *[{"name": f"spot kind {k}", "group": "面の種類", "args": ["spot", f"{{kind:{k}}}", *GLASS, "--rings", "100"],
       "one": True, "heavy": k in ("fresnel", "cylfresnel", "irregular")} for k in SURF_KINDS],
    {"name": "swap P18", "group": "設計",
     "args": ["swap", "examples/projects/P18_swap_two.json", *GLASS, "--lens-catalog", "{cat}",
              "--spec", "{spec}", "--top", "3"]},
]

# swap: 2 枠とも候補から選び、間隔 2 つを合わせる
SWAP_SPEC = {
    "slots": [{"block": "A", "filter": {"efl": [40, 200]}}, {"block": "B", "filter": {"efl": [30, 200]}}],
    "vars": ["gap.t=0.5:20", "bfl.t=1:300"],
    "iters": 15,
}
# 元の玉の焦点距離に掛ける倍率（曲率を 1/倍率 にする。厚さ・径はそのまま）
SWAP_SCALES = [0.8, 0.85, 0.9, 0.95, 1.05, 1.1, 1.2, 1.3, 1.4, 1.6, 1.8, 2.0]


def make_catalog(root, work):
    """examples/lenses/LB の玉と、その曲率を変えた玉を work/LB に書く（候補の数を増やす）"""
    src = root / "examples" / "lenses" / "LB"
    dst = work / "LB"
    dst.mkdir(parents=True, exist_ok=True)
    for f in sorted(src.glob("*.zmx")):
        shutil.copy(f, dst / f.name)
        text = f.read_bytes().decode("utf-16")
        stem, num = f.stem.rsplit("-", 1)
        for s in SWAP_SCALES:

            def curv(m):
                return f"{m.group(1)}{float(m.group(2)) / s!r}"

            out = re.sub(r"^(\s*CURV )(\S+)", curv, text, flags=re.M)
            (dst / f"{stem}-{num}X{int(round(s * 100))}.zmx").write_bytes(out.encode("utf-16"))
    spec = work / "swap.json"
    spec.write_text(json.dumps(SWAP_SPEC), encoding="utf-8")
    return dst, spec


def make_systems(root, work, tasks):
    """使う項目の重い系を作業用のフォルダに作る。戻り値は {置き換える文字列: パス}"""
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import bench_systems as bs

    used = {x for t in tasks for x in t["args"] if x.startswith("{") and x.endswith("}")}
    out = {}
    for key in sorted(used):
        name = key[1:-1]
        if name in ("p40", "p80"):
            path = work / f"{name}.zmx"
            bs.make_plates(root, int(name[1:]), path)
        elif name == "ps16":
            path = work / "ps16.zmx"
            bs.make_pswitch(root, 16, path)
        elif name in ("mech", "mech0"):
            path = work / f"{name}.json"
            bs.make_mech(root, 10, path, clip=name == "mech")
        elif name.startswith("kind:"):
            path = work / f"kind_{name[5:]}.zmx"
            bs.make_kind(root, name[5:], path)
        else:
            continue
        out[key] = str(path)
    return out


# 出力の比べから外す行（かかった時間）
TIMING = re.compile(rb'^\s*"?(seconds|elapsed\w*|time_s)"?\s*[:=].*$', re.M)


def run(exe, args, threads, reps, root, timeout=None):
    cmd = [exe] + (["--threads", str(threads)] if threads and args[0] != "--version" else []) + args
    digest = None
    t0 = time.perf_counter()
    for _ in range(reps):
        try:
            p = subprocess.run(cmd, cwd=root, capture_output=True, env=ENV, timeout=timeout)
        except subprocess.TimeoutExpired:
            return None, None, f"timeout {timeout} s"
        if p.returncode != 0:
            err = p.stderr.decode("utf-8", "replace").strip().splitlines() or ["?"]
            return None, None, f"exit {p.returncode}: {err[-1]}"
        if digest is None:
            digest = hashlib.sha256(TIMING.sub(b"", p.stdout)).hexdigest()
    return (time.perf_counter() - t0) / reps, digest, None


def gmean(xs):
    xs = [x for x in xs if x > 0]
    return math.exp(sum(map(math.log, xs)) / len(xs)) if xs else float("nan")


def fmt_t(s):
    return f"{s * 1e3:.1f} ms" if s < 1 else f"{s:.2f} s"


# ガラスの探し場所は旗で渡す。環境の LENSBENCH_GLASSCAT・LENSBENCH_THREADS は使わない
ENV = {k: v for k, v in os.environ.items() if k not in ("LENSBENCH_GLASSCAT", "LENSBENCH_THREADS")}


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    ap = argparse.ArgumentParser()
    ap.add_argument("--base", help="base の lensbench の実行ファイル（--scaling では要らない）")
    ap.add_argument("--head", required=True, help="head の lensbench の実行ファイル")
    ap.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent,
                    help="系・ガラス（tests/refs・tests/glass・examples）のあるリポジトリ")
    ap.add_argument("--tasks", default="all", help="all か、項目の名前（の頭）か group をカンマ区切り")
    ap.add_argument("--threads", default="1,4", help="スレッド数（カンマ区切り、0 は指定しない＝全コア）")
    ap.add_argument("--rounds", type=int, default=5)
    ap.add_argument("--base-label", default="base")
    ap.add_argument("--head-label", default="head")
    ap.add_argument("--list", action="store_true", help="項目を並べて終わる")
    ap.add_argument("--scaling", action="store_true",
                    help="head の 1 つの exe で、スレッド数ごとの時間と最初のスレッド数からの伸び（コア数の伸び）を測る")
    ap.add_argument("--out", type=Path)
    a = ap.parse_args()

    if a.list:
        for t in TASKS:
            print(f"{t['group']}\t{t['name']}\tlensbench {' '.join(t['args'])}")
        return
    if a.tasks == "all":
        tasks = TASKS
    else:
        keys = [k.strip() for k in a.tasks.split(",") if k.strip()]
        tasks = [t for t in TASKS if any(t["name"].startswith(k) or t["group"] == k for k in keys)]
        if not tasks:
            sys.exit(f"項目がありません: {a.tasks}（--list で一覧）")
    threads = [int(t) for t in a.threads.split(",")]
    root = a.root.resolve()
    work = Path(tempfile.mkdtemp(prefix="lb-bench-"))
    cat, spec = make_catalog(root, work)
    subst = {"{cat}": str(cat), "{spec}": str(spec)}
    subst.update(make_systems(root, work, tasks))
    if a.scaling:
        try:
            scaling(a, tasks, threads, root, subst)
        finally:
            shutil.rmtree(work, ignore_errors=True)
        return
    if not a.base:
        sys.exit("--base が要る（--scaling のときだけ省ける）")
    exes = {"base": str(Path(a.base).resolve()), "head": str(Path(a.head).resolve())}

    # 起動は 1 スレッドでも同じなので 1 つだけ（先頭のスレッド数）
    # 重い項目は最後のスレッド数（ふつうは一番多い）だけ
    def threads_of(t):
        if t["group"] == "起動" or t.get("one"):
            return threads[:1]
        return threads[-1:] if t.get("heavy") else threads

    HEAVY_ROUNDS = 3

    samples, digests, skipped = {}, {}, {}
    try:
        # 作ったばかりの実行ファイルは最初の 1 回の起動に秒単位で乗ることがある（ウイルス対策の検査など）ので、測る前に 1 回捨てる
        for w in ("base", "head"):
            subprocess.run([exes[w], "--version"], cwd=root, capture_output=True, env=ENV)
        for r in range(a.rounds):
            order = ["base", "head"] if r % 2 == 0 else ["head", "base"]
            for t in tasks:
                name = t["name"]
                if name in skipped or (t.get("heavy") and r >= HEAVY_ROUNDS):
                    continue
                args = [subst.get(x, x) for x in t["args"]]
                for th in threads_of(t):
                    for w in order:
                        sec, dig, err = run(exes[w], args, th, t.get("reps", 1), root, t.get("timeout"))
                        if sec is None:
                            skipped[name] = f"{w}: {err}"
                            break
                        samples.setdefault((name, th), {"base": [], "head": []})[w].append(sec)
                        digests.setdefault(name, {})[w] = dig
                    if name in skipped:
                        break
            print(f"round {r + 1}/{a.rounds} done", file=sys.stderr)
    finally:
        shutil.rmtree(work, ignore_errors=True)

    rows = []
    for t in tasks:
        name = t["name"]
        if name in skipped:
            continue
        same = digests[name]["base"] == digests[name]["head"]
        for th in threads_of(t):
            s = samples[(name, th)]
            mb, mh = statistics.median(s["base"]), statistics.median(s["head"])
            rows.append({
                "name": name, "group": t["group"], "threads": th,
                "base_s": mb, "head_s": mh, "ratio": mh / mb,
                "base_spread": (max(s["base"]) - min(s["base"])) / mb,
                "head_spread": (max(s["head"]) - min(s["head"])) / mh,
                "same_output": same, "per": t.get("per"),
            })

    out = [f"## CLI の時間: {a.head_label} ÷ {a.base_label}\n",
           f"{a.rounds} ラウンドの中央値（1 回あたりの壁時計、base と head を交互）。比は 1 より小さいと head が速い。"
           "ばらつきは (最大−最小)/中央値。出力は標準出力が同じか。\n",
           *([f"重い項目（{'・'.join(t['name'] for t in tasks if t.get('heavy'))}）は {HEAVY_ROUNDS} ラウンドまで。\n"]
             if a.rounds > HEAVY_ROUNDS and any(t.get("heavy") for t in tasks) else []),
           "| 種類 | スレッド | 幾何平均 | 最小 | 最大 |", "|---|---|---|---|---|"]
    for g in dict.fromkeys(t["group"] for t in tasks):
        for th in threads:
            rs = [x["ratio"] for x in rows if x["group"] == g and x["threads"] == th]
            if rs:
                out.append(f"| {g} | {th or '全'} | {gmean(rs):.3f} | {min(rs):.3f} | {max(rs):.3f} |")
    out += ["", "| 項目 | T | base | head | 比 | ばらつき base/head | 出力 |", "|---|---|---|---|---|---|---|"]
    for x in rows:
        out.append(
            f"| {x['name']} | {x['threads'] or '全'} | {fmt_t(x['base_s'])} | {fmt_t(x['head_s'])} | {x['ratio']:.3f} | "
            f"{x['base_spread']:.0%}/{x['head_spread']:.0%} | {'同じ' if x['same_output'] else '違う'} |")
    per = [x for x in rows if x["per"]]
    if per:
        out += ["", "1 試行あたり（上の時間 ÷ 試行の数。系の読み込み・公称の計算を含む）:", "",
                "| 項目 | T | 試行 | base | head |", "|---|---|---|---|---|"]
        for x in per:
            out.append(f"| {x['name']} | {x['threads'] or '全'} | {x['per']} | {fmt_t(x['base_s'] / x['per'])} | "
                       f"{fmt_t(x['head_s'] / x['per'])} |")
    if skipped:
        out.append("\n飛ばした項目:\n")
        for k, v in skipped.items():
            out.append(f"- {k}: {v}")
    print("\n".join(out))

    if a.out:
        a.out.write_text(json.dumps({"base": a.base_label, "head": a.head_label, "rounds": a.rounds,
                                     "rows": rows, "skipped": skipped}, ensure_ascii=False, indent=1),
                         encoding="utf-8")


def scaling(a, tasks, threads, root, subst):
    """1 つの exe で、項目ごと・スレッド数ごとの時間（ラウンドの中央値）と、最初のスレッド数からの伸びを出す。
    起動の項目・1 スレッドだけの項目（one）は外す。0 は全コア"""
    exe = str(Path(a.head).resolve())
    tasks = [t for t in tasks if t["group"] != "起動" and not t.get("one")]
    samples, skipped = {}, {}
    for r in range(a.rounds):
        for t in tasks:
            if t["name"] in skipped:
                continue
            args = [subst.get(x, x) for x in t["args"]]
            for th in threads:
                sec, _, err = run(exe, args, th, t.get("reps", 1), root, t.get("timeout"))
                if sec is None:
                    skipped[t["name"]] = err
                    break
                samples.setdefault(t["name"], {}).setdefault(th, []).append(sec)
            print(f"round {r + 1}: {t['name']} done", file=sys.stderr, flush=True)
    head = " | ".join(str(th or "全") for th in threads)
    out = [f"## CLI のコア数の伸び（{a.head_label}、{os.cpu_count()} コア）\n",
           f"{a.rounds} ラウンドの中央値（1 回あたりの壁時計）。下の段は {threads[0] or '全'} スレッドの時間 ÷ その時間"
           "（伸び。スレッド数と同じなら比例して速い）。\n",
           f"| 項目 | {head} |", "|---|" + "---|" * len(threads)]
    rows = []
    for t in tasks:
        s = samples.get(t["name"])
        if not s or t["name"] in skipped:
            continue
        med = {th: statistics.median(v) for th, v in s.items()}
        t0 = med[threads[0]]
        out.append(f"| {t['name']} | " + " | ".join(fmt_t(med[th]) for th in threads) + " |")
        out.append("| 　伸び | " + " | ".join(f"{t0 / med[th]:.2f}" for th in threads) + " |")
        rows.append({"name": t["name"], "group": t["group"], "seconds": {str(th): med[th] for th in threads}})
    if skipped:
        out.append("\n飛ばした項目:\n")
        out += [f"- {k}: {v}" for k, v in skipped.items()]
    print("\n".join(out))
    if a.out:
        a.out.write_text(json.dumps({"head": a.head_label, "cpus": os.cpu_count(), "threads": threads,
                                     "rounds": a.rounds, "rows": rows, "skipped": skipped},
                                    ensure_ascii=False, indent=1), encoding="utf-8")


if __name__ == "__main__":
    main()
