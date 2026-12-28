//! 下の状態の行: 誤りの対処の案内と、知らせの履歴

use lensbench_core::error::code;
use lensbench_gui_base::i18n::tr;
use lensbench_gui_model::status::{keep, plain, tells, CallErr, Said};

/// 瞳がけられて MTF を計算できない誤りの案内は「未対応」でなく開口・視野を確かめる案内。符号も添える
#[test]
fn the_hint_follows_the_code() {
    let e = CallErr::coded("MTF: …", code::PUPIL_VIGNETTED).at("Card");
    assert_eq!(e.message, "Card: MTF: …");
    let said = Said::failed(e.message.clone(), &e);
    let hint = said.hint.clone().unwrap();
    assert!(hint.starts_with(tr(
        "Rays in the pupil don't reach the image: check the aperture, fields and surface semi-diameters"
    )));
    assert!(hint.ends_with(&format!("\n[{}]", code::PUPIL_VIGNETTED)));
    assert!(said.tip().contains(&hint) && said.tip().starts_with("Card: MTF"));
    let other = Said::failed("x", &CallErr::coded("x", "not_implemented"));
    assert!(other.hint.is_some_and(|h| h != hint));
}

/// 符号の無い誤り・知らない符号と、案内がもう文に入っている誤りには付けない
#[test]
fn no_hint_without_need() {
    for e in [CallErr::from("x"), CallErr::coded("x", "cancelled")] {
        assert_eq!(Said::failed("x", &e), Said::error("x"));
    }
    let hint = lensbench_core::glass::DIRS_HINT;
    let e = CallErr::coded(
        format!("glass abc is not in the catalogs{hint}"),
        code::GLASS_NOT_FOUND,
    );
    assert_eq!(Said::failed(plain(&e, None), &e).hint, None);
    assert!(Said::failed("no glass abc", &e).hint.is_some());
}

/// 下の行の文は前置きと作業のファイルの場所を外してあるので、カードの誤りも同じように外して比べる
#[test]
fn the_row_tells_the_error_of_a_card() {
    let work = std::path::Path::new("/work");
    for e in [
        "no light",
        "invalid: no light",
        "invalid: /work/a.json: no light",
    ] {
        let row = format!("Spot: {}", plain(e, Some(work)));
        assert_eq!(row, "Spot: no light");
        assert!(tells(&row, e, Some(work)), "{e}");
    }
    assert!(!tells("Spot: no light", "invalid: no rays", None));
}

/// 履歴は 20 件まで。空の文と、続けて同じ文は足さない
#[test]
fn the_history_keeps_the_last_ones() {
    let mut past = Vec::new();
    keep(&mut past, &Said::note(""));
    for i in 0..25 {
        keep(&mut past, &Said::note(i.to_string()));
        keep(&mut past, &Said::error(i.to_string()));
    }
    assert_eq!(past.len(), 20);
    assert_eq!((&*past[0].text, &*past[19].text), ("5", "24"));
}
