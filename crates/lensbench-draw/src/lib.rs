//! GUI の図の描き手のうち、GUI のツールキット（今は egui）に依らない所。
//!
//! 図ごとに「場面（serve の結果を読んだもの）・見る向き・図の大きさと、そのフレームの操作」を受けて、
//! 図の左上を原点とする画素の座標で「塗る形の並び」を返す。ツールキットの側は、その並びを自分の描き方
//! （egui の網・GPU の頂点の束）で描き、文字・縮尺・操作の案内などの枠だけを足す。
//!
//! - [`color`]: 色（premultiplied の sRGB、egui の `Color32` と同じ並び）
//! - [`rays`]: serve の `layout` の光線の色の番号
//! - [`view3d`]: レイアウトの 3D 表示
//! - [`gpu3`]: 3D 表示を GPU で描くための頂点の束・塗る順・写す値（GPU の口に依らない）

pub mod color;
pub mod gpu3;
pub mod rays;
pub mod view3d;
