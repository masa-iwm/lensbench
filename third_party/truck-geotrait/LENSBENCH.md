# truck-geotrait 0.4.0（lensbench の修正入り）

crates.io の truck-geotrait 0.4.0 に 1 か所だけ手を入れたもの（`src/algo/surface.rs` の `sub_parameter_division`。
ほかはそのまま。`Cargo.toml.orig` と `.cargo_vcs_info.json` は外した）。ルートの `Cargo.toml` の `[patch.crates-io]` で差し替える。
LICENSE は truck のリポジトリ（ricosjp/truck）のもの。

- 不具合: 曲面を三角形にする前の分割（`parameter_division`）は、格子の中点が双一次の面から許容差より離れているあいだ
  格子を細かくし続け、回数の上限が無い。有理 B スプラインの面に、ノットから大きく外れた範囲が来ると（周期の面の境の
  逆写像を取り違えたとき、1e15 を超える範囲になることがある）、重みが 0 を横切る極の近くで細かくなり続け、終わらない
  （メーカーの STEP の詳しい形が止まった）。曲線の側（`algo/curve.rs`）には回数の上限 `trials` がある。
- 修正: 格子の点の数 `udiv.len() * vdiv.len()` が `MAX_DIVISION_POINTS`（65,536）を超える分割はしない（その前の格子で止める）。
  細かくする回数（再帰の深さ）も `MAX_DIVISION_ROUNDS`（32）までにする（極の近くの区間だけが割られ続けて、点が少しずつしか増えない面のため）。
  ふつうの面（許容差 0.2 mm で径 25 mm ほどの部品）は数百点で、上限に届かない。上限で止まった面は形がおかしくなることがあり、
  使う側（lensbench-cad の詳しい形）は殻の辺の箱から外れる面を除く。
- 試験は `crates/lensbench-cad/tests/detail.rs`（ワークスペースの外なのでこのクレートの試験は CI で回らない）。
- truck の新しい版で分割に上限が入ったら、このフォルダと `[patch.crates-io]` を外す。
