//! GUI の図の描き手のうち、GUI のツールキット（今は egui）に依らない所。
//!
//! 図ごとに「場面（serve の結果を読んだもの）・見る向き・図の大きさと、そのフレームの操作」を受けて、
//! 図の左上を原点とする画素の座標で「塗る形の並び」を返す。ツールキットの側は、その並びを自分の描き方
//! （egui の網・GPU の頂点の束）で描き、文字・縮尺・操作の案内などの枠だけを足す。
//!
//! - [`color`]: 色（premultiplied の sRGB、egui の `Color32` と同じ並び）
//! - [`nav`]: 図・グラフの上の操作の決まり（入力を PanZoom に直す・囲んで拡大・戻る進む）
//! - [`scale`]: 縮尺の棒の長さ（1・2・5 の刻み）と置き方
//! - [`geom`]: 平面の点・向き・矩形（2D の図の画素の座標）
//! - [`prim`]: 2D の図の塗る形と字（レイアウトの 2D と点と線の図で共通）
//! - [`poly`]: 2D の図の多角形の分け方・折れ線の間引き
//! - [`layout`]: serve の `layout` の返事を図の形に読んだもの
//! - [`axis_points`][]: 光軸の上の点（焦点・主点・節点・瞳・近軸像・絞り）の印
//! - [`blocks`]: serve の返事の `blocks`（要素ごとの面の範囲）
//! - [`rays`]: serve の `layout` の光線の色の番号
//! - [`legend`][]: 重ねた図の名前と色の一覧
//! - [`view2d`]: レイアウトの 2D 表示
//! - [`view3d`]: レイアウトの 3D 表示
//! - [`spot`]: スポット図の見え方（点は µm）
//! - [`stray`]: レイアウト図に重ねる枝（非順次の解析の `rays`）の折れ線
//! - [`glass_map`]: ガラスマップ（アッベ図、νd と nd の見える範囲）
//! - [`plot`][mod@plot]: 解析の図の記述（`lensbench_analysis::figure`）の図（軸・線・棒・点・色の図・表・凡例・カーソルの値）
//! - [`raster`]: 画素の図（値の格子 `Grid`、色の画素の束、色の帯。テクスチャに上げるのはツールキットの側）
//! - [`svg`]: 塗る形の並びを SVG に書く（レポート・CLI の図）
//! - [`mech_pupil`]: 機構のケラレの瞳の図（点ごとの結果の升、0 は通る）
//! - [`gpu3`]: 3D 表示を GPU で描くための頂点の束・塗る順・写す値（GPU の口に依らない）

pub mod axis_points;
pub mod blocks;
pub mod color;
pub mod geom;
pub mod glass_map;
pub mod gpu3;
pub mod layout;
pub mod legend;
pub mod mech_pupil;
pub mod nav;
pub mod plot;
pub mod poly;
pub mod prim;
pub mod raster;
pub mod rays;
pub mod scale;
pub mod spot;
pub mod stray;
pub mod svg;
pub mod view2d;
pub mod view3d;
