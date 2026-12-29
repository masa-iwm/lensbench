//! 熱の構成の実行を .zmx に書き出せるか。計算の側は今の系から作り直して書くので、回したときと同じ系のときだけ

use lensbench_docedit::runs::Base;
use lensbench_gui_base::i18n::tr;

use crate::run_result::Run;

/// 今の系 `now` が、実行 `r` を始めたときと同じか（文書の形にできない系は、どちらも無し。変えられないので同じ）
pub fn is_now(r: &Run, now: Option<&Base>) -> bool {
    match (now, &r.base) {
        (Some(a), Some(b)) => a.is_of(b),
        (None, None) => true,
        _ => false,
    }
}

/// 書き出さない理由
pub fn changed() -> &'static str {
    tr("The system changed after the states were made, so they were not exported (run again)")
}
