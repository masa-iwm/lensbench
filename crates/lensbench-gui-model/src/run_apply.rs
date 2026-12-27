//! 実行の結果を文書に入れる決まり: 最適化（[`opt`]・状態ごとの値は [`opt_states`]）、差し替えの組（[`swap`]）、ズーム軌跡（[`zoom`]）、
//! フォーカスカーブの動き（[`focus`]）、状態から作る動き（[`motion`]）

pub mod focus;
pub mod motion;
pub mod opt;
pub mod opt_states;
pub mod swap;
pub mod zoom;
