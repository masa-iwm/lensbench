//! ソースの中にあった単体試験（ライブラリを試験用に二重にビルドしないよう結合試験へ移した。各ファイルは元のモジュール 1 つ分）。
//! ファイルを足したら下の一覧にも足す

mod analyze;
mod browse;
mod cancel;
mod defs;
mod defs_figs;
mod defs_summary;
mod defs_universal;
mod ext;
mod layout;
mod load;
mod params;
mod read_cache;
mod registry;
mod report;
mod report_drawing;
mod report_plot;
mod serve;
mod serve_docs;
mod serve_http;
mod session;
mod session_doc;
mod session_request;
mod session_save_project;
mod session_views;
mod source;
