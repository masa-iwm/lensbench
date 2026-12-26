//! 実行（最適化・差し替え探索・ズーム軌跡・公差・熱の構成）の設定: 欄に書いたままの字と、計算に渡す JSON との行き来。
//! 欄の型・既定・範囲は設定の型のスキーマから作る（[`desc`]）。描きと、表の選択・書き換え中の字は使う側が持つ

pub mod card_refs;
pub mod desc;
pub mod doc_vars;
pub mod flip;
pub mod follow;
pub mod names;
pub mod opt;
pub mod placed;
pub mod refs;
pub mod rows;
pub mod sets;
pub mod swap;
pub mod thermal;
pub mod tol;
pub mod var_names;
pub mod zoom;
