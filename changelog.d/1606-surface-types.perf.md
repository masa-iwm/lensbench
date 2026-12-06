- **遅い面の種類**: Fresnel 面の光路長の積分を適応型の Gauss–Kronrod に変え、光路長を使わない解析では積分を飛ばす。
  奇数次非球面・トロイダル・Irregular・Grid Sag の交点と法線をまとめて（SIMD で）解く。Irregular は傾きの回転を前もって
  作り、Grid Sag の双 3 次補間を整理した。1 スレッドの spot（rings 100）で Fresnel 28→0.5 秒、Irregular 9.8→1.0 秒、
  トロイダル 2.1→0.8 秒、Grid Sag（129 点）4.4→2.7 秒。結果は同じ（Grid Sag だけ丸めの大きさで変わる）
