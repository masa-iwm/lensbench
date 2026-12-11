"""ゴーストがファイバーへ戻る割合: ファイバーの出口をレンズで平行にし、平面鏡で折り返して同じファイバーへ戻す系で、
2 回反射のゴーストごとに、元の経路との群路長の差と、ファイバーへ結合する割合（信号の結合との比）を出す。

    python examples/python/ghost_fiber.py

コヒーレンス長の短い光源（広帯域の光源・短パルス）では、群路長の差が光源のコヒーレンス長（包絡の幅）に入るゴーストだけが信号と干渉する
（`lensbench ghost --within`）。光源へ戻る背面反射も、その面を鏡にした系を作れば同じ形で数えられる。
"""

from __future__ import annotations

import warnings

import lensbench as lb
from _common import out_dir

# 物体（ファイバーの出口）→ 平凸レンズ（n = 1.5、R = 25.85、焦点距離 ≈ 51.7）→ 平面鏡 → 同じ道を戻る → 像面（ファイバー）
ZMX = """VERS 260327 42
MODE SEQ
UNIT MM X W X CM MR CPMM
OBNA 0.03 0
FTYP 0 0 1 1 0 0 0
YFLN 0
FWGN 1
WAVM 1 0.85 1
PWAV 1
SURF 0
  TYPE STANDARD
  CURV 0.0
  DISZ 49.03
SURF 1
  STOP
  TYPE STANDARD
  CURV 0.0
  DISZ 4
  GLAS ___BLANK 1 0 1.5 0 0 0 0 0 0
SURF 2
  TYPE STANDARD
  CURV -0.03868
  DISZ 30
SURF 3
  TYPE STANDARD
  CURV 0.0
  DISZ -30
  GLAS MIRROR 0 0 0 0 0 0 0 0 0
SURF 4
  TYPE STANDARD
  CURV -0.03868
  DISZ -4
  GLAS ___BLANK 1 0 1.5 0 0 0 0 0 0
SURF 5
  TYPE STANDARD
  CURV 0.0
  DISZ -49.03
SURF 6
  TYPE STANDARD
  CURV 0.0
  DISZ 0
"""

NA = 0.03  # ファイバーのモードの遠視野の 1/e² の NA


def main() -> None:
    f = out_dir() / "fiber_mirror.zmx"
    f.write_text(ZMX, encoding="utf-8")
    s = lb.System.load(f)
    signal = s.fiber_coupling(NA)["eta"]
    print(f"信号（鏡で戻る光）のファイバーへの結合 {signal:.4f}")
    rows = s.run("ghost", raw=True)["ghosts"]
    for r in rows:
        g = s.ghost(r["a"], r["b"])
        # 焦点がファイバーから大きく外れたゴーストは、格子の隣どうしの位相の差が大きいという注意が出る（結合はほぼ 0）
        with warnings.catch_warnings():
            warnings.simplefilter("ignore")
            eta = g.fiber_coupling(NA)["eta"]
        ratio = (r.get("intensity") or 0.0) * eta / signal
        print(
            f"面 {r['a']}→{r['b']}: 群路長の差 {r['group_difference']:.3f} mm、"
            f"結合 {eta:.2e}、強度の比 × 結合の比 {ratio:.2e}"
        )


if __name__ == "__main__":
    main()
