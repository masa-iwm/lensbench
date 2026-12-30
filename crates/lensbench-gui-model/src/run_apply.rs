//! 実行の結果を文書に入れる決まり: 最適化（[`opt`]・状態ごとの値は [`opt_states`]）、差し替えの組（[`swap`]）、ズーム軌跡（[`zoom`]）、
//! フォーカスカーブの動き（[`focus`]）、状態から作る動き（[`motion`]）、入れる所のロック（[`locks`]）。
//! 種類によらない入口は [`put`]（当ててよいか・断りの文・当てる物）と、熱の構成の書き出しの [`thermal`]

pub mod focus;
pub mod locks;
pub mod motion;
pub mod opt;
pub mod opt_states;
pub mod put;
pub mod swap;
pub mod thermal;
pub mod zoom;
