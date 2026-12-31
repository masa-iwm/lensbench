//! 要求の印と method の対応の試験

use super::*;

/// 印の method は、serve（[`lensbench_engine::session::METHODS`]）か下書きの Worker が受けるものだけ
#[test]
fn every_tag_method_is_answered() {
    let draft = [
        "preview",
        "glasses",
        "lenses",
        "catalog_items",
        "catalog_edit",
        "catalog_fill",
        "cad_step",
        "catalog_step",
        "folders",
        "doc_peek",
        "add_states",
    ];
    let tags = [
        Tag::Load,
        Tag::Info,
        Tag::Analyze(0),
        Tag::Glasses,
        Tag::Lenses,
        Tag::Get,
        Tag::Gets,
        Tag::Write,
        Tag::Layout,
        Tag::LayoutEnd(0, 0),
        Tag::Preview,
        Tag::LayoutExport,
        Tag::Report,
        Tag::Drawing,
        Tag::LensPreview(0),
        Tag::Focus,
        Tag::Surfaces,
        Tag::WriteBack,
        Tag::SaveRange,
        Tag::SurfData(0),
        Tag::Configs,
        Tag::UserCatalog(CatOp::Add),
        Tag::UserCatalog(CatOp::Items),
        Tag::UserCatalog(CatOp::Edit),
        Tag::CatalogFill,
        Tag::Optimize,
        Tag::Swap,
        Tag::Tolerance,
        Tag::Zoom,
        Tag::FocusCurve,
        Tag::ZoomFromStates,
        Tag::MotionFromStates,
        Tag::Thermal,
        Tag::RunAnalysis(RunKind::Nsc),
        Tag::Folders(Vec::new(), Vec::new()),
        Tag::CadStep(Default::default()),
        Tag::CatalogStep(String::new()),
        Tag::OpenDoc("a.json".into()),
        Tag::AddStates { tab: 0, rev: 0 },
        Tag::PopupDoc,
        Tag::Coatings,
        Tag::MechCheck,
        Tag::GlassNear,
        Tag::GlassSwaps,
        Tag::Undo,
        Tag::SourceWaves,
        Tag::SourceAperture,
        Tag::FitCamera,
        Tag::ChangeType,
        Tag::FitCheck,
        Tag::Notices,
    ];
    for t in &tags {
        let m = t.method().unwrap();
        assert!(
            lensbench_engine::session::METHODS.contains(&m) || draft.contains(&m),
            "{t:?}: {m}"
        );
    }
    assert_eq!(Tag::Refresh.method(), None);
}

/// 合わせた値の確かめと注意の一覧は画面が自分で頼む要求で、値の送信（core の列）を待たせない（系が変われば捨てる）
#[test]
fn fit_check_does_not_hold_the_core_queue() {
    for t in [Tag::FitCheck, Tag::Notices] {
        assert!(t.quiet() && t.skippable(), "{t:?}");
    }
}

/// 実行の種類と計算の印は 1 対 1 で、カードの解析は実行のパネルの計算と取り違えない（Web 版の停止と進みはこの印で見分ける）
#[test]
fn a_run_is_told_from_the_analysis_of_a_card() {
    for k in RunKind::ALL {
        // スクリプトだけは serve に頼まない
        let back = Tag::of_run(k).and_then(|t| t.run_kind());
        assert_eq!(back, (k != RunKind::Script).then_some(k));
    }
    assert_eq!(Tag::Analyze(1).run_kind(), None);
}
