//! 試験の系の組み立て（lensbench-project の tests/ring.rs をそのまま使う。2 か所に写さない）

#[path = "../../lensbench-project/tests/ring.rs"]
mod ring;
pub(crate) use ring::ring;
