#!/usr/bin/env python3
"""速さの見張り（bench_cli.py）で使う重い系を作る。系はリポジトリに置かず、測るたびに作業用のフォルダに書く。

    python3 scripts/bench_systems.py plates 80 out.zmx        # 249 面
    python3 scripts/bench_systems.py pswitch 16 out.zmx       # マルチコンフィグ 16（450 面）
    python3 scripts/bench_systems.py kind fresnel out.zmx     # 板 40 枚の表を Fresnel にした系
    python3 scripts/bench_systems.py mech 10 out.json         # 機構部品 20 個のプロジェクト
    python3 scripts/bench_systems.py blocks 16 out.json       # ブロック 123 個・状態 16 のプロジェクト（249 面）

- plates N: 平行光の中に、ほぼ度数のない貼り合わせ（N-SK16 と F2、内側の面だけ曲面）を N 組並べ、後ろに
  Cooke トリプレット（tests/refs/A0）。面数は 3N + 9
- pswitch K: plates 7 のブロック（29 面）を K 個並べ、構成 k はブロック k だけを使うマルチコンフィグ（IGNR と STPS）
- kind KIND [M]: 平行光の中に N-BK7 の板を M 枚（表 = KIND の面、裏 = 平面）、後ろに Cooke トリプレット。
  空気中に置く種類（paraxial・coordbrk・jones）は板の間に入れる
- mech N: 弱いレンズ N 枚にそれぞれ鏡筒（TUBE-25-30）とケージ板（CP-30）を付けたプロジェクト
  （examples/lenses/LBP/parts.json、部品は 2N 個）。--no-clip で mech_clip を切る（部品で光線をけらない）
- blocks K: 絞りの後に弱いレンズのブロック 122 個（間の空気に id）と集光レンズ（249 面）。状態 k は空気 7k 番の
  厚みを変える（K 個）。GUI の組合せの編集の道（ブロックと状態の文書）を測る
"""
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
A0 = "tests/refs/A0/system.zmx"
# Cooke トリプレット（A0）の曲率・厚さ・ガラス。絞りは 5 面目
C = [4.237288135593220151E-02, -2.777777777777777884E-03, -4.273504273504273587E-02, 4.651162790697674354E-02,
     0.0, 1.136363636363636395E-02, -5.235602094240836973E-02]
T = [3.5, 5.8, 1.2, 2.3, 2.6, 3.2]
G = ["N-SK16", None, "F2", None, None, "N-SK16", None]
BFD = 45.621050385677989
KINDS = ["plane", "sphere", "conic", "evenasph", "oddasph", "toroidal", "zernstd37", "zernfringe37", "gridsag33",
         "gridsag129", "fresnel", "cylfresnel", "binary2", "tilted", "irregular", "paraxial", "coordbrk", "jones"]


def header(root, fld, epd=None):
    """A0 の頭（面より前）。視野は 0・0.7・1・0.7（x）×最大 fld°"""
    txt = (root / A0).read_text(encoding="utf-16").replace("\r", "")
    out = []
    for line in txt.split("SURF 0")[0].split("\n"):
        if line.startswith("XFLN"):
            line = f"XFLN 0 0 0 {0.7 * fld:.4f}"
        elif line.startswith("YFLN"):
            line = f"YFLN 0 {0.7 * fld:.4f} {fld:.4f} {0.7 * fld:.4f}"
        elif line.startswith("ENPD") and epd:
            line = f"ENPD {epd}"
        out.append(line)
    return "\n".join(out).rstrip("\n")


def surf(n, c, t, g, stop, typ="STANDARD", extra=()):
    o = [f"SURF {n}"] + (["  STOP"] if stop else []) + [f"  TYPE {typ}", f'  CURV {c:.18E} 0 0 0 0 ""', *extra,
                                                        f"  DISZ {t}"]
    if g:
        o.append(f"  GLAS {g} 0 0 1.5 40 0 0 0 0 0 0 ")
    o.append('  DIAM 0 0 0 0 1 ""')
    return "\n".join(o)


def triplet():
    return [(C[i], T[i] if i < 6 else BFD, G[i]) for i in range(7)]


def plates(n):
    s = []
    for k in range(n):
        r = 300.0 if k % 2 == 0 else -300.0
        s += [(0.0, 1.5, "N-SK16"), (1.0 / r, 1.0, "F2"), (0.0, 0.5, None)]
    return s


def write_zmx(root, path, fld, surfs, stop, tail=""):
    """surfs: (曲率, 厚さ, ガラス[, 種類, 追加の行]) の並び（物体面と像面は足す）。stop は絞りの面の番号"""
    o = [header(root, fld), surf(0, 0.0, "INFINITY", None, False)]
    for i, s in enumerate(surfs, 1):
        c, t, g = s[:3]
        o.append(surf(i, c, t, g, i == stop, *s[3:]))
    o.append(surf(len(surfs) + 1, 0.0, 0, None, False))
    Path(path).write_text("\n".join(o) + "\n" + tail, encoding="utf-8")
    return len(surfs) + 2


def make_plates(root, n, path):
    return write_zmx(root, path, 10.0, plates(n) + triplet(), 3 * n + 5)


def make_pswitch(root, k, path, per=7):
    block = plates(per) + triplet()
    s = block * k
    n = len(block)

    def line(op, sf, cfg, val, row):
        return f'{op} {sf:3d} {cfg:3d} {val:.12E} 0 0 0 {cfg} {row} 1.000000000000E+00 0.000000000000E+00 0 "" 0'

    rows = [f"MNUM {k} 1"]
    rows += [line("STPS", 0, cfg, (cfg - 1) * n + 3 * per + 5, 1) for cfg in range(1, k + 1)]
    for i in range(1, len(s) + 1):
        b = (i - 1) // n + 1
        rows += [line("IGNR", i, cfg, 0.0 if b == cfg else 1.0, i + 1) for cfg in range(1, k + 1)]
    return write_zmx(root, path, 10.0, s, 3 * per + 5, "\n".join(rows) + "\n")


def xdat(i, v):
    return f'  XDAT {i} {v:.12E} 0 0 1.000000000000E+00 0.000000000000E+00 0 ""'


def parm(i, v):
    return f"  PARM {i} {v}"


def front(k, sgn):
    """板の表の面: (種類, 曲率, 追加の行)"""
    c = sgn * 5e-4
    if k == "plane":
        return "STANDARD", 0.0, []
    if k == "sphere":
        return "STANDARD", c, []
    if k == "conic":
        return "STANDARD", c, ["  CONI -2"]
    if k == "evenasph":
        return "EVENASPH", c, ["  CONI -1"] + [parm(i, sgn * v) for i, v in
                                               zip(range(1, 9), [0, 1e-8, 1e-11, 1e-14, 1e-17, 1e-20, 1e-23, 1e-26])]
    if k == "oddasph":
        return "ODDASPHE", c, [parm(3, sgn * 1e-7), parm(5, sgn * 1e-11)]
    if k == "toroidal":
        return "TOROIDAL", c, [parm(1, sgn * 3000)]
    if k.startswith(("zernstd", "zernfringe")):
        n = int("".join(ch for ch in k if ch.isdigit()))
        return ("FZERNSAG" if "fringe" in k else "SZERNSAG"), c, \
            ["  PARM 0 1", xdat(1, n), xdat(2, 40.0)] + [xdat(i + 2, sgn * 2e-5 / (1 + i % 7)) for i in range(4, n + 1)]
    if k.startswith("gridsag"):
        n = int(k[7:])
        d = 80.0 / (n - 1)
        L = ["  PARM 0 0", f"  GDAT {n} {n} {d:.12E} {d:.12E} 0.000000000000E+00 0.000000000000E+00 0 0 "
                           f"0.000000000000E+00 0.000000000000E+00"]
        for iy in range(n):
            for ix in range(n):
                x, y = -40 + ix * d, 40 - iy * d
                L.append(f"  GARR {iy * n + ix} {sgn * 2e-7 * (x * x - y * y + 0.02 * x * y * y):.9E} 0 0 0 0")
        return "GRID_SAG", c, L
    if k == "fresnel":
        return "FRESNELS", c, [parm(1, sgn * 1e-8)] + [parm(i, 0) for i in range(2, 9)]
    if k == "cylfresnel":
        return "CFRESNEL", 0.0, [parm(i, 0) for i in range(1, 9)] + [xdat(1, 2.0), xdat(2, sgn * 2.5e-4)]
    if k == "binary2":
        return "BINARY_2", c, ["  PARM 0 1", xdat(1, 3), xdat(2, 40.0), xdat(3, sgn * 20.0), xdat(4, sgn * 2.0),
                               xdat(5, sgn * 0.5)]
    if k == "tilted":
        return "TILTSURF", 0.0, [parm(1, sgn * 1e-3), parm(2, sgn * 5e-4)]
    if k == "irregular":
        return "IRREGULA", c, [parm(1, 0.01), parm(2, 0.02), parm(3, 0.01), parm(4, 0.01), parm(5, sgn * 1e-5),
                               parm(6, sgn * 1e-5), parm(7, sgn * 1e-5), parm(8, 30)]
    raise SystemExit(f"面の種類がありません: {k}（{', '.join(KINDS)}）")


def air(k, sgn):
    if k == "paraxial":
        return "PARAXIAL", [parm(1, sgn * 1e5)]
    if k == "coordbrk":
        return "COORDBRK", [parm(1, 0), parm(2, 0), parm(3, sgn * 0.01), parm(4, 0), parm(5, 0), parm(6, 0)]
    if k == "jones":
        return "JONESMAT", [parm(1, 1), parm(2, 0), parm(3, 0), parm(4, 0), parm(5, 0), parm(6, 0), parm(7, 1),
                            parm(8, 0)]
    return None


def make_kind(root, kind, path, m=40):
    s = []
    for i in range(m):
        sgn = 1 if i % 2 == 0 else -1
        a = air(kind, sgn)
        if a:
            s += [(0.0, 1.5, "N-BK7"), (0.0, 0.25, None), (0.0, 0.25, None, a[0], a[1])]
        else:
            typ, c, ex = front(kind, sgn)
            s += [(c, 1.5, "N-BK7", typ, ex), (0.0, 0.5, None)]
    s += triplet()
    return write_zmx(root, path, 3.0, s, len(s) - 7 + 5)


def make_mech(root, n, path, clip=True):
    cat = str((root / "examples" / "lenses" / "LBP" / "parts.json").resolve())
    blocks = [{"type": "stop", "id": "stop", "semi": 6}, {"type": "air", "t": 20}]
    mech = []
    for k in range(n):
        r = 2000.0 if k % 2 == 0 else -2000.0
        lid = f"L{k + 1}"
        blocks += [{"type": "lens", "id": lid, "source": {"surfaces": [
            { "radius": r, "t": 5, "medium": "N-BK7", "semi": 12.7 }, {"radius": r, "semi": 12.7}]}},
                   {"type": "air", "t": 40}]
        mech.append({"name": f"tube{k + 1}", "source": {"user": {"path": cat, "item": "TUBE-25-30"}},
                     "on": {"block": lid, "surface": 1}, "offset": [0, 0, -10], "holds": [lid]})
        mech.append({"name": f"cage{k + 1}", "source": {"user": {"path": cat, "item": "CP-30"}},
                     "on": {"block": lid, "surface": 1}, "offset": [0, 0, 25]})
    blocks += [{"type": "lens", "id": "LF", "source": {"surfaces": [
        { "radius": 60, "t": 5, "medium": "N-BK7", "semi": 12.7 }, {"radius": -60, "semi": 12.7}]}},
               {"type": "air", "t": 50}]
    d = {"name": f"mech {n}", "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
         "aperture": {"type": "epd", "value": 8},
         "fields": {"type": "angle", "points": [[0, 0], [0, 0.05], [0, 0.1]]},
         "blocks": blocks, "mechanics": mech}
    if not clip:
        d["mech_clip"] = False
    Path(path).write_text(json.dumps(d, indent=1), encoding="utf-8")
    return 2 * n


def make_blocks(k, path, n=122):
    blocks = [{"type": "stop", "id": "stop", "semi": 6}, {"type": "air", "id": "A0", "t": 5}]
    for j in range(n):
        r = 3000.0 if j % 2 == 0 else -3000.0
        blocks += [{"type": "lens", "id": f"L{j + 1}", "source": {"surfaces": [
            {"radius": r, "t": 1.5, "medium": "N-BK7", "semi": 12.7}, {"radius": -r, "semi": 12.7}]}},
                   {"type": "air", "id": f"A{j + 1}", "t": 1.0}]
    blocks[-1]["t"] = 5.0
    blocks += [{"type": "lens", "id": "LF", "source": {"surfaces": [
        {"radius": 60, "t": 5, "medium": "N-BK7", "semi": 12.7}, {"radius": -60, "semi": 12.7}]}},
               {"type": "air", "id": "AF", "t": 50}]
    states = [{"name": f"C{i + 1}", "set": {f"A{7 * i + 1}": {"t": 3.0 + i}}} for i in range(k)]
    d = {"name": f"blocks {k}", "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
         "aperture": {"type": "epd", "value": 8},
         "fields": {"type": "angle", "points": [[0, 0], [0, 0.05], [0, 0.1]]},
         "blocks": blocks, "states": states}
    Path(path).write_text(json.dumps(d, indent=1), encoding="utf-8")
    return 2 * n + 5


def main():
    a = sys.argv[1:]
    if len(a) < 3:
        sys.exit(__doc__)
    what, arg, out = a[0], a[1], a[2]
    if what == "plates":
        print(make_plates(ROOT, int(arg), out), "面")
    elif what == "pswitch":
        print(make_pswitch(ROOT, int(arg), out), "面")
    elif what == "blocks":
        print(make_blocks(int(arg), out), "面")
    elif what == "kind":
        print(make_kind(ROOT, arg, out, int(a[3]) if len(a) > 3 else 40), "面")
    elif what == "mech":
        print(make_mech(ROOT, int(arg), out, clip="--no-clip" not in a), "部品")
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
